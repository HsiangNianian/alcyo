//! Consolidating the board: line by line the model can only add where a line seems to belong, so a free
//! discussion piles up in the order it was said, every remark one more item. Now and then the model is shown
//! the whole board and the discussion so far, and writes the board again as a clear outline: each position
//! with its reasons, the conclusion starred, what was turned down struck, what is still open as a question.
//!
//! The model writes the outline rather than operations: rewriting is easier for it than working out dozens
//! of moves. Each line it writes is matched to the node it was before, by label or alias, so the board keeps
//! its ids and who raised what, and ink that moves slides instead of being drawn again.
//!
//! Only outline boards are consolidated; a flow chart, with its plain nodes, is left as it is. A few links drawn
//! between points of an outline stay, as long as both ends are still on the board.

use crate::{Provider, Utterance};
use anyhow::{bail, Result};
use alcyo_board::graph::{split_status, status_of_node, Graph, Kind, Node, NodeData};
use serde_json::{json, Map, Value};
use std::collections::HashSet;

/// How much of the discussion the model sees: the latest lines, which the board already sums up before them.
pub const HISTORY_LINES: usize = 112;

/// Tokens a consolidation may use, thinking included: a ceiling against a model running on, not a budget. A
/// tight one cut the outline off; what a consolidation costs is set by how often it runs and how hard the
/// model thinks.
const ROOM: u32 = 32768;

const MARKS: [&str; 5] = ["划掉", "圈出", "下划线", "星标", "高亮"];

/// The instructions, kept as files beside the board-layout skill so they are edited as text, not as code
/// (skills/board-consolidate): what every meeting shares, then how to organise each kind of meeting, chosen
/// by a short question first.
const BASE: [&str; 2] = [include_str!("../skills/board-consolidate/base.zh.md"), include_str!("../skills/board-consolidate/base.en.md")];
const DISCUSSION: [&str; 2] = [include_str!("../skills/board-consolidate/discussion.zh.md"), include_str!("../skills/board-consolidate/discussion.en.md")];
const ASSIGNMENT: [&str; 2] = [include_str!("../skills/board-consolidate/assignment.zh.md"), include_str!("../skills/board-consolidate/assignment.en.md")];
const GENERAL: [&str; 2] = [include_str!("../skills/board-consolidate/general.zh.md"), include_str!("../skills/board-consolidate/general.en.md")];
const CLASSIFY: [&str; 2] = [include_str!("../skills/board-consolidate/classify.zh.md"), include_str!("../skills/board-consolidate/classify.en.md")];
const LOCAL_OUTLINE: [&str; 2] = [include_str!("../skills/board-consolidate/local.zh.md"), include_str!("../skills/board-consolidate/local.en.md")];
/// What every local rewrite is held to, after its own instructions: a small model left to tidy freely writes
/// conclusions of its own, with the wrong number, owner or reason attached (#387).
const LOCAL_FAITHFUL: [&str; 2] = [include_str!("../skills/board-consolidate/faithful.zh.md"), include_str!("../skills/board-consolidate/faithful.en.md")];
const LOCAL_CHECKS: [&str; 2] = [
    "\n一项待办写成同一条 L，包含动作、负责人、有效期限、数量及范围。后面如果改期，更新原条目。用整段转写核对 Q，答复可能在别的议题。把明确答复（含明确否定）合并到原来的 L，没有对应 L 才新建一条。删除已回答的 Q 及其补充；只把仍没确定的部分写成 Q。还未批准或达到门槛才考虑，保留原 Q 并在 K 写条件与审批状态。明确取消的事项在原议题保留为 L [划掉]。新增 [星标]、[划掉] 或改写的待确认 Q，结尾加〔证实决定、取消或明确待确认的连续原话〕。",
    "\nKeep each action, owner, effective deadline, quantity and scope in the same L. Apply later changes to the original item. Check each Q against the whole transcript, even across topics. Fold a confirmed answer, including a clear no, into the matching L, or write one L if there is none. Omit the answered Q and its notes. Keep only the part that is still open as a Q. Keep a pending approval as Q; give its condition and status as K. Keep a cancelled item under its topic as L [划掉]. End newly starred or struck items and rephrased pending questions with 〔the verbatim words supporting the decision, cancellation or follow-up〕.",
];

/// What kind of meeting the part being consolidated is, which decides how it is organised.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Style {
    /// Arguing, comparing options and deciding: positions, conclusions, what was dropped.
    Discussion,
    /// Dividing work and planning: by person or by step.
    Assignment,
    /// Anything else, or hard to tell: the board's own organisation, tidied.
    General,
}

impl Style {
    pub fn name(self) -> &'static str {
        match self {
            Self::Discussion => "discussion",
            Self::Assignment => "assignment",
            Self::General => "general",
        }
    }

    /// The instructions for this kind of meeting: what every meeting shares, then its own way.
    pub fn system(self, english: bool) -> String {
        let at = usize::from(english);
        let own = match self {
            Self::Discussion => DISCUSSION[at],
            Self::Assignment => ASSIGNMENT[at],
            Self::General => GENERAL[at],
        };
        format!("{}\n{own}", BASE[at])
    }

    /// From the classifier's answer: the first of its words that names a kind, whatever markdown or explanation
    /// is around it ("**Assignment**", "Discussion — they compare…"), or the start of one where the answer was cut
    /// off. Anything unclear is general.
    fn from_answer(answer: &str) -> Self {
        const KINDS: [(&str, Style); 3] = [("discussion", Style::Discussion), ("assignment", Style::Assignment), ("other", Style::General)];
        let words: Vec<String> = answer.split(|c: char| !c.is_ascii_alphabetic()).filter(|w| !w.is_empty()).map(str::to_ascii_lowercase).collect();
        for (at, word) in words.iter().enumerate() {
            let last = at + 1 == words.len() && !answer.trim_end().ends_with(|c: char| !c.is_ascii_alphabetic());
            if let Some((_, style)) = KINDS.iter().find(|(kind, _)| {
                // A plural or a run-on word still names the kind; a word cut off by the room to answer only at the end.
                word.starts_with(kind) || (last && word.len() >= 6 && kind.starts_with(word.as_str()))
            }) {
                return *style;
            }
        }
        Self::General
    }
}

/// One line of the outline the model wrote.
#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub depth: usize,
    pub kind: Kind,
    /// The words alone, without the status written in front of them, so the line still matches the node it was.
    pub label: String,
    /// What the line is, as "备选" or "Option" (see [`alcyo_board::graph::STATUSES`]), kept on the node apart from
    /// its words.
    pub status: Option<&'static str>,
    pub marks: Vec<String>,
    pub by: Option<String>,
    /// Whether `by` was checked against who said the words, rather than taken from the model's tag: only a checked
    /// one replaces who raised a point already on the board.
    by_grounded: bool,
    evidence: Option<String>,
}

impl Default for Line {
    fn default() -> Self {
        Self { depth: 0, kind: Kind::Item, label: String::new(), status: None, marks: vec![], by: None, by_grounded: false, evidence: None }
    }
}

/// Whether the board is an outline to consolidate: it has a topic, holds no imported page, and is mostly
/// points rather than a flow chart. A stray flow node, as a link drawn to a new name makes one, does not stop
/// it; a flow node the outline leaves out is kept as it was. Nor does a formula, which is set aside and put back
/// ([`set_aside`]): one "11 ÷ 4 = 2.75" used to stop every rewrite for the rest of the meeting (#387).
pub fn applies_to(graph: &Graph) -> bool {
    let outline: Vec<&Node> = graph.nodes.iter().filter(|n| !set_aside(n.kind)).collect();
    let flow = outline.iter().filter(|n| n.kind == Kind::Node).count();
    outline.iter().any(|n| n.kind == Kind::Topic)
        && outline.iter().all(|n| !matches!(n.kind, Kind::Region | Kind::Clip))
        && flow * 5 <= outline.len().max(5)
}

/// What a rewrite leaves to one side and puts back as it was: a node no outline line can write, such as a formula.
/// An imported page's blocks and clips are not among them: a board holding a page is not consolidated at all.
fn set_aside(kind: Kind) -> bool {
    !matches!(kind, Kind::Topic | Kind::Item | Kind::Note | Kind::Question | Kind::Node | Kind::Region | Kind::Clip)
}

/// The board as the rewrite sees it: without what is [`set_aside`], and with anything hung under one of those
/// hung under the next node up instead.
fn outline_view(graph: &Graph) -> Graph {
    let mut view = graph.clone();
    let aside: HashSet<String> = graph.nodes.iter().filter(|n| set_aside(n.kind)).map(|n| n.id.clone()).collect();
    if aside.is_empty() {
        return view;
    }
    view.nodes.retain(|n| !aside.contains(&n.id));
    for node in &mut view.nodes {
        let mut parent = node.parent.clone();
        for _ in 0..graph.nodes.len() {
            let Some(id) = parent.as_ref().filter(|id| aside.contains(*id)) else { break };
            parent = graph.nodes.iter().find(|n| &n.id == id).and_then(|n| n.parent.clone());
        }
        node.parent = parent;
    }
    view.edges.retain(|e| !aside.contains(&e.from) && !aside.contains(&e.to));
    view
}

/// The rewritten board with what was [`set_aside`] put back unchanged: under the node it hung from if that is still
/// on the board, else under the nearest one above it that is, as its topic; with no such node it stands alone.
fn put_back(old: &Graph, mut board: Graph) -> Graph {
    for node in old.nodes.iter().filter(|n| set_aside(n.kind)) {
        let mut kept = node.clone();
        let mut at = node.parent.clone();
        for _ in 0..old.nodes.len() {
            let Some(id) = at.as_ref().filter(|id| !board.nodes.iter().any(|n| &n.id == *id)) else { break };
            at = old.nodes.iter().find(|n| &n.id == id).and_then(|n| n.parent.clone());
        }
        kept.parent = at.filter(|id| board.nodes.iter().any(|n| &n.id == id));
        board.nodes.push(kept);
    }
    let on_board = |id: &str| board.nodes.iter().any(|n| n.id == id);
    let aside = |id: &str| old.nodes.iter().any(|n| n.id == id && set_aside(n.kind));
    let links: Vec<_> = old.edges.iter().filter(|e| (aside(&e.from) || aside(&e.to)) && on_board(&e.from) && on_board(&e.to)).cloned().collect();
    board.edges.extend(links);
    board
}

/// The outline the model wrote, line by line. A line it could not read is left out.
pub fn parse(text: &str) -> Vec<Line> {
    let mut lines = vec![];
    for raw in text.lines() {
        // Tabs and full-width spaces indent as two spaces; a list bullet in front of the tag is not part of it.
        let raw = raw.replace(['\t', '\u{3000}'], "  ");
        let indent = raw.chars().take_while(|c| *c == ' ').count();
        let rest = raw.trim().trim_start_matches(['-', '*', '•']).trim_start();
        let Some((tag, label)) = rest.split_once([' ', '：', ':']) else { continue };
        let kind = match tag.trim() {
            "T" => Kind::Topic,
            "L" | "-" => Kind::Item,
            "K" => Kind::Note,
            "Q" => Kind::Question,
            _ => continue,
        };
        let mut label = label.trim().to_string();
        let raw_quote = label.strip_suffix('〕').and_then(|s| s.rsplit_once('〔')).or_else(|| {
            label.strip_suffix('）').and_then(|s| s.rsplit_once('（')).filter(|(text, quote)| text.contains(']') && quote.starts_with(['“', '"']))
        });
        let evidence = raw_quote.map(|(text, quote)| (text.trim_end().to_owned(), quote.to_owned()));
        let evidence = evidence.map(|(text, quote)| {
            label = text;
            quote
        });
        let mut marks = vec![];
        let mut by = None;
        // Marks and who raised it, from the end of the line, in any order.
        loop {
            if let Some(start) = label.rfind('[').filter(|_| label.ends_with(']')) {
                let mark = label[start + 1..label.len() - 1].to_string();
                if MARKS.contains(&mark.as_str()) {
                    if !marks.contains(&mark) {
                        marks.insert(0, mark);
                    }
                    label = label[..start].trim_end().to_string();
                    continue;
                }
                if kind == Kind::Question && matches!(mark.as_str(), "未决" | "待定" | "待明确") {
                    label.truncate(start);
                    label = label.trim_end().to_string();
                    continue;
                }
            }
            // One speaker or several, as models write them: "@B", "[@B]", "@C@D", "@A & B", "@A、C"; an "@" inside a
            // word, as in an address, is not one.
            let speakers = |tail: &str| -> Option<Vec<String>> {
                let names: Vec<String> = tail.split(['@', '&', ',', '，', '、', '/', ' ']).map(str::trim).filter(|n| !n.is_empty()).map(str::to_string).collect();
                (!names.is_empty() && !tail.contains(['[', ']']) && names.iter().all(|n| n.chars().count() <= 16)).then_some(names)
            };
            if let Some((at, names)) = label.char_indices().filter(|&(_, c)| c == '@').find_map(|(i, _)| {
                let prefix = &label[..i];
                if prefix.ends_with(char::is_whitespace) {
                    return speakers(&label[i..]).map(|n| (i, n));
                }
                let prefix = prefix.strip_suffix('[')?.strip_suffix(char::is_whitespace)?;
                speakers(label[i..].strip_suffix(']')?).map(|n| (prefix.len(), n))
            }) {
                by = Some(names.join("、"));
                label = label[..at].trim_end().to_string();
                continue;
            }
            break;
        }
        let (status, words) = split_status(&label);
        let label = words.to_string();
        if label.is_empty() {
            continue;
        }
        lines.push(Line { depth: indent / 2, kind, label, status, marks, by, by_grounded: false, evidence });
    }
    lines
}

