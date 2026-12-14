//! A Tidy for a local model with an embedding model's help, for the embedding benchmark (eval/bench/embed-2612); the
//! app does not use it. The v5c local tidy, asked to arrange a whole board, merged opposing options into one; here
//! the board model never sees the board. The embedding model proposes, the board model only answers one narrow
//! question at a time, held to a grammar:
//!
//! - two points close in meaning: the same, different, or opposite? Merged only on "same", and not even then when
//!   one is negated and the other not, or they hold different numbers ([`crate::semantic::differs`]);
//! - a point under no topic and the topic nearest it in meaning: does it belong there? Moved only on "belongs".
//!
//! Nothing is written that was not on the board: a merge keeps one point's words and the other's as an alias
//! (`alcyo_board::tidy::fold_into`), a move only changes the parent.

use crate::semantic::{differs, dot, root_of, Semantic};
use crate::{message, Provider};
use alcyo_board::graph::{Graph, Kind, Node};
use anyhow::Result;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::time::Instant;

#[derive(Clone, Debug)]
pub struct Options {
    /// Two points at least this close are asked about.
    pub pair_min: f32,
    /// A point under no topic is asked about the nearest topic at least this close.
    pub orphan_min: f32,
    /// The most pairs asked about on one board, the closest first.
    pub max_pairs: usize,
}

impl Default for Options {
    fn default() -> Self {
        Self { pair_min: 0.85, orphan_min: 0.5, max_pairs: 40 }
    }
}

pub struct Tidied {
    pub graph: Graph,
    /// Each question asked: the two texts, their cosine, the answer and what was done.
    pub asked: Vec<Value>,
    pub merged: Vec<(String, String)>,
    pub attached: Vec<(String, String)>,
    pub embed_ms: f64,
    pub ms: u128,
}

fn point(kind: Kind) -> bool {
    matches!(kind, Kind::Item | Kind::Note | Kind::Question)
}

/// A point alone at the top of the board: under nothing, with nothing under it. A question at the top is not one, as a
/// small model heads a thread with it.
pub fn orphan(g: &Graph, n: &Node) -> bool {
    n.parent.as_deref().is_none_or(|p| !g.nodes.iter().any(|x| x.id == p)) && matches!(n.kind, Kind::Node | Kind::Item | Kind::Note) && g.children(&n.id).next().is_none()
}

fn decided(n: &Node) -> bool {
    n.marks.iter().any(|m| m == "星标") || alcyo_board::graph::status_of_node(n).is_some()
}

fn descends(g: &Graph, ancestor: &str, id: &str) -> bool {
    let mut at = g.nodes.iter().find(|n| n.id == id).and_then(|n| n.parent.clone());
    for _ in 0..32 {
        match at {
            Some(p) if p == ancestor => return true,
            Some(p) => at = g.nodes.iter().find(|n| n.id == p).and_then(|n| n.parent.clone()),
            None => return false,
        }
    }
    false
}

/// One question under a grammar of the given answers; the answer, or "" when the reply had none.
fn ask(provider: &Provider, system: &str, user: &str, answers: &[&str]) -> Result<String> {
    let grammar = format!("root ::= {}\n", answers.iter().map(|a| format!("\"{a}\"")).collect::<Vec<_>>().join(" | "));
    let messages = vec![json!({ "role": "system", "content": system }), json!({ "role": "user", "content": user })];
    let reply = provider.chat_reply_thinking(&messages, 8, "none", false, Some(&grammar))?;
    let text = message(&reply)?.trim().to_lowercase();
    Ok(answers.iter().find(|a| text.starts_with(**a)).map_or(String::new(), |a| a.to_string()))
}

const PAIR_EN: &str = "You compare two notes from a meeting's whiteboard. Answer with one word. same: they say the same thing, so either could go with nothing lost. different: they are about different things, or one holds a detail (a name, number, reason or condition) the other lacks. opposite: one reverses the other, or they are rival choices (do X / don't do X; option A / option B).";
const PAIR_ZH: &str = "你比较会议白板上的两条笔记，只回答一个词。same：说的是同一件事，删掉任意一条都不丢信息。different：说的是不同的事，或者一条有另一条没有的细节（人名、数字、原因、条件）。opposite：一条与另一条相反，或是互相竞争的选项（做 X / 不做 X；方案 A / 方案 B）。";
const ORPHAN_EN: &str = "A note on a meeting's whiteboard is under no topic. Does it belong under the topic shown? Answer with one word: belongs or not.";
const ORPHAN_ZH: &str = "会议白板上有一条笔记不在任何话题下。它属于下面这个话题吗？只回答一个词：belongs 或 not。";

