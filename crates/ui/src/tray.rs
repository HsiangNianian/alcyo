//! The tray (Windows, Linux) and the menu bar item (Mac): while Alcyo runs it is there, and while a meeting is
//! listening it shows a red dot, the time, and Pause, Stop, Show floating window, Open Alcyo and Quit. Closing the
//! main window while listening leaves Alcyo running here, never unseen (`Workbench::main_closing`).
//!
//! What is in the menu is plain data (`menu`), the same on each system; each system's own code shows it
//! (`tray_mac.rs`, `tray_win.rs`, `tray_linux.rs`) and sends back the command chosen.

use super::float::Record;
use super::*;

#[cfg(target_os = "macos")]
#[path = "tray_mac.rs"]
mod system;
#[cfg(target_os = "windows")]
#[path = "tray_win.rs"]
mod system;
#[cfg(target_os = "linux")]
#[path = "tray_linux.rs"]
mod system;
/// No tray on the iPad.
#[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
mod system {
    use super::{Command, State};
    use anyhow::{bail, Result};

    pub(crate) struct System;

    impl System {
        pub(crate) fn start(_tx: std::sync::mpsc::Sender<Command>) -> Result<Self> {
            bail!("no tray here")
        }
        pub(crate) fn shown(&self) -> bool {
            false
        }
        pub(crate) fn tick(&mut self) {}
        pub(crate) fn update(&mut self, _state: &State, _before: Option<&State>) {}
        pub(crate) fn notify(&mut self, _text: &str) {}
        pub(crate) fn attach(&mut self, _window: &gpui_kit::Window) {}
    }
}

/// What a menu item or a button asks for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Command {
    Start,
    Pause,
    Resume,
    Stop,
    Float,
    Open,
    Quit,
}

impl Command {
    /// A number for a system menu item to carry: never 0, which Windows' menus return for nothing chosen.
    pub(crate) fn tag(self) -> u32 {
        self as u32 + 1
    }

    pub(crate) fn from_tag(tag: u32) -> Option<Self> {
        [Self::Start, Self::Pause, Self::Resume, Self::Stop, Self::Float, Self::Open, Self::Quit].into_iter().find(|c| c.tag() == tag)
    }
}

/// What the tray shows, as of now.
#[derive(Clone, PartialEq, Debug)]
pub(crate) struct State {
    pub record: Record,
    /// How long the meeting has listened, as the clock shows it.
    pub elapsed: String,
    pub title: String,
    /// A meeting that can be listened to is open.
    pub can_listen: bool,
    pub float_open: bool,
}

/// One line of the menu.
#[derive(Clone, PartialEq, Debug)]
pub(crate) enum Entry {
    /// Words that cannot be chosen: the meeting and the time.
    Label(String),
    Item(Command, String),
    Separator,
}

/// The menu for a state: as the design's menu bar item and tray menus have it.
pub(crate) fn menu(s: &State) -> Vec<Entry> {
    let item = |c: Command, text: &str| Entry::Item(c, text.to_string());
    let mut out = vec![];
    match s.record {
        Record::Listening | Record::Paused => {
            let state = if s.record == Record::Paused { t("float-paused") } else { t("listening") };
            out.push(Entry::Label(format!("{} · {}", state, s.elapsed)));
            if !s.title.is_empty() {
                out.push(Entry::Label(s.title.clone()));
            }
            out.push(if s.record == Record::Paused { item(Command::Resume, t("float-resume")) } else { item(Command::Pause, t("pause")) });
            out.push(item(Command::Stop, t("stop-listening")));
        }
        Record::Stopped if s.can_listen => out.push(item(Command::Start, t("start-listening"))),
        Record::Stopped => {}
    }
    if !out.is_empty() {
        out.push(Entry::Separator);
    }
    out.push(item(Command::Float, if s.float_open { t("float-close") } else { t("float-show") }));
    out.push(item(Command::Open, t("float-open")));
    out.push(Entry::Separator);
    out.push(item(Command::Quit, t("quit-alcyo")));
    out
}

/// The words beside the icon on hover, and the menu bar item's title.
pub(crate) fn tooltip(s: &State) -> String {
    match s.record {
        Record::Listening => format!("Alcyo · {} {}", t("listening"), s.elapsed),
        Record::Paused => format!("Alcyo · {} {}", t("float-paused"), s.elapsed),
        Record::Stopped => "Alcyo".to_string(),
    }
}

