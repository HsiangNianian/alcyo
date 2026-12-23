//! The floating window (desktop): a small window that stays above other apps while a meeting runs, so the board,
//! how long it has listened and the last thing said can be seen over a full-screen call. Pause, stop and the way
//! back to the main window are on it.
//!
//! Each system keeps a window on top in its own way (`Route`): a pop-up on a Mac (above full-screen apps, on every
//! Space) and on Windows (topmost, no taskbar button); on X11 an ordinary window the window manager is asked to keep
//! above (`_NET_WM_STATE_ABOVE`, sent by `crate::desk`), so it can still be moved and Alt-Tabbed to; on Wayland a
//! layer-shell surface where the compositor has one (KDE, wlroots), and elsewhere (GNOME) an ordinary window with a
//! tip to use the window menu's Always on Top.

use super::*;
use gpui_kit::{AnyWindowHandle, ClickEvent, SharedString, WeakEntity, WindowHandle};
use std::collections::BTreeMap;

/// The two sizes in the design: the board with the last lines, or only the state and the last line.
pub(super) const STANDARD: (f32, f32) = (360.0, 240.0);
pub(super) const COMPACT: (f32, f32) = (340.0, 72.0);
/// The bar along the top: the state, the time and the buttons. The window is dragged by it.
pub(super) const HEAD_H: f32 = 38.0;
/// The board in the standard size; the lines fill what is left under it.
pub(super) const BOARD_H: f32 = 150.0;
/// From a display's edges, where the window first opens.
const EDGE: f32 = 24.0;
/// Saved at most this often while the window is being dragged.
const SAVE_EVERY: Duration = Duration::from_millis(800);

/// What the window says about listening.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Record {
    Listening,
    Paused,
    Stopped,
}

impl Record {
    pub(super) fn of(listening: bool, paused: bool) -> Self {
        match (listening, paused) {
            (true, _) => Self::Listening,
            (false, true) => Self::Paused,
            (false, false) => Self::Stopped,
        }
    }

    /// The meeting is under way: listening, or paused to go on.
    pub(super) fn in_session(self) -> bool {
        self != Self::Stopped
    }
}

/// How the window is kept above others on this system.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Route {
    /// GPUI's pop-up: `NSPopUpWindowLevel`, every Space and over full-screen apps on a Mac; `WS_EX_TOPMOST |
    /// WS_EX_TOOLWINDOW` on Windows.
    PopUp,
    /// An ordinary X11 window with `_NET_WM_STATE_ABOVE`: GPUI's pop-up there is override-redirect, which the
    /// window manager cannot move or list.
    X11Above,
    /// A wlr-layer-shell surface on the overlay layer (KDE, Sway, Hyprland).
    LayerShell,
    /// An ordinary window, which Wayland gives no way to keep on top; GNOME's window menu has Always on Top.
    Plain,
}

/// The display server the main window is on, as its handle says.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Session {
    Mac,
    Windows,
    X11,
    Wayland,
    Other,
}

/// The first way to try on a session. A Wayland compositor without layer shell refuses it, and then `Plain`.
pub(super) fn route_for(session: Session) -> Route {
    match session {
        Session::Mac | Session::Windows => Route::PopUp,
        Session::X11 => Route::X11Above,
        Session::Wayland => Route::LayerShell,
        Session::Other => Route::Plain,
    }
}

pub(super) fn size_of(compact: bool) -> (f32, f32) {
    if compact {
        COMPACT
    } else {
        STANDARD
    }
}

/// Where the window goes on a display `[x, y, w, h]`: where it was last left there, moved wholly onto the display
/// if the display has since shrunk, or else near the top right corner. `saved` is from the display's corner.
pub(super) fn place(display: [f32; 4], saved: Option<[f32; 2]>, size: (f32, f32)) -> [f32; 2] {
    let [x, y, w, h] = display;
    let (fw, fh) = size;
    let [dx, dy] = saved.unwrap_or([w - fw - EDGE, EDGE + 32.0]);
    let max_x = (w - fw).max(0.0);
    let max_y = (h - fh).max(0.0);
    [x + dx.clamp(0.0, max_x), y + dy.clamp(0.0, max_y)]
}

/// A name for a display to remember a place on: its id where the system gives one, else its size and place.
pub(super) fn display_key(uuid: Option<String>, display: [f32; 4]) -> String {
    match uuid {
        Some(id) if !id.is_empty() => id,
        _ => format!("{}x{}@{},{}", display[2].round(), display[3].round(), display[0].round(), display[1].round()),
    }
}

