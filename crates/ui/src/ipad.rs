//! The iPad's meeting screen, "canvas first" (#341): the board takes the whole screen and everything else
//! floats over it on glass. The meeting's card at the top left, how the board model is doing in a pill at the
//! top, what is done with the whole meeting at the top right, the Pencil's tools down one side, the transcript
//! as a card that folds into a pill, and one dock in reach of a thumb along the bottom. Turned upright the
//! transcript becomes a sheet the dock rides on; in a narrow window (Stage Manager, Split View) the bars fold
//! into one compact window. While listening, the bars step back after a few seconds without a touch; the
//! listening capsule never does.
//!
//! Only the layout lives here (and the transcript's card, sheet and the circle's card in ipad_card.rs). What
//! each control does is the workbench's own, shared with the desktop, which lays the same parts out in its
//! own way (`platform::ipad_layout` chooses). A child of `app`, so it reaches the workbench's state directly.

use super::ipad_panels as panels;
use super::ipad_rail as rail;
use super::*;
use gpui_kit::{AnyElement, BoxShadow, Edges, FontWeight, SpringConfig, SpringPlayback};
use std::collections::VecDeque;

/// How long without a touch, while listening, before the bars step back, and how far they go.
const FADE_AFTER: Duration = Duration::from_secs(3);
const FADED: f32 = 0.3;
/// Every touch target is at least this big.
pub(super) const TARGET: f32 = 44.0;
/// The dock's height.
pub(super) const DOCK_H: f32 = 60.0;
/// Full-width docked editorial header height for iPad Paper Studio document mode.
const STUDIO_TOPBAR_H: f32 = 46.0;
/// The meeting's card at the top left.
pub(super) const CARD_H: f32 = 52.0;
/// The least room a notice along the top needs in the row of the bars; with less it goes under them.
const NOTICE_NEED: f32 = 360.0;
/// About how wide the zoom chip is ("Fit · 240%" and the map's toggle).
const ZOOM_CHIP_NEED: f32 = 220.0;
/// About how tall the tidy's details are under the status pill (two lines, or three in the longest languages), for
/// what goes under them.
const TIDIED_DETAILS_H: f32 = 64.0;
/// The meetings list's width, past the left margin it shares with the meeting's card.
const SIDEBAR_PANEL_W: f32 = 296.0;
/// The meetings drawer's grid: a row's inset, its icon column and the gap after it. Names, section headings and the
/// drawer's title all start `DRAWER_TEXT` in, the icons and the title's button share one column before them.
const DRAWER_PAD: f32 = 12.0;
const DRAWER_ICON: f32 = 22.0;
const DRAWER_GAP: f32 = 12.0;
const DRAWER_TEXT: f32 = DRAWER_PAD + DRAWER_ICON + DRAWER_GAP;
/// How far a drag must go before it moves anything, so a tap stays a tap.
pub(super) const DRAG_SLOP: f32 = 6.0;

/// How long after a meeting that holds something is put on screen a press on Start listening is not taken: the
/// tap that opened it from the meetings page, landing again (a second tap while the card grows into the board,
/// which takes longer on a smaller iPad), is not a request to listen.
pub(super) const LISTEN_SETTLE: Duration = Duration::from_millis(700);

/// Whether a press on the listening capsule starts or stops listening: stopping always does; starting not just
/// after a saved meeting came on screen (`since_shown`), so opening one never starts it by itself.
pub(super) fn listen_press_counts(listening: bool, since_shown: Option<Duration>) -> bool {
    listening || since_shown.is_none_or(|d| d >= LISTEN_SETTLE)
}

/// A spring for what steps back: slow and soft, so the bars fade as if dimmed, not switched.
const DIM: SpringConfig = SpringConfig::new(40., 12.6, 1.);
/// A spring for what moves across the screen: quick, with the faintest overshoot, as UIKit's do.
pub(super) const MOVE: SpringConfig = SpringConfig::new(300., 30., 1.);
/// A spring for handles fading in and out as they are wanted: quick, without overshoot.
const REVEAL: SpringConfig = SpringConfig::new(220., 30., 1.);

/// What a finger or the mouse is dragging.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Grab {
    /// The transcript panel, by its grip.
    Card,
    /// A narrow window's transcript sheet.
    Sheet,
    Palette,
    Map,
    /// The panel folded into its tab.
    Tab,
    /// One of the panel's edges or corners.
    Resize(super::ipad_panels::Handle),
    /// The map's corner.
    MapResize,
}

impl Grab {
    /// Where a press starts more than one drag (a resize corner over the map it resizes), the one that wins.
    fn rank(self) -> u8 {
        match self {
            Grab::Resize(_) | Grab::MapResize => 1,
            _ => 0,
        }
    }
}

/// Whether the panel's or the map's handles show: while hovered, for a while after a touch, while in use.
#[derive(Default)]
pub(super) struct Reveal {
    pub(super) hovered: bool,
    pub(super) touched: Option<Instant>,
}

/// How long a touch shows the handles for.
pub(super) const REVEAL_FOR: Duration = Duration::from_millis(2500);

impl Reveal {
    pub(super) fn shown(&self) -> bool {
        self.hovered || self.touched.is_some_and(|at| at.elapsed() < REVEAL_FOR)
    }
}

/// A drag under way: where it started and where it is, and the last few moments of it, for the velocity
/// that throws the card to a corner or the sheet past a detent.
pub(super) struct Drag {
    pub(super) grab: Grab,
    pub(super) from: Point<Pixels>,
    /// What was being dragged, where it was when the drag began: the card's corner, the sheet's height, the
    /// palette's left edge.
    pub(super) start: (f32, f32),
    pub(super) now: Point<Pixels>,
    pub(super) moved: bool,
    pub(super) trail: VecDeque<(Instant, Point<Pixels>)>,
}

impl Drag {
    pub(super) fn delta(&self) -> (f32, f32) {
        (f32::from(self.now.x - self.from.x), f32::from(self.now.y - self.from.y))
    }

    /// Points a second, over the last tenth of a second.
    pub(super) fn velocity(&self) -> (f32, f32) {
        let (Some(first), Some(last)) = (self.trail.front(), self.trail.back()) else { return (0., 0.) };
        let dt = last.0.duration_since(first.0).as_secs_f32();
        if dt < 0.01 {
            return (0., 0.);
        }
        (f32::from(last.1.x - first.1.x) / dt, f32::from(last.1.y - first.1.y) / dt)
    }
}

/// The transcript sheet's heights, upright and in a narrow window: a one-line peek, half, and nearly all.
pub(super) const DETENTS: [f32; 3] = [96.0, 462.0, 1100.0];

/// What the status pill says: its words and whether the board is busy, the tidy under way or done (and whether its
/// details are open), the lines not drawn (how many, and the last), and how wide it is laid, about.
struct StatusSays {
    text: Option<String>,
    busy: bool,
    tidying: Option<String>,
    tidied: Option<bool>,
    missed: Option<(String, usize)>,
    details_open: bool,
    need: f32,
}

/// What the iPad's screen keeps for itself, beside the workbench's own state.
pub(super) struct Chrome {
    /// The meetings list, floating over the board's left edge, and what was open when it came out: once
    /// something else is chosen from it, it goes away again.
    sidebar: Option<(Panel, String)>,
    /// The pen rail (round 9): what it keeps between runs, and what it has open now.
    pub(super) pens: super::ipad_rail::Pens,
    pub(super) rail: super::ipad_pen::RailChrome,
    /// A drag under way.
    pub(super) drag: Option<Drag>,
    /// The transcript panel and the map (round 9b): the layout kept for this orientation and width (and its name),
    /// that layout when a drag or resize began, and this frame's screen and settled layout.
    pub(super) lay: Option<super::ipad_panels::Layout>,
    pub(super) lay_key: String,
    /// The orientations and widths (`panels::key`) whose panel was moved, resized or folded since the meeting came
    /// on screen: only those keep their panel; the rest start as every meeting does (`panels::start_panel`).
    pub(super) panel_moved: std::collections::BTreeSet<String>,
    pub(super) lay_from: Option<super::ipad_panels::Layout>,
    pub(super) stage: Option<super::ipad_panels::Stage>,
    pub(super) shown: Option<super::ipad_panels::Layout>,
    /// The panel settled already in this frame, and with the map out and the rail out or not ([`Workbench::ipad_settle`]).
    pub(super) settled: Option<(bool, bool)>,
    pub(super) panel_reveal: Reveal,
    pub(super) map_reveal: Reveal,
    /// Whether the panel was folded at the last frame, to fold or unfold it when that changes.
    was_folded: Option<bool>,
    /// The requested search and the last completed results, which stay visible while a scan runs.
    word_search: Option<WordSearchKey>,
    word_search_hits: Vec<String>,
    word_search_task: Option<gpui_kit::Task<()>>,
    /// Whether the open meeting's other pages say the words searched for, as read at its changes count and page: read
    /// again when either moves, or when the search itself does (other words, library or meeting), not every frame.
    word_search_pages: Option<(u64, usize, bool)>,
    drawer_scroll: super::VirtualList,
    /// Which of the iPad's floating menus is open (ipad_dialogs::ipad_menu), by its id.
    pub(super) menu: Option<&'static str>,
    /// The transcript sheet's height when upright or narrow.
    pub(super) sheet: f32,
    /// The meeting, and whether its transcript was out, when the transcript last went to its newest line.
    pub(super) newest_for: Option<(String, bool)>,
    /// When the screen was last touched, and whether the bars stepped back at the last frame. Shared with the
    /// window's event handlers, which note touches before any view hears of them.
    touched: Rc<Cell<Instant>>,
    faded: Rc<Cell<bool>>,
    /// The level meter's level, eased so it moves calmly.
    pub(super) level: f32,
    /// The Pencil was handed the circle tool, as the iPad opens with it in hand.
    primed: bool,
    /// When the screen last looked for an external display.
    looked: Instant,
    /// When a meeting with something in it was last put on screen, for a stray press on Start listening.
    pub(super) shown_at: Option<Instant>,
    /// Before the system asks what to share, for the iPad's own sound: the card saying so is up, and it was
    /// read once already this run.
    pub(super) sound_intro: bool,
    sound_intro_read: bool,
    /// The meeting's card at the top left, as wide as it was laid out: what floats along the top keeps clear of it.
    card_w: Rc<Cell<f32>>,
}

impl Chrome {
    pub(super) fn new() -> Self {
        Self {
            sidebar: None,
            pens: super::ipad_rail::Pens::default(),
            rail: super::ipad_pen::RailChrome::new(),
            drag: None,
            lay: None,
            lay_key: String::new(),
            panel_moved: Default::default(),
            lay_from: None,
            stage: None,
            shown: None,
            settled: None,
            panel_reveal: Reveal::default(),
            map_reveal: Reveal::default(),
            was_folded: None,
            sheet: DETENTS[1],
            card_w: Rc::new(Cell::new(320.0)),
            word_search: None,
            word_search_hits: vec![],
            word_search_task: None,
            word_search_pages: None,
            drawer_scroll: super::VirtualList::new(),
            menu: None,
            newest_for: None,
            touched: Rc::new(Cell::new(Instant::now())),
            faded: Rc::new(Cell::new(false)),
            level: 0.0,
            primed: false,
            looked: Instant::now(),
            shown_at: None,
            sound_intro: false,
            sound_intro_read: false,
        }
    }

    /// The panel as at a launch, for a meeting just put on screen: laid out afresh as it starts (a full-height sheet
    /// on the right where one fits), whatever it was moved, resized or folded to for the last one; in a narrow window
    /// the bottom sheet at its middle height, as at a launch.
    pub(super) fn start_panel_afresh(&mut self) {
        self.panel_moved.clear();
        self.lay = None;
        self.lay_from = None;
        self.shown = None;
        self.was_folded = None;
        self.sheet = DETENTS[1];
        if self.drag.as_ref().is_some_and(|d| matches!(d.grab, Grab::Card | Grab::Sheet | Grab::Tab | Grab::Resize(_))) {
            self.drag = None;
        }
    }

    /// Whether the bars should be stepped back now.
    fn fading(&self, listening: bool) -> bool {
        listening && self.touched.get().elapsed() >= FADE_AFTER
    }

    /// Whether the bars should step back or come forward since the last frame, so it is drawn again.
    pub(super) fn fade_changed(&self, listening: bool) -> bool {
        self.fading(listening) != self.faded.get()
    }
}

/// How the screen is laid out at its size.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Mode {
    /// Landscape, the board between floating bars and the transcript card.
    Wide,
    /// Upright: the transcript a sheet along the bottom, the dock riding it, the palette a puck.
    Upright,
    /// A narrow window (Stage Manager, Split View, Slide Over): one compact window. Below 700 pt the
    /// listening capsule drops its word; below 500 pt the circle goes into the ⋯ menu too.
    Compact { label: bool, circle: bool },
}

/// The sizes of the screen and what floats on it.
pub(super) struct Frame {
    pub(super) w: f32,
    pub(super) h: f32,
    pub(super) safe: Edges<Pixels>,
    /// How far from the screen's sides the floating things are.
    pub(super) margin: f32,
    pub(super) big: bool,
    pub(super) mode: Mode,
    /// What the on-screen keyboard covers at the bottom.
    pub(super) keyboard: f32,
    /// Where the bars along the top start from the left: past iPadOS's window controls in a windowed scene.
    pub(super) top_left: f32,
}

/// What the on-screen keyboard covers at the bottom of the window, nothing where there is none: what the window was
/// told, as far as the keyboard layout guide has the keyboard there ([`keyboard_shown`]). While either changes, and
/// for a moment after, the window is drawn again each frame, so it is laid out as the keyboard ends up.
pub(super) fn keyboard(window: &Window) -> f32 {
    if !cfg!(target_os = "ios") {
        return 0.0;
    }
    let reported = f32::from(window.insets().ime.bottom);
    let guide = crate::platform::keyboard_guide(window);
    if keyboard_settling(reported, guide, std::time::Instant::now()) {
        KEYBOARD_ASKED.with(|asked| {
            if !asked.replace(true) {
                window.on_next_frame(|window, _| {
                    KEYBOARD_ASKED.with(|asked| asked.set(false));
                    window.refresh();
                });
            }
        });
    }
    keyboard_covers(crate::platform::keyboard_standing_by(window), reported, guide, f32::from(crate::platform::safe_area(window).bottom))
}

/// [`keyboard_shown`], or nothing while the keyboard, put away by the person, has a stand-in waiting on its field for
/// the tap that brings it back (`standing_by`, platform.rs's KeyboardWatch): whatever UIKit has left then is not there.
fn keyboard_covers(standing_by: bool, reported: f32, guide: Option<f32>, safe_bottom: f32) -> f32 {
    if standing_by {
        0.0
    } else {
        keyboard_shown(reported, guide, safe_bottom)
    }
}

/// How long after the keyboard last changed the window is still drawn again: past the keyboard's own movement.
const KEYBOARD_SETTLES: std::time::Duration = std::time::Duration::from_millis(800);

thread_local! {
    /// What the keyboard was last seen as, told and guided, and since when.
    static KEYBOARD_SEEN: std::cell::Cell<Option<(f32, Option<f32>, std::time::Instant)>> = const { std::cell::Cell::new(None) };
    /// A frame is asked for already.
    static KEYBOARD_ASKED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Whether the keyboard, told as `reported` and guided as `guide`, changed less than [`KEYBOARD_SETTLES`] before `now`.
fn keyboard_settling(reported: f32, guide: Option<f32>, now: std::time::Instant) -> bool {
    KEYBOARD_SEEN.with(|seen| {
        let since = match seen.get() {
            Some((r, g, since)) if r == reported && g == guide => since,
            _ => now,
        };
        seen.set(Some((reported, guide, since)));
        now.duration_since(since) < KEYBOARD_SETTLES
    })
}

/// What the keyboard covers, told `reported` and reaching `guide` up from the bottom by the keyboard layout guide,
/// over a safe area `safe_bottom` deep: nothing where the guide is no higher than the safe area (the keyboard put
/// away, or floating), else no more than the guide has. Without the guide, as told.
pub(super) fn keyboard_shown(reported: f32, guide: Option<f32>, safe_bottom: f32) -> f32 {
    match guide {
        None => reported,
        Some(guide) if guide <= safe_bottom + 0.5 => 0.0,
        Some(guide) => reported.min(guide).max(0.0),
    }
}

impl Frame {
    pub(super) fn of(window: &Window) -> Self {
        let size = window.viewport_size();
        let (w, h) = (f32::from(size.width), f32::from(size.height));
        let big = w >= 1300.0;
        let mode = if w >= 900.0 && w >= h {
            Mode::Wide
        } else if w >= 700.0 && h > w {
            Mode::Upright
        } else {
            Mode::Compact { label: w >= 700.0, circle: w >= 500.0 }
        };
        let keyboard = keyboard(window);
        let safe = crate::platform::safe_area(window);
        let margin = if big { 24.0 } else { 20.0 };
        let top = f32::from(safe.top);
        let top_left = crate::platform::clear_of_controls(window, margin, top, top + 10.0 + CARD_H + 10.0);
        Self { w, h, safe, margin, big, mode, keyboard, top_left }
    }

    pub(super) fn top(&self) -> f32 {
        f32::from(self.safe.top)
    }

    /// From the bottom of the screen to the dock: clear of the home indicator.
    pub(super) fn dock_bottom(&self) -> f32 {
        (f32::from(self.safe.bottom) + if self.big { 6.0 } else { 2.0 }).max(16.0)
    }

    /// The same, held within a part of the window `w` × `h`: the desktop's board, where its alerts show over it.
    pub(super) fn within(mut self, w: f32, h: f32) -> Self {
        if w > 0.0 && h > 0.0 {
            self.w = self.w.min(w);
            self.h = self.h.min(h);
        }
        self
    }

    /// Where an alert or sheet over the screen goes: above the keyboard and inside the safe area ([`alert_room`]).
    pub(super) fn alert_room(&self, wanted_w: f32) -> AlertRoom {
        let s = &self.safe;
        alert_room(self.w, self.h, [f32::from(s.top), f32::from(s.right), f32::from(s.bottom), f32::from(s.left)], self.keyboard, wanted_w)
    }

    /// The sheet's detents that fit this screen ([`sheet_detents`]): it sits on the bottom bar, the keyboard inside it.
    pub(super) fn detents(&self) -> [f32; 3] {
        sheet_detents(self.h, self.top(), 68.0 + (self.dock_bottom() - 16.0).max(0.0) + self.keyboard)
    }
}

/// A narrow window's sheet detents, `h` tall with `top` kept at the top and `under` taken below the sheet's own height
/// (the bar it sits on and the keyboard in it): the tallest kept below the top bars, all of it, so the sheet never
/// goes off the top of a short window with its tabs; half never taller than that.
pub(super) fn sheet_detents(h: f32, top: f32, under: f32) -> [f32; 3] {
    let most = (h - top - under - 10.0).min(DETENTS[2]).max(DETENTS[0]);
    let half = DETENTS[1].min(h * 0.45).min(most);
    [DETENTS[0], half, most]
}

/// Which of `detents` the sheet rests at, left at `at`: that one when it is one of them; when the window has changed
/// since, the tallest only if it was left taller than half ever is, else the nearer of the peek and half, so a sheet
/// at half stays at half as the window gets shorter and is not taken up to the top.
pub(super) fn sheet_rest(at: f32, detents: [f32; 3]) -> f32 {
    if let Some(d) = detents.into_iter().find(|d| (d - at).abs() < 0.5) {
        return d;
    }
    if at > DETENTS[1] {
        return detents[2];
    }
    if (at - detents[0]).abs() < (at - detents[1]).abs() { detents[0] } else { detents[1] }
}

/// How much of a narrow window's height the board always keeps, however far the sheet and the keyboard come up: a
/// sheet pulled up all the way, or a keyboard under it, fits the board into what is left, never down to a dot.
pub(super) const COMPACT_BOARD_LEAST: f32 = 180.0;

/// What a narrow window keeps clear along the bottom of the board, from `h`'s bottom edge, `top` being kept at the top:
/// the bar and the newest line over it (`dock_bottom` + 68 + 76 + 16, as before); or, with the transcript's sheet out,
/// the bar it sits on (`sheet.0`), the sheet with the keyboard (`sheet.1`) and a margin. Never so much that less than
/// [`COMPACT_BOARD_LEAST`] (or a quarter of the window) is left above it.
pub(super) fn compact_bottom(h: f32, top: f32, dock_bottom: f32, sheet: Option<(f32, f32)>) -> f32 {
    let wanted = match sheet {
        Some((bar, sheet)) => bar + sheet + 16.0,
        None => dock_bottom + 68.0 + 76.0 + 16.0,
    };
    let most = (h - top - COMPACT_BOARD_LEAST.max(h * 0.25)).max(0.0);
    wanted.min(most)
}

/// Under this much height the empty board's welcome leaves out its keyboard shortcuts, and under this its line about
/// dropping a file: the headline, the voice packs, the scenes and the templates come first.
pub(super) const WELCOME_KEYS_FROM: f32 = 640.0;
pub(super) const WELCOME_DROP_FROM: f32 = 480.0;

/// Where the empty board's welcome is laid, in a window `h` high: below what floats over the board's top
/// (`insets_top`, as the board is fitted, or the status pill's foot when that is lower) and above what floats over its
/// bottom (`insets_bottom`: the dock, or the transcript's sheet); and which of its secondary lines it keeps there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct WelcomeBand {
    pub(super) top: f32,
    pub(super) bottom: f32,
    pub(super) keys: bool,
    pub(super) drop: bool,
}

pub(super) fn welcome_band(h: f32, insets_top: f32, insets_bottom: f32, status_bottom: Option<f32>) -> WelcomeBand {
    let top = status_bottom.map_or(insets_top, |b| insets_top.max(b + 8.0)).min(h);
    let bottom = insets_bottom.min(h - top).max(0.0);
    let room = h - top - bottom;
    WelcomeBand { top, bottom, keys: room >= WELCOME_KEYS_FROM, drop: room >= WELCOME_DROP_FROM }
}

/// The welcome kept above a floating transcript panel while at least this much height is left there; under it, beside
/// the panel if that leaves [`WELCOME_BESIDE_LEAST`]; else above it all the same, to scroll.
pub(super) const WELCOME_ABOVE_LEAST: f32 = 320.0;
pub(super) const WELCOME_BESIDE_LEAST: f32 = 320.0;

/// Where the welcome is laid on the iPad: its room from each side, `[left, top, right, bottom]` in a `w` x `h` window,
/// kept clear of `panel`, a transcript card floating low on the board that the board's own insets leave to it (it may
/// be moved off). Its tops and sides as they were when the panel is elsewhere; above it when that leaves enough
/// height (744 x 1133 with the panel out, padtouch21b-portraitwait.png, laid the templates under it), else beside it.
pub(super) fn welcome_clear_of(w: f32, h: f32, place: [f32; 4], panel: Option<rail::Rect>) -> [f32; 4] {
    let [left, top, right, bottom] = place;
    let Some(panel) = panel else { return place };
    let band = rail::Rect::new(left, top, (w - left - right).max(0.0), (h - top - bottom).max(0.0));
    if !band.overlaps(&panel) {
        return place;
    }
    let above = [left, top, right, bottom.max(h - panel.y + BOARD_MARGIN)];
    let beside = if panel.centre().0 >= w / 2.0 {
        [left, top, right.max(w - panel.x + BOARD_MARGIN), bottom]
    } else {
        [left.max(panel.right() + BOARD_MARGIN), top, right, bottom]
    };
    if h - above[1] - above[3] >= WELCOME_ABOVE_LEAST || w - beside[0] - beside[2] < WELCOME_BESIDE_LEAST {
        above
    } else {
        beside
    }
}

