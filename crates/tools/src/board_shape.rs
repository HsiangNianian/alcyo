//! How concise and structured a board is, against the board agreed for every meeting (alcyo_agent::scene): about 15
//! to 40 points, statements rather than quotes, no small talk, and what was decided, is to do or is still open in the
//! strip across the top. Written into agent-eval's and tidy-eval's rows as `shape`, and read by
//! eval/bench/board-spec-2612/analyse.py.
//!
//! Small talk and quotes are judged by rule, crudely and the same for every board, so a change shows; neither is a
//! judgement of any one point.

use alcyo_agent::strip::{role_of, STRIP};
use alcyo_board::graph::{status_of_node, Graph, Kind, Node};
use anyhow::{Context, Result};
use serde_json::{json, Value};
use std::path::PathBuf;

/// `board-shape <rows.json> [<field>...]`: one JSON line per row, `{"id", <field>: shape, ...}`, for each field named
/// (`graph` when none is), as agent-eval and tidy-eval write rows.
pub fn run(mut args: impl Iterator<Item = String>) -> Result<()> {
    let input = PathBuf::from(args.next().context("board-shape <rows.json> [<field>...]")?);
    let mut fields: Vec<String> = args.collect();
    if fields.is_empty() {
        fields.push("graph".into());
    }
    let rows: Vec<Value> = serde_json::from_slice(&std::fs::read(&input).with_context(|| input.display().to_string())?)?;
    for row in rows {
        let mut out = json!({ "id": row["id"] });
        for field in &fields {
            if row[field.as_str()].is_object() {
                let graph: Graph = serde_json::from_value(row[field.as_str()].clone()).with_context(|| format!("{}: {field}", row["id"]))?;
                out[field.as_str()] = shape(&graph);
            }
        }
        println!("{out}");
    }
    Ok(())
}

/// Words that by themselves say nothing: a point made only of these (and punctuation) is small talk.
const FILLER_EN: [&str; 52] = [
    "okay", "ok", "yeah", "yes", "yep", "no", "nope", "right", "alright", "um", "uh", "hmm", "mm", "mhm", "so", "well", "thanks", "thank", "you", "good",
    "great", "cool", "sure", "fine", "lets", "let's", "see", "i", "think", "exactly", "anyway", "hello", "hi", "bye", "oh", "ah", "and", "the", "a", "that",
    "it", "is", "this", "was", "we", "just", "now", "then", "nice", "agreed", "true", "maybe",
];
const FILLER_ZH: [&str; 40] = [
    "好的", "好", "嗯", "啊", "哦", "呃", "对", "对对", "是", "是的", "行", "可以", "谢谢", "哈哈", "那个", "然后", "就是", "我看看", "看看", "没问题", "明白", "你好", "大家好", "再见",
    "这个", "那", "吧", "呢", "吗", "了", "的", "我", "你", "我们", "一下", "其实", "反正", "所以", "还有", "这样",
];

fn points(graph: &Graph) -> Vec<&Node> {
    graph.nodes.iter().filter(|n| !matches!(n.kind, Kind::Topic | Kind::Region | Kind::Clip) && !n.label.trim().is_empty()).collect()
}

/// Whether a point is small talk: nothing left once its filler words go.
pub fn chit_chat(label: &str) -> bool {
    let lower = label.to_lowercase();
    if lower.chars().any(|c| alcyo_board::graph::is_han(c)) {
        let mut rest: String = lower.chars().filter(|c| alcyo_board::graph::is_han(*c) || c.is_alphanumeric()).collect();
        let mut fillers: Vec<&str> = FILLER_ZH.to_vec();
        fillers.sort_by_key(|f| std::cmp::Reverse(f.chars().count()));
        for f in fillers {
            rest = rest.replace(f, "");
        }
        return rest.chars().count() <= 1;
    }
    let words: Vec<&str> = lower.split(|c: char| !(c.is_alphanumeric() || c == '\'')).filter(|w| !w.is_empty()).collect();
    !words.is_empty() && words.iter().all(|w| FILLER_EN.contains(w))
}

/// Whether a point reads as words as said rather than a statement: it speaks as I or you.
pub fn quote(label: &str) -> bool {
    let lower = label.to_lowercase();
    if lower.chars().any(|c| alcyo_board::graph::is_han(c)) {
        return ["我觉得", "我认为", "我想", "你们", "我们要", "我这边", "你这边", "咱们"].iter().any(|w| lower.contains(w));
    }
    lower.split(|c: char| !(c.is_alphanumeric() || c == '\'')).any(|w| matches!(w, "i" | "i'm" | "i'd" | "i'll" | "i've" | "me" | "my" | "you" | "your" | "we're" | "we'll" | "let's"))
}

/// The topmost node above a node.
fn root<'a>(graph: &'a Graph, node: &'a Node) -> &'a Node {
    let mut at = node;
    for _ in 0..graph.nodes.len() {
        match at.parent.as_deref().and_then(|p| graph.nodes.iter().find(|n| n.id == p)) {
            Some(p) => at = p,
            None => break,
        }
    }
    at
}

/// The board's shape: points and topics, small talk and quotes, the strip's columns and the points in them, and the
/// points the live board marked as decided, to do or open.
pub fn shape(graph: &Graph) -> Value {
    let pts = points(graph);
    let topics = graph.nodes.iter().filter(|n| n.kind == Kind::Topic).count();
    let columns: Vec<&str> = graph.nodes.iter().filter(|n| n.kind == Kind::Topic && n.extra.contains_key(STRIP)).filter_map(|n| role_of(n)).map(|r| r.id()).collect();
    let mut in_strip = json!({});
    for p in &pts {
        let top = root(graph, p);
        if let Some(role) = role_of(top).filter(|_| top.id != p.id) {
            let n = in_strip[role.id()].as_u64().unwrap_or(0);
            in_strip[role.id()] = json!(n + 1);
        }
    }
    let strip_points: u64 = in_strip.as_object().map(|m| m.values().filter_map(Value::as_u64).sum()).unwrap_or(0);
    let decided = pts.iter().filter(|n| status_of_node(n).is_some_and(|s| matches!(s, "结论" | "Decided" | "Decision"))).count();
    let todo = pts.iter().filter(|n| n.icon.as_deref() == Some("待办")).count();
    let open = pts.iter().filter(|n| n.kind == Kind::Question).count();
    json!({
        "points": pts.len(),
        "topics": topics,
        "chit_chat": pts.iter().filter(|n| chit_chat(&n.label)).count(),
        "quotes": pts.iter().filter(|n| quote(&n.label)).count(),
        "strip_columns": columns,
        "strip_points": strip_points,
        "in_strip": in_strip,
        "marked": { "decided": decided, "todo": todo, "open": open },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_talk_and_quotes_by_rule() {
        for said in ["Okay.", "yeah, right", "Thank you", "好的好的", "嗯，对", "我看看"] {
            assert!(chit_chat(said), "{said}");
        }
        for point in ["Price 25 euro", "rubber case", "电梯每月维护两次", "OK button in the middle"] {
            assert!(!chit_chat(point), "{point}");
        }
        assert!(quote("I think we should go for the LCD"));
        assert!(quote("我觉得要加人"));
        assert!(!quote("LCD screen on the flip"));
    }
}