/// The scale and the screen point of the board's origin that fit `area` (board units, left, top, right, bottom)
/// into `room` (`[x, y, w, h]` on screen), centred.
pub(super) fn fit_area(area: [f32; 4], room: [f32; 4]) -> (f32, [f32; 2]) {
    let (aw, ah) = ((area[2] - area[0]).max(1.0), (area[3] - area[1]).max(1.0));
    let [x, y, w, h] = room;
    let k = (w / aw).min(h / ah).max(0.0);
    (k, [x + (w - aw * k) / 2.0 - area[0] * k, y + (h - ah * k) / 2.0 - area[1] * k])
}

/// The sharpness the window's own rendering of the board needs for `area` in a `w` x `h` room: in half-octave
/// steps, as the map's, so a board that grows is rendered again only now and then.
pub(super) fn level_for(area: [f32; 4], w: f32, h: f32, dpr: f32) -> f32 {
    let k = (w / (area[2] - area[0]).max(1.0)).min(h / (area[3] - area[1]).max(1.0));
    let steps = ((k * dpr).clamp(1.0 / 64.0, 1.0).log2() * 2.0).ceil();
    2.0_f32.powf(steps / 2.0)
}

/// The lines under the board: the last two said, or the last one and what is being said now, greyed. A line is
/// who said it, if anyone, and what.
pub(super) fn caption_lines(said: &[(Option<String>, String)], draft: Option<&str>, room: usize) -> Vec<(Option<String>, String, bool)> {
    let mut out: Vec<(Option<String>, String, bool)> = vec![];
    let draft = draft.map(str::trim).filter(|d| !d.is_empty());
    let keep = room.saturating_sub(draft.is_some() as usize);
    for (who, text) in said.iter().rev().take(keep).rev() {
        out.push((who.clone(), text.clone(), false));
    }
    if let Some(d) = draft {
        if room > 0 {
            out.push((None, d.to_string(), true));
        }
    }
    out
}

/// What the window remembers between runs, in `float.json` beside the settings.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Prefs {
    /// Where it was left on each display, from the display's corner.
    pub positions: BTreeMap<String, [f32; 2]>,
    pub compact: bool,
    /// Open it by itself when the main window goes to the background while listening.
    pub when_away: bool,
    /// GNOME's Always on Top tip was dismissed.
    pub tip_seen: bool,
    /// Closing the main window while listening has been explained once (tray.rs).
    pub told_away: bool,
}

impl Prefs {
    pub(super) fn parse(text: &str) -> Self {
        let v: serde_json::Value = serde_json::from_str(text).unwrap_or_default();
        let positions = v["positions"]
            .as_object()
            .map(|m| {
                m.iter()
                    .filter_map(|(k, p)| Some((k.clone(), [p.get(0)?.as_f64()? as f32, p.get(1)?.as_f64()? as f32])))
                    .filter(|(_, p)| p[0].is_finite() && p[1].is_finite())
                    .collect()
            })
            .unwrap_or_default();
        Self {
            positions,
            compact: v["compact"].as_bool().unwrap_or(false),
            when_away: v["whenAway"].as_bool().unwrap_or(false),
            tip_seen: v["tipSeen"].as_bool().unwrap_or(false),
            told_away: v["toldAway"].as_bool().unwrap_or(false),
        }
    }

    pub(super) fn to_json(&self) -> String {
        let positions: serde_json::Map<String, serde_json::Value> = self.positions.iter().map(|(k, p)| (k.clone(), serde_json::json!([p[0], p[1]]))).collect();
        serde_json::to_string_pretty(&serde_json::json!({ "positions": positions, "compact": self.compact, "whenAway": self.when_away, "tipSeen": self.tip_seen, "toldAway": self.told_away })).unwrap_or_default()
    }

    fn file() -> Option<PathBuf> {
        alcyo_agent::settings::config_dir().ok().map(|d| d.join("float.json"))
    }

    pub(super) fn load() -> Self {
        Self::file().and_then(|f| std::fs::read_to_string(f).ok()).map(|t| Self::parse(&t)).unwrap_or_default()
    }

    pub(super) fn save(&self) {
        let Some(file) = Self::file() else { return };
        if let Some(dir) = file.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Err(e) = std::fs::write(&file, self.to_json()) {
            eprintln!("the floating window's place: {e}");
        }
    }
}

/// The floating window as the workbench keeps it.
#[derive(Default)]
pub(super) struct Float {
    pub window: Option<WindowHandle<FloatView>>,
    pub prefs: Prefs,
    /// The main window, to bring back.
    pub main: Option<AnyWindowHandle>,
    /// It was opened because the main window went to the background, and goes when it comes back.
    pub opened_away: bool,
    /// A request to open it is on its way, so a second does not open another.
    pub opening: bool,
    /// Said over the lines until dismissed: that Alcyo is still listening with its main window closed.
    pub notice: Option<String>,
    /// Bumped on every open/close so an old window's deferred `on_release` never tears down a newer window.
    pub generation: u64,
}

