//! Tidy toward the board agreed for every meeting ([`crate::scene`]): the scene's strip of columns across the top
//! (what was decided, what is to do, what is still open, ...), the topics below, and nothing in between that only
//! fills space. The strip is made of the board's own notes, moved: a column is a topic at the top of the board,
//! marked as the strip's (`"strip": <role>` on the topic), titled as the scene names it. A column with nothing in it
//! is not made, and with every column empty there is no strip.
//!
//! The local model's part is small and checked, as a 4B model asked to rewrite or merge freely merged opposing options
//! (v5c, #387), and asked to judge pairs by their embedding made 5 wrong merges in 76 (embed-2612, setting E): it
//! only says where each note goes, one word for each, held by a grammar to the places that note may take
//! ([`allowed`]). A struck option stays in its topic, a note with the to-do box can only be a task, a question only
//! open, a figure given from outside only a given; a note can be dropped as small talk only when it holds no number,
//! no mark, no status and nothing under it, and is short. Nothing is written but the columns' titles.
//!
//! Notes are merged only when they say the same near enough word for word, or above a strict cosine of the
//! embedding model with no difference in negation or numbers ([`same_point`]); never a struck one with one that is
//! not, nor a question with a statement.
//!
//! A remote model rewrites the board as before, told to lay out the strip the same way ([`remote_instructions`]); the
//! board it writes is then put in the same form by its markers ([`place_by_markers`]).

use crate::scene::{Role, Scene};
use crate::{semantic, Provider, Utterance};
use alcyo_board::graph::{status_of_node, Graph, Kind, Node, NodeData};
use anyhow::Result;
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};

/// The key on a topic that makes it a column of the strip, with its role's id; the layout puts these in a row
/// across the top.
pub const STRIP: &str = alcyo_board::board_layout::STRIP;
/// The key on a note moved into the strip, with the title of the topic it came from.
pub const FROM: &str = "from";

/// The cosine above which two notes may be the same, as the live guard's (`semantic::DEDUPE`).
const SAME_COSINE: f32 = 0.95;
/// How alike two notes' words are, by `alcyo_board::tidy::likeness`, to be the same without asking any model.
const SAME_WORDS: f64 = 0.9;
/// The most notes one request classifies: their lines and answers stay well within the local context.
const PER_REQUEST: usize = 40;
/// The most lines of the discussion shown with them, and the fewest kept when the context is short.
const HEARD_LINES: usize = 60;
const FEWEST_LINES: usize = 8;

/// The column a topic is: marked so by an earlier tidy, or else titled as a column of any scene that has this role.
pub fn role_of(node: &NodeData) -> Option<Role> {
    node.extra.get(STRIP).and_then(Value::as_str).and_then(Role::from_id)
}

fn norm(text: &str) -> String {
    text.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// Topic titles that mean a column of this role on any board: every scene's titles for it, and a few a board drawn
/// line by line or by an older prompt uses.
fn titles_for(role: Role) -> Vec<String> {
    let mut out: Vec<String> = Scene::ALL.iter().flat_map(|s| s.strip()).filter(|c| c.role == role).flat_map(|c| [norm(&c.zh), norm(&c.en)]).collect();
    let more: &[&str] = match role {
        Role::Decision => &["决定", "结论", "决策", "Decisions", "Decision", "Decided", "Conclusions"],
        Role::Action => &["待办", "行动项", "TODO", "To do", "Actions", "Action items", "Next steps"],
        Role::Open => &["未决", "开放问题", "待定", "Open", "Open questions", "Open issues"],
        Role::Blocker => &["阻塞", "Blockers"],
        Role::Milestone => &["里程碑", "Milestones"],
        Role::Given => &["已给定", "Given", "Givens"],
        Role::Key => &["重点", "Key points"],
        Role::Question => &["学生提问", "Student questions"],
        Role::Followup => &["要跟进", "Follow up", "Follow-up"],
    };
    out.extend(more.iter().map(|t| norm(t)));
    out
}

/// The strip column this topic is in `scene`, if any.
fn column_of(node: &NodeData, scene: Scene) -> Option<Role> {
    if node.kind != Kind::Topic {
        return None;
    }
    let roles: Vec<Role> = scene.strip().iter().map(|c| c.role).collect();
    if let Some(role) = role_of(node).filter(|r| roles.contains(r)) {
        return Some(role);
    }
    let title = norm(&node.label);
    roles.into_iter().find(|r| titles_for(*r).contains(&title))
}

/// Where the tidy puts a note.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// Into this column of the strip.
    Column(Role),
    /// Where it is now.
    Keep,
    /// Off the board: small talk.
    Drop,
}

impl Place {
    /// The word the model answers with.
    pub fn word(self) -> &'static str {
        match self {
            Self::Column(role) => role.id(),
            Self::Keep => "keep",
            Self::Drop => "chat",
        }
    }

    fn from_word(word: &str) -> Option<Self> {
        match word {
            "keep" => Some(Self::Keep),
            "chat" => Some(Self::Drop),
            other => Role::from_id(other).map(Self::Column),
        }
    }
}