/// The tray's icon, `px` pixels square, as RGBA: the app's mark in `ink`, with a red dot at its lower right while
/// listening and a grey one while paused, each cut clear of the mark so it reads at 16 pixels.
pub(crate) fn icon_rgba(px: u32, record: Record, ink: [u8; 3]) -> Vec<u8> {
    use std::sync::OnceLock;
    static MARK: OnceLock<image::RgbaImage> = OnceLock::new();
    let mark = MARK.get_or_init(|| image::load_from_memory(include_bytes!("../../../packaging/icons/source/mark-192.png")).map(|i| i.to_rgba8()).unwrap_or_else(|_| image::RgbaImage::new(192, 192)));
    let small = image::imageops::resize(mark, px, px, image::imageops::FilterType::Lanczos3);
    let mut out: Vec<u8> = small.pixels().flat_map(|p| [ink[0], ink[1], ink[2], p[3]]).collect();
    let dot = match record {
        Record::Listening => Some([0xe5, 0x3e, 0x30]),
        Record::Paused => Some([0x8a, 0x8a, 0x8a]),
        Record::Stopped => None,
    };
    if let Some(rgb) = dot {
        let s = px as f32;
        let (cx, cy, r) = (s * 0.74, s * 0.74, s * 0.24);
        let ring = r + s * 0.08;
        for y in 0..px {
            for x in 0..px {
                let d = ((x as f32 + 0.5 - cx).powi(2) + (y as f32 + 0.5 - cy).powi(2)).sqrt();
                let i = ((y * px + x) * 4) as usize;
                // The mark is cleared around the dot, then the dot is drawn, both edges smoothed over a pixel.
                let clear = (ring - d + 0.5).clamp(0.0, 1.0);
                out[i + 3] = (out[i + 3] as f32 * (1.0 - clear)) as u8;
                let cover = (r - d + 0.5).clamp(0.0, 1.0);
                if cover > 0.0 {
                    let a = out[i + 3] as f32 / 255.0;
                    let total = cover + a * (1.0 - cover);
                    for c in 0..3 {
                        out[i + c] = ((rgb[c] as f32 * cover + out[i + c] as f32 * a * (1.0 - cover)) / total.max(1e-6)) as u8;
                    }
                    out[i + 3] = (total * 255.0) as u8;
                }
            }
        }
    }
    out
}

/// The small pictures on the taskbar: the red dot over its button, and its thumbnail's buttons.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Glyph {
    Dot,
    Pause,
    Play,
    Stop,
}

/// A glyph `px` pixels square as RGBA: white on nothing, for the thumbnail's dark bar; the dot red with a white rim,
/// to read on any taskbar.
pub(crate) fn glyph_rgba(px: u32, glyph: Glyph) -> Vec<u8> {
    let s = px as f32;
    // How much of the pixel at (x, y), in units of the picture's side, is inside the glyph, from 4 x 4 samples.
    let inside = |u: f32, v: f32| -> ([u8; 3], bool) {
        match glyph {
            Glyph::Dot => {
                let d = ((u - 0.5).powi(2) + (v - 0.5).powi(2)).sqrt();
                (if d < 0.36 { [0xe5, 0x3e, 0x30] } else { [0xff, 0xff, 0xff] }, d < 0.46)
            }
            Glyph::Pause => ([0xff; 3], (0.22..0.42).contains(&u) && (0.18..0.82).contains(&v) || (0.58..0.78).contains(&u) && (0.18..0.82).contains(&v)),
            Glyph::Play => ([0xff; 3], u >= 0.26 && u <= 0.82 && (v - 0.5).abs() <= (0.82 - u) * 0.58),
            Glyph::Stop => ([0xff; 3], (0.22..0.78).contains(&u) && (0.22..0.78).contains(&v)),
        }
    };
    let mut out = vec![0u8; (px * px * 4) as usize];
    for y in 0..px {
        for x in 0..px {
            let (mut hits, mut rgb) = (0u32, [0f32; 3]);
            for sy in 0..4 {
                for sx in 0..4 {
                    let (c, hit) = inside((x as f32 + (sx as f32 + 0.5) / 4.0) / s, (y as f32 + (sy as f32 + 0.5) / 4.0) / s);
                    if hit {
                        hits += 1;
                        for i in 0..3 {
                            rgb[i] += c[i] as f32;
                        }
                    }
                }
            }
            let i = ((y * px + x) * 4) as usize;
            if hits > 0 {
                for c in 0..3 {
                    out[i + c] = (rgb[c] / hits as f32) as u8;
                }
                out[i + 3] = (hits * 255 / 16) as u8;
            }
        }
    }
    out
}

