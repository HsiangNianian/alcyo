//! The record behind replay: what changed each time the board changed, ported from src/engine/steps.ts.
//! Steps are written into meeting files, so the format must stay readable by the older app.

use crate::graph::{Annotation, Edge, Graph, Group, Node};
use crate::hand::Rub;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(bound(deserialize = "T: Deserialize<'de>"))]
pub struct Part<T> {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub set: Vec<T>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub del: Vec<String>,
    /// The full new order, when removing and appending cannot reproduce it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub order: Option<Vec<String>>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Diff {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nodes: Option<Part<Node>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edges: Option<Part<Edge>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub groups: Option<Part<Group>>,
    #[serde(rename = "nextNode", default, skip_serializing_if = "Option::is_none")]
    pub next_node: Option<u32>,
    #[serde(rename = "nextGroup", default, skip_serializing_if = "Option::is_none")]
    pub next_group: Option<u32>,
    /// Kept as written: only imported pages carry it, and those are not edited here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub underlay: Option<Value>,
    /// What was drawn or rubbed out by hand. An older app does not know it and replays without it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub annotations: Option<Strokes>,
}

/// How the hand annotations changed. They have no ids: a stroke is known by its place in the list.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Strokes {
    /// Places in the list before, taken away: by the eraser, or with the clip they were on.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub del: Vec<usize>,
    /// Drawn after the others, at the end of the list.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub add: Vec<Annotation>,
    /// The whole list, when taking away and adding at the end cannot say it: an undone erase, strokes let go
    /// of what they were anchored to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub all: Option<Vec<Annotation>>,
    /// The eraser's pass that took strokes away, so a replay rubs them out as they were.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rub: Option<Rub>,
}

fn diff_strokes(a: &[Annotation], b: &[Annotation]) -> Option<Strokes> {
    if a == b {
        return None;
    }
    // Those kept stay in order at the front, and what is new follows them.
    let mut kept = 0;
    let mut del = vec![];
    for (i, x) in a.iter().enumerate() {
        if b.get(kept) == Some(x) {
            kept += 1;
        } else {
            del.push(i);
        }
    }
    let add = b[kept..].to_vec();
    if !del.is_empty() && !add.is_empty() {
        return Some(Strokes { all: Some(b.to_vec()), ..Strokes::default() });
    }
    Some(Strokes { del, add, ..Strokes::default() })
}

fn patch_strokes(a: Vec<Annotation>, s: &Strokes) -> Vec<Annotation> {
    if let Some(all) = &s.all {
        return all.clone();
    }
    let mut out: Vec<Annotation> = a.into_iter().enumerate().filter(|(i, _)| !s.del.contains(i)).map(|(_, x)| x).collect();
    out.extend(s.add.iter().cloned());
    out
}

fn edge_key(e: &Edge) -> String {
    format!("{}>{}", e.from, e.to)
}

fn diff_part<T: Clone + PartialEq>(a: &[T], b: &[T], key: impl Fn(&T) -> String) -> Option<Part<T>> {
    let set: Vec<T> = b.iter().filter(|x| a.iter().find(|o| key(o) == key(x)) != Some(*x)).cloned().collect();
    let del: Vec<String> = a.iter().map(&key).filter(|k| !b.iter().any(|x| &key(x) == k)).collect();
    let real: Vec<String> = b.iter().map(&key).collect();
    let kept = a.iter().map(&key).filter(|k| real.contains(k));
    let added = real.iter().filter(|k| !a.iter().any(|x| &key(x) == *k)).cloned();
    let guess: Vec<String> = kept.chain(added).collect();
    let order = (guess != real).then_some(real);
    (!set.is_empty() || !del.is_empty() || order.is_some()).then_some(Part { set, del, order })
}

fn patch_part<T: Clone>(a: &[T], part: Option<&Part<T>>, key: impl Fn(&T) -> String) -> Vec<T> {
    let Some(part) = part else { return a.to_vec() };
    let mut rows: Vec<(String, T)> = a.iter().filter(|x| !part.del.contains(&key(x))).map(|x| (key(x), x.clone())).collect();
    for x in &part.set {
        match rows.iter_mut().find(|(k, _)| *k == key(x)) {
            Some(row) => row.1 = x.clone(),
            None => rows.push((key(x), x.clone())),
        }
    }
    match &part.order {
        Some(order) => order.iter().filter_map(|k| rows.iter().find(|(o, _)| o == k).map(|(_, x)| x.clone())).collect(),
        None => rows.into_iter().map(|(_, x)| x).collect(),
    }
}

