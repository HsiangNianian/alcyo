//! Replaying what a hand did on the board: each stroke drawn along its path at the pace it was drawn, and each
//! pass of the eraser rubbing out what it took away, at the moment they happened.
//!
//! A stroke keeps when it began (`at`, ms since the epoch) and the time from each point to the next (`dt`, ms), and
//! an eraser's step keeps its pass ([`Rub`]) the same way. Both are optional: a stroke without them is drawn at an
//! even pace, from its step's moment.

use crate::graph::{Annotation, Graph};
use crate::steps::{apply_step, replay_to, Diff, Strokes};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// An eraser's pass, kept with the step it made: board positions, when it began (ms since the epoch) and the time
/// from each point to the next (ms), as a stroke keeps them.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Rub {
    pub points: Vec<[f64; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<f64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dt: Vec<u32>,
}

/// How fast a stroke kept without its timing is drawn, in board units a millisecond: an unhurried hand.
pub const UNTIMED_SPEED: f64 = 0.6;
const UNTIMED_MIN_MS: f64 = 250.0;
const UNTIMED_MAX_MS: f64 = 2500.0;
/// How long what the eraser took fades once the eraser reaches it, and its trail after it lifts.
pub const FADE_MS: f64 = 350.0;
/// A stroke's own moment is believed only this long before its step was kept; one from elsewhere is not.
const BELIEVED_MS: f64 = 600_000.0;
/// How wide the eraser rubs, in board units.
pub const ERASER_W: f64 = 20.0;

/// How near the eraser's middle must pass a stroke drawn with `tool` to take it.
pub fn reach(tool: &str) -> f64 {
    (ERASER_W + f64::from(crate::compose::annotation_look(tool).2)) / 2.0
}

/// How near the eraser's middle must pass this stroke to take it, at its own width.
pub fn reach_of(a: &Annotation) -> f64 {
    (ERASER_W + f64::from(a.look().width)) / 2.0
}

/// The time from each point to the next, in whole ms, from when each point was reached.
pub fn deltas(times: &[f64]) -> Vec<u32> {
    times.windows(2).map(|w| (w[1] - w[0]).round().clamp(0.0, f64::from(u32::MAX)) as u32).collect()
}

/// When each point was reached, in ms from the first: as kept, or at an even pace for a line kept without.
pub fn point_times(points: &[[f64; 2]], dt: &[u32]) -> Vec<f64> {
    if !points.is_empty() && dt.len() + 1 == points.len() {
        let mut t = 0.0;
        return std::iter::once(0.0)
            .chain(dt.iter().map(|d| {
                t += f64::from(*d);
                t
            }))
            .collect();
    }
    let steps: Vec<f64> = points.windows(2).map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1])).collect();
    let length: f64 = steps.iter().sum();
    if length <= 0.0 {
        return vec![0.0; points.len()];
    }
    let ms = (length / UNTIMED_SPEED).clamp(UNTIMED_MIN_MS, UNTIMED_MAX_MS);
    let mut gone = 0.0;
    std::iter::once(0.0)
        .chain(steps.iter().map(|s| {
            gone += s;
            gone / length * ms
        }))
        .collect()
}

/// The part of a line drawn `ms` into it: the points reached by then, and the pen between them and the next.
pub fn drawn_by(points: &[[f64; 2]], times: &[f64], ms: f64) -> Vec<[f64; 2]> {
    drawn_by_with_pressures(points, &[], times, ms).0
}

/// Like [`drawn_by`], also slicing/interpolating per-point `pressures` when `pressures.len() == points.len()`.
pub fn drawn_by_with_pressures(points: &[[f64; 2]], pressures: &[f32], times: &[f64], ms: f64) -> (Vec<[f64; 2]>, Vec<f32>) {
    let reached = times.partition_point(|t| *t <= ms).min(points.len());
    let has_p = pressures.len() == points.len();
    let mut out = points[..reached].to_vec();
    let mut out_p = if has_p { pressures[..reached].to_vec() } else { vec![] };
    if reached > 0 && reached < points.len() {
        let (t0, t1) = (times[reached - 1], times[reached]);
        let k = if t1 > t0 { (ms - t0) / (t1 - t0) } else { 1.0 };
        let (a, b) = (points[reached - 1], points[reached]);
        out.push([a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k]);
        if has_p {
            let (pa, pb) = (pressures[reached - 1], pressures[reached]);
            out_p.push(pa + (pb - pa) * k as f32);
        }
    }
    (out, out_p)
}