/// A number in the words, as digits or as Chinese or English number words: a note with one is never small talk.
fn has_number(text: &str) -> bool {
    const HAN: &str = "零一二两三四五六七八九十百千万亿半";
    const WORDS: [&str; 14] = ["one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "twelve", "twenty", "hundred", "thousand"];
    text.chars().any(|c| c.is_ascii_digit() || HAN.contains(c)) || text.to_lowercase().split(|c: char| !c.is_alphanumeric()).any(|w| WORDS.contains(&w))
}

/// A figure, as a given or a milestone holds one: digits, or Chinese numerals other than 一 (which most words have).
fn has_figure(text: &str) -> bool {
    text.chars().any(|c| c.is_ascii_digit() || "零二两三四五六七八九十百千万亿半".contains(c))
}

/// Whether a note is short enough to be small talk: a few words, or a dozen characters. A longer one says something,
/// however off the subject it seems, and stays.
fn short(text: &str) -> bool {
    if text.chars().any(alcyo_board::graph::is_han) {
        text.chars().filter(|c| c.is_alphanumeric()).count() <= 12
    } else {
        text.split_whitespace().count() <= 6
    }
}

/// Whether a note has words of small talk in it (greetings, thanks, laughter, food, the weather, the meeting's own
/// running): the model's word alone takes nothing off the board. On AliMeeting R8009_M8026 it called "由A牵头，先推进招聘"
/// (A leads, recruit first) small talk.
fn chatty(text: &str) -> bool {
    const WORDS: [&str; 34] = [
        "hello", "thank", "bye", "lunch", "coffee", "weather", "joke", "laugh", "haha", "sorry", "welcome", "nice to", "good morning", "how are",
        "break", "谢谢", "你好", "大家好", "辛苦", "哈哈", "吃饭", "午饭", "天气", "再见", "拜拜", "玩笑", "不好意思", "欢迎", "早上好", "休息",
        "喝水", "喝茶", "咖啡", "开心",
    ];
    let lower = text.to_lowercase();
    WORDS.iter().any(|w| lower.contains(w))
}

/// Whether a note names a time, as a milestone does: a day, a week, a date or a deadline.
fn dated(text: &str) -> bool {
    const WORDS: [&str; 30] = [
        "日", "号", "周", "星期", "月底", "月初", "年底", "前完成", "之前", "截止", "今天", "明天", "下周", "本周", "季度",
        "deadline", "by ", "week", "month", "monday", "tuesday", "wednesday", "thursday", "friday", "tomorrow", "today", "date", "quarter", "q1", "q2",
    ];
    let lower = format!("{} ", text.to_lowercase());
    WORDS.iter().any(|w| lower.contains(w))
}

/// Whether a note says something holds work up.
fn blocking(text: &str) -> bool {
    const WORDS: [&str; 28] = [
        "block", "waiting", "wait for", "lack", "missing", "can't", "cannot", "problem", "issue", "risk", "depends on", "stuck", "delay", "short of",
        "卡住", "阻", "等着", "缺", "不够", "问题", "风险", "困难", "没法", "无法", "来不及", "依赖", "延误", "推不动",
    ];
    let lower = text.to_lowercase();
    WORDS.iter().any(|w| lower.contains(w))
}

/// A question about the meeting itself ("any other questions?", "is everyone happy?"), not about its matters.
fn meta_question(text: &str) -> bool {
    const WORDS: [&str; 14] = [
        "any question", "any other", "anything else", "everyone happy", "everybody happy", "any more", "all ok", "还有什么问题", "还有没有", "有问题吗", "有没有问题",
        "大家还有", "还有其他", "还有别的",
    ];
    let lower = text.to_lowercase();
    WORDS.iter().any(|w| lower.contains(w))
}

fn is_question(node: &NodeData) -> bool {
    node.kind == Kind::Question || node.label.trim_end().ends_with(['?', '？'])
}

fn decided(node: &NodeData) -> bool {
    status_of_node(node).is_some_and(|s| matches!(s, "结论" | "Decided" | "Decision"))
}

/// Whether a note says it was settled: written as decided, starred or circled, or in words that say so. The model's
/// word alone puts nothing in the decision column (on AMI ES2004a, a kick-off that decided nothing, Qwen3-4B called
/// a third of the points decided).
fn settled(node: &NodeData) -> bool {
    const WORDS: [&str; 22] = [
        "decided", "decision", "agreed", "agree", "settled", "go with", "going with", "chose", "chosen", "will be", "final", "决定", "定了", "定下", "确定", "同意", "就用",
        "就这么", "拍板", "敲定", "通过", "改成",
    ];
    let lower = node.label.to_lowercase();
    decided(node) || node.marks.iter().any(|m| m == "星标" || m == "圈出") || WORDS.iter().any(|w| lower.contains(w))
}

/// Whether a note reads as a task: the to-do box, an owner written as the live board writes one (`who · what`), or
/// words of someone doing something next.
fn task(node: &NodeData) -> bool {
    const WORDS: [&str; 24] = [
        " will ", "to do", "needs to", "need to", "has to", "have to", "should", "must", "next meeting", "by friday", "send", "prepare", "负责", "要去", "去做", "会去", "下次", "之前",
        "跟进", "落实", "安排", "联系", "准备", "交给",
    ];
    let lower = format!(" {} ", node.label.to_lowercase());
    node.icon.as_deref() == Some("待办") || node.label.contains(" · ") || WORDS.iter().any(|w| lower.contains(w))
}

/// The places a note may take in `scene`: by its kind, marks, status and box, so the model's choice is one these
/// allow, whatever it answers. `grouped`: its topic is one of several options drawn side by side.
pub fn allowed(graph: &Graph, node: &NodeData, scene: Scene, grouped: bool) -> Vec<Place> {
    let mut out = vec![Place::Keep];
    if node.marks.iter().any(|m| m == "划掉") || grouped {
        return out;
    }
    let question = is_question(node);
    let todo = node.icon.as_deref() == Some("待办");
    let number = has_number(&node.label);
    let statement = matches!(node.kind, Kind::Item | Kind::Note) && !question;
    for column in scene.strip() {
        let fits = match column.role {
            Role::Decision => statement && !todo && settled(node),
            Role::Action | Role::Followup => node.kind == Kind::Item && !question && task(node),
            Role::Milestone => node.kind == Kind::Item && !question && has_figure(&node.label) && dated(&node.label),
            Role::Open | Role::Question => question && !meta_question(&node.label),
            Role::Blocker => matches!(node.kind, Kind::Item | Kind::Note | Kind::Question) && blocking(&node.label),
            Role::Given => statement && has_figure(&node.label) && !todo && !decided(node),
            Role::Key => !question,
        };
        // A point written as decided can only be a decision, or stay; one with the to-do box only a task.
        let fits = fits && (!decided(node) || column.role == Role::Decision) && (!todo || matches!(column.role, Role::Action | Role::Milestone | Role::Followup | Role::Blocker));
        if fits {
            out.push(Place::Column(column.role));
        }
    }
    let has_children = graph.nodes.iter().any(|n| n.parent.as_deref() == Some(node.id.as_str()));
    let plain = node.marks.is_empty() && node.icon.is_none() && status_of_node(node).is_none() && !number && !has_children && short(&node.label) && chatty(&node.label);
    if plain && matches!(node.kind, Kind::Item | Kind::Note | Kind::Question) {
        out.push(Place::Drop);
    }
    out
}

/// A note the tidy places, with the topic it is under and what it may take.
#[derive(Clone, Debug)]
pub struct Candidate {
    pub id: String,
    pub topic: String,
    pub allowed: Vec<Place>,
}

/// The notes the tidy places: every point straight under a topic, its details travelling with it, and a detail
/// further down only to stay or go as small talk. Flow charts and imported pages stay as they are.
pub fn candidates(graph: &Graph, scene: Scene) -> Vec<Candidate> {
    let find = |id: &str| graph.nodes.iter().find(|n| n.id == id);
    graph
        .nodes
        .iter()
        .filter(|n| matches!(n.kind, Kind::Item | Kind::Note | Kind::Question | Kind::Formula) && !n.label.trim().is_empty())
        .filter_map(|n| {
            let parent = find(n.parent.as_deref()?)?;
            if parent.kind != Kind::Topic {
                // A detail: it stays, or goes as small talk when it holds nothing and has nothing under it.
                if !matches!(parent.kind, Kind::Item | Kind::Note | Kind::Question) {
                    return None;
                }
                let mut topic = parent;
                for _ in 0..graph.nodes.len() {
                    match topic.parent.as_deref().and_then(find) {
                        Some(up) => topic = up,
                        None => break,
                    }
                }
                let allowed: Vec<Place> = allowed(graph, n, scene, true).into_iter().chain(allowed(graph, n, scene, false).into_iter().filter(|p| *p == Place::Drop)).collect();
                return Some(Candidate { id: n.id.clone(), topic: topic.label.clone(), allowed });
            }
            let grouped = parent.group.is_some() && column_of(parent, scene).is_none();
            Some(Candidate { id: n.id.clone(), topic: parent.label.clone(), allowed: allowed(graph, n, scene, grouped) })
        })
        .collect()
}

/// What each kind of place means, as the model is told: only the scene's columns, then keep and chat.
fn meaning(place: Place, english: bool) -> &'static str {
    match (place, english) {
        (Place::Column(Role::Decision), true) => "settled in the meeting: the chair decided it, or the room agreed. One person's view or proposal is not a decision",
        (Place::Column(Role::Decision), false) => "会上定下来的：主持人拍板，或大家都同意了。一个人的看法、提议不算",
        (Place::Column(Role::Action), true) => "a task someone is to do",
        (Place::Column(Role::Action), false) => "要有人去做的事",
        (Place::Column(Role::Open), true) => "a question raised and left open",
        (Place::Column(Role::Open), false) => "提出了、还没定的问题",
        (Place::Column(Role::Given), true) => "a figure or condition given from outside (a brief, a budget, a target), not decided here",
        (Place::Column(Role::Given), false) => "外面给定的数字或条件（任务书、预算、指标），不是会上定的",
        (Place::Column(Role::Blocker), true) => "something stuck that holds up work",
        (Place::Column(Role::Blocker), false) => "卡住、耽误进度的事",
        (Place::Column(Role::Milestone), true) => "a dated step of the plan",
        (Place::Column(Role::Milestone), false) => "计划里有日期的节点",
        (Place::Column(Role::Key), true) => "what the lesson stresses",
        (Place::Column(Role::Key), false) => "这节课强调的重点",
        (Place::Column(Role::Question), true) => "a student's question",
        (Place::Column(Role::Question), false) => "学生问的问题",
        (Place::Column(Role::Followup), true) => "a student or matter to come back to",
        (Place::Column(Role::Followup), false) => "要回头跟进的学生或事",
        (Place::Keep, true) => "stays in its topic: a fact, idea, reason, option, or anything you are not sure of",
        (Place::Keep, false) => "留在原话题：事实、想法、理由、方案，或拿不准的",
        (Place::Drop, true) => "only small talk or filler that says nothing about the meeting's matters (greetings, \"okay\", \"let's see\", thanks, a joke); anything about the product, the plan or the people's work is keep",
        (Place::Drop, false) => "只有寒暄、口头禅这类和会议内容无关的话（你好、好的、我看看、谢谢、玩笑）；和产品、计划、工作有关的都选 keep",
    }
}

