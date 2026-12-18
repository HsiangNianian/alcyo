//! Tidying a board by rule, without a model: the first step of the Tidy button, for every board and every model.
//!
//! A board drawn line by line by a small local model piles up (TestFlight 0.36.0: six topics, four of them empty,
//! "Reading room needed — max 18 people…" four times over). Two things are certain enough to do without asking
//! anyone:
//!
//! - a topic with nothing under it and nothing linked to it goes;
//! - a point that says what another says, near enough word for word, is folded into the earlier one: the earlier
//!   keeps its words, takes the later one's marks and speaker where it has none, keeps the later one's words as an
//!   alias, and takes its sub-points and links.
//!
//! Nothing is written that was not on the board, and nothing is decided by meaning: what only looks alike stays.

use crate::graph::{Graph, Kind, Node};
use std::collections::{HashMap, HashSet};

/// What a tidy by rule did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Cleaned {
    /// The empty topics that went, by id.
    pub empty_topics: Vec<String>,
    /// Each point folded into another: (the one that went, the one it went into).
    pub merged: Vec<(String, String)>,
}

impl Cleaned {
    pub fn changed(&self) -> bool {
        !self.empty_topics.is_empty() || !self.merged.is_empty()
    }
}

/// Two points this alike, by [`likeness`], are the same point.
const SAME: f64 = 0.9;
/// A point shorter than this, in letters, is the same as another only word for word and under the same parent:
/// "Cost" under two options is two things.
const SHORT: usize = 8;

/// The words of a point as compared: lower case, letters and digits only, so "Susan has personal printer, Gisella
/// has one" and "Susan has personal printer; Gisella has one" read the same.
fn normal(text: &str) -> Vec<char> {
    text.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// How alike two normalized texts are, from 0 to 1: one less the edits from one to the other over the longer.
pub fn likeness(a: &[char], b: &[char]) -> f64 {
    let longer = a.len().max(b.len());
    if longer == 0 {
        return 1.0;
    }
    // Too different in length to reach SAME: not worth the edit distance.
    if (a.len().min(b.len()) as f64) < longer as f64 * SAME {
        return a.len().min(b.len()) as f64 / longer as f64;
    }
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.iter().enumerate() {
        let mut diagonal = row[0];
        row[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let above = row[j + 1];
            row[j + 1] = (diagonal + usize::from(ca != cb)).min(row[j] + 1).min(above + 1);
            diagonal = above;
        }
    }
    1.0 - row[b.len()] as f64 / longer as f64
}

/// The kinds of point folded together: the outline's points. Topics, flow nodes, formulas and anything from an
/// imported page are left as they are.
fn point(kind: Kind) -> bool {
    matches!(kind, Kind::Item | Kind::Note | Kind::Question)
}

/// The board tidied by rule, and what was done. The board's order is kept, and every node kept is the node it was.
pub fn clean(graph: &Graph) -> (Graph, Cleaned) {
    let mut g = graph.clone();
    let mut done = Cleaned::default();
    merge_alike(&mut g, &mut done);
    drop_empty_topics(&mut g, &mut done);
    if done.changed() {
        // Groups left with no member go, and hand-drawn strokes on what went with it.
        g.apply(&[]);
    }
    (g, done)
}

fn merge_alike(g: &mut Graph, done: &mut Cleaned) {
    let texts: Vec<Vec<char>> = g.nodes.iter().map(|n| normal(&n.label)).collect();
    // Each node folded away, with the node it was folded into.
    let mut into: HashMap<String, String> = HashMap::new();
    for later in 0..g.nodes.len() {
        if !point(g.nodes[later].kind) || texts[later].is_empty() {
            continue;
        }
        let found = (0..later).find(|&earlier| {
            let (a, b) = (&g.nodes[earlier], &g.nodes[later]);
            if !point(a.kind) || into.contains_key(&a.id) || texts[earlier].is_empty() {
                return false;
            }
            let short = texts[earlier].len().min(texts[later].len()) < SHORT;
            if short {
                return texts[earlier] == texts[later] && a.parent == b.parent;
            }
            // A point is not folded into one under it: its own sub-point saying it again is still its own. Nor is one
            // with other numbers ("price 25" and "price 26" are one letter apart and two prices).
            !descends(g, &a.id, &b.id) && digits(&a.label) == digits(&b.label) && likeness(&texts[earlier], &texts[later]) >= SAME
        });
        if let Some(earlier) = found {
            into.insert(g.nodes[later].id.clone(), g.nodes[earlier].id.clone());
            done.merged.push((g.nodes[later].id.clone(), g.nodes[earlier].id.clone()));
        }
    }
    fold_into(g, &into);
}

/// The runs of digits in a text, in order.
fn digits(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_ascii_digit()).filter(|run| !run.is_empty()).map(str::to_string).collect()
}