fn normal(text: &str) -> String {
    text.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// What a label is matched by: its words, without a status written in front of them, as a line-by-line turn
/// still writes it ("备选：园区" is the point "园区").
fn key(text: &str) -> String {
    normal(split_status(text).1)
}

/// A node's words without a status written in front of them.
fn words(node: &Node) -> &str {
    split_status(&node.label).1
}

fn question_key(text: &str) -> String {
    let key = normal(text);
    let mut chars = key.chars().peekable();
    let mut result = String::with_capacity(key.len());
    while let Some(character) = chars.next() {
        result.push(if character == '至' && chars.peek().is_some_and(char::is_ascii_digit) { '到' } else { character });
    }
    result
}

fn has(text: &str, cues: &[&str]) -> bool {
    cues.iter().any(|cue| text.contains(*cue))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ItemStatus {
    Cancelled,
    Resumed,
}

fn asserted_sentences(text: &str) -> impl Iterator<Item = &str> {
    text.split_inclusive(['。', '！', '!', '？', '?', '\n']).flat_map(|sentence| sentence.split(". ")).filter(|sentence| {
        !sentence.ends_with(['？', '?'])
            && !has(sentence, &["如果", "要是", "假如", "倘若", "若是", "除非", "前提是"])
            && !(sentence.contains("只有") && sentence.contains('才'))
            && !sentence.split(|character: char| !character.is_ascii_alphabetic()).any(|word| {
                ["if", "unless", "might", "maybe", "could"].iter().any(|cue| word.eq_ignore_ascii_case(cue))
            })
    })
}

fn item_status_clauses(heard: &[Utterance]) -> Vec<String> {
    heard.iter().flat_map(|line| asserted_sentences(&line.text)).flat_map(|sentence| {
        sentence.split(['，', ',', '；', ';']).map(|clause| normal(&clause.replace('、', "和")))
    }).collect()
}

fn latest_item_status(clauses: &[String], names: &[String], known_items: &[String]) -> Option<ItemStatus> {
    // Only saying it is dropped or cancelled strikes an item. An objection, as "不太适合" or "太老套", is one
    // person's view of an option still on the table, and the board keeps it as such.
    const CANCELLED: &[&str] = &["先不做", "暂不做", "不做了", "不做", "不考虑", "不用了", "不采用", "取消", "放弃", "dropping", "wontuse", "ruleout", "notdoing", "discard", "cancelled", "canceled", "cancelthe", "cancel", "nottosendthe", "willnotsendthe", "wontsendthe"];
    const RESUMED: &[&str] = &["重新启用", "重新启动", "恢复发送", "恢复", "照常发", "继续发", "改回发送", "按原计划发", "照常执行", "reenable", "resume", "resumethe", "reinstated"];
    clauses.iter().rev().find_map(|text| {
        if has(text, &["是否", "要不要", "是不是", "待确认", "尚未决定", "还没决定", "建议取消", "考虑取消", "可能取消", "shouldwe", "canwe", "suggestcancel", "considercancel", "haventdecided"])
            || text.starts_with('若') {
            return None;
        }
        let names_status = |cues: &[&str]| {
            names.iter().filter(|label| label.chars().count() >= 2).any(|label| {
                text.match_indices(label.as_str()).any(|(at, _)| {
                    let before = &text[..at];
                    let after = &text[at + label.len()..];
                    let after = ["已经", "昨天", "今天", "刚刚", "之前", "后来", "已"].iter()
                        .find_map(|adverb| after.strip_prefix(*adverb)).unwrap_or(after);
                    let earlier = ["和", "以及", "and"].iter().find_map(|join| before.strip_suffix(*join));
                    cues.iter().any(|cue| before.ends_with(*cue) || after.starts_with(*cue)
                        || earlier.and_then(|list| list.rsplit_once(*cue)).is_some_and(|(_, previous)| {
                            known_items.iter().any(|item| item == previous)
                        }))
                })
            })
        };
        if names_status(RESUMED) && !has(text, &["不恢复", "未恢复", "没恢复", "不再恢复", "不重新启用", "notresume", "dontresume", "notreenable"]) {
            Some(ItemStatus::Resumed)
        } else if names_status(CANCELLED) && !has(text, &["不是不做", "并非不做", "不代表不做", "不取消", "未取消", "没取消", "不要取消", "不该取消", "取消不了", "didnotcancel", "dontcancel", "notcancel"]) {
            Some(ItemStatus::Cancelled)
        } else {
            None
        }
    })
}

fn confirmed_binary_answer(label: &str, heard: &[Utterance]) -> Option<String> {
    let (scope, action) = label.split_once("是否")?;
    if scope.chars().count() < 2 || action.chars().count() < 2 {
        return None;
    }
    let answers = [format!("{scope}不{action}"), format!("不{action}{scope}"), format!("{scope}{action}"), format!("{action}{scope}")];
    for utterance in heard.iter().rev() {
        for clause in item_status_clauses(std::slice::from_ref(utterance)).iter().rev() {
            if let Some(answer) = ["确认", "确定", "最终决定", "最后决定", "我们决定"].iter()
                .find_map(|cue| clause.strip_prefix(*cue).filter(|answer| answers.iter().any(|valid| valid.as_str() == *answer)))
            {
                return Some(answer.to_owned());
            }
        }
        if utterance.text.contains(['？', '?']) || has(&utterance.text, &["是否", "要不要", "重新确认", "重新讨论", "还没决定", "尚未决定"]) {
            let text = normal(&utterance.text);
            if text.contains(scope) && text.contains(action) {
                return None;
            }
        }
    }
    None
}

fn effective_deadline(label: &str, item: Option<&str>, heard: &[Utterance]) -> Option<String> {
    let (previous, next) = if let Some((previous, change)) = label.split_once("[划掉]") {
        (previous, change.trim_start().strip_prefix('→')?.trim_start())
    } else if let Some((previous, change)) = label.split_once('→') {
        if !change.trim_start().starts_with("改为") {
            return None;
        }
        (previous, change.trim_start())
    } else {
        let (previous, change) = label.split_once(['，', ','])?;
        let date = previous.rsplit(['：', ':']).next()?.trim_start();
        if !has(date, &["原定", "原为"]) {
            return None;
        }
        let next = ["已改至", "已改为", "已改到"].iter().find_map(|cue| change.trim_start().strip_prefix(*cue))?;
        (previous, next.trim_start())
    };
    let next = next.strip_prefix("改为").unwrap_or(next).split(['@', '（', '(']).next()?.trim();
    let (stem, date) = previous.rsplit_once(['：', ':', '，', ',']).unwrap_or(("", previous));
    let qualifier = ["最迟", "截止到", "截止", "截至", "最晚"].into_iter()
        .find(|cue| date.trim_start().starts_with(*cue)).unwrap_or("");
    let previous_date = normal(date);
    let date_key = ["最迟", "截止到", "截止", "截至", "原定", "原为", "最晚", "before", "by"].iter()
        .find_map(|prefix| previous_date.strip_prefix(*prefix)).unwrap_or(&previous_date);
    if !has(date_key, &["周", "星期", "点", "月", "day", "am", "pm"]) {
        return None;
    }
    let assignment = item.and_then(|item| item.split_once("负责"));
    let owner = stem.split_once("负责").or(assignment).map(|(owner, _)| normal(owner));
    let subject = assignment.map(|(_, action)| action).or(item).map(normal).unwrap_or_default();
    let subject = subject.trim_start_matches(|c: char| c.is_ascii_digit());
    let grounded_subject = subject.chars().count() >= 2 && heard.iter().any(|line| normal(&line.text).contains(subject));
    let anchor = owner.as_deref().unwrap_or(subject);
    let stated_for_item = |when: &str| {
        anchor.chars().count() >= 2 && when.chars().count() >= 2 && heard.iter().flat_map(|utterance| asserted_sentences(&utterance.text)).any(|sentence| {
            let mut prior_names_item = false;
            sentence.split(['，', ',', '；', ';']).any(|fragment| {
                let fragment = normal(fragment);
                let names_item = fragment.contains(anchor) && (!grounded_subject || fragment.contains(subject));
                let bare_date = fragment.starts_with(when) || ["改为", "改到", "最迟", "截止", "moveitto"].iter()
                    .any(|cue| fragment.strip_prefix(*cue).is_some_and(|tail| tail.starts_with(when)));
                let supported = names_item && fragment.contains(when) || prior_names_item && bare_date;
                prior_names_item = names_item;
                supported
            })
        })
    };
    if !stated_for_item(&normal(next)) {
        return Some(if stated_for_item(date_key) { previous.trim_end().to_owned() } else { String::new() });
    }
    let qualifier = if qualifier.is_empty() {
        ["最迟", "截止到", "截止", "截至", "最晚"].into_iter().find(|prefix| {
            let date = format!("{prefix}{date_key}");
            heard.iter().flat_map(|line| asserted_sentences(&line.text)).any(|sentence| {
                let sentence = normal(sentence);
                sentence.contains(anchor) && sentence.contains(&date)
            })
        }).unwrap_or("")
    } else {
        qualifier
    };
    let prefix = &previous[..previous.len() - date.len()];
    Some(format!("{prefix}{qualifier}{next}"))
}

fn consideration_condition(label: &str, heard: &[Utterance]) -> Option<String> {
    let key = normal(label);
    if key.contains("才考虑") {
        return None;
    }
    heard.iter().rev().flat_map(|utterance| utterance.text.split(['。', '；', '！', '？', '\n'])).find_map(|sentence| {
        let (_, gate) = sentence.split_once("只有")?;
        let (threshold, _) = gate.split_once("才考虑")?;
        let threshold = threshold.trim();
        let threshold_key = normal(threshold);
        (threshold_key.chars().count() >= 6 && key.contains(&threshold_key)
            && (key == threshold_key || key.starts_with("条件") || key.contains("否则")))
            .then(|| format!("{threshold}才考虑"))
    })
}

const OPTION_REJECTION: &[&str] = &["存疑", "不适用", "不适合", "不太适合", "不可行", "不确定能否"];

fn unconfirmed_option(label: &str, clauses: &[String], was_said: impl Fn(&str) -> bool) -> Option<String> {
    if let Some(option) = label.strip_suffix("可行性存疑").map(str::trim) {
        let key = normal(option);
        let questioned = clauses.iter().any(|clause| clause.contains(&key) && has(clause, OPTION_REJECTION));
        return (was_said(&key) && !questioned).then(|| option.to_owned());
    }
    let (prefix, remainder) = label.split_once('以')?;
    if has(prefix, &["建议", "考虑", "提议", "可以", "是否", "备选"]) {
        return None;
    }
    let (option, tail) = remainder.split_once("为主")?;
    if !(tail.is_empty() || tail.starts_with('要')) || !was_said(&normal(option)) {
        return None;
    }
    let phrase = normal(&format!("以{option}为主"));
    let confirmed = clauses.iter().any(|clause| {
        clause.contains(&phrase) && !has(clause, &["建议", "考虑", "可以", "是否", "要不要", "不以", "不是以"])
    });
    (!confirmed).then(|| option.trim().to_owned())
}

fn verify_local_outline(old: &Graph, heard: &[Utterance], lines: &mut Vec<Line>) {
    let clauses = item_status_clauses(heard);
    let known_items: Vec<String> = old.nodes.iter().filter(|node| node.kind == Kind::Item).flat_map(|node| {
        std::iter::once(&node.label).chain(&node.aliases).map(|label| key(label))
    }).collect();
    let statements: Vec<String> = heard.iter().map(|line| normal(&line.text)).collect();
    let was_said = |key: &str| key.chars().count() >= 4 && statements.iter().any(|line| line.contains(key));
    let ranges: HashSet<_> = heard.iter().flat_map(|line| crate::explicit_ranges(&line.text)).collect();
    let has_indented_items = lines.iter().any(|line| line.kind != Kind::Topic && line.depth > 0);
    let drafted_items: Vec<String> = lines.iter().filter(|line| line.kind == Kind::Item && (!has_indented_items || line.depth > 0))
        .map(|line| normal(&line.label)).collect();
    let mut discarded_branch = None;
    let mut current_item: Option<(usize, String, Option<&'static str>)> = None;
    lines.retain_mut(|line| {
        if discarded_branch.is_some_and(|depth| line.kind != Kind::Topic && line.depth > depth) {
            return false;
        }
        discarded_branch = None;
        // A recap printed outside every topic must not be attached to whichever topic came last.
        if has_indented_items && line.kind != Kind::Topic && line.depth == 0 {
            discarded_branch = Some(0);
            return false;
        }
        if line.kind == Kind::Topic || current_item.as_ref().is_some_and(|(depth, _, _)| *depth >= line.depth) {
            current_item = None;
        }
        let label = normal(&line.label);
        if line.kind == Kind::Item && line.label.ends_with(['？', '?'])
            && old.nodes.iter().any(|node| node.kind == Kind::Question && question_key(&node.label) == question_key(&line.label))
        {
            line.kind = Kind::Question;
        }
        let mut before = old.nodes.iter().find(|n| n.kind == line.kind && (key(&n.label) == label || n.aliases.iter().any(|a| key(a) == label)));
        if line.kind == Kind::Question && before.is_none() {
            let key = question_key(&line.label);
            before = old.nodes.iter().find(|n| n.kind == Kind::Question && question_key(&n.label) == key);
            if let Some(previous) = before {
                line.label.clone_from(&previous.label);
            }
        }
        let quote = line.evidence.as_deref().map(normal).filter(|q| was_said(q));
        if line.kind == Kind::Item {
            if let Some(quote) = &quote {
                let mut speakers = heard.iter().zip(&statements).filter(|(_, text)| text.contains(quote))
                    .filter_map(|(utterance, _)| utterance.speaker.as_deref());
                if let Some(first) = speakers.next() {
                    if speakers.all(|speaker| speaker == first) {
                        line.by = Some(first.to_owned());
                        line.by_grounded = true;
                    }
                }
            } else if matches!(line.status, Some("建议" | "备选")) {
                // A short named option already on the draft can resolve a bad speaker tag.
                let supported = old.nodes.iter().filter(|node| node.kind == Kind::Item && line.label.contains(words(node)))
                    .filter(|node| (4..=8).contains(&words(node).chars().count()) && words(node).chars().all(char::is_alphanumeric))
                    .filter_map(|node| {
                        let by = alcyo_board::speakers::by_of_node(node)?;
                        let mut speakers = heard.iter().filter(|u| u.text.contains(words(node))).filter_map(|u| u.speaker.as_deref());
                        (speakers.next() == Some(by) && speakers.all(|speaker| speaker == by)).then_some((node, by))
                    }).max_by_key(|(node, _)| words(node).len());
                if let Some((option, by)) = supported.filter(|(_, by)| line.by.as_deref().is_some_and(|tag| tag != *by)) {
                    line.by = Some(by.into());
                    line.by_grounded = true;
                    line.status = Some("备选");
                    line.label = words(option).to_owned();
                }
            }
        }
        let pending = quote.as_deref().is_some_and(|q| {
            has(q, &["再确认", "到时候确认", "稍后确认", "回头确认", "需要核对", "还没决定", "还没定", "尚未确定",
                "confirmthislater", "confirmlater", "stillundecided", "stillneedtoconfirm", "stillneedtocheck", "tobeconfirmed"])
        });
        if line.kind == Kind::Question && before.is_none() && !was_said(&label) && !pending {
            discarded_branch = Some(line.depth);
            // A proposed option can come back as an invented "is it feasible?" question.
            let option = old.nodes.iter().filter(|node| node.kind == Kind::Item).filter_map(|node| {
                let key = key(&node.label);
                let rest = label.strip_prefix(&key)?;
                (key.chars().count() >= 2 && statements.iter().any(|said| said.contains(&key))
                    && !drafted_items.iter().any(|item| item.contains(&key))
                    && ["是否", "能否", "可不可", "行不行"].iter().any(|cue| rest.starts_with(cue))).then_some((key.len(), node))
            }).max_by_key(|(len, _)| *len);
            if let Some((_, option)) = option {
                line.kind = Kind::Item;
                line.status = Some("备选");
                line.label = words(option).to_owned();
                line.by = option.extra.get("by").and_then(Value::as_str).map(str::to_owned);
                line.by_grounded = line.by.is_some();
                line.marks.clear();
                return true;
            }
            return false;
        }
        let has_new_range = |text| crate::explicit_ranges(text).iter().any(|range| !ranges.contains(range));
        if before.is_none() && has_new_range(&line.label) {
            if let Some((subject, _)) = line.label.split_once(['（', '(']).filter(|(subject, _)| pending && crate::explicit_ranges(subject).is_empty()) {
                line.label = subject.trim_end().to_string();
            } else if let Some((subject, _)) = line.label.split_once('，').filter(|(subject, _)| !has_new_range(subject)) {
                let mut parts = vec![subject];
                parts.extend(line.label.split('，').skip(1).filter(|part| !has_new_range(part)));
                line.label = parts.join("，");
            } else {
                discarded_branch = Some(line.depth);
                return false;
            }
        }
        let examples = line.label.split_once("（如").and_then(|(subject, inner)| Some((subject, inner.split_once('）')?)));
        if let Some((subject, (examples, tail))) = examples.filter(|(_, (examples, _))| examples.contains('、')) {
            let checked: Vec<_> = examples.split('、').filter(|part| {
                let key = normal(part);
                key.chars().count() >= 2 && statements.iter().any(|said| said.contains(&key))
            }).collect();
            if checked.len() != examples.split('、').count() {
                line.label = if checked.is_empty() { format!("{subject}{tail}") } else { format!("{subject}（如{}）{tail}", checked.join("、")) };
            }
        }
        if let Some((subject, examples)) = line.label.split_once("，如").filter(|(_, examples)| examples.contains('、') && !examples.contains('，')) {
            let examples: Vec<_> = examples.split('、').filter(|part| {
                part.split('等').next().unwrap_or("").split('+').all(|word| {
                    let key = normal(word);
                    key.chars().count() >= 2 && statements.iter().any(|said| said.contains(&key))
                })
            }).collect();
            line.label = if examples.is_empty() { subject.to_owned() } else { format!("{subject}，如{}", examples.join("、")) };
        }
        if line.kind == Kind::Question && before.is_some() {
            if let Some(answer) = confirmed_binary_answer(&label, heard) {
                discarded_branch = Some(line.depth);
                if drafted_items.contains(&answer) {
                    return false;
                }
                line.kind = Kind::Item;
                line.label = answer;
                line.status = None;
                line.marks.clear();
                line.by = None;
                return true;
            }
        }
        if matches!(line.kind, Kind::Item | Kind::Note) && before.is_none() && !was_said(&label) {
            let conclusions = ["无新增", "无后续待办", "后续无待办", "无需后续", "无需跟进", "nofurtheraction", "nonewannouncement", "重点聚焦于", "效果优于", "表现优于", "效果得到验证"];
            if let Some(claim) = conclusions.iter().find_map(|cue| label.find(*cue).map(|at| &label[at..])) {
                if !was_said(claim) {
                    discarded_branch = Some(line.depth);
                    return false;
                }
            }
        }
        if line.kind == Kind::Note && before.is_none() && !was_said(&label)
            && has(&label, &["时间未明确", "时间还未定", "时间待补", "日期待定", "timeisnotconfirmed", "deadlineisunknown", "datetbd"])
        {
            discarded_branch = Some(line.depth);
            return false;
        }
        if line.kind == Kind::Note && before.is_none() && has(&label, OPTION_REJECTION) {
            if let Some(option) = current_item.as_ref().filter(|(_, _, status)| *status == Some("备选")).map(|(_, parent, _)| parent) {
                let option = normal(option);
                if !clauses.iter().any(|clause| clause.contains(&option) && has(clause, OPTION_REJECTION)) {
                    discarded_branch = Some(line.depth);
                    return false;
                }
            }
        }
        let item_status = (line.kind == Kind::Item).then(|| {
            let mut names = vec![label];
            if let Some(node) = before {
                names.push(key(&node.label));
                names.extend(node.aliases.iter().map(|alias| key(alias)));
            }
            latest_item_status(&clauses, &names, &known_items)
        }).flatten();
        line.marks.retain(|mark| {
            if mark == "划掉" {
                return line.kind == Kind::Item && match item_status {
                    Some(ItemStatus::Cancelled) => true,
                    Some(ItemStatus::Resumed) => false,
                    None => before.is_some_and(|node| node.marks.contains(mark)),
                };
            }
            if before.is_some_and(|n| n.marks.contains(mark)) {
                return true;
            }
            match mark.as_str() {
                "星标" => line.kind == Kind::Item && quote.as_deref().is_some_and(|q| {
                    has(q, &["敲定", "定了", "决定", "拍板", "就这么办", "一致同意", "我们就用", "weagreed", "wedecided", "wewillgowith", "itisconfirmed"])
                        && !has(q, &["还没", "没有决定", "是否", "要不要", "havenot", "havent", "ifyou"])
                }),
                _ => true,
            }
        });
        if !line.marks.iter().any(|mark| mark == "星标") {
            line.label = line.label.replace("[星标]", "");
            // Nothing settled it, so it is no conclusion.
            if matches!(line.status, Some("结论" | "Decided" | "Decision")) {
                line.status = None;
            }
        }
        if matches!(line.kind, Kind::Item | Kind::Note) {
            if let Some(deadline) = effective_deadline(&line.label, current_item.as_ref().map(|(_, label, _)| label.as_str()), heard) {
                if deadline.is_empty() {
                    discarded_branch = Some(line.depth);
                    return false;
                }
                line.label = deadline;
            }
        }
        if line.kind == Kind::Item && before.is_none() {
            if let Some(option) = unconfirmed_option(&line.label, &clauses, was_said) {
                line.label = option;
                line.status = Some("备选");
                line.marks.retain(|mark| mark != "星标");
            }
        }
        if line.kind == Kind::Note {
            if let Some(condition) = consideration_condition(&line.label, heard) {
                line.label = condition;
            }
        }
        if line.kind == Kind::Item {
            current_item = Some((line.depth, line.label.clone(), line.status));
        }
        !line.label.is_empty()
    });
    keep_changed_items(old, &clauses, &known_items, lines);
    prune_empty_topics(lines);
}

fn prune_empty_topics(lines: &mut Vec<Line>) {
    lines.reverse();
    let mut has_content = false;
    lines.retain(|line| {
        if line.kind == Kind::Topic {
            std::mem::take(&mut has_content)
        } else {
            has_content = true;
            true
        }
    });
    lines.reverse();
}

/// Remove a question only if a unique action already displays the requested answer and the transcript
/// supports it. The action may live under another topic; the question's notes come from the same draft
/// and cannot establish that the speakers answered it.
fn fold_answered_assignment_questions(heard: &[Utterance], lines: &mut Vec<Line>) {
    static DATE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"(?ix)
            (?:[上下本这]?(?:周|星期)[一二三四五六日天]|今天|明天|后天|[0-9]{1,2}月[0-9]{1,2}[日号])
            (?:下班|(?:上午|下午|早上|中午|晚上)?[0-9]{1,2}(?:点(?:半|[0-9]{1,2}分)?|:[0-9]{2})|上午|下午|早上|中午|晚上)?[前后]?
            | \b(?:monday|tuesday|wednesday|thursday|friday|saturday|sunday|today|tomorrow)
            (?:\s+(?:at\s+)?(?:end\s+of\s+day|[0-9]{1,2}(?::[0-9]{2})?(?:\s*[ap]m)?|morning|afternoon|evening|noon|midnight))?\b
        ").expect("date pattern")
    });
    let answers = |question: &Line| -> Option<()> {
        let label = question_key(&question.label);
        let time = ["什么时候", "什么时间", "何时", "whenwillwe", "whenwill", "whendowe"].iter()
            .find_map(|prefix| label.strip_prefix(*prefix));
        let action = time.or_else(|| ["谁负责", "谁来", "谁最终", "谁", "whowill", "whoshould"].iter()
            .find_map(|prefix| label.strip_prefix(*prefix)))?;
        if action.chars().count() < 2 || question.marks.iter().any(|mark| mark == "划掉") {
            return None;
        }
        let mut items = lines.iter().enumerate().filter(|(_, line)| {
            line.kind == Kind::Item && normal(&line.label).contains(action)
                && !line.marks.iter().any(|mark| mark == "划掉")
        });
        let (at, item) = items.next()?;
        if items.next().is_some() {
            return None;
        }
        let verb_object = action.strip_prefix(['发', '写', '交', '寄']).filter(|object| object.chars().count() >= 2)
            .map(|object| (&action[..action.len() - object.len()], object));
        let said = heard.iter().rev().flat_map(|u| u.text.split_inclusive(['。', '！', '!', '？', '?', '\n']).rev())
            .find(|sentence| {
                let text = normal(sentence);
                // A short verb may follow its object, as in “公告交给小宁，周五发”.
                text.contains(action) || verb_object.is_some_and(|(verb, object)| {
                    text.split_once(object).is_some_and(|(_, rest)| rest.ends_with(verb))
                })
            })?;
        let uncertain = ["建议", "可以", "考虑", "可能", "是否", "要不要", "未定", "还没", "待确认", "先不", "暂不", "不确定", "还是",
            "取消", "不在", "suggest", "propos", "undecided", "tbd", " or ", "won't", "won’t", " not "];
        if asserted_sentences(said).next().is_none()
            || has(&said.to_ascii_lowercase(), &uncertain) || normal(said).contains(&format!("不{action}"))
        {
            return None;
        }
        if time.is_some() {
            let mut spoken_dates = DATE.find_iter(said);
            let spoken = spoken_dates.next()?.as_str();
            if spoken_dates.next().is_some() {
                return None;
            }
            let spoken = normal(spoken);
            let mut prior_names_object = false;
            let attached = said.split(['，', ',', '；', ';']).any(|clause| {
                let clause = normal(clause);
                let adjacent = verb_object.is_some_and(|(verb, _)| {
                    prior_names_object && clause.strip_prefix(&spoken) == Some(verb)
                });
                prior_names_object = verb_object.is_some_and(|(_, object)| clause.contains(object));
                clause.contains(&spoken) && (clause.contains(action) || adjacent)
            });
            if !attached {
                return None;
            }
            let details = lines[at + 1..].iter().take_while(|line| line.kind != Kind::Topic && line.depth > item.depth)
                .filter(|line| line.kind == Kind::Note && line.depth == item.depth + 1);
            let mut visible_dates = std::iter::once(item).chain(details).flat_map(|line| DATE.find_iter(&line.label));
            let same = |date: regex::Match<'_>| normal(date.as_str()) == spoken;
            return (visible_dates.next().is_some_and(same) && visible_dates.all(same)).then_some(());
        }
        // @ marks who said something, so the owner must be visible in the action itself.
        let item = normal(&DATE.replace_all(&item.label, ""));
        let (owner, after) = item.split_once(action)?;
        let owner = owner.strip_suffix("负责").or_else(|| owner.strip_suffix('来')).unwrap_or(owner);
        let owner = if owner.is_empty() { after.strip_prefix('由')?.trim_end_matches("负责") } else { owner };
        if !(2..=24).contains(&owner.chars().count()) || !owner.chars().all(char::is_alphabetic) {
            return None;
        }
        let said = normal(&DATE.replace_all(said, ""));
        let said = ["改由", "改交给", "换成"].iter().find_map(|cue| said.rsplit_once(*cue).map(|(_, new)| new)).unwrap_or(&said);
        [
            format!("{owner}{action}"), format!("{owner}负责{action}"), format!("{owner}来{action}"),
            format!("{action}由{owner}"), format!("{action}就交{owner}"), format!("{action}交给{owner}"),
        ].iter().any(|assignment| said.contains(assignment)).then_some(())
    };
    let answered: HashSet<_> = lines.iter().enumerate().filter_map(|(i, line)| {
        (line.kind == Kind::Question && answers(line).is_some()).then_some(i)
    }).collect();
    if answered.is_empty() {
        return;
    }
    let mut rows = 0..;
    let mut dropped = None;
    lines.retain(|line| {
        let index = rows.next().unwrap();
        if dropped.is_some_and(|depth| line.kind != Kind::Topic && line.depth > depth) {
            return false;
        }
        dropped = answered.contains(&index).then_some(line.depth);
        dropped.is_none()
    });
    prune_empty_topics(lines);
}

/// Carry forward short, explicit follow-ups that the final rewrite failed to put on the board.
fn keep_spoken_follow_ups(heard: &[Utterance], lines: &mut Vec<Line>) {
    let mut missing = vec![];
    for utterance in heard {
        let subject = ["到时候确认一下", "会后再确认", "回头确认一下", "稍后确认一下"].iter().find_map(|cue| {
            let (_, after) = utterance.text.split_once(cue)?;
            let subject = after.trim_start().split(['。', '，', ',', '；', ';', '！', '？']).next()?.trim();
            let subject = subject.strip_prefix("这个").unwrap_or(subject).trim_end_matches(['啊', '呀', '呢', '嘛', '吧']).trim_end();
            ((2..=18).contains(&subject.chars().count())).then_some(subject)
        });
        let Some(subject) = subject else { continue };
        if lines.iter().chain(&missing).any(|line: &Line| {
            line.label.contains(subject) && (line.kind == Kind::Question || has(&line.label, &["已确认", "已定"])
                || matches!(line.status, Some("结论" | "Decided" | "Decision")))
        }) {
            continue;
        }
        missing.push(Line { depth: 1, kind: Kind::Question, label: subject.to_owned(), by: utterance.speaker.clone(), by_grounded: true, ..Line::default() });
    }
    if !missing.is_empty() {
        let at = lines.iter().position(|line| line.kind == Kind::Topic && line.label == "待确认").map(|topic| topic + 1).unwrap_or_else(|| {
            lines.push(Line { depth: 0, kind: Kind::Topic, label: "待确认".into(), ..Line::default() });
            lines.len()
        });
        lines.splice(at..at, missing);
    }
}

/// A rewrite can keep the outcome while dropping the preparation suggested before it.
fn keep_preparation(old: &Graph, heard: &[Utterance], lines: &mut Vec<Line>) {
    let spoken_key = |text: &str| normal(text).replace("一下", "").replace('的', "");
    for node in old.nodes.iter().filter(|node| node.kind == Kind::Item && node.marks.is_empty()) {
        let Some(action) = words(node).strip_prefix("首先").or_else(|| words(node).strip_prefix('先')) else { continue };
        let key = spoken_key(action);
        if key.chars().count() < 5 {
            continue;
        }
        let Some(by) = alcyo_board::speakers::by_of_node(node) else { continue };
        if !heard.iter().any(|line| line.speaker.as_deref() == Some(by)
            && spoken_key(&line.text).split_once('先').is_some_and(|(_, after)| after.contains(&key)))
        {
            continue;
        }
        let object = key.chars().skip(2).collect::<String>();
        let similar = |line: &Line| {
            line.kind == Kind::Item && line.by.as_deref() == Some(by)
                && (spoken_key(&line.label).contains(&object)
                    || (has(&object, &["亮点", "卖点"]) && has(&line.label, &["亮点", "卖点"])))
        };
        if let Some(best) = lines.iter().enumerate().filter(|(_, line)| similar(line)).max_by_key(|(_, line)| {
            (line.label.contains('先'), line.label.contains("竞品"))
        }).map(|(i, _)| i) {
            let mut index = 0;
            let mut removed = None;
            lines.retain(|line| {
                let here = index;
                index += 1;
                if removed.is_some_and(|depth| line.kind != Kind::Topic && line.depth > depth) {
                    return false;
                }
                removed = None;
                if here != best && similar(line) {
                    removed = Some(line.depth);
                    return false;
                }
                true
            });
            continue;
        }
        let Some(topic) = old.nodes.iter().find(|n| n.kind == Kind::Topic && node.parent.as_deref() == Some(n.id.as_str())) else { continue };
        let Some(start) = lines.iter().position(|line| line.kind == Kind::Topic && normal(&line.label) == normal(&topic.label)) else { continue };
        lines.insert(start + 1, Line { depth: 1, kind: Kind::Item, label: words(node).to_owned(), status: Some("建议"), by: Some(by.to_owned()), by_grounded: true, ..Line::default() });
    }
    prune_empty_topics(lines);
}

/// Keep short, clearly stated opinions under the original topic and separate from other speakers' views.
fn keep_spoken_positions(old: &Graph, heard: &[Utterance], lines: &mut Vec<Line>) {
    const FAVOR: &[&str] = &["比较好一点", "更看好", "更合适"];
    const AGAINST: &[&str] = &["不太适合", "不适合", "不推荐"];
    const REWRITTEN: &[&str] = &["为主", "更有效", "更好", "走优先", "优先采用", "推荐", "适合", "比较好"];
    for topic in old.nodes.iter().filter(|n| n.kind == Kind::Topic) {
        let Some(start) = lines.iter().position(|line| line.kind == Kind::Topic && normal(&line.label) == normal(&topic.label)) else { continue };
        let end = lines[start + 1..].iter().position(|line| line.kind == Kind::Topic).map_or(lines.len(), |offset| start + 1 + offset);
        // Live turns sometimes hang an option under the preceding topic. Use the rewritten topic
        // when it already covers that option, and keep the spoken wording for the opinion itself.
        let options: HashSet<_> = old.nodes.iter().filter(|n| n.kind == Kind::Item)
            .map(|n| FAVOR.iter().find_map(|cue| words(n).split_once(cue).map(|(subject, _)| subject.trim_end_matches("现在")))
                .unwrap_or(words(n)))
            .filter(|name| (2..=6).contains(&name.chars().count()) && name.chars().all(char::is_alphanumeric))
            .filter(|name| lines[start + 1..end].iter().any(|line| line.kind == Kind::Item
                && line.label.contains(name) && (has(&line.label, REWRITTEN) || has(&line.label, AGAINST))))
            .collect();
        let mut positions = vec![];
        for (i, utterance) in heard.iter().enumerate() {
            let Some(by) = utterance.speaker.as_deref() else { continue };
            let text = &utterance.text;
            let objection = AGAINST.iter().find_map(|cue| text.split_once(cue).map(|(_, tail)| tail));
            if objection.is_none() && !has(text, FAVOR) {
                continue;
            }
            let mentioned = |text: &str| {
                let mut matches = options.iter().copied().filter(|name| text.contains(name));
                let first = matches.next()?;
                matches.next().is_none().then_some(first)
            };
            let option = mentioned(text).or_else(|| {
                // An immediate objection can refer to the last option as “this”, even when a word in the
                // recording was misheard. Only borrow the subject from an unambiguous nearby turn.
                if objection.is_none() || !text.contains("这个") || !text.contains("感觉") {
                    return None;
                }
                heard[i.saturating_sub(2)..i].iter().rev().find_map(|prior| mentioned(&prior.text))
            });
            let Some(option) = option else { continue };
            let label = match objection {
                Some(tail) => {
                    let object = tail.split(['，', '。', '？', '！', '；', ',', '?']).next().unwrap_or("").trim();
                    let object = object.trim_end_matches(['啊', '吧', '呢', '呀']);
                    ("异议", format!("{option}不太适合{object}"))
                }
                None => ("倾向", format!("{option}更合适")),
            };
            if let Some((_, _, previous)) = positions.iter_mut().find(|(name, who, _)| *name == option && *who == by) {
                *previous = label;
            } else {
                positions.push((option, by, label));
            }
        }
        if positions.is_empty() {
            continue;
        }
        let mut index = 0;
        let mut dropped = None;
        let mut same_topic = false;
        lines.retain(|line| {
            let here = index;
            index += 1;
            if line.kind == Kind::Topic {
                same_topic = here == start || (here > start && !old.nodes.iter().any(|node| {
                    node.kind == Kind::Topic && normal(&node.label) == normal(&line.label)
                }));
            }
            if dropped.is_some_and(|depth| line.kind != Kind::Topic && line.depth > depth) {
                return false;
            }
            dropped = None;
            if same_topic && line.kind == Kind::Item && !line.marks.iter().any(|mark| mark == "星标")
                && positions.iter().any(|(option, _, _)| line.label.contains(option))
                && (has(&line.label, REWRITTEN) || has(&line.label, AGAINST))
            {
                dropped = Some(line.depth);
                return false;
            }
            true
        });
        let end = lines[start + 1..].iter().position(|line| line.kind == Kind::Topic).map_or(lines.len(), |offset| start + 1 + offset);
        lines.splice(end..end, positions.into_iter().map(|(_, by, (status, label))| Line {
            depth: 1, kind: Kind::Item, label, status: Some(status), by: Some(by.into()), by_grounded: true, ..Line::default()
        }));
    }
    prune_empty_topics(lines);
}

/// Keep a confirmed change even when the model omits the item or copies its old mark.
fn keep_changed_items(old: &Graph, clauses: &[String], known_items: &[String], lines: &mut Vec<Line>) {
    for node in old.nodes.iter().filter(|n| n.kind == Kind::Item) {
        let names: Vec<String> = std::iter::once(&node.label).chain(&node.aliases).map(|label| key(label)).collect();
        let status = latest_item_status(clauses, &names, known_items);
        let was_cancelled = node.marks.iter().any(|mark| mark == "划掉");
        let cancelled = status.map_or(was_cancelled, |status| status == ItemStatus::Cancelled);
        if let Some(line) = lines.iter_mut().find(|line| line.kind == Kind::Item && names.contains(&normal(&line.label))) {
            line.marks.retain(|mark| mark != "划掉");
            if cancelled {
                line.marks.push("划掉".into());
            }
            continue;
        }
        if !matches!(status, Some(ItemStatus::Cancelled)) && !(was_cancelled && status == Some(ItemStatus::Resumed)) {
            continue;
        }
        let mut ancestor = node.parent.as_deref();
        let mut topic = None;
        for _ in 0..old.nodes.len() {
            let Some(parent) = ancestor.and_then(|id| old.nodes.iter().find(|n| n.id == id)) else { break };
            if parent.kind == Kind::Topic {
                topic = Some(normal(&parent.label));
                break;
            }
            ancestor = parent.parent.as_deref();
        }
        let Some(topic) = topic else { continue };
        let Some(section) = lines.iter().position(|line| line.kind == Kind::Topic && normal(&line.label) == topic) else { continue };
        let end = lines.iter().enumerate().skip(section + 1).find(|(_, line)| line.kind == Kind::Topic).map_or(lines.len(), |(i, _)| i);
        if !cancelled && lines[section + 1..end].iter().any(|line| {
            line.kind == Kind::Item && latest_item_status(&[normal(&line.label)], &names, known_items) == Some(ItemStatus::Resumed)
        }) {
            continue;
        }
        let mut marks = node.marks.clone();
        marks.retain(|mark| mark != "划掉");
        if cancelled {
            marks.push("划掉".into());
        }
        let status = status_of_node(node).and_then(|status| alcyo_board::graph::STATUSES.into_iter().find(|known| *known == status));
        lines.insert(end, Line { depth: 1, kind: Kind::Item, label: words(node).to_owned(), status, marks, ..Line::default() });
    }
}

/// The words a text is compared by: each run of Latin letters or digits as one, each CJK character as one, and the
/// commonest small English words left out.
fn tokens(text: &str) -> HashSet<String> {
    const SMALL: [&str; 14] = ["the", "a", "an", "of", "to", "and", "for", "in", "on", "at", "is", "be", "with", "by"];
    let mut found = HashSet::new();
    let mut word = String::new();
    for c in text.chars().flat_map(char::to_lowercase).chain([' ']) {
        let cjk = c as u32 >= 0x2E80 && c.is_alphanumeric();
        if c.is_alphanumeric() && !cjk {
            word.push(c);
            continue;
        }
        if !word.is_empty() && !SMALL.contains(&word.as_str()) {
            found.insert(std::mem::take(&mut word));
        }
        word.clear();
        if cjk {
            found.insert(c.to_string());
        }
    }
    found
}

/// How much of `text`'s words are in `other`, from 0 to 1.
fn share_in(text: &HashSet<String>, other: &HashSet<String>) -> f64 {
    if text.is_empty() {
        return 0.0;
    }
    text.intersection(other).count() as f64 / text.len() as f64
}

/// A run of digits as it is compared: without leading zeros.
fn digits(run: &str) -> String {
    let trimmed = run.trim_start_matches('0');
    if trimmed.is_empty() { "0".into() } else { trimmed.into() }
}

/// Every number a text holds, in digits ("12.50" as 12 and 50), in English words ("twelve fifty" as 12 and 50,
/// "twenty-five" as 25 as well as 20 and 5) or in Chinese ones ("三百二十" as 320, and each of 3, 100, 2 and 10).
fn numbers_in(text: &str, found: &mut HashSet<String>) {
    for run in text.split(|c: char| !c.is_ascii_digit()).filter(|run| !run.is_empty()) {
        found.insert(digits(run));
    }
    const HAN: [(char, u64); 15] = [('零', 0), ('〇', 0), ('一', 1), ('二', 2), ('两', 2), ('三', 3), ('四', 4), ('五', 5), ('六', 6),
        ('七', 7), ('八', 8), ('九', 9), ('十', 10), ('百', 100), ('千', 1000)];
    let han = |c: char| HAN.iter().find(|(h, _)| *h == c).map(|(_, n)| *n).or((c == '万').then_some(10_000));
    for run in text.split(|c: char| han(c).is_none()).filter(|run| !run.is_empty()) {
        // 三百二十: a digit waits for the place after it; 万 multiplies all before it.
        let (mut total, mut section, mut digit) = (0u64, 0u64, None::<u64>);
        for n in run.chars().filter_map(han) {
            found.insert(n.to_string());
            match n {
                10_000 => (total, section, digit) = ((total + section + digit.take().unwrap_or(0)).max(1) * 10_000, 0, None),
                10 | 100 | 1000 => section += digit.take().unwrap_or(1) * n,
                _ => {
                    if let Some(d) = digit.replace(n) {
                        // Digits read one by one, as 二零二六: the number written out.
                        digit = Some(d * 10 + n);
                    }
                }
            }
        }
        found.insert((total + section + digit.unwrap_or(0)).to_string());
    }
    const UNITS: [&str; 20] = ["zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve",
        "thirteen", "fourteen", "fifteen", "sixteen", "seventeen", "eighteen", "nineteen"];
    const TENS: [&str; 8] = ["twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety"];
    // The number being read, and whether a unit or a ten may still add to it ("twenty five", "a hundred and ten").
    let (mut value, mut unit_next, mut ten_next): (Option<u64>, bool, bool) = (None, false, false);
    for word in text.split(|c: char| !c.is_ascii_alphabetic()).filter(|w| !w.is_empty()).map(str::to_ascii_lowercase).chain([String::new()]) {
        let unit = UNITS.iter().position(|u| *u == word).map(|n| n as u64);
        let ten = TENS.iter().position(|t| *t == word).map(|n| n as u64 * 10 + 20);
        let scale = match word.as_str() { "hundred" => Some(100), "thousand" => Some(1000), "million" => Some(1_000_000), _ => None };
        if word == "and" && value.is_some() {
            continue;
        }
        if let Some(n) = unit.or(ten) {
            found.insert(n.to_string());
        }
        let continues = (unit.is_some() && unit_next) || (ten.is_some() && ten_next) || scale.is_some();
        if !continues {
            if let Some(v) = value.take() {
                found.insert(v.to_string());
            }
        }
        match (unit, ten, scale) {
            (Some(n), _, _) => (value, unit_next, ten_next) = (Some(value.unwrap_or(0) + n), false, false),
            (_, Some(n), _) => (value, unit_next, ten_next) = (Some(value.unwrap_or(0) + n), true, false),
            (_, _, Some(n)) => (value, unit_next, ten_next) = (Some(value.unwrap_or(1) * n), true, true),
            _ => {}
        }
    }
}

/// Whether every number in `label` was written on the board or said: "12.25" needs both 12 and 25. A run of
/// digits after a point may gain or lose a last zero, as "12.5" is the "12.50" said.
fn numbers_hold(label: &str, known: &HashSet<String>) -> bool {
    label.split(|c: char| !c.is_ascii_digit()).filter(|run| !run.is_empty()).all(|run| {
        let run = digits(run);
        known.contains(&run) || known.contains(&format!("{run}0")) || run.strip_suffix('0').is_some_and(|less| known.contains(less))
    })
}

/// Currencies, each by the ways it is written.
const CURRENCIES: [&[&str]; 4] = [
    &["$", "dollar", "dollars", "usd"],
    &["€", "euro", "euros", "eur"],
    &["£", "pound", "pounds", "gbp", "quid"],
    &["¥", "元", "yuan", "rmb", "人民币", "yen", "円", "jpy", "cny"],
];

/// The currencies a text names.
fn currencies(text: &str) -> Vec<usize> {
    let words = tokens(text);
    let lower = text.to_lowercase();
    (0..CURRENCIES.len()).filter(|&at| CURRENCIES[at].iter().any(|name| if name.is_ascii() && name.chars().all(|c| c.is_ascii_alphabetic()) { words.contains(*name) } else { lower.contains(name) })).collect()
}

/// A last check on a local rewrite against what the board and the discussion hold, apart from the model: a 4B
/// model tidying a board writes figures of its own ("$12.25/unit" for 12.50 EUR) and loses decisions.
/// - A line with a number or a currency that is neither on the board (`whole`, formulas too) nor in what was heard
///   goes back to the words of the board's node most like it, or, with none like it, goes with its branch.
/// - A decision or action on the board (a point starred, or with the status Decided or Action) that no line keeps,
///   by its words or most of them, is put back under its topic.
fn keep_to_the_record(whole: &Graph, old: &Graph, heard: &[Utterance], lines: &mut Vec<Line>) {
    let mut known = HashSet::new();
    let mut said = String::new();
    for node in &whole.nodes {
        for label in std::iter::once(&node.label).chain(&node.aliases) {
            numbers_in(label, &mut known);
            said.push_str(label);
            said.push('\n');
        }
    }
    for utterance in &heard[heard.len().saturating_sub(HISTORY_LINES)..] {
        numbers_in(&utterance.text, &mut known);
        said.push_str(&utterance.text);
        said.push('\n');
    }
    let known_currencies = currencies(&said);
    let holds = |label: &str| numbers_hold(label, &known) && currencies(label).iter().all(|c| known_currencies.contains(c));
    let mut taken: HashSet<String> = lines.iter().map(|line| key(&line.label)).collect();
    let mut dropped: Option<usize> = None;
    let mut at = 0;
    while at < lines.len() {
        let line = &lines[at];
        if dropped.is_some_and(|depth| line.kind != Kind::Topic && line.depth > depth) {
            lines.remove(at);
            continue;
        }
        dropped = None;
        if holds(&line.label) {
            at += 1;
            continue;
        }
        let words_of_line = tokens(&line.label);
        let closest = old.nodes.iter()
            .filter(|node| !taken.contains(&key(&node.label)))
            .map(|node| (share_in(&words_of_line, &tokens(words(node))), node))
            .filter(|(share, _)| *share >= 0.5)
            .max_by(|a, b| a.0.total_cmp(&b.0));
        match closest {
            Some((_, node)) => {
                taken.insert(key(&node.label));
                lines[at].label = words(node).to_owned();
                at += 1;
            }
            // A topic stays: losing one would take every point under it along.
            None if line.kind == Kind::Topic => at += 1,
            None => {
                dropped = Some(line.depth);
                lines.remove(at);
            }
        }
    }

    let decided = |node: &Node| {
        node.marks.iter().any(|mark| mark == "星标")
            || status_of_node(node).is_some_and(|status| matches!(status, "结论" | "待办" | "Decided" | "Decision" | "Action"))
    };
    for node in old.nodes.iter().filter(|n| matches!(n.kind, Kind::Item | Kind::Note) && decided(n)) {
        let names: Vec<String> = std::iter::once(&node.label).chain(&node.aliases).map(|label| key(label)).collect();
        let own = tokens(words(node));
        if lines.iter().any(|line| line.kind != Kind::Topic && (names.contains(&key(&line.label)) || share_in(&own, &tokens(&line.label)) >= 0.5)) {
            continue;
        }
        // Its topic on the board, found again in the outline by its words; else the last topic written.
        let mut topic = None;
        let mut up = node.parent.as_deref();
        for _ in 0..old.nodes.len() {
            let Some(parent) = up.and_then(|id| old.nodes.iter().find(|n| n.id == id)) else { break };
            if parent.kind == Kind::Topic {
                topic = Some(key(&parent.label));
                break;
            }
            up = parent.parent.as_deref();
        }
        let section = topic.and_then(|topic| lines.iter().position(|line| line.kind == Kind::Topic && key(&line.label) == topic))
            .or_else(|| lines.iter().rposition(|line| line.kind == Kind::Topic));
        let Some(section) = section else { continue };
        let end = lines.iter().enumerate().skip(section + 1).find(|(_, line)| line.kind == Kind::Topic).map_or(lines.len(), |(i, _)| i);
        let status = status_of_node(node).and_then(|status| alcyo_board::graph::STATUSES.into_iter().find(|known| *known == status));
        let by = node.extra.get("by").and_then(Value::as_str).map(str::to_owned);
        lines.insert(end, Line { depth: 1, kind: Kind::Item, label: words(node).to_owned(), status, marks: node.marks.clone(), by, ..Line::default() });
    }
}

/// The board the outline describes, keeping each node that was on the board before under its id, with who
/// raised it, its ink and what else it carried. A topic is always at the top; a line deeper than the one
/// before it goes under that one.
pub fn rebuild(old: &Graph, outline: &[Line]) -> Result<Graph> {
    if !outline.iter().any(|l| l.kind == Kind::Topic) {
        bail!("the outline has no topic");
    }
    // Everything else the board keeps stays as it was; only its nodes are written again.
    let mut graph = old.clone();
    graph.nodes.clear();
    graph.groups.clear();
    let mut used: HashSet<String> = HashSet::new();
    // The node at each depth so far, so a line can find its parent.
    let mut stack: Vec<String> = vec![];
    for line in outline {
        let depth = if line.kind == Kind::Topic { 0 } else { line.depth.clamp(1, stack.len().max(1)) };
        stack.truncate(depth);
        let parent = stack.last().cloned();
        if line.kind != Kind::Topic && parent.is_none() {
            continue;
        }
        // Matched by the words alone: a status written in front of them, on either side, is not part of them.
        let wanted = key(&line.label);
        let before = old.nodes.iter().find(|n| !used.contains(&n.id) && (key(&n.label) == wanted || n.aliases.iter().any(|a| key(a) == wanted)));
        let node = match before {
            Some(n) => {
                let mut data: NodeData = (**n).clone();
                if data.label != line.label {
                    // The model's wording replaces the old one, which stays findable as an alias.
                    if !data.aliases.contains(&data.label) {
                        data.aliases.push(data.label.clone());
                    }
                    data.label = line.label.clone();
                }
                data.kind = line.kind;
                data.parent = parent;
                data.marks = line.marks.clone();
                set_status(&mut data.extra, line.status);
                // Who raised a point is only replaced when the words were checked against who said them: the
                // model's own tag can name the wrong person.
                if let Some(by) = line.by.as_ref().filter(|_| line.by_grounded || !data.extra.contains_key("by")) {
                    data.extra.insert("by".into(), Value::String(by.clone()));
                }
                data.group = None;
                data
            }
            None => {
                let id = format!("n{}", graph.next_node);
                graph.next_node += 1;
                let mut extra = Map::new();
                if let Some(by) = &line.by {
                    extra.insert("by".into(), Value::String(by.clone()));
                }
                set_status(&mut extra, line.status);
                NodeData { id, label: line.label.clone(), aliases: vec![], kind: line.kind, parent, group: None, marks: line.marks.clone(), icon: None, ink: "ink".into(), extra }
            }
        };
        used.insert(node.id.clone());
        stack.push(node.id.clone());
        graph.nodes.push(Node::new(node));
    }
    // Flow nodes the outline left out stay as they were, with their links, when they belong to a flow chart:
    // linked to another flow node. One hanging off a point, as a link to a new name makes, was folded into
    // the outline and goes. Links between points stay while both ends do.
    let is_flow = |id: &str| old.nodes.iter().any(|n| n.id == id && n.kind == Kind::Node);
    let in_flow = |id: &str| old.edges.iter().any(|e| (e.from == id && is_flow(&e.to)) || (e.to == id && is_flow(&e.from)));
    // A chain the outline wrote out in its own words, every node's name inside one of its lines ("让利 ->
    // 抢占份额 -> 提价" as "先让利抢占份额，份额稳定后提价"), was a point drawn as a flow: it goes, or the board
    // shows it twice. A chain with any node the outline does not mention is a flow chart, and stays.
    let written: Vec<String> = outline.iter().map(|l| normal(&l.label)).collect();
    let mentioned = |n: &Node| {
        let name = normal(&n.label);
        !name.is_empty() && written.iter().any(|w| w.contains(&name))
    };
    let mut folded: HashSet<String> = HashSet::new();
    for n in old.nodes.iter().filter(|n| n.kind == Kind::Node && !used.contains(&n.id)) {
        if folded.contains(&n.id) {
            continue;
        }
        // The flow nodes linked to this one, directly or through others.
        let mut chain = vec![n.id.clone()];
        let mut at = 0;
        while at < chain.len() {
            let id = chain[at].clone();
            for e in &old.edges {
                let other = if e.from == id { &e.to } else if e.to == id { &e.from } else { continue };
                if is_flow(other) && !used.contains(other) && !chain.contains(other) {
                    chain.push(other.clone());
                }
            }
            at += 1;
        }
        if chain.len() > 1 && chain.iter().all(|id| old.nodes.iter().any(|m| &m.id == id && mentioned(m))) {
            folded.extend(chain);
        }
    }
    for n in &old.nodes {
        if n.kind == Kind::Node && !used.contains(&n.id) && !folded.contains(&n.id) && in_flow(&n.id) {
            let mut kept = n.clone();
            kept.parent = kept.parent.clone().filter(|p| used.contains(p));
            used.insert(kept.id.clone());
            graph.nodes.push(kept);
        }
    }
    graph.edges.retain(|e| used.contains(&e.from) && used.contains(&e.to));
    Ok(graph)
}

fn set_status(extra: &mut Map<String, Value>, status: Option<&str>) {
    match status {
        Some(status) => extra.insert("status".into(), Value::String(status.into())),
        None => extra.remove("status"),
    };
}

/// The rewrite of `asked`, the board as it was when the model was asked, brought up to `now`: the board went
/// on changing while the model thought, often for a minute. What was added since stays, under its parent where
/// the rewrite kept it, otherwise under the nearest ancestor it kept, otherwise as it was; what was deleted
/// since goes; links added since stay while both ends do.
pub fn catch_up(asked: &Graph, now: &Graph, rewritten: &Graph) -> Graph {
    let mut graph = rewritten.clone();
    let was = |id: &str| asked.nodes.iter().any(|n| n.id == id);
    let is = |id: &str| now.nodes.iter().any(|n| n.id == id);
    // The rewrite and the lines heard meanwhile both numbered their new nodes on from the board as asked, so
    // the same id can name two things: the rewrite's new ones are numbered again, after both.
    graph.next_node = graph.next_node.max(now.next_node);
    let mut renamed: Vec<(String, String)> = vec![];
    for n in &mut graph.nodes {
        if !was(&n.id) && is(&n.id) {
            let id = format!("n{}", graph.next_node);
            graph.next_node += 1;
            renamed.push((n.id.clone(), id.clone()));
            n.id = id;
        }
    }
    let fresh = |id: &str| renamed.iter().find(|(from, _)| from == id).map(|(_, to)| to.clone());
    for n in &mut graph.nodes {
        if let Some(to) = n.parent.as_deref().and_then(fresh) {
            n.parent = Some(to);
        }
    }
    for e in &mut graph.edges {
        if let Some(to) = fresh(&e.from) {
            e.from = to;
        }
        if let Some(to) = fresh(&e.to) {
            e.to = to;
        }
    }
    graph.nodes.retain(|n| !was(&n.id) || is(&n.id));
    for n in now.nodes.iter().filter(|n| !was(&n.id)) {
        let mut added = n.clone();
        let mut at = n.parent.clone();
        while let Some(p) = &at {
            if graph.nodes.iter().any(|m| &m.id == p) {
                break;
            }
            at = now.nodes.iter().chain(asked.nodes.iter()).find(|m| &m.id == p).and_then(|m| m.parent.clone());
        }
        added.parent = at;
        graph.nodes.push(added);
    }
    let present: HashSet<&str> = graph.nodes.iter().map(|n| n.id.as_str()).collect();
    let mut edges = graph.edges.clone();
    for e in &now.edges {
        if !asked.edges.iter().any(|old| old.from == e.from && old.to == e.to) && !edges.iter().any(|old| old.from == e.from && old.to == e.to) {
            edges.push(e.clone());
        }
    }
    edges.retain(|e| present.contains(e.from.as_str()) && present.contains(e.to.as_str()));
    graph.edges = edges;
    // What was drawn by hand is never the model's: the strokes are as they are now, drawn meanwhile or erased.
    match now.extra.get("annotations") {
        Some(drawn) => graph.extra.insert("annotations".into(), drawn.clone()),
        None => graph.extra.remove("annotations"),
    };
    // Erasing nothing drops the lines on a clip the rewrite let go.
    graph.erase(&[]);
    graph
}

/// When a consolidation is asked for, which decides whether it is worth it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum When {
    /// During the meeting: only once the board has piled up ([`needed`]), so it is not rewritten under
    /// people's eyes every few lines.
    Piled,
    /// When listening stops, after a meeting rather than a short exchange: whenever lines came since the last
    /// rewrite, as what was drawn after it would otherwise stay as drawn line by line. On the heard phone
    /// meeting the three passes rewritten at the end scored 0.70-0.73 item F1, the three left with a rewrite 3
    /// to 23 lines earlier 0.48-0.67. A board that piled up is rewritten whatever its length.
    Final,
    /// Asked for by an edit of the transcript (#362): whatever the board's size, as long as it is an outline.
    Asked,
}

