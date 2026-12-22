//! Where the iPad's transcript panel and the board's map go (round 9b, direction M-A, "zones and magnets"): the
//! panel as a card that snaps to the four corners, a full-height sheet at either side, or a bottom sheet, folded
//! into a tab at the edge; the map in a corner, under the pen tools or beside the panel, or folded into a chip.
//! Neither ever covers the dock or the other, and each orientation and width of window keeps a layout of its own.
//!
//! Only arithmetic lives here, as for the pen rail in `ipad_rail`, so it can be tested without a window: the
//! screen as a [`Stage`] in, rectangles out. The layout draws what this places (`ipad_card`, `ipad`), and the pen
//! rail keeps clear of what this places through `Workbench::ipad_rail_screen`.

use super::ipad_rail::Rect;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The margin from the screen's sides, and the gap kept between any two floating things.
pub(crate) const M: f32 = 14.0;
pub(crate) const GAP: f32 = 10.0;
/// A floating card's size, at least and at most.
pub(crate) const PANEL_MIN_W: f32 = 260.0;
pub(crate) const PANEL_MAX_W: f32 = 560.0;
pub(crate) const PANEL_MIN_H: f32 = 220.0;
/// A side sheet's width: at least, at most, and at first.
pub(crate) const SHEET_MIN_W: f32 = 280.0;
pub(crate) const SHEET_MAX_W: f32 = 460.0;
pub(crate) const SHEET_W: f32 = 320.0;
/// A bottom sheet's height, at least.
pub(crate) const BOTTOM_MIN_H: f32 = 200.0;
/// The tab the panel folds into, and how far in from the screen's edge it stands.
pub(crate) const TAB_W: f32 = 40.0;
pub(crate) const TAB_H: f32 = 132.0;
const TAB_IN: f32 = 4.0;
/// The map's width: at first, at least and at most. Its height follows (`map_h`).
pub(crate) const MAP_W: f32 = 132.0;
pub(crate) const MAP_MIN_W: f32 = 96.0;
pub(crate) const MAP_MAX_W: f32 = 280.0;
/// The map folded: a round chip.
pub(crate) const CHIP: f32 = 44.0;
/// A panel let go this near the left or right edge becomes a side sheet there.
const SHEET_EDGE: f32 = 56.0;
/// A card let go with its middle this near a corner's place snaps there; a map this near a magnet.
const CORNER_SNAP: f32 = 200.0;
const MAGNET_SNAP: f32 = 170.0;
/// Below this width the panel is always a bottom sheet.
const NARROW: f32 = 700.0;
/// How far the folded tab and the card it opens into are from each other's top.
const TAB_DROP: f32 = 24.0;

/// The map's height for its width.
pub(crate) fn map_h(w: f32) -> f32 {
    (w * 0.64).round()
}

/// `v` kept between `lo` and `hi`, or at `lo` where there is no room between them.
fn keep(v: f32, lo: f32, hi: f32) -> f32 {
    v.min(hi).max(lo)
}

fn hits(a: &Rect, b: &Rect, pad: f32) -> bool {
    a.x < b.right() + pad && a.right() + pad > b.x && a.y < b.bottom() + pad && a.bottom() + pad > b.y
}

fn dist(a: &Rect, b: &Rect) -> f32 {
    let (ax, ay) = a.centre();
    let (bx, by) = b.centre();
    (ax - bx).hypot(ay - by)
}

/// What the panel is when it is out.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Mode {
    /// A card, where it was put.
    #[default]
    Float,
    /// Full height along the left or right edge.
    Sheet,
    /// Full width above the dock.
    Bottom,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Side {
    Left,
    #[default]
    Right,
}

/// What the map is held to, and follows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Snap {
    #[default]
    None,
    Rail,
    Panel,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Corner {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

const CORNERS: [Corner; 4] = [Corner::TopLeft, Corner::TopRight, Corner::BottomLeft, Corner::BottomRight];

impl Corner {
    fn left(self) -> bool {
        matches!(self, Corner::TopLeft | Corner::BottomLeft)
    }
    fn top(self) -> bool {
        matches!(self, Corner::TopLeft | Corner::TopRight)
    }
}

/// The panel: what it is when out, where its card is (kept while it is a sheet, for when it is a card again), the
/// sheets' sizes, and where its tab is when folded.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Panel {
    pub mode: Mode,
    pub side: Side,
    pub card: Rect,
    pub sheet_w: f32,
    pub bottom_h: f32,
    pub tab_side: Side,
    pub tab_y: f32,
}

/// The map: folded or not, its top left, its width, and what it is held to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Map {
    pub chip: bool,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub snap: Snap,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Layout {
    pub panel: Panel,
    pub map: Map,
}

/// The screen as the panel and the map see it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Stage {
    pub w: f32,
    pub h: f32,
    /// Where the band along the top (the meeting's card, the model chip, the actions) ends.
    pub top: f32,
    /// The dock, centred across the whole screen; it moves over beside a side sheet (`dock`).
    pub dock: Rect,
    /// The bars along the top, which the map keeps clear of.
    pub bars: Vec<Rect>,
    /// The pen rail (or its puck) as last placed, and whether it stands upright.
    pub rail: Option<(Rect, bool)>,
    pub map_shown: bool,
    /// The panel is folded into its tab.
    pub folded: bool,
    /// The side sheet's width as every meeting starts it: the actions' at the top right (`actions_w`), so their
    /// edges line up (TestFlight 0.36.1, item 6).
    pub sheet_w: f32,
    /// How far a side sheet stands from the screen's side: as far as the actions above it.
    pub edge: f32,
}

impl Stage {
    pub fn narrow(&self) -> bool {
        self.w < NARROW
    }
    /// The lowest anything here reaches.
    fn floor(&self) -> f32 {
        self.h - M
    }
    /// The widest a side sheet may be and still leave the dock its room beside it.
    fn sheet_max(&self) -> f32 {
        SHEET_MAX_W.min(self.w - self.dock.w - 2.0 * self.edge - GAP - 8.0)
    }
    pub fn sheet_fits(&self, w: f32) -> bool {
        !self.narrow() && self.w - w - 2.0 * self.edge - GAP >= self.dock.w + 8.0
    }
    /// Kept on the screen: M from the sides, below the bars along the top, above the floor.
    fn on_screen(&self, mut r: Rect) -> Rect {
        r.x = keep(r.x, M, self.w - M - r.w);
        r.y = keep(r.y, self.top, self.floor() - r.h);
        r
    }
    fn upright(&self) -> bool {
        self.h > self.w
    }
}

/// The least height the panel is shown at over the keyboard, as `ipad_transcript` lays it: its grip (20), its tabs (44)
/// and the space under them (8), then its field to type in (44) in its padding (12 above and below), with the bar to
/// draw what is waiting over the field (at least 40) and the gap between them (8).
const KEYBOARD_LEAST: f32 = 20.0 + 44.0 + 8.0 + 24.0 + 44.0 + 8.0 + 40.0;

/// Where the panel `r` is shown while the on-screen keyboard, `keyboard` tall, is up for its own field on a screen `h`
/// tall: as it is when its bottom is clear of it; else moved up until it is, by [`GAP`], no higher than `top` (under
/// the bars along the top) and as tall as it then has room for, so its field, at its bottom, is never under the
/// keyboard. Left less than [`KEYBOARD_LEAST`] there (1133 x 744 across, the keyboard from y = 316), it goes up to
/// `highest`, over the bars. Only as shown: the layout kept is not changed, and the keyboard put away, it is as before.
/// The side sheet at 1376 x 1032 across had its field under the keyboard, from y = 535, and was typed in blind.
pub(crate) fn above_keyboard(r: Rect, h: f32, keyboard: f32, top: f32, highest: f32) -> Rect {
    let limit = h - keyboard - GAP;
    if keyboard <= 0.0 || r.bottom() <= limit {
        return r;
    }
    let laid = |top: f32| {
        let y = r.y.min(limit - r.h).max(top);
        Rect { y, h: r.h.min(limit - y).max(0.0), ..r }
    };
    let under_bars = laid(top);
    if under_bars.h >= KEYBOARD_LEAST { under_bars } else { laid(highest.min(top)) }
}

/// The panel open, wherever it is.
pub(crate) fn panel_rect(s: &Stage, p: &Panel) -> Rect {
    match p.mode {
        Mode::Float => p.card,
        Mode::Sheet => {
            let x = if p.side == Side::Left { s.edge } else { s.w - s.edge - p.sheet_w };
            Rect::new(x, s.top, p.sheet_w, s.floor() - s.top)
        }
        Mode::Bottom => {
            let bottom = s.dock.y - GAP;
            let h = keep(p.bottom_h, BOTTOM_MIN_H, bottom - s.top);
            Rect::new(M, bottom - h, s.w - 2.0 * M, h)
        }
    }
}

/// The tab the panel folds into.
pub(crate) fn tab_rect(s: &Stage, p: &Panel) -> Rect {
    let x = if p.tab_side == Side::Left { TAB_IN } else { s.w - TAB_IN - TAB_W };
    Rect::new(x, keep(p.tab_y, s.top, s.floor() - TAB_H), TAB_W, TAB_H)
}

/// The panel as it is on the screen: open, or its tab.
pub(crate) fn shown_panel(s: &Stage, p: &Panel) -> Rect {
    if s.folded { tab_rect(s, p) } else { panel_rect(s, p) }
}

/// The dock: centred in what a side sheet leaves, or across the screen.
pub(crate) fn dock_rect(s: &Stage, p: &Panel) -> Rect {
    let mut d = s.dock;
    if !s.folded && p.mode == Mode::Sheet {
        let r = panel_rect(s, p);
        let (lo, hi) = if p.side == Side::Left { (r.right(), s.w) } else { (0.0, r.x) };
        d.x = (lo + hi) / 2.0 - d.w / 2.0;
    }
    d
}

pub(crate) fn map_rect(m: &Map) -> Rect {
    if m.chip { Rect::new(m.x, m.y, CHIP, CHIP) } else { Rect::new(m.x, m.y, m.w, map_h(m.w)) }
}

