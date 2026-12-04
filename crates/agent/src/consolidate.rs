//! Consolidating the board: line by line the model can only add where a line seems to belong, so a free
//! discussion piles up in the order it was said, every remark one more item. Now and then the model is shown
//! the whole board and the discussion so far, and writes the board again as a clear outline: each position
//! with its reasons, the conclusion starred, what was turned down struck, what is still open as a question.
//!
//! The model writes the outline rather than operations: rewriting is easier for it than working out dozens
//! of moves. Each line it writes is matched to the node it was before, by label or alias, so the board keeps
//! its ids and who raised what, and ink that moves slides instead of being drawn again.
//!
//! A local model does not write the board again: it arranges the notes already on it, by id ([`arrange`]), and
//! writes no words of its own but a short heading, so every point keeps the words it was drawn with.
//!
//! Only outline boards are consolidated; a flow chart, with its plain nodes, is left as it is. A few links drawn
//! between points of an outline stay, as long as both ends are still on the board.

use crate::{Provider, Utterance};
use anyhow::{bail, Result};
use alcyo_board::graph::{shown_label, split_status, status_of_node, Graph, Kind, Node, NodeData};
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
/// How a local model rewrites the board: it arranges the notes already on it, by id, and writes no words of its own
/// but a short heading (#387).
const ARRANGE: [&str; 2] = [include_str!("../skills/board-consolidate/arrange.zh.md"), include_str!("../skills/board-consolidate/arrange.en.md")];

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
}