/// The display server a window is on.
pub(super) fn session_of(window: &Window) -> Session {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match HasWindowHandle::window_handle(window).map(|h| h.as_raw()) {
        Ok(RawWindowHandle::AppKit(_)) => Session::Mac,
        Ok(RawWindowHandle::Win32(_)) => Session::Windows,
        Ok(RawWindowHandle::Xcb(_) | RawWindowHandle::Xlib(_)) => Session::X11,
        Ok(RawWindowHandle::Wayland(_)) => Session::Wayland,
        _ => Session::Other,
    }
}

fn display_rect(display: &Rc<dyn gpui_kit::PlatformDisplay>) -> [f32; 4] {
    let b = display.bounds();
    [f32::from(b.origin.x), f32::from(b.origin.y), f32::from(b.size.width), f32::from(b.size.height)]
}

fn key_of(display: &Rc<dyn gpui_kit::PlatformDisplay>) -> String {
    display_key(display.uuid().ok().map(|u| u.to_string()), display_rect(display))
}

impl Workbench {
    /// Listening, or paused to go on.
    pub(super) fn record(&self) -> Record {
        // Paused on the iPad, the microphone is still open (Workbench::set_listening_paused).
        Record::of(self.pipeline.listening() && !self.paused, self.paused)
    }

    /// Stop hearing for now, keeping the meeting's time where it is; `resume_listening` goes on.
    pub(super) fn pause_listening(&mut self, cx: &mut Context<Self>) {
        self.set_listening_paused(true);
        cx.notify();
    }

    pub(super) fn resume_listening(&mut self, cx: &mut Context<Self>) {
        self.set_listening_paused(false);
        cx.notify();
    }

    pub(super) fn toggle_pause(&mut self, cx: &mut Context<Self>) {
        match self.record() {
            Record::Listening => self.pause_listening(cx),
            Record::Paused => self.resume_listening(cx),
            Record::Stopped => {}
        }
    }

    /// Stop listening, as the main window's button does; from a pause, the pause ends.
    pub(super) fn stop_listening(&mut self, cx: &mut Context<Self>) {
        if self.pipeline.listening() {
            self.toggle_mic();
        }
        self.paused = false;
        cx.notify();
    }

    /// Bring the main window to the front.
    pub(super) fn show_main(&mut self, cx: &mut Context<Self>) {
        let Some(main) = self.float.main else { return };
        cx.defer(move |cx| {
            let _ = main.update(cx, |_, window, _| {
                crate::desk::show_window(window);
                window.activate_window();
            });
            cx.activate(true);
        });
    }

    /// What was said last, newest last, as who and what.
    pub(super) fn last_said(&self, n: usize) -> Vec<(Option<String>, String)> {
        let mut out: Vec<(Option<String>, String)> = self
            .live
            .lines
            .iter()
            .rev()
            .filter(|l| !l["manual"].as_bool().unwrap_or(false) && !alcyo_meetings::is_gone(l))
            .filter_map(|l| Some((l["speaker"].as_str().filter(|s| !s.is_empty()).map(str::to_string), l["text"].as_str()?.to_string())))
            .take(n)
            .collect();
        out.reverse();
        out
    }

    pub(super) fn toggle_float(&mut self, cx: &mut Context<Self>) {
        if self.float.window.is_some() {
            self.close_float(cx);
        } else {
            self.float.opened_away = false;
            self.open_float(cx);
        }
    }

    pub(super) fn close_float(&mut self, cx: &mut Context<Self>) {
        self.float.opened_away = false;
        self.float.generation = self.float.generation.wrapping_add(1);
        if let Some(handle) = self.float.window.take() {
            cx.defer(move |cx| {
                let _ = handle.update(cx, |view, window, cx| {
                    view.remember_place(window, cx);
                    window.remove_window();
                });
            });
        }
        self.ink.borrow_mut().drop_float();
    }

    /// Open the floating window, on the main window's display. It is opened once the workbench is let go of, as
    /// the room's window is: it reads the workbench as soon as it draws.
    pub(super) fn open_float(&mut self, cx: &mut Context<Self>) {
        if self.float.window.is_some() || self.float.opening || cfg!(target_os = "ios") {
            return;
        }
        self.float.opening = true;
        self.float.generation = self.float.generation.wrapping_add(1);
        let generation = self.float.generation;
        let workbench = cx.entity();
        cx.defer(move |cx| open_float_window(workbench, generation, cx));
    }