/// A board smaller than this is not rewritten at the end: there is nothing to organise.
const FINAL_LEAST: usize = 6;
/// Fewer lines than this is an exchange, not a meeting, and its board is left as drawn at the end: rewriting
/// five lines of a retrospective folded its three sections into one topic, and an options board's pros and
/// cons into notes (dev set item F1 0.84 to 0.70).
const FINAL_LINES: usize = 16;

/// More points straight under one topic than this, and the board is piling up remarks: the layout skill's own
/// limit (skills/board-layout/RULES.md, rule C).
const CROWDED: usize = 7;
/// Points nested this deep are remarks hung one under the other rather than organised.
const TOO_DEEP: usize = 4;

/// Whether the board has piled up enough to need consolidating: a topic with more than `CROWDED` points
/// straight under it, or points nested `TOO_DEEP` levels down. A short board, or one already in order such as
/// a division of work by person, is left as the line-by-line model drew it.
pub fn needed(graph: &Graph) -> bool {
    let children = |id: &str| graph.nodes.iter().filter(|n| n.parent.as_deref() == Some(id)).count();
    let depth = |n: &NodeData| {
        let (mut d, mut at) = (1, n.parent.clone());
        while let Some(p) = at {
            d += 1;
            at = graph.nodes.iter().find(|m| m.id == p).and_then(|m| m.parent.clone());
            if d > TOO_DEEP {
                break;
            }
        }
        d
    };
    graph.nodes.iter().any(|n| (n.kind == Kind::Topic && children(&n.id) > CROWDED) || depth(n) >= TOO_DEEP)
}

