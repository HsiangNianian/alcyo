//! Listening while the iPad is away from Alcyo: another app in front, or the screen locked (UIBackgroundModes: audio,
//! started in front as always). The transcript goes on; a remote model goes on drawing; the local model waits
//! (`Session::pause_local`) and draws the lines that queued once the app is back. Nothing is drawn on screen
//! meanwhile: gpui-pre-ios pauses its display link in the background, and frames come only from it, so Metal is not
//! touched (iPadOS ends an app that uses the graphics there).
//!
//! On return the window says what happened, quietly: how long it kept listening and how many lines it heard. A call
//! or Siri taking the microphone pauses listening instead (alcyo_audio::background), said with a Resume button, and
//! it goes on in the same meeting when the system says it may, or once the app is back.

use super::*;
use alcyo_audio::background::{away_note, Do, Interruption};
use alcyo_audio::SessionEvent;
use gpui_kit::AnyElement;

/// What the iPad's background did to listening.
#[derive(Default)]
pub(super) struct Away {
    /// In the background since then, listening, with this many lines in the meeting.
    since: Option<(Instant, usize)>,
    /// Out of sight: nothing that could make a window or draw is started (the room display is not looked for).
    pub(super) hidden: bool,
    /// Listening the system cut off, to go on with.
    interruption: Interruption,
    /// Said on return, in the meeting it is about: how long it listened away, and what it heard meanwhile.
    note: Option<(String, String, Option<String>)>,
}

impl Workbench {
    /// Gone to the background, or the screen locked.
    pub(super) fn went_away(&mut self) {
        self.away.hidden = true;
        let listening = self.pipeline.listening();
        self.away.since = listening.then(|| (Instant::now(), self.live.lines.len()));
        if listening {
            // Apple's recognizer is not documented to carry on in the background: said in the log, so a device test
            // can tell. What is heard keeps flowing either way, and is kept if the meeting keeps its audio.
            alcyo_diag::event("listen.background", serde_json::json!({ "hearing": self.hearing, "apple": self.form.saved.system_speech, "keep_audio": self.form.saved.keep_audio }));
        }
    }

    /// In front again.
    pub(super) fn came_back(&mut self) {
        self.away.hidden = false;
        if let Some((since, lines)) = self.away.since.take() {
            alcyo_diag::event("listen.back", serde_json::json!({ "seconds": since.elapsed().as_secs(), "lines": self.live.lines.len().saturating_sub(lines) }));
            if self.pipeline.listening() {
                self.away.note = away_note(since.elapsed(), lines, self.live.lines.len()).map(|(minutes, heard)| {
                    let local = matches!(engine_of(&backend_from(&self.form.saved, self.live.local_only(), &self.binaries, &self.models)), Engine::Local(_));
                    let detail = match (heard, local) {
                        (0, _) => None,
                        (n, true) => Some(ta!("away-heard-local", n = n)),
                        (n, false) => Some(ta!("away-heard", n = n)),
                    };
                    (self.live.id().to_string(), ta!("kept-listening-away", n = minutes), detail)
                });
            }
        }
        let meeting = self.live.id().to_string();
        let todo = self.away.interruption.back(&meeting);
        self.act_on_interruption(todo);
    }

    /// The audio session was interrupted, or the interruption ended.
    pub(super) fn session_changed(&mut self, event: SessionEvent) {
        let meeting = self.live.id().to_string();
        let todo = match event {
            SessionEvent::Interrupted { by_app } => self.away.interruption.began(by_app, self.pipeline.listening(), &meeting),
            SessionEvent::Ended { resume } => self.away.interruption.ended(resume, &meeting, !self.away.hidden),
        };
        self.act_on_interruption(todo);
    }

    /// Whether the system paused listening in the meeting on screen (the Live Activity shows it paused).
    pub(super) fn paused_by_system(&self) -> bool {
        self.away.interruption.paused_by_app(self.live.id()).is_some()
    }

