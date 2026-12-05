//! The board floating over other apps on the iPad (Picture in Picture, crates/ui/src/pip.rs): the Float
//! button, what the window's play and pause do, and its frames. A frame is drawn only while the window is on
//! screen (or, with "Float when you leave" on, while the app is on screen and listening, so the system has a
//! picture to float from), and only when what it shows changed: the board, the last line, listening or paused,
//! the clock's second (crates/export/src/float.rs's Pacer). Laid out here, where the glyphs are; drawn elsewhere,
//! on the CPU, as the iPad lets no app in the background use the GPU.

use super::*;
use alcyo_export::float::{Fonts, Key, Look, Pacer};

#[derive(Default)]
pub(super) struct Float {
    pip: Option<crate::pip::Pip>,
    pacer: Pacer,
    fonts: Option<Arc<Fonts>>,
    /// A frame is being drawn.
    drawing: bool,
    /// Whether the system may open the window by itself when the app is left, as last told.
    auto: bool,
    /// The Float button was pressed before the window could open: when, to try again for a moment.
    wanted: Option<Instant>,
    /// When the window was last made ready and could not be, so it is not tried at every pump.
    failed_at: Option<Instant>,
}

/// How long a press on Float keeps trying while the system gets the window ready.
const WANT_FOR: Duration = Duration::from_secs(2);

/// Who said a line, as the transcript names them: "Speaker A" for a letter.
fn speaker_name(name: &str) -> String {
    if name.chars().count() == 1 {
        ta!("speaker-letter", name = name.to_string())
    } else {
        name.to_string()
    }
}

impl Workbench {
    /// The window is open, for the button to show it.
    pub(super) fn floating(&self) -> bool {
        self.ipad_float.pip.as_ref().is_some_and(|pip| pip.active())
    }

    /// The Float button: open the window, or close it. Where this iPad has no Picture in Picture, Slide Over is
    /// the way to keep the board in sight, and the button says so.
    pub(super) fn float_pressed(&mut self, cx: &mut Context<Self>) {
        if !crate::pip::supported() {
            self.info = Some(t("ipad-float-slide-over").to_string());
            cx.notify();
            return;
        }
        if self.ipad_float.pip.is_none() {
            self.ipad_float.pip = crate::pip::Pip::new();
        }
        if self.ipad_float.pip.is_none() {
            self.info = Some(t("ipad-float-slide-over").to_string());
            cx.notify();
            return;
        }
        if self.floating() {
            if let Some(pip) = &self.ipad_float.pip {
                pip.stop();
            }
            self.ipad_float.wanted = None;
        } else {
            // A picture first, drawn here and now, so the window opens on the board rather than on nothing.
            let (composed, look) = self.float_scene();
            let fonts = self.ipad_float.fonts.get_or_insert_with(|| Arc::new(Fonts::default())).clone();
            let drawn = composed.map(|c| c.draw());
            let frame = alcyo_export::float::frame(drawn.as_ref(), &look, &fonts);
            if let Some(pip) = &self.ipad_float.pip {
                pip.set_listening(self.pipeline.listening());
                pip.show(&frame);
                self.ipad_float.wanted = (!pip.start()).then(Instant::now);
            }
        }
        cx.notify();
    }

    /// The window's pause: listening stops for now, in the same meeting, as when a call takes the microphone
    /// (ipad_away.rs), its time and its file the meeting's.
    fn float_pause(&mut self) {
        self.forget_interruption();
        self.draft = None;
        self.pipeline.pause_mic();
        self.listening_stopped();
    }

    /// The window's play: listening goes on in the meeting. From the background the system may refuse the
    /// microphone, which is said as a pause to resume once back (Event::ResumeFailed).
    fn float_resume(&mut self) {
        self.forget_interruption();
        let keep = self.keep_for_listening();
        self.pipeline.resume_mic(self.sources(), keep);
        self.listening_since = Some(Instant::now());
    }