/// The map's resize corner faces the board: (on the right, at the top) of the map.
pub(crate) fn map_handle(s: &Stage, m: &Map) -> (bool, bool) {
    let (cx, cy) = map_rect(m).centre();
    (cx < s.w / 2.0, cy > s.h / 2.0)
}

/// The map's minimise button: 24 round, 6 in from its top corner on the screen's side.
pub(crate) fn map_button(s: &Stage, m: &Map) -> Rect {
    let r = map_rect(m);
    let (east, _) = map_handle(s, m);
    Rect::new(if east { r.x + 6.0 } else { r.right() - 6.0 - 24.0 }, r.y + 6.0, 24.0, 24.0)
}

/// Move `r` out of every one of `obstacles` (and GAP from it), each time by the smallest move that keeps it on the
/// screen. False when one could not be left.
pub(crate) fn push_out(s: &Stage, r: &mut Rect, obstacles: &[Rect]) -> bool {
    for _ in 0..8 {
        let mut moved = false;
        for b in obstacles {
            if !hits(r, b, GAP - 1.0) {
                continue;
            }
            let mut moves: Vec<(f32, f32)> = [(b.x - GAP - r.w - r.x, 0.0), (b.right() + GAP - r.x, 0.0), (0.0, b.y - GAP - r.h - r.y), (0.0, b.bottom() + GAP - r.y)]
                .into_iter()
                .filter(|(dx, dy)| {
                    let (x, y) = (r.x + dx, r.y + dy);
                    x >= M - 0.5 && x + r.w <= s.w - M + 0.5 && y >= s.top - 0.5 && y + r.h <= s.floor() + 0.5
                })
                .collect();
            moves.sort_by(|a, b| a.0.hypot(a.1).total_cmp(&b.0.hypot(b.1)));
            // The smallest move that clears everything else too, or else the smallest.
            let clears = |(dx, dy): &(f32, f32)| {
                let to = Rect::new(r.x + dx, r.y + dy, r.w, r.h);
                !obstacles.iter().any(|o| hits(&to, o, GAP - 1.0))
            };
            let best = moves.iter().copied().find(clears).or(moves.first().copied());
            let Some((dx, dy)) = best else { return false };
            r.x += dx;
            r.y += dy;
            moved = true;
        }
        if !moved {
            return true;
        }
    }
    !obstacles.iter().any(|b| hits(r, b, GAP - 1.0))
}

/// What was just moved, and so is not pushed aside by the rest.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mover {
    Nothing,
    Panel,
    Map,
}

/// Where the map held to the rail goes: under an upright rail (over it, if there is no room below), beside a lying one.
fn at_rail(s: &Stage, rail: Rect, vertical: bool, h: f32) -> (f32, f32) {
    if vertical {
        let y = rail.bottom() + GAP;
        (rail.x, if y + h > s.floor() { rail.y - GAP - h } else { y })
    } else {
        (rail.right() + GAP, rail.bottom() - h)
    }
}

/// Where the map held to the panel goes: beside it on the left (on the right if there is no room), bottoms level.
fn at_panel(pr: Rect, w: f32, h: f32) -> (f32, f32) {
    let x = if pr.x - GAP - w >= M { pr.x - GAP - w } else { pr.right() + GAP };
    (x, pr.bottom() - h)
}

/// The map's place in a corner: inside a side sheet's edge, above the dock where it would be beside it, above a
/// bottom sheet.
pub(crate) fn map_corner(s: &Stage, p: &Panel, c: Corner, w: f32, h: f32) -> (f32, f32) {
    let (mut lo, mut hi) = (M, s.w - M);
    let open = (!s.folded).then(|| panel_rect(s, p));
    if let (Some(pr), Mode::Sheet) = (open, p.mode) {
        if p.side == Side::Left {
            lo = pr.right() + GAP;
        } else {
            hi = pr.x - GAP;
        }
    }
    let x = if c.left() { lo } else { hi - w };
    let d = dock_rect(s, p);
    let mut bottom = s.floor();
    if x < d.right() + GAP && x + w > d.x - GAP {
        bottom = d.y - GAP;
    }
    if let (Some(pr), Mode::Bottom) = (open, p.mode) {
        bottom = bottom.min(pr.y - GAP);
    }
    (x, if c.top() { s.top } else { bottom - h })
}

/// Settle everything after a change, `first` being what was just moved: a sheet that no longer fits becomes a card,
/// the card stays on the screen and off the dock, the map goes to what it is held to, and then out of the way of
/// the dock, the panel and the bars, folding into its chip if there is no room. What was moved wins.
pub(crate) fn settle(s: &Stage, l: &mut Layout, first: Mover) {
    settle_once(s, l, first, true);
}

fn settle_once(s: &Stage, l: &mut Layout, first: Mover, again: bool) {
    let p = &mut l.panel;
    if s.narrow() {
        p.mode = Mode::Bottom;
    }
    if p.mode == Mode::Sheet {
        p.sheet_w = keep(p.sheet_w, SHEET_MIN_W.min(s.sheet_w), s.sheet_max());
        if !s.sheet_fits(p.sheet_w) {
            p.mode = Mode::Float;
        }
    }
    let d = dock_rect(s, p);
    // The card, even folded or a sheet, is kept somewhere it can come back to.
    let mut r = p.card;
    r.w = keep(r.w, PANEL_MIN_W, PANEL_MAX_W.min(s.w - 2.0 * M));
    r.h = keep(r.h, PANEL_MIN_H, s.floor() - s.top);
    r = s.on_screen(r);
    let map_now = (s.map_shown && first == Mover::Map).then(|| map_rect(&l.map));
    let obstacles: Vec<Rect> = [Some(s.dock), map_now.filter(|_| !s.folded && p.mode == Mode::Float)].into_iter().flatten().collect();
    if !push_out(s, &mut r, &obstacles) {
        r.h = (s.dock.y - GAP - r.y).max(PANEL_MIN_H);
        push_out(s, &mut r, &[s.dock]);
    }
    p.card = r;
    p.tab_y = keep(p.tab_y, s.top, s.floor() - TAB_H);
    if !s.map_shown {
        return;
    }
    let p = l.panel;
    let m = &mut l.map;
    if !m.chip {
        let (w, h) = (m.w, map_h(m.w));
        match m.snap {
            // A rail not placed yet (the first frame, or put away) leaves the map where it is, still held to it.
            Snap::Rail => {
                if let Some((rail, vertical)) = s.rail {
                    (m.x, m.y) = at_rail(s, rail, vertical, h);
                }
            }
            Snap::Panel => (m.x, m.y) = at_panel(shown_panel(s, &p), w, h),
            Snap::None => {}
        }
    }
    let mut mr = s.on_screen(map_rect(m));
    // The panel gives way to the map just moved, unless it cannot: a sheet, or the tab.
    let panel_moves = first == Mover::Map && !s.folded && p.mode == Mode::Float;
    let mut obstacles = vec![d];
    if !panel_moves {
        obstacles.push(shown_panel(s, &p));
    }
    obstacles.extend(s.bars.iter().copied());
    if !push_out(s, &mut mr, &obstacles) && !m.chip && again {
        m.chip = true;
        m.snap = Snap::None;
        return settle_once(s, l, first, false);
    }
    (m.x, m.y) = (mr.x, mr.y);
    if panel_moves && hits(&p.card, &mr, GAP - 1.0) {
        let mut card = p.card;
        push_out(s, &mut card, &[d, mr]);
        l.panel.card = card;
    }
}

/// What a drop would be labelled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Label {
    SideSheet,
    BottomSheet,
    Corner,
    UnderTools,
    BesidePanel,
}

/// What a drop does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Drop {
    Sheet(Side, f32),
    Bottom,
    Card(Rect),
    Map(Snap),
}

/// Where a drag would land if let go now: the ghost's rectangle, its label, and what it does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Target {
    pub rect: Rect,
    pub label: Option<Label>,
    pub drop: Drop,
}

/// The card lifted off a sheet by a drag: a card's size, under the finger.
pub(crate) fn lifted(s: &Stage, p: &Panel, pointer: (f32, f32)) -> Rect {
    let w = keep(p.sheet_w.max(p.card.w), 280.0, 360.0);
    let h = 420.0_f32.min(s.h - s.top - M - 120.0).max(PANEL_MIN_H);
    Rect::new(pointer.0 - w / 2.0, pointer.1 - 12.0, w, h)
}

/// Where the panel, dragged to `r` with the finger at `pointer`, would land.
pub(crate) fn panel_target(s: &Stage, p: &Panel, r: Rect, pointer: (f32, f32)) -> Target {
    let unfolded = Stage { folded: false, ..s.clone() };
    let bottom = || {
        let at = Panel { mode: Mode::Bottom, ..*p };
        Target { rect: panel_rect(&unfolded, &at), label: Some(Label::BottomSheet), drop: Drop::Bottom }
    };
    if s.narrow() {
        return bottom();
    }
    let edge = if pointer.0 < SHEET_EDGE {
        Some(Side::Left)
    } else if pointer.0 > s.w - SHEET_EDGE {
        Some(Side::Right)
    } else {
        None
    };
    if let Some(side) = edge {
        let w = keep(if p.mode == Mode::Sheet { p.sheet_w } else { r.w.max(SHEET_W) }, SHEET_MIN_W, 420.0);
        if !s.sheet_fits(w) {
            return bottom();
        }
        let at = Panel { mode: Mode::Sheet, side, sheet_w: w, ..*p };
        return Target { rect: panel_rect(&unfolded, &at), label: Some(Label::SideSheet), drop: Drop::Sheet(side, w) };
    }
    if pointer.1 > s.dock.y {
        return bottom();
    }
    let d = s.dock;
    let best = CORNERS
        .into_iter()
        .map(|c| {
            let x = if c.left() { M } else { s.w - M - r.w };
            let mut floor = s.floor();
            if x < d.right() + GAP && x + r.w > d.x - GAP {
                floor = d.y - GAP;
            }
            let mut at = Rect::new(x, if c.top() { s.top } else { floor - r.h }, r.w, r.h);
            if at.y < s.top {
                at.y = s.top;
                at.h = floor - s.top;
            }
            at
        })
        .min_by(|a, b| dist(a, &r).total_cmp(&dist(b, &r)));
    match best.filter(|at| dist(at, &r) < CORNER_SNAP) {
        Some(at) => Target { rect: at, label: Some(Label::Corner), drop: Drop::Card(at) },
        None => Target { rect: r, label: None, drop: Drop::Card(r) },
    }
}

