//! A one-off check on the iOS simulator only, never in an app anyone installs: with `ALCYO_QA_KEYBOARD=1` set (the
//! ipados-oldest workflow's keyboard run), the window is asked to turn to landscape, and, through the app's own
//! paths, the Rename alert of the second of two made-up speakers is opened, Return given in it with the first's name
//! (no merge) and then with a new one (a rename, the board given the keys back); then five made-up notes (`K`, the blue ↳ notes) under one
//! made-up topic are put on the board, those five alone circled, the circle's request
//! field is opened and given "合为一个主题「出门准备」", Return reads it here (no model) into the one-topic alert, that
//! is made as its button makes it (the board given the keys back), and one undo is taken. Each look, at least three seconds after its step and before the next, prints the
//! window, what the system says the keyboard covers (`ime.bottom`) and which field has focus, with the name of the
//! screenshot taken of it; what the board holds is read from the meeting itself. Nothing about the keyboard or the
//! layout is changed or made up here.

use super::ipad_circle_edit::Press;
use super::ipad_speakers::SpeakerAlert;
use super::*;
use std::sync::Mutex;

/// How far the check has got, from the first frame, and what it found.
struct Check {
    started: Instant,
    step: u8,
    /// When the last step was taken or looked at: the next waits from then, however slow the frames between.
    last: Instant,
    /// The screenshot asked for at the last look, and when (seconds from the start), until the workflow says it has
    /// it (`shot_taken`).
    shot: Option<(&'static str, f32)>,
    /// The board with the notes, before they were made one topic.
    before_join: Option<Graph>,
    /// Model requests asked for before the circle: none should be asked while it runs.
    asked_before: u64,
    results: Vec<(String, bool)>,
    /// What a look that wants the keyboard read for it when it first could ([`KEYBOARD_WAIT`]).
    first_ime: Option<f32>,
}

/// How long a step's result is left on screen before it is looked at, and a look before the next step: at least this,
/// from when each actually was.
const SETTLE: Duration = Duration::from_secs(3);
/// How long a look waits for its screenshot before it is counted as missing and the check goes on, by the monotonic
/// clock (`Instant`): a macOS runner was seen taking 14 to 32 seconds for one, and once 104 (iPadOS 17, 08-undo).
const SHOT_WAIT: Duration = Duration::from_secs(210);
/// How long, from its step, a look that wants the keyboard (01, 04) waits for it to be up: it looks as soon as it is,
/// and never before `SETTLE`. A simulator was seen with none at 3.6 s and the keyboard in the screenshot at 7 s (run
/// 50336887296). Past this it looks anyway and the check fails as it reads: waiting is never counted as passing.
const KEYBOARD_WAIT: Duration = Duration::from_secs(15);
/// The looks, each with its screenshot, in order: the workflow and the summary count them.
const SHOTS: usize = 9;
/// The checks besides the screenshots: the ten of the circle made one topic and undone, and four of the rename.
const CHECKS: usize = 14;

/// Whether the workflow has taken `shot`: it leaves `shot-<name>` in the check's data folder once the picture is
/// saved. Without the folder (not the workflow), only the wait.
fn shot_taken(shot: &str) -> Option<bool> {
    let data = std::env::var_os("ALCYO_DATA")?;
    Some(std::path::Path::new(&data).join(format!("shot-{shot}")).exists())
}

static CHECK: Mutex<Option<Check>> = Mutex::new(None);

/// Made-up names, nobody's: A stays as it is; B is renamed, first to A's name, then to `RENAMED`.
const SPEAKERS: [&str; 2] = ["Sample Speaker A", "Sample Speaker B"];
const RENAMED: &str = "Sample Speaker C";
/// A made-up topic, and made-up notes on it, nothing anyone said.
const PARENT: &str = "周末出游";
const NOTES: [&str; 5] = ["带钥匙", "关窗", "带雨伞", "关灯", "带水杯"];
const REQUEST: &str = "合为一个主题「出门准备」";
const TOPIC: &str = "出门准备";

fn on() -> bool {
    std::env::var("ALCYO_QA_KEYBOARD").is_ok_and(|v| v == "1")
}

/// Ask the scene for landscape, as a turn of the device would: iPadOS 16's geometry request.
fn ask_for_landscape() {
    use objc2::msg_send;
    use objc2::runtime::{AnyClass, AnyObject};
    // UIInterfaceOrientationMaskLandscape: left and right.
    const LANDSCAPE: usize = (1 << 3) | (1 << 4);
    let (Some(app), Some(prefs)) = (AnyClass::get(c"UIApplication"), AnyClass::get(c"UIWindowSceneGeometryPreferencesIOS")) else {
        println!("{{\"qa_keyboard\":\"no geometry request on this system\"}}");
        return;
    };
    // SAFETY: plain UIKit calls on the main thread (a frame is drawn there), each on what the one before gave.
    unsafe {
        let app: *mut AnyObject = msg_send![app, sharedApplication];
        let scenes: *mut AnyObject = msg_send![app, connectedScenes];
        let scene: *mut AnyObject = msg_send![scenes, anyObject];
        if scene.is_null() {
            println!("{{\"qa_keyboard\":\"no scene to turn\"}}");
            return;
        }
        let made: *mut AnyObject = msg_send![prefs, alloc];
        let wanted: *mut AnyObject = msg_send![made, initWithInterfaceOrientations: LANDSCAPE];
        // A refused request is said, with UIKit's own words, rather than passing unseen.
        let refused = block2::RcBlock::new(|error: *mut AnyObject| {
            let words = if error.is_null() {
                String::new()
            } else {
                let text: *mut AnyObject = msg_send![error, localizedDescription];
                let utf8: *const std::ffi::c_char = if text.is_null() { std::ptr::null() } else { msg_send![text, UTF8String] };
                if utf8.is_null() { String::new() } else { std::ffi::CStr::from_ptr(utf8).to_string_lossy().into_owned() }
            };
            println!("{}", serde_json::json!({ "qa_keyboard": "geometry request refused", "error": words }));
        });
        let _: () = msg_send![scene, requestGeometryUpdateWithPreferences: wanted, errorHandler: &*refused];
    }
}

/// The app's speech recognition permission as the system has it now, without asking: 0 not determined, 1 denied,
/// 2 restricted, 3 authorized. Not determined at the end of a run that never listened means nothing asked for it.
fn speech_permission() -> String {
    use objc2::msg_send;
    use objc2::runtime::AnyClass;
    let Some(class) = AnyClass::get(c"SFSpeechRecognizer") else { return "unknown (Speech not loaded)".into() };
    // SAFETY: a class method that only reads the status.
    let status: isize = unsafe { msg_send![class, authorizationStatus] };
    match status {
        0 => "not determined".into(),
        1 => "denied".into(),
        2 => "restricted".into(),
        3 => "authorized".into(),
        other => format!("unknown ({other})"),
    }
}

impl Workbench {
    /// Which of the check's fields has focus now.
    fn qa_focused(&self, window: &Window, cx: &App) -> &'static str {
        let has = |field: &Entity<InputState>| gpui_kit::Focusable::focus_handle(field.read(cx), cx).is_focused(window);
        if self.focus.is_focused(window) {
            "board"
        } else if has(&self.speaker_name) {
            "rename"
        } else if has(&self.circle_request) {
            "circle request"
        } else if has(&self.join_title) {
            "topic name"
        } else {
            "none"
        }
    }