/// The instructions for the local model's classification.
fn instructions(scene: Scene, english: bool) -> String {
    let mut places: Vec<Place> = scene.strip().iter().map(|c| Place::Column(c.role)).collect();
    places.extend([Place::Keep, Place::Drop]);
    let list: Vec<String> = places.iter().map(|p| format!("- {}: {}", p.word(), meaning(*p, english))).collect();
    if english {
        format!(
            "You sort the notes of a meeting's whiteboard for its top strip, using the discussion. For each note, say where it goes:\n{}\nEach note lists the choices it may take. When the discussion does not clearly show a note is one of the strip's, answer keep. Answer one line per note, in the order given: its id, a space, the choice.",
            list.join("\n")
        )
    } else {
        format!("你在为会议白板的顶栏分拣便签，参考讨论内容。每条便签说它去哪里：\n{}\n每条后面列了它能选的。讨论里看不清它属于顶栏哪一栏的，就答 keep。按给的顺序一行一条：编号、空格、选择。", list.join("\n"))
    }
}

/// The notes as the model is shown them, by topic.
fn shown(graph: &Graph, batch: &[Candidate], english: bool) -> String {
    let mut lines = vec![];
    let mut topic = None;
    for c in batch {
        if topic != Some(&c.topic) {
            lines.push(if english { format!("Topic: {}", c.topic) } else { format!("话题：{}", c.topic) });
            topic = Some(&c.topic);
        }
        let Some(node) = graph.nodes.iter().find(|n| n.id == c.id) else { continue };
        let mut line = format!("  {} {}", c.id, alcyo_board::graph::shown_label(node).replace(['\r', '\n'], " "));
        if node.kind == Kind::Question {
            line.push_str(" [?]");
        }
        for mark in &node.marks {
            line.push_str(&format!(" [{mark}]"));
        }
        if let Some(icon) = &node.icon {
            line.push_str(&format!(" [{icon}]"));
        }
        let words: Vec<&str> = c.allowed.iter().map(|p| p.word()).collect();
        line.push_str(&format!(" — {}", words.join("|")));
        lines.push(line);
    }
    lines.join("\n")
}