/// The tray as the workbench keeps it: the system's part, the commands it sent, and what it shows.
pub(crate) struct Tray {
    system: Option<system::System>,
    commands: std::sync::mpsc::Receiver<Command>,
    shown: Option<State>,
    /// The Dock menu's state, set again when listening starts, pauses or stops.
    dock: Option<(Record, bool)>,
}

impl Default for Tray {
    fn default() -> Self {
        let (_, commands) = std::sync::mpsc::channel();
        Self { system: None, commands, shown: None, dock: None }
    }
}

impl Tray {
    /// Put the icon in the tray. Where there is none to put it in (GNOME without its AppIndicator extension), the
    /// tray is not there, and closing while listening minimizes instead of hiding.
    pub(crate) fn start() -> Self {
        let (tx, commands) = std::sync::mpsc::channel();
        let system = match system::System::start(tx) {
            Ok(s) => Some(s),
            Err(e) => {
                eprintln!("no tray: {e:#}");
                None
            }
        };
        Self { system, commands, shown: None, dock: None }
    }

    /// There is an icon in the tray or the menu bar to come back from.
    pub(crate) fn shown(&self) -> bool {
        self.system.as_ref().is_some_and(|s| s.shown())
    }

    pub(crate) fn update(&mut self, state: State) {
        if let Some(system) = &mut self.system {
            system.tick();
        }
        if self.shown.as_ref() == Some(&state) {
            return;
        }
        if let Some(system) = &mut self.system {
            system.update(&state, self.shown.as_ref());
        }
        self.shown = Some(state);
    }

    pub(crate) fn commands(&self) -> Vec<Command> {
        self.commands.try_iter().collect()
    }

    /// Say something once from the tray, where the system can (a balloon on Windows).
    pub(crate) fn notify(&mut self, text: &str) {
        if let Some(system) = &mut self.system {
            system.notify(text);
        }
    }

    /// The main window's taskbar button shows the red dot and Pause and Stop beside its thumbnail (Windows).
    pub(crate) fn attach(&mut self, window: &Window) {
        if let Some(system) = &mut self.system {
            system.attach(window);
        }
    }

    /// Take the icon out before the app goes, or Windows leaves it in the tray until the pointer passes over it.
    pub(crate) fn shut(&mut self) {
        self.system = None;
    }
}

gpui_kit::actions!(alcyo_dock, [StartListening, PauseListening, ResumeListening, StopListening, OpenMain]);

impl Workbench {
    /// What the tray should show now.
    fn tray_state(&self) -> State {
        State {
            record: self.record(),
            elapsed: clock(self.recorded().as_secs_f64() * 1000.0),
            title: crate::app::shown_title(self.live.title()),
            can_listen: self.editable(),
            float_open: self.float.window.is_some(),
        }
    }

    /// From the pump: show the state, and do what was chosen in the tray, the menu bar or on the taskbar.
    pub(super) fn pump_tray(&mut self, cx: &mut Context<Self>) {
        if cfg!(target_os = "ios") {
            return;
        }
        let state = self.tray_state();
        let dock = (state.record, state.can_listen);
        self.system_tray.update(state);
        if self.system_tray.dock != Some(dock) {
            self.system_tray.dock = Some(dock);
            set_dock_menu(dock.0, dock.1, cx);
        }
        for command in self.system_tray.commands() {
            self.run_tray(command, cx);
        }
    }

    pub(super) fn run_tray(&mut self, command: Command, cx: &mut Context<Self>) {
        match command {
            Command::Start => {
                if self.record() == Record::Paused {
                    self.resume_listening(cx);
                } else if !self.pipeline.listening() && self.editable() {
                    self.toggle_mic();
                    cx.notify();
                }
            }
            Command::Pause => self.pause_listening(cx),
            Command::Resume => self.resume_listening(cx),
            Command::Stop => self.stop_listening(cx),
            Command::Float => self.toggle_float(cx),
            Command::Open => self.show_main(cx),
            Command::Quit => self.quit_app(cx),
        }
    }

    /// Quit from the tray, the menu or the Dock: saved first, as closing the window was before; listening stops.
    pub(super) fn quit_app(&mut self, cx: &mut Context<Self>) {
        if self.closing(cx) {
            self.system_tray.shut();
            cx.quit();
        } else {
            // Not saved: the main window says why.
            self.show_main(cx);
        }
    }

