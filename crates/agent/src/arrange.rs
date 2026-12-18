//! A local model's tidy of the board, asked for with the Tidy button: it only arranges the notes already on the
//! board, by id, never writing one again. From the v5c extractive rewrite (#387): a 4B model retyping a board mixed
//! up numbers, owners and options however it was told not to, so here it writes ids, under a grammar, and only
//! moves notes, merges duplicates and adds short topic headings. A note it leaves out stays where it was.
//!
//! It answers without thinking, held to the grammar, so a board of fifty notes is a few hundred tokens of answer.
//! A board too big for the context window is arranged in parts, topic by topic, and can be cancelled between parts
//! and during one.

use crate::consolidate::{applies_to, cut_off, kept_enough, normal, set_status, HISTORY_LINES};
use crate::{Provider, Utterance};
use alcyo_board::graph::{shown_label, status_of_node, Graph, Kind, Node, NodeData};
use anyhow::{bail, Result};
use serde_json::{json, Map, Value};
use std::collections::HashSet;

const ARRANGE: [&str; 2] = [include_str!("../skills/board-consolidate/arrange.zh.md"), include_str!("../skills/board-consolidate/arrange.en.md")];

/// The discussion is never shortened below this many lines: with less the rewrite would only guess.
const LOCAL_FEWEST_LINES: usize = 8;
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
/// heading of at most six words in quotes, with notes merged into it. No status: Qwen3-4B marked as decided what
/// nobody decided ("Which one was mine?", "etcetera"), 13 of 147 matching a decision or action of the AMI gold in
/// v5b, and in a loop whole topics at once (#400); what a line-by-line turn drew stays as it was. Every
/// repetition is of a named rule and bounded by the board, so a model that falls into repeating itself stops at a
/// board's worth of lines rather than at the end of its room, and llama.cpp takes it ([`GRAMMAR_REPEATS`]).
fn id_grammar(graph: &Graph) -> String {
    let topics: Vec<&str> = graph.nodes.iter().filter(|n| n.kind == Kind::Topic).map(|n| n.id.as_str()).collect();
    let ids: Vec<&str> = graph.nodes.iter().map(|n| n.id.as_str()).collect();
    let most_details = graph.nodes.iter().map(|n| graph.nodes.iter().filter(|m| m.parent.as_deref() == Some(n.id.as_str())).count()).max().unwrap_or(0);
    let heading = if topics.is_empty() { "title" } else { "(topicid | title)" };
    let mut grammar = format!(
        r#"
root ::= topic {more_topics} "\n"?
next-topic ::= "\n" "\n"? topic
topic ::= "T " {heading} {points}
point ::= "\n  " ("L " | "Q ") note {details}
detail ::= "\n    " ("K " | "L " | "Q ") note
note ::= id {merges}
merge ::= " +" id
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
                    picks.push(Pick { depth: 0, kind, id: None, title: Some(title), merged: vec![] });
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
        let mut in_form = true;
        for word in words {
            if let Some(other) = word.strip_prefix('+') {
                // A merge naming no note on the board merges nothing.
                if let Some(other) = known(other).filter(|other| other.id != node.id && !merged.contains(&other.id)) {
                    merged.push(other.id.clone());
                }
            } else if !matches!(word, "decided" | "action" | "open") {
                // A status, as an older prompt asked for, is not read; other words are not the form.
                in_form = false;
            }
        }
        if !in_form {
            merged.clear();
        }
        picks.push(Pick { depth: indent / 2, kind, id: Some(node.id.clone()), title: None, merged });
    }
    picks
}