/// Fold each node of `into` into the node it maps to: the kept node keeps its words, takes the folded one's words as
/// an alias, its marks and its speaker where it has none, and its sub-points and links. Also used by a tidy that finds
/// duplicates by meaning (`alcyo_agent::embed_tidy`), where a model has said each pair is the same.
pub fn fold_into(g: &mut Graph, into: &HashMap<String, String>) {
    if into.is_empty() {
        return;
    }
    // What each kept node takes from those folded into it, in board order.
    let gone: Vec<Node> = g.nodes.iter().filter(|n| into.contains_key(&n.id)).cloned().collect();
    for other in &gone {
        let keep = &into[&other.id];
        let Some(i) = g.nodes.iter().position(|n| &n.id == keep) else { continue };
        let kept = &mut g.nodes[i];
        for alias in std::iter::once(&other.label).chain(&other.aliases) {
            if *alias != kept.label && !kept.aliases.contains(alias) {
                kept.aliases.push(alias.clone());
            }
        }
        for mark in &other.marks {
            if !kept.marks.contains(mark) {
                kept.marks.push(mark.clone());
            }
        }
        for field in ["by", "byNamed"] {
            if let Some(value) = other.extra.get(field).filter(|_| !kept.extra.contains_key(field)) {
                kept.extra.insert(field.into(), value.clone());
            }
        }
    }
    g.nodes.retain(|n| !into.contains_key(&n.id));
    // Sub-points and links follow to the node kept.
    for node in g.nodes.iter_mut() {
        if let Some(parent) = node.parent.as_ref().and_then(|p| into.get(p)) {
            node.parent = Some(parent.clone());
        }
    }
    let mut seen: HashSet<(String, String)> = HashSet::new();
    let edges = std::mem::take(&mut g.edges);
    for mut edge in edges {
        if let Some(to) = into.get(&edge.from) {
            edge.from = to.clone();
        }
        if let Some(to) = into.get(&edge.to) {
            edge.to = to.clone();
        }
        if edge.from != edge.to && seen.insert((edge.from.clone(), edge.to.clone())) {
            g.edges.push(edge);
        }
    }
}

/// Whether `id` is under `ancestor`.
fn descends(g: &Graph, ancestor: &str, id: &str) -> bool {
    let mut at = g.nodes.iter().find(|n| n.id == id).and_then(|n| n.parent.clone());
    for _ in 0..g.nodes.len() {
        match at {
            Some(p) if p == ancestor => return true,
            Some(p) => at = g.nodes.iter().find(|n| n.id == p).and_then(|n| n.parent.clone()),
            None => return false,
        }
    }
    false
}