    /// Settings › Meetings: open it by itself when the main window goes to the background while listening.
    pub(super) fn set_float_when_away(&mut self, on: bool, cx: &mut Context<Self>) {
        self.float.prefs.when_away = on;
        self.float.prefs.save();
        cx.notify();
    }

    /// The main window came forward or went back.
    pub(super) fn main_activation(&mut self, active: bool, cx: &mut Context<Self>) {
        if active {
            if self.float.opened_away {
                self.close_float(cx);
            }
        } else if self.float.prefs.when_away && self.record().in_session() && self.float.window.is_none() {
            self.open_float(cx);
            self.float.opened_away = self.float.opening || self.float.window.is_some();
        }
    }
}

fn open_float_window(workbench: Entity<Workbench>, generation: u64, cx: &mut App) {
    let (main, prefs) = {
        let w = workbench.read(cx);
        (w.float.main, w.float.prefs.clone())
    };
    let (session, display) = main.and_then(|m| m.update(cx, |_, window, cx| (session_of(window), window.display(cx))).ok()).unwrap_or((Session::Other, None));
    let display = display.or_else(|| cx.primary_display());
    let size = size_of(prefs.compact);
    let at = display.as_ref().map(|d| {
        let rect = display_rect(d);
        place(rect, prefs.positions.get(&key_of(d)).copied(), size)
    });
    let bounds = Bounds::new(at.map_or(point(px(0.), px(0.)), |[x, y]| point(px(x), px(y))), gpui_kit::size(px(size.0), px(size.1)));
    let mut route = route_for(session);
    let options = |route: Route| {
        let kind = match route {
            Route::PopUp => gpui_kit::WindowKind::PopUp,
            #[cfg(target_os = "linux")]
            Route::LayerShell => {
                use gpui_kit::layer_shell::{Anchor, KeyboardInteractivity, Layer, LayerShellOptions};
                gpui_kit::WindowKind::LayerShell(LayerShellOptions {
                    namespace: "alcyo-float".into(),
                    layer: Layer::Overlay,
                    anchor: Anchor::TOP | Anchor::RIGHT,
                    exclusive_zone: None,
                    exclusive_edge: None,
                    margin: Some((px(EDGE + 32.0), px(EDGE), px(0.), px(0.))),
                    keyboard_interactivity: KeyboardInteractivity::None,
                })
            }
            _ => gpui_kit::WindowKind::Normal,
        };
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: None,
            focus: false,
            kind,
            is_resizable: false,
            is_minimizable: false,
            display_id: display.as_ref().map(|d| d.id()),
            app_id: Some("app.alcyo.board".into()),
            // Its own bar moves it, so a click on a button there is not held back to tell a drag from it.
            app_owns_titlebar_drag: true,
            window_decorations: Some(gpui_kit::WindowDecorations::Client),
            ..Default::default()
        }
    };
    let open = |route: Route, cx: &mut App| {
        let workbench = workbench.clone();
        cx.open_window(options(route), move |window, cx| cx.new(|cx| FloatView::new(workbench, route, generation, window, cx)))
    };
    let mut opened = open(route, cx);
    // GNOME has no layer shell: an ordinary window, with the tip.
    if opened.is_err() && route == Route::LayerShell {
        route = Route::Plain;
        opened = open(route, cx);
    }
    match opened {
        Ok(handle) => {
            match route {
                Route::X11Above => {
                    let _ = handle.update(cx, |_, window, _| crate::desk::keep_above(window));
                }
                Route::PopUp => {
                    let _ = handle.update(cx, |_, window, _| crate::desk::stay_up(window));
                }
                _ => {}
            }
            workbench.update(cx, |w, cx| {
                w.float.opening = false;
                w.float.window = Some(handle);
                cx.notify();
            });
        }
        Err(error) => {
            eprintln!("the floating window: {error:#}");
            workbench.update(cx, |w, _| w.float.opening = false);
        }
    }
}

/// The floating window's view: everything comes from the workbench, which it follows.
pub(super) struct FloatView {
    workbench: WeakEntity<Workbench>,
    ink: Rc<RefCell<Ink>>,
    route: Route,
    /// Its place changed and is not yet written down; when it was last written.
    moved: bool,
    saved_at: Instant,
    _changes: gpui_kit::Subscription,
    _bounds: gpui_kit::Subscription,
}