/// The board a local rewrite arranged: every note it kept is the node it was, under its id, with its words, who
/// raised it, its marks and its ink, word for word; only where it stands and its kind change. A note
/// merged into another leaves its words as an alias of that one, and its marks, speaker and decision where that one
/// has none. A new heading is the only new node. A note the rewrite left out, and did not merge into another, stays
/// where it was: a local rewrite moves, merges and marks notes, and never drops one.
pub fn arrange(old: &Graph, picks: &[Pick]) -> Result<Graph> {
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
                // A decision is not turned back into a question by the line it is written on.
                if decided(&data) && data.kind == Kind::Question && node.kind != Kind::Question {
                    data.kind = node.kind;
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

/// The instructions for a local tidy: arrange the notes, keeping the board's own grouping where it makes sense.
fn arrange_instructions(english: bool) -> String {
    let own = if english { "\nKeep the board's own grouping where it makes sense." } else { "\n白板上已有的分组合理的就保留。" };
    format!("{}{own}", ARRANGE[usize::from(english)])
}

/// The most tokens a line of an arrangement takes: an indent, a tag, an id and a status come to about seven in
/// Qwen3's tokenizer, which writes each digit on its own (6.6 a line over 595 rewrites of v5b, #400).
const LINE_TOKENS: u64 = 9;
/// The most tokens a new heading takes, quotes and six words.
const HEADING_TOKENS: u64 = 16;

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
fn in_parts<'a>(provider: &Provider, graph: &Graph, history: &'a [Utterance], english: bool, instructions: &str) -> Vec<(Graph, &'a [Utterance], Option<u64>)> {
    let room = answer_room(graph);
    if let Some((heard, free)) = heard_that_fits(provider, &id_outline(graph), history, english, instructions, room) {
        return vec![(graph.clone(), heard, free)];
    }
    let Some((first, second)) = halves(graph) else { return vec![] };
    let mut parts = in_parts(provider, &first, history, english, instructions);
    parts.extend(in_parts(provider, &second, history, english, instructions));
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

/// The messages that ask for an arrangement: the board by ids, and the discussion so far.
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

/// One part asked of the local model, under `grammar`, in [`answer_room`], kept to its whole lines if cut off. A
/// request the server turns away for its length is tried once more with half the discussion.
fn ask_local(provider: &Provider, graph: &Graph, heard: &[Utterance], english: bool, instructions: &str, grammar: &str) -> Result<Value> {
    let board = id_outline(graph);
    let room = answer_room(graph) as u32;
    let ask = |heard: &[Utterance]| provider.chat_reply_thinking(&asking(&board, heard, english, instructions), room, "none", false, Some(grammar));
    let mut reply = match ask(heard) {
        Ok(reply) => reply,
        Err(e) if heard.len() > LOCAL_FEWEST_LINES && format!("{e:#}").contains("context") => ask(&heard[heard.len() / 2..])?,
        Err(e) => return Err(e),
    };
    whole_lines(&mut reply);
    if cut_off(&reply) {
        bail!("the arrangement came back empty, so the board is left as it was");
    }
    Ok(reply)
}

/// What a local tidy came to.
pub struct Arranged {
    pub graph: Graph,
    pub outline: String,
    pub parts: usize,
}

/// The board arranged by the local model, part by part. `None` when the board is no outline to arrange (no topic, or
/// an imported page on it), or when `cancelled` says so between parts. `progress` hears each part as it starts:
/// (parts done, parts in all).
pub fn arrange_board(provider: &Provider, graph: &Graph, history: &[Utterance], english: bool, cancelled: &dyn Fn() -> bool, progress: &mut dyn FnMut(usize, usize)) -> Result<Option<Arranged>> {
    if !applies_to(graph) {
        return Ok(None);
    }
    let _purpose = alcyo_diag::Purpose::set("tidy");
    let instructions = arrange_instructions(english);
    let parts = in_parts(provider, graph, history, english, &instructions);
    if parts.is_empty() {
        bail!("even one topic of the board does not fit the local model's context, so the board is left as it was");
    }
    let mut picks = vec![];
    let mut outlines = vec![];
    for (done, (part, heard, _free)) in parts.iter().enumerate() {
        if cancelled() {
            return Ok(None);
        }
        progress(done, parts.len());
        let reply = ask_local(provider, part, heard, english, &instructions, &id_grammar(part))?;
        let outline = crate::strip_thinking(crate::message(&reply)?).to_string();
        let mut found = parse_picks(&outline, part);
        // A merge stands only for notes that say the same near enough word for word, or by a strict cosine with no
        // difference in negation or numbers: the model's word alone merged opposing options (v5c).
        let node = |id: &str| part.nodes.iter().find(|n| n.id == id);
        for pick in &mut found {
            let Some(kept) = pick.id.as_deref().and_then(node) else { continue };
            pick.merged.retain(|other| node(other).is_some_and(|other| crate::strip::same_point(kept, other)));
        }
        picks.extend(found);
        outlines.push(outline);
    }
    if cancelled() {
        return Ok(None);
    }
    progress(parts.len(), parts.len());
    let rebuilt = arrange(graph, &picks)?;
    if !kept_enough(graph, &rebuilt) {
        bail!("the arrangement kept {} of the board's {} nodes, too few to trust, so the board is left as it was", rebuilt.nodes.len(), graph.nodes.len());
    }
    Ok(Some(Arranged { graph: rebuilt, outline: outlines.join("\n\n"), parts: parts.len() }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use alcyo_board::graph::parse_ops;

    fn board() -> Graph {
        let mut g = Graph::default();
        g.apply(&parse_ops("T 「Room needs」\nL 「Room needs」 「Reading room needed」\nK 「Room needs」 「Max 18 people」\nT 「Printers」\nL 「Printers」 「One networked printer for 15 people」\nK 「Printers」 「Reading room max 18 people, 15 in」"));
        g
    }

    #[test]
    fn picks_name_only_notes_on_the_board_and_their_merges() {
        let g = board();
        let picks = parse_picks("T n1\n  L n2 +n6\n    K n3\n  L n99\nT \"Equipment\"\n  L n5\nT n2", &g);
        assert_eq!(picks.len(), 5, "n99 is not on the board, and n2 is no topic: {picks:?}");
        assert_eq!(picks[1].merged, ["n6"]);
        assert_eq!(picks[3].title.as_deref(), Some("Equipment"));
    }

    #[test]
    fn an_arrangement_moves_and_merges_notes_but_writes_none_and_drops_none() {
        let g = board();
        let picks = parse_picks("T n1\n  L n2\n    K n3 +n6\nT \"Equipment\"\n  L n5", &g);
        let after = arrange(&g, &picks).unwrap();
        // Every old note is there word for word, or merged into one that is, as its alias.
        for node in &g.nodes {
            let kept = after.nodes.iter().find(|n| n.id == node.id);
            match kept {
                Some(kept) => assert_eq!(kept.label, node.label),
                None => assert!(after.nodes.iter().any(|n| n.aliases.contains(&node.label)), "{} went", node.label),
            }
        }
        // n4, the topic Printers, was left out: it stays.
        assert!(after.nodes.iter().any(|n| n.id == "n4"));
        // The only new words are the heading.
        let new: Vec<&str> = after.nodes.iter().filter(|n| !g.nodes.iter().any(|m| m.id == n.id)).map(|n| n.label.as_str()).collect();
        assert_eq!(new, ["Equipment"]);
        let printer = after.nodes.iter().find(|n| n.id == "n5").unwrap();
        assert_eq!(after.nodes.iter().find(|n| Some(&n.id) == printer.parent.as_ref()).unwrap().label, "Equipment");
    }

    #[test]
    fn a_local_tidy_is_asked_under_the_grammar_and_can_be_cancelled() {
        let asked = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let count = asked.clone();
        let provider = Provider::Scripted(std::sync::Arc::new(move |_said: &str| {
            count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Ok("T n1\n  L n2\n    K n3 +n6\nT n4\n  L n5".to_string())
        }));
        let mut seen = vec![];
        let done = arrange_board(&provider, &board(), &[], true, &|| false, &mut |d, n| seen.push((d, n))).unwrap().unwrap();
        assert_eq!(seen, [(0, 1), (1, 1)]);
        // n6 says more than n3 (and another number): the model's merge does not stand.
        assert_eq!(done.graph.nodes.len(), 6);
        assert_eq!(asked.load(std::sync::atomic::Ordering::SeqCst), 1);
        let none = arrange_board(&provider, &board(), &[], true, &|| true, &mut |_, _| {}).unwrap();
        assert!(none.is_none());
        assert_eq!(asked.load(std::sync::atomic::Ordering::SeqCst), 1, "cancelled before asking");
    }

    #[test]
    fn the_grammar_lists_every_id() {
        let grammar = id_grammar(&board());
        assert!(grammar.contains("root ::="));
        assert!(grammar.contains("topicid ::="));
    }
}