    /// Resume was pressed, here or on the Lock Screen.
    pub(super) fn resume_pressed(&mut self) {
        let meeting = self.live.id().to_string();
        let todo = self.away.interruption.resume(&meeting);
        self.act_on_interruption(todo);
    }

    /// Listening paused by the system could not start again. A failure of listening since stopped by hand, or
    /// started again, is old news.
    pub(super) fn resume_failed(&mut self, attempt: u64, error: String) {
        alcyo_diag::event("listen.resume_failed", serde_json::json!({ "error": error, "hidden": self.away.hidden, "current": attempt == self.pipeline.attempt() }));
        if attempt != self.pipeline.attempt() || !self.pipeline.listening() {
            return;
        }
        // Whatever it heard before failing is the meeting's, as on any stop.
        self.pipeline.pause_mic();
        self.listening_stopped();
        let meeting = self.live.id().to_string();
        self.away.interruption.resume_failed(&meeting, !self.away.hidden);
    }

    /// Listening was started or stopped by hand, or another meeting opened: the system's pause is over.
    pub(super) fn forget_interruption(&mut self) {
        self.away.interruption.forget();
    }

    fn act_on_interruption(&mut self, todo: Do) {
        match todo {
            Do::Nothing => {}
            Do::Pause => {
                alcyo_diag::event("listen.paused_by_system", serde_json::json!({ "hidden": self.away.hidden }));
                self.draft = None;
                self.pipeline.pause_mic();
                self.listening_stopped();
            }
            // A replay started meanwhile has the board: Resume stays offered until it ends.
            Do::Resume if self.replay.is_some() => {
                let meeting = self.live.id().to_string();
                self.away.interruption.resume_failed(&meeting, true);
            }
            Do::Resume => {
                alcyo_diag::event("listen.resumed", serde_json::json!({ "hidden": self.away.hidden }));
                let keep = self.keep_for_listening();
                self.pipeline.resume_mic(self.sources(), keep);
                // Paused from the Lock Screen before the system's pause, it stays paused, the clock still.
                if self.paused {
                    self.paused_since = Some(Instant::now());
                } else {
                    self.listening_since = Some(Instant::now());
                }
            }
        }
    }

    /// The notices about the background, over the board with the others: the pause with its Resume, and the quiet
    /// word on return.
    pub(super) fn away_notices(&mut self, float: impl Fn() -> gpui_kit::Div, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut notices = vec![];
        if let Some(by_app) = self.away.interruption.paused_by_app(self.live.id()) {
            notices.push(
                float()
                    .id("paused-notice")
                    .max_w(px(560.))
                    .pl_3()
                    .pr_1()
                    .py(px(4.))
                    .gap_2()
                    .items_center()
                    .text_ui()
                    .child(div().size(px(8.)).flex_none().rounded_full().bg(rgb(pal().muted)))
                    .child(div().flex_1().min_w_0().py(px(2.)).child(if by_app { t("paused-another-app-took-the-mic") } else { t("paused-the-mic-was-turned-off") }))
                    .child(button("resume-listening", t("resume-listening")).on_click(cx.listener(|this, _, _, cx| {
                        this.resume_pressed();
                        cx.notify();
                    })))
                    .into_any_element(),
            );
        } else if let Some((_, title, detail)) = self.away.note.clone().filter(|(meeting, ..)| meeting == self.live.id()) {
            notices.push(
                float()
                    .id("away-notice")
                    .max_w(px(560.))
                    .pl_3()
                    .pr_1()
                    .py(px(4.))
                    .gap_2()
                    .text_ui()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .py(px(2.))
                            .flex()
                            .flex_col()
                            .child(div().flex().items_center().gap_2().child(div().size(px(8.)).flex_none().rounded_full().bg(rgb(pal().recording))).child(title))
                            .when_some(detail, |d, detail| d.child(div().text_small().text_color(rgb(pal().muted)).child(detail))),
                    )
                    .child(icon_button("dismiss-away", "x", t("dismiss")).on_click(cx.listener(|this, _, _, cx| {
                        this.away.note = None;
                        cx.notify();
                    })))
                    .into_any_element(),
            );
        }
        notices
    }
}