/// Where the empty board's welcome is on the iPad, as it is laid and as its width is worked out (one, so the cards
/// sized for it fit in it: three sized for the room inside the insets ran two and one in the narrower band they were
/// laid in, 744 x 1133, padtouch21b-pwide.png).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct WelcomePlace {
    pub(super) left: f32,
    pub(super) right: f32,
    pub(super) band: WelcomeBand,
}

impl WelcomePlace {
    pub(super) fn width(&self, w: f32) -> f32 {
        (w - self.left - self.right).max(0.0)
    }
    pub(super) fn height(&self, h: f32) -> f32 {
        (h - self.band.top - self.band.bottom).max(0.0)
    }
}

/// The room an alert has, its card centred in it: the veil under it still dims the whole screen, but the card keeps
/// out of the keyboard and the safe area, as narrow and as short as it must, its words scrolling in it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct AlertRoom {
    /// What the veil leaves clear above, below (the keyboard, or the home indicator) and at either side.
    pub(super) top: f32,
    pub(super) bottom: f32,
    pub(super) side: f32,
    /// The card's width and the most it may be high.
    pub(super) width: f32,
    pub(super) height: f32,
}

/// Space kept between an alert and the edges of its room.
const ALERT_GAP: f32 = 12.0;
/// The least an alert is given even when hardly anything is left above the keyboard: a line of its words and its
/// answers. It then goes on under the keyboard rather than off the top of the screen.
const ALERT_LEAST: f32 = 120.0;

/// [`AlertRoom`] on a screen `w` × `h` with `safe` insets (top, right, bottom, left) and `keyboard` covering the
/// bottom (counted from the screen's bottom edge, the home indicator under it), for a card `wanted_w` wide.
pub(super) fn alert_room(w: f32, h: f32, safe: [f32; 4], keyboard: f32, wanted_w: f32) -> AlertRoom {
    let [safe_top, safe_right, safe_bottom, safe_left] = safe.map(|v| v.max(0.0));
    let top = safe_top + ALERT_GAP;
    let side = safe_left.max(safe_right) + ALERT_GAP;
    let bottom = keyboard.max(0.0).max(safe_bottom) + ALERT_GAP;
    let width = wanted_w.min(w - 2.0 * side).max(0.0);
    let height = (h - top - bottom).max(ALERT_LEAST.min(h - top)).max(0.0);
    AlertRoom { top, bottom: bottom.min((h - top - height).max(0.0)), side, width, height }
}

/// A spring for `id` toward `target`, snapping there at once while `snap` (a drag following the finger) or
/// with reduced motion.
pub(super) fn spring(config: SpringConfig, target: f32, snap: bool) -> SpringAnimation<f32> {
    SpringAnimation::new(config).to(target).playback(if snap { SpringPlayback::Completed } else { SpringPlayback::Running })
}

/// Something coming onto the screen: from `dx`, `dy` points away, fading in, once when it first appears.
pub(super) fn arrive<E: gpui_kit::Styled + IntoElement + 'static>(id: impl Into<gpui_kit::ElementId>, el: E, dx: f32, dy: f32, delay: f32) -> impl IntoElement {
    let total = 0.42 + delay;
    el.with_animation(
        id,
        gpui_kit::Animation::new(Duration::from_secs_f32(total)).with_easing(move |t: f32| {
            let t = ((t * total - delay) / 0.42).clamp(0., 1.);
            1. - (1. - t).powi(4)
        }),
        move |d, t| d.relative().left(px(dx * (1. - t))).top(px(dy * (1. - t))).opacity(t),
    )
}

/// A colour with some see-through.
pub(super) fn alpha(color: u32, a: f32) -> Hsla {
    let mut c: Hsla = rgb(color).into();
    c.a = a;
    c
}

/// A soft fill for something chosen or pressed on glass, in the light or the dark.
pub(super) fn soft(strength: f32) -> Hsla {
    if theme::is_dark() { alpha(0xff_ff_ff, 0.1 * strength) } else { alpha(0x00_00_00, 0.06 * strength) }
}

/// Glass: a see-through surface with a hairline of light inside its edge and a hairline of shade outside it,
/// standing off the board on a soft shadow. Dark glass in the dark, never a white slab. The card that holds
/// the transcript is a little more solid than the bars, as it is read.
pub(super) fn glass<E: gpui_kit::Styled>(el: E, card: bool) -> E {
    let dark = theme::is_dark();
    // GPUI has no backdrop blur yet, so the glass is a little more solid than the design's, to keep the
    // board's dots from showing through as sharply as they would through frosted glass.
    let fill = match (dark, card) {
        (false, false) => alpha(0xff_ff_ff, 0.82),
        (false, true) => alpha(0xff_ff_ff, 0.88),
        (true, false) => alpha(0x1c_1c_1e, 0.82),
        (true, true) => alpha(0x18_18_1a, 0.88),
    };
    let rim = BoxShadow { color: if dark { alpha(0xff_ff_ff, 0.10) } else { alpha(0xff_ff_ff, 0.85) }, offset: point(px(0.), px(0.)), blur_radius: px(0.), spread_radius: px(0.5), inset: true };
    let shade = |a: f32, y: f32, blur: f32| BoxShadow { color: alpha(0, a), offset: point(px(0.), px(y)), blur_radius: px(blur), spread_radius: px(0.), inset: false };
    let shadows = if dark { vec![rim, shade(0.3, 1., 1.), shade(0.5, 10., 32.)] } else { vec![rim, shade(0.04, 1., 1.), shade(0.10, 8., 28.)] };
    el.bg(fill).border(px(0.5)).border_color(if dark { alpha(0, 0.6) } else { alpha(0, 0.08) }).shadow(shadows)
}

/// Whether one string, a line or a label, holds all that was searched for (`query`), in either case, with or without
/// the spaces in either ([`found_at`](super::found_at)): 第048项 finds 第 048 项 and the other way round. Never
/// across two strings, so the end of one line and the start of the next are not taken for it.
pub(super) fn holds_words(text: &str, query: &str) -> bool {
    super::found_at(&text.to_lowercase(), &query.to_lowercase()).is_some()
}

/// Whether a meeting, as saved, says `query` where it is seen ([`holds_words`], each string by itself): its title,
/// its summary, its lines still there ([`lines_say`]) and the labels on its boards, every page's. Not what it keeps
/// out of sight: its history, steps, underlays, keys or ids, nor a line deleted or merged into another.
pub(super) fn says(meeting: &serde_json::Value, query: &str) -> bool {
    let holds = |v: &serde_json::Value| v.as_str().is_some_and(|text| holds_words(text, query));
    holds(&meeting["title"])
        || holds(&meeting["summary"])
        || lines_say(meeting["lines"].as_array().map(Vec::as_slice).unwrap_or_default(), query)
        || std::iter::once(&meeting["graph"]).chain(meeting["pages"].as_array().into_iter().flatten().map(|page| &page["graph"])).any(|graph| graph["nodes"].as_array().is_some_and(|nodes| nodes.iter().any(|n| holds(&n["label"]))))
}

/// Whether one of the `lines` still there ([`alcyo_meetings::shown`]) says `query`: as it reads now, as it was heard
/// ([`alcyo_meetings::edit::heard`]), or who said it, then or now.
pub(super) fn lines_say(lines: &[serde_json::Value], query: &str) -> bool {
    let holds = |text: Option<&str>| text.is_some_and(|text| holds_words(text, query));
    alcyo_meetings::shown(lines).any(|(_, l)| holds(l["text"].as_str()) || holds(l["speaker"].as_str()) || alcyo_meetings::edit::heard(l).is_some_and(|(text, speaker)| holds(Some(text)) || holds(speaker)))
}

/// Where an open meeting says `query` ([`holds_words`]): the first of its lines still there saying it as it reads
/// now, else as it was heard; and the first of the board's `labels` (id, label) saying it. None for either where it
/// is not said, never the first line in its place; nothing for nothing searched for.
pub(super) fn words_found<'a>(lines: &[serde_json::Value], labels: impl IntoIterator<Item = (&'a str, &'a str)>, query: &str) -> (Option<usize>, Option<String>) {
    if query.trim().is_empty() {
        return (None, None);
    }
    let now = alcyo_meetings::shown(lines).find(|(_, l)| l["text"].as_str().is_some_and(|t| holds_words(t, query)));
    let heard = || alcyo_meetings::shown(lines).find(|(_, l)| alcyo_meetings::edit::heard(l).is_some_and(|(t, _)| holds_words(t, query)));
    let line = now.or_else(heard).map(|(i, _)| i);
    let node = labels.into_iter().find(|(_, label)| holds_words(label, query)).map(|(id, _)| id.to_string());
    (line, node)
}

/// What was read of the open meeting's other pages (`cached`: its changes count, its page, whether they said it), if
/// still so at `changes` and `page`; None to read them again.
fn pages_said(cached: Option<(u64, usize, bool)>, changes: u64, page: usize) -> Option<bool> {
    cached.filter(|(at, on, _)| *at == changes && *on == page).map(|(.., said)| said)
}

#[derive(Clone, PartialEq)]
struct WordSearchKey {
    query: String,
    root: PathBuf,
    open_id: String,
    saved_count: usize,
    newest_saved: f64,
}

/// A round 44 pt button with a line icon, filled in ink when `on`.
fn round_button(id: impl Into<gpui_kit::ElementId>, name: &str, on: bool) -> gpui_kit::Stateful<gpui_kit::Div> {
    let p = pal();
    div()
        .id(id)
        .flex_none()
        .size(px(TARGET))
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .cursor_pointer()
        .map(|d| if on { d.bg(rgb(p.text)).text_color(rgb(p.paper)) } else { d.text_color(rgb(p.text)).hover(|d| d.bg(soft(1.))).active(|d| d.bg(soft(2.))) })
        .child(icon(&format!("ipad/{name}")).size(px(22.)))
}

/// A hairline between groups on glass.
fn rule() -> gpui_kit::Div {
    div().flex_none().w(px(1.)).h(px(22.)).bg(if theme::is_dark() { alpha(0xff_ff_ff, 0.12) } else { alpha(0, 0.1) })
}

/// The colours of a speaker's letter, which follow the order people first spoke in; deeper in the dark.
fn speaker_tones(speakers: &[String], name: &str) -> (Hsla, Hsla) {
    let (background, ink) = speaker_colors(speakers, name);
    if theme::is_dark() {
        (motion::mix(pal().paper, ink, 0.28), motion::mix(ink, 0xff_ff_ff, 0.6))
    } else {
        (rgb(background).into(), rgb(ink).into())
    }
}

/// A speaker as a round letter, `size` across: filled once their line is on the board, in outline before.
pub(super) fn who(speakers: &[String], name: &str, size: f32, drawn: bool) -> gpui_kit::Div {
    let (background, ink) = speaker_tones(speakers, name);
    div()
        .flex_none()
        .size(px(size))
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .text_size(px(size / 2.0))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(ink)
        .map(|d| if drawn { d.bg(background) } else { d.border_1().border_color(ink) })
        .child(initial(name))
}

/// What the layout takes from the workbench's render: the parts it builds the same way for both layouts.
pub(super) struct Parts {
    pub board: AnyElement,
    /// The selection's bar, or the card a title, a formula or a note is written in, over the board, lifted over the
    /// transcript's sheet and the newest line too.
    pub label_card: Option<AnyElement>,
    pub ground: AnyElement,
    pub welcome: Option<AnyElement>,
    /// Where the welcome is laid, as it was sized for.
    pub welcome_place: Option<WelcomePlace>,
    pub tray: Option<AnyElement>,
    pub offers: AnyElement,
    pub notices: Option<AnyElement>,
    /// Meetings or Settings, over the board.
    pub page: Option<AnyElement>,
    /// Export, Share or Import, over everything.
    pub dialog: Option<AnyElement>,
    pub preparing: Option<AnyElement>,
    pub replay_bar: Option<AnyElement>,
    pub shortcuts: Option<AnyElement>,
    pub transcript: AnyElement,
    pub summary: Option<AnyElement>,
    pub speakers: Option<AnyElement>,
    /// The board in miniature, while zoomed in.
    pub minimap: Option<AnyElement>,
    pub zoomed_in: bool,
    /// Transient visibility for zoom & "Back to latest" capsules (auto-hides after idle).
    pub zoom_hud: bool,
    /// Lines waiting for the board, and those it could not draw.
    pub waiting: usize,
    pub not_drawn: Vec<usize>,
}

impl Workbench {
    /// The part of the screen's width the board shows through, as the room taken on the left and on the right:
    /// clear of the palette along its side, and of the transcript panel when it stands beside the board (a side
    /// sheet, or a card reaching into the top half). A bottom sheet, a card low down or the folded tab take no
    /// width. What floats over the board's middle (the status pill, the notices, the toasts) is kept inside it, and
    /// centred on the board as seen ([`Self::ipad_centred_band`]).
    pub(super) fn ipad_band(&self, f: &Frame) -> (f32, f32) {
        let (mut left, mut right) = (f.margin, f.margin);
        if matches!(f.mode, Mode::Compact { .. }) {
            return (left, right);
        }
        let (rail_left, rail_right) = self.rail_room(f);
        left = left.max(rail_left + 8.0);
        right = right.max(rail_right + 8.0);
        let (panel_left, panel_right, _) = self.ipad_panel_room(f);
        if panel_left > 0.0 {
            left = left.max(panel_left + 8.0);
        }
        if panel_right > 0.0 {
            right = right.max(panel_right + 8.0);
        }
        (left, right)
    }

    /// The line down the screen that what floats over the board's middle is centred on: the dock's middle, so the
    /// pills along the top (zoom, the board's state, "Back to latest"), the notices and the toasts sit on one line
    /// with the dock whether the transcript panel is out or not (TestFlight 0.36.3). The dock moves only for a side
    /// sheet, and then everything moves with it.
    pub(super) fn ipad_centre(&self, f: &Frame) -> f32 {
        if matches!(f.mode, Mode::Compact { .. }) { f.w / 2.0 } else { self.ipad_dock_rect(f).centre().0 }
    }

    /// The middle of the board as it is seen, across: between the transcript panel and the other edge when it is out
    /// beside the board, the middle of the screen when not. Used only when the dock's line leaves too little room
    /// beside the panel (upright, a wide panel).
    fn ipad_seen_centre(&self, f: &Frame) -> f32 {
        let (left, right, _) = if matches!(f.mode, Mode::Compact { .. }) { (0.0, 0.0, 0.0) } else { self.ipad_panel_room(f) };
        (left + f.w - right) / 2.0
    }

    /// The board's band (see [`Self::ipad_band`]) narrowed to be centred on [`Self::ipad_centre`], the dock's line;
    /// on the board as seen instead when that slot is narrower than a notice needs.
    pub(super) fn ipad_centred_band(&self, f: &Frame) -> (f32, f32) {
        let band = self.ipad_band(f);
        let (l, r) = panels::centred_slot(f.w, band, self.ipad_centre(f));
        if f.w - l - r >= NOTICE_NEED { (l, r) } else { panels::centred_slot(f.w, band, self.ipad_seen_centre(f)) }
    }

    /// The room the transcript panel takes from the board: from the left, from the right, from the bottom.
    pub(super) fn ipad_panel_room(&self, f: &Frame) -> (f32, f32, f32) {
        let Some((s, l)) = self.ipad_panels_now() else { return (0.0, 0.0, 0.0) };
        if s.folded {
            return (0.0, 0.0, 0.0);
        }
        let r = panels::panel_rect(s, &l.panel);
        match l.panel.mode {
            panels::Mode::Bottom => (0.0, 0.0, f.h - r.y),
            mode if mode == panels::Mode::Sheet || r.y < f.h / 2.0 => {
                if r.centre().0 < f.w / 2.0 {
                    (r.right(), 0.0, 0.0)
                } else {
                    (0.0, f.w - r.x, 0.0)
                }
            }
            _ => (0.0, 0.0, 0.0),
        }
    }

    /// Where the open panel covers the screen now: the side sheet, card or bottom sheet as settled for this frame, or a
    /// narrow window's sheet where it is drawn (over the bar, its height now and the keyboard's); `None` folded away.
    pub(super) fn ipad_panel_over(&self, f: &Frame) -> Option<rail::Rect> {
        if !self.side_shown() {
            return None;
        }
        if matches!(f.mode, Mode::Compact { .. }) {
            let above = 68.0 + (f.dock_bottom() - 16.0).max(0.0);
            let h = self.ipad_sheet_height(f) + f.keyboard;
            return Some(rail::Rect::new(0.0, f.h - above - h, f.w, h));
        }
        let (s, l) = self.ipad_panels_now()?;
        (!s.folded).then(|| panels::panel_rect(s, &l.panel))
    }

    /// A transcript card floating low on a wide or upright board: what the board's insets leave to it
    /// (`ipad_panel_room`), and the welcome and the board fitted keep clear of.
    pub(super) fn ipad_floating_panel(&self, f: &Frame) -> Option<rail::Rect> {
        if matches!(f.mode, Mode::Compact { .. }) {
            return None;
        }
        let (s, l) = self.ipad_panels_now()?;
        if s.folded {
            return None;
        }
        let r = panels::panel_rect(s, &l.panel);
        (l.panel.mode == panels::Mode::Float && r.y >= f.h / 2.0).then_some(r)
    }

    /// Where the empty board's welcome is laid: between what floats over the board's top and bottom, centred on the
    /// board as seen, and clear of a floating transcript card.
    pub(super) fn ipad_welcome_place(&self, window: &Window, status_bottom: Option<f32>) -> WelcomePlace {
        let f = Frame::of(window);
        let [_, top, _, bottom] = self.ipad_insets(window);
        let (left, right) = self.ipad_centred_band(&f);
        let first = welcome_band(f.h, top, bottom, status_bottom);
        let [left, top, right, bottom] = welcome_clear_of(f.w, f.h, [left, first.top, right, first.bottom], self.ipad_floating_panel(&f));
        WelcomePlace { left, right, band: welcome_band(f.h, top, bottom, status_bottom) }
    }

    /// What floats over each side of the board on the iPad, for the board to fit between.
    pub(super) fn ipad_insets(&self, window: &Window) -> [f32; 4] {
        let f = Frame::of(window);
        let in_studio = self.reader_doc_context().is_some()
            && !matches!(self.panel, Panel::Library | Panel::Settings)
            && self.replay.is_none()
            && !matches!(f.mode, Mode::Compact { .. })
            && self.open_import().is_none();
        if in_studio {
            let (rail_left, rail_right) = if self.reader.annotate_open { self.rail_room(&f) } else { (0.0, 0.0) };
            let (panel_left, panel_right, _panel_bottom) = self.ipad_panel_room(&f);
            let drawer_left = if self.reader.drawer_open { IPAD_READER_DRAWER_W } else { 0.0 };
            return [
                drawer_left.max(rail_left).max(panel_left),
                f.top() + STUDIO_TOPBAR_H,
                panel_right.max(rail_right),
                0.0,
            ];
        }
        match f.mode {
            Mode::Wide | Mode::Upright => {
                // The rail, along a side, and the panel beside the board take their room from it.
                let (rail_left, rail_right) = self.rail_room(&f);
                let (panel_left, panel_right, panel_bottom) = self.ipad_panel_room(&f);
                let drawer_left = if self.reader.drawer_open && self.reader_doc_context().is_some() { f.margin + IPAD_READER_DRAWER_W } else { 0.0 };
                let dock_h = if f.mode == Mode::Upright { 64.0 } else { DOCK_H };
                [
                    f.margin.max(rail_left).max(panel_left).max(drawer_left) + BOARD_MARGIN,
                    f.top() + 10.0 + CARD_H + BOARD_MARGIN,
                    f.margin.max(rail_right).max(panel_right) + BOARD_MARGIN,
                    (f.dock_bottom() + dock_h).max(panel_bottom) + BOARD_MARGIN,
                ]
            }
            Mode::Compact { .. } => {
                let top = f.top() + 60.0 + 16.0;
                // Out, the transcript's sheet sits on the bar, the keyboard under it: the board is fitted above it, at
                // the height it rests at, not the one a drag has it at, so the board is not fitted again every frame.
                let sheet = self.side_shown().then(|| (68.0 + (f.dock_bottom() - 16.0).max(0.0), self.ipad_sheet_rest(&f) + f.keyboard));
                [16.0, top, 16.0, compact_bottom(f.h, top, f.dock_bottom(), sheet)]
            }
        }
    }