/// The hand's part of a step, when it is one a replay shows being done: strokes drawn, or strokes the eraser took.
fn strokes_of(step: &Value) -> Option<Strokes> {
    let d: Diff = serde_json::from_value(step.get("d")?.clone()).ok()?;
    let s = d.annotations?;
    // A whole new list (an undo, anchors let go) just appears; strokes going with their clip just go.
    (s.all.is_none() && (!s.add.is_empty() || (!s.del.is_empty() && s.rub.is_some()))).then_some(s)
}

fn time_of(step: &Value) -> f64 {
    step["t"].as_f64().unwrap_or(0.0)
}

/// A moment the hand kept, if it can be believed for a step kept at `t`: not after it, nor long before.
fn believed(at: Option<f64>, t: f64) -> Option<f64> {
    at.filter(|at| *at <= t && t - *at <= BELIEVED_MS)
}

/// When a step began, in ms since the epoch: where the hand began for one drawn or rubbed out by hand, its own
/// time for the rest.
pub fn start_ms(step: &Value) -> f64 {
    let t = time_of(step);
    let Some(s) = strokes_of(step) else { return t };
    let began = match &s.rub {
        Some(rub) => rub.at,
        None => s.add.iter().find_map(|a| believed(a.at, t)),
    };
    believed(began, t).unwrap_or(t)
}

/// Each stroke a step draws: when it starts, in ms into the step, and when each of its points is reached from there.
/// One timed starts at its own moment, never before the one ahead has finished; one untimed follows on.
fn schedule(s: &Strokes, start: f64, t: f64) -> Vec<(f64, Vec<f64>)> {
    let mut next = 0.0_f64;
    s.add
        .iter()
        .map(|a| {
            let begins = believed(a.at, t).map_or(next, |at| (at - start).max(next));
            let times = point_times(&a.points, &a.dt);
            next = begins + times.last().copied().unwrap_or(0.0);
            (begins, times)
        })
        .collect()
}

/// How long a replay takes to show what the hand did in this step, in ms at 1×; 0 for a step it just shows.
pub fn hand_ms(step: &Value) -> f64 {
    let Some(s) = strokes_of(step) else { return 0.0 };
    let (start, t) = (start_ms(step), time_of(step));
    let drawn = schedule(&s, start, t).iter().map(|(b, times)| b + times.last().copied().unwrap_or(0.0)).fold(0.0, f64::max);
    let rubbed = s.rub.as_ref().map_or(0.0, |r| point_times(&r.points, &r.dt).last().copied().unwrap_or(0.0) + FADE_MS);
    drawn.max(rubbed)
}

/// A stroke rubbed out, placed on the board: its tool, its points, when the eraser reaches each (never, for a
/// point it does not come near), and when it first touches the stroke, all in ms into the step.
#[derive(Clone, Debug, PartialEq)]
struct Rubbed {
    look: crate::graph::Look,
    points: Vec<[f64; 2]>,
    reached: Vec<f64>,
    first: f64,
}

/// One step of what a hand did, being played.
#[derive(Clone, Debug)]
pub struct Play {
    /// The board while it plays: everything the step leaves, but the strokes it draws, which [`Play::frame`]
    /// draws instead.
    pub settled: Graph,
    /// How long it plays, in ms at 1×.
    pub ms: f64,
    /// Each stroke drawn: itself, when it starts and when each of its points is reached, ms into the step.
    drawing: Vec<(Annotation, f64, Vec<f64>)>,
    /// What the eraser took, as it stood before it went.
    erased: Vec<Annotation>,
    /// The same, placed on the board by [`Play::place`].
    rubbed: Vec<Rubbed>,
    /// The eraser's pass, and when it reached each of its points.
    rub: Option<(Vec<[f64; 2]>, Vec<f64>)>,
}