impl Default for Line {
    fn default() -> Self {
        Self { depth: 0, kind: Kind::Item, label: String::new(), status: None, marks: vec![], by: None }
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
        // A verbatim quote after the words is not part of them.
        if let Some((text, _)) = raw_quote {
            label = text.trim_end().to_owned();
        }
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
        lines.push(Line { depth: indent / 2, kind, label, status, marks, by });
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
                // Who raised a point is never replaced, only filled in: the model's own tag can name the wrong person.
                if let Some(by) = line.by.as_ref().filter(|_| !data.extra.contains_key("by")) {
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
    asking(&graph.describe(), history, english, system)
}

/// The messages that ask for the outline of `board`, as described, under `system`, with the discussion so far.
fn asking(board_now: &str, history: &[Utterance], english: bool, system: &str) -> Vec<Value> {
    let said: Vec<String> = history[history.len().saturating_sub(HISTORY_LINES)..]
        .iter()
        .map(|u| match &u.speaker {
            Some(who) => format!("{who}：{}", u.text),
            None => u.text.clone(),
        })
        .collect();
    let (board, discussion) = if english { ("Board now:", "The discussion so far:") } else { ("现在的白板：", "到现在为止的讨论：") };
    let user = format!("{board}\n{board_now}\n\n{discussion}\n{}", said.join("\n"));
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

/// What a local rewrite may set a note's status to. It is one of a fixed set of words, so it is never words of the
/// model's own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Setting {
    /// The room settled it: the status Decided, or 结论.
    Decided,
    /// Someone will do it: the status Action, or 待办.
    Action,
    /// Still undecided: a question. A decision already on the board is never turned back into one.
    Open,
}

const SETTINGS: [(&str, Setting); 3] = [("decided", Setting::Decided), ("action", Setting::Action), ("open", Setting::Open)];

/// The most notes one line of an arrangement merges into the note it keeps.
const MERGED: usize = 4;
/// A new heading's length: words, and characters in a word (a Chinese heading is one word).
const HEADING_WORDS: usize = 6;
const HEADING_WORD: usize = 20;
/// The fewest topics, and lines under one point, an arrangement may write, however small the board.
const LEAST_TOPICS: usize = 16;
const LEAST_DETAILS: usize = 8;

/// One line of a local rewrite: a note already on the board, by its id, or a new heading.
#[derive(Debug, Clone, PartialEq)]
pub struct Pick {
    pub depth: usize,
    pub kind: Kind,
    /// The note the line keeps, word for word; none for a new heading.
    pub id: Option<String>,
    /// A new heading's words, the only words a local rewrite writes.
    pub title: Option<String>,
    /// Notes saying the same as this one, dropped for it.
    pub merged: Vec<String>,
    pub setting: Option<Setting>,
}

/// Whether a node is something the meeting settled, which a rewrite never drops unless merged into a duplicate: a
/// point starred, or with the status Decided or Action.
fn decided(node: &NodeData) -> bool {
    node.marks.iter().any(|mark| mark == "星标") || status_of_node(node).is_some_and(|status| matches!(status, "结论" | "待办" | "Decided" | "Decision" | "Action"))
}

/// The board as a local model is shown it to arrange: one note per line, by its id, in the form it answers in, with
/// its status, marks and who raised it.
/// ```text
/// T n1 Budget
///   L n2 Decided: Production cost 12.50 EUR [星标] @C
///     K n3 Cheaper
/// ```
fn id_outline(graph: &Graph) -> String {
    fn note(graph: &Graph, node: &Node, depth: usize, seen: &mut HashSet<String>, lines: &mut Vec<String>) {
        if !seen.insert(node.id.clone()) {
            return;
        }
        let tag = match node.kind {
            Kind::Topic => "T",
            Kind::Note => "K",
            Kind::Question => "Q",
            _ => "L",
        };
        let mut line = format!("{}{tag} {} {}", "  ".repeat(depth), node.id, shown_label(node).replace(['\r', '\n'], " "));
        for mark in &node.marks {
            line.push_str(&format!(" [{mark}]"));
        }
        if let Some(by) = node.extra.get("by").and_then(Value::as_str) {
            line.push_str(&format!(" @{by}"));
        }
        lines.push(line);
        for child in graph.nodes.iter().filter(|n| n.parent.as_deref() == Some(node.id.as_str())) {
            note(graph, child, depth + 1, seen, lines);
        }
    }
    let mut lines = vec![];
    let mut seen = HashSet::new();
    for root in graph.nodes.iter().filter(|n| !n.parent.as_deref().is_some_and(|p| graph.nodes.iter().any(|m| m.id == p))) {
        note(graph, root, 0, &mut seen, &mut lines);
    }
    lines.join("\n")
}

/// The most a repetition in a grammar may expand to in llama.cpp, in rules (llama-grammar.cpp,
/// `MAX_REPETITION_THRESHOLD`): `X{m,n}` costs the rules `X` made, times `n` (or `m`, or 1 for `*`), and a grammar
/// at or over it is refused, "failed to parse grammar" (b9870 refuses at 2000, the app's alcyo-b11954-3 over it).
/// Every repetition below is of one named rule, so it costs only its count.
const GRAMMAR_REPEATS: usize = 2000;

/// `rule` repeated up to `most` times, or any number of times where `most` is past what llama.cpp takes: then the
/// room to answer bounds it.
fn up_to(rule: &str, most: usize) -> String {
    if most < GRAMMAR_REPEATS { format!("{rule}{{0,{most}}}") } else { format!("{rule}*") }
}

/// The ids as one GBNF expression, a tree of their characters rather than a flat list (`"n" ("1" ("2" | "3")? |
/// "2")`), so the model choosing an id keeps a few grammar stacks alive rather than one per id.
fn id_tree(ids: &[&str]) -> String {
    let mut firsts: Vec<char> = vec![];
    for c in ids.iter().filter_map(|id| id.chars().next()) {
        if !firsts.contains(&c) {
            firsts.push(c);
        }
    }
    let literal = |c: char| match c {
        '"' => "\"\\\"\"".to_string(),
        '\\' => "\"\\\\\"".to_string(),
        c => format!("\"{c}\""),
    };
    firsts
        .into_iter()
        .map(|c| {
            let rests: Vec<&str> = ids.iter().filter_map(|id| id.strip_prefix(c)).collect();
            let ends = rests.contains(&"");
            let longer: Vec<&str> = rests.into_iter().filter(|rest| !rest.is_empty()).collect();
            if longer.is_empty() {
                literal(c)
            } else {
                format!("{} ({}){}", literal(c), id_tree(&longer), if ends { "?" } else { "" })
            }
        })
        .collect::<Vec<_>>()
        .join(" | ")
}

/// The form of a local rewrite: every line names a note on the board by its id, a topic line only a topic or a new
/// heading of at most six words in quotes, with notes merged into it and a status from [`SETTINGS`] after it. Every
/// repetition is of a named rule and bounded by the board, so a model that falls into repeating itself stops at a
/// board's worth of lines rather than at the end of its room, and llama.cpp takes it ([`GRAMMAR_REPEATS`]).
fn id_grammar(graph: &Graph) -> String {
    let topics: Vec<&str> = graph.nodes.iter().filter(|n| n.kind == Kind::Topic).map(|n| n.id.as_str()).collect();
    let ids: Vec<&str> = graph.nodes.iter().map(|n| n.id.as_str()).collect();
    let most_details = graph.nodes.iter().map(|n| graph.nodes.iter().filter(|m| m.parent.as_deref() == Some(n.id.as_str())).count()).max().unwrap_or(0);
    let heading = if topics.is_empty() { "title" } else { "(topicid | title)" };
    let settings = SETTINGS.iter().map(|(word, _)| format!("\"{word}\"")).collect::<Vec<_>>().join(" | ");
    let mut grammar = format!(
        r#"
root ::= topic {more_topics} "\n"?
next-topic ::= "\n" "\n"? topic
topic ::= "T " {heading} {points}
point ::= "\n  " ("L " | "Q ") note {details}
detail ::= "\n    " ("K " | "L " | "Q ") note
note ::= id {merges} (" " setting)?
merge ::= " +" id
setting ::= {settings}
title ::= "\"" word (" " word){{0,{more_words}}} "\""
word ::= [^ "\r\n]{{1,{HEADING_WORD}}}
id ::= {ids}
"#,
        more_topics = up_to("next-topic", (topics.len() * 2).max(LEAST_TOPICS) - 1),
        points = up_to("point", graph.nodes.len()),
        details = up_to("detail", most_details.max(LEAST_DETAILS)),
        merges = up_to("merge", MERGED),
        more_words = HEADING_WORDS - 1,
        ids = id_tree(&ids),
    );
    if !topics.is_empty() {
        grammar.push_str(&format!("topicid ::= {}\n", id_tree(&topics)));
    }
    grammar
}

/// A local rewrite's lines. A line naming no note on the board, or a topic line naming a note that is no topic, is
/// left out, as is a merge naming none. Words after an id, as a model writing without the grammar can echo from the
/// board, are not read: the note keeps its own.
pub fn parse_picks(text: &str, graph: &Graph) -> Vec<Pick> {
    let known = |id: &str| graph.nodes.iter().find(|n| n.id == id);
    let mut picks = vec![];
    for raw in text.lines() {
        let raw = raw.replace(['\t', '\u{3000}'], "  ");
        let indent = raw.chars().take_while(|c| *c == ' ').count();
        let rest = raw.trim().trim_start_matches(['-', '*', '•']).trim_start();
        let Some((tag, rest)) = rest.split_once(' ') else { continue };
        let kind = match tag {
            "T" => Kind::Topic,
            "L" => Kind::Item,
            "K" => Kind::Note,
            "Q" => Kind::Question,
            _ => continue,
        };
        let rest = rest.trim();
        if kind == Kind::Topic {
            if let Some((title, _)) = rest.strip_prefix(['"', '“']).and_then(|r| r.split_once(['"', '”'])) {
                let title: Vec<&str> = title.split_whitespace().take(HEADING_WORDS).collect();
                let title: String = title.join(" ").chars().take(HEADING_WORDS * HEADING_WORD).collect();
                if !title.is_empty() {
                    picks.push(Pick { depth: 0, kind, id: None, title: Some(title), merged: vec![], setting: None });
                }
                continue;
            }
        }
        let mut words = rest.split_whitespace();
        let Some(node) = words.next().and_then(known) else { continue };
        if kind == Kind::Topic && node.kind != Kind::Topic {
            continue;
        }
        let mut merged = vec![];
        let mut setting = None;
        let mut in_form = true;
        for word in words {
            if let Some(other) = word.strip_prefix('+') {
                // A merge naming no note on the board merges nothing.
                if let Some(other) = known(other).filter(|other| other.id != node.id && !merged.contains(&other.id)) {
                    merged.push(other.id.clone());
                }
            } else if let Some((_, found)) = SETTINGS.iter().find(|(name, _)| *name == word) {
                setting = Some(*found);
            } else {
                in_form = false;
            }
        }
        if !in_form {
            merged.clear();
            setting = None;
        }
        picks.push(Pick { depth: indent / 2, kind, id: Some(node.id.clone()), title: None, merged, setting });
    }
    picks
}

/// The board a local rewrite arranged: every note it kept is the node it was, under its id, with its words, who
/// raised it, its marks and its ink, word for word; only where it stands, its kind and its status change. A note
/// merged into another leaves its words as an alias of that one, and its marks, speaker and decision where that one
/// has none. A new heading is the only new node. A note the rewrite left out, and did not merge into another, stays
/// where it was: a local rewrite moves, merges and marks notes, and never drops one.
pub fn arrange(old: &Graph, picks: &[Pick], english: bool) -> Result<Graph> {
    if !picks.iter().any(|p| p.kind == Kind::Topic) {
        bail!("the outline has no topic");
    }
    let find = |id: &str| old.nodes.iter().find(|n| n.id == id);
    let mut graph = old.clone();
    graph.nodes.clear();
    graph.groups.clear();
    let mut used: HashSet<String> = HashSet::new();
    // Each note merged away, with the note it was merged into.
    let mut into: Vec<(String, String)> = vec![];
    let mut stack: Vec<String> = vec![];
    for pick in picks {
        let depth = if pick.kind == Kind::Topic { 0 } else { pick.depth.clamp(1, stack.len().max(1)) };
        stack.truncate(depth);
        let parent = stack.last().cloned();
        if pick.kind != Kind::Topic && parent.is_none() {
            continue;
        }
        // A heading that is an old topic's title word for word is that topic.
        let id = pick.id.clone().or_else(|| {
            let title = pick.title.as_deref().map(normal)?;
            old.nodes.iter().find(|n| n.kind == Kind::Topic && !used.contains(&n.id) && normal(&n.label) == title).map(|n| n.id.clone())
        });
        let data = match id.as_deref().and_then(find) {
            Some(node) => {
                if used.contains(&node.id) {
                    continue;
                }
                let mut data: NodeData = (**node).clone();
                data.kind = pick.kind;
                data.parent = parent;
                data.group = None;
                let merged: Vec<&Node> = pick.merged.iter().filter(|other| !used.contains(*other) && **other != node.id).filter_map(|id| find(id)).collect();
                for other in merged {
                    for alias in std::iter::once(&other.label).chain(&other.aliases) {
                        if *alias != data.label && !data.aliases.contains(alias) {
                            data.aliases.push(alias.clone());
                        }
                    }
                    for mark in &other.marks {
                        if !data.marks.contains(mark) {
                            data.marks.push(mark.clone());
                        }
                    }
                    if let Some(by) = other.extra.get("by").filter(|_| !data.extra.contains_key("by")) {
                        data.extra.insert("by".into(), by.clone());
                    }
                    if decided(other) && !decided(&data) {
                        set_status(&mut data.extra, status_of_node(other).and_then(|s| alcyo_board::graph::STATUSES.into_iter().find(|known| *known == s)));
                    }
                    used.insert(other.id.clone());
                    into.push((other.id.clone(), node.id.clone()));
                }
                if data.kind != Kind::Topic {
                    let settled = decided(&data);
                    match pick.setting {
                        Some(Setting::Decided) => set_status(&mut data.extra, Some(if english { "Decided" } else { "结论" })),
                        Some(Setting::Action) => set_status(&mut data.extra, Some(if english { "Action" } else { "待办" })),
                        Some(Setting::Open) if !settled => {
                            set_status(&mut data.extra, None);
                            data.kind = Kind::Question;
                        }
                        _ => {}
                    }
                    if matches!(pick.setting, Some(Setting::Decided | Setting::Action)) && data.kind == Kind::Question {
                        data.kind = Kind::Item;
                    }
                    // A decision is not turned back into a question by the line it is written on.
                    if settled && data.kind == Kind::Question && node.kind != Kind::Question {
                        data.kind = node.kind;
                    }
                }
                data
            }
            None => {
                let Some(title) = pick.title.clone().filter(|_| pick.kind == Kind::Topic) else { continue };
                let id = format!("n{}", graph.next_node);
                graph.next_node += 1;
                NodeData { id, label: title, aliases: vec![], kind: Kind::Topic, parent: None, group: None, marks: vec![], icon: None, ink: "ink".into(), extra: Map::new() }
            }
        };
        used.insert(data.id.clone());
        stack.push(data.id.clone());
        graph.nodes.push(Node::new(data));
    }

    // A note left out stays: a small model writing out a long board stops early, or starts the board over and comes
    // back to ids it already wrote, and either way it never meant to drop what it did not reach (#400: 31 of 595
    // Qwen3-4B rewrites thrown away as "too few to trust" or cut off, each one a loop). It keeps its place among the
    // notes beside it, under the nearest note above it still on the board, or the one that was merged into it.
    let follow = |id: &str| into.iter().find(|(from, _)| from == id).map_or_else(|| id.to_string(), |(_, to)| to.clone());
    let depth = |node: &Node| {
        let (mut depth, mut at) = (0, node.parent.clone());
        while let Some(id) = at.filter(|_| depth < old.nodes.len()) {
            depth += 1;
            at = find(&id).and_then(|n| n.parent.clone());
        }
        depth
    };
    // Shallowest first, so a note's branch is back before it.
    let mut left: Vec<&Node> = old.nodes.iter().filter(|n| !used.contains(&n.id)).collect();
    left.sort_by_key(|n| depth(n));
    for node in left {
        let mut at = node.parent.clone();
        for _ in 0..old.nodes.len() {
            let Some(id) = at.as_deref() else { break };
            let id = follow(id);
            if used.contains(&id) {
                at = Some(id);
                break;
            }
            at = find(&id).and_then(|n| n.parent.clone());
        }
        let mut kept = node.clone();
        kept.parent = at.filter(|id| used.contains(id));
        if node.parent.is_some() && kept.parent.is_none() && node.kind != Kind::Node {
            // Its whole branch was merged away or moved: it stands as a topic of its own rather than float loose.
            kept.kind = Kind::Topic;
        }
        if kept.parent != node.parent {
            kept.group = None;
        }
        // After the last note before it on the old board that stands beside it now; else before its first new neighbour,
        // else just after its parent.
        let earlier = old.nodes.iter().position(|n| n.id == node.id).unwrap_or(0);
        let before = old.nodes[..earlier].iter().rev().find_map(|n| graph.nodes.iter().position(|m| m.id == n.id && m.parent == kept.parent));
        let at = before
            .map(|i| i + 1)
            .or_else(|| graph.nodes.iter().position(|m| m.parent == kept.parent))
            .or_else(|| kept.parent.as_ref().and_then(|p| graph.nodes.iter().position(|m| &m.id == p)).map(|i| i + 1))
            .unwrap_or(graph.nodes.len());
        used.insert(kept.id.clone());
        graph.nodes.insert(at, kept);
    }

    // Links follow a note merged away to the note it was merged into.
    let follow = |id: &String| follow(id);
    let mut edges = old.edges.clone();
    edges.clear();
    for edge in &old.edges {
        let mut edge = edge.clone();
        edge.from = follow(&edge.from);
        edge.to = follow(&edge.to);
        let twice = edges.iter().any(|e| e.from == edge.from && e.to == edge.to);
        if edge.from != edge.to && used.contains(&edge.from) && used.contains(&edge.to) && !twice {
            edges.push(edge);
        }
    }
    graph.edges = edges;
    Ok(graph)
}

/// The instructions for a local rewrite: arrange the notes, with a line on how this kind of meeting is grouped.
fn arrange_instructions(style: Style, english: bool) -> String {
    let own = match (style, english) {
        (Style::Discussion, true) => "\nThis part argues and decides: put each topic's options together, and mark a note decided only where the room agreed on it.",
        (Style::Discussion, false) => "\n这段会在讨论、做决定：把一个议题的各个方案放在一起；只有大家认可了的才标 decided。",
        (Style::Assignment, true) => "\nThis part divides work: group the tasks by person or by step, and mark a task with an owner action.",
        (Style::Assignment, false) => "\n这段会在分工：按人或按步骤分组，有负责人的任务标 action。",
        (Style::General, true) => "\nKeep the board's own grouping where it makes sense.",
        (Style::General, false) => "\n白板上已有的分组合理的就保留。",
    };
    format!("{}{own}", ARRANGE[usize::from(english)])
}

/// The most tokens a line of an arrangement takes: an indent, a tag, an id and a status come to about seven in
/// Qwen3's tokenizer, which writes each digit on its own (6.6 a line over 595 rewrites of v5b, #400).
const LINE_TOKENS: u64 = 9;
/// The most tokens a new heading takes, quotes and six words.
const HEADING_TOKENS: u64 = 16;
/// The room a local model thinks in before it answers.
const THINKING_ROOM: u64 = 2048;

/// The room for a local rewrite's answer: a line for every note on the board, and headings. It always fits a whole
/// board, and little more: a small model that starts the board over when it is done (4 of 11 v5b boards replayed,
/// #400) stops soon after, and what it wrote before that is kept ([`whole_lines`]).
fn answer_room(graph: &Graph) -> u64 {
    64 + graph.nodes.len() as u64 * LINE_TOKENS + LEAST_TOPICS as u64 * HEADING_TOKENS
}

/// How much of the discussion goes to a local model with `board`, earliest lines dropped first, so the board, the
/// instructions and `room` fit its context window, and how much room that leaves. `None` when even the fewest lines
/// leave too little: the board is arranged in parts ([`in_parts`]). All of it when the server cannot say: a refusal
/// for length shortens it then ([`ask_local`]).
fn heard_that_fits<'a>(provider: &Provider, board: &str, history: &'a [Utterance], english: bool, instructions: &str, room: u64) -> Option<(&'a [Utterance], Option<u64>)> {
    let mut heard = &history[history.len().saturating_sub(HISTORY_LINES)..];
    loop {
        let Some((window, used)) = provider.room_for(&asking(board, heard, english, instructions)) else { return Some((heard, None)) };
        let free = window.saturating_sub(used + 64);
        if free >= room {
            return Some((heard, Some(free)));
        }
        if heard.len() <= LOCAL_FEWEST_LINES {
            return None;
        }
        let drop = (heard.len() / 4).max(1).min(heard.len() - LOCAL_FEWEST_LINES);
        heard = &heard[drop..];
    }
}

/// The board in two, between its topics, each half with about as many notes. `None` for a board of one topic.
fn halves(graph: &Graph) -> Option<(Graph, Graph)> {
    let on_board = |id: &str| graph.nodes.iter().any(|n| n.id == id);
    let root_of = |node: &NodeData| {
        let mut at = node.id.clone();
        for _ in 0..graph.nodes.len() {
            match graph.nodes.iter().find(|n| n.id == at).and_then(|n| n.parent.clone()).filter(|p| on_board(p)) {
                Some(parent) => at = parent,
                None => break,
            }
        }
        at
    };
    let roots: Vec<String> = graph.nodes.iter().filter(|n| !n.parent.as_deref().is_some_and(on_board)).map(|n| n.id.clone()).collect();
    if roots.len() < 2 {
        return None;
    }
    let under: Vec<(String, String)> = graph.nodes.iter().map(|n| (n.id.clone(), root_of(n))).collect();
    let mut first: HashSet<&str> = HashSet::new();
    let mut count = 0;
    for root in &roots[..roots.len() - 1] {
        if !first.is_empty() && count * 2 >= graph.nodes.len() {
            break;
        }
        first.insert(root);
        count += under.iter().filter(|(_, r)| r == root).count();
    }
    let part = |in_first: bool| {
        let mut part = graph.clone();
        let kept: HashSet<&str> = under.iter().filter(|(_, root)| first.contains(root.as_str()) == in_first).map(|(id, _)| id.as_str()).collect();
        part.nodes.retain(|n| kept.contains(n.id.as_str()));
        part.edges.retain(|e| kept.contains(e.from.as_str()) && kept.contains(e.to.as_str()));
        part
    };
    Some((part(true), part(false)))
}

/// The parts of the board a local model arranges one at a time, each with the discussion that fits beside it: the
/// whole board when it fits its context window with room to answer, else its halves, topic by topic. A single topic
/// too big for the window is left as it is.
fn in_parts<'a>(provider: &Provider, graph: &Graph, history: &'a [Utterance], english: bool, instructions: &str, think: bool) -> Vec<(Graph, &'a [Utterance], Option<u64>)> {
    let room = answer_room(graph) + if think { THINKING_ROOM } else { 0 };
    if let Some((heard, free)) = heard_that_fits(provider, &id_outline(graph), history, english, instructions, room) {
        return vec![(graph.clone(), heard, free)];
    }
    let Some((first, second)) = halves(graph) else { return vec![] };
    let mut parts = in_parts(provider, &first, history, english, instructions, think);
    parts.extend(in_parts(provider, &second, history, english, instructions, think));
    parts
}

/// A reply cut off for room, down to its last whole line: an arrangement is read line by line, and a note it did not
/// reach stays where it was, so the lines written are as good as a whole outline. A last line cut in two could name
/// another note (`n1` of `n12`), so it goes.
fn whole_lines(reply: &mut Value) {
    if reply["choices"][0]["finish_reason"].as_str() != Some("length") {
        return;
    }
    if let Some(text) = reply["choices"][0]["message"]["content"].as_str() {
        let whole = text.rfind('\n').map_or("", |end| &text[..end]).to_string();
        reply["choices"][0]["message"]["content"] = json!(whole);
        reply["choices"][0]["finish_reason"] = json!("stop");
    }
}

/// A local model, within its context window, which is far smaller than a service's, given the discussion that fits
/// ([`in_parts`]). It thinks first when `think`, in what room the window leaves (`free`), and if its thinking runs
/// out of room or comes to nothing, it is asked again without, as it is when thinking fails or runs past its time.
/// A request the server still turns away for its length is tried once more with half the discussion. An answer
/// written without thinking is held to `grammar`, in [`answer_room`], and kept to its whole lines if cut off; whether
/// the reply was held to the grammar is returned beside it.
fn ask_local(provider: &Provider, graph: &Graph, heard: &[Utterance], free: Option<u64>, english: bool, instructions: &str, think: bool, grammar: &str) -> Result<(Value, bool)> {
    let board = id_outline(graph);
    let mut heard = heard;
    let message_for = |heard: &[Utterance]| asking(&board, heard, english, instructions);
    let ask = |heard: &[Utterance], think: bool| {
        // A grammar cannot be held to while the model thinks, so only an answer written straight away is.
        let grammar = (!think).then_some(grammar);
        let room = if think { free.unwrap_or(LOCAL_ROOM).min(LOCAL_ROOM) } else { answer_room(graph) };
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
    if !thought {
        whole_lines(&mut reply);
    }
    if cut_off(&reply) {
        bail!("the outline was cut off, so the board is left as it was");
    }
    Ok((reply, !thought))
}

/// A local reply, asked once more if `has_topic` finds no topic in it: a small model thinking first, so not under the
/// grammar, can write the board's notation back (`n42 [话题] Product design | n98 …`), or begin with a bare topic
/// name, and an outline without a topic is thrown away (7 of 275 Qwen3-4B rewrites in 22 AMI meetings, #387). The
/// second time it is asked without thinking, so under the grammar. A reply already written under it is not asked
/// again: at temperature 0 it would only come back the same. `ask` takes whether to think, and gives the reply with
/// whether the grammar held it.
fn with_a_topic(mut ask: impl FnMut(bool) -> Result<(Value, bool)>, think: bool, has_topic: impl Fn(&str) -> bool) -> Result<Value> {
    let (reply, constrained) = ask(think)?;
    if constrained || crate::message(&reply).is_ok_and(|text| has_topic(crate::strip_thinking(text))) {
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
///
/// A service writes the board again in its own words ([`rebuild`]). A local model only arranges the notes already
/// on it, by id ([`arrange`]): a 4B model retyping a board mixed up numbers, owners and options however it was told
/// not to, three times as many wrong lines as the board drawn line by line (#387).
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
    let instructions = system.map_or_else(
        || {
            let style = style.unwrap_or(Style::General);
            if local { arrange_instructions(style, english) } else { style.system(english) }
        },
        str::to_string,
    );
    // What each reply came to: thinking, and tokens in, out and spent thinking.
    let mut spent = (String::new(), 0, 0, 0);
    let mut count = |reply: &Value| {
        if let Some(thinking) = crate::reasoning(reply).filter(|t| !t.is_empty()) {
            spent.0.push_str(thinking);
        }
        spent.1 += reply["usage"]["prompt_tokens"].as_u64().unwrap_or(0);
        spent.2 += reply["usage"]["completion_tokens"].as_u64().unwrap_or(0);
        spent.3 += reply["usage"]["completion_tokens_details"]["reasoning_tokens"].as_u64().unwrap_or(0);
    };
    let (outline, rebuilt) = if local {
        let think = effort != "none";
        let parts = in_parts(provider, graph, history, english, &instructions, think);
        if parts.is_empty() {
            bail!("even one topic of the board does not fit the local model's context, so the board is left as it was");
        }
        let mut picks = vec![];
        let mut outlines = vec![];
        for (part, heard, free) in &parts {
            let grammar = id_grammar(part);
            let has_topic = |text: &str| parse_picks(text, part).iter().any(|pick| pick.kind == Kind::Topic);
            let reply = with_a_topic(|think| ask_local(provider, part, heard, *free, english, &instructions, think, &grammar), think, has_topic)?;
            count(&reply);
            let outline = crate::strip_thinking(crate::message(&reply)?).to_string();
            picks.extend(parse_picks(&outline, part));
            outlines.push(outline);
        }
        let outline = outlines.join("\n\n");
        let rebuilt = arrange(graph, &picks, english);
        (outline, rebuilt)
    } else {
        let reply = ask_remote(provider, &messages(graph, history, english, &instructions), effort)?;
        count(&reply);
        let outline = crate::strip_thinking(crate::message(&reply)?).to_string();
        let rebuilt = rebuild(graph, &parse(&outline));
        (outline, rebuilt)
    };
    let rebuilt = rebuilt.map_err(|e| {
        let head: String = outline.lines().take(6).collect::<Vec<_>>().join(" | ");
        anyhow::anyhow!("{e}; the reply began: {}", head.chars().take(300).collect::<String>())
    })?;
    if !kept_enough(graph, &rebuilt) {
        bail!("the outline kept {} of the board's {} nodes, too few to trust, so the board is left as it was", rebuilt.nodes.len(), graph.nodes.len());
    }
    let (thinking, tokens_in, tokens_out, reasoning_tokens) = spent;
    Ok(Some(Consolidated {
        graph: put_back(whole, rebuilt),
        outline,
        thinking,
        ms: started.elapsed().as_millis(),
        tokens_in,
        tokens_out,
        reasoning_tokens,
        style,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use alcyo_board::graph::{parse_ops, shown_label};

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
        let lines = parse("T 发布\n  L 待办：小宁周五发公告 [圈出] @B\n  L 事实：微信通知 [划掉]\n  L 备选：线下展会 @C\n  Q 谁发公告？");
        assert_eq!((lines[1].label.as_str(), lines[1].status), ("小宁周五发公告", Some("待办")));
        let board = rebuild(&old, &lines).unwrap();
        let notice = board.nodes.iter().find(|n| n.label == "小宁周五发公告").expect("the action keeps its words");
        assert_eq!((notice.id.as_str(), notice.ink.as_str(), notice.marks.clone()), ("n2", "pen-blue", vec!["圈出".to_string()]), "the same node, with its ink and marks");
        assert_eq!(alcyo_board::speakers::by_of_node(notice), Some("A"), "the model's tag does not replace who raised it");
        assert_eq!(shown_label(notice), "小宁周五发公告", "a plain action shows no status");
        let wechat = board.nodes.iter().find(|n| n.label == "微信通知").unwrap();
        assert_eq!((wechat.id.as_str(), wechat.marks.clone()), ("n3", vec!["划掉".to_string()]));
        let fair = board.nodes.iter().find(|n| n.label == "线下展会").expect("matched by its words, the old status in front of its label aside");
        assert_eq!((fair.id.as_str(), shown_label(fair).as_ref()), ("n4", "备选：线下展会"));
        assert!(board.describe().contains("线下展会（又称 备选：线下展会，备选）"), "{}", board.describe());
    }

    #[test]
    fn the_models_speaker_tag_only_fills_a_gap() {
        let mut old = Graph::default();
        old.apply(&parse_ops("T 「渠道」\nL n1 「电商」\nL n1 「地推」"));
        old.nodes[1].extra.insert("by".into(), json!("A"));
        let board = rebuild(&old, &parse("T 渠道\n  L 电商 @C\n  L 地推 @C")).unwrap();
        assert_eq!(alcyo_board::speakers::by_of_node(&board.nodes[1]), Some("A"));
        assert_eq!(alcyo_board::speakers::by_of_node(&board.nodes[2]), Some("C"));
    }

    /// The board of ES2004d as a small model echoed it back: its own notation, one line, no outline.
    fn product_board() -> Graph {
        let mut board = Graph::default();
        board.apply(&parse_ops("T 「Product design」\nL n1 「Plastic body」\nK n2 「Cheaper」\nT 「Budget」\nL n4 「Twelve fifty a unit」"));
        board.nodes[1].marks = vec!["圈出".into()];
        board
    }

    fn picks_have_a_topic(board: &Graph) -> impl Fn(&str) -> bool + '_ {
        |text: &str| parse_picks(text, board).iter().any(|pick| pick.kind == Kind::Topic)
    }

    #[test]
    fn a_reply_that_echoes_the_board_has_no_topic_and_leaves_the_board_as_it_was() {
        let board = product_board();
        let described = board.describe();
        assert!(described.contains("[话题] Product design"), "{described}");
        let echoed = described.lines().collect::<Vec<_>>().join(" | ");
        for reply in [described.as_str(), echoed.as_str(), "Product design\n  L n2\n  L n3"] {
            assert!(!picks_have_a_topic(&board)(reply), "{reply}");
            assert!(arrange(&board, &parse_picks(reply, &board), true).unwrap_err().to_string().contains("no topic"), "{reply}");
        }
    }

    #[test]
    fn a_local_reply_with_no_topic_is_asked_again_under_the_grammar() {
        let board = product_board();
        let reply = |text: &str| json!({ "choices": [{ "message": { "content": text } }] });
        let echoed = board.describe().lines().collect::<Vec<_>>().join(" | ");
        let outline = "T n1\n  L n2\n    K n3\nT n4\n  L n5";
        // Thought first, unconstrained, and echoed the board: asked once more without thinking, so under the grammar.
        let mut asked = vec![];
        let got = with_a_topic(|think| {
            asked.push(think);
            Ok(if think { (reply(&echoed), false) } else { (reply(outline), true) })
        }, true, picks_have_a_topic(&board)).unwrap();
        assert_eq!(asked, [true, false]);
        let arranged = arrange(&board, &parse_picks(crate::message(&got).unwrap(), &board), true).unwrap();
        assert_eq!(arranged.nodes.iter().filter(|n| n.kind == Kind::Topic).count(), 2);
        // An outline with a topic is not asked again.
        let mut asked = 0;
        with_a_topic(|_| { asked += 1; Ok((reply(outline), false)) }, true, picks_have_a_topic(&board)).unwrap();
        assert_eq!(asked, 1);
        // Nor is a reply already under the grammar: at temperature 0 it would come back the same.
        let mut asked = 0;
        with_a_topic(|_| { asked += 1; Ok((reply("T n9"), true)) }, false, picks_have_a_topic(&board)).unwrap();
        assert_eq!(asked, 1);
        // Asked again and still no topic: given up, so the board is left as it was.
        let got = with_a_topic(|_| Ok((reply(&echoed), false)), true, picks_have_a_topic(&board)).unwrap();
        assert!(arrange(&board, &parse_picks(crate::message(&got).unwrap(), &board), true).is_err());
    }

    /// A board as a remote-control meeting drew it, where a model retyping it gave the speaker's remote's price to
    /// the home station (#387).
    fn prices_board() -> Graph {
        let mut board = Graph::default();
        board.apply(&parse_ops(concat!(
            "T 「Costs」\n",
            "L n1 「Remote costs 4 euro」\n",
            "L n1 「Home station 20 cents」\n",
            "L n1 「Volume on top」\n",
            "L n1 「Um, right」\n",
            "L n1 「The remote is four euros」\n",
            "T 「Design」\n",
            "L n7 「Rubber case」\n",
            "K n8 「Feels soft」",
        )));
        board.nodes[1].extra.insert("by".into(), json!("C"));
        board.nodes[1].ink = "pen-blue".into();
        board.nodes[3].marks = vec!["圈出".into()];
        board
    }

    #[test]
    fn an_arrangement_keeps_every_point_word_for_word() {
        let old = prices_board();
        let shown = id_outline(&old);
        assert!(shown.starts_with("T n1 Costs\n  L n2 Remote costs 4 euro @C\n"), "{shown}");
        assert!(shown.contains("  L n4 Volume on top [圈出]\n") && shown.contains("    K n9 Feels soft"), "{shown}");
        // Regrouped under a new heading, a remark left out, a duplicate merged, a detail moved and a decision set.
        let reply = "T \"Remote and station\"\n  L n2 +n6 decided\n  L n3\nT n1\n  L n4\n    K n9\nT n7\n  L n8";
        let new = arrange(&old, &parse_picks(reply, &old), true).unwrap();
        let before: HashSet<&str> = old.nodes.iter().map(|n| n.label.as_str()).collect();
        for node in new.nodes.iter().filter(|n| n.kind != Kind::Topic) {
            assert!(before.contains(node.label.as_str()), "{} is not on the old board", node.label);
            let was = old.nodes.iter().find(|n| n.id == node.id).expect("an old node, under its id");
            assert_eq!((&was.label, &was.ink, &was.marks, was.extra.get("by")), (&node.label, &node.ink, &node.marks, node.extra.get("by")));
        }
        let labels: Vec<&str> = new.nodes.iter().map(|n| n.label.as_str()).collect();
        assert_eq!(labels, ["Remote and station", "Remote costs 4 euro", "Home station 20 cents", "Costs", "Volume on top", "Um, right", "Feels soft", "Design", "Rubber case"]);
        let heading = &new.nodes[0];
        assert_eq!((heading.kind, heading.id.as_str()), (Kind::Topic, format!("n{}", old.next_node).as_str()));
        assert_eq!(new.nodes[1].parent.as_deref(), Some(heading.id.as_str()));
        assert_eq!(shown_label(&new.nodes[1]), "Decided: Remote costs 4 euro");
        assert_eq!((new.nodes[6].kind, new.nodes[6].parent.as_deref()), (Kind::Note, Some("n4")), "the detail moved under another point");
        assert_eq!(new.nodes[5].parent.as_deref(), Some("n1"), "left out, so it stays where it was, after the note it followed");
        // A heading that is an old topic's title is that topic.
        let new = arrange(&old, &parse_picks("T \"Costs\"\n  L n2", &old), true).unwrap();
        assert_eq!(new.nodes[0].id, "n1");
    }

    #[test]
    fn an_id_not_on_the_board_is_left_out() {
        let old = prices_board();
        let picks = parse_picks("T n2\nT n99\nT n1\n  L n99\n  L n4 +n77 decided\n  L n3 Home station 4 euro decided\n  X n5\n  L n4", &old);
        // A point is no topic; n99 and n77 are on no board; words after an id are not read, nor the status beside them.
        assert_eq!(picks.iter().map(|p| (p.kind, p.id.as_deref(), p.merged.len(), p.setting)).collect::<Vec<_>>(), [
            (Kind::Topic, Some("n1"), 0, None),
            (Kind::Item, Some("n4"), 0, Some(Setting::Decided)),
            (Kind::Item, Some("n3"), 0, None),
            (Kind::Item, Some("n4"), 0, None),
        ]);
        let new = arrange(&old, &picks, true).unwrap();
        assert_eq!(new.nodes.iter().filter(|n| n.id == "n4").count(), 1, "an id used twice is kept once");
        assert_eq!(new.nodes.iter().find(|n| n.id == "n3").unwrap().label, "Home station 20 cents");
    }

    #[test]
    fn a_merge_keeps_one_label() {
        let mut old = prices_board();
        old.nodes[5].marks = vec!["星标".into()];
        old.nodes[5].extra.insert("by".into(), json!("D"));
        old.apply(&parse_ops("E n6 n3"));
        let new = arrange(&old, &parse_picks("T n1\n  L n2 +n6\n  L n3", &old), true).unwrap();
        let kept = new.nodes.iter().find(|n| n.id == "n2").unwrap();
        assert_eq!(kept.label, "Remote costs 4 euro");
        assert!(!new.nodes.iter().any(|n| n.label == "The remote is four euros"), "one label");
        assert_eq!(kept.aliases, ["The remote is four euros"], "the other's words stay findable");
        assert_eq!((kept.marks.clone(), kept.extra.get("by")), (vec!["星标".to_string()], Some(&json!("C"))), "its star comes along; its own speaker stays");
        assert_eq!(new.edges.iter().map(|e| (e.from.as_str(), e.to.as_str())).collect::<Vec<_>>(), [("n2", "n3")], "a link follows the merge");
    }

    #[test]
    fn a_note_left_out_stays_and_a_decision_goes_only_when_merged() {
        let mut old = Graph::default();
        old.apply(&parse_ops("T 「Design」\nL n1 「Kinetic battery」\nL n1 「Rubber case」\nK n3 「Agreed by all」\nL n1 「Ask marketing」\nT 「Costs」\nL n6 「Twelve fifty a unit」"));
        let set = |old: &mut Graph, label: &str, f: &dyn Fn(&mut NodeData)| f(old.nodes.iter_mut().find(|n| n.label == label).unwrap());
        set(&mut old, "Kinetic battery", &|n| { n.extra.insert("status".into(), json!("Decided")); n.extra.insert("by".into(), json!("C")); });
        set(&mut old, "Agreed by all", &|n| n.marks = vec!["星标".into()]);
        set(&mut old, "Twelve fifty a unit", &|n| { n.extra.insert("status".into(), json!("Action")); });
        // The rewrite left out the decision, a point with its starred detail, and the action.
        let new = arrange(&old, &parse_picks("T n1\n  L n5\nT n6", &old), true).unwrap();
        let find = |label: &str| new.nodes.iter().find(|n| n.label == label).unwrap_or_else(|| panic!("{label} was dropped"));
        assert_eq!((find("Kinetic battery").parent.as_deref(), shown_label(find("Kinetic battery")).as_ref()), (Some("n1"), "Decided: Kinetic battery"));
        assert_eq!(find("Agreed by all").parent.as_deref(), Some("n3"), "under its own point, which stayed too");
        assert_eq!(find("Twelve fifty a unit").parent.as_deref(), Some("n6"));
        let order: Vec<&str> = new.nodes.iter().map(|n| n.label.as_str()).collect();
        assert_eq!(order, ["Design", "Kinetic battery", "Rubber case", "Agreed by all", "Ask marketing", "Costs", "Twelve fifty a unit"], "each in its old place");
        assert_eq!(new.nodes.len(), old.nodes.len(), "an undecided point stays too");
        // Merged into a duplicate, it may go: its status comes along.
        let new = arrange(&old, &parse_picks("T n1\n  L n3 +n2\n  L n5\nT n6\n  L n7", &old), true).unwrap();
        assert!(!new.nodes.iter().any(|n| n.label == "Kinetic battery"));
        assert_eq!(shown_label(new.nodes.iter().find(|n| n.id == "n3").unwrap()), "Decided: Rubber case");
        // Nor is a decision made a question again.
        let new = arrange(&old, &parse_picks("T n1\n  L n2 open\n  Q n4\nT n6\n  L n7", &old), true).unwrap();
        let battery = new.nodes.iter().find(|n| n.id == "n2").unwrap();
        assert_eq!((battery.kind, status_of_node(battery)), (Kind::Item, Some("Decided")));
        assert_eq!(new.nodes.iter().find(|n| n.id == "n4").unwrap().kind, Kind::Note, "a starred note stays a note");
        let new = arrange(&old, &parse_picks("T n1\n  L n5 open\nT n6\n  L n7", &old), true).unwrap();
        assert_eq!(new.nodes.iter().find(|n| n.id == "n5").unwrap().kind, Kind::Question, "an undecided one may be");
    }

    #[test]
    fn a_formula_survives_an_arrangement() {
        let mut old = Graph::default();
        old.apply(&parse_ops("T 「Budget」\nL n1 「Four remotes per pack」\nF n2 「11 ÷ 4 = 2.75」\nL n1 「Cost is too high」\nL n1 「Cost really is too high」"));
        let view = outline_view(&old);
        assert!(!id_outline(&view).contains("2.75"), "the model never sees it");
        let new = put_back(&old, arrange(&view, &parse_picks("T n1\n  L n4 +n5", &view), true).unwrap());
        let formula = new.nodes.iter().find(|n| n.kind == Kind::Formula).unwrap();
        assert_eq!((formula.label.as_str(), formula.parent.as_deref()), ("11 ÷ 4 = 2.75", Some("n2")), "its point was left out, so it stayed, and the formula with it");
        let new = put_back(&old, arrange(&view, &parse_picks("T n1\n  L n4 +n2", &view), true).unwrap());
        assert_eq!(new.nodes.iter().find(|n| n.kind == Kind::Formula).unwrap().parent.as_deref(), Some("n1"), "its point was merged away: under its topic");
        let new = put_back(&old, arrange(&view, &parse_picks("T n1\n  L n2\n  L n4", &view), true).unwrap());
        assert_eq!(new.nodes.iter().find(|n| n.kind == Kind::Formula).unwrap().parent.as_deref(), Some("n2"));
    }

    /// The strings an [`id_tree`] expression admits: literals, groups, `|` and `?`, which is all it writes.
    fn admitted(expr: &str) -> Vec<String> {
        fn alt(s: &[char], at: &mut usize) -> Vec<String> {
            let mut all = seq(s, at);
            while *at < s.len() && s[*at] == '|' {
                *at += 1;
                all.extend(seq(s, at));
            }
            all
        }
        fn seq(s: &[char], at: &mut usize) -> Vec<String> {
            let mut so_far = vec![String::new()];
            loop {
                while *at < s.len() && s[*at] == ' ' {
                    *at += 1;
                }
                if *at >= s.len() || matches!(s[*at], '|' | ')') {
                    return so_far;
                }
                let mut next = if s[*at] == '"' {
                    *at += 1;
                    let mut lit = String::new();
                    while s[*at] != '"' {
                        if s[*at] == '\\' {
                            *at += 1;
                        }
                        lit.push(s[*at]);
                        *at += 1;
                    }
                    *at += 1;
                    vec![lit]
                } else {
                    assert_eq!(s[*at], '(');
                    *at += 1;
                    let inner = alt(s, at);
                    assert_eq!(s[*at], ')');
                    *at += 1;
                    inner
                };
                if *at < s.len() && s[*at] == '?' {
                    *at += 1;
                    next.push(String::new());
                }
                so_far = so_far.iter().flat_map(|a| next.iter().map(move |b| format!("{a}{b}"))).collect();
            }
        }
        let chars: Vec<char> = expr.chars().collect();
        let mut at = 0;
        let mut all = alt(&chars, &mut at);
        assert_eq!(at, chars.len(), "{expr}");
        all.sort();
        all
    }

    /// llama.cpp's check on a grammar's repetitions, as llama-grammar.cpp does it while parsing (parse_sequence and
    /// handle_repetitions, b9870, the stricter of it and the app's alcyo-b11954-3): `X{m,n}` costs the symbols `X`
    /// made (1 for a literal, class or rule name; for a group, every symbol named or generated inside it, itself
    /// included), times `n`, else `m`, else 1, and is refused at 2000; a count over 2000 is refused outright. The
    /// largest cost, or why it would be refused.
    fn llama_repetition_cost(grammar: &str) -> Result<u64, String> {
        struct Parser<'a> {
            s: &'a [u8],
            at: usize,
            names: HashSet<String>,
            symbols: u64,
            worst: u64,
        }
        impl Parser<'_> {
            fn peek(&self) -> u8 {
                self.s.get(self.at).copied().unwrap_or(0)
            }
            fn space(&mut self, nested: bool) {
                loop {
                    match self.peek() {
                        b' ' | b'\t' => self.at += 1,
                        b'\r' | b'\n' if nested => self.at += 1,
                        b'#' => while !matches!(self.peek(), b'\n' | 0) { self.at += 1 },
                        _ => return,
                    }
                }
            }
            fn name(&mut self) -> String {
                let start = self.at;
                while self.peek().is_ascii_alphanumeric() || matches!(self.peek(), b'-' | b'_') {
                    self.at += 1;
                }
                String::from_utf8_lossy(&self.s[start..self.at]).into_owned()
            }
            fn symbol(&mut self, name: String) {
                if self.names.insert(name) {
                    self.symbols += 1;
                }
            }
            fn number(&mut self) -> Option<u64> {
                let start = self.at;
                while self.peek().is_ascii_digit() {
                    self.at += 1;
                }
                std::str::from_utf8(&self.s[start..self.at]).ok()?.parse().ok()
            }
            fn alternates(&mut self, nested: bool) -> Result<(), String> {
                self.sequence(nested)?;
                while self.peek() == b'|' {
                    self.at += 1;
                    self.space(true);
                    self.sequence(nested)?;
                }
                Ok(())
            }
            fn repeat(&mut self, made: &mut u64, min: u64, max: Option<u64>) -> Result<(), String> {
                if min > 2000 || max.is_some_and(|max| max > 2000) {
                    return Err(format!("{min}..{max:?} repetitions"));
                }
                let times = match max {
                    Some(max) if max > 0 => max,
                    _ if min > 0 => min,
                    _ => 1,
                };
                let cost = *made * times;
                self.worst = self.worst.max(cost);
                if cost >= 2000 {
                    return Err(format!("a repetition costing {made} x {times} rules"));
                }
                self.symbols += max.map_or(1, |max| max - min);
                *made = cost;
                Ok(())
            }
            fn sequence(&mut self, nested: bool) -> Result<(), String> {
                let mut made = 1;
                loop {
                    match self.peek() {
                        quote @ (b'"' | b'[') => {
                            let end = if quote == b'"' { b'"' } else { b']' };
                            self.at += 1;
                            while self.peek() != end {
                                if self.peek() == 0 {
                                    return Err("unterminated".into());
                                }
                                if self.peek() == b'\\' {
                                    self.at += 1;
                                }
                                self.at += 1;
                            }
                            self.at += 1;
                            made = 1;
                        }
                        b'(' => {
                            self.at += 1;
                            self.space(true);
                            let before = self.symbols;
                            self.symbols += 1;
                            self.alternates(true)?;
                            if self.peek() != b')' {
                                return Err(format!("expecting ')' at {}", self.at));
                            }
                            self.at += 1;
                            made = (self.symbols - before).max(1);
                        }
                        b'*' => { self.at += 1; self.repeat(&mut made, 0, None)?; }
                        b'+' => { self.at += 1; self.repeat(&mut made, 1, None)?; }
                        b'?' => { self.at += 1; self.repeat(&mut made, 0, Some(1))?; }
                        b'{' => {
                            self.at += 1;
                            let min = self.number().unwrap_or(0);
                            let max = if self.peek() == b',' {
                                self.at += 1;
                                self.number()
                            } else {
                                Some(min)
                            };
                            if self.peek() != b'}' {
                                return Err(format!("expecting '}}' at {}", self.at));
                            }
                            self.at += 1;
                            self.repeat(&mut made, min, max)?;
                        }
                        c if c.is_ascii_alphanumeric() || c == b'-' || c == b'_' => {
                            let name = self.name();
                            self.symbol(name);
                            made = 1;
                        }
                        _ => return Ok(()),
                    }
                    self.space(nested);
                }
            }
        }
        let mut p = Parser { s: grammar.as_bytes(), at: 0, names: HashSet::new(), symbols: 0, worst: 0 };
        loop {
            p.space(true);
            if p.peek() == 0 {
                return Ok(p.worst);
            }
            let name = p.name();
            if name.is_empty() {
                return Err(format!("expecting a rule name at {}", p.at));
            }
            p.symbol(name);
            p.space(false);
            if !p.s[p.at..].starts_with(b"::=") {
                return Err(format!("expecting ::= at {}", p.at));
            }
            p.at += 3;
            p.space(true);
            p.alternates(false)?;
            if !matches!(p.peek(), b'\n' | b'\r' | 0) {
                return Err(format!("expecting the end of a rule at {}", p.at));
            }
        }
    }

    /// A board as a long meeting draws it: `topics` topics sharing `nodes` nodes, a few of them notes under a point.
    fn big_board(topics: usize, nodes: usize) -> Graph {
        let mut board = Graph::default();
        let mut topic_ids = vec![];
        for t in 0..topics {
            board.apply(&parse_ops(&format!("T 「Topic {t}」")));
            topic_ids.push(board.nodes.last().unwrap().id.clone());
        }
        let mut last_point = None;
        for i in 0..nodes - topics {
            match (&last_point, i % 5 == 4) {
                (Some(point), true) => board.apply(&parse_ops(&format!("K {point} 「Detail {i}」"))),
                _ => {
                    board.apply(&parse_ops(&format!("L {} 「Point {i}」", topic_ids[i % topics])));
                    last_point = Some(board.nodes.last().unwrap().id.clone());
                }
            };
        }
        assert_eq!(board.nodes.len(), nodes);
        board
    }

    #[test]
    fn llama_cpp_takes_the_grammar_of_a_long_meetings_board() {
        // The grammar #400 first wrote, a repetition of a group inside a repetition: llama.cpp b9870 refused it for
        // 259 of 262 rewrites ("number of rules that are going to be repeated multiplied by the new repetition
        // exceeds sane defaults"). The check here says the same of it.
        let nested = r#"
root ::= topic ("\n" "\n"? topic){0,15} "\n"?
topic ::= "T " (topicid | title) ("\n  " ("L " | "Q ") note ("\n    " ("K " | "L " | "Q ") note){0,8}){0,154}
note ::= id (" +" id){0,4} (" " setting)?
"#;
        assert!(llama_repetition_cost(nested).is_err());
        for (topics, nodes) in [(2, 9), (12, 154), (30, 300), (60, 1200)] {
            let board = big_board(topics, nodes);
            let grammar = id_grammar(&board);
            let cost = llama_repetition_cost(&grammar).unwrap_or_else(|e| panic!("{topics} topics, {nodes} nodes: {e}\n{grammar}"));
            assert!(cost < GRAMMAR_REPEATS as u64, "{cost}");
            assert_eq!(admitted(grammar.lines().find_map(|l| l.strip_prefix("id ::= ")).unwrap()).len(), nodes);
        }
        // Past what llama.cpp counts, the room to answer bounds it instead.
        let board = big_board(10, 2100);
        let grammar = id_grammar(&board);
        assert!(grammar.contains("point*"), "{}", grammar.lines().take(5).collect::<Vec<_>>().join("\n"));
        assert!(llama_repetition_cost(&grammar).is_ok());
    }

    #[test]
    fn the_grammar_admits_only_ids_on_the_board() {
        let board = prices_board();
        let grammar = id_grammar(&board);
        let rule = |name: &str| grammar.lines().find_map(|line| line.strip_prefix(&format!("{name} ::= "))).unwrap_or_else(|| panic!("no {name}: {grammar}")).to_string();
        let mut ids: Vec<String> = board.nodes.iter().map(|n| n.id.clone()).collect();
        ids.sort();
        assert_eq!(admitted(&rule("id")), ids);
        assert_eq!(admitted(&rule("topicid")), ["n1", "n7"]);
        assert_eq!(admitted(&rule("setting")), ["action", "decided", "open"]);
        // A tree, not a list: one id a prefix of another, and an id with a quote in it.
        assert_eq!(id_tree(&["n1", "n12", "n13", "n2"]), r#""n" ("1" ("2" | "3")? | "2")"#);
        assert_eq!(admitted(&id_tree(&["n1", "n12", "n13", "n2", "a\"b"])), ["a\"b", "n1", "n12", "n13", "n2"]);
        // The only words it lets the model write are a heading's: six words at most, in quotes.
        assert_eq!(rule("title"), r#""\"" word (" " word){0,5} "\"""#);
        assert_eq!(rule("topic"), format!("\"T \" (topicid | title) point{{0,{}}}", board.nodes.len()), "every note may stand under one topic");
        assert_eq!(rule("note"), "id merge{0,4} (\" \" setting)?");
        assert_eq!(rule("root"), "topic next-topic{0,15} \"\\n\"?", "every topic may be written twice over");
        // An unbounded repetition lets a model at temperature 0 loop until it runs out of room.
        for line in grammar.lines() {
            let rule = line.split_once("::=").map_or("", |(_, rule)| rule);
            let outside_classes = rule.split('[').map(|part| part.split_once(']').map_or(part, |(_, rest)| rest)).collect::<String>();
            let outside_quotes: String = outside_classes.split("\\\"").collect::<String>().split('"').step_by(2).collect();
            assert!(!outside_quotes.contains(['*', '+']), "unbounded in: {line}");
        }
    }

    #[test]
    fn a_chinese_board_is_arranged_in_its_own_words() {
        let mut old = Graph::default();
        old.apply(&parse_ops("T 「新办公室」\nL n1 「市中心，离客户近」\nL n1 「园区，租金低一半」\nL n1 「嗯，对」\nL n1 「园区租金便宜一半」\nQ n1 「园区有没有班车」\nL n1 「小陈去问班车」"));
        let reply = "T n1\n  L n3 +n5 decided\n  L n2\n  Q n6\nT \"后续安排\"\n  L n7 action";
        let new = arrange(&old, &parse_picks(reply, &old), false).unwrap();
        let shown: Vec<String> = new.nodes.iter().map(|n| shown_label(n).into_owned()).collect();
        assert_eq!(shown, ["新办公室", "结论：园区，租金低一半", "嗯，对", "市中心，离客户近", "园区有没有班车", "后续安排", "小陈去问班车"], "left out, it follows what it followed");
        assert_eq!(status_of_node(&new.nodes[6]), Some("待办"));
        assert_eq!(new.nodes[4].kind, Kind::Question);
        let before: HashSet<&str> = old.nodes.iter().map(|n| n.label.as_str()).collect();
        assert!(new.nodes.iter().filter(|n| n.kind != Kind::Topic).all(|n| before.contains(n.label.as_str())));
        // A Chinese heading is one word, of at most twenty characters under the grammar.
        let picks = parse_picks("T “后续 安排 事项”\n  L n7", &old);
        assert_eq!(picks[0].title.as_deref(), Some("后续 安排 事项"));
    }

    #[test]
    fn a_local_rewrite_is_told_to_arrange_notes_not_rewrite_them() {
        for english in [false, true] {
            for style in [Style::Discussion, Style::Assignment, Style::General] {
                let prompt = arrange_instructions(style, english);
                assert!(prompt.lines().count() <= 16, "short, for a 4B model");
                assert!(prompt.contains("+n9") && prompt.contains("decided") && prompt.contains("T n1"));
            }
        }
        assert!(ARRANGE[1].contains("arranging sticky notes") && ARRANGE[1].contains("never rewrite a note"));
        assert!(ARRANGE[0].contains("便利贴") && ARRANGE[0].contains("不要改写"));
    }

    #[test]
    fn a_local_rewrite_has_room_for_every_note_and_little_more() {
        let mut big = Graph::default();
        big.apply(&parse_ops("T 「议题」"));
        for i in 0..220 {
            big.apply(&parse_ops(&format!("L n1 「第{i}点」")));
        }
        // ES2004c's last v5b rewrite: 1338 tokens for 207 lines; TS3004c's 1461 for 221.
        assert!(answer_room(&big) >= 1461 + LEAST_TOPICS as u64 * HEADING_TOKENS, "{}", answer_room(&big));
        assert!(answer_room(&big) < 1461 * 2, "a model that starts over stops within the board once more");
        let mut small = Graph::default();
        small.apply(&parse_ops("T 「议题」\nL n1 「一」"));
        assert!(answer_room(&small) < 512);
    }

    #[test]
    fn a_reply_cut_off_keeps_its_whole_lines() {
        let mut reply = json!({ "choices": [{ "message": { "content": "T n1\n  L n2\n  L n1" }, "finish_reason": "length" }] });
        whole_lines(&mut reply);
        assert_eq!(crate::message(&reply).unwrap(), "T n1\n  L n2", "n1 may be n12 cut short");
        assert!(!cut_off(&reply));
        let mut reply = json!({ "choices": [{ "message": { "content": "T n1\n  L n2\n" }, "finish_reason": "stop" }] });
        whole_lines(&mut reply);
        assert_eq!(crate::message(&reply).unwrap(), "T n1\n  L n2\n", "a whole reply is left alone");
        let mut reply = json!({ "choices": [{ "message": { "content": "T n1" }, "finish_reason": "length" }] });
        whole_lines(&mut reply);
        assert!(cut_off(&reply), "nothing whole: cut off");
    }

    #[test]
    fn a_model_that_starts_the_board_over_loses_nothing() {
        // As Qwen3-4B wrote IS1009a and ES2011c in v5b: the board, then its last topics again and again, until its
        // room ran out or the grammar's count of topics did, and the rewrite was thrown away.
        let old = big_board(4, 40);
        let first: Vec<String> = id_outline(&old).lines().take(12).map(|l| format!("{}{}", " ".repeat(l.len() - l.trim_start().len()), l.split_whitespace().take(2).collect::<Vec<_>>().join(" "))).collect();
        let again = first[..6].join("\n");
        let reply = format!("{}\n\n{again}\n\n{again}\n\n{again}", first.join("\n"));
        let new = arrange(&old, &parse_picks(&reply, &old), true).unwrap();
        assert_eq!(new.nodes.len(), old.nodes.len());
        assert!(kept_enough(&old, &new));
        let ids = |g: &Graph| {
            let mut ids = g.nodes.iter().map(|n| (n.id.clone(), n.parent.clone(), format!("{:?}", n.kind), n.label.clone())).collect::<Vec<_>>();
            ids.sort();
            ids
        };
        assert_eq!(ids(&new), ids(&old), "what it wrote was the board as it was, so the board is as it was");
        assert_eq!(id_outline(&new), id_outline(&old), "in the same order");
    }

    #[test]
    fn a_board_splits_between_its_topics() {
        let board = big_board(5, 60);
        let (first, second) = halves(&board).unwrap();
        assert_eq!(first.nodes.len() + second.nodes.len(), 60);
        assert!(first.nodes.len().abs_diff(second.nodes.len()) <= 12, "{} and {}", first.nodes.len(), second.nodes.len());
        let topics = |g: &Graph| g.nodes.iter().filter(|n| n.kind == Kind::Topic).count();
        assert_eq!(topics(&first) + topics(&second), 5);
        for part in [&first, &second] {
            assert!(part.nodes.iter().all(|n| n.parent.as_deref().is_none_or(|p| part.nodes.iter().any(|m| m.id == p))), "a topic goes whole");
        }
        let mut one = Graph::default();
        one.apply(&parse_ops("T 「Only」\nL n1 「a」\nL n1 「b」"));
        assert!(halves(&one).is_none());
    }

    /// A local server answering every request with `content`, keeping what it was asked.
    fn local_server(content: &str) -> (Provider, std::sync::Arc<std::sync::Mutex<Vec<Value>>>) {
        local_server_with(None, content, "stop")
    }

    /// A local server answering every chat request with `content`, ended for `finish`, keeping what it was asked. With
    /// a `window`, it says how big its context is, and counts a token for every four bytes of a prompt.
    fn local_server_with(window: Option<u64>, content: &str, finish: &str) -> (Provider, std::sync::Arc<std::sync::Mutex<Vec<Value>>>) {
        use std::io::{BufRead, BufReader, Read, Write};
        let chat = json!({ "choices": [{ "message": { "content": content }, "finish_reason": finish }] }).to_string();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let asked = std::sync::Arc::new(std::sync::Mutex::new(vec![]));
        let keep = asked.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut length = 0;
                let mut first = String::new();
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                        break;
                    }
                    if first.is_empty() {
                        first = line.clone();
                    }
                    if let Some(n) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                        length = n.trim().parse().unwrap_or(0);
                    }
                }
                let mut request = vec![0_u8; length];
                let _ = reader.read_exact(&mut request);
                let request = serde_json::from_slice::<Value>(&request).unwrap_or(Value::Null);
                let path = first.split_whitespace().nth(1).unwrap_or_default().to_string();
                let body = match (window, path.as_str()) {
                    (Some(window), "/props") => json!({ "default_generation_settings": { "n_ctx": window } }).to_string(),
                    (Some(_), "/apply-template") => json!({ "prompt": request["messages"].to_string() }).to_string(),
                    (Some(_), "/tokenize") => json!({ "tokens": vec![0; request["content"].as_str().unwrap_or_default().len() / 4] }).to_string(),
                    _ => {
                        keep.lock().unwrap().push(request);
                        chat.clone()
                    }
                };
                let mut stream = stream;
                let _ = write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
            }
        });
        (Provider::Local { base }, asked)
    }

    fn heard(lines: usize) -> Vec<Utterance> {
        (0..lines).map(|i| Utterance { speaker: Some("A".into()), text: format!("line {i}, about the remote and its price"), pointing: vec![] }).collect()
    }

    #[test]
    fn a_board_too_big_for_the_window_is_arranged_topic_by_topic() {
        let board = big_board(6, 120);
        // Room for half the board, its answer and a few lines, not for all of it.
        let whole = asking(&id_outline(&board), &heard(LOCAL_FEWEST_LINES), true, &arrange_instructions(Style::General, true)).iter().map(|m| m.to_string().len() as u64 / 4).sum::<u64>();
        let window = whole + answer_room(&board) / 2 + 200;
        let (provider, asked) = local_server_with(Some(window), "T n1\n  L n7", "stop");
        let done = consolidate(&provider, &board, &heard(40), true, Some(&arrange_instructions(Style::General, true)), "none", When::Asked).unwrap().expect("arranged");
        let grammars: Vec<String> = asked.lock().unwrap().iter().filter_map(|b| b["grammar"].as_str().map(str::to_string)).collect();
        assert!(grammars.len() >= 2, "asked in parts: {}", grammars.len());
        for (grammar, body) in grammars.iter().zip(asked.lock().unwrap().iter().filter(|b| b.get("grammar").is_some())) {
            let ids = admitted(grammar.lines().find_map(|l| l.strip_prefix("id ::= ")).unwrap());
            assert!(ids.len() < board.nodes.len(), "only a part's ids");
            let shown = body["messages"][1]["content"].as_str().unwrap();
            assert!(ids.iter().all(|id| shown.contains(&format!(" {id} "))), "each part shows the notes it may name");
        }
        assert_eq!(done.graph.nodes.len(), board.nodes.len(), "whatever a part left out stays");
        // Not even one topic fits: the board is left as it was, and said so.
        let (provider, _) = local_server_with(Some(400), "T n1", "stop");
        let err = consolidate(&provider, &board, &heard(40), true, Some("x"), "none", When::Asked).err().expect("too big");
        assert!(format!("{err:#}").contains("does not fit"), "{err:#}");
    }

    #[test]
    fn a_local_reply_cut_off_is_used_to_its_last_whole_line() {
        let board = prices_board();
        let (provider, asked) = local_server_with(None, "T n7\n  L n8\nT n1\n  L n2 +n6 decided\n  L n2\nT n1\n  L n", "length");
        let done = consolidate(&provider, &board, &heard(FINAL_LINES), true, None, "none", When::Final).unwrap().expect("arranged");
        let rewrite = asked.lock().unwrap().iter().find(|b| b.get("grammar").is_some()).cloned().unwrap();
        assert_eq!(rewrite["max_tokens"].as_u64(), Some(answer_room(&board)));
        assert_eq!(done.graph.nodes.len(), board.nodes.len() - 1, "one merged; the rest kept");
        assert_eq!(shown_label(done.graph.nodes.iter().find(|n| n.id == "n2").unwrap()), "Decided: Remote costs 4 euro");
        assert_eq!(done.graph.nodes[0].id, "n7", "moved first, as it was written");
    }

    #[test]
    fn a_local_model_is_shown_ids_and_held_to_them_and_a_service_still_rewrites() {
        let board = prices_board();
        let heard: Vec<Utterance> = (0..FINAL_LINES).map(|i| Utterance { speaker: Some("A".into()), text: format!("line {i}"), pointing: vec![] }).collect();
        let reply = "T \"Prices\"\n  L n2 +n6 decided\n  L n3\nT n7\n  L n8\n    K n9";
        let (provider, asked) = local_server(reply);
        let done = consolidate(&provider, &board, &heard, true, None, "none", When::Final).unwrap().expect("rewritten");
        let rewrite = asked.lock().unwrap().iter().find(|body| body.get("grammar").is_some()).cloned().expect("asked under a grammar");
        assert!(rewrite["grammar"].as_str().unwrap().contains(r#"id ::= "n" ("1" | "2" |"#), "{}", rewrite["grammar"]);
        let shown = rewrite["messages"][1]["content"].as_str().unwrap();
        assert!(shown.contains("T n1 Costs\n  L n2 Remote costs 4 euro @C"), "{shown}");
        assert!(rewrite["messages"][0]["content"].as_str().unwrap().contains("arranging sticky notes"));
        let before: HashSet<&str> = board.nodes.iter().map(|n| n.label.as_str()).collect();
        let points: Vec<&str> = done.graph.nodes.iter().filter(|n| n.kind != Kind::Topic).map(|n| n.label.as_str()).collect();
        assert_eq!(points, ["Volume on top", "Um, right", "Remote costs 4 euro", "Home station 20 cents", "Rubber case", "Feels soft"], "left out with their topic, first as it was");
        assert!(points.iter().all(|label| before.contains(label)));

        // A service writes the board in its own words, as before.
        let service = Provider::Scripted(std::sync::Arc::new(|_: &str| Ok("T Costs\n  L The remote is 4 euro\n  L Home station 20 cents\nT Design\n  L Rubber case".to_string())));
        let done = consolidate(&service, &board, &heard, true, None, "high", When::Final).unwrap().unwrap();
        assert!(done.graph.nodes.iter().any(|n| n.label == "The remote is 4 euro"));
    }
}