impl FloatView {
    fn new(workbench: Entity<Workbench>, route: Route, generation: u64, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let changes = cx.observe(&workbench, |_, _, cx| cx.notify());
        let bounds = cx.observe_window_bounds(window, |this, _, _| this.moved = true);
        let ink = workbench.read(cx).ink.clone();
        // The clock goes on while nothing else changes, and a new place is written down once it settles.
        cx.spawn_in(window, async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_millis(500)).await;
            if this.update_in(cx, |this, window, cx| this.tick(window, cx)).is_err() {
                break;
            }
        })
        .detach();
        let weak = workbench.downgrade();
        cx.on_release(move |this, cx| {
            let ink = this.ink.clone();
            let weak = weak.clone();
            cx.defer(move |cx| {
                let _ = weak.update(cx, |w, cx| {
                    if w.float.generation == generation {
                        ink.borrow_mut().drop_float();
                        w.float.window = None;
                        w.float.opened_away = false;
                        w.float.prefs.save();
                        cx.notify();
                    }
                });
            });
        })
        .detach();
        Self { workbench: workbench.downgrade(), ink, route, moved: false, saved_at: Instant::now(), _changes: changes, _bounds: bounds }
    }

    fn tick(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.moved && self.saved_at.elapsed() >= SAVE_EVERY {
            self.moved = false;
            self.saved_at = Instant::now();
            self.remember_place(window, cx);
        }
        cx.notify();
    }

    /// Write down where the window is on its display. A layer-shell window stays where the compositor puts it,
    /// and Wayland says nothing of where a window is.
    fn remember_place(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.route, Route::LayerShell | Route::Plain) {
            return;
        }
        let Some(display) = window.display(cx) else { return };
        let rect = display_rect(&display);
        let b = window.bounds();
        let at = [f32::from(b.origin.x) - rect[0], f32::from(b.origin.y) - rect[1]];
        let key = key_of(&display);
        let _ = self.workbench.update(cx, |w, _| {
            w.float.prefs.positions.insert(key, at);
            w.float.prefs.save();
        });
    }

    fn set_compact(&mut self, compact: bool, window: &mut Window, cx: &mut Context<Self>) {
        let _ = self.workbench.update(cx, |w, _| {
            w.float.prefs.compact = compact;
            w.float.prefs.save();
        });
        let (fw, fh) = size_of(compact);
        window.resize(gpui_kit::size(px(fw), px(fh)));
        cx.notify();
    }

    fn with_workbench(&self, cx: &mut App, f: impl FnOnce(&mut Workbench, &mut Context<Workbench>)) {
        let _ = self.workbench.update(cx, f);
    }
}

/// A square button in the window's bar.
fn bar_icon(id: &'static str, name: &'static str, tip: impl Into<SharedString>) -> Quiet {
    Quiet::new(id).icon(name, 12.).square(px(26.)).tooltip(tip)
}