/// Where the map, dragged to `r`, would land: a corner, under the pen tools, beside the panel, or where it is.
pub(crate) fn map_target(s: &Stage, l: &Layout, r: Rect) -> Target {
    let free = Target { rect: r, label: None, drop: Drop::Map(Snap::None) };
    if l.map.chip {
        return free;
    }
    let mut options: Vec<(Rect, Label, Snap)> = CORNERS
        .into_iter()
        .map(|c| {
            let (x, y) = map_corner(s, &l.panel, c, r.w, r.h);
            (Rect::new(x, y, r.w, r.h), Label::Corner, Snap::None)
        })
        .collect();
    if let Some((rail, vertical)) = s.rail {
        let (x, y) = at_rail(s, rail, vertical, r.h);
        let at = Rect::new(x, y, r.w, r.h);
        if at.bottom() <= s.floor() && at.right() <= s.w - M && at.y >= s.top {
            options.push((at, Label::UnderTools, Snap::Rail));
        }
    }
    if !s.folded {
        let (x, y) = at_panel(panel_rect(s, &l.panel), r.w, r.h);
        let at = Rect::new(x, y, r.w, r.h);
        if at.right() <= s.w - M && at.x >= M - 0.5 {
            options.push((at, Label::BesidePanel, Snap::Panel));
        }
    }
    let best = options.into_iter().min_by(|a, b| dist(&a.0, &r).total_cmp(&dist(&b.0, &r)));
    match best.filter(|(at, _, _)| dist(at, &r) < MAGNET_SNAP) {
        Some((at, label, snap)) => Target { rect: at, label: Some(label), drop: Drop::Map(snap) },
        None => free,
    }
}

/// Let a drag go where its target says, then settle.
pub(crate) fn drop_panel(s: &Stage, l: &mut Layout, t: &Target) {
    let p = &mut l.panel;
    match t.drop {
        Drop::Sheet(side, w) => {
            p.mode = Mode::Sheet;
            p.side = side;
            p.sheet_w = w;
        }
        Drop::Bottom => p.mode = Mode::Bottom,
        Drop::Card(r) => {
            p.mode = Mode::Float;
            p.card = r;
        }
        Drop::Map(_) => {}
    }
    settle(s, l, Mover::Panel);
}

pub(crate) fn drop_map(s: &Stage, l: &mut Layout, t: &Target) {
    let m = &mut l.map;
    m.x = t.rect.x;
    m.y = t.rect.y;
    m.snap = match t.drop {
        Drop::Map(snap) => snap,
        _ => Snap::None,
    };
    settle(s, l, Mover::Map);
}

/// What a resize is done with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Handle {
    Left,
    Right,
    Bottom,
    BottomLeft,
    BottomRight,
    /// A bottom sheet's top edge.
    Top,
}

/// The panel as it was, resized by a drag of `handle` by (dx, dy).
pub(crate) fn resize_panel(s: &Stage, from: &Panel, handle: Handle, dx: f32, dy: f32) -> Panel {
    let mut p = *from;
    match from.mode {
        Mode::Sheet => p.sheet_w = keep(from.sheet_w + if from.side == Side::Left { dx } else { -dx }, SHEET_MIN_W, s.sheet_max()),
        Mode::Bottom => {
            let h = panel_rect(s, from).h;
            p.bottom_h = keep(h - dy, BOTTOM_MIN_H, s.dock.y - GAP - s.top);
        }
        Mode::Float => {
            let r0 = from.card;
            let (west, east) = (matches!(handle, Handle::Left | Handle::BottomLeft), matches!(handle, Handle::Right | Handle::BottomRight));
            let south = matches!(handle, Handle::Bottom | Handle::BottomLeft | Handle::BottomRight);
            let mut r = r0;
            let max_w = PANEL_MAX_W.min(s.w - 2.0 * M);
            if east {
                r.w = keep(r0.w + dx, PANEL_MIN_W, max_w.min(s.w - M - r0.x));
            }
            if west {
                r.w = keep(r0.w - dx, PANEL_MIN_W, max_w.min(r0.right() - M));
                r.x = r0.right() - r.w;
            }
            if south {
                r.h = keep(r0.h + dy, PANEL_MIN_H, s.floor() - r0.y);
            }
            // Never down over the dock.
            let d = dock_rect(s, from);
            if r.x < d.right() + GAP && r.right() > d.x - GAP {
                r.h = r.h.min(d.y - GAP - r.y).max(PANEL_MIN_H.min(r0.h));
            }
            p.card = r;
        }
    }
    p
}

/// The map as it was, resized by a drag of its corner (the one facing the board) by (dx, dy). It keeps its shape.
pub(crate) fn resize_map(s: &Stage, from: &Map, dx: f32, _dy: f32) -> Map {
    let (east, north) = map_handle(s, from);
    let r0 = map_rect(from);
    let w = keep(from.w + if east { dx } else { -dx }, MAP_MIN_W, MAP_MAX_W);
    let h = map_h(w);
    Map { w, x: if east { r0.x } else { r0.right() - w }, y: if north { r0.bottom() - h } else { r0.y }, ..*from }
}

/// The panel folds into its tab: at the side its middle is on, a little below its top.
pub(crate) fn fold(s: &Stage, l: &mut Layout) {
    let r = panel_rect(s, &l.panel);
    l.panel.tab_side = if r.centre().0 < s.w / 2.0 { Side::Left } else { Side::Right };
    l.panel.tab_y = r.y + TAB_DROP;
}

/// The panel comes out of its tab: as it was, a card on the tab's side by the tab, a sheet on the tab's side.
pub(crate) fn unfold(s: &Stage, l: &mut Layout) {
    let p = &mut l.panel;
    match p.mode {
        Mode::Float => {
            p.card.x = if p.tab_side == Side::Left { M } else { s.w - M - p.card.w };
            p.card.y = keep(p.tab_y - TAB_DROP, s.top, s.floor() - p.card.h);
        }
        Mode::Sheet => p.side = p.tab_side,
        Mode::Bottom => {}
    }
}

/// The tab, slid along its edge by a drag, or over to the other edge across the middle.
pub(crate) fn slide_tab(s: &Stage, from_y: f32, pointer_x: f32, dy: f32) -> (Side, f32) {
    (if pointer_x < s.w / 2.0 { Side::Left } else { Side::Right }, keep(from_y + dy, s.top, s.floor() - TAB_H))
}

/// The map folds into its chip, at its corner nearest the screen's.
pub(crate) fn minimise_map(s: &Stage, l: &mut Layout) {
    let m = &mut l.map;
    let r = map_rect(m);
    let (cx, cy) = r.centre();
    m.x = if cx > s.w / 2.0 { r.right() - CHIP } else { r.x };
    m.y = if cy > s.h / 2.0 { r.bottom() - CHIP } else { r.y };
    m.chip = true;
    m.snap = Snap::None;
    settle(s, l, Mover::Map);
}

/// The chip opens into the map, from the same corner.
pub(crate) fn restore_map(s: &Stage, l: &mut Layout) {
    let m = &mut l.map;
    let r = map_rect(m);
    let (cx, cy) = r.centre();
    let (w, h) = (m.w, map_h(m.w));
    m.x = if cx > s.w / 2.0 { r.right() - w } else { r.x };
    m.y = if cy > s.h / 2.0 { r.bottom() - h } else { r.y };
    m.chip = false;
    m.snap = Snap::None;
    settle(s, l, Mover::Map);
}

/// A first run's layout: the card at the bottom right above the dock, the map at the bottom left.
pub(crate) fn defaults(s: &Stage) -> Layout {
    let upright = s.upright();
    let (w, h) = if upright { (300.0, 398.0) } else { (316.0, 324.0) };
    let card = Rect::new(s.w - 18.0 - w, s.dock.y - 18.0 - h, w, h);
    let panel = Panel { mode: Mode::Float, side: Side::Right, card, sheet_w: s.sheet_w, bottom_h: if upright { 420.0 } else { 300.0 }, tab_side: Side::Right, tab_y: 300.0 };
    let unfolded = Stage { folded: false, ..s.clone() };
    let (x, y) = map_corner(&unfolded, &panel, Corner::BottomLeft, MAP_W, map_h(MAP_W));
    let mut l = Layout { panel, map: Map { chip: false, x, y, w: MAP_W, snap: Snap::None } };
    settle(s, &mut l, Mover::Nothing);
    l
}

/// The panel as every launch and every meeting starts with it: out as a full-height sheet on the right, from under
/// the bars along the top to the bottom, where one fits beside the board and the dock. Where it does not, `settle`
/// makes it what fits: upright, the first run's card at the bottom right; in a narrow window, the bottom sheet.
pub(crate) fn start_panel(s: &Stage) -> Panel {
    let unfolded = Stage { folded: false, ..s.clone() };
    let mut p = defaults(&unfolded).panel;
    p.mode = Mode::Sheet;
    p.side = Side::Right;
    p.sheet_w = s.sheet_w;
    p.tab_side = Side::Right;
    p
}

/// The layout for this screen: the map as kept between runs; the panel as kept only where it was moved, resized or
/// folded at this orientation and width since the meeting came on screen (`moved`), otherwise as it starts.
pub(crate) fn layout_for(saved: &Saved, s: &Stage, moved: bool) -> Layout {
    let mut l = saved.recall(s);
    if !moved {
        l.panel = start_panel(s);
        settle(s, &mut l, Mover::Panel);
    }
    l
}

// What is kept between runs, per device: a layout for each orientation and width of window (round 9b §7).