    /// The meetings whose transcript, boards or summary hold `query`, for search where search by meaning
    /// cannot run (the iPad): the words themselves, case left aside. Read once for each query and state of the
    /// library, so a meeting saved since is searched too.
    pub(super) fn word_hits(&mut self, query: &str, cx: &mut Context<Self>) -> Vec<String> {
        let Some(store) = self.store.clone().filter(|_| !query.is_empty()) else {
            self.ipad.word_search_task = None;
            self.ipad.word_search = None;
            self.ipad.word_search_hits.clear();
            self.ipad.word_search_pages = None;
            return vec![];
        };
        let id = self.live.id();
        // The open meeting is searched from live text, so its autosaves do not invalidate the disk scan.
        let saved = self.library.iter().filter(|m| m.id != id && m.read_error.is_none());
        let (saved_count, newest_saved) = saved.clone().fold((0, 0.0_f64), |(count, newest), m| {
            (count + 1, newest.max(m.updated_at))
        });
        let key = WordSearchKey { query: query.to_owned(), root: store.root().to_owned(), open_id: id.to_owned(), saved_count, newest_saved };
        if self.ipad.word_search.as_ref() != Some(&key) {
            // Other words, or another library: what was found for the old ones goes at once, not when the new are.
            if self.ipad.word_search.as_ref().is_some_and(|previous| previous.root != key.root || previous.query != key.query) {
                self.ipad.word_search_hits.clear();
            }
            // Never another meeting's, or other words', pages: read again.
            self.ipad.word_search_pages = None;
            self.ipad.word_search = Some(key.clone());
            let ids: Vec<_> = saved.map(|m| m.id.clone()).collect();
            let query = query.to_owned();
            self.ipad.word_search_task = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(Duration::from_millis(150)).await;
                let hits = cx.background_executor().spawn(async move {
                    ids.into_iter()
                        .filter(|id| store.load(id).ok().flatten().is_some_and(|loaded| says(&serde_json::Value::Object(loaded.raw), &query)))
                        .collect()
                }).await;
                let _ = this.update(cx, |this, cx| {
                    if this.ipad.word_search.as_ref() == Some(&key) {
                        this.ipad.word_search_hits = hits;
                        cx.notify();
                    }
                });
            }));
        }
        let mut hits = self.ipad.word_search_hits.clone();
        // The open meeting can change before it is next saved.
        hits.retain(|hit| hit != id);
        // As saved meetings are searched ([`says`]): from the open one as it is now, its other pages read once.
        let live = &self.live;
        let page = live.page();
        let elsewhere = match pages_said(self.ipad.word_search_pages, live.changes, page) {
            Some(said) => said,
            None => {
                let said = (0..live.pages()).filter(|p| *p != page).any(|p| live.board_of(p).nodes.iter().any(|n| holds_words(&n.label, query)));
                self.ipad.word_search_pages = Some((live.changes, page, said));
                said
            }
        };
        if elsewhere || holds_words(live.title(), query) || holds_words(live.summary(), query) || lines_say(&live.lines, query) || live.graph.nodes.iter().any(|n| holds_words(&n.label, query)) {
            hits.push(id.to_owned());
        }
        hits
    }

    /// A meeting just opened from the iPad's meetings page while words are searched for there: the transcript at the
    /// first line saying them, marked a moment, and the first thing on the board in view saying them, shown readably
    /// and glowing a moment ([`words_found`]), as a passage found by meaning is opened. Nothing more when it did not
    /// open (still listening to another, say), nothing is searched for, or only its title says it: it opens as always.
    pub(super) fn show_words_found(&mut self, id: &str, cx: &mut Context<Self>) {
        if !crate::platform::ipad_layout() || self.searching_by_meaning() || self.live.id() != id || self.panel == Panel::Library {
            return;
        }
        let query = self.library_query.read(cx).value().trim().to_string();
        let (line, node) = words_found(&self.live.lines, self.live.graph.nodes.iter().map(|n| (n.id.as_str(), n.label.as_str())), &query);
        if let Some(line) = line {
            self.panel = Panel::Transcript;
            self.transcript_open = true;
            self.jumped_line = Some((line, Instant::now()));
        }
        if let Some(node) = node {
            self.ink.borrow_mut().sought = Some(super::Sought { ids: vec![node], asked: Instant::now(), shown: None });
        }
    }

    /// The bars along the top (the meeting's card, the model chip, the actions), which only a floating rail or the
    /// map can reach.
    pub(super) fn ipad_bars_for(f: &Frame, reader_on: bool) -> Vec<rail::Rect> {
        let r = rail::Rect::new;
        let actions = Self::ipad_actions_w_for(f, reader_on);
        vec![r(f.top_left, f.top() + 10.0, 320.0, CARD_H), r(f.w / 2.0 - 120.0, f.top() + 14.0, 240.0, 40.0), r(f.w - f.margin - actions, f.top() + 10.0, actions, CARD_H)]
    }

    /// How wide the actions at the top right are (`ipad_actions`): its buttons, and the hairline before the
    /// transcript's where that is there. The transcript panel starts as wide, under it (TestFlight 0.36.1, item 6).
    pub(super) fn ipad_actions_w(f: &Frame) -> f32 {
        Self::ipad_actions_w_for(f, false)
    }

    pub(super) fn ipad_actions_w_for(f: &Frame, reader_on: bool) -> f32 {
        let side = matches!(f.mode, Mode::Wide | Mode::Upright);
        // Replay, share, present, (float, on the iPad), export; (reader drawer + margins when viewing a doc); then the transcript's, after a hairline.
        let reader_btns = if reader_on { 2 } else { 0 };
        let buttons = 4 + usize::from(cfg!(target_os = "ios")) + reader_btns + usize::from(side);
        panels::actions_w(buttons, usize::from(side) + usize::from(reader_on))
    }

    /// The screen as the transcript panel and the map see it: the dock as laid out, centred, the bars, the rail as
    /// last placed (when it is out), whether the map is out and whether the panel is folded.
    pub(super) fn ipad_stage(&self, f: &Frame, map_shown: bool, rail_shown: bool) -> panels::Stage {
        let dock_h = if f.mode == Mode::Upright { 64.0 } else { DOCK_H };
        let dock_w = self.ipad.rail.dock_w.get().max(200.0);
        let dock = rail::Rect::new((f.w - dock_w) / 2.0, f.h - f.dock_bottom() - dock_h, dock_w, dock_h);
        let rail_at = self.ipad.rail.at.as_ref().filter(|_| rail_shown).map(|(p, puck, _)| if self.ipad.pens.minimised { (puck.rect, true) } else { (p.rect, p.vertical) });
        let reader_on = self.reader_doc_context().is_some();
        panels::Stage { w: f.w, h: f.h, top: f.top() + 10.0 + CARD_H + 6.0, dock, bars: Self::ipad_bars_for(f, reader_on), rail: rail_at, map_shown, folded: !self.side_shown(), sheet_w: Self::ipad_actions_w(f), edge: f.margin }
    }

    /// Settle the panel and the map for this frame: the layout this orientation and width keep (read when either
    /// changes), with a resize under way shown live, and everything given way to what is being resized.
    pub(super) fn ipad_panels_frame(&mut self, f: &Frame, map_shown: bool, rail_shown: bool) {
        let s = self.ipad_stage(f, map_shown, rail_shown);
        let key = panels::key(f.w, f.h);
        if self.ipad.lay.is_none() || self.ipad.lay_key != key {
            self.ipad.lay = Some(panels::layout_for(&panels::Saved::from_value(&self.form.saved.panels), &s, self.ipad.panel_moved.contains(&key)));
            self.ipad.lay_key = key;
        } else if let (Some(was), Some(l)) = (self.ipad.stage.as_ref().filter(|was| (was.w, was.h) != (s.w, s.h)), self.ipad.lay) {
            // The same kind of window, another size: the layout scaled to it by shares, as a turn would.
            let mut scaled = panels::Saved::default();
            scaled.keep(was, &l);
            self.ipad.lay = Some(scaled.recall(&s));
        }
        // The transcript put away folds the panel into its tab beside where it was; brought back, it comes out by
        // the tab, wherever that was slid to.
        let refold = self.ipad.was_folded.is_some_and(|was| was != s.folded);
        self.ipad.was_folded = Some(s.folded);
        if let (true, Some(mut l)) = (refold, self.ipad.lay) {
            let unfolded = panels::Stage { folded: false, ..s.clone() };
            if s.folded {
                panels::fold(&unfolded, &mut l);
            } else {
                panels::unfold(&unfolded, &mut l);
            }
            panels::settle(&s, &mut l, panels::Mover::Panel);
            self.ipad.lay = Some(l);
        }
        let Some(mut shown) = self.ipad.lay else { return };
        let mut mover = panels::Mover::Nothing;
        if let (Some(drag), Some(from)) = (self.ipad.drag.as_ref().filter(|d| d.moved), self.ipad.lay_from) {
            let (dx, dy) = drag.delta();
            match drag.grab {
                Grab::Resize(handle) => {
                    shown.panel = panels::resize_panel(&s, &from.panel, handle, dx, dy);
                    mover = panels::Mover::Panel;
                }
                Grab::MapResize => {
                    shown.map = panels::resize_map(&s, &from.map, dx, dy);
                    mover = panels::Mover::Map;
                }
                Grab::Tab => {
                    let (side, y) = panels::slide_tab(&s, panels::tab_rect(&s, &from.panel).y, f32::from(drag.now.x), dy);
                    (shown.panel.tab_side, shown.panel.tab_y) = (side, y);
                }
                _ => {}
            }
        }
        panels::settle(&s, &mut shown, mover);
        self.ipad.stage = Some(s);
        self.ipad.shown = Some(shown);
        if refold {
            self.ipad_panels_save();
        }
    }

    /// Settle the panel and the map for this frame ([`Self::ipad_panels_frame`]) and fit the board between what floats
    /// over it as now settled, once: before the empty board's welcome is sized, which is laid by the same
    /// (render_main), else in [`Self::ipad_screen`]. Sized and fitted from the last frame's panel, the transcript put
    /// away or brought back left the board fitted, and the welcome sized, for the other until something else drew
    /// again: brought back, the board's fifth line under the card, the templates cut at their top (744 x 1133).
    pub(super) fn ipad_settle(&mut self, f: &Frame, window: &Window, map_shown: bool, rail_shown: bool) {
        self.ipad_panels_frame(f, map_shown, rail_shown);
        let card = self.ipad_floating_panel(f);
        self.ink.borrow_mut().set_insets(self.ipad_insets(window), card.map(|r| [r.x, r.y, r.w, r.h]));
        self.ink.borrow_mut().panel_over = self.ipad_panel_over(f).map(|r| [r.x, r.y, r.x + r.w, r.y + r.h]);
        self.ipad.settled = Some((map_shown, rail_shown));
    }

    /// This frame's screen and the panel and map settled on it.
    pub(super) fn ipad_panels_now(&self) -> Option<(&panels::Stage, &panels::Layout)> {
        self.ipad.stage.as_ref().zip(self.ipad.shown.as_ref())
    }

    /// Keep the layout as it now is for this orientation and width.
    pub(super) fn ipad_panels_save(&mut self) {
        let (Some(s), Some(l)) = (self.ipad.stage.as_ref(), self.ipad.lay.as_ref()) else { return };
        self.ipad.panel_moved.insert(panels::key(s.w, s.h));
        let mut saved = panels::Saved::from_value(&self.form.saved.panels);
        saved.keep(s, l);
        self.form.saved.panels = saved.to_value();
        if let Err(e) = self.form.saved.save() {
            eprintln!("panel layout: {e:#}");
        }
    }

    /// Change the kept layout, settle it with `first` winning, keep it, and show it at once.
    pub(super) fn ipad_panels_change(&mut self, first: panels::Mover, change: impl FnOnce(&panels::Stage, &mut panels::Layout)) {
        let (Some(s), Some(mut l)) = (self.ipad.stage.clone(), self.ipad.lay) else { return };
        change(&s, &mut l);
        panels::settle(&s, &mut l, first);
        self.ipad.lay = Some(l);
        self.ipad.shown = Some(l);
        self.ipad_panels_save();
    }

    /// Whether the map waits for a zoom before it shows.
    pub(super) fn ipad_map_auto_hide(&self) -> bool {
        panels::Saved::from_value(&self.form.saved.panels).auto_hide
    }

    pub(super) fn ipad_set_map_auto_hide(&mut self, on: bool) {
        let mut saved = panels::Saved::from_value(&self.form.saved.panels);
        saved.auto_hide = on;
        self.form.saved.panels = saved.to_value();
    }

    /// Where the transcript panel is on the screen now, open or folded into its tab: the pen rail keeps clear of it.
    pub(super) fn ipad_card_rect(&self, f: &Frame) -> rail::Rect {
        match self.ipad_panels_now() {
            Some((s, l)) => panels::shown_panel(s, &l.panel),
            None => {
                let s = self.ipad_stage(f, false, false);
                panels::shown_panel(&s, &panels::defaults(&s).panel)
            }
        }
    }

    /// Where the map is now, when it is out: the pen rail keeps clear of it.
    pub(super) fn ipad_map_place(&self, _f: &Frame) -> Option<rail::Rect> {
        let (s, l) = self.ipad_panels_now()?;
        s.map_shown.then(|| panels::map_rect(&l.map))
    }

    /// Where the dock is now: centred in what a side sheet leaves.
    pub(super) fn ipad_dock_rect(&self, f: &Frame) -> rail::Rect {
        match self.ipad_panels_now() {
            Some((s, l)) => panels::dock_rect(s, &l.panel),
            None => self.ipad_stage(f, false, false).dock,
        }
    }

    /// Note that the pointer or the Pencil is over the panel or the map, or a finger touched it, so its handles
    /// show; a touch's showing ends by itself, so the screen is drawn again then.
    pub(super) fn ipad_reveal_on(&self, el: gpui_kit::Stateful<gpui_kit::Div>, map: bool, cx: &mut Context<Self>) -> gpui_kit::Stateful<gpui_kit::Div> {
        let (hover, touch) = (cx.entity().downgrade(), cx.entity().downgrade());
        el.on_hover(move |hovered: &bool, _, cx| {
            let _ = hover.update(cx, |w, cx| {
                let reveal = if map { &mut w.ipad.map_reveal } else { &mut w.ipad.panel_reveal };
                if reveal.hovered != *hovered {
                    reveal.hovered = *hovered;
                    cx.notify();
                }
            });
        })
        .capture_any_mouse_down(move |_, _, cx| {
            let _ = touch.update(cx, |w, cx| {
                let reveal = if map { &mut w.ipad.map_reveal } else { &mut w.ipad.panel_reveal };
                reveal.touched = Some(Instant::now());
                cx.notify();
                cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(REVEAL_FOR + Duration::from_millis(50)).await;
                    let _ = this.update(cx, |_, cx| cx.notify());
                })
                .detach();
            });
        })
    }

    /// The handles' fade: in while wanted, out after.
    pub(super) fn ipad_reveal_fade(id: &'static str, el: gpui_kit::Div, shown: bool) -> impl IntoElement {
        el.with_spring(id, SpringAnimation::new(REVEAL).to(shown).playback(SpringPlayback::Running), |d, v| d.opacity(v.0.clamp(0., 1.)))
    }

    /// The board's map: glass in a corner, under the pen tools, beside the panel or where it was put, moved by a
    /// drag anywhere on it, a tap looking there; with a button folding it into a chip and a corner, facing the
    /// board, that resizes it, which shows only while the map is hovered or touched.
    fn ipad_map(&self, map: AnyElement, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (s, l) = self.ipad_panels_now()?;
        let m = l.map;
        let dragging = self.ipad.drag.as_ref().filter(|d| d.grab == Grab::Map && d.moved);
        let resizing = self.ipad.drag.as_ref().is_some_and(|d| d.grab == Grab::MapResize);
        let mut r = panels::map_rect(&m);
        if let Some(drag) = dragging {
            let (dx, dy) = drag.delta();
            (r.x, r.y) = (drag.start.0 + dx, drag.start.1 + dy);
        }
        let snap = dragging.is_some() || resizing;
        let frame = if m.chip {
            glass(div(), false)
                .id("ipad-map")
                .occlude()
                .relative()
                .size(px(panels::CHIP))
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .text_color(rgb(pal().text))
                .cursor_pointer()
                .child(icon("ipad/map").size(px(20.)))
                .child(self.ipad_drag_area(Grab::Map, cx))
        } else {
            let (east, north) = panels::map_handle(s, &m);
            let button = panels::map_button(s, &m);
            let ink = if theme::is_dark() { alpha(0xff_ff_ff, 0.32) } else { alpha(0, 0.25) };
            // The corner facing the board, as a bracket, taken hold of over a finger's width.
            let bracket = div()
                .absolute()
                .size(px(10.))
                .border_color(ink)
                .map(|d| if east { d.right(px(8.)).border_r(px(2.5)) } else { d.left(px(8.)).border_l(px(2.5)) })
                .map(|d| if north { d.top(px(8.)).border_t(px(2.5)) } else { d.bottom(px(8.)).border_b(px(2.5)) })
                .map(|d| match (east, north) {
                    (true, true) => d.rounded_tr(px(6.)),
                    (false, true) => d.rounded_tl(px(6.)),
                    (true, false) => d.rounded_br(px(6.)),
                    (false, false) => d.rounded_bl(px(6.)),
                });
            let corner = div()
                .absolute()
                .size(px(26.))
                .map(|d| if east { d.right_0() } else { d.left_0() })
                .map(|d| if north { d.top_0() } else { d.bottom_0() })
                .cursor(if east == north { gpui_kit::CursorStyle::ResizeUpRightDownLeft } else { gpui_kit::CursorStyle::ResizeUpLeftDownRight })
                .child(Self::ipad_reveal_fade("ipad-map-corner-fade", div().absolute().inset_0().child(bracket), self.ipad.map_reveal.shown() || resizing))
                .child(self.ipad_drag_area(Grab::MapResize, cx));
            glass(div(), false)
                .id("ipad-map")
                .occlude()
                .relative()
                .w(px(r.w))
                .h(px(r.h))
                .rounded(px(12.))
                .overflow_hidden()
                .cursor_grab()
                .child(div().absolute().inset_0().p(px(4.)).child(map))
                .when(m.snap != panels::Snap::None, |d| d.child(div().absolute().inset_0().rounded(px(12.)).border(px(1.5)).border_color(alpha(pal().accent, 0.55))))
                .child(self.ipad_drag_area(Grab::Map, cx))
                .child(
                    div()
                        .absolute()
                        .left(px(button.x - r.x))
                        .top(px(button.y - r.y))
                        .size(px(button.w))
                        .rounded_full()
                        .bg(alpha(0, 0.55))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_color(rgb(0xf2_f2_f2))
                        .child(icon("ipad/shrink").size(px(14.))),
                )
                .child(corner)
        };
        let frame = self.ipad_reveal_on(frame, true, cx);
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .child(div().child(arrive("ipad-map-in", frame, 0., 8., 0.)).with_spring("ipad-map-y", spring(MOVE, r.y, snap), |d, v| d.relative().top(px(v))))
                .with_spring("ipad-map-x", spring(MOVE, r.x, snap), |d, v| d.left(px(v)))
                .into_any_element(),
        )
    }

    /// Where a drag of the panel or the map would land: a dashed ghost with what it is called, and the dock hatched,
    /// as nothing lands on it. A resize shows the panel's size instead.
    fn ipad_drop_ghost(&self) -> Option<AnyElement> {
        let drag = self.ipad.drag.as_ref().filter(|d| d.moved)?;
        let (s, l) = self.ipad_panels_now()?;
        let accent = pal().accent;
        let tag = |text: String, r: rail::Rect| {
            div()
                .absolute()
                .left(px(r.x + 8.0))
                .top(px((r.y - 22.0).max(30.0)))
                .px(px(7.))
                .py(px(2.))
                .rounded(px(6.))
                .bg(rgb(accent))
                .text_color(rgb(pal().paper))
                .font_family(theme::MONO)
                .text_size(px(10.5))
                .whitespace_nowrap()
                .child(text)
        };
        let (target, round) = match drag.grab {
            Grab::Card => {
                let r = self.ipad_panel_dragged(drag);
                (panels::panel_target(s, &self.ipad.lay_from.unwrap_or(*l).panel, r, (f32::from(drag.now.x), f32::from(drag.now.y))), false)
            }
            Grab::Map => {
                let from = self.ipad.lay_from.unwrap_or(*l);
                let mut r = panels::map_rect(&from.map);
                let (dx, dy) = drag.delta();
                (r.x, r.y) = (drag.start.0 + dx, drag.start.1 + dy);
                (panels::map_target(s, &from, r), from.map.chip)
            }
            Grab::Resize(_) => {
                let r = panels::panel_rect(s, &l.panel);
                return Some(div().absolute().inset_0().child(tag(format!("{} × {}", r.w.round(), r.h.round()), r)).into_any_element());
            }
            _ => return None,
        };
        let r = target.rect;
        let d = panels::dock_rect(s, &l.panel);
        let label = target.label.map(|label| match label {
            panels::Label::SideSheet => t("ipad-panel-side-sheet"),
            panels::Label::BottomSheet => t("ipad-panel-bottom-sheet"),
            panels::Label::Corner => t("ipad-panel-corner"),
            panels::Label::UnderTools => t("ipad-map-under-tools"),
            panels::Label::BesidePanel => t("ipad-map-beside-panel"),
        });
        Some(
            div()
                .absolute()
                .inset_0()
                .child(div().absolute().left(px(d.x)).top(px(d.y)).w(px(d.w)).h(px(d.h)).rounded(px(d.h / 2.0)).border(px(1.5)).border_color(alpha(pal().recording, 0.6)).bg(alpha(pal().recording, 0.12)))
                .child(div().absolute().left(px(r.x)).top(px(r.y)).w(px(r.w)).h(px(r.h)).rounded(px(if round { r.w / 2.0 } else { 22. })).border(px(1.5)).border_dashed().border_color(alpha(accent, 0.85)).bg(alpha(accent, 0.08)))
                .when_some(label, |d, label| d.child(tag(label.to_string(), r)))
                .into_any_element(),
        )
    }

    /// Where the panel being dragged is: a card where the finger has moved it, or a sheet lifted into a card under it.
    pub(super) fn ipad_panel_dragged(&self, drag: &Drag) -> rail::Rect {
        let Some((s, l)) = self.ipad_panels_now() else { return rail::Rect::default() };
        let from = self.ipad.lay_from.unwrap_or(*l);
        if from.panel.mode != panels::Mode::Float {
            return panels::lifted(s, &from.panel, (f32::from(drag.now.x), f32::from(drag.now.y)));
        }
        let (dx, dy) = drag.delta();
        rail::Rect::new(drag.start.0 + dx, drag.start.1 + dy, from.panel.card.w, from.panel.card.h)
    }

    /// Whether only the Pencil marks the board, fingers panning and zooming.
    pub(super) fn ipad_pencil_only(&self) -> bool {
        self.form.saved.pencil_only
    }

    /// The Pencil was double-tapped or squeezed: undo, the eraser and back, the palette out and in, or nothing,
    /// as Settings says for each.
    pub(super) fn ipad_pencil_action(&mut self, action: crate::platform::PencilAction, cx: &mut Context<Self>) {
        let choice = match action {
            crate::platform::PencilAction::DoubleTap => self.form.saved.pencil_double_tap.clone(),
            crate::platform::PencilAction::Squeeze => self.form.saved.pencil_squeeze.clone(),
        };
        match choice.as_str() {
            "undo" if !self.ink.borrow().stroking() => self.step(false, cx),
            "eraser" if !self.ink.borrow().stroking() => self.rail_toggle_eraser(),
            "tools" => {
                if self.ipad.pens.minimised {
                    self.rail_expand();
                } else {
                    self.rail_minimise();
                }
                self.rail_save();
            }
            _ => {}
        }
        cx.notify();
    }

    /// Whether a second has gone by since this last said so, for what is looked at now and then.
    pub(super) fn ipad_second_passed(&mut self) -> bool {
        if self.ipad.looked.elapsed() < Duration::from_secs(1) {
            return false;
        }
        self.ipad.looked = Instant::now();
        true
    }

    pub(super) fn ipad_sidebar_shown(&self) -> bool {
        self.ipad.sidebar.is_some()
    }

    pub(super) fn ipad_toggle_sidebar(&mut self) {
        self.ipad.sidebar = match self.ipad.sidebar {
            Some(_) => None,
            None => Some((self.panel, self.live.id().to_string())),
        };
        // A drag of something over the board, begun as the list came out, goes no further.
        if self.ipad.sidebar.is_some() {
            self.ipad.drag = None;
            self.ipad.rail.sliding = None;
        }
    }

    /// Whether what lies on and over the board (the board, the map, the rail and its sliders, the transcript card,
    /// the dock, the pills along the top) is out of reach: while the meetings list is out, over its veil
    /// (TestFlight 0.36.2, item 3). The veil and the list occlude the elements' own clicks; this is for the
    /// listeners that hear every press in the window and keep to their own bounds, as the drag areas do.
    pub(super) fn ipad_board_inert(&self) -> bool {
        self.ipad.sidebar.is_some()
    }

    /// A drag began on something that can be dragged: the panel, its tab or an edge of it, the sheet, the palette,
    /// the map or its corner.
    /// Whether a press at `at` starts a drag of `grab`: the rail only from its glass, never from one of its controls
    /// (a press there is a tap on it, and a drag from there does not move the rail).
    pub(super) fn ipad_drag_accepts(&self, grab: Grab, at: Point<Pixels>) -> bool {
        if self.ipad_board_inert() {
            return false;
        }
        if grab != Grab::Palette || self.ipad.pens.minimised {
            return true;
        }
        let Some((p, _, _)) = self.ipad.rail.at.as_ref() else { return true };
        let offset = self.ipad.rail.scroll.offset();
        let offset = if p.scrolls() { if p.vertical { f32::from(offset.y) } else { f32::from(offset.x) } } else { 0.0 };
        p.drags(self.rail_tool_count(), self.ipad.pens.quick(), offset, f32::from(at.x), f32::from(at.y))
    }

    pub(super) fn ipad_drag_begin(&mut self, grab: Grab, at: Point<Pixels>, window: &Window) {
        // One press under two things that drag: the resize corner over the map wins, whichever hears it first.
        if self.ipad.drag.as_ref().is_some_and(|d| d.from == at && !d.moved && d.grab.rank() > grab.rank()) {
            return;
        }
        let f = Frame::of(window);
        let shown = self.ipad.shown;
        let start = match grab {
            Grab::Card => {
                let r = self.ipad_card_rect(&f);
                (r.x, r.y)
            }
            // From where it rests now, which the window may have changed since it was left.
            Grab::Sheet => (self.ipad_sheet_rest(&f), 0.0),
            Grab::Palette => {
                // The rail, or the puck, from where it is.
                match self.ipad.rail.at.as_ref() {
                    Some((rail, puck, _)) => {
                        let r = if self.ipad.pens.minimised { puck.rect } else { rail.rect };
                        (r.x, r.y)
                    }
                    None => (f.margin, 0.0),
                }
            }
            Grab::Map => shown.map(|l| (l.map.x, l.map.y)).unwrap_or_default(),
            Grab::Tab => {
                let r = self.ipad_card_rect(&f);
                (r.x, r.y)
            }
            Grab::Resize(_) | Grab::MapResize => (0.0, 0.0),
        };
        self.ipad.lay_from = shown;
        self.ipad.drag = Some(Drag { grab, from: at, start, now: at, moved: false, trail: VecDeque::from([(Instant::now(), at)]) });
    }

    pub(super) fn ipad_drag_move(&mut self, at: Point<Pixels>) -> bool {
        let Some(drag) = self.ipad.drag.as_mut() else { return false };
        drag.now = at;
        drag.trail.push_back((Instant::now(), at));
        while drag.trail.len() > 2 && drag.trail.front().is_some_and(|(t, _)| t.elapsed() > Duration::from_millis(100)) {
            drag.trail.pop_front();
        }
        let (dx, dy) = drag.delta();
        if !drag.moved && dx.hypot(dy) > DRAG_SLOP {
            drag.moved = true;
        }
        drag.moved
    }

    /// The drag let go: the panel lands where its ghost showed, the map at its magnet or where it was let go, an
    /// edge's resize stays, the tab stays on its edge; the sheet goes to a detent, the palette to a side. A drag
    /// that never moved was a tap: on the tab it opens the panel; on the map it looks there, or minimises the map
    /// from its button, or opens the chip; on the palette's grip it folds the palette.
    pub(super) fn ipad_drag_end(&mut self, window: &Window, cx: &mut Context<Self>) {
        let Some(drag) = self.ipad.drag.take() else { return };
        let f = Frame::of(window);
        let (dx, dy) = drag.delta();
        let (_, vy) = drag.velocity();
        let pointer = (f32::from(drag.now.x), f32::from(drag.now.y));
        let from = self.ipad.lay_from.take();
        match drag.grab {
            Grab::Card if drag.moved => {
                let r = {
                    self.ipad.lay_from = from;
                    let r = self.ipad_panel_dragged(&drag);
                    self.ipad.lay_from = None;
                    r
                };
                if let (Some(s), Some(from)) = (self.ipad.stage.clone(), from) {
                    let target = panels::panel_target(&s, &from.panel, r, pointer);
                    self.ipad_panels_change(panels::Mover::Panel, |s, l| panels::drop_panel(s, l, &target));
                }
            }
            Grab::Tab if drag.moved => {
                if let (Some(s), Some(from)) = (self.ipad.stage.clone(), from) {
                    let (side, y) = panels::slide_tab(&s, panels::tab_rect(&s, &from.panel).y, pointer.0, dy);
                    self.ipad_panels_change(panels::Mover::Panel, |_, l| (l.panel.tab_side, l.panel.tab_y) = (side, y));
                }
            }
            Grab::Tab => self.toggle_side(cx),
            Grab::Resize(handle) if drag.moved => {
                if let (Some(s), Some(from)) = (self.ipad.stage.clone(), from) {
                    let resized = panels::resize_panel(&s, &from.panel, handle, dx, dy);
                    self.ipad_panels_change(panels::Mover::Panel, |_, l| l.panel = resized);
                }
            }
            Grab::MapResize if drag.moved => {
                if let (Some(s), Some(from)) = (self.ipad.stage.clone(), from) {
                    let resized = panels::resize_map(&s, &from.map, dx, dy);
                    self.ipad_panels_change(panels::Mover::Map, |_, l| l.map = resized);
                }
            }
            Grab::Map if drag.moved => {
                if let (Some(s), Some(from)) = (self.ipad.stage.clone(), from) {
                    let mut r = panels::map_rect(&from.map);
                    (r.x, r.y) = (drag.start.0 + dx, drag.start.1 + dy);
                    let target = panels::map_target(&s, &from, r);
                    self.ipad_panels_change(panels::Mover::Map, |s, l| panels::drop_map(s, l, &target));
                }
            }
            Grab::Map => {
                let Some((s, l)) = self.ipad_panels_now() else { return };
                let (s, m) = (s.clone(), l.map);
                if m.chip {
                    self.ipad_panels_change(panels::Mover::Map, panels::restore_map);
                } else if panels::map_button(&s, &m).grown(6.0).contains(pointer.0, pointer.1) {
                    self.ipad_panels_change(panels::Mover::Map, panels::minimise_map);
                } else {
                    self.ink.borrow_mut().look_from_map(drag.from);
                }
            }
            Grab::Sheet if drag.moved => {
                let detents = f.detents();
                let h = drag.start.0 - dy - vy * 0.18;
                self.ipad.sheet = detents.into_iter().min_by(|a, b| (a - h).abs().total_cmp(&(b - h).abs())).unwrap_or(detents[1]);
            }
            Grab::Palette => self.rail_drop(&drag, cx),
            _ => {}
        }
        cx.notify();
    }

    /// Something that can be dragged by mouse or finger: drawn over what it is put in, it takes a press that
    /// starts inside, claims a finger's drag before the board can, and follows it to the release. Taps pass
    /// through untouched.
    pub(super) fn ipad_drag_area(&self, grab: Grab, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.entity().downgrade();
        canvas(
            |bounds: Bounds<Pixels>, window: &mut Window, _: &mut App| window.insert_hitbox(bounds, gpui_kit::HitboxBehavior::Normal),
            move |bounds: Bounds<Pixels>, hitbox: gpui_kit::Hitbox, window: &mut Window, _| {
                let (down, moved, up, touch) = (this.clone(), this.clone(), this.clone(), this.clone());
                let down_box = hitbox.clone();
                window.on_mouse_event(move |e: &MouseDownEvent, phase, window, cx| {
                    if phase == gpui_kit::DispatchPhase::Capture
                        && e.button == MouseButton::Left
                        && bounds.contains(&e.position)
                        && down_box.is_hovered_at(e.position, window)
                        && !(crate::platform::touch_is_pencil() && crate::scribble::claims(e.position, window))
                    {
                        let _ = down.update(cx, |w, _| {
                            if w.ipad_drag_accepts(grab, e.position) {
                                w.ipad_drag_begin(grab, e.position, window);
                            }
                        });
                    }
                });
                window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx| {
                    if phase == gpui_kit::DispatchPhase::Capture && e.pressed_button == Some(MouseButton::Left) {
                        let _ = moved.update(cx, |w, cx| {
                            if w.ipad.drag.as_ref().is_some_and(|d| d.grab == grab) && w.ipad_drag_move(e.position) {
                                cx.notify();
                            }
                        });
                    }
                });
                window.on_mouse_event(move |_: &MouseUpEvent, phase, window, cx| {
                    if phase == gpui_kit::DispatchPhase::Capture {
                        let _ = up.update(cx, |w, cx| {
                            if w.ipad.drag.as_ref().is_some_and(|d| d.grab == grab) {
                                w.ipad_drag_end(window, cx);
                            }
                        });
                    }
                });
                let touch_box = hitbox.clone();
                window.on_mouse_event(move |e: &gpui_kit::TouchDragEvent, phase, window, cx| {
                    if phase != gpui_kit::DispatchPhase::Bubble {
                        return;
                    }
                    match e.phase {
                        gpui_kit::TouchPhase::Started
                            if bounds.contains(&e.start_position) && touch_box.is_hovered_at(e.start_position, window) =>
                        {
                            if crate::platform::touch_is_pencil() && crate::scribble::claims(e.start_position, window) {
                                return;
                            }
                            if !touch.update(cx, |w, _| w.ipad_drag_accepts(grab, e.start_position)).unwrap_or(false) {
                                return;
                            }
                            window.prevent_default();
                            let _ = touch.update(cx, |w, cx| {
                                w.ipad_drag_begin(grab, e.start_position, window);
                                w.ipad_drag_move(e.position);
                                cx.notify();
                            });
                        }
                        gpui_kit::TouchPhase::Moved => {
                            let _ = touch.update(cx, |w, cx| {
                                if w.ipad.drag.as_ref().is_some_and(|d| d.grab == grab) && w.ipad_drag_move(e.position) {
                                    cx.notify();
                                }
                            });
                        }
                        gpui_kit::TouchPhase::Ended => {
                            let _ = touch.update(cx, |w, cx| {
                                if w.ipad.drag.as_ref().is_some_and(|d| d.grab == grab) {
                                    w.ipad_drag_end(window, cx);
                                }
                            });
                        }
                        gpui_kit::TouchPhase::Cancelled => {
                            let _ = touch.update(cx, |w, cx| {
                                if w.ipad.drag.as_ref().is_some_and(|d| d.grab == grab) {
                                    w.ipad.drag = None;
                                    w.ipad.lay_from = None;
                                    cx.notify();
                                }
                            });
                        }
                        _ => {}
                    }
                });
            },
        )
        .absolute()
        .size_full()
    }

    /// The whole screen, on the iPad.
    pub(super) fn ipad_screen(&mut self, parts: Parts, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let f = Frame::of(window);
        let listening = self.pipeline.listening();
        // A page or another meeting chosen from the list puts the list away.
        if self.ipad.sidebar.as_ref().is_some_and(|(panel, id)| *panel != self.panel || id != self.live.id()) {
            self.ipad.sidebar = None;
        }
        // The transcript opens at its newest line: when the meeting changes, or the transcript comes out.
        let newest = (self.live.id().to_string(), self.side_shown());
        if self.ipad.newest_for.as_ref() != Some(&newest) {
            self.ipad.newest_for = Some(newest);
            self.transcript_scroll.scroll_to_end();
        }
        // The Pencil starts with the rail's tool in hand, as it was left (the pen on a first run).
        if !self.ipad.primed && self.editable() {
            self.ipad.primed = true;
            self.rail_read();
        }
        // Writing folds the rail away, when asked to; a hold straightens a stroke, when asked to.
        if self.ipad.pens.auto_minimise && !self.ipad.pens.minimised && self.ink.borrow().stroking() {
            self.rail_minimise();
            self.rail_save();
        }
        self.rail_watch_hold(cx);
        // The meter eases toward the level heard, so it moves with the voice without twitching.
        self.ipad.level += (self.level - self.ipad.level) * 0.35;
        let circling_card = self.ink.borrow().circling && !self.ink.borrow().pointed.is_empty();
        let fading = self.form.saved.fade_tools && self.ipad.fading(listening) && self.panel.beside_board() && self.ipad.sidebar.is_none() && !circling_card && self.ipad.drag.is_none();
        self.ipad.faded.set(fading);
        // The bars step back together, slowly; a touch brings them back at once.
        let fade = move |id: &'static str, el: gpui_kit::Div| {
            el.with_spring(id, SpringAnimation::new(DIM).to(fading).playback(if fading { SpringPlayback::Running } else { SpringPlayback::Completed }), |d, v| d.opacity(1. - (1. - FADED) * v.0.clamp(0., 1.)))
        };
        // A page over the board (Meetings, Settings) keeps the meeting's card for the way back, and nothing else.
        let page_open = parts.page.is_some();
        let Parts { board, label_card, ground, welcome, welcome_place, tray, offers, notices, page, dialog, preparing, replay_bar, shortcuts, transcript, summary, speakers, minimap, zoomed_in, zoom_hud, waiting, not_drawn } = parts;
        // An import drawing as it goes is a replay too: no pens while it draws (round 8).
        let replaying = replay_bar.is_some() || self.open_import().is_some_and(|j| j.mode == crate::import_audio::Mode::DrawWhileImporting);

        // Every touch anywhere counts, before any element hears of it, so the bars come back at once.
        let (touched, faded) = (self.ipad.touched.clone(), self.ipad.faded.clone());
        let this = cx.entity().downgrade();
        let watch = canvas(
            |_, _, _| (),
            move |_, (), window: &mut Window, _| {
                // A drag ends with the press that began it, wherever that is let go. What began it may be gone by
                // then (the card folded into its pill under the finger), and a drag left behind would carry the
                // card off with the next press anywhere: a press far from where it began is not part of it.
                let (begun, ended, lifted) = (this.clone(), this.clone(), this.clone());
                window.on_mouse_event(move |e: &MouseDownEvent, phase, _, cx| {
                    if phase == gpui_kit::DispatchPhase::Capture {
                        let _ = begun.update(cx, |w, _| {
                            let far = |d: &Drag| {
                                let off = e.position - d.from;
                                f32::from(off.x).hypot(f32::from(off.y)) > DRAG_SLOP * 4.0
                            };
                            if w.ipad.drag.as_ref().is_some_and(far) {
                                w.ipad.drag = None;
                            }
                        });
                    }
                });
                window.on_mouse_event(move |_: &MouseUpEvent, phase, window, cx| {
                    if phase == gpui_kit::DispatchPhase::Capture {
                        let _ = ended.update(cx, |w, cx| {
                            if w.ipad.drag.is_some() {
                                w.ipad_drag_end(window, cx);
                            }
                        });
                    }
                });
                window.on_mouse_event(move |e: &gpui_kit::TouchDragEvent, phase, window, cx| {
                    if phase == gpui_kit::DispatchPhase::Capture {
                        match e.phase {
                            gpui_kit::TouchPhase::Ended => {
                                let _ = lifted.update(cx, |w, cx| {
                                    if w.ipad.drag.is_some() {
                                        w.ipad_drag_end(window, cx);
                                    }
                                });
                            }
                            gpui_kit::TouchPhase::Cancelled => {
                                let _ = lifted.update(cx, |w, cx| {
                                    if w.ipad.drag.is_some() {
                                        w.ipad.drag = None;
                                        w.ipad.lay_from = None;
                                        cx.notify();
                                    }
                                });
                            }
                            _ => {}
                        }
                    }
                });
                let note = |touched: &Rc<Cell<Instant>>, faded: &Rc<Cell<bool>>, window: &mut Window| {
                    touched.set(Instant::now());
                    if faded.get() {
                        window.refresh();
                    }
                };
                let (t1, f1) = (touched.clone(), faded.clone());
                window.on_mouse_event(move |_: &MouseDownEvent, phase, window, _| {
                    if phase == gpui_kit::DispatchPhase::Capture {
                        note(&t1, &f1, window);
                    }
                });
                let (t2, f2) = (touched.clone(), faded.clone());
                window.on_mouse_event(move |_: &MouseMoveEvent, phase, window, _| {
                    if phase == gpui_kit::DispatchPhase::Capture {
                        note(&t2, &f2, window);
                    }
                });
                let (t3, f3) = (touched.clone(), faded.clone());
                window.on_mouse_event(move |_: &gpui_kit::TouchDragEvent, phase, window, _| {
                    if phase == gpui_kit::DispatchPhase::Capture {
                        note(&t3, &f3, window);
                    }
                });
                let (t4, f4) = (touched.clone(), faded.clone());
                window.on_mouse_event(move |_: &ScrollEvent, phase, window, _| {
                    if phase == gpui_kit::DispatchPhase::Capture {
                        note(&t4, &f4, window);
                    }
                });
            },
        )
        .absolute()
        .size_full();

        let compact = matches!(f.mode, Mode::Compact { .. });
        let studio_on = self.reader_doc_context().is_some() && !page_open && !replaying && !compact && self.open_import().is_none();
        // The meetings list, out, has the card's place at its head.
        let meeting_card = (!studio_on && (!compact || page_open) && self.ipad.sidebar.is_none()).then(|| self.ipad_meeting_card(&f, cx));
        let status = (!page_open && !replaying && !compact && self.open_import().is_none()).then(|| {
            if zoomed_in {
                (zoom_hud && self.reader.cmd.is_none()).then(|| {
                    let top = if studio_on { f.top() + STUDIO_TOPBAR_H + 8.0 } else { self.ipad_top_slot(&f, ZOOM_CHIP_NEED, 32.0).0 };
                    (self.ipad_zoom_chip(&f, studio_on, cx), top + 32.0)
                })
            } else if studio_on {
                None
            } else {
                self.ipad_status(&f, waiting, &not_drawn, cx)
            }
        }).flatten();
        let (status, status_bottom) = match status {
            Some((status, bottom)) => (Some(status), Some(bottom)),
            None => (None, None),
        };
        let actions = (!studio_on && !page_open && !compact).then(|| self.ipad_actions(&f, cx));
        let map_shown = !studio_on && minimap.is_some() && !page_open;
        let rail_shown = !page_open && !replaying && !compact && self.editable() && (!studio_on || self.reader.annotate_open);
        if !rail_shown {
            self.ipad.rail.at = None;
        }
        // The panel and the map first: the rail keeps clear of where they are. Settled already this frame where the
        // empty board's welcome was sized (render_main), with the same map and rail.
        if self.ipad.settled.take() != Some((map_shown, rail_shown)) {
            self.ipad_settle(&f, window, map_shown, rail_shown);
        }
        let palette = rail_shown.then(|| self.ipad_rail(&f, map_shown, cx));
        // The map held to the rail follows it: when the rail has moved since the panel and map were settled, again.
        let rail_now = self.ipad.rail.at.as_ref().filter(|_| rail_shown).map(|(p, puck, _)| if self.ipad.pens.minimised { puck.rect } else { p.rect });
        if self.ipad.shown.is_some_and(|l| l.map.snap == panels::Snap::Rail) && self.ipad.stage.as_ref().map(|s| s.rail.map(|r| r.0)) != Some(rail_now) {
            window.refresh();
        }
        let rail_pop = if palette.is_some() { self.rail_popover(&f, window, cx) } else { None };
        // While it is moved, the rail goes over everything else, the dock and the transcript too.
        let rail_moving = self.ipad.drag.as_ref().is_some_and(|d| d.grab == Grab::Palette && d.moved);
        let (palette, moving_rail) = if rail_moving { (None, palette) } else { (palette, None) };
        let card = (!page_open).then(|| self.ipad_transcript(&f, transcript, summary, speakers, window, cx));
        // An import drawing as it goes takes the dock with its own replay bar (round 8).
        let replay_bar = self.import_bar(true, cx).or(replay_bar);
        let dock = (!studio_on && !page_open).then(|| self.ipad_dock(&f, replay_bar, fading, window, cx));
        let import_card = (!page_open).then(|| self.import_card(cx)).flatten();
        let import_pill = (!page_open && !compact).then(|| self.import_pill(cx)).flatten();
        let import_notice = (!page_open && !compact).then(|| self.import_notice(cx)).flatten();
        let compact_bars = (compact && !page_open).then(|| self.ipad_compact_nav(&f, cx));
        let circle_card = (!page_open && !replaying).then(|| self.ipad_circle_card(&f, cx)).flatten();
        let sidebar = self.ipad.sidebar.is_some().then(|| self.ipad_sidebar(&f, listening, cx));
        // Under the status pill: the way back to the newest ink, and a board the talk moved to.
        // Kept between the palette and the transcript card, never over either, and centred between them: the
        // welcome, the status pill, the offers, the notices and the toasts alike.
        // Centred on the board as seen, between the panels, not on the band, which the rail on one side pulls off the
        // middle (TestFlight 0.36.2, item 1).
        let (left_room, right_room) = self.ipad_centred_band(&f);
        // Without the status pill the offers and notices take its place: in the top row between the meeting's card
        // and the actions where they fit, under the bars where they do not; never under either (item 1).
        let (offers_top, offers_left, offers_right) = match status_bottom {
            Some(bottom) => (bottom + 10.0, left_room, right_room),
            None if compact => (f.top() + 20.0 + 50.0, left_room, right_room),
            None => self.ipad_top_slot(&f, NOTICE_NEED, 32.0),
        };
        // The notices place themselves 12 pt down, or under the offers when there are some.
        let notices_top = offers_top - 12.0;

        let reader_on = self.reader_doc_context().is_some() && !page_open && !replaying;
        let studio_topbar = studio_on.then(|| self.ipad_studio_topbar(&f, listening, cx)).flatten();
        let reader_cmd = (studio_on && self.reader.cmd.is_some()).then(|| self.reader_cmd_bar(cx)).flatten();
        let reader_drawer = reader_on.then(|| self.reader_drawer(cx)).flatten();
        let reader_margins = reader_on.then(|| self.reader_margins_popover(cx)).flatten();
        let reader_cites = reader_on.then(|| self.reader_citations_popover(cx)).flatten();
        div()
            .id("workbench")
            .track_focus(&self.focus)
            .font(theme::interface_font())
            .on_key_down(cx.listener(Self::on_key))
            .on_drop(cx.listener(|this, paths: &gpui_kit::ExternalPaths, _, cx| this.import_paths(paths.paths(), cx)))
            .relative()
            .size_full()
            .overflow_hidden()
            .bg(rgb(pal().paper))
            .text_color(rgb(pal().text))
            .child(watch)
            .child(board)
            .child(div().absolute().inset_0().child(ground))
            // Between what floats over the board's top and its bottom, not under them; it scrolls there when it must.
            .when_some(welcome, |d, welcome| {
                let place = welcome_place.unwrap_or_else(|| self.ipad_welcome_place(window, status_bottom));
                d.child(div().absolute().top(px(place.band.top)).bottom(px(place.band.bottom)).left(px(place.left)).right(px(place.right)).child(welcome))
            })
            .when_some(tray, |d, tray| d.child(tray))
            .when_some(minimap.filter(|_| map_shown).and_then(|map| self.ipad_map(map, cx)), |d, map| d.child(map))
            // Centred under the status pill, as that is.
            .child(div().absolute().top(px(offers_top)).left(px(offers_left)).right(px(offers_right)).flex().justify_center().child(offers))
            .when_some(notices, |d, notices| d.child(div().absolute().top(px(notices_top)).left(px(offers_left)).right(px(offers_right)).child(notices)))
            .when_some(compact_bars, |d, bars| d.child(fade("ipad-fade-compact", bars)))
            .when_some(palette, |d, palette| d.child(fade("ipad-fade-palette", div().absolute().inset_0().child(palette))))
            .when_some(card, |d, card| d.child(card))
            // Over the transcript, which it keeps clear of where it can: never hidden by it when it cannot.
            .when_some(circle_card, |d, card| d.child(card))
            // Kept above the sheet and the newest line where there is room, and over them where there is not.
            .when_some(label_card, |d, card| d.child(card))
            .when_some(import_card, |d, card| d.child(div().absolute().top(px(f.top() + 190.0)).left(px(left_room)).right(px(right_room)).flex().justify_center().child(card)))
            // Centred on the meeting's card, as the status pill is.
            .when_some(import_pill, |d, pill| d.child(div().absolute().top(px(f.top() + 10.0 + (CARD_H - 38.0) / 2.0)).left(px(left_room)).right(px(right_room)).flex().justify_center().child(pill)))
            .when_some(import_notice, |d, notice| d.child(div().absolute().top(px(f.top() + 10.0 + CARD_H + 16.0)).left(px(left_room)).right(px(right_room)).flex().justify_center().child(notice)))
            .when_some(dock, |d, dock| d.child(dock))
            // Before the system's picker for the iPad's own sound: what to choose in it, just over the dock.
            .when_some(self.ipad_sound_intro_card(f.dock_bottom() + DOCK_H + 14.0, (left_room, right_room), cx), |d, card| d.child(card))
            // After an edit of the transcript redrew the board: what changed, with Undo, just over the dock (#362).
            .when_some((!page_open).then(|| self.ipad_edit_toast(f.dock_bottom() + DOCK_H + 14.0, (left_room, right_room), cx)).flatten(), |d, toast| d.child(toast))
            .when_some(status, |d, status| d.child(fade("ipad-fade-status", status)))
            .when_some(actions, |d, actions| d.child(fade("ipad-fade-actions", actions)))
            .when_some(studio_topbar, |d, bar| d.child(bar))
            .when_some(reader_cmd, |d, bar| {
                d.child(
                    div()
                        .absolute()
                        .top(px(f.top() + STUDIO_TOPBAR_H + 8.0))
                        .left_0()
                        .right_0()
                        .flex()
                        .justify_center()
                        .px(px(12.))
                        .child(bar),
                )
            })
            .when_some(reader_drawer, |d, drawer| {
                let top = if studio_on { f.top() + STUDIO_TOPBAR_H } else { f.top() + 10.0 + CARD_H + 8.0 };
                let bottom = if studio_on { 0.0 } else { f.dock_bottom() + DOCK_H + 14.0 };
                let left = if studio_on { 0.0 } else { f.margin };
                d.child(
                    div()
                        .absolute()
                        .top(px(top))
                        .bottom(px(bottom))
                        .left(px(left))
                        .when(!studio_on, |d| d.rounded(px(14.)))
                        .overflow_hidden()
                        .child(drawer),
                )
            })
            .when_some(reader_margins, |d, pop| {
                let top = if studio_on { f.top() + STUDIO_TOPBAR_H + 8.0 } else { f.top() + 10.0 + CARD_H + 8.0 };
                let right = if studio_on { 12.0 } else { f.margin };
                d.child(div().absolute().top(px(top)).right(px(right)).child(pop))
            })
            .when_some(reader_cites, |d, pop| {
                let top = if studio_on { f.top() + STUDIO_TOPBAR_H + 8.0 } else { f.top() + 10.0 + CARD_H + 8.0 };
                let right = if studio_on { 12.0 } else { f.margin };
                d.child(div().absolute().top(px(top)).right(px(right)).child(pop))
            })
            .when_some(self.ipad_drop_ghost(), |d, ghost| d.child(ghost))
            .when_some(rail_pop, |d, pop| d.child(pop))
            .when_some(moving_rail, |d, rail| d.child(div().absolute().inset_0().child(rail)))
            // Meetings and Settings lie over the board and under the meeting's card, which leads back.
            // It takes every touch over it: the board under it, with the Pencil's tool still in hand, would otherwise
            // claim a Pencil's touch on the page's buttons as the start of a stroke, so the tap never came.
            .when_some(page, |d, page| d.child(div().id("ipad-page").occlude().absolute().inset_0().pt(px(f.top() + 10.0 + CARD_H)).bg(rgb(pal().paper)).child(div().relative().size_full().child(page))))
            .when_some(sidebar, |d, sidebar| d.child(sidebar))
            .when_some(meeting_card, |d, card| d.child(fade("ipad-fade-meeting", card)))
            .when_some(preparing, |d, page| d.child(page))
            .when_some(dialog, |d, dialog| d.child(dialog))
            .when_some(shortcuts, |d, window| d.child(window))
            .into_any_element()
    }

    /// Export, Share or Import on the iPad: a rounded card floating over the whole screen, status bar and all,
    /// on a scrim a tap puts away. It is pinned to the screen's corner, never to where the flow before it ends,
    /// so the transcript card being out cannot push it down.
    pub(super) fn ipad_dialog(&self, title: &str, body: gpui_kit::Stateful<gpui_kit::Div>, cx: &mut Context<Self>) -> gpui_kit::Stateful<gpui_kit::Div> {
        self.ipad_dialog_with(title, None, body, cx)
    }

    /// As [`Self::ipad_dialog`], with a line under the title, and the grey of a grouped list behind the body, as the
    /// share sheet's: the export sheet (feedback 1204, item 8).
    pub(super) fn ipad_dialog_with(&self, title: &str, meta: Option<String>, body: gpui_kit::Stateful<gpui_kit::Div>, cx: &mut Context<Self>) -> gpui_kit::Stateful<gpui_kit::Div> {
        let p = pal();
        let grouped = meta.is_some();
        let dark = theme::is_dark();
        let close = |this: &mut Self, cx: &mut Context<Self>| {
            this.panel = Panel::Transcript;
            cx.notify();
        };
        let shade = |a: f32, y: f32, blur: f32| BoxShadow { color: alpha(0, a), offset: point(px(0.), px(y)), blur_radius: px(blur), spread_radius: px(0.), inset: false };
        let hairline = BoxShadow { color: if dark { alpha(0xff_ff_ff, 0.1) } else { alpha(0, 0.08) }, offset: point(px(0.), px(0.)), blur_radius: px(0.), spread_radius: px(0.5), inset: false };
        let card = div()
            .id("dialog")
            .occlude()
            .w(px(if grouped { 580. } else { 560. }))
            .max_w_full()
            .max_h(gpui_kit::relative(0.86))
            .flex()
            .flex_col()
            .rounded(px(if grouped { 28. } else { 26. }))
            .overflow_hidden()
            .bg(if grouped { rgb(if dark { 0x2c_2c_2e } else { 0xf2_f2_f7 }) } else { rgb(p.surface) })
            .shadow(vec![shade(if dark { 0.6 } else { 0.26 }, 24., 70.), hairline])
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .flex_none()
                    .h(px(64.))
                    .flex()
                    .items_center()
                    .justify_between()
                    .pl(px(24.))
                    .pr(px(14.))
                    .when(grouped, |d| d.h(px(72.)).pt(px(8.)))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .min_w_0()
                            .child(div().text_size(px(if grouped { 20. } else { 19. })).font_weight(if grouped { FontWeight::SEMIBOLD } else { FontWeight::BOLD }).text_color(rgb(p.text)).child(title.to_string()))
                            .when_some(meta, |d, meta| d.child(div().mt(px(2.)).text_size(px(13.)).text_color(rgb(p.muted)).overflow_hidden().whitespace_nowrap().text_ellipsis().child(meta))),
                    )
                    .child(
                        div()
                            .id("close-dialog")
                            .size(px(TARGET))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .child(div().size(px(if grouped { 34. } else { 30. })).flex().items_center().justify_center().rounded_full().bg(soft(1.3)).text_color(rgb(p.muted)).child(icon("x").size(px(13.))))
                            .active(|d| d.opacity(0.6))
                            .on_click(cx.listener(move |this, _, _, cx| close(this, cx))),
                    ),
            )
            .child(if grouped { body.px(px(20.)).pb(px(20.)).pt(px(10.)) } else { body.px(px(24.)).pb(px(24.)).pt(px(4.)).text_size(px(14.5)) })
            .with_animation("ipad-dialog-in", gpui_kit::Animation::new(Duration::from_millis(260)).with_easing(|t: f32| 1. - (1. - t).powi(3)), |d, t| d.opacity(t).mt(px(18. * (1. - t))));
        div()
            .id("dialog-veil")
            .occlude()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .p(px(24.))
            .flex()
            .items_center()
            .justify_center()
            .bg(alpha(0x0a_0a_0a, if dark { 0.5 } else { 0.3 }))
            .on_click(cx.listener(move |this, e: &gpui_kit::ClickEvent, window, cx| {
                if crate::platform::touch_is_pencil() && crate::scribble::claims(e.position(), window) {
                    return;
                }
                close(this, cx);
            }))
            .child(card)
    }

    /// The meetings list, as iPadOS's own sidebars: the whole height of the screen along its left edge, sliding
    /// in from it over a dimmed board. Its head is where the meeting's card was, the button that brought it out
    /// in the same place to put it away.
    fn ipad_sidebar(&self, f: &Frame, listening: bool, cx: &mut Context<Self>) -> gpui_kit::Div {
        let w = f.top_left + SIDEBAR_PANEL_W;
        let dark = theme::is_dark();
        let close = cx.listener(|this, _, _, cx| {
            this.ipad.sidebar = None;
            cx.notify();
        });
        // One grid for the head and the list: the button that puts the list away is where the meeting card had it, its
        // icon on the column the rows' icons share, and "Meetings" starts where their names do.
        let icon_centre = f.top_left + 4.0 + TARGET / 2.0;
        let list_left = icon_centre - DRAWER_PAD - DRAWER_ICON / 2.0;
        let head = div()
            .flex_none()
            .mt(px(f.top() + 10.0))
            .h(px(CARD_H))
            .pl(px(f.top_left + 4.0))
            .pr(px(12.))
            .flex()
            .items_center()
            .child(round_button("ipad-sidebar-close", "sidebar", false).on_click(close))
            .child(div().flex_1().min_w_0().pl(px(icon_centre + DRAWER_ICON / 2.0 + DRAWER_GAP - (f.top_left + 4.0 + TARGET))).text_title().font_weight(FontWeight::SEMIBOLD).child(t("meetings")));
        let list = self.ipad_drawer_list(listening, cx);
        let panel = div()
            .id("ipad-sidebar")
            .occlude()
            .absolute()
            .top_0()
            .bottom_0()
            .left_0()
            .w(px(w))
            .flex()
            .flex_col()
            .pb(px(f32::from(f.safe.bottom)))
            .bg(rgb(pal().chrome))
            .border_r_1()
            .border_color(rgb(pal().line))
            .shadow(vec![BoxShadow { color: alpha(0, if dark { 0.5 } else { 0.12 }), offset: point(px(0.), px(0.)), blur_radius: px(24.), spread_radius: px(0.), inset: false }])
            .child(head)
            .child(div().flex_1().min_h_0().flex().flex_col().pl(px(list_left)).pr(px(8.)).child(list))
            .with_animation("ipad-sidebar-in", gpui_kit::Animation::new(Duration::from_millis(320)).with_easing(|t: f32| 1. - (1. - t).powi(4)), move |d, t| d.left(px(-w * (1. - t))));
        // Pinned to the screen's corner: left to its static place it would start below the board, which is in
        // the flow before it, and so it did on the iPad, half way down.
        div()
            .absolute()
            .inset_0()
            // The board dims under it, and a touch on it puts the list away and does nothing else, as iPadOS's own
            // scrim: no stroke, no pan, no button of the bars under it. It takes every touch over it, so the board
            // never sees one start there; a tap arrives as a press, and a drag, which the board would claim as it
            // starts with the Pencil's tool in hand, is claimed here first and so goes nowhere until it lifts.
            .child(
                div()
                    .id("ipad-sidebar-veil")
                    .occlude()
                    .absolute()
                    .inset_0()
                    .bg(alpha(0, if dark { 0.4 } else { 0.22 }))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, e: &MouseDownEvent, window, cx| {
                            if crate::platform::touch_is_pencil() && crate::scribble::claims(e.position, window) {
                                return;
                            }
                            this.ipad.sidebar = None;
                            cx.notify();
                        }),
                    )
                    .child(self.ipad_scrim_catch(|w, _, _| w.ipad.sidebar = None, cx))
                    .with_animation("ipad-sidebar-veil-in", gpui_kit::Animation::new(Duration::from_millis(240)), |d, t| d.opacity(t)),
            )
            .child(panel)
    }

    /// Over a scrim (the sidebar's veil, the rail popover's): a touch that begins as a drag there (a finger's or
    /// the Pencil's, offered as one the moment it lands) is claimed, and `close` puts away what the scrim is for.
    /// Claimed, it is never a tap or a pan, and the rest of it, moved and lifted over the board, finds no stroke
    /// begun.
    pub(super) fn ipad_scrim_catch(&self, close: fn(&mut Self, &mut Window, &mut Context<Self>), cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.entity().downgrade();
        canvas(
            |bounds: Bounds<Pixels>, window: &mut Window, _: &mut App| window.insert_hitbox(bounds, gpui_kit::HitboxBehavior::Normal),
            move |bounds: Bounds<Pixels>, hitbox: gpui_kit::Hitbox, window: &mut Window, _: &mut App| {
                let this = this.clone();
                window.on_mouse_event(move |e: &gpui_kit::TouchDragEvent, phase, window, cx| {
                    if phase != gpui_kit::DispatchPhase::Bubble || e.phase != gpui_kit::TouchPhase::Started {
                        return;
                    }
                    if !(bounds.contains(&e.start_position) && hitbox.is_hovered_at(e.start_position, window)) {
                        return;
                    }
                    if crate::platform::touch_is_pencil() && crate::scribble::claims(e.start_position, window) {
                        return;
                    }
                    window.prevent_default();
                    cx.stop_propagation();
                    let _ = this.update(cx, |w, cx| {
                        close(w, window, cx);
                        cx.notify();
                    });
                });
            },
        )
        .absolute()
        .size_full()
    }

    /// The meetings list's contents, in the iPad's own style rather than the desktop sidebar's: finger-sized
    /// rounded rows for what to do, the meetings under each day's name, the one open filled in the accent, and
    /// Settings at the foot.
    fn ipad_drawer_list(&self, listening: bool, cx: &mut Context<Self>) -> gpui_kit::Div {
        let p = pal();
        let accent_fill = if theme::is_dark() { alpha(p.accent, 0.18) } else { alpha(p.accent, 0.1) };
        let nav = |id: &'static str, glyph: &'static str, text: &'static str, on: bool, aside: Option<String>| {
            div()
                .id(id)
                .flex_none()
                .h(px(TARGET))
                .flex()
                .items_center()
                .gap(px(DRAWER_GAP))
                .px(px(DRAWER_PAD))
                .rounded(px(12.))
                .text_size(px(15.))
                .font_weight(FontWeight::MEDIUM)
                .cursor_pointer()
                .map(|d| if on { d.bg(accent_fill).text_color(rgb(p.accent)) } else { d.text_color(rgb(p.text)).active(|d| d.bg(soft(1.5))) })
                .child(div().flex_none().w(px(DRAWER_ICON)).flex().justify_center().text_color(rgb(if on { p.accent } else { p.muted })).child(icon(glyph).size(px(18.))))
                .child(div().flex_1().min_w_0().child(text))
                .when_some(aside, |d, aside| d.child(div().flex_none().text_size(px(13.)).text_color(rgb(p.faint)).child(aside)))
        };
        let page_open = matches!(self.panel, Panel::Library | Panel::Settings | Panel::Import);
        let actions = div()
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(2.))
            .pt(px(8.))
            .when(self.store.is_some(), |d| d.child(nav("drawer-new", "plus", t("new-meeting"), false, None).on_click(cx.listener(|this, _, _, cx| this.ask_who(cx)))))
            .child(nav("drawer-search", "search", t("search"), false, None).on_click(cx.listener(|this, _, window, cx| this.search_meetings(window, cx))))
            .child(nav("drawer-all", "folder-open", t("all-meetings"), self.panel == Panel::Library, (!self.library.is_empty()).then(|| self.library.len().to_string())).on_click(cx.listener(|this, _, _, cx| {
                if this.panel != Panel::Library {
                    this.toggle_panel(Panel::Library, cx);
                }
            })))
            .child(nav("drawer-import", "import", t("import"), self.panel == Panel::Import, None).on_click(cx.listener(|this, _, _, cx| {
                if this.panel != Panel::Import {
                    this.toggle_panel(Panel::Import, cx);
                }
            })));

        // The meetings by day, pinned ones first, as the desktop groups them.
        let current = self.live.id().to_string();
        let today = chrono::Local::now().date_naive();
        let age = |m: &Info| {
            use chrono::TimeZone;
            chrono::Local.timestamp_millis_opt(m.updated_at as i64).single().map_or(2, |t| (today - t.date_naive()).num_days().clamp(0, 2))
        };
        let pinned = |id: &str| self.pinned.iter().any(|p| p == id);
        let mut groups: [Vec<usize>; 4] = Default::default();
        for (i, meeting) in self.library.iter().enumerate().filter(|(_, m)| m.read_error.is_none()) {
            let group = if pinned(&meeting.id) { 0 } else { 1 + age(meeting) as usize };
            groups[group].push(i);
        }
        let unsaved = self.store.is_some() && !self.library.iter().any(|m| m.id == current);
        enum DrawerRow {
            Heading(&'static str),
            Meeting(usize),
            Current,
            Sample,
            Bottom,
        }
        let mut rows = Vec::new();
        for (group, (indices, name)) in groups.into_iter().zip([t("pinned"), t("today"), t("yesterday"), t("earlier")]).enumerate() {
            let first = group == 1 && unsaved;
            if indices.is_empty() && !first {
                continue;
            }
            rows.push(DrawerRow::Heading(name));
            if first {
                rows.push(DrawerRow::Current);
            }
            rows.extend(indices.into_iter().map(DrawerRow::Meeting));
        }
        if self.store.is_none() {
            rows.push(DrawerRow::Sample);
        }
        rows.push(DrawerRow::Bottom);
        let keys: Vec<u64> = rows.iter().map(|row| match row {
            DrawerRow::Heading(name) => super::row_key(&(0u8, *name)),
            DrawerRow::Meeting(i) => {
                let m = &self.library[*i];
                super::row_key(&(1u8, &m.id, &m.title, m.updated_at.to_bits()))
            }
            DrawerRow::Current => super::row_key(&(2u8, &current, self.live.title())),
            DrawerRow::Sample => super::row_key(&3u8),
            DrawerRow::Bottom => super::row_key(&4u8),
        }).collect();
        self.ipad.drawer_scroll.sync(keys);
        let current = current.clone();
        let workbench = cx.entity().downgrade();
        let meetings = gpui_kit::list(self.ipad.drawer_scroll.state.clone(), move |index, _, cx| {
            workbench.update(cx, |this, cx| {
                let row = |index: usize, id: String, title: String, when: Option<f64>, cx: &mut Context<Self>| {
                    let open = id == current;
                    let lit = open && !page_open;
                    let live = open && listening;
                    div()
                        .id(("drawer-meeting", index))
                        .flex_none()
                        .min_h(px(TARGET))
                        .flex()
                        .items_center()
                        .gap(px(DRAWER_GAP))
                        .px(px(DRAWER_PAD))
                        .rounded(px(12.))
                        .text_size(px(15.))
                        .cursor_pointer()
                        .map(|d| if lit { d.bg(accent_fill).text_color(rgb(p.accent)).font_weight(FontWeight::SEMIBOLD) } else { d.text_color(rgb(p.text)).active(|d| d.bg(soft(1.5))) })
                        // The icon column, empty but for the dot of a meeting being listened to, so the names line up with
                        // those of the rows above.
                        .child(div().flex_none().w(px(DRAWER_ICON)).flex().justify_center().when(live, |d| d.child(div().size(px(8.)).rounded_full().bg(rgb(p.recording)).with_animation("drawer-live", motion::pulse(), |d, t| d.opacity(t)))))
                        .child(div().flex_1().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().child(shown_title(&title)))
                        .map(|d| match (live, when) {
                            (true, _) => d.child(div().flex_none().text_size(px(12.5)).font_weight(FontWeight::SEMIBOLD).text_color(rgb(p.recording)).child(t("live"))),
                            (false, Some(ms)) => d.child(div().flex_none().text_size(px(12.5)).text_color(rgb(if lit { p.accent } else { p.faint })).child(short_time(ms, today))),
                            _ => d,
                        })
                        .on_click(cx.listener(move |this, _, _, cx| this.open_meeting(&id, cx)))
                        .into_any_element()
                };
                let heading = |text: &'static str| div().flex_none().pt(px(18.)).pb(px(4.)).pl(px(DRAWER_TEXT)).pr(px(DRAWER_PAD)).text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).text_color(rgb(p.faint)).child(text).into_any_element();
                let content = match rows[index] {
                    DrawerRow::Heading(name) => heading(name),
                    DrawerRow::Meeting(i) => {
                        let m = &this.library[i];
                        let title = if m.id == current { this.live.title() } else { &m.title };
                        row(i, m.id.clone(), title.to_owned(), Some(m.updated_at), cx)
                    }
                    DrawerRow::Current => row(usize::MAX, current.clone(), this.live.title().to_owned(), None, cx),
                    DrawerRow::Sample => div().pl(px(DRAWER_TEXT)).pr(px(DRAWER_PAD)).pt(px(18.)).text_size(px(13.)).text_color(rgb(p.muted)).child(t("this-is-a-sample-it")).into_any_element(),
                    DrawerRow::Bottom => div().h(px(10.)).into_any_element(),
                };
                div().pb(px(2.)).child(content).into_any_element()
            }).unwrap_or_else(|_| div().into_any_element())
        }).flex_1().min_h_0();
        // Settings and the version, at the foot: the whole strip one target, its padding, the gap between them and the
        // version too, with the press shown across all of the row (TestFlight 0.36.2, item 3).
        let settings_on = self.panel == Panel::Settings;
        let settings = div()
            .id("drawer-settings-foot")
            .group("drawer-settings-foot")
            .flex_none()
            .w_full()
            .pt(px(8.))
            .pb(px(8.))
            .border_t_1()
            .border_color(rgb(p.line))
            .cursor_pointer()
            .child(
                nav("drawer-settings", "ipad/sliders", t("settings"), settings_on, Some(format!("v{}", alcyo_update::VERSION)))
                    .w_full()
                    .when(!settings_on, |d| d.group_active("drawer-settings-foot", |s| s.bg(soft(1.5)))),
            )
            .on_click(cx.listener(|this, _, _, cx| {
                this.ipad.sidebar = None;
                this.panel = Panel::Settings;
                cx.notify();
            }));
        div().flex_1().min_h_0().flex().flex_col().child(actions).child(meetings).child(settings)
    }

    /// While zoomed in, the status pill gives way to how far, and how to come back.
    fn ipad_zoom_chip(&self, f: &Frame, studio_on: bool, cx: &mut Context<Self>) -> gpui_kit::Div {
        let k = self.ink.borrow().shown().k;
        let map_on = !self.form.saved.minimap_hidden;
        let (top, left, right) = if studio_on {
            (f.top() + STUDIO_TOPBAR_H + 8.0, 12.0, 12.0)
        } else {
            self.ipad_top_slot(f, ZOOM_CHIP_NEED, 32.0)
        };
        div().absolute().top(px(top)).left(px(left)).right(px(right)).flex().justify_center().child(arrive(
            "ipad-zoom-chip-in",
            glass(div(), false)
                .id("ipad-zoom-chip")
                .occlude()
                .h(px(32.))
                .flex()
                .items_center()
                .gap(px(6.))
                .px(px(14.))
                .rounded_full()
                .font_family(theme::MONO)
                .text_size(px(12.5))
                .text_color(rgb(pal().muted))
                .cursor_pointer()
                .child(icon("ipad/zoom").size(px(14.)))
                .child(ta!("ipad-zoom-fit", percent = (k * 100.0).round() as i64))
                .on_click(cx.listener(|this, _, _, cx| this.fit_board(cx)))
                // The map comes and goes from here, while zoomed in (hidden in Paper Studio).
                .when(!studio_on, |d| {
                    d.child(
                        div()
                            .id("ipad-map-toggle")
                            .ml(px(4.))
                            .mr(px(-8.))
                            .size(px(28.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_full()
                            .when(map_on, |d| d.bg(soft(1.5)).text_color(rgb(pal().text)))
                            .child(icon("map").size(px(13.)))
                            .on_click(cx.listener(|this, _, _, cx| {
                                cx.stop_propagation();
                                this.toggle_map(cx);
                            })),
                    )
                }),
            0.,
            -8.,
            0.,
        ))
    }

    /// The board model, by a name to say it is drawing.
    pub(super) fn model_name(&self) -> String {
        match self.session().provider() {
            // A known service by its name, as the preset gives it; another by its model, or else its host.
            Ok(Provider::Remote { base_url, .. }) if alcyo_agent::remote::preset_for(&base_url).is_some() => alcyo_agent::remote::provider_name(&base_url),
            Ok(Provider::Remote { model, .. }) if model.contains("deepseek") => "DeepSeek".into(),
            Ok(Provider::Remote { model, .. }) if !model.is_empty() => model,
            Ok(Provider::Remote { base_url, .. }) if !base_url.trim().is_empty() => alcyo_agent::remote::provider_name(&base_url),
            _ => alcyo_models::current(&self.models)
                .and_then(|path| {
                    let file = path.file_name()?.to_str()?.to_string();
                    alcyo_models::catalog().into_iter().find(|m| m.file == file).map(|m| m.label.to_string())
                })
                .unwrap_or_else(|| t("board").to_string()),
        }
    }

    /// The meeting's card at the top left: the meetings list, and the meeting's name over when it began and
    /// how many spoke. A page over the board is named there instead.
    fn ipad_meeting_card(&self, f: &Frame, cx: &mut Context<Self>) -> gpui_kit::Div {
        let page_name = match self.panel {
            Panel::Library => Some(t("meetings")),
            Panel::Settings => Some(t("settings")),
            _ => None,
        };
        let page_open = page_name.is_some();
        let started = self.live.created_at().and_then(|ms| super::meeting_when(ms as i64));
        let speakers = self.live.speakers().len();
        let editable = self.editable();
        let title: AnyElement = if let Some(name) = page_name {
            div().pl_1().text_title().font_weight(FontWeight::SEMIBOLD).child(name).into_any_element()
        } else if self.editing_title {
            div().w(px(240.)).child(crate::scribble::field(&self.title_input, Input::new(&self.title_input).appearance(false))).into_any_element()
        } else {
            let label = div()
                .id("ipad-meeting-title")
                .flex()
                .items_center()
                .min_w_0()
                .when(editable, |d| d.cursor_pointer().on_click(cx.listener(|this, _, window, cx| this.edit_title(window, cx))))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .min_w_0()
                        .pl_1()
                        .line_height(gpui_kit::relative(1.15))
                        .child(div().max_w(px(260.)).overflow_hidden().whitespace_nowrap().text_ellipsis().text_title().font_weight(FontWeight::SEMIBOLD).child(shown_title(self.live.title())))
                        .map(|d| match self.import_title() {
                            // An imported recording says how its import stands (round 8): going, in the tint.
                            Some((line, busy)) => d.child(div().text_size(px(11.5)).text_color(rgb(if busy { pal().accent } else { pal().faint })).whitespace_nowrap().child(line)),
                            None => d.when_some(started, |d, when| {
                                // The people ticked for it, once some were: "李翔, Maya +2" (round 8).
                                let line = match self.meeting_people_line() {
                                    Some(names) => format!("{when} · {names}"),
                                    None if speakers > 0 => ta!("ipad-meeting-started", when = when, n = speakers),
                                    None => when,
                                };
                                // The meeting's scene after it, which switches (#389).
                                d.child(div().flex().items_center().gap(px(4.)).text_size(px(11.5)).text_color(rgb(pal().faint)).whitespace_nowrap().child(line).when_some(self.ipad_scene_part(), |d, part| d.child("·").child(part)))
                            }),
                        }),
                );
            // Written on with the Pencil, the name opens as a tap opens it and takes what is written.
            if editable {
                let this = cx.entity().downgrade();
                crate::scribble::label(&self.title_input, label, move |window, cx| {
                    let _ = this.update(cx, |this, cx| this.edit_title(window, cx));
                })
            } else {
                label.into_any_element()
            }
        };
        glass(div(), false)
            .occlude()
            .absolute()
            .left(px(f.top_left))
            .top(px(f.top() + 10.0))
            .h(px(CARD_H))
            .flex()
            .items_center()
            .gap(px(4.))
            .pl(px(4.))
            // Over a page, which has its own title, only the way to the list stays.
            .pr(px(if page_open { 4. } else if self.editing_title { 14. } else { 8. }))
            .rounded_full()
            .child(round_button("ipad-sidebar-toggle", "sidebar", false).on_click(cx.listener(|this, _, _, cx| {
                this.ipad_toggle_sidebar();
                cx.notify();
            })))
            // The title opens for renaming; the scene under it is only said (it is chosen before the meeting starts).
            .when(!page_open, |d| d.child(title))
            .child(self.ipad_card_measure())
    }

    /// Notes the meeting card's width as it is laid out, for what floats along the top to keep clear of it.
    fn ipad_card_measure(&self) -> impl IntoElement {
        let card_w = self.ipad.card_w.clone();
        canvas(
            move |b: Bounds<Pixels>, window: &mut Window, _: &mut App| {
                let w = f32::from(b.size.width);
                if (card_w.get() - w).abs() > 0.5 {
                    card_w.set(w);
                    window.refresh();
                }
            },
            |_, (), _: &mut Window, _: &mut App| (),
        )
        .absolute()
        .size_full()
    }

    /// Where a pill `need` wide and `h` high floats along the top of the board, as (top, left, right): in the row
    /// of the bars, centred on the meeting's card, between it and the actions at the top right, when it fits there;
    /// under the bars where it does not (a long meeting name, split view, upright). Never under either bar
    /// (TestFlight 0.36.1, item 1).
    pub(super) fn ipad_top_slot(&self, f: &Frame, need: f32, h: f32) -> (f32, f32, f32) {
        let band = self.ipad_band(f);
        let compact = matches!(f.mode, Mode::Compact { .. });
        let page_open = matches!(self.panel, Panel::Library | Panel::Settings);
        let card_right = if self.ipad.sidebar.is_some() { Some(f.top_left + SIDEBAR_PANEL_W) } else { (!compact).then(|| f.top_left + self.ipad.card_w.get()) };
        let reader_on = self.reader_doc_context().is_some();
        let actions_left = (!compact && !page_open).then(|| f.w - f.margin - Self::ipad_actions_w_for(f, reader_on));
        // On the dock's line; on the board as seen when only that fits in the row of the bars.
        let on_dock = panels::top_row(f.w, band, self.ipad_centre(f), card_right, actions_left, need);
        let seen = panels::top_row(f.w, band, self.ipad_seen_centre(f), card_right, actions_left, need);
        let (left, right, below) = if on_dock.2 && !seen.2 { seen } else { on_dock };
        let top = if below { f.top() + 10.0 + CARD_H + 8.0 } else { f.top() + 10.0 + (CARD_H - h) / 2.0 };
        (top, left, right)
    }

    /// What the status pill says and how wide it is laid, about (its words and its chips): `None` when it says
    /// nothing. Apart from drawing it, so where it ends is known before it is drawn ([`Self::ipad_status_bottom`]).
    fn ipad_status_says(&self, waiting: usize, not_drawn: &[usize]) -> Option<StatusSays> {
        if !self.editable() {
            return None;
        }
        let tidying = self.tidying_text();
        let tidied = self.tidied_by_rule.filter(|_| tidying.is_none());
        let (text, busy): (Option<String>, bool) = match () {
            _ if tidying.is_some() => (tidying.clone(), true),
            _ if tidied.is_some() => (Some(self.tidy_said.text().to_string()), false),
            _ if waiting > 0 && self.preparing.is_some() => (Some(ta!("count-waiting-for-the-model", n = waiting)), true),
            _ if waiting > 0 => (Some(ta!("ipad-model-drawing", model = self.model_name())), true),
            _ if self.needs_model => (Some(t("choose-a-board-model").to_string()), false),
            _ => (self.status.text().map(str::to_string), matches!(self.status, ModelStatus::Starting | ModelStatus::Loading)),
        };
        let missed = not_drawn.last().copied().map(|line| (ta!("not-drawn-count-show", n = not_drawn.len()), line));
        if text.is_none() && missed.is_none() {
            return None;
        }
        let details_open = tidied == Some(true);
        // As wide as it is laid out, about: what it says, and its chips.
        let chip_w = |label: &str| panels::label_w(label, 12.5) + 20.0 + 8.0;
        let mut need = 12.0 + 18.0 + 8.0 + text.as_deref().map_or(0.0, |text| panels::label_w(text, 12.5)) + 14.0;
        if tidying.is_some() {
            need += chip_w(t("cancel"));
        }
        if tidied.is_some() {
            need += chip_w(t("tidy-details")) + 14.0 + 24.0 + 8.0;
        }
        if let Some((label, _)) = &missed {
            need += chip_w(label);
        }
        if details_open {
            need = need.max(360.0);
        }
        Some(StatusSays { text, busy, tidying, tidied, missed, details_open, need })
    }

    /// Where what floats over the board's top ends this frame, the status pill or the zoom chip, as
    /// [`Self::ipad_screen`] lays it, for the welcome to be laid under it: `None` where there is neither.
    pub(super) fn ipad_status_bottom(&self, f: &Frame, page_open: bool, replaying: bool, waiting: usize, not_drawn: &[usize]) -> Option<f32> {
        if page_open || replaying || matches!(f.mode, Mode::Compact { .. }) || self.open_import().is_some() {
            return None;
        }
        if self.ink.borrow().zoomed_in() {
            return Some(self.ipad_top_slot(f, ZOOM_CHIP_NEED, 32.0).0 + 32.0);
        }
        let says = self.ipad_status_says(waiting, not_drawn)?;
        Some(self.ipad_top_slot(f, says.need, 32.0).0 + 32.0 + if says.details_open { 8.0 + TIDIED_DETAILS_H } else { 0.0 })
    }

    /// How the board stands, in a pill at the top: the model drawing, and the lines it could not draw, which
    /// a tap shows in the transcript. Nothing while all is drawn and the model is ready. After a tidy done by rule
    /// alone, the same pill says so, briefly, with the rest behind Details (TestFlight 0.36.1, item 1). With where
    /// its bottom is, for what goes under it.
    fn ipad_status(&self, f: &Frame, waiting: usize, not_drawn: &[usize], cx: &mut Context<Self>) -> Option<(gpui_kit::Div, f32)> {
        let StatusSays { text, busy, tidying, tidied, missed, details_open, need } = self.ipad_status_says(waiting, not_drawn)?;
        let needs_model = self.needs_model;
        let lead = match tidied {
            Some(_) => div().text_color(rgb(pal().accent)).child(icon("ipad/check").size(px(16.))),
            None => div().text_color(rgb(if needs_model { pal().warning } else { pal().accent })).child(icon("ipad/sparkle").size(px(18.))),
        };
        let details_text = self.tidy_said.details();
        let (top, left, right) = self.ipad_top_slot(f, need, 32.0);
        let chip = |id: &'static str| div().id(id).h(px(24.)).flex().items_center().gap(px(4.)).px(px(10.)).rounded_full().bg(soft(1.)).text_color(rgb(pal().text)).cursor_pointer().active(|d| d.bg(soft(2.)));
        let pill = glass(div(), false)
            .id("ipad-status")
            .occlude()
            .h(px(32.))
            .flex()
            .items_center()
            .gap(px(8.))
            .pl(px(12.))
            .pr(px(if missed.is_some() || tidying.is_some() || tidied.is_some() { 6. } else { 14. }))
            .rounded_full()
            .text_size(px(12.5))
            .font_weight(FontWeight::MEDIUM)
            .text_color(rgb(if tidied.is_some() { pal().text } else { pal().muted }))
            .whitespace_nowrap()
            .child(if busy { lead.with_animation("ipad-status-busy", motion::pulse(), |d, t| d.opacity(t)).into_any_element() } else { lead.into_any_element() })
            .when_some(text, |d, text| {
                d.child(div().id("ipad-status-text").when((needs_model || self.status == ModelStatus::Failed) && tidied.is_none(), |d| d.cursor_pointer().on_click(cx.listener(|this, _, _, cx| {
                    this.panel = Panel::Settings;
                    this.settings_tab = SettingsTab::Model;
                    cx.notify();
                }))).child(text))
            })
            .when(tidying.is_some(), |d| d.child(chip("ipad-tidy-cancel").child(t("cancel")).on_click(cx.listener(|this, _, _, cx| this.cancel_tidy(cx)))))
            .when(tidied.is_some(), |d| {
                d.child(
                    chip("ipad-tidied-details")
                        .child(t("tidy-details"))
                        .child(icon(if details_open { "ipad/chevron-up" } else { "ipad/chevron-down" }).size(px(12.)))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.tidied_by_rule = this.tidied_by_rule.map(|open| !open);
                            cx.notify();
                        })),
                )
                .child(
                    chip("ipad-tidied-dismiss").w(px(24.)).px_0().justify_center().child(icon("ipad/x").size(px(12.))).on_click(cx.listener(|this, _, _, cx| {
                        this.tidied_by_rule = None;
                        cx.notify();
                    })),
                )
            })
            .when_some(missed, |d, (label, line)| {
                d.child(chip("ipad-not-drawn").child(label).on_click(cx.listener(move |this, _, _, cx| {
                    this.panel = Panel::Transcript;
                    this.transcript_open = true;
                    this.jumped_line = Some((line, Instant::now()));
                    cx.notify();
                })))
            });
        // The rest of what the tidy has to say, under the pill: up to three lines.
        let details = details_open.then(|| {
            glass(div(), false)
                .id("ipad-tidied-more")
                .occlude()
                .max_w(px(420.))
                .px(px(14.))
                .py(px(9.))
                .rounded(px(16.))
                .text_size(px(12.5))
                .line_height(gpui_kit::relative(1.4))
                .text_color(rgb(pal().text))
                .child(details_text)
        });
        let bottom = top + 32.0 + if details_open { 8.0 + TIDIED_DETAILS_H } else { 0.0 };
        Some((div().absolute().top(px(top)).left(px(left)).right(px(right)).flex().flex_col().items_center().gap(px(8.)).child(pill).children(details), bottom))
    }

    /// Sleek, full-width docked editorial header for Paper Studio document mode on iPad.
    fn ipad_studio_topbar(&self, f: &Frame, listening: bool, cx: &mut Context<Self>) -> Option<gpui_kit::Stateful<gpui_kit::Div>> {
        let (_doc, doc_name, pages, pos) = self.reader_doc_context()?;
        let p = pal();
        let m = crate::reader::PaperMargins {
            left: self.form.saved.paper_margin_left,
            right: self.form.saved.paper_margin_right,
        }
        .clamped();
        let is_split = self.ink.borrow().split_workspace;
        let is_read = !is_split && m.matches(0.15, 0.25);
        let icon_btn = |id: &'static str, name: &str, on: bool| {
            div()
                .id(id)
                .flex_none()
                .size(px(32.))
                .rounded(px(7.))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .map(|d| {
                    if on {
                        d.bg(rgb(p.accent)).text_color(rgb(0xffffff))
                    } else {
                        d.text_color(rgb(p.text)).hover(|d| d.bg(soft(1.)))
                    }
                })
                .child(icon(&format!("ipad/{name}")).size(px(18.)))
        };
        let seg_btn = |id: &'static str, label: &'static str, on: bool| {
            div()
                .id(id)
                .flex_none()
                .h(px(26.))
                .px(px(10.))
                .rounded(px(6.))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .text_size(px(12.5))
                .whitespace_nowrap()
                .map(|d| {
                    if on {
                        d.bg(rgb(p.paper)).text_color(rgb(p.text)).font_weight(FontWeight::SEMIBOLD)
                    } else {
                        d.text_color(rgb(p.muted)).hover(|d| d.text_color(rgb(p.text)))
                    }
                })
                .child(label)
        };
        let prev_page = (pos > 0).then(|| pages[pos - 1]);
        let next_page = pages.get(pos + 1).copied();
        let page_count = pages.len();
        let progress = if page_count > 0 { (pos + 1) as f32 / page_count as f32 } else { 0.0 };
        let (show_title, show_mode_toggle) = studio_topbar_layout((f.w - f.top_left).max(0.0));
        Some(
            div()
                .id("ipad-studio-topbar")
                .occlude()
                .absolute()
                .top_0()
                .left_0()
                .right_0()
                .h(px(f.top() + STUDIO_TOPBAR_H))
                .pt(px(f.top()))
                .pl(px(10.0 + f.top_left))
                .pr(px(10.0))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.))
                .bg(rgb(p.surface))
                .border_b_1()
                .border_color(rgb(p.line))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(4.))
                        .min_w_0()
                        .flex_1()
                        .child(icon_btn("studio-back", "chevron-left", self.ipad.sidebar.is_some()).on_click(cx.listener(|this, _, _, cx| {
                            this.ipad_toggle_sidebar();
                            cx.notify();
                        })))
                        .child(icon_btn("studio-drawer", "sidebar", self.reader.drawer_open).on_click(cx.listener(|this, _, _, cx| {
                            this.reader.drawer_open = !this.reader.drawer_open;
                            cx.notify();
                        })))
                        .when(show_title, |d| {
                            d.child(div().max_w(px(170.)).min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().text_size(px(13.5)).font_weight(FontWeight::MEDIUM).text_color(rgb(p.text)).ml(px(4.)).child(doc_name))
                                .child(rule().mx(px(4.)))
                        })
                        .child(
                            div()
                                .flex_none()
                                .flex()
                                .items_center()
                                .gap(px(2.))
                                .child(
                                    icon_btn("studio-prev-page", "chevron-left", false)
                                        .when(prev_page.is_none(), |d| d.opacity(0.3))
                                        .when(prev_page.is_some(), |d| d.on_click(cx.listener(|this, _, _, cx| { this.reader_flip_by_swipe(-1, cx); }))),
                                )
                                .child({
                                    let this = cx.entity().downgrade();
                                    let pill = div()
                                        .id("studio-page-goto")
                                        .h(px(26.))
                                        .px(px(6.))
                                        .rounded(px(5.))
                                        .flex()
                                        .items_center()
                                        .cursor_pointer()
                                        .font_family(theme::MONO)
                                        .text_size(px(12.))
                                        .whitespace_nowrap()
                                        .map(|d| {
                                            if self.reader.cmd == Some(crate::reader::CmdMode::Goto) {
                                                d.bg(rgb(p.accent)).text_color(rgb(0xffffff))
                                            } else {
                                                d.text_color(rgb(p.muted)).hover(|d| d.bg(soft(1.)).text_color(rgb(p.text)))
                                            }
                                        })
                                        .child(if self.reader.is_bookmarked(pos) {
                                            format!("★ {} / {page_count}", pos + 1)
                                        } else {
                                            format!("{} / {page_count}", pos + 1)
                                        })
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            if this.reader.cmd == Some(crate::reader::CmdMode::Goto) {
                                                this.reader_close_cmd(window, cx);
                                            } else {
                                                this.reader_open_cmd(crate::reader::CmdMode::Goto, window, cx);
                                            }
                                        }));
                                    crate::scribble::label(&self.reader_input, pill, move |window, cx| {
                                        let _ = this.update(cx, |this, cx| {
                                            if this.reader.cmd != Some(crate::reader::CmdMode::Goto) {
                                                this.reader_open_cmd(crate::reader::CmdMode::Goto, window, cx);
                                            }
                                        });
                                    })
                                })
                                .child(
                                    icon_btn("studio-next-page", "chevron-right", false)
                                        .when(next_page.is_none(), |d| d.opacity(0.3))
                                        .when(next_page.is_some(), |d| d.on_click(cx.listener(|this, _, _, cx| { this.reader_flip_by_swipe(1, cx); }))),
                                ),
                        ),
                )
                .child(
                    div()
                        .flex_none()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .when(show_mode_toggle, |d| {
                            d.child(
                                div()
                                    .h(px(30.))
                                    .p(px(2.))
                                    .rounded(px(8.))
                                    .flex()
                                    .items_center()
                                    .bg(soft(0.75))
                                    .child(seg_btn("studio-mode-read", t("reader-layout-read"), is_read).on_click(cx.listener(|this, _, _, cx| this.set_paper_margins(0.15, 0.25, cx))))
                                    .child(seg_btn("studio-mode-split", t("reader-layout-split"), is_split).on_click(cx.listener(|this, _, _, cx| this.set_split_workspace(true, cx)))),
                            )
                        })
                        .child(
                            div()
                                .id("studio-listen")
                                .flex_none()
                                .size(px(32.))
                                .rounded_full()
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .map(|d| if listening { d.bg(rgb(p.recording)).text_color(rgb(0xffffff)) } else { d.bg(soft(0.85)).text_color(rgb(p.text)).hover(|d| d.bg(soft(1.2))) })
                                .child(icon("ipad/mic").size(px(16.)))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    if this.ipad_sound_intro_first() {
                                        cx.notify();
                                    } else {
                                        this.toggle_mic();
                                        cx.notify();
                                    }
                                })),
                        )
                        .when(self.reader.annotate_open && self.editable(), |d| {
                            d.child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(2.))
                                    .child(icon_btn("studio-undo", "undo", false).when(!self.live.can_undo(), |d| d.opacity(0.3)).when(self.live.can_undo(), |d| d.on_click(cx.listener(|this, _, _, cx| this.step(false, cx)))))
                                    .child(icon_btn("studio-redo", "redo", false).when(!self.live.can_redo(), |d| d.opacity(0.3)).when(self.live.can_redo(), |d| d.on_click(cx.listener(|this, _, _, cx| this.step(true, cx))))),
                            )
                        }),
                )
                .child(
                    div()
                        .flex_none()
                        .flex()
                        .items_center()
                        .gap(px(4.))
                        .child(icon_btn("studio-search", "search", self.reader.cmd == Some(crate::reader::CmdMode::Search)).on_click(cx.listener(|this, _, window, cx| {
                            if this.reader.cmd == Some(crate::reader::CmdMode::Search) {
                                this.reader_close_cmd(window, cx);
                            } else {
                                this.reader_open_cmd(crate::reader::CmdMode::Search, window, cx);
                            }
                        })))
                        .child(icon_btn("studio-annotate", "pen", self.reader.annotate_open).on_click(cx.listener(|this, _, _, cx| {
                            this.reader.annotate_open = !this.reader.annotate_open;
                            cx.notify();
                        })))
                        .child(icon_btn("studio-margins", "sliders", self.reader.margins_open).on_click(cx.listener(|this, _, _, cx| {
                            this.reader_toggle_margins(cx);
                        })))
                        .child(icon_btn("studio-share", "live", self.panel == Panel::Share || self.sharing.is_some()).on_click(cx.listener(|this, _, _, cx| this.toggle_panel(Panel::Share, cx))))
                        .child(icon_btn("studio-present", "airplay", self.presenter.on).on_click(cx.listener(|this, _, window, cx| this.enter_presenter(window, cx))))
                        .child(icon_btn("studio-export", "save", matches!(self.panel, Panel::Export | Panel::Diagnostics)).on_click(cx.listener(|this, _, _, cx| this.toggle_panel(Panel::Export, cx))))
                        .child(rule().mx(px(2.)))
                        .child(icon_btn("studio-transcript", "transcript", self.side_shown()).on_click(cx.listener(|this, _, _, cx| this.toggle_side(cx)))),
                )
                .when(page_count > 1, |d| {
                    d.child(
                        div()
                            .absolute()
                            .bottom_0()
                            .left_0()
                            .h(px(2.))
                            .w(gpui_kit::relative(progress))
                            .bg(rgb(p.accent))
                            .opacity(0.65),
                    )
                }),
        )
    }

    /// What is done with the whole meeting, at the top right: replay, share live, export, and the transcript.
    fn ipad_actions(&self, f: &Frame, cx: &mut Context<Self>) -> gpui_kit::Div {
        let replaying = self.replay.is_some();
        let can_replay = self.live.can_replay();
        glass(div(), false)
            .occlude()
            .absolute()
            .right(px(f.margin))
            .top(px(f.top() + 14.0))
            .h(px(TARGET))
            .flex()
            .items_center()
            .gap(px(panels::ACTIONS_GAP))
            .px(px(panels::ACTIONS_PAD))
            .rounded_full()
            .child(
                round_button("ipad-replay", "replay", replaying)
                    .when(!can_replay && !replaying, |d| d.opacity(0.35))
                    .when(can_replay || replaying, |d| {
                        d.on_click(cx.listener(|this, _, window, cx| {
                            if this.replay.is_some() {
                                this.exit_replay(cx);
                            } else {
                                this.start_replay(window, cx);
                            }
                        }))
                    }),
            )
            .child(round_button("ipad-share", "live", self.panel == Panel::Share || self.sharing.is_some()).on_click(cx.listener(|this, _, _, cx| this.toggle_panel(Panel::Share, cx))))
            .child(round_button("ipad-present", "airplay", false).on_click(cx.listener(|this, _, window, cx| this.enter_presenter(window, cx))))
            // The board over other apps, in the system's floating window.
            .when(cfg!(target_os = "ios"), |d| d.child(round_button("ipad-float", "pip", self.floating()).on_click(cx.listener(|this, _, _, cx| this.float_pressed(cx)))))
            .child(round_button("ipad-export", "save", matches!(self.panel, Panel::Export | Panel::Diagnostics)).on_click(cx.listener(|this, _, _, cx| this.toggle_panel(Panel::Export, cx))))
            .when(self.reader_doc_context().is_some(), |d| {
                d.child(rule().mx(px(4.)))
                    .child(round_button("ipad-reader-drawer", "sidebar", self.reader.drawer_open).on_click(cx.listener(|this, _, _, cx| {
                        this.reader.drawer_open = !this.reader.drawer_open;
                        cx.notify();
                    })))
                    .child(round_button("ipad-reader-margins", "sliders", self.reader.margins_open).on_click(cx.listener(|this, _, _, cx| {
                        this.reader.margins_open = !this.reader.margins_open;
                        cx.notify();
                    })))
            })
            .when(matches!(f.mode, Mode::Wide | Mode::Upright), |d| {
                d.child(rule().mx(px(4.)))
                    .child(round_button("ipad-transcript", "transcript", false).when(self.side_shown(), |d| d.bg(soft(1.2))).on_click(cx.listener(|this, _, _, cx| this.toggle_side(cx))))
            })
    }

    /// Listening to the iPad's own sound begins with the system asking what to share: the first time this run, a
    /// card says first what to choose there, and listening starts from its Continue.
    pub(super) fn ipad_sound_intro_first(&mut self) -> bool {
        let wanted = cfg!(target_os = "ios") && !self.pipeline.listening() && self.sources().listen.computer() && !self.ipad.sound_intro_read;
        self.ipad.sound_intro = wanted;
        wanted
    }

    fn ipad_sound_intro_card(&self, bottom: f32, (left, right): (f32, f32), cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.ipad.sound_intro {
            return None;
        }
        let p = pal();
        let button = |id: &'static str, text: &'static str, main: bool| {
            div()
                .id(id)
                .h(px(36.))
                .px(px(16.))
                .rounded_full()
                .flex()
                .items_center()
                .cursor_pointer()
                .font_weight(FontWeight::SEMIBOLD)
                .map(|d| if main { d.bg(rgb(p.text)).text_color(rgb(p.paper)) } else { d.bg(soft(1.)).text_color(rgb(p.text)) })
                .child(text)
        };
        Some(
            div()
                .absolute()
                .left(px(left))
                .right(px(right))
                .bottom(px(bottom))
                .flex()
                .justify_center()
                .child(
                    glass(div(), true)
                        .id("ipad-sound-intro")
                        .occlude()
                        .max_w(px(420.))
                        .p(px(14.))
                        .rounded(px(18.))
                        .flex()
                        .flex_col()
                        .gap(px(10.))
                        .text_size(px(14.))
                        .line_height(gpui_kit::relative(1.45))
                        .child(t("ipad-sound-intro"))
                        .child(
                            div()
                                .flex()
                                .justify_end()
                                .gap(px(8.))
                                .child(button("ipad-sound-intro-cancel", t("cancel"), false).on_click(cx.listener(|this, _, _, cx| {
                                    this.ipad.sound_intro = false;
                                    cx.notify();
                                })))
                                .child(button("ipad-sound-intro-go", t("ipad-sound-intro-continue"), true).on_click(cx.listener(|this, _, _, cx| {
                                    this.ipad.sound_intro = false;
                                    this.ipad.sound_intro_read = true;
                                    if !this.pipeline.listening() {
                                        this.toggle_mic();
                                    }
                                    cx.notify();
                                }))),
                        ),
                )
                .into_any_element(),
        )
    }

    /// The listening capsule: red with its level and how long it has listened, or ink asking to start. Its
    /// words rise into place as it changes; below 700 pt it keeps only the meter and the time.
    fn ipad_capsule(&self, big: bool, label: bool, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let listening = self.pipeline.listening();
        let recorded = self.recorded();
        let p = pal();
        let ink = if listening { 0xff_ff_ff } else { p.on_button };
        let level = self.ipad.level;
        let now = self.listening_since.map_or(0.0, |s| s.elapsed().as_secs_f32());
        if listening && level > 0.02 {
            window.request_animation_frame();
        }
        let (height, stop, text) = if big { (56., 38., 17.) } else { (48., 30., 15.) };
        let face = div()
            .flex()
            .items_center()
            .gap(px(10.))
            .when(label, |d| d.child(if self.paused { t("widget-paused") } else if listening { t("listening") } else { t("start-listening") }))
            .when(listening, |d| {
                // Six bars that breathe with the voice, each at its own pace, so the meter never ticks in step.
                d.child(div().flex().items_center().gap(px(2.5)).h(px(if big { 22. } else { 18. })).children((0..6).map(|i| {
                    let sway = 0.55 + 0.45 * ((now * (5.1 + i as f32 * 0.9)) + i as f32 * 1.7).sin().abs();
                    let h = 4.0 + level * (if big { 18.0 } else { 14.0 }) * sway;
                    div().w(px(3.)).h(px(h.min(if big { 22. } else { 18. }))).rounded(px(2.)).bg(rgb(0xff_ff_ff))
                })))
            })
            .when(listening || !recorded.is_zero(), |d| d.child(div().font_family(theme::MONO).text_size(px(if big { 15. } else { 13. })).font_weight(FontWeight::MEDIUM).child(clock(recorded.as_secs_f64() * 1000.0))));
        let capsule = div()
            .id("ipad-listen")
            .flex_none()
            .h(px(height))
            .flex()
            .items_center()
            .gap(px(10.))
            .pl(px(8.))
            .pr(px(if label || listening { 16. } else { 8. }))
            .rounded_full()
            .text_color(rgb(ink))
            .text_size(px(text))
            .font_weight(FontWeight::SEMIBOLD)
            .whitespace_nowrap()
            .cursor_pointer()
            .child(
                div()
                    .flex_none()
                    .size(px(stop))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .bg(alpha(0xff_ff_ff, 0.22))
                    .child(div().size(px(10.)).map(|d| if listening { d.rounded(px(2.)).bg(rgb(0xff_ff_ff)) } else { d.rounded_full().bg(rgb(p.recording)) })),
            )
            .child(arrive(gpui_kit::ElementId::Name(format!("ipad-listen-face-{listening}").into()), face, 0., 8., 0.))
            .on_click(cx.listener(|this, _, _, cx| {
                if !listen_press_counts(this.pipeline.listening(), this.ipad.shown_at.map(|at| at.elapsed())) {
                    return;
                }
                // Paused from the Lock Screen, a press goes on listening; starting with the iPad's sound, what it needs
                // is said first.
                if !this.paused && this.ipad_sound_intro_first() {
                    cx.notify();
                    return;
                }
                this.press_listen();
                cx.notify();
            }))
            // Ink glides to red as listening starts, and back.
            .with_spring("ipad-listen-fill", SpringAnimation::new(motion::SETTLE).to(listening), move |d, v| d.bg(motion::mix(p.button, p.recording, v.0.clamp(0., 1.))));
        if listening {
            return capsule.into_any_element();
        }
        // Who is in the meeting is asked when it starts (the new meeting's dialog), so the capsule stands alone.
        capsule.into_any_element()
    }

    /// The dock in reach of a thumb: listening, undo, redo and tidy, and the boards. Upright it rides the
    /// transcript sheet's top edge; a replay takes it over for its own controls.
    fn ipad_dock(&self, f: &Frame, replay_bar: Option<AnyElement>, fading: bool, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let upright = f.mode == Mode::Upright;
        // Along the bottom, centred in what a side sheet leaves of the screen (round 9b).
        let centre = self.ipad_dock_rect(f).centre().0;
        let screen_w = f.w;
        let place = |d: AnyElement| -> AnyElement {
            div()
                .absolute()
                .bottom(px(f.dock_bottom()))
                .flex()
                .justify_center()
                .child(arrive("ipad-dock-in", div().child(d), 0., 24., 0.08))
                .with_spring("ipad-dock-centre", spring(MOVE, centre, false), move |d, cx| {
                    let half = cx.min(screen_w - cx).max(0.0);
                    d.left(px(cx - half)).w(px(2.0 * half))
                })
                .into_any_element()
        };
        if let Some(bar) = replay_bar {
            // An import's bar carries its speeds too.
            let importing = self.open_import().is_some();
            let w = if importing { 700. } else { 620. };
            return place(glass(div(), false).occlude().w(px(w)).max_w(gpui_kit::relative(0.94)).h(px(DOCK_H)).flex().items_center().map(|d| if importing { d.pl(px(8.)).pr(px(10.)) } else { d.px(px(12.)) }).rounded(px(30.)).child(bar).into_any_element());
        }
        let editable = self.editable();
        let (page, pages) = (self.live.page(), self.live.pages());
        let capsule = editable.then(|| self.ipad_capsule(false, true, window, cx));
        let dim = |d: gpui_kit::Stateful<gpui_kit::Div>, off: bool| d.when(off, |d| d.opacity(0.35));
        let rest = div()
            .flex()
            .items_center()
            .gap(px(2.))
            .when(editable, |d| {
                let (undo, redo) = (self.live.can_undo(), self.live.can_redo());
                d.child(dim(round_button("ipad-undo", "undo", false), !undo).when(undo, |d| d.on_click(cx.listener(|this, _, _, cx| this.step(false, cx)))))
                    .when(!upright, |d| d.child(dim(round_button("ipad-redo", "redo", false), !redo).when(redo, |d| d.on_click(cx.listener(|this, _, _, cx| this.step(true, cx))))))
                    .child(round_button("ipad-tidy", "tidy", false).on_click(cx.listener(|this, _, _, cx| this.tidy(cx))))
                    .child(rule().mx(px(if upright { 6. } else { 8. })))
            })
            .child(dim(round_button("ipad-previous", "chevron-left", false), page == 0).when(page > 0, |d| d.on_click(cx.listener(move |this, _, _, cx| this.go_to_page(page - 1, cx)))))
            .child(div().px(px(2.)).font_family(theme::MONO).text_size(px(14.)).whitespace_nowrap().child(format!("{} / {pages}", page + 1)))
            .child(dim(round_button("ipad-next", "chevron-right", false), page + 1 >= pages).when(page + 1 < pages, |d| d.on_click(cx.listener(move |this, _, _, cx| this.go_to_page(page + 1, cx)))))
            .when(editable, |d| d.child(round_button("ipad-new-board", "plus", false).on_click(cx.listener(|this, _, _, cx| this.new_board(cx)))));
        if let Mode::Compact { label, circle } = f.mode {
            return self.ipad_compact_bar(f, capsule.is_some().then(|| self.ipad_capsule(false, label, window, cx)), circle, cx);
        }
        // The glass and the buttons step back while listening goes on untouched; the capsule stays.
        let faded = |id: &'static str, el: gpui_kit::Div| {
            el.with_spring(id, SpringAnimation::new(DIM).to(fading).playback(if fading { SpringPlayback::Running } else { SpringPlayback::Completed }), |d, v| d.opacity(1. - (1. - FADED) * v.0.clamp(0., 1.)))
        };
        let height = if upright { 64. } else { DOCK_H };
        // Its width, as laid out, for the pen rail to keep clear of.
        let dock_w = self.ipad.rail.dock_w.clone();
        let measure = canvas(
            move |b: Bounds<Pixels>, window: &mut Window, _: &mut App| {
                let w = f32::from(b.size.width);
                if (dock_w.get() - w).abs() > 0.5 {
                    dock_w.set(w);
                    window.refresh();
                }
            },
            |_, (), _: &mut Window, _: &mut App| (),
        )
        .absolute()
        .size_full();
        place(
            div()
                .occlude()
                .relative()
                .h(px(height))
                .flex()
                .items_center()
                .px(px(8.))
                .child(measure)
                .child(div().absolute().top_0().bottom_0().left_0().right_0().child(faded("ipad-fade-dock-glass", glass(div(), false).size_full().rounded(px(height / 2.0)))))
                .when_some(capsule, |d, capsule| d.child(div().relative().child(capsule)).child(div().relative().child(faded("ipad-fade-dock-rule", rule().ml(px(10.)).mr(px(8.))))))
                .child(div().relative().child(faded("ipad-fade-dock", rest)))
                .into_any_element(),
        )
    }

    /// A narrow window's own bars: the meeting along the top with the transcript and ⋯; the newest line and
    /// listening, circle, undo and the boards along the bottom. What has no room goes into ⋯, in the order the
    /// desktop's dock gives way.
    fn ipad_compact_nav(&self, f: &Frame, cx: &mut Context<Self>) -> gpui_kit::Div {
        let circle_in_bar = matches!(f.mode, Mode::Compact { circle: true, .. });
        // What has no room in the bars, as the iPad's own floating menu.
        let mut rows = vec![];
        if !circle_in_bar {
            rows.push(super::ipad_dialogs::MenuRow::new(t("circle"), |w, _, cx| {
                w.rail_take(super::ipad_rail::Tool::Lasso);
                cx.notify();
            }).glyph("ipad/lasso"));
        }
        rows.push(super::ipad_dialogs::MenuRow::new(t("mark"), |w, _, cx| {
            let mut ink = w.ink.borrow_mut();
            ink.put_tools_down();
            drop(ink);
            w.rail_take(super::ipad_rail::Tool::Pen);
            cx.notify();
        }).glyph("ipad/pen"));
        rows.push(super::ipad_dialogs::MenuRow::new(t("crop"), |w, _, cx| {
            w.rail_take(super::ipad_rail::Tool::Crop);
            cx.notify();
        }).glyph("ipad/crop"));
        rows.push(super::ipad_dialogs::MenuRow::new(t("tidy-the-layout"), |w, _, cx| w.tidy(cx)).glyph("ipad/tidy"));
        rows.push(super::ipad_dialogs::MenuRow::new(t("export"), |w, _, cx| w.toggle_panel(Panel::Export, cx)).glyph("ipad/save").apart());
        rows.push(super::ipad_dialogs::MenuRow::new(t("share"), |w, _, cx| w.toggle_panel(Panel::Share, cx)).glyph("ipad/live"));
        rows.push(super::ipad_dialogs::MenuRow::new(t("ipad-present"), |w, window, cx| w.enter_presenter(window, cx)).glyph("ipad/airplay"));
        if cfg!(target_os = "ios") {
            rows.push(super::ipad_dialogs::MenuRow::new(t("ipad-float"), |w, _, cx| w.float_pressed(cx)).glyph("ipad/pip"));
        }
        rows.push(super::ipad_dialogs::MenuRow::new(t("diag-export-menu"), |w, _, cx| w.toggle_panel(Panel::Diagnostics, cx)).glyph("ipad/info").apart());
        let more = self.ipad_menu("ipad-more", round_button("ipad-more", "more", false), rows, false, cx);
        glass(div(), false)
            .occlude()
            .absolute()
            .top(px(f.top()))
            .left_0()
            .right_0()
            .h(px(60.))
            .flex()
            .items_center()
            .gap(px(4.))
            .pt(px(6.))
            .pl(px(8.0 + f.top_left - f.margin))
            .pr(px(8.))
            .rounded_b(px(0.))
            .child(round_button("ipad-sidebar-toggle", "sidebar", false).on_click(cx.listener(|this, _, _, cx| {
                this.ipad_toggle_sidebar();
                cx.notify();
            })))
            .child(div().flex_1().min_w_0().pl_1().overflow_hidden().whitespace_nowrap().text_ellipsis().text_title().font_weight(FontWeight::SEMIBOLD).child(shown_title(self.live.title())))
            .child(round_button("ipad-transcript", "transcript", self.side_shown()).on_click(cx.listener(|this, _, _, cx| this.toggle_side(cx))))
            .child(more)
    }

    fn ipad_compact_bar(&self, f: &Frame, capsule: Option<AnyElement>, circle: bool, cx: &mut Context<Self>) -> AnyElement {
        let circling = self.ink.borrow().circling;
        let (page, pages) = (self.live.page(), self.live.pages());
        let undo = self.live.can_undo();
        let speakers = self.live.speakers();
        // The newest line, above the bar, when the transcript is away.
        // Put away for now while the circle card needs the room on a short screen.
        let newest = (!self.side_shown() && !self.last_line_hidden(f)).then(|| {
            self.draft.as_ref().map(|d| (self.speaker.clone(), d.text.clone(), true)).or_else(|| {
                self.live.lines.iter().rev().find(|l| !l["manual"].as_bool().unwrap_or(false) && !alcyo_meetings::is_gone(l)).map(|l| (l["speaker"].as_str().filter(|s| !s.is_empty()).map(str::to_string), l["text"].as_str().unwrap_or_default().to_string(), false))
            })
        });
        div()
            .absolute()
            .left_0()
            .right_0()
            .bottom_0()
            .flex()
            .flex_col()
            .when_some(newest.flatten(), |d, (who_, text, now)| {
                d.child(
                    div()
                        .id("ipad-compact-last")
                        .occlude()
                        .mx(px(12.))
                        .mb(px(10.))
                        .px(px(12.))
                        .py(px(10.))
                        .rounded(px(16.))
                        .bg(rgb(pal().chrome))
                        .border_1()
                        .border_color(rgb(pal().line))
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_side(cx)))
                        .when_some(who_.clone(), |d, name| {
                            d.child(div().flex().items_center().gap(px(8.)).text_size(px(12.5)).font_weight(FontWeight::SEMIBOLD).child(who(&speakers, &name, 24., true)).child(name).when(now, |d| d.child(div().font_weight(FontWeight::NORMAL).text_color(rgb(pal().recording)).child(t("now")))))
                        })
                        .child(div().pl(px(if who_.is_some() { 32. } else { 0. })).text_size(px(14.)).text_color(rgb(pal().muted)).overflow_hidden().whitespace_nowrap().text_ellipsis().child(if now { format!("{text}▍") } else { text })),
                )
            })
            .child(
                div()
                    .occlude()
                    .h(px(68.0 + (f.dock_bottom() - 16.0).max(0.0)))
                    .pb(px((f.dock_bottom() - 16.0).max(0.0)))
                    .flex()
                    .items_center()
                    .gap(px(2.))
                    .px(px(10.))
                    .border_t_1()
                    .border_color(rgb(pal().line))
                    .bg(rgb(pal().chrome))
                    .when_some(capsule, |d, c| d.child(c))
                    .child(div().flex_1())
                    .when(circle, |d| {
                        d.child(round_button("ipad-circle", "circle", circling).on_click(cx.listener(move |this, _, _, cx| {
                            this.rail_take(if circling { super::ipad_rail::Tool::Hand } else { super::ipad_rail::Tool::Lasso });
                            cx.notify();
                        })))
                    })
                    .child(round_button("ipad-undo", "undo", false).when(!undo, |d| d.opacity(0.35)).when(undo, |d| d.on_click(cx.listener(|this, _, _, cx| this.step(false, cx)))))
                    .child(rule().mx(px(4.)))
                    .child(round_button("ipad-previous", "chevron-left", false).when(page == 0, |d| d.opacity(0.35)).when(page > 0, |d| d.on_click(cx.listener(move |this, _, _, cx| this.go_to_page(page - 1, cx)))))
                    .child(div().font_family(theme::MONO).text_size(px(13.)).child(format!("{}/{pages}", page + 1)))
                    .child(round_button("ipad-next", "chevron-right", false).when(page + 1 >= pages, |d| d.opacity(0.35)).when(page + 1 < pages, |d| d.on_click(cx.listener(move |this, _, _, cx| this.go_to_page(page + 1, cx))))),
            )
            .into_any_element()
    }
}

