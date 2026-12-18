//! A one-off check on the iOS simulator only, never in an app anyone installs (qa/ipad-pencil-038, never merged):
//! with `ALCYO_QA_PENCIL=1` set (the ipados-oldest workflow's pencil run), on a made-up board (`--synthetic`) with
//! made-up transcript lines and the transcript panel out at the right, the window is asked to turn to landscape;
//! three coloured strokes are drawn with the pen as a drag draws them, the view zoomed to 250% about a word on the
//! board as a pinch zooms it, the pen taken up as its button on the rail takes it, and then the Pencil's double tap is
//! handed to the app's own handler (`ipad_pencil_action`) as UIKit would hand it: the default setting puts the
//! eraser in hand. The eraser is dragged across two of the strokes through the same calls a touch makes
//! (`tool_down`, `tool_drag`, `rub_live(false)`), looked at mid-drag, before it lifts; then it lifts (`tool_up`), a
//! second double tap gives back the pen, and one undo is taken. Mid-drag the eraser rubs the session's board and the
//! board drawn (`rub_live`), the meeting only once it lifts (`rub_settle`): each is checked for what it should hold.
//!
//! Each look prints the zoom and view, the raster level the board is drawn at, how many strokes there are, whether
//! the eraser is mid-drag and where it is, and where the words in view are on screen, for pixel comparison of the
//! screenshot taken of it. The simulator has no Pencil: calling the handler shows what the app does with a double
//! tap and an eraser drag, not that a real Pencil on a real iPad delivers them so. Nothing of the product is changed.

use super::ipad_rail::{Tool, QUICK};
use super::*;
use std::sync::Mutex;

struct Check {
    started: Instant,
    step: u8,
    last: Instant,
    shot: Option<(&'static str, f32)>,
    /// The word zoomed about, its middle on screen, and the view once at 250%.
    at: Option<(String, [f32; 2])>,
    view: Option<View>,
    /// The words in view at the first look, on screen: none may move after.
    words: Vec<(String, [f32; 4])>,
    /// The strokes before the eraser, and the first point of the one it never crosses.
    before: Option<serde_json::Value>,
    untouched: Option<[f64; 2]>,
    /// The first point of each of the three strokes, in the order drawn, to tell them apart on any board.
    firsts: Vec<[f64; 2]>,
    results: Vec<(String, bool)>,
}

const SETTLE: Duration = Duration::from_secs(3);
/// As the keyboard check (qa/ipad-circle-keyboard-038, 7bb2f1d): once a screenshot took 104 s.
const SHOT_WAIT: Duration = Duration::from_secs(210);
const SHOTS: usize = 4;
const CHECKS: usize = 15;
/// 250%, as the zoom chip says it (`k × 100`).
const ZOOM: f32 = 2.5;
/// The strokes, below the word, in screen points from it: far enough apart that the eraser (`hand::reach_of`, some
/// 12 board units, 30 points at 250%) takes the first two only.
const STROKES: [f32; 3] = [50.0, 120.0, 210.0];
const STROKE_HALF: f32 = 120.0;
/// The eraser's pass, down through the first two strokes, 40 points right of the word; looked at at `ERASE_MID`,
/// past the first only.
const ERASE_X: f32 = 40.0;
const ERASE_FROM: f32 = 30.0;
const ERASE_MID: f32 = 75.0;
const ERASE_TO: f32 = 150.0;

static CHECK: Mutex<Option<Check>> = Mutex::new(None);

fn on() -> bool {
    std::env::var("ALCYO_QA_PENCIL").is_ok_and(|v| v == "1")
}

fn shot_taken(shot: &str) -> Option<bool> {
    let data = std::env::var_os("ALCYO_DATA")?;
    Some(std::path::Path::new(&data).join(format!("shot-{shot}")).exists())
}

/// Ask the scene for landscape, as a turn of the device would (as the keyboard check does).
fn ask_for_landscape() {
    use objc2::msg_send;
    use objc2::runtime::{AnyClass, AnyObject};
    const LANDSCAPE: usize = (1 << 3) | (1 << 4);
    let (Some(app), Some(prefs)) = (AnyClass::get(c"UIApplication"), AnyClass::get(c"UIWindowSceneGeometryPreferencesIOS")) else {
        println!("{{\"qa_pencil\":\"no geometry request on this system\"}}");
        return;
    };
    // SAFETY: plain UIKit calls on the main thread (a frame is drawn there), each on what the one before gave.
    unsafe {
        let app: *mut AnyObject = msg_send![app, sharedApplication];
        let scenes: *mut AnyObject = msg_send![app, connectedScenes];
        let scene: *mut AnyObject = msg_send![scenes, anyObject];
        if scene.is_null() {
            println!("{{\"qa_pencil\":\"no scene to turn\"}}");
            return;
        }
        let made: *mut AnyObject = msg_send![prefs, alloc];
        let wanted: *mut AnyObject = msg_send![made, initWithInterfaceOrientations: LANDSCAPE];
        let refused = block2::RcBlock::new(|_error: *mut AnyObject| println!("{{\"qa_pencil\":\"geometry request refused\"}}"));
        let _: () = msg_send![scene, requestGeometryUpdateWithPreferences: wanted, errorHandler: &*refused];
    }
}

/// A screen point.
fn pt(x: f32, y: f32) -> Point<Pixels> {
    point(px(x), px(y))
}

impl Workbench {
    fn qa_strokes(&self) -> serde_json::Value {
        self.live.graph.extra.get("annotations").cloned().unwrap_or(serde_json::Value::Null)
    }