impl Render for FloatView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(workbench) = self.workbench.upgrade() else { return div().size_full().bg(rgb(pal().paper)).into_any_element() };
        let (record, recorded, title, level, compact, tip, said, draft, notice) = {
            let w = workbench.read(cx);
            (
                w.record(),
                w.recorded(),
                crate::app::shown_title(w.live.title()),
                w.level,
                w.float.prefs.compact,
                self.route == Route::Plain && !w.float.prefs.tip_seen,
                w.last_said(2),
                w.draft.as_ref().map(|d| d.text.clone()),
                w.float.notice.clone(),
            )
        };
        let p = pal();
        let lines = caption_lines(&said, if compact { None } else { draft.as_deref() }, if compact { 1 } else { 2 });

        // The state: a red dot and the level while listening, grey and Paused when paused.
        let state = div().flex().flex_none().items_center().gap(px(6.)).map(|d| match record {
            Record::Listening => d.child(div().size(px(8.)).rounded_full().bg(rgb(p.recording))).child(div().flex().items_end().gap(px(2.)).h(px(12.)).children((0..5).map(|i| {
                let h = 3.0 + level * 9.0 * (0.55 + 0.45 * ((i as f32) * 1.7).sin().abs());
                div().w(px(2.)).h(px(h)).bg(rgb(p.recording))
            }))),
            Record::Paused => d.child(div().size(px(8.)).rounded_full().bg(rgb(p.faint))).child(div().text_meta().text_color(rgb(p.muted)).child(t("float-paused"))),
            Record::Stopped => d.child(div().size(px(8.)).rounded_full().border_1().border_color(rgb(p.faint))).child(div().text_meta().text_color(rgb(p.muted)).child(t("float-not-listening"))),
        });
        // The part that moves the window: everything in the bar but its buttons. On Windows it is a caption the
        // system drags (GPUI has no start_window_move there); elsewhere the press starts a move.
        let grip = div()
            .id("float-grip")
            .flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .items_center()
            .gap(px(8.))
            .pl(px(12.))
            .window_control_area(gpui_kit::WindowControlArea::Drag)
            .on_mouse_down(gpui_kit::MouseButton::Left, |_, window, _| {
                if !cfg!(target_os = "windows") {
                    window.start_window_move();
                }
            })
            // The system's window menu, where GNOME keeps Always on Top.
            .on_mouse_down(gpui_kit::MouseButton::Right, |event, window, _| window.show_window_menu(event.position))
            .child(state)
            .child(div().flex_1().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().text_size(px(12.5)).font_weight(gpui_kit::FontWeight::SEMIBOLD).child(title))
            .when(record.in_session(), |d| d.child(div().flex_none().font_family(theme::MONO).text_meta().text_color(rgb(p.muted)).child(clock(recorded.as_secs_f64() * 1000.0))));
        let paused = record == Record::Paused;
        let buttons = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(2.))
            .pr(px(6.))
            .when(record.in_session(), |d| {
                d.child(bar_icon("float-pause", if paused { "play" } else { "pause" }, if paused { t("float-resume") } else { t("pause") }).on_click(cx.listener(|this, _, _, cx| this.with_workbench(cx, |w, cx| w.toggle_pause(cx)))))
                    .child(div().text_color(rgb(p.recording)).child(bar_icon("float-stop", "stop", t("stop-listening")).on_click(cx.listener(|this, _, _, cx| this.with_workbench(cx, |w, cx| w.stop_listening(cx))))))
            })
            .child(bar_icon("float-open", "open", t("float-open")).on_click(cx.listener(|this, _, _, cx| this.with_workbench(cx, |w, cx| w.show_main(cx)))))
            .child(bar_icon("float-size", "size", t("float-size")).on_click(cx.listener(move |this, _, window, cx| this.set_compact(!compact, window, cx))))
            .child(bar_icon("float-close", "x", t("float-close")).on_click(cx.listener(|this, _, _, cx| this.with_workbench(cx, |w, cx| w.close_float(cx)))));
        let head = div().flex().flex_none().items_center().h(px(HEAD_H)).bg(rgb(p.chrome)).when(!compact, |d| d.border_b_1().border_color(rgb(p.line))).child(grip).child(buttons);

        let line_el = |(who, text, draft): (Option<String>, String, bool)| {
            div()
                .flex()
                .items_baseline()
                .overflow_hidden()
                .when(draft, |d| d.text_color(rgb(p.faint)))
                .when_some(who, |d, who| d.child(div().flex_none().mr(px(6.)).text_meta().font_weight(gpui_kit::FontWeight::SEMIBOLD).text_color(rgb(p.faint)).child(who)))
                .child(div().flex_1().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().child(text))
        };
        let caption = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .justify_center()
            .px(px(12.))
            .py(px(if compact { 6. } else { 8. }))
            .border_t_1()
            .border_color(rgb(p.line))
            .text_size(px(12.5))
            .line_height(gpui_kit::relative(1.45))
            .map(|d| match (tip, lines.is_empty()) {
                // Alcyo went on listening when its main window was closed: said once, until dismissed.
                _ if notice.is_some() => d.child(
                    div()
                        .id("float-notice")
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .cursor_pointer()
                        .child(div().size(px(8.)).flex_none().rounded_full().bg(rgb(p.recording)))
                        .child(div().flex_1().min_w_0().font_weight(gpui_kit::FontWeight::SEMIBOLD).child(notice.clone().unwrap_or_default()))
                        .child(icon("x").size(px(10.)))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.with_workbench(cx, |w, cx| {
                                w.float.notice = None;
                                cx.notify();
                            })
                        })),
                ),
                // GNOME keeps no window on top for an app; its window menu can.
                (true, _) => d.child(
                    div().id("float-tip").flex().items_center().gap(px(6.)).cursor_pointer().text_color(rgb(p.muted)).child(div().flex_1().min_w_0().child(t("float-gnome-tip"))).child(icon("x").size(px(10.))).on_click(cx.listener(|this, _, _, cx| {
                        this.with_workbench(cx, |w, cx| {
                            w.float.prefs.tip_seen = true;
                            w.float.prefs.save();
                            cx.notify();
                        })
                    })),
                ),
                (false, true) => d.child(div().text_color(rgb(p.faint)).child(t("float-nothing-yet"))),
                (false, false) => d.children(lines.into_iter().map(line_el)),
            });

        let board = (!compact).then(|| {
            let ink = self.ink.clone();
            div()
                .id("float-board")
                .flex_none()
                .h(px(BOARD_H))
                .w_full()
                .bg(rgb(p.paper))
                .overflow_hidden()
                .child(canvas(|_, _, _| (), move |bounds: Bounds<Pixels>, (), window: &mut Window, _: &mut App| paint_board(&ink, bounds, window)).size_full())
                // Twice on the board: back to the main window, which shows this board.
                .on_click(cx.listener(|this, event: &ClickEvent, _, cx| {
                    if event.click_count() >= 2 {
                        this.with_workbench(cx, |w, cx| w.show_main(cx));
                    }
                }))
        });
        let _ = window;
        div()
            .size_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .font(theme::interface_font())
            .bg(rgb(p.surface))
            .text_color(rgb(p.text))
            .border_1()
            .border_color(rgb(p.raised_line))
            .child(head)
            .when_some(board, |d, b| d.child(b))
            .child(caption)
            .into_any_element()
    }
}