/// What the circles took in, tinted in the accent one after another, and the circles themselves dashed in it,
/// the newest closing its gap with a short settle. Drawn over the board's ink on the iPad.
pub(super) fn paint_circles(ink: &Ink, origin: Point<Pixels>, k: f32, window: &mut Window) {
    let accent = pal().accent;
    let since = ink.closed_at.map_or(10.0, |t| t.elapsed().as_secs_f32());
    let mut moving = false;
    for (i, id) in ink.pointed.iter().enumerate() {
        let Some(t) = ink.target_of(id) else { continue };
        let p = ((since - 0.06 - i as f32 * 0.05) / 0.16).clamp(0., 1.);
        moving |= p < 1.0;
        let ease = 1. - (1. - p).powi(3);
        let pad = 8.0 * k.min(1.0);
        let area = Bounds::new(origin + point(px(t.x as f32 * k - pad), px(t.y as f32 * k - pad)), size(px(t.w as f32 * k + 2. * pad), px(t.h as f32 * k + 2. * pad)));
        window.paint_quad(gpui_kit::fill(area, alpha(accent, 0.09 * ease)).corner_radii(px(10.)));
    }
    let at = |p: &[f32; 2]| origin + point(px(p[0] * k), px(p[1] * k));
    let last = ink.loops.len().saturating_sub(1);
    let mut pb = PathBuilder::stroke(px(1.6));
    for (n, shape) in ink.loops.iter().enumerate() {
        let mut points: Vec<Point<Pixels>> = shape.iter().map(at).collect();
        // The gap between where the Pencil lifted and where it began closes, quickly, after it lifts.
        if let (Some(first), Some(end)) = (points.first().copied(), points.last().copied()) {
            let p = if n == last { (since / 0.16).clamp(0., 1.) } else { 1.0 };
            moving |= p < 1.0;
            let e = 1. - (1. - p).powi(3);
            points.push(end + (first - end) * e);
        }
        dashes(&mut pb, &points);
    }
    if let Some(shape) = ink.drawing.as_ref() {
        dashes(&mut pb, &shape.iter().map(at).collect::<Vec<_>>());
    }
    if let Ok(path) = pb.build() {
        window.paint_path(path, Background::from(alpha(accent, 0.95)));
    }
    if moving {
        window.request_animation_frame();
    }
}