/// The layout's name for a window this size: its orientation and its width.
pub(crate) fn key(w: f32, h: f32) -> String {
    let orientation = if w >= h { "l" } else { "p" };
    let class = if w >= 900.0 {
        "wide"
    } else if w >= NARROW {
        "mid"
    } else {
        "narrow"
    };
    format!("{orientation}-{class}")
}

/// A layout as kept: places and sizes as shares of the screen, so a turn or another iPad maps them sensibly; the
/// map's width in points.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Kept {
    pub mode: Mode,
    pub side: Side,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub sheet_w: f32,
    pub bottom_h: f32,
    pub tab_side: Side,
    pub tab_y: f32,
    pub map_chip: bool,
    pub map_x: f32,
    pub map_y: f32,
    pub map_w: f32,
    pub map_snap: Snap,
}

impl Default for Kept {
    fn default() -> Self {
        Self { mode: Mode::Float, side: Side::Right, x: 0.7, y: 0.5, w: 0.27, h: 0.4, sheet_w: 0.27, bottom_h: 0.37, tab_side: Side::Right, tab_y: 0.37, map_chip: false, map_x: 0.0, map_y: 0.9, map_w: MAP_W, map_snap: Snap::None }
    }
}

/// Everything kept, in the saved settings as `panels`.
#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Saved {
    pub layouts: BTreeMap<String, Kept>,
    /// The map shows only while the board is zoomed in.
    #[serde(rename = "autoHide")]
    pub auto_hide: bool,
}

impl Saved {
    /// Read from the saved settings; anything missing or unreadable is the default.
    pub fn from_value(v: &serde_json::Value) -> Self {
        let mut saved: Saved = serde_json::from_value(v.clone()).unwrap_or_default();
        saved.layouts.retain(|_, k| [k.x, k.y, k.w, k.h, k.sheet_w, k.bottom_h, k.tab_y, k.map_x, k.map_y, k.map_w].iter().all(|v| v.is_finite()));
        saved
    }

    pub fn to_value(&self) -> serde_json::Value {
        serde_json::to_value(self).unwrap_or_default()
    }

    /// Keep this layout for this screen's orientation and width.
    pub fn keep(&mut self, s: &Stage, l: &Layout) {
        let p = &l.panel;
        let (w, h) = (s.w.max(1.0), s.h.max(1.0));
        let kept = Kept {
            mode: p.mode,
            side: p.side,
            x: p.card.x / w,
            y: p.card.y / h,
            w: p.card.w / w,
            h: p.card.h / h,
            sheet_w: p.sheet_w / w,
            bottom_h: p.bottom_h / h,
            tab_side: p.tab_side,
            tab_y: p.tab_y / h,
            map_chip: l.map.chip,
            map_x: l.map.x / w,
            map_y: l.map.y / h,
            map_w: l.map.w,
            map_snap: l.map.snap,
        };
        self.layouts.insert(key(s.w, s.h), kept);
    }

    /// The layout for this screen: its own, or failing that the other orientation's (the same width first) mapped
    /// over by shares and tidied, or failing that the first run's.
    pub fn recall(&self, s: &Stage) -> Layout {
        let own = key(s.w, s.h);
        let (o, class) = own.split_once('-').unwrap_or(("l", "wide"));
        let other = if o == "l" { "p" } else { "l" };
        let found = std::iter::once(own.clone()).chain([class, "wide", "mid", "narrow"].into_iter().map(|c| format!("{other}-{c}"))).find_map(|k| self.layouts.get(&k).copied());
        let Some(k) = found else { return defaults(s) };
        let (w, h) = (s.w, s.h);
        let card = Rect::new(k.x * w, k.y * h, (k.w * w).clamp(PANEL_MIN_W, PANEL_MAX_W), k.h * h);
        let panel = Panel { mode: k.mode, side: k.side, card, sheet_w: k.sheet_w * w, bottom_h: k.bottom_h * h, tab_side: k.tab_side, tab_y: k.tab_y * h };
        let map = Map { chip: k.map_chip, x: k.map_x * w, y: k.map_y * h, w: k.map_w.clamp(MAP_MIN_W, MAP_MAX_W), snap: k.map_snap };
        let mut l = Layout { panel, map };
        settle(s, &mut l, Mover::Nothing);
        l
    }
}

/// The space kept on each side of the panel's segmented control (Transcript, Summary, Speakers): the same left and
/// right, the control filling the rest of the panel's width.
pub(crate) const TABS_SIDE: f32 = 12.0;
/// The control's inner padding on each side and the gap between its parts.
pub(crate) const TABS_INSET: f32 = 3.0;
pub(crate) const TABS_GAP: f32 = 2.0;
/// A part's label: its size as the system's, and the least it shrinks to before the parts give up being equal.
pub(crate) const TABS_FONT: f32 = 13.0;
pub(crate) const TABS_FONT_MIN: f32 = 10.5;
/// A label's padding on each side, at most and at least.
pub(crate) const TABS_PAD: f32 = 10.0;
pub(crate) const TABS_PAD_MIN: f32 = 4.0;

/// How the segmented control's labels fit in `control_w`: the font size, the padding either side of a label, and
/// each part's width (they add up to the control's inner width).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct TabsFit {
    pub font: f32,
    pub pad: f32,
    pub parts: Vec<f32>,
}

/// About how wide a label is set at `font`, a little generous so a fit is never short: wide (CJK) characters a
/// whole em, capitals and digits a bit more than lower case, a space less. The medium weight the tabs use.
pub(crate) fn label_w(label: &str, font: f32) -> f32 {
    let ems: f32 = label
        .chars()
        .map(|c| match c {
            ' ' => 0.3,
            c if (c as u32) >= 0x2E80 => 1.0,
            c if c.is_uppercase() || c.is_ascii_digit() => 0.7,
            'i' | 'l' | 'j' | 't' | 'f' | 'r' | '.' | ',' => 0.4,
            'm' | 'w' => 0.85,
            _ => 0.58,
        })
        .sum();
    ems * font
}

/// Fit the labels into a control `control_w` wide: equal parts, as the system draws it, with the padding then the
/// font shrunk as far as needed; when even that does not fit, parts as wide as their labels need and what is left
/// shared out, so no label is ever cut.
pub(crate) fn tabs_fit(control_w: f32, labels: &[&str]) -> TabsFit {
    let n = labels.len().max(1) as f32;
    let inner = (control_w - 2.0 * TABS_INSET - TABS_GAP * (n - 1.0)).max(0.0);
    let part = inner / n;
    let widest = |font: f32| labels.iter().map(|l| label_w(l, font)).fold(0.0_f32, f32::max);
    // The system's size, with as much padding as there is room for.
    let room = (part - widest(TABS_FONT)) / 2.0;
    if room >= TABS_PAD_MIN {
        return TabsFit { font: TABS_FONT, pad: room.min(TABS_PAD), parts: vec![part; labels.len()] };
    }
    // A smaller size, the least padding.
    let at_one = widest(1.0);
    let font = if at_one > 0.0 { ((part - 2.0 * TABS_PAD_MIN) / at_one).min(TABS_FONT) } else { TABS_FONT };
    if font >= TABS_FONT_MIN {
        let font = (font * 2.0).floor() / 2.0;
        return TabsFit { font, pad: TABS_PAD_MIN, parts: vec![part; labels.len()] };
    }
    // Parts by what their labels need at the least size, what is left shared equally.
    let need: Vec<f32> = labels.iter().map(|l| label_w(l, TABS_FONT_MIN) + 2.0 * TABS_PAD_MIN).collect();
    let spare = (inner - need.iter().sum::<f32>()) / n;
    if spare >= 0.0 {
        return TabsFit { font: TABS_FONT_MIN, pad: TABS_PAD_MIN, parts: need.iter().map(|w| w + spare).collect() };
    }
    // Narrower than any panel can be: shrink everything in proportion.
    let scale = inner / need.iter().sum::<f32>();
    TabsFit { font: TABS_FONT_MIN * scale, pad: TABS_PAD_MIN * scale, parts: need.iter().map(|w| w * scale).collect() }
}

// What floats along the top of the board (TestFlight 0.36.1, items 1, 2 and 6).

/// The room kept between something floating in the top row and the meeting's card or the actions beside it.
pub(crate) const TOP_GAP: f32 = 12.0;

/// The widest slot inside the board's band (`band` taken from the left and the right of a screen `w` wide) that is
/// centred on `centre`, the middle of the board as it is seen: between the panels when one is out, the whole width
/// when none is (TestFlight 0.36.2, item 1). What is laid out centred in it is centred on the board, not on the band,
/// which the rail on one side only would pull off the middle. As (from the left, from the right).
pub(crate) fn centred_slot(w: f32, band: (f32, f32), centre: f32) -> (f32, f32) {
    let half = (centre - band.0).min(w - band.1 - centre).max(0.0);
    (centre - half, w - centre - half)
}

/// Where something `need` wide floats along the top of the board: in the row of the bars, between the meeting's
/// card and the actions (and inside the board's band, `band` taken from the left and the right), when it fits
/// there; otherwise under the bars, across the band. `true` when it goes under. Without a card or actions (a page
/// open, a compact window) only the band counts. Either way the slot is centred on `centre`, the middle of the board
/// as it is seen (see [`centred_slot`]), so the pills along the top all sit on one line down the board's middle;
/// under the bars, a band too lopsided to hold `need` about it gives the whole band instead.
pub(crate) fn top_row(w: f32, band: (f32, f32), centre: f32, card_right: Option<f32>, actions_left: Option<f32>, need: f32) -> (f32, f32, bool) {
    let left = band.0.max(card_right.map_or(0.0, |r| r + TOP_GAP));
    let right = band.1.max(actions_left.map_or(0.0, |x| w - x + TOP_GAP));
    let (l, r) = centred_slot(w, (left, right), centre);
    if w - l - r >= need {
        return (l, r, false);
    }
    let (l, r) = centred_slot(w, band, centre);
    if w - l - r >= need {
        (l, r, true)
    } else {
        (band.0, band.1, true)
    }
}