    /// The main window is closing. While a meeting listens (or is paused) it goes to the tray instead and Alcyo goes
    /// on, saying so the first time; otherwise the app quits, as it always has.
    pub(super) fn main_closing(&mut self, cx: &mut Context<Self>) -> bool {
        if !cfg!(target_os = "ios") && self.record().in_session() {
            self.away_while_listening(cx);
            return false;
        }
        let close = self.closing(cx);
        if close {
            self.close_float(cx);
            self.system_tray.shut();
        }
        close
    }

    /// Hide the main window, or minimize it where there is no tray to come back from (or no hiding, on Wayland), so
    /// it can always be found; and the first time, say that Alcyo is still listening.
    fn away_while_listening(&mut self, cx: &mut Context<Self>) {
        let tray = self.system_tray.shown();
        let Some(main) = self.float.main else { return };
        let hidden = main
            .update(cx, |_, window, _| {
                let hidden = tray && crate::desk::hide_window(window);
                if !hidden {
                    window.minimize_window();
                }
                hidden
            })
            .unwrap_or(false);
        if !self.float.prefs.told_away {
            self.float.prefs.told_away = true;
            self.float.prefs.save();
            let text = if hidden { t("still-listening-tray") } else { t("still-listening-minimized") };
            self.float.notice = Some(text.to_string());
            self.system_tray.notify(text);
            self.open_float(cx);
        }
        cx.notify();
    }
}

/// The Dock menu (Mac): start listening, or pause, resume and stop, and the floating window.
fn set_dock_menu(record: Record, can_listen: bool, cx: &mut App) {
    if !cfg!(target_os = "macos") {
        return;
    }
    let mut items = vec![];
    match record {
        Record::Listening => {
            items.push(gpui_kit::MenuItem::action(t("pause"), PauseListening));
            items.push(gpui_kit::MenuItem::action(t("stop-listening"), StopListening));
        }
        Record::Paused => {
            items.push(gpui_kit::MenuItem::action(t("float-resume"), ResumeListening));
            items.push(gpui_kit::MenuItem::action(t("stop-listening"), StopListening));
        }
        Record::Stopped if can_listen => items.push(gpui_kit::MenuItem::action(t("start-listening"), StartListening)),
        Record::Stopped => {}
    }
    items.push(gpui_kit::MenuItem::action(t("float-show"), ToggleFloat));
    cx.set_dock_menu(items);
}

/// The Dock menu's actions, and the Dock icon clicked with the main window hidden, go to the workbench.
pub(super) fn listen_for_dock(view: &Entity<Workbench>, cx: &mut App) {
    let on = |command: Command| {
        let view = view.clone();
        move |cx: &mut App| view.update(cx, |this, cx| this.run_tray(command, cx))
    };
    let (start, pause, resume, stop, open) = (on(Command::Start), on(Command::Pause), on(Command::Resume), on(Command::Stop), on(Command::Open));
    cx.on_action(move |_: &StartListening, cx: &mut App| start(cx));
    cx.on_action(move |_: &PauseListening, cx: &mut App| pause(cx));
    cx.on_action(move |_: &ResumeListening, cx: &mut App| resume(cx));
    cx.on_action(move |_: &StopListening, cx: &mut App| stop(cx));
    let reopen = on(Command::Open);
    cx.on_action(move |_: &OpenMain, cx: &mut App| open(cx));
    ON_REOPEN.with(|r| *r.borrow_mut() = Some(Rc::new(reopen)));
}

thread_local! {
    /// What clicking the Dock icon does once the workbench is there: `Application::on_reopen` is set before it is.
    static ON_REOPEN: RefCell<Option<Rc<dyn Fn(&mut App)>>> = const { RefCell::new(None) };
}

