//! The board agent: turns finished speech into board operations through a local or remote model.
//!
//! Evidence for the provider defaults, from the eval sets:
//! the layout rules lowered Qwen 4B's holdout scores, so local runs leave them out;
//! they raised DeepSeek's node and edge precision on holdout with recall unchanged, so DeepSeek uses them.
//! Other remote models have not been measured, so they go without.
//! Hints from the checker did not help on either model, so they stay opt-in.

pub mod accel_probe;
pub mod arrange;
pub mod batch;
pub mod consolidate;
pub mod entitlement;
pub mod lasso;
pub mod metal;
pub mod people;
pub mod redraw;
pub mod scene;
pub mod script;
pub mod turns;
pub mod secrets;
pub mod semantic;
pub mod embed_tidy;
pub mod settings;
pub mod sound;
pub mod summary;
pub mod remote;
pub mod tools;
pub mod unsaid;
pub mod vision;

use anyhow::{anyhow, bail, Context, Result};
use alcyo_board::graph::{board_is_english, board_room, grammar_for_local_board_keeping, parse_ops, user_message, user_message_ranked, Graph, Kind, Op, Ref, Utterance};
use alcyo_board::speakers::{attribute, rename_by};
use serde_json::{json, Value};
use std::io::{BufRead, BufReader};
#[cfg(target_os = "linux")]
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

/// How many earlier lines the model hears with each new one.
pub const CONTEXT_LINES: usize = 2;
/// How many earlier lines of the transcript the model reads with each whole turn ([`turns`]). On the AliMeeting
/// phone meeting as the app heard it, DeepSeek over nine passes: 0.61 item F1 with six lines, 0.52 with two;
/// a turn holds more than a line did, and the remarks around it say what it answers.
pub const TURN_CONTEXT_LINES: usize = 6;
/// How many times a server of this app's own is started on another free port when the one it was given was taken
/// between being found free and being bound ([`start_child`]).
const PORT_TRIES: u32 = 3;
const ATTEMPTS: u32 = 4;
/// How long a local model may think before answering a long request, such as rewriting a whole board: on a
/// laptop whose graphics card is shared, the 4B wrote 12 tokens a second, five and a half minutes for one
/// rewrite, past the 300 s every other request is given.
const LOCAL_THINKING_LIMIT: Duration = Duration::from_secs(600);
/// What keeps a local model's long answer from looping: a token seen in the last 256 is a little less likely.
const LOCAL_REPEAT_PENALTY: f64 = 1.15;
const LOCAL_REPEAT_LAST_N: u32 = 256;
const NO_MODEL: &str = "No board model is set up. Download one or add a remote model in Settings.";

/// The layout skill's rules, short enough for a prompt. The full guidance is skills/board-layout/SKILL.md.
pub const SKILL_RULES: &str = include_str!("../skills/board-layout/RULES.md");
const SKILL_RULES_EN: &str = include_str!("../skills/board-layout/RULES.en.md");
const LOCAL_BOARD_RULES: &str = include_str!("../skills/board-layout/local.md");
const LOCAL_BOARD_RULES_EN: &str = include_str!("../skills/board-layout/local.en.md");
const LOCAL_BOARD_EXAMPLES: &str = include_str!("../skills/board-layout/local-examples.json");

/// The saved people of a meeting as the board writes them: by their names, as references that follow a rename.
pub fn roster(people: &[people::Person]) -> alcyo_board::names::Roster {
    let people = people.iter().map(|p| alcyo_board::names::Person { id: p.id.clone(), name: p.name.clone(), aliases: p.aliases.iter().map(|a| a.text.clone()).collect() }).collect();
    alcyo_board::names::Roster { people }
}

/// Everyone on a board the model just changed is written by name (alcyo_board::names): what it wrote with
/// "我", "you", a nickname or a misheard name is written as the person, and every person as a reference, so a rename
/// later reaches the board. `lines` is the turn drawn, `recent` what was said before it.
fn name_people(before: &Graph, after: &mut Graph, people: &[people::Person], lines: &[Utterance], recent: &[Utterance]) {
    let roster = roster(people);
    let mut speakers: Vec<String> = vec![];
    for s in recent.iter().chain(lines).filter_map(|l| l.speaker.clone()) {
        if !s.is_empty() && !speakers.contains(&s) {
            speakers.push(s);
        }
    }
    let english = alcyo_board::graph::is_english(recent.iter().chain(lines).map(|u| u.text.as_str()));
    let meeting = alcyo_board::names::Meeting { roster: &roster, speakers, english };
    alcyo_board::names::name_board(before, after, &meeting, lines, recent);
}

#[cfg(test)]
mod name_people_tests {
    use super::*;
    use alcyo_board::graph::{NodeData, Ordered};

    fn person(id: &str, name: &str, aliases: &[&str]) -> people::Person {
        people::Person { id: id.into(), name: name.into(), aliases: aliases.iter().map(|a| people::Alias { text: (*a).into(), misheard: false }).collect(), ..Default::default() }
    }

    fn said(speaker: &str, text: &str) -> Utterance {
        Utterance { speaker: Some(speaker.into()), text: text.into(), pointing: vec![] }
    }

    #[test]
    fn a_pronoun_or_nickname_the_model_left_in_is_written_as_the_person() {
        let people = [person("p1", "周敏", &["敏姐"]), person("p2", "Ravi Shah", &["Rav"])];
        let mut before = Graph::default();
        before.apply(&parse_ops("T 「分工」"));
        let mut after = before.clone();
        after.apply(&parse_ops("L 「分工」 「我写测试」\nL 「分工」 「敏姐做评审」\nL 「分工」 「你跟进上线」"));
        attribute(&before, &mut after, &[said("B", "我写测试，敏姐做评审，周敏你跟进上线")]);
        let recent = [said("周敏", "那测试谁写？")];
        name_people(&before, &mut after, &people, &[said("B", "我写测试，敏姐做评审，周敏你跟进上线")], &recent);
        let labels: Vec<&str> = after.nodes.iter().map(|n| n.label.as_str()).collect();
        assert_eq!(labels, ["分工", "说话人 B写测试", "周敏做评审", "周敏跟进上线"]);
        // Each person is kept as a reference, so renaming them in Settings renames them here.
        let mut renamed = roster(&people);
        renamed.people[0].name = "周晓敏".into();
        alcyo_board::names::refresh_graph(&mut after, &renamed);
        assert_eq!(after.nodes[2].label, "周晓敏做评审");
        // In English, with the speaker saved.
        let mut g = Graph::default();
        g.nodes.push(Ordered::new(NodeData { id: "n1".into(), label: "I'll ask Rav".into(), aliases: vec![], kind: Kind::Item, parent: None, group: None, marks: vec![], icon: None, ink: "ink".into(), extra: Default::default() }));
        name_people(&Graph::default(), &mut g, &people, &[said("周敏", "I'll ask Rav about it")], &[]);
        assert_eq!(g.nodes[0].label, "周敏 will ask Ravi Shah");
    }
}

/// The fixed examples and system prompt, first recorded from the TypeScript engine and now edited by hand.
fn prompts() -> Value {
    serde_json::from_str(include_str!("../prompts.json")).expect("prompts.json is valid")
}

/// Remove `[原文]` / `[source]`-only commands (`H`, `C`) and rules (10, 11, 13) from the local system prompt
/// when the meeting has no imported document, reclaiming ~500 tokens of context and prefill work per cold start.
fn strip_source_rules(system: &str, english: bool) -> String {
    let mut out = Vec::new();
    for line in system.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("H 甲 ") || trimmed.starts_with("H x ") || trimmed.starts_with("C 甲 ") || trimmed.starts_with("C x ") {
            continue;
        }
        if trimmed.starts_with("10. ") || trimmed.starts_with("11. ") || trimmed.starts_with("13. ") {
            continue;
        }
        if !english && trimmed.starts_with("M 甲 划掉|圈出|下划线|星标|高亮") {
            out.push("M 甲 划掉|圈出|下划线|星标|高亮");
            continue;
        }
        if english && trimmed.starts_with("M x 划掉|圈出|下划线|星标|高亮") {
            out.push("M x 划掉|圈出|下划线|星标|高亮");
            continue;
        }
        out.push(line);
    }
    out.join("\n")
}

/// Extract the first two `「...」` quoted arguments on an op line, if present.
fn first_two_quoted(line: &str) -> Option<(&str, &str)> {
    let (_, rest) = line.split_once('「')?;
    let (first, after_first) = rest.split_once('」')?;
    let (_, rest2) = after_first.split_once('「')?;
    let (second, _) = rest2.split_once('」')?;
    Some((first, second))
}

/// Remove exact duplicate non-empty operation lines and no-op self-edges/identity renames emitted in one turn,
/// while preserving order.
fn dedup_ops(ops: &str) -> String {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for line in ops.lines() {
        let key = line.trim();
        if key.is_empty() {
            continue;
        }
        // Drop no-op self-edges (`E 「X」 -> 「X」`, `E n1 -> n1`) and identity renames (`R 「X」 -> 「X」` / `R 「X」 「X」`).
        if key.starts_with("E ") {
            let parsed = parse_ops(key);
            if let [Op::E(Ref::Id(a), Ref::Id(b), _)] = parsed.as_slice() {
                if a == b {
                    continue;
                }
            }
            if let [Op::E(Ref::Name(a), Ref::Name(b), _)] = parsed.as_slice() {
                if !a.is_empty() && a == b {
                    continue;
                }
            }
        }
        if key.starts_with("E ") || key.starts_with("R ") {
            if let Some((a, b)) = first_two_quoted(key) {
                if !a.is_empty() && a == b {
                    continue;
                }
            }
        }
        if seen.insert(key) {
            out.push(line);
        }
    }
    out.join("\n")
}

fn board_norm_key(s: &str) -> String {
    s.trim()
        .to_lowercase()
        .chars()
        .filter(|c| !c.is_whitespace() && !matches!(c, '。' | '.' | '，' | ',' | '！' | '!' | '？' | '?' | '：' | ':'))
        .collect()
}

/// Strip a leading "keep/retain/leave" (or Chinese "继续保留/保留/留着") directive from a label so pointing
/// replies like `L n1 「Keep Canary rollout」` can be matched against existing sibling nodes.
fn strip_keep_directive(text: &str) -> Option<&str> {
    let t = text.trim();
    for p in ["keep the ", "keep ", "retain ", "leave "] {
        if t.len() >= p.len() && t.is_char_boundary(p.len()) && t[..p.len()].eq_ignore_ascii_case(p) {
            let rest = t[p.len()..].trim_start_matches(|c: char| c.is_whitespace() || matches!(c, ':' | '：' | '-' | '—')).trim();
            return (!rest.is_empty()).then_some(rest);
        }
    }
    for p in ["继续保留", "保留", "留着"] {
        if let Some(rest) = t.strip_prefix(p) {
            let rest = rest.trim_start_matches(|c: char| c.is_whitespace() || matches!(c, ':' | '：' | '-' | '—')).trim();
            return (!rest.is_empty()).then_some(rest);
        }
    }
    None
}

/// Drop operations that duplicate state already present on `graph` (topics, child items/questions/notes,
/// keep-directive echoes of existing siblings, same-turn K shadows under Q, self-cancelling X+E pairs,
/// identical bare marks, identical icons, and identical edges), returning `"-"` if every line was redundant.
fn prune_already_on_board(ops: &str, graph: &Graph) -> String {
    let trimmed = ops.trim();
    if trimmed.is_empty() || trimmed == "-" {
        return trimmed.to_string();
    }
    let resolve = |r: &Ref| -> Option<&str> {
        match r {
            Ref::Id(id) => graph.nodes.iter().find(|n| &n.id == id).map(|n| n.id.as_str()),
            Ref::Name(name) => {
                let key = board_norm_key(name);
                graph
                    .nodes
                    .iter()
                    .find(|n| board_norm_key(&n.label) == key || n.aliases.iter().any(|a| board_norm_key(a) == key))
                    .map(|n| n.id.as_str())
            }
        }
    };
    let parent_norm_key = |r: &Ref| -> String {
        match resolve(r) {
            Some(id) => format!("id:{id}"),
            None => match r {
                Ref::Id(id) => format!("id:{id}"),
                Ref::Name(name) => format!("nm:{}", board_norm_key(name)),
            },
        }
    };
    let mut emitted_q_parents: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut emitted_edge_pairs: std::collections::HashSet<(String, String)> = std::collections::HashSet::new();
    for line in trimmed.lines() {
        let line_trim = line.trim();
        if line_trim.is_empty() {
            continue;
        }
        let parsed = parse_ops(line_trim);
        if parsed.len() == 1 {
            match &parsed[0] {
                Op::Attached(Kind::Question, Some(p), _) => {
                    emitted_q_parents.insert(parent_norm_key(p));
                }
                Op::E(from, to, _) => {
                    if let (Some(fid), Some(tid)) = (resolve(from), resolve(to)) {
                        emitted_edge_pairs.insert((fid.to_string(), tid.to_string()));
                    }
                }
                _ => {}
            }
        }
    }
    let mut kept = Vec::new();
    let mut emitted_nodes: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut emitted_children: std::collections::HashSet<(String, String)> = std::collections::HashSet::new();
    let mut emitted_topics: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut emitted_edges: std::collections::HashSet<(String, String, Option<String>)> = std::collections::HashSet::new();
    let mut emitted_attached: std::collections::HashSet<(std::mem::Discriminant<Kind>, Option<String>, String)> = std::collections::HashSet::new();
    let mut emitted_marks: std::collections::HashSet<(String, String)> = std::collections::HashSet::new();
    let mut emitted_said: std::collections::HashSet<(String, String, String)> = std::collections::HashSet::new();
    let mut emitted_quoted_marks: std::collections::HashSet<(String, String, String, bool)> = std::collections::HashSet::new();
    let mut emitted_icons: std::collections::HashSet<(String, String)> = std::collections::HashSet::new();
    let mut emitted_renames: std::collections::HashSet<(String, String)> = std::collections::HashSet::new();
    let mut emitted_edge_deletes: std::collections::HashSet<(String, String)> = std::collections::HashSet::new();
    let mut emitted_node_deletes: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut emitted_aliases: std::collections::HashSet<(String, String)> = std::collections::HashSet::new();
    let mut created_in_turn: std::collections::HashSet<String> = std::collections::HashSet::new();
    let is_phantom = |target: &Ref, created: &std::collections::HashSet<String>| {
        resolve(target).is_none()
            && match target {
                Ref::Name(n) => !created.contains(&board_norm_key(n)),
                Ref::Id(_) => true,
            }
    };
    for line in trimmed.lines() {
        let line_trim = line.trim();
        if line_trim.is_empty() {
            continue;
        }
        let parsed = parse_ops(line_trim);
        if parsed.len() == 1 {
            let redundant = match &parsed[0] {
                Op::N(name) => {
                    let key = board_norm_key(name);
                    let on_board = graph.nodes.iter().any(|n| {
                        board_norm_key(&n.label) == key || n.aliases.iter().any(|a| board_norm_key(a) == key)
                    });
                    on_board || !emitted_nodes.insert(key)
                }
                Op::T(name) => {
                    let key = board_norm_key(name);
                    let on_board = graph.nodes.iter().any(|n| {
                        n.kind == Kind::Topic && (board_norm_key(&n.label) == key || n.aliases.iter().any(|a| board_norm_key(a) == key))
                    });
                    on_board || !emitted_topics.insert(key)
                }
                Op::L(parent, text) => {
                    let key = board_norm_key(text);
                    let keep_key = strip_keep_directive(text).map(board_norm_key).filter(|k| !k.is_empty());
                    let pk = parent_norm_key(parent);
                    let matches_node = |nlabel: &str| {
                        let nk = board_norm_key(nlabel);
                        nk == key || keep_key.as_deref() == Some(nk.as_str())
                    };
                    let bad_or_dup = resolve(parent).is_some_and(|pid| {
                        let Some(pnode) = graph.nodes.iter().find(|n| n.id == pid) else { return false };
                        if pnode.kind == Kind::Note {
                            return true;
                        }
                        if matches_node(&pnode.label) {
                            return true;
                        }
                        graph.nodes.iter().any(|n| matches!(n.kind, Kind::Item | Kind::Note) && n.parent.as_deref() == Some(pid) && matches_node(&n.label))
                    });
                    bad_or_dup || !emitted_children.insert((pk, key))
                }
                Op::Attached(kind, parent, text) => {
                    let key = board_norm_key(text);
                    let on_board = match parent {
                        Some(p) => resolve(p).is_some_and(|pid| {
                            graph.nodes.iter().any(|n| n.kind == *kind && n.parent.as_deref() == Some(pid) && board_norm_key(&n.label) == key)
                        }),
                        None => graph.nodes.iter().any(|n| n.kind == *kind && n.parent.is_none() && board_norm_key(&n.label) == key),
                    };
                    on_board || !emitted_attached.insert((std::mem::discriminant(kind), parent.as_ref().map(&parent_norm_key), key))
                }
                Op::K(parent, text) => {
                    let key = board_norm_key(text);
                    let keep_key = strip_keep_directive(text).map(board_norm_key).filter(|k| !k.is_empty());
                    let pk = parent_norm_key(parent);
                    let lower = text.to_ascii_lowercase();
                    let q_shadow = emitted_q_parents.contains(&pk)
                        && (text.contains('?') || text.contains('？') || lower.contains("open question") || text.contains("待确认") || text.contains("待定"));
                    let matches_node = |nlabel: &str| {
                        let nk = board_norm_key(nlabel);
                        nk == key || keep_key.as_deref() == Some(nk.as_str())
                    };
                    let bad_or_dup = resolve(parent).is_some_and(|pid| {
                        let Some(pnode) = graph.nodes.iter().find(|n| n.id == pid) else { return false };
                        if pnode.kind == Kind::Note {
                            return true;
                        }
                        let pkey = board_norm_key(&pnode.label);
                        if matches_node(&pnode.label) || (key.chars().count() >= 4 && pkey.contains(&key)) {
                            return true;
                        }
                        graph.nodes.iter().any(|n| matches!(n.kind, Kind::Item | Kind::Note) && n.parent.as_deref() == Some(pid) && matches_node(&n.label))
                    });
                    q_shadow || bad_or_dup || !emitted_children.insert((pk, key))
                }
                Op::X(from, to) => match (resolve(from), resolve(to)) {
                    (Some(fid), Some(tid)) => {
                        !graph.edges.iter().any(|e| e.from == fid && e.to == tid)
                            || emitted_edge_pairs.contains(&(fid.to_string(), tid.to_string()))
                            || !emitted_edge_deletes.insert((fid.to_string(), tid.to_string()))
                    }
                    _ => true,
                },
                Op::R(target, new_name) => {
                    let key = board_norm_key(new_name);
                    let phantom = is_phantom(target, &created_in_turn);
                    let same_label = resolve(target).is_some_and(|tid| {
                        graph.nodes.iter().find(|n| n.id == tid).is_some_and(|n| board_norm_key(&n.label) == key)
                    });
                    key.is_empty() || phantom || same_label || !emitted_renames.insert((parent_norm_key(target), key))
                }
                Op::M(target, mark, None) => {
                    let on_board = resolve(target).is_some_and(|tid| {
                        graph.nodes.iter().find(|n| n.id == tid).is_some_and(|n| n.marks.iter().any(|m| m == mark))
                    });
                    is_phantom(target, &created_in_turn) || on_board || !emitted_marks.insert((parent_norm_key(target), mark.clone()))
                }
                Op::M(target, mark, Some((quote, sentence))) => {
                    is_phantom(target, &created_in_turn) || !emitted_quoted_marks.insert((parent_norm_key(target), mark.clone(), board_norm_key(quote), *sentence))
                }
                Op::Said(target, mark, note) => {
                    if is_phantom(target, &created_in_turn) {
                        true
                    } else {
                        let tk = parent_norm_key(target);
                        let dup = !emitted_said.insert((tk.clone(), mark.clone(), board_norm_key(note)));
                        if !dup {
                            emitted_marks.insert((tk, mark.clone()));
                        }
                        dup
                    }
                }
                Op::I(target, icon) => {
                    let on_board = resolve(target).is_some_and(|tid| {
                        graph.nodes.iter().find(|n| n.id == tid).is_some_and(|n| n.icon.as_deref() == Some(icon.as_str()))
                    });
                    is_phantom(target, &created_in_turn) || on_board || !emitted_icons.insert((parent_norm_key(target), icon.clone()))
                }
                Op::E(from, to, label) => {
                    let self_loop = match (resolve(from), resolve(to)) {
                        (Some(fid), Some(tid)) => fid == tid,
                        _ => match (from, to) {
                            (Ref::Name(a), Ref::Name(b)) => !a.is_empty() && board_norm_key(a) == board_norm_key(b),
                            _ => false,
                        },
                    };
                    if self_loop {
                        true
                    } else {
                        let lbl = label.as_deref().map(board_norm_key);
                        let on_board = match (resolve(from), resolve(to)) {
                            (Some(fid), Some(tid)) => graph.edges.iter().any(|e| e.from == fid && e.to == tid && e.label.as_deref().map(board_norm_key) == lbl),
                            _ => false,
                        };
                        let fk = parent_norm_key(from);
                        let tk = parent_norm_key(to);
                        on_board || !emitted_edges.insert((fk, tk, lbl))
                    }
                }
                Op::A(target, alias) => {
                    let key = board_norm_key(alias);
                    let on_board = resolve(target).is_some_and(|tid| {
                        graph.nodes.iter().find(|n| n.id == tid).is_some_and(|n| {
                            board_norm_key(&n.label) == key || n.aliases.iter().any(|a| board_norm_key(a) == key)
                        })
                    });
                    is_phantom(target, &created_in_turn) || on_board || !emitted_aliases.insert((parent_norm_key(target), key))
                }
                Op::D(target) => {
                    is_phantom(target, &created_in_turn) || !emitted_node_deletes.insert(parent_norm_key(target))
                }
                _ => false,
            };
            if redundant {
                continue;
            }
            match &parsed[0] {
                Op::N(name) | Op::T(name) => {
                    created_in_turn.insert(board_norm_key(name));
                }
                Op::L(_, text) | Op::K(_, text) | Op::Attached(_, _, text) => {
                    created_in_turn.insert(board_norm_key(text));
                }
                Op::E(from, to, _) => {
                    if let Ref::Name(n) = from {
                        created_in_turn.insert(board_norm_key(n));
                    }
                    if let Ref::Name(n) = to {
                        created_in_turn.insert(board_norm_key(n));
                    }
                }
                Op::R(_, new_name) => {
                    created_in_turn.insert(board_norm_key(new_name));
                }
                _ => {}
            }
        }
        kept.push(line_trim);
    }
    if kept.is_empty() { "-".to_string() } else { kept.join("\n") }
}

fn board_messages(english: bool, rules: bool, local: bool, has_source: bool) -> Result<Vec<Value>> {
    let lang = if english { "en" } else { "zh" };
    let all = prompts();
    let mut messages = all[lang].as_array().cloned().context("prompts")?;
    let system_raw = messages[0]["content"].as_str().unwrap_or_default().to_string();
    let system = if local && !has_source { strip_source_rules(&system_raw, english) } else { system_raw };
    // An English meeting is told everything in English: Chinese instructions were what a 4B model copied into
    // an English board.
    let (skill, small) = if english { (SKILL_RULES_EN, LOCAL_BOARD_RULES_EN) } else { (SKILL_RULES, LOCAL_BOARD_RULES) };
    let extra = [rules.then_some(skill), local.then_some(small)];
    if rules || local {
        messages[0]["content"] = json!(std::iter::once(system.as_str()).chain(extra.into_iter().flatten()).collect::<Vec<_>>().join("\n\n"));
    }
    if local {
        if !has_source {
            let examples = messages.split_off(1);
            messages.extend(examples.chunks(2).filter(|pair| {
                !pair[0]["content"].as_str().is_some_and(|text| text.contains("[原文]") || text.contains("[source]"))
            }).flatten().cloned());
        }
        let examples: Value = serde_json::from_str(LOCAL_BOARD_EXAMPLES)?;
        messages.extend(examples[lang].as_array().context("local board examples")?.iter().cloned());
    }
    Ok(messages)
}

#[derive(Clone)]
pub enum Provider {
    /// A llama-server: output is constrained by a grammar built from the current board.
    Local { base: String },
    /// A remote service, speaking OpenAI's chat completions or Anthropic's Messages API. The key is held in memory
    /// and in the system keychain only (see [`secrets`]).
    Remote { base_url: String, key: String, model: String, api: remote::ApiKind },
    /// A scripted reply, for testing what happens around a model turn.
    #[cfg(test)]
    Scripted(Arc<dyn Fn(&str) -> Result<String> + Send + Sync>),
}

/// `<base>/chat/completions`, unless the setting already names the full path.
fn chat_url(base: &str) -> String {
    let base = base.trim().trim_end_matches('/');
    if base.ends_with("/chat/completions") { base.to_string() } else { format!("{base}/chat/completions") }
}

/// Reasoning models may write their thinking into the reply; only what follows it is the answer.
fn strip_thinking(text: &str) -> &str {
    text.rfind("</think>").map_or(text, |at| &text[at + "</think>".len()..]).trim()
}

impl Provider {
    /// DeepSeek with the settings the user runs it with. `Err` if the environment names no key.
    pub fn deepseek_from_env() -> Result<Self> {
        Ok(Self::Remote {
            base_url: "https://api.deepseek.com".into(),
            key: std::env::var("DEEPSEEK_API_KEY").context("DEEPSEEK_API_KEY is not set")?,
            model: "deepseek-flash".into(),
            api: remote::ApiKind::OpenAi,
        })
    }

    /// A remote service, speaking the API its address and the saved kind say ([`remote::ApiKind::resolve`]).
    pub fn remote(base_url: impl Into<String>, key: impl Into<String>, model: impl Into<String>, api_setting: &str) -> Self {
        let base_url = base_url.into();
        let api = remote::ApiKind::resolve(api_setting, &base_url);
        Self::Remote { base_url, key: key.into(), model: model.into(), api }
    }

    /// The remote service the settings name.
    pub fn from_settings(settings: &settings::Settings) -> Self {
        Self::remote(settings.base_url.clone(), settings.api_key.clone(), settings.model.clone(), &settings.api)
    }

    /// OpenAI's GPT-6 models call tools through chat completions only when they do not reason first.
    fn needs_no_reasoning_for_tools(&self) -> bool {
        matches!(self, Self::Remote { base_url, model, api: remote::ApiKind::OpenAi, .. } if remote::host(base_url) == "api.openai.com" && model.starts_with("gpt-6"))
    }

    /// Whether a reply is held to a few operations, so a long line has to be said in pieces: a local model,
    /// whose grammar allows 8 operations in 160 tokens. A remote reply has room for the whole line.
    fn short_reply(&self) -> bool {
        match self {
            Self::Local { .. } => true,
            Self::Remote { .. } => false,
            #[cfg(test)]
            Self::Scripted(_) => true,
        }
    }

    fn is_deepseek(&self) -> bool {
        matches!(self, Self::Remote { base_url, .. } if base_url.contains("deepseek.com"))
    }

    /// How this model is asked, unless told otherwise. A remote model answers with tool calls, which make the
    /// agent easy to extend and scored the same as command lines on DeepSeek (edge F1 0.868 against 0.863
    /// over three passes); a local one keeps command lines held to a grammar, which the 4B answers better
    /// (item F1 0.89 against 0.81) and in less context than the tools' 4,899-token prompt.
    pub fn default_guidance(&self) -> Guidance {
        let harness = match self {
            Self::Remote { .. } => tools::Harness::Tools,
            _ => tools::Harness::Commands,
        };
        Guidance { rules: self.is_deepseek(), hint: false, harness }
    }

    /// An ordinary question with no grammar, as a summary needs.
    pub fn chat(&self, messages: &[Value], max_tokens: u32) -> Result<String> {
        let reply = self.chat_reply(messages, max_tokens)?;
        Ok(strip_thinking(message(&reply)?).to_string())
    }

    /// As [`Self::chat`], the whole reply: with its usage, and a reasoning model's thinking.
    pub fn chat_reply(&self, messages: &[Value], max_tokens: u32) -> Result<Value> {
        self.chat_reply_with(messages, max_tokens, "high")
    }

    /// As [`Self::chat_reply`], with how hard a reasoning model thinks: high, medium or low. Thinking less is
    /// how a long task is made cheaper; cutting its room short only cuts the answer off.
    pub fn chat_reply_with(&self, messages: &[Value], max_tokens: u32, effort: &str) -> Result<Value> {
        self.chat_reply_thinking(messages, max_tokens, effort, false, None)
    }

    /// As [`Self::chat_reply_with`], and a local model thinks first when `think_locally`: slower, but a small
    /// model rewriting a whole board does better for it. A remote model thinks as `effort` says either way.
    fn chat_reply_thinking(&self, messages: &[Value], max_tokens: u32, effort: &str, think_locally: bool, grammar: Option<&str>) -> Result<Value> {
        let body = match self {
            Self::Remote { model, .. } => {
                let mut body = json!({ "model": model, "messages": messages, "temperature": 0.2, "max_tokens": max_tokens, "stream": false });
                if self.is_deepseek() {
                    body["thinking"] = json!({ "type": "enabled" });
                    body["reasoning_effort"] = json!(effort);
                }
                body
            }
            // Left to itself a small model can fall into repeating the same few lines until it runs out of room. A grammar
            // does not stop that, and at temperature 0 nothing else would, so the penalty applies either way.
            Self::Local { .. } => {
                let mut body = json!({ "model": "local", "messages": messages, "max_tokens": max_tokens, "cache_prompt": true, "chat_template_kwargs": { "enable_thinking": think_locally } });
                body["repeat_penalty"] = json!(LOCAL_REPEAT_PENALTY);
                body["repeat_last_n"] = json!(LOCAL_REPEAT_LAST_N);
                if let Some(grammar) = grammar {
                    body["grammar"] = json!(grammar);
                    body["temperature"] = json!(0);
                } else {
                    body["temperature"] = json!(0.2);
                }
                if think_locally {
                    // Once, within ten minutes: the caller asks again without thinking if it fails.
                    return self.send_within(&self.endpoint(), &body, LOCAL_THINKING_LIMIT, 1);
                }
                body
            }
            #[cfg(test)]
            Self::Scripted(reply) => {
                let said = messages.last().and_then(|m| m["content"].as_str()).unwrap_or_default().to_string();
                return Ok(json!({ "choices": [{ "message": { "content": reply(&said)? } }] }));
            }
        };
        self.send(&self.endpoint(), &body)
    }

    /// For a local server: its context window, and how much of it `messages` take, from the server itself
    /// (`/props`, `/apply-template`, `/tokenize`). `None` for a remote model, or if the server cannot say.
    pub fn room_for(&self, messages: &[Value]) -> Option<(u64, u64)> {
        let Self::Local { base } = self else { return None };
        let get = |path: &str| -> Option<Value> { http(base).get(&format!("{base}{path}")).timeout(Duration::from_secs(10)).call().ok()?.into_json().ok() };
        let post = |path: &str, body: Value| -> Option<Value> { http(base).post(&format!("{base}{path}")).timeout(Duration::from_secs(30)).send_json(body).ok()?.into_json().ok() };
        let props = get("/props")?;
        let window = props["default_generation_settings"]["n_ctx"].as_u64().or_else(|| props["n_ctx"].as_u64())?;
        let prompt = post("/apply-template", json!({ "messages": messages }))?["prompt"].as_str()?.to_string();
        let used = post("/tokenize", json!({ "content": prompt }))?["tokens"].as_array()?.len() as u64;
        Some((window, used))
    }

    fn endpoint(&self) -> String {
        match self {
            Self::Remote { base_url, api: remote::ApiKind::Anthropic, .. } => remote::messages_url(base_url),
            Self::Remote { base_url, .. } => chat_url(base_url),
            Self::Local { base } => format!("{base}/v1/chat/completions"),
            #[cfg(test)]
            Self::Scripted(_) => String::new(),
        }
    }

    /// `keep`: the words in another script an English meeting may still write, as [`grammar_for_local_board_keeping`].
    /// `ops`: the most command lines a local reply may have (8 for one turn, more for a batch: [`batch::local_ops`]).
    fn call(&self, messages: Vec<Value>, graph: &Graph, english: bool, keep: &[String], ops: usize) -> Result<Value> {
        self.call_held_for(messages, grammar_for_local_board_keeping(graph, ops, english, keep), ops as u64 * batch::LOCAL_TOKENS_PER_OP)
    }

    /// One turn held to `grammar` on a local model, with room for eight short command lines. A remote model is
    /// not held, and its reply is checked by whoever asked.
    fn call_held(&self, messages: Vec<Value>, grammar: String) -> Result<Value> {
        self.call_held_for(messages, grammar, 8 * batch::LOCAL_TOKENS_PER_OP)
    }

    /// [`Provider::call_held`] with room for `max_tokens` on a local model.
    fn call_held_for(&self, messages: Vec<Value>, grammar: String, max_tokens: u64) -> Result<Value> {
        let (url, body) = match self {
            Self::Remote { model, .. } => {
                let mut body = json!({ "model": model, "messages": messages, "temperature": 0, "max_tokens": 4096, "stream": false });
                if self.is_deepseek() {
                    body["thinking"] = json!({ "type": "enabled" });
                    body["reasoning_effort"] = json!("high");
                }
                (self.endpoint(), body)
            }
            Self::Local { base } => (
                format!("{base}/v1/chat/completions"),
                json!({ "model": "local", "messages": messages, "temperature": 0, "repeat_penalty": 1.08, "repeat_last_n": 64, "max_tokens": max_tokens, "grammar": grammar, "cache_prompt": true, "chat_template_kwargs": { "enable_thinking": false } }),
            ),
            #[cfg(test)]
            Self::Scripted(reply) => {
                let said = messages.last().and_then(|m| m["content"].as_str()).unwrap_or_default().to_string();
                return Ok(json!({ "choices": [{ "message": { "content": reply(&said)? } }] }));
            }
        };
        self.send(&url, &body)
    }

    /// A turn answered with tool calls rather than command lines: no grammar, room for the calls.
    fn call_tools(&self, messages: &[Value]) -> Result<Value> {
        let tools = tools::definitions();
        let body = match self {
            Self::Remote { model, .. } => {
                let mut body = json!({ "model": model, "messages": messages, "tools": tools, "tool_choice": "auto", "temperature": 0, "max_tokens": 4096, "stream": false });
                if self.is_deepseek() {
                    body["thinking"] = json!({ "type": "enabled" });
                    body["reasoning_effort"] = json!("high");
                } else if self.needs_no_reasoning_for_tools() {
                    body["reasoning_effort"] = json!("none");
                }
                body
            }
            Self::Local { .. } => json!({ "model": "local", "messages": messages, "tools": tools, "tool_choice": "auto", "temperature": 0, "max_tokens": 1024, "cache_prompt": true, "chat_template_kwargs": { "enable_thinking": false } }),
            #[cfg(test)]
            Self::Scripted(reply) => {
                // A script answers with command lines; each becomes the call it stands for.
                let said = messages.last().and_then(|m| m["content"].as_str()).unwrap_or_default().to_string();
                let text = reply(&said)?;
                let calls: Vec<Value> = parse_ops(&text).iter().filter_map(tools::call).enumerate().map(|(i, (name, args))| json!({ "id": format!("s{i}"), "type": "function", "function": { "name": name, "arguments": args.to_string() } })).collect();
                return Ok(json!({ "choices": [{ "message": { "content": "", "tool_calls": calls } }] }));
            }
        };
        self.send(&self.endpoint(), &body)
    }

    /// One request, retried while the failure might pass. A reply that cannot be used says what came
    /// back, cut short and with the key taken out, so a failure can be told apart afterwards.
    fn send(&self, url: &str, body: &Value) -> Result<Value> {
        self.send_within(url, body, Duration::from_secs(300), ATTEMPTS)
    }

    /// As [`Self::send`], with its own time limit and number of attempts: a local model thinking over a whole
    /// board can take minutes, and trying such a request again after it ran out of time only loses more.
    fn send_within(&self, url: &str, body: &Value, limit: Duration, attempts: u32) -> Result<Value> {
        let mut last = anyhow!("no attempt made");
        for attempt in 0..attempts {
            let started = Instant::now();
            let result = self.attempt(url, body, limit);
            self.note_request(body, attempt + 1, started.elapsed(), &result);
            match result {
                Ok(reply) => return Ok(reply),
                Err(Attempt::Final(e)) => return Err(e),
                Err(Attempt::Again(e)) => last = e,
            }
            if attempt + 1 < attempts {
                thread::sleep(Duration::from_secs(2_u64.pow(attempt + 1)));
            }
        }
        Err(last)
    }

    /// One request and its reply, noted in the diagnostic events: what it was for, its size, its words (kept, and left
    /// out of a bundle unless asked for), how long it took and what it used.
    fn note_request(&self, body: &Value, attempt: u32, took: Duration, result: &std::result::Result<Value, Attempt>) {
        let messages = body["messages"].as_array().map(Vec::as_slice).unwrap_or_default();
        let prompt_chars: usize = messages.iter().map(|m| m["content"].as_str().map_or_else(|| m["content"].to_string().len(), |c| c.chars().count())).sum();
        let purpose = match alcyo_diag::purpose() {
            "" if body.get("grammar").is_some() || body.get("tools").is_some() => "turn",
            "" => "chat",
            said => said,
        };
        let model = match self {
            Self::Remote { model, .. } => model.clone(),
            Self::Local { .. } => "local".into(),
            #[cfg(test)]
            Self::Scripted(_) => "scripted".into(),
        };
        let mut fields = json!({
            "purpose": purpose,
            "model": model,
            "attempt": attempt,
            "ms": took.as_millis() as u64,
            "messages": messages.len(),
            "prompt_chars": prompt_chars,
            "max_tokens": body["max_tokens"],
            "prompt": alcyo_diag::clip(&Value::from(messages.to_vec()).to_string(), alcyo_diag::KEEP_CHARS),
        });
        match result {
            Ok(reply) => {
                let said = &reply["choices"][0]["message"];
                let words = said["content"].as_str().map(str::to_string).unwrap_or_default();
                let calls = said.get("tool_calls").filter(|c| !c.is_null()).map(Value::to_string).unwrap_or_default();
                fields["response"] = json!(alcyo_diag::clip(&format!("{words}{calls}"), alcyo_diag::KEEP_CHARS));
                if let Some(thinking) = reasoning(reply) {
                    fields["thinking"] = json!(alcyo_diag::clip(thinking, alcyo_diag::KEEP_CHARS));
                }
                fields["tokens_in"] = reply["usage"]["prompt_tokens"].clone();
                fields["tokens_out"] = reply["usage"]["completion_tokens"].clone();
                fields["tokens_cached"] = reply["usage"]["prompt_cache_hit_tokens"].clone();
                fields["finish"] = reply["choices"][0]["finish_reason"].clone();
            }
            Err(Attempt::Final(e) | Attempt::Again(e)) => fields["error"] = json!(alcyo_diag::clip(&format!("{e:#}"), 600)),
        }
        alcyo_diag::event("model.request", fields);
    }

    /// One try at a request: its reply, or why not and whether another try may do better.
    fn attempt(&self, url: &str, body: &Value, limit: Duration) -> std::result::Result<Value, Attempt> {
        if let (Self::Local { .. }, Some(abandon)) = (self, abandoning()) {
            return self.attempt_abandonable(url, body, limit, &*abandon);
        }
        {
            let mut call = http(url).post(url).timeout(limit);
            let mut api = remote::ApiKind::OpenAi;
            if let Self::Remote { key, api: kind, .. } = self {
                api = *kind;
                for (name, value) in remote::auth_headers(api, key) {
                    call = call.set(name, &value);
                }
            }
            // The agent writes and reads chat completions; Anthropic's Messages API is spoken here alone.
            let anthropic = api == remote::ApiKind::Anthropic;
            let sent = if anthropic { remote::to_anthropic(body) } else { body.clone() };
            let started = Instant::now();
            match call.send_json(sent) {
                Ok(reply) => {
                    let kind = reply.content_type().to_string();
                    match reply.into_string() {
                        Ok(text) => serde_json::from_str::<Value>(&text)
                            .map(|reply| if anthropic { remote::from_anthropic(&reply) } else { reply })
                            .map_err(|e| {
                                Attempt::Final(anyhow!("the model's reply is not JSON ({kind}, {} bytes, {} ms): {e}; it began: {}", text.len(), started.elapsed().as_millis(), self.excerpt(&text)))
                            }),
                        // The connection broke mid-reply; another attempt may get all of it.
                        Err(e) => Err(Attempt::Again(anyhow!("the model's reply broke off after {} ms: {e}", started.elapsed().as_millis()))),
                    }
                }
                Err(e) => Err(self.refused(e)),
            }
        }
    }

    /// Why a request was not answered, and whether asking again may help.
    fn refused(&self, error: ureq::Error) -> Attempt {
        match error {
            // A rejected request will not improve by retrying, and its body names the reason.
            ureq::Error::Status(code, reply) if code != 429 && code < 500 => {
                Attempt::Final(anyhow!("model answered {code}: {}", self.excerpt(&reply.into_string().unwrap_or_default())))
            }
            // The model inside this app being stopped (503), not there (refused), or out of time: asking it again
            // here only waits longer. The session asks again once the model is back (`Model::ask`).
            ureq::Error::Status(code, reply) if code == 503 && matches!(self, Self::Local { .. }) => {
                Attempt::Final(anyhow!("model answered {code}: {}", self.excerpt(&reply.into_string().unwrap_or_default())))
            }
            e @ ureq::Error::Transport(_) if matches!(self, Self::Local { .. }) => Attempt::Final(anyhow!("model request failed: {e}")),
            e => Attempt::Again(anyhow!("model request failed: {e}")),
        }
    }

    /// A local request that is given up as soon as `abandon` says so ([`abandon_when`]): the answer comes token by
    /// token, and closing the connection between two stops the server writing it, so its one slot is free for what
    /// is wanted now. The reply is put back together in the shape an answer in one piece has.
    fn attempt_abandonable(&self, url: &str, body: &Value, limit: Duration, abandon: &(dyn Fn() -> bool + Send + Sync)) -> std::result::Result<Value, Attempt> {
        let given_up = || Attempt::Final(anyhow!("{ABANDONED}"));
        if abandon() {
            return Err(given_up());
        }
        let mut body = body.clone();
        body["stream"] = json!(true);
        body["stream_options"] = json!({ "include_usage": true });
        let started = Instant::now();
        let reply = http(url).post(url).timeout(limit).send_json(body).map_err(|e| self.refused(e))?;
        let (mut content, mut thinking, mut finish, mut usage) = (String::new(), String::new(), Value::Null, Value::Null);
        for line in BufReader::new(reply.into_reader()).lines() {
            if abandon() {
                // Dropping the reader closes the connection.
                return Err(given_up());
            }
            let line = line.map_err(|e| Attempt::Again(anyhow!("the model's reply broke off after {} ms: {e}", started.elapsed().as_millis())))?;
            let Some(data) = line.strip_prefix("data:").map(str::trim) else { continue };
            if data == "[DONE]" {
                break;
            }
            let chunk: Value = serde_json::from_str(data).map_err(|e| Attempt::Final(anyhow!("the model's reply is not JSON: {e}; it began: {}", self.excerpt(data))))?;
            if let Some(error) = chunk.get("error") {
                return Err(Attempt::Final(anyhow!("model answered: {}", self.excerpt(&error.to_string()))));
            }
            let choice = &chunk["choices"][0];
            content.push_str(choice["delta"]["content"].as_str().unwrap_or_default());
            thinking.push_str(choice["delta"]["reasoning_content"].as_str().unwrap_or_default());
            if choice["finish_reason"].is_string() {
                finish = choice["finish_reason"].clone();
            }
            if chunk["usage"].is_object() {
                usage = chunk["usage"].clone();
            }
        }
        let mut message = json!({ "role": "assistant", "content": content });
        if !thinking.is_empty() {
            message["reasoning_content"] = json!(thinking);
        }
        Ok(json!({ "choices": [{ "message": message, "finish_reason": finish }], "usage": usage }))
    }
}

/// Whether a session's model is answering ([`Session::working`]).
#[derive(Clone)]
pub struct Working(Arc<std::sync::atomic::AtomicUsize>);

impl Working {
    pub fn now(&self) -> bool {
        self.0.load(Ordering::SeqCst) > 0
    }
}

/// Wait until the session has drawn everything it was given: a whole spell of `quiet` (`first` for the very first
/// wait) with no line drawn and the model idle both when it began and when it ended. A board rewrite between two
/// lines can take longer than the quiet, and sends nothing meanwhile; taking it for the end would leave the lines
/// after it undrawn. A spell the model was still working at the start of is not quiet either: the rewrite may have
/// ended in it, with its line about to be sent. Once the first wait is over, every further one is `quiet`, never
/// `first` again. The session gone ends it at once. How many lines were drawn.
pub fn wait_until_drained(drained: &Receiver<()>, working: &Working, first: Duration, quiet: Duration) -> usize {
    drained_by(|wait| drained.recv_timeout(wait), working, first, quiet)
}

/// [`wait_until_drained`], each spell waited by `receive` for as long as it is given: the session's channel, or a test
/// that ends the model's work inside a spell exactly, not by how long a sleep happens to take.
fn drained_by(mut receive: impl FnMut(Duration) -> Result<(), std::sync::mpsc::RecvTimeoutError>, working: &Working, first: Duration, quiet: Duration) -> usize {
    let mut done = 0;
    let mut waited = false;
    loop {
        let working_before = working.now();
        let wait = if waited { quiet } else { first };
        waited = true;
        match receive(wait) {
            Ok(()) => done += 1,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) if working_before || working.now() => {}
            Err(_) => return done,
        }
    }
}

/// What a local request given up by [`abandon_when`] fails with.
const ABANDONED: &str = "given up: what it was asked for is no longer wanted";

thread_local! {
    static ABANDON: std::cell::RefCell<Option<Arc<dyn Fn() -> bool + Send + Sync>>> = const { std::cell::RefCell::new(None) };
}

/// While the guard lives, a local request made on this thread is given up as soon as `abandon` says so, rather than
/// holding the server's one slot: a redraw for a meeting that was closed meanwhile ([`Session::redraw`]).
struct AbandonWhen(Option<Arc<dyn Fn() -> bool + Send + Sync>>);

fn abandon_when(abandon: impl Fn() -> bool + Send + Sync + 'static) -> AbandonWhen {
    AbandonWhen(ABANDON.with(|slot| slot.replace(Some(Arc::new(abandon)))))
}

impl Drop for AbandonWhen {
    fn drop(&mut self) {
        let previous = self.0.take();
        ABANDON.with(|slot| *slot.borrow_mut() = previous);
    }
}

fn abandoning() -> Option<Arc<dyn Fn() -> bool + Send + Sync>> {
    ABANDON.with(|slot| slot.borrow().clone())
}

/// Why a try at a request did not answer, and whether to try again.
enum Attempt {
    Final(anyhow::Error),
    Again(anyhow::Error),
}

impl Provider {
    /// The start of a reply, enough to recognize it, without the key should a server echo it back.
    fn excerpt(&self, text: &str) -> String {
        let text = match self {
            Self::Remote { key, .. } if !key.is_empty() => text.replace(key.as_str(), "…"),
            _ => text.to_string(),
        };
        let short: String = text.chars().take(EXCERPT).collect();
        if short.len() < text.len() { format!("{short}…") } else { short }
    }
}

/// How much of an unusable reply an error quotes.
const EXCERPT: usize = 240;

/// How many of a reply's tokens went to thinking, as OpenAI-style services report it.
fn reasoning_tokens(reply: &Value) -> u64 {
    reply["usage"]["completion_tokens_details"]["reasoning_tokens"].as_u64().unwrap_or(0)
}

/// The reasoning a reply carries apart from its answer, as DeepSeek's `reasoning_content`.
fn reasoning(reply: &Value) -> Option<&str> {
    reply["choices"][0]["message"]["reasoning_content"].as_str().filter(|t| !t.trim().is_empty())
}

/// The words of a chat reply. One without a message is a failure, not an empty answer.
fn message(reply: &Value) -> Result<&str> {
    reply["choices"][0]["message"]["content"].as_str().ok_or_else(|| {
        let shown: String = reply.to_string().chars().take(EXCERPT).collect();
        anyhow!("the model's reply has no message: {shown}")
    })
}

/// What to add to the prompt beyond the fixed instructions.
#[derive(Clone, Copy, Default)]
pub struct Guidance {
    pub rules: bool,
    pub hint: bool,
    /// Command lines, as the app answers, or tool calls, which only the evaluation tries for now.
    pub harness: tools::Harness,
}

#[derive(Default)]
pub struct Reply {
    pub ops: String,
    pub ms: u128,
    pub tokens_in: u64,
    /// How many of `tokens_in` the service served from its prompt cache, which it bills for less. DeepSeek
    /// names them `prompt_cache_hit_tokens`, OpenAI-style services `prompt_tokens_details.cached_tokens`.
    pub tokens_cached: u64,
    pub tokens_out: u64,
    /// What llama-server reports: the prompt tokens it actually read, after its prefix cache, and how long
    /// reading and writing took. Remote services leave these out.
    pub prompt_read: Option<u64>,
    pub prompt_ms: Option<f64>,
    pub predicted_ms: Option<f64>,
    /// What a reasoning model thought before answering, as DeepSeek returns it in `reasoning_content`: why it
    /// drew what it drew, for improving the prompt. Empty when the model gives none.
    pub thinking: String,
    /// How many of `tokens_out` went to thinking, where the service says.
    pub reasoning_tokens: u64,
}

/// Sounds a listener makes to keep a speaker going, in Chinese: one character each.
const FILLERS_ZH: &str = "嗯恩啊呃额对是好行哦噢唉吧呢嘛诶嘿哈呀哇";
/// And in English, a word each.
const FILLERS_EN: [&str; 21] = [
    "yeah", "yes", "yep", "yup", "ok", "okay", "right", "uh", "um", "mm", "hmm", "mhm", "oh", "ah", "sure",
    "uh-huh", "mm-hmm", "thanks", "alright", "huh", "wow",
];
/// Multi-word or exact pure acknowledgments across ZH / EN / JA / KO (punctuation & whitespace stripped).
const FILLER_PHRASES: [&str; 32] = [
    "gotit", "isee", "makessense", "thankyou", "allright", "uhhuh", "mmhmm",
    "好的", "明白", "明白了", "收到", "知道了", "谢谢", "谢谢你", "你好", "哈喽", "对的对的", "是的是的", "行吧", "嗯嗯",
    "はい", "うん", "ええ", "そうですね", "なるほど", "わかりました", "分かりました", "了解", "ありがとう", "ありがとうございます", "えーと", "あの",
];
const FILLER_PHRASES_KO: [&str; 10] = ["네", "응", "예", "맞아요", "알겠어요", "알겠습니다", "그렇죠", "감사합니다", "음", "어"];

/// Detect 2–6 consecutive repetitions of a known Chinese filler char or 2–3 repetitions of a short filler token
/// (with spaces/punctuation already stripped), without matching real content words.
fn is_repeated_filler(norm: &str) -> bool {
    const REPEAT_TOKENS: [&str; 21] = [
        "好的", "对的", "是的", "收到", "明白", "谢谢", "行吧",
        "yeah", "yes", "yep", "yup", "ok", "okay", "right", "sure", "uh", "um", "mm", "hmm", "oh", "ah",
    ];
    let chars: Vec<char> = norm.chars().collect();
    if (2..=6).contains(&chars.len()) && FILLERS_ZH.contains(chars[0]) && chars.iter().all(|&c| c == chars[0]) {
        return true;
    }
    REPEAT_TOKENS.iter().any(|tok| {
        (2..=3).any(|reps| norm.len() == tok.len() * reps && norm == tok.repeat(reps))
    })
}

/// Returns `Some(stray_chars)` when a single clause contains only filler words/phrases, or `None` if it has content.
fn backchannel_clause_left(text: &str) -> Option<usize> {
    let norm: String = text.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect();
    if norm.is_empty() || FILLER_PHRASES.contains(&norm.as_str()) || FILLER_PHRASES_KO.contains(&norm.as_str()) || is_repeated_filler(&norm) {
        return Some(0);
    }
    let mut left = 0;
    for word in text.split(|c: char| !(c.is_alphanumeric() || c == '-' || c == '\'')).filter(|w| !w.is_empty()) {
        if word.is_ascii() {
            if !FILLERS_EN.contains(&word.to_lowercase().as_str()) {
                return None;
            }
            continue;
        }
        left += word.chars().filter(|c| !FILLERS_ZH.contains(*c)).count();
    }
    Some(left)
}

/// A line that only acknowledges or trails off, "嗯。", "对对对。", "啊。嗯后。", "Yeah.", "はい", "네": what a far
/// microphone catches of a listener, or of a speaker cut off. It goes into the discussion the model reads with the next
/// line, but is not worth a turn of its own. At most one other character may be left, the end of a word the recognizer
/// cut off.
pub fn backchannel(text: &str) -> bool {
    let mut left = 0usize;
    for clause in text.split(['，', '。', '、', ',', '.', '！', '!', '？', '?', '；', ';', '\n']).map(str::trim).filter(|c| !c.is_empty()) {
        match backchannel_clause_left(clause) {
            Some(n) => left += n,
            None => return false,
        }
    }
    left <= 1
}

/// Words that drop something: what a strike needs the line to say.
const DROP_CUES: [&str; 33] = [
    "不用", "不要了", "取消", "不做", "划掉", "删掉", "去掉", "放弃", "算了", "不考虑", "不搞", "砍掉", "否了", "不行", "不适合", "换成", "改成", "不采用", "不选",
    "drop", "cancel", "scrap", "not doing", "strike", "cross", "forget", "won't", "no longer", "instead", "rule out", "skip", "not going", "remove",
];
/// Words that stress something: what a circle, star, underline or highlight needs the line to say.
const STRESS_CUES: &[&str] = &[
    "重点", "关键", "最重要", "重要", "一定要", "必须", "务必", "核心", "圈出", "圈一下", "圈起来", "星标", "加星", "标星", "强调", "注意", "首要", "优先", "下划线", "画线", "标黄", "高亮", "结论", "定了",
    "key", "important", "crucial", "must", "critical", "priority", "highlight", "circle", "star", "emphas", "underline", "main", "decided",
];

/// A small model's marks, kept only where the line asks for one. Left to itself the 4B strikes and circles
/// points nobody dropped or stressed: on the AliMeeting phone meeting it struck ten of 37 nodes, a third of
/// them points still standing. A strike stays when the line drops something ("不用了", "cancel"), any other
/// mark when it stresses something ("重点", "key"). Marks on an imported page stay, as there the line reads
/// the page aloud rather than saying why, and so does anything a line points at.
fn marks_said(ops: &str, said: &str, graph: &Graph, pointing: &[String]) -> String {
    let said = said.to_lowercase();
    let drops = DROP_CUES.iter().any(|c| said.contains(c));
    let stresses = STRESS_CUES.iter().any(|c| said.contains(c));
    ops.lines()
        .filter(|line| {
            if !line.trim_start().starts_with("M ") {
                return true;
            }
            let (target, mark) = match parse_ops(line).pop() {
                Some(Op::M(target, mark, _)) | Some(Op::Said(target, mark, _)) => (target, mark),
                _ => return false,
            };
            let matches_node = |n: &alcyo_board::graph::Ordered<alcyo_board::graph::NodeData>| match &target {
                Ref::Id(id) => n.id == *id,
                Ref::Name(name) => {
                    let key = board_norm_key(name);
                    board_norm_key(&n.label) == key || n.aliases.iter().any(|a| board_norm_key(a) == key)
                }
            };
            let on_page = graph.nodes.iter().any(|n| matches!(n.kind, Kind::Region | Kind::Clip) && matches_node(n));
            let pointed = match &target {
                Ref::Id(id) => pointing.iter().any(|p| p == id),
                Ref::Name(_) => graph.nodes.iter().any(|n| pointing.iter().any(|p| p == &n.id) && matches_node(n)),
            };
            on_page || pointed || if mark == "划掉" { drops } else { stresses }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn asks_a_question(text: &str) -> bool {
    let lower = text.trim_start().to_ascii_lowercase();
    text.contains(['?', '？'])
        || ["是否", "怎么", "如何", "多少", "为什么", "什么时候", "什么样", "什么方式", "谁", "哪个", "哪种", "要不要", "有没有", "能不能", "可不可以", "吗"].iter().any(|cue| text.contains(*cue))
        || text.split(|c: char| !c.is_ascii_alphabetic()).find(|word| !word.is_empty()).is_some_and(|word| {
            ["who", "what", "which", "when", "where", "why", "how"].iter().any(|cue| word.eq_ignore_ascii_case(cue))
        })
        || ["do we ", "can we ", "should we ", "will we ", "is there ", "are there ", "is it ", "are we "]
            .iter().any(|cue| lower.starts_with(*cue))
}

fn looks_like_formula(label: &str) -> bool {
    if label.contains(['=', '＝', '≈', '≠', '<', '>', '≤', '≥', '×', '÷', '∑', '√', '∫']) {
        return true;
    }
    let symbol = |s: &str| {
        let s = s.trim();
        (s.chars().any(|c| c.is_ascii_digit()) && s.chars().all(|c| c.is_ascii_digit() || c == '.'))
            || (s.starts_with(|c: char| c.is_ascii_alphabetic()) && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'))
    };
    label.split_once(['+', '-', '−', '*', '/', '^']).is_some_and(|(left, right)| symbol(left) && symbol(right))
}

fn explicit_ranges(text: &str) -> Vec<(String, String)> {
    let text = text.replace(" to ", "–");
    let parts: Vec<_> = text.split(['到', '至', '-', '–', '—', '~', '～']).collect();
    let separator = |c: char| !c.is_ascii_digit() && c != '.';
    parts.windows(2).filter_map(|pair| {
        let start = pair[0].trim_end().rsplit(separator).next()?.trim_matches('.');
        let end = pair[1].trim_start().split(separator).next()?.trim_matches('.');
        (!start.is_empty() && !end.is_empty()).then(|| (start.to_owned(), end.to_owned()))
    }).collect()
}

/// A question or formula changes how the node is laid out and which boards can be rewritten at wrap-up.
/// `graph` is the board as it stands, which may hold the earlier numbers a total adds up.
fn grounded_attachments(ops: &str, said: &str, graph: &Graph) -> String {
    use std::borrow::Cow;

    let pending = ["还没定", "还未定", "尚未确定", "待确认", "没有定论", "no decision yet", "still undecided", "still open", "to be confirmed"];
    let spoken = said.to_lowercase();
    let still_open = pending.iter().any(|cue| spoken.contains(*cue));
    let math_spoken = ["公式", "等于", "大于", "小于", "除以", "乘以", "减去", "时间减", "formula", "equation", "divided by", "multiplied by", "equals", "greater than", "less than", " minus ", " plus "]
        .iter().any(|cue| spoken.contains(*cue));
    let spoken_ranges = explicit_ranges(&spoken);
    let contradicts_range = |label: &str| spoken_ranges.len() == 1
        && explicit_ranges(label).iter().any(|range| !spoken_ranges.contains(range));
    // A number the line says or the board has.
    let known = |n: &String| digit_numbers(said).contains(n) || graph.nodes.iter().any(|g| digit_numbers(&g.label).contains(n));
    let place = |target: Option<Ref>| -> Option<String> {
        Some(match target? {
            Ref::Id(id) => id,
            Ref::Name(name) => format!("「{name}」"),
        })
    };
    // Something the reply or the board already has, word for word, is not written again.
    // What this turn has already put back in said words, so a second formula or question of the same clause adds
    // nothing.
    let given_back = std::cell::RefCell::new(Vec::<String>::new());
    // A total the reply (but its formulas) or the board already gives as one ("共160元（…）").
    let total_given = |sum: &str| {
        let given = |text: &str| {
            ["合计", "一共", "共计", "总共", "总计", "共", "总预算", "总价", "total"].iter().any(|cue| {
                text.match_indices(cue).any(|(at, _)| {
                    let after = text[at + cue.len()..].trim_start_matches([' ', '：', ':', '是', '为']);
                    after.starts_with(|c: char| c.is_ascii_digit()) && digit_numbers(after).first().is_some_and(|n| n == sum)
                })
            })
        };
        ops.lines().filter(|other| !other.trim_start().starts_with("F ")).chain(graph.nodes.iter().map(|n| n.label.as_str())).any(given)
    };
    let written = |text: &str| {
        let text = compact(text);
        let back = given_back.borrow();
        ops.lines().chain(graph.nodes.iter().map(|n| n.label.as_str())).chain(back.iter().map(String::as_str)).any(|other| compact(other).contains(&text))
    };
    let mut out: Vec<Cow<str>> = ops.lines().filter_map(|line| {
        let command = line.trim_start();
        if !["Q ", "F ", "L ", "K "].iter().any(|tag| command.starts_with(*tag)) {
            return Some(Cow::Borrowed(line));
        }
        match parse_ops(command).pop() {
            Some(Op::Attached(Kind::Question, target, label)) => {
                let short = label.to_lowercase();
                let housekeeping = ["有没有补充", "有没有什么补充", "还有什么补充", "有补充吗", "anything to add", "any other comments"]
                    .iter().any(|cue| short.contains(*cue));
                if housekeeping || contradicts_range(&label) {
                    return None;
                }
                if still_open || (asks_a_question(said) && asks_a_question(&label)) {
                    return Some(Cow::Borrowed(line));
                }
                // A plan said as a condition ("如果下雨活动就延期") that the model turned into a question about it
                // ("下雨是否延期？"): the condition as said, rather than nothing; under what the question was on, or
                // on its own when it was on nothing. When the reply states it already, as an item or a note with
                // the same two sides and the same negation ("下雨则延期"), the question only goes.
                if let Some((rule, left, right)) = spoken_condition(&label, said) {
                    let negated = |text: &str| ["不", "没", "别", "无需"].iter().any(|n| text.contains(n));
                    let stated = ops.lines().any(|other| {
                        let other = other.trim_start();
                        let body = compact(other);
                        ["L ", "K ", "N "].iter().any(|tag| other.starts_with(tag)) && body.contains(&left) && body.contains(&right) && negated(other) == negated(&rule)
                    });
                    if stated || written(&rule) {
                        return None;
                    }
                    given_back.borrow_mut().push(rule.clone());
                    return Some(Cow::Owned(match place(target) {
                        Some(target) => format!("L {target} 「{rule}」"),
                        None => format!("N 「{rule}」"),
                    }));
                }
                let option = ["是否可行", "是否适合", "能否采用", "要不要考虑"].iter()
                    .find_map(|phrase| label.trim_end_matches(['?', '？']).strip_suffix(*phrase))?.trim();
                let proposes = ["另外一方面", "另一种方案", "另一个方案", "备选", "可以试试", "也可以考虑", "还可以", "建议"]
                    .iter().any(|cue| spoken.contains(*cue));
                if option.chars().count() < 2 || !proposes || !said.contains(option)
                    || ops.lines().any(|line| line.trim_start().starts_with("L ") && line.contains(option))
                {
                    return None;
                }
                Some(Cow::Owned(format!("L {} 「备选：{option}」", place(target)?)))
            }
            Some(Op::Attached(Kind::Formula, target, label)) => {
                let supported = (looks_like_formula(&label) && (math_spoken || looks_like_formula(said)))
                    || (math_spoken && label.contains(['/', '+', '*', '^']));
                // A number with a unit ("100元", "30%") the line never said nor the board has is made up, math words or
                // not: the formula goes. Symbols and bare numbers, as a lesson's formulas have them, are not judged.
                if supported && amounts(&label).iter().all(|(n, _)| known(n)) {
                    return Some(Cow::Borrowed(line));
                }
                // Nothing is put back from a line that is still open or asks.
                if supported || still_open || asks_a_question(said) {
                    return None;
                }
                // A sum the line says in words ("合计40元", "两项加起来是160元"): what was said of it, with the
                // quantities and prices said just before, in place of the model's own working.
                let total = spoken_total(&label, said, graph, &written).filter(|total| !written(total))?;
                if total_given(&digit_numbers(&total).pop()?) {
                    return None;
                }
                given_back.borrow_mut().push(total.clone());
                Some(Cow::Owned(format!("L {} 「{total}」", place(target)?)))
            }
            Some(Op::L(target, label)) => {
                if contradicts_range(&label) || is_bare_placeholder(&label) {
                    return None;
                }
                match unsaid_done(&label, said)? {
                    Cow::Borrowed(_) => Some(Cow::Borrowed(line)),
                    Cow::Owned(kept) => Some(Cow::Owned(format!("L {} 「{kept}」", place(Some(target))?))),
                }
            }
            Some(Op::K(target, label)) => {
                if contradicts_range(&label) || is_bare_placeholder(&label) {
                    return None;
                }
                match unsaid_done(&label, said)? {
                    Cow::Borrowed(_) => Some(Cow::Borrowed(line)),
                    Cow::Owned(kept) => Some(Cow::Owned(format!("K {} 「{kept}」", place(Some(target))?))),
                }
            }
            _ => None,
        }
    }).collect();
    // The line's last clause, when it says a total outright ("两项加起来是160元") and the reply left it out: as said,
    // under the one thing the reply puts this line's amounts on. Only from a settled line, for a clause with one
    // amount in a unit those have and a number the reply does not give at all, when every amount of the reply is one
    // the line says or the board has, the reply opens no topic, and nothing written already says it.
    // The usual line has no such clause: its own words are checked first, and only then the reply's.
    let last = clauses(said).last().copied().unwrap_or_default();
    let lower = last.to_lowercase();
    if let [(sum, unit)] = amounts(last).as_slice() {
        let settled = !still_open && !asks_a_question(said) && !takes_back(said) && !CONDITION_OPENERS.iter().any(|cue| said.contains(cue));
        if settled && TOTAL_CUES.iter().any(|cue| lower.contains(cue)) && !ops.lines().any(|l| digit_numbers(l).contains(sum)) {
            let (mut targets, mut units, mut doubt) = (vec![], vec![], false);
            for line in ops.lines() {
                let (target, label) = match parse_ops(line.trim_start()).pop() {
                    Some(Op::T(_)) => {
                        doubt = true;
                        continue;
                    }
                    Some(Op::L(target, label) | Op::K(target, label)) => (Some(target), label),
                    Some(Op::Attached(Kind::Formula, target, label)) => (target, label),
                    _ => continue,
                };
                let found = amounts(&label);
                doubt |= found.iter().any(|(n, _)| !known(n));
                if !found.is_empty() {
                    targets.push(place(target));
                    units.extend(found.into_iter().map(|(_, unit)| unit));
                }
            }
            if let [Some(target), ..] = targets.as_slice() {
                if !doubt && targets.iter().all(|t| t.as_ref() == Some(target)) && units.contains(unit) && !written(last) && !total_given(sum) {
                    if let Some(text) = atomic(last) {
                        out.push(Cow::Owned(format!("L {target} 「{text}」")));
                    }
                }
            }
        }
    }
    out.join("\n")
}

/// Bare placeholders carry no substantive content for an item or note.
fn is_bare_placeholder(label: &str) -> bool {
    let trimmed = label.trim().trim_end_matches(['。', '.', '！', '!', '？', '?', '…']).trim();
    matches!(
        trimmed.to_ascii_lowercase().as_str(),
        "待定" | "待确认" | "未决定" | "待讨论" | "tbd" | "undecided" | "to be decided" | "to be confirmed"
    )
}

/// Letters and digits only, lowercased, for comparing what is written with what was said.
fn compact(text: &str) -> String {
    text.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// The numbers written in digits in `text`, each whole: "40" is not "4".
fn digit_numbers(text: &str) -> Vec<String> {
    static NUMBER: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let number = NUMBER.get_or_init(|| regex::Regex::new(r"[0-9]+(?:\.[0-9]+)?").expect("number pattern"));
    number.find_iter(text).map(|m| m.as_str().trim_end_matches(".0").to_string()).collect()
}

/// A line's clauses, cut at its punctuation.
fn clauses(said: &str) -> Vec<&str> {
    said.split(['，', '。', '；', '！', '？', '、', ',', ';', '!', '?']).map(|c| c.trim().trim_end_matches('.').trim()).filter(|c| !c.is_empty()).collect()
}

/// Said text fit to stand as one label as it is: no quote marks or line breaks that would end the label or start
/// another command. Anything else is not used at all, rather than changed.
fn atomic(text: &str) -> Option<String> {
    let text = text.trim();
    (!text.is_empty() && !text.contains(['「', '」', '"', '\n', '\r'])).then(|| text.to_string())
}

/// A line that takes back, corrects or only supposes what it says ("不是", "实际", "只是举例", "并未决定"): no
/// clause of it is written as if settled.
fn takes_back(said: &str) -> bool {
    ["不是", "不对", "并非", "实际", "其实", "更正", "说错", "作废", "撤回", "不算", "举例", "比如", "并未", "未决定", "没决定", "还没定", "待定", "不一定", "可能", "也许", "看情况"]
        .iter()
        .any(|cue| said.contains(cue))
}

/// Words that open a condition: what follows is supposed, not settled.
const CONDITION_OPENERS: [&str; 4] = ["如果", "要是", "假如", "万一"];

/// The numbers in `text` written with a unit after them ("100元", "30%", "10条"), as an amount is, rather than alone
/// or with letters, as a formula's are; each with its unit.
fn amounts(text: &str) -> Vec<(String, String)> {
    static AMOUNT: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let amount = AMOUNT.get_or_init(|| regex::Regex::new(r"([0-9]+(?:\.[0-9]+)?)\s*([\p{Han}%％])").expect("amount pattern"));
    amount.captures_iter(text).map(|c| (digit_numbers(&c[1]).remove(0), c[2].to_string())).collect()
}

/// Words that say a number is a total.
const TOTAL_CUES: [&str; 10] = ["合计", "一共", "共计", "总共", "总计", "加起来", "总价", "总预算", "in total", "altogether"];

/// A total the line says in words, for a formula the model wrote of it ("10条 × 4元 = 40元" for "买10条反光带，
/// 每条4元，合计40元"): the clause saying it, as said, with the clauses just before it that give the formula's
/// other numbers. The model's numbers only find the clauses; nothing it worked out is written. Only when its
/// total is said with a word for a total, and each of its numbers was said in the line or is on the board.
fn spoken_total(label: &str, said: &str, graph: &Graph, written: &dyn Fn(&str) -> bool) -> Option<String> {
    // Nor from one that only supposes it ("如果…合计40元").
    if takes_back(said) || CONDITION_OPENERS.iter().any(|cue| said.contains(cue)) {
        return None;
    }
    let numbers = digit_numbers(label);
    // The total: after the last "=" of a sum with numbers before it, or the one number of a label that names a
    // total ("总预算：160元"). Not "x = 1".
    let total = match label.rsplit_once(['=', '＝']) {
        Some((_, after)) if numbers.len() >= 2 => digit_numbers(after).into_iter().next()?,
        None if numbers.len() == 1 && (label.contains('总') || TOTAL_CUES.iter().any(|cue| label.to_lowercase().contains(cue))) => numbers[0].clone(),
        _ => return None,
    };
    let spoken = digit_numbers(said);
    let board: Vec<String> = graph.nodes.iter().flat_map(|n| digit_numbers(&n.label)).collect();
    if !numbers.iter().all(|n| spoken.contains(n) || board.contains(n)) {
        return None;
    }
    let parts = clauses(said);
    let at = parts.iter().position(|c| {
        let lower = c.to_lowercase();
        digit_numbers(c).contains(&total) && TOTAL_CUES.iter().any(|cue| lower.contains(cue))
    })?;
    // Back over the clauses that give its other numbers, to the first that gives none or is written already.
    let mut from = at;
    while from > 0 && digit_numbers(parts[from - 1]).iter().any(|n| numbers.contains(n) && *n != total) && !written(parts[from - 1]) {
        from -= 1;
    }
    let wide = said.chars().any(|c| (c as u32) >= 0x2E80);
    atomic(&parts[from..=at].join(if wide { "，" } else { ", " }))
}

/// A plan said as a condition, for a question the model made of it: "如果下雨活动就延期" for "下雨是否延期？". The
/// question must ask whether the very thing said follows from the very condition said, with its own words on
/// each side; the clause is given as said, a negation in it too. Nothing when the line takes it back or only
/// supposes it. Given with the question's two sides, compacted.
fn spoken_condition(question: &str, said: &str) -> Option<(String, String, String)> {
    static RULE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let rule = RULE.get_or_init(|| {
        regex::Regex::new(r"(?:如果|要是|假如|万一)([^。；！？;!?]+?)(?:的话)?[，,]?(?:那就|就|则)([^，。；！？,;!?]+)").expect("condition pattern")
    });
    if takes_back(said) {
        return None;
    }
    let core = question.trim().trim_end_matches(['?', '？']);
    let (left, right) = ["是否", "要不要", "会不会"].iter().find_map(|cue| core.split_once(*cue))?;
    // A question may open with the condition's own word ("如果下雨活动是否延期"); the sides are compared without it.
    let left = CONDITION_OPENERS.iter().fold(left.trim(), |left, opener| left.strip_prefix(opener).unwrap_or(left));
    let (left, right) = (compact(left), compact(right));
    if left.chars().count() < 2 || right.chars().count() < 2 {
        return None;
    }
    let found = rule.captures(said)?;
    let (condition, then) = (compact(&found[1]), compact(&found[2]));
    if !condition.contains(&left) || !then.contains(&right) {
        return None;
    }
    Some((atomic(&found[0])?, left, right))
}

/// A note or item saying something is already done ("已同步") that the line does not say is done. A claim that is
/// a clause of its own is taken out and the rest kept ("集合地点变更，已同步" to "集合地点变更"); one inside other
/// words ("报告已完成") takes the whole label with it; nothing is left of a label that was only the claim.
///
/// Said done is a clause of the line with "已同步", "已经同步" or "同步了" in it, that does not ask ("已同步了吗") and
/// has no 不, 没, 未 or 非 just before it ("还没同步", "不是已同步"). Where the line speaks of the verb in more than one
/// clause, the clauses that share words with the rest of the label are the ones that count ("雨天方案已同步，活动日程
/// 还没同步" does not make "活动日程，已同步"); every one of them must say it done.
fn unsaid_done<'a>(label: &'a str, said: &str) -> Option<std::borrow::Cow<'a, str>> {
    static DONE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let done = DONE.get_or_init(|| regex::Regex::new(r"已经?(同步|完成|通知|发送|确认|提交|上线|修复)了?").expect("done pattern"));
    let rest: Vec<char> = compact(&done.replace_all(label, "")).chars().collect();
    let shares = |clause: &str| rest.windows(2).any(|pair| clause.contains(&pair.iter().collect::<String>()));
    let said_done = |verb: &str| {
        let speaking: Vec<&str> = clauses(said).into_iter().filter(|c| c.contains(verb)).collect();
        let about: Vec<&str> = speaking.iter().copied().filter(|c| shares(c)).collect();
        let counted = if about.is_empty() { speaking } else { about };
        let affirmed = |clause: &str| {
            let at = [format!("已{verb}"), format!("已经{verb}"), format!("{verb}了")].iter().find_map(|form| clause.find(form.as_str()));
            at.is_some_and(|at| {
                let before: Vec<char> = clause[..at].chars().collect();
                !asks_a_question(clause) && !before.iter().rev().take(4).any(|c| matches!(c, '不' | '没' | '未' | '非'))
            })
        };
        !counted.is_empty() && counted.iter().all(|c| affirmed(c))
    };
    let separator = ['，', ',', '、', '；', ';'];
    let mut kept = String::new();
    let mut from = 0;
    for m in done.captures_iter(label) {
        if said_done(&m[1]) {
            continue;
        }
        let whole = m.get(0).expect("the match");
        let before = label[from..whole.start()].trim_end();
        let after = label[whole.end()..].trim_start();
        let alone = (before.is_empty() || before.ends_with(separator)) && (after.is_empty() || after.starts_with(separator));
        if !alone {
            return None;
        }
        kept.push_str(before.trim_end_matches(separator));
        from = whole.end();
    }
    if from == 0 {
        return Some(std::borrow::Cow::Borrowed(label));
    }
    kept.push_str(&label[from..]);
    let kept = kept.trim().trim_matches(separator).trim().to_string();
    (compact(&kept).chars().count() >= 2).then_some(std::borrow::Cow::Owned(kept))
}

/// Whether a label is only when or where something is ("周六晚上6点半", "地点：东门"), a detail of a topic rather
/// than a name for it.
fn only_when_or_where(label: &str) -> bool {
    static WHEN: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let when = WHEN.get_or_init(|| {
        regex::Regex::new(r"(?i)今天|明天|后天|今晚|明晚|本周|下周|这周|月底|[0-9一二三四五六七八九十]{1,2}月[0-9一二三四五六七八九十]{1,3}[日号]|上午|下午|早上|中午|晚上|傍晚|凌晨|[0-9一二三四五六七八九十两]{1,3}(?:点(?:半|一刻|[0-9]{1,2}分)?|:[0-9]{2})(?:\s*[ap]m)?|\b(?:at|on|noon|midnight)\b").expect("time pattern")
    });
    let label = ["下周", "上周", "本周", "这周", "下星期", "上星期", "本星期", "这星期"].iter().fold(label.trim().to_string(), |l, w| l.replace(w, "周"));
    let label = label.as_str();
    let lower = label.to_lowercase();
    let place = ["地点", "集合地点", "地址", "location", "venue", "place"].iter().any(|p| {
        lower.strip_prefix(p).is_some_and(|rest| rest.trim_start().starts_with([':', '：']))
    });
    let time_said = weekday_pattern().is_match(label) || when.is_match(label);
    let rest = when.replace_all(&weekday_pattern().replace_all(label, " "), " ").to_lowercase();
    let rest = ["时间", "日期", "time", "date"].iter().fold(rest, |rest, p| rest.replace(p, " "));
    place || (time_said && compact(&rest).is_empty())
}

/// A group the line names ("…都是安全保障，记在同一个主题下") whose members the board shows in different ways: a box
/// of a diagram is framed, a topic boxed on its own, a line of text shows nothing (board_layout::group_shows). Drawn,
/// it frames one of them and reads as if the rest were not in it. Nor can a group of lines of text alone be seen at
/// all: the line's grouping, and anything else the model put in it, would be on the board unseen. In its place, the
/// clause of the line that names the group, as said, as a note, once however often it is grouped; nothing on the
/// board is moved, joined or grouped, and the rest of the reply stays. A group whose members all show it, one the
/// line does not name, or a clause that cannot be written whole, is left as the model wrote it.
fn visible_groups(ops: &str, said: &str, graph: &Graph) -> String {
    use alcyo_board::board_layout::{is_diagram, is_head};
    if !ops.lines().any(|line| line.trim_start().starts_with("G ")) {
        return ops.to_string();
    }
    let mut after = graph.clone();
    after.apply(&parse_ops(ops));
    let written = |text: &str| ops.lines().chain(graph.nodes.iter().map(|n| n.label.as_str())).any(|other| compact(other).contains(&compact(text)));
    let mut noted: Vec<String> = vec![];
    ops.lines()
        .filter_map(|line| {
            let Some(Op::G(name, _)) = parse_ops(line.trim_start()).pop() else { return Some(line.to_string()) };
            let Some(group) = after.groups.iter().find(|g| alcyo_board::graph::norm(&g.label) == alcyo_board::graph::norm(&name)) else { return Some(line.to_string()) };
            let mut looks: Vec<u8> = after.nodes.iter().filter(|n| n.group.as_deref() == Some(group.id.as_str())).map(|n| if is_head(&after, n) { 0 } else if is_diagram(&after, n) { 1 } else { 2 }).collect();
            looks.sort_unstable();
            looks.dedup();
            let named = clauses(said).into_iter().find(|clause| compact(clause).contains(&compact(&name))).and_then(atomic);
            // Shown in part, or not at all: every member a line of text.
            let unseen = looks.len() > 1 || looks == [2];
            match named {
                Some(clause) if unseen => {
                    let new = !written(&clause) && !noted.iter().any(|n| compact(n) == compact(&clause));
                    noted.push(clause.clone());
                    new.then(|| format!("N 「{clause}」"))
                }
                _ => Some(line.to_string()),
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Preserve the existing action when a partial update comes back as a short replacement label.
fn keep_action_details(ops: &str, said: &str, graph: &Graph) -> String {
    let words = said.to_ascii_lowercase();
    // Only words that say the rest stays: "还是" as often means "rather" ("还是改成周五小王来做吧"), and "改" opens
    // many words that change nothing of the date.
    let keeps_rest = ["不变", "照旧", "其他照旧", "unchanged", "stays the same", "still "].iter().any(|cue| words.contains(cue));
    let reschedules = ["改到", "改成", "改为", "改在", "推迟", "延到", "延后", "提前到", "instead", "move to", "move it", "reschedul"].iter().any(|cue| words.contains(cue));
    let condition = words.contains("才考虑") || words.contains("only consider") || words.contains("only if");
    let renames = ["标题", "改名", "重命名", "题目", "主题改", "话题改", "主题叫", "话题叫", "rename", "retitle", "title"].iter().any(|cue| words.contains(cue));
    ops.lines()
        .filter_map(|line| {
            if condition && line.trim_start().starts_with("D ") {
                if let Some(Op::D(Ref::Id(id))) = parse_ops(line).pop() {
                    if graph.nodes.iter().any(|n| n.id == id && n.kind == Kind::Question && shares_percentage(&n.label, said)) {
                        return None;
                    }
                }
            }
            if !line.trim_start().starts_with("R ") {
                return Some(line.to_string());
            }
            let Some(Op::R(Ref::Id(id), label)) = parse_ops(line).pop() else { return Some(line.to_string()) };
            let Some(old) = graph.nodes.iter().find(|n| n.id == id) else { return Some(line.to_string()) };
            // An item the line names, struck out by the same answer and renamed to word for word the name of another item
            // under the same parent, a name neither asked for nor said: the model read the other choice as the one
            // rejected ("那自建先不做了" striking 「方案一：自建」 and renaming it 「方案二：买 SaaS」), which would make two of
            // it. The rename goes; the strike and the rest stand. Only with this the answer's one rename and nothing
            // deleted, so the board as it is says what the other is called; else as the model wrote it.
            if old.kind == Kind::Item && old.parent.is_some() && old.label != label && !renames && !reschedules {
                // Cheapest first: the names are compared only where the board would have two of one.
                let codes = |code: &str| ops.lines().filter(|l| l.trim_start().starts_with(code)).count();
                let named = |name: &str, other: &str| heard_whole(said, name) || adds_spoken_detail(other, name, said);
                if codes("R ") == 1
                    && codes("D ") == 0
                    && ops.lines().any(|l| l.trim_start().starts_with("M ") && matches!(parse_ops(l).pop(), Some(Op::M(Ref::Id(m), mark, None)) | Some(Op::Said(Ref::Id(m), mark, _)) if m == id && mark == "划掉"))
                    && graph.nodes.iter().any(|n| n.id != id && n.parent == old.parent && n.kind == Kind::Item && n.label == label)
                    && named(&old.label, &label)
                    && !named(&label, &old.label)
                    // Naming it anew in words the cue list lacks ("自建的名字换成…", "更名", "改叫"): asked for. "换成" alone
                    // ("换成现成的") is choosing the other, not this.
                    && !["名字换成", "名字改", "更名", "改叫"].iter().any(|cue| said.contains(cue))
                {
                    return None;
                }
            }
            // A topic renamed to only when or where it is ("周六夜骑活动" to "周六晚上6点半") loses what it is about:
            // the detail goes under it instead, unless the line asks for a new title.
            if old.kind == Kind::Topic && only_when_or_where(&label) && !renames {
                return Some(format!("L {id} 「{label}」"));
            }
            if old.kind == Kind::Question && !label.ends_with(['?', '？']) && !said.ends_with(['?', '？']) && reschedules {
                return None;
            }
            // The model's label carries something said that the old one lacks, as another owner: what it wrote stands.
            if !keeps_rest || old.kind != Kind::Item || adds_spoken_detail(&old.label, &label, said) {
                return Some(line.to_string());
            }
            if reschedules {
                if let Some(updated) = replace_explicit_weekday(&old.label, said) {
                    return Some(format!("R {id} 「{updated}」"));
                }
            }
            if old.label.chars().count() >= 10 && label.chars().count() * 2 < old.label.chars().count() {
                let english = board_is_english(
                    &[],
                    &Utterance { speaker: None, text: format!("{said} {}", old.label), pointing: vec![] },
                );
                let prefix = if english { "Update: " } else { "更新：" };
                Some(format!("K {id} 「{prefix}{label}」"))
            } else {
                Some(line.to_string())
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Whether `said` holds `name` whole, in any case: where it begins or ends with a letter or digit of the Latin
/// alphabet, as a word of its own ("A" in "Drop A" or "A不要了", not in "Cancel"); other writing as it is.
fn heard_whole(said: &str, name: &str) -> bool {
    let (said, name) = (said.to_lowercase(), name.to_lowercase());
    let word = |c: Option<char>| c.is_some_and(|c| c.is_ascii_alphanumeric());
    !name.is_empty()
        && said.match_indices(&name).any(|(at, _)| {
            let (before, after) = (said[..at].chars().next_back(), said[at + name.len()..].chars().next());
            !(word(name.chars().next()) && word(before)) && !(word(name.chars().next_back()) && word(after))
        })
}

/// Whether `label` says something that `said` said and `old` does not, leaving dates aside: a new owner, a new
/// place or a new number, which keeping `old` with only its date changed would lose. Chinese is compared two
/// characters at a time, other words whole.
fn adds_spoken_detail(old: &str, label: &str, said: &str) -> bool {
    let undated = |text: &str| weekday_pattern().replace_all(text, " ").to_lowercase();
    let (old, label, said) = (undated(old), undated(label), said.to_lowercase());
    let compact = |text: &str| text.chars().filter(|c| c.is_alphanumeric()).collect::<String>();
    let (old_compact, said_compact) = (compact(&old), compact(&said));
    let wide = |c: char| (c as u32) >= 0x2E80;
    let chars: Vec<char> = label.chars().collect();
    let cjk = chars.windows(2).filter(|pair| pair.iter().all(|&c| wide(c) && c.is_alphanumeric())).map(|pair| pair.iter().collect::<String>());
    let latin = label.split(|c: char| !c.is_ascii_alphanumeric()).filter(|word| word.len() >= 2).map(str::to_string);
    let old_words: std::collections::HashSet<&str> = old.split(|c: char| !c.is_ascii_alphanumeric()).collect();
    cjk.filter(|pair| !old_compact.contains(pair.as_str())).any(|pair| said_compact.contains(&pair))
        || latin.filter(|word| !old_words.contains(word.as_str())).any(|word| said.split(|c: char| !c.is_ascii_alphanumeric()).any(|w| w == word))
}

fn weekday_pattern() -> &'static regex::Regex {
    static WEEKDAY: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    WEEKDAY.get_or_init(|| regex::Regex::new(r"(?ix)(?:周|星期)[一二三四五六日天](?:(?:上午|下午|早上|中午|晚上)?[0-9]{1,2}(?:点(?:半|[0-9]{1,2}分)?|:[0-9]{2})|上午|下午|早上|中午|晚上)?前?|\b(?:Monday|Tuesday|Wednesday|Thursday|Friday|Saturday|Sunday)(?:\s+(?:at\s+)?(?:[0-9]{1,2}(?::[0-9]{2})?(?:\s*[ap]m)?|noon|midnight))?\b").expect("weekday pattern"))
}

/// With one explicitly stated replacement weekday, keep the rest of the action word for word.
fn replace_explicit_weekday(action: &str, said: &str) -> Option<String> {
    if action.contains(['「', '」', '\n']) {
        return None;
    }
    let date = weekday_pattern();
    let mut prior = date.find_iter(action);
    let old = prior.next()?;
    let mut new = date.find_iter(said);
    let replacement = new.next()?;
    if prior.next().is_some() || new.next().is_some() || old.as_str().eq_ignore_ascii_case(replacement.as_str()) {
        return None;
    }
    Some(format!("{}{}{}", &action[..old.start()], replacement.as_str(), &action[old.end()..]))
}

fn shares_percentage(a: &str, b: &str) -> bool {
    static PERCENTAGE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let words = PERCENTAGE.get_or_init(|| regex::Regex::new(r"[0-9]+(?:\.[0-9]+)?%").expect("percentage pattern"));
    words.find_iter(a).any(|a| words.find_iter(b).any(|b| a.as_str() == b.as_str()))
}

/// One model turn for one line of speech.
pub fn propose(provider: &Provider, graph: &Graph, recent: &[Utterance], next: &Utterance, guidance: Guidance, hint: Option<&str>) -> Result<Reply> {
    propose_with(provider, graph, recent, next, guidance, hint, &sound::Glossary::default(), &[])
}

/// How long a line a local model hears in one turn, counting a Chinese or Japanese character as 1 and any
/// other character as 0.3. A local reply holds at most 8 operations, which a longer line runs past: the rest
/// of it never reaches the board. On the eval's long-line case, cutting the line raised Qwen 4B from node
/// 0.50 / edge 0.00 to 0.90 / 0.61, but lowered DeepSeek from 0.93 / 0.80 to 0.85 / 0.63 over three
/// passes each: a remote reply has room for the whole line and does better seeing all of it.
const PIECE_UNITS: f32 = 90.0;
/// A line of this many sentences or more is cut about a sentence at a time, however short it is.
const MANY_SENTENCES: usize = 3;
/// About one sentence: room for one of 20 Chinese characters, or two short ones together.
const SENTENCE_UNITS: f32 = 24.0;

fn units(text: &str) -> f32 {
    text.chars().filter(|c| !c.is_whitespace()).map(|c| if (c as u32) >= 0x2E80 { 1.0 } else { 0.3 }).sum()
}

/// A line cut into pieces the model can answer whole: at sentence ends, and at commas where one sentence
/// alone is too long, each piece as many sentences as fit. A line short enough stays as it is, unless it
/// runs several sentences together, as lines heard while the model was busy do: then each piece is about a
/// sentence ([`MANY_SENTENCES`]), which a small model answers step by step instead of folding the steps into
/// a few nodes.
pub fn pieces(text: &str) -> Vec<String> {
    let ends = ['。', '！', '？', '；', '!', '?', ';', '.'];
    // A full stop ends a sentence only before a space or the end, so "10.5" and "v0.29" are not counted.
    let chars: Vec<char> = text.trim_end().chars().collect();
    let is_end = |i: usize| ends.contains(&chars[i]) && (chars[i] != '.' || chars.get(i + 1).is_none_or(|n| n.is_whitespace()));
    let sentences_in = (0..chars.len()).filter(|&i| is_end(i)).count() + usize::from(chars.last().is_some_and(|_| !is_end(chars.len() - 1)));
    let limit = if sentences_in >= MANY_SENTENCES { SENTENCE_UNITS } else { PIECE_UNITS };
    if units(text) <= limit {
        return vec![text.to_string()];
    }
    // Ends of sentences, and of clauses as a fallback; a full stop ends one only before a space or the end,
    // so "10.5" and "v0.29" stay whole.
    let cut = |text: &str, marks: &[char]| -> Vec<String> {
        let chars: Vec<char> = text.chars().collect();
        let (mut out, mut start) = (vec![], 0);
        for (i, &c) in chars.iter().enumerate() {
            let full_stop = c == '.' && chars.get(i + 1).is_none_or(|n| n.is_whitespace());
            if marks.contains(&c) || (full_stop && marks.contains(&'.')) {
                out.push(chars[start..=i].iter().collect::<String>());
                start = i + 1;
            }
        }
        if start < chars.len() {
            out.push(chars[start..].iter().collect());
        }
        out.into_iter().filter(|s: &String| !s.trim().is_empty()).collect()
    };
    let mut sentences = vec![];
    // A sentence is cut at its commas only when it is too long for a piece of its own.
    for sentence in cut(text, &ends) {
        if units(&sentence) > PIECE_UNITS {
            sentences.extend(cut(&sentence, &['，', '、', ',']));
        } else {
            sentences.push(sentence);
        }
    }
    let mut out: Vec<String> = vec![];
    for sentence in sentences {
        match out.last_mut() {
            Some(last) if units(last) + units(&sentence) <= limit => last.push_str(&sentence),
            _ => out.push(sentence),
        }
    }
    out.into_iter().map(|p| p.trim().to_string()).collect()
}

/// As [`propose`], telling the model how the glossary writes names and which words in the line may be the
/// board's labels heard in other characters. A long line is said a few sentences at a time ([`pieces`]):
/// each piece sees the board as the pieces before it left it, and has them as its recent lines. The
/// replies come back as one, as if the line had been answered in one turn. Only a model with a short reply
/// is given pieces (see [`PIECE_UNITS`]), and a line about what was circled is not cut, since what it asks
/// for must happen once.
pub fn propose_with(provider: &Provider, graph: &Graph, recent: &[Utterance], next: &Utterance, guidance: Guidance, hint: Option<&str>, glossary: &sound::Glossary, references: &[(u32, String)]) -> Result<Reply> {
    if next.pointing.is_empty() && backchannel(&next.text) {
        return Ok(Reply::default());
    }
    let parts = if provider.short_reply() && next.pointing.is_empty() { pieces(&next.text) } else { vec![next.text.clone()] };
    if parts.len() == 1 {
        let ops = if provider.short_reply() && next.pointing.is_empty() && units(&next.text) <= 18.0 { 5 } else { 8 };
        return propose_once(provider, graph, recent, next, guidance, hint, glossary, references, ops);
    }
    let (mut board, mut heard) = (graph.clone(), recent.to_vec());
    let mut whole = Reply::default();
    let mut hint_left = hint;
    let mut ran = false;
    for text in parts {
        let piece = Utterance { speaker: next.speaker.clone(), text: text.clone(), pointing: vec![] };
        if turns::nothing_to_draw(&text) {
            heard.push(piece);
            continue;
        }
        ran = true;
        let context = &heard[heard.len().saturating_sub(CONTEXT_LINES)..];
        let reply = propose_once(provider, &board, context, &piece, guidance, hint_left.take(), glossary, references, 8)?;
        board.apply(&parse_ops(&reply.ops));
        let ops_trimmed = reply.ops.trim();
        if !ops_trimmed.is_empty() && ops_trimmed != "-" {
            if !whole.ops.is_empty() {
                whole.ops.push('\n');
            }
            whole.ops.push_str(ops_trimmed);
        }
        whole.ms += reply.ms;
        whole.tokens_in += reply.tokens_in;
        whole.tokens_cached += reply.tokens_cached;
        whole.tokens_out += reply.tokens_out;
        let add = |a: Option<u64>, b: Option<u64>| match (a, b) { (None, None) => None, (a, b) => Some(a.unwrap_or(0) + b.unwrap_or(0)) };
        let addf = |a: Option<f64>, b: Option<f64>| match (a, b) { (None, None) => None, (a, b) => Some(a.unwrap_or(0.0) + b.unwrap_or(0.0)) };
        whole.prompt_read = add(whole.prompt_read, reply.prompt_read);
        whole.prompt_ms = addf(whole.prompt_ms, reply.prompt_ms);
        whole.predicted_ms = addf(whole.predicted_ms, reply.predicted_ms);
        heard.push(piece);
    }
    if whole.ops.is_empty() && ran {
        whole.ops = "-".to_string();
    }
    Ok(whole)
}

/// The turns of one batch ([`batch`]) as one request: a single turn as [`propose_with`] asks it (a long one cut into
/// pieces for a local model); several together, each with its speaker's name, in one request without cutting, a
/// local reply given room for more operations ([`batch::local_ops`]).
#[allow(clippy::too_many_arguments)]
pub fn propose_turns(provider: &Provider, graph: &Graph, recent: &[Utterance], turns: &[Utterance], guidance: Guidance, hint: Option<&str>, glossary: &sound::Glossary, references: &[(u32, String)]) -> Result<Reply> {
    let Some(next) = turns::together(turns) else { return Ok(Reply::default()) };
    if turns.len() == 1 {
        return propose_with(provider, graph, recent, &next, guidance, hint, glossary, references);
    }
    if next.pointing.is_empty() && backchannel(&next.text) {
        return Ok(Reply::default());
    }
    let ops = if provider.short_reply() { batch::local_ops(turns.len()) } else { 8 };
    propose_once(provider, graph, recent, &next, guidance, hint, glossary, references, ops)
}

/// A turn answered with tool calls. Each call is the command line it stands for, so the reply is the same
/// as the command harness's and the board applies it the same way. Checked, the model then sees the board its
/// calls drew and may correct it, until it calls nothing or the rounds run out.
fn propose_tools(provider: &Provider, graph: &Graph, prompt: Vec<Value>, harness: tools::Harness, english: bool) -> Result<Reply> {
    let mut messages = tools::messages(&prompt[..prompt.len() - 1]);
    messages.push(prompt[prompt.len() - 1].clone());
    let started = Instant::now();
    let (mut board, mut lines) = (graph.clone(), vec![]);
    let mut whole = Reply::default();
    let rounds = if harness == tools::Harness::ToolsChecked { 1 + tools::CHECK_ROUNDS } else { 1 };
    for round in 0..rounds {
        let reply = provider.call_tools(&messages)?;
        whole.tokens_in += reply["usage"]["prompt_tokens"].as_u64().unwrap_or(0);
        whole.tokens_cached += reply["usage"]["prompt_cache_hit_tokens"].as_u64().or_else(|| reply["usage"]["prompt_tokens_details"]["cached_tokens"].as_u64()).unwrap_or(0);
        whole.tokens_out += reply["usage"]["completion_tokens"].as_u64().unwrap_or(0);
        whole.reasoning_tokens += reasoning_tokens(&reply);
        if let Some(thought) = reasoning(&reply) {
            whole.thinking.push_str(thought);
        }
        let calls = tools::calls(&reply);
        if calls.is_empty() {
            break;
        }
        for command in calls.iter().filter_map(|(_, c)| c.as_ref()) {
            board.apply(&parse_ops(command));
            lines.push(command.clone());
        }
        if round + 1 == rounds {
            break;
        }
        messages.push(tools::echo(&reply)?);
        messages.extend(tools::results(&calls, &board, round + 2 == rounds, english));
    }
    whole.ops = lines.join("\n");
    whole.ms = started.elapsed().as_millis();
    Ok(whole)
}

/// How much of a line's message, in characters, goes to the board and the lines before it, for a local
/// model: its instructions and examples take about 2,400 tokens of the server's 6,144, and the board of a long
/// meeting would otherwise take the rest and more, failing every line (#314). A character is a token or less
/// for Qwen; models that spend more still fit, and one that does not is asked again with half.
const LOCAL_PROMPT_CHARS: usize = 2400;

/// One model turn for one piece of a line.
#[allow(clippy::too_many_arguments)]
fn propose_once(provider: &Provider, graph: &Graph, recent: &[Utterance], next: &Utterance, guidance: Guidance, hint: Option<&str>, glossary: &sound::Glossary, references: &[(u32, String)], ops: usize) -> Result<Reply> {
    let english = board_is_english(recent, next);
    let has_source = graph.nodes.iter().any(|node| matches!(node.kind, Kind::Region | Kind::Clip));
    let mut messages = board_messages(english, guidance.rules, matches!(provider, Provider::Local { .. }) && guidance.harness == tools::Harness::Commands, has_source)?;
    #[cfg(test)]
    let static_in_system = !matches!(provider, Provider::Scripted(_));
    #[cfg(not(test))]
    let static_in_system = true;
    if static_in_system {
        if let Some(prefix) = sound::meeting_prefix(glossary, english) {
            let sys = messages[0]["content"].as_str().unwrap_or_default().to_string();
            messages[0]["content"] = json!(format!("{sys}\n\n{prefix}"));
        }
    }
    let labels: Vec<&str> = graph.nodes.iter().map(|n| n.label.as_str()).collect();
    // Only a local model's context is too small for a long meeting's board; a remote model sees all of it.
    let local = provider.short_reply();
    let ground = script::grounding(graph, recent, next, glossary);
    // The embedding benchmark's switches (semantic.rs), all off unless set: topics by meaning for a large board. Timed
    // with the turn, as the line waits for it.
    let started = Instant::now();
    let semantic = semantic::active().filter(|_| local);
    let relevance = semantic.and_then(|s| s.relevance(graph, &next.text, english, board_room(recent, next, LOCAL_PROMPT_CHARS)));
    let asked_again = |budget: usize, again: Option<&str>| -> Vec<Value> {
        let mut content = if local { user_message_ranked(graph, recent, next, budget, relevance.as_ref()) } else { user_message(graph, recent, next) };
        if let Some(again) = again {
            content = format!("{again}\n{content}");
        }
        if let Some(h) = hint.filter(|_| guidance.hint) {
            content = format!("{h}\n{content}");
        }
        let note = if static_in_system {
            sound::turn_hints(glossary, references, &next.text, &labels, english)
        } else {
            sound::note_with(glossary, references, &next.text, &labels, english)
        };
        if let Some(note) = note {
            content = format!("{note}\n{content}");
        }
        let mut asked = messages.clone();
        asked.push(json!({ "role": "user", "content": content }));
        asked
    };
    let asked = |budget: usize| asked_again(budget, None);
    let budget = LOCAL_PROMPT_CHARS;
    if guidance.harness != tools::Harness::Commands {
        // Calls are not asked for again; words foreign to the meeting are only dropped.
        let mut reply = propose_tools(provider, graph, asked(budget), guidance.harness, english)?;
        let stray_dropped = script::drop_stray(&reply.ops, english, &ground);
        reply.ops = alcyo_board::identity::keep_apart_from(&unsaid::drop_unsaid(&stray_dropped, graph, &ground), graph, &next.text, next.speaker.as_deref());
        reply.ops = alcyo_board::spoken::keep_spoken(&reply.ops, graph, &next.text);
        reply.ops = alcyo_board::speaker_head::drop_speaker_heads(&reply.ops, graph, next);
        return Ok(reply);
    }
    let keep = if english { script::kept_words(&ground, true) } else { vec![] };
    let turn = |again: Option<&str>| -> Result<(String, Value)> {
        // Still too long for the server, as with a model that spends more tokens on a character: once more with
        // half as much of the board.
        let reply = match provider.call(asked_again(budget, again), graph, english, &keep, ops) {
            Err(e) if format!("{e:#}").contains("context") => provider.call(asked_again(budget / 2, again), graph, english, &keep, ops)?,
            other => other?,
        };
        let ops = strip_thinking(message(&reply)?);
        let ops = if local {
            let grounded = grounded_attachments(&marks_said(ops, &next.text, graph, &next.pointing), &next.text, graph);
            prune_already_on_board(&dedup_ops(&visible_groups(&keep_action_details(&grounded, &next.text, graph), &next.text, graph)), graph)
        } else {
            ops.to_string()
        };
        Ok((ops, reply))
    };
    let (mut ops, mut reply) = turn(None)?;
    // A word in another script that the meeting never had: asked once more, naming it, and what is still
    // there after that is dropped. A local English turn's grammar already rules such words out.
    let stray = script::stray_words(&ops, english, &ground);
    if !stray.is_empty() {
        let first_out = reply["usage"]["completion_tokens"].as_u64().unwrap_or(0);
        // A request asked again that fails leaves the first reply, cleaned, rather than losing the turn.
        if let Ok(again) = turn(Some(&script::ask_again(&stray, english))) {
            (ops, reply) = again;
            if let Some(out) = reply["usage"]["completion_tokens"].as_u64() {
                reply["usage"]["completion_tokens"] = json!(out + first_out);
            }
        }
        ops = script::drop_stray(&ops, english, &ground);
    }
    // Nor is text nobody said, as a number run on and on (unsaid.rs), whichever model wrote it.
    ops = unsaid::drop_unsaid(&ops, graph, &ground);
    // Nor are people or things numbered or lettered apart made one by another name or a new name (identity.rs).
    ops = alcyo_board::identity::keep_apart_from(&ops, graph, &next.text, next.speaker.as_deref());
    ops = alcyo_board::spoken::keep_spoken(&ops, graph, &next.text);
    // Nor the head the line was shown with ("C: …", "说话人 A：…"), copied into a new label (#437, speaker_head.rs).
    ops = alcyo_board::speaker_head::drop_speaker_heads(&ops, graph, next);
    // And a point already there, or past the most one reply adds, is not written.
    if let Some(s) = semantic {
        ops = s.guard(graph, &ops);
    }
    Ok(Reply {
        ops,
        ms: started.elapsed().as_millis(),
        tokens_in: reply["usage"]["prompt_tokens"].as_u64().unwrap_or(0),
        tokens_cached: reply["usage"]["prompt_cache_hit_tokens"].as_u64().or_else(|| reply["usage"]["prompt_tokens_details"]["cached_tokens"].as_u64()).unwrap_or(0),
        tokens_out: reply["usage"]["completion_tokens"].as_u64().unwrap_or(0),
        prompt_read: reply["timings"]["prompt_n"].as_u64(),
        prompt_ms: reply["timings"]["prompt_ms"].as_f64(),
        predicted_ms: reply["timings"]["predicted_ms"].as_f64(),
        thinking: reasoning(&reply).unwrap_or_default().to_string(),
        reasoning_tokens: reasoning_tokens(&reply),
    })
}

pub struct Said {
    /// The transcript line this is, by its id, so the answer finds it whatever its words.
    pub id: Option<String>,
    pub line: Utterance,
    /// When speech ended or the line was submitted; end-to-end timings start here.
    pub ended: Instant,
    pub asr_ms: Option<u128>,
    /// The meeting this was said in, from `Session::meeting`. A line from another meeting is dropped.
    pub meeting: u64,
    /// From `Session::renames_seen`: speakers renamed after this count are renamed in this line too.
    pub renames: usize,
    /// Where in the input it was heard, in seconds from its start to its end; none for a typed line.
    pub span: Option<(f64, f64)>,
}

impl turns::Piece for Said {
    fn utterance(&self) -> &Utterance {
        &self.line
    }
    fn span(&self) -> Option<(f64, f64)> {
        self.span
    }
    fn urgent(&self) -> bool {
        self.asr_ms.is_none() || !self.line.pointing.is_empty()
    }
    fn meeting(&self) -> u64 {
        self.meeting
    }
}

/// Since when the turn held now has been held: none when none is; from now when a closed meeting's turn was just
/// handed on, as what is held is then the new meeting's, its wait not counted from the old one's.
fn hold_began(was: Option<Instant>, holding: bool, closed_handed_on: bool, now: Instant) -> Option<Instant> {
    match (holding, closed_handed_on) {
        (false, _) => None,
        (true, true) => Some(now),
        (true, false) => was.or(Some(now)),
    }
}

/// What a batch of lines is asked with: the board, what was said before, a hint left for the next line, how names
/// are written and the pages cited.
struct Asked {
    seen: Graph,
    recent: Vec<Utterance>,
    note: Option<String>,
    terms: sound::Glossary,
    cited: Vec<(u32, String)>,
}

/// [`Asked`] for a batch of meeting `current`, or None when another meeting has opened since, its hint then left
/// where it is. Read under the board's lock, which [`Session::open`] holds while it changes the meeting, its board,
/// what was said and its hint, so nothing of a meeting opened later goes with the batch; its references are set after
/// it opens, so they are this meeting's too.
#[allow(clippy::too_many_arguments)]
fn asked_for(
    current: u64,
    meeting: &AtomicU64,
    graph: &Mutex<Graph>,
    history: &Mutex<Vec<Utterance>>,
    hint: &Mutex<Option<String>>,
    glossary: &Mutex<sound::Glossary>,
    references: &Mutex<Vec<(u32, String)>>,
) -> Option<Asked> {
    let board = graph.lock().expect("graph lock");
    if meeting.load(Ordering::SeqCst) != current {
        return None;
    }
    let recent = {
        let all = history.lock().expect("history lock");
        all[all.len().saturating_sub(TURN_CONTEXT_LINES)..].to_vec()
    };
    Some(Asked {
        seen: board.clone(),
        recent,
        note: hint.lock().expect("hint lock").take(),
        terms: glossary.lock().expect("glossary lock").clone(),
        cited: references.lock().expect("references lock").clone(),
    })
}

/// How long a turn is held after the last sound of speech, a line or a draft, before it is drawn: drafts come
/// about three times a second while anyone talks, so a second without one is a pause.
const QUIET: Duration = Duration::from_millis(1000);
/// The same without drafts, when only finished lines say someone is talking: lowered from 2.5s to 1.6s to trim
/// dead wait on non-Chinese/draftless turns while still coalescing fast follow-ups.
const QUIET_WITHOUT_DRAFTS: Duration = Duration::from_millis(1600);
/// A turn is drawn after this long however it goes on, so the board never falls far behind a monologue.
const MAX_HOLD: Duration = Duration::from_secs(15);
/// How long lines sent together (again, or from an import) are waited for after the first, to go in one batch.
const GATHER: Duration = Duration::from_millis(30);

pub enum Update {
    Loading,
    /// The model is up and working through the fixed part of the prompt, this many tokens of that many.
    Preparing { done: u64, total: u64 },
    Ready,
    /// The local model was started and did not come up, after `Loading`: why. Whatever was waiting for it fails,
    /// and it is tried again when a line next needs it.
    StartFailed(String),
    /// Nothing is installed and no remote model is set up, so the user has to choose.
    NoModel,
    /// `ids` are the lines' transcript ids, beside `lines`.
    Drawn { meeting: u64, graph: Graph, ops: String, lines: Vec<Utterance>, ids: Vec<Option<String>>, asr_ms: Option<u128>, llm_ms: u128, ended: Instant },
    Failed { meeting: u64, message: String, lines: Vec<Utterance>, ids: Vec<Option<String>> },
    /// The end-of-recording pass finished. Any rewritten board was sent before this.
    WrappedUp { meeting: u64 },
    /// An edit's redraw came back with this board for `page` (#362).
    Redrawn { meeting: u64, edit: u64, page: usize, graph: Graph, scope: &'static str, ms: u128 },
    /// An edit's redraw failed: the edited words stay, the board as it was.
    RedrawFailed { meeting: u64, edit: u64, page: usize, message: String },
    /// The model's reading of a command said over a circle (`Session::command`), as the operations to apply: none
    /// when it heard nothing to do, or why it could not answer.
    Commanded { meeting: u64, seq: u64, ops: Result<Vec<alcyo_board::graph::Op>, String> },
    /// A tidy asked of the model (the Tidy button) is under way: `done` of `total` parts of the board, for a local
    /// model that arranges a big board in parts.
    Tidying { meeting: u64, done: usize, total: usize },
    /// A tidy asked of the model came back: the board it came to, `None` when it was cancelled, left the board as it
    /// was or found nothing to do, or why it failed.
    Tidied { meeting: u64, graph: Result<Option<Graph>, String>, ms: u128 },
    /// Something went wrong outside any line, like the local model failing to start.
    Broken(String),
    /// The local model did not stop in time when it was asked to. It is waited for, and started again when a line
    /// needs it; lines wait meanwhile rather than fail.
    SlowToStop,
}

pub struct LocalServer {
    /// The directory holding `llama-server` and its libraries.
    pub binaries: PathBuf,
    pub model: PathBuf,
    /// Where the graphics driver keeps the shaders it compiles, so that happens once rather than per launch.
    pub shaders: Option<PathBuf>,
}

/// A graphics device llama-server can use.
#[derive(Clone, Debug, PartialEq)]
pub struct Gpu {
    pub id: String,
    pub name: String,
    pub total_mib: u64,
    pub discrete: bool,
}

/// Parse `--list-devices`, whose rows look like `Vulkan1: NVIDIA GeForce RTX 3060 (6144 MiB, 5822 MiB free)`.
fn parse_devices(text: &str) -> Vec<Gpu> {
    const DISCRETE: [&str; 6] = ["nvidia", "geforce", "radeon rx", "radeon pro", " arc", "adreno"];
    text.lines()
        .filter_map(|line| {
            let (id, rest) = line.trim().split_once(": ")?;
            if id.is_empty() || id.contains(' ') {
                return None;
            }
            // Log lines share the "word: text" shape, but only devices state their memory.
            let (name, memory) = rest.rsplit_once(" (")?;
            let total_mib = memory.split_once(" MiB")?.0.trim().parse().ok()?;
            let lower = name.to_lowercase();
            Some(Gpu { id: id.to_string(), name: name.to_string(), total_mib, discrete: DISCRETE.iter().any(|k| lower.contains(k)) })
        })
        .collect()
}

/// The server's file name in the folder it ships in.
pub const LLAMA_SERVER: &str = if cfg!(windows) { "llama-server.exe" } else { "llama-server" };

/// `llama-server` from `binaries`, with its libraries found and, on Windows, no console.
pub fn server_command(binaries: &std::path::Path) -> Command {
    let mut cmd = Command::new(binaries.join(LLAMA_SERVER));
    #[cfg(target_os = "macos")]
    cmd.env("DYLD_LIBRARY_PATH", binaries);
    #[cfg(not(any(target_os = "macos", windows)))]
    cmd.env("LD_LIBRARY_PATH", binaries);
    // Windows looks for libraries beside the program already; this keeps it from opening a console.
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
    }
    cmd.stdin(Stdio::null());
    cmd
}

/// The graphics devices on this machine; empty if there are none or the server cannot run.
pub fn list_gpus(binaries: &std::path::Path) -> Vec<Gpu> {
    let Ok(out) = server_command(binaries).arg("--list-devices").output() else { return vec![] };
    parse_devices(&(String::from_utf8_lossy(&out.stdout).to_string() + &String::from_utf8_lossy(&out.stderr)))
}

/// The discrete card with the most memory, else any device. Numbering differs per machine, so it
/// cannot be assumed. `LLAMA_DEVICE` overrides this for testing.
fn pick_gpu(gpus: &[Gpu]) -> Option<String> {
    if let Ok(device) = std::env::var("LLAMA_DEVICE") {
        return Some(device);
    }
    gpus.iter().filter(|g| g.discrete).max_by_key(|g| g.total_mib).or_else(|| gpus.first()).map(|g| g.id.clone())
}

fn is_discrete(gpus: &[Gpu], device: Option<&str>) -> bool {
    gpus.iter().any(|g| g.discrete && Some(g.id.as_str()) == device)
}

/// The same launch arguments as the older app.
fn llama_command(server: &LocalServer, device: Option<&str>, discrete: bool, port: u16, projector: Option<&std::path::Path>, q8_kv: bool) -> Command {
    let mut cmd = server_command(&server.binaries);
    if let Some(dir) = &server.shaders {
        let _ = std::fs::create_dir_all(dir);
        // NVIDIA and Mesa each have their own setting. Without the second, NVIDIA trims its cache by age.
        cmd.env("__GL_SHADER_DISK_CACHE_PATH", dir).env("__GL_SHADER_DISK_CACHE_SKIP_CLEANUP", "1").env("MESA_SHADER_CACHE_DIR", dir);
    }
    if discrete {
        // Without this the CPU copies the model into graphics memory across the bus itself, which took 80 s
        // on an RTX 3060 Laptop. This way the card fetches it, in under 2 s.
        cmd.env("GGML_VK_DISABLE_HOST_VISIBLE_VIDMEM", "1");
    }
    if let Some(projector) = projector {
        cmd.arg("--mmproj").arg(projector);
    }
    cmd.arg("-m")
        .arg(&server.model)
        .args(["--host", "127.0.0.1", "--port", &port.to_string()])
        // Instructions about 2,400 tokens, the board and earlier lines at most LOCAL_PROMPT_CHARS, the reply 160.
        .args(["-c", "6144", "-np", "1", "--jinja"])
        // Prompts kept aside in memory, to pick up again without reading them anew: 8 GiB unless told, and a
        // Qwen3.5 prompt holds about 330 MiB, so an eval server with varied prompts grew to 10 GB and ran this
        // computer out of memory (2026-11-19). The lines' own prompt stays in its slot either way.
        .args(["--cache-ram", "1024"])
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    match device {
        // Not a fixed layer count: if the model does not fit in VRAM, as many layers as fit go there.
        // Prefer Q8 KV-cache with flash attention (saves ~450 MB VRAM on 6GB GPUs); falls back to `-fa auto` if launch fails.
        Some(device) if q8_kv => cmd.args(["--device", device, "-ngl", "auto", "--fit", "on", "-fa", "on", "-ctk", "q8_0", "-ctv", "q8_0"]),
        Some(device) => cmd.args(["--device", device, "-ngl", "auto", "--fit", "on", "-fa", "auto"]),
        None => cmd.args(["--device", "none", "-ngl", "0"]),
    };
    cmd
}

/// A loopback port free a moment ago, for a model server of this app's own. Not a fixed one: another program (a
/// second copy of the app, an eval's server, anything) may hold any given port, and a server started there either
/// fails to bind or, worse, its health is answered by what already listens. Addresses typed in Settings and the eval
/// tools' own (`--llm`) are not chosen here and stay as given.
pub fn free_port() -> std::io::Result<u16> {
    Ok(std::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))?.local_addr()?.port())
}

/// Whether a server's log says it ended because its port was taken: it does so at once, before loading the model.
fn port_taken(log: &str) -> bool {
    log.contains("couldn't bind") || log.contains("Address already in use")
}

/// A server that did not come up: why, whether it had ended by itself, and the last of what it logged.
struct NotStarted {
    error: anyhow::Error,
    exited: bool,
    log: String,
}

/// Start a server on a free loopback port ([`free_port`]) and wait until it answers; its port with it. A port taken in
/// the moment between being found and being bound is given up for another, [`PORT_TRIES`] times in all.
fn start_child(server: &LocalServer, device: Option<&str>, discrete: bool, projector: Option<&std::path::Path>, bf16_off: bool, q8_kv: bool) -> std::result::Result<(Child, u16), NotStarted> {
    let mut tries = 0;
    loop {
        tries += 1;
        let port = free_port().context("finding a free port for the local model").map_err(|error| NotStarted { error, exited: false, log: String::new() })?;
        match start_child_on(server, device, discrete, port, projector, bf16_off, q8_kv) {
            Ok(child) => return Ok((child, port)),
            Err(failed) if failed.exited && port_taken(&failed.log) && tries < PORT_TRIES => {
                eprintln!("local model: port {port} was taken as it started; trying another");
            }
            Err(failed) => return Err(failed),
        }
    }
}

/// Start a server on `port` and wait until it answers. One that does not is stopped, and the last lines it logged go
/// to this app's log, as nothing else keeps them.
fn start_child_on(server: &LocalServer, device: Option<&str>, discrete: bool, port: u16, projector: Option<&std::path::Path>, bf16_off: bool, q8_kv: bool) -> std::result::Result<Child, NotStarted> {
    let health = format!("http://127.0.0.1:{port}/health");
    let mut cmd = llama_command(server, device, discrete, port, projector, q8_kv);
    if bf16_off {
        cmd.env(metal::BF16_OFF, "1");
    }
    // Read for as long as it runs, so a failure to start can be told from its log.
    cmd.stderr(Stdio::piped());
    let mut child = spawn_tied(cmd)
        .with_context(|| format!("starting {}", server.binaries.join(LLAMA_SERVER).display()))
        .map_err(|error| NotStarted { error, exited: false, log: String::new() })?;
    let tail = child.stderr.take().map(metal::Tail::follow);
    match wait_until_up(&health, &mut child) {
        Ok(()) => Ok(child),
        Err(error) => {
            let exited = child.try_wait().ok().flatten().is_some();
            let _ = child.kill();
            let _ = child.wait();
            let log = tail.map(|t| t.finished(Duration::from_secs(2))).unwrap_or_default();
            let last: Vec<&str> = log.lines().rev().take(12).collect();
            for line in last.into_iter().rev() {
                eprintln!("llama-server: {line}");
            }
            Err(NotStarted { error, exited, log })
        }
    }
}

/// Start a server on `device`, and once more without bfloat if it ended because Metal could not compile its
/// shaders (see [`metal`]). The CPU, if wanted, is the caller's to try next.
fn start_on_device(server: &LocalServer, device: Option<&str>, discrete: bool, projector: Option<&std::path::Path>) -> Result<(Child, u16)> {
    let use_q8 = device.is_some();
    match start_child(server, device, discrete, projector, false, use_q8) {
        Ok(up) => Ok(up),
        Err(failed) if metal::retry_without_bf16(failed.exited, &failed.log, std::env::var_os(metal::BF16_OFF).is_some()) => {
            let error = failed.log.lines().find(|l| l.contains("error")).unwrap_or_default();
            eprintln!("local model: Metal could not compile llama.cpp's shaders on {device:?}; starting it again with {}=1", metal::BF16_OFF);
            alcyo_diag::event("model.metal_fallback", json!({ "how": "started again", "device": device, "error": alcyo_diag::clip(error, 400) }));
            start_child(server, device, discrete, projector, true, use_q8).map_err(|again| again.error)
        }
        Err(failed) if use_q8 => {
            eprintln!("local model: Q8 KV-cache failed on {device:?} ({:#}); retrying with default KV-cache", failed.error);
            start_child(server, device, discrete, projector, false, false).map_err(|again| again.error)
        }
        Err(failed) => Err(failed.error),
    }
}

/// Start a child that dies with the thread that started it on Linux, and with this process elsewhere, so
/// no model server outlives the app however it ends.
pub fn spawn_tied(mut cmd: Command) -> Result<Child> {
    #[cfg(target_os = "linux")]
    // SAFETY: prctl is async-signal-safe and touches no parent state between fork and exec.
    unsafe {
        cmd.pre_exec(|| {
            libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL);
            Ok(())
        });
    }
    let child = cmd.spawn()?;
    #[cfg(target_os = "macos")]
    end_with_this_process(child.id());
    #[cfg(windows)]
    end_with_this_process(&child);
    Ok(child)
}

/// On Windows the child joins a job that the system ends, with everything in it, when this process goes.
#[cfg(windows)]
fn end_with_this_process(child: &Child) {
    use std::os::windows::io::AsRawHandle;
    use std::sync::OnceLock;
    use windows_sys::Win32::System::JobObjects::*;
    static JOB: OnceLock<usize> = OnceLock::new();
    let job = *JOB.get_or_init(|| {
        // SAFETY: the job's handle is kept for the life of the process, which is what ends the job; the
        // limits are a plain struct written before it is passed.
        unsafe {
            let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            let size = std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32;
            SetInformationJobObject(job, JobObjectExtendedLimitInformation, (&raw const limits).cast(), size);
            job as usize
        }
    });
    // SAFETY: both handles are live: the job's for good, the child's while `child` is borrowed.
    if unsafe { AssignProcessToJobObject(job as _, child.as_raw_handle() as _) } == 0 {
        eprintln!("could not tie the model to this process: {}", std::io::Error::last_os_error());
    }
}

/// A Mac can't tie a child's life to its parent, so a small shell waits for this process to go,
/// however it goes, and then ends the child. It goes away by itself if the child ends first.
#[cfg(target_os = "macos")]
fn end_with_this_process(child: u32) {
    let script = format!("while kill -0 {parent} 2>/dev/null && kill -0 {child} 2>/dev/null; do sleep 1; done; kill {child} 2>/dev/null", parent = std::process::id());
    if let Err(e) = Command::new("/bin/sh").args(["-c", &script]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn() {
        eprintln!("could not tie the model to this process: {e}");
    }
}

/// A running model server: a program of its own on the desktop, a thread of this app on the iPad.
enum Running {
    #[cfg_attr(any(target_os = "ios", feature = "embedded"), allow(dead_code))]
    Child(Child),
    #[cfg(any(target_os = "ios", feature = "embedded"))]
    Embedded(alcyo_llama::Server),
}

impl Running {
    /// Stop it and give back its memory. A server inside the app that does not stop in time is an error, as its
    /// memory stays taken until its thread ends; the next start waits for that.
    fn stop(self) -> Result<()> {
        match self {
            Running::Child(mut child) => {
                let _ = child.kill();
                let _ = child.wait();
                Ok(())
            }
            #[cfg(any(target_os = "ios", feature = "embedded"))]
            Running::Embedded(server) => server.stop().map(drop),
        }
    }

    /// Whether it has ended by itself, as a server that failed does.
    fn ended(&mut self) -> bool {
        match self {
            Running::Child(child) => child.try_wait().ok().flatten().is_some(),
            #[cfg(any(target_os = "ios", feature = "embedded"))]
            Running::Embedded(server) => server.exited().is_some(),
        }
    }
}

/// Wait for a server inside the app whose stop was given up on to end after all, at most `limit`. Whether none is left.
fn wait_stopped(limit: Duration) -> bool {
    #[cfg(any(target_os = "ios", feature = "embedded"))]
    return alcyo_llama::wait_stopped(limit);
    #[cfg(not(any(target_os = "ios", feature = "embedded")))]
    {
        let _ = limit;
        true
    }
}

/// Whether an error is a start refused because the last server is still stopping: worth waiting for, not reporting.
fn still_stopping(e: &anyhow::Error) -> bool {
    #[cfg(any(target_os = "ios", feature = "embedded"))]
    if e.chain().any(|c| c.is::<alcyo_llama::StillStopping>()) {
        return true;
    }
    e.to_string().contains("still stopping")
}

/// The local server that is up: how it runs, where it answers, and which model it holds.
type Held = Option<(Running, String, PathBuf)>;

/// Whether a failed request means the local model is not there to answer, rather than that it answered badly: it was
/// stopped under the request, ended, or is being restarted. Such a line is asked again once the model is back.
pub fn unavailable(message: &str) -> bool {
    let lower = message.to_lowercase();
    ["connection refused", "connection reset", "connection failed", "unexpected eof", "shutting down", "broke off", "answered 503", "status code 503", "decoding was aborted", "still stopping", "os error 61", "os error 54", "os error 111"]
        .iter()
        .any(|sign| lower.contains(sign))
}

/// Whether a failed request means no board model is chosen at all: asking again cannot help until one is, so the
/// window offers to choose one rather than to try again.
pub fn no_model(message: &str) -> bool {
    message.contains(NO_MODEL)
}

/// Whether `message` is a local model's that was started and did not come up ([`NotUp`]): it ended while starting,
/// as llama-server does on a file it cannot load, or never answered.
pub fn did_not_start(message: &str) -> bool {
    message.contains("llama-server exited during startup") || message.contains("timed out waiting for")
}

/// How many times a line is asked again when the local model was not there to answer it ([`unavailable`]).
const UNAVAILABLE_RETRIES: u32 = 3;
/// How long a line waits before it is asked again while the last local server is still stopping.
const STOPPING_PAUSE: Duration = Duration::from_secs(3);

/// What starts, holds and stops the local model, shared by the session's thread, a summary being written, and the
/// window's handlers (the background, memory warnings, a switch of model). One server at a time, under `server`'s lock.
#[derive(Clone)]
pub struct Model {
    server: Arc<Mutex<Held>>,
    backend: Arc<Mutex<Backend>>,
    /// Where the local model is answering, once it has started.
    local_base: Arc<Mutex<Option<String>>>,
    /// Held back while the iPad is in the background (`Session::pause_local`).
    pause: Arc<Pause>,
    /// Requests to the model under way, or about to be sent, so a memory warning leaves a busy model alone.
    busy: Arc<std::sync::atomic::AtomicUsize>,
    updates: Sender<Update>,
    /// The session's thread, the one that starts the desktop's server ([`Model::may_start_here`]).
    starter: Arc<Mutex<Option<thread::ThreadId>>>,
    /// The local model that last failed to come up, if it did a moment ago ([`START_AGAIN_AFTER`]).
    failed: Arc<Mutex<StartFailure>>,
    /// Retry was asked for: the session's thread starts the model now ([`Model::start_if_asked`]), not at the next line.
    start_asked: Arc<std::sync::atomic::AtomicBool>,
    /// The local model's last start failed and none has come up since: only then is there a Retry to look for.
    start_failed: Arc<std::sync::atomic::AtomicBool>,
    /// Whether `prepare_prompt` should warm the English system prompt instead of Chinese.
    prefer_english: Arc<std::sync::atomic::AtomicBool>,
}

/// How often the session's thread, waiting for a line after a start failed, looks whether Retry was asked for.
const START_ASKED_POLL: Duration = Duration::from_millis(250);

/// How long a local model that failed to come up is not started again: each start loads the whole model and
/// compiles its shaders, and every line asked meanwhile would start it anew. An import draws a line a second, so a
/// model that could not start was started 185 times in six minutes (0.35.0, an iPad app on a Mac).
const START_AGAIN_AFTER: Duration = Duration::from_secs(60);

/// A local model that failed to come up: its file, when, and what was said.
type StartFailure = Option<(PathBuf, Instant, String)>;

/// What to say instead of starting `model` again now, if it failed to come up less than [`START_AGAIN_AFTER`] ago.
fn start_paused(failure: &StartFailure, model: &std::path::Path, now: Instant) -> Option<String> {
    failure.as_ref().filter(|(failed, at, _)| failed == model && now.saturating_duration_since(*at) < START_AGAIN_AFTER).map(|(_, _, error)| error.clone())
}

/// A request to the model under way, from [`Model::busy`] until it is dropped.
pub struct Busy(Arc<std::sync::atomic::AtomicUsize>);

impl Drop for Busy {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

/// How long a thread other than the session's waits for the desktop's local model to come up ([`Model::provider`]).
const START_ELSEWHERE_WAIT: Duration = Duration::from_secs(180);

impl Model {
    /// Whether the board is drawn by a local model, as the backend is set now.
    pub fn is_local(&self) -> bool {
        match &*self.backend.lock().expect("backend lock") {
            Backend::ManagedLocal(_) | Backend::Ready(Provider::Local { .. }) => true,
            #[cfg(test)]
            Backend::Ready(Provider::Scripted(_)) => true,
            _ => false,
        }
    }

    /// Whether this thread may start the local server. A server inside the app, as on the iPad, may be started from
    /// any thread; the desktop's program is tied to the thread that starts it (PR_SET_PDEATHSIG), the session's.
    fn may_start_here(&self) -> bool {
        cfg!(any(target_os = "ios", feature = "embedded")) || *self.starter.lock().expect("starter lock") == Some(thread::current().id())
    }

    /// Forget that the local model failed to come up, so the next line that needs it starts it again at once rather
    /// than after [`START_AGAIN_AFTER`]: asked for by hand (Retry).
    fn forget_start_failure(&self) {
        *self.failed.lock().expect("failed lock") = None;
    }

    /// Retry was asked for: start the model now, if this is the thread that may (the session's), and say how it went,
    /// so the window says Starting, then in use or not started, and never in use for a model that is not up.
    fn start_if_asked(&self) {
        if !self.may_start_here() || !self.start_asked.swap(false, Ordering::SeqCst) {
            return;
        }
        match self.provider() {
            Ok(_) => {
                let _ = self.updates.send(Update::Ready);
            }
            Err(e) if e.to_string() == NO_MODEL => {
                let _ = self.updates.send(Update::NoModel);
            }
            // Whatever stopped it, the window stops saying it is starting.
            Err(e) => {
                let _ = self.updates.send(Update::StartFailed(format!("{e:#}")));
            }
        }
    }

    /// Mark the model busy until the guard goes: a memory warning does not stop it meanwhile.
    pub fn busy(&self) -> Busy {
        self.busy.fetch_add(1, Ordering::SeqCst);
        Busy(self.busy.clone())
    }

    /// Stop a server taken out of `server`, for `cause` (noted in the diagnostic events). One that does not stop in time
    /// is told about once, plainly: the next start waits for it, and lines wait meanwhile.
    fn stop(&self, running: Running, cause: &str) {
        if let Err(e) = stop_noted(running, cause) {
            eprintln!("stopping the local model: {e:#}");
            let _ = self.updates.send(Update::SlowToStop);
        }
    }

    /// The model that answers now, starting the local one if it is chosen and not up: it blocks while the model loads,
    /// and while the iPad is in the background. Any thread may ask; one start happens at a time.
    pub fn provider(&self) -> Result<Provider> {
        let mut waited = Duration::ZERO;
        loop {
            // Whatever is chosen now, a server it does not want goes first: another model, or none.
            self.release_unwanted();
            let choice = self.backend.lock().expect("backend lock").clone();
            return match choice {
                Backend::Ready(provider) => Ok(provider),
                Backend::NoModel => bail!("{NO_MODEL}"),
                Backend::ManagedLocal(local) => {
                    // In the background the model may not run: the line waits, and those after it queue.
                    self.pause.wait();
                    let mut server = self.server.lock().expect("server lock");
                    // The choice changed while this waited, as a restart onto another model does (Switcher): look again.
                    if !matches!(&*self.backend.lock().expect("backend lock"), Backend::ManagedLocal(now) if now.model == local.model) {
                        continue;
                    }
                    // Another model chosen since the check above, which the running server cannot switch to; or the
                    // server ended by itself.
                    let stale = server.as_mut().and_then(|(running, _, model)| if model != &local.model { Some("switch") } else if running.ended() { Some("ended by itself") } else { None });
                    if let Some(cause) = stale {
                        *self.local_base.lock().expect("base lock") = None;
                        if let Some((running, _, _)) = server.take() {
                            self.stop(running, cause);
                        }
                    }
                    if server.is_none() && !self.may_start_here() {
                        // The desktop's server dies with the thread that started it, so only the session's thread
                        // starts it; another waits for it to (the session starts it at once, and for its next line).
                        drop(server);
                        if waited >= START_ELSEWHERE_WAIT {
                            bail!("The local model is still loading. Try again in a moment.");
                        }
                        thread::sleep(Duration::from_millis(250));
                        waited += Duration::from_millis(250);
                        continue;
                    }
                    if server.is_none() {
                        if let Some(error) = start_paused(&self.failed.lock().expect("failed lock"), &local.model, Instant::now()) {
                            return Err(anyhow!("{error}"));
                        }
                        let _ = self.updates.send(Update::Loading);
                        let started = Instant::now();
                        let name = local.model.file_name().unwrap_or_default().to_string_lossy().into_owned();
                        alcyo_diag::event("model.start", json!({ "model": name, "bytes": std::fs::metadata(&local.model).map(|m| m.len()).ok() }));
                        let (running, base) = match start_llama(&local) {
                            Ok(up) => up,
                            Err(e) => {
                                self.start_failed.store(true, Ordering::SeqCst);
                                alcyo_diag::event("model.start_failed", json!({ "model": name, "ms": started.elapsed().as_millis() as u64, "error": format!("{e:#}") }));
                                // Loading was said above: the window stops saying it, whichever line asked.
                                let _ = self.updates.send(Update::StartFailed(format!("{e:#}")));
                                // Only one that was started and did not come up: a refusal for want of memory costs
                                // nothing to ask again, and one still stopping is waited for (`ask`).
                                if e.chain().any(|c| c.is::<NotUp>()) {
                                    *self.failed.lock().expect("failed lock") = Some((local.model.clone(), Instant::now(), format!("{e:#}")));
                                }
                                return Err(e);
                            }
                        };
                        *self.failed.lock().expect("failed lock") = None;
                        self.start_failed.store(false, Ordering::SeqCst);
                        // Background pause arrived while loading: stop immediately without running GPU prefill.
                        if self.pause.is_paused() {
                            self.stop(running, "background");
                            continue;
                        }
                        let loaded = started.elapsed();
                        alcyo_diag::event("model.loaded", json!({ "model": name, "ms": loaded.as_millis() as u64 }));
                        prepare_prompt(&base, self.prefer_english.load(Ordering::Relaxed), &self.pause, &self.updates);
                        if self.pause.is_paused() {
                            self.stop(running, "background");
                            continue;
                        }
                        alcyo_diag::event("model.ready", json!({ "model": name, "ms": started.elapsed().as_millis() as u64, "prepare_ms": (started.elapsed() - loaded).as_millis() as u64 }));
                        let _ = self.updates.send(Update::Ready);
                        *self.local_base.lock().expect("base lock") = Some(base.clone());
                        *server = Some((running, base, local.model.clone()));
                    }
                    Ok(Provider::Local { base: server.as_ref().map(|(_, b, _)| b.clone()).expect("just set") })
                }
            };
        }
    }

    /// Stop the local server unless the chosen backend still wants it, so leaving the local model for a remote one, or
    /// another local one, gives its memory back at once rather than when the session ends.
    fn release_unwanted(&self) {
        let mut held = self.server.lock().expect("server lock");
        let wanted = match &*self.backend.lock().expect("backend lock") {
            Backend::ManagedLocal(local) => held.as_ref().is_some_and(|(_, _, model)| model == &local.model),
            Backend::Ready(_) | Backend::NoModel => false,
        };
        if wanted {
            return;
        }
        if let Some((running, _, _)) = held.take() {
            *self.local_base.lock().expect("base lock") = None;
            self.stop(running, "switch");
        }
    }

    /// Stop the local server whatever is chosen, as when the iPad goes to the background (`cause`). Whether one was
    /// running.
    fn release_now(&self, cause: &str) -> bool {
        let mut held = self.server.lock().expect("server lock");
        let Some((running, _, _)) = held.take() else { return false };
        *self.local_base.lock().expect("base lock") = None;
        self.stop(running, cause);
        true
    }

    /// Stop the local server if nothing is asking it anything: a memory warning's last resort. Whether it stopped.
    fn shed_if_idle(&self) -> bool {
        // Checked under the server's lock, which a request takes (in `provider`) after it is counted busy and before it
        // is sent: no request can start between the check and the stop.
        let mut held = self.server.lock().expect("server lock");
        let busy = self.busy.load(Ordering::SeqCst);
        if busy > 0 {
            alcyo_diag::event("model.shed_skipped", json!({ "cause": "memory warning", "busy": busy }));
            return false;
        }
        let Some((running, _, _)) = held.take() else { return false };
        *self.local_base.lock().expect("base lock") = None;
        self.stop(running, "memory warning");
        true
    }

    /// A request to `base` found nobody answering: if that server is still held and has ended or does not answer, let
    /// it go, so the next request starts the model again.
    fn forget_if_dead(&self, base: &str) {
        let mut held = self.server.lock().expect("server lock");
        let dead = match held.as_mut() {
            Some((running, at, _)) if at == base => running.ended() || http(base).get(&format!("{base}/health")).timeout(Duration::from_secs(3)).call().is_err(),
            _ => false,
        };
        if dead {
            *self.local_base.lock().expect("base lock") = None;
            alcyo_diag::event("model.recover", json!({ "why": "a request found nobody answering; it starts again on the next" }));
            if let Some((running, _, _)) = held.take() {
                self.stop(running, "not answering");
            }
        }
    }

    /// Ask with `ask` and the model that answers now, again when the local model was not there to answer (stopped under
    /// the request, ended, being restarted), up to [`UNAVAILABLE_RETRIES`] times, while `still_wanted` holds. Gives
    /// the provider last used, and the answer.
    pub fn ask<T>(&self, still_wanted: impl Fn() -> bool, mut ask: impl FnMut(&Provider) -> Result<T>) -> (Result<Provider>, Result<T>) {
        let mut tries = 0;
        loop {
            let provider = self.provider();
            let result = match &provider {
                Ok(provider) => ask(provider),
                Err(e) => Err(anyhow!("{e:#}")),
            };
            let again = match (&provider, &result) {
                (Ok(Provider::Local { base }), Err(e)) if unavailable(&format!("{e:#}")) => {
                    self.forget_if_dead(base);
                    true
                }
                (Err(e), _) if still_stopping(e) => {
                    thread::sleep(STOPPING_PAUSE);
                    true
                }
                _ => false,
            };
            if !again || tries >= UNAVAILABLE_RETRIES || !still_wanted() {
                return (provider, result);
            }
            tries += 1;
            let error = match (&provider, &result) {
                (Err(e), _) | (_, Err(e)) => format!("{e:#}"),
                _ => String::new(),
            };
            alcyo_diag::event("model.retry", json!({ "try": tries, "of": UNAVAILABLE_RETRIES, "error": alcyo_diag::clip(&error, 400) }));
            eprintln!("the local model was not there to answer; asking again ({tries} of {UNAVAILABLE_RETRIES})");
        }
    }
}

/// Stop a server, noting in the diagnostic events why, and how long it took or that it was given up on.
fn stop_noted(running: Running, cause: &str) -> Result<()> {
    let started = Instant::now();
    alcyo_diag::event("model.stop", json!({ "cause": cause }));
    let result = running.stop();
    let ms = started.elapsed().as_millis() as u64;
    match &result {
        Ok(()) => alcyo_diag::event("model.stopped", json!({ "cause": cause, "ms": ms })),
        Err(e) => alcyo_diag::event("model.stop_timeout", json!({ "cause": cause, "ms": ms, "error": format!("{e:#}") })),
    }
    result
}

/// A backend as the diagnostic events name it: the local model's file, or the remote model.
fn backend_name(backend: &Backend) -> String {
    match backend {
        Backend::ManagedLocal(local) => local.model.file_name().unwrap_or_default().to_string_lossy().into_owned(),
        Backend::Ready(Provider::Remote { base_url, model, .. }) => format!("remote {} {model}", remote::provider_name(base_url)),
        Backend::Ready(Provider::Local { base }) => format!("local server at {base}"),
        #[cfg(test)]
        Backend::Ready(Provider::Scripted(_)) => "scripted".into(),
        Backend::NoModel => "none".into(),
    }
}

/// What iPadOS still lets the app use, in bytes; unknown elsewhere.
fn available_memory() -> Option<u64> {
    #[cfg(target_os = "ios")]
    return alcyo_llama::available_memory();
    #[cfg(not(target_os = "ios"))]
    None
}

/// About how much memory the iPad's built-in server needs for `model`, as [`fits_in_memory`] reckons it.
pub fn memory_needed(model: &std::path::Path) -> Option<u64> {
    std::fs::metadata(model).ok().map(|m| m.len() + EMBEDDED_OVERHEAD)
}

/// What a restart onto another board model says when the old one would not let go of its memory.
pub const NOT_FREED: &str = "The old model's memory was not freed.";

/// Whether a stopped model gave back memory enough for the next: `available` is what iPadOS lets the app use now.
fn freed_enough(needed: Option<u64>, available: Option<u64>) -> bool {
    match (needed, available) {
        (Some(needed), Some(available)) => available >= needed,
        _ => true,
    }
}

/// Switches the board model as a restart would (the iPad, `Session::switcher`): the running local server is stopped
/// and waited for, and only if that worked, and iPadOS has given back memory enough for the new model, does the new
/// choice take effect. Otherwise nothing is chosen anew, the old model starts again when a line needs it, and the
/// error is [`NOT_FREED`]. It blocks, so it runs off the window's thread.
pub struct Switcher {
    server: Arc<Mutex<Held>>,
    backend: Arc<Mutex<Backend>>,
    local_base: Arc<Mutex<Option<String>>>,
}

/// How long a switch waits, beyond the stop's own wait, for an old model whose stop was given up on to end after all.
const SWITCH_LINGER: Duration = Duration::from_secs(60);

impl Switcher {
    pub fn switch(&self, to: Backend) -> Result<()> {
        // Held throughout, so no line starts the old model again in between.
        let mut held = self.server.lock().expect("server lock");
        if let Some((running, _, _)) = held.take() {
            *self.local_base.lock().expect("base lock") = None;
            // A line being drawn is cut short and asked again of the new model. A stop given up on is waited for a
            // while longer: its thread ends once what held it lets go.
            if let Err(e) = stop_noted(running, "switch") {
                eprintln!("stopping the old model: {e:#}");
                let lingered = Instant::now();
                let ended = wait_stopped(SWITCH_LINGER);
                alcyo_diag::event("model.linger", json!({ "ended": ended, "ms": lingered.elapsed().as_millis() as u64 }));
                if !ended {
                    return Err(e).context(NOT_FREED);
                }
            }
        }
        let needed = match &to {
            Backend::ManagedLocal(local) => memory_needed(&local.model),
            _ => None,
        };
        if !freed_enough(needed, available_memory()) {
            alcyo_diag::event("model.switch_refused", json!({ "needed": needed, "available": available_memory() }));
            bail!("{NOT_FREED}");
        }
        alcyo_diag::event("model.switch", json!({ "to": backend_name(&to) }));
        *self.backend.lock().expect("backend lock") = to;
        Ok(())
    }
}

/// Whether the local model is held back, as while the iPad is in the background: a line that needs it waits, queued,
/// until it is let go again.
#[derive(Default)]
struct Pause {
    paused: Mutex<bool>,
    resumed: std::sync::Condvar,
}

impl Pause {
    fn set(&self, paused: bool) {
        *self.paused.lock().expect("pause lock") = paused;
        self.resumed.notify_all();
    }

    fn is_paused(&self) -> bool {
        *self.paused.lock().expect("pause lock")
    }

    fn wait(&self) {
        let mut paused = self.paused.lock().expect("pause lock");
        while *paused {
            paused = self.resumed.wait(paused).expect("pause lock");
        }
    }
}

/// Whether a server that was started has ended since, and how.
trait Ended {
    fn ended(&mut self) -> Result<Option<String>>;
}

impl Ended for Child {
    fn ended(&mut self) -> Result<Option<String>> {
        Ok(self.try_wait()?.map(|status| status.to_string()))
    }
}

#[cfg(any(target_os = "ios", feature = "embedded"))]
impl Ended for alcyo_llama::Server {
    fn ended(&mut self) -> Result<Option<String>> {
        Ok(self.exited().map(|code| format!("exit code {code}")))
    }
}

/// Start the server honoring `settings.gpu_accel` / `settings.gpu_device` (defaulting to best device with CPU fallback in `auto`).
#[cfg(not(any(target_os = "ios", feature = "embedded")))]
fn start_llama(server: &LocalServer) -> Result<(Running, String)> {
    let base = |port: u16| format!("http://127.0.0.1:{port}");
    let settings = settings::Settings::load();
    let mode = accel_probe::AccelMode::from_str_lossy(&settings.gpu_accel);
    if mode == accel_probe::AccelMode::Cpu {
        let (child, port) = start_child(server, None, false, None, false, false).map_err(|failed| failed.error)?;
        return Ok((Running::Child(child), base(port)));
    }
    let gpus = list_gpus(&server.binaries);
    let configured_device = Some(settings.gpu_device.trim()).filter(|d| !d.is_empty()).map(str::to_string);
    let device = configured_device.or_else(|| pick_gpu(&gpus));
    let discrete = is_discrete(&gpus, device.as_deref());
    match mode {
        accel_probe::AccelMode::GpuNoBf16 => {
            let use_q8 = device.is_some();
            let started = match start_child(server, device.as_deref(), discrete, None, true, use_q8) {
                Ok(up) => Ok(up),
                Err(failed) if use_q8 => {
                    eprintln!("local model: Q8 KV-cache failed on {device:?} ({:#}); retrying with default KV-cache", failed.error);
                    start_child(server, device.as_deref(), discrete, None, true, false).map_err(|again| again.error)
                }
                Err(failed) => Err(failed.error),
            };
            let (child, port) = started?;
            Ok((Running::Child(child), base(port)))
        }
        accel_probe::AccelMode::Gpu => {
            let (child, port) = start_on_device(server, device.as_deref(), discrete, None)?;
            Ok((Running::Child(child), base(port)))
        }
        accel_probe::AccelMode::Auto => match start_on_device(server, device.as_deref(), discrete, None) {
            Ok((child, port)) => Ok((Running::Child(child), base(port))),
            Err(first) if device.is_some() => {
                eprintln!("local model did not start on {device:?}: {first:#}; trying the CPU");
                let (child, port) = start_child(server, None, false, None, false, false).map_err(|failed| failed.error)?;
                Ok((Running::Child(child), base(port)))
            }
            Err(first) => Err(first),
        },
        accel_probe::AccelMode::Cpu => unreachable!(),
    }
}

/// On the iPad the server runs inside the app (alcyo-llama), as iPadOS lets an app start no other program. It
/// has the graphics only: the CPU would be no fallback, too slow and short of memory just the same.
#[cfg(any(target_os = "ios", feature = "embedded"))]
fn start_llama(server: &LocalServer) -> Result<(Running, String)> {
    // A free port, as on the desktop ([`free_port`]). A server inside the app keeps no log to tell a taken port by, and
    // nothing else on an iPad is likely to take it in the moment between, so it is not tried again here.
    let port = free_port().context("finding a free port for the local model")?;
    let base = format!("http://127.0.0.1:{port}");
    let health = format!("{base}/health");
    let size = std::fs::metadata(&server.model).with_context(|| format!("reading {}", server.model.display()))?.len();
    let available = alcyo_llama::available_memory();
    eprintln!("local model: {size} bytes, {available:?} bytes of memory left to the app");
    fits_in_memory(size, available)?;
    note_metal_check();
    let mut embedded = alcyo_llama::Server::start(&embedded_args(&server.model, port))?;
    match wait_until_up(&health, &mut embedded) {
        Ok(()) => Ok((Running::Embedded(embedded), base)),
        Err(e) => {
            let _ = embedded.stop();
            Err(e)
        }
    }
}

/// Whether this system's Metal compiler takes the shaders with bfloat, checked before the first server inside the app
/// starts (alcyo_llama::metal), and noted once in the diagnostic events when bfloat had to be left out: ggml reads
/// that once per process, so a server inside the app cannot be started again without it as the desktop's is.
#[cfg(any(target_os = "ios", feature = "embedded"))]
fn note_metal_check() {
    static NOTED: std::sync::Once = std::sync::Once::new();
    if let alcyo_llama::metal::Check::TurnedOff(error) = alcyo_llama::metal::prepare() {
        NOTED.call_once(|| alcyo_diag::event("model.metal_fallback", json!({ "how": "checked before starting", "error": alcyo_diag::clip(error, 400) })));
    }
}

/// What the iPad's built-in server needs beside the model's file: the keys and values of a whole context at 8 bits
/// (Qwen3-4B: 36 layers × 8 heads × 128 × 2 × 1 byte per token, about 0.45 GB for 6144 tokens), the graphics'
/// working buffers (about 0.3 GB), prompts kept aside (`--cache-ram`, at most 0.25 GB) and a little to spare. An
/// estimate until it is measured on a device.
const EMBEDDED_OVERHEAD: u64 = 5 << 28;

/// Say plainly when the model will not fit in what iPadOS lets the app use, rather than start it and have the
/// system end the app. `available` is unknown off the iPad, where this lets it start.
#[cfg_attr(not(any(target_os = "ios", feature = "embedded")), allow(dead_code))]
fn fits_in_memory(model_bytes: u64, available: Option<u64>) -> Result<()> {
    let Some(available) = available else { return Ok(()) };
    let needed = model_bytes + EMBEDDED_OVERHEAD;
    if available < needed {
        let gb = |bytes: u64| bytes as f64 / 1e9;
        bail!(
            "Not enough memory for the local model: it needs about {:.1} GB, and iPadOS lets Alcyo use {:.1} GB more now. Close other apps and try again, or draw with a remote model.",
            gb(needed),
            gb(available)
        );
    }
    Ok(())
}

/// The iPad's built-in server's arguments: the desktop's, on the graphics, with the keys and values kept at 8
/// bits rather than 16 (about 0.45 GB less for Qwen3-4B, for little loss) and fewer prompts kept aside, as every
/// byte counts against what iPadOS lets the app use. `--fit` lets as many layers as fit go to the graphics.
#[cfg_attr(not(any(target_os = "ios", feature = "embedded")), allow(dead_code))]
fn embedded_args(model: &std::path::Path, port: u16) -> Vec<String> {
    let mut args: Vec<String> = vec!["-m".into(), model.to_string_lossy().into_owned(), "--host".into(), "127.0.0.1".into(), "--port".into(), port.to_string()];
    args.extend(["-c", "6144", "-np", "1", "--jinja", "--cache-ram", "256", "-ngl", "auto", "--fit", "on", "-fa", "on", "-ctk", "q8_0", "-ctv", "q8_0"].map(String::from));
    args
}

/// Read the prompt's progress from one line of a streamed reply.
fn prompt_progress(line: &str) -> Option<(u64, u64)> {
    let value: Value = serde_json::from_str(line.strip_prefix("data: ")?).ok()?;
    let progress = value.get("prompt_progress")?;
    Some((progress["processed"].as_u64()?, progress["total"].as_u64()?))
}

/// Have the server work through the fixed part of the prompt now, and keep it, so the first line said costs
/// no more than the ones after it. This is also what makes the driver compile its shaders if it has to.
/// Respects `pause` so entering the background aborts prefill immediately by dropping the stream.
fn prepare_prompt(base: &str, english: bool, pause: &Pause, updates: &Sender<Update>) {
    if pause.is_paused() {
        return;
    }
    let Ok(mut messages) = board_messages(english, false, true, false) else { return };
    messages.push(json!({ "role": "user", "content": if english { "Hi" } else { "你好" } }));
    let body = json!({ "model": "local", "messages": messages, "temperature": 0, "max_tokens": 1, "cache_prompt": true, "stream": true, "return_progress": true, "chat_template_kwargs": { "enable_thinking": false } });
    let started = Instant::now();
    let response = match http(&chat_url(base)).post(&chat_url(base)).send_json(&body) {
        Ok(response) => response,
        Err(e) => {
            eprintln!("could not prepare the prompt: {e}");
            alcyo_diag::event("model.prepare", json!({ "ms": started.elapsed().as_millis() as u64, "error": format!("{e}") }));
            return;
        }
    };
    let mut tokens = 0;
    for line in BufReader::new(response.into_reader()).lines().map_while(std::result::Result::ok) {
        if pause.is_paused() {
            alcyo_diag::event("model.prepare", json!({ "ms": started.elapsed().as_millis() as u64, "tokens": tokens, "aborted": "paused" }));
            return;
        }
        if let Some((done, total)) = prompt_progress(&line) {
            tokens = total;
            let _ = updates.send(Update::Preparing { done, total });
        }
    }
    alcyo_diag::event("model.prepare", json!({ "ms": started.elapsed().as_millis() as u64, "tokens": tokens }));
}

/// A local server that was started but did not come up: it ended while starting, or never answered.
#[derive(Debug)]
pub struct NotUp(String);

impl std::fmt::Display for NotUp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for NotUp {}

/// Wait for the server to answer, giving up early if it has already exited.
fn wait_until_up(url: &str, server: &mut impl Ended) -> Result<()> {
    let started = Instant::now();
    while started.elapsed() < Duration::from_secs(180) {
        if let Some(status) = server.ended()? {
            return Err(NotUp(format!("llama-server exited during startup ({status})")).into());
        }
        // An answer counts only if ours is still running after it: one that ended, as on failing to bind, did not give it.
        if http(url).get(url).timeout(Duration::from_secs(2)).call().is_ok() {
            if let Some(status) = server.ended()? {
                return Err(NotUp(format!("llama-server exited during startup ({status})")).into());
            }
            return Ok(());
        }
        thread::sleep(Duration::from_millis(250));
    }
    Err(NotUp(format!("timed out waiting for {url}")).into())
}

/// Requests honour the proxy settings in the environment, as the older app does.
/// One client for every request, so connections are kept and reused rather than opened each time.
/// A client for a URL: straight to this computer's own servers, and elsewhere through the proxy chosen in
/// Settings. Each keeps its connections, so a remote model is not shaken hands with again for every line.
fn http(url: &str) -> ureq::Agent {
    use alcyo_models::net;
    static LOCAL: std::sync::OnceLock<ureq::Agent> = std::sync::OnceLock::new();
    static REMOTE: Mutex<Option<(net::Proxy, ureq::Agent)>> = Mutex::new(None);
    if net::is_local(url) {
        return LOCAL.get_or_init(|| ureq::AgentBuilder::new().try_proxy_from_env(false).build()).clone();
    }
    let chosen = net::chosen();
    let mut remote = REMOTE.lock().expect("client lock");
    match remote.as_ref() {
        Some((proxy, agent)) if *proxy == chosen => agent.clone(),
        _ => {
            let agent = net::agent_for(url, false, Duration::from_secs(30)).build();
            *remote = Some((chosen, agent.clone()));
            agent
        }
    }
}

/// Which model answers the next line. It can change at any time from the settings.
#[derive(Clone)]
pub enum Backend {
    /// Start a llama-server the first time it is needed, and talk to it.
    ManagedLocal(Arc<LocalServer>),
    Ready(Provider),
    /// No model is available yet: nothing is installed and no remote model is set up.
    NoModel,
}

/// How many lines a remote model hears between rewrites of the whole board, as agent-eval measures with
/// `--consolidate 8`.
const CONSOLIDATE_EVERY: usize = 8;

/// Rewrite a board that has piled up into an organised outline, beside the line-by-line turns: the model
/// thinks for a minute or two, and the lines heard meanwhile are drawn as usual and kept
/// ([`consolidate::catch_up`]). The result arrives as an ordinary drawing, so it can be undone. A board that
/// does not need it, a failed reply, or another meeting opened meanwhile leaves the board alone.
#[allow(clippy::too_many_arguments)]
fn consolidate_live(provider: &Provider, graph: &Mutex<Graph>, history: &Mutex<Vec<Utterance>>, meeting: &Arc<AtomicU64>, current: u64, updates: &Sender<Update>, when: consolidate::When, board_edits: &AtomicU64, glossary: &Mutex<sound::Glossary>) {
    if meeting.load(Ordering::SeqCst) != current {
        return;
    }
    let edits = board_edits.load(Ordering::SeqCst);
    let asked = graph.lock().expect("graph lock").clone();
    let heard = history.lock().expect("history lock").clone();
    let Some(last) = heard.last() else { return };
    let english = board_is_english(&heard[heard.len().saturating_sub(CONTEXT_LINES + 1)..heard.len() - 1], last);
    let started = Instant::now();
    let done = match consolidate::consolidate(provider, &asked, &heard, english, None, "high", when) {
        Ok(Some(done)) => done,
        Ok(None) => return,
        Err(e) => {
            eprintln!("consolidating the board failed: {e:#}");
            alcyo_diag::event("board.consolidate", json!({ "ok": false, "when": format!("{when:?}"), "lines": heard.len(), "ms": started.elapsed().as_millis() as u64, "before": asked, "error": format!("{e:#}") }));
            return;
        }
    };
    alcyo_diag::event("board.consolidate", json!({ "ok": true, "when": format!("{when:?}"), "lines": heard.len(), "ms": done.ms as u64, "tokens_in": done.tokens_in, "before": asked, "after": done.graph, "outline": alcyo_diag::clip(&done.outline, alcyo_diag::KEEP_CHARS) }));
    let mut board = graph.lock().expect("graph lock");
    if meeting.load(Ordering::SeqCst) != current {
        return;
    }
    // An edit's redraw came meanwhile: this rewrite was asked with the words before it, and would write them back.
    // The next consolidation asks again.
    if board_edits.load(Ordering::SeqCst) != edits {
        return;
    }
    *board = consolidate::catch_up(&asked, &board, &done.graph);
    let people = glossary.lock().expect("glossary lock").people.clone();
    name_people(&asked, &mut board, &people, &[], &heard[heard.len().saturating_sub(TURN_CONTEXT_LINES)..]);
    let _ = updates.send(Update::Drawn { meeting: current, graph: board.clone(), ops: String::new(), lines: vec![], ids: vec![], asr_ms: None, llm_ms: done.ms, ended: Instant::now() });
}

/// [`Session::tidy`]'s work, on its own thread: the board it came to, put on the session's board, or `None`.
#[allow(clippy::too_many_arguments)]
fn tidy_with_model(model: &Model, turn: &Mutex<()>, graph: &Mutex<Graph>, history: &Mutex<Vec<Utterance>>, meeting: &AtomicU64, current: u64, updates: &Sender<Update>, board_edits: &AtomicU64, cancel: &Arc<std::sync::atomic::AtomicBool>) -> Result<Option<Graph>> {
    let cancelled = || cancel.load(Ordering::SeqCst) || meeting.load(Ordering::SeqCst) != current;
    let provider = model.provider()?;
    let _busy = model.busy();
    let local = matches!(provider, Provider::Local { .. });
    // A local server has one slot: a turn being drawn finishes first, and lines after it wait for the tidy.
    let _turn = local.then(|| turn.lock().expect("turn lock"));
    if cancelled() {
        return Ok(None);
    }
    let edits = board_edits.load(Ordering::SeqCst);
    let asked = graph.lock().expect("graph lock").clone();
    let heard = history.lock().expect("history lock").clone();
    let english = match heard.split_last() {
        Some((last, before)) => board_is_english(&before[before.len().saturating_sub(CONTEXT_LINES)..], last),
        None => alcyo_board::graph::is_english(asked.nodes.iter().map(|n| n.label.as_str())),
    };
    let tidied = if local {
        let stop = cancel.clone();
        let _abandon = abandon_when(move || stop.load(Ordering::SeqCst));
        let mut progress = |done, total| {
            let _ = updates.send(Update::Tidying { meeting: current, done, total });
        };
        arrange::arrange_board(&provider, &asked, &heard, english, &cancelled, &mut progress)?.map(|done| done.graph)
    } else {
        let _ = updates.send(Update::Tidying { meeting: current, done: 0, total: 1 });
        consolidate::consolidate(&provider, &asked, &heard, english, None, "high", consolidate::When::Asked)?.map(|done| done.graph)
    };
    let Some(tidied) = tidied else { return Ok(None) };
    let mut board = graph.lock().expect("graph lock");
    // Cancelled, another meeting opened, or an edit's redraw came meanwhile: this tidy was asked of another board.
    if cancelled() || board_edits.load(Ordering::SeqCst) != edits {
        return Ok(None);
    }
    *board = consolidate::catch_up(&asked, &board, &tidied);
    Ok(Some(board.clone()))
}

/// Whose the work for `stamp` is: the owner [`Session::open`] gave it, or nobody's for sure once another was opened.
fn owner_of(owner: &Mutex<(u64, alcyo_diag::Owner)>, stamp: u64) -> alcyo_diag::Owner {
    let owner = owner.lock().expect("owner lock");
    if owner.0 == stamp {
        owner.1.clone()
    } else {
        alcyo_diag::Owner::default()
    }
}

/// The running session: one request at a time, with lines heard meanwhile merged into the next.
///
/// `graph` is shared so a hand-made mark takes effect at once; a reply applies on the latest board.
/// Opening another meeting bumps `meeting`, which fences off everything still in flight: a reply
/// that arrives late, or a line still queued, can never reach the new meeting's board or context.
pub struct Session {
    graph: Arc<Mutex<Graph>>,
    history: Arc<Mutex<Vec<Utterance>>>,
    hint: Arc<Mutex<Option<String>>>,
    glossary: Arc<Mutex<sound::Glossary>>,
    /// The meeting's numbered references, from an imported paper.
    references: Arc<Mutex<Vec<(u32, String)>>>,
    backend: Arc<Mutex<Backend>>,
    guidance: Arc<Mutex<Option<Guidance>>>,
    meeting: Arc<AtomicU64>,
    /// Whose the work for a stamp is, in the diagnostic events: the meeting open when [`Session::open`] gave it.
    owner: Arc<Mutex<(u64, alcyo_diag::Owner)>>,
    /// The model and its local server, shared so choosing another backend stops it at once (`set_backend`), and so a
    /// summary can ask it too (`Session::model`).
    model: Model,
    /// Speakers renamed in this meeting, in order, for lines that were on their way at the time.
    renames: Arc<Mutex<Vec<(String, String)>>>,
    /// When speech was last heard, from the drafts, so a turn is held while its speaker goes on.
    speaking: Arc<Mutex<Option<Instant>>>,
    /// Whether the board is being consolidated now: one at a time.
    consolidating: Arc<std::sync::atomic::AtomicBool>,
    /// Where a last consolidation sends its board, as the worker does.
    updates: Sender<Update>,
    /// Held while a turn or a redraw asks the model and draws its answer: one request at a time on the board.
    turn: Arc<Mutex<()>>,
    /// Bumped by every redraw of an edit, so a consolidation asked before it does not write its old words back.
    board_edits: Arc<AtomicU64>,
}

fn rename_line(line: &mut Utterance, renames: &[(String, String)]) {
    for (from, to) in renames {
        if line.speaker.as_deref() == Some(from) {
            line.speaker = Some(to.clone());
        }
    }
}

impl Session {
    pub fn start(backend: Backend, guidance: Option<Guidance>, said: Receiver<Said>, ready: Sender<()>, drained: Sender<()>, updates: Sender<Update>) -> Self {
        let backend = Arc::new(Mutex::new(backend));
        let model = Model {
            server: Arc::new(Mutex::new(None)),
            backend: backend.clone(),
            local_base: Arc::new(Mutex::new(None)),
            pause: Arc::new(Pause::default()),
            busy: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
            updates: updates.clone(),
            starter: Arc::new(Mutex::new(None)),
            failed: Arc::new(Mutex::new(None)),
            start_asked: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            start_failed: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            prefer_english: Arc::new(std::sync::atomic::AtomicBool::new(false)),
        };
        let session = Self {
            graph: Arc::new(Mutex::new(Graph::default())),
            history: Arc::new(Mutex::new(vec![])),
            hint: Arc::new(Mutex::new(None)),
            glossary: Arc::new(Mutex::new(sound::Glossary::default())),
            references: Arc::new(Mutex::new(vec![])),
            backend,
            guidance: Arc::new(Mutex::new(guidance)),
            meeting: Arc::new(AtomicU64::new(0)),
            owner: Arc::new(Mutex::new((0, alcyo_diag::Owner::default()))),
            model,
            renames: Arc::new(Mutex::new(vec![])),
            speaking: Arc::new(Mutex::new(None)),
            consolidating: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            updates: updates.clone(),
            turn: Arc::new(Mutex::new(())),
            board_edits: Arc::new(AtomicU64::new(0)),
        };
        let (graph, history, hint, guidance, meeting) = (session.graph.clone(), session.history.clone(), session.hint.clone(), session.guidance.clone(), session.meeting.clone());
        let glossary = session.glossary.clone();
        let references = session.references.clone();
        let model = session.model.clone();
        let renames = session.renames.clone();
        let owner = session.owner.clone();
        let speaking = session.speaking.clone();
        let consolidating = session.consolidating.clone();
        let turn = session.turn.clone();
        let board_edits = session.board_edits.clone();
        thread::spawn(move || {
            // A child's death signal is tied to this thread, which starts it; a server inside the app stops when the
            // last of the session goes.
            *model.starter.lock().expect("starter lock") = Some(thread::current().id());
            let first_use = model.provider();
            match &first_use {
                Ok(Provider::Local { .. }) => {}
                Ok(_) => {
                    let _ = updates.send(Update::Ready);
                }
                Err(e) if e.to_string() == NO_MODEL => {
                    let _ = updates.send(Update::NoModel);
                }
                Err(e) => {
                    let _ = updates.send(Update::Broken(format!("{e:#}")));
                }
            }
            let _ = ready.send(());
            // Lines heard in this meeting since the board was last consolidated, and whether a
            // consolidation is under way.
            let (mut since, mut since_meeting) = (0_usize, u64::MAX);
            // Lines are put back together into whole turns before the board hears them (turns.rs); the
            // transcript keeps them as they were heard.
            let mut assembler: turns::Assembler<Said> = turns::Assembler::default();
            let (mut last_line, mut held_since) = (Instant::now(), None::<Instant>);
            loop {
                let mut ready: Vec<turns::Ready<Said>> = vec![];
                let heard = *speaking.lock().expect("speaking lock");
                let quiet = if heard.is_some() { QUIET } else { QUIET_WITHOUT_DRAFTS };
                let last_sound = heard.map_or(last_line, |h| h.max(last_line));
                let held_too_long = held_since.is_some_and(|t| t.elapsed() >= MAX_HOLD);
                let got = if !assembler.holding() {
                    // Waiting for a line. Only while the local model's start has failed (on this thread, the one its
                    // server is tied to, before it came back to wait) is Retry looked for, and the model started here;
                    // else, and once it is up, the wait is as it was. Nothing else changes for it.
                    loop {
                        if !model.start_failed.load(Ordering::SeqCst) {
                            break said.recv().map_err(|_| std::sync::mpsc::RecvTimeoutError::Disconnected);
                        }
                        match said.recv_timeout(START_ASKED_POLL) {
                            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => model.start_if_asked(),
                            got => break got,
                        }
                    }
                } else if held_too_long {
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout)
                } else {
                    said.recv_timeout((last_sound + quiet).saturating_duration_since(Instant::now()))
                };
                match got {
                    Ok(first) => {
                        last_line = Instant::now();
                        // Read after the wait: a meeting opened while it waited is the one lines belong to now.
                        let current = meeting.load(Ordering::SeqCst);
                        // Lines sent again or brought in come many at once (not heard live): a moment more lets the
                        // rest of them arrive, to go in the same batch.
                        let gather = first.asr_ms.is_none();
                        for piece in std::iter::once(first).chain(std::iter::from_fn(|| said.try_recv().ok())) {
                            if piece.meeting == current {
                                ready.extend(assembler.push(piece));
                            }
                        }
                        if gather {
                            thread::sleep(GATHER);
                            for piece in std::iter::from_fn(|| said.try_recv().ok()) {
                                if piece.meeting == current {
                                    ready.extend(assembler.push(piece));
                                }
                            }
                        }
                    }
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                        // Speech heard again since: its speaker is still going.
                        let again = speaking.lock().expect("speaking lock").is_some_and(|h| h > last_sound);
                        if again && !held_too_long {
                            continue;
                        }
                        ready.extend(assembler.flush());
                    }
                    Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
                }
                // What was held for a meeting since closed goes with it. The meeting is read once, for this and for what
                // follows: one opened after is caught where the answer is written, under the board's lock.
                let current = meeting.load(Ordering::SeqCst);
                // Its requests, and a consolidation handed on, are that meeting's however late they end.
                let _owner = owner_of(&owner, current).enter();
                let closed = ready.iter().any(|r| r.pieces.iter().any(|p| p.meeting != current));
                held_since = hold_began(held_since, assembler.holding(), closed, Instant::now());
                ready.retain(|r| r.pieces.iter().all(|p| p.meeting == current));
                if ready.is_empty() {
                    if !assembler.holding() {
                        let _ = drained.send(());
                    }
                    continue;
                }
                // What queued goes in batches that fit the model's window, each one request (batch.rs).
                let budget = batch::Budget::for_model(model.is_local());
                let groups = batch::split(ready, budget, |r| r.turn.as_ref().map_or(0, |t| batch::turn_tokens(t.speaker.as_deref(), &t.text)));
                if groups.len() > 1 {
                    alcyo_diag::event("model.batches", json!({ "batches": groups.len(), "turns": groups.iter().map(|g| g.iter().filter(|r| r.turn.is_some()).count()).sum::<usize>() }));
                }
                'groups: for group in groups {
                    let mut batch: Vec<Said> = vec![];
                    let mut said_turns: Vec<Utterance> = vec![];
                    for r in group {
                        said_turns.extend(r.turn);
                        batch.extend(r.pieces);
                    }
                    let renames_seen = {
                        let renames = renames.lock().expect("renames lock");
                        for said in &mut batch {
                            rename_line(&mut said.line, renames.get(said.renames..).unwrap_or_default());
                        }
                        // A turn is renamed from its earliest piece's count on; a rename it already had changes nothing.
                        let earliest = batch.iter().map(|s| s.renames).min().unwrap_or(0);
                        for turn in &mut said_turns {
                            rename_line(turn, renames.get(earliest..).unwrap_or_default());
                        }
                        renames.len()
                    };
                    // The turn first, as everything that asks the model takes it: waiting for it, a meeting may open.
                    let held = turn.lock().expect("turn lock");
                    let Some(Asked { seen, recent, note, terms, cited }) = asked_for(current, &meeting, &graph, &history, &hint, &glossary, &references) else {
                        drop(held);
                        let _ = drained.send(());
                        break 'groups;
                    };
                    // Zero-wakeup short-circuit: never start or lock the 2.5GB local model for empty or backchannel-only batches.
                    let skip_llm = turns::together(&said_turns).is_none_or(|next| next.pointing.is_empty() && backchannel(&next.text));
                    let (provider, result) = if skip_llm {
                        (None, Ok(Reply::default()))
                    } else {
                        let busy = model.busy();
                        // A line the local model was not there to answer, as when it was stopped under the request or ended, is
                        // asked again once it is back, rather than failing: the lines wait meanwhile.
                        let (provider, result) = model.ask(
                            || meeting.load(Ordering::SeqCst) == current,
                            |provider| {
                                // Not asked, the first time or again, once another meeting has opened: the answer would be
                                // dropped where it is written.
                                if meeting.load(Ordering::SeqCst) != current {
                                    bail!("another meeting has opened");
                                }
                                let chosen = guidance.lock().expect("guidance lock").unwrap_or_else(|| provider.default_guidance());
                                propose_turns(provider, &seen, &recent, &said_turns, chosen, note.as_deref(), &terms, &cited)
                            },
                        );
                        drop(busy);
                        (Some(provider), result)
                    };
                    // The lock is held across the check, so a meeting cannot open between it and the write.
                    let mut board = graph.lock().expect("graph lock");
                    if meeting.load(Ordering::SeqCst) != current {
                        drop(board);
                        let _ = drained.send(());
                        break 'groups;
                    }
                    // A rename also holds the board's lock, so none can come between this and the write.
                    let mut lines: Vec<Utterance> = batch.iter().map(|s| s.line.clone()).collect();
                    for line in lines.iter_mut().chain(said_turns.iter_mut()) {
                        rename_line(line, renames.lock().expect("renames lock").get(renames_seen..).unwrap_or_default());
                    }
                    history.lock().expect("history lock").extend(lines.iter().cloned());
                    let tail = &batch[batch.len() - 1];
                    let ids: Vec<Option<String>> = batch.iter().map(|s| s.id.clone()).collect();
                    let update = match result {
                        Ok(reply) => {
                            let before = board.clone();
                            board.apply(&parse_ops(&reply.ops));
                            // New nodes belong to who said the turn, not to whoever said "对" in the middle of it.
                            let turn = if said_turns.is_empty() { &lines } else { &said_turns };
                            attribute(&before, &mut board, turn);
                            let people = glossary.lock().expect("glossary lock").people.clone();
                            name_people(&before, &mut board, &people, turn, &recent);
                            Update::Drawn { meeting: current, graph: board.clone(), ops: reply.ops, lines, ids, asr_ms: tail.asr_ms, llm_ms: reply.ms, ended: batch[0].ended }
                        }
                        Err(e) => Update::Failed { meeting: current, message: format!("{e:#}"), lines, ids },
                    };
                    drop(board);
                    let _ = updates.send(update);
                    if since_meeting != current {
                        (since, since_meeting) = (0, current);
                    }
                    since += batch.len();
                    drop(held);
                    if let Some(Ok(Provider::Remote { .. })) = &provider {
                        if since >= CONSOLIDATE_EVERY && !consolidating.swap(true, Ordering::SeqCst) {
                            since = 0;
                            let provider = provider.as_ref().expect("checked above").as_ref().expect("checked above").clone();
                            let (graph, history, meeting, updates, consolidating) = (graph.clone(), history.clone(), meeting.clone(), updates.clone(), consolidating.clone());
                            let (board_edits, glossary) = (board_edits.clone(), glossary.clone());
                            let owner = alcyo_diag::Owner::here();
                            thread::spawn(move || {
                                let _owner = owner.enter();
                                consolidate_live(&provider, &graph, &history, &meeting, current, &updates, consolidate::When::Piled, &board_edits, &glossary);
                                consolidating.store(false, Ordering::SeqCst);
                            });
                        }
                    }
                    let _ = drained.send(());
                }
            }
        });
        session
    }

    /// Listening stopped. Let any speech already heard reach the board, then organize it if the model rewrites boards
    /// ([`consolidate::rewrites_boards`]): a local model's board stays as drawn.
    pub fn wrap_up(&self) {
        self.start_wrap_up(QUIET_WITHOUT_DRAFTS + Duration::from_millis(500));
    }

    /// The imported recording has already drained. Report completion after the resulting drawing, if any.
    pub fn wrap_up_now(&self) -> bool {
        self.start_wrap_up(Duration::ZERO)
    }

    fn start_wrap_up(&self, delay: Duration) -> bool {
        let backend = self.backend.lock().expect("backend lock").clone();
        let provider = match backend {
            Backend::Ready(provider) => provider,
            Backend::ManagedLocal(_) => {
                let Some(base) = self.model.local_base.lock().expect("base lock").clone() else { return false };
                Provider::Local { base }
            }
            Backend::NoModel => return false,
        };
        if self.consolidating.swap(true, Ordering::SeqCst) {
            return false;
        }
        let (graph, history, meeting, consolidating) = (self.graph.clone(), self.history.clone(), self.meeting.clone(), self.consolidating.clone());
        let updates = self.updates.clone();
        let (board_edits, glossary) = (self.board_edits.clone(), self.glossary.clone());
        let model = self.model.clone();
        let turn = self.turn.clone();
        let current = self.meeting();
        let owner = owner_of(&self.owner, current);
        thread::spawn(move || {
            let _owner = owner.enter();
            thread::sleep(delay);
            let _busy = model.busy();
            // A local server has one slot: an in-flight turn draws first, so an import's end comes after its last drawing.
            let _turn = matches!(provider, Provider::Local { .. }).then(|| turn.lock().expect("turn lock"));
            if consolidate::rewrites_boards(&provider) {
                consolidate_live(&provider, &graph, &history, &meeting, current, &updates, consolidate::When::Final, &board_edits, &glossary);
            }
            consolidating.store(false, Ordering::SeqCst);
            if delay.is_zero() {
                let _ = updates.send(Update::WrappedUp { meeting: current });
            }
        });
        true
    }

    /// The Tidy button's model pass, after the rule-based one the app did itself (`alcyo_board::tidy`): a remote
    /// model rewrites the board as a consolidation does, a local one only arranges its notes by id ([`arrange`]).
    /// One at a time, and none while a consolidation runs. A local model holds the board's one slot while it works,
    /// so lines heard meanwhile wait behind it; the app asks only when nothing is listening. `cancel` gives it up,
    /// between parts and in the middle of a local request. The answer comes as [`Update::Tidied`]; false when it
    /// could not start.
    pub fn tidy(&self, cancel: Arc<std::sync::atomic::AtomicBool>) -> bool {
        if matches!(*self.backend.lock().expect("backend lock"), Backend::NoModel) {
            return false;
        }
        if self.consolidating.swap(true, Ordering::SeqCst) {
            return false;
        }
        let (graph, history, meeting, consolidating) = (self.graph.clone(), self.history.clone(), self.meeting.clone(), self.consolidating.clone());
        let (updates, board_edits, model, turn) = (self.updates.clone(), self.board_edits.clone(), self.model.clone(), self.turn.clone());
        let current = self.meeting();
        let owner = owner_of(&self.owner, current);
        thread::spawn(move || {
            let _owner = owner.enter();
            let started = Instant::now();
            let result = tidy_with_model(&model, &turn, &graph, &history, &meeting, current, &updates, &board_edits, &cancel);
            consolidating.store(false, Ordering::SeqCst);
            let graph = result.map_err(|e| format!("{e:#}"));
            alcyo_diag::event("board.tidy_model", json!({ "ok": graph.is_ok(), "changed": matches!(graph, Ok(Some(_))), "ms": started.elapsed().as_millis() as u64, "error": graph.as_ref().err() }));
            let _ = updates.send(Update::Tidied { meeting: current, graph, ms: started.elapsed().as_millis() });
        });
        true
    }

    /// Whether the model is answering now, or about to: lines or a board rewrite. A run that waits for the board to
    /// settle asks this before it takes a quiet spell for the end ([`wait_until_drained`]).
    pub fn working(&self) -> Working {
        Working(self.model.busy.clone())
    }

    /// Someone is talking now, as a draft of what they say shows: a turn being held waits for them.
    pub fn heard_speech(&self) {
        *self.speaking.lock().expect("speaking lock") = Some(Instant::now());
    }

    /// A handle on the meeting stamp, for threads that hear lines.
    pub fn stamp(&self) -> Arc<AtomicU64> {
        self.meeting.clone()
    }

    /// The current meeting's stamp, for lines being said now and for checking updates.
    pub fn meeting(&self) -> u64 {
        self.meeting.load(Ordering::SeqCst)
    }

    /// Switch to another meeting's board and context. Anything still in flight is discarded.
    /// The meeting open in the diagnostic events ([`alcyo_diag::set_meeting`]) owns the work asked from now on.
    pub fn open(&self, graph: Graph, history: Vec<Utterance>) {
        let mut board = self.graph.lock().expect("graph lock");
        let stamp = self.meeting.fetch_add(1, Ordering::SeqCst) + 1;
        *self.owner.lock().expect("owner lock") = (stamp, alcyo_diag::Owner::now());
        *board = graph;
        *self.history.lock().expect("history lock") = history;
        *self.hint.lock().expect("hint lock") = None;
        self.renames.lock().expect("renames lock").clear();
    }

    /// Whether the board model runs on this machine, which a whole-board redraw waits on while listening (#362).
    pub fn local(&self) -> bool {
        matches!(&*self.backend.lock().expect("backend lock"), Backend::ManagedLocal(_) | Backend::Ready(Provider::Local { .. }))
    }

    /// What the model has heard, again, after an edit of the transcript: the board and anything in flight stay.
    pub fn set_history(&self, history: Vec<Utterance>) {
        *self.history.lock().expect("history lock") = history;
    }

    /// The board on screen was changed for an edit without the model (a line given to someone else, lines deleted
    /// with what they drew): a consolidation asked before it would undo it.
    pub fn edited_board(&self, graph: Graph) {
        let mut board = self.graph.lock().expect("graph lock");
        self.board_edits.fetch_add(1, Ordering::SeqCst);
        *board = graph;
    }

    /// Redraw what an edit of the transcript changed, after the turn being asked now and before the next one
    /// (#362). The answer comes as [`Update::Redrawn`], or [`Update::RedrawFailed`] with the board left alone; a
    /// meeting opened meanwhile drops it. The board on screen is brought up to what was drawn while the model
    /// thought, as a consolidation is.
    pub fn redraw(&self, req: redraw::Redraw) {
        let (graph, meeting, model, turn, updates, board_edits) = (self.graph.clone(), self.meeting.clone(), self.model.clone(), self.turn.clone(), self.updates.clone(), self.board_edits.clone());
        let (guidance, glossary, references) = (self.guidance.clone(), self.glossary.clone(), self.references.clone());
        let history = self.history.clone();
        let owner = owner_of(&self.owner, req.meeting);
        thread::spawn(move || {
            let _owner = owner.enter();
            let held = turn.lock().expect("turn lock");
            if meeting.load(Ordering::SeqCst) != req.meeting {
                return;
            }
            // Its answer would be thrown away, and the next meeting's lines wait for a local server's one slot.
            let _abandon = {
                let (meeting, asked_for) = (meeting.clone(), req.meeting);
                abandon_when(move || meeting.load(Ordering::SeqCst) != asked_for)
            };
            let started = Instant::now();
            let (_, result) = model.ask(
                || meeting.load(Ordering::SeqCst) == req.meeting,
                |provider| {
                    let chosen = guidance.lock().expect("guidance lock").unwrap_or_else(|| provider.default_guidance());
                    let terms = glossary.lock().expect("glossary lock").clone();
                    let cited = references.lock().expect("references lock").clone();
                    redraw::redraw(provider, &req, chosen, &terms, &cited)
                },
            );
            let event = |ok: bool, after: Option<&Graph>, extra: serde_json::Value| {
                let mut e = json!({ "ok": ok, "edit": req.edit, "page": req.page, "change": format!("{:?}", req.change), "scope": req.scope.name(), "traced": req.traced.len(), "confident": req.traced.confident, "ms": started.elapsed().as_millis() as u64, "before": req.board });
                if let Some(after) = after {
                    e["after"] = json!(after);
                }
                if let (Some(fields), Some(more)) = (e.as_object_mut(), extra.as_object()) {
                    fields.extend(more.clone());
                }
                alcyo_diag::event("board.redraw", e);
            };
            let update = match result {
                Ok(mut done) => {
                    let mut board = graph.lock().expect("graph lock");
                    if meeting.load(Ordering::SeqCst) != req.meeting {
                        return;
                    }
                    let people = glossary.lock().expect("glossary lock").people.clone();
                    let heard = history.lock().expect("history lock").clone();
                    name_people(&req.board, &mut done.graph, &people, &[], &heard[heard.len().saturating_sub(TURN_CONTEXT_LINES)..]);
                    let drawn = if req.on_screen {
                        let caught = consolidate::catch_up(&req.board, &board, &done.graph);
                        *board = caught.clone();
                        board_edits.fetch_add(1, Ordering::SeqCst);
                        caught
                    } else {
                        done.graph.clone()
                    };
                    drop(board);
                    event(true, Some(&drawn), json!({ "asked": alcyo_diag::clip(&done.asked, alcyo_diag::KEEP_CHARS), "answer": alcyo_diag::clip(&done.answer, alcyo_diag::KEEP_CHARS), "tokens_in": done.tokens_in, "tokens_out": done.tokens_out }));
                    Update::Redrawn { meeting: req.meeting, edit: req.edit, page: req.page, graph: drawn, scope: req.scope.name(), ms: done.ms }
                }
                Err(e) => {
                    event(false, None, json!({ "error": format!("{e:#}") }));
                    Update::RedrawFailed { meeting: req.meeting, edit: req.edit, page: req.page, message: format!("{e:#}") }
                }
            };
            let _ = updates.send(update);
            drop(held);
        });
    }

    /// Ask the model what a command said over a circle means, when no verb in it was known (`lasso::command`). It
    /// is asked on its own, beside any turn: the command never reaches the meeting's history, a consolidation or a
    /// redraw. The answer comes as [`Update::Commanded`] with `seq`; a meeting opened meanwhile drops it.
    /// The model is given only what is circled ([`lasso::ask`]), nothing else of the board or the meeting.
    pub fn command(&self, seq: u64, text: String, pointed: Vec<String>) {
        let (graph, meeting, model, updates) = (self.graph.clone(), self.meeting.clone(), self.model.clone(), self.updates.clone());
        let asked_in = meeting.load(Ordering::SeqCst);
        let owner = owner_of(&self.owner, asked_in);
        thread::spawn(move || {
            let _owner = owner.enter();
            let board = graph.lock().expect("graph lock").clone();
            let started = Instant::now();
            let (_, result) = model.ask(|| meeting.load(Ordering::SeqCst) == asked_in, |provider| lasso::ask(provider, &board, &text, &pointed));
            alcyo_diag::event("lasso.model", json!({ "ok": result.is_ok(), "ops": result.as_ref().map_or(0, Vec::len), "ms": started.elapsed().as_millis() as u64 }));
            if meeting.load(Ordering::SeqCst) == asked_in {
                let _ = updates.send(Update::Commanded { meeting: asked_in, seq, ops: result.map_err(|e| format!("{e:#}")) });
            }
        });
    }

    /// A circle command's operations with people written by name, as a turn's are ([`lasso::named`]). The
    /// meeting's last lines are only read for who is who: the command is not added to the history.
    pub fn name_command(&self, ops: Vec<alcyo_board::graph::Op>, text: &str) -> Vec<alcyo_board::graph::Op> {
        let people = self.glossary.lock().expect("glossary lock").people.clone();
        let heard = self.history.lock().expect("history lock").clone();
        lasso::named(ops, text, &people, &heard[heard.len().saturating_sub(TURN_CONTEXT_LINES)..])
    }

    /// Give a speaker a new name, or join them to the speaker who has it, including in anything in flight.
    pub fn rename_speaker(&self, from: &str, to: &str) {
        let mut board = self.graph.lock().expect("graph lock");
        rename_by(&mut board, from, to);
        alcyo_board::names::rename_speaker_graph(&mut board, from, to);
        for line in self.history.lock().expect("history lock").iter_mut() {
            if line.speaker.as_deref() == Some(from) {
                line.speaker = Some(to.to_string());
            }
        }
        self.renames.lock().expect("renames lock").push((from.to_string(), to.to_string()));
    }

    /// To go in a line being sent now.
    pub fn renames_seen(&self) -> usize {
        self.renames.lock().expect("renames lock").len()
    }

    /// Change the board without touching context or anything in flight, as undo does.
    pub fn set_graph(&self, graph: Graph) {
        *self.graph.lock().expect("graph lock") = graph;
    }

    pub fn board(&self) -> Graph {
        self.graph.lock().expect("graph lock").clone()
    }

    /// A hand-made mark applies at once rather than waiting for a model reply.
    pub fn toggle_mark(&self, id: &str, mark: &str) -> Graph {
        let mut graph = self.graph.lock().expect("graph lock");
        graph.toggle_mark(id, mark);
        graph.clone()
    }

    /// A change made by hand, such as rewriting or removing something, applies at once.
    pub fn edit(&self, ops: &[alcyo_board::graph::Op]) -> Graph {
        let mut graph = self.graph.lock().expect("graph lock");
        graph.apply(ops);
        graph.clone()
    }

    /// Put the things `ids` names under a new topic called `title` ([`Graph::join_topic`]), and give back the board;
    /// only if they, and all under them, are still as in `before`, checked under the same lock the change is made
    /// in, so nothing that came in meanwhile is undone or built on unseen.
    pub fn join_topic(&self, title: &str, ids: &[String], before: &Graph) -> Result<Graph, alcyo_board::graph::JoinRefused> {
        let mut graph = self.graph.lock().expect("graph lock");
        if !graph.same_for(before, ids) {
            return Err(alcyo_board::graph::JoinRefused::Changed);
        }
        graph.join_topic(title, ids)?;
        Ok(graph.clone())
    }

    /// Make `ops` to what `ids` names, only if those and all under them are still as in `before`, checked under the
    /// lock the change is made in. None, and nothing done, when they changed.
    pub fn edit_if_same(&self, ids: &[String], before: &Graph, ops: &[alcyo_board::graph::Op]) -> Option<Graph> {
        let mut graph = self.graph.lock().expect("graph lock");
        if !graph.same_for(before, ids) {
            return None;
        }
        let ops = lasso::fresh_groups(&graph, ops.to_vec());
        graph.apply(&ops);
        Some(graph.clone())
    }

    /// A command over a circle, held to it and made under the one lock ([`lasso::make_circled`]): the board as it is
    /// when changed, not as the view last saw it. The board when made; else why nothing was.
    pub fn edit_circled(&self, ops: Vec<alcyo_board::graph::Op>, pointed: &[String]) -> std::result::Result<Graph, lasso::Circled> {
        let mut graph = self.graph.lock().expect("graph lock");
        match lasso::make_circled(&mut graph, ops, pointed) {
            lasso::Circled::Made => Ok(graph.clone()),
            other => Err(other),
        }
    }

    /// Put a clip cut from the imported page on the board, and give back the board and the clip's id.
    pub fn add_clip(&self, label: &str, text: &str, clip: &alcyo_board::graph::Clip) -> (Graph, String) {
        let mut graph = self.graph.lock().expect("graph lock");
        let id = graph.add_clip(label, text, clip);
        (graph.clone(), id)
    }

    /// Cut hand annotations down to the runs of their points an eraser left ([`Graph::cut_strokes`]).
    pub fn cut_strokes(&self, cuts: &[(usize, Vec<std::ops::Range<usize>>)]) -> Graph {
        let mut graph = self.graph.lock().expect("graph lock");
        graph.cut_strokes(cuts);
        graph.clone()
    }

    pub fn cut_strokes_resampled(&self, cuts: &[(usize, Vec<[f64; 2]>, Vec<u32>, Vec<std::ops::Range<usize>>)]) -> Graph {
        let mut graph = self.graph.lock().expect("graph lock");
        graph.cut_strokes_resampled(cuts);
        graph.clone()
    }

    pub fn cut_strokes_resampled_pressured(&self, cuts: &[(usize, Vec<[f64; 2]>, Vec<u32>, Vec<f32>, Vec<std::ops::Range<usize>>)]) -> Graph {
        let mut graph = self.graph.lock().expect("graph lock");
        graph.cut_strokes_resampled_pressured(cuts);
        graph.clone()
    }

    /// Take away hand annotations, by their places in the board's list.
    pub fn erase(&self, which: &[usize]) -> Graph {
        let mut graph = self.graph.lock().expect("graph lock");
        graph.erase(which);
        graph.clone()
    }

    /// Draw by hand over a page or a clip.
    pub fn annotate(&self, annotation: alcyo_board::graph::Annotation) -> Graph {
        let mut graph = self.graph.lock().expect("graph lock");
        graph.annotate(annotation);
        graph.clone()
    }

    /// Leave strokes anchored to nodes now gone where they were last drawn, `before` being the targets of the
    /// board shown before the change ([`Graph::settle_anchors`]), and give back the board.
    pub fn settle_anchors(&self, before: &[alcyo_board::board_layout::Rect]) -> Graph {
        let mut graph = self.graph.lock().expect("graph lock");
        graph.settle_anchors(before);
        graph.clone()
    }

    /// Put a card from the inbox on the board where it was dropped, and give back the board and its id.
    pub fn add_card(&self, label: &str, text: &str, clip: &alcyo_board::graph::Clip, marks: &[String], drawn: &[alcyo_board::graph::Annotation], at: [f64; 2]) -> (Graph, String) {
        let mut graph = self.graph.lock().expect("graph lock");
        let id = graph.add_card(label, text, clip, marks, drawn, at);
        (graph.clone(), id)
    }

    /// Put an imported document's card on the board, and give back the board.
    pub fn add_document_card(&self, name: &str, first_page: &alcyo_board::graph::Clip, doc: &str) -> Graph {
        let mut graph = self.graph.lock().expect("graph lock");
        graph.add_document_card(name, first_page, doc);
        graph.clone()
    }

    /// Leave a clip card where it was dragged to.
    pub fn place(&self, id: &str, x: f64, y: f64) -> Graph {
        let mut graph = self.graph.lock().expect("graph lock");
        graph.place(id, x, y);
        graph.clone()
    }

    /// Mark a word or sentence of imported text by hand, or take the mark off.
    pub fn toggle_span(&self, id: &str, span: alcyo_board::spans::Span) -> Graph {
        let mut graph = self.graph.lock().expect("graph lock");
        graph.toggle_span(id, span);
        graph.clone()
    }

    /// The references a cited number is looked up in, for every line from now on.
    pub fn set_references(&self, references: Vec<(u32, String)>) {
        *self.references.lock().expect("references lock") = references;
    }

    /// How names are written, for every line from now on.
    pub fn set_glossary(&self, glossary: sound::Glossary) {
        *self.glossary.lock().expect("glossary lock") = glossary;
    }

    pub fn set_hint(&self, hint: String) {
        *self.hint.lock().expect("hint lock") = Some(hint);
    }

    /// The model drawing the board, as far as can be told without starting anything: for saying where a summary goes.
    pub fn provider(&self) -> Result<Provider> {
        let choice = self.backend.lock().expect("backend lock").clone();
        match choice {
            Backend::Ready(provider) => Ok(provider),
            Backend::NoModel => bail!("{NO_MODEL}"),
            Backend::ManagedLocal(_) => {
                let base = self.model.local_base.lock().expect("base lock").clone();
                base.map(|base| Provider::Local { base }).context("The local model is still loading. Try again in a moment.")
            }
        }
    }

    /// The model, for asking it from another thread, as a summary does: [`Model::provider`] waits for the local model
    /// to load, starting it if it has to, and [`Model::busy`] keeps a memory warning from stopping it meanwhile.
    pub fn model(&self) -> Model {
        self.model.clone()
    }

    /// Which model the local server holds, if one is up: `Err(())` while it is starting or stopping, when that cannot
    /// be told without waiting. What it compiled for the graphics must not be cleared from under it.
    #[allow(clippy::result_unit_err)]
    pub fn local_model_up(&self) -> Result<Option<PathBuf>, ()> {
        match self.model.server.try_lock() {
            Ok(held) => Ok(held.as_ref().map(|(_, _, model)| model.clone())),
            Err(std::sync::TryLockError::Poisoned(held)) => Ok(held.into_inner().as_ref().map(|(_, _, model)| model.clone())),
            Err(std::sync::TryLockError::WouldBlock) => Err(()),
        }
    }

    /// What switches the board model as a restart would, off the window's thread (the iPad).
    pub fn switcher(&self) -> Switcher {
        Switcher { server: self.model.server.clone(), backend: self.backend.clone(), local_base: self.model.local_base.clone() }
    }

    /// The iPad went to the background, where iPadOS allows no work on the graphics and ends an app holding gigabytes
    /// soonest: the local model stops now, and lines that need it wait, queued, until [`Session::resume_local`]. A
    /// line being drawn as it stops fails with an error rather than taking the app with it. A remote model goes on.
    pub fn pause_local(&self) {
        self.pause_local_because("background");
    }

    /// As [`Session::pause_local`], for another `cause`, as Settings › Storage deleting the model's file.
    pub fn pause_local_because(&self, cause: &'static str) {
        alcyo_diag::event("model.paused", json!({ "cause": cause }));
        self.model.pause.set(true);
        let model = self.model.clone();
        thread::spawn(move || model.release_now(cause));
    }

    /// Back in the foreground: the local model starts again when a line next needs it, showing it loading.
    pub fn resume_local(&self) {
        alcyo_diag::event("model.resumed", json!({}));
        self.model.pause.set(false);
    }

    /// iPadOS is short of memory, and the window found nothing waiting for the model (no listening, no line waiting, no
    /// summary being written): stop the local model if nothing is asking it anything either, and say why in `notice`.
    /// It starts again when a line next needs it. A model with work under way is left alone: stopping it mid-meeting
    /// left lines undrawn (2026-11-26).
    pub fn shed_local(&self, notice: String) {
        let model = self.model.clone();
        thread::spawn(move || {
            if model.shed_if_idle() {
                let _ = model.updates.send(Update::Broken(notice));
            }
        });
    }

    /// Choose what draws the board from the next line on. A local server the new choice does not want is stopped now,
    /// on a thread of its own, rather than on the next line: a server still starting is waited for first.
    /// Retry a local model that failed to come up: started again now, on the session's thread, which says Loading
    /// and then Ready or StartFailed; and for the next line that needs it, if that comes first.
    pub fn start_again(&self) {
        self.model.forget_start_failure();
        self.model.start_asked.store(true, Ordering::SeqCst);
        // A server inside the app (the iPad) may be started from any thread, and may have failed on another than the
        // session's, which then is not looking: started on a thread of its own. Asked once, it is started once.
        if cfg!(any(target_os = "ios", feature = "embedded")) {
            let model = self.model.clone();
            thread::spawn(move || model.start_if_asked());
        }
    }

    pub fn set_prefer_english(&self, english: bool) {
        self.model.prefer_english.store(english, Ordering::Relaxed);
    }

    pub fn set_backend(&self, backend: Backend) {
        *self.backend.lock().expect("backend lock") = backend;
        let model = self.model.clone();
        thread::spawn(move || model.release_unwanted());
    }

    /// Stop the local model server if it is currently running and start it again with the current settings.
    pub fn restart_local(&self) {
        let model = self.model.clone();
        model.forget_start_failure();
        thread::spawn(move || {
            if model.release_now("accel_change") {
                model.start_asked.store(true, Ordering::SeqCst);
                if cfg!(any(target_os = "ios", feature = "embedded")) {
                    model.start_if_asked();
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_long_meetings_board_stays_within_a_local_models_context() {
        let mut ops = String::new();
        for t in 0..70 {
            ops += &format!("T 「议题{t}」\n");
            for i in 0..8 {
                ops += &format!("L 「议题{t}」 「议题{t}的第{i}条要点，说得比较长」\n");
            }
        }
        ops += "T 「无人机巡检」\nL 「无人机巡检」 「夜间用红外摄像头」\n";
        let mut board = Graph::default();
        board.apply(&parse_ops(&ops));
        assert!(board.describe().chars().count() > 10_000);
        let asked = Arc::new(Mutex::new(String::new()));
        let seen = asked.clone();
        let provider = Provider::Scripted(Arc::new(move |said: &str| {
            *seen.lock().unwrap() = said.to_string();
            Ok("-".into())
        }));
        let next = Utterance { speaker: Some("A".into()), text: "夜间巡检的红外摄像头再看看".into(), pointing: vec![] };
        let guidance = provider.default_guidance();
        propose(&provider, &board, &[], &next, guidance, None).unwrap();
        let said = asked.lock().unwrap().clone();
        assert!(said.chars().count() <= LOCAL_PROMPT_CHARS + 200, "{} characters", said.chars().count());
        assert!(said.contains("夜间用红外摄像头"), "{said}");
    }

    /// A choice struck out and, in the same answer, renamed to the other choice beside it, by a model that read the
    /// rejected one backwards: the rename goes, the strike and the reason stay, so the board keeps both choices, one
    /// struck. A rename asked for, the new name heard, another parent, a title, no strike or another one's: as written.
    #[test]
    fn a_struck_choice_is_not_renamed_to_the_choice_beside_it() {
        let mut board = Graph::default();
        board.apply(&parse_ops("T 「客服系统」\nL n1 「方案一：自建」\nL n1 「方案二：买 SaaS」\nT 「预算」\nL n4 「年费」"));
        let parent = |id: &str| board.nodes.iter().find(|n| n.id == id).and_then(|n| n.parent.clone());
        assert_eq!((parent("n2"), parent("n3"), parent("n5")), (Some("n1".into()), Some("n1".into()), Some("n4".into())));
        let said = "那自建先不做了，时间等不起。";
        // As met, through what a local answer goes through, and on the board after.
        let reply = "M n2 划掉\nK n2 「时间等不起」\nR n2 「方案二：买 SaaS」";
        let grounded = grounded_attachments(&marks_said(reply, said, &board, &[]), said, &board);
        let ops = visible_groups(&keep_action_details(&grounded, said, &board), said, &board);
        assert!(!ops.lines().any(|l| l.starts_with("R ")) && ops.lines().any(|l| l == "M n2 划掉"), "{ops}");
        let mut after = board.clone();
        after.apply(&parse_ops(&ops));
        let n2 = after.nodes.iter().find(|n| n.id == "n2").unwrap();
        assert_eq!(n2.label, "方案一：自建");
        assert!(n2.marks.iter().any(|m| m == "划掉"));
        assert_eq!(after.nodes.iter().filter(|n| n.label == "方案二：买 SaaS").count(), 1);
        // The same lines alone, and in the other order.
        assert_eq!(keep_action_details(reply, said, &board), "M n2 划掉\nK n2 「时间等不起」");
        assert_eq!(keep_action_details("R n2 「方案二：买 SaaS」\nM n2 划掉", said, &board), "M n2 划掉");
        let kept = |board: &Graph, ops: &str, said: &str| assert_eq!(keep_action_details(ops, said, board), ops, "{said}");
        // A rename asked for; the new name heard whole, in any case, or in part.
        kept(&board, "M n2 划掉\nR n2 「方案二：买 SaaS」", "自建划掉，标题改成方案二：买 SaaS。");
        kept(&board, "M n2 划掉\nR n2 「方案二：买 SaaS」", "自建先不做了，方案二：买 saas 吧。");
        kept(&board, "M n2 划掉\nR n2 「方案二：买 SaaS」", "自建不做了，那就买 SaaS。");
        // Another parent's name, a title, no strike, another one struck, a word struck, by name: not this.
        kept(&board, "M n5 划掉\nR n5 「方案二：买 SaaS」", said);
        kept(&board, "M n1 划掉\nR n1 「预算」", said);
        kept(&board, "R n2 「方案二：买 SaaS」", said);
        kept(&board, "M n3 划掉\nR n2 「方案二：买 SaaS」", said);
        kept(&board, "M n2 划掉 「自建」\nR n2 「方案二：买 SaaS」", said);
        kept(&board, "M 「方案一：自建」 划掉\nR n2 「方案二：买 SaaS」", said);
        kept(&board, "M n2 划掉\nR n2 「方案一：自建（暂缓）」", said);
        // Not naming what it strikes, the line says nothing of which: as written.
        kept(&board, "M n2 划掉\nR n2 「方案二：买 SaaS」", "划掉这条，名字换成另一项。");
        // Two renamed at once, as a swap, or a deletion in the same answer: the board as it is no longer says.
        kept(&board, "M n2 划掉\nR n2 「方案二：买 SaaS」\nR n3 「方案一：自建」", said);
        kept(&board, "M n2 划掉\nR n2 「方案二：买 SaaS」\nD n3", said);
        // "换成" is no word for a rename: naming what goes, and not the new name, it is the strike alone. Naming it anew is.
        assert_eq!(keep_action_details("M n2 划掉\nR n2 「方案二：买 SaaS」", "取消自建，换成现成的。", &board), "M n2 划掉");
        for asked in ["自建的名字换成另一项。", "自建先不做了，更名一下。", "自建改叫别的。"] {
            kept(&board, "M n2 划掉\nR n2 「方案二：买 SaaS」", asked);
        }
        // One character or letter, or a day: heard whole, it stands; not heard, the strike alone.
        let mut short = Graph::default();
        short.apply(&parse_ops("T 「人选」\nL n1 「甲」\nL n1 「乙」\nT 「Plan」\nL n4 「A」\nL n4 「B」\nT 「哪天」\nL n7 「周四」\nL n7 「周五」"));
        let placed = |id: &str| short.nodes.iter().find(|n| n.id == id).map(|n| (n.label.clone(), n.parent.clone()));
        assert_eq!(placed("n3"), Some(("乙".into(), Some("n1".into()))));
        assert_eq!(placed("n6"), Some(("B".into(), Some("n4".into()))));
        assert_eq!(placed("n9"), Some(("周五".into(), Some("n7".into()))));
        kept(&short, "M n2 划掉\nR n2 「乙」", "甲不行，选乙吧。");
        assert_eq!(keep_action_details("M n2 划掉\nR n2 「乙」", "甲不行。", &short), "M n2 划掉");
        kept(&short, "M n5 划掉\nR n5 「B」", "Drop A, go with b.");
        assert_eq!(keep_action_details("M n5 划掉\nR n5 「B」", "Drop A.", &short), "M n5 划掉");
        // A letter is a word of its own: not the "a" of "Cancel"; beside Chinese, whole.
        kept(&short, "M n5 划掉\nR n5 「B」", "Cancel the first one.");
        assert_eq!(keep_action_details("M n5 划掉\nR n5 「B」", "A不要了。", &short), "M n5 划掉");
        kept(&short, "M n5 划掉\nR n5 「B」", "A不要了，选B吧。");
        kept(&short, "M n8 划掉\nR n8 「周五」", "周四不行，周五吧。");
        assert_eq!(keep_action_details("M n8 划掉\nR n8 「周五」", "周四不行了。", &short), "M n8 划掉");
    }

    #[test]
    fn a_small_model_marks_only_what_the_line_asks_for() {
        let mut board = Graph::default();
        board.apply(&parse_ops("T 「方案」\nL 「方案」 「自建」\nL 「方案」 「SaaS」"));
        let ops = "L n1 「三个月」\nM n2 划掉\nM n3 圈出";
        assert_eq!(marks_said(ops, "自建的坏处是至少要三个月。", &board, &[]), "L n1 「三个月」");
        assert_eq!(marks_said(ops, "那自建先不做了，时间等不起。", &board, &[]), "L n1 「三个月」\nM n2 划掉");
        assert_eq!(marks_said(ops, "成本是最关键的，一定要标出来。", &board, &[]), "L n1 「三个月」\nM n3 圈出");
        assert_eq!(marks_said("M n2 划掉", "We're not doing self-hosting.", &board, &[]), "M n2 划掉");
        assert_eq!(marks_said("M 「Self hosting」 划掉", "Drop self hosting.", &board, &[]), "M 「Self hosting」 划掉");
        assert!(marks_said("M n2 星标", "明星代言是另外一个方面。", &board, &[]).is_empty());
        assert_eq!(marks_said("M n2 星标", "给自建加星。", &board, &[]), "M n2 星标");
        // A mark on what the line points at stays, whatever words it uses; one on anything else still needs them.
        let circled = ["n2".to_string()];
        assert_eq!(marks_said("M n2 下划线\nM n3 圈出", "这一块要处理一下。", &board, &circled), "M n2 下划线");
    }

    #[test]
    fn live_attachments_keep_questions_and_equations_with_spoken_support() {
        let opinions = "Q n1 「设计外观是否要针对性？」\nF n1 「颜色选择多」\nK n1 「颜色选择多，适合年轻人」";
        assert_eq!(grounded_attachments(opinions, "外观要有针对性，年轻人喜欢颜色选择多。", &Graph::default()), "K n1 「颜色选择多，适合年轻人」");
        let meeting = "Q n1 「什么时候发公告？」\nQ n1 「有没有补充？」\nF n1 「毛利率 = 毛利 / 收入」";
        assert_eq!(grounded_attachments(meeting, "什么时候发公告？毛利率等于毛利除以收入。", &Graph::default()), "Q n1 「什么时候发公告？」\nF n1 「毛利率 = 毛利 / 收入」");
        assert_eq!(grounded_attachments("Q n1 「预算」", "预算还没定。", &Graph::default()), "Q n1 「预算」");
        assert_eq!(grounded_attachments("Q n1 「Can we book another room」", "Can we book another room", &Graph::default()), "Q n1 「Can we book another room」");
        assert!(grounded_attachments("F n1 「x = 1」", "年轻人喜欢亮一点的颜色。", &Graph::default()).is_empty());
        let formula = "F n1 「T_now − T_publish」";
        assert_eq!(grounded_attachments(formula, "热度就按现在时间减发布时间算。", &Graph::default()), formula);
        assert_eq!(grounded_attachments(formula, "Hotness is current time minus publish time.", &Graph::default()), formula);
        assert_eq!(grounded_attachments("Q n1 「A有补充吗？」", "有没有什么补充的？", &Graph::default()), "");
        assert_eq!(grounded_attachments("Q n1 「明星代言是否可行」", "明星代言这是另外一方面。", &Graph::default()), "L n1 「备选：明星代言」");
        assert_eq!(grounded_attachments("T 「促销方式」\nL 「促销方式」 「待定」", "大家觉得以什么样的促销方式？", &Graph::default()), "T 「促销方式」");
        let span = "L n1 「年轻用户：18–55岁」\nK n1 「配色讨论」";
        assert_eq!(grounded_attachments(span, "18到5个之间的色彩原色，还要看。", &Graph::default()), "K n1 「配色讨论」");
        assert_eq!(grounded_attachments(span, "18到55岁之间的年轻用户。", &Graph::default()), span);
    }

    /// A total said in words that the model wrote as a formula keeps what was said of it, with the quantities and
    /// prices said just before, in place of nothing; only for a right sum, said as a total, of numbers said or on
    /// the board, and never twice.
    #[test]
    fn a_total_said_in_words_is_kept_as_said() {
        let board = |ops: &str| {
            let mut g = Graph::default();
            g.apply(&parse_ops(ops));
            g
        };
        let ride = board("T 「周六夜骑活动」\nL 「周六夜骑活动」 「补给站方案」\nL n2 「每人2瓶水，每瓶2元，共120元」");
        let said = "另外，买10条反光带，每条4元，合计40元，两项加起来是160元。";
        // As the two meetings had it: the quantity and price, and the sum of the two, each once.
        let reply = "F n2 「10条 × 4元 = 40元」\nL n2 「共160元（120元水 + 40元反光带）」";
        assert_eq!(grounded_attachments(reply, said, &ride), "L n2 「买10条反光带，每条4元，合计40元」\nL n2 「共160元（120元水 + 40元反光带）」");
        let reply = "L n1 「买10条反光带，每条4元，合计40元」\nF n1 「总预算 = 120 + 40 = 160 元」";
        assert_eq!(grounded_attachments(reply, said, &ride), "L n1 「买10条反光带，每条4元，合计40元」\nL n1 「两项加起来是160元」");
        assert_eq!(grounded_attachments("F n1 「总预算：160元」", said, &ride), "L n1 「两项加起来是160元」");
        // What the reply says already is not said again; the sum it left out is put back at its end.
        let both = "L n2 「买10条反光带，每条4元，合计40元」\nF n2 「10条 × 4元 = 40元」";
        assert_eq!(grounded_attachments(both, said, &ride), "L n2 「买10条反光带，每条4元，合计40元」\nL n2 「两项加起来是160元」");
        // Elsewhere, in English as well.
        let licences = "We need 3 licenses at 200 dollars each, 600 in total.";
        assert_eq!(grounded_attachments("F n1 「3 × 200 = 600」", licences, &Graph::default()), "L n1 「We need 3 licenses at 200 dollars each, 600 in total」");
        // Only what was said is written, never the model's working, right or wrong.
        let wrong = grounded_attachments("F n1 「10 × 4 = 45」", "买10条，每条4元，合计45元。", &Graph::default());
        assert_eq!(wrong, "L n1 「买10条，每条4元，合计45元」");
        // Not a number nobody said, a total not said as one, an old figure for a new one, or a formula that is no sum.
        let none = Graph::default();
        assert!(grounded_attachments("F n1 「总预算 = 120 + 40 = 160 元」", "两项加起来是160元。", &none).is_empty());
        assert!(grounded_attachments("F n1 「10 × 4 = 40」", "买10条，每条4元，要40元。", &none).is_empty());
        let quote = board("T 「采购」\nL n1 「旧报价：3台合计600元」");
        assert!(grounded_attachments("F n1 「3 × 200 = 600」", "数量改成4台，单价还是200元。", &quote).is_empty());
        assert!(grounded_attachments("F n1 「x = 1」", "合计1种颜色。", &none).is_empty());
        // Not a total asked about, supposed, still to confirm or cancelled: nothing put back, not even the number.
        let f = "F n1 「10条 × 4元 = 40元」";
        for line in ["是买10条反光带，每条4元，合计40元？", "如果买10条反光带，每条4元，合计40元，等确定了再说。", "买10条反光带，每条4元，合计40元，待确认。", "买10条反光带，每条4元，合计40元，刚才这条作废。"] {
            assert!(grounded_attachments(f, line, &none).is_empty(), "{line}");
        }
        // Two formulas of the same total: put back once.
        let said_once = "买10条反光带，每条4元，合计40元。";
        assert_eq!(grounded_attachments("F n1 「10条 × 4元 = 40元」\nF n1 「总预算40元」", said_once, &none), "L n1 「买10条反光带，每条4元，合计40元」");
        // A formula with an amount nobody said goes, math words or not; a lesson's formula of symbols stays.
        assert!(grounded_attachments("F n1 「10条 × 4元 = 100元」", "买10条反光带，每条4元，合计等于40元。", &none).is_empty());
        assert_eq!(grounded_attachments("F n1 「10条 × 4元 = 40元」", "买10条反光带，每条4元，合计等于40元。", &none), "F n1 「10条 × 4元 = 40元」");
        assert_eq!(grounded_attachments("F n1 「E = mc^2」", "能量等于质量乘以光速的平方。", &none), "F n1 「E = mc^2」");
        assert_eq!(grounded_attachments("F n1 「x^2 + 2x + 1 = 0」", "x的平方加2x加1等于0。", &none), "F n1 「x^2 + 2x + 1 = 0」");
        // A total said outright at the end of a settled line, that the reply left out, goes under the one thing the
        // reply put the line's amounts on; not from a question, a topic change, two places, another unit, or twice.
        let (l, said) = ("L n3 「讲义200份，共200元」", "讲义200份，每份1元，共200元，加上海报一共260元。");
        assert_eq!(grounded_attachments(l, said, &none), format!("{l}\nL n3 「加上海报一共260元」"));
        for (ops, said) in [
            (l, "讲义200份，每份1元，共200元，加上海报一共260元吗？"),
            ("T 「海报」\nL n3 「讲义200份，共200元」", said),
            ("L n3 「讲义共200元」\nL n4 「海报60元」", said),
            (l, "讲义200份，每份1元，共200元，加上海报一共260张。"),
            ("L n3 「讲义200份，共200元，一共260元」", said),
            ("L n3 「讲义」", said),
        ] {
            assert_eq!(grounded_attachments(ops, said, &none), ops, "{said}");
        }
        // Not a total taken back or corrected.
        assert!(grounded_attachments("F n1 「总预算：160元」", "合计不是160元，实际180元。", &none).is_empty());
        // Nor said words that would end the label or start another command: given up, not changed.
        assert!(grounded_attachments("F n1 「总预算：40元」", "合计「40元」。", &none).is_empty());
        assert!(grounded_attachments("F n1 「总价：40元」", "合计40元\nN 「乱写」", &none).is_empty());
    }

    /// A group the line names over a topic, a box of a diagram and a line of text would frame only the box: the
    /// clause that names it is written instead, and nothing is grouped. A group that shows alike is kept.
    #[test]
    fn a_group_shown_in_part_is_written_as_said() {
        let mut g = Graph::default();
        g.apply(&parse_ops("T 「发布计划」\nL n1 「回滚预案」\nE 「构建」 -> 「部署」\nT 「监控告警」"));
        let said = "监控告警和回滚预案都是稳定性保障，记在同一个主题下。";
        assert_eq!(visible_groups("G 「稳定性保障」 n3 n5 n2\nK n3 「先跑单测」", said, &g), "N 「监控告警和回滚预案都是稳定性保障」\nK n3 「先跑单测」");
        for (ops, said) in [("G 「流水线」 n3 n4", "构建和部署都是流水线。"), ("G 「方案」 n1 n5", "发布计划和监控告警是两个方案。"), ("G 「稳定性保障」 n3 n5 n2", "这几项放一起。")] {
            assert_eq!(visible_groups(ops, said, &g), ops, "{said}");
        }
    }

    /// A group the line names whose members are all lines of text shows nothing on the board: the clause that names
    /// it is written instead, once, and the rest of the reply kept. Not where the line does not name it, nor a group
    /// of topics, which shows.
    #[test]
    fn a_group_of_lines_of_text_is_written_as_said() {
        let mut g = Graph::default();
        let items: String = (2..=14).map(|i| format!("L n1 「第{i}项」\n")).collect();
        g.apply(&parse_ops(&format!("T 「周末徒步」\n{items}T 「装备」\nT 「路线」")));
        assert!(["n4", "n12", "n13", "n14"].iter().all(|id| g.nodes.iter().any(|n| n.id == *id && n.kind == Kind::Item)));
        let said = "最后确认一下，出发前的设备检查和返程点名都是安全保障，即在同一个主题下。";
        let ops = "G 「安全保障」 n4 n12 n13 n14\nK n4 「设备检查」\nK n13 「返程点名」";
        let written = "N 「出发前的设备检查和返程点名都是安全保障」\nK n4 「设备检查」\nK n13 「返程点名」";
        assert_eq!(visible_groups(ops, said, &g), written);
        // Grouped twice in one reply: written once.
        assert_eq!(visible_groups(&format!("G 「安全保障」 n4 n12\n{ops}"), said, &g), written);
        // Said again once it is on the board: not written again, the rest kept.
        let mut after = g.clone();
        after.apply(&parse_ops(written));
        assert_eq!(visible_groups(ops, said, &after), "K n4 「设备检查」\nK n13 「返程点名」");
        // Not named, not said whole, or a group that shows: as the model wrote it.
        for (ops, said) in [
            (ops, "这几项放一起。"),
            (ops, "出发前的设备检查和返程点名都是「安全保障」。"),
            ("G 「准备工作」 n15 n16", "装备和路线都是准备工作，放在同一个主题下。"),
        ] {
            assert_eq!(visible_groups(ops, said, &g), ops, "{said}");
        }
    }

    /// A plan said as a condition that the model asked as a question keeps the condition as said, negation and all;
    /// a question still open, a real question and a question about something else do not change.
    #[test]
    fn a_condition_said_is_kept_rather_than_asked() {
        let said = "如果下雨活动就延期，周六下午三点在群里通知大家。";
        let g = Graph::default();
        assert_eq!(grounded_attachments("Q n1 「下雨是否延期」\nK n1 「周六下午3点在群里通知」", said, &g), "L n1 「如果下雨活动就延期」\nK n1 「周六下午3点在群里通知」");
        assert_eq!(grounded_attachments("Q n1 「下雨是否延期？」\nL n1 「周六下午3点在群里通知」", said, &g), "L n1 「如果下雨活动就延期」\nL n1 「周六下午3点在群里通知」");
        // A question that keeps the condition's own word.
        assert_eq!(grounded_attachments("Q n1 「如果下雨活动是否延期」\nK n1 「周六下午3点在群里通知」", said, &g), "L n1 「如果下雨活动就延期」\nK n1 「周六下午3点在群里通知」");
        // On nothing, it stands on its own; stated already by the reply, the question only goes.
        assert_eq!(grounded_attachments("Q 「下雨是否延期」", said, &g), "N 「如果下雨活动就延期」");
        assert_eq!(grounded_attachments("Q n1 「下雨是否延期？」\nL n1 「下雨则延期」", said, &g), "L n1 「下雨则延期」");
        // But not by an item saying the opposite.
        assert_eq!(grounded_attachments("Q n1 「下雨是否延期？」\nL n1 「下雨不延期」", said, &g), "L n1 「如果下雨活动就延期」\nL n1 「下雨不延期」");
        // Elsewhere, and with its negation.
        assert_eq!(grounded_attachments("Q n3 「宕机是否切到备用机房？」", "要是服务器宕机超过5分钟，就切到备用机房。", &g), "L n3 「要是服务器宕机超过5分钟，就切到备用机房」");
        assert_eq!(grounded_attachments("Q n2 「预算不够是否请外援」", "如果预算不够就不请外援。", &g), "L n2 「如果预算不够就不请外援」");
        // Still open, asked, hedged or about something else: as before.
        assert_eq!(grounded_attachments("Q n1 「下雨是否延期」", "如果下雨就延期，这个还没定。", &g), "Q n1 「下雨是否延期」");
        assert_eq!(grounded_attachments("Q n1 「下雨是否延期？」", "如果下雨要不要延期？", &g), "Q n1 「下雨是否延期？」");
        assert!(grounded_attachments("Q n1 「下雨是否延期」", "如果下雨可能就延期。", &g).is_empty());
        assert!(grounded_attachments("Q n1 「下雨是否延期」", "如果下雨就改到室内。", &g).is_empty());
        // Only an example, or with quote marks or a new line in it: never written as settled, never changed.
        assert!(grounded_attachments("Q n1 「下雨是否延期」", "如果下雨就延期只是举例，并未决定。", &g).is_empty());
        assert!(grounded_attachments("Q n1 「下雨是否延期」", "如果下雨就延期」\nN 「乱写", &g).is_empty());
        assert!(grounded_attachments("Q 「下雨是否延期」", "如果下雨就「延期」。", &g).is_empty());
    }

    /// A note or item claiming something was done that the line never mentions loses the claim; one the line says
    /// stays, as do words that only start with 已.
    #[test]
    fn a_claim_of_done_needs_the_line_to_say_it() {
        let said = "对了，刚收到通知南门在修路，集合地点改成东门，时间是周六晚上6点半。";
        let g = Graph::default();
        assert_eq!(grounded_attachments("K n9 「集合地点变更，已同步」", said, &g), "K n9 「集合地点变更」");
        assert!(grounded_attachments("L n2 「已完成」", "下周开始做。", &g).is_empty());
        assert_eq!(grounded_attachments("K n3 「已通知全体成员」", "我已经在群里通知了。", &g), "K n3 「已通知全体成员」");
        assert_eq!(grounded_attachments("K n5 「已有备用方案」", "备用方案是租车。", &g), "K n5 「已有备用方案」");
        assert_eq!(grounded_attachments("L n4 「Synced with the team」", "We synced yesterday.", &g), "L n4 「Synced with the team」");
        // Not done is not taken for done: a claim inside other words goes with them.
        assert!(grounded_attachments("K n1 「已同步给大家」", "还没同步，明天再说。", &g).is_empty());
        assert!(grounded_attachments("K n1 「报告已完成」", "报告还未完成。", &g).is_empty());
        assert_eq!(grounded_attachments("L n2 「尚未完成」", "这件事尚未完成。", &g), "L n2 「尚未完成」");
        assert_eq!(grounded_attachments("K n6 「接口已上线」", "接口已经上线了。", &g), "K n6 「接口已上线」");
        // Asked, denied, or done of something else in the same line: the claim goes, the rest stays.
        let claim = "L n1 「活动日程，已同步」";
        assert_eq!(grounded_attachments(claim, "雨天方案已同步，活动日程还没同步。", &g), "L n1 「活动日程」");
        assert_eq!(grounded_attachments(claim, "活动日程已经同步了吗？", &g), "L n1 「活动日程」");
        assert_eq!(grounded_attachments(claim, "不是已同步，活动日程还要改。", &g), "L n1 「活动日程」");
        assert_eq!(grounded_attachments(claim, "活动日程还没同步了吧。", &g), "L n1 「活动日程」");
        assert_eq!(grounded_attachments(claim, "活动日程已同步，雨天方案还没同步。", &g), claim);
    }

    #[test]
    fn grounded_attachments_drops_bare_placeholder_items_and_notes() {
        let g = Graph::default();
        assert!(grounded_attachments("L n1 「待定。」", "预算还没定。", &g).is_empty());
        assert!(grounded_attachments("K n2 「TBD.」", "Pricing is undecided.", &g).is_empty());
        assert!(grounded_attachments("K n2 「to be confirmed」", "Need to check later.", &g).is_empty());
        assert!(grounded_attachments("K n2 「待讨论」", "这个之后再讨论。", &g).is_empty());
        assert_eq!(
            grounded_attachments("K n2 「预算待定，先按5万估」", "预算待定，先按5万估。", &g),
            "K n2 「预算待定，先按5万估」"
        );
        assert_eq!(
            grounded_attachments("L n1 「Pricing TBD until Friday review」", "Pricing TBD until Friday review.", &g),
            "L n1 「Pricing TBD until Friday review」"
        );
    }

    /// A topic renamed to only when or where it is keeps its name, with the detail under it; a new title said as
    /// one, a real new name and anything not a topic are as the model wrote them.
    #[test]
    fn a_time_or_place_does_not_rename_a_topic() {
        let mut ride = Graph::default();
        ride.apply(&parse_ops("T 「周六夜骑活动」\nL 「周六夜骑活动」 「补给站方案」\nL n2 「30人准备」\nL n2 「集合地点：图书馆南门」"));
        let said = "对了，刚收到通知南门在修路，集合地点改成东门，时间是周六晚上6点半。";
        let reply = "R n4 「集合地点：东门」\nR n1 「周六晚上6点半」";
        assert_eq!(keep_action_details(reply, said, &ride), "R n4 「集合地点：东门」\nL n1 「周六晚上6点半」");
        assert_eq!(keep_action_details("R n1 「地点：东门」", said, &ride), "L n1 「地点：东门」");
        assert_eq!(keep_action_details("R n1 「周六晚上6点半」", "标题改成周六晚上6点半。", &ride), "R n1 「周六晚上6点半」");
        assert_eq!(keep_action_details("R n1 「夜骑安全培训」", "这个话题其实是夜骑安全培训。", &ride), "R n1 「夜骑安全培训」");
        let mut review = Graph::default();
        review.apply(&parse_ops("T 「季度复盘会」\nL 「季度复盘会」 「准备数据」"));
        assert_eq!(keep_action_details("R n1 「下周三下午两点」", "复盘会挪到下周三下午两点。", &review), "L n1 「下周三下午两点」");
        assert_eq!(keep_action_details("R n1 「Friday at 3pm」", "The review moves to Friday at 3pm.", &review), "L n1 「Friday at 3pm」");
        assert_eq!(keep_action_details("R n2 「下周三下午两点」", "数据下周三下午两点前准备好。", &review), "R n2 「下周三下午两点」");
    }

    #[test]
    fn local_examples_match_the_boards_source() {
        let has_document = |messages: &[Value]| messages.iter().any(|message| {
            message["content"].as_str().is_some_and(|text| text.starts_with("白板：") && text.contains("[原文]"))
        });
        assert!(!has_document(&board_messages(false, false, true, false).unwrap()));
        assert!(has_document(&board_messages(false, false, true, true).unwrap()));
        assert_eq!(board_messages(false, false, false, false).unwrap(), prompts()["zh"].as_array().unwrap().clone());
    }

    #[test]
    fn a_partial_update_keeps_the_action_on_the_board() {
        let mut board = Graph::default();
        board.apply(&parse_ops("T 「发布」\nL n1 「林周四18点前灰度5%」"));
        let since = "林还是负责人，周五10点，比例不变";
        assert_eq!(keep_action_details("R n2 「周五10点」", since, &board), "K n2 「更新：周五10点」");
        assert_eq!(keep_action_details("R n2 「周五10点」", "其他不变，改成周五10点", &board), "R n2 「林周五10点灰度5%」");
        let mut board = Graph::default();
        board.apply(&parse_ops("T 「Release」\nL n1 「Joan rolls out 5% of Android users by Thursday」\nQ n1 「Who handles Friday alert?」"));
        let correction = "Joan still owns it. Friday at 10 instead. Size and audience unchanged.";
        let proposed = "R n2 「Joan rolls out 5% Android users Thursday」\nR n3 「Joan handles Friday alert 10am」";
        assert_eq!(keep_action_details(proposed, correction, &board), "R n2 「Joan rolls out 5% of Android users by Friday at 10」");
    }

    #[test]
    fn a_condition_does_not_close_an_unresolved_percentage() {
        let mut board = Graph::default();
        board.apply(&parse_ops("T 「发布」\nQ n1 「是否放量到20%？」"));
        let heard = "首小时失败率低于0.5%才考虑20%";
        assert_eq!(keep_action_details("D n2\nK n2 「首小时失败率低于0.5%」", heard, &board), "K n2 「首小时失败率低于0.5%」");
    }

    #[test]
    fn a_line_that_only_acknowledges_gets_no_turn() {
        for line in [
            "嗯。", "对对对。", "是吧。", "Yeah.", "OK, right.", "啊。嗯后。",
            "好的。", "收到", "明白了", "谢谢你", "Got it.", "I see.", "Makes sense.", "Thank you.", "Alright.", "mm-hmm",
            "はい。", "うん", "そうですね。", "なるほど", "わかりました", "ありがとう",
            "네.", "응", "맞아요", "알겠습니다", "감사합니다",
        ] {
            assert!(super::backchannel(line), "{line}");
        }
        for line in [
            "人群。", "No.", "对，就这么定。", "Yeah, ship it.", "什么手机壳。", "好的，周五前交",
            "はい、金曜日にリリースします", "네, 금요일에 출시해요", "Got it, let's cut the beta today.",
        ] {
            assert!(!super::backchannel(line), "{line}");
        }
    }

    #[test]
    fn shipped_prompts_match_the_typescript_engine() {
        let goldens: serde_json::Value = serde_json::from_str(include_str!("../../board/fixtures/goldens.json")).unwrap();
        assert_eq!(super::prompts(), goldens["prompts"]);
    }

    /// The command words a reply writes outside 「」, which stay what the parser reads in either language.
    const COMMAND_WORDS: [&str; 18] = ["下划线", "数据库", "服务器", "划掉", "圈出", "星标", "高亮", "表格", "手机", "文档", "图表", "消息", "待办", "完成", "句", "注", "云", "人"];

    fn chinese_left(text: &str) -> String {
        let mut text = text.to_string();
        for w in COMMAND_WORDS {
            text = text.replace(w, "");
        }
        text.chars().filter(|c| alcyo_board::graph::is_han(*c)).collect()
    }

    /// An English import drew "return in下午" because its instructions, examples and turns were Chinese.
    #[test]
    fn an_english_meeting_is_asked_in_english() {
        for (rules, local, source) in [(false, false, false), (true, false, false), (false, true, false), (false, true, true), (true, true, false)] {
            let messages = super::board_messages(true, rules, local, source).unwrap();
            for m in &messages {
                let text = m["content"].as_str().unwrap();
                assert_eq!(chinese_left(text), "", "rules {rules}, local {local}, source {source}: {text}");
            }
            // The Chinese set is left as it was measured.
            let zh = super::board_messages(false, rules, local, source).unwrap();
            assert!(zh[0]["content"].as_str().unwrap().starts_with("你是会议板书员"));
        }
        // Rules 8 and 14 and the H and M wording made it across.
        let system = super::prompts()["en"][0]["content"].as_str().unwrap().to_string();
        for needed in ["8. When someone says \"the key point\"", "M x 高亮", "14. Always write people by name", "\"Speaker B\"", "H x ", "M x 圈出 注 「this one」"] {
            assert!(system.contains(needed), "{needed}");
        }
        // And each turn's own message, with a board that has marks, an icon, a question and a line before it.
        let mut g = Graph::default();
        g.apply(&parse_ops("T 「Rooms」\nL n1 「Two doors」\nM n2 圈出 注 「this one」\nI n2 待办\nQ n1 「Reading room?」\nA n1 「Offices」"));
        let earlier = [Utterance { speaker: Some("A".into()), text: "One room has two doors.".into(), pointing: vec!["n2".into()] }];
        let next = Utterance { speaker: Some("C".into()), text: "Person room on the right, yeah.".into(), pointing: vec!["n1".into()] };
        for asked in [user_message(&g, &earlier, &next), alcyo_board::graph::user_message_within(&g, &earlier, &next, 60)] {
            assert_eq!(chinese_left(&asked), "", "{asked}");
            assert!(asked.contains("Board:\n") && asked.contains("New line: C: Person room"), "{asked}");
        }
    }

    #[test]
    fn a_word_the_english_meeting_never_said_is_asked_for_again_then_dropped() {
        let asked = Arc::new(Mutex::new(Vec::<String>::new()));
        let log = asked.clone();
        let provider = Provider::Scripted(Arc::new(move |said: &str| {
            log.lock().unwrap().push(said.to_string());
            Ok("T 「Lunch plan」\nL 「Lunch plan」 「Return in下午」".into())
        }));
        let earlier = [Utterance { speaker: Some("A".into()), text: "Go off and think about it over lunch.".into(), pointing: vec![] }];
        let next = Utterance { speaker: Some("A".into()), text: "Then come back later in the day.".into(), pointing: vec![] };
        let reply = propose_with(&provider, &Graph::default(), &earlier, &next, Guidance::default(), None, &sound::Glossary::default(), &[]).unwrap();
        let asked = asked.lock().unwrap();
        assert_eq!(asked.len(), 2, "asked once more, and only once");
        assert!(asked[1].starts_with("Your last reply wrote 「下午」"), "{}", asked[1]);
        assert_eq!(reply.ops, "T 「Lunch plan」\nL 「Lunch plan」 「Return in」");
        // A name the meeting has in Chinese characters is not asked about.
        let quiet = Arc::new(Mutex::new(0));
        let count = quiet.clone();
        let provider = Provider::Scripted(Arc::new(move |_: &str| {
            *count.lock().unwrap() += 1;
            Ok("L 「Plan」 「李翔 reviews it」".into())
        }));
        let next = Utterance { speaker: Some("B".into()), text: "李翔 will review it after lunch.".into(), pointing: vec![] };
        let reply = propose_with(&provider, &Graph::default(), &[], &next, Guidance::default(), None, &sound::Glossary::default(), &[]).unwrap();
        assert_eq!((*quiet.lock().unwrap(), reply.ops.as_str()), (1, "L 「Plan」 「李翔 reviews it」"));
    }

    /// #437: the head a line is shown with ("C: …"), copied by the model into a new label, is taken off on the way
    /// every model's reply takes; a named speaker's is left.
    #[test]
    fn a_speakers_head_copied_into_a_label_is_taken_off_any_models_reply() {
        let provider = Provider::Scripted(Arc::new(|_: &str| Ok("T 「Dates」\nL 「Dates」 「C: move the deadline」".into())));
        let next = Utterance { speaker: Some("C".into()), text: "Move the deadline to Friday.".into(), pointing: vec![] };
        let reply = propose_with(&provider, &Graph::default(), &[], &next, Guidance::default(), None, &sound::Glossary::default(), &[]).unwrap();
        assert_eq!(reply.ops, "T 「Dates」\nL 「Dates」 「move the deadline」");
        let next = Utterance { speaker: Some("Alex".into()), text: "Move the deadline to Friday.".into(), pointing: vec![] };
        let provider = Provider::Scripted(Arc::new(|_: &str| Ok("L 「Dates」 「Alex: move the deadline」".into())));
        let reply = propose_with(&provider, &Graph::default(), &[], &next, Guidance::default(), None, &sound::Glossary::default(), &[]).unwrap();
        assert_eq!(reply.ops, "L 「Dates」 「Alex: move the deadline」");
    }

    use super::*;
    use std::sync::mpsc::{channel, RecvTimeoutError};

    /// Work asked for a stamp is the owner's that opened it, as late as it ends; once another meeting is opened, the
    /// old stamp's work is nobody's for sure, so its words go in no bundle.
    #[test]
    fn work_for_a_stamp_is_its_openers_and_nobodys_once_another_opens() {
        let owner = Mutex::new((0, alcyo_diag::Owner::default()));
        let a = alcyo_diag::Owner::of("A");
        *owner.lock().unwrap() = (1, a.clone());
        assert_eq!(owner_of(&owner, 1), a);
        *owner.lock().unwrap() = (2, alcyo_diag::Owner::of("B"));
        assert_eq!(owner_of(&owner, 1), alcyo_diag::Owner::default());
    }

    #[test]
    fn rules_follow_the_eval_results_for_each_provider() {
        assert!(!Provider::Local { base: String::new() }.default_guidance().rules);
        let remote = |url: &str| Provider::remote(url, "", "", "");
        assert!(remote("https://api.deepseek.com").default_guidance().rules);
        assert_eq!(remote("https://example.com/v1").default_guidance().harness, tools::Harness::Tools, "a remote model answers with tools");
        assert_eq!(Provider::Local { base: String::new() }.default_guidance().harness, tools::Harness::Commands, "a local one with command lines");
        assert!(!remote("https://example.com/v1").default_guidance().rules, "only measured on DeepSeek");
        assert!(!remote("https://api.deepseek.com").default_guidance().hint);
    }

    #[test]
    fn devices_are_read_from_the_server_listing() {
        let listing = "load_backend: loaded Vulkan backend\nAvailable devices:\n  Vulkan0: Intel(R) Iris(R) Xe Graphics (ADL GT2) (23827 MiB, 9687 MiB free)\n  Vulkan1: NVIDIA GeForce RTX 3060 Laptop GPU (6144 MiB, 5800 MiB free)\n";
        let gpus = parse_devices(listing);
        assert_eq!(gpus.len(), 2, "{gpus:?}");
        assert_eq!(gpus[0].name, "Intel(R) Iris(R) Xe Graphics (ADL GT2)");
        assert_eq!((gpus[0].total_mib, gpus[0].discrete), (23827, false));
        assert_eq!((gpus[1].id.as_str(), gpus[1].total_mib, gpus[1].discrete), ("Vulkan1", 6144, true));
        assert_eq!(pick_gpu(&gpus).as_deref(), Some("Vulkan1"), "a discrete card wins over a larger shared memory");
        assert_eq!(pick_gpu(&gpus[..1]).as_deref(), Some("Vulkan0"));
        assert_eq!(pick_gpu(&[]), None, "no graphics device means the CPU");
        assert!(parse_devices("Available devices:\n").is_empty());
    }

    #[test]
    fn a_discrete_card_fetches_the_model_itself() {
        let server = LocalServer { binaries: "bin".into(), model: "m.gguf".into(), shaders: Some(std::env::temp_dir().join("alcyo-agent-shaders")) };
        assert!(llama_command(&server, None, false, 1, None, false).get_envs().any(|(k, v)| k == "__GL_SHADER_DISK_CACHE_PATH" && v.is_some()));
        let asks = |discrete| llama_command(&server, Some("Vulkan1"), discrete, 1, None, true).get_envs().any(|(k, _)| k == "GGML_VK_DISABLE_HOST_VISIBLE_VIDMEM");
        assert!(asks(true));
        assert!(!asks(false));
        let gpus = [Gpu { id: "Vulkan0".into(), name: "Intel".into(), total_mib: 8000, discrete: false }, Gpu { id: "Vulkan1".into(), name: "NVIDIA".into(), total_mib: 6000, discrete: true }];
        assert!(is_discrete(&gpus, Some("Vulkan1")));
        assert!(!is_discrete(&gpus, Some("Vulkan0")));
        assert!(!is_discrete(&gpus, None));
    }

    #[test]
    fn the_local_server_keeps_little_aside_in_memory() {
        let server = LocalServer { binaries: "bin".into(), model: "m.gguf".into(), shaders: None };
        let args: Vec<String> = llama_command(&server, None, false, 1, None, false).get_args().map(|a| a.to_string_lossy().into_owned()).collect();
        let at = args.iter().position(|a| a == "--cache-ram").expect("the prompt cache is capped");
        assert!(args[at + 1].parse::<u32>().unwrap() <= 1024, "{args:?}");
    }

    #[test]
    fn the_ipad_server_runs_as_the_desktop_one_with_less_memory() {
        let desktop: Vec<String> = llama_command(&LocalServer { binaries: "bin".into(), model: "m.gguf".into(), shaders: None }, Some("Metal"), false, 7, None, true)
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        let desktop_fallback: Vec<String> = llama_command(&LocalServer { binaries: "bin".into(), model: "m.gguf".into(), shaders: None }, Some("Metal"), false, 7, None, false)
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        let ipad = embedded_args(std::path::Path::new("m.gguf"), 7);
        let value = |args: &[String], flag: &str| args.iter().position(|a| a == flag).map(|at| args[at + 1].clone());
        for flag in ["-m", "--host", "--port", "-c", "-np", "-ngl", "--fit"] {
            assert_eq!(value(&ipad, flag), value(&desktop, flag), "{flag}");
        }
        assert!(ipad.contains(&"--jinja".to_string()));
        assert!(value(&ipad, "--cache-ram").unwrap().parse::<u32>().unwrap() < value(&desktop, "--cache-ram").unwrap().parse::<u32>().unwrap());
        // A quantized cache of values needs flash attention.
        assert_eq!(value(&ipad, "-ctv").as_deref(), Some("q8_0"));
        assert_eq!(value(&ipad, "-fa").as_deref(), Some("on"));
        assert_eq!(value(&desktop, "-ctv").as_deref(), Some("q8_0"));
        assert_eq!(value(&desktop, "-fa").as_deref(), Some("on"));
        assert_eq!(value(&desktop_fallback, "-ctv"), None);
        assert_eq!(value(&desktop_fallback, "-fa").as_deref(), Some("auto"));
    }

    #[test]
    fn strip_source_rules_reclaims_prompt_tokens_without_touching_core_rules() {
        for english in [false, true] {
            let full = board_messages(english, false, true, true).unwrap();
            let stripped = board_messages(english, false, true, false).unwrap();
            let full_sys = full[0]["content"].as_str().unwrap();
            let stripped_sys = stripped[0]["content"].as_str().unwrap();
            let saved = full_sys.chars().count() - stripped_sys.chars().count();
            assert!(saved >= 400, "english={english}: expected >=400 chars saved, got {saved}");
            assert!(!stripped_sys.contains("\n10. ") && !stripped_sys.contains("\n11. ") && !stripped_sys.contains("\n13. "));
            assert!(!stripped_sys.contains("\nH ") && !stripped_sys.contains("\nC "));
            for keep in ["\n1. ", "\n2. ", "\n9. ", "\n12. ", "\n14. "] {
                assert!(stripped_sys.contains(keep), "english={english}: missing rule {keep}");
            }
        }
    }

    #[test]
    fn dedup_ops_removes_exact_duplicates_and_keeps_order() {
        let raw = "T 「A」\nL 「A」 「x」\n\nL 「A」 「x」\nL 「A」 「y」\nT 「A」\nE 「A」 -> 「A」\nE n1 -> n1\nE n1 -> n1 : 「loop」\nR 「A」 -> 「A」\nR 「A」 「A」\nE 「A」 -> 「B」";
        assert_eq!(dedup_ops(raw), "T 「A」\nL 「A」 「x」\nL 「A」 「y」\nE 「A」 -> 「B」");
    }

    #[test]
    fn board_messages_includes_local_examples_on_source_meetings() {
        let msgs = board_messages(false, true, true, true).expect("source local messages");
        let joined: String = msgs.iter().filter_map(|m| m["content"].as_str()).collect::<Vec<_>>().join("\n");
        assert!(joined.contains("[原文]"), "source meeting must keep [原文] examples");
        assert!(joined.contains("R n2 「小周周五上午抽检50单」"), "source meeting must also keep LOCAL_BOARD_EXAMPLES");
    }

    #[test]
    fn prune_already_on_board_drops_redundant_ops_and_keeps_new_ones() {
        let mut g = Graph::default();
        g.apply(&parse_ops(
            "T 「发布」\nL 「发布」 「上线网关」\nQ 「发布」 「谁值班？」\nK n2 「需要灰度」\nM n2 星标\nI n2 待办\nT 「监控」\nE n2 -> n5 : 「上报」",
        ));
        let redundant = [
            "T 「发布」",
            "L n1 「上线网关。」",
            "Q 「发布」 「谁值班」",
            "K n2 「需要灰度」",
            "M n2 星标",
            "I n2 待办",
            "E n2 -> n5 : 「上报」",
        ]
        .join("\n");
        assert_eq!(prune_already_on_board(&redundant, &g), "-");

        let mixed = [
            "T 「发布」",
            "L n1 「回滚预案」",
            "M n2 星标",
            "M n2 圈出 注 「关键」",
            "E n2 -> n5 : 「告警」",
        ]
        .join("\n");
        assert_eq!(
            prune_already_on_board(&mixed, &g),
            "L n1 「回滚预案」\nM n2 圈出 注 「关键」\nE n2 -> n5 : 「告警」"
        );

        // v5 pipeline guards: ghost X, note-under-note, parent echo K, K duplicating Item, ID identity R, same-turn near-dup.
        let v5_redundant = [
            "X n1 -> n5",
            "X n2 -> n99",
            "K n4 「nested note」",
            "L n4 「nested item」",
            "K n2 「上线网关」",
            "K n4 「需要灰度」",
            "K n1 「上线网关」",
            "R n2 「上线网关」",
        ]
        .join("\n");
        assert_eq!(prune_already_on_board(&v5_redundant, &g), "-");

        let v5_echo_and_keep = [
            "K n4 「需要灰度」",
            "X n2 -> n5",
            "K n1 「灰度10%」",
            "K n1 「灰度 10%！」",
        ]
        .join("\n");
        assert_eq!(prune_already_on_board(&v5_echo_and_keep, &g), "X n2 -> n5\nK n1 「灰度10%」");

        let mut g_long = Graph::default();
        g_long.apply(&parse_ops("T 「发布」\nL 「发布」 「老年人需要大字体和简单界面」"));
        assert_eq!(prune_already_on_board("K n2 「需要大字体和简单」", &g_long), "-");

        // v6 pipeline guards: keep-directive echoes (EN & ZH), same-turn K shadow under Q, and self-cancelling X+E churn.
        let mut g_en = Graph::default();
        g_en.apply(&parse_ops(
            "T 「Release plan」\nL n1 「Canary rollout」\nL n1 「Full rollout」\nL n1 「Release notes」\nE n2 -> n3 : 「then」",
        ));
        assert_eq!(prune_already_on_board("M n3 划掉\nL n1 「Keep Canary rollout」", &g_en), "M n3 划掉");
        assert_eq!(prune_already_on_board("L n1 「Keep rollback rehearsal」", &g_en), "L n1 「Keep rollback rehearsal」");
        assert_eq!(prune_already_on_board("K n1 「保留Canary rollout」", &g_en), "-");

        assert_eq!(
            prune_already_on_board("K n4 「Need screenshots? Open question」\nQ n4 「Do Release notes need screenshots?」\nK n4 「Owner is Maya」", &g_en),
            "Q n4 「Do Release notes need screenshots?」\nK n4 「Owner is Maya」"
        );
        assert_eq!(
            prune_already_on_board("X n2 -> n3\nE n2 -> n3 : 「calls」", &g_en),
            "E n2 -> n3 : 「calls」"
        );
        assert_eq!(prune_already_on_board("X n2 -> n3", &g_en), "X n2 -> n3");
        assert_eq!(prune_already_on_board("K n2 「继续保留灰度」", &g_long), "K n2 「继续保留灰度」");
        assert_eq!(prune_already_on_board("K n1 「保留老年人需要大字体和简单界面」", &g_long), "-");
    }

    #[test]
    fn prune_already_on_board_v10_aliases_intraturn_dups_and_phantom_deletes() {
        let mut g = Graph::default();
        g.apply(&parse_ops("T 「API 网关」\nA n1 「网关层」\nT 「后端」\nE n1 -> n2 : 「转发」"));

        // Alias-aware duplicate topic, duplicate alias, and resolved self-loop via alias.
        let alias_dups = "T 「网关层」\nA n1 「网关层」\nA n1 「API网关」\nE n1 -> 「网关层」";
        assert_eq!(prune_already_on_board(alias_dups, &g), "-");

        // Intra-turn duplicate topic & duplicate edge pruned while distinct edges stay.
        let intra = "T 「鉴权」\nT 「鉴权。」\nE 「鉴权」 -> 「后端」\nE 「鉴权」 -> 「后端」\nE 「后端」 -> 「鉴权」";
        assert_eq!(
            prune_already_on_board(intra, &g),
            "T 「鉴权」\nE 「鉴权」 -> 「后端」\nE 「后端」 -> 「鉴权」"
        );

        // Phantom delete dropped; on-board delete and same-turn created delete kept.
        let deletes = "D 「不存在」\nD n99\nD n2\nT 「临时」\nD 「临时」";
        assert_eq!(prune_already_on_board(deletes, &g), "D n2\nT 「临时」\nD 「临时」");
    }

    #[test]
    fn prune_already_on_board_v15_nodes_attached_marks_and_aliases() {
        let mut g = Graph::default();
        g.apply(&parse_ops("N 「API Gateway」\nA n1 「网关层」\nT 「发布」"));

        // Existing node (by label or alias) dropped; intra-turn normalized duplicates collapsed; distinct node and Op::T promotion kept.
        let ops = [
            "N 「API Gateway」",
            "N 「网关层」",
            "N 「Auth Service」",
            "N 「auth service.」",
            "T 「API Gateway」",
            "Q n2 「谁负责？」",
            "Q n2 「谁负责?」",
            "F n2 「x = 1」",
            "F n2 「x = 1」",
            "M n2 星标",
            "M n2 星标",
            "M n2 圈出 注 「关键」",
            "A n2 「上线」",
            "A n2 「上线。」",
        ]
        .join("\n");
        assert_eq!(
            prune_already_on_board(&ops, &g),
            "N 「Auth Service」\nT 「API Gateway」\nQ n2 「谁负责？」\nF n2 「x = 1」\nM n2 星标\nM n2 圈出 注 「关键」\nA n2 「上线」"
        );
    }

    #[test]
    fn prune_already_on_board_v16_icons_renames_deletes_and_said_marks() {
        let mut g = Graph::default();
        g.apply(&parse_ops("N 「API」\nN 「Backend」\nE n1 -> n2"));

        let ops = [
            // Intra-turn duplicate Op::I across Ref::Id and Ref::Name.
            "I n1 服务器",
            "I 「API」 服务器",
            // Phantom Op::R (missing ID / uncreated name), punctuation-only Op::R, valid Op::R on created-in-turn node, and duplicate Op::R across Ref::Id and Ref::Name.
            "R n99 「Ghost」",
            "R 「Missing」 「Ghost」",
            "R n1 「。」",
            "N 「Cache」",
            "R 「Cache」 「Redis」",
            "R n1 「Gateway」",
            "R 「API」 「gateway.」",
            // Intra-turn duplicate Op::X and Op::D across Ref::Id and Ref::Name.
            "X n1 -> n2",
            "X 「API」 -> 「Backend」",
            "D n2",
            "D 「Backend」",
            // Duplicate Op::Said across Ref::Id and Ref::Name, bare Op::M suppressed after Op::Said, and duplicate quoted Op::M.
            "M n1 圈出 注 「关键」",
            "M 「API」 圈出 注 「关键。」",
            "M n1 圈出",
            "M 「API」 星标 「核心」",
            "M n1 星标 「核心」",
        ]
        .join("\n");
        assert_eq!(
            prune_already_on_board(&ops, &g),
            "I n1 服务器\nN 「Cache」\nR 「Cache」 「Redis」\nR n1 「Gateway」\nX n1 -> n2\nD n2\nM n1 圈出 注 「关键」\nM 「API」 星标 「核心」"
        );
    }

    #[test]
    fn prune_already_on_board_drops_phantom_marks_said_icons_and_aliases() {
        let mut g = Graph::default();
        g.apply(&parse_ops("N 「API」"));

        let ops = [
            // Phantom targets (missing ID or uncreated name) must be dropped.
            "M n99 高亮",
            "M 「Ghost」 星标 「要点」",
            "M n99 圈出 注 「核实」",
            "I 「Ghost」 服务器",
            "A n99 「别名」",
            // Existing node and same-turn created node must be kept.
            "M n1 高亮",
            "N 「Cache」",
            "M 「Cache」 圈出 注 「命中率」",
            "I 「Cache」 服务器",
            "A 「Cache」 「Redis」",
        ]
        .join("\n");
        assert_eq!(
            prune_already_on_board(&ops, &g),
            "M n1 高亮\nN 「Cache」\nM 「Cache」 圈出 注 「命中率」\nI 「Cache」 服务器\nA 「Cache」 「Redis」"
        );
    }

    #[test]
    fn marks_said_preserves_op_said_and_name_ref_pointing() {
        let mut g = Graph::default();
        g.apply(&parse_ops("T 「发布计划」\nL n1 「灰度发布」\nA n2 「灰度」"));

        // Op::Said preserved when stressed or pointed, dropped when ungrounded without cues.
        assert_eq!(marks_said("M n2 圈出 注 「关键」", "这是重点", &g, &[]), "M n2 圈出 注 「关键」");
        assert_eq!(marks_said("M n2 圈出 注 「就是它」", "看这个", &g, &["n2".into()]), "M n2 圈出 注 「就是它」");
        assert_eq!(marks_said("M n2 圈出 注 「随便」", "普通陈述一下", &g, &[]), "");

        // Ref::Name pointing matches node label or alias.
        assert_eq!(marks_said("M 「灰度」 划掉", "这个先这样", &g, &["n2".into()]), "M 「灰度」 划掉");
        assert_eq!(marks_said("M 「灰度」 划掉", "普通陈述一下", &g, &[]), "");

        // Document region/clip keeps Op::Said even without cue words.
        let mut doc = Graph::default();
        doc.nodes.push(alcyo_board::graph::Ordered::new(alcyo_board::graph::NodeData {
            id: "r1".into(),
            label: "Figure 1".into(),
            aliases: vec!["Fig 1".into()],
            kind: Kind::Region,
            parent: None,
            group: None,
            marks: vec![],
            icon: None,
            ink: "ink".into(),
            extra: Default::default(),
        }));
        assert_eq!(marks_said("M 「Fig 1」 圈出 注 「核心图」", "看这一段", &doc, &[]), "M 「Fig 1」 圈出 注 「核心图」");
    }

    #[test]
    fn keep_action_details_respects_language_and_op_said_strike() {
        let mut en = Graph::default();
        en.apply(&parse_ops("T 「Release」\nL n1 「Ship gateway rollout with Alice on Friday」"));
        assert_eq!(
            keep_action_details("R n2 「Tuesday」", "keep everything else unchanged, Tuesday", &en),
            "K n2 「Update: Tuesday」"
        );

        let mut zh = Graph::default();
        zh.apply(&parse_ops("T 「发布」\nL n1 「周五小王负责网关灰度上线」"));
        assert_eq!(
            keep_action_details("R n2 「周二」", "其他照旧，周二", &zh),
            "K n2 「更新：周二」"
        );

        let mut choices = Graph::default();
        choices.apply(&parse_ops("T 「客服系统」\nL n1 「方案一：自建」\nL n1 「方案二：买 SaaS」"));
        let ops = "M n2 划掉 注 「不选」\nR n2 「方案二：买 SaaS」";
        assert_eq!(keep_action_details(ops, "方案一：自建先不做了", &choices), "M n2 划掉 注 「不选」");
    }

    #[test]
    fn backchannel_catches_repeated_fillers_without_dropping_content() {
        for s in ["嗯嗯嗯", "对对对对", "好好好", "对的对的对的", "yeahyeah", "ok ok", "okayokay", "right right"] {
            assert!(backchannel(s), "expected backchannel for {s:?}");
        }
        for s in ["好好复习第三章", "OK, ship v1.0.8 tomorrow", "对的方案是方案B", "张伟负责接口"] {
            assert!(!backchannel(s), "must not drop content line {s:?}");
        }
    }

    #[test]
    fn propose_with_skips_backchannel_pieces_and_cleanly_joins_ops() {
        let calls = Arc::new(Mutex::new(Vec::<String>::new()));
        let seen = calls.clone();
        let scripted = Provider::Scripted(Arc::new(move |prompt| {
            seen.lock().unwrap().push(prompt.to_string());
            if prompt.rsplit("新的一句：").next().is_some_and(|s| s.contains("先忽略这一句")) {
                Ok("-".into())
            } else {
                Ok("T 「发布」".into())
            }
        }));
        let next = Utterance {
            speaker: Some("A".into()),
            text: "嗯嗯嗯。我们先忽略这一句专门用来超过分片长度阈值的背景说明内容。接下来正式讨论下周的版本发布计划。".into(),
            pointing: vec![],
        };
        let reply = propose_with(&scripted, &Graph::default(), &[], &next, Guidance::default(), None, &sound::Glossary::default(), &[]).unwrap();
        let recorded = calls.lock().unwrap();
        assert_eq!(recorded.len(), 2, "filler piece must be skipped cleanly: {recorded:?}");
        assert!(recorded.iter().all(|p| !p.contains("新的一句：A：嗯嗯嗯。")), "filler piece must not wake model");
        assert_eq!(reply.ops, "T 「发布」", "no stray `-` lines in joined ops");
    }

    #[test]
    fn edit_if_same_disambiguates_group_created_concurrently() {
        let scripted = Provider::Scripted(Arc::new(|_| Ok("-".into())));
        let (_, said_rx) = channel();
        let (ready_tx, ready_rx) = channel();
        let (drained_tx, _drained) = channel();
        let (updates_tx, _updates) = channel();
        let session = Session::start(Backend::Ready(scripted), None, said_rx, ready_tx, drained_tx, updates_tx);
        ready_rx.recv_timeout(Duration::from_secs(5)).unwrap();

        let initial = session.edit(&parse_ops("N n1 P 「API」\nN n2 P 「Cache」\nN n3 P 「Queue」"));
        assert!(initial.groups.is_empty());
        let before = initial;

        // A concurrent edit adds a group with the same name containing an unrelated node `n3`.
        let concurrent = session.edit(&parse_ops("G 「Backend」 n3"));
        assert_eq!(concurrent.groups.len(), 1);
        assert_eq!(concurrent.groups[0].label, "Backend");

        // `n1` and `n2` were unchanged, so `edit_if_same` proceeds, and must pick a fresh group name.
        let after = session
            .edit_if_same(&["n1".into(), "n2".into()], &before, &parse_ops("G 「Backend」 n1 n2"))
            .expect("edit_if_same should succeed when targeted nodes are unchanged");
        assert_eq!(after.groups.len(), 2);
        let names: Vec<&str> = after.groups.iter().map(|g| g.label.as_str()).collect();
        assert_eq!(names, vec!["Backend", "Backend 2"]);
        let n3_group = after.nodes.iter().find(|n| n.id == "n3").unwrap().group.clone();
        let n1_group = after.nodes.iter().find(|n| n.id == "n1").unwrap().group.clone();
        let n2_group = after.nodes.iter().find(|n| n.id == "n2").unwrap().group.clone();
        assert!(n3_group.is_some() && n1_group.is_some() && n1_group == n2_group);
        assert_ne!(n3_group, n1_group);
    }

    #[test]
    fn backchannel_only_turn_skips_calling_provider() {
        let calls = Arc::new(Mutex::new(0usize));
        let seen = calls.clone();
        let scripted = Provider::Scripted(Arc::new(move |_| {
            *seen.lock().unwrap() += 1;
            Ok("-".into())
        }));
        let (said, said_rx) = channel();
        let (ready_tx, ready_rx) = channel();
        let (drained_tx, _drained) = channel();
        let (updates_tx, updates) = channel();
        let session = Session::start(Backend::Ready(scripted), None, said_rx, ready_tx, drained_tx, updates_tx);
        ready_rx.recv_timeout(Duration::from_secs(5)).unwrap();
        let current = session.meeting();
        said.send(Said {
            id: Some("l1".into()),
            line: Utterance { speaker: None, text: "嗯嗯嗯，对的对的。".into(), pointing: vec![] },
            ended: Instant::now(),
            asr_ms: Some(120),
            meeting: current,
            renames: session.renames_seen(),
            span: Some((0.0, 1.0)),
        }).unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            match updates.recv_timeout(Duration::from_millis(200)) {
                Ok(Update::Drawn { llm_ms, ops, .. }) => {
                    assert_eq!(llm_ms, 0);
                    assert!(ops.is_empty());
                    assert_eq!(*calls.lock().unwrap(), 0, "backchannel-only turn must never wake or invoke the model");
                    return;
                }
                Ok(_) => continue,
                Err(_) => continue,
            }
        }
        panic!("timed out waiting for skipped backchannel Update::Drawn");
    }

    #[test]
    fn local_requests_keep_static_context_in_system_prefix_and_set_repeat_penalty() {
        let (base, asked) = serve_recording(r#"{"choices":[{"message":{"content":"-"}}],"usage":{"prompt_tokens":10,"completion_tokens":1}}"#);
        let provider = Provider::Local { base };
        let mut g = Graph::default();
        g.apply(&parse_ops("T 「登录」\nL 「登录」 「鉴权」"));
        let mut glossary = sound::Glossary::parse("OpenAI; API = A P I");
        glossary.pack = scene::Choices::default().hints(scene::Scene::Engineering);
        glossary.people.push(people::Person { id: "p1".into(), name: "张伟".into(), aliases: vec![people::Alias { text: "老张".into(), misheard: false }], ..Default::default() });
        let line = Utterance { speaker: None, text: "把健全圈起来".into(), pointing: vec![] };
        propose_with(&provider, &g, &[], &line, Guidance::default(), None, &glossary, &[]).unwrap();
        let body: Value = serde_json::from_str(&asked.lock().unwrap()[0]).unwrap();
        assert_eq!(body["repeat_penalty"], json!(1.08));
        assert_eq!(body["repeat_last_n"], json!(64));
        let sys = body["messages"][0]["content"].as_str().unwrap();
        let user = body["messages"].as_array().unwrap().last().unwrap()["content"].as_str().unwrap();
        assert!(sys.contains("术语表，名字照这样写：OpenAI、API"), "glossary must sit in cached system prefix: {sys}");
        assert!(sys.contains("张伟"), "people roster must sit in cached system prefix: {sys}");
        assert!(sys.contains("研发脑暴"), "scene guide must sit in cached system prefix: {sys}");
        assert!(!user.contains("术语表"), "static glossary must not repeat in user turn: {user}");
        assert!(user.contains("「健全」可能是板上的「鉴权」"), "dynamic board hint stays in user turn: {user}");
    }

    #[test]
    fn prepare_prompt_exits_immediately_when_paused() {
        let pause = Pause::default();
        pause.set(true);
        let (tx, rx) = channel();
        let started = Instant::now();
        prepare_prompt("http://127.0.0.1:1", false, &pause, &tx);
        assert!(started.elapsed() < Duration::from_millis(200));
        assert!(rx.try_recv().is_err());
    }

    /// A model holding `held` with `backend` chosen, and what it reports.
    fn model_with(held: Held, backend: Backend) -> (Model, Receiver<Update>) {
        let (updates, heard) = std::sync::mpsc::channel();
        let base = held.as_ref().map(|(_, base, _)| base.clone());
        let model = Model {
            server: Arc::new(Mutex::new(held)),
            backend: Arc::new(Mutex::new(backend)),
            local_base: Arc::new(Mutex::new(base)),
            pause: Arc::new(Pause::default()),
            busy: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
            updates,
            starter: Arc::new(Mutex::new(Some(thread::current().id()))),
            failed: Arc::new(Mutex::new(None)),
            start_asked: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            start_failed: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            prefer_english: Arc::new(std::sync::atomic::AtomicBool::new(false)),
        };
        (model, heard)
    }

    #[test]
    fn a_model_that_failed_to_come_up_is_not_started_again_for_a_while() {
        let failed: StartFailure = Some((PathBuf::from("a.gguf"), Instant::now(), "llama-server exited during startup (exit code 1)".into()));
        let now = Instant::now();
        assert_eq!(start_paused(&failed, std::path::Path::new("a.gguf"), now).as_deref(), Some("llama-server exited during startup (exit code 1)"));
        // Another model is started at once, and this one again once the pause is over.
        assert_eq!(start_paused(&failed, std::path::Path::new("b.gguf"), now), None);
        assert_eq!(start_paused(&failed, std::path::Path::new("a.gguf"), now + START_AGAIN_AFTER), None);
        assert_eq!(start_paused(&None, std::path::Path::new("a.gguf"), now), None);
    }

    #[test]
    fn a_free_port_is_never_one_another_program_holds() {
        // As a file server held 18765 on a tester's computer, and the model's server could not start there.
        let held = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let taken = held.local_addr().unwrap().port();
        // Whether it is still free a moment later is not asked: another program may take it meanwhile, which
        // start_child answers by trying another (the_local_model_starts_on_a_free_port_and_again_on_another_if_it_was_taken).
        for _ in 0..50 {
            assert_ne!(free_port().unwrap(), taken);
        }
    }

    #[test]
    fn a_taken_port_is_told_from_the_servers_log() {
        assert!(port_taken("0.00.428.820 E srv         start: couldn't bind HTTP server socket, hostname: 127.0.0.1, port: 18765"));
        assert!(port_taken("bind: Address already in use"));
        assert!(!port_taken("E ggml_metal_init: error: failed to initialize the Metal library"));
        assert!(!port_taken("llama_model_load: error loading model"));
    }

    /// Ends once it has been asked whether it has `after` times.
    struct EndsAfter(u32);

    impl Ended for EndsAfter {
        fn ended(&mut self) -> Result<Option<String>> {
            Ok(if self.0 == 0 { Some("exit code 1".into()) } else { self.0 -= 1; None })
        }
    }

    #[test]
    fn a_health_answer_from_another_program_does_not_count() {
        // Something already listening answers the health check, while the server started for it ends, having failed to bind.
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/health", listener.local_addr().unwrap());
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let mut stream = stream;
                let mut buf = [0; 1024];
                let _ = std::io::Read::read(&mut stream, &mut buf);
                let _ = std::io::Write::write_all(&mut stream, b"HTTP/1.1 200 OK\r\nContent-Length: 15\r\nConnection: close\r\n\r\n{\"status\":\"ok\"}");
            }
        });
        let error = wait_until_up(&url, &mut EndsAfter(1)).unwrap_err();
        assert!(error.is::<NotUp>(), "{error:#}");
        // Ours still running after the answer: up.
        wait_until_up(&url, &mut EndsAfter(5)).unwrap();
    }

    /// A stand-in llama-server that serves its health on the port it is given, with python3's file server, after first
    /// failing once to bind as llama.cpp does when the port was taken; every start's port is noted in `starts` beside it.
    #[cfg(all(unix, not(feature = "embedded")))]
    fn serving_server(name: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("alcyo-agent-port-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("www")).unwrap();
        std::fs::write(dir.join("www/health"), "{\"status\":\"ok\"}").unwrap();
        let script = r#"#!/bin/sh
case "$*" in *--list-devices*) exit 0;; esac
dir=$(dirname "$0")
port=
prev=
for a in "$@"; do [ "$prev" = --port ] && port=$a; prev=$a; done
echo "$port" >> "$dir/starts"
if [ ! -e "$dir/bound-once" ]; then
  touch "$dir/bound-once"
  echo "0.00.428.820 E srv         start: couldn't bind HTTP server socket, hostname: 127.0.0.1, port: $port" >&2
  exit 1
fi
exec python3 -m http.server "$port" --bind 127.0.0.1 --directory "$dir/www"
"#;
        let path = dir.join(LLAMA_SERVER);
        std::fs::write(&path, script).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        dir
    }

    #[cfg(all(unix, not(feature = "embedded")))]
    #[test]
    fn the_local_model_starts_on_a_free_port_and_again_on_another_if_it_was_taken() {
        let binaries = serving_server("board");
        let server = LocalServer { binaries: binaries.clone(), model: PathBuf::from("m.gguf"), shaders: None };
        let (running, base) = start_llama(&server).unwrap();
        let starts = std::fs::read_to_string(binaries.join("starts")).unwrap();
        let ports: Vec<&str> = starts.lines().collect();
        assert_eq!(ports.len(), 2, "taken once, then another: {starts}");
        assert_ne!(ports[0], ports[1]);
        assert_eq!(base, format!("http://127.0.0.1:{}", ports[1]));
        assert!(http(&base).get(&format!("{base}/health")).call().is_ok());
        // Started again, as after it ended or a switch: another free port, still answering.
        let (again, base_again) = start_llama(&server).unwrap();
        assert!(http(&base_again).get(&format!("{base_again}/health")).call().is_ok());
        for running in [running, again] {
            let Running::Child(mut child) = running;
            let _ = child.kill();
            let _ = child.wait();
        }
        let _ = std::fs::remove_dir_all(&binaries);
    }

    #[cfg(all(unix, not(feature = "embedded")))]
    #[test]
    fn the_image_model_has_a_free_port_of_its_own() {
        let binaries = serving_server("vision");
        std::fs::write(binaries.join("bound-once"), "").unwrap();
        let board = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let vision = vision::VisionServer::start(&binaries, std::path::Path::new("m.gguf"), std::path::Path::new("p.gguf"), None).unwrap();
        let port: u16 = std::fs::read_to_string(binaries.join("starts")).unwrap().trim().parse().unwrap();
        assert_ne!(port, board.local_addr().unwrap().port());
        assert!(http(&format!("http://127.0.0.1:{port}/health")).get(&format!("http://127.0.0.1:{port}/health")).call().is_ok());
        drop(vision);
        let _ = std::fs::remove_dir_all(&binaries);
    }

    /// A stand-in llama-server that lists a Metal device and, like llama.cpp b11954 on macOS 15, exits at once saying
    /// its shaders did not compile; every start is noted in `starts` beside it, with its device and whether bfloat
    /// was off.
    #[cfg(all(unix, not(feature = "embedded")))]
    fn refusing_server() -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("alcyo-agent-metal-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let script = r#"#!/bin/sh
case "$*" in *--list-devices*) printf 'Available devices:\n  MTL0: Apple M4 (12124 MiB, 12123 MiB free)\n'; exit 0;; esac
device=none
prev=
for a in "$@"; do [ "$prev" = --device ] && device=$a; prev=$a; done
echo "$device ${GGML_METAL_BF16_DISABLE:-on}" >> "$(dirname "$0")/starts"
echo "E ggml_metal_library_compile_all: failed to build 'unary' library: Error Domain=MTLLibraryErrorDomain Code=3" >&2
echo "E ggml_metal_init: error: failed to initialize the Metal library" >&2
exit 1
"#;
        let path = dir.join(LLAMA_SERVER);
        std::fs::write(&path, script).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        dir
    }

    #[cfg(all(unix, not(feature = "embedded")))]
    #[test]
    fn a_server_whose_metal_shaders_fail_starts_once_more_without_bfloat_then_on_the_cpu_then_rests() {
        let dir = refusing_server();
        let backend = Backend::ManagedLocal(Arc::new(LocalServer { binaries: dir.clone(), model: dir.join("m.gguf"), shaders: None }));
        let (model, _heard) = model_with(None, backend);
        let first = model.provider().err().expect("it cannot start");
        assert!(first.chain().any(|c| c.is::<NotUp>()), "{first:#}");
        let starts = std::fs::read_to_string(dir.join("starts")).unwrap();
        assert_eq!(starts.lines().collect::<Vec<_>>(), ["MTL0 on", "MTL0 1", "none on"]);
        // Every line asked meanwhile hears why, without the model being loaded again.
        let again = model.provider().err().expect("still failed");
        assert_eq!(format!("{again:#}"), format!("{first:#}"));
        assert_eq!(std::fs::read_to_string(dir.join("starts")).unwrap(), starts);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    fn sleeping_server(model: &str) -> (Held, u32) {
        let child = Command::new("sleep").arg("30").spawn().expect("sleep");
        let pid = child.id();
        (Some((Running::Child(child), "http://127.0.0.1:1".to_string(), PathBuf::from(model))), pid)
    }

    #[cfg(unix)]
    fn alive(pid: u32) -> bool {
        Command::new("kill").args(["-0", &pid.to_string()]).status().is_ok_and(|s| s.success())
    }

    fn local(model: &str) -> Backend {
        Backend::ManagedLocal(Arc::new(LocalServer { binaries: "bin".into(), model: model.into(), shaders: None }))
    }

    #[cfg(unix)]
    #[test]
    fn leaving_the_local_model_stops_its_server_at_once() {
        // The same model still wanted: kept.
        let (held, pid) = sleeping_server("a.gguf");
        let (model, heard) = model_with(held, local("a.gguf"));
        model.release_unwanted();
        assert!(model.server.lock().unwrap().is_some() && alive(pid));

        // A remote model, no model, or another local one: stopped, and its address forgotten.
        for backend in [Backend::Ready(Provider::remote("https://x", "k", "m", "")), Backend::NoModel, local("b.gguf")] {
            let (held, pid) = sleeping_server("a.gguf");
            let (model, _) = model_with(held, backend);
            model.release_unwanted();
            assert!(model.server.lock().unwrap().is_none());
            assert!(model.local_base.lock().unwrap().is_none());
            assert!(!alive(pid), "the server's process is gone");
        }
        assert!(heard.try_recv().is_err(), "a clean stop reports nothing");
    }

    #[cfg(unix)]
    #[test]
    fn a_memory_warning_leaves_a_model_with_work_under_way_alone() {
        let (held, pid) = sleeping_server("a.gguf");
        let (model, _) = model_with(held, local("a.gguf"));
        // A line, or a summary, is being asked: the model stays.
        let asking = model.busy();
        let summary = model.busy();
        assert!(!model.shed_if_idle());
        drop(asking);
        assert!(!model.shed_if_idle(), "the summary still is");
        assert!(alive(pid) && model.server.lock().unwrap().is_some());
        // Nothing under way: it goes, and gives its memory back.
        drop(summary);
        assert!(model.shed_if_idle());
        assert!(!alive(pid));
        assert!(model.local_base.lock().unwrap().is_none());
        assert!(!model.shed_if_idle(), "nothing left to stop");
    }

    #[cfg(unix)]
    #[test]
    fn a_server_that_ended_by_itself_is_let_go_and_started_again() {
        let child = Command::new("true").spawn().expect("true");
        let held = Some((Running::Child(child), "http://127.0.0.1:1".to_string(), PathBuf::from("a.gguf")));
        let (model, heard) = model_with(held, local("a.gguf"));
        thread::sleep(Duration::from_millis(200));
        // Its start fails here (there is no server program), but only after the dead one was let go and Loading said.
        let _ = model.provider();
        assert!(model.server.lock().unwrap().is_none(), "the ended server is not kept as if it were up");
        let heard: Vec<Update> = heard.try_iter().collect();
        let loading = heard.iter().position(|u| matches!(u, Update::Loading)).expect("the start was tried again");
        // The window is told it failed, so it does not go on saying the model is loading.
        assert!(heard[loading..].iter().any(|u| matches!(u, Update::StartFailed(_))), "the failed start is said");
    }

    /// Seen at 3a00047: Retry on a model that did not start only forgot the failure; nothing started until a line,
    /// and the window said In use. Now it is started at once, on the session's thread alone, and how it went is said.
    #[test]
    fn retry_starts_the_model_now_on_the_sessions_thread_and_says_how_it_went() {
        let (model, heard) = model_with(None, local("a.gguf"));
        *model.failed.lock().unwrap() = Some((PathBuf::from("a.gguf"), Instant::now(), "llama-server exited during startup".into()));
        model.start_if_asked();
        assert!(heard.try_iter().next().is_none(), "not asked: nothing is started");
        model.forget_start_failure();
        model.start_asked.store(true, Ordering::SeqCst);
        // Another thread does not start it (the desktop's server dies with the thread that started it), nor take the ask.
        let other = model.clone();
        thread::spawn(move || other.start_if_asked()).join().unwrap();
        assert!(heard.try_iter().next().is_none());
        assert!(model.start_asked.load(Ordering::SeqCst));
        // The session's thread does, once: Loading, and (no server program here) that it did not start.
        model.start_if_asked();
        let said: Vec<Update> = heard.try_iter().collect();
        let loading = said.iter().position(|u| matches!(u, Update::Loading)).expect("started again");
        assert!(said[loading..].iter().any(|u| matches!(u, Update::StartFailed(_))), "the failed start is said");
        assert!(!said.iter().any(|u| matches!(u, Update::Ready)), "not said to be up");
        assert!(model.start_failed.load(Ordering::SeqCst), "the session's thread then looks for Retry while it waits");
        model.start_if_asked();
        assert!(heard.try_iter().next().is_none(), "asked once, started once");
    }

    #[test]
    fn a_line_the_local_model_was_not_there_for_is_asked_again() {
        let (model, _) = model_with(None, Backend::Ready(Provider::Local { base: "http://127.0.0.1:1".into() }));
        // Stopped under the request, then refused while it restarts, then answered.
        let failures = ["model answered 503: the server is shutting down", "model request failed: http://127.0.0.1:18765/v1/chat/completions: Connection Failed: Connect error: Connection refused (os error 61)"];
        let mut asked = 0;
        let (provider, result) = model.ask(
            || true,
            |_| {
                asked += 1;
                failures.get(asked - 1).map_or(Ok("drawn"), |e| Err(anyhow!("{e}")))
            },
        );
        assert!(provider.is_ok());
        assert_eq!(result.unwrap(), "drawn");
        assert_eq!(asked, 3);

        // A model that answered badly is not asked again, nor one that keeps not answering past the retries.
        let mut asked = 0;
        let (_, result) = model.ask(
            || true,
            |_| -> Result<()> {
                asked += 1;
                Err(anyhow!("model answered 400: bad grammar"))
            },
        );
        assert!(result.is_err() && asked == 1);
        let mut asked = 0;
        let (_, result) = model.ask(
            || true,
            |_| -> Result<()> {
                asked += 1;
                Err(anyhow!("Connection refused"))
            },
        );
        assert!(result.is_err());
        assert_eq!(asked, 1 + UNAVAILABLE_RETRIES as usize);

        // Not asked again for a meeting that was left meanwhile.
        let mut asked = 0;
        let _ = model.ask(
            || false,
            |_| -> Result<()> {
                asked += 1;
                Err(anyhow!("Connection refused"))
            },
        );
        assert_eq!(asked, 1);
    }

    #[test]
    fn failures_that_mean_the_model_was_not_there_are_told_apart() {
        assert!(unavailable("model request failed: http://127.0.0.1:18765/v1/chat/completions: Connection Failed: Connect error: Connection refused (os error 61)"));
        assert!(unavailable("model answered 503: {\"error\":{\"message\":\"the server is shutting down\"}}"));
        assert!(unavailable("the local model is still stopping"));
        assert!(unavailable("model request failed: http://127.0.0.1:18765/v1/chat/completions: Network Error: Unexpected EOF"));
        assert!(!unavailable("model answered 400: bad request"));
        assert!(!unavailable("the model's reply is not JSON"));
    }

    #[cfg(unix)]
    #[test]
    fn a_restart_stops_the_old_model_before_the_new_one_is_chosen() {
        let child = Command::new("sleep").arg("30").spawn().expect("sleep");
        let pid = child.id();
        let local = |model: &str| Backend::ManagedLocal(Arc::new(LocalServer { binaries: "bin".into(), model: model.into(), shaders: None }));
        let switcher = Switcher {
            server: Arc::new(Mutex::new(Some((Running::Child(child), "http://127.0.0.1:1".into(), PathBuf::from("a.gguf"))))),
            backend: Arc::new(Mutex::new(local("a.gguf"))),
            local_base: Arc::new(Mutex::new(Some("http://127.0.0.1:1".into()))),
        };
        switcher.switch(local("b.gguf")).unwrap();
        assert!(switcher.server.lock().unwrap().is_none());
        assert!(switcher.local_base.lock().unwrap().is_none());
        assert!(matches!(&*switcher.backend.lock().unwrap(), Backend::ManagedLocal(l) if l.model == std::path::Path::new("b.gguf")));
        assert!(!Command::new("kill").args(["-0", &pid.to_string()]).status().unwrap().success());
    }

    #[test]
    fn a_new_model_waits_for_memory_the_old_one_gave_back() {
        assert!(freed_enough(Some(3_800_000_000), Some(4_000_000_000)));
        assert!(!freed_enough(Some(3_800_000_000), Some(1_000_000_000)), "the old model's memory is still taken");
        assert!(freed_enough(None, Some(1)), "a remote model needs none");
        assert!(freed_enough(Some(1 << 40), None), "unknown off the iPad");
    }

    #[test]
    fn lines_wait_while_the_model_is_held_back() {
        let pause = Arc::new(Pause::default());
        pause.set(true);
        let (done, finished) = std::sync::mpsc::channel();
        let waiting = pause.clone();
        thread::spawn(move || {
            waiting.wait();
            let _ = done.send(());
        });
        assert!(finished.recv_timeout(Duration::from_millis(200)).is_err(), "held back in the background");
        pause.set(false);
        assert!(finished.recv_timeout(Duration::from_secs(5)).is_ok(), "let go in the foreground");
    }

    #[test]
    fn a_model_too_large_for_the_ipad_is_refused_with_the_numbers() {
        let model = 2_497_281_120;
        assert!(fits_in_memory(model, None).is_ok(), "unknown off the iPad");
        assert!(fits_in_memory(model, Some(5_000_000_000)).is_ok());
        let error = fits_in_memory(model, Some(3_000_000_000)).unwrap_err().to_string();
        assert!(error.contains("3.8 GB") && error.contains("3.0 GB"), "{error}");
    }

    #[test]
    fn the_prompt_reports_how_far_it_has_got() {
        assert_eq!(prompt_progress(r#"data: {"choices":[],"prompt_progress":{"total":2151,"cache":0,"processed":1118,"time_ms":1}}"#), Some((1118, 2151)));
        assert_eq!(prompt_progress(r#"data: {"choices":[{"delta":{"content":"N"}}]}"#), None);
        assert_eq!(prompt_progress("data: [DONE]"), None);
        assert_eq!(prompt_progress(""), None);
    }

    #[test]
    fn urls_and_thinking_are_normalized() {
        assert_eq!(chat_url("https://x.com/v1/"), "https://x.com/v1/chat/completions");
        assert_eq!(chat_url(" https://x.com/v1/chat/completions "), "https://x.com/v1/chat/completions");
        assert_eq!(strip_thinking("<think>嗯</think>\nE 「甲」 -> 「乙」"), "E 「甲」 -> 「乙」");
        assert_eq!(strip_thinking(" T 「甲」 "), "T 「甲」");
    }

    struct Harness {
        session: Session,
        said: Sender<Said>,
        updates: Receiver<Update>,
        drained: Receiver<()>,
    }

    /// The most a stand-in server reads of a request's head, and of its body: what tests send is far less.
    const HEAD_MOST: usize = 64 << 10;
    const BODY_MOST: usize = 4 << 20;

    /// One request read whole: its path, and its body as long as its Content-Length says and no longer, however its
    /// bytes arrive. A stand-in reads it before answering: closing a socket with some of a request unread resets it,
    /// and the client then fails reading a reply it already has (macOS 26 CI: ureq's reset socket, EINVAL). None for
    /// one cut short (its head or body unfinished when the connection ended) or larger than [`HEAD_MOST`] or
    /// [`BODY_MOST`]: nothing made up in place of what never came, and the connection is let go unanswered.
    fn read_request(reader: &mut impl std::io::BufRead) -> Option<(String, Vec<u8>)> {
        let (mut length, mut path, mut head) = (0, String::new(), 0);
        loop {
            let mut line = String::new();
            let n = reader.read_line(&mut line).ok()?;
            head += n;
            if n == 0 || !line.ends_with('\n') || head > HEAD_MOST {
                return None;
            }
            if line == "\r\n" {
                break;
            }
            if path.is_empty() {
                path = line.split_whitespace().nth(1).unwrap_or_default().to_string();
            }
            if let Some(n) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                length = n.trim().parse().ok()?;
            }
        }
        if length > BODY_MOST {
            return None;
        }
        let mut body = vec![0_u8; length];
        std::io::Read::read_exact(reader, &mut body).ok()?;
        Some((path, body))
    }

    /// A server that answers every request with this status, type and body, once it has read the request whole.
    fn serve(status: &'static str, kind: &'static str, body: &'static str) -> String {
        use std::io::{BufReader, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                if read_request(&mut BufReader::new(stream.try_clone().unwrap())).is_none() {
                    continue;
                }
                let mut stream = stream;
                let _ = write!(stream, "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
            }
        });
        base
    }

    /// A server that answers every request with `body` and keeps each request's body, read whole.
    fn serve_recording(body: &'static str) -> (String, Arc<Mutex<Vec<String>>>) {
        use std::io::{BufReader, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let asked = Arc::new(Mutex::new(vec![]));
        let keep = asked.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let Some((_, request)) = read_request(&mut BufReader::new(stream.try_clone().unwrap())) else { continue };
                keep.lock().unwrap().push(String::from_utf8_lossy(&request).to_string());
                let mut stream = stream;
                let _ = write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
            }
        });
        (base, asked)
    }

    /// A request read by a stand-in server comes whole and no further, its head and body cut anywhere: a byte at a
    /// time, or a few, or all at once; what follows it is left unread. One cut short, or too large, is none at all:
    /// never its body made up to the length it said.
    #[test]
    fn a_stand_in_reads_a_request_whole_however_it_arrives() {
        struct Trickle<'a>(&'a [u8], usize);
        impl std::io::Read for Trickle<'_> {
            fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
                let n = self.1.min(buf.len()).min(self.0.len());
                buf[..n].copy_from_slice(&self.0[..n]);
                self.0 = &self.0[n..];
                Ok(n)
            }
        }
        let body = r#"{"messages":[{"role":"user","content":"板书 board"}]}"#;
        let wire = format!("POST /v1/chat/completions HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\ncontent-length: {}\r\n\r\n{body}NEXT", body.len());
        for step in [1, 2, 3, 7, 64, wire.len()] {
            let mut reader = std::io::BufReader::new(Trickle(wire.as_bytes(), step));
            let (path, read) = read_request(&mut reader).expect("whole");
            assert_eq!(path, "/v1/chat/completions", "{step} at a time");
            assert_eq!(read, body.as_bytes(), "{step} at a time: the body whole, by its length");
            let mut rest = String::new();
            std::io::Read::read_to_string(&mut reader, &mut rest).unwrap();
            assert_eq!(rest, "NEXT", "{step} at a time: nothing past it taken");
        }
        // Cut short anywhere: in the head line, before the blank line that ends the head, or in the body.
        let whole = &wire[..wire.len() - "NEXT".len()];
        let blank = whole.find("\r\n\r\n").unwrap();
        for cut in [10, blank + 2, blank + 4, whole.len() - 1] {
            for step in [1, 3, cut] {
                let read = read_request(&mut std::io::BufReader::new(Trickle(&whole.as_bytes()[..cut], step)));
                assert_eq!(read, None, "cut at {cut} of {}, {step} at a time", whole.len());
            }
        }
        // Too large: said, and never taken or made room for.
        let huge = format!("POST / HTTP/1.1\r\nContent-Length: {}\r\n\r\n", BODY_MOST + 1);
        assert_eq!(read_request(&mut std::io::BufReader::new(Trickle(huge.as_bytes(), 64))), None);
        let long_head = format!("POST / HTTP/1.1\r\nX: {}\r\n\r\n", "a".repeat(HEAD_MOST));
        assert_eq!(read_request(&mut std::io::BufReader::new(Trickle(long_head.as_bytes(), 4096))), None);
        let bad_length = "POST / HTTP/1.1\r\nContent-Length: many\r\n\r\n";
        assert_eq!(read_request(&mut std::io::BufReader::new(Trickle(bad_length.as_bytes(), 64))), None);
    }

    fn remote(base: String) -> Provider {
        Provider::remote(base, "sk-secret-123", "m", "")
    }

    /// A local server that draws a turn (a request with a grammar) at once and takes 30 seconds over anything else, as
    /// a long request on a laptop. Asked token by token, it writes one every 50 ms and notes when the connection was
    /// closed under it.
    fn serve_slow_rewrites() -> (String, Arc<std::sync::atomic::AtomicBool>) {
        use std::io::{BufReader, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let closed = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let noted = closed.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let noted = noted.clone();
                std::thread::spawn(move || {
                    // Its reading half kept open beside the stream written to, as before, until the answer ends.
                    let mut reader = BufReader::new(stream.try_clone().unwrap());
                    let Some((path, request)) = read_request(&mut reader) else { return };
                    let body: Value = serde_json::from_slice(&request).unwrap_or_default();
                    let mut stream = stream;
                    if path != "/v1/chat/completions" {
                        let _ = write!(stream, "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                    } else if body.get("grammar").is_some() {
                        let reply = r#"{"choices":[{"message":{"content":"T 「新会议」"},"finish_reason":"stop"}]}"#;
                        let _ = write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}", reply.len());
                    } else if body["stream"] == json!(true) {
                        let _ = write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n");
                        for _ in 0..600 {
                            let chunk = "data: {\"choices\":[{\"delta\":{\"content\":\"嗯\"},\"finish_reason\":null}]}\n\n";
                            if stream.write_all(chunk.as_bytes()).and_then(|()| stream.flush()).is_err() {
                                noted.store(true, Ordering::SeqCst);
                                return;
                            }
                            std::thread::sleep(Duration::from_millis(50));
                        }
                    } else {
                        std::thread::sleep(Duration::from_secs(30));
                        let reply = r#"{"choices":[{"message":{"content":"other"},"finish_reason":"stop"}]}"#;
                        let _ = write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}", reply.len());
                    }
                });
            }
        });
        (base, closed)
    }

    #[test]
    fn a_local_session_never_rewrites_the_board_and_a_remote_one_does() {
        let reply = r#"{"choices":[{"message":{"content":"T 发布\n  L 决定周五发布"},"finish_reason":"stop"}]}"#;
        for local in [true, false] {
            let (base, asked) = serve_recording(reply);
            let provider = if local { Provider::Local { base } } else { remote(base) };
            assert_eq!(consolidate::rewrites_boards(&provider), !local);
            let (said, said_rx) = channel();
            let (ready_tx, ready_rx) = channel();
            let (drained_tx, drained) = channel();
            let (updates_tx, updates) = channel();
            let session = Session::start(Backend::Ready(provider), None, said_rx, ready_tx, drained_tx, updates_tx);
            ready_rx.recv_timeout(Duration::from_secs(5)).unwrap();
            let h = Harness { session, said, updates, drained };
            let mut board = Graph::default();
            board.apply(&parse_ops("T 「发布」\nL n1 「发布计划」\nL n2 「灰度进度」\nL n3 「负责人」"));
            h.session.open(board, vec![Utterance { speaker: None, text: "最后决定周五发布".into(), pointing: vec![] }]);
            let current = h.session.meeting();
            assert!(h.session.wrap_up_now(), "an import still hears that it is done");
            let mut rewritten = false;
            loop {
                match h.updates.recv_timeout(Duration::from_secs(10)).unwrap() {
                    Update::Drawn { meeting, graph, .. } if meeting == current => rewritten |= graph.nodes.iter().any(|n| n.label == "决定周五发布"),
                    Update::WrappedUp { meeting } if meeting == current => break,
                    _ => {}
                }
            }
            assert_eq!(rewritten, !local, "local: {local}");
            assert_eq!(asked.lock().unwrap().is_empty(), local, "a local model is not even asked; local: {local}");
        }
    }

    #[test]
    fn an_abandoned_local_request_comes_back_as_one_reply_until_it_is_given_up() {
        let (base, closed) = serve_slow_rewrites();
        let provider = Provider::Local { base };
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let flag = stop.clone();
        let _abandon = abandon_when(move || flag.load(Ordering::SeqCst));
        let stopper = stop.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            stopper.store(true, Ordering::SeqCst);
        });
        let started = Instant::now();
        let error = provider.chat_reply(&[json!({ "role": "user", "content": "整理白板" })], 64).unwrap_err();
        assert!(format!("{error:#}").contains(ABANDONED), "{error:#}");
        assert!(started.elapsed() < Duration::from_secs(3));
        // The server notices the dropped connection on its next 50 ms poll; a slow runner may take longer than that.
        let waited = Instant::now();
        while !closed.load(Ordering::SeqCst) && waited.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(closed.load(Ordering::SeqCst), "the abandoned connection was closed");
        drop(_abandon);
        assert!(abandoning().is_none(), "the guard puts the thread back as it was");
    }

    #[test]
    fn a_streamed_local_reply_has_the_shape_of_one_in_one_piece() {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0_u8; 65536];
            let _ = stream.read(&mut request);
            let chunks = [
                r#"{"choices":[{"delta":{"reasoning_content":"想"},"finish_reason":null}]}"#,
                r#"{"choices":[{"delta":{"content":"T 发布\n"},"finish_reason":null}]}"#,
                r#"{"choices":[{"delta":{"content":"  L 周五"},"finish_reason":"length"}]}"#,
                r#"{"choices":[],"usage":{"prompt_tokens":12,"completion_tokens":5}}"#,
            ];
            let _ = write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n");
            for chunk in chunks {
                let _ = write!(stream, "data: {chunk}\n\n");
            }
            let _ = write!(stream, "data: [DONE]\n\n");
            // Closing with part of the request unread would reset the connection under the reply.
            let _ = stream.shutdown(std::net::Shutdown::Write);
            let _ = std::io::copy(&mut stream, &mut std::io::sink());
        });
        let _abandon = abandon_when(|| false);
        let reply = Provider::Local { base }.chat_reply(&[json!({ "role": "user", "content": "x" })], 64).unwrap();
        assert_eq!(message(&reply).unwrap(), "T 发布\n  L 周五");
        assert_eq!(reasoning(&reply), Some("想"));
        assert_eq!(reply["choices"][0]["finish_reason"], "length", "a cut-off answer is still seen as one");
        assert_eq!(reply["usage"]["completion_tokens"], 5);
    }

    #[test]
    fn a_local_answer_held_to_a_grammar_keeps_its_protection_against_looping() {
        let (base, asked) = serve_recording(r#"{"choices":[{"message":{"content":"T 议题"},"finish_reason":"stop"}]}"#);
        let provider = Provider::Local { base };
        provider.chat_reply_thinking(&[json!({ "role": "user", "content": "x" })], 64, "high", false, Some("root ::= \"T \" [^\\n]{1,10}")).unwrap();
        provider.chat_reply_thinking(&[json!({ "role": "user", "content": "x" })], 64, "high", false, None).unwrap();
        for request in asked.lock().unwrap().iter() {
            let body: Value = serde_json::from_str(request).unwrap();
            assert_eq!((body["repeat_penalty"].as_f64(), body["repeat_last_n"].as_u64()), (Some(LOCAL_REPEAT_PENALTY), Some(u64::from(LOCAL_REPEAT_LAST_N))), "{request}");
        }
        let held: Value = serde_json::from_str(&asked.lock().unwrap()[0]).unwrap();
        assert!(held.get("grammar").is_some() && held["temperature"] == json!(0));
    }

    #[test]
    fn the_end_of_a_run_waits_out_a_rewrite_between_two_lines() {
        let (drained_tx, drained) = channel();
        let working = Working(Arc::new(std::sync::atomic::AtomicUsize::new(1)));
        let busy = working.0.clone();
        std::thread::spawn(move || {
            drained_tx.send(()).unwrap();
            // A rewrite after that line, longer than the quiet that would otherwise end the run.
            std::thread::sleep(Duration::from_millis(400));
            busy.store(0, Ordering::SeqCst);
            drained_tx.send(()).unwrap();
            std::thread::sleep(Duration::from_millis(400));
        });
        let started = Instant::now();
        assert_eq!(wait_until_drained(&drained, &working, Duration::from_secs(2), Duration::from_millis(100)), 2, "the line after the rewrite is counted");
        assert!(started.elapsed() >= Duration::from_millis(450));
    }

    /// The rewrite ends partway into a spell of quiet and its line comes in the next (CI 155044118395 and macOS 26
    /// 155112423619, left 1 right 2): that spell began while the model worked, so it is not the end. Each spell is the
    /// session's own channel and the model's own count; only where the rewrite ends and the line comes is set, at the
    /// spell's edges, rather than left to sleeps (150 and 80 ms against a 100 ms quiet, which a busy machine overran).
    #[test]
    fn a_line_sent_just_after_a_rewrite_ends_is_waited_for() {
        let (drained_tx, drained) = channel();
        let working = Working(Arc::new(std::sync::atomic::AtomicUsize::new(1)));
        let busy = working.0.clone();
        // The line drawn before the rewrite.
        drained_tx.send(()).unwrap();
        let mut spells = vec![];
        let done = drained_by(
            |wait| {
                spells.push((wait, busy.load(Ordering::SeqCst) > 0));
                match spells.len() {
                    // The rewrite ends inside the first spell of quiet, nothing drawn in it: it runs out.
                    2 => busy.store(0, Ordering::SeqCst),
                    // Its line is drawn in the next.
                    3 => drained_tx.send(()).unwrap(),
                    _ => {}
                }
                drained.recv_timeout(wait)
            },
            &working,
            Duration::from_secs(2),
            Duration::from_millis(100),
        );
        assert_eq!(done, 2, "the line after the rewrite is counted");
        let (first, quiet) = (Duration::from_secs(2), Duration::from_millis(100));
        assert_eq!(spells, [(first, true), (quiet, true), (quiet, false), (quiet, false)], "a spell the rewrite ended in is not the end; one quiet from start to end is");
    }

    /// The same through the session's own wait: lines drawn, the model idle, it ends after one spell of quiet.
    #[test]
    fn drawn_lines_are_counted_through_the_sessions_channel() {
        let (drained_tx, drained) = channel();
        let working = Working(Arc::new(std::sync::atomic::AtomicUsize::new(0)));
        drained_tx.send(()).unwrap();
        drained_tx.send(()).unwrap();
        assert_eq!(wait_until_drained(&drained, &working, Duration::from_secs(2), Duration::from_millis(100)), 2);
    }

    /// The model still working when the first, long wait runs out: what follows waits a quiet at a time, not the
    /// first again. The session gone ends it at once.
    #[test]
    fn the_first_wait_is_not_waited_twice() {
        let (drained_tx, drained) = channel::<()>();
        let working = Working(Arc::new(std::sync::atomic::AtomicUsize::new(1)));
        let busy = working.0.clone();
        let rewrite = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(1100));
            busy.store(0, Ordering::SeqCst);
        });
        let started = Instant::now();
        assert_eq!(wait_until_drained(&drained, &working, Duration::from_secs(1), Duration::from_millis(50)), 0);
        assert!(started.elapsed() < Duration::from_millis(1800), "{:?}", started.elapsed());
        rewrite.join().unwrap();
        drop(drained_tx);
        let started = Instant::now();
        assert_eq!(wait_until_drained(&drained, &working, Duration::from_secs(5), Duration::from_secs(5)), 0);
        assert!(started.elapsed() < Duration::from_secs(1));
    }

    #[test]
    fn a_reassignment_keeps_the_model_label_with_its_new_owner() {
        let mut board = Graph::default();
        board.apply(&parse_ops("T 「发布」\nL n1 「小李周四前提交报告」"));
        let proposed = "R n2 「小王周五提交报告」";
        // "还是" here means "rather": nothing stays, and the owner changes.
        assert_eq!(keep_action_details(proposed, "还是改成周五小王来做吧", &board), proposed);
        // Even when something is said to stay, a label naming someone said now and not on the board stands.
        assert_eq!(keep_action_details(proposed, "其他不变，改成周五小王来做", &board), proposed);
        assert_eq!(keep_action_details("R n2 「Lee submits the report Friday」", "Everything else unchanged, Lee takes it instead, Friday.", &{
            let mut g = Graph::default();
            g.apply(&parse_ops("T 「Release」\nL n1 「Kim submits the report by Thursday」"));
            g
        }), "R n2 「Lee submits the report Friday」");
        // Only the date changing: the rest of the action is kept word for word.
        let mut board = Graph::default();
        board.apply(&parse_ops("T 「对账」\nL n1 「小周周四前抽检50单」"));
        assert_eq!(keep_action_details("R n2 「小周周五上午抽检50单」", "小周还做，改到周五上午，抽检单数不变。", &board), "R n2 「小周周五上午抽检50单」");
        assert_eq!(keep_action_details("R n2 「周五上午」", "小周还做，改到周五上午，抽检单数不变。", &board), "R n2 「小周周五上午抽检50单」");
    }

    #[test]
    fn a_long_line_is_cut_at_sentence_ends_and_a_short_one_is_not() {
        assert_eq!(pieces("加一个支付服务。"), vec!["加一个支付服务。"]);
        let long = "首先用户在 App 里点下单，App 不直接打订单服务，而是先过 API 网关，网关这边做鉴权和限流。".repeat(4);
        let cut = pieces(&long);
        assert!(cut.len() > 1, "{cut:?}");
        assert!(cut.iter().all(|p| units(p) <= PIECE_UNITS), "{cut:?}");
        assert_eq!(cut.join("").chars().filter(|c| !c.is_whitespace()).collect::<String>(), long.chars().filter(|c| !c.is_whitespace()).collect::<String>());
        assert!(cut.iter().all(|p| p.ends_with('。')), "cut where sentences end: {cut:?}");
        // English, and a full stop inside a number is not an end.
        let en = "The mobile app talks to billing through the gateway at version 10.5 today. Billing writes to Postgres via a pooler. ".repeat(4);
        let cut = pieces(&en);
        assert!(cut.len() > 1 && cut.iter().all(|p| p.ends_with('.')), "{cut:?}");
        assert!(cut.iter().any(|p| p.contains("10.5")), "{cut:?}");
        // One sentence too long for a piece is cut at its commas.
        let run_on = format!("{}。", "订单服务调库存服务做预占，".repeat(12));
        assert!(pieces(&run_on).len() > 1);
        // Several sentences run together, as lines heard while the model was busy are, go about one at a time,
        // though the line is short; two sentences do not.
        let merged = "用户填手机号，后端发验证码。验证码校验通过就建账号。建完账号跳到引导页。引导页里选兴趣，兴趣交给推荐服务。";
        assert_eq!(pieces(merged), vec!["用户填手机号，后端发验证码。", "验证码校验通过就建账号。建完账号跳到引导页。", "引导页里选兴趣，兴趣交给推荐服务。"]);
        assert_eq!(pieces("先说注册。用户填手机号。").len(), 1);
    }

    #[test]
    fn each_piece_of_a_long_line_sees_the_board_the_pieces_before_it_drew() {
        let heard = Arc::new(Mutex::new(vec![]));
        let log = heard.clone();
        let provider = Provider::Scripted(Arc::new(move |said: &str| {
            log.lock().unwrap().push(said.to_string());
            let n = log.lock().unwrap().len();
            Ok(format!("N 「服务{n}」"))
        }));
        let line = Utterance { speaker: Some("A".into()), text: "我们有一个订单服务，它负责接收用户下单的请求并且做参数校验。".repeat(4), pointing: vec![] };
        let reply = propose_with(&provider, &Graph::default(), &[], &line, Guidance::default(), None, &sound::Glossary::default(), &[]).unwrap();
        let said = heard.lock().unwrap().clone();
        assert!(said.len() > 1, "said in pieces");
        assert!(said[1].contains("服务1"), "the second piece sees the first piece's node: {}", said[1]);
        let mut g = Graph::default();
        g.apply(&parse_ops(&reply.ops));
        assert_eq!(g.nodes.len(), said.len(), "every piece's ops come back: {}", reply.ops);
        // A remote model hears the line whole.
        let whole = remote("http://127.0.0.1:1".into());
        assert!(!whole.short_reply() && provider.short_reply() && Provider::Local { base: String::new() }.short_reply());
        // What was circled is not cut, so it happens once.
        heard.lock().unwrap().clear();
        let circled = Utterance { pointing: vec!["n1".into()], ..line };
        propose_with(&provider, &Graph::default(), &[], &circled, Guidance::default(), None, &sound::Glossary::default(), &[]).unwrap();
        assert_eq!(heard.lock().unwrap().len(), 1);
    }

    #[test]
    fn the_model_hears_the_glossary_and_the_labels_a_line_may_mean() {
        let seen = Arc::new(Mutex::new(String::new()));
        let heard = seen.clone();
        let provider = Provider::Scripted(Arc::new(move |said: &str| {
            *heard.lock().unwrap() = said.to_string();
            Ok(String::new())
        }));
        let mut g = Graph::default();
        g.apply(&alcyo_board::graph::parse_ops("T 「登录」\nL 「登录」 「鉴权」"));
        let line = Utterance { speaker: None, text: "把健全圈起来".into(), pointing: vec![] };
        propose_with(&provider, &g, &[], &line, Guidance::default(), None, &sound::Glossary::parse("OpenAI; API = A P I"), &[]).unwrap();
        let said = seen.lock().unwrap().clone();
        assert!(said.contains("术语表，名字照这样写：OpenAI、API"), "{said}");
        assert!(said.contains("「健全」可能是板上的「鉴权」"), "{said}");
        propose(&provider, &g, &[], &Utterance { speaker: None, text: "加一个支付服务".into(), pointing: vec![] }, Guidance::default(), None).unwrap();
        assert!(!seen.lock().unwrap().contains("术语表"), "nothing added without a glossary or a likely label");
    }

        #[test]
    fn an_unusable_reply_says_what_came_back() {
        let page = remote(serve("200 OK", "text/html", "<html>Bad gateway, try later</html>")).call(vec![json!({ "role": "user", "content": "hi" })], &Graph::default(), true, &[], 8);
        let e = format!("{:#}", page.unwrap_err());
        assert!(e.contains("not JSON") && e.contains("text/html") && e.contains("Bad gateway"), "{e}");

        let empty = remote(serve("200 OK", "application/json", r#"{"error":"overloaded"}"#)).call(vec![json!({ "role": "user", "content": "hi" })], &Graph::default(), true, &[], 8);
        let reply = empty.unwrap();
        let e = format!("{:#}", message(&reply).unwrap_err());
        assert!(e.contains("no message") && e.contains("overloaded"), "{e}");

        let refused = remote(serve("401 Unauthorized", "application/json", r#"{"error":"bad key sk-secret-123"}"#)).call(vec![json!({ "role": "user", "content": "hi" })], &Graph::default(), true, &[], 8);
        let e = format!("{:#}", refused.unwrap_err());
        assert!(e.contains("401") && !e.contains("sk-secret-123"), "the key never shows: {e}");

        let fine = remote(serve("200 OK", "application/json", r#"{"choices":[{"message":{"content":"T 「x」"}}]}"#)).call(vec![json!({ "role": "user", "content": "hi" })], &Graph::default(), true, &[], 8);
        assert_eq!(message(&fine.unwrap()).unwrap(), "T 「x」");
    }

        fn harness(reply: impl Fn(&str) -> Result<String> + Send + Sync + 'static) -> Harness {
        let (said, said_rx) = channel();
        let (ready_tx, ready_rx) = channel();
        let (drained_tx, drained) = channel();
        let (updates_tx, updates) = channel();
        let session = Session::start(Backend::Ready(Provider::Scripted(Arc::new(reply))), None, said_rx, ready_tx, drained_tx, updates_tx);
        ready_rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(matches!(updates.recv_timeout(Duration::from_secs(5)).unwrap(), Update::Ready));
        Harness { session, said, updates, drained }
    }

    impl Harness {
        fn say(&self, text: &str) {
            self.said.send(Said { id: None, line: Utterance { speaker: None, text: text.into(), pointing: vec![] }, ended: Instant::now(), asr_ms: None, meeting: self.session.meeting(), renames: 0, span: None }).unwrap();
        }

        fn wait(&self) {
            self.drained.recv_timeout(Duration::from_secs(5)).unwrap();
        }
    }

    #[test]
    fn an_import_receives_the_organized_board_before_completion() {
        let h = harness(|_| Ok("T 发布\n  L 决定周五发布".into()));
        let mut board = Graph::default();
        board.apply(&parse_ops("T 「发布」\nL n1 「发布计划」\nL n2 「灰度进度」\nL n3 「负责人」"));
        h.session.open(board, vec![Utterance { speaker: None, text: "最后决定周五发布".into(), pointing: vec![] }]);
        let current = h.session.meeting();
        assert!(h.session.wrap_up_now());
        let Update::Drawn { meeting, graph, .. } = h.updates.recv_timeout(Duration::from_secs(5)).unwrap() else { panic!("expected a final drawing") };
        assert_eq!(meeting, current);
        assert!(graph.nodes.iter().any(|n| n.label == "决定周五发布"));
        assert!(matches!(h.updates.recv_timeout(Duration::from_secs(5)).unwrap(), Update::WrappedUp { meeting } if meeting == current));
    }

    #[test]
    fn a_remote_model_is_offered_the_tools_and_its_calls_draw_the_line() {
        let (base, asked) = serve_recording(
            r#"{"choices":[{"message":{"content":"","tool_calls":[{"id":"c1","type":"function","function":{"name":"link","arguments":"{\"from\":\"甲\",\"to\":\"乙\",\"label\":\"调用\"}"}}]}}],"usage":{"prompt_tokens":10,"completion_tokens":5}}"#,
        );
        let (said, said_rx) = channel();
        let (ready_tx, ready_rx) = channel();
        let (drained_tx, drained) = channel();
        let (updates_tx, updates) = channel();
        let session = Session::start(Backend::Ready(remote(base)), None, said_rx, ready_tx, drained_tx, updates_tx);
        ready_rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(matches!(updates.recv_timeout(Duration::from_secs(5)).unwrap(), Update::Ready));
        let h = Harness { session, said, updates, drained };
        h.say("甲调用乙");
        h.wait();
        let Update::Drawn { graph, ops, .. } = h.updates.recv_timeout(Duration::from_secs(5)).unwrap() else { panic!("expected a drawing") };
        assert_eq!((graph.nodes.len(), graph.edges.len()), (2, 1));
        assert_eq!(ops, "E 「甲」 -> 「乙」 : 「调用」", "the call comes back as the command it stands for");
        let body: Value = serde_json::from_str(&asked.lock().unwrap()[0]).unwrap();
        assert!(body["tools"].as_array().is_some_and(|t| t.iter().any(|t| t["function"]["name"] == "link")), "offered the tools");
        assert!(body.get("grammar").is_none(), "no grammar for a remote model");
    }

    fn edit_request(h: &Harness, board: Graph, scope: alcyo_board::trace::Scope) -> redraw::Redraw {
        let u = |who: &str, text: &str| Utterance { speaker: Some(who.into()), text: text.into(), pointing: vec![] };
        redraw::Redraw {
            meeting: h.session.meeting(),
            edit: 7,
            page: 0,
            on_screen: true,
            change: alcyo_board::trace::Change::Words,
            scope,
            board,
            traced: alcyo_board::trace::Traced { nodes: vec!["n2".into()], edges: vec![], confident: true },
            before: vec![u("E", "删掉选项一")],
            after: vec![u("E", "先留着选项一")],
            context: vec![],
            history: vec![],
        }
    }

    #[test]
    fn an_edits_redraw_draws_on_the_board_and_says_so() {
        let h = harness(|said| Ok(if said.contains("只改这几项") { "R n2 「先留着选项一」\nD n3".into() } else { "-".into() }));
        let mut board = Graph::default();
        board.apply(&parse_ops("T 「两个选项」\nL 「两个选项」 「删掉选项一」\nL 「两个选项」 「选项二」"));
        h.session.set_graph(board.clone());
        h.session.redraw(edit_request(&h, board, alcyo_board::trace::Scope::Items));
        let Update::Redrawn { edit, graph, scope, .. } = h.updates.recv_timeout(Duration::from_secs(5)).unwrap() else { panic!("expected a redraw") };
        assert_eq!((edit, scope), (7, "items"));
        assert_eq!(graph.nodes.iter().map(|n| n.label.as_str()).collect::<Vec<_>>(), vec!["两个选项", "先留着选项一", "选项二"], "n3 was not its to delete");
        assert_eq!(h.session.board(), graph, "the session draws on from the redrawn board");
    }

    #[test]
    fn a_redraw_for_a_meeting_since_closed_is_dropped_and_a_failure_is_told() {
        let h = harness(|_| bail!("the service is down"));
        let req = edit_request(&h, Graph::default(), alcyo_board::trace::Scope::Items);
        h.session.redraw(req.clone());
        let Update::RedrawFailed { edit, message, .. } = h.updates.recv_timeout(Duration::from_secs(5)).unwrap() else { panic!("expected a failure") };
        assert_eq!(edit, 7);
        assert!(message.contains("down"), "{message}");
        h.session.open(Graph::default(), vec![]);
        h.session.redraw(req);
        assert!(h.updates.recv_timeout(Duration::from_millis(500)).is_err(), "another meeting is open now");
    }

    #[test]
    fn a_reply_draws_on_the_board_and_joins_the_context() {
        let h = harness(|_| Ok("E 「甲」 -> 「乙」".into()));
        h.say("甲调乙");
        h.wait();
        let Update::Drawn { graph, lines, .. } = h.updates.recv_timeout(Duration::from_secs(5)).unwrap() else { panic!("expected a drawing") };
        assert_eq!(graph.nodes.len(), 2);
        assert_eq!(lines[0].text, "甲调乙");
        assert_eq!(h.session.board().nodes.len(), 2);
        assert_eq!(h.session.history.lock().unwrap().len(), 1);
    }

    /// The old app's #60: a reply that arrives after switching meetings wrote into the new one.
    #[test]
    fn a_late_reply_never_reaches_the_next_meeting() {
        let (release_tx, release) = channel::<()>();
        let (started_tx, started) = channel::<()>();
        let release = Mutex::new(release);
        let h = harness(move |_| {
            started_tx.send(()).unwrap();
            release.lock().unwrap().recv_timeout(Duration::from_secs(5)).map_err(|e| anyhow!("{e}"))?;
            Ok("E 「旧会议」 -> 「不该出现」".into())
        });
        h.say("上一场会说的话");
        started.recv_timeout(Duration::from_secs(5)).unwrap();
        h.session.open(Graph::default(), vec![]);
        release_tx.send(()).unwrap();
        h.wait();
        assert!(h.session.board().nodes.is_empty(), "the old reply reached the new board");
        assert!(h.session.history.lock().unwrap().is_empty(), "the old line reached the new context");
        assert!(matches!(h.updates.recv_timeout(Duration::from_millis(100)), Err(RecvTimeoutError::Timeout)), "the UI heard about it");
    }

    #[test]
    fn a_late_failure_stays_silent_too() {
        let (release_tx, release) = channel::<()>();
        let (started_tx, started) = channel::<()>();
        let release = Mutex::new(release);
        let h = harness(move |_| {
            started_tx.send(()).unwrap();
            let _ = release.lock().unwrap().recv_timeout(Duration::from_secs(5));
            Err(anyhow!("late failure"))
        });
        h.say("上一场");
        started.recv_timeout(Duration::from_secs(5)).unwrap();
        h.session.open(Graph::default(), vec![]);
        release_tx.send(()).unwrap();
        h.wait();
        assert!(matches!(h.updates.recv_timeout(Duration::from_millis(100)), Err(RecvTimeoutError::Timeout)));
        assert!(h.session.history.lock().unwrap().is_empty());
    }

    /// Lines that queued while the model was busy (or held back, or failing) go to it as a few batches, in order,
    /// each batch's result naming exactly its own lines (TestFlight 0.36.0).
    #[test]
    fn queued_lines_are_drawn_in_batches_in_order_each_result_naming_its_lines() {
        let (release_tx, release) = channel::<()>();
        let (started_tx, started) = channel::<()>();
        let release = Mutex::new(release);
        let asked = Arc::new(Mutex::new(vec![]));
        let log = asked.clone();
        let h = harness(move |said| {
            log.lock().unwrap().push(said.to_string());
            // Only the new line counts: the earlier ones are in every prompt after it.
            if said.rsplit("新的一句：").next().is_some_and(|new| new.contains("第一句")) {
                started_tx.send(()).unwrap();
                release.lock().unwrap().recv_timeout(Duration::from_secs(5)).map_err(|e| anyhow!("{e}"))?;
            }
            Ok("-".into())
        });
        let line = |i: usize, who: &str, text: String| Said { id: Some(format!("l{i}")), line: Utterance { speaker: Some(who.into()), text, pointing: vec![] }, ended: Instant::now(), asr_ms: None, meeting: h.session.meeting(), renames: 0, span: None };
        h.said.send(line(0, "A", "第一句：阅览室要预约".into())).unwrap();
        started.recv_timeout(Duration::from_secs(5)).unwrap();
        // Twenty lines queue behind it, two speakers taking turns.
        let queued: Vec<String> = (1..=20).map(|i| format!("第{i}条：阅览室最多十八人，打印机只有一台，要提前预约")).collect();
        for (i, text) in queued.iter().enumerate() {
            h.said.send(line(i + 1, if i % 2 == 0 { "B" } else { "C" }, text.clone())).unwrap();
        }
        thread::sleep(Duration::from_millis(100));
        release_tx.send(()).unwrap();
        let (mut ids, mut texts) = (vec![], vec![]);
        while ids.len() < 21 {
            match h.updates.recv_timeout(Duration::from_secs(5)).unwrap() {
                Update::Drawn { ids: got, lines, .. } => {
                    assert_eq!(got.len(), lines.len(), "a result names each of its lines");
                    ids.extend(got.into_iter().flatten());
                    texts.extend(lines.into_iter().map(|l| (l.speaker.unwrap_or_default(), l.text)));
                }
                _ => {}
            }
        }
        let want: Vec<String> = (0..=20).map(|i| format!("l{i}")).collect();
        assert_eq!(ids, want, "every line once, in the order said");
        assert_eq!(texts[1], ("B".to_string(), queued[0].clone()));
        assert_eq!(texts[2], ("C".to_string(), queued[1].clone()));
        let asked = asked.lock().unwrap();
        let requests = asked.len() - 1;
        assert!((2..=6).contains(&requests), "twenty queued lines in {requests} requests");
        // Each request carries its turns with who said them, in order.
        let later: String = asked[1..].join("\n");
        let mut from = 0;
        for (i, text) in queued.iter().enumerate() {
            let who = if i % 2 == 0 { "B" } else { "C" };
            let at = later[from..].find(&format!("{who}：{text}")).unwrap_or_else(|| panic!("line {i} asked, after the one before"));
            from += at;
        }
    }

    #[test]
    fn a_batch_that_fails_marks_only_its_own_lines() {
        let (release_tx, release) = channel::<()>();
        let (started_tx, started) = channel::<()>();
        let release = Mutex::new(release);
        let h = harness(move |said| {
            if said.rsplit("新的一句：").next().is_some_and(|new| new.contains("先说")) {
                started_tx.send(()).unwrap();
                release.lock().unwrap().recv_timeout(Duration::from_secs(5)).map_err(|e| anyhow!("{e}"))?;
                return Ok("-".into());
            }
            bail!("the service is down")
        });
        let line = |i: usize, text: &str| Said { id: Some(format!("l{i}")), line: Utterance { speaker: None, text: text.into(), pointing: vec![] }, ended: Instant::now(), asr_ms: None, meeting: h.session.meeting(), renames: 0, span: None };
        h.said.send(line(0, "先说这个")).unwrap();
        started.recv_timeout(Duration::from_secs(5)).unwrap();
        h.said.send(line(1, "网关超时")).unwrap();
        h.said.send(line(2, "日志要留")).unwrap();
        thread::sleep(Duration::from_millis(100));
        release_tx.send(()).unwrap();
        let Update::Drawn { ids, .. } = h.updates.recv_timeout(Duration::from_secs(5)).unwrap() else { panic!("the first is drawn") };
        assert_eq!(ids, vec![Some("l0".to_string())]);
        let Update::Failed { ids, lines, .. } = h.updates.recv_timeout(Duration::from_secs(5)).unwrap() else { panic!("the batch failed") };
        assert_eq!(ids, vec![Some("l1".to_string()), Some("l2".to_string())], "one request for both, both not drawn");
        assert_eq!(lines.len(), 2);
    }

    /// A turn held for its speaker when another meeting opens (2026-12-18): the next meeting's first line, heard live
    /// from the same speaker at once (its recording starts over, so the gap reads as none), was joined to the held turn,
    /// and the whole of it dropped as the old meeting's. Each turn handed on is of one meeting, the new meeting's first
    /// line in exactly one, and the old line on its own, for the loop to drop, never reaching the new meeting.
    #[test]
    fn a_turn_held_for_a_closed_meeting_never_takes_the_next_meeting_s_lines() {
        let piece = |meeting: u64, who: &str, text: &str, span: (f64, f64)| Said {
            id: None,
            line: Utterance { speaker: Some(who.into()), text: text.into(), pointing: vec![] },
            ended: Instant::now(),
            asr_ms: Some(80),
            meeting,
            renames: 0,
            span: Some(span),
        };
        let mut assembler: turns::Assembler<Said> = turns::Assembler::default();
        let mut out: Vec<turns::Ready<Said>> = vec![];
        out.extend(assembler.push(piece(1, "B", "旧会还没说完的话", (610.0, 612.0))));
        assert!(out.is_empty() && assembler.holding(), "held for its speaker");
        out.extend(assembler.push(piece(2, "B", "新会议的第一句话", (0.2, 1.6))));
        out.extend(assembler.push(piece(2, "C", "对", (1.7, 1.9))));
        out.extend(assembler.flush());
        for r in &out {
            let meetings: std::collections::BTreeSet<u64> = r.pieces.iter().map(|p| p.meeting).collect();
            assert_eq!(meetings.len(), 1, "one meeting a turn: {:?}", r.pieces.iter().map(|p| (p.meeting, p.line.text.as_str())).collect::<Vec<_>>());
        }
        let first = out.iter().filter(|r| r.pieces.iter().any(|p| p.line.text == "新会议的第一句话")).collect::<Vec<_>>();
        assert_eq!(first.len(), 1, "the new meeting's first line, once");
        assert_eq!(first[0].turn.as_ref().map(|t| t.text.as_str()), Some("新会议的第一句话"));
        let old = out.iter().filter(|r| r.pieces.iter().any(|p| p.meeting == 1)).collect::<Vec<_>>();
        assert_eq!(old.len(), 1);
        assert_eq!(old[0].pieces.len(), 1, "the old line alone");
    }

    /// A turn held from the old meeting does not shorten the new meeting's wait: its hold starts when the old one goes.
    #[test]
    fn a_new_meeting_s_turn_is_held_from_its_own_start() {
        let (start, now) = (Instant::now(), Instant::now() + Duration::from_secs(14));
        assert_eq!(hold_began(Some(start), true, false, now), Some(start), "the same turn, held on");
        assert_eq!(hold_began(Some(start), true, true, now), Some(now), "the old meeting's turn went: held from now");
        assert_eq!(hold_began(None, true, false, now), Some(now));
        assert_eq!(hold_began(Some(start), false, true, now), None);
    }

    /// A batch's board, what was said, hint, names and pages are read for its own meeting, or not at all once another
    /// has opened, the new meeting's hint left for it.
    #[test]
    fn a_batch_is_asked_with_its_own_meeting_s_material_or_none() {
        let meeting = AtomicU64::new(1);
        let mut board = Graph::default();
        board.apply(&parse_ops("T 「旧会的板」"));
        let graph = Mutex::new(board);
        let history = Mutex::new(vec![Utterance { speaker: None, text: "旧会说过的话".into(), pointing: vec![] }]);
        let hint = Mutex::new(Some("旧会的提示".to_string()));
        let (glossary, references) = (Mutex::new(sound::Glossary::default()), Mutex::new(vec![(1, "旧会的页".to_string())]));
        let asked = asked_for(1, &meeting, &graph, &history, &hint, &glossary, &references).expect("its own meeting");
        assert_eq!((asked.seen.nodes[0].label.as_str(), asked.recent[0].text.as_str(), asked.note.as_deref(), asked.cited[0].1.as_str()), ("旧会的板", "旧会说过的话", Some("旧会的提示"), "旧会的页"));
        // Another meeting opens, as Session::open does it, and leaves a hint: nothing is read, the hint stays.
        {
            let mut board = graph.lock().unwrap();
            meeting.fetch_add(1, Ordering::SeqCst);
            *board = Graph::default();
            *history.lock().unwrap() = vec![];
        }
        *hint.lock().unwrap() = Some("新会的提示".into());
        assert!(asked_for(1, &meeting, &graph, &history, &hint, &glossary, &references).is_none());
        assert_eq!(hint.lock().unwrap().as_deref(), Some("新会的提示"));
    }

    /// A batch of the old meeting waiting for the model's turn (held here, as a tidy or redraw holds it) while another
    /// meeting opens asks nothing; the new meeting's first line is asked once, with its own hint. Whether the loop had
    /// taken the line before the meeting opened or not, the outcome is the same.
    #[test]
    fn a_batch_waiting_for_the_turn_sends_nothing_of_a_meeting_opened_meanwhile() {
        let seen = Arc::new(Mutex::new(vec![]));
        let log = seen.clone();
        let h = harness(move |said| {
            log.lock().unwrap().push(said.to_string());
            Ok("-".into())
        });
        let gate = h.session.turn.clone();
        let held = gate.lock().unwrap();
        h.say("旧会的话");
        let mut board = Graph::default();
        board.apply(&parse_ops("T 「新会的板」"));
        h.session.open(board, vec![Utterance { speaker: None, text: "新会说过的话".into(), pointing: vec![] }]);
        h.session.set_hint("新会的提示".into());
        drop(held);
        h.wait();
        assert!(seen.lock().unwrap().is_empty(), "nothing asked for the old meeting's line");
        assert_eq!(h.session.hint.lock().unwrap().as_deref(), Some("新会的提示"), "the new meeting's hint is still there");
        h.say("新会的第一句");
        h.wait();
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 1);
        assert!(seen[0].contains("新会的第一句") && !seen[0].contains("旧会的话"), "{}", seen[0]);
        assert_eq!(*h.session.hint.lock().unwrap(), None, "the hint went with the new meeting's line");
    }

    #[test]
    fn lines_queued_for_an_old_meeting_are_dropped() {
        let seen = Arc::new(Mutex::new(vec![]));
        let log = seen.clone();
        let h = harness(move |said| {
            log.lock().unwrap().push(said.to_string());
            Ok("-".into())
        });
        let stale = h.session.meeting();
        h.session.open(Graph::default(), vec![]);
        h.said.send(Said { id: None, line: Utterance { speaker: None, text: "排队的旧话".into(), pointing: vec![] }, ended: Instant::now(), asr_ms: None, meeting: stale, renames: 0, span: None }).unwrap();
        h.wait();
        h.say("新会议的话");
        h.wait();
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 1);
        assert!(seen[0].contains("新会议的话") && !seen[0].contains("排队的旧话"));
    }

    #[test]
    fn what_is_drawn_remembers_who_said_it_under_their_latest_name() {
        let (entered_tx, entered) = channel();
        let (release, release_rx) = channel::<()>();
        let release_rx = Mutex::new(release_rx);
        let h = harness(move |_| {
            entered_tx.send(()).unwrap();
            release_rx.lock().unwrap().recv().unwrap();
            Ok("N n1 「网关」".into())
        });
        let line = |renames| Said { id: None, line: Utterance { speaker: Some("B".into()), text: "网关".into(), pointing: vec![] }, ended: Instant::now(), asr_ms: None, meeting: h.session.meeting(), renames, span: None };
        h.said.send(line(0)).unwrap();
        entered.recv_timeout(Duration::from_secs(5)).unwrap();
        // Renamed while the model is answering, with the name then given to someone else's next line.
        h.session.rename_speaker("B", "李工");
        h.session.rename_speaker("C", "B");
        h.said.send(Said { id: None, line: Utterance { speaker: Some("B".into()), text: "日志".into(), pointing: vec![] }, ..line(h.session.renames_seen()) }).unwrap();
        release.send(()).unwrap();
        h.wait();
        let Update::Drawn { graph, lines, .. } = h.updates.recv_timeout(Duration::from_secs(5)).unwrap() else { panic!("not drawn") };
        assert_eq!(lines[0].speaker.as_deref(), Some("李工"));
        assert_eq!(alcyo_board::speakers::by_of_node(&graph.nodes[0]), Some("李工"));
        release.send(()).unwrap();
        h.wait();
        let Update::Drawn { lines, .. } = h.updates.recv_timeout(Duration::from_secs(5)).unwrap() else { panic!("not drawn") };
        assert_eq!(lines[0].speaker.as_deref(), Some("B"), "the name now belongs to the next speaker");
    }

    #[test]
    fn a_speakers_pieces_reach_the_board_as_one_turn() {
        let asked = Arc::new(Mutex::new(Vec::<String>::new()));
        let seen = asked.clone();
        let h = harness(move |said| {
            seen.lock().unwrap().push(said.to_string());
            Ok("-".into())
        });
        let heard = |who: &str, text: &str, from: f64, to: f64| Said {
            id: None,
            line: Utterance { speaker: Some(who.into()), text: text.into(), pointing: vec![] },
            ended: Instant::now(),
            asr_ms: Some(100),
            meeting: h.session.meeting(),
            renames: 0,
            span: Some((from, to)),
        };
        h.said.send(heard("C", "对，而且你现在设计的产品。", 0.0, 2.0)).unwrap();
        h.said.send(heard("A", "对啊", 2.1, 2.4)).unwrap();
        h.said.send(heard("C", "主要推出的是它有照相的功能。", 2.5, 5.0)).unwrap();
        // Held until the speaker has been quiet a while, then drawn once.
        h.wait();
        let asked = asked.lock().unwrap();
        assert_eq!(asked.len(), 1, "{asked:?}");
        assert!(asked[0].contains("新的一句：C：对，而且你现在设计的产品。主要推出的是它有照相的功能。"), "{}", asked[0]);
        assert_eq!(h.session.history.lock().unwrap().len(), 3, "every piece is in the discussion, the aside too");
    }

    #[test]
    fn a_mark_made_during_a_request_survives_its_reply() {
        let (release_tx, release) = channel::<()>();
        let (started_tx, started) = channel::<()>();
        let release = Mutex::new(release);
        let h = harness(move |_| {
            started_tx.send(()).unwrap();
            release.lock().unwrap().recv_timeout(Duration::from_secs(5)).map_err(|e| anyhow!("{e}"))?;
            Ok("T 「新话题」".into())
        });
        let mut board = Graph::default();
        board.apply(&parse_ops("T 「旧话题」"));
        let id = board.nodes[0].id.clone();
        h.session.open(board, vec![]);
        h.say("再加一个话题");
        started.recv_timeout(Duration::from_secs(5)).unwrap();
        h.session.toggle_mark(&id, "星标");
        release_tx.send(()).unwrap();
        h.wait();
        let board = h.session.board();
        assert_eq!(board.nodes.len(), 2);
        assert_eq!(board.nodes[0].marks, ["星标"]);
    }

    #[test]
    fn with_no_model_the_user_is_told_and_a_line_fails_visibly() {
        let (said, said_rx) = channel();
        let (ready_tx, ready_rx) = channel();
        let (drained_tx, drained) = channel();
        let (updates_tx, updates) = channel();
        let session = Session::start(Backend::NoModel, None, said_rx, ready_tx, drained_tx, updates_tx);
        ready_rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(matches!(updates.recv_timeout(Duration::from_secs(5)).unwrap(), Update::NoModel));
        said.send(Said { id: None, line: Utterance { speaker: None, text: "这句没有模型".into(), pointing: vec![] }, ended: Instant::now(), asr_ms: None, meeting: session.meeting(), renames: 0, span: None }).unwrap();
        drained.recv_timeout(Duration::from_secs(5)).unwrap();
        let Update::Failed { lines, message, .. } = updates.recv_timeout(Duration::from_secs(5)).unwrap() else { panic!("expected a failure") };
        assert_eq!(lines[0].text, "这句没有模型");
        assert!(no_model(&message), "the window can tell this from a model that failed: {message}");
        session.set_backend(Backend::Ready(Provider::Scripted(Arc::new(|_| Ok("T 「现在有了」".into())))));
        said.send(Said { id: None, line: Utterance { speaker: None, text: "再试".into(), pointing: vec![] }, ended: Instant::now(), asr_ms: None, meeting: session.meeting(), renames: 0, span: None }).unwrap();
        drained.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(session.board().nodes.len(), 1, "a model added later takes effect");
    }

    #[test]
    fn a_failed_request_reports_its_lines_and_keeps_the_board() {
        let h = harness(|_| Err(anyhow!("offline")));
        h.say("这句没画上");
        h.wait();
        let Update::Failed { lines, message, .. } = h.updates.recv_timeout(Duration::from_secs(5)).unwrap() else { panic!("expected a failure") };
        assert_eq!(lines[0].text, "这句没画上");
        assert!(message.contains("offline"));
        assert!(!no_model(&message), "a model that failed is not a missing one");
        assert!(h.session.board().nodes.is_empty());
    }
}

/// The board model's server inside the app, as the iPad runs it, started, stopped and restarted under a session with
/// lines on their way: built with `--features embedded`, ALCYO_LLAMA_LIB_DIR naming a build of the fork, and
/// ALCYO_TEST_MODEL a small chat model (MiniCPM5-1B was used), as
///
///   ALCYO_LLAMA_LIB_DIR=… ALCYO_TEST_MODEL=… cargo test -p alcyo-agent --features embedded -- --ignored --test-threads 1 embedded
///
/// One at a time: they share the server's port and its globals.
#[cfg(all(test, feature = "embedded"))]
mod embedded {
    use super::*;
    use std::sync::mpsc::channel;

    struct Meeting {
        session: Session,
        said: Sender<Said>,
        updates: Receiver<Update>,
    }

    fn model_file() -> PathBuf {
        PathBuf::from(std::env::var("ALCYO_TEST_MODEL").expect("ALCYO_TEST_MODEL names a small chat model"))
    }

    fn local(model: PathBuf) -> Backend {
        Backend::ManagedLocal(Arc::new(LocalServer { binaries: "unused".into(), model, shaders: None }))
    }

    fn meeting() -> Meeting {
        let (said, said_rx) = channel();
        let (ready_tx, ready_rx) = channel();
        let (drained_tx, _drained) = channel();
        let (updates_tx, updates) = channel();
        let session = Session::start(local(model_file()), None, said_rx, ready_tx, drained_tx, updates_tx);
        ready_rx.recv_timeout(Duration::from_secs(300)).expect("the model came up");
        let m = Meeting { session, said, updates };
        m.until(Duration::from_secs(60), |u| matches!(u, Update::Ready)).expect("ready");
        m
    }

    impl Drop for Meeting {
        /// The server stopped before the next test starts one: the session's thread lets go of it only later.
        fn drop(&mut self) {
            self.session.model().release_now("shutdown");
        }
    }

    impl Meeting {
        fn say(&self, text: &str) {
            let line = Utterance { speaker: None, text: text.into(), pointing: vec![] };
            self.said.send(Said { id: None, line, ended: Instant::now(), asr_ms: None, meeting: self.session.meeting(), renames: 0, span: None }).unwrap();
        }

        /// Updates until one `wanted` matches, failing on a failed line or a stop given up on.
        fn until(&self, limit: Duration, wanted: impl Fn(&Update) -> bool) -> Result<Update> {
            let started = Instant::now();
            while let Some(left) = limit.checked_sub(started.elapsed()) {
                let Ok(update) = self.updates.recv_timeout(left) else { break };
                match &update {
                    Update::Failed { message, .. } => bail!("a line failed: {message}"),
                    Update::SlowToStop => bail!("a stop was given up on"),
                    Update::Broken(message) => bail!("broken: {message}"),
                    _ if wanted(&update) => return Ok(update),
                    _ => {}
                }
            }
            bail!("nothing wanted within {limit:?}")
        }

        fn drawn(&self) -> Result<Vec<String>> {
            match self.until(Duration::from_secs(300), |u| matches!(u, Update::Drawn { .. }))? {
                Update::Drawn { lines, .. } => Ok(lines.into_iter().map(|l| l.text).collect()),
                _ => unreachable!(),
            }
        }
    }

    /// Long enough that the model is still reading it when it is stopped.
    fn long_line(n: usize) -> String {
        format!("第{n}项：我们把客户端、服务端、标准输入输出协议、HTTP 流式传输、进程间通信、工具调用、渐进式披露和上下文缺失这些问题都过一遍，然后决定下周先做哪一个，谁负责，什么时候交付。")
    }

    /// Longer still, so a fast model is surely still at it a second and a half later.
    fn very_long_line(n: usize) -> String {
        (0..6).map(|_| long_line(n)).collect()
    }

    #[test]
    #[ignore = "needs the embedded server's libraries and a model"]
    fn embedded_background_while_drawing_keeps_the_line() {
        let m = meeting();
        m.say(&very_long_line(1));
        thread::sleep(Duration::from_millis(1500));
        let stopping = Instant::now();
        m.session.pause_local();
        thread::sleep(Duration::from_secs(2));
        assert!(m.session.local_model_up().is_ok_and(|up| up.is_none()), "stopped in the background");
        assert!(stopping.elapsed() < Duration::from_secs(5));
        m.session.resume_local();
        let drawn = m.drawn().expect("drawn once back");
        assert_eq!(drawn, vec![very_long_line(1)]);
    }

    #[test]
    #[ignore = "needs the embedded server's libraries and a model"]
    fn embedded_memory_warning_with_work_under_way_keeps_the_model() {
        let m = meeting();
        m.say(&very_long_line(2));
        thread::sleep(Duration::from_millis(1500));
        m.session.shed_local("low on memory".into());
        let drawn = m.drawn().expect("drawn, not stopped");
        assert_eq!(drawn, vec![very_long_line(2)]);
        assert!(m.session.local_model_up().is_ok_and(|up| up.is_some()), "still up");
        // Idle now: a memory warning stops it, and the next line starts it again.
        m.session.shed_local("low on memory".into());
        let said = m.updates.recv_timeout(Duration::from_secs(10)).expect("told");
        assert!(matches!(said, Update::Broken(ref n) if n == "low on memory"));
        m.say(&long_line(3));
        assert_eq!(m.drawn().expect("drawn after a restart"), vec![long_line(3)]);
    }

    #[test]
    #[ignore = "needs the embedded server's libraries and a model"]
    fn embedded_switch_while_drawing_is_quick_and_keeps_the_line() {
        let m = meeting();
        // Another model file: the same model under another name, so it must be stopped and started anew.
        let other = std::env::temp_dir().join("alcyo-embedded-test-other.gguf");
        if !other.is_file() {
            std::fs::copy(model_file(), &other).unwrap();
        }
        m.say(&very_long_line(4));
        thread::sleep(Duration::from_millis(1500));
        let switching = Instant::now();
        m.session.switcher().switch(local(other.clone())).expect("switched");
        assert!(switching.elapsed() < Duration::from_secs(10), "the switch waited {:?}", switching.elapsed());
        assert_eq!(m.drawn().expect("drawn by the new model"), vec![very_long_line(4)]);
        assert_eq!(m.session.local_model_up(), Ok(Some(other)));
    }

    #[test]
    #[ignore = "needs the embedded server's libraries and a model"]
    fn embedded_stop_while_loading_then_lines_are_drawn() {
        let m = meeting();
        m.session.shed_local("low on memory".into());
        m.updates.recv_timeout(Duration::from_secs(10)).expect("stopped");
        // A line starts the model; the background comes while it loads.
        m.say(&long_line(5));
        m.until(Duration::from_secs(10), |u| matches!(u, Update::Loading)).expect("loading");
        m.session.pause_local();
        thread::sleep(Duration::from_secs(1));
        m.session.resume_local();
        assert_eq!(m.drawn().expect("drawn"), vec![long_line(5)]);
    }

    #[test]
    #[ignore = "needs the embedded server's libraries and a model"]
    fn embedded_summary_waits_for_the_model_rather_than_failing() {
        let m = meeting();
        m.session.shed_local("low on memory".into());
        m.updates.recv_timeout(Duration::from_secs(10)).expect("stopped");
        // A summary asked while the model is down starts it, and is answered.
        let model = m.session.model();
        let _busy = model.busy();
        let (_, reply) = model.ask(|| true, |provider| provider.chat(&[json!({ "role": "user", "content": "用一句话总结：我们决定下周交付。" })], 64));
        assert!(!reply.expect("answered").is_empty());
    }
}