/// What the hand has done so far in a step, to draw over the settled board.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Frame {
    /// The strokes drawn so far, each as far as the pen has got along it.
    pub drawing: Vec<Annotation>,
    /// What the eraser is taking: how each stroke is drawn, the pieces of it the eraser has not reached yet (board
    /// positions), and how much of it is left to see, from 1 down to 0.
    pub wiping: Vec<(crate::graph::Look, Vec<Vec<[f64; 2]>>, f64)>,
    /// The eraser's pass so far, in board positions, and how much of it is left to see.
    pub rub: Option<(Vec<[f64; 2]>, f64)>,
}

/// How far along the segment `a`–`b` (0 to 1) something moving along it first comes within `reach` of `p`, if it
/// does; how far along it passes nearest; and how near.
fn along_segment(p: [f64; 2], a: [f64; 2], b: [f64; 2], reach: f64) -> (Option<f64>, f64, f64) {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let len = dx.hypot(dy);
    if len == 0.0 {
        let d = (p[0] - a[0]).hypot(p[1] - a[1]);
        return ((d <= reach).then_some(0.0), 0.0, d);
    }
    let along = ((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / len;
    let across = ((p[0] - a[0]) * dy - (p[1] - a[1]) * dx).abs() / len;
    let k = (along / len).clamp(0.0, 1.0);
    let nearest = (p[0] - a[0] - k * dx).hypot(p[1] - a[1] - k * dy);
    let first = (across <= reach)
        .then(|| {
            let half = (reach * reach - across * across).sqrt();
            ((along - half) / len, (along + half) / len)
        })
        .filter(|(from, to)| *to >= 0.0 && *from <= 1.0)
        .map(|(from, _)| from.max(0.0));
    (first, k, nearest)
}

/// When an eraser passing along `rub`, reaching its points at `times`, first comes within `reach` of each point of
/// a line (infinity for a point it never comes that near), and when it first touches the line: the first of
/// those, or when it passes nearest if it only crossed between points.
pub fn reach_times(line: &[[f64; 2]], rub: &[[f64; 2]], times: &[f64], reach: f64) -> (Vec<f64>, f64) {
    let segments: Vec<(usize, usize)> = if rub.len() == 1 { vec![(0, 0)] } else { (1..rub.len()).map(|i| (i - 1, i)).collect() };
    let mut nearest = (f64::MAX, 0.0);
    let reached: Vec<f64> = line
        .iter()
        .map(|&p| {
            let mut first = f64::INFINITY;
            for &(i, j) in &segments {
                let (enters, k, d) = along_segment(p, rub[i], rub[j], reach);
                let when = |k: f64| times[i] + (times[j] - times[i]) * k;
                if let Some(e) = enters {
                    first = first.min(when(e));
                }
                if d < nearest.0 {
                    nearest = (d, when(k));
                }
            }
            first
        })
        .collect();
    let first = reached.iter().copied().fold(f64::INFINITY, f64::min);
    let first = if first.is_finite() { first } else { nearest.1 };
    (reached, first)
}

impl Play {
    /// The hand's part of `step`, played over `before`, the board ahead of it. None for a step shown at once.
    pub fn new(before: &Graph, step: &Value) -> Option<Play> {
        let s = strokes_of(step)?;
        let after = apply_step(before, step);
        let (start, t) = (start_ms(step), time_of(step));
        let times = schedule(&s, start, t);
        let mut settled = after;
        let mut all = settled.annotations();
        all.truncate(all.len().saturating_sub(s.add.len()));
        settled.set_annotations(all);
        let drawing: Vec<(Annotation, f64, Vec<f64>)> = s.add.iter().cloned().zip(times).map(|(a, (b, times))| (a, b, times)).collect();
        let was = before.annotations();
        let erased: Vec<Annotation> = if s.rub.is_some() { s.del.iter().filter_map(|i| was.get(*i).cloned()).collect() } else { vec![] };
        let rub = s.rub.as_ref().filter(|r| !r.points.is_empty()).map(|r| (r.points.clone(), point_times(&r.points, &r.dt)));
        let mut play = Play { settled, ms: 0.0, drawing, erased, rubbed: vec![], rub };
        play.place(|a| a.points.clone());
        Some(play)
    }

    /// Put what the eraser took where it lies on the board as laid out now: `place` gives a stroke's board
    /// positions (on a clip, or moved with what it is anchored to).
    pub fn place(&mut self, place: impl Fn(&Annotation) -> Vec<[f64; 2]>) {
        let rub = self.rub.clone();
        self.rubbed = self
            .erased
            .iter()
            .map(|a| {
                let points = place(a);
                let (reached, first) = match &rub {
                    Some((path, times)) => reach_times(&points, path, times, reach_of(a)),
                    None => (vec![0.0; points.len()], 0.0),
                };
                Rubbed { look: a.look(), points, reached, first }
            })
            .collect();
        let drawn = self.drawing.iter().map(|(_, b, times)| b + times.last().copied().unwrap_or(0.0)).fold(0.0, f64::max);
        let rubbed = self.rub.as_ref().map_or(0.0, |(_, times)| times.last().copied().unwrap_or(0.0) + FADE_MS);
        let touched = self.rubbed.iter().fold(0.0_f64, |m, r| m.max(r.first + FADE_MS));
        self.ms = drawn.max(rubbed).max(touched);
    }

    /// What the hand has done `ms` into the step.
    pub fn frame(&self, ms: f64) -> Frame {
        let drawing = self
            .drawing
            .iter()
            .filter(|(_, begins, _)| ms >= *begins)
            .map(|(a, begins, times)| {
                let (points, pressures) = drawn_by_with_pressures(&a.points, &a.pressures, times, ms - begins);
                Annotation { points, pressures, dt: vec![], ..a.clone() }
            })
            .collect();
        let fading = |since: f64| 1.0 - ((ms - since) / FADE_MS).clamp(0.0, 1.0);
        let wiping = self
            .rubbed
            .iter()
            .filter_map(|r| {
                let left = if ms > r.first { fading(r.first) } else { 1.0 };
                let mut pieces: Vec<Vec<[f64; 2]>> = vec![];
                let mut piece: Vec<[f64; 2]> = vec![];
                for (p, at) in r.points.iter().zip(&r.reached) {
                    if *at > ms {
                        piece.push(*p);
                    } else if !piece.is_empty() {
                        pieces.push(std::mem::take(&mut piece));
                    }
                }
                if !piece.is_empty() {
                    pieces.push(piece);
                }
                (left > 0.0 && !pieces.is_empty()).then(|| (r.look, pieces, left))
            })
            .collect();
        let rub = self.rub.as_ref().and_then(|(path, times)| {
            let end = times.last().copied().unwrap_or(0.0);
            let left = if ms > end { fading(end) } else { 1.0 };
            let so_far = drawn_by(path, times, ms);
            (left > 0.0 && !so_far.is_empty()).then_some((so_far, left))
        });
        Frame { drawing, wiping, rub }
    }

    /// The board with what has been drawn so far: the settled board and the strokes as far as they have got.
    pub fn board(&self, ms: f64) -> Graph {
        let mut g = self.settled.clone();
        let mut all = g.annotations();
        all.extend(self.frame(ms).drawing.into_iter().filter(|a| !a.points.is_empty()));
        g.set_annotations(all);
        g
    }
}

/// The board `ms` into a replay whose steps start at `starts` (ms, in order): every step begun by then applied, and
/// one the hand is still doing shown as far as it has got, with what it is still doing.
pub fn moment(steps: &[Value], starts: &[f64], ms: f64) -> (Graph, Option<Frame>) {
    let at = starts.partition_point(|s| *s <= ms).min(steps.len());
    let Some(last) = at.checked_sub(1) else { return (Graph::default(), None) };
    let before = replay_to(steps, last);
    match Play::new(&before, &steps[last]).filter(|p| ms - starts[last] < p.ms) {
        Some(play) => {
            let into = ms - starts[last];
            (play.board(into), Some(play.frame(into)))
        }
        None => (apply_step(&before, &steps[last]), None),
    }
}

/// A board's steps with its hand strokes in them. Strokes were not kept in the steps before they were timed, so
/// such a board's strokes are drawn at the end of its replay, after its last step, in the order they were drawn.
pub fn with_untimed_strokes(steps: &[Value], now: &Graph) -> Vec<Value> {
    let drawn = now.annotations();
    let mut out = steps.to_vec();
    if drawn.is_empty() || crate::steps::replay(steps).has_annotations() {
        return out;
    }
    let last = steps.last();
    let add: Vec<Annotation> = drawn.into_iter().map(|a| Annotation { at: None, ..a }).collect();
    out.push(json!({ "t": last.map_or(0.0, time_of), "line": last.map_or(json!(0), |s| s["line"].clone()), "d": { "annotations": { "add": add } } }));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::steps::{diff, replay, sound_times, Player};

    fn pen(points: &[[f64; 2]], at: Option<f64>, dt: &[u32]) -> Annotation {
        Annotation { tool: "pen".into(), points: points.to_vec(), at, dt: dt.to_vec(), ..Default::default() }
    }

    /// The step a change to the board keeps, as the meeting keeps it.
    fn step(before: &Graph, after: &Graph, t: f64) -> Value {
        json!({ "t": t, "line": 0, "d": diff(before, after).unwrap() })
    }

    #[test]
    fn a_stroke_keeps_its_timing_and_an_older_one_reads_without() {
        let a = pen(&[[0.0, 0.0], [10.0, 0.0], [20.0, 0.0]], Some(1_000.0), &[16, 40]);
        let kept = serde_json::to_value(&a).unwrap();
        assert_eq!(kept["at"], 1_000.0);
        assert_eq!(kept["dt"], json!([16, 40]));
        assert_eq!(serde_json::from_value::<Annotation>(kept).unwrap(), a);
        // Written before strokes were timed: nothing to read, and nothing written for it either.
        let old: Annotation = serde_json::from_value(json!({ "tool": "yellow", "points": [[1.0, 2.0], [3.0, 4.0]] })).unwrap();
        assert_eq!((old.at, old.dt.len()), (None, 0));
        let again = serde_json::to_value(&old).unwrap();
        assert!(again.get("at").is_none() && again.get("dt").is_none());
        // What an older app reads of a timed stroke: it knows the rest and takes no notice of the timing.
        #[derive(serde::Deserialize)]
        struct Older {
            tool: String,
            points: Vec<[f64; 2]>,
        }
        let older: Older = serde_json::from_value(serde_json::to_value(&a).unwrap()).unwrap();
        assert_eq!((older.tool.as_str(), older.points.len()), ("pen", 3));
    }

    #[test]
    fn points_are_timed_as_drawn_or_at_an_even_pace() {
        assert_eq!(point_times(&[[0.0, 0.0], [5.0, 0.0], [6.0, 0.0]], &[100, 20]), [0.0, 100.0, 120.0]);
        assert_eq!(deltas(&[0.0, 100.0, 120.4]), [100, 20]);
        // 300 units at 0.6 a ms: half a second, the middle point halfway.
        assert_eq!(point_times(&[[0.0, 0.0], [150.0, 0.0], [300.0, 0.0]], &[]), [0.0, 250.0, 500.0]);
        // Timing that does not fit the points is not believed.
        assert_eq!(point_times(&[[0.0, 0.0], [150.0, 0.0], [300.0, 0.0]], &[7]), [0.0, 250.0, 500.0]);
        assert_eq!(drawn_by(&[[0.0, 0.0], [10.0, 0.0], [20.0, 0.0]], &[0.0, 100.0, 200.0], 150.0), [[0.0, 0.0], [10.0, 0.0], [15.0, 0.0]]);
        assert!(drawn_by(&[[0.0, 0.0], [10.0, 0.0]], &[0.0, 100.0], -1.0).is_empty());
    }

    #[test]
    fn a_stroke_and_an_erase_are_kept_as_steps_an_older_app_skips() {
        let empty = Graph::default();
        let mut one = empty.clone();
        one.annotate(pen(&[[0.0, 0.0], [10.0, 0.0]], Some(500.0), &[80]));
        let drew = step(&empty, &one, 600.0);
        assert_eq!(drew["d"]["annotations"]["add"][0]["dt"], json!([80]));
        let mut two = one.clone();
        two.annotate(pen(&[[0.0, 50.0], [10.0, 50.0]], None, &[]));
        let mut rubbed = two.clone();
        rubbed.erase(&[0]);
        let mut erase = step(&two, &rubbed, 900.0);
        assert_eq!(erase["d"]["annotations"], json!({ "del": [0] }));
        erase["d"]["annotations"]["rub"] = serde_json::to_value(Rub { points: vec![[5.0, -10.0], [5.0, 10.0]], at: Some(800.0), dt: vec![60] }).unwrap();
        let steps = vec![drew, step(&one, &two, 700.0), erase];
        assert_eq!(replay(&steps).annotations(), rubbed.annotations());
        // An undone erase puts the stroke back in its place: the whole list is kept.
        let undone = step(&rubbed, &two, 1000.0);
        assert!(undone["d"]["annotations"]["all"].is_array());
        assert_eq!(replay(&[steps.clone(), vec![undone]].concat()).annotations(), two.annotations());
        // The older app's step has no hand strokes: it reads the rest and takes no notice of them.
        #[derive(serde::Deserialize)]
        #[allow(dead_code)]
        struct OlderDiff {
            nodes: Option<Value>,
            underlay: Option<Value>,
        }
        assert!(serde_json::from_value::<OlderDiff>(steps[2]["d"].clone()).is_ok());
        // A step starts where the hand began, and lasts as long as the hand took.
        assert_eq!((start_ms(&steps[0]), hand_ms(&steps[0])), (500.0, 80.0));
        assert_eq!(start_ms(&steps[1]), 700.0, "an untimed stroke starts at its step");
        assert_eq!((start_ms(&steps[2]), hand_ms(&steps[2])), (800.0, 60.0 + FADE_MS));
    }

    #[test]
    fn a_moment_shows_strokes_part_drawn_and_part_rubbed_out() {
        let empty = Graph::default();
        let mut one = empty.clone();
        // Drawn from 1 s, a point every 100 ms.
        one.annotate(pen(&[[-50.0, 0.0], [10.0, 0.0], [70.0, 0.0]], Some(1_000.0), &[100, 100]));
        let mut two = one.clone();
        two.annotate(Annotation { tool: "yellow".into(), points: vec![[0.0, 100.0], [300.0, 100.0]], ..Default::default() });
        let mut rubbed = two.clone();
        rubbed.erase(&[0]);
        let mut erase = step(&two, &rubbed, 5_400.0);
        // Down across the pen line's middle, from 5 s, 100 ms a point.
        erase["d"]["annotations"]["rub"] = json!({ "points": [[10.0, -20.0], [10.0, 0.0], [10.0, 20.0]], "at": 5_000.0, "dt": [100, 100] });
        let steps = vec![step(&empty, &one, 1_250.0), step(&one, &two, 3_000.0), erase];
        let starts: Vec<f64> = sound_times(&steps, &[(0.0, 60_000.0)]).iter().map(|s| s * 1000.0).collect();
        assert_eq!(starts, [1_000.0, 3_000.0, 5_000.0]);

        let (board, doing) = moment(&steps, &starts, 500.0);
        assert!(!board.has_annotations() && doing.is_none(), "nothing yet");
        let (board, _) = moment(&steps, &starts, 1_150.0);
        assert_eq!(board.annotations()[0].points, [[-50.0, 0.0], [10.0, 0.0], [40.0, 0.0]], "halfway along the second part");
        let (board, doing) = moment(&steps, &starts, 2_000.0);
        assert_eq!(board.annotations()[0].points.len(), 3);
        assert!(doing.is_none(), "drawn in full");
        // The highlighter has no timing: 300 units take half a second from its step.
        let (board, _) = moment(&steps, &starts, 3_250.0);
        assert_eq!(board.annotations()[1].points, [[0.0, 100.0], [150.0, 100.0]]);
        // The eraser comes down across the line's middle, as wide as it rubs: it reaches the line some 40 ms in.
        let (board, doing) = moment(&steps, &starts, 5_030.0);
        let doing = doing.unwrap();
        assert_eq!(board.annotations().len(), 1, "the stroke rubbed out is no longer on the board, but drawn as it goes");
        assert_eq!(doing.wiping.len(), 1);
        assert_eq!(doing.wiping[0].1, [vec![[-50.0, 0.0], [10.0, 0.0], [70.0, 0.0]]], "the eraser is still above it");
        assert_eq!(doing.wiping[0].2, 1.0);
        let (_, doing) = moment(&steps, &starts, 5_200.0);
        let doing = doing.unwrap();
        let (_, pieces, left) = &doing.wiping[0];
        assert_eq!(pieces, &[vec![[-50.0, 0.0]], vec![[70.0, 0.0]]], "its middle is gone");
        assert!(*left > 0.0 && *left < 1.0, "and the rest is fading");
        assert_eq!(doing.rub.as_ref().unwrap().0.len(), 3);
        let (board, doing) = moment(&steps, &starts, 9_000.0);
        assert!(doing.is_none());
        assert_eq!(board.annotations(), rubbed.annotations());
    }

    #[test]
    fn strokes_on_a_clip_and_anchored_ones_play_like_the_rest() {
        let mut g = Graph::default();
        g.apply(&crate::graph::parse_ops("T 「甲」"));
        let before = g.clone();
        g.annotate(Annotation { tool: "green".into(), on: Some("n1".into()), points: vec![[0.1, 0.5], [0.9, 0.5]], at: Some(10.0), dt: vec![200], ..Default::default() });
        g.annotate(Annotation {
            tool: "pen-blue".into(),
            points: vec![[0.0, 0.0], [5.0, 5.0]],
            anchor: Some(crate::graph::Anchor { id: "n1".into(), at: [0.0, 0.0] }),
            at: Some(210.0),
            dt: vec![50],
            ..Default::default()
        });
        let s = json!({ "t": 300.0, "line": 0, "d": diff(&before, &g).unwrap() });
        let play = Play::new(&before, &s).unwrap();
        assert!(!play.settled.has_annotations(), "both are drawn by the replay");
        assert_eq!(play.ms, 250.0);
        let f = play.frame(100.0);
        assert_eq!(f.drawing.len(), 1);
        assert_eq!(f.drawing[0].on.as_deref(), Some("n1"));
        assert_eq!(f.drawing[0].points, [[0.1, 0.5], [0.5, 0.5]], "on the card, as shares of it");
        let f = play.frame(225.0);
        assert_eq!(f.drawing[1].anchor.as_ref().map(|a| a.id.as_str()), Some("n1"));
        assert_eq!(f.drawing[1].points, [[0.0, 0.0], [2.5, 2.5]]);
    }

    #[test]
    fn a_replay_without_sound_waits_for_the_hand() {
        let empty = Graph::default();
        let mut one = empty.clone();
        // A slow stroke: 4 s.
        one.annotate(pen(&[[0.0, 0.0], [10.0, 0.0]], Some(0.0), &[4000]));
        let mut two = one.clone();
        two.apply(&crate::graph::parse_ops("T 「甲」"));
        let steps = vec![step(&empty, &one, 4_000.0), step(&one, &two, 4_100.0)];
        let mut p = Player::new(2);
        p.seek(1);
        assert_eq!(p.wait_ms(&steps), 4_300.0, "drawn in full, with a beat after");
    }

    #[test]
    fn a_board_drawn_on_before_strokes_were_kept_draws_them_at_the_end() {
        let mut g = Graph::default();
        g.apply(&crate::graph::parse_ops("T 「甲」"));
        let steps = vec![json!({ "t": 50.0, "line": 1, "d": diff(&Graph::default(), &g).unwrap() })];
        g.annotate(pen(&[[0.0, 0.0], [10.0, 0.0]], None, &[]));
        let all = with_untimed_strokes(&steps, &g);
        assert_eq!(all.len(), 2);
        assert_eq!(all[1]["t"], 50.0);
        assert_eq!(replay(&all).annotations(), g.annotations());
        assert!(hand_ms(&all[1]) > 0.0, "drawn, not just shown");
        // Kept in the steps already: nothing is added.
        let kept = vec![steps[0].clone(), json!({ "t": 60.0, "line": 1, "d": diff(&replay(&steps), &g).unwrap() })];
        assert_eq!(with_untimed_strokes(&kept, &g).len(), 2);
    }
}