/// The grammar of an answer: every note of the batch once, in order, each with one of the places it may take.
fn grammar(batch: &[Candidate]) -> String {
    let mut rules = vec![format!("root ::= {}", (0..batch.len()).map(|i| format!("l{i}")).collect::<Vec<_>>().join(" "))];
    for (i, c) in batch.iter().enumerate() {
        let words: Vec<String> = c.allowed.iter().map(|p| format!("\"{}\"", p.word())).collect();
        rules.push(format!("l{i} ::= \"{} \" ({}) \"\\n\"", c.id, words.join(" | ")));
    }
    rules.join("\n")
}

/// The answer read back: a place for each note, where the answer names one the note may take.
pub fn parse_places(text: &str, batch: &[Candidate]) -> HashMap<String, Place> {
    let mut out = HashMap::new();
    for line in text.lines() {
        let mut words = line.split_whitespace();
        let (Some(id), Some(word)) = (words.next(), words.next()) else { continue };
        let Some(c) = batch.iter().find(|c| c.id == id) else { continue };
        if let Some(place) = Place::from_word(word).filter(|p| c.allowed.contains(p)) {
            out.insert(c.id.clone(), place);
        }
    }
    out
}

fn asking(system: &str, notes: &str, heard: &[Utterance], english: bool) -> Vec<Value> {
    let said: Vec<String> = heard.iter().map(|u| u.speaker.as_ref().map_or_else(|| u.text.clone(), |who| format!("{who}: {}", u.text))).collect();
    let (board, discussion) = if english { ("Notes:", "The discussion (its end):") } else { ("便签：", "讨论（最后一段）：") };
    vec![json!({ "role": "system", "content": system }), json!({ "role": "user", "content": format!("{discussion}\n{}\n\n{board}\n{notes}", said.join("\n")) })]
}

/// The places the local model gives the notes, batch by batch. `progress` hears each batch as it starts; `None` when
/// cancelled between batches. A note the model gives no place it may take stays where it is.
pub fn classify(provider: &Provider, graph: &Graph, history: &[Utterance], scene: Scene, english: bool, cancelled: &dyn Fn() -> bool, progress: &mut dyn FnMut(usize, usize)) -> Result<Option<HashMap<String, Place>>> {
    let all: Vec<Candidate> = candidates(graph, scene).into_iter().filter(|c| c.allowed.len() > 1).collect();
    let system = instructions(scene, english);
    let mut out = HashMap::new();
    let batches: Vec<&[Candidate]> = all.chunks(PER_REQUEST).collect();
    for (done, batch) in batches.iter().enumerate() {
        if cancelled() {
            return Ok(None);
        }
        progress(done, batches.len());
        let notes = shown(graph, batch, english);
        let room = 16 + batch.len() as u32 * 8;
        let mut heard = &history[history.len().saturating_sub(HEARD_LINES)..];
        // The discussion is cut from its start until the request fits the context with room to answer.
        while let Some((window, used)) = provider.room_for(&asking(&system, &notes, heard, english)) {
            if window.saturating_sub(used + 64) >= u64::from(room) || heard.len() <= FEWEST_LINES {
                break;
            }
            heard = &heard[(heard.len() / 4).max(1)..];
        }
        let reply = provider.chat_reply_thinking(&asking(&system, &notes, heard, english), room, "none", false, Some(&grammar(batch)))?;
        let text = crate::strip_thinking(crate::message(&reply)?);
        out.extend(parse_places(text, batch));
    }
    progress(batches.len(), batches.len());
    Ok(Some(out))
}

