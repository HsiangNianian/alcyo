//! The iPad's Live Activity while listening: on the Lock Screen and in Notification Center, the meeting's name, how
//! long it has listened, whether it is paused, the latest line, and Pause / Resume and Stop buttons. The Control
//! Center control (iPadOS 18+) starts and stops listening.
//!
//! ActivityKit is Swift only: crates/ui/apple/live_activity.swift does the work, behind the C functions here; the
//! widget extension that draws it is packaging/ios/widgets. This side decides when to start, update and end it, and
//! takes the commands the buttons and the control leave. Elsewhere it does nothing.

use std::time::{Duration, Instant};

/// What the activity shows; None when not listening.
#[derive(Clone, Debug, PartialEq)]
pub struct Shown {
    pub title: String,
    pub speaker: String,
    pub line: String,
    pub paused: bool,
    /// Seconds listened. The widget counts on by itself while listening, so a change of this alone sends nothing.
    pub elapsed: f64,
}

/// A command from the Lock Screen or the control.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Command {
    Pause,
    Resume,
    Stop,
    Start,
}

/// What to do with the activity this frame.
#[derive(Debug, PartialEq)]
pub enum Step {
    Nothing,
    Show,
    End,
}

/// A new line goes to the Lock Screen at most this often.
const LINE_EVERY: Duration = Duration::from_secs(5);
/// Sent again this often even when nothing changed, so its stale date (three minutes, live_activity.swift) is not
/// reached while the app runs.
const HEARTBEAT: Duration = Duration::from_secs(60);

/// What was last sent, and when.
#[derive(Default)]
pub struct Tracker {
    sent: Option<(Shown, Instant)>,
}

impl Tracker {
    /// What `want` asks of the activity now.
    pub fn step(&mut self, want: Option<&Shown>, now: Instant) -> Step {
        match (want, &self.sent) {
            (None, None) => Step::Nothing,
            (None, Some(_)) => {
                self.sent = None;
                Step::End
            }
            (Some(want), Some((sent, at))) => {
                let since = now.duration_since(*at);
                let state = want.title != sent.title || want.paused != sent.paused;
                let line = (want.line != sent.line || want.speaker != sent.speaker) && since >= LINE_EVERY;
                if state || line || since >= HEARTBEAT {
                    self.sent = Some((want.clone(), now));
                    Step::Show
                } else {
                    Step::Nothing
                }
            }
            (Some(want), None) => {
                self.sent = Some((want.clone(), now));
                Step::Show
            }
        }
    }
}

/// The activity, kept in step with listening.
#[derive(Default)]
pub struct LiveActivity {
    tracker: Tracker,
    listening: Option<bool>,
}

impl LiveActivity {
    /// Called each frame with what listening is now.
    pub fn sync(&mut self, want: Option<Shown>) {
        let on = want.is_some();
        if self.listening != Some(on) {
            self.listening = Some(on);
            platform::set_listening(on);
        }
        match self.tracker.step(want.as_ref(), Instant::now()) {
            Step::Nothing => {}
            Step::Show => platform::show(want.as_ref().expect("shown")),
            Step::End => platform::end(0),
        }
    }

    /// The next command left by a button or the control.
    pub fn command(&self) -> Option<Command> {
        match platform::take_command() {
            1 => Some(Command::Pause),
            2 => Some(Command::Resume),
            3 => Some(Command::Stop),
            4 => Some(Command::Start),
            _ => None,
        }
    }
}

/// At launch: an activity a killed run left behind goes, and the control learns the app is not listening.
#[cfg_attr(not(target_os = "ios"), allow(dead_code))]
pub fn launched() {
    platform::keep_intents();
    platform::end(0);
    platform::set_listening(false);
}

/// The app is quitting: the activity goes with it, waited for a moment.
#[cfg_attr(not(target_os = "ios"), allow(dead_code))]
pub fn quitting() {
    platform::set_listening(false);
    platform::end(500);
}