    /// The words on screen now, by their place on the board and the view: each one in the canvas, as `[x, y, w, h]`
    /// in screen points.
    fn qa_words(&self) -> Vec<(String, [f32; 4])> {
        let ink = self.ink.borrow();
        let v = ink.shown();
        let (ox, oy) = (f32::from(ink.canvas.origin.x), f32::from(ink.canvas.origin.y));
        let (cw, ch) = (f32::from(ink.canvas.size.width), f32::from(ink.canvas.size.height));
        let mut words: Vec<(String, [f32; 4])> = ink
            .targets
            .iter()
            .filter_map(|r| {
                let label = self.live.graph.nodes.iter().find(|n| n.id == r.id)?.label.clone();
                let s = [ox + (r.x as f32 - v.x) * v.k, oy + (r.y as f32 - v.y) * v.k, r.w as f32 * v.k, r.h as f32 * v.k];
                (s[0] >= ox && s[1] >= oy && s[0] + s[2] <= ox + cw && s[1] + s[3] <= oy + ch).then_some((label, s.map(|x| (x * 10.0).round() / 10.0)))
            })
            .collect();
        words.sort_by(|a, b| a.0.cmp(&b.0));
        words.truncate(12);
        words
    }

    /// Draw one stroke with the tool in hand, as a drag draws it: down, along, up.
    fn qa_drag(&mut self, line: &[[f32; 2]], cx: &mut Context<Self>) {
        let mut ink = self.ink.borrow_mut();
        ink.tool_down(pt(line[0][0], line[0][1]));
        for p in &line[1..] {
            ink.tool_drag(pt(p[0], p[1]));
        }
        drop(ink);
        self.tool_up(cx);
    }