/// Whether two notes say the same near enough to be one: the same kind of note (a question is not a statement), neither
/// struck where the other is not, no difference in negation or numbers, and their words alike, or their meaning above
/// a strict cosine where the embedding model is there to ask.
pub fn same_point(a: &NodeData, b: &NodeData) -> bool {
    let struck = |n: &NodeData| n.marks.iter().any(|m| m == "划掉");
    if is_question(a) != is_question(b) || struck(a) != struck(b) || semantic::differs(&a.label, &b.label).is_some() {
        return false;
    }
    let (x, y) = (norm(&a.label), norm(&b.label));
    if x.is_empty() || y.is_empty() {
        return false;
    }
    if x == y || alcyo_board::tidy::likeness(&x.chars().collect::<Vec<_>>(), &y.chars().collect::<Vec<_>>()) >= SAME_WORDS {
        return true;
    }
    let Some(sem) = semantic::active() else { return false };
    match sem.vectors(&[sem.similar(&a.label), sem.similar(&b.label)]) {
        Ok(v) => semantic::dot(&v[0], &v[1]) >= SAME_COSINE,
        Err(_) => false,
    }
}

/// Notes under one parent that say the same, each folded into the first ([`same_point`]).
fn merge_same(graph: &mut Graph) -> usize {
    let mut into: HashMap<String, String> = HashMap::new();
    let points: Vec<&Node> = graph.nodes.iter().filter(|n| matches!(n.kind, Kind::Item | Kind::Note | Kind::Question)).collect();
    for (i, later) in points.iter().enumerate() {
        if let Some(earlier) = points[..i].iter().find(|e| e.parent == later.parent && !into.contains_key(&e.id) && same_point(e, later)) {
            into.insert(later.id.clone(), earlier.id.clone());
        }
    }
    let merged = into.len();
    alcyo_board::tidy::fold_into(graph, &into);
    merged
}

/// What [`build`] did.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Built {
    /// Notes moved into each column, by the column's role id.
    pub moved: Vec<(String, String)>,
    pub dropped: Vec<String>,
    pub merged: usize,
    /// The columns the strip has, in order.
    pub columns: Vec<String>,
}

/// The board in the agreed form: each note moved to the column `places` gives it, small talk off, the strip's topics
/// at the top in the scene's order and titled as it names them, a column with nothing in it gone, and notes saying the
/// same under one parent made one. Nothing is written but the columns' titles.
pub fn build(graph: &Graph, scene: Scene, english: bool, places: &HashMap<String, Place>) -> (Graph, Built) {
    let mut g = graph.clone();
    let mut done = Built::default();
    // The topics already the strip's, as an earlier tidy or the live board made them, by role; a second topic of the
    // same column gives its notes to the first.
    let mut columns: HashMap<Role, String> = HashMap::new();
    let mut into: HashMap<String, String> = HashMap::new();
    for node in g.nodes.iter().filter(|n| n.kind == Kind::Topic && n.parent.is_none()) {
        if let Some(role) = column_of(node, scene) {
            match columns.get(&role) {
                Some(first) => {
                    into.insert(node.id.clone(), first.clone());
                }
                None => {
                    columns.insert(role, node.id.clone());
                }
            }
        }
    }
    for node in g.nodes.iter_mut() {
        if let Some(to) = node.parent.as_ref().and_then(|p| into.get(p)) {
            node.parent = Some(to.clone());
        }
    }
    g.nodes.retain(|n| !into.contains_key(&n.id));
    // Each column a title as the scene names it, and the mark that makes it the strip's.
    for column in scene.strip() {
        let title = column.title(english).to_string();
        let id = match columns.get(&column.role) {
            Some(id) => id.clone(),
            None => {
                if !places.values().any(|p| *p == Place::Column(column.role)) {
                    continue;
                }
                let id = format!("n{}", g.next_node);
                g.next_node += 1;
                g.nodes.push(Node::new(NodeData { id: id.clone(), label: title.clone(), aliases: vec![], kind: Kind::Topic, parent: None, group: None, marks: vec![], icon: None, ink: "ink".into(), extra: Map::new() }));
                columns.insert(column.role, id.clone());
                id
            }
        };
        let i = g.nodes.iter().position(|n| n.id == id).expect("the column is on the board");
        let mut data: NodeData = (*g.nodes[i]).clone();
        if data.label != title {
            let old = std::mem::replace(&mut data.label, title);
            if !data.aliases.contains(&old) {
                data.aliases.push(old);
            }
        }
        data.group = None;
        data.extra.insert(STRIP.into(), json!(column.role.id()));
        g.nodes[i] = Node::new(data);
    }
    // Notes moved and dropped.
    let titles: HashMap<String, String> = g.nodes.iter().map(|n| (n.id.clone(), n.label.clone())).collect();
    let mut gone: HashSet<String> = HashSet::new();
    for i in 0..g.nodes.len() {
        let id = g.nodes[i].id.clone();
        match places.get(&id) {
            Some(Place::Column(role)) => {
                let Some(target) = columns.get(role) else { continue };
                if g.nodes[i].parent.as_deref() == Some(target.as_str()) {
                    continue;
                }
                let mut data: NodeData = (*g.nodes[i]).clone();
                if let Some(from) = data.parent.as_ref().and_then(|p| titles.get(p)) {
                    data.extra.insert(FROM.into(), json!(from));
                }
                data.parent = Some(target.clone());
                data.group = None;
                g.nodes[i] = Node::new(data);
                done.moved.push((id, role.id().to_string()));
            }
            Some(Place::Drop) => {
                gone.insert(id.clone());
                done.dropped.push(id);
            }
            _ => {}
        }
    }
    g.nodes.retain(|n| !gone.contains(&n.id));
    g.edges.retain(|e| !gone.contains(&e.from) && !gone.contains(&e.to));
    done.merged = merge_same(&mut g);
    // A column left with nothing in it goes; the rest go first, in the scene's order, the other topics after them.
    let parents: HashSet<String> = g.nodes.iter().filter_map(|n| n.parent.clone()).collect();
    let empty: HashSet<String> = columns.values().filter(|id| !parents.contains(*id)).cloned().collect();
    g.nodes.retain(|n| !empty.contains(&n.id));
    let order: Vec<String> = scene.strip().iter().filter_map(|c| columns.get(&c.role)).filter(|id| !empty.contains(*id)).cloned().collect();
    let mut strip: Vec<Node> = order.iter().filter_map(|id| g.nodes.iter().find(|n| &n.id == id).cloned()).collect();
    g.nodes.retain(|n| !order.contains(&n.id));
    strip.append(&mut g.nodes);
    g.nodes = strip;
    done.columns = order.iter().filter_map(|id| g.nodes.iter().find(|n| &n.id == id)).filter_map(|n| role_of(n)).map(|r| r.id().to_string()).collect();
    // Topics the notes left empty go, as the rule pass's would.
    let (cleaned, _) = alcyo_board::tidy::clean(&g);
    (cleaned, done)
}