fn drop_empty_topics(g: &mut Graph, done: &mut Cleaned) {
    let parents: HashSet<String> = g.nodes.iter().filter_map(|n| n.parent.clone()).collect();
    let linked: HashSet<String> = g.edges.iter().flat_map(|e| [e.from.clone(), e.to.clone()]).collect();
    // A topic someone marked, or drew on, is kept however empty.
    let empty: HashSet<String> = g
        .nodes
        .iter()
        .filter(|n| n.kind == Kind::Topic && !parents.contains(&n.id) && !linked.contains(&n.id) && n.marks.is_empty())
        .map(|n| n.id.clone())
        .collect();
    if empty.is_empty() {
        return;
    }
    done.empty_topics = g.nodes.iter().filter(|n| empty.contains(&n.id)).map(|n| n.id.clone()).collect();
    g.nodes.retain(|n| !empty.contains(&n.id));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::parse_ops;

    fn board(ops: &str) -> Graph {
        let mut g = Graph::default();
        g.apply(&parse_ops(ops));
        g
    }

    fn labels(g: &Graph) -> Vec<&str> {
        g.nodes.iter().map(|n| n.label.as_str()).collect()
    }

    /// The board of the TestFlight 0.36.0 meeting, in short: empty topics, and the same points drawn again and
    /// again by a local model.
    fn piled() -> Graph {
        board(
            "T 「PhD students」
T 「Professors」
T 「University administrators」
L 「University administrators」 「Come up with a plan, possibly if we have time or」
L 「University administrators」 「One networked printer for 15 people」
L 「One networked printer for 15 people」 「Susan has personal printer, Gisella has one」
L 「One networked printer for 15 people」 「One networked printer for 15 people; some have 1」
K 「University administrators」 「Come up with a plan, possibly if we have time」
T 「Room needs」
L 「Room needs」 「Reading room needed」
K 「Reading room needed」 「Where to put people? — 2 people only here half-t」
K 「Reading room needed」 「Where to put people? — 2 people only here half-」
K 「Room needs」 「Reading room needed — max 18 people; only 15 in」
K 「Room needs」 「Reading room needed — max 18 people; only 15 in;」
T 「First split」
L 「First split」 「Split between administration and research」
K 「First split」 「Susan has personal printer; Gisella has one」
K 「First split」 「Depends on security and attendance」
K 「First split」 「Plan depends on security and attendance」",
        )
    }

    #[test]
    fn empty_topics_go_and_the_same_point_drawn_again_is_folded_into_the_first() {
        let before = piled();
        let (after, done) = clean(&before);
        assert_eq!(done.empty_topics.len(), 2, "PhD students and Professors had nothing under them");
        assert!(!labels(&after).contains(&"PhD students") && !labels(&after).contains(&"Professors"));
        let folded: Vec<(&str, &str)> = done
            .merged
            .iter()
            .map(|(gone, kept)| {
                let label = |id: &str| before.nodes.iter().find(|n| n.id == id).unwrap().label.as_str();
                (label(gone), label(kept))
            })
            .collect();
        assert!(folded.contains(&("Come up with a plan, possibly if we have time", "Come up with a plan, possibly if we have time or")));
        assert!(folded.contains(&("Where to put people? — 2 people only here half-", "Where to put people? — 2 people only here half-t")));
        assert!(folded.contains(&("Reading room needed — max 18 people; only 15 in;", "Reading room needed — max 18 people; only 15 in")));
        assert!(folded.contains(&("Susan has personal printer; Gisella has one", "Susan has personal printer, Gisella has one")), "punctuation aside, the same words");
        assert_eq!(folded.len(), 4, "{folded:?}");
        // Alike but not the same: both stay.
        for kept in ["Depends on security and attendance", "Plan depends on security and attendance", "One networked printer for 15 people", "One networked printer for 15 people; some have 1", "Reading room needed"] {
            assert!(labels(&after).contains(&kept), "{kept} stays");
        }
        // Nothing new is written: every label after was a label before.
        assert!(after.nodes.iter().all(|n| before.nodes.iter().any(|m| m.id == n.id && m.label == n.label)));
        // The words folded away are kept as the earlier point's alias.
        let plan = after.nodes.iter().find(|n| n.label == "Come up with a plan, possibly if we have time or").unwrap();
        assert!(plan.aliases.contains(&"Come up with a plan, possibly if we have time".to_string()));
        // Tidy again: nothing more to do.
        let (again, more) = clean(&after);
        assert!(!more.changed());
        assert_eq!(again, after);
    }

    /// A board from (kind, parent, label) rows, ids n1, n2, … in order: written out, as the board's own name
    /// matching would take a near-identical label for the node already there.
    fn rows(rows: &[(&str, Option<usize>, &str)]) -> Graph {
        let nodes: Vec<serde_json::Value> = rows
            .iter()
            .enumerate()
            .map(|(i, (kind, parent, label))| {
                let mut n = serde_json::json!({ "id": format!("n{}", i + 1), "label": label, "kind": kind });
                if let Some(p) = parent {
                    n["parent"] = format!("n{p}").into();
                }
                n
            })
            .collect();
        serde_json::from_value(serde_json::json!({ "nodes": nodes, "nextNode": rows.len() + 1 })).unwrap()
    }

    #[test]
    fn points_with_other_numbers_are_two_points() {
        let g = rows(&[("topic", None, "Budget"), ("item", Some(1), "Production cost is 12.50 euro"), ("item", Some(1), "Production cost is 12.60 euro")]);
        let (after, done) = clean(&g);
        assert!(!done.changed());
        assert_eq!(after.nodes.len(), 3);
    }

    #[test]
    fn a_folded_point_brings_its_marks_speaker_sub_points_and_links() {
        let mut g = rows(&[("topic", None, "方案"), ("item", Some(1), "阅览室最多十八个人"), ("item", Some(1), "阅览室最多十八个人。"), ("note", Some(3), "要预约")]);
        g.edges = serde_json::from_value(serde_json::json!([{ "from": "n3", "to": "n1" }])).unwrap();
        g.nodes[2].marks.push("星标".into());
        g.nodes[2].extra.insert("by".into(), "B".into());
        let (later, earlier) = ("n3".to_string(), "n2".to_string());
        let (after, done) = clean(&g);
        assert_eq!(done.merged, vec![(later.clone(), earlier.clone())]);
        let kept = after.nodes.iter().find(|n| n.id == earlier).unwrap();
        assert_eq!(kept.marks, ["星标"]);
        assert_eq!(kept.extra.get("by").and_then(|v| v.as_str()), Some("B"));
        let note = after.nodes.iter().find(|n| n.label == "要预约").unwrap();
        assert_eq!(note.parent.as_deref(), Some(earlier.as_str()));
        assert_eq!(after.edges.len(), 1);
        assert_eq!(after.edges[0].from, earlier);
        // The first point's speaker is not overwritten by the later one's.
        let mut both = g.clone();
        both.nodes[1].extra.insert("by".into(), "A".into());
        let (after, _) = clean(&both);
        assert_eq!(after.nodes.iter().find(|n| n.id == earlier).unwrap().extra.get("by").and_then(|v| v.as_str()), Some("A"));
    }

    #[test]
    fn short_points_are_the_same_only_word_for_word_under_the_same_parent() {
        let g = rows(&[("topic", None, "方案A"), ("item", Some(1), "成本"), ("topic", None, "方案B"), ("item", Some(3), "成本"), ("item", Some(3), "成本！")]);
        let (after, done) = clean(&g);
        assert_eq!(done.merged, vec![("n5".to_string(), "n4".to_string())], "the two under B, not the one under A");
        assert_eq!(after.nodes.iter().filter(|n| n.label == "成本").count(), 2);
    }

    #[test]
    fn a_topic_with_something_linked_or_marked_stays() {
        let mut g = board("T 「空的」\nT 「连着的」\nT 「另一个」\nL 「另一个」 「点」\nE 「点」 -> 「连着的」\nT 「标了的」");
        let marked = g.nodes.iter().position(|n| n.label == "标了的").unwrap();
        g.nodes[marked].marks.push("星标".into());
        let (after, done) = clean(&g);
        assert_eq!(done.empty_topics.len(), 1);
        assert_eq!(labels(&after), vec!["连着的", "另一个", "点", "标了的"]);
    }

    #[test]
    fn likeness_is_one_less_the_edits_over_the_longer() {
        let n = |s: &str| normal(s);
        assert_eq!(likeness(&n("abc"), &n("abc")), 1.0);
        assert!((likeness(&n("abcdefghij"), &n("abcdefghiX")) - 0.9).abs() < 1e-9);
        assert!(likeness(&n("short"), &n("a much longer text")) < SAME);
        assert_eq!(normal("Hello, World — 18!"), "helloworld18".chars().collect::<Vec<_>>());
    }
}
