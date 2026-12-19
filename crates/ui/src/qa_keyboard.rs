//! A one-off check on the iOS simulator only, never in an app anyone installs: with `ALCYO_QA_KEYBOARD=1` set (the
//! ipados-oldest workflow's keyboard run), the window is asked to turn to landscape, and, through the app's own
//! paths, the Rename alert of the second of two made-up speakers is opened, the first's name typed in it with Return
//! (no merge) and then a new one (a rename, the board given the keys back); then five made-up notes (`K`, the blue ↳
//! notes) under one made-up topic are put on the board, those five alone circled, the circle's request field is
//! opened, "这是同一件事的不同方面，不要把这些内容删除，合为一个主题「出门准备」" typed in it (the request that, on the
//! iPad, once read as removing all five, or as no name), and Return reads it (no model) into the one-topic alert: no
//! removal shown, nothing beside it changed. Named by the request, it opens on its outline with the keyboard down and nothing made; its name field is then focused as a
//! tap on it gives it, the keyboard comes up and the name is typed again; it is made as its button makes it (the board
//! given the keys back), and one undo is taken. Last, the same five circled, the alert as the card's button opens it,
//! with no name: its field types at once; the name typed, Cancel, nothing made. Then two made-up top-level topics,
//! one with twelve notes and one with two, are put on the board, those two titles alone circled, and the one-topic
//! alert opened with a name already given: its preview is looked at (seventeen rows, the keyboard down), it is made,
//! and one undo takes the board back as it was. Then a formula: the made-up topic selected, its bar looked at, its
//! Formula button's field opened (the keyboard up, the card and its check on screen above it), `30 \times 4 + 40 =
//! \boxed{160}` typed and put there by Return, the one formula read back from the board under the topic, and one undo;
//! last, the field opened again, a composition left unfinished in it, and a new meeting started: nothing put in either,
//! the field emptied of it, and the keys back with the board. Then a note from the circle card, in that new meeting:
//! two made-up top-level topics put on the board and both circled, the card's Note taken as its button takes it
//! (`ipad_note_tapped`, called here, no tap made up): only its field opens, for the first of the two, the board as it
//! was; made-up words with 删除 and brackets typed, nothing put there; cancelled as Escape cancels it, nothing left;
//! Note again, the words typed and put there by Return: one note (`K`) under the first alone, as typed, and one undo;
//! last, Note again, a composition left in it, and a new meeting: nothing put in either. Then, in that meeting, the
//! same words already a note under the second of the two, both circled and Note taken again: the words typed and
//! Return given, refused as on the board already, said so on screen, the draft kept in its field with the keys and
//! the keyboard, nothing read as a command and the board as it was; then more typed after them where they are and
//! Return: one note under the first, as typed, and one undo. Last, names written differently only in case, marks or
//! spaces: three made-up topics put on the board; the first selected and its pencil taken as the button takes it
//! (`start_label`, called here, no tap made up), the caret put at the end of its words and "？" typed, then Return:
//! kept as typed; the second likewise, "API 预案" typed over "Api 预案": kept as typed; the third alone circled, its
//! request field opened, "改名为示例名单" typed and Return: the preview, Apply as its button takes it
//! (`apply_circle_edit`, called here), the name as typed, then one undo gives the board back.
//! Last, Settings on its Board model tab, the remote model's Model field focused as a tap gives it: with the Chinese
//! keyboard up, a word composed after what is there, then the sheet, its header and Done read clear of the keyboard
//! by the sheet's own measures and the field as drawn; the page scrolled by a pan given as the app gets one; General
//! and then Board model tapped where the tabs are drawn, the field giving its keys up and keeping its draft; the field
//! focused again and the keyboard put away by UIKit as its hide key does; last, Done tapped: the sheet gone, the board
//! with the keys, the draft still in the field. Taps and the pan go in as the app's own touches do
//! (`dispatch_event`, after the frame).
//! Everything typed, Return included,
//! goes in as the software keyboard's Chinese input gives it: to UIKit's first responder, through its UITextInput,
//! marked text (`setMarkedText:selectedRange:`) and then the text (`insertText:`), and Return as `insertText:` of a
//! line break, each on a later turn of the main run loop, never inside a frame ([`type_keys`]). Nothing is set in a
//! field, nor Return called, by the app's own functions. Each look, at least three seconds after its step and before the next, prints the
//! window, what the system says the keyboard covers (`ime.bottom`) and which field has focus, with the name of the
//! screenshot taken of it; what the board holds is read from the meeting itself. Nothing about the keyboard or the
//! layout is changed or made up here.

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
    /// The meeting left with a formula's field open and a composition unfinished: its id and its board then.
    left: Option<(String, Graph)>,
    /// Whether the circle's rename was applied in the round being checked: only then is it undone, so a rename never
    /// applied never takes back the step before it.
    applied: bool,
    /// Settings: the Model field's top before the page was scrolled, and its words as typed there.
    settings_y: Option<f32>,
    draft: Option<String>,
    /// Before the new meeting's dialog: the meeting open, how many meetings, and the panel.
    who_before: Option<(String, usize, Panel)>,
}

/// How long a step's result is left on screen before it is looked at, and a look before the next step: at least this,
/// from when each actually was.
const SETTLE: Duration = Duration::from_secs(3);
/// How long a look waits for its screenshot before it is counted as missing and the check goes on, by the monotonic
/// clock (`Instant`): a macOS runner was seen taking 14 to 32 seconds for one, and once 104 (iPadOS 17, 08-undo).
const SHOT_WAIT: Duration = Duration::from_secs(210);
/// How long, from its step, a look that wants the keyboard (01, 04, 06b, 09) waits for it to be up, or 06 for it to be
/// down: it looks as soon as it is, and never before `SETTLE`. A simulator was seen with none at 3.6 s and the keyboard in the screenshot at 7 s (run
/// 50336887296). Past this it looks anyway and the check fails as it reads: waiting is never counted as passing.
const KEYBOARD_WAIT: Duration = Duration::from_secs(15);
/// How long, from its step, the step after keys waits for the last of them to be given: each is given on a later turn
/// of the main run loop, and a slow simulator was seen giving a Return after the look that checks it (asked 4, done 3).
/// It goes on as soon as all are given, or one stopped the rest; past this it goes on anyway and the check fails as it
/// reads: waiting is never counted as passing.
const KEYS_WAIT: Duration = Duration::from_secs(60);
/// The looks, each with its screenshot, in order: the workflow and the summary count them.
const SHOTS: usize = 41;
/// The checks besides the screenshots: twelve of the circle made one topic and undone, four of the rename, four of
/// the typing through UIKit (02, 03, 05, 06), three of the name typed again (06b, 06c), and four of the alert opened
/// with no name (09, 10, cancelled), and eight of two titles made one ([`TWO`]: on the board, the preview, made,
/// undone), and nineteen of the formula (selected, its bar, the field, typed, put there and its bar gone, undone,
/// opened again, a composition left, and the meeting changed: nothing put anywhere, no card, the field emptied and
/// the board given the keys), and eighteen of the note from the circle card (the two circled; its field, typed,
/// cancelled, opened again, put there as one note and its card gone, undone, a composition left, and the meeting
/// changed: nothing put anywhere, the field emptied and the board given the keys), and nine of a note already on the
/// board (on the board; typed, its draft kept, said, the card on screen; more typed, put there, closed; undone), and
/// eight of names written differently (on the board; "？" added; "API" typed and kept; the circle's rename typed and
/// read here; applied as typed; undone), and two of the first's pencil taken (its name, focus and keyboard; its card
/// on screen), and eight of the circle's rename again with its Return a step after its words (circled and opened;
/// typed, still typing; Return, read here; the card's Preview; applied; undone).
/// And, with no screenshot, fourteen of Return over the circle's rename twice and a space after it (circled and
/// opened; Return, read here; Return again, nothing more; a space: the preview gone, Apply doing nothing; the words
/// back, still to read; Return, read here; applied; undone), each key typed through UIKit counted too.
/// And seventeen of Settings under the keyboard (the field focused with it; typed, the words, the sheet and its
/// header clear of the keyboard, the field shown above it; scrolled, still typing; General tapped, the keys given up
/// to nothing, the keyboard down and the sheet whole again, the draft kept; Board model tapped back, the draft there;
/// focused again; the keyboard put away, the draft kept; Done tapped, the board with the keys, the draft kept).
/// And three of the new meeting's "who is in it" dialog, opened as its New meeting buttons open it (up, as it starts,
/// the meeting as it was; nothing listening; closed by a tap beside it, no meeting made). Its Start and Skip are not
/// tapped: where they are depends on what the card holds, which nothing here can read without guessing.
const CHECKS: usize = 133;

/// Whether the workflow has taken `shot`: it leaves `shot-<name>` in the check's data folder once the picture is
/// saved. Without the folder (not the workflow), only the wait.
fn shot_taken(shot: &str) -> Option<bool> {
    let data = std::env::var_os("ALCYO_DATA")?;
    Some(std::path::Path::new(&data).join(format!("shot-{shot}")).exists())
}

static CHECK: Mutex<Option<Check>> = Mutex::new(None);

/// Made-up names, nobody's: A stays as it is; B is renamed, first to A's name, then to `RENAMED`. Chinese, so typing
/// them goes through a composition as the Chinese keyboard's does.
const SPEAKERS: [&str; 2] = ["示例甲", "示例乙"];
const RENAMED: &str = "示例丙";
/// A made-up topic, and made-up notes on it, nothing anyone said.
const PARENT: &str = "周末出游";
const NOTES: [&str; 5] = ["带钥匙", "关窗", "带雨伞", "关灯", "带水杯"];
/// Typed over the five, as typed on the iPad (f71f61f, 2026-12-19): its "不" of 不同 and its "不要…删除" are no part
/// of what it asks, which is one topic named 出门准备.
const REQUEST: &str = "这是同一件事的不同方面，不要把这些内容删除，合为一个主题「出门准备」";
const TOPIC: &str = "出门准备";
/// Two made-up top-level topics, the first with twelve notes and the second with two, made one under a name given.
const TWO: [(&str, &[&str]); 2] = [("采购水果", &["苹果", "香蕉", "橙子", "葡萄", "西瓜", "草莓", "芒果", "菠萝", "桃子", "梨子", "樱桃", "柠檬"]), ("例会安排", &["定议程", "发纪要"])];
const TWO_NAME: &str = "本月清单";
/// A made-up formula, put under the made-up topic as typed, every character of it.
const FORMULA: &str = r"30 \times 4 + 40 = \boxed{160}";
/// The rows the alert lays out at first (ipad_join's OUTLINE_PAGE): the preview's seventeen are all laid out.
const OUTLINE_FIRST: usize = 200;
/// Two made-up top-level topics a note is asked for over, both circled: it goes under the first.
const NOTED: [&str; 2] = ["示例经费", "示例采集"];
/// Made-up words for the note, typed as they are: a command word and brackets in them, which are only words.
const NOTE: &str = "预算明天下午定（不要删除）";
/// Made-up words typed after the note's, where they are in its field, once it was refused as on the board already.
const NOTE_MORE: &str = "，周五再议";
/// Made-up topics whose names are written again differently only in case, marks or spaces: as on the board, and as
/// typed (the first by adding "？" at its end).
const SPELLED: [(&str, &str); 3] = [("沿途提醒", "沿途提醒？"), ("Api 预案", "API 预案"), ("示例 名单", "示例名单")];
/// The third's rename, typed over the circle: read here, with no model.
const SPELL_REQUEST: &str = "改名为示例名单";