#[cfg(target_os = "ios")]
mod platform {
    use std::ffi::{c_char, CString};

    extern "C" {
        fn alcyo_live_show(title: *const c_char, speaker: *const c_char, line: *const c_char, elapsed: f64, paused: bool);
        fn alcyo_live_end(wait_ms: i32);
        fn alcyo_live_take_command() -> i32;
        fn alcyo_live_set_listening(on: bool);
        fn alcyo_live_intents() -> i32;
    }

    fn c(text: &str) -> CString {
        CString::new(text.replace('\0', "")).unwrap_or_default()
    }

    pub fn show(shown: &super::Shown) {
        let (title, speaker, line) = (c(&shown.title), c(&shown.speaker), c(&shown.line));
        // SAFETY: the strings live across the call, which copies them.
        unsafe { alcyo_live_show(title.as_ptr(), speaker.as_ptr(), line.as_ptr(), shown.elapsed, shown.paused) }
    }

    pub fn end(wait_ms: i32) {
        // SAFETY: a plain call.
        unsafe { alcyo_live_end(wait_ms) }
    }

    pub fn take_command() -> i32 {
        // SAFETY: a plain call, on the main thread as it asks.
        unsafe { alcyo_live_take_command() }
    }

    pub fn set_listening(on: bool) {
        // SAFETY: a plain call.
        unsafe { alcyo_live_set_listening(on) }
    }

    pub fn keep_intents() {
        // SAFETY: a plain call.
        let _ = unsafe { alcyo_live_intents() };
    }
}

#[cfg(not(target_os = "ios"))]
mod platform {
    pub fn show(_: &super::Shown) {}
    pub fn end(_: i32) {}
    pub fn take_command() -> i32 {
        0
    }
    pub fn set_listening(_: bool) {}
    pub fn keep_intents() {}
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(line: &str, paused: bool) -> Shown {
        Shown { title: "Pricing review".into(), speaker: "Chen".into(), line: line.into(), paused, elapsed: 0.0 }
    }

    #[test]
    fn starts_when_listening_starts_and_ends_when_it_stops() {
        let mut t = Tracker::default();
        let now = Instant::now();
        assert_eq!(t.step(None, now), Step::Nothing);
        assert_eq!(t.step(Some(&shown("", false)), now), Step::Show);
        assert_eq!(t.step(Some(&shown("", false)), now + Duration::from_millis(33)), Step::Nothing);
        assert_eq!(t.step(None, now + Duration::from_secs(1)), Step::End);
        assert_eq!(t.step(None, now + Duration::from_secs(2)), Step::Nothing);
    }

    #[test]
    fn pausing_and_renaming_go_at_once_and_lines_at_most_every_five_seconds() {
        let mut t = Tracker::default();
        let now = Instant::now();
        t.step(Some(&shown("a", false)), now);
        assert_eq!(t.step(Some(&shown("a", true)), now + Duration::from_millis(100)), Step::Show, "paused");
        let mut renamed = shown("a", true);
        renamed.title = "Budget".into();
        assert_eq!(t.step(Some(&renamed), now + Duration::from_millis(200)), Step::Show, "renamed");
        renamed.line = "b".into();
        assert_eq!(t.step(Some(&renamed), now + Duration::from_secs(2)), Step::Nothing, "a line waits");
        assert_eq!(t.step(Some(&renamed), now + Duration::from_secs(6)), Step::Show, "and goes");
    }

    #[test]
    fn the_time_alone_sends_nothing_but_a_heartbeat_keeps_it_fresh() {
        let mut t = Tracker::default();
        let now = Instant::now();
        let mut s = shown("a", false);
        t.step(Some(&s), now);
        s.elapsed = 30.0;
        assert_eq!(t.step(Some(&s), now + Duration::from_secs(30)), Step::Nothing);
        assert_eq!(t.step(Some(&s), now + Duration::from_secs(61)), Step::Show);
    }
}