/// What differs between two boards; `None` if nothing does.
pub fn diff(a: &Graph, b: &Graph) -> Option<Diff> {
    let d = Diff {
        nodes: diff_part(&a.nodes, &b.nodes, |n: &Node| n.id.clone()),
        edges: diff_part(&a.edges, &b.edges, edge_key),
        groups: diff_part(&a.groups, &b.groups, |g: &Group| g.id.clone()),
        next_node: (a.next_node != b.next_node).then_some(b.next_node),
        next_group: (a.next_group != b.next_group).then_some(b.next_group),
        // An explicit null takes a page away, as the older app's record does.
        underlay: (a.extra.get("underlay") != b.extra.get("underlay")).then(|| b.extra.get("underlay").cloned().unwrap_or(Value::Null)),
        annotations: if a.extra.get("annotations") == b.extra.get("annotations") { None } else { diff_strokes(&a.annotations(), &b.annotations()) },
    };
    (d != Diff::default()).then_some(d)
}

pub fn patch(g: &Graph, d: &Diff) -> Graph {
    let mut out = g.clone();
    out.nodes = patch_part(&g.nodes, d.nodes.as_ref(), |n: &Node| n.id.clone());
    out.edges = patch_part(&g.edges, d.edges.as_ref(), edge_key);
    out.groups = patch_part(&g.groups, d.groups.as_ref(), |x: &Group| x.id.clone());
    if let Some(n) = d.next_node {
        out.next_node = n;
    }
    if let Some(n) = d.next_group {
        out.next_group = n;
    }
    match &d.underlay {
        Some(Value::Null) => {
            out.extra.remove("underlay");
        }
        Some(page) => {
            out.extra.insert("underlay".into(), page.clone());
        }
        None => {}
    }
    if let Some(strokes) = &d.annotations {
        out.set_annotations(patch_strokes(g.annotations(), strokes));
    }
    out
}

/// Replay shows settled ink, so pencil drafts are left out.
pub fn ink_only(g: &Graph) -> Graph {
    let mut out = g.clone();
    out.nodes.retain(|n| n.ink != "draft");
    let alive: Vec<String> = out.nodes.iter().map(|n| n.id.clone()).collect();
    out.edges.retain(|e| e.ink != "draft" && alive.contains(&e.from) && alive.contains(&e.to));
    out
}

/// The board after every stored step. Steps this code cannot read are skipped.
pub fn replay(steps: &[Value]) -> Graph {
    steps.iter().fold(Graph::default(), |g, step| apply_step(&g, step))
}

/// The board after one more stored step. A step this code cannot read changes nothing.
pub fn apply_step(g: &Graph, step: &Value) -> Graph {
    match serde_json::from_value::<Diff>(step["d"].clone()) {
        Ok(d) => patch(g, &d),
        Err(_) => g.clone(),
    }
}

/// The board after the first `count` steps.
pub fn replay_to(steps: &[Value], count: usize) -> Graph {
    replay(&steps[..count.min(steps.len())])
}

/// `3:07`, or `1:02:45` for an hour or more.
/// Every board's steps as one meeting, in the order they happened, each with its board. A meeting moves
/// between boards as it goes, and its replay follows.
pub fn timeline(boards: &[Vec<Value>]) -> Vec<(usize, Value)> {
    let mut all: Vec<(usize, Value)> = boards.iter().enumerate().flat_map(|(b, steps)| steps.iter().map(move |s| (b, s.clone()))).collect();
    // Stable, so steps with no time keep their board's order.
    all.sort_by(|a, b| a.1["t"].as_f64().unwrap_or(0.0).total_cmp(&b.1["t"].as_f64().unwrap_or(0.0)));
    all
}

/// After the first `at` steps of a timeline: the board in view, and how many of its own steps it has had.
pub fn board_at(timeline: &[(usize, Value)], at: usize) -> (usize, usize) {
    let shown = timeline[..at.min(timeline.len())].last().or(timeline.first()).map_or(0, |(b, _)| *b);
    let count = timeline[..at.min(timeline.len())].iter().filter(|(b, _)| *b == shown).count();
    (shown, count)
}

pub fn clock(ms: f64) -> String {
    let s = (ms / 1000.0).round().max(0.0) as u64;
    let (h, m) = (s / 3600, (s % 3600) / 60);
    if h > 0 {
        format!("{h}:{m:02}:{:02}", s % 60)
    } else {
        format!("{m}:{:02}", s % 60)
    }
}

