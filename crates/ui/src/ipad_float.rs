//! The board floating over other apps on the iPad (Picture in Picture, crates/ui/src/pip.rs): the Float
//! button, what the window's play and pause do, and its frames. A frame is drawn only while the window is on
//! screen (or, with "Float when you leave" on, while the app is on screen and listening, so the system has a
//! picture to float from), and only when what it shows changed: the board, the last line, listening or paused,
//! the clock's second (crates/export/src/float.rs's Pacer). Laid out here, where the glyphs are; drawn elsewhere,
//! on the CPU, as the iPad lets no app in the background use the GPU. Frames are as many pixels as the window
//! takes (float.rs's `size_for`); the board and the last line are drawn again only when they change, the clock's
//! ticking only puts a new status over the same base.
//!
//! The window is for while the app is away: coming back to Alcyo closes it ([`Workbench::float_came_back`]), as a
//! window of frames the app hands over does not close itself the way a video's does. One opened with the Float
//! button while in the app stays until the app is left and come back to.

use super::*;
use alcyo_export::float::{Fonts, Key, Look, Pacer, Size};

/// What the base of a frame shows: the board's change count, the last line's place, and the frame's size.
#[derive(Clone, Copy, PartialEq, Eq)]
struct BaseKey {
    board: u64,
    line: usize,
    size: Size,
}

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
    /// The board and last line last drawn, for the next frames to put their status over.
    base: Option<(BaseKey, Arc<tiny_skia::Pixmap>)>,
    /// The window was opened with the Float button while the app was in front, and the app has not left since.
    opened_here: bool,
    /// The app went to the background since the window last opened here.
    left: bool,
    /// Whether listening was active on the previous tick (so stopping in background closes PiP).
    was_listening: bool,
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
            let size = alcyo_export::float::size_for(self.ipad_float.pip.as_ref().and_then(|p| p.render_size()));
            let latest = composed.as_ref().and_then(|c| c.latest());
            let drawn = composed.map(|c| c.draw());
            let frame = alcyo_export::float::frame(drawn.as_ref(), latest.as_ref(), &look, &fonts, size);
            self.ipad_float.opened_here = true;
            self.ipad_float.left = false;
            if let Some(pip) = &self.ipad_float.pip {
                pip.set_listening(self.hearing());
                pip.show(&frame);
                self.ipad_float.wanted = (!pip.start()).then(Instant::now);
            }
        }
        cx.notify();
    }

    /// Whether the meeting is being heard now: listening, and neither paused by hand (the window, the Live Activity,
    /// the listen button: the shared pause, [`Workbench::set_listening_paused`]) nor by the system (a call).
    fn hearing(&self) -> bool {
        self.pipeline.listening() && !self.paused
    }

    /// Listening belongs to the meeting on screen, heard or paused, so the window has something to float.
    fn in_listening(&self) -> bool {
        self.pipeline.listening() || self.paused_by_system()
    }

    /// The board as it is now, laid out, and what the frame says besides.
    fn float_scene(&mut self) -> (Option<alcyo_export::ink::Composed>, Look) {
        let look = self.float_look();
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

    /// What the frame says besides the board.
    fn float_look(&self) -> Look {
        let listening = self.hearing();
        let line = self.live.lines.iter().rev().find_map(|l| {
            let text = l["text"].as_str().filter(|t| !t.trim().is_empty())?;
            Some((l["speaker"].as_str().map(speaker_name), text.to_string()))
        });
        Look {
            listening,
            status: if listening { t("listening") } else { t("ipad-float-paused") }.to_string(),
            clock: crate::import_audio::clock(self.recorded().as_secs_f64()),
            line,
            // Away with the local model held back (background_draw.rs): the board catches up on return, said so.
            note: self.board_waits_for_return().then(|| t("board-waits-for-return").to_string()),
        }
    }

    /// Looked at with every pump on the iPad: what the window asked for, the system told to open it by itself or
    /// not, and the next frame when one is due.
    pub(super) fn float_tick(&mut self, changed: &mut bool, cx: &mut Context<Self>) {
        let listening = self.in_listening();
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
                // The same as the Live Activity's buttons: the shared pause, which on the iPad keeps the microphone
                // open and passes silence, so going on from the background needs nothing the system can refuse.
                crate::pip::FromPip::Play if self.paused_by_system() => self.resume_pressed(),
                crate::pip::FromPip::Play => self.set_listening_paused(false),
                crate::pip::FromPip::Pause => self.set_listening_paused(true),
                crate::pip::FromPip::Failed(why) => self.notice = Some(ta!("ipad-float-failed", error = why)),
                _ => {}
            }
        }
        let hearing = self.hearing();
        let Some(pip) = &self.ipad_float.pip else { return };
        let stopped_away = self.ipad_float.was_listening && !listening && !crate::pip::Pip::app_active();
        self.ipad_float.was_listening = listening;
        if stopped_away {
            self.ipad_float.wanted = None;
            pip.stop();
        }
        pip.set_listening(hearing);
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
        let size = alcyo_export::float::size_for(pip.render_size());
        // Out of sight, the clock is not shown, so its ticking draws nothing.
        let second = if visible { self.recorded().as_secs() } else { 0 };
        let key = Key { board: self.live.changes, line: self.live.lines.len(), listening: hearing, second, noted: self.board_waits_for_return(), width: size.w };
        let wanted = visible || (auto && crate::pip::Pip::app_active());
        if self.ipad_float.drawing || !self.ipad_float.pacer.due(Instant::now(), wanted, key) {
            return;
        }
        self.ipad_float.drawing = true;
        let fonts = self.ipad_float.fonts.get_or_insert_with(|| Arc::new(Fonts::default())).clone();
        let base_key = BaseKey { board: key.board, line: key.line, size };
        // The board and the last line as last drawn, when neither changed: only the status is new.
        let kept = self.ipad_float.base.as_ref().filter(|(k, _)| *k == base_key).map(|(_, base)| base.clone());
        let (composed, look) = if kept.is_some() { (None, self.float_look()) } else { self.float_scene() };
        let drawing = cx.background_executor().spawn(async move {
            let base = kept.unwrap_or_else(|| {
                let latest = composed.as_ref().and_then(|c| c.latest());
                let drawn = composed.map(|c| c.draw());
                let line = look.line.as_ref().map(|(who, text)| (who.as_deref(), text.as_str()));
                Arc::new(alcyo_export::float::base(drawn.as_ref(), latest.as_ref(), line, &fonts, size))
            });
            let frame = alcyo_export::float::frame_on(&base, &look, &fonts);
            (base, frame)
        });
        cx.spawn(async move |this, cx| {
            let (base, frame) = drawing.await;
            let _ = this.update(cx, |this, _| {
                this.ipad_float.drawing = false;
                this.ipad_float.base = Some((base_key, base));
                if let Some(pip) = &this.ipad_float.pip {
                    pip.show(&frame);
                }
            });
        })
        .detach();
    }

    /// The app left for the background: a window opened here is now one to close on return.
    pub(super) fn float_went_away(&mut self) {
        self.ipad_float.left = true;
    }

    /// The app is in front again: the floating window closes, as the board is on screen. One opened with the Float
    /// button without leaving the app is left alone (it is what was asked for), until the app has been away.
    pub(super) fn float_came_back(&mut self) {
        let here = self.ipad_float.opened_here && !self.ipad_float.left;
        if here || !self.floating() {
            return;
        }
        if let Some(pip) = &self.ipad_float.pip {
            pip.stop();
        }
        self.ipad_float.opened_here = false;
        self.ipad_float.wanted = None;
        alcyo_diag::event("float.closed_on_return", serde_json::json!({}));
    }
}