/// The actions' glass at the top right (ipad.rs `ipad_actions`): its round buttons, the hairlines between groups and
/// the padding, as it lays them out. The transcript panel starts as wide as this (6A).
pub(crate) const ACTIONS_PAD: f32 = 4.0;
pub(crate) const ACTIONS_GAP: f32 = 2.0;
pub(crate) const ACTIONS_BUTTON: f32 = 44.0;
/// A hairline, 1 wide with 4 either side.
pub(crate) const ACTIONS_RULE: f32 = 9.0;

pub(crate) fn actions_w(buttons: usize, rules: usize) -> f32 {
    let items = buttons + rules;
    2.0 * ACTIONS_PAD + buttons as f32 * ACTIONS_BUTTON + rules as f32 * ACTIONS_RULE + items.saturating_sub(1) as f32 * ACTIONS_GAP
}

/// What the summary's foot on the iPad says, in order of what matters most.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FootStatus {
    /// Writing, with how far.
    Busy,
    /// A short note, such as "Copied as plain text".
    Note,
    /// The meeting has moved on since it was written: the foot's warning pill, which writes it again.
    Stale,
    /// When it was written.
    Written,
    Nothing,
}

pub(crate) fn foot_status(busy: bool, note: bool, stale: bool, written: bool) -> FootStatus {
    match () {
        _ if busy => FootStatus::Busy,
        _ if note => FootStatus::Note,
        _ if stale => FootStatus::Stale,
        _ if written => FootStatus::Written,
        _ => FootStatus::Nothing,
    }
}

/// The foot's sizes: its padding either side, the gap between its parts, a button, the regenerate pill's padding,
/// glyph and gap, and its text size.
pub(crate) const FOOT_PAD: f32 = 10.0;
pub(crate) const FOOT_GAP: f32 = 6.0;
pub(crate) const FOOT_BUTTON: f32 = 40.0;
pub(crate) const FOOT_PILL_CHROME: f32 = 10.0 + 16.0 + 6.0 + 12.0;
pub(crate) const FOOT_FONT: f32 = 12.5;

/// The width the foot's status text has in a panel `panel_w` wide, beside the copy and edit buttons (with a
/// button on the left when there is one, or in the pill when `pill`).
pub(crate) fn foot_text_w(panel_w: f32, left_button: bool, pill: bool) -> f32 {
    let right = 2.0 * FOOT_BUTTON + 4.0;
    let mut w = panel_w - 2.0 * FOOT_PAD - right - FOOT_GAP;
    if left_button {
        w -= FOOT_BUTTON + FOOT_GAP + 2.0;
    }
    if pill {
        w -= FOOT_PILL_CHROME;
    }
    w
}