/// The board in the window: the part the main window follows, fitted in, from the window's own rendering.
fn paint_board(ink: &Rc<RefCell<Ink>>, bounds: Bounds<Pixels>, window: &mut Window) {
    let mut b = ink.borrow_mut();
    // The pen goes on writing with the main window hidden or covered.
    b.advance();
    if !b.queue.is_empty() || !b.sliding.is_empty() {
        window.request_animation_frame();
    }
    for image in std::mem::take(&mut b.float_retired) {
        let _ = window.drop_image(image);
    }
    let area = b.float_area();
    let (w, h) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
    b.keep_float(level_for(area, w, h, window.scale_factor()));
    let (k, [ox, oy]) = fit_area(area, [f32::from(bounds.origin.x), f32::from(bounds.origin.y), w, h]);
    let origin = point(px(ox), px(oy));
    let state = &mut *b;
    window.with_content_mask(Some(gpui_kit::ContentMask { bounds }), |window| {
        state.paint_backdrop(window, origin, k, bounds);
        if let Some(tier) = &mut state.float {
            tier.under.paint(window, origin, k, Some(bounds));
            tier.layer.paint(window, origin, k, Some(bounds));
        }
    });
}

impl Ink {
    /// The part of the board the window shows: what the main window is following, or all of it before the main
    /// window has been laid out.
    pub(super) fn float_area(&self) -> Area {
        let (w, h) = (f32::from(self.canvas.size.width), f32::from(self.canvas.size.height));
        if w < 2.0 || h < 2.0 {
            return self.content();
        }
        let v = self.target();
        if v.k <= 0.0 {
            return self.content();
        }
        [v.x, v.y, v.x + w / v.k, v.y + h / v.k]
    }

    /// Keep the window's rendering at `level`, making it again from the finished strokes when that changes.
    pub(super) fn keep_float(&mut self, level: f32) {
        if self.float.as_ref().is_some_and(|t| t.level == level) {
            return;
        }
        if let Some(old) = self.float.take() {
            self.float_retired.extend(old.release());
        }
        let mut tier = Tier::new(level);
        for stroke in &self.finished {
            tier.fill(stroke);
        }
        self.float = Some(tier);
    }

    /// Made again at its level, when what is on the board was replaced.
    pub(super) fn remake_float(&mut self) {
        if let Some(level) = self.float.as_ref().map(|t| t.level) {
            if let Some(old) = self.float.take() {
                self.float_retired.extend(old.release());
            }
            self.keep_float(level);
        }
    }