/// Where each step falls in a meeting's kept sound, in seconds: the sound's pieces, each `(when it began, in
/// ms since the epoch, and how long it is, in ms)`, laid end to end in order. A step made while nothing was
/// heard waits at the end of the piece before it, or at the very start.
///
/// A step drawn by hand falls where the hand began ([`crate::hand::start_ms`]), so its stroke is drawn as it was;
/// no step falls before the one ahead of it.
pub fn sound_times(steps: &[Value], pieces: &[(f64, f64)]) -> Vec<f64> {
    let mut last = 0.0_f64;
    steps
        .iter()
        .map(|step| {
            last = last.max(moment_in_sound(crate::hand::start_ms(step), pieces));
            last
        })
        .collect()
}

/// Where a moment on the wall clock (ms since the epoch) falls in the sound, in seconds, as `sound_times`.
fn moment_in_sound(t: f64, pieces: &[(f64, f64)]) -> f64 {
    let mut before = 0.0;
    for &(start, ms) in pieces {
        if t < start {
            break;
        }
        if t <= start + ms {
            return (before + t - start) / 1000.0;
        }
        before += ms;
    }
    before / 1000.0
}

/// Where each transcript line falls in the sound, in seconds, from when it was said (its `at`); `None` for a
/// line kept before lines carried their time.
pub fn line_sound_times(lines: &[Value], pieces: &[(f64, f64)]) -> Vec<Option<f64>> {
    lines.iter().map(|l| l["at"].as_f64().map(|t| moment_in_sound(t, pieces))).collect()
}

/// The longest a line kept without its stretch (`said`) is taken to have been said over, before it showed.
const LINE_SAID_SECONDS: f64 = 8.0;

/// The stretch of the sound each transcript line was said over, in seconds: from its `said` where it was kept
/// with one, otherwise up to when it showed (its `at`), back to the heard line before it or a sentence's length,
/// whichever is nearer. `None` for a line without its time, a line `shown` leaves out (deleted, merged), and a
/// line typed rather than heard (no `heard`), which was never in the sound; neither of the last two bounds the
/// line after it.
pub fn line_sound_spans(lines: &[Value], pieces: &[(f64, f64)], shown: impl Fn(&Value) -> bool) -> Vec<Option<(f64, f64)>> {
    let mut before: Option<f64> = None;
    lines
        .iter()
        .map(|l| {
            let said = l["said"].as_array().and_then(|s| Some((moment_in_sound(s.first()?.as_f64()?, pieces), moment_in_sound(s.get(1)?.as_f64()?, pieces))));
            if !shown(l) || (said.is_none() && !l["heard"].is_object()) {
                return None;
            }
            let at = l["at"].as_f64().map(|t| moment_in_sound(t, pieces));
            let span = said.or_else(|| at.map(|at| (before.map_or(at - LINE_SAID_SECONDS, |b| b.max(at - LINE_SAID_SECONDS)).max(0.0), at)));
            before = at.or(before);
            span
        })
        .collect()
}

/// How many transcript lines have been said `seconds` into the sound: those in a row from the first that were
/// heard by then. A line without its time stops the count, to be reached by the board's steps instead.
pub fn lines_heard(times: &[Option<f64>], seconds: f64) -> usize {
    times.iter().take_while(|t| t.is_some_and(|t| t <= seconds)).count()
}

/// How many of a meeting's `all` transcript lines a replay shows: those said by the step it is at (`said`), and with
/// sound those heard by then (`heard`); all of them once it has truly reached its end (`at_end`: the last step played
/// and, with sound, the sound played out). Lines said after the last step that drew anything are then shown too,
/// and never before: a silent replay of a 507-line meeting whose last step was for line 505 ended without the last two.
pub fn lines_shown(said: usize, heard: usize, all: usize, at_end: bool) -> usize {
    if at_end {
        all
    } else {
        said.max(heard).min(all)
    }
}