/// The board tidied as the module says, from the board after the rule pass.
pub fn tidy(provider: &Provider, sem: &Semantic, graph: &Graph, english: bool, options: &Options) -> Result<Tidied> {
    let started = Instant::now();
    let mut g = graph.clone();
    let mut asked = vec![];
    let embed_before = sem.embed_ms();
    let label = |g: &Graph, id: &str| g.nodes.iter().find(|n| n.id == id).map_or(String::new(), |n| n.label.clone());
    // Near duplicates.
    let points: Vec<&Node> = g.nodes.iter().filter(|n| point(n.kind) && !n.label.trim().is_empty()).collect();
    let vectors = sem.vectors(&points.iter().map(|n| sem.similar(&n.label)).collect::<Vec<_>>())?;
    let mut pairs: Vec<(usize, usize, f32)> = vec![];
    for i in 0..points.len() {
        for j in i + 1..points.len() {
            let c = dot(&vectors[i], &vectors[j]);
            if c >= options.pair_min && !descends(&g, &points[i].id, &points[j].id) && !descends(&g, &points[j].id, &points[i].id) {
                pairs.push((i, j, c));
            }
        }
    }
    pairs.sort_by(|a, b| b.2.total_cmp(&a.2));
    pairs.truncate(options.max_pairs);
    let order: HashMap<String, usize> = g.nodes.iter().enumerate().map(|(i, n)| (n.id.clone(), i)).collect();
    let mut into: HashMap<String, String> = HashMap::new();
    let mut merged = vec![];
    for (i, j, cos) in pairs {
        let (a, b) = (points[i], points[j]);
        if into.contains_key(&a.id) || into.contains_key(&b.id) {
            continue;
        }
        let topic = |n: &Node| label(&g, &root_of(&g, &n.id));
        let user = if english {
            format!("Topic: {}\nNote 1: {}\nTopic: {}\nNote 2: {}", topic(a), a.label, topic(b), b.label)
        } else {
            format!("话题：{}\n笔记 1：{}\n话题：{}\n笔记 2：{}", topic(a), a.label, topic(b), b.label)
        };
        let answer = ask(provider, if english { PAIR_EN } else { PAIR_ZH }, &user, &["same", "different", "opposite"])?;
        let differ = differs(&a.label, &b.label);
        // The earlier keeps its words, as the rule pass does, unless only the later is settled.
        let (keep, drop) = if decided(b) && !decided(a) || order[&b.id] < order[&a.id] { (b, a) } else { (a, b) };
        let action = match (answer.as_str(), differ) {
            // A point others were merged into is not merged in turn: one step at a time.
            ("same", None) if into.values().any(|k| k == &drop.id) => "skipped",
            ("same", None) => {
                into.insert(drop.id.clone(), keep.id.clone());
                merged.push((drop.id.clone(), keep.id.clone()));
                "merged"
            }
            ("same", Some(why)) => why,
            _ => "left",
        };
        asked.push(json!({ "kind": "pair", "a": a.label, "b": b.label, "a_id": a.id, "b_id": b.id, "cos": cos, "answer": answer, "action": action }));
    }
    alcyo_board::tidy::fold_into(&mut g, &into);
    // Points under no topic, and the topic nearest each.
    // Where a point can go: a topic, or a question heading a thread, at the top of the board.
    let topics: Vec<Node> = g.nodes.iter().filter(|n| matches!(n.kind, Kind::Topic | Kind::Question) && n.parent.is_none()).cloned().collect();
    let orphans: Vec<Node> = g.nodes.iter().filter(|n| orphan(&g, n) && !n.label.trim().is_empty()).cloned().collect();
    let mut attached = vec![];
    if !topics.is_empty() && !orphans.is_empty() {
        // A topic by its title and what is under it, as the context ranking reads it.
        let mut members: Vec<(usize, Node)> = vec![];
        for (t, topic) in topics.iter().enumerate() {
            members.extend(g.nodes.iter().filter(|n| n.id == topic.id || descends(&g, &topic.id, &n.id)).map(|n| (t, n.clone())));
        }
        let tv = sem.vectors(&members.iter().map(|(_, n)| sem.similar(&n.label)).collect::<Vec<_>>())?;
        let ov = sem.vectors(&orphans.iter().map(|n| sem.similar(&n.label)).collect::<Vec<_>>())?;
        for (o, v) in orphans.iter().zip(&ov) {
            let mut best: Vec<f32> = vec![f32::NEG_INFINITY; topics.len()];
            for ((t, _), x) in members.iter().zip(&tv) {
                best[*t] = best[*t].max(dot(v, x));
            }
            let Some((t, cos)) = best.iter().copied().enumerate().max_by(|a, b| a.1.total_cmp(&b.1)) else { continue };
            if cos < options.orphan_min {
                continue;
            }
            let topic = &topics[t];
            let under: Vec<String> = g.children(&topic.id).take(3).map(|n| n.label.clone()).collect();
            let user = if english {
                format!("Topic: {}\nAlready under it: {}\nNote: {}", topic.label, under.join("; "), o.label)
            } else {
                format!("话题：{}\n已在其下：{}\n笔记：{}", topic.label, under.join("；"), o.label)
            };
            let answer = ask(provider, if english { ORPHAN_EN } else { ORPHAN_ZH }, &user, &["belongs", "not"])?;
            let moved = answer == "belongs";
            if moved {
                if let Some(n) = g.nodes.iter_mut().find(|n| n.id == o.id) {
                    n.parent = Some(topic.id.clone());
                    if n.kind == Kind::Node {
                        n.kind = Kind::Item;
                    }
                }
                attached.push((o.id.clone(), topic.id.clone()));
            }
            asked.push(json!({ "kind": "orphan", "a": o.label, "b": topic.label, "a_id": o.id, "b_id": topic.id, "cos": cos, "answer": answer, "action": if moved { "attached" } else { "left" } }));
        }
    }
    g.apply(&[]);
    Ok(Tidied { graph: g, asked, merged, attached, embed_ms: sem.embed_ms() - embed_before, ms: started.elapsed().as_millis() })
}
