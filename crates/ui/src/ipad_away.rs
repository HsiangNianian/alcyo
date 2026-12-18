//! Listening while the iPad is away from Alcyo: another app in front, or the screen locked (UIBackgroundModes: audio,
//! started in front as always). The transcript goes on; a remote model goes on drawing; the local model goes on
//! drawing while iPadOS runs the continued processing task that lets it use the GPU there (background_draw.rs), and
//! otherwise waits (`Session::pause_local`), drawing the lines that queued, in order, once the app is back; the
//! floating board and the Live Activity say so meanwhile. Nothing is drawn on screen
//! meanwhile: gpui-pre-ios pauses its display link in the background, and frames come only from it, so Metal is not
//! touched (iPadOS ends an app that uses the graphics there). The floating board (ipad_float.rs) is the exception:
//! its frames are drawn on the CPU and handed to the system's Picture in Picture window.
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
    /// The local model was held back while away, for some of the time at least.
    held_back: bool,
}

impl Workbench {
    /// Gone to the background, or the screen locked.
    pub(super) fn went_away(&mut self) {
        self.away.hidden = true;
        self.away.held_back = false;
        let listening = self.pipeline.listening();
        self.away.since = listening.then(|| (Instant::now(), self.lines_heard()));
        if listening {
            // Apple's recognizer is not documented to carry on in the background: said in the log, so a device test
            // can tell. What is heard keeps flowing either way, and is kept if the meeting keeps its audio.
            alcyo_diag::event("listen.background", serde_json::json!({ "hearing": self.hearing, "apple": self.form.saved.system_speech, "keep_audio": self.form.saved.keep_audio }));
        }
    }

    /// Whether the board is drawn by the model inside the app, as chosen now: no remote model set up, or the
    /// meeting kept on the device. Looked at with every pump, so without reading the models' folder.
    fn draws_locally(&self) -> bool {
        let saved = &self.form.saved;
        crate::platform::local_models() && !(saved.enabled && saved.is_complete() && !self.live.local_only())
    }

    /// Stop the local model while away unless iPadOS lets it use the GPU there (background_draw.rs), and let it go
    /// on once it may: back in front, the lines that queued are drawn, in order.
    pub(super) fn gate_local_model(&mut self) {
        let task = self.background_draw.task();
        match self.background_draw.gate.step(self.away.hidden, task) {
            Some(true) => {
                alcyo_diag::event("model.background_gate", serde_json::json!({ "held": true, "task": format!("{task:?}") }));
                self.away.held_back |= self.away.since.is_some();
                self.session().pause_local();
            }
            Some(false) => {
                alcyo_diag::event("model.background_gate", serde_json::json!({ "held": false, "task": format!("{task:?}") }));
                self.session().resume_local();
            }
            None => {}
        }
    }

    /// What the local model has to do now, or has queued: listening, lines to draw, a summary, a tidy, an import's
    /// drawing, or any request under way (background_draw.rs's [`crate::background_draw::Work`]).
    pub(super) fn local_model_work(&self) -> crate::background_draw::Work {
        crate::background_draw::Work {
            listening: self.pipeline.listening() || self.paused_by_system(),
            lines: self.lines_waiting() as u64,
            summary: self.summary.job.is_some(),
            tidy: self.tidying.is_some(),
            import: self.import_draws(),
            asking: self.session().working().now(),
        }
    }

    /// With every pump on the iPad: the continued processing task asked for as the local model gets work (listening
    /// starts; or, stopped, a summary, a tidy or lines still to draw), told how far it has got, and ended once all of
    /// it is done (TestFlight 0.36.2, item 4); and the local model stopped at once if the task ends while away
    /// (cancelled from the system's progress view).
    pub(super) fn pump_background_draw(&mut self) {
        use crate::background_draw::{hold_task, Doing};
        let local = self.draws_locally();
        let work = self.local_model_work();
        let wanted = hold_task(local, work);
        let waiting = work.lines;
        let heard = if wanted { self.live.lines.iter().filter(|l| !l["manual"].as_bool().unwrap_or(false) && !alcyo_meetings::is_held(l)).count() as u64 } else { 0 };
        let now = crate::background_draw::Wanted { wanted, front: !self.away.hidden, heard, undrawn: waiting };
        let doing = work.doing();
        self.background_draw.sync(now, || {
            let lines = if waiting == 0 { t("background-draw-caught-up").to_string() } else { ta!("background-draw-waiting", n = waiting) };
            match doing {
                Some(Doing::Summary) => (t("background-work-summary").to_string(), if waiting == 0 { t("background-work-going-on").to_string() } else { lines }),
                Some(Doing::Tidy) => (t("background-work-tidy").to_string(), t("background-work-going-on").to_string()),
                Some(Doing::Finishing) => (t("background-work-finishing").to_string(), t("background-work-going-on").to_string()),
                Some(Doing::Drawing) | None => (t("background-draw-title").to_string(), lines),
            }
        });
        self.gate_local_model();
    }

    /// The board will not change until the app is back: the local model is held back while away. Said by the
    /// floating board and the Live Activity.
    pub(super) fn board_waits_for_return(&self) -> bool {
        self.background_draw.gate.paused() && self.draws_locally()
    }

    /// How many lines the meeting has, not counting places held for sentences taken as commands, never said.
    fn lines_heard(&self) -> usize {
        self.live.lines.iter().filter(|l| !alcyo_meetings::is_held(l)).count()
    }

    /// In front again.
    pub(super) fn came_back(&mut self) {
        self.away.hidden = false;
        if let Some((since, lines)) = self.away.since.take() {
            alcyo_diag::event("listen.back", serde_json::json!({ "seconds": since.elapsed().as_secs(), "lines": self.lines_heard().saturating_sub(lines) }));
            if self.pipeline.listening() {
                // The local model held back at some time while away: the board is catching up now.
                let local = (std::mem::take(&mut self.away.held_back) || self.background_draw.gate.paused()) && self.draws_locally();
                self.away.note = away_note(since.elapsed(), lines, self.lines_heard()).map(|(minutes, heard)| {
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
        // The microphone is opened again: asked for as any start is (permission_ui.rs).
        if !self.permission_allows_listening() {
            return;
        }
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