/// The steps as a replay reads them, each `line` the lines said by then (a meeting drawn later saved every step with
/// all its lines); nothing kept changes. A step counts the lines shown (`at`) by its time, a line without one not
/// stopping the count, and the lines it was drawn from (`from`, places from 0); never fewer than the step before nor
/// more than there are. Without `t`, or timed before the first line, it keeps its `line`. In one pass.
pub fn with_lines_said(mut steps: Vec<Value>, lines: &[Value]) -> Vec<Value> {
    let first = lines.iter().find_map(|l| l["at"].as_f64());
    let (mut shown, mut floor) = (0, 0);
    for step in &mut steps {
        let line = step["line"].as_u64().map(|n| n as usize);
        let from = step["from"].as_array().and_then(|f| f.iter().filter_map(Value::as_u64).filter(|p| *p < lines.len() as u64).max()).map(|p| p as usize + 1);
        let t = step["t"].as_f64().filter(|t| first.is_some_and(|first| *t >= first));
        // Only forward: a step timed before the one ahead of it counts what that one did.
        if let Some(t) = t {
            while lines.get(shown).is_some_and(|l| l["at"].as_f64().is_none_or(|at| at <= t)) {
                shown += 1;
            }
        }
        let said = match line {
            Some(n) if t.is_some() => Some(n.min(shown)),
            n => n,
        };
        if let Some(said) = said.max(from) {
            floor = said.max(floor).min(lines.len());
            step["line"] = Value::from(floor);
        }
    }
    steps
}

/// How many steps have happened `seconds` into the sound, given each step's place in it.
pub fn steps_heard(times: &[f64], seconds: f64) -> usize {
    times.partition_point(|t| *t <= seconds)
}

/// The speeds a replay offers, slow to fast; 1 is the meeting's own pace.
pub const SPEEDS: [f64; 4] = [0.5, 1.0, 1.5, 2.0];

/// Where a replay has got to. It holds no board: the steps are passed in, as they belong to the meeting.
#[derive(Clone, Debug, PartialEq)]
pub struct Player {
    /// How many steps have been played; 0 is the empty board.
    pub at: usize,
    pub total: usize,
    pub playing: bool,
    pub speed: f64,
}

fn time_of(step: &Value) -> f64 {
    step["t"].as_f64().unwrap_or(0.0)
}

/// The time from step `i - 1` to step `i` as a replay plays it: the meeting's own, cut to 0.9–3 seconds, and
/// never shorter than the hand takes to draw or rub out what step `i - 1` holds, with a beat after.
fn gap_ms(steps: &[Value], i: usize) -> f64 {
    let (gap, hand) = match (i.checked_sub(1).and_then(|p| steps.get(p)), steps.get(i)) {
        (Some(a), Some(b)) => (time_of(b) - time_of(a), crate::hand::hand_ms(a)),
        _ => (0.0, 0.0),
    };
    let gap = gap.clamp(900.0, 3000.0);
    if hand > 0.0 {
        gap.max(hand + HAND_BEAT_MS)
    } else {
        gap
    }
}

/// The pause a replay leaves after a hand finishes, before what came next.
const HAND_BEAT_MS: f64 = 300.0;

/// How long a replay shows the empty board before the first step.
const FIRST_WAIT_MS: f64 = 300.0;

/// When each step shows in a replay without sound, in ms from its start at 1×: the first after `FIRST_WAIT_MS`, each
/// after that the replay's wait (`Player::wait_ms`), the meeting's own pace with long silences cut short.
pub fn paced_ms(steps: &[Value]) -> Vec<f64> {
    let mut at = FIRST_WAIT_MS;
    (0..steps.len())
        .map(|i| {
            if i > 0 {
                at += gap_ms(steps, i);
            }
            at
        })
        .collect()
}

impl Player {
    pub fn new(total: usize) -> Self {
        Self { at: 0, total, playing: true, speed: 1.0 }
    }

    /// Move to a step, stopping at the end. Says how far it moved, or `None` if it did not.
    pub fn seek(&mut self, at: usize) -> Option<isize> {
        let at = at.min(self.total);
        if at == self.at {
            return None;
        }
        let moved = at as isize - self.at as isize;
        self.at = at;
        self.playing = self.playing && at < self.total;
        Some(moved)
    }

    /// Play or pause. Playing from the end starts over, and then it returns true.
    pub fn toggle(&mut self) -> bool {
        if self.playing {
            self.playing = false;
            return false;
        }
        self.playing = true;
        if self.at >= self.total {
            self.at = 0;
            return true;
        }
        false
    }

    pub fn next_speed(&mut self) {
        let i = SPEEDS.iter().position(|s| *s == self.speed).unwrap_or(0);
        self.speed = SPEEDS[(i + 1) % SPEEDS.len()];
    }