/// A dashed line along `points`: dashes of 6 pt with gaps of 4.5, as UIKit draws a lasso.
fn dashes(pb: &mut PathBuilder, points: &[Point<Pixels>]) {
    const ON: f32 = 6.0;
    const OFF: f32 = 4.5;
    let mut phase = 0.0_f32;
    for pair in points.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let (dx, dy) = (f32::from(b.x - a.x), f32::from(b.y - a.y));
        let len = dx.hypot(dy);
        let mut s = 0.0;
        while s < len {
            let in_dash = phase < ON;
            let left = if in_dash { ON - phase } else { ON + OFF - phase };
            let step = left.min(len - s);
            if in_dash {
                let p0 = a + point(px(dx * s / len), px(dy * s / len));
                let p1 = a + point(px(dx * (s + step) / len), px(dy * (s + step) / len));
                pb.move_to(p0);
                pb.line_to(p1);
            }
            s += step;
            phase = (phase + step) % (ON + OFF);
        }
    }
}

/// Returns `(show_title, show_mode_toggle)` for the iPad Paper Studio top bar given available width.
pub(super) fn studio_topbar_layout(avail_w: f32) -> (bool, bool) {
    (avail_w >= 960.0, avail_w >= 700.0)
}

#[cfg(test)]
mod tests {
    use super::{alert_room, compact_bottom, holds_words, keyboard_covers, keyboard_settling, keyboard_shown, lines_say, pages_said, says, sheet_detents, sheet_rest, studio_topbar_layout, welcome_band, welcome_clear_of, words_found, AlertRoom, WelcomeBand, COMPACT_BOARD_LEAST, DETENTS, KEYBOARD_SETTLES, LISTEN_SETTLE, listen_press_counts, WELCOME_DROP_FROM, WELCOME_KEYS_FROM};
    use std::time::Duration;