/// Whether a rewrite kept enough of the board to be trusted: merging remarks shrinks a board, but losing two
/// thirds of it is a reply gone wrong, such as one cut short.
pub fn kept_enough(old: &Graph, new: &Graph) -> bool {
    new.nodes.len() * 3 >= old.nodes.len()
}

/// The messages that ask for the outline, under `system`: the board as it stands, and the discussion so far.
pub fn messages(graph: &Graph, history: &[Utterance], english: bool, system: &str) -> Vec<Value> {
    let said: Vec<String> = history[history.len().saturating_sub(HISTORY_LINES)..]
        .iter()
        .map(|u| match &u.speaker {
            Some(who) => format!("{who}：{}", u.text),
            None => u.text.clone(),
        })
        .collect();
    let (board, discussion) = if english { ("Board now:", "The discussion so far:") } else { ("现在的白板：", "到现在为止的讨论：") };
    let user = format!("{board}\n{}\n\n{discussion}\n{}", graph.describe(), said.join("\n"));
    vec![json!({ "role": "system", "content": system }), json!({ "role": "user", "content": user })]
}

/// What kind of meeting this part is, asked in a short question of its own. A failed or unclear answer is
/// [`Style::General`], which forces no template on the board.
pub fn classify(provider: &Provider, graph: &Graph, history: &[Utterance], english: bool) -> Style {
    let asked = messages(graph, history, english, CLASSIFY[usize::from(english)]);
    let room = if matches!(provider, Provider::Local { .. }) { 16 } else { 2048 };
    provider
        .chat_reply_with(&asked, room, "low")
        .ok()
        .and_then(|reply| crate::message(&reply).ok().map(|m| crate::strip_thinking(m).to_string()))
        .map_or(Style::General, |answer| Style::from_answer(&answer))
}