/// What a local tidy came to: the board, what the sorting did, and why the arrangement before it failed, if it did.
pub struct Tidied {
    pub graph: Graph,
    pub built: Built,
    pub arrange_error: Option<String>,
    /// The parts the arrangement was asked in, and the sorting's batches.
    pub parts: usize,
}

/// The Tidy button's pass with a local model, after the rule pass: the notes arranged by id ([`crate::arrange`]),
/// then sorted into the scene's strip ([`classify`], [`build`]). `None` when cancelled. `progress` hears (parts done,
/// parts in all) across both, the sorting counted as one part until it says how many it takes.
pub fn tidy_local(provider: &Provider, graph: &Graph, history: &[Utterance], scene: Scene, english: bool, cancelled: &dyn Fn() -> bool, progress: &mut dyn FnMut(usize, usize)) -> Result<Option<Tidied>> {
    let mut arranged_parts = 0;
    let arranged = crate::arrange::arrange_board(provider, graph, history, english, cancelled, &mut |done, total| {
        arranged_parts = total;
        progress(done, total + 1);
    });
    let (base, arrange_error) = match arranged {
        Ok(Some(done)) => (done.graph, None),
        Ok(None) if cancelled() => return Ok(None),
        Ok(None) => (graph.clone(), None),
        // The arrangement is a step on the way: without it the notes are still sorted where they are.
        Err(e) => (graph.clone(), Some(format!("{e:#}"))),
    };
    let mut batches = 0;
    let Some(places) = classify(provider, &base, history, scene, english, cancelled, &mut |done, total| {
        batches = total;
        progress(arranged_parts + done, arranged_parts + total);
    })?
    else {
        return Ok(None);
    };
    let (graph, built) = build(&base, scene, english, &places);
    Ok(Some(Tidied { graph, built, arrange_error, parts: arranged_parts + batches }))
}

/// The places a board's markers give its notes, with no model: a point written as decided goes to the decision
/// column, one with the to-do box to the scene's column for tasks, where the scene has them. For a remote model's
/// board, which was asked to lay out the strip itself.
pub fn place_by_markers(graph: &Graph, scene: Scene) -> HashMap<String, Place> {
    let mut out = HashMap::new();
    for c in candidates(graph, scene) {
        let Some(node) = graph.nodes.iter().find(|n| n.id == c.id) else { continue };
        let in_column = node.parent.as_deref().and_then(|p| graph.nodes.iter().find(|t| t.id == p)).and_then(|t| column_of(t, scene));
        if in_column.is_some() {
            continue;
        }
        let want = if decided(node) {
            Some(Place::Column(Role::Decision))
        } else if node.icon.as_deref() == Some("待办") {
            [Role::Action, Role::Followup].into_iter().map(Place::Column).find(|p| c.allowed.contains(p))
        } else {
            None
        };
        if let Some(place) = want.filter(|p| c.allowed.contains(p)) {
            out.insert(c.id, place);
        }
    }
    out
}