    /// The iPad mini across (1133 x 744, the home indicator 20 deep): the keyboard up, as told and as guided; put away
    /// with 185 still told (the panel's foot was left at 549 rather than 734), none; going away, the guide already
    /// down, none; floating, none; a window shorter than the keyboard told, what the guide has. Without the guide, as
    /// told, as before.
    #[test]
    fn the_keyboard_is_what_the_guide_has_of_it() {
        assert_eq!(keyboard_shown(428.0, Some(428.0), 20.0), 428.0, "up");
        assert_eq!(keyboard_shown(185.0, Some(20.0), 20.0), 0.0, "put away, a frame left over");
        assert_eq!(keyboard_shown(0.0, Some(428.0), 20.0), 0.0, "told it went, the guide still moving");
        assert_eq!(keyboard_shown(260.0, Some(20.0), 20.0), 0.0, "floating");
        assert_eq!(keyboard_shown(428.0, Some(300.0), 20.0), 300.0, "only so much of the window under it");
        assert_eq!(keyboard_shown(185.0, Some(0.0), 0.0), 0.0, "no home indicator");
        assert_eq!(keyboard_shown(185.0, None, 20.0), 185.0);
        assert_eq!(744.0 - keyboard_shown(185.0, Some(20.0), 20.0) - 10.0, 734.0, "the panel back at its foot");
    }