/// The Dock icon was clicked, or the app opened again while running: the main window comes back.
pub(crate) fn reopen(cx: &mut App) {
    if let Some(f) = ON_REOPEN.with(|r| r.borrow().clone()) {
        f(cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(record: Record) -> State {
        State { record, elapsed: "32:10".into(), title: "Pricing review".into(), can_listen: true, float_open: false }
    }

    fn commands(entries: &[Entry]) -> Vec<Command> {
        entries.iter().filter_map(|e| if let Entry::Item(c, _) = e { Some(*c) } else { None }).collect()
    }

    #[test]
    fn while_listening_the_menu_pauses_stops_and_shows_the_time() {
        crate::i18n::choose("en");
        let m = menu(&state(Record::Listening));
        assert_eq!(m[0], Entry::Label("Listening · 32:10".into()));
        assert_eq!(m[1], Entry::Label("Pricing review".into()));
        assert_eq!(commands(&m), [Command::Pause, Command::Stop, Command::Float, Command::Open, Command::Quit]);
        assert_eq!(tooltip(&state(Record::Listening)), "Alcyo · Listening 32:10");
    }

    #[test]
    fn paused_it_resumes_and_stopped_it_starts() {
        crate::i18n::choose("en");
        let m = menu(&state(Record::Paused));
        assert_eq!(m[0], Entry::Label("Paused · 32:10".into()));
        assert_eq!(commands(&m), [Command::Resume, Command::Stop, Command::Float, Command::Open, Command::Quit]);
        let stopped = menu(&state(Record::Stopped));
        assert_eq!(commands(&stopped), [Command::Start, Command::Float, Command::Open, Command::Quit]);
        assert!(!stopped.iter().any(|e| matches!(e, Entry::Label(_))), "no time while not listening");
        let view_only = menu(&State { can_listen: false, ..state(Record::Stopped) });
        assert_eq!(commands(&view_only), [Command::Float, Command::Open, Command::Quit]);
        assert_eq!(view_only[0], Entry::Item(Command::Float, "Show floating window".into()), "no separator first");
        let open = menu(&State { float_open: true, ..state(Record::Stopped) });
        assert!(open.contains(&Entry::Item(Command::Float, "Close the floating window".into())));
    }

    #[test]
    fn commands_survive_a_system_menus_number() {
        for c in [Command::Start, Command::Pause, Command::Resume, Command::Stop, Command::Float, Command::Open, Command::Quit] {
            assert_ne!(c.tag(), 0);
            assert_eq!(Command::from_tag(c.tag()), Some(c));
        }
        assert_eq!(Command::from_tag(0), None);
        assert_eq!(Command::from_tag(99), None);
    }

    #[test]
    fn the_taskbars_glyphs_are_where_they_should_be() {
        let at = |img: &[u8], x: u32, y: u32| img[((y * 16 + x) * 4 + 3) as usize];
        let pause = glyph_rgba(16, Glyph::Pause);
        assert!(at(&pause, 5, 8) == 255 && at(&pause, 8, 8) == 0 && at(&pause, 10, 8) == 255, "two bars with a gap");
        let stop = glyph_rgba(16, Glyph::Stop);
        assert_eq!(at(&stop, 8, 8), 255);
        assert_eq!(at(&stop, 1, 1), 0);
        let play = glyph_rgba(16, Glyph::Play);
        assert!(at(&play, 6, 8) == 255 && at(&play, 12, 3) == 0);
        let dot = glyph_rgba(16, Glyph::Dot);
        assert_eq!(&dot[((8 * 16 + 8) * 4) as usize..][..4], &[0xe5, 0x3e, 0x30, 255]);
    }

    #[test]
    fn the_icon_shows_listening_with_a_red_dot() {
        let red = |px: &[u8]| px.chunks(4).filter(|p| p[3] > 200 && p[0] > 200 && p[1] < 100 && p[2] < 100).count();
        let quiet = icon_rgba(32, Record::Stopped, [0, 0, 0]);
        let on = icon_rgba(32, Record::Listening, [0, 0, 0]);
        let paused = icon_rgba(32, Record::Paused, [0, 0, 0]);
        assert_eq!(quiet.len(), 32 * 32 * 4);
        assert_eq!(red(&quiet), 0);
        assert!(red(&on) > 20, "a dot of some size: {}", red(&on));
        assert_eq!(red(&paused), 0, "paused is grey");
        // The mark is there in the ink asked for.
        assert!(quiet.chunks(4).filter(|p| p[3] > 128).count() > 20);
        assert!(quiet.chunks(4).all(|p| p[..3] == [0, 0, 0]));
        // The dot sits at the lower right.
        fn at(img: &[u8], x: usize, y: usize) -> &[u8] {
            &img[(y * 32 + x) * 4..(y * 32 + x) * 4 + 4]
        }
        assert!(at(&on, 24, 24)[0] > 200 && at(&on, 24, 24)[3] > 200);
    }
}