/// How many lines `text` takes at `font` in `w`, broken at spaces (and anywhere in CJK), as `label_w` measures.
pub(crate) fn lines_in(text: &str, font: f32, w: f32) -> usize {
    let mut lines = 1;
    let mut at = 0.0_f32;
    let mut word = String::new();
    let place = |piece: &str, lines: &mut usize, at: &mut f32| {
        let pw = label_w(piece, font);
        if *at > 0.0 && *at + pw > w {
            *lines += 1;
            *at = label_w(piece.trim_start(), font);
        } else {
            *at += pw;
        }
    };
    for c in text.chars() {
        if c == ' ' {
            word.push(c);
            place(&word, &mut lines, &mut at);
            word.clear();
        } else if (c as u32) >= 0x2E80 {
            if !word.is_empty() {
                place(&word, &mut lines, &mut at);
                word.clear();
            }
            place(&c.to_string(), &mut lines, &mut at);
        } else {
            word.push(c);
        }
    }
    if !word.is_empty() {
        place(&word, &mut lines, &mut at);
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Typing in the panel, its field is above the keyboard whatever the panel is: the side sheet at 1376 x 1032
    /// across, the keyboard from y = 535, made shorter; a card low down moved up, its size kept; at 1133 x 744 with the
    /// keyboard from y = 316, the sheet still tall enough for its field and the bar over it; with less, over the bars.
    /// Clear of the keyboard, or with none, as it is.
    #[test]
    fn typing_in_the_panel_keeps_its_field_above_the_keyboard() {
        let (big, kb) = (stage(1376.0, 1032.0), 1032.0 - 535.0);
        let sheet = Rect::new(1376.0 - M - SHEET_W, big.top, SHEET_W, big.floor() - big.top);
        let shown = above_keyboard(sheet, 1032.0, kb, big.top, 32.0);
        assert_eq!(shown, Rect { h: 535.0 - GAP - big.top, ..sheet }, "shorter, its top where it was");
        assert!(shown.bottom() <= 535.0 - GAP);
        let card = Rect::new(900.0, 600.0, 380.0, 300.0);
        assert_eq!(above_keyboard(card, 1032.0, kb, big.top, 32.0), Rect { y: 535.0 - GAP - 300.0, ..card }, "moved up, as big");
        let high = Rect::new(900.0, 100.0, 380.0, 300.0);
        assert_eq!(above_keyboard(high, 1032.0, kb, big.top, 32.0), high, "clear of it already");
        assert_eq!(above_keyboard(sheet, 1032.0, 0.0, big.top, 32.0), sheet, "no keyboard");

        let small = stage(1133.0, 744.0);
        let sheet = Rect::new(1133.0 - M - SHEET_W, small.top, SHEET_W, small.floor() - small.top);
        let shown = above_keyboard(sheet, 744.0, 744.0 - 316.0, small.top, 32.0);
        assert_eq!((shown.y, shown.bottom()), (small.top, 316.0 - GAP));
        assert!(shown.h >= KEYBOARD_LEAST, "the field and the bar over it: {shown:?}");
        // The keyboard higher still: over the bars, as far as the safe area.
        let shown = above_keyboard(sheet, 744.0, 744.0 - 244.0, small.top, 32.0);
        assert_eq!((shown.y, shown.bottom()), (32.0, 244.0 - GAP));
        // 188 is the least: with exactly 184 under the bars, over them too.
        assert_eq!(KEYBOARD_LEAST, 188.0);
        let limit = small.top + 184.0;
        let shown = above_keyboard(sheet, 744.0, 744.0 - limit - GAP, small.top, 32.0);
        assert_eq!((shown.y, shown.bottom()), (32.0, limit), "184 is too little");
    }

    /// The 11" iPad as the round 9b demo lays it out: the dock 528 wide at the bottom, the bars along the top, the
    /// pen rail docked left.
    fn stage(w: f32, h: f32) -> Stage {
        let dock = Rect::new((w - 528.0) / 2.0, h - 20.0 - 54.0, 528.0, 54.0);
        Stage { w, h, top: 92.0, dock, bars: vec![Rect::new(20.0, 34.0, 172.0, 46.0), Rect::new(w - 234.0, 36.0, 214.0, 46.0)], rail: Some((Rect::new(14.0, 200.0, 68.0, 470.0), true)), map_shown: true, folded: false, sheet_w: SHEET_W, edge: M }
    }

    fn landscape() -> Stage {
        stage(1180.0, 820.0)
    }

    fn clear(s: &Stage, l: &Layout) {
        let p = shown_panel(s, &l.panel);
        let d = dock_rect(s, &l.panel);
        let m = map_rect(&l.map);
        assert!(!hits(&p, &d, 0.0), "the panel {p:?} is over the dock {d:?}");
        assert!(!hits(&m, &d, 0.0), "the map {m:?} is over the dock {d:?}");
        assert!(!hits(&m, &p, 0.0), "the map {m:?} is over the panel {p:?}");
        for r in [p, m] {
            assert!(r.x >= 0.0 && r.right() <= s.w && r.y >= 0.0 && r.bottom() <= s.h, "{r:?} off the screen");
        }
    }

    #[test]
    fn a_first_run_puts_the_card_bottom_right_and_the_map_bottom_left() {
        let s = landscape();
        let l = defaults(&s);
        assert_eq!(l.panel.card, Rect::new(1180.0 - 18.0 - 316.0, 746.0 - 18.0 - 324.0, 316.0, 324.0));
        assert_eq!(l.panel.card.y, 404.0, "as the demo's");
        assert_eq!((l.map.x, l.map.w, map_h(l.map.w)), (M, 132.0, 84.0));
        // The map is clear of the dock across, so it goes down to the floor.
        assert_eq!(map_rect(&l.map).bottom(), 820.0 - M);
        clear(&s, &l);
        // Upright, the map is above the dock's top, which reaches across under it.
        let p = stage(820.0, 1180.0);
        let l = defaults(&p);
        assert_eq!((l.panel.card.w, l.panel.card.h), (300.0, 398.0));
        assert_eq!(map_rect(&l.map).bottom(), p.dock.y - GAP);
        clear(&p, &l);
    }

    #[test]
    fn a_panel_let_go_at_a_side_becomes_a_sheet_and_the_dock_moves_over() {
        let s = landscape();
        let l = defaults(&s);
        let t = panel_target(&s, &l.panel, Rect::new(1000.0, 300.0, 316.0, 324.0), (1150.0, 320.0));
        assert_eq!(t.label, Some(Label::SideSheet));
        assert_eq!(t.rect, Rect::new(1180.0 - M - 320.0, 92.0, 320.0, 820.0 - M - 92.0));
        let mut l2 = l;
        drop_panel(&s, &mut l2, &t);
        assert_eq!(l2.panel.mode, Mode::Sheet);
        // The dock centres in what the sheet leaves.
        let d = dock_rect(&s, &l2.panel);
        assert_eq!(d.centre().0, (1180.0 - M - 320.0) / 2.0);
        clear(&s, &l2);
        // At the left the same, the dock centred to its right.
        let t = panel_target(&s, &l.panel, Rect::new(10.0, 300.0, 316.0, 324.0), (20.0, 320.0));
        let mut l3 = l;
        drop_panel(&s, &mut l3, &t);
        assert_eq!((l3.panel.mode, l3.panel.side), (Mode::Sheet, Side::Left));
        assert_eq!(dock_rect(&s, &l3.panel).centre().0, (M + 320.0 + 1180.0) / 2.0);
        // The map, at the bottom left, is moved off the sheet to its edge.
        assert!(map_rect(&l3.map).x >= M + 320.0 + GAP - 0.01, "{:?}", l3.map);
        clear(&s, &l3);
    }

    #[test]
    fn upright_a_side_sheet_does_not_fit_and_the_bottom_sheet_is_offered() {
        let s = stage(820.0, 1180.0);
        assert!(!s.sheet_fits(SHEET_W));
        let l = defaults(&s);
        let t = panel_target(&s, &l.panel, Rect::new(600.0, 400.0, 300.0, 398.0), (800.0, 500.0));
        assert_eq!((t.label, t.drop), (Some(Label::BottomSheet), Drop::Bottom));
        let mut l2 = l;
        drop_panel(&s, &mut l2, &t);
        let r = panel_rect(&s, &l2.panel);
        assert_eq!((r.x, r.w, r.bottom()), (M, 820.0 - 2.0 * M, s.dock.y - GAP));
        assert_eq!(r.h, 420.0);
        // The map goes up above it.
        assert!(map_rect(&l2.map).bottom() <= r.y - GAP + 0.01, "{:?}", l2.map);
        clear(&s, &l2);
        // Narrow, it is always the bottom sheet.
        let n = stage(590.0, 820.0);
        let mut l3 = defaults(&n);
        assert_eq!(l3.panel.mode, Mode::Bottom);
        let t = panel_target(&n, &l3.panel, Rect::new(100.0, 100.0, 300.0, 300.0), (200.0, 200.0));
        drop_panel(&n, &mut l3, &t);
        assert_eq!(l3.panel.mode, Mode::Bottom);
        clear(&n, &l3);
    }

    #[test]
    fn a_card_near_a_corner_snaps_there_and_far_from_all_stays_where_dropped() {
        let s = landscape();
        let l = defaults(&s);
        // Near the top right: there, at its own size, under the bars.
        let t = panel_target(&s, &l.panel, Rect::new(820.0, 120.0, 316.0, 324.0), (980.0, 130.0));
        assert_eq!(t.label, Some(Label::Corner));
        assert_eq!(t.rect, Rect::new(1180.0 - M - 316.0, 92.0, 316.0, 324.0));
        // Near the bottom left, beside the dock: above the floor, as it does not reach the dock across.
        let t = panel_target(&s, &l.panel, Rect::new(30.0, 470.0, 280.0, 300.0), (170.0, 480.0));
        assert_eq!(t.rect, Rect::new(M, 820.0 - M - 300.0, 280.0, 300.0));
        // In the middle, nothing: it stays.
        let r = Rect::new(430.0, 200.0, 316.0, 300.0);
        let t = panel_target(&s, &l.panel, r, (588.0, 210.0));
        assert_eq!((t.label, t.rect), (None, r));
        let mut l2 = l;
        drop_panel(&s, &mut l2, &t);
        assert_eq!(l2.panel.card, r);
        clear(&s, &l2);
    }

    #[test]
    fn a_card_dropped_over_the_dock_is_pushed_off_it_and_never_grows_under_it() {
        let s = landscape();
        let mut l = defaults(&s);
        let t = Target { rect: Rect::new(450.0, 500.0, 316.0, 324.0), label: None, drop: Drop::Card(Rect::new(450.0, 500.0, 316.0, 324.0)) };
        drop_panel(&s, &mut l, &t);
        clear(&s, &l);
        assert!(l.panel.card.bottom() <= s.dock.y - GAP + 0.01 || l.panel.card.right() <= s.dock.x - GAP + 0.01 || l.panel.card.x >= s.dock.right() + GAP - 0.01, "{:?}", l.panel.card);
        // Its bottom edge dragged down over the dock stops above it.
        let p = Panel { card: Rect::new(450.0, 200.0, 316.0, 300.0), ..l.panel };
        let grown = resize_panel(&s, &p, Handle::Bottom, 0.0, 400.0);
        assert_eq!(grown.card.bottom(), s.dock.y - GAP);
        // Beside the dock it may reach the floor.
        let p = Panel { card: Rect::new(866.0, 200.0, 300.0, 300.0), ..l.panel };
        assert_eq!(resize_panel(&s, &p, Handle::BottomRight, 0.0, 900.0).card.bottom(), 820.0 - M);
    }

    #[test]
    fn resizing_keeps_to_the_limits_and_the_left_edge_keeps_the_right_one() {
        let s = landscape();
        let p = defaults(&s).panel;
        let wider = resize_panel(&s, &p, Handle::Left, -100.0, 0.0);
        assert_eq!((wider.card.w, wider.card.right()), (416.0, p.card.right()));
        let narrowest = resize_panel(&s, &p, Handle::Left, 500.0, 0.0);
        assert_eq!(narrowest.card.w, PANEL_MIN_W);
        let widest = resize_panel(&s, &p, Handle::BottomLeft, -1000.0, -1000.0);
        assert_eq!((widest.card.w, widest.card.h), (PANEL_MAX_W, PANEL_MIN_H));
        // The right edge stops at the screen's margin.
        assert!(resize_panel(&s, &p, Handle::Right, 400.0, 0.0).card.right() <= 1180.0 - M + 0.01);
        // A sheet's inner edge: wider to the left for a right sheet, up to what leaves the dock its room.
        let sheet = Panel { mode: Mode::Sheet, ..p };
        assert_eq!(resize_panel(&s, &sheet, Handle::Left, -60.0, 0.0).sheet_w, 380.0);
        assert_eq!(resize_panel(&s, &sheet, Handle::Left, -600.0, 0.0).sheet_w, SHEET_MAX_W.min(1180.0 - 528.0 - 2.0 * M - GAP - 8.0));
        let bottom = Panel { mode: Mode::Bottom, ..p };
        assert_eq!(resize_panel(&s, &bottom, Handle::Top, 0.0, -1000.0).bottom_h, s.dock.y - GAP - 92.0);
        assert_eq!(resize_panel(&s, &bottom, Handle::Top, 0.0, 1000.0).bottom_h, BOTTOM_MIN_H);
    }

    #[test]
    fn the_map_snaps_to_corners_under_the_rail_and_beside_the_panel_and_follows_them() {
        let s = landscape();
        let l = defaults(&s);
        let (w, h) = (132.0, 84.0);
        // Under the rail.
        let t = map_target(&s, &l, Rect::new(30.0, 640.0, w, h));
        assert_eq!(t.label, Some(Label::UnderTools));
        assert_eq!((t.rect.x, t.rect.y), (14.0, 670.0 + GAP));
        let mut l2 = l;
        drop_map(&s, &mut l2, &t);
        assert_eq!(l2.map.snap, Snap::Rail);
        // The rail moves up: the map follows.
        let moved = Stage { rail: Some((Rect::new(14.0, 120.0, 68.0, 470.0), true)), ..s.clone() };
        settle(&moved, &mut l2, Mover::Nothing);
        assert_eq!((l2.map.x, l2.map.y), (14.0, 590.0 + GAP));
        // Before the rail is placed (the first frame) the map stays, still held to it.
        let unplaced = Stage { rail: None, ..s.clone() };
        settle(&unplaced, &mut l2, Mover::Nothing);
        assert_eq!((l2.map.snap, l2.map.y), (Snap::Rail, 590.0 + GAP));
        // Beside the panel, bottoms level.
        let pr = panel_rect(&s, &l.panel);
        let t = map_target(&s, &l, Rect::new(pr.x - 150.0, pr.bottom() - 90.0, w, h));
        assert_eq!(t.label, Some(Label::BesidePanel));
        assert_eq!((t.rect.right(), t.rect.bottom()), (pr.x - GAP, pr.bottom()));
        let mut l3 = l;
        drop_map(&s, &mut l3, &t);
        // The panel moves up by 100: the map with it.
        l3.panel.card.y -= 100.0;
        settle(&s, &mut l3, Mover::Panel);
        assert_eq!(map_rect(&l3.map).bottom(), l3.panel.card.bottom());
        clear(&s, &l3);
        // Near the top left corner.
        let t = map_target(&s, &l, Rect::new(100.0, 110.0, w, h));
        assert_eq!((t.label, t.rect.x, t.rect.y), (Some(Label::Corner), M, 92.0));
        // Far from all of them, where it is.
        let r = Rect::new(500.0, 400.0, w, h);
        assert_eq!(map_target(&s, &l, r).label, None);
    }

    #[test]
    fn what_is_moved_wins_and_the_other_gives_way() {
        let s = landscape();
        let mut l = defaults(&s);
        // The map dropped over the card: the card moves aside.
        let card = l.panel.card;
        let t = Target { rect: Rect::new(card.x + 40.0, card.y + 40.0, 132.0, 84.0), label: None, drop: Drop::Map(Snap::None) };
        drop_map(&s, &mut l, &t);
        assert_eq!((l.map.x, l.map.y), (card.x + 40.0, card.y + 40.0), "the map stays where it was put");
        assert_ne!(l.panel.card, card);
        clear(&s, &l);
        // The card dropped over the map: the map moves aside.
        let mut l = defaults(&s);
        let m = map_rect(&l.map);
        let t = Target { rect: Rect::new(M, m.y - 100.0, 300.0, 240.0), label: None, drop: Drop::Card(Rect::new(M, m.y - 100.0, 300.0, 240.0)) };
        drop_panel(&s, &mut l, &t);
        clear(&s, &l);
        // A map with nowhere to go folds into its chip.
        let tiny = Stage { w: 1180.0, h: 820.0, top: 92.0, dock: Rect::new(14.0, 100.0, 1152.0, 706.0), bars: vec![], rail: None, map_shown: true, folded: true, sheet_w: SHEET_W, edge: M };
        let mut l = defaults(&landscape());
        settle(&tiny, &mut l, Mover::Nothing);
        assert!(l.map.chip);
    }

    #[test]
    fn the_map_resizes_from_the_corner_facing_the_board_and_folds_into_a_chip() {
        let s = landscape();
        let mut l = defaults(&s);
        // Low on the left: the corner is the top right; the bottom left stays.
        assert_eq!(map_handle(&s, &l.map), (true, true));
        let before = map_rect(&l.map);
        let big = resize_map(&s, &l.map, 108.0, -60.0);
        let r = map_rect(&big);
        assert_eq!((r.w, r.h, r.x, r.bottom()), (240.0, map_h(240.0), before.x, before.bottom()));
        assert_eq!(resize_map(&s, &l.map, 1000.0, 0.0).w, MAP_MAX_W);
        assert_eq!(resize_map(&s, &l.map, -1000.0, 0.0).w, MAP_MIN_W);
        minimise_map(&s, &mut l);
        assert!(l.map.chip);
        assert_eq!((map_rect(&l.map).x, map_rect(&l.map).bottom()), (before.x, before.bottom()));
        restore_map(&s, &mut l);
        assert_eq!(map_rect(&l.map), before);
    }

    #[test]
    fn the_panel_folds_into_a_tab_that_slides_and_crosses_and_opens_on_its_side() {
        let s = landscape();
        let mut l = defaults(&s);
        fold(&s, &mut l);
        let folded = Stage { folded: true, ..s.clone() };
        let t = tab_rect(&folded, &l.panel);
        assert_eq!((t.x, t.y, t.w, t.h), (1180.0 - 4.0 - TAB_W, 404.0 + TAB_DROP, TAB_W, TAB_H));
        assert_eq!(shown_panel(&folded, &l.panel), t);
        let (side, y) = slide_tab(&folded, t.y, 100.0, -1000.0);
        assert_eq!((side, y), (Side::Left, 92.0));
        l.panel.tab_side = side;
        l.panel.tab_y = y;
        unfold(&s, &mut l);
        assert_eq!((l.panel.card.x, l.panel.card.y), (M, 92.0));
        clear(&s, &l);
        // A sheet folded and brought out on the other side.
        let mut l = defaults(&s);
        l.panel.mode = Mode::Sheet;
        fold(&s, &mut l);
        assert_eq!(l.panel.tab_side, Side::Right);
        l.panel.tab_side = Side::Left;
        unfold(&s, &mut l);
        assert_eq!(l.panel.side, Side::Left);
    }

    #[test]
    fn layouts_are_kept_per_orientation_and_width_and_a_turn_borrows_the_other() {
        assert_eq!(key(1180.0, 820.0), "l-wide");
        assert_eq!(key(820.0, 1180.0), "p-mid");
        assert_eq!(key(787.0, 820.0), "p-mid");
        assert_eq!(key(1366.0, 1024.0), "l-wide");
        assert_eq!(key(590.0, 820.0), "p-narrow");
        let s = landscape();
        let mut saved = Saved::default();
        assert_eq!(saved.recall(&s), defaults(&s), "nothing kept: the first run's");
        let mut l = defaults(&s);
        l.panel.mode = Mode::Sheet;
        l.panel.side = Side::Left;
        l.map.w = 200.0;
        settle(&s, &mut l, Mover::Nothing);
        saved.keep(&s, &l);
        let back = saved.recall(&s);
        assert_eq!((back.panel.mode, back.panel.side, back.map.w), (Mode::Sheet, Side::Left, 200.0));
        assert!((back.panel.card.x - l.panel.card.x).abs() < 0.01 && (back.map.y - l.map.y).abs() < 0.01);
        // Turned upright with nothing kept there: the landscape layout, tidied (no side sheet fits upright).
        let p = stage(820.0, 1180.0);
        let turned = saved.recall(&p);
        assert_eq!(turned.panel.mode, Mode::Float);
        assert_eq!(turned.map.w, 200.0);
        let turned_folded = Stage { folded: false, ..p.clone() };
        clear(&turned_folded, &turned);
        // Kept upright, the upright one is used from then on, and landscape keeps its own.
        let mut up = turned;
        up.panel.mode = Mode::Bottom;
        saved.keep(&p, &up);
        assert_eq!(saved.recall(&p).panel.mode, Mode::Bottom);
        assert_eq!(saved.recall(&s).panel.mode, Mode::Sheet);
        // Through the settings and back; damaged values are dropped, missing ones are the defaults.
        assert_eq!(Saved::from_value(&saved.to_value()), saved);
        assert_eq!(Saved::from_value(&serde_json::Value::Null), Saved::default());
        let read = Saved::from_value(&serde_json::json!({ "autoHide": true, "layouts": { "l-wide": { "mode": "bottom" }, "p-mid": "nonsense" } }));
        assert_eq!(read, Saved::default(), "a layout that does not read drops all, as the settings are a whole");
        let read = Saved::from_value(&serde_json::json!({ "autoHide": true, "layouts": { "l-wide": { "mode": "bottom" } } }));
        assert_eq!(read.layouts["l-wide"].mode, Mode::Bottom);
        assert_eq!(read.layouts["l-wide"].map_w, MAP_W);
    }

    #[test]
    fn every_meeting_starts_with_the_panel_a_full_height_sheet_on_the_right() {
        let s = landscape();
        // A launch, nothing kept: the sheet on the right, from under the bars to the bottom.
        let l = layout_for(&Saved::default(), &s, false);
        assert_eq!((l.panel.mode, l.panel.side, l.panel.tab_side), (Mode::Sheet, Side::Right, Side::Right));
        let r = panel_rect(&s, &l.panel);
        assert_eq!(r, Rect::new(1180.0 - M - SHEET_W, s.top, SHEET_W, 820.0 - M - s.top));
        clear(&s, &l);
        // The last meeting left it a card at the left, a wide sheet or a bottom sheet, kept in the settings: the next
        // launch or meeting starts it as ever, and the map keeps its own place.
        for (mode, side) in [(Mode::Float, Side::Left), (Mode::Sheet, Side::Left), (Mode::Bottom, Side::Right)] {
            let mut moved = defaults(&s);
            moved.panel.mode = mode;
            moved.panel.side = side;
            moved.panel.tab_side = Side::Left;
            moved.panel.sheet_w = 440.0;
            moved.panel.card = Rect::new(120.0, 120.0, 300.0, 300.0);
            moved.map.w = 180.0;
            settle(&s, &mut moved, Mover::Nothing);
            let mut saved = Saved::default();
            saved.keep(&s, &moved);
            let fresh = layout_for(&saved, &s, false);
            assert_eq!(panel_rect(&s, &fresh.panel), r, "{mode:?} {side:?}");
            assert_eq!(fresh.panel.tab_side, Side::Right);
            assert_eq!(fresh.map.w, 180.0);
            clear(&s, &fresh);
            // Moved during this meeting, it stays as moved until the next.
            assert_eq!(layout_for(&saved, &s, true).panel.mode, saved.recall(&s).panel.mode);
        }
        // Upright no side sheet fits beside the dock: the first run's card. In a narrow window: the bottom sheet.
        let p = stage(820.0, 1180.0);
        let up = layout_for(&Saved::default(), &p, false);
        assert_eq!((up.panel.mode, up.panel.card), (Mode::Float, defaults(&p).panel.card));
        let n = stage(590.0, 820.0);
        assert_eq!(layout_for(&Saved::default(), &n, false).panel.mode, Mode::Bottom);
    }

    /// Every locale's three labels, as the tabs show them.
    const LABELS: [[&str; 3]; 12] = [
        ["Transcript", "Summary", "Speakers 12"],
        ["转写", "摘要", "说话人"],
        ["逐字稿", "摘要", "說話者"],
        ["Mitschrift", "Zusammenfassung", "Sprecher"],
        ["Transcripción", "Resumen", "Oradores"],
        ["Transcription", "Résumé", "Intervenants"],
        ["Trascrizione", "Riepilogo", "Interlocutori"],
        ["文字起こし", "要約", "話者"],
        ["기록", "요약", "화자"],
        ["Transcrição", "Resumo", "Falantes"],
        ["Расшифровка", "Сводка", "Говорящие"],
        ["Transcript", "Summary", "Speakers"],
    ];

    #[test]
    fn the_tabs_fill_the_panel_less_equal_sides_and_no_label_is_cut_at_any_width() {
        // Every width a card or a side sheet can be, and a little past both ends.
        let mut w = PANEL_MIN_W.min(SHEET_MIN_W) - 20.0;
        while w <= PANEL_MAX_W.max(SHEET_MAX_W) + 20.0 {
            let control = w - 2.0 * TABS_SIDE;
            for labels in LABELS {
                let fit = tabs_fit(control, &labels);
                let inner = control - 2.0 * TABS_INSET - 2.0 * TABS_GAP;
                let sum: f32 = fit.parts.iter().sum();
                assert!((sum - inner).abs() < 0.01, "{w}: the parts {sum} fill the control {inner}");
                for (label, part) in labels.iter().zip(&fit.parts) {
                    let need = label_w(label, fit.font) + 2.0 * fit.pad;
                    assert!(need <= part + 0.01, "{w}: {label:?} needs {need} in {part} ({fit:?})");
                }
                if w >= PANEL_MIN_W {
                    assert!(fit.font >= TABS_FONT_MIN && fit.pad >= TABS_PAD_MIN, "{w}: {labels:?} {fit:?}");
                }
            }
            w += 5.0;
        }
    }

    #[test]
    fn wide_the_tabs_are_the_system_s_equal_parts_and_narrow_they_shrink_before_they_stop_being_equal() {
        let wide = tabs_fit(PANEL_MAX_W - 2.0 * TABS_SIDE, &["Transcript", "Summary", "Speakers 2"]);
        assert_eq!((wide.font, wide.pad), (TABS_FONT, TABS_PAD));
        assert!(wide.parts.windows(2).all(|p| p[0] == p[1]));
        // The narrowest card: English still in equal parts, smaller.
        let narrow = tabs_fit(PANEL_MIN_W - 2.0 * TABS_SIDE, &["Transcript", "Summary", "Speakers"]);
        assert!(narrow.parts.windows(2).all(|p| p[0] == p[1]), "{narrow:?}");
        assert!(narrow.font < TABS_FONT && narrow.font >= TABS_FONT_MIN, "{narrow:?}");
        // German's long word takes a wider part rather than being cut.
        let de = tabs_fit(PANEL_MIN_W - 2.0 * TABS_SIDE, &["Mitschrift", "Zusammenfassung", "Sprecher"]);
        assert!(de.parts[1] > de.parts[0] && de.parts[1] > de.parts[2], "{de:?}");
    }

    /// Each language's interface, to measure its words.
    const FTL: [(&str, &str); 11] = [
        ("en", include_str!("../i18n/en.ftl")),
        ("zh-Hans", include_str!("../i18n/zh-Hans.ftl")),
        ("zh-Hant", include_str!("../i18n/zh-Hant.ftl")),
        ("ja", include_str!("../i18n/ja.ftl")),
        ("ko", include_str!("../i18n/ko.ftl")),
        ("es", include_str!("../i18n/es.ftl")),
        ("fr", include_str!("../i18n/fr.ftl")),
        ("de", include_str!("../i18n/de.ftl")),
        ("pt", include_str!("../i18n/pt.ftl")),
        ("ru", include_str!("../i18n/ru.ftl")),
        ("it", include_str!("../i18n/it.ftl")),
    ];

    /// A one-line message in a language, or English's.
    fn said(lang: &str, id: &str) -> String {
        let find = |source: &str| source.lines().find_map(|l| l.strip_prefix(&format!("{id} = ")).map(str::to_string));
        FTL.iter().find(|(c, _)| *c == lang).and_then(|(_, s)| find(s)).or_else(|| find(FTL[0].1)).unwrap_or_else(|| panic!("no {id}"))
    }

    /// The 13" iPad's actions: replay, share, present, float, export, a hairline and the transcript's.
    const ACTIONS_13: f32 = 293.0;

    #[test]
    fn the_actions_are_as_wide_as_they_are_laid_out() {
        assert_eq!(actions_w(6, 1), ACTIONS_13, "4 + 6 × 44 + 9 + 6 × 2 + 4, as the mockup measured it");
        assert_eq!(actions_w(5, 1), 247.0, "without Float (a desktop laid out as the iPad)");
        assert_eq!(actions_w(5, 0), 236.0, "compact: no transcript button, no hairline");
    }

    #[test]
    fn the_side_sheet_starts_as_wide_as_the_actions_and_under_them() {
        // The 13" iPad, landscape: the actions 24 from the right, 293 wide.
        let mut s = stage(1376.0, 1032.0);
        s.dock = Rect::new((1376.0 - 528.0) / 2.0, 1032.0 - 20.0 - 54.0, 528.0, 54.0);
        s.sheet_w = actions_w(6, 1);
        s.edge = 24.0;
        let l = layout_for(&Saved::default(), &s, false);
        assert_eq!(l.panel.mode, Mode::Sheet);
        let r = panel_rect(&s, &l.panel);
        let actions = Rect::new(1376.0 - 24.0 - ACTIONS_13, 0.0, ACTIONS_13, 44.0);
        assert_eq!((r.x, r.right()), (actions.x, actions.right()), "their edges line up");
        // A narrower set of actions (no Float): the sheet follows, below the least a sheet is resized to.
        s.sheet_w = actions_w(5, 1);
        let l = layout_for(&Saved::default(), &s, false);
        assert_eq!(panel_rect(&s, &l.panel).w, actions_w(5, 1));
        // Resized by hand, it keeps its width, as before.
        let wider = resize_panel(&s, &l.panel, Handle::Left, -60.0, 0.0);
        assert_eq!(wider.sheet_w, actions_w(5, 1) + 60.0);
        let mut saved = Saved::default();
        saved.keep(&s, &Layout { panel: wider, map: l.map });
        assert!((layout_for(&saved, &s, true).panel.sheet_w - wider.sheet_w).abs() < 0.01);
    }

    #[test]
    fn at_the_actions_width_the_tabs_fit_in_every_language() {
        for (lang, _) in FTL {
            let labels = [said(lang, "transcript-2"), said(lang, "summary-2"), said(lang, "speakers")];
            let labels: Vec<&str> = labels.iter().map(String::as_str).collect();
            // The iPad's (with Float), and a desktop laid out as the iPad's, which has no Float: there German
            // shrinks a little past the least size rather than be cut.
            for w in [actions_w(6, 1), actions_w(5, 1)] {
                let fit = tabs_fit(w - 2.0 * TABS_SIDE, &labels);
                if w >= ACTIONS_13 {
                    assert!(fit.font >= TABS_FONT_MIN, "{lang} at {w}: {labels:?} {fit:?}");
                }
                for (label, part) in labels.iter().zip(&fit.parts) {
                    assert!(label_w(label, fit.font) + 2.0 * fit.pad <= part + 0.01, "{lang} at {w}: {label:?} is cut ({fit:?})");
                }
            }
        }
    }

    #[test]
    fn along_the_top_a_notice_keeps_clear_of_the_card_and_the_actions_or_goes_under_them() {
        let w = 1376.0;
        let band = (90.0, 337.0);
        // The board as seen: left of the transcript panel.
        let centre = (w - 337.0 + 8.0) / 2.0;
        let actions = w - 24.0 - ACTIONS_13;
        // The owner's screen: "Concepts", a short card. The notice goes between it and the actions.
        let (l, r, below) = top_row(w, band, centre, Some(25.0 + 300.0), Some(actions), 360.0);
        assert!(!below);
        assert!(l >= 25.0 + 300.0 + TOP_GAP && w - r <= actions - TOP_GAP && w - l - r >= 360.0);
        // A long meeting name with the transcript beside the board: not room enough, so under the bars, in the band.
        let (l, r, below) = top_row(w, (90.0, 337.0), centre, Some(25.0 + 700.0), Some(actions), 360.0);
        assert!(below);
        assert!(l >= 90.0 && r >= 337.0 && w - l - r >= 360.0);
        // Upright, or in split view: the same.
        assert!(top_row(744.0, (20.0, 20.0), 372.0, Some(345.0), Some(744.0 - 20.0 - 247.0), 360.0).2);
        // Whatever the sizes, what stays in the row never reaches under either bar.
        for card in [200.0, 300.0, 420.0, 560.0] {
            for screen in [744.0, 1024.0, 1180.0, 1376.0] {
                let actions = screen - 24.0 - ACTIONS_13;
                let (l, r, below) = top_row(screen, (90.0, 20.0), screen / 2.0, Some(25.0 + card), Some(actions), 240.0);
                if !below {
                    assert!(l >= 25.0 + card + TOP_GAP && screen - r <= actions - TOP_GAP, "{card} {screen}");
                    assert!(screen - l - r >= 240.0);
                }
            }
        }
        // With neither bar (a page open, a compact window), only the band counts.
        let (l, r, below) = top_row(w, band, centre, None, None, 360.0);
        assert!(!below && l >= 90.0 && r >= 337.0);
    }

    #[test]
    fn the_pills_along_the_top_are_centred_on_the_board_as_seen() {
        // TestFlight 0.36.2, item 1: the zoom pill sat between the meeting's card and the actions, which are not
        // as wide as each other, so off the board's middle; and the offers under it, centred on the band, which
        // the rail pulls to the right, somewhere else again.
        let mid = |w: f32, (l, r): (f32, f32)| l + (w - l - r) / 2.0;
        for w in [1024.0_f32, 1180.0, 1376.0] {
            let actions = w - 24.0 - ACTIONS_13;
            for card in [260.0, 340.0] {
                // No panel out: the middle of the screen, though the rail takes 90 from the left only.
                let (l, r, below) = top_row(w, (90.0, 20.0), w / 2.0, Some(25.0 + card), Some(actions), 220.0);
                assert!((mid(w, (l, r)) - w / 2.0).abs() < 0.01, "{w} {card} {below}");
                assert!((mid(w, centred_slot(w, (90.0, 20.0), w / 2.0)) - w / 2.0).abs() < 0.01);
                // The transcript out on the right: the middle of what is left of it.
                let centre = (w - 380.0) / 2.0;
                let (l, r, _) = top_row(w, (90.0, 388.0), centre, Some(25.0 + card), Some(actions), 220.0);
                assert!((mid(w, (l, r)) - centre).abs() < 0.01, "{w} {card}");
                // And never over the rail or the panel.
                assert!(l >= 90.0 && r >= 388.0);
            }
        }
    }

    #[test]
    fn the_summary_foot_says_what_matters_most() {
        assert_eq!(foot_status(true, true, true, true), FootStatus::Busy);
        assert_eq!(foot_status(false, true, true, true), FootStatus::Note, "Copied, over the meeting having moved on");
        assert_eq!(foot_status(false, false, true, true), FootStatus::Stale);
        assert_eq!(foot_status(false, false, false, true), FootStatus::Written);
        assert_eq!(foot_status(false, false, false, false), FootStatus::Nothing);
    }

    #[test]
    fn the_summary_foot_s_words_fit_in_two_lines_in_every_language_at_the_actions_width() {
        // On every iPad the panel starts at the actions' width (6A): 293, Float among them.
        for panel_w in [actions_w(6, 1)] {
            for (lang, _) in FTL {
                let pill = said(lang, "the-meeting-has-moved-on");
                let w = foot_text_w(panel_w, false, true);
                assert!(lines_in(&pill, FOOT_FONT, w) <= 2, "{lang} at {panel_w}: {pill:?} in {w}");
                for id in ["copied-as-plain-text", "copied-the-markdown-source", "writing", "putting-it-together", "writing-part-of"] {
                    let text = said(lang, id).replace("{ $part }", "2").replace("{ $parts }", "3");
                    let w = foot_text_w(panel_w, true, false);
                    assert!(lines_in(&text, FOOT_FONT, w) <= 2, "{lang} at {panel_w}: {text:?} in {w}");
                }
            }
        }
    }

    #[test]
    fn lines_break_at_spaces_and_anywhere_in_cjk() {
        assert_eq!(lines_in("short", 12.5, 200.0), 1);
        let long = "The meeting has moved on";
        assert_eq!(lines_in(long, 12.5, label_w(long, 12.5) + 1.0), 1);
        assert_eq!(lines_in(long, 12.5, label_w("The meeting has", 12.5) + 1.0), 2);
        assert_eq!(lines_in("会议有了新内容", 10.0, 35.0), 3);
    }
}
