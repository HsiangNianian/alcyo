//! A one-off check on the iOS simulator only, never in an app anyone installs: with `ALCYO_QA_KEYBOARD=1` set (the
//! ipados-oldest workflow's keyboard run), the window is asked to turn to landscape, two made-up speakers are put in
//! the meeting, and the Speakers tab's Rename alert is opened through the app's own path, its field taking focus as a
//! tap gives it. The window's size and what the system says the keyboard covers (`ime.bottom`) are then printed, as
//! they are, for the screenshots beside them. Nothing about the keyboard or the layout is changed or made up here.

use super::ipad_speakers::SpeakerAlert;
use super::*;
use std::sync::Mutex;

/// How far the check has got, from the first frame.
struct Check {
    started: Instant,
    step: u8,
}

static CHECK: Mutex<Option<Check>> = Mutex::new(None);

/// Made-up names, nobody's.
const SPEAKERS: [&str; 2] = ["Sample Speaker A", "Sample Speaker B"];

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
    /// One step of the check, each frame while it runs.
    pub(super) fn qa_keyboard(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !on() {
            return;
        }
        let mut check = CHECK.lock().expect("qa lock");
        let check = check.get_or_insert_with(|| Check { started: Instant::now(), step: 0 });
        let at = check.started.elapsed().as_secs_f32();
        let size = window.viewport_size();
        let (w, h, ime) = (f32::from(size.width), f32::from(size.height), f32::from(window.insets().ime.bottom));
        let say = |what: &str| println!("{{\"qa_keyboard\":\"{what}\",\"at_s\":{at:.1},\"window_w\":{w},\"window_h\":{h},\"ime_bottom\":{ime}}}");
        match check.step {
            0 if at >= 4.0 => {
                say("start");
                ask_for_landscape();
                for (i, name) in SPEAKERS.iter().enumerate() {
                    self.live.add_line(Some(name), &format!("Sample line {}.", i + 1), None);
                }
                check.step = 1;
            }
            1 if at >= 9.0 => {
                say("before focus");
                self.open_speaker_alert(SpeakerAlert::Rename(SPEAKERS[0].to_string()), window, cx);
                check.step = 2;
            }
            2..=4 if at >= 12.0 + 4.0 * f32::from(check.step - 2) => {
                // Whether the alert is up and its field has focus is told only as yes or no, for a run with no keyboard.
                let focused = gpui_kit::Focusable::focus_handle(self.speaker_name.read(cx), cx).is_focused(window);
                say(if self.speaker_alert.is_some() && focused { "measured, field focused" } else { "measured, field NOT focused" });
                check.step += 1;
            }
            5 => {
                let landscape = if w > h { "verified" } else { "NOT VERIFIED (window is not landscape)" };
                let keyboard = if ime > 0.0 { "verified" } else { "NOT VERIFIED (ime.bottom is 0: no software keyboard seen)" };
                println!("{{\"qa_keyboard\":\"done\",\"window_w\":{w},\"window_h\":{h},\"ime_bottom\":{ime},\"landscape\":\"{landscape}\",\"keyboard\":\"{keyboard}\",\"speech_permission\":\"{}\"}}", speech_permission());
                check.step = 6;
            }
            _ => {}
        }
        if check.step < 6 {
            window.request_animation_frame();
        }
    }
}