/// What the circle's field said to the board (Return, a change of its text), in order, each with the request's phase
/// as the card left it after (`app.rs`'s subscription, on the simulator only).
static CIRCLE_EVENTS: Mutex<Vec<(&'static str, String)>> = Mutex::new(Vec::new());

/// Note what the circle's field said, and the phase the card's own handler left the request at.
pub(super) fn note_circle_event(event: &InputEvent, this: &Workbench) {
    if !on() {
        return;
    }
    let name = match event {
        InputEvent::PressEnter { .. } => "enter",
        InputEvent::Change => "change",
        _ => return,
    };
    CIRCLE_EVENTS.lock().expect("circle events lock").push((name, this.qa_circle_phase()));
}

/// What the circle's field said since last asked, said and forgotten.
fn circle_events(what: &str) {
    let events = std::mem::take(&mut *CIRCLE_EVENTS.lock().expect("circle events lock"));
    println!("{}", serde_json::json!({ "qa_keyboard": "circle field events", "what": what, "events": events.iter().map(|(e, phase)| [*e, phase.as_str()]).collect::<Vec<_>>() }));
}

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

/// One key of the software keyboard, as UIKit gives it to the text input it has focused.
#[derive(Clone, Debug)]
enum Key {
    /// All of the field's text selected (`setSelectedTextRange:` of the document), so what is typed replaces it.
    SelectAll,
    /// A composition under way, as pinyin being typed shows (`setMarkedText:selectedRange:`).
    Mark(&'static str),
    /// Text committed (`insertText:`); a line break is the Return key.
    Insert(&'static str),
    /// The caret at the end of the field's text (`setSelectedTextRange:`, empty), as a tap after the last word puts it.
    End,
    /// The keyboard put away as its hide key puts it away: the first responder resigns.
    Resign,
}

/// What the keys asked for last did, from the main run loop's later turns, for the look after to check.
#[derive(Default)]
struct Typing {
    asked: usize,
    done: usize,
    /// The first responder's class, and whether it adopts UITextInput, as each key found it.
    responders: Vec<(String, bool)>,
    /// Whether marked text was there after a Mark, and gone after the Insert that followed it.
    marked: Option<bool>,
    unmarked: Option<bool>,
    error: Option<String>,
    /// A step was held for these keys (`KEYS_WAIT`), and whether the wait ran out: then not held again for them.
    held: bool,
    gave_up: bool,
}

static TYPING: Mutex<Option<Typing>> = Mutex::new(None);

impl Typing {
    /// Every key given to a UITextInput first responder, any composition shown and then committed.
    fn verified(&self) -> bool {
        self.error.is_none() && self.done == self.asked && !self.responders.is_empty() && self.responders.iter().all(|(_, input)| *input) && self.marked != Some(false) && self.unmarked != Some(false)
    }

    /// Keys still to be given: none stopped the rest, and the wait has not run out.
    fn pending(&self) -> bool {
        self.error.is_none() && self.done < self.asked && !self.gave_up
    }

    fn said(&self) -> serde_json::Value {
        serde_json::json!({ "asked": self.asked, "done": self.done, "responders": self.responders.iter().map(|(c, i)| format!("{c}{}", if *i { " (UITextInput)" } else { "" })).collect::<Vec<_>>(), "marked_shown": self.marked, "marked_committed": self.unmarked, "error": self.error })
    }
}

/// An NSRange, as `setMarkedText:selectedRange:` takes it: in UTF-16 units.
#[repr(C)]
#[derive(Clone, Copy)]
struct Utf16Range {
    location: usize,
    length: usize,
}

// SAFETY: laid out as Foundation's NSRange, two NSUIntegers.
unsafe impl objc2::encode::Encode for Utf16Range {
    const ENCODING: objc2::encode::Encoding = objc2::encode::Encoding::Struct("_NSRange", &[usize::ENCODING, usize::ENCODING]);
}

/// Give `keys` to whatever text input UIKit has as first responder, one on each later turn of the main run loop: queued
/// on the main operation queue, so none runs inside this frame, with the window and the Workbench in use. A key that
/// finds no first responder taking text stops the rest and says so: nothing is typed any other way.
fn type_keys(keys: Vec<Key>) {
    *TYPING.lock().expect("typing lock") = Some(Typing { asked: keys.len(), ..Typing::default() });
    queue_keys(keys.into());
}

fn queue_keys(mut keys: std::collections::VecDeque<Key>) {
    use objc2::msg_send;
    use objc2::runtime::{AnyClass, AnyObject};
    let Some(key) = keys.pop_front() else { return };
    let Some(queue) = AnyClass::get(c"NSOperationQueue") else {
        note_typing(|t| t.error = Some("no NSOperationQueue".into()));
        return;
    };
    let rest = std::cell::Cell::new(Some(keys));
    let key = std::cell::Cell::new(Some(key));
    let block = block2::RcBlock::new(move || {
        let (Some(key), Some(rest)) = (key.take(), rest.take()) else { return };
        // SAFETY: on the main queue, so the main thread, outside any frame; UIKit calls on the views it has.
        if unsafe { press(&key) } {
            queue_keys(rest);
        }
    });
    // SAFETY: the main queue runs the block on the main thread, on a later turn of its run loop.
    unsafe {
        let main: *mut AnyObject = msg_send![queue, mainQueue];
        let _: () = msg_send![main, addOperationWithBlock: &*block];
    }
}

fn note_typing(change: impl FnOnce(&mut Typing)) {
    if let Some(typing) = TYPING.lock().expect("typing lock").as_mut() {
        change(typing);
    }
}

/// A string UIKit takes, autoreleased.
unsafe fn ns_string(text: &str) -> *mut objc2::runtime::AnyObject {
    use objc2::msg_send;
    let text = std::ffi::CString::new(text).expect("no NUL in what is typed");
    let class = objc2::runtime::AnyClass::get(c"NSString").expect("Foundation");
    msg_send![class, stringWithUTF8String: text.as_ptr()]
}

/// The view UIKit has as first responder, in any window of the app's scenes: found by asking each view, as UIKit has
/// no public call for it.
unsafe fn first_responder() -> Option<*mut objc2::runtime::AnyObject> {
    use objc2::runtime::{AnyClass, AnyObject};
    use objc2::{msg_send, sel};
    unsafe fn within(view: *mut AnyObject) -> Option<*mut AnyObject> {
        if view.is_null() {
            return None;
        }
        let first: bool = msg_send![view, isFirstResponder];
        if first {
            return Some(view);
        }
        let subviews: *mut AnyObject = msg_send![view, subviews];
        let count: usize = msg_send![subviews, count];
        (0..count).find_map(|i| {
            let sub: *mut AnyObject = msg_send![subviews, objectAtIndex: i];
            within(sub)
        })
    }
    let application = AnyClass::get(c"UIApplication")?;
    let app: *mut AnyObject = msg_send![application, sharedApplication];
    let scenes: *mut AnyObject = msg_send![app, connectedScenes];
    let scenes: *mut AnyObject = msg_send![scenes, allObjects];
    let count: usize = msg_send![scenes, count];
    for i in 0..count {
        let scene: *mut AnyObject = msg_send![scenes, objectAtIndex: i];
        let has_windows: bool = msg_send![scene, respondsToSelector: sel!(windows)];
        if !has_windows {
            continue;
        }
        let windows: *mut AnyObject = msg_send![scene, windows];
        let n: usize = msg_send![windows, count];
        for j in 0..n {
            let window: *mut AnyObject = msg_send![windows, objectAtIndex: j];
            if let Some(found) = within(window) {
                return Some(found);
            }
        }
    }
    None
}

/// Press one key on the first responder, as the keyboard would; whether the next may follow.
unsafe fn press(key: &Key) -> bool {
    use objc2::msg_send;
    use objc2::runtime::{AnyObject, AnyProtocol};
    let Some(responder) = first_responder() else {
        note_typing(|t| t.error = Some(format!("no first responder for {key:?}")));
        return false;
    };
    let class = (*responder).class().name().to_string_lossy().into_owned();
    let input = AnyProtocol::get(c"UITextInput").is_some_and(|protocol| {
        let adopts: bool = msg_send![responder, conformsToProtocol: protocol];
        adopts
    });
    note_typing(|t| t.responders.push((class.clone(), input)));
    if !input {
        note_typing(|t| t.error = Some(format!("the first responder ({class}) takes no UITextInput")));
        return false;
    }
    let marked = |responder: *mut AnyObject| {
        let range: *mut AnyObject = msg_send![responder, markedTextRange];
        !range.is_null()
    };
    match key {
        Key::SelectAll => {
            let start: *mut AnyObject = msg_send![responder, beginningOfDocument];
            let end: *mut AnyObject = msg_send![responder, endOfDocument];
            let all: *mut AnyObject = msg_send![responder, textRangeFromPosition: start, toPosition: end];
            let _: () = msg_send![responder, setSelectedTextRange: all];
        }
        Key::Resign => {
            let resigned: bool = msg_send![responder, resignFirstResponder];
            if !resigned {
                note_typing(|t| t.error = Some(format!("the first responder ({class}) would not resign")));
                return false;
            }
        }
        Key::End => {
            let end: *mut AnyObject = msg_send![responder, endOfDocument];
            let caret: *mut AnyObject = msg_send![responder, textRangeFromPosition: end, toPosition: end];
            let _: () = msg_send![responder, setSelectedTextRange: caret];
        }
        Key::Mark(text) => {
            let length = text.encode_utf16().count();
            let _: () = msg_send![responder, setMarkedText: ns_string(text), selectedRange: Utf16Range { location: length, length: 0 }];
            let shown = marked(responder);
            note_typing(|t| t.marked = Some(shown));
        }
        Key::Insert(text) => {
            let composing = marked(responder);
            let _: () = msg_send![responder, insertText: ns_string(text)];
            if composing {
                let still = marked(responder);
                note_typing(|t| t.unmarked = Some(!still));
            }
        }
    }
    println!("{}", serde_json::json!({ "qa_keyboard": "key", "key": format!("{key:?}"), "responder": class }));
    note_typing(|t| t.done += 1);
    true
}

/// The settings tab, named for the check's own lines: the two it goes to, any other as other.
fn qa_tab_name(tab: SettingsTab) -> &'static str {
    match tab {
        SettingsTab::Model => "Model",
        SettingsTab::General => "General",
        _ => "other",
    }
}

/// A tap at `at`, in window points, given after this frame as the app gives the board's own taps: down and up.
fn tap(window: &mut Window, cx: &mut App, at: Point<Pixels>) {
    println!("{}", serde_json::json!({ "qa_keyboard": "tap", "x": f32::from(at.x), "y": f32::from(at.y) }));
    window.defer(cx, move |window, cx| {
        let modifiers = gpui_kit::Modifiers::default();
        window.dispatch_event(gpui_kit::PlatformInput::MouseDown(MouseDownEvent { button: MouseButton::Left, position: at, modifiers, click_count: 1, first_mouse: false }), cx);
        window.dispatch_event(gpui_kit::PlatformInput::MouseUp(MouseUpEvent { button: MouseButton::Left, position: at, modifiers, click_count: 1 }), cx);
    });
}

/// A pan of `dy` points at `at` (up is negative: the page moves up), given after this frame as a scroll is.
fn pan(window: &mut Window, cx: &mut App, at: Point<Pixels>, dy: f32) {
    println!("{}", serde_json::json!({ "qa_keyboard": "pan", "x": f32::from(at.x), "y": f32::from(at.y), "dy": dy }));
    window.defer(cx, move |window, cx| {
        let event = gpui_kit::ScrollEvent { position: at, delta: gpui_kit::ScrollDelta::Pixels(point(px(0.), px(dy))), ..Default::default() };
        window.dispatch_event(gpui_kit::PlatformInput::Scroll(event), cx);
    });
}

/// What the keys last given did, said, and whether all were given as the keyboard gives them.
fn typed(what: &str) -> bool {
    let typing = TYPING.lock().expect("typing lock");
    let Some(typing) = typing.as_ref() else { return false };
    println!("{}", serde_json::json!({ "qa_keyboard": "typed", "what": what, "typing": typing.said() }));
    typing.verified()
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
        } else if has(&self.label_input) {
            "label"
        } else if has(&self.form.model) {
            "settings model"
        } else {
            "none"
        }
    }

    /// The selection's bar, or its writing card, where it is drawn, in window points, said, measured as the app measures
    /// it ([`bar_span`]); whether it is wholly in the window, between what floats over the board's sides, and above the
    /// keyboard (`ime`, from the bottom), the check at the card's end with it.
    fn qa_bar(&self, window: &Window, w: f32, h: f32, ime: f32) -> bool {
        // Where what lies over the board's foot begins, as the app places the bar above it (the keyboard, a narrow
        // window's sheet or newest line).
        let below = self.board_covered_from(window);
        let ink = self.ink.borrow();
        let (Some((x, y)), Some(id)) = (ink.toolbar_at(below), ink.selected.clone()) else {
            println!("{}", serde_json::json!({ "qa_keyboard": "bar", "shown": false }));
            return false;
        };
        let (ox, oy, canvas_w) = (f32::from(ink.canvas.origin.x), f32::from(ink.canvas.origin.y), f32::from(ink.canvas.size.width));
        let (span_l, span_r) = bar_span(canvas_w, ink.insets, true);
        let (bar_w, bar_h) = if ink.editing {
            (ipad_edit_card(span_r - span_l + 16.0).0, IPAD_EDIT_H)
        } else {
            let (width, rows) = ink.bar_shape(&id);
            (width, rows as f32 * TOOLBAR_H)
        };
        let (left, top) = (ox + x, oy + y);
        let (right, bottom) = (left + bar_w, top + bar_h);
        let keyboard = if ime > 0.0 { h - ime } else { h };
        let board_keyboard = (below < f32::MAX).then_some(oy + below);
        let between = left >= ox + span_l && right <= ox + span_r;
        let inside = left >= 0.0 && top >= 0.0 && right <= w && between && bottom <= keyboard && board_keyboard.is_none_or(|k| bottom <= k);
        let check = ink.editing.then(|| [right - IPAD_EDIT_PAD_R - IPAD_EDIT_CHECK, right - IPAD_EDIT_PAD_R]);
        println!("{}", serde_json::json!({ "qa_keyboard": "bar", "shown": true, "editing": ink.editing, "left": left, "top": top, "right": right, "bottom": bottom, "check_x": check, "keyboard_top": keyboard, "board_keyboard_top": board_keyboard, "span": [ox + span_l, ox + span_r], "window_w": w, "window_h": h, "inside_above_keyboard": inside }));
        inside
    }

    /// Settings as drawn now: the sheet by its own measures, the Model field where it was drawn, and whether the sheet,
    /// its header with Done, and the field are each clear of the keyboard (`ime`, from the bottom of a window `h`
    /// high). Said, and the three given back.
    fn qa_settings(&self, window: &Window, h: f32, ime: f32, cx: &App) -> (bool, bool, bool) {
        let sheet = self.qa_sheet(window);
        let field = self.form.model.read(cx).input_bounds();
        let (field_top, field_bottom) = (f32::from(field.origin.y), f32::from(field.origin.y + field.size.height));
        let keyboard_top = if ime > 0.0 { h - ime } else { h };
        let sheet_clear = sheet.top >= sheet.safe_top - 0.5 && sheet.top + sheet.h <= keyboard_top + 0.5;
        let header_clear = sheet.top >= 0.0 && sheet.top + sheet.header_h <= keyboard_top + 0.5;
        let page_bottom = (sheet.top + sheet.h).min(keyboard_top);
        let field_shown = field.size.height > px(0.) && field_top >= sheet.top + sheet.header_h - 0.5 && field_bottom <= page_bottom + 0.5;
        println!("{}", serde_json::json!({ "qa_keyboard": "settings", "panel": format!("{:?}", self.panel), "tab": qa_tab_name(self.settings_tab), "sheet": [sheet.left, sheet.top, sheet.w, sheet.h], "safe": [sheet.safe_top, sheet.safe_bottom], "keyboard": sheet.keyboard, "keyboard_top": keyboard_top, "compact": sheet.compact, "tabs_fit": sheet.tabs_fit, "header_bottom": sheet.top + sheet.header_h, "field": [f32::from(field.origin.x), field_top, f32::from(field.size.width), f32::from(field.size.height)], "sheet_clear": sheet_clear, "header_clear": header_clear, "field_shown": field_shown }));
        (sheet_clear, header_clear, field_shown)
    }

    /// Where the `i`th tab down the left is drawn, by the sheet's measures (its name over the tabs some 34 pt high,
    /// within half a tab), and where Done is, at the header's end.
    fn qa_tab_at(&self, window: &Window, i: usize) -> Point<Pixels> {
        let s = self.qa_sheet(window);
        point(px(s.left + 80.0), px(s.top + 20.0 + 4.0 + 34.0 + 14.0 + i as f32 * (s.tab_h + 2.0) + s.tab_h / 2.0))
    }

    fn qa_done_at(&self, window: &Window) -> Point<Pixels> {
        let s = self.qa_sheet(window);
        point(px(s.left + s.w - 16.0 - 33.0), px(s.top + s.header_h / 2.0))
    }

    /// The two topics a note is asked for over, as the board has them, in [`NOTED`]'s order.
    fn qa_noted(&self) -> Vec<String> {
        NOTED.iter().filter_map(|t| self.live.graph.nodes.iter().find(|n| n.label == *t && n.parent.is_none()).map(|n| n.id.clone())).collect()
    }

    /// A note from the circle card being written for the first of the two: its edit open, by that topic, selected,
    /// and the circle card away while it is (as `ipad_circle_card` puts it away).
    fn qa_note_open(&self) -> bool {
        let first = self.qa_noted().first().cloned();
        let ink = self.ink.borrow();
        let target = self.note_under.as_ref().map(|(m, p, t)| (m.as_str(), *p, t.clone()));
        first.is_some() && target == Some((self.live.id(), self.live.page(), first.clone().unwrap_or_default())) && ink.editing && ink.selected == first && self.formula_under.is_none()
    }

    /// The made-up topics whose names are written again, in [`SPELLED`]'s order, by either way of writing them.
    fn qa_spelled(&self) -> Vec<String> {
        SPELLED.iter().filter_map(|(was, now)| self.live.graph.nodes.iter().find(|n| n.parent.is_none() && (n.label == *was || n.label == *now)).map(|n| n.id.clone())).collect()
    }

    /// The `i`th of them as the board writes it now.
    fn qa_spelled_as(&self, i: usize) -> Option<String> {
        let id = self.qa_spelled().get(i).cloned()?;
        self.live.graph.nodes.iter().find(|n| n.id == id).map(|n| n.label.clone())
    }

    /// The board as `before` the names were typed, but for the first `typed` of them, written as typed: no node
    /// else, nor any alias, changed.
    fn qa_spelled_rest(&self, before: Option<&Graph>, typed: usize) -> bool {
        let Some(mut want) = before.cloned() else { return false };
        for (was, now) in SPELLED.iter().take(typed) {
            if let Some(n) = want.nodes.iter_mut().find(|n| n.label == *was && n.parent.is_none()) {
                n.label = now.to_string();
            }
        }
        want == self.live.graph
    }

    /// The circle's request as its card has it, said: the field, its phase, the preview, and whether it holds.
    fn qa_circle_said(&self, what: &str, cx: &App) {
        println!("{}", serde_json::json!({ "qa_keyboard": "circle request", "what": what, "third": self.qa_spelled().get(2), "meeting": self.live.id(), "state": self.qa_circle_state(cx) }));
    }

    /// The third's rename read here, by the card's own phase and not by its being up: its preview the one rename of
    /// the third, as typed, with one change; the field as typed; the circle, meeting and page holding; the board as it
    /// was when the card opened, and no model asked.
    fn qa_circle_rename_previewed(&self, check: &Check, cx: &App) -> bool {
        let want = self.qa_spelled().get(2).map(|third| vec![Op::Spelled(Ref::Id(third.clone()), SPELLED[2].1.to_string())]);
        let preview = self.qa_circle_preview().is_some_and(|(ops, changes)| want == Some(ops) && changes == 1);
        let same = check.left.as_ref().is_some_and(|(id, g)| id == self.live.id() && g == &self.live.graph);
        preview && self.circle_request.read(cx).value() == SPELL_REQUEST && self.qa_circle_holds() && same && self.lasso_seq == check.asked_before
    }

    /// The circle's rename applied: the third as typed, the rest as when the card opened, one change, the card gone.
    fn qa_circle_renamed(&self, check: &Check) -> bool {
        let third = self.qa_spelled_as(2);
        let changes = check.left.as_ref().map(|(_, g)| self.live.graph.changes_from(g)).unwrap_or_default();
        let mut want = check.left.as_ref().map(|(_, g)| g.clone());
        if let Some(n) = want.as_mut().and_then(|g| g.nodes.iter_mut().find(|n| n.parent.is_none() && n.label == SPELLED[2].0)) {
            n.label = SPELLED[2].1.to_string();
        }
        println!("{}", serde_json::json!({ "qa_keyboard": "circle renamed", "name": third, "changes": changes.len(), "card": self.circle_edit.is_some() }));
        third.as_deref() == Some(SPELLED[2].1) && want.as_ref() == Some(&self.live.graph) && changes.len() == 1 && self.circle_edit.is_none()
    }

    /// After a round of the circle's rename: undone only if it was applied, as one undo; else nothing is undone, and
    /// its card, if still up, is put away as Cancel puts it, with nothing changed.
    fn qa_circle_round_end(&mut self, check: &mut Check, what: &str, window: &mut Window, cx: &mut Context<Self>) {
        check.applied = check.left.as_ref().is_some_and(|(id, g)| id == self.live.id() && g != &self.live.graph);
        if check.applied {
            self.step(false, cx);
        } else if self.circle_edit.is_some() {
            self.escape_ipad_card(super::ipad_circle_edit::Card::Circle, window, cx);
        }
        println!("{}", serde_json::json!({ "qa_keyboard": "circle round end", "what": what, "applied": check.applied, "undone": check.applied }));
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

    /// The two titles' ids, as the board has them, in [`TWO`]'s order.
    fn qa_two(&self) -> Vec<String> {
        TWO.iter().filter_map(|(title, _)| self.live.graph.nodes.iter().find(|n| n.label == *title).map(|n| n.id.clone())).collect()
    }

    /// Each of the two titles with its notes, all of them and only them, in order, still notes, under it.
    fn qa_two_whole(&self) -> bool {
        let graph = &self.live.graph;
        let ids = self.qa_two();
        ids.len() == TWO.len()
            && TWO.iter().zip(&ids).all(|((_, notes), id)| {
                let under: Vec<&alcyo_board::graph::Node> = graph.children(id).collect();
                under.len() == notes.len() && under.iter().zip(notes.iter()).all(|(n, label)| n.label == *label && n.kind == Kind::Note)
            })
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
        let check = check.get_or_insert_with(|| Check { started: now, step: 0, last: now, shot: None, before_join: None, asked_before: 0, results: vec![], first_ime: None, left: None, applied: false, settings_y: None, draft: None, who_before: None });
        if check.step >= 119 {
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
        // Keys still being given are waited for, up to KEYS_WAIT from the step that gave them, so a look never checks
        // them before the last is given; said with how long when held, and never counted as given when it ran out.
        {
            let mut typing = TYPING.lock().expect("typing lock");
            if let Some(typing) = typing.as_mut() {
                let waited = now - check.last;
                let pending = typing.pending();
                if pending && waited < KEYS_WAIT {
                    typing.held = true;
                    return;
                }
                if typing.held {
                    typing.held = false;
                    typing.gave_up = pending;
                    let r = |x: f32| (x * 10.0).round() / 10.0;
                    println!("{}", serde_json::json!({ "qa_keyboard": "keys wait", "step": check.step, "asked": typing.asked, "done": typing.done, "waited_s": r(waited.as_secs_f32()), "limit_s": KEYS_WAIT.as_secs(), "timed_out": pending }));
                }
            }
        }
        let at = check.started.elapsed().as_secs_f32();
        let size = window.viewport_size();
        let (w, h, ime) = (f32::from(size.width), f32::from(size.height), f32::from(window.insets().ime.bottom));
        let focused = self.qa_focused(window, cx);
        // The two looks the keyboard is asked for at: wait for it, up to KEYBOARD_WAIT from the step, and say how long
        // it took past SETTLE, and what was read first, when it was not up at once.
        if matches!(check.step, 3 | 9 | 15 | 23 | 36 | 44 | 50 | 55 | 66 | 72 | 102 | 103 | 110) {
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
        // The alert a request named: the keyboard going, waited for as its coming is; never counted as gone unless read so.
        if matches!(check.step, 13 | 28 | 40 | 57 | 68 | 76 | 107 | 111) && ime > 0.0 && now - check.last < KEYBOARD_WAIT {
            return;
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
            // A's name typed over B's, and Return, as the Chinese keyboard gives them: a merge, which only Merge,
            // tapped, makes.
            4 => type_keys(vec![Key::SelectAll, Key::Mark("shili"), Key::Insert(SPEAKERS[0]), Key::Insert("\n")]),
            5 => {
                look(check, "rename to a name someone has, Return", "02-rename-taken");
                ok(check, "02 typed through UIKit: A's name composed and committed, then Return", typed("02"));
                ok(check, "Return with A's name merges nothing: A and B both there, B's alert still up", has_speaker(SPEAKERS[0]) && has_speaker(SPEAKERS[1]) && self.speaker_alert == Some(SpeakerAlert::Rename(SPEAKERS[1].to_string())));
            }
            // A new name typed, and Return: B renamed, the alert closed.
            6 => type_keys(vec![Key::SelectAll, Key::Mark("shili"), Key::Insert(RENAMED), Key::Insert("\n")]),
            7 => {
                look(check, "renamed by Return", "03-renamed");
                ok(check, "03 typed through UIKit: the new name composed and committed, then Return", typed("03"));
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
            // The request typed as the Chinese keyboard gives it: pinyin marked, then the text committed.
            10 => type_keys(vec![Key::SelectAll, Key::Mark("zheshitongyijianshi"), Key::Insert(REQUEST)]),
            11 => {
                look(check, "request typed", "05-typed");
                ok(check, "05 typed through UIKit: the request composed and committed", typed("05"));
                ok(check, "the request in the field, the keyboard still up", self.circle_request.read(cx).value().to_string() == REQUEST && focused == "circle request" && ime > 0.0);
            }
            // Return, as the keyboard gives it: a line break to the first responder, read as the Return key, so the
            // one-topic alert opens with the name: not a removal's preview (the request card closed), not the model.
            12 => {
                check.before_join = Some(self.live.graph.clone());
                type_keys(vec![Key::Insert("\n")]);
            }
            13 => {
                look(check, "one-topic alert", "06-join");
                ok(check, "06 Return given through UIKit", typed("06"));
                let name = self.join_title.read(cx).value().to_string();
                ok(check, "one-topic alert open with the name, by Return, asking no model, no removal previewed (the request card closed)", self.join.is_some() && self.circle_edit.is_none() && name == TOPIC && self.lasso_seq == check.asked_before);
                // Named by the request: the outline to check, not the keyboard over it.
                ok(check, "named: the software keyboard down, the topic name field not focused", ime <= 0.0 && focused != "topic name");
                ok(check, "the alert made nothing: the board as before the Return, the five and all beside them", check.before_join.as_ref() == Some(&self.live.graph));
                let notes = self.qa_notes();
                let outline = self.live.graph.join_preview(TOPIC, &notes).unwrap_or_default();
                let listed = NOTES.iter().all(|n| outline.iter().any(|(depth, label)| *depth > 0 && label == n));
                ok(check, "the outline lists the topic and its five notes, the whole window above no keyboard", notes.len() == NOTES.len() && listed && outline.first().is_some_and(|(_, l)| l == TOPIC) && ime <= 0.0);
            }
            // The name field focused as a tap on it gives it: the keyboard comes up to edit it.
            14 => self.join_title.update(cx, |state, cx| state.focus(window, cx)),
            15 => {
                look(check, "topic name tapped", "06b-name-tapped");
                ok(check, "tapped: topic name field focused with keyboard, the alert still up", self.join.is_some() && focused == "topic name" && ime > 0.0);
            }
            // The name typed again over itself, as the Chinese keyboard gives it; no Return.
            16 => type_keys(vec![Key::SelectAll, Key::Mark("chumenzhunbei"), Key::Insert(TOPIC)]),
            17 => {
                look(check, "topic name typed again", "06c-name-edited");
                ok(check, "06c typed through UIKit: the name composed and committed", typed("06c"));
                ok(check, "the name as typed, the alert up, nothing made, no model asked", self.join_title.read(cx).value().to_string() == TOPIC && self.join.is_some() && check.before_join.as_ref() == Some(&self.live.graph) && self.lasso_seq == check.asked_before);
            }
            // Made as the alert's button makes it: the change, then the board given the keys if no card is left up.
            18 => {
                check.before_join = Some(self.live.graph.clone());
                self.apply_join(cx);
                self.ipad_card_closed(window, cx);
            }
            19 => {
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
            20 => self.step(false, cx),
            21 => {
                look(check, "one undo", "08-undo");
                ok(check, "one undo gives back the board as it was", check.before_join.as_ref() == Some(&self.live.graph));
            }
            // The same five circled again, and the alert as the card's button opens it: no name given, so it types.
            22 => {
                let notes = self.qa_notes();
                self.ink.borrow_mut().pointed = notes.clone();
                self.open_join(notes, None, window, cx);
            }
            23 => {
                look(check, "one-topic alert, no name", "09-join-unnamed");
                ok(check, "no name: topic name field focused with keyboard, empty, the board as it was", self.join.is_some() && focused == "topic name" && ime > 0.0 && self.join_title.read(cx).value().is_empty() && check.before_join.as_ref() == Some(&self.live.graph));
            }
            24 => type_keys(vec![Key::SelectAll, Key::Mark("chumenzhunbei"), Key::Insert(TOPIC)]),
            25 => {
                look(check, "no name, typed", "10-unnamed-typed");
                ok(check, "10 typed through UIKit: the name composed and committed", typed("10"));
                ok(check, "the name as typed, the alert up, nothing made, no model asked", self.join_title.read(cx).value().to_string() == TOPIC && self.join.is_some() && check.before_join.as_ref() == Some(&self.live.graph) && self.lasso_seq == check.asked_before);
            }
            // Cancel, as its button takes it.
            26 => {
                self.join = None;
                self.ipad_card_closed(window, cx);
                ok(check, "cancelled: the alert gone, the board as it was, the board has the keys", self.join.is_none() && check.before_join.as_ref() == Some(&self.live.graph) && self.focus.is_focused(window));
            }
            // Two top-level topics, twelve notes on the first and two on the second, put on the board as an edit puts
            // them; the two titles alone circled, and the alert opened with a name given, as Return on a request
            // naming one opens it: the keyboard goes.
            27 => {
                let mut graph = self.live.graph.clone();
                let ops: String = TWO.iter().flat_map(|(title, notes)| std::iter::once(format!("T 「{title}」\n")).chain(notes.iter().map(move |n| format!("K 「{title}」 「{n}」\n")))).collect();
                graph.apply(&parse_ops(&ops));
                self.session().set_graph(graph.clone());
                self.board_edited(graph, cx);
                let ids = self.qa_two();
                let top = ids.iter().all(|id| self.live.graph.nodes.iter().any(|n| n.id == *id && n.parent.is_none()));
                ok(check, "two top-level titles, twelve notes under the first and two under the second, on the board", top && self.qa_two_whole());
                check.before_join = Some(self.live.graph.clone());
                check.asked_before = self.lasso_seq;
                self.ink.borrow_mut().pointed = ids.clone();
                self.open_join(ids, Some(TWO_NAME.to_string()), window, cx);
            }
            28 => {
                look(check, "two titles, one-topic alert", "11-join-two");
                ok(check, "two titles named: the alert up with the name, the software keyboard down, the name field not focused", self.join.is_some() && self.join_title.read(cx).value().to_string() == TWO_NAME && ime <= 0.0 && focused != "topic name");
                // The rows the alert shows, as it builds them: the name, each title, and its notes under it.
                let rows = self.live.graph.join_preview(TWO_NAME, &self.qa_two()).unwrap_or_default();
                let mut wanted = vec![(0, TWO_NAME.to_string())];
                for (title, notes) in TWO {
                    wanted.push((1, title.to_string()));
                    wanted.extend(notes.iter().map(|n| (2, n.to_string())));
                }
                println!("{}", serde_json::json!({ "qa_keyboard": "two titles preview", "rows": rows.len(), "row_15": rows.get(14), "row_17": rows.get(16), "laid_and_left": super::ipad_join::outline_cut(rows.len(), OUTLINE_FIRST) }));
                ok(check, "the preview: 17 rows, all laid out, row 15 the second title, row 17 its last note", rows.len() == 17 && rows == wanted && rows[14] == (1, TWO[1].0.to_string()) && rows[16] == (2, TWO[1].1[1].to_string()) && super::ipad_join::outline_cut(rows.len(), OUTLINE_FIRST) == (17, 0));
                ok(check, "the alert made nothing, no model asked", check.before_join.as_ref() == Some(&self.live.graph) && self.lasso_seq == check.asked_before);
            }
            // Made as the alert's button makes it.
            29 => {
                self.apply_join(cx);
                self.ipad_card_closed(window, cx);
            }
            30 => {
                look(check, "two titles made one", "12-two-made");
                let graph = &self.live.graph;
                let made = graph.nodes.iter().find(|n| n.label == TWO_NAME);
                let topic = made.map(|n| n.id.clone());
                let under: Vec<String> = topic.as_deref().map_or(vec![], |t| graph.children(t).map(|n| n.label.clone()).collect());
                println!("{}", serde_json::json!({ "qa_keyboard": "two titles after", "topic": topic, "topic_under": made.and_then(|n| n.parent.clone()), "under_topic": under }));
                ok(check, "the two titles, in order, alone under 「本月清单」, a top-level topic, each with all its notes", made.is_some_and(|n| n.parent.is_none()) && under == TWO.iter().map(|(t, _)| t.to_string()).collect::<Vec<_>>() && self.qa_two_whole());
                ok(check, "two titles: still no model asked", self.lasso_seq == check.asked_before);
                ok(check, "two titles: the alert closed, the board has the keys", self.join.is_none() && focused == "board");
            }
            31 => self.step(false, cx),
            32 => ok(check, "two titles: one undo gives back the board as it was", check.before_join.as_ref() == Some(&self.live.graph)),
            // The made-up topic selected, as a tap with the Hand gives it: its bar, with Formula, under it.
            33 => {
                let parent = self.qa_parent();
                check.before_join = Some(self.live.graph.clone());
                let mut ink = self.ink.borrow_mut();
                ink.pointed.clear();
                ink.selected = parent.clone();
                drop(ink);
                ok(check, "formula: the topic selected, one a formula goes under", parent.is_some_and(|p| self.live.graph.nodes.iter().any(|n| n.id == p && takes_formula(n))));
            }
            34 => {
                look(check, "formula: the topic's bar", "13-formula-bar");
                ok(check, "formula: the bar, Formula in it, wholly on screen", !self.ink.borrow().editing && self.qa_bar(window, w, h, ime));
            }
            // Formula, as its button opens it: the empty field, focused.
            35 => {
                if let Some(parent) = self.qa_parent() {
                    self.start_formula(&parent, window, cx);
                }
            }
            36 => {
                let same = check.before_join.as_ref() == Some(&self.live.graph);
                look(check, "formula field", "14-formula-field");
                let under = self.formula_under.as_ref().map(|(_, _, target)| target.clone());
                ok(check, "formula: its field focused with the keyboard, empty, for the topic, nothing added", self.ink.borrow().editing && focused == "label" && ime > 0.0 && self.label_input.read(cx).value().is_empty() && under == self.qa_parent() && same);
                ok(check, "formula: the card and its check wholly on screen, above the keyboard", self.qa_bar(window, w, h, ime));
            }
            37 => type_keys(vec![Key::SelectAll, Key::Insert(FORMULA)]),
            38 => {
                let same = check.before_join.as_ref() == Some(&self.live.graph);
                look(check, "formula typed", "15-formula-typed");
                ok(check, "15 typed through UIKit: the formula", typed("15"));
                ok(check, "formula: in the field as typed, the keyboard up, nothing added yet", self.label_input.read(cx).value().to_string() == FORMULA && focused == "label" && ime > 0.0 && same);
                ok(check, "formula typed: the card and its check still on screen, above the keyboard", self.qa_bar(window, w, h, ime));
            }
            // Return, as the keyboard gives it: the formula put under the topic.
            39 => type_keys(vec![Key::Insert("\n")]),
            40 => {
                look(check, "formula added", "16-formula-added");
                ok(check, "16 Return given through UIKit", typed("16"));
                let graph = &self.live.graph;
                let parent = self.qa_parent();
                let before = check.before_join.as_ref().map_or(0, |g| g.nodes.len());
                let added: Vec<&alcyo_board::graph::Node> = graph.nodes.iter().filter(|n| n.kind == Kind::Formula).collect();
                println!("{}", serde_json::json!({ "qa_keyboard": "formula saved", "nodes_before": before, "nodes_after": graph.nodes.len(), "formulas": added.iter().map(|n| serde_json::json!({ "id": n.id, "kind": format!("{:?}", n.kind), "parent": n.parent, "label": n.label })).collect::<Vec<_>>(), "parent": parent }));
                let rest_same = check.before_join.as_ref().is_some_and(|g| g.nodes.iter().all(|n| graph.nodes.iter().any(|m| m.id == n.id && m.label == n.label && m.parent == n.parent && m.kind == n.kind)));
                ok(check, "formula: one, under the topic, as typed, every other node as it was", graph.nodes.len() == before + 1 && added.len() == 1 && added[0].label == FORMULA && added[0].parent == parent && parent.is_some() && rest_same);
                ok(check, "formula: the card closed, its field emptied, the board has the keys", !self.ink.borrow().editing && self.formula_under.is_none() && self.label_input.read(cx).value().is_empty() && focused == "board");
                ok(check, "formula: the topic no longer selected, no bar over the formula", self.ink.borrow().selected.is_none() && self.ink.borrow().toolbar_at(f32::MAX).is_none());
            }
            41 => self.step(false, cx),
            42 => {
                let same = check.before_join.as_ref() == Some(&self.live.graph);
                look(check, "formula undone", "17-formula-undo");
                ok(check, "formula: one undo gives back the board as it was", same);
            }
            // Opened again, on the same topic, to leave a composition in it.
            43 => {
                let parent = self.qa_parent();
                self.ink.borrow_mut().selected = parent.clone();
                if let Some(parent) = parent {
                    self.start_formula(&parent, window, cx);
                }
            }
            44 => {
                look(check, "formula field again", "18-formula-again");
                ok(check, "formula again: its field focused with the keyboard, empty", self.ink.borrow().editing && focused == "label" && ime > 0.0 && self.label_input.read(cx).value().is_empty());
            }
            // Pinyin being typed, not committed.
            45 => type_keys(vec![Key::SelectAll, Key::Mark("sanshi")]),
            46 => {
                let same = check.before_join.as_ref() == Some(&self.live.graph);
                look(check, "formula composing", "19-formula-composing");
                ok(check, "19 typed through UIKit: a composition shown", typed("19") && TYPING.lock().expect("typing lock").as_ref().is_some_and(|t| t.marked == Some(true)));
                ok(check, "composing: nothing added, the field still open", self.ink.borrow().editing && same);
            }
            // A new meeting, as its button starts it, the composition still in the field.
            47 => {
                check.left = Some((self.live.id().to_string(), self.live.graph.clone()));
                self.new_meeting(cx);
            }
            48 => {
                look(check, "meeting changed while composing", "20-formula-switched");
                let left = check.left.clone();
                let composing = {
                    use gpui_kit::EntityInputHandler as _;
                    self.label_input.update(cx, |state, cx| state.marked_text_range(window, cx).is_some())
                };
                let none_here = !self.live.graph.nodes.iter().any(|n| n.kind == Kind::Formula || n.label.contains("sanshi") || n.label == FORMULA);
                println!("{}", serde_json::json!({ "qa_keyboard": "after the change", "left": left.as_ref().map(|(id, _)| id), "now": self.live.id(), "nodes_now": self.live.graph.nodes.len(), "formula_under": self.formula_under.as_ref().map(|(m, p, t)| format!("{m} {p} {t}")), "field": self.label_input.read(cx).value().to_string(), "composing": composing, "editing": self.ink.borrow().editing }));
                let left_ok = left.is_some_and(|(id, g)| id != self.live.id() && check.before_join.as_ref() == Some(&g));
                ok(check, "changed: another meeting, nothing put in it, the one left as before the field was opened", left_ok && none_here);
                ok(check, "changed: no card left open over the new meeting", !self.ink.borrow().editing);
                ok(check, "changed: the formula's target and what was typed for it gone, nothing still composing", self.formula_under.is_none() && self.label_input.read(cx).value().is_empty() && !composing);
                ok(check, "changed: the board has the keys, not the field left behind", focused == "board");
            }
            // Two made-up topics in the new meeting, put on the board as an edit puts them, both circled; the card's
            // Note as its button takes it (`ipad_note_tapped`, called here: no tap made up), with what the card has.
            49 => {
                let mut graph = self.live.graph.clone();
                let ops: String = NOTED.iter().map(|t| format!("T 「{t}」\n")).collect();
                graph.apply(&parse_ops(&ops));
                self.session().set_graph(graph.clone());
                self.board_edited(graph, cx);
                let ids = self.qa_noted();
                ok(check, "note: two made-up topics on the board, both circled", ids.len() == NOTED.len());
                self.ink.borrow_mut().pointed = ids;
                check.before_join = Some(self.live.graph.clone());
                check.asked_before = self.lasso_seq;
                let ids = self.ink.borrow().pointed.clone();
                self.ipad_note_tapped(&ids, window, cx);
            }
            50 => {
                look(check, "note field", "21-note-field");
                ok(check, "note: only its field, for the first circled, focused with the keyboard, empty, the circle card away, nothing added", self.qa_note_open() && ime > 0.0 && focused == "label" && self.label_input.read(cx).value().is_empty() && check.before_join.as_ref() == Some(&self.live.graph));
                ok(check, "note: the card and its check wholly on screen, above the keyboard", self.qa_bar(window, w, h, ime));
            }
            51 => type_keys(vec![Key::SelectAll, Key::Mark("yusuan"), Key::Insert(NOTE)]),
            52 => {
                look(check, "note typed", "22-note-typed");
                ok(check, "22 typed through UIKit: the note composed and committed", typed("22"));
                ok(check, "note: in the field as typed, the keyboard up, nothing added, no model asked", self.label_input.read(cx).value().to_string() == NOTE && focused == "label" && ime > 0.0 && self.qa_note_open() && check.before_join.as_ref() == Some(&self.live.graph) && self.lasso_seq == check.asked_before);
                ok(check, "note typed: the card and its check still on screen, above the keyboard", self.qa_bar(window, w, h, ime));
            }
            // Cancelled as Escape cancels it.
            53 => {
                self.finish_label(false, window, cx);
                ok(check, "note cancelled: nothing added, the field emptied, no target, the card closed, the board has the keys", check.before_join.as_ref() == Some(&self.live.graph) && self.note_under.is_none() && !self.ink.borrow().editing && self.label_input.read(cx).value().is_empty() && self.focus.is_focused(window));
                ok(check, "note cancelled: the two still circled for the next, nothing selected", self.ink.borrow().pointed == self.qa_noted() && self.ink.borrow().selected.is_none());
            }
            // Note again, as its button takes it: it opens again (once, a second did nothing).
            54 => {
                let ids = self.ink.borrow().pointed.clone();
                self.ipad_note_tapped(&ids, window, cx);
            }
            55 => {
                look(check, "note field again", "23-note-again");
                ok(check, "note again: its field open for the first, focused with the keyboard, empty, nothing added", self.qa_note_open() && ime > 0.0 && focused == "label" && self.label_input.read(cx).value().is_empty() && check.before_join.as_ref() == Some(&self.live.graph));
            }
            // The words typed again and put there by Return, as the keyboard gives them.
            56 => type_keys(vec![Key::SelectAll, Key::Mark("yusuan"), Key::Insert(NOTE), Key::Insert("\n")]),
            57 => {
                look(check, "note added", "24-note-added");
                ok(check, "24 typed through UIKit: the note composed and committed, then Return", typed("24"));
                let graph = &self.live.graph;
                let ids = self.qa_noted();
                let before = check.before_join.as_ref().map_or(0, |g| g.nodes.len());
                let notes: Vec<&alcyo_board::graph::Node> = graph.nodes.iter().filter(|n| n.kind == Kind::Note).collect();
                println!("{}", serde_json::json!({ "qa_keyboard": "note saved", "nodes_before": before, "nodes_after": graph.nodes.len(), "notes": notes.iter().map(|n| serde_json::json!({ "id": n.id, "parent": n.parent, "label": n.label })).collect::<Vec<_>>(), "circled": ids }));
                let rest_same = check.before_join.as_ref().is_some_and(|g| g.nodes.iter().all(|n| graph.nodes.iter().any(|m| m.id == n.id && m.label == n.label && m.parent == n.parent && m.kind == n.kind && m.marks == n.marks)));
                ok(check, "note: one K under the first circled alone, as typed, every other node as it was, no model asked", graph.nodes.len() == before + 1 && notes.len() == 1 && notes[0].label == NOTE && ids.first().is_some_and(|f| notes[0].parent.as_deref() == Some(f.as_str())) && rest_same && self.lasso_seq == check.asked_before);
                ok(check, "note: the card closed, its field emptied, no target, the board has the keys", !self.ink.borrow().editing && self.note_under.is_none() && self.label_input.read(cx).value().is_empty() && focused == "board");
                ok(check, "note: nothing selected, no bar over it, the circle gone", self.ink.borrow().selected.is_none() && self.ink.borrow().toolbar_at(f32::MAX).is_none() && self.ink.borrow().pointed.is_empty());
            }
            58 => self.step(false, cx),
            59 => ok(check, "note: one undo gives back the board as it was", check.before_join.as_ref() == Some(&self.live.graph)),
            // Circled again and Note again, to leave a composition in it.
            60 => {
                let ids = self.qa_noted();
                self.ink.borrow_mut().pointed = ids.clone();
                self.ipad_note_tapped(&ids, window, cx);
            }
            61 => type_keys(vec![Key::SelectAll, Key::Mark("yusuan")]),
            // A new meeting, as its button starts it, the composition still in the field.
            62 => {
                ok(check, "note composing: a composition shown, its field open, nothing added", typed("note composing") && TYPING.lock().expect("typing lock").as_ref().is_some_and(|t| t.marked == Some(true)) && self.qa_note_open() && check.before_join.as_ref() == Some(&self.live.graph));
                check.left = Some((self.live.id().to_string(), self.live.graph.clone()));
                self.new_meeting(cx);
            }
            63 => {
                look(check, "meeting changed while writing a note", "25-note-switched");
                let left = check.left.clone();
                let composing = {
                    use gpui_kit::EntityInputHandler as _;
                    self.label_input.update(cx, |state, cx| state.marked_text_range(window, cx).is_some())
                };
                let none_here = !self.live.graph.nodes.iter().any(|n| n.kind == Kind::Note || n.label.contains("yusuan") || n.label == NOTE || NOTED.contains(&n.label.as_str()));
                println!("{}", serde_json::json!({ "qa_keyboard": "after the note's change", "left": left.as_ref().map(|(id, _)| id), "now": self.live.id(), "nodes_now": self.live.graph.nodes.len(), "note_under": self.note_under.as_ref().map(|(m, p, t)| format!("{m} {p} {t}")), "field": self.label_input.read(cx).value().to_string(), "composing": composing, "editing": self.ink.borrow().editing }));
                let left_ok = left.is_some_and(|(id, g)| id != self.live.id() && check.before_join.as_ref() == Some(&g));
                ok(check, "note changed: another meeting, nothing put in it, the one left as before the note was opened", left_ok && none_here);
                ok(check, "note changed: no card open, the note's target and what was typed gone, nothing composing", !self.ink.borrow().editing && self.note_under.is_none() && self.label_input.read(cx).value().is_empty() && !composing);
                ok(check, "note changed: the board has the keys, not the field left behind", focused == "board");
            }
            // In the new meeting, the two made-up topics again, the note's words already under the second, as an edit
            // puts them; both circled, and Note as its button takes it: for the first.
            64 => {
                let mut graph = self.live.graph.clone();
                graph.apply(&parse_ops(&format!("T 「{}」\nT 「{}」\nK 「{}」 「{NOTE}」\n", NOTED[0], NOTED[1], NOTED[1])));
                self.session().set_graph(graph.clone());
                self.board_edited(graph, cx);
                let ids = self.qa_noted();
                let there = self.live.graph.nodes.iter().any(|n| n.kind == Kind::Note && n.label == NOTE && ids.get(1).is_some_and(|second| n.parent.as_deref() == Some(second.as_str())));
                ok(check, "note taken: two made-up topics on the board, the note's words already under the second, both circled", ids.len() == NOTED.len() && there);
                self.ink.borrow_mut().pointed = ids;
                check.before_join = Some(self.live.graph.clone());
                check.asked_before = self.lasso_seq;
                let ids = self.ink.borrow().pointed.clone();
                self.ipad_note_tapped(&ids, window, cx);
            }
            // The same words typed for the first and Return, as the keyboard gives them.
            65 => type_keys(vec![Key::SelectAll, Key::Mark("yusuan"), Key::Insert(NOTE), Key::Insert("\n")]),
            66 => {
                look(check, "note already on the board", "26-note-taken");
                ok(check, "26 typed through UIKit: the note composed and committed, then Return", typed("26"));
                println!("{}", serde_json::json!({ "qa_keyboard": "note refused", "notice": self.notice, "field": self.label_input.read(cx).value().to_string(), "editing": self.ink.borrow().editing, "note_under": self.note_under.as_ref().map(|(m, p, t)| format!("{m} {p} {t}")), "nodes": self.live.graph.nodes.len() }));
                ok(check, "note taken: the draft kept as typed, its field focused with the keyboard, for the first, nothing read as a command, no model asked, the board as it was", self.label_input.read(cx).value().to_string() == NOTE && focused == "label" && ime > 0.0 && self.qa_note_open() && self.lasso.is_none() && self.lasso_seq == check.asked_before && check.before_join.as_ref() == Some(&self.live.graph));
                ok(check, "note taken: said over the board that the words are on it already", self.notice.as_deref() == Some(crate::i18n::t("note-already-on-board")));
                ok(check, "note taken: the card and its check still on screen, above the keyboard", self.qa_bar(window, w, h, ime));
            }
            // More typed after the words, where they are, and Return.
            67 => type_keys(vec![Key::Mark("zhouwu"), Key::Insert(NOTE_MORE), Key::Insert("\n")]),
            68 => {
                look(check, "note changed and added", "27-note-edited");
                ok(check, "27 typed through UIKit: more composed and committed after the words, then Return", typed("27"));
                let graph = &self.live.graph;
                let ids = self.qa_noted();
                let before = check.before_join.as_ref().map_or(0, |g| g.nodes.len());
                let typed_as = format!("{NOTE}{NOTE_MORE}");
                let new: Vec<&alcyo_board::graph::Node> = graph.nodes.iter().filter(|n| check.before_join.as_ref().is_some_and(|g| !g.nodes.iter().any(|m| m.id == n.id))).collect();
                println!("{}", serde_json::json!({ "qa_keyboard": "changed note saved", "nodes_before": before, "nodes_after": graph.nodes.len(), "new": new.iter().map(|n| serde_json::json!({ "id": n.id, "parent": n.parent, "label": n.label, "kind": format!("{:?}", n.kind) })).collect::<Vec<_>>(), "circled": ids }));
                let rest_same = check.before_join.as_ref().is_some_and(|g| g.nodes.iter().all(|n| graph.nodes.iter().any(|m| m.id == n.id && m.label == n.label && m.parent == n.parent && m.kind == n.kind && m.marks == n.marks)));
                ok(check, "note changed: one K under the first circled alone, as typed, every other node as it was, no model asked", graph.nodes.len() == before + 1 && new.len() == 1 && new[0].kind == Kind::Note && new[0].label == typed_as && ids.first().is_some_and(|f| new[0].parent.as_deref() == Some(f.as_str())) && rest_same && self.lasso_seq == check.asked_before);
                ok(check, "note changed: the card closed, its field emptied, no target, nothing said still, the board has the keys", !self.ink.borrow().editing && self.note_under.is_none() && self.label_input.read(cx).value().is_empty() && self.notice.is_none() && focused == "board");
            }
            69 => self.step(false, cx),
            70 => ok(check, "note changed: one undo gives back the board as it was, the words under the second still", check.before_join.as_ref() == Some(&self.live.graph)),
            // Three made-up topics, as an edit puts them; the first selected, as a tap selects it, and its pencil taken
            // as the button takes it (`start_label`): its words in the field, all selected, the keyboard up.
            71 => {
                let mut graph = self.live.graph.clone();
                graph.apply(&parse_ops(&SPELLED.iter().map(|(was, _)| format!("T 「{was}」\n")).collect::<String>()));
                self.session().set_graph(graph.clone());
                self.board_edited(graph, cx);
                let ids = self.qa_spelled();
                ok(check, "spelling: three made-up topics on the board, as written", ids.len() == SPELLED.len());
                check.before_join = Some(self.live.graph.clone());
                check.asked_before = self.lasso_seq;
                if let Some(first) = ids.first() {
                    self.ink.borrow_mut().selected = Some(first.clone());
                    self.start_label(first, window, cx);
                }
            }
            // Its pencil taken, before anything is typed: the card, over whatever lies over the board where it must be, with
            // the name in its field, focused, and the keyboard up.
            72 => {
                look(check, "label open", "30-label-open");
                let first = self.qa_spelled().first().cloned();
                let (editing, selected) = {
                    let ink = self.ink.borrow();
                    (ink.editing, ink.selected.clone())
                };
                ok(check, "label open: the name as on the board in its field, focused, the keyboard up, the first selected, no note or formula", self.label_input.read(cx).value().to_string() == SPELLED[0].0 && focused == "label" && ime > 0.0 && editing && first.is_some() && selected == first && self.note_under.is_none() && self.formula_under.is_none());
                ok(check, "label open: the card and its check wholly on screen, above the keyboard and what lies over the board", self.qa_bar(window, w, h, ime));
            }
            // The caret after the last word, "？" typed, and Return.
            73 => type_keys(vec![Key::End, Key::Insert("？"), Key::Insert("\n")]),
            74 => {
                let first = self.qa_spelled_as(0);
                ok(check, "spelling: \"？\" added and Return: the name as typed, nothing else changed, the board has the keys", typed("spelling ？") && first.as_deref() == Some(SPELLED[0].1) && self.qa_spelled_rest(check.before_join.as_ref(), 1) && !self.ink.borrow().editing && focused == "board");
                // The second, as the first.
                if let Some(second) = self.qa_spelled().get(1).cloned() {
                    self.ink.borrow_mut().selected = Some(second.clone());
                    self.start_label(&second, window, cx);
                }
            }
            // Its words typed over, letters and then pinyin, and Return.
            75 => type_keys(vec![Key::SelectAll, Key::Insert("API "), Key::Mark("yuan"), Key::Insert("预案"), Key::Insert("\n")]),
            76 => {
                look(check, "names typed with case and marks", "28-label-spelled");
                ok(check, "28 typed through UIKit: letters, then pinyin composed and committed, then Return", typed("28"));
                let said: Vec<Option<String>> = (0..2).map(|i| self.qa_spelled_as(i)).collect();
                println!("{}", serde_json::json!({ "qa_keyboard": "names typed", "names": said, "aliases": self.live.graph.nodes.iter().filter(|n| !n.aliases.is_empty()).map(|n| (&n.id, &n.aliases)).collect::<Vec<_>>() }));
                ok(check, "spelling: both names as typed, no alias for the old way, nothing else changed, no model asked, the board has the keys", said == [Some(SPELLED[0].1.to_string()), Some(SPELLED[1].1.to_string())] && self.qa_spelled_rest(check.before_join.as_ref(), 2) && self.lasso_seq == check.asked_before && !self.ink.borrow().editing && focused == "board");
            }
            // The third alone circled and its request field opened, as for the five.
            77 => {
                self.ink.borrow_mut().selected = None;
                let third = self.qa_spelled().get(2).cloned();
                self.ink.borrow_mut().pointed = third.into_iter().collect();
                check.left = Some((self.live.id().to_string(), self.live.graph.clone()));
                self.open_circle_edit(window, cx);
                circle_events("opened");
            }
            // Its words and Return at once, as the keyboard gives them.
            78 => type_keys(vec![Key::SelectAll, Key::Mark("gaimingwei"), Key::Insert(SPELL_REQUEST), Key::Insert("\n")]),
            79 => {
                look(check, "circle rename previewed", "29-circle-spelled");
                ok(check, "29 typed through UIKit: the rename composed and committed, then Return", typed("29"));
                circle_events("29: words and Return at once");
                self.qa_circle_said("29: after Return", cx);
                ok(check, "spelling: Return read the circle's rename here (no model): its preview the one rename as typed, the field as typed, the circle, meeting and page holding, nothing changed yet", self.qa_circle_rename_previewed(check, cx));
            }
            // Apply, as its button takes it: it does nothing with no preview up.
            80 => self.apply_circle_edit(window, cx),
            81 => {
                circle_events("29: Apply");
                ok(check, "spelling: applied, the name as typed without its space, no alias, the one change, the card gone", self.qa_circle_renamed(check) && self.qa_spelled_rest(check.before_join.as_ref(), 3));
                self.qa_circle_round_end(check, "29", window, cx);
            }
            82 => ok(check, "spelling: one undo gives back the board as before the circle's rename", check.applied && check.left.as_ref().is_some_and(|(_, g)| g == &self.live.graph)),
            // Again, the board as it was before the rename, the same third circled again: its words now, and its Return
            // only at the next step, frames later.
            83 => {
                self.ink.borrow_mut().selected = None;
                let third = self.qa_spelled().get(2).cloned();
                self.ink.borrow_mut().pointed = third.clone().into_iter().collect();
                check.left = Some((self.live.id().to_string(), self.live.graph.clone()));
                check.applied = false;
                self.open_circle_edit(window, cx);
                circle_events("apart: opened");
                self.qa_circle_said("apart: opened", cx);
                ok(check, "apart: the third, as on the board before the rename, alone circled, its request open and empty", third.is_some() && self.qa_spelled_as(2).as_deref() == Some(SPELLED[2].0) && self.circle_edit.is_some() && self.circle_request.read(cx).value().is_empty() && self.qa_circle_holds());
            }
            84 => type_keys(vec![Key::SelectAll, Key::Mark("gaimingwei"), Key::Insert(SPELL_REQUEST)]),
            85 => {
                ok(check, "apart typed through UIKit: the rename composed and committed, no Return", typed("apart: words"));
                circle_events("apart: words");
                self.qa_circle_said("apart: words, before Return", cx);
                let typing = self.qa_circle_phase() == "typing";
                ok(check, "apart: the words in the field as typed, still typing, the circle holding, nothing changed", typing && self.circle_request.read(cx).value() == SPELL_REQUEST && self.qa_circle_holds() && check.left.as_ref().is_some_and(|(_, g)| g == &self.live.graph));
                // Return alone, a step (frames) after the words.
                type_keys(vec![Key::Insert("\n")]);
            }
            86 => {
                look(check, "circle rename, Return apart", "31-circle-apart");
                ok(check, "apart typed through UIKit: Return alone", typed("apart: Return"));
                circle_events("apart: Return");
                self.qa_circle_said("apart: after Return", cx);
                ok(check, "apart: Return alone read the circle's rename here: its preview the one rename as typed, nothing changed yet", self.qa_circle_rename_previewed(check, cx));
            }
            // With no preview up, the card's Preview, as its button takes it; else nothing.
            87 => {
                let pressed = self.qa_circle_preview().is_none() && self.circle_edit.is_some();
                if pressed {
                    self.send_circle_edit(super::ipad_circle_edit::Press::Button, window, cx);
                }
                circle_events("apart: Preview button");
                println!("{}", serde_json::json!({ "qa_keyboard": "circle preview button", "pressed": pressed }));
            }
            88 => {
                self.qa_circle_said("apart: before Apply", cx);
                ok(check, "apart: the card's preview is the one rename as typed, the circle holding, nothing changed yet", self.qa_circle_rename_previewed(check, cx));
                self.apply_circle_edit(window, cx);
            }
            89 => {
                circle_events("apart: Apply");
                ok(check, "apart: applied, the name as typed without its space, the one change, the card gone", self.qa_circle_renamed(check));
                self.qa_circle_round_end(check, "apart", window, cx);
            }
            90 => ok(check, "apart: one undo gives back the board as before the circle's rename", check.applied && check.left.as_ref().is_some_and(|(_, g)| g == &self.live.graph)),
            // Once more, no screenshot: Return previews, Return again does no more, a space after the words takes the
            // preview back and Apply then makes nothing, the words as they were still need Return, which previews,
            // then Apply and one undo.
            91 => {
                self.ink.borrow_mut().selected = None;
                let third = self.qa_spelled().get(2).cloned();
                self.ink.borrow_mut().pointed = third.clone().into_iter().collect();
                check.left = Some((self.live.id().to_string(), self.live.graph.clone()));
                check.applied = false;
                self.open_circle_edit(window, cx);
                circle_events("twice: opened");
                ok(check, "twice: the third, as before the rename, alone circled, its request open and empty", third.is_some() && self.qa_spelled_as(2).as_deref() == Some(SPELLED[2].0) && self.circle_edit.is_some() && self.circle_request.read(cx).value().is_empty() && self.qa_circle_holds());
            }
            92 => type_keys(vec![Key::SelectAll, Key::Mark("gaimingwei"), Key::Insert(SPELL_REQUEST), Key::Insert("\n")]),
            93 => {
                ok(check, "twice typed through UIKit: the rename composed and committed, then Return", typed("twice: words and Return"));
                circle_events("twice: first Return");
                self.qa_circle_said("twice: first Return", cx);
                ok(check, "twice: the first Return read the rename here: its preview the one rename as typed, nothing changed", self.qa_circle_rename_previewed(check, cx));
                type_keys(vec![Key::Insert("\n")]);
            }
            94 => {
                ok(check, "twice typed through UIKit: Return again", typed("twice: second Return"));
                circle_events("twice: second Return");
                self.qa_circle_said("twice: second Return", cx);
                ok(check, "twice: Return again keeps the same preview and applies nothing, the card up", self.qa_circle_rename_previewed(check, cx) && self.circle_edit.is_some());
                type_keys(vec![Key::End, Key::Insert(" ")]);
            }
            95 => {
                ok(check, "twice typed through UIKit: a space after the words", typed("twice: a space"));
                circle_events("twice: a space");
                self.qa_circle_said("twice: a space", cx);
                let spaced = format!("{SPELL_REQUEST} ");
                let back = |this: &Self, left: Option<&Graph>| this.qa_circle_phase() == "typing" && this.qa_circle_preview().is_none() && left == Some(&this.live.graph);
                let gone = back(self, check.left.as_ref().map(|(_, g)| g)) && self.circle_request.read(cx).value() == spaced.as_str();
                ok(check, "twice: the space takes the preview back: typing, the field with its space, nothing changed", gone);
                // The Apply of the preview gone, as its button would have taken it.
                self.apply_circle_edit(window, cx);
                circle_events("twice: Apply after the space");
                let still = back(self, check.left.as_ref().map(|(_, g)| g)) && self.circle_edit.is_some();
                ok(check, "twice: Apply after the space makes nothing, the card still up, still typing", still);
                // The words as they were, typed over the field.
                type_keys(vec![Key::SelectAll, Key::Insert(SPELL_REQUEST)]);
            }
            96 => {
                ok(check, "twice typed through UIKit: the words as they were, over them", typed("twice: words back"));
                circle_events("twice: words back");
                self.qa_circle_said("twice: words back", cx);
                ok(check, "twice: the words back as they were still want Return: typing, no preview, nothing changed", self.qa_circle_phase() == "typing" && self.qa_circle_preview().is_none() && self.circle_request.read(cx).value() == SPELL_REQUEST && check.left.as_ref().is_some_and(|(_, g)| g == &self.live.graph));
                type_keys(vec![Key::Insert("\n")]);
            }
            97 => {
                ok(check, "twice typed through UIKit: Return over the words back", typed("twice: Return again over them"));
                circle_events("twice: Return over the words back");
                self.qa_circle_said("twice: Return over the words back", cx);
                ok(check, "twice: Return over the words back reads the rename again: its preview the one rename as typed", self.qa_circle_rename_previewed(check, cx));
                self.apply_circle_edit(window, cx);
            }
            98 => {
                circle_events("twice: Apply");
                ok(check, "twice: applied, the name as typed without its space, the one change, the card gone", self.qa_circle_renamed(check));
                self.qa_circle_round_end(check, "twice", window, cx);
            }
            99 => ok(check, "twice: one undo gives back the board as before the circle's rename", check.applied && check.left.as_ref().is_some_and(|(_, g)| g == &self.live.graph)),
            // Settings, as the drawer opens it, on Board model with the remote model's fields.
            // The drawer is not out here (nothing has opened it since the start): only what its Settings row sets.
            100 => {
                self.settings_tab = SettingsTab::Model;
                self.form.remote = true;
                self.panel = Panel::Settings;
            }
            // Its Model field focused as a tap gives it.
            101 => self.form.model.update(cx, |state, cx| state.focus(window, cx)),
            // Keyboard up: a word composed after the words there, as the Chinese keyboard gives it.
            102 => {
                ok(check, "settings: the Model field focused with the keyboard, Board model open", self.panel == Panel::Settings && self.settings_tab == SettingsTab::Model && focused == "settings model" && ime > 0.0);
                check.draft = Some(format!("{}草稿", self.form.model.read(cx).value()));
                type_keys(vec![Key::End, Key::Mark("caogao"), Key::Insert("草稿")]);
            }
            // Each look has its screen as measured: what changes it next (a pan, a tap, the keys put away) is a step of
            // its own, after the screenshot is had.
            103 => {
                look(check, "settings typed, keyboard up", "32-settings-typed");
                ok(check, "32 typed through UIKit: the word composed and committed", typed("32"));
                let value = self.form.model.read(cx).value().to_string();
                ok(check, "settings: the words as typed, the field still focused, the keyboard up", check.draft.as_deref() == Some(value.as_str()) && focused == "settings model" && ime > 0.0);
                let (sheet_clear, header_clear, field_shown) = self.qa_settings(window, h, ime, cx);
                ok(check, "settings: the sheet, its header and Done clear of the keyboard, inside the safe area", sheet_clear && header_clear);
                ok(check, "settings: the Model field shown in the page above the keyboard", field_shown);
                let field = self.form.model.read(cx).input_bounds();
                check.settings_y = Some(f32::from(field.origin.y));
            }
            // The page panned up where nothing but the page takes it: beside the groups, under the header.
            104 => {
                let s = self.qa_sheet(window);
                let at = if s.compact { point(px(s.left + 8.0), px(s.top + s.header_h + 40.0)) } else { point(px(s.left + s.nav_w + 8.0), px(s.top + s.header_h + 40.0)) };
                pan(window, cx, at, -200.0);
            }
            105 => {
                look(check, "settings scrolled", "33-settings-scrolled");
                self.qa_settings(window, h, ime, cx);
                let now_y = f32::from(self.form.model.read(cx).input_bounds().origin.y);
                println!("{}", serde_json::json!({ "qa_keyboard": "settings scrolled", "field_top_before": check.settings_y, "field_top_after": now_y }));
                ok(check, "settings: the page scrolled under the keyboard: the field moved up", check.settings_y.is_some_and(|y| now_y < y - 1.0));
                ok(check, "settings: scrolling kept the sheet up, the field focused, the keyboard up", self.panel == Panel::Settings && focused == "settings model" && ime > 0.0);
            }
            106 => {
                let at = self.qa_tab_at(window, 0);
                tap(window, cx, at);
            }
            107 => {
                look(check, "settings General tapped", "34-settings-general");
                let (sheet_clear, header_clear, _) = self.qa_settings(window, h, ime, cx);
                ok(check, "settings: General tapped, General open, the sheet up", self.panel == Panel::Settings && self.settings_tab == SettingsTab::General);
                ok(check, "settings: the hidden field gave its keys up, to nothing, not the board", focused == "none");
                let whole = self.qa_sheet(window);
                ok(check, "settings: the keyboard down, the sheet whole again and clear", ime <= 0.0 && whole.keyboard <= 0.0 && sheet_clear && header_clear);
                ok(check, "settings: the draft kept in the Model field", check.draft.as_deref() == Some(&*self.form.model.read(cx).value()));
            }
            108 => {
                let at = self.qa_tab_at(window, 3);
                tap(window, cx, at);
            }
            109 => {
                ok(check, "settings: Board model tapped back, the draft there, the field not focused", self.panel == Panel::Settings && self.settings_tab == SettingsTab::Model && check.draft.as_deref() == Some(&*self.form.model.read(cx).value()) && focused != "settings model");
                self.form.model.update(cx, |state, cx| state.focus(window, cx));
            }
            110 => {
                ok(check, "settings: the field focused again, the keyboard up", focused == "settings model" && ime > 0.0);
                type_keys(vec![Key::Resign]);
            }
            111 => {
                look(check, "settings keyboard put away", "35-settings-keyboard-down");
                ok(check, "35 the keyboard put away through UIKit", typed("35") && ime <= 0.0);
                self.qa_settings(window, h, ime, cx);
                ok(check, "settings: the draft kept, Board model still open", self.panel == Panel::Settings && self.settings_tab == SettingsTab::Model && check.draft.as_deref() == Some(&*self.form.model.read(cx).value()));
            }
            112 => {
                let at = self.qa_done_at(window);
                tap(window, cx, at);
            }
            113 => {
                look(check, "settings Done tapped", "36-settings-closed");
                ok(check, "settings: Done tapped, the sheet gone, the board has the keys", self.panel != Panel::Settings && focused == "board");
                ok(check, "settings: the draft still in the Model field", check.draft.as_deref() == Some(&*self.form.model.read(cx).value()));
            }
            // The new meeting's dialog, as New meeting (the drawer's, the meetings page's) opens it: nothing else.
            114 => {
                check.who_before = Some((self.live.id().to_string(), self.library.len(), self.panel));
                self.ask_who(cx);
            }
            115 => {
                look(check, "new meeting dialog", "37-who-open");
                let same = check.who_before.as_ref().is_some_and(|(id, n, panel)| id == self.live.id() && *n == self.library.len() && *panel == self.panel);
                let fresh = self.people.who.as_ref().is_some_and(|who| who.ticked.is_empty() && !who.exact && who.others == 2);
                ok(check, "who: the dialog up as New meeting opens it, nobody ticked, Auto, the meeting as it was", fresh && same);
                ok(check, "who: nothing listening, no meeting started", !self.pipeline.listening() && same);
            }
            // A tap on the dimmed window beside the card, halfway down: what puts it away without a meeting.
            116 => {
                let safe = crate::platform::safe_area(window);
                let fit = super::people_ui::who_fit(w, h, f32::from(safe.top), f32::from(safe.bottom));
                tap(window, cx, point(px(((w - fit.card_w) / 4.0).max(4.0)), px(h / 2.0)));
            }
            117 => {
                look(check, "new meeting dialog closed", "38-who-closed");
                let same = check.who_before.as_ref().is_some_and(|(id, n, panel)| id == self.live.id() && *n == self.library.len() && *panel == self.panel);
                ok(check, "who: a tap beside it put it away, no meeting made, the same meeting open, nothing listening", self.people.who.is_none() && same && !self.pipeline.listening());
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