    /// The iPad mini across as iPadOS 26.5 tells it, and shown again. Put away by its hide key, the field still
    /// first responder, the keyboard gone below the screen (y = 744): GPUI is told it was dismissed, the field lets
    /// go, and the frames that followed (185 told, the guide at 71) never come, so the keyboard covers nothing. A tap
    /// on the field brings it back, as before. Hidden by the app, or for another app, or undocked to float, GPUI is
    /// not told.
    #[test]
    fn a_keyboard_put_away_lets_the_field_go_and_comes_back_on_a_tap() {
        use crate::platform::keyboard_put_away;
        assert_eq!(keyboard_shown(428.0, Some(428.0), 20.0), 428.0, "up");
        assert!(keyboard_put_away(true, true, 744.0, 744.0), "put away by its hide key");
        assert_eq!(keyboard_shown(0.0, Some(20.0), 20.0), 0.0, "the field let go: nothing left");
        assert_eq!(keyboard_shown(185.0, Some(71.0), 20.0), 71.0, "what was left before, when it was not let go");
        assert!(!keyboard_put_away(true, false, 744.0, 744.0), "hidden by the app: already let go");
        assert_eq!(keyboard_shown(428.0, Some(428.0), 20.0), 428.0, "shown again on a tap");
        assert!(!keyboard_put_away(false, true, 744.0, 744.0), "hidden for another app or the background");
        assert!(!keyboard_put_away(true, true, 300.0, 744.0), "undocked to float over the view");
        assert!(keyboard_put_away(true, true, 1032.0, 1032.0) && keyboard_put_away(true, true, 1100.0, 1032.0), "the 13-inch, or a window shorter than the screen");
    }