/// A reasoning model can spend its room on thinking about the whole meeting and leave the answer empty or cut
/// off. An outline cut off is never used, as it would wipe the rest of the board.
fn cut_off(reply: &Value) -> bool {
    reply["choices"][0]["finish_reason"].as_str() == Some("length") || crate::message(reply).map(|m| crate::strip_thinking(m).trim().is_empty()).unwrap_or(true)
}

/// A remote model: asked once more with twice the room when its answer was cut off.
fn ask_remote(provider: &Provider, asked: &[Value], effort: &str) -> Result<Value> {
    let mut reply = provider.chat_reply_with(asked, ROOM, effort)?;
    if cut_off(&reply) {
        reply = provider.chat_reply_with(asked, ROOM * 2, effort)?;
    }
    if cut_off(&reply) {
        bail!("the outline was cut off, so the board is left as it was");
    }
    Ok(reply)
}

/// The most a local model may write, thinking included: at 30 tokens a second on a laptop, under five minutes.
const LOCAL_ROOM: u64 = 8192;
/// The discussion is never shortened below this many lines: with less the rewrite would only guess.
const LOCAL_FEWEST_LINES: usize = 8;
/// The compact outline's form. Every repetition is bounded, so a model that falls into repeating itself stops at a
/// board's worth of lines rather than at the end of its room: at most 12 topics of 12 points, each line at most
/// 160 characters, and no run of blank lines. The status is parsed apart from the words ([`parse`]).
const OUTLINE_GRAMMAR: &str = r#"
root ::= topic ("\n" "\n"? topic){0,11} "\n"?
topic ::= "T " label ("\n  " ("L " status | "Q ") label ("\n    K " label)?){1,12}
status ::= "建议：" | "备选：" | "异议：" | "倾向：" | "事实：" | "结论：" | "待办：" | "Proposal: " | "Option: " | "Objection: " | "Preference: " | "Fact: " | "Decided: " | "Action: "
label ::= [^ \r\n] [^\r\n]{0,159}
"#;

/// The longest line any other local outline may write: a point with its marks, who raised it and a verbatim quote.
const BOARD_LABEL: usize = 240;
/// The most lines under one point, in any other local outline.
const BOARD_DETAILS: usize = 8;
/// The fewest topics, and points under one topic, any other local outline may write, however small the board.
const BOARD_LEAST: usize = 16;

/// The form of every other local outline: the same T, L, K and Q lines every style's instructions ask for, but no
/// status required in front of a point, up to eight lines under it, and caps taken from the board, so a long
/// General or Assignment board is never cut short: twice its topics, and twice the most points under one of them,
/// never fewer than [`BOARD_LEAST`]. Without it a small model, given the board in its own notation (`n42 [话题] …`),
/// can write that notation back, and an outline with no topic is thrown away (#387).
fn board_grammar(graph: &Graph) -> String {
    let topic_of = |node: &Node| {
        let mut at = node.parent.as_deref();
        for _ in 0..graph.nodes.len() {
            let parent = graph.nodes.iter().find(|n| Some(n.id.as_str()) == at)?;
            if parent.kind == Kind::Topic {
                return Some(parent.id.as_str());
            }
            at = parent.parent.as_deref();
        }
        None
    };
    let topics: Vec<&str> = graph.nodes.iter().filter(|n| n.kind == Kind::Topic).map(|n| n.id.as_str()).collect();
    let most_points = topics.iter().map(|topic| graph.nodes.iter().filter(|n| n.kind != Kind::Topic && topic_of(n) == Some(*topic)).count()).max().unwrap_or(0);
    let topics = (topics.len() * 2).max(BOARD_LEAST);
    let points = (most_points * 2).max(BOARD_LEAST);
    format!(
        r#"
root ::= topic ("\n" "\n"? topic){{0,{more_topics}}} "\n"?
topic ::= "T " label ("\n  " ("L " | "Q ") label ("\n    " ("K " | "L " | "Q ") label){{0,{BOARD_DETAILS}}}){{0,{points}}}
label ::= [^ \r\n] [^\r\n]{{0,{rest}}}
"#,
        more_topics = topics - 1,
        rest = BOARD_LABEL - 1,
    )
}

/// The room kept for a local rewrite's answer when the discussion is shortened to fit. Each line of the outline can
/// carry an owner, a deadline, a speaker and a verbatim quote, about 64 tokens, and the rewrite may add lines from
/// the discussion: never less than 1024, and the old 2048 for a board of 28 nodes or more. An outline cut off for
/// room is thrown away, so too little room costs a whole rewrite.
fn answer_room(graph: &Graph) -> u64 {
    (256 + graph.nodes.len() as u64 * 64).clamp(1024, 2048)
}

/// A local model, within its context window, which is far smaller than a service's: the discussion is
/// shortened, earliest lines first, until the board, the instructions and the room to answer all fit. It
/// thinks first when `think`, and if its thinking runs out of room or comes to nothing, it is asked again
/// without, as it is when thinking fails or runs past its time. A request the server still turns away for its
/// length is tried once more with half the discussion. An answer written without thinking is held to `grammar`;
/// whether the reply was is returned beside it.
#[allow(clippy::too_many_arguments)]
fn ask_local(provider: &Provider, graph: &Graph, history: &[Utterance], english: bool, instructions: &str, think: bool, constrain: bool, grammar: &str) -> Result<(Value, bool)> {
    let mut heard = &history[history.len().saturating_sub(HISTORY_LINES)..];
    let message_for = |heard: &[Utterance]| {
        let mut asked = messages(graph, heard, english, instructions);
        if constrain && heard.len() == history.len() {
            // With the whole discussion available, drafting from it avoids carrying live guesses into a new outline.
            if let Some((_, speech)) = asked[1]["content"].as_str().and_then(|text| text.split_once("\n\n")).and_then(|(_, speech)| speech.split_once('\n')) {
                let heading = if english { "Meeting transcript:" } else { "会议发言：" };
                asked[1]["content"] = json!(format!("{heading}\n{speech}"));
            }
        }
        asked
    };
    let mut room = LOCAL_ROOM;
    let reserve = if think { 2048 } else { answer_room(graph) };
    loop {
        let asked = message_for(heard);
        match provider.room_for(&asked) {
            Some((window, used)) => {
                let free = window.saturating_sub(used + 64);
                if free >= reserve || heard.len() <= LOCAL_FEWEST_LINES {
                    if free < reserve / 2 {
                        bail!("the board and the discussion do not fit the local model's context ({used} of {window} tokens), so the board is left as it was");
                    }
                    room = room.min(free);
                    break;
                }
                let drop = (heard.len() / 4).max(1).min(heard.len() - LOCAL_FEWEST_LINES);
                heard = &heard[drop..];
            }
            // The server would not say: try as it is, and let a refusal shorten it below.
            None => break,
        }
    }
    let ask = |heard: &[Utterance], think: bool| {
        // A grammar cannot be held to while the model thinks, so only an answer written straight away is.
        let grammar = (!think).then_some(grammar);
        provider.chat_reply_thinking(&message_for(heard), room as u32, "high", think, grammar)
    };
    let mut thought = think;
    let mut reply = match ask(heard, think) {
        Ok(reply) => reply,
        Err(e) if heard.len() > LOCAL_FEWEST_LINES && format!("{e:#}").contains("context") => {
            heard = &heard[heard.len() / 2..];
            thought = false;
            ask(heard, false)?
        }
        // Thinking ran out of time, or failed some other way: once more, without it.
        Err(_) if think => {
            thought = false;
            ask(heard, false)?
        }
        Err(e) => return Err(e),
    };
    if thought && cut_off(&reply) {
        thought = false;
        reply = ask(heard, false)?;
    }
    if cut_off(&reply) {
        bail!("the outline was cut off, so the board is left as it was");
    }
    Ok((reply, !thought))
}

/// Whether a reply's outline names a topic, without which [`rebuild`] turns it away.
fn has_topic(reply: &Value) -> bool {
    crate::message(reply).is_ok_and(|text| parse(crate::strip_thinking(text)).iter().any(|line| line.kind == Kind::Topic))
}

/// A local reply, asked once more if it has no topic: a small model given the board in its own notation can write
/// that back (`n42 [话题] Product design | n98 …`), or begin with a bare topic name, and an outline without a topic
/// is thrown away (7 of 275 Qwen3-4B rewrites in 22 AMI meetings, #387). The second time it is asked without
/// thinking, so under the grammar. A reply already written under it is not asked again: at temperature 0 it would
/// only come back the same. `ask` takes whether to think, and gives the reply with whether the grammar held it.
fn with_a_topic(mut ask: impl FnMut(bool) -> Result<(Value, bool)>, think: bool) -> Result<Value> {
    let (reply, constrained) = ask(think)?;
    if constrained || has_topic(&reply) {
        return Ok(reply);
    }
    Ok(ask(false)?.0)
}

/// What a consolidation came to: the board rewritten, and what the model thought.
pub struct Consolidated {
    pub graph: Graph,
    pub outline: String,
    pub thinking: String,
    pub ms: u128,
    pub tokens_in: u64,
    pub tokens_out: u64,
    /// How many of `tokens_out` went to thinking.
    pub reasoning_tokens: u64,
    /// What kind of meeting it was taken for; none when the instructions were given.
    pub style: Option<Style>,
}