    /// The window closed: its rendering goes with its pictures, which went with the window.
    pub(super) fn drop_float(&mut self) {
        self.float = None;
        self.float_retired.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_record_follows_listening_and_pausing() {
        assert_eq!(Record::of(true, false), Record::Listening);
        assert_eq!(Record::of(true, true), Record::Listening, "listening again ends a pause");
        assert_eq!(Record::of(false, true), Record::Paused);
        assert_eq!(Record::of(false, false), Record::Stopped);
        assert!(Record::Paused.in_session() && Record::Listening.in_session() && !Record::Stopped.in_session());
    }

    #[test]
    fn each_system_keeps_it_on_top_its_own_way() {
        assert_eq!(route_for(Session::Mac), Route::PopUp);
        assert_eq!(route_for(Session::Windows), Route::PopUp);
        assert_eq!(route_for(Session::X11), Route::X11Above, "not GPUI's override-redirect pop-up");
        assert_eq!(route_for(Session::Wayland), Route::LayerShell);
        assert_eq!(route_for(Session::Other), Route::Plain);
    }

    #[test]
    fn the_sizes_are_the_designs() {
        assert_eq!(size_of(false), (360.0, 240.0));
        assert_eq!(size_of(true), (340.0, 72.0));
        // The standard size has room for the bar, the board and two lines under it.
        assert!(STANDARD.1 - HEAD_H - BOARD_H >= 2.0 * 12.5 * 1.45 + 12.0);
        assert!(COMPACT.1 - HEAD_H >= 12.5 * 1.45 + 8.0);
    }

    #[test]
    fn it_opens_top_right_and_comes_back_where_it_was_left() {
        let display = [0.0, 0.0, 1920.0, 1080.0];
        let first = place(display, None, STANDARD);
        assert_eq!(first, [1920.0 - 360.0 - EDGE, EDGE + 32.0]);
        assert_eq!(place(display, Some([100.0, 200.0]), STANDARD), [100.0, 200.0]);
        // On a second display, from that display's corner.
        assert_eq!(place([1920.0, -200.0, 1280.0, 1024.0], Some([10.0, 20.0]), STANDARD), [1930.0, -180.0]);
    }

    #[test]
    fn a_place_off_a_smaller_display_is_brought_onto_it() {
        let small = [0.0, 0.0, 1280.0, 720.0];
        assert_eq!(place(small, Some([1700.0, 900.0]), STANDARD), [1280.0 - 360.0, 720.0 - 240.0]);
        assert_eq!(place(small, Some([-50.0, -10.0]), COMPACT), [0.0, 0.0]);
        // A display smaller than the window keeps it at the corner.
        assert_eq!(place([0.0, 0.0, 200.0, 100.0], None, STANDARD), [0.0, 0.0]);
    }

    #[test]
    fn displays_are_known_by_id_or_by_size_and_place() {
        assert_eq!(display_key(Some("A1B2".into()), [0.0; 4]), "A1B2");
        assert_eq!(display_key(None, [1920.0, 0.0, 2560.0, 1440.0]), "2560x1440@1920,0");
        assert_eq!(display_key(Some(String::new()), [0.0, 0.0, 800.0, 600.0]), "800x600@0,0");
    }

    #[test]
    fn the_board_is_fitted_and_centred() {
        // A wide area in a narrower room: fitted to the width, centred down.
        let (k, [ox, oy]) = fit_area([0.0, 0.0, 1000.0, 250.0], [10.0, 20.0, 340.0, 150.0]);
        assert!((k - 0.34).abs() < 1e-5);
        assert!((ox - 10.0).abs() < 1e-4);
        assert!((oy - (20.0 + (150.0 - 85.0) / 2.0)).abs() < 1e-4);
        // An area away from the origin lands in the room.
        let (k, [ox, oy]) = fit_area([500.0, 500.0, 600.0, 600.0], [0.0, 0.0, 100.0, 100.0]);
        assert_eq!(k, 1.0);
        assert_eq!((ox + 500.0 * k, oy + 500.0 * k), (0.0, 0.0));
    }

    #[test]
    fn the_rendering_is_sharp_enough_in_half_octaves() {
        let level = level_for([0.0, 0.0, 1360.0, 860.0], 360.0, 150.0, 2.0);
        let k = (360.0 / 1360.0f32).min(150.0 / 860.0) * 2.0;
        assert!(level >= k && level < k * 1.42, "{level} for {k}");
        // A little growth keeps the same rendering.
        assert_eq!(level, level_for([0.0, 0.0, 1400.0, 880.0], 360.0, 150.0, 2.0));
        assert!(level_for([0.0, 0.0, 10.0, 10.0], 360.0, 150.0, 2.0) <= 1.0);
    }

    #[test]
    fn the_lines_are_the_last_said_and_the_draft_greyed() {
        let said = vec![(Some("Maya".to_string()), "Annual billing.".to_string()), (Some("Chen".to_string()), "Education pricing.".to_string()), (None, "Typed.".to_string())];
        let two = caption_lines(&said, None, 2);
        assert_eq!(two.iter().map(|l| l.1.as_str()).collect::<Vec<_>>(), ["Education pricing.", "Typed."]);
        let with_draft = caption_lines(&said, Some("So next week we"), 2);
        assert_eq!(with_draft.len(), 2);
        assert_eq!(with_draft[0].1, "Typed.");
        assert!(with_draft[1].2 && with_draft[1].1 == "So next week we");
        assert_eq!(caption_lines(&said, Some("  "), 1), vec![(None, "Typed.".to_string(), false)]);
        assert!(caption_lines(&[], None, 2).is_empty());
    }

    #[test]
    fn what_it_remembers_reads_back_and_survives_damage() {
        let mut prefs = Prefs { compact: true, when_away: true, tip_seen: true, told_away: true, ..Default::default() };
        prefs.positions.insert("A1".into(), [12.5, 40.0]);
        prefs.positions.insert("1920x1080@0,0".into(), [0.0, 0.0]);
        assert_eq!(Prefs::parse(&prefs.to_json()), prefs);
        assert_eq!(Prefs::parse("not json"), Prefs::default());
        assert_eq!(Prefs::parse(r#"{"positions":{"x":[1],"y":"no","z":[3,4]}}"#).positions.into_iter().collect::<Vec<_>>(), vec![("z".to_string(), [3.0, 4.0])]);
        assert!(!Prefs::default().when_away, "off until chosen");
    }
}