    /// How long before the next step: the meeting's own pace, with long silences cut to 3 seconds and
    /// at least 0.9 for the writing to show, divided by the speed.
    pub fn wait_ms(&self, steps: &[Value]) -> f64 {
        if self.at == 0 {
            return FIRST_WAIT_MS;
        }
        gap_ms(steps, self.at) / self.speed
    }

    /// How far into the replay this step is, in milliseconds at 1×: the meeting's pace as the replay plays
    /// it, so a meeting taken up again days later is not days long.
    pub fn elapsed_ms(&self, steps: &[Value]) -> f64 {
        (1..self.at.min(steps.len())).map(|i| gap_ms(steps, i)).sum()
    }

    /// How long the whole replay takes at 1×.
    pub fn duration_ms(steps: &[Value]) -> f64 {
        (1..steps.len()).map(|i| gap_ms(steps, i)).sum()
    }

    /// How many transcript lines had been said by this step.
    pub fn lines_said(&self, steps: &[Value]) -> usize {
        self.at.checked_sub(1).and_then(|i| steps.get(i)).and_then(|s| s["line"].as_u64()).unwrap_or(0) as usize
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_replay_at_its_end_shows_every_line_and_none_before() {
        // Silent, 507 lines, the last step for line 505: played or dragged to the end, all; a step back, as said.
        let steps: Vec<Value> = (1..=179).map(|i| json!({ "t": i as f64, "line": (i * 505 / 179) as u64, "d": {} })).collect();
        let mut player = Player::new(steps.len());
        player.seek(steps.len());
        assert_eq!(lines_shown(player.lines_said(&steps), 0, 507, player.at == player.total), 507);
        player.seek(steps.len() - 1);
        let said = player.lines_said(&steps);
        assert!(said < 505);
        assert_eq!(lines_shown(said, 0, 507, player.at == player.total), said, "nothing ahead of the replay");
        // One step only: none before it, all at it.
        let one = [json!({ "t": 0.0, "line": 1, "d": {} })];
        let mut player = Player::new(1);
        assert_eq!(lines_shown(player.lines_said(&one), 0, 3, player.at == player.total), 0);
        player.seek(1);
        assert_eq!(lines_shown(player.lines_said(&one), 0, 3, player.at == player.total), 3);
        // With sound: the steps all played but the sound still going, only what was heard.
        assert_eq!(lines_shown(505, 506, 507, false), 506);
        assert_eq!(lines_shown(505, 506, 507, true), 507);
    }

    /// Eleven lines imported and drawn later: every step saved with all eleven, drawn from [0], [1, 2], [3]… [10].
    /// A replay shows, step by step, the lines said by then, and all eleven at its end.
    #[test]
    fn a_meeting_drawn_later_replays_its_lines_as_they_were_said() {
        let at = [595_628.0, 600_428.0, 605_676.0, 613_260.0, 619_852.0, 628_204.0, 634_924.0, 642_732.0, 648_780.0, 654_956.0, 661_099.0];
        let lines: Vec<Value> = at.iter().map(|at| json!({ "text": "…", "at": at })).collect();
        let t = [610_931.0, 617_331.0, 621_555.0, 631_539.0, 635_379.0, 642_035.0, 646_643.0, 655_603.0, 659_827.0, 666_227.0];
        let from = [vec![0], vec![1, 2], vec![3], vec![4], vec![5], vec![6], vec![7], vec![8], vec![9], vec![10]];
        let steps: Vec<Value> = t.iter().zip(&from).map(|(t, from)| json!({ "t": t, "line": 11, "d": {}, "from": from })).collect();
        let steps = with_lines_said(steps, &lines);
        let said: Vec<u64> = steps.iter().map(|s| s["line"].as_u64().unwrap()).collect();
        assert_eq!(said, [3, 4, 5, 6, 7, 7, 8, 10, 10, 11]);
        let mut player = Player::new(steps.len());
        player.seek(1);
        assert_eq!(lines_shown(player.lines_said(&steps), 0, 11, false), 3, "the first stroke, not the whole transcript");
        player.seek(steps.len());
        assert_eq!(lines_shown(player.lines_said(&steps), 0, 11, true), 11);
    }

    /// Drawn as heard, steps read as they were kept; so do steps from before lines had their time. A batch answered
    /// late never takes the count back, and no count goes past the lines there are.
    #[test]
    fn a_meeting_drawn_as_heard_replays_as_kept() {
        let lines: Vec<Value> = [1000.0, 2000.0, 3000.0].iter().map(|at| json!({ "text": "…", "at": at })).collect();
        let kept = vec![json!({ "t": 1500.0, "line": 1, "d": {}, "from": [0] }), json!({ "t": 3500.0, "line": 3, "d": {}, "from": [1, 2] }), json!({ "t": 3600.0, "line": 3, "d": {} })];
        assert_eq!(with_lines_said(kept.clone(), &lines), kept);
        let untimed: Vec<Value> = (0..3).map(|_| json!({ "text": "…" })).collect();
        let old = vec![json!({ "t": 1.0, "line": 1, "d": {} }), json!({ "t": 2.0, "line": 3, "d": {} }), json!({ "t": 3.0, "d": {} })];
        assert_eq!(with_lines_said(old.clone(), &untimed), old);
        let late = vec![json!({ "t": 3500.0, "line": 3, "d": {} }), json!({ "t": 2500.0, "line": 3, "d": {}, "from": [0] }), json!({ "t": 3600.0, "line": 9, "d": {} })];
        let said: Vec<u64> = with_lines_said(late, &lines).iter().map(|s| s["line"].as_u64().unwrap()).collect();
        assert_eq!(said, [3, 3, 3]);
        // Places past the lines (u64::MAX among them) count for nothing, at the first step too.
        let wild = vec![json!({ "t": 1500.0, "line": 3, "d": {}, "from": [u64::MAX, 99] }), json!({ "t": 1600.0, "line": 3, "d": {}, "from": [7, 1] })];
        let said: Vec<u64> = with_lines_said(wild, &lines).iter().map(|s| s["line"].as_u64().unwrap()).collect();
        assert_eq!(said, [1, 2]);
        // A line typed or kept without its time does not stop the count; with no line timed, steps keep their own.
        let typed = [json!({ "text": "…", "at": 1000.0 }), json!({ "text": "…", "manual": true }), json!({ "text": "…", "at": 3000.0 })];
        let said: Vec<u64> = with_lines_said(vec![json!({ "t": 1500.0, "line": 3, "d": {} })], &typed).iter().map(|s| s["line"].as_u64().unwrap()).collect();
        assert_eq!(said, [2]);
        // Two boards' steps in one timeline, the second's saved with every line: each counts what was said by then.
        let boards = timeline(&[vec![json!({ "t": 1500.0, "line": 3, "d": {} })], vec![json!({ "t": 2500.0, "line": 3, "d": {} })]]);
        let said: Vec<u64> = with_lines_said(boards.into_iter().map(|(_, s)| s).collect(), &lines).iter().map(|s| s["line"].as_u64().unwrap()).collect();
        assert_eq!(said, [1, 2]);
    }

    /// Ever more lines and steps, each step saved with all of them: one pass, not a scan from the top at each step.
    #[test]
    fn many_lines_are_counted_in_one_pass() {
        let lines: Vec<Value> = (0..12_000).map(|i| json!({ "text": "…", "at": f64::from(i) * 1000.0 })).collect();
        let steps: Vec<Value> = (0..12_000).map(|i| json!({ "t": f64::from(i) * 1000.0 + 500.0, "line": 12_000, "d": {}, "from": [i] })).collect();
        let started = std::time::Instant::now();
        let steps = with_lines_said(steps, &lines);
        assert!(started.elapsed() < std::time::Duration::from_secs(1), "{:?}", started.elapsed());
        assert_eq!((steps[0]["line"].as_u64(), steps[11_999]["line"].as_u64()), (Some(1), Some(12_000)));
    }

    #[test]
    fn steps_fall_where_they_were_heard() {
        let step = |t: f64| json!({ "t": t, "line": 0, "d": {} });
        let steps = [step(500.0), step(1500.0), step(4000.0), step(10_500.0), step(20_000.0)];
        // Heard from 1 s to 3 s, then from 10 s to 12 s.
        let times = sound_times(&steps, &[(1000.0, 2000.0), (10_000.0, 2000.0)]);
        assert_eq!(times, [0.0, 0.5, 2.0, 2.5, 4.0]);
        assert_eq!(steps_heard(&times, 0.0), 1);
        assert_eq!(steps_heard(&times, 1.0), 2);
        assert_eq!(steps_heard(&times, 2.4), 3);
        assert_eq!(steps_heard(&times, 4.0), 5);
    }

    #[test]
    fn lines_follow_the_sound_without_any_step() {
        let lines = [json!({ "text": "a", "at": 1500.0 }), json!({ "text": "b", "at": 10_500.0 }), json!({ "text": "c" }), json!({ "text": "d", "at": 11_000.0 })];
        // Heard from 1 s to 3 s, then from 10 s to 12 s.
        let times = line_sound_times(&lines, &[(1000.0, 2000.0), (10_000.0, 2000.0)]);
        assert_eq!(times, [Some(0.5), Some(2.5), None, Some(3.0)]);
        assert_eq!(lines_heard(&times, 0.0), 0);
        assert_eq!(lines_heard(&times, 0.5), 1);
        assert_eq!(lines_heard(&times, 2.6), 2);
        assert_eq!(lines_heard(&times, 9.0), 2, "a line without its time waits for the board");
    }

    #[test]
    fn each_line_has_the_stretch_it_was_said_over() {
        // Heard from 0 s to 60 s on the wall clock's 100 s.
        let pieces = [(100_000.0, 60_000.0)];
        let heard = json!({ "asrMs": 180 });
        let lines = [
            json!({ "text": "a", "at": 103_000.0, "heard": heard }),
            json!({ "text": "b", "at": 105_000.0, "heard": heard }),
            json!({ "text": "c" }),
            json!({ "text": "d", "at": 130_000.0, "heard": heard }),
            json!({ "text": "e", "at": 150_000.0, "said": [140_000.0, 142_500.0] }),
        ];
        let spans = line_sound_spans(&lines, &pieces, |_| true);
        // Back to the start, to the line before, a sentence's length; and a line's own stretch where it has one.
        assert_eq!(spans, [Some((0.0, 3.0)), Some((3.0, 5.0)), None, Some((22.0, 30.0)), Some((40.0, 42.5))]);
    }

    #[test]
    fn a_hidden_line_neither_has_a_stretch_nor_shortens_the_next() {
        let pieces = [(100_000.0, 60_000.0)];
        let heard = json!({ "asrMs": 180 });
        let lines = [
            json!({ "text": "a", "at": 101_000.0, "heard": heard }),
            json!({ "text": "gone", "at": 104_000.0, "heard": heard, "deleted": true }),
            json!({ "text": "b", "at": 106_000.0, "heard": heard }),
        ];
        let spans = line_sound_spans(&lines, &pieces, |l| !l["deleted"].as_bool().unwrap_or(false));
        assert_eq!(spans, [Some((0.0, 1.0)), None, Some((1.0, 6.0))]);
    }

    #[test]
    fn a_typed_line_colours_no_sound() {
        let pieces = [(100_000.0, 60_000.0)];
        let heard = json!({ "asrMs": 180 });
        let lines = [
            json!({ "text": "a", "at": 101_000.0, "heard": heard }),
            json!({ "text": "typed", "speaker": "B", "at": 104_000.0 }),
            json!({ "text": "b", "at": 106_000.0, "heard": heard }),
        ];
        let spans = line_sound_spans(&lines, &pieces, |_| true);
        // The typed line has no stretch, and the heard line after it still reaches back to the one before.
        assert_eq!(spans, [Some((0.0, 1.0)), None, Some((1.0, 6.0))]);
    }

    #[test]
    fn a_replay_follows_the_meeting_across_boards() {
        let step = |t: f64| json!({ "t": t, "line": 0, "d": {} });
        let line = timeline(&[vec![step(1.0), step(5.0)], vec![step(3.0), step(4.0)]]);
        assert_eq!(line.iter().map(|(b, s)| (*b, s["t"].as_f64().unwrap() as u32)).collect::<Vec<_>>(), [(0, 1), (1, 3), (1, 4), (0, 5)]);
        assert_eq!(board_at(&line, 0), (0, 0));
        assert_eq!(board_at(&line, 1), (0, 1));
        assert_eq!(board_at(&line, 3), (1, 2));
        assert_eq!(board_at(&line, 4), (0, 2), "back on the first board, with both its steps");
        assert_eq!(board_at(&[], 3), (0, 0));
    }
    use crate::graph::parse_ops;
    use serde_json::json;

    #[test]
    fn replaying_the_diffs_rebuilds_every_recorded_board() {
        let goldens: Value = serde_json::from_str(include_str!("../fixtures/goldens.json")).unwrap();
        let mut steps: Vec<Value> = vec![];
        let (mut g, mut file) = (Graph::default(), String::new());
        for s in goldens["steps"].as_array().unwrap() {
            if s["file"].as_str().unwrap() != file {
                file = s["file"].as_str().unwrap().to_string();
                g = Graph::default();
                steps.clear();
            }
            let before = g.clone();
            g.apply(&parse_ops(s["ops"].as_str().unwrap()));
            if let Some(d) = diff(&before, &g) {
                steps.push(json!({ "t": 1, "line": 1, "d": d }));
            }
            let replayed = replay(&steps);
            assert_eq!(replayed.nodes, g.nodes, "{file}");
            assert_eq!(replayed.edges, g.edges, "{file}");
            assert_eq!(replayed.groups, g.groups, "{file}");
        }
    }

    fn recorded() -> Vec<Value> {
        let boards = ["T 「甲」", "T 「甲」\nT 「乙」", "T 「甲」\nT 「乙」\nT 「丙」"];
        let mut before = Graph::default();
        let mut steps = vec![];
        for (i, ops) in boards.iter().enumerate() {
            let mut g = Graph::default();
            g.apply(&parse_ops(ops));
            let t = [1000, 1200, 61000][i];
            steps.push(json!({ "t": t, "line": i + 1, "d": diff(&before, &g).unwrap() }));
            before = g;
        }
        steps
    }

    #[test]
    fn a_replay_can_stop_at_any_step() {
        let steps = recorded();
        assert!(replay_to(&steps, 0).nodes.is_empty());
        assert_eq!(replay_to(&steps, 2).nodes.len(), 2);
        assert_eq!(replay_to(&steps, 99).nodes.len(), 3);
    }

    #[test]
    fn a_player_keeps_the_meetings_pace_within_limits() {
        let steps = recorded();
        let mut p = Player::new(3);
        assert_eq!(p.wait_ms(&steps), 300.0);
        p.seek(1);
        assert_eq!(p.wait_ms(&steps), 900.0, "too quick to see is slowed down");
        p.seek(2);
        assert_eq!(p.wait_ms(&steps), 3000.0, "a long silence is cut");
        p.next_speed();
        assert_eq!(p.wait_ms(&steps), 2000.0, "1.5 times as fast");
        p.next_speed();
        assert_eq!(p.wait_ms(&steps), 1500.0);
        p.next_speed();
        assert_eq!(p.speed, 0.5, "round to the slowest");
        assert_eq!(p.wait_ms(&steps), 6000.0);
        p.next_speed();
        assert_eq!(p.speed, 1.0);
    }

    #[test]
    fn a_player_stops_at_the_end_and_starts_over_from_it() {
        let mut p = Player::new(3);
        assert_eq!(p.seek(0), None);
        assert_eq!(p.seek(2), Some(2));
        assert!(p.playing);
        assert_eq!(p.seek(99), Some(1));
        assert!(!p.playing);
        assert_eq!(p.at, 3);
        assert!(p.toggle(), "playing from the end starts over");
        assert_eq!(p.at, 0);
        assert!(p.playing);
        assert_eq!(p.seek(1), Some(1));
        assert!(!p.toggle());
        assert!(!p.playing);
        assert_eq!(p.seek(0), Some(-1));
    }

    #[test]
    fn a_player_reads_time_and_lines_from_the_steps() {
        let steps = recorded();
        let mut p = Player::new(3);
        assert_eq!((p.elapsed_ms(&steps), p.lines_said(&steps)), (0.0, 0));
        p.seek(3);
        // 0.2 s between the first two steps plays as 0.9; a minute's silence before the third as 3.
        assert_eq!((p.elapsed_ms(&steps), p.lines_said(&steps)), (3900.0, 3));
        assert_eq!(Player::duration_ms(&steps), 3900.0);
        assert_eq!(Player::duration_ms(&[]), 0.0);
    }

    #[test]
    fn clocks_read_as_minutes_or_hours() {
        assert_eq!(clock(0.0), "0:00");
        assert_eq!(clock(187_000.0), "3:07");
        assert_eq!(clock(3_765_000.0), "1:02:45");
        assert_eq!(clock(-5.0), "0:00");
    }

    #[test]
    fn identical_boards_have_no_diff() {
        let mut g = Graph::default();
        g.apply(&parse_ops("E 「甲」 -> 「乙」"));
        assert_eq!(diff(&g, &g.clone()), None);
    }

    #[test]
    fn a_reordering_is_recorded() {
        let mut a = Graph::default();
        a.apply(&parse_ops("T 「甲」\nT 「乙」"));
        let mut b = a.clone();
        b.nodes.reverse();
        let d = diff(&a, &b).unwrap();
        assert_eq!(patch(&a, &d).nodes, b.nodes);
    }
}