    /// The board as it is now, laid out, and what the frame says besides.
    fn float_scene(&mut self) -> (Option<alcyo_export::ink::Composed>, Look) {
        let listening = self.pipeline.listening();
        let line = self.live.lines.iter().rev().find_map(|l| {
            let text = l["text"].as_str().filter(|t| !t.trim().is_empty())?;
            Some((l["speaker"].as_str().map(speaker_name), text.to_string()))
        });
        let look = Look {
            listening,
            status: if listening { t("listening") } else { t("ipad-float-paused") }.to_string(),
            clock: crate::import_audio::clock(self.recorded().as_secs_f64()),
            line,
        };
        if self.live.graph.nodes.is_empty() {
            return (None, look);
        }
        let image = self.live.board_images().get(self.live.page()).cloned().flatten().and_then(|reference| match &self.store {
            Some(store) => store.page_image(self.live.id(), &reference).ok(),
            None => alcyo_meetings::decode_data_url(&reference).ok(),
        });
        let glyphs = &mut self.ink.borrow_mut().glyphs;
        let composed = alcyo_export::ink::compose_board(&self.live.graph, &self.live.memory, image.as_ref(), &Default::default(), glyphs);
        (Some(composed), look)
    }

    /// Looked at with every pump on the iPad: what the window asked for, the system told to open it by itself or
    /// not, and the next frame when one is due.
    pub(super) fn float_tick(&mut self, changed: &mut bool, cx: &mut Context<Self>) {
        let listening = self.pipeline.listening();
        // Ready while listening, so a press on Float, or leaving the app, finds the window prepared. Made only
        // with the app on screen, as its picture's layer goes into the app's window.
        let retry = self.ipad_float.failed_at.is_none_or(|at| at.elapsed() > Duration::from_secs(10));
        if self.ipad_float.pip.is_none() && listening && retry && crate::pip::supported() && crate::pip::Pip::app_active() {
            self.ipad_float.pip = crate::pip::Pip::new();
            self.ipad_float.failed_at = self.ipad_float.pip.is_none().then(Instant::now);
        }
        let Some(events) = self.ipad_float.pip.as_ref().map(|pip| pip.events()) else { return };
        for event in events {
            *changed = true;
            match event {
                crate::pip::FromPip::Play if !self.pipeline.listening() => self.float_resume(),
                crate::pip::FromPip::Pause if self.pipeline.listening() => self.float_pause(),
                crate::pip::FromPip::Failed(why) => self.notice = Some(ta!("ipad-float-failed", error = why)),
                _ => {}
            }
        }
        let Some(pip) = &self.ipad_float.pip else { return };
        let listening = self.pipeline.listening();
        pip.set_listening(listening);
        let auto = self.form.saved.float_on_leave && listening;
        if auto != self.ipad_float.auto {
            pip.set_auto(auto);
            self.ipad_float.auto = auto;
        }
        if let Some(at) = self.ipad_float.wanted {
            if pip.start() || at.elapsed() > WANT_FOR {
                self.ipad_float.wanted = None;
            }
        }
        let visible = pip.visible();
        // Out of sight, the clock is not shown, so its ticking draws nothing.
        let second = if visible { self.recorded().as_secs() } else { 0 };
        let key = Key { board: self.live.changes, line: self.live.lines.len(), listening, second };
        let wanted = visible || (auto && crate::pip::Pip::app_active());
        if self.ipad_float.drawing || !self.ipad_float.pacer.due(Instant::now(), wanted, key) {
            return;
        }
        self.ipad_float.drawing = true;
        let (composed, look) = self.float_scene();
        let fonts = self.ipad_float.fonts.get_or_insert_with(|| Arc::new(Fonts::default())).clone();
        let drawing = cx.background_executor().spawn(async move {
            let drawn = composed.map(|c| c.draw());
            alcyo_export::float::frame(drawn.as_ref(), &look, &fonts)
        });
        cx.spawn(async move |this, cx| {
            let frame = drawing.await;
            let _ = this.update(cx, |this, _| {
                this.ipad_float.drawing = false;
                if let Some(pip) = &this.ipad_float.pip {
                    pip.show(&frame);
                }
            });
        })
        .detach();
    }
}