    /// The notes' ids, as the board has them.
    fn qa_notes(&self) -> Vec<String> {
        NOTES.iter().filter_map(|label| self.live.graph.nodes.iter().find(|n| n.label == *label).map(|n| n.id.clone())).collect()
    }

    /// The five, each a note (`Kind::Note`) under `parent`, as the board has them.
    fn qa_notes_under(&self, parent: Option<&str>) -> bool {
        let graph = &self.live.graph;
        NOTES.iter().all(|label| graph.nodes.iter().any(|n| n.label == *label && n.kind == Kind::Note && parent.is_some() && n.parent.as_deref() == parent))
    }

    /// The made-up topic's id, as the board has it.
    fn qa_parent(&self) -> Option<String> {
        self.live.graph.nodes.iter().find(|n| n.label == PARENT).map(|n| n.id.clone())
    }

    /// One step of the check, each frame while it runs. Steps that do something (even) and looks (odd) take turns: a
    /// look comes at least `SETTLE` after its step, so the screen has settled, and says the screenshot to take; the
    /// next step waits at least `SETTLE` after the look, and for the screenshot, so the picture is of what was
    /// measured and never of the step after.
    pub(super) fn qa_keyboard(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !on() {
            return;
        }
        let mut check = CHECK.lock().expect("qa lock");
        let now = Instant::now();
        let check = check.get_or_insert_with(|| Check { started: now, step: 0, last: now, shot: None, before_join: None, asked_before: 0, results: vec![], first_ime: None });
        if check.step >= 19 {
            return;
        }
        window.request_animation_frame();
        if now < check.last + SETTLE || (check.step == 0 && now < check.started + Duration::from_secs(4)) {
            return;
        }
        // A step after a look waits for its screenshot too; past SHOT_WAIT it is counted missing, never taken as had.
        if let Some((shot, asked)) = check.shot {
            match shot_taken(shot) {
                Some(false) if now < check.last + SHOT_WAIT => return,
                Some(taken) => {
                    let seen = check.started.elapsed().as_secs_f32();
                    let r = |x: f32| (x * 10.0).round() / 10.0;
                    println!("{}", serde_json::json!({ "qa_keyboard": "shot ack", "shot": shot, "asked_s": r(asked), "ack_seen_s": r(seen), "waited_s": r(seen - asked), "ack": taken }));
                    check.results.push((format!("screenshot {shot} taken"), taken));
                }
                None => {}
            }
            check.shot = None;
        }
        let at = check.started.elapsed().as_secs_f32();
        let size = window.viewport_size();
        let (w, h, ime) = (f32::from(size.width), f32::from(size.height), f32::from(window.insets().ime.bottom));
        let focused = self.qa_focused(window, cx);
        // The two looks the keyboard is asked for at: wait for it, up to KEYBOARD_WAIT from the step, and say how long
        // it took past SETTLE, and what was read first, when it was not up at once.
        if matches!(check.step, 3 | 9) {
            let first = *check.first_ime.get_or_insert(ime);
            let waited = now - check.last;
            if ime <= 0.0 && waited < KEYBOARD_WAIT {
                return;
            }
            if first <= 0.0 {
                let r = |x: f32| (x * 10.0).round() / 10.0;
                println!("{}", serde_json::json!({ "qa_keyboard": "keyboard wait", "step": check.step, "first_ime_bottom": first, "ime_bottom": ime, "focused": focused, "waited_s": r(waited.as_secs_f32()), "limit_s": KEYBOARD_WAIT.as_secs(), "timed_out": ime <= 0.0 }));
            }
            check.first_ime = None;
        }
        // Every look has the window, the keyboard and the focus as they are, and names the screenshot to take of it.
        let look = |check: &mut Check, what: &str, shot: &'static str| {
            println!("{}", serde_json::json!({ "qa_keyboard": what, "shot": shot, "at_s": (at * 10.0).round() / 10.0, "window_w": w, "window_h": h, "ime_bottom": ime, "focused": focused, "language": crate::i18n::code() }));
            check.shot = Some((shot, at));
        };
        let ok = |check: &mut Check, what: &str, passed: bool| check.results.push((what.to_string(), passed));
        let speakers = self.live.speakers();
        let has_speaker = |name: &str| speakers.iter().any(|n| n == name);
        match check.step {
            0 => {
                ask_for_landscape();
                for (i, name) in SPEAKERS.iter().enumerate() {
                    self.live.add_line(Some(name), &format!("Sample line {}.", i + 1), None);
                }
            }
            1 => look(check, "start", "00-start"),
            // B's Rename alert, as its menu opens it: its field takes focus as a tap gives it.
            2 => self.open_speaker_alert(SpeakerAlert::Rename(SPEAKERS[1].to_string()), window, cx),
            3 => {
                look(check, "rename alert", "01-rename");
                ok(check, "rename field focused with keyboard", self.speaker_alert.is_some() && focused == "rename" && ime > 0.0);
            }
            // A's name typed, and Return, as the keyboard gives it (speaker_alert_return): a merge, which only Merge,
            // tapped, makes.
            4 => {
                self.speaker_name.update(cx, |state, cx| state.set_value(SPEAKERS[0], window, cx));
                self.speaker_alert_return(window, cx);
            }
            5 => {
                look(check, "rename to a name someone has, Return", "02-rename-taken");
                ok(check, "Return with A's name merges nothing: A and B both there, B's alert still up", has_speaker(SPEAKERS[0]) && has_speaker(SPEAKERS[1]) && self.speaker_alert == Some(SpeakerAlert::Rename(SPEAKERS[1].to_string())));
            }
            // A new name, and Return: B renamed, the alert closed.
            6 => {
                self.speaker_name.update(cx, |state, cx| state.set_value(RENAMED, window, cx));
                self.speaker_alert_return(window, cx);
            }
            7 => {
                look(check, "renamed by Return", "03-renamed");
                ok(check, "Return renames B alone: B now C, A as it was", has_speaker(SPEAKERS[0]) && !has_speaker(SPEAKERS[1]) && has_speaker(RENAMED));
                ok(check, "the Rename alert closed, the board has the keys", self.speaker_alert.is_none() && focused == "board");
            }
            // A topic with five notes on it (K, as the model notes on a thing), put on the board as an edit puts it;
            // the five alone circled, not their topic; the circle's request field opened.
            8 => {
                self.speaker_alert = None;
                let mut graph = self.live.graph.clone();
                let ops: String = std::iter::once(format!("T 「{PARENT}」\n")).chain(NOTES.iter().map(|n| format!("K 「{PARENT}」 「{n}」\n"))).collect();
                graph.apply(&parse_ops(&ops));
                self.session().set_graph(graph.clone());
                self.board_edited(graph, cx);
                let notes = self.qa_notes();
                let parent = self.qa_parent();
                ok(check, "five notes (Kind::Note) under the topic, on the board", notes.len() == NOTES.len() && self.qa_notes_under(parent.as_deref()));
                self.ink.borrow_mut().pointed = notes;
                check.asked_before = self.lasso_seq;
                self.open_circle_edit(window, cx);
            }
            9 => {
                look(check, "circle request field", "04-circle-field");
                let notes = self.qa_notes();
                let parent = self.qa_parent();
                let pointed = self.ink.borrow().pointed.clone();
                ok(check, "the five notes alone circled, not their topic", pointed == notes && notes.len() == NOTES.len() && parent.is_some_and(|p| !pointed.contains(&p)));
                ok(check, "circle request field focused with keyboard", self.circle_edit.is_some() && focused == "circle request" && ime > 0.0);
            }
            10 => self.circle_request.update(cx, |state, cx| state.set_value(REQUEST, window, cx)),
            11 => {
                look(check, "request typed", "05-typed");
                ok(check, "the request in the field, the keyboard still up", self.circle_request.read(cx).value().to_string() == REQUEST && focused == "circle request" && ime > 0.0);
            }
            // Return, as the keyboard gives it: read here, so the one-topic alert opens with the name.
            12 => self.send_circle_edit(Press::Key, window, cx),
            13 => {
                look(check, "one-topic alert", "06-join");
                let name = self.join_title.read(cx).value().to_string();
                ok(check, "one-topic alert open with the name, by Return, asking no model", self.join.is_some() && self.circle_edit.is_none() && name == TOPIC && self.lasso_seq == check.asked_before);
                ok(check, "topic name field focused with keyboard", focused == "topic name" && ime > 0.0);
            }
            // Made as the alert's button makes it: the change, then the board given the keys if no card is left up.
            14 => {
                check.before_join = Some(self.live.graph.clone());
                self.apply_join(cx);
                self.ipad_card_closed(window, cx);
            }
            15 => {
                look(check, "made one topic", "07-made");
                let graph = &self.live.graph;
                let parent = self.qa_parent();
                let made = graph.nodes.iter().find(|n| n.label == TOPIC);
                let topic = made.map(|n| n.id.clone());
                let made_under = made.and_then(|n| n.parent.clone());
                let under: Vec<(String, String)> = topic.as_deref().map_or(vec![], |t| graph.children(t).map(|n| (n.label.clone(), format!("{:?}", n.kind))).collect());
                println!("{}", serde_json::json!({ "qa_keyboard": "board after", "parent": parent, "topic": topic, "topic_under": made_under, "under_topic": under }));
                ok(check, "the five, still notes, are under 「出门准备」, and it under the topic they were on", topic.is_some() && parent.is_some() && made_under == parent && self.qa_notes_under(topic.as_deref()) && under.len() == NOTES.len());
                ok(check, "still no model asked", self.lasso_seq == check.asked_before);
                ok(check, "the one-topic alert closed, the board has the keys", self.join.is_none() && focused == "board");
            }
            // One undo, as the undo button takes it.
            16 => self.step(false, cx),
            17 => {
                look(check, "one undo", "08-undo");
                ok(check, "one undo gives back the board as it was", check.before_join.as_ref() == Some(&self.live.graph));
            }
            // Every step and screenshot counted: any one not verified, or the window not in landscape, and so is all.
            _ => {
                let landscape = if w > h { "verified" } else { "NOT VERIFIED (window is not landscape)" };
                let steps: serde_json::Map<String, serde_json::Value> = check.results.iter().map(|(what, ok)| (what.clone(), (if *ok { "verified" } else { "NOT VERIFIED" }).into())).collect();
                let failed = check.results.iter().filter(|r| !r.1).count();
                // Every check, and every screenshot when the workflow takes them: fewer is a check that never ran.
                let expected = CHECKS + if std::env::var_os("ALCYO_DATA").is_some() { SHOTS } else { 0 };
                let all = if w > h && failed == 0 && check.results.len() == expected { "verified" } else { "NOT VERIFIED" };
                println!("{}", serde_json::json!({ "qa_keyboard": "done", "window_w": w, "window_h": h, "landscape": landscape, "language": crate::i18n::code(), "chinese": crate::i18n::chinese(), "system_locale": sys_locale::get_locale(), "steps": steps, "checked": check.results.len(), "expected": expected, "failed": failed, "speech_permission": speech_permission(), "all": all }));
            }
        }
        check.step += 1;
        check.last = Instant::now();
    }
}