/// Ask the model to rewrite the board, after asking what kind of meeting it is. `None` when the board is not
/// one to consolidate. `system` replaces the instructions, and the question, to try other wording without
/// building again.
pub fn consolidate(provider: &Provider, graph: &Graph, history: &[Utterance], english: bool, system: Option<&str>, effort: &str, when: When) -> Result<Option<Consolidated>> {
    if !applies_to(graph) {
        return Ok(None);
    }
    // Formulas and the like are kept out of the rewrite and put back after it.
    let whole = graph;
    let view = outline_view(graph);
    let graph = &view;
    let wanted = match when {
        When::Piled => needed(graph),
        When::Final => needed(graph) || (history.len() >= FINAL_LINES && graph.nodes.len() >= FINAL_LEAST),
        When::Asked => true,
    };
    if !wanted {
        return Ok(None);
    }
    let _purpose = alcyo_diag::Purpose::set("consolidate");
    let started = std::time::Instant::now();
    let style = system.is_none().then(|| classify(provider, graph, history, english));
    let local = matches!(provider, Provider::Local { .. });
    let verify = local && system.is_none();
    let compact = verify && when != When::Asked && style == Some(Style::Discussion) && history.len() >= 40;
    let instructions = system.map_or_else(|| {
        let mut instructions = style.unwrap_or(Style::General).system(english);
        if verify {
            instructions.push_str(LOCAL_CHECKS[usize::from(english)]);
            instructions.push_str(LOCAL_FAITHFUL[usize::from(english)]);
        }
        instructions
    }, str::to_string);
    let rewrite = |compact| {
        let reply = if local {
            let compact_prompt = format!("{}{}", LOCAL_OUTLINE[usize::from(english)], LOCAL_FAITHFUL[usize::from(english)]);
            let prompt = if compact { &compact_prompt } else { &instructions };
            // Every style asks for the same T, L, K and Q lines; the compact outline also puts a status in front
            // of every point and keeps to a smaller board.
            let grammar = if compact { OUTLINE_GRAMMAR.to_string() } else { board_grammar(graph) };
            with_a_topic(|think| ask_local(provider, graph, history, english, prompt, think, compact, &grammar), effort != "none")?
        } else {
            ask_remote(provider, &messages(graph, history, english, &instructions), effort)?
        };
        let outline = crate::strip_thinking(crate::message(&reply)?).to_string();
        let mut lines = parse(&outline);
        if verify {
            verify_local_outline(graph, history, &mut lines);
            if when == When::Final {
                fold_answered_assignment_questions(history, &mut lines);
            }
            if when == When::Final && !english {
                keep_spoken_follow_ups(history, &mut lines);
                keep_preparation(graph, history, &mut lines);
                if compact {
                    keep_spoken_positions(graph, history, &mut lines);
                }
            }
            keep_to_the_record(whole, graph, history, &mut lines);
        }
        let rebuilt = rebuild(graph, &lines).map_err(|e| {
            let head: String = outline.lines().take(6).collect::<Vec<_>>().join(" | ");
            anyhow::anyhow!("{e}; the reply began: {}", head.chars().take(300).collect::<String>())
        })?;
        if !kept_enough(graph, &rebuilt) {
            bail!("the outline kept {} of the board's {} nodes, too few to trust, so the board is left as it was", rebuilt.nodes.len(), graph.nodes.len());
        }
        Ok((reply, outline, rebuilt))
    };
    let (reply, outline, rebuilt) = match rewrite(compact) {
        Err(_) if compact => rewrite(false)?,
        result => result?,
    };
    Ok(Some(Consolidated {
        graph: put_back(whole, rebuilt),
        outline,
        thinking: crate::reasoning(&reply).unwrap_or_default().to_string(),
        ms: started.elapsed().as_millis(),
        tokens_in: reply["usage"]["prompt_tokens"].as_u64().unwrap_or(0),
        tokens_out: reply["usage"]["completion_tokens"].as_u64().unwrap_or(0),
        reasoning_tokens: reply["usage"]["completion_tokens_details"]["reasoning_tokens"].as_u64().unwrap_or(0),
        style,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use alcyo_board::graph::{parse_ops, shown_label};

    /// A line as the board shows it: its status in front of its words.
    fn shown(line: &Line) -> String {
        match line.status {
            Some(status) if status.is_ascii() => format!("{status}: {}", line.label),
            Some(status) => format!("{status}：{}", line.label),
            None => line.label.clone(),
        }
    }

    #[test]
    fn a_rewrite_preserves_preparation_and_grounds_each_opinion_in_its_speaker() {
        let mut draft = Graph::default();
        draft.apply(&parse_ops("T 促销方式\nL n1 先推出手机亮点\nL n1 电商现在比较好一点\nT 目标人群\nL n4 地推"));
        draft.nodes[1].extra.insert("by".into(), json!("B"));
        let heard = [
            ("B", "那还是先要看一下，推出一下手机的亮点。"),
            ("B", "电商现在比较好一点。"),
            ("A", "他们现在做地推。"),
            ("C", "感觉DJ这个不太适合手机吧。"),
        ].map(|(speaker, text)| Utterance { speaker: Some(speaker.into()), text: text.into(), pointing: vec![] });
        let mut lines = parse("T 促销方式\n  L 倾向：电商为主，地推不太适合手机 @C 〔电商现在比较好一点〕");
        verify_local_outline(&draft, &heard, &mut lines);
        assert_eq!(lines[1].by.as_deref(), Some("B"));
        keep_preparation(&draft, &heard, &mut lines);
        keep_spoken_positions(&draft, &heard, &mut lines);
        assert_eq!((shown(&lines[1]).as_str(), lines[1].by.as_deref()), ("建议：先推出手机亮点", Some("B")));
        assert_eq!((shown(&lines[2]).as_str(), lines[2].by.as_deref()), ("倾向：电商更合适", Some("B")));
        assert_eq!((shown(&lines[3]).as_str(), lines[3].by.as_deref()), ("异议：地推不太适合手机", Some("C")));
    }

    #[test]
    fn an_english_meeting_is_tidied_in_english_whatever_the_board_says() {
        // The board is described with Chinese tags ([话题], [备注]), and DeepSeek took them for the meeting's
        // language: 3 of 24 AMI meetings came back rewritten in Chinese.
        for style in [Style::Discussion, Style::Assignment, Style::General] {
            let system = style.system(true);
            assert!(system.contains("in English, the language of the meeting"), "{}", style.name());
            assert!(system.contains("app's notation"));
        }
    }

    #[test]
    fn an_outline_is_read_with_marks_and_speakers() {
        let lines = parse("```\nT 目标人群\n  L 面要广 @B\n    K 老年人也时尚\n\t- L 结论：主打年轻化 [星标]\n  L 地推 [划掉] @A\n  Q：年龄上限？\n这是一句解释\n```");
        assert_eq!(lines.len(), 6);
        assert_eq!((lines[1].depth, lines[1].kind, lines[1].by.as_deref()), (1, Kind::Item, Some("B")));
        assert_eq!(lines[3].marks, ["星标"]);
        assert_eq!((lines[4].label.as_str(), lines[4].marks.clone(), lines[4].by.as_deref()), ("地推", vec!["划掉".to_string()], Some("A")));
        assert_eq!(lines[5].kind, Kind::Question);
    }

    #[test]
    fn a_local_outline_needs_spoken_support_for_new_questions_and_decisions() {
        let old = Graph::default();
        let heard = ["我们决定周五发布", "还没决定是否买置顶位", "门店地推太老套了", "需要多少预算？"].map(|text| {
            Utterance { speaker: None, text: text.into(), pointing: vec![] }
        });
        let mut outline = parse("T 发布\n  L 结论：周五发布 [星标] 〔我们决定周五发布〕\n    K 具体时间待补\n  L 结论：买置顶位 [星标] 〔还没决定是否买置顶位〕\n  L 门店地推 [划掉] 〔门店地推太老套了〕\n  Q 是否改用直播\n    K 改用直播更省钱\n  Q 需要多少预算");
        verify_local_outline(&old, &heard, &mut outline);
        assert_eq!(outline.len(), 5);
        assert_eq!((outline[1].marks.clone(), outline[1].status), (vec!["星标".to_string()], Some("结论")));
        assert_eq!((outline[2].label.as_str(), outline[2].status), ("买置顶位", None), "nothing settled it, so it is no conclusion");
        assert!(outline[2].marks.is_empty());
        assert!(outline[3].marks.is_empty(), "an objection is not a cancellation");
        assert_eq!(outline[4].label, "需要多少预算");
    }

    #[test]
    fn a_quoted_follow_up_survives_with_its_speaker() {
        let heard = [Utterance { speaker: Some("A".into()), text: "到时候确认一下这个颜色。活动平台有天猫、淘宝。".into(), pointing: vec![] }];
        let mut lines = parse("T 新手机\n  Q 定下配色（18–55岁） [@A] 〔到时候确认一下这个颜色〕\n  Q 再确认售价 〔到时候确认一下这个售价〕\n  L 考虑电商平台（如天猫、淘宝、其他平台）参与活动\n  L 建议扩大用户范围，覆盖18到55岁");
        verify_local_outline(&Graph::default(), &heard, &mut lines);
        assert_eq!(lines.len(), 4);
        assert_eq!(lines[1].label, "定下配色");
        assert_eq!(lines[1].by.as_deref(), Some("A"));
        assert_eq!(lines[2].label, "考虑电商平台（如天猫、淘宝）参与活动");
        assert_eq!(lines[3].label, "建议扩大用户范围");
    }

    #[test]
    fn a_draft_option_and_an_explicit_follow_up_survive_compaction() {
        let mut old = Graph::default();
        old.apply(&parse_ops("T 营销\nL n1 明星代言"));
        let heard = [Utterance { speaker: None, text: "明星代言是另外一种方案。到时候确认一下这个颜色啊。".into(), pointing: vec![] }];
        let mut lines = parse("T 营销\n  Q 明星代言是否可行？\n    K 尚未进行行业评估");
        verify_local_outline(&old, &heard, &mut lines);
        keep_spoken_follow_ups(&heard, &mut lines);
        assert_eq!(lines.iter().map(|line| (line.kind, shown(line))).collect::<Vec<_>>(),
            [(Kind::Topic, "营销".into()), (Kind::Item, "备选：明星代言".into()), (Kind::Topic, "待确认".into()), (Kind::Question, "颜色".into())]);
    }

    #[test]
    fn local_cleanup_keeps_a_confirmed_cancellation_and_drops_invented_closure() {
        let mut old = Graph::default();
        old.apply(&parse_ops("T 「发布」\nL n1 「微信通知」"));
        let heard = |text: &str| Utterance { speaker: None, text: text.into(), pointing: vec![] };
        let spoken = [heard("这次微信通知先不做，就这么定"), heard("小宁周五发公告")];
        let proposed = "T 发布\n  L 小宁周五发公告\n  Q 是否需要微信通知？\n    K 原计划已取消\n  L 完成后动作：无新增公告或通知要求\n    K 所有事项已结束";
        let mut outline = parse(proposed);
        verify_local_outline(&old, &spoken, &mut outline);
        let board = rebuild(&old, &outline).unwrap();
        assert_eq!(board.nodes.iter().map(|n| n.label.as_str()).collect::<Vec<_>>(), ["发布", "小宁周五发公告", "微信通知"]);
        assert_eq!(board.nodes[2].id, "n2");
        assert_eq!(board.nodes[2].parent.as_deref(), Some("n1"));
        assert_eq!(board.nodes[2].marks, ["划掉"]);

        let reopened = [spoken[0].clone(), heard("后来决定重新启用微信通知")];
        let mut outline = parse("T 发布\n  L 微信通知");
        verify_local_outline(&old, &reopened, &mut outline);
        assert!(outline[1].marks.is_empty());
    }

    #[test]
    fn local_cleanup_keeps_neighbouring_item_statuses_separate() {
        let mut old = Graph::default();
        old.apply(&parse_ops("T 「发布」\nL n1 「微信通知」\nL n1 「短信通知」"));
        let heard = |text: &str| Utterance { speaker: None, text: text.into(), pointing: vec![] };
        let spoken = [heard("微信通知先不做，短信通知照常发。")];
        let mut outline = parse("T 发布\n  L 短信通知 [划掉]");
        verify_local_outline(&old, &spoken, &mut outline);
        let cancelled = rebuild(&old, &outline).unwrap();
        assert!(cancelled.nodes[1].marks.is_empty());
        assert_eq!(cancelled.nodes[2].marks, ["划掉"]);

        let reopened = [spoken[0].clone(), heard("后来决定重新启用微信通知，周五发。")];
        let mut outline = parse("T 发布\n  L 微信通知 [划掉]");
        verify_local_outline(&cancelled, &reopened, &mut outline);
        assert!(outline[1].marks.is_empty());

        let tentative = [heard("如果供应商周四没确认，就取消微信通知。"), heard("不是不做短信通知，只是改到周五。")];
        let mut outline = parse("T 发布\n  L 微信通知 [划掉]\n  L 短信通知 [划掉]");
        verify_local_outline(&old, &tentative, &mut outline);
        assert!(outline.iter().all(|line| line.marks.is_empty()));

        let both = [heard("我们确定取消微信通知和短信通知。")];
        verify_local_outline(&old, &both, &mut outline);
        assert!(outline[1..].iter().all(|line| line.marks == ["划掉"]));
    }

    #[test]
    fn local_cleanup_keeps_an_open_question_with_a_numeric_condition() {
        let mut old = Graph::default();
        old.apply(&parse_ops("T 「灰度」\nQ n1 「是否放量到20%？」"));
        let spoken = [Utterance { speaker: None, text: "先不上调，首小时失败率低于0.5%才考虑。".into(), pointing: vec![] }];
        let mut outline = parse("T 灰度\n  Q 是否放量至20%？[未决]\n    K 条件：首小时失败率低于0.5%");
        verify_local_outline(&old, &spoken, &mut outline);
        let board = rebuild(&old, &outline).unwrap();
        assert_eq!(board.nodes[1].id, "n2");
        assert_eq!(board.nodes[1].label, "是否放量到20%？");
        assert_eq!(board.nodes[2].parent.as_deref(), Some("n2"));

        let spoken = [Utterance { speaker: None, text: "先不批准。只有首小时失败率低于0.5%才考虑，放量决策没做。".into(), pointing: vec![] }];
        let mut outline = parse("T 灰度\n  L 暂不放量到20%\n    K 条件：首小时失败率低于0.5%，否则不放量");
        verify_local_outline(&old, &spoken, &mut outline);
        assert_eq!(outline[2].label, "首小时失败率低于0.5%才考虑");
        let mut outline = parse("T 灰度\n  L 放量至20% [未决定]\n    K 条件：首小时失败率低于0.5%");
        verify_local_outline(&old, &spoken, &mut outline);
        assert_eq!(outline[2].label, "首小时失败率低于0.5%才考虑");
    }

    #[test]
    fn final_cleanup_folds_answered_assignment_questions_into_their_actions() {
        let mut old = Graph::default();
        old.apply(&parse_ops("T 发布准备\nL n1 小宁发公告\nQ n1 什么时候更新公告？\nT 发布验收\nQ n4 什么时候发公告？\nQ n4 谁验收？"));
        let heard = |text: &str| Utterance { speaker: None, text: text.into(), pointing: vec![] };
        let spoken = [
            heard("公告就交小宁，周五下班前发。"),
            heard("小周建议周五下班前更新公告。"),
            heard("王健周五10点前验收2个对账指标。"),
        ];
        let proposed = "T 发布准备\n  L 小宁发公告\n    K 时间：周五下班前\n  L 小周更新公告\n    K 时间：周五下班前\n  Q 什么时候更新公告？\nT 发布验收\n  L 王健验收\n    K 周五10点前验收2个对账指标\n  Q 谁验收？\n    K 已明确由王健完成\n  Q 什么时候发公告？\n    K 已在发布准备中确定，发布后发";
        let mut lines = parse(proposed);
        verify_local_outline(&old, &spoken, &mut lines);
        fold_answered_assignment_questions(&spoken, &mut lines);
        let board = rebuild(&old, &lines).unwrap();
        let questions: Vec<_> = board.nodes.iter().filter(|n| n.kind == Kind::Question).map(|n| n.label.as_str()).collect();
        assert_eq!(questions, ["什么时候更新公告？"]);
        assert!(board.nodes.iter().any(|n| n.parent.as_deref() == Some("n2") && n.label == "时间：周五下班前"));
        assert!(board.nodes.iter().any(|n| n.label == "王健验收"));
        assert!(!board.nodes.iter().any(|n| n.label.contains("发布后发")));

        for latest in ["还要重新确认什么时候发公告？", "小宁发公告，王健周五下班前验收。", "周五下班前不发公告。"] {
            let mut draft = parse(proposed);
            let mut history = spoken.to_vec();
            history.push(heard(latest));
            fold_answered_assignment_questions(&history, &mut draft);
            assert!(draft.iter().any(|line| line.kind == Kind::Question && line.label == "什么时候发公告？"), "{latest}");
        }
    }

    #[test]
    fn local_cleanup_keeps_the_confirmed_answer_and_effective_deadline() {
        let mut old = Graph::default();
        old.apply(&parse_ops("T 「灰度」\nQ n1 「海外是否灰度？」"));
        let heard = |text: &str| Utterance { speaker: None, text: text.into(), pointing: vec![] };
        let spoken = [heard("确认不灰度海外。"), heard("小林的灰度改为周五10点。")];
        let mut outline = parse("T 灰度\n  Q 海外是否灰度？\n    K 还待确认\n  L 5%灰度\n    K 小林负责，最迟周四18点 [划掉] → 改为周五10点 @B");
        verify_local_outline(&old, &spoken, &mut outline);
        assert_eq!(outline.len(), 4);
        assert_eq!((outline[1].kind, outline[1].label.as_str()), (Kind::Item, "不灰度海外"));
        assert_eq!(outline[3].label, "小林负责，最迟周五10点");

        let mut outline = parse("T 灰度\n  L 小林负责5%灰度\n    K 最迟周四18点 [划掉] → 改为周五10点");
        verify_local_outline(&old, &spoken, &mut outline);
        assert_eq!(outline[2].label, "最迟周五10点");

        let mut outline = parse("T 灰度\n  L 海外是否灰度？\n    K 答案：否，不灰度\n  L 小林负责5%灰度\n    K 时间：原为周四18点 → 改为周五10点");
        let complete = [heard("小林负责，最迟周四18点。"), spoken[0].clone(), spoken[1].clone()];
        verify_local_outline(&old, &complete, &mut outline);
        assert_eq!((outline[1].kind, outline[1].label.as_str()), (Kind::Item, "不灰度海外"));
        assert_eq!(outline[3].label, "时间：最迟周五10点");
        assert_eq!(
            effective_deadline("截止时间：周四18点 → 改为周五10点", Some("小林负责5%灰度"), &complete).as_deref(),
            Some("截止时间：最迟周五10点"),
        );
        assert_eq!(
            effective_deadline("时间：原为周四18点，已改至周五10点", Some("小林负责5%灰度"), &complete).as_deref(),
            Some("时间：最迟周五10点"),
        );

        let mut outline = parse("T 灰度\n  L 上线5%\n    K 小林负责，最迟周四18点 [划掉] → 改为周五10点");
        verify_local_outline(&old, &spoken, &mut outline);
        assert_eq!(outline[2].label, "小林负责，最迟周五10点");

        let mut outline = parse("T 灰度\n  Q 海外是否灰度？");
        verify_local_outline(&old, &[spoken[0].clone(), heard("现在海外是否灰度？")], &mut outline);
        assert_eq!(outline[1].kind, Kind::Question);

        let mut outline = parse("T 灰度\n  L 小林负责，最迟周四18点 [划掉] → 改为周五10点");
        let nearby = [heard("小林负责灰度，周四18点前完成。"), heard("王健的对账验收改为周五10点。")];
        verify_local_outline(&old, &nearby, &mut outline);
        assert_eq!(outline[1].label, "小林负责，最迟周四18点");
    }

    #[test]
    fn a_suggestion_does_not_become_the_primary_channel_after_cleanup() {
        let old = Graph::default();
        let hear = |text: &str| Utterance { speaker: None, text: text.into(), pointing: vec![] };
        let proposed = "T 促销方式\n  L 促销方式以直播带货为主";
        let mut draft = parse(proposed);
        verify_local_outline(&old, &[hear("可以试试比较热门的直播带货。")], &mut draft);
        assert_eq!(shown(&draft[1]), "备选：直播带货");
        let mut draft = parse(proposed);
        verify_local_outline(&old, &[hear("最终决定以直播带货为主。")], &mut draft);
        assert_eq!(draft[1].label, "促销方式以直播带货为主");

        let mut draft = parse("T 促销方式\n  L 明星代言可行性存疑\n    K 认为不适用于手机品类\n  L 促销重点聚焦于电商平台\n    K 电商当前效果优于门店或地推");
        let heard = [hear("明星代言是另外一方面。"), hear("电商现在比较好一点。"), hear("地推不太适合手机。")];
        verify_local_outline(&old, &heard, &mut draft);
        assert_eq!(draft.len(), 2);
        assert_eq!(shown(&draft[1]), "备选：明星代言");

        let mut draft = parse("T 促销方式\n  L 备选：明星代言\n    K 认为不适用于手机品类");
        verify_local_outline(&old, &[hear("他们认为明星代言不适用于手机品类。")], &mut draft);
        assert_eq!(draft.len(), 3);
    }

    #[test]
    fn a_recap_outside_indented_topics_is_not_moved_under_the_last_topic() {
        let old = Graph::default();
        let outline = "T 促销方式\n  L 备选：直播带货\nT 客户群\n  L 青年用户\nL 结论：优先以直播带货为主\n  K 重复总结";
        let mut draft = parse(outline);
        verify_local_outline(&old, &[], &mut draft);
        assert_eq!(draft.iter().map(shown).collect::<Vec<_>>(), ["促销方式", "备选：直播带货", "客户群", "青年用户"]);

        let mut flat = parse("T 促销方式\nL 备选：直播带货");
        verify_local_outline(&old, &[], &mut flat);
        assert_eq!(flat.len(), 2);
    }

    #[test]
    fn several_speakers_are_read_however_they_are_written() {
        let lines = parse("T 目标客户群定位 [星标] @A & B\n  L 特定年龄段方案 @C@D\n  L 地推 [划掉] @A、C\n  K 发邮件给 a@b.com 确认");
        assert_eq!((lines[0].label.as_str(), lines[0].by.as_deref()), ("目标客户群定位", Some("A、B")));
        assert_eq!(lines[0].marks, ["星标"]);
        assert_eq!((lines[1].label.as_str(), lines[1].by.as_deref()), ("特定年龄段方案", Some("C、D")));
        assert_eq!((lines[2].label.as_str(), lines[2].by.as_deref(), lines[2].marks.clone()), ("地推", Some("A、C"), vec!["划掉".to_string()]));
        assert_eq!(lines[3].label, "发邮件给 a@b.com 确认");
    }

    #[test]
    fn rebuilding_keeps_old_nodes_and_moves_them() {
        let mut old = Graph::default();
        old.apply(&parse_ops("T 客户群\nL 客户群 人群面要广\nL 人群面要广 老年人也时尚\nL 客户群 操作不了"));
        let topic_id = old.nodes[0].id.clone();
        let fashion_id = old.nodes.iter().find(|n| n.label == "老年人也时尚").unwrap().id.clone();
        let outline = parse("T 客户群\n  L 面要广，不必界定太死\n    K 老年人也时尚\n  Q 年龄上限？");
        let new = rebuild(&old, &outline).unwrap();
        assert_eq!(new.nodes.len(), 4);
        assert_eq!(new.nodes[0].id, topic_id);
        let fashion = new.nodes.iter().find(|n| n.id == fashion_id).unwrap();
        assert_eq!(fashion.kind, Kind::Note);
        assert_eq!(fashion.parent.as_deref(), Some(new.nodes[1].id.as_str()));
        // A remark the outline dropped is gone; new lines get new ids.
        assert!(!new.nodes.iter().any(|n| n.label == "操作不了"));
        assert!(new.nodes.iter().all(|n| n.id.starts_with('n')));
    }

    #[test]
    fn only_a_board_that_piled_up_is_consolidated() {
        let mut short = Graph::default();
        short.apply(&parse_ops("T 小王\nL 小王 前端\nL 小王 登录页\nT 老李\nL 老李 后端"));
        assert!(!needed(&short));
        let mut flat = Graph::default();
        flat.apply(&parse_ops("T 议题"));
        for i in 0..8 {
            flat.apply(&parse_ops(&format!("L 议题 第{i}点")));
        }
        assert!(needed(&flat));
        let mut deep = Graph::default();
        deep.apply(&parse_ops("T 议题\nL 议题 一\nL 一 二\nL 二 三"));
        assert!(needed(&deep));
    }

    #[test]
    fn a_rewrite_that_lost_most_of_the_board_is_not_trusted() {
        let mut old = Graph::default();
        old.apply(&parse_ops("T 议题"));
        for i in 0..11 {
            old.apply(&parse_ops(&format!("L 议题 第{i}点")));
        }
        let cut = rebuild(&old, &parse("T 议题\n  L 第0点\n  L 第1点")).unwrap();
        assert!(!kept_enough(&old, &cut));
        let merged = rebuild(&old, &parse("T 议题\n  L 第0点\n    K 第1点\n  L 第2点\n  L 结论 [星标]")).unwrap();
        assert!(kept_enough(&old, &merged));
    }

    #[test]
    fn the_kind_of_meeting_picks_the_instructions() {
        assert_eq!(Style::from_answer("Discussion"), Style::Discussion);
        assert_eq!(Style::from_answer("assignment\n"), Style::Assignment);
        assert_eq!(Style::from_answer("我觉得是汇报"), Style::General);
        // As a model writes it: in markdown, explained, or cut off by its room to answer.
        assert_eq!(Style::from_answer("**Assignment**"), Style::Assignment);
        assert_eq!(Style::from_answer("Discussion — they compare two channels"), Style::Discussion);
        assert_eq!(Style::from_answer("`discussion`."), Style::Discussion);
        assert_eq!(Style::from_answer("这段是 assignment"), Style::Assignment);
        assert_eq!(Style::from_answer("Assignm"), Style::Assignment);
        assert_eq!(Style::from_answer("other — a status report, not assignment"), Style::General, "the first kind named wins");
        assert_eq!(Style::from_answer("ass"), Style::General, "too little of a word to tell");
        let zh = Style::Assignment.system(false);
        assert!(zh.starts_with("你在整理会议白板") && zh.contains("按人或者按步骤"));
        assert!(Style::Discussion.system(true).contains("Decided:"));
    }

    #[test]
    fn what_was_said_while_the_model_thought_is_kept() {
        let mut asked = Graph::default();
        asked.apply(&parse_ops("T 「目标人群」\nL 「目标人群」 「面要广」\nL 「面要广」 「老人也时尚」\nL 「目标人群」 「旧的一条」"));
        let mut now = asked.clone();
        // While the model thought: a remark under a point it moves, a new topic, and a point deleted.
        let wide = now.nodes.iter().find(|n| n.label == "面要广").unwrap().id.clone();
        let old = now.nodes.iter().find(|n| n.label == "旧的一条").unwrap().id.clone();
        now.apply(&parse_ops(&format!("L {wide} 「外观时尚」\nT 「促销方式」\nL 「促销方式」 「直播带货」\nD {old}")));
        let outline = parse("T 目标人群\n  L 面要广 [圈出]\n    - 老人也时尚\n  L 旧的一条");
        let rewritten = rebuild(&asked, &outline).unwrap();
        let caught = catch_up(&asked, &now, &rewritten);
        let find = |label: &str| caught.nodes.iter().find(|n| n.label == label).unwrap_or_else(|| panic!("{label} is gone"));
        assert_eq!(find("外观时尚").parent.as_deref(), Some(wide.as_str()));
        assert_eq!(find("直播带货").parent.as_deref(), Some(find("促销方式").id.as_str()));
        assert!(find("面要广").marks.iter().any(|m| m == "圈出"), "the rewrite's marks stay");
        assert!(!caught.nodes.iter().any(|n| n.label == "旧的一条"), "deleted since, so gone");
        let ids: HashSet<&str> = caught.nodes.iter().map(|n| n.id.as_str()).collect();
        assert_eq!(ids.len(), caught.nodes.len(), "no id twice");
    }

    #[test]
    fn strokes_drawn_while_the_model_thought_are_kept() {
        use alcyo_board::graph::{Anchor, Annotation};
        let mut asked = Graph::default();
        asked.apply(&parse_ops("T 「议题」\nL 「议题」 「一」"));
        asked.annotate(Annotation { tool: "pen".into(), on: None, points: vec![[0.0, 0.0], [5.0, 5.0]], anchor: None, ..Default::default() });
        let mut now = asked.clone();
        let one = now.nodes.iter().find(|n| n.label == "一").unwrap().id.clone();
        now.annotate(Annotation { tool: "pen-blue".into(), on: None, points: vec![[10.0, 10.0], [50.0, 12.0]], anchor: Some(Anchor { id: one, at: [8.0, 4.0] }), ..Default::default() });
        let rewritten = rebuild(&asked, &parse("T 议题\n  L 一")).unwrap();
        assert_eq!(rewritten.annotations().len(), 1, "the rewrite only knows the board as asked");
        let caught = catch_up(&asked, &now, &rewritten);
        assert_eq!(caught.annotations(), now.annotations());
        // Erased meanwhile: gone from the caught-up board too.
        let mut cleared = asked.clone();
        cleared.erase(&[0]);
        assert!(!catch_up(&asked, &cleared, &rewritten).has_annotations());
    }

    #[test]
    fn new_nodes_from_both_sides_never_share_an_id() {
        let mut asked = Graph::default();
        asked.apply(&parse_ops("T 「议题」\nL 「议题」 「一」\nL 「一」 「一的理由」"));
        let mut now = asked.clone();
        // A line heard meanwhile takes the next id, which the rewrite also gives its new point.
        now.apply(&parse_ops("L 「议题」 「后来说的」"));
        let rewritten = rebuild(&asked, &parse("T 议题\n  L 新归纳的一条\n    K 一的理由\n  L 一")).unwrap();
        let taken = now.nodes.iter().find(|n| n.label == "后来说的").unwrap().id.clone();
        assert!(rewritten.nodes.iter().any(|n| n.id == taken && n.label == "新归纳的一条"), "the case this guards against");
        let caught = catch_up(&asked, &now, &rewritten);
        let ids: HashSet<&str> = caught.nodes.iter().map(|n| n.id.as_str()).collect();
        assert_eq!(ids.len(), caught.nodes.len(), "no id twice: {:?}", caught.nodes.iter().map(|n| (&n.id, &n.label)).collect::<Vec<_>>());
        let new_point = caught.nodes.iter().find(|n| n.label == "新归纳的一条").unwrap();
        let reason = caught.nodes.iter().find(|n| n.label == "一的理由").unwrap();
        assert_eq!(reason.parent.as_deref(), Some(new_point.id.as_str()), "its children follow it to the new id");
        assert_eq!(caught.nodes.iter().find(|n| n.label == "后来说的").unwrap().id, taken);
    }

    #[test]
    fn a_chain_the_outline_wrote_out_is_not_shown_twice() {
        let mut old = Graph::default();
        old.apply(&parse_ops("T 促销方式\nL 促销方式 地推\nE 让利 -> 抢占份额\nE 抢占份额 -> 提价\nE 网关 -> 鉴权服务"));
        let rebuilt = rebuild(&old, &parse("T 促销方式\n  L 地推 [划掉]\n  L 先让利抢占份额，份额稳定后提价")).unwrap();
        let labels: Vec<&str> = rebuilt.nodes.iter().map(|n| n.label.as_str()).collect();
        assert!(!labels.contains(&"抢占份额") && !labels.contains(&"提价"), "{labels:?}");
        assert!(labels.contains(&"网关") && labels.contains(&"鉴权服务"), "a flow the outline never mentions stays: {labels:?}");
        assert_eq!(rebuilt.edges.len(), 1);
    }

    #[test]
    fn a_tidy_board_is_rewritten_only_at_the_end() {
        let mut tidy = Graph::default();
        tidy.apply(&parse_ops("T 议题\nL 议题 一\nL 议题 二\nT 另一题\nL 另一题 三\nL 另一题 四"));
        assert!(!needed(&tidy));
        let provider = Provider::Scripted(std::sync::Arc::new(|_: &str| Ok("T 议题\n  L 一\n  L 二\nT 另一题\n  L 三\n  L 四 [星标]".to_string())));
        let heard: Vec<Utterance> = (0..FINAL_LINES).map(|i| Utterance { speaker: None, text: format!("第{i}句，四最重要"), pointing: vec![] }).collect();
        assert!(consolidate(&provider, &tidy, &heard, false, None, "high", When::Piled).unwrap().is_none(), "left alone during the meeting");
        let done = consolidate(&provider, &tidy, &heard, false, None, "high", When::Final).unwrap().expect("rewritten at the end");
        assert!(done.graph.nodes.iter().any(|n| n.label == "四" && n.marks == ["星标"]));
        let mut small = Graph::default();
        small.apply(&parse_ops("T 议题\nL 议题 一"));
        assert!(consolidate(&provider, &small, &heard, false, None, "high", When::Final).unwrap().is_none(), "too small to organise");
        assert!(consolidate(&provider, &tidy, &heard[..5], false, None, "high", When::Final).unwrap().is_none(), "a short exchange is left as drawn");
    }

    #[test]
    fn a_board_with_a_formula_is_still_consolidated_and_keeps_the_formula() {
        // ES2004d: one formula switched every rewrite off for the rest of the meeting, 52 nodes back up to 267.
        let mut old = Graph::default();
        old.apply(&parse_ops("T 「Budget」\nL n1 「Four remotes per pack」\nF n2 「11 ÷ 4 = 2.75」\nL n1 「Cost is too high」\nL n1 「Cost really is too high」"));
        let formula = old.nodes.iter().find(|n| n.kind == Kind::Formula).unwrap().clone();
        assert_eq!(formula.parent.as_deref(), Some("n2"));
        assert!(applies_to(&old));
        let view = outline_view(&old);
        assert!(view.nodes.iter().all(|n| n.kind != Kind::Formula));
        assert!(applies_to(&view));

        // The point it hung from is still there: it stays under it, as it was.
        let kept = put_back(&old, rebuild(&view, &parse("T Budget\n  L Four remotes per pack\n  L Cost is too high")).unwrap());
        let back = kept.nodes.iter().find(|n| n.id == formula.id).unwrap();
        assert_eq!((back.kind, back.label.as_str(), back.parent.as_deref()), (Kind::Formula, "11 ÷ 4 = 2.75", Some("n2")));
        assert_eq!(kept.nodes.iter().filter(|n| n.kind == Kind::Formula).count(), 1);
        // The point was rewritten into another: the formula goes under its topic.
        let merged = put_back(&old, rebuild(&view, &parse("T Budget\n  L Packs of four; cost is too high")).unwrap());
        let back = merged.nodes.iter().find(|n| n.id == formula.id).unwrap();
        assert_eq!(back.parent.as_deref(), Some("n1"));

        // A page still stops it: that board is being read, not tidied.
        old.nodes.push(Node::new(NodeData { id: "p1".into(), label: "page".into(), aliases: vec![], kind: Kind::Region, parent: None, group: None, marks: vec![], icon: None, ink: "ink".into(), extra: Map::new() }));
        assert!(!applies_to(&old));
    }

    #[test]
    fn a_number_nobody_said_goes_back_to_the_board() {
        let mut old = Graph::default();
        old.apply(&parse_ops("T 「Budget」\nL n1 「Production cost 12.50 EUR per unit」\nL n1 「Selling price 30 euro」"));
        let heard = [Utterance { speaker: Some("A".into()), text: "We have twelve fifty per unit, and three point five million in sales.".into(), pointing: vec![] }];
        let mut lines = parse("T Budget\n  L Production cost 12.25 EUR per unit\n  L Budget feasible at $12.50/unit; requires feasibility study\n    K Study by Friday\n  L Sales target 3.5 million\n  L Selling price 30 euro");
        keep_to_the_record(&old, &old, &heard, &mut lines);
        let labels: Vec<&str> = lines.iter().map(|l| l.label.as_str()).collect();
        // 12.25 was never said: the board's own words come back. A dollar nobody named has no node like it, so
        // that point goes with its branch. Spoken numbers and figures from the board hold.
        assert_eq!(labels, ["Budget", "Production cost 12.50 EUR per unit", "Sales target 3.5 million", "Selling price 30 euro"]);
        let mut known = HashSet::new();
        numbers_in("twenty-five, a hundred and ten, 12.5, 三百二十个，两万", &mut known);
        assert!(["25", "110", "12", "5", "320", "20000"].iter().all(|n| known.contains(*n)), "{known:?}");
        assert!(numbers_hold("12.50 and 25", &known) && !numbers_hold("12.75", &known));
    }

    #[test]
    fn a_decision_on_the_board_survives_a_rewrite_that_lost_it() {
        let mut old = Graph::default();
        old.apply(&parse_ops("T 「Design」\nL n1 「Decided: kinetic battery」\nL n1 「Rubber case」\nM n3 星标\nL n1 「Ask the marketing team」\nT 「Costs」"));
        old.nodes.iter_mut().find(|n| n.label.contains("kinetic")).unwrap().extra.insert("by".into(), json!("C"));
        let mut lines = parse("T Design\n  L Ask the marketing team\nT Costs\n  L Option: Solar cells");
        keep_to_the_record(&old, &old, &[], &mut lines);
        let written: Vec<(String, Option<&str>)> = lines.iter().map(|l| (shown(l), l.by.as_deref())).collect();
        let expected: Vec<(String, Option<&str>)> = vec![("Design".into(), None), ("Ask the marketing team".into(), None), ("Decided: kinetic battery".into(), Some("C")), ("Rubber case".into(), None)];
        assert_eq!(written[..4], expected[..]);
        assert_eq!(lines[3].marks, ["星标"]);
        // A decision the rewrite kept in other words is not written twice.
        let mut lines = parse("T Design\n  L Decided: the kinetic battery [星标]\n  L A rubber case [星标]");
        keep_to_the_record(&old, &old, &[], &mut lines);
        assert_eq!(lines.len(), 3);
    }

    #[test]
    fn every_local_rewrite_is_told_to_keep_to_what_was_said() {
        for english in [false, true] {
            let rules = LOCAL_FAITHFUL[usize::from(english)];
            assert!(rules.lines().count() <= 7, "short, for a 4B model");
        }
        assert!(LOCAL_FAITHFUL[1].contains("Copy numbers, currencies, units, names and owners exactly"));
        assert!(LOCAL_FAITHFUL[1].contains("Never add a reason, benefit, trade-off, conclusion"));
    }

    #[test]
    fn a_flow_chart_is_left_alone() {
        let mut flow = Graph::default();
        flow.apply(&parse_ops("E 用户 小程序"));
        assert!(!applies_to(&flow));
        let mut outline = Graph::default();
        outline.apply(&parse_ops("T 议题\nL 议题 一点\nL 议题 另一点"));
        assert!(applies_to(&outline));
        // A link between two points of an outline does not make it a flow chart.
        outline.apply(&parse_ops("E 一点 另一点"));
        assert!(applies_to(&outline));
        // Nor does a link to a new name, which the board makes a flow node. Hanging off a point, it was folded
        // into the outline and goes; part of a flow chart, linked to another flow node, it stays.
        outline.apply(&parse_ops("E 一点 新名字"));
        assert!(applies_to(&outline));
        let folded = rebuild(&outline, &parse("T 议题\n  L 一点")).unwrap();
        assert!(!folded.nodes.iter().any(|n| n.label == "新名字"));
        outline.apply(&parse_ops("E 新名字 下一步"));
        let kept = rebuild(&outline, &parse("T 议题\n  L 一点")).unwrap();
        assert!(kept.nodes.iter().any(|n| n.label == "新名字") && kept.nodes.iter().any(|n| n.label == "下一步"));
    }

    #[test]
    fn a_status_in_front_of_a_point_keeps_it_the_same_point() {
        let mut old = Graph::default();
        old.apply(&parse_ops("T 「发布」\nL n1 「小宁周五发公告」\nL n1 「微信通知」\nL n1 「备选：线下展会」\nQ n1 「谁发公告？」"));
        old.nodes[1].extra.insert("by".into(), json!("A"));
        old.nodes[1].ink = "pen-blue".into();
        old.nodes[1].marks = vec!["圈出".into()];
        old.nodes[2].marks = vec!["划掉".into()];
        let heard = |who: &str, text: &str| Utterance { speaker: Some(who.into()), text: text.into(), pointing: vec![] };
        let spoken = [heard("A", "小宁周五发公告。"), heard("B", "这次微信通知先不做。"), heard("C", "线下展会也可以试试。")];
        // The compact grammar puts a status in front of every point.
        let mut lines = parse("T 发布\n  L 待办：小宁周五发公告 [圈出] @B\n  L 事实：微信通知 [划掉]\n  L 备选：线下展会 @C\n  Q 谁发公告？");
        assert_eq!((lines[1].label.as_str(), lines[1].status), ("小宁周五发公告", Some("待办")));
        verify_local_outline(&old, &spoken, &mut lines);
        fold_answered_assignment_questions(&spoken, &mut lines);
        let board = rebuild(&old, &lines).unwrap();
        let notice = board.nodes.iter().find(|n| n.label == "小宁周五发公告").expect("the action keeps its words");
        assert_eq!((notice.id.as_str(), notice.ink.as_str(), notice.marks.clone()), ("n2", "pen-blue", vec!["圈出".to_string()]), "the same node, with its ink and marks");
        assert_eq!(alcyo_board::speakers::by_of_node(notice), Some("A"), "the model's unchecked tag does not replace who raised it");
        assert_eq!(shown_label(notice), "小宁周五发公告", "a plain action shows no status");
        let wechat = board.nodes.iter().find(|n| n.label == "微信通知").unwrap();
        assert_eq!((wechat.id.as_str(), wechat.marks.clone()), ("n3", vec!["划掉".to_string()]));
        assert_eq!(board.nodes.iter().filter(|n| n.label == "微信通知").count(), 1, "the cancelled item is not put back a second time");
        let fair = board.nodes.iter().find(|n| n.label == "线下展会").expect("matched by its words, the old status in front of its label aside");
        assert_eq!((fair.id.as_str(), shown_label(fair).as_ref()), ("n4", "备选：线下展会"));
        assert!(!board.nodes.iter().any(|n| n.kind == Kind::Question), "the owner is read from the action, so the answered question goes");
        assert!(board.describe().contains("线下展会（又称 备选：线下展会，备选）"), "{}", board.describe());
    }

    #[test]
    fn a_checked_speaker_replaces_the_old_one_and_an_unchecked_tag_only_fills_a_gap() {
        let mut old = Graph::default();
        old.apply(&parse_ops("T 「渠道」\nL n1 「电商」\nL n1 「地推」"));
        old.nodes[1].extra.insert("by".into(), json!("A"));
        let heard = [Utterance { speaker: Some("B".into()), text: "电商现在比较好一点".into(), pointing: vec![] }];
        // The remote path: no checking, so the old speaker stays and the empty one is filled.
        let board = rebuild(&old, &parse("T 渠道\n  L 电商 @C\n  L 地推 @C")).unwrap();
        assert_eq!(alcyo_board::speakers::by_of_node(&board.nodes[1]), Some("A"));
        assert_eq!(alcyo_board::speakers::by_of_node(&board.nodes[2]), Some("C"));
        // The local path: the quote says who said it.
        let mut lines = parse("T 渠道\n  L 电商 @C 〔电商现在比较好一点〕\n  L 地推");
        verify_local_outline(&old, &heard, &mut lines);
        let board = rebuild(&old, &lines).unwrap();
        assert_eq!(alcyo_board::speakers::by_of_node(&board.nodes[1]), Some("B"));
    }

    #[test]
    fn an_objection_does_not_strike_an_option_but_dropping_it_does() {
        let mut old = Graph::default();
        old.apply(&parse_ops("T 「促销方式」\nL n1 「地推」\nL n1 「明星代言」"));
        let heard = |text: &str| Utterance { speaker: Some("C".into()), text: text.into(), pointing: vec![] };
        for objection in ["感觉地推不太适合手机吧", "地推不适合我们", "地推太老套了"] {
            let mut lines = parse("T 促销方式\n  L 地推 [划掉]\n  L 明星代言");
            verify_local_outline(&old, &[heard(objection)], &mut lines);
            assert!(lines.iter().all(|line| line.marks.is_empty()), "{objection}");
        }
        for dropped in ["地推不做了", "我们放弃地推", "取消地推"] {
            let mut lines = parse("T 促销方式\n  L 地推\n  L 明星代言");
            verify_local_outline(&old, &[heard(dropped)], &mut lines);
            assert_eq!(lines[1].marks, ["划掉"], "{dropped}");
        }
    }

    #[test]
    fn the_compact_outline_grammar_bounds_every_repetition() {
        // An unbounded repetition lets a model at temperature 0 loop until it runs out of room.
        let mut board = Graph::default();
        board.apply(&parse_ops("T 「议题」\nL n1 「一」"));
        for line in OUTLINE_GRAMMAR.lines().chain(board_grammar(&board).lines()) {
            let rule = line.split_once("::=").map_or("", |(_, rule)| rule);
            let outside_classes = rule.split('[').map(|part| part.split_once(']').map_or(part, |(_, rest)| rest)).collect::<String>();
            let outside_quotes: String = outside_classes.split('"').step_by(2).collect();
            assert!(!outside_quotes.contains(['*', '+']), "unbounded in: {line}");
        }
    }

    #[test]
    fn a_local_rewrite_keeps_room_for_quotes_and_owners() {
        let mut small = Graph::default();
        small.apply(&parse_ops("T 「议题」\nL n1 「一」"));
        assert!(answer_room(&small) >= 1024);
        let mut big = Graph::default();
        big.apply(&parse_ops("T 「议题」"));
        for i in 0..30 {
            big.apply(&parse_ops(&format!("L n1 「第{i}点」")));
        }
        assert_eq!(answer_room(&big), 2048, "the old room for a board this size");
        let mid: Graph = { let mut g = Graph::default(); g.apply(&parse_ops("T 「议题」")); for i in 0..16 { g.apply(&parse_ops(&format!("L n1 「第{i}点」"))); } g };
        assert!(answer_room(&mid) >= 17 * 64, "about 64 tokens a line");
    }
    /// The board of ES2004d as a small model echoed it back: its own notation, one line, no outline.
    fn product_board() -> Graph {
        let mut board = Graph::default();
        board.apply(&parse_ops("T 「Product design」\nL n1 「Plastic body」\nK n2 「Cheaper」\nT 「Budget」\nL n4 「Twelve fifty a unit」"));
        board.nodes[1].marks = vec!["圈出".into()];
        board
    }

    #[test]
    fn a_reply_that_echoes_the_board_has_no_topic_and_leaves_the_board_as_it_was() {
        let board = product_board();
        let described = board.describe();
        assert!(described.contains("[话题] Product design"), "{described}");
        let echoed = described.lines().collect::<Vec<_>>().join(" | ");
        for reply in [described.as_str(), echoed.as_str(), "Product design\n  L Plastic body\n  L Cheaper"] {
            let lines = parse(reply);
            assert!(!lines.iter().any(|line| line.kind == Kind::Topic), "{reply}: {lines:?}");
            assert!(rebuild(&board, &lines).unwrap_err().to_string().contains("no topic"), "{reply}");
            assert!(!has_topic(&json!({ "choices": [{ "message": { "content": reply } }] })), "{reply}");
        }
    }

    #[test]
    fn a_local_reply_with_no_topic_is_asked_again_under_the_grammar() {
        let reply = |text: &str| json!({ "choices": [{ "message": { "content": text } }] });
        let echoed = product_board().describe().lines().collect::<Vec<_>>().join(" | ");
        let outline = "T Product design\n  L Plastic body [圈出]\n    K Cheaper\nT Budget\n  L Twelve fifty a unit";
        // Thought first, unconstrained, and echoed the board: asked once more without thinking, so under the grammar.
        let mut asked = vec![];
        let got = with_a_topic(|think| {
            asked.push(think);
            Ok(if think { (reply(&echoed), false) } else { (reply(outline), true) })
        }, true).unwrap();
        assert_eq!(asked, [true, false]);
        let board = rebuild(&product_board(), &parse(crate::message(&got).unwrap())).unwrap();
        assert_eq!(board.nodes.iter().filter(|n| n.kind == Kind::Topic).count(), 2);
        // An outline with a topic is not asked again.
        let mut asked = 0;
        with_a_topic(|_| { asked += 1; Ok((reply(outline), false)) }, true).unwrap();
        assert_eq!(asked, 1);
        // Nor is a reply already under the grammar: at temperature 0 it would come back the same, and is turned away.
        let mut asked = 0;
        let got = with_a_topic(|_| { asked += 1; Ok((reply("T [星标]"), true)) }, false).unwrap();
        assert_eq!(asked, 1);
        assert!(rebuild(&product_board(), &parse(crate::message(&got).unwrap())).is_err());
        // Asked again and still no topic: given up, so the board is left as it was.
        let got = with_a_topic(|_| Ok((reply(&echoed), false)), true).unwrap();
        assert!(rebuild(&product_board(), &parse(crate::message(&got).unwrap())).is_err());
    }

    #[test]
    fn the_board_grammar_does_not_cut_a_long_board_short() {
        let mut board = Graph::default();
        for t in 0..20 {
            board.apply(&parse_ops(&format!("T 「议题{t}」")));
            let topic = board.nodes.last().unwrap().id.clone();
            for p in 0..15 {
                board.apply(&parse_ops(&format!("L {topic} 「第{t}题第{p}点」")));
            }
        }
        let grammar = board_grammar(&board);
        assert!(grammar.contains("topic){0,39}"), "twice the topics: {grammar}");
        assert!(grammar.contains("){0,30}\n"), "twice the most points under one: {grammar}");
        assert!(grammar.contains("[^\\r\\n]{0,239}"), "{grammar}");
        // No status is required: an Assignment outline writes plain points.
        assert!(!grammar.contains("status"), "{grammar}");
        let small = board_grammar(&product_board());
        assert!(small.contains("topic){0,15}") && small.contains("){0,16}\n"), "{small}");
    }
}