    /// iPadOS 26.5 on the iPad mini across: put away by its hide key, the keyboard brings nothing back on a tap, so a
    /// stand-in waits on the field. While it does, the frames UIKit leaves (185 told, the guide at 71) cover nothing and
    /// the panel is back at its foot. The keyboard the tap asks for, most as high as the one put away and touched for,
    /// hands the keys back to GPUI; the frame left over does not, nor does a keyboard nobody tapped for, which ends it.
    /// Only the keyboard spread out along the screen's foot is waited for once put away: not the frames left over, a
    /// hardware keyboard's bar or a floating keyboard.
    #[test]
    fn a_keyboard_put_away_waits_for_the_tap_that_brings_it_back() {
        use crate::platform::{keyboard_put_away, keyboard_spread_out, keyboard_standby_shown, StandbyShown};
        assert!(keyboard_put_away(true, true, 744.0, 744.0), "put away by its hide key");
        assert!(keyboard_spread_out(1133.0, 428.0, 1133.0), "the keyboard put away, across");
        assert!(keyboard_spread_out(744.0, 264.0, 744.0), "a shorter one, upright");
        assert!(keyboard_spread_out(1376.0, 470.0, 1376.0), "the 13-inch");
        assert!(!keyboard_spread_out(1133.0, 185.0, 1133.0), "the frame left over");
        assert!(!keyboard_spread_out(1133.0, 71.0, 1133.0), "the guide's, or a hardware keyboard's bar");
        assert!(!keyboard_spread_out(320.0, 260.0, 1133.0), "floating");
        assert!(!keyboard_spread_out(0.0, 0.0, 0.0), "no screen");
        assert_eq!(keyboard_covers(true, 185.0, Some(71.0), 20.0), 0.0, "waiting: nothing left over");
        assert_eq!(keyboard_covers(true, 185.0, Some(20.0), 20.0), 0.0);
        assert_eq!(744.0 - keyboard_covers(true, 185.0, Some(71.0), 20.0) - 10.0, 734.0, "the panel back at its foot");
        assert_eq!(keyboard_standby_shown(false, 185.0, 428.0), StandbyShown::Wait, "the frame left over, untouched");
        assert_eq!(keyboard_standby_shown(true, 185.0, 428.0), StandbyShown::Wait, "the frame left over, touched");
        assert_eq!(keyboard_standby_shown(true, 428.0, 428.0), StandbyShown::HandBack, "the keyboard the tap asked for");
        assert_eq!(keyboard_standby_shown(true, 360.0, 428.0), StandbyShown::HandBack, "with its bar hidden, say");
        assert_eq!(keyboard_standby_shown(false, 428.0, 428.0), StandbyShown::End, "a keyboard nobody tapped for");
        assert_eq!(keyboard_standby_shown(true, 428.0, 0.0), StandbyShown::Wait, "nothing known of the one put away");
        assert_eq!(keyboard_covers(false, 428.0, Some(428.0), 20.0), 428.0, "handed back: shown again");
        assert_eq!(keyboard_covers(false, 185.0, Some(71.0), 20.0), keyboard_shown(185.0, Some(71.0), 20.0), "not waiting: as before");
    }

    /// The window is drawn again while the keyboard changes and for a moment after, then no more.
    #[test]
    fn the_keyboard_is_watched_until_it_settles() {
        let start = std::time::Instant::now();
        assert!(keyboard_settling(428.0, Some(428.0), start));
        assert!(keyboard_settling(428.0, Some(428.0), start + KEYBOARD_SETTLES / 2));
        assert!(!keyboard_settling(428.0, Some(428.0), start + KEYBOARD_SETTLES), "settled");
        let later = start + KEYBOARD_SETTLES * 3;
        assert!(keyboard_settling(185.0, Some(428.0), later), "told");
        assert!(keyboard_settling(185.0, Some(20.0), later + Duration::from_millis(16)), "guided");
        assert!(keyboard_settling(185.0, Some(20.0), later + Duration::from_millis(16) + KEYBOARD_SETTLES / 2));
        assert!(!keyboard_settling(185.0, Some(20.0), later + Duration::from_millis(16) + KEYBOARD_SETTLES));
    }

    /// A transcript card floating low on the board is kept clear of: above it while that leaves room, else beside it.
    #[test]
    fn the_welcome_keeps_clear_of_a_transcript_card_floating_low_on_the_board() {
        use super::rail::Rect;
        let place = [80.0, 114.0, 80.0, 110.0];
        // 744 x 1133 upright, the transcript card out at the bottom right (padtouch21b-portraitwait.png): above it.
        let card = Rect::new(427.0, 632.0, 298.0, 396.0);
        let [l, t, r, b] = welcome_clear_of(744.0, 1133.0, place, Some(card));
        assert_eq!((l, t, r), (80.0, 114.0, 80.0));
        assert!(1133.0 - b <= card.y, "its foot is over the card's top: {b}");
        assert!(1133.0 - t - b >= super::WELCOME_ABOVE_LEAST);
        // Moved off the band, or none: as it was.
        assert_eq!(welcome_clear_of(744.0, 1133.0, place, Some(Rect::new(700.0, 900.0, 40.0, 40.0))), place);
        assert_eq!(welcome_clear_of(744.0, 1133.0, place, None), place);
        // Tall on a short board: too little above, so beside it, on the side away from it.
        let tall = Rect::new(560.0, 300.0, 420.0, 400.0);
        let [l, _, r, b] = welcome_clear_of(1000.0, 744.0, place, Some(tall));
        assert_eq!((l, b), (80.0, 110.0));
        assert!(1000.0 - r <= tall.x, "its right edge is left of the card: {r}");
        let on_left = Rect::new(20.0, 300.0, 420.0, 400.0);
        let [l, ..] = welcome_clear_of(1000.0, 744.0, place, Some(on_left));
        assert!(l >= on_left.right());
    }

    /// The empty board's welcome keeps below the bars and the status pill and above the dock or the transcript's sheet,
    /// never with less than no room; it leaves out the shortcuts first, then the line about dropping a file.
    #[test]
    fn the_welcome_is_laid_between_what_floats_over_the_board() {
        let band = welcome_band(744.0, 114.0, 110.0, Some(80.0));
        assert_eq!((band.top, band.bottom), (114.0, 110.0));
        let below = welcome_band(744.0, 114.0, 110.0, Some(140.0));
        assert_eq!(below.top, 148.0);
        for (h, top, bottom, status) in [(744.0, 114.0, 110.0, None), (360.0, 100.0, 300.0, Some(120.0)), (667.0, 100.0, 400.0, None), (100.0, 150.0, 80.0, None)] {
            let band = welcome_band(h, top, bottom, status);
            assert!(band.top >= top.min(h) && band.top + band.bottom <= h && band.bottom >= 0.0, "{h}: {band:?}");
            let room = h - band.top - band.bottom;
            assert_eq!((band.keys, band.drop), (room >= WELCOME_KEYS_FROM, room >= WELCOME_DROP_FROM), "{h}: {band:?}");
        }
        assert!(WELCOME_KEYS_FROM > WELCOME_DROP_FROM);
        let tall = welcome_band(1133.0, 114.0, 110.0, None);
        assert_eq!(tall, WelcomeBand { top: 114.0, bottom: 110.0, keys: true, drop: true });
        let short = welcome_band(360.0, 100.0, 120.0, None);
        assert!(!short.keys && !short.drop);
    }

    /// A narrow split (642 × 834, 1d123f1): with the transcript out at its middle height (45% of the window), the board
    /// is fitted above the sheet, not behind it, so a short board's second line is not covered; put away, the room is
    /// as before. Pulled up all the way, or with the keyboard under it, the board keeps its least room and is not
    /// fitted to a dot.
    #[test]
    fn a_narrow_board_is_fitted_above_the_transcript_sheet() {
        let (h, top, dock_bottom) = (834.0_f32, 24.0 + 60.0 + 16.0, 20.0);
        let bar = 68.0 + (dock_bottom - 16.0);
        let half = 462.0_f32.min(h * 0.45);
        let away = compact_bottom(h, top, dock_bottom, None);
        assert_eq!(away, dock_bottom + 68.0 + 76.0 + 16.0, "put away: as before");
        let out = compact_bottom(h, top, dock_bottom, Some((bar, half)));
        let sheet_top = h - bar - half;
        assert!((h - out - (sheet_top - 16.0)).abs() < 1e-3, "the board's bottom edge is just above the sheet");
        assert!(out > away, "out, the sheet takes more than the newest line did");
        let full = (h - top - 10.0).min(1100.0);
        for (what, sheet) in [("pulled up all the way", full), ("the keyboard under the sheet", half + 400.0)] {
            let bottom = compact_bottom(h, top, dock_bottom, Some((bar, sheet)));
            assert!((h - top - bottom - COMPACT_BOARD_LEAST.max(h * 0.25)).abs() < 1e-3, "{what}: the board keeps its least room");
        }
        assert_eq!(compact_bottom(100.0, 90.0, 0.0, Some((68.0, 400.0))), 0.0, "never below nothing on a tiny window");
    }

    /// A narrow window's sheet, its tabs and all, stays below the top bars: its tallest detent leaves room for the bar
    /// it sits on and the keyboard in it (600 × 360, 507 × 587, 744 × 390, once off the top). A sheet left at half, or
    /// never moved, stays at half as the window is made shorter rather than going up to the tallest; one left at the
    /// tallest stays there, and the detent it was left at is kept as long as the window is not changed.
    #[test]
    fn a_narrow_window_s_sheet_stays_under_the_top_and_at_half() {
        let (top, bar) = (24.0_f32, 68.0_f32);
        for (h, keyboard) in [(360.0_f32, 0.0_f32), (587.0, 0.0), (390.0, 0.0), (744.0, 0.0), (852.0, 0.0), (744.0, 316.0)] {
            let d = sheet_detents(h, top, bar + keyboard);
            assert!(d[0] <= d[1] && d[1] <= d[2], "{h}: {d:?}");
            assert!(h - bar - keyboard - d[2] >= top || d[2] == DETENTS[0], "{h} {keyboard}: the sheet's top under the bars: {d:?}");
            for at in d {
                assert_eq!(sheet_rest(at, d), at, "{h}: left at {at}, kept");
            }
        }
        // 603 × 744 and 402 × 852 as before: at half from the start.
        assert_eq!(sheet_rest(DETENTS[1], sheet_detents(744.0, top, bar)), 744.0 * 0.45);
        assert_eq!(sheet_rest(DETENTS[1], sheet_detents(852.0, top, bar)), 852.0 * 0.45);
        // Made shorter: half stays half, never moved or left there at a taller window; the tallest stays the tallest.
        for h in [360.0_f32, 587.0, 390.0] {
            let d = sheet_detents(h, top, bar);
            assert_eq!(sheet_rest(DETENTS[1], d), d[1], "{h}: never moved");
            assert_eq!(sheet_rest(744.0 * 0.45, d), d[1], "{h}: left at half at 744");
            assert_eq!(sheet_rest(sheet_detents(744.0, top, bar)[2], d), d[2], "{h}: left at the tallest");
            assert_eq!(sheet_rest(DETENTS[0], d), DETENTS[0], "{h}: the peek");
        }
    }

    /// The iPad seen on 2026-12-18: 1133 × 744 pt across, the Chinese keyboard from y = 316. The rename alert keeps
    /// to the 316 pt above it, its field and answers there; upright with no keyboard it is centred as before; and on
    /// a screen too short for it the card keeps its top on the screen and is at least a line and its answers high.
    #[test]
    fn an_alert_keeps_above_the_keyboard() {
        let safe = [24.0, 0.0, 20.0, 0.0];
        let room = alert_room(1133.0, 744.0, safe, 744.0 - 316.0, 290.0);
        assert_eq!(room, AlertRoom { top: 36.0, bottom: 440.0, side: 12.0, width: 290.0, height: 268.0 });
        assert!(room.top + room.height <= 316.0, "{room:?}");
        let upright = alert_room(744.0, 1133.0, safe, 0.0, 290.0);
        assert_eq!((upright.top, upright.bottom, upright.height), (36.0, 32.0, 1133.0 - 68.0));
        assert_eq!(upright.top - upright.bottom, safe[0] - safe[2], "centred between the safe insets as before");
        let narrow = alert_room(250.0, 400.0, [0.0, 10.0, 0.0, 10.0], 0.0, 290.0);
        assert_eq!(narrow.width, 250.0 - 44.0, "narrower than the screen");
        let tiny = alert_room(320.0, 180.0, [10.0, 0.0, 0.0, 0.0], 150.0, 290.0);
        assert_eq!((tiny.top, tiny.height, tiny.bottom), (22.0, 120.0, 38.0));
        let none = alert_room(320.0, 20.0, [30.0, 0.0, 0.0, 0.0], 300.0, 290.0);
        assert!(none.height >= 0.0 && none.bottom >= 0.0, "{none:?}");
    }

    /// Every meeting put on screen (new, opened, imported, switched to) lays the panel out afresh: what it was moved,
    /// resized or folded to for the last one is forgotten, and a narrow window's sheet is back at its middle height.
    #[test]
    fn a_meeting_put_on_screen_lays_the_panel_out_afresh() {
        use super::super::ipad_panels as panels;
        use super::super::ipad_rail::Rect;
        let launch = super::Chrome::new();
        assert!(launch.panel_moved.is_empty() && launch.lay.is_none(), "a launch starts afresh");
        let mut c = super::Chrome::new();
        c.panel_moved.insert("l-wide".into());
        c.sheet = super::DETENTS[2];
        let panel = panels::Panel { mode: panels::Mode::Float, side: panels::Side::Left, card: Rect::new(14.0, 100.0, 300.0, 300.0), sheet_w: 400.0, bottom_h: 300.0, tab_side: panels::Side::Left, tab_y: 200.0 };
        c.lay = Some(panels::Layout { panel, map: panels::Map { chip: false, x: 0.0, y: 0.0, w: 132.0, snap: panels::Snap::None } });
        c.was_folded = Some(true);
        c.start_panel_afresh();
        assert!(c.panel_moved.is_empty());
        assert!(c.lay.is_none() && c.shown.is_none(), "read again at the next frame, as it starts");
        assert_eq!(c.was_folded, None, "not unfolded by the tab of the last meeting");
        assert_eq!(c.sheet, super::DETENTS[1]);
    }

    #[test]
    fn opening_a_saved_meeting_never_starts_listening_by_itself() {
        // Just put on screen: the tap that opened it, landing again on the capsule, does not start listening.
        assert!(!listen_press_counts(false, Some(Duration::ZERO)));
        assert!(!listen_press_counts(false, Some(LISTEN_SETTLE - Duration::from_millis(1))));
        // A moment later, pressing Start listening does.
        assert!(listen_press_counts(false, Some(LISTEN_SETTLE)));
        // A new meeting, with nothing in it, listens at the first press.
        assert!(listen_press_counts(false, None));
        // Stopping always works.
        assert!(listen_press_counts(true, Some(Duration::ZERO)));
    }

    #[test]
    fn a_meeting_is_searched_by_what_it_says_not_by_its_field_names() {
        let meeting = serde_json::json!({
            "title": "Weekly Sync",
            "lines": [{ "speaker": "A", "text": "我们下周上线 Beta" }],
            "graph": { "nodes": [{ "id": "n1", "label": "Launch plan" }] },
            "summary": "",
            "image": "data:image/png;base64,QUJD",
            "updatedAt": 17
        });
        assert!(says(&meeting, "weekly sync"));
        assert!(says(&meeting, "上线 beta"));
        assert!(says(&meeting, "launch plan"));
        assert!(!says(&meeting, "speaker"), "field names are not what was said");
        assert!(!says(&meeting, "base64"), "pictures are not searched");
    }

    /// Found on a 216-line meeting: 第048项 did not find 第 048 项. Spaces and case aside, in one line or label alone.
    #[test]
    fn words_are_found_spaces_and_case_aside_in_one_string_alone() {
        assert!(holds_words("第 048 项：检查", "第048项"));
        assert!(holds_words("第048项", "第 048 项"));
        assert!(holds_words("We ship BETA", "ship beta"));
        assert!(!holds_words("第 047 项", "第048项"));
        assert!(!holds_words("anything", "   "));
        let meeting = serde_json::json!({ "lines": [{ "text": "最后是第" }, { "text": "048 项" }] });
        assert!(!says(&meeting, "第048项"), "not across two lines");
    }

    /// The other pages' answer holds only for the meeting, changes and page it was read at: the search moving on
    /// (another meeting with as many pages, on the same page) drops it, and so does a change or another page.
    #[test]
    fn the_other_pages_are_read_again_when_anything_moves() {
        let read_for_a = Some((7, 1, true));
        assert_eq!(pages_said(read_for_a, 7, 1), Some(true), "the same meeting as it was: kept");
        assert_eq!(pages_said(read_for_a, 8, 1), None, "changed since");
        assert_eq!(pages_said(read_for_a, 7, 0), None, "on another page");
        // Meeting B opened with the words kept: the search's key moved, which drops what was read for A.
        let dropped = None;
        assert_eq!(pages_said(dropped, 7, 1), None);
    }

    /// Found on the iPad: a meeting came up for words only its history kept, a line since deleted, or its own id
    /// (qa-ex217). Only what is seen is searched: lines still there, as heard and who said them, the title, the
    /// summary and every page's labels.
    #[test]
    fn only_what_is_seen_is_searched() {
        let meeting = serde_json::json!({
            "id": "qa-ex217",
            "title": "周会",
            "summary": "定了发布日",
            "lines": [
                { "id": "l-qa-ex217", "speaker": "老李", "text": "改过的", "heard": { "text": "第 048 项原话", "speaker": "说话人 2" } },
                { "text": "删掉的那句", "deleted": true },
                { "text": "并进去的那句", "mergedInto": "l1" }
            ],
            "graph": { "nodes": [{ "id": "n-qa-ex217", "label": "本页标签" }] },
            "pages": [{ "graph": { "nodes": [{ "id": "n2", "label": "第二页标签" }] }, "steps": [{ "ops": "藏在步骤里" }], "underlay": "data:image/png;base64,QUJD" }],
            "history": [{ "text": "只在历史里" }],
            "steps": [{ "ops": "也在步骤里" }]
        });
        for said in ["周会", "发布日", "改过的", "第048项原话", "老李", "说话人2", "本页标签", "第二页标签"] {
            assert!(says(&meeting, said), "{said}");
        }
        for unseen in ["qa-ex217", "删掉的", "并进去", "只在历史里", "步骤里", "base64", "speaker", "label"] {
            assert!(!says(&meeting, unseen), "{unseen}");
        }
        assert!(lines_say(meeting["lines"].as_array().unwrap(), "改过"));
        assert!(!lines_say(meeting["lines"].as_array().unwrap(), "删掉"));
    }

    /// Opened from that search: at the line saying it (as now, else as heard; not deleted), and the label saying it;
    /// never the first line in its place, and nothing for nothing searched for or what only the title says.
    #[test]
    fn an_opened_meeting_is_shown_where_its_words_are() {
        let mut lines: Vec<serde_json::Value> = (0..216).map(|i| serde_json::json!({ "text": format!("第 {i:03} 项") })).collect();
        let labels = [("n1", "第 047 项"), ("n2", "第 048 项 跟进")];
        assert_eq!(words_found(&lines, labels, "第048项"), (Some(48), Some("n2".to_string())));
        assert_eq!(words_found(&lines, labels, "第 048 项"), (Some(48), Some("n2".to_string())));
        assert_eq!(words_found(&lines, labels, "第999项"), (None, None), "said nowhere: no first line in its place");
        assert_eq!(words_found(&lines, labels, "  "), (None, None));
        lines[48]["deleted"] = serde_json::json!(true);
        lines[100] = serde_json::json!({ "text": "改过的", "heard": { "text": "第048项 原话" } });
        assert_eq!(words_found(&lines, [], "第048项").0, Some(100), "deleted: not there; as heard, where it was said");
    }

    #[test]
    fn studio_topbar_layout_adapts_for_landscape_portrait_and_narrow() {
        assert_eq!(studio_topbar_layout(1024.0), (true, true));
        assert_eq!(studio_topbar_layout(960.0), (true, true));
        assert_eq!(studio_topbar_layout(959.0), (false, true));
        assert_eq!(studio_topbar_layout(834.0), (false, true));
        assert_eq!(studio_topbar_layout(700.0), (false, true));
        assert_eq!(studio_topbar_layout(699.0), (false, false));
        assert_eq!(studio_topbar_layout(500.0), (false, false));
    }
}