/// What a remote model is told besides its consolidation instructions: lay the strip out first, as the scene names it.
pub fn remote_instructions(scene: Scene, english: bool) -> String {
    let columns: Vec<String> = scene.strip().iter().map(|c| format!("- T {}: {}", c.title(english), meaning(Place::Column(c.role), english))).collect();
    if english {
        format!(
            "Begin the outline with the board's top strip: one topic for each of these that has anything, titled exactly as here, holding those points themselves (not a copy of them elsewhere):\n{}\nLeave out a strip topic with nothing for it. The other topics follow below. No small talk, no quotes, no repeats; keep the numbers; add nothing the discussion did not say; never merge opposing options into one.",
            columns.join("\n")
        )
    } else {
        format!(
            "大纲先写白板的顶栏：下面每一栏有内容就起一个话题，标题照写，把这些条目本身放进去（别的地方不再重复）：\n{}\n没有内容的栏不写。其余话题写在后面。不写寒暄、不照抄原话、不重复；保留数字；不加讨论里没说的；意见相反的方案不要合成一条。",
            columns.join("\n")
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alcyo_board::graph::parse_ops;

    fn board() -> Graph {
        let mut g = Graph::default();
        g.apply(&parse_ops(
            "T 「Money」\nL 「Money」 「Price 25 euro」\nL 「Money」 「Decided: build cost 12.50 euro」\nQ 「Money」 「Undercut the shops?」\nL 「Money」 「thanks, coffee first」\nT 「Look」\nL 「Look」 「rubber case」\nL 「Look」 「rubber case for the remote」\nL 「Look」 「no rubber case」\nL 「Look」 「flip top」\nM 「flip top」 划掉\nL 「Look」 「Sarah · send the figures」\nI 「Sarah · send the figures」 待办",
        ));
        g
    }

    fn id(g: &Graph, label: &str) -> String {
        g.nodes.iter().find(|n| n.label == label).unwrap_or_else(|| panic!("{label}")).id.clone()
    }

    fn node<'a>(g: &'a Graph, label: &str) -> &'a Node {
        g.nodes.iter().find(|n| n.label == label).unwrap_or_else(|| panic!("{label}"))
    }

    #[test]
    fn each_note_may_take_only_what_its_markers_allow() {
        let g = board();
        let allowed = |label: &str| candidates(&g, Scene::General).into_iter().find(|c| c.id == id(&g, label)).unwrap().allowed;
        let col = Place::Column;
        assert_eq!(allowed("Price 25 euro"), [Place::Keep, col(Role::Given)], "a figure may be a given, never small talk; nothing says it was decided or is a task");
        assert_eq!(allowed("Decided: build cost 12.50 euro"), [Place::Keep, col(Role::Decision)]);
        assert_eq!(allowed("Undercut the shops?"), [Place::Keep, col(Role::Open)]);
        assert_eq!(allowed("flip top"), [Place::Keep], "a struck option stays where it is");
        assert_eq!(allowed("Sarah · send the figures"), [Place::Keep, col(Role::Action)]);
        assert!(allowed("thanks, coffee first").contains(&Place::Drop));
        // A detail further down may only stay or go.
        let mut deep = g.clone();
        deep.apply(&parse_ops("K 「rubber case」 「we will decide on friday」\nK 「rubber case」 「haha」"));
        let of = |label: &str| candidates(&deep, Scene::General).into_iter().find(|c| c.id == id(&deep, label)).unwrap().allowed;
        assert_eq!(of("we will decide on friday"), [Place::Keep], "short is not small talk: it needs words of small talk");
        assert_eq!(of("haha"), [Place::Keep, Place::Drop]);
        // A blocker says what holds work up, a milestone names a time, an open question is about the matters.
        let mut team = g.clone();
        team.apply(&parse_ops("L 「Money」 「Wang · ten more guards」\nL 「Money」 「Waiting for the supplier's price」\nL 「Money」 「Prototype by Friday 12th」\nL 「Money」 「10 people」\nQ 「Money」 「Any other questions?」"));
        let of = |label: &str| candidates(&team, Scene::Team).into_iter().find(|c| c.id == id(&team, label)).unwrap().allowed;
        assert!(!of("Wang · ten more guards").contains(&col(Role::Blocker)));
        assert!(of("Waiting for the supplier's price").contains(&col(Role::Blocker)));
        assert!(of("Prototype by Friday 12th").contains(&col(Role::Milestone)));
        assert!(!of("10 people").contains(&col(Role::Milestone)));
        let general = |label: &str| candidates(&team, Scene::General).into_iter().find(|c| c.id == id(&team, label)).unwrap().allowed;
        assert_eq!(general("Any other questions?"), [Place::Keep]);
        // A scene without a decision column offers none.
        assert!(!candidates(&g, Scene::Team).iter().any(|c| c.allowed.contains(&col(Role::Action))));
    }

    #[test]
    fn the_grammar_holds_every_note_to_its_places_and_answers_are_checked() {
        let g = board();
        let batch: Vec<Candidate> = candidates(&g, Scene::General).into_iter().filter(|c| c.allowed.len() > 1).collect();
        let grammar = grammar(&batch);
        assert!(grammar.starts_with("root ::= l0 l1"));
        assert!(grammar.contains(&format!("\"{} \" (\"keep\" | \"decision\")", id(&g, "Decided: build cost 12.50 euro"))));
        let answer = format!("{} decision\n{} chat\n{} given\n", id(&g, "Undercut the shops?"), id(&g, "thanks, coffee first"), id(&g, "Price 25 euro"));
        let places = parse_places(&answer, &batch);
        assert!(!places.contains_key(&id(&g, "Undercut the shops?")), "a question is never a decision");
        assert_eq!(places[&id(&g, "thanks, coffee first")], Place::Drop);
        assert_eq!(places[&id(&g, "Price 25 euro")], Place::Column(Role::Given));
    }

    #[test]
    fn the_strip_is_made_of_the_notes_themselves_and_empty_columns_are_not_made() {
        let g = board();
        let mut places = HashMap::new();
        places.insert(id(&g, "Decided: build cost 12.50 euro"), Place::Column(Role::Decision));
        places.insert(id(&g, "Price 25 euro"), Place::Column(Role::Given));
        places.insert(id(&g, "Undercut the shops?"), Place::Column(Role::Open));
        places.insert(id(&g, "thanks, coffee first"), Place::Drop);
        let (after, done) = build(&g, Scene::General, true, &places);
        assert_eq!(done.columns, ["decision", "open", "given"], "no To do: nothing went there");
        let titles: Vec<&str> = after.nodes.iter().take(3).map(|n| n.label.as_str()).collect();
        assert_eq!(titles, ["Decided", "Open", "Given"], "the strip first, in the scene's order");
        let decision = node(&after, "Decided: build cost 12.50 euro");
        assert_eq!(decision.id, id(&g, "Decided: build cost 12.50 euro"), "the same node, moved");
        assert_eq!(after.nodes.iter().find(|n| Some(&n.id) == decision.parent.as_ref()).unwrap().label, "Decided");
        assert_eq!(decision.extra.get(FROM), Some(&json!("Money")));
        assert!(!after.nodes.iter().any(|n| n.label == "thanks, coffee first"));
        // Every word on the board was there before, but the columns' titles.
        for n in &after.nodes {
            assert!(g.nodes.iter().any(|o| o.label == n.label) || ["Decided", "Open", "Given"].contains(&n.label.as_str()), "{}", n.label);
        }
        // Near-identical notes are one; the opposite stays.
        assert!(after.nodes.iter().any(|n| n.label == "rubber case"));
        assert!(after.nodes.iter().any(|n| n.label == "no rubber case"), "negation keeps it");
        // Nothing in any column: no strip at all.
        let (plain, none) = build(&g, Scene::General, true, &HashMap::new());
        assert!(none.columns.is_empty());
        assert!(!plain.nodes.iter().any(|n| n.extra.contains_key(STRIP)));
    }

    #[test]
    fn a_topic_the_live_board_named_as_a_column_becomes_it_and_a_second_tidy_changes_nothing() {
        let mut g = Graph::default();
        g.apply(&parse_ops("T 「人手」\nL 「人手」 「客服加 6 人」\nT 「决定」\nL 「决定」 「保安两班倒」\nT 「阻塞」\nQ 「阻塞」 「宿舍不够」"));
        let mut places = HashMap::new();
        places.insert(id(&g, "客服加 6 人"), Place::Column(Role::Decision));
        let (once, done) = build(&g, Scene::Team, false, &places);
        assert_eq!(done.columns, ["decision", "blocker"]);
        assert_eq!(once.nodes[0].label, "决定");
        assert_eq!(once.nodes.iter().filter(|n| n.parent.as_deref() == Some(once.nodes[0].id.as_str())).count(), 2);
        let (twice, _) = build(&once, Scene::Team, false, &HashMap::new());
        assert_eq!(twice, once);
    }

    #[test]
    fn same_points_need_the_same_words_or_meaning_and_never_differ_in_sign_or_number() {
        let n = |label: &str, kind| NodeData { id: "x".into(), label: label.into(), aliases: vec![], kind, parent: None, group: None, marks: vec![], icon: None, ink: "ink".into(), extra: Map::new() };
        assert!(same_point(&n("Rubber case.", Kind::Item), &n("rubber case", Kind::Item)));
        assert!(!same_point(&n("use a rubber case", Kind::Item), &n("don't use a rubber case", Kind::Item)));
        assert!(!same_point(&n("price 25 euro", Kind::Item), &n("price 26 euro", Kind::Item)));
        assert!(!same_point(&n("rubber case?", Kind::Question), &n("rubber case", Kind::Item)));
        let mut struck = n("rubber case", Kind::Item);
        struck.marks.push("划掉".into());
        assert!(!same_point(&struck, &n("rubber case", Kind::Item)));
    }

    #[test]
    fn a_remote_board_is_put_in_form_by_its_markers() {
        let g = board();
        let places = place_by_markers(&g, Scene::General);
        assert_eq!(places.get(&id(&g, "Decided: build cost 12.50 euro")), Some(&Place::Column(Role::Decision)));
        assert_eq!(places.get(&id(&g, "Sarah · send the figures")), Some(&Place::Column(Role::Action)));
        assert_eq!(places.len(), 2);
        let told = remote_instructions(Scene::Engineering, true);
        assert!(told.contains("- T Decision:") && told.contains("- T Open questions:") && told.contains("- T Actions:"));
    }

    #[test]
    fn a_local_classification_asks_under_the_grammar_and_can_be_cancelled() {
        let g = board();
        let decided = id(&g, "Decided: build cost 12.50 euro");
        let price = id(&g, "Price 25 euro");
        let provider = Provider::Scripted(std::sync::Arc::new(move |_said: &str| Ok(format!("{price} given\n{decided} decision\n"))));
        let mut seen = vec![];
        let places = classify(&provider, &g, &[], Scene::General, true, &|| false, &mut |d, n| seen.push((d, n))).unwrap().unwrap();
        assert_eq!(seen, [(0, 1), (1, 1)]);
        assert_eq!(places.len(), 2);
        assert!(classify(&provider, &g, &[], Scene::General, true, &|| true, &mut |_, _| {}).unwrap().is_none());
    }
}