    pub(super) fn qa_pencil(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !on() {
            return;
        }
        let mut guard = CHECK.lock().expect("qa lock");
        let now = Instant::now();
        let check = guard.get_or_insert_with(|| Check { started: now, step: 0, last: now, shot: None, at: None, view: None, words: vec![], before: None, untouched: None, firsts: vec![], results: vec![] });
        if check.step >= 13 {
            return;
        }
        window.request_animation_frame();
        if now < check.last + SETTLE || (check.step == 0 && now < check.started + Duration::from_secs(4)) {
            return;
        }
        if let Some((shot, asked)) = check.shot {
            match shot_taken(shot) {
                Some(false) if now < check.last + SHOT_WAIT => return,
                Some(taken) => {
                    let seen = check.started.elapsed().as_secs_f32();
                    let r = |x: f32| (x * 10.0).round() / 10.0;
                    println!("{}", serde_json::json!({ "qa_pencil": "shot ack", "shot": shot, "asked_s": r(asked), "ack_seen_s": r(seen), "waited_s": r(seen - asked), "ack": taken }));
                    check.results.push((format!("screenshot {shot} taken"), taken));
                }
                None => {}
            }
            check.shot = None;
        }
        let at_s = check.started.elapsed().as_secs_f32();
        let size = window.viewport_size();
        let (w, h) = (f32::from(size.width), f32::from(size.height));
        let ok = |check: &mut Check, what: &str, passed: bool| check.results.push((what.to_string(), passed));
        let tool = self.rail_tool();
        let strokes = self.live.graph.annotations();
        // Everything a look prints, for an independent comparison of its picture.
        let look = |this: &Self, check: &mut Check, what: &str, shot: &'static str| {
            let ink = this.ink.borrow();
            let v = ink.shown();
            let scribble = ink.scribble.as_ref();
            let pointer = scribble.and_then(|l| l.last()).map(|p| [f32::from(ink.canvas.origin.x) + (p[0] - v.x) * v.k, f32::from(ink.canvas.origin.y) + (p[1] - v.y) * v.k]);
            println!(
                "{}",
                serde_json::json!({
                    "qa_pencil": what, "shot": shot, "at_s": (at_s * 10.0).round() / 10.0, "window_w": w, "window_h": h,
                    "zoom_percent": (v.k * 100.0 * 10.0).round() / 10.0, "view": { "k": v.k, "x": v.x, "y": v.y }, "dpr": ink.dpr, "raster_level": raster_level(v.k, ink.dpr),
                    "canvas": [f32::from(ink.canvas.origin.x), f32::from(ink.canvas.origin.y), f32::from(ink.canvas.size.width), f32::from(ink.canvas.size.height)], "insets": ink.insets,
                    "tool": format!("{:?}", this.rail_tool()), "mark_tool": ink.mark_tool, "strokes": strokes.len(),
                    "erasing": scribble.is_some() && ink.mark_tool == ERASER, "rubbing": this.rubbing.is_some(), "eraser_points": scribble.map_or(0, Vec::len), "pointer": pointer,
                    "side_panel": this.side_shown(), "double_tap_setting": this.form.saved.pencil_double_tap, "language": crate::i18n::code(),
                }),
            );
            drop(ink);
            println!("{}", serde_json::json!({ "qa_pencil": "words", "shot": shot, "words": this.qa_words() }));
            check.shot = Some((shot, at_s));
        };
        let view_now = self.ink.borrow().shown();
        let same_view = |check: &Check| check.view.is_some_and(|v| (v.k - view_now.k).abs() < 1e-4 && (v.x - view_now.x).abs() < 0.01 && (v.y - view_now.y).abs() < 0.01);
        let words_kept = |this: &Self, check: &Check| {
            let now = this.qa_words();
            !check.words.is_empty() && check.words.iter().all(|(label, r)| now.iter().any(|(l, s)| l == label && r.iter().zip(s).all(|(a, b)| (a - b).abs() <= 0.5)))
        };
        let p = check.at.as_ref().map_or([0.0, 0.0], |a| a.1);
        let erase_line = |from: f32, to: f32| -> Vec<[f32; 2]> { (0..=((to - from) / 5.0) as usize).map(|i| [p[0] + ERASE_X, p[1] + from + i as f32 * 5.0]).collect() };
        match check.step {
            // Landscape; made-up lines in the transcript panel, out at the right as when listening.
            0 => {
                ask_for_landscape();
                for (i, text) in ["周五前完成接口联调。", "灰度发布放在下周一。", "回滚演练由二组负责。"].iter().enumerate() {
                    let id = self.live.add_line(Some(["Sample Speaker A", "Sample Speaker B"][i % 2]), text, None);
                    if let Some(i) = self.live.line_index(&id) {
                        self.live.lines[i]["ms"] = serde_json::json!(1);
                    }
                }
                self.panel = Panel::Transcript;
                if !self.side_shown() {
                    self.toggle_side(cx);
                }
            }
            // The word nearest a third of the way across the board in view, zoomed to 250% about it as a pinch does;
            // three strokes in three colours below it, with the pen, as drags draw them; then the Hand.
            1 => {
                let (word, at) = {
                    let ink = self.ink.borrow();
                    let v = ink.shown();
                    let (ox, oy) = (f32::from(ink.canvas.origin.x) + ink.insets[0], f32::from(ink.canvas.origin.y) + ink.insets[1]);
                    let (uw, uh) = (f32::from(ink.canvas.size.width) - ink.insets[0] - ink.insets[2], f32::from(ink.canvas.size.height) - ink.insets[1] - ink.insets[3]);
                    let want = [ox + uw * 0.4, oy + uh * 0.3];
                    ink.targets
                        .iter()
                        .filter(|r| self.live.graph.nodes.iter().any(|n| n.id == r.id))
                        .map(|r| (r.id.clone(), [f32::from(ink.canvas.origin.x) + ((r.x + r.w / 2.0) as f32 - v.x) * v.k, f32::from(ink.canvas.origin.y) + ((r.y + r.h / 2.0) as f32 - v.y) * v.k]))
                        .min_by(|a, b| (a.1[0] - want[0]).hypot(a.1[1] - want[1]).total_cmp(&(b.1[0] - want[0]).hypot(b.1[1] - want[1])))
                        .unwrap_or_default()
                };
                let k = self.ink.borrow().shown().k;
                self.ink.borrow_mut().zoom_at(pt(at[0], at[1]), ZOOM / k);
                self.rail_take(Tool::Pen);
                for (i, dy) in STROKES.iter().enumerate() {
                    self.rail_colour(QUICK[1 + i]);
                    let line: Vec<[f32; 2]> = (0..=20).map(|j| [at[0] - STROKE_HALF + j as f32 * 12.0, at[1] + dy + if j % 2 == 0 { -6.0 } else { 6.0 }]).collect();
                    self.qa_drag(&line, cx);
                }
                self.rail_take(Tool::Hand);
                let label = self.live.graph.nodes.iter().find(|n| n.id == word).map(|n| n.label.clone()).unwrap_or_default();
                println!("{}", serde_json::json!({ "qa_pencil": "set up", "word": label, "at": at, "strokes": self.live.graph.annotations().len(), "synthetic_nodes": self.live.graph.nodes.len() }));
                ok(check, "three coloured strokes drawn with the pen", self.live.graph.annotations().len() == STROKES.len());
                check.at = Some((label, at));
            }
            // The pen, as its button on the rail takes it; then the Pencil's double tap, as UIKit hands it to the app.
            2 => {
                self.ipad.rail.pop = None;
                self.rail_take(Tool::Pen);
                self.rail_save();
                ok(check, "the pen in hand from the rail", self.rail_tool() == Some(Tool::Pen));
                self.ipad_pencil_action(crate::platform::PencilAction::DoubleTap, cx);
            }
            3 => {
                check.view = Some(view_now);
                check.words = self.qa_words();
                check.before = Some(self.qa_strokes());
                check.untouched = strokes.get(2).and_then(|s| s.points.first().copied());
                check.firsts = strokes.iter().filter_map(|s| s.points.first().copied()).collect();
                ok(check, "the double tap's setting is its default, the eraser", self.form.saved.pencil_double_tap == "eraser");
                ok(check, "a double tap puts the eraser in hand, the pen kept to come back to", tool == Some(Tool::Eraser) && self.ipad.rail.before_eraser == Some(Tool::Pen));
                ok(check, "zoomed to 250%", (view_now.k - ZOOM).abs() < 1e-3);
                ok(check, "words in view to compare", check.words.len() >= 3);
                look(self, check, "eraser in hand at 250%", "01-eraser-250");
            }
            // Down, and along past the first stroke, rubbing as it goes: not lifted.
            4 => {
                let line = erase_line(ERASE_FROM, ERASE_MID);
                let mut ink = self.ink.borrow_mut();
                ink.tool_down(pt(line[0][0], line[0][1]));
                for q in &line[1..] {
                    ink.tool_drag(pt(q[0], q[1]));
                }
                drop(ink);
                self.rub_live(false, cx);
            }
            5 => {
                let mid = self.ink.borrow().scribble.is_some() && self.rubbing.is_some();
                ok(check, "mid-drag: the eraser still down, rubbing", mid);
                // Rubbed as it goes on the session's board and the board drawn; the meeting takes it once lifted.
                let session = self.session().board().annotations();
                let drawn = self.ink.borrow().graph.as_ref().map(|g| g.annotations()).unwrap_or_default();
                let which = |list: &[alcyo_board::graph::Annotation]| check.firsts.iter().map(|p0| list.iter().any(|s| s.points.first() == Some(p0))).collect::<Vec<_>>();
                let (in_session, in_drawn, in_meeting) = (which(&session[..]), which(&drawn[..]), which(&strokes[..]));
                println!(
                    "{}",
                    serde_json::json!({ "qa_pencil": "mid-drag strokes", "session": session.len(), "drawn": drawn.len(), "meeting": strokes.len(),
                        "kept_in_session": in_session, "kept_in_drawn": in_drawn, "kept_in_meeting": in_meeting })
                );
                let three = check.firsts.len() == STROKES.len();
                let first_gone = |kept: &[bool], len: usize| three && kept == [false, true, true] && len == STROKES.len() - 1;
                let rubbed = first_gone(&in_session, session.len()) && first_gone(&in_drawn, drawn.len());
                let held = three && in_meeting.iter().all(|k| *k) && strokes.len() == STROKES.len();
                ok(check, "mid-drag: the first stroke already gone, two left, on the session's board and the board drawn", rubbed);
                ok(check, "mid-drag: the meeting still holds all three until the eraser lifts", held);
                ok(check, "mid-drag: the view and the words as they were", same_view(check) && words_kept(self, check));
                look(self, check, "erasing, not lifted", "02-erasing");
            }
            // On through the second stroke, and up.
            6 => {
                let line = erase_line(ERASE_MID, ERASE_TO);
                let mut ink = self.ink.borrow_mut();
                for q in &line[1..] {
                    ink.tool_drag(pt(q[0], q[1]));
                }
                drop(ink);
                self.rub_live(false, cx);
                self.tool_up(cx);
            }
            7 => {
                let kept = check.untouched.is_some_and(|p0| strokes.iter().any(|s| s.points.first() == Some(&p0)));
                ok(check, "lifted: the two strokes it crossed gone, the third kept", strokes.len() == 1 && kept && self.ink.borrow().scribble.is_none() && self.rubbing.is_none());
                ok(check, "lifted: the view and the words as they were", same_view(check) && words_kept(self, check));
                look(self, check, "lifted", "03-released");
            }
            // The second double tap, back to the pen; one undo.
            8 => {
                self.ipad_pencil_action(crate::platform::PencilAction::DoubleTap, cx);
                ok(check, "a second double tap gives back the pen", self.rail_tool() == Some(Tool::Pen));
                self.step(false, cx);
            }
            9 => {
                ok(check, "one undo brings back what was rubbed out, as it was", check.before.as_ref() == Some(&self.qa_strokes()) && strokes.len() == STROKES.len());
                ok(check, "after undo: the view and the words as they were", same_view(check) && words_kept(self, check));
                look(self, check, "pen back, undone", "04-pen-undone");
            }
            _ => {
                let failed = check.results.iter().filter(|r| !r.1).count();
                let expected = CHECKS + if std::env::var_os("ALCYO_DATA").is_some() { SHOTS } else { 0 };
                let all = if w > h && failed == 0 && check.results.len() == expected { "verified" } else { "NOT VERIFIED" };
                let steps: serde_json::Map<String, serde_json::Value> = check.results.iter().map(|(what, ok)| (what.clone(), (if *ok { "verified" } else { "NOT VERIFIED" }).into())).collect();
                println!(
                    "{}",
                    serde_json::json!({
                        "qa_pencil": "done", "window_w": w, "window_h": h, "language": crate::i18n::code(), "steps": steps, "checked": check.results.len(),
                        "expected": expected, "failed": failed, "all": all,
                        "simulated": "the double tap is handed to ipad_pencil_action and the drag to tool_down/tool_drag/rub_live/tool_up: not a real Pencil on a real iPad",
                    })
                );
                check.step = 13;
                return;
            }
        }
        check.step += 1;
        check.last = Instant::now();
    }
}
