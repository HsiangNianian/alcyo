//! The iPad's pen rail (round 9, direction A): where it goes, and what it keeps. A single glass capsule with
//! its grabber inside the long edge that faces the board. It docks to any edge, in the one lane along it that
//! is clear of what else floats there (the dock, the transcript, the map), or floats where it is let go.
//!
//! Only arithmetic lives here, so it can be tested without a window: the screen as rectangles in, the rail's
//! rectangle out. What else floats over the board comes in as [`Zone`]s, built by the layout from where it
//! puts those things (`Workbench::ipad_rail_screen`), so a panel or map placed differently later is avoided
//! without a change here.

use serde::{Deserialize, Serialize};

/// The rail's margin from the screen's sides.
pub(crate) const M: f32 = 14.0;
/// The rail's thickness, upright or lying: a tool (44) and 4 either side (TestFlight 0.36.1, 5A). No grabber is
/// drawn: the glass between the controls moves it ([`Placement::drags`]).
pub(crate) const THICK_V: f32 = 52.0;
pub(crate) const THICK_H: f32 = 52.0;
/// Across the rail, from its edge to its tools.
pub(crate) const INSET: f32 = (THICK_V - TOOL) / 2.0;
/// The minimised rail.
pub(crate) const PUCK: f32 = 54.0;
/// How far zones are kept from, and the shortest stretch of a lane worth docking in.
const PAD: f32 = 10.0;
const MIN_STRETCH: f32 = 150.0;
/// Where a drop docks: this near the left, right, top or bottom.
const SNAP_LEFT: f32 = 90.0;
const SNAP_RIGHT: f32 = 90.0;
const SNAP_TOP: f32 = 150.0;
const SNAP_BOTTOM: f32 = 160.0;
/// A floating rail stays this far below the screen's top.
const FLOAT_TOP: f32 = 30.0;

/// A rectangle on the screen, in points.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub(crate) struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }
    pub fn right(&self) -> f32 {
        self.x + self.w
    }
    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }
    pub fn centre(&self) -> (f32, f32) {
        (self.x + self.w / 2.0, self.y + self.h / 2.0)
    }
    pub fn grown(&self, by: f32) -> Self {
        Self { x: self.x - by, y: self.y - by, w: self.w + 2.0 * by, h: self.h + 2.0 * by }
    }
    pub fn overlaps(&self, o: &Rect) -> bool {
        self.x < o.right() && o.x < self.right() && self.y < o.bottom() && o.y < self.bottom()
    }
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && x <= self.right() && y >= self.y && y <= self.bottom()
    }
}

/// Something the rail keeps clear of. A floor (the dock, the map) also sets the bottom lane's height: the rail
/// docked at the bottom sits above it, never beside it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Zone {
    pub rect: Rect,
    pub floor: bool,
}

/// The screen as the rail sees it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Screen {
    pub w: f32,
    pub h: f32,
    /// Where the band along the top (the meeting's card, the model chip, the actions) ends: the side lanes
    /// start here and the top lane runs along it.
    pub top: f32,
    pub zones: Vec<Zone>,
    /// The bars along the top, which only a floating rail can reach, and keeps 8 pt from.
    pub bars: Vec<Rect>,
}

/// Which edge the rail is docked to, or none.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Edge {
    #[default]
    Left,
    Right,
    Top,
    Bottom,
    Float,
}

impl Edge {
    /// Left and right give a vertical rail, top and bottom a horizontal one; floating keeps what it was.
    pub fn vertical(self, was: bool) -> bool {
        match self {
            Edge::Left | Edge::Right => true,
            Edge::Top | Edge::Bottom => false,
            Edge::Float => was,
        }
    }
}

/// Where the rail, or its puck, sits: its edge and its centre as shares of the screen's width and height. Shares,
/// so a turn of the screen or a resized window puts it somewhere sensible, and the lanes are worked out again.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Spot {
    pub edge: Edge,
    pub cx: f32,
    pub cy: f32,
}

/// The board-facing long side, where the grabber is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Side {
    Left,
    Right,
    Top,
    Bottom,
}

/// The rail placed: its rectangle, its orientation, and how long its content would like to be.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Placement {
    pub rect: Rect,
    pub vertical: bool,
    pub edge: Edge,
    pub natural: f32,
    pub grabber: Side,
}

impl Placement {
    pub fn length(&self) -> f32 {
        if self.vertical { self.rect.h } else { self.rect.w }
    }
    /// Shorter than its content: the middle scrolls.
    pub fn scrolls(&self) -> bool {
        self.length() + 0.5 < self.natural
    }
    /// Whether a press at (x, y) on the screen lands on one of the rail's controls: a tool, a colour, the wheel or
    /// "…". `tools` and `swatches` as the rail shows them, `offset` how far its middle is scrolled (the scroll
    /// handle's, 0 or less). The glass around and between them (the padding, the dividers, either side of the
    /// tools) is not a control.
    pub fn on_control(&self, tools: usize, swatches: usize, offset: f32, x: f32, y: f32) -> bool {
        let r = self.rect;
        if !r.contains(x, y) {
            return false;
        }
        let (along, across) = if self.vertical { (y - r.y, x - r.x) } else { (x - r.x, y - r.y) };
        let thick = if self.vertical { r.w } else { r.h };
        let inset = (thick - TOOL) / 2.0;
        if across < inset || across > inset + TOOL {
            return false;
        }
        let len = self.length();
        // "…", at the far end, does not scroll.
        if along >= len - PAD_ALONG - MORE {
            return along <= len - PAD_ALONG;
        }
        if along < PAD_ALONG {
            return false;
        }
        middle_control(tools, swatches, along - PAD_ALONG - offset)
    }
    /// Whether a press there moves the rail: anywhere on it that is not a control.
    pub fn drags(&self, tools: usize, swatches: usize, offset: f32, x: f32, y: f32) -> bool {
        self.rect.contains(x, y) && !self.on_control(tools, swatches, offset, x, y)
    }
}

/// Whether `at`, along the rail's middle from its start, is on a control: the Hand, the divider after it, the
/// other tools, a divider, the swatches and the wheel, and the divider before "…".
fn middle_control(tools: usize, swatches: usize, at: f32) -> bool {
    if at < 0.0 {
        return false;
    }
    if at < TOOL {
        return true;
    }
    let at = at - TOOL - DIVIDER;
    let rest = tools.saturating_sub(1) as f32 * TOOL;
    if at < 0.0 {
        return false;
    }
    if at < rest {
        return true;
    }
    let at = at - rest - DIVIDER;
    at >= 0.0 && at < (swatches + 1) as f32 * SWATCH
}

pub(crate) fn thickness(vertical: bool) -> f32 {
    if vertical { THICK_V } else { THICK_H }
}

/// The edge a drop at (x, y) docks to: the nearest of those it is close enough to, or none (it floats).
pub(crate) fn edge_at(s: &Screen, x: f32, y: f32) -> Edge {
    let near = [(Edge::Left, x < SNAP_LEFT, x), (Edge::Right, x > s.w - SNAP_RIGHT, s.w - x), (Edge::Top, y < SNAP_TOP, y), (Edge::Bottom, y > s.h - SNAP_BOTTOM, s.h - y)];
    near.into_iter().filter(|(_, close, _)| *close).min_by(|a, b| a.2.total_cmp(&b.2)).map_or(Edge::Float, |(e, _, _)| e)
}

/// An edge's lane for a rail `thick` across: the band it runs in, as the rectangle of the whole run.
pub(crate) fn lane(s: &Screen, edge: Edge, thick: f32) -> Rect {
    match edge {
        Edge::Left => Rect::new(M, s.top, thick, s.h - M - s.top),
        Edge::Right => Rect::new(s.w - M - thick, s.top, thick, s.h - M - s.top),
        Edge::Top => Rect::new(M, s.top, s.w - 2.0 * M, thick),
        Edge::Bottom | Edge::Float => {
            // Above the dock and the map, never beside them.
            let floor = s.zones.iter().filter(|z| z.floor).map(|z| z.rect.y).fold(s.h - M, f32::min);
            Rect::new(M, floor - PAD - thick, s.w - 2.0 * M, thick)
        }
    }
}

/// What is left of the run `from..to` once each blocked stretch is taken out, in order.
pub(crate) fn stretches(from: f32, to: f32, blocked: &[(f32, f32)]) -> Vec<(f32, f32)> {
    let mut blocked: Vec<(f32, f32)> = blocked.iter().copied().filter(|(a, b)| b > a).collect();
    blocked.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out = vec![];
    let mut at = from;
    for (a, b) in blocked {
        if a > at {
            out.push((at, a.min(to)));
        }
        at = at.max(b);
        if at >= to {
            break;
        }
    }
    if at < to {
        out.push((at, to));
    }
    out.into_iter().filter(|(a, b)| b > a).collect()
}

/// Of the stretches, those at least min(natural, 150) long, the one whose middle is nearest `want`; if none is
/// that long, the longest.
pub(crate) fn choose(runs: &[(f32, f32)], natural: f32, want: f32) -> Option<(f32, f32)> {
    let enough = natural.min(MIN_STRETCH);
    let middle = |r: &(f32, f32)| ((r.0 + r.1) / 2.0 - want).abs();
    runs.iter().copied().filter(|r| r.1 - r.0 >= enough).min_by(|a, b| middle(a).total_cmp(&middle(b))).or_else(|| runs.iter().copied().max_by(|a, b| (a.1 - a.0).total_cmp(&(b.1 - b.0))))
}

/// The stretches of an edge's lane nothing floats over, along it.
pub(crate) fn free_runs(s: &Screen, edge: Edge, thick: f32) -> Vec<(f32, f32)> {
    let vertical = matches!(edge, Edge::Left | Edge::Right);
    let band = lane(s, edge, thick);
    let blocked: Vec<(f32, f32)> = s
        .zones
        .iter()
        .map(|z| z.rect.grown(PAD))
        .filter(|z| z.overlaps(&band))
        .map(|z| if vertical { (z.y, z.bottom()) } else { (z.x, z.right()) })
        .collect();
    let (from, to) = if vertical { (band.y, band.bottom()) } else { (band.x, band.right()) };
    stretches(from, to, &blocked)
}

/// The rail docked to `edge`, as near as it can be to centring on `want` along it.
pub(crate) fn dock(s: &Screen, edge: Edge, natural: f32, thick: f32, want: f32) -> Placement {
    let vertical = matches!(edge, Edge::Left | Edge::Right);
    let band = lane(s, edge, thick);
    let from = if vertical { band.y } else { band.x };
    let runs = free_runs(s, edge, thick);
    let (a, b) = choose(&runs, natural, want).unwrap_or((from, from));
    // No stretch of the edge with room for a few tools (a tall panel along it): the rail stands beside what
    // fills the edge instead, floating, rather than shrinking to a stub.
    if b - a < natural.min(MIN_STRETCH) {
        // Below the bars along the top, as a docked rail would be.
        let (cx, cy) = if vertical { (band.x + thick / 2.0, want.max(s.top + natural.min(s.h - s.top - M) / 2.0)) } else { (want, band.y + thick / 2.0) };
        return float(s, vertical, natural, thick, cx, cy);
    }
    let len = natural.min(b - a);
    let start = (want - len / 2.0).clamp(a, b - len);
    let rect = if vertical { Rect::new(band.x, start, thick, len) } else { Rect::new(start, band.y, len, thick) };
    let grabber = match edge {
        Edge::Left => Side::Right,
        Edge::Right => Side::Left,
        Edge::Top => Side::Bottom,
        _ => Side::Top,
    };
    Placement { rect, vertical, edge, natural, grabber }
}

/// The rail floating with its centre as near (cx, cy) as it can be: on the screen, M from each side and 30 from
/// the top, and out of every zone and the top bars, by the smallest move that keeps it on the screen.
pub(crate) fn float(s: &Screen, vertical: bool, natural: f32, thick: f32, cx: f32, cy: f32) -> Placement {
    let (w, h) = if vertical { (thick, natural.min(s.h - FLOAT_TOP - M)) } else { (natural.min(s.w - 2.0 * M), thick) };
    let (x0, y0, x1, y1) = (M, FLOAT_TOP, (s.w - M - w).max(M), (s.h - M - h).max(FLOAT_TOP));
    let mut r = Rect::new((cx - w / 2.0).clamp(x0, x1), (cy - h / 2.0).clamp(y0, y1), w, h);
    let keep: Vec<Rect> = s.zones.iter().map(|z| z.rect.grown(PAD)).chain(s.bars.iter().map(|b| b.grown(8.0))).collect();
    for _ in 0..6 {
        let Some(z) = keep.iter().find(|z| z.overlaps(&r)) else { break };
        let moves = [(z.x - r.right(), 0.0), (z.right() - r.x, 0.0), (0.0, z.y - r.bottom()), (0.0, z.bottom() - r.y)];
        let best = moves
            .into_iter()
            .filter(|(dx, dy)| {
                let (x, y) = (r.x + dx, r.y + dy);
                x >= x0 - 0.01 && x <= x1 + 0.01 && y >= y0 - 0.01 && y <= y1 + 0.01
            })
            .min_by(|a, b| (a.0.abs() + a.1.abs()).total_cmp(&(b.0.abs() + b.1.abs())));
        let Some((dx, dy)) = best else { break };
        r.x += dx;
        r.y += dy;
    }
    let (rx, ry) = r.centre();
    let grabber = match vertical {
        true if rx < s.w / 2.0 => Side::Right,
        true => Side::Left,
        false if ry > s.h / 2.0 => Side::Top,
        false => Side::Bottom,
    };
    Placement { rect: r, vertical, edge: Edge::Float, natural, grabber }
}

/// Where a spot puts a rail (or the puck) `natural` long, `thick` across.
pub(crate) fn place(s: &Screen, spot: Spot, vertical: bool, natural: f32, thick: f32) -> Placement {
    let (cx, cy) = (spot.cx * s.w, spot.cy * s.h);
    match spot.edge {
        Edge::Float => float(s, vertical, natural, thick, cx, cy),
        edge @ (Edge::Left | Edge::Right) => dock(s, edge, natural, thick, cy),
        edge => dock(s, edge, natural, thick, cx),
    }
}

/// A popover at `r`, moved up off every floor it would cover (the dock, a map low on the screen), and 10 above it,
/// but no higher than `min_y`.
pub(crate) fn clear_of_floors(s: &Screen, mut r: Rect, min_y: f32) -> Rect {
    for _ in 0..2 {
        for z in s.zones.iter().filter(|z| z.floor) {
            let z = z.rect.grown(PAD);
            if r.overlaps(&z) {
                r.y = (z.y - r.h).max(min_y);
            }
        }
    }
    r
}

/// The spot a rectangle let go at stands for: docked to the edge the pointer is near, centred where it was.
pub(crate) fn spot_for(s: &Screen, pointer: (f32, f32), rect: Rect) -> Spot {
    let (cx, cy) = rect.centre();
    Spot { edge: edge_at(s, pointer.0, pointer.1), cx: cx / s.w.max(1.0), cy: cy / s.h.max(1.0) }
}

/// The spot of a placement as it stands.
pub(crate) fn spot_of(s: &Screen, p: &Placement) -> Spot {
    let (cx, cy) = p.rect.centre();
    Spot { edge: p.edge, cx: cx / s.w.max(1.0), cy: cy / s.h.max(1.0) }
}

/// The rail's content along its length: padding (8), the Hand (44) and a divider (13) after it, the other tools
/// (44 each), a divider, the swatches and the wheel (34 each), a divider, "…" (38), padding.
pub(crate) const PAD_ALONG: f32 = 8.0;
pub(crate) const TOOL: f32 = 44.0;
pub(crate) const SWATCH: f32 = 34.0;
pub(crate) const DIVIDER: f32 = 13.0;
pub(crate) const MORE: f32 = 38.0;

/// The scrolling middle's length: the tools (the Hand among them) with the divider after the Hand, a divider,
/// swatches with the wheel, and the divider before "…".
pub(crate) fn middle_length(tools: usize, swatches: usize) -> f32 {
    tools as f32 * TOOL + DIVIDER + DIVIDER + (swatches + 1) as f32 * SWATCH + DIVIDER
}

/// How far along the rail's middle the `i`th tool's centre is: the Hand first, the others after its divider.
pub(crate) fn tool_centre(i: usize) -> f32 {
    i as f32 * TOOL + if i > 0 { DIVIDER } else { 0.0 } + TOOL / 2.0
}

/// What one touch on the board does: works the tool in hand, or moves the board (a tap on it selects, as ever).
/// Two fingers always pan and zoom, whatever is in hand; that is not decided here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Touch {
    Tool,
    Move,
}

/// One finger or the Pencil (`pencil`), with `tool` in hand and "Draw with finger" off (`pencil_only`) or on.
/// The Hand moves the board with either, whatever the setting; any other tool is the Pencil's, and a finger's
/// too only when fingers may draw.
pub(crate) fn one_touch(tool: Tool, pencil: bool, pencil_only: bool) -> Touch {
    if tool == Tool::Hand {
        Touch::Move
    } else if pencil || !pencil_only {
        Touch::Tool
    } else {
        Touch::Move
    }
}

pub(crate) fn natural_length(tools: usize, swatches: usize) -> f32 {
    PAD_ALONG + middle_length(tools, swatches) + MORE + PAD_ALONG
}

// What the pens keep, per device (round 9 §8).

/// A tool on the rail.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Tool {
    /// Moves the board and selects, never marks it: alone at the top of the rail, above a divider.
    Hand,
    Lasso,
    #[default]
    Pen,
    Pencil,
    Highlighter,
    Eraser,
    Crop,
}

impl Tool {
    pub fn inks(self) -> bool {
        matches!(self, Tool::Pen | Tool::Pencil | Tool::Highlighter)
    }
    /// The widths offered, in points; the third is the default.
    pub fn widths(self) -> [f32; 5] {
        match self {
            Tool::Highlighter => [10.0, 14.0, 18.0, 24.0, 30.0],
            Tool::Eraser => [8.0, 14.0, 20.0, 28.0, 36.0],
            _ => [1.5, 2.5, 4.0, 6.0, 9.0],
        }
    }
}

/// The tool the eraser toggle (a Pencil's double tap) takes up: the eraser, or with the eraser in hand the tool from
/// before it, `before`, else the last ink.
pub(crate) fn eraser_toggled(now: Option<Tool>, before: Option<Tool>, last_ink: Tool) -> Tool {
    if now == Some(Tool::Eraser) {
        before.filter(|t| *t != Tool::Eraser).unwrap_or(last_ink)
    } else {
        Tool::Eraser
    }
}

fn default_true() -> bool {
    true
}

/// An ink tool's own colour (as the board keeps it: the light theme's), width, opacity and pressure/taper dynamics.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct InkSetting {
    pub color: u32,
    pub width: f32,
    pub opacity: f32,
    #[serde(default = "default_true")]
    pub pressure: bool,
}

/// The four quick colours, as the board keeps them: black (white in the dark), red, blue and yellow.
/// How much lighter one colour is than another, as WCAG measures it: 1 for the same, 21 for black on white.
pub(crate) fn contrast(a: u32, b: u32) -> f32 {
    let lum = |c: u32| {
        let ch = |v: u32| {
            let v = v as f32 / 255.0;
            if v <= 0.039_28 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * ch((c >> 16) & 0xff) + 0.7152 * ch((c >> 8) & 0xff) + 0.0722 * ch(c & 0xff)
    };
    let (x, y) = (lum(a), lum(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

/// A tool drawn in its ink on the rail's glass (`ground`) needs a thin edge to be seen: a light ink on the light
/// glass, a dark one on the dark.
pub(crate) fn needs_edge(ink: u32, ground: u32) -> bool {
    contrast(ink, ground) < 1.8
}

pub(crate) const QUICK: [u32; 4] = [0x1e_1e_1e, 0xe0_31_31, 0x19_71_c2, 0xf5_9f_00];
/// The pencil's grey, as the board keeps it.
pub(crate) const PENCIL_GREY: u32 = 0x55_55_55;
/// At most this many saved colours.
pub(crate) const SAVED_MAX: usize = 9;

/// Everything the rail keeps between runs, in the saved settings as `pen`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Pens {
    pub rail: Spot,
    pub puck: Spot,
    pub vertical: bool,
    pub minimised: bool,
    pub tool: Tool,
    pub last_ink: Tool,
    pub pen: InkSetting,
    pub pencil: InkSetting,
    pub highlighter: InkSetting,
    pub erase_part: bool,
    pub eraser_width: f32,
    pub saved: Vec<u32>,
    pub auto_minimise: bool,
    pub snap_shapes: bool,
    pub compact: bool,
}

/// The first run's rail: docked left, starting 170 pt down an 820 pt screen, so the 527 pt rail (the Hand with
/// the tools) ends above the map.
const FIRST_CY: f32 = (170.0 + 527.0 / 2.0) / 820.0;

impl Default for Pens {
    fn default() -> Self {
        Self {
            rail: Spot { edge: Edge::Left, cx: 0.0, cy: FIRST_CY },
            puck: Spot { edge: Edge::Left, cx: 0.0, cy: 0.45 },
            vertical: true,
            minimised: false,
            tool: Tool::Pen,
            last_ink: Tool::Pen,
            pen: InkSetting { color: QUICK[0], width: 2.5, opacity: 1.0, pressure: true },
            pencil: InkSetting { color: PENCIL_GREY, width: 2.5, opacity: 0.9, pressure: true },
            highlighter: InkSetting { color: QUICK[3], width: 18.0, opacity: 0.35, pressure: false },
            erase_part: false,
            eraser_width: 20.0,
            saved: vec![QUICK[0], QUICK[1], QUICK[2], QUICK[3], 0x2f_9e_44, 0xd6_33_6c],
            auto_minimise: false,
            snap_shapes: true,
            compact: false,
        }
    }
}

impl Pens {
    /// Read from the saved settings; anything missing or unreadable is the default.
    pub fn from_value(v: &serde_json::Value) -> Self {
        let mut pens: Pens = serde_json::from_value(v.clone()).unwrap_or_default();
        pens.saved.truncate(SAVED_MAX);
        if pens.tool == Tool::Crop {
            pens.tool = Tool::Pen;
        }
        if !pens.last_ink.inks() {
            pens.last_ink = Tool::Pen;
        }
        for ink in [&mut pens.pen, &mut pens.pencil, &mut pens.highlighter] {
            ink.opacity = if ink.opacity.is_finite() { ink.opacity.clamp(0.05, 1.0) } else { 1.0 };
        }
        pens
    }

    pub fn to_value(&self) -> serde_json::Value {
        serde_json::to_value(self).unwrap_or_default()
    }

    /// The ink tool colours go to: the one in hand, or the last one held.
    pub fn ink_tool(&self) -> Tool {
        if self.tool.inks() { self.tool } else { self.last_ink }
    }

    pub fn ink(&self, tool: Tool) -> InkSetting {
        match tool {
            Tool::Pencil => self.pencil,
            Tool::Highlighter => self.highlighter,
            _ => self.pen,
        }
    }

    pub fn ink_mut(&mut self, tool: Tool) -> &mut InkSetting {
        match tool {
            Tool::Pencil => &mut self.pencil,
            Tool::Highlighter => &mut self.highlighter,
            _ => &mut self.pen,
        }
    }

    /// Keep a colour at the front of the saved ones, once.
    pub fn save_colour(&mut self, color: u32) {
        self.saved.retain(|c| *c != color);
        self.saved.insert(0, color);
        self.saved.truncate(SAVED_MAX);
    }

    /// How many quick colours the bar shows.
    pub fn quick(&self) -> usize {
        if self.compact { 2 } else { 4 }
    }
}

// The colour picker's grid and spectrum (round 9 §6).

/// HSL (h in degrees, s and l in 0–1) to 0xRRGGBB.
pub(crate) fn hsl(h: f32, s: f32, l: f32) -> u32 {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let hp = (h.rem_euclid(360.0)) / 60.0;
    let x = c * (1.0 - (hp % 2.0 - 1.0).abs());
    let (r, g, b) = match hp as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = l - c / 2.0;
    let to = |v: f32| (((v + m).clamp(0.0, 1.0) * 255.0).round() as u32) & 0xff;
    (to(r) << 16) | (to(g) << 8) | to(b)
}

/// The grid's hues, left to right, and its rows' lightness, top (after the greys) to bottom.
const GRID_HUES: [f32; 12] = [190.0, 212.0, 236.0, 262.0, 288.0, 330.0, 4.0, 20.0, 34.0, 46.0, 56.0, 96.0];
const GRID_L: [f32; 9] = [20.0, 28.0, 36.0, 44.0, 52.0, 61.0, 70.0, 79.0, 87.0];

/// The picker's grid: 10 rows of 12, greys from white to black first.
pub(crate) fn grid() -> Vec<[u32; 12]> {
    let greys: [u32; 12] = std::array::from_fn(|i| {
        let v = (255.0 * (1.0 - i as f32 / 11.0)).round() as u32;
        (v << 16) | (v << 8) | v
    });
    let mut rows = vec![greys];
    for l in GRID_L {
        let s = if l < 30.0 { 0.70 } else { 0.88 };
        rows.push(std::array::from_fn(|i| hsl(GRID_HUES[i], s, l / 100.0)));
    }
    rows
}

/// The spectrum's colour at (x, y), each from 0 to 1: hue across, lightness from white at the top to black.
pub(crate) fn spectrum_at(x: f32, y: f32) -> u32 {
    hsl(x.clamp(0.0, 1.0) * 360.0, 1.0, 1.0 - y.clamp(0.0, 1.0))
}

/// 0xRRGGBB to HSL: the hue in degrees, saturation and lightness from 0 to 1.
pub(crate) fn to_hsl(color: u32) -> (f32, f32, f32) {
    let ch = |s: u32| ((color >> s) & 0xff) as f32 / 255.0;
    let (r, g, b) = (ch(16), ch(8), ch(0));
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let l = (max + min) / 2.0;
    let d = max - min;
    if d < 1e-6 {
        return (0.0, 0.0, l);
    }
    let s = d / (1.0 - (2.0 * l - 1.0).abs());
    let h = if max == r { ((g - b) / d).rem_euclid(6.0) } else if max == g { (b - r) / d + 2.0 } else { (r - g) / d + 4.0 };
    (h * 60.0, s, l)
}

pub(crate) fn hex(color: u32) -> String {
    format!("#{:06x}", color & 0xff_ff_ff)
}

/// A colour typed as hex, with or without '#', in six digits or three.
pub(crate) fn parse_hex(text: &str) -> Option<u32> {
    let t = text.trim().trim_start_matches('#');
    match t.len() {
        6 => u32::from_str_radix(t, 16).ok(),
        3 => {
            let v = u32::from_str_radix(t, 16).ok()?;
            let (r, g, b) = ((v >> 8) & 0xf, (v >> 4) & 0xf, v & 0xf);
            Some((r * 17) << 16 | (g * 17) << 8 | b * 17)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A double tap takes up the eraser, and a second puts back what was in hand: the highlighter, the lasso, or
    /// with nothing known the last ink.
    #[test]
    fn a_second_double_tap_puts_back_the_tool_before_the_eraser() {
        for held in [Tool::Highlighter, Tool::Lasso, Tool::Pencil] {
            assert_eq!(eraser_toggled(Some(held), None, Tool::Pen), Tool::Eraser);
            assert_eq!(eraser_toggled(Some(Tool::Eraser), Some(held), Tool::Pen), held);
        }
        assert_eq!(eraser_toggled(Some(Tool::Eraser), None, Tool::Pencil), Tool::Pencil);
        assert_eq!(eraser_toggled(Some(Tool::Eraser), Some(Tool::Eraser), Tool::Pen), Tool::Pen);
        assert_eq!(eraser_toggled(None, None, Tool::Pen), Tool::Eraser);
    }

    /// The 11" iPad on its side, as the round 9 demo lays it out: the dock along the bottom, the transcript
    /// panel bottom right, the map bottom left.
    fn landscape(transcript: bool) -> Screen {
        let (w, h) = (1180.0, 820.0);
        let dock = Zone { rect: Rect::new(326.0, 746.0, 528.0, 54.0), floor: true };
        let map = Zone { rect: Rect::new(18.0, 716.0, 132.0, 84.0), floor: true };
        let mut zones = vec![dock, map];
        if transcript {
            zones.push(Zone { rect: Rect::new(w - 18.0 - 316.0, 404.0, 316.0, h - 92.0 - 404.0), floor: false });
        }
        Screen { w, h, top: 92.0, zones, bars: vec![Rect::new(20.0, 34.0, 172.0, 46.0), Rect::new(946.0, 36.0, 214.0, 46.0)] }
    }

    #[test]
    fn a_drop_docks_to_the_nearest_edge_it_is_close_to_or_floats() {
        let s = landscape(true);
        assert_eq!(edge_at(&s, 40.0, 400.0), Edge::Left);
        assert_eq!(edge_at(&s, 1150.0, 400.0), Edge::Right);
        assert_eq!(edge_at(&s, 600.0, 100.0), Edge::Top);
        assert_eq!(edge_at(&s, 600.0, 700.0), Edge::Bottom);
        assert_eq!(edge_at(&s, 600.0, 400.0), Edge::Float);
        // In the corner both apply: the nearer wins.
        assert_eq!(edge_at(&s, 20.0, 790.0), Edge::Left);
        assert_eq!(edge_at(&s, 80.0, 810.0), Edge::Bottom);
    }

    #[test]
    fn stretches_are_what_the_zones_leave_and_the_nearest_long_one_is_chosen() {
        assert_eq!(stretches(0.0, 100.0, &[(20.0, 30.0), (25.0, 50.0), (90.0, 120.0)]), [(0.0, 20.0), (50.0, 90.0)]);
        assert_eq!(stretches(0.0, 100.0, &[(-10.0, 110.0)]), []);
        assert_eq!(stretches(0.0, 100.0, &[]), [(0.0, 100.0)]);
        let runs = [(0.0, 100.0), (200.0, 600.0), (700.0, 1000.0)];
        assert_eq!(choose(&runs, 400.0, 900.0), Some((700.0, 1000.0)), "long enough is min(natural, 150)");
        assert_eq!(choose(&runs, 400.0, 50.0), Some((200.0, 600.0)), "too short to dock in, however near");
        assert_eq!(choose(&[(0.0, 50.0), (100.0, 140.0)], 400.0, 120.0), Some((0.0, 50.0)), "none long enough: the longest");
    }

    #[test]
    fn docked_left_the_rail_starts_where_asked_and_keeps_clear_of_the_map() {
        let s = landscape(true);
        let natural = natural_length(6, 4);
        assert_eq!(natural, 527.0);
        let p = dock(&s, Edge::Left, natural, THICK_V, 170.0 + natural / 2.0);
        assert_eq!(p.rect, Rect::new(M, 170.0, THICK_V, natural));
        assert!(p.vertical && !p.scrolls() && p.grabber == Side::Right);
        // Where the first run puts it, it ends above the map.
        let first = dock(&s, Edge::Left, natural, THICK_V, FIRST_CY * s.h);
        assert!((first.rect.y - 170.0).abs() < 0.01, "{:?}", first.rect);
        // Asked to sit low, it stops 10 above the map.
        let low = dock(&s, Edge::Left, natural, THICK_V, 800.0);
        assert_eq!(low.rect.bottom(), 716.0 - 10.0);
        // 52 across: a tool and 4 either side (5A).
        assert_eq!(p.rect.w, 52.0);
        assert_eq!(INSET, 4.0);
    }

    /// Where a press lands on the rail: the tools, colours, wheel and "…" are taps; the glass between them moves it.
    fn moves(p: &Placement, x: f32, y: f32) -> bool {
        p.drags(6, 4, 0.0, x, y)
    }

    #[test]
    fn a_press_on_the_glass_between_the_controls_moves_the_rail_and_one_on_a_control_does_not() {
        let s = landscape(true);
        let natural = natural_length(6, 4);
        let p = dock(&s, Edge::Left, natural, THICK_V, 200.0 + natural / 2.0);
        let (cx, _) = p.rect.centre();
        let at = |along: f32| p.rect.y + along;
        // Every tool's middle, each colour, the wheel and "…": taps.
        for i in 0..6 {
            assert!(!moves(&p, cx, at(PAD_ALONG + tool_centre(i))), "tool {i}");
        }
        let colours = PAD_ALONG + 6.0 * TOOL + 2.0 * DIVIDER;
        for i in 0..5 {
            assert!(!moves(&p, cx, at(colours + i as f32 * SWATCH + SWATCH / 2.0)), "colour {i}");
        }
        assert!(!moves(&p, cx, p.rect.bottom() - PAD_ALONG - MORE / 2.0), "the … button");
        // The padding at either end, the dividers, and the glass either side of a tool: moves.
        assert!(moves(&p, cx, at(PAD_ALONG / 2.0)));
        assert!(moves(&p, cx, p.rect.bottom() - PAD_ALONG / 2.0));
        assert!(moves(&p, cx, at(PAD_ALONG + TOOL + DIVIDER / 2.0)), "the divider after the Hand");
        assert!(moves(&p, cx, at(colours - DIVIDER / 2.0)), "the divider before the colours");
        assert!(moves(&p, cx, at(colours + 5.0 * SWATCH + DIVIDER / 2.0)), "the divider before …");
        assert!(moves(&p, p.rect.x + INSET / 2.0, at(PAD_ALONG + tool_centre(2))), "beside the pen");
        assert!(moves(&p, p.rect.right() - INSET / 2.0, at(PAD_ALONG + tool_centre(2))));
        // Off the rail is neither.
        assert!(!moves(&p, cx, p.rect.y - 4.0));
        assert!(!moves(&p, p.rect.right() + 6.0, at(100.0)));
        // Scrolled 30 along, what is under the finger moved with the content; "…" stayed.
        let pen = at(PAD_ALONG + tool_centre(2));
        assert!(p.drags(6, 4, -30.0, cx, at(PAD_ALONG + TOOL + DIVIDER / 2.0 - 30.0)));
        assert!(!p.drags(6, 4, -30.0, cx, pen - 30.0));
        assert!(!p.drags(6, 4, -30.0, cx, p.rect.bottom() - PAD_ALONG - MORE / 2.0));
        // Lying along the top or bottom, and floating: the same, across.
        for edge in [Edge::Top, Edge::Bottom] {
            let p = dock(&landscape(false), edge, natural, thickness(false), 400.0);
            let cy = p.rect.centre().1;
            assert!(!p.drags(6, 4, 0.0, p.rect.x + PAD_ALONG + tool_centre(1), cy), "{edge:?}");
            assert!(p.drags(6, 4, 0.0, p.rect.x + PAD_ALONG + TOOL + DIVIDER / 2.0, cy), "{edge:?}");
            assert!(p.drags(6, 4, 0.0, p.rect.x + PAD_ALONG + tool_centre(1), p.rect.y + INSET / 2.0), "{edge:?}");
        }
        let f = float(&s, false, natural, THICK_H, 560.0, 300.0);
        assert!(!f.drags(6, 4, 0.0, f.rect.x + PAD_ALONG + TOOL / 2.0, f.rect.centre().1));
        assert!(f.drags(6, 4, 0.0, f.rect.x + PAD_ALONG / 2.0, f.rect.centre().1));
    }

    #[test]
    fn a_tool_in_an_ink_too_near_the_glass_gets_an_edge_and_others_do_not() {
        let (light, dark) = (0xff_ff_ff, 0x1c_1c_1e);
        // The pen's black, the pencil's grey, the highlighter's orange, on the light glass: seen as they are.
        for ink in [0x1e_1e_1e, 0x8e_8e_93, 0xf5_9f_00, 0xe0_31_31, 0x19_71_c2] {
            assert!(!needs_edge(ink, light), "{ink:06x}");
        }
        // White or a pale yellow on the light glass, and black on the dark: an edge.
        assert!(needs_edge(0xff_ff_ff, light) && needs_edge(0xff_f1_76, light));
        assert!(needs_edge(0x1e_1e_1e, dark) && needs_edge(0x00_00_00, dark));
        assert!(!needs_edge(0xff_ff_ff, dark));
        assert!((contrast(0, 0xff_ff_ff) - 21.0).abs() < 0.01);
    }

    #[test]
    fn docked_right_beside_the_transcript_the_rail_shortens_and_scrolls_then_grows_back() {
        let natural = natural_length(6, 4);
        let p = dock(&landscape(true), Edge::Right, natural, THICK_V, 400.0);
        // The stretch above the panel: 92 to 404 − 10.
        assert_eq!((p.rect.y, p.rect.bottom()), (92.0, 394.0));
        assert!(p.scrolls() && p.grabber == Side::Left);
        assert_eq!(p.rect.x, 1180.0 - M - THICK_V);
        let open = dock(&landscape(false), Edge::Right, natural, THICK_V, 400.0);
        assert!(!open.scrolls() && open.rect.h == natural);
        assert!(!open.rect.overlaps(&landscape(false).zones[0].rect));
    }

    #[test]
    fn docked_at_the_bottom_the_rail_sits_above_the_dock_and_the_map_and_clear_of_the_panel() {
        let s = landscape(true);
        let natural = natural_length(6, 4);
        let p = dock(&s, Edge::Bottom, natural, THICK_H, 590.0);
        assert!(!p.vertical && p.grabber == Side::Top);
        // Above the higher of the dock and the map.
        assert_eq!(p.rect.bottom(), 716.0 - 10.0);
        for z in &s.zones {
            assert!(!p.rect.overlaps(&z.rect), "{:?} over {:?}", p.rect, z.rect);
        }
        // The panel reaches down past the lane: the rail stays left of it.
        assert!(p.rect.right() <= 1180.0 - 18.0 - 316.0 - 10.0 + 0.01);
        assert_eq!(free_runs(&s, Edge::Bottom, THICK_H), [(M, 1180.0 - 18.0 - 316.0 - 10.0)]);
    }

    #[test]
    fn docked_at_the_top_the_rail_runs_along_the_bars() {
        let s = landscape(true);
        let p = dock(&s, Edge::Top, natural_length(6, 4), THICK_H, 590.0);
        assert_eq!(p.rect.y, 92.0);
        assert_eq!(p.grabber, Side::Bottom);
        assert_eq!(p.rect.centre().0, 590.0);
    }

    #[test]
    fn a_floating_rail_is_pushed_out_of_zones_and_kept_on_the_screen() {
        let s = landscape(true);
        let natural = natural_length(6, 4);
        // Dropped over the panel: out of it by the smallest move.
        let p = float(&s, false, natural, THICK_H, 1000.0, 500.0);
        assert!(s.zones.iter().all(|z| !p.rect.overlaps(&z.rect.grown(10.0))), "{:?}", p.rect);
        assert!(p.rect.x >= M && p.rect.right() <= s.w - M && p.rect.y >= 30.0 && p.rect.bottom() <= s.h - M);
        // Off the screen's edge, it comes back on.
        let off = float(&s, true, natural, THICK_V, -100.0, -100.0);
        assert!(off.rect.x >= M && off.rect.y >= 30.0);
        assert!(!off.rect.overlaps(&s.bars[0].grown(8.0)), "clear of the meeting's card");
        // In the middle, nothing moves it; low on the screen its grabber goes on top, high up underneath.
        let free = float(&s, false, natural, THICK_H, 560.0, 500.0);
        assert_eq!(free.rect.centre(), (560.0, 500.0));
        assert_eq!(free.grabber, Side::Top);
        assert_eq!(float(&s, false, natural, THICK_H, 560.0, 300.0).grabber, Side::Bottom);
        assert_eq!(float(&s, true, natural, THICK_V, 800.0, 400.0).grabber, Side::Left);
    }

    #[test]
    fn upright_the_rail_keeps_clear_of_the_sheet_and_a_spot_survives_a_turn() {
        // Upright, the transcript is a sheet along the bottom and the dock rides its top edge.
        let s = Screen { w: 820.0, h: 1180.0, top: 92.0, zones: vec![Zone { rect: Rect::new(0.0, 718.0, 820.0, 462.0), floor: false }, Zone { rect: Rect::new(145.0, 686.0, 530.0, 64.0), floor: true }], bars: vec![] };
        let natural = natural_length(6, 4);
        let spot = Spot { edge: Edge::Left, cx: 0.0, cy: 0.5 };
        let p = place(&s, spot, true, natural, THICK_V);
        assert!(s.zones.iter().all(|z| !p.rect.overlaps(&z.rect)));
        // The dock does not reach the side lane: the rail runs down to the sheet, 10 above it.
        assert!(p.rect.bottom() <= 718.0 - 10.0 + 0.01 && p.rect.h == natural);
        let bottom = place(&s, Spot { edge: Edge::Bottom, cx: 0.5, cy: 1.0 }, false, natural, THICK_H);
        assert_eq!(bottom.rect.bottom(), 686.0 - 10.0, "above the dock");
        // The spot it leaves is where it is, so placing it again puts it back.
        assert_eq!(place(&s, spot_of(&s, &p), true, natural, THICK_V).rect, p.rect);
    }

    #[test]
    fn a_lane_with_no_room_still_gives_a_rail() {
        let s = Screen { w: 600.0, h: 400.0, top: 92.0, zones: vec![Zone { rect: Rect::new(0.0, 0.0, 600.0, 400.0), floor: false }], bars: vec![] };
        let p = dock(&s, Edge::Left, 470.0, THICK_V, 200.0);
        assert!(p.rect.h > 0.0 && p.rect.y >= 30.0 && p.rect.x >= M);
    }

    #[test]
    fn an_edge_a_tall_card_fills_leaves_the_rail_beside_the_card_not_a_stub() {
        // Today's landscape card, out at the top right, as tall as the screen allows.
        let mut s = landscape(false);
        let card = Rect::new(1180.0 - 20.0 - 330.0, 100.0, 330.0, 600.0);
        s.zones.push(Zone { rect: card, floor: false });
        let natural = natural_length(6, 4);
        let p = dock(&s, Edge::Right, natural, THICK_V, 300.0);
        assert_eq!(p.rect.h, natural, "full length");
        assert!(p.rect.right() <= card.x - 10.0 + 0.01, "beside the card: {:?}", p.rect);
        assert_eq!(p.grabber, Side::Left);
        assert!(p.rect.y >= s.top, "below the bars along the top");
    }

    #[test]
    fn a_popover_beside_a_rail_docked_left_stays_above_the_dock() {
        let s = landscape(true);
        // The colour picker, opened low on a left rail: as tall as the screen allows, it would reach over the dock.
        let pop = Rect::new(M + THICK_V + 14.0, 820.0 - 8.0 - 520.0, 324.0, 520.0);
        assert!(pop.overlaps(&s.zones[0].rect));
        let moved = clear_of_floors(&s, pop, 30.0);
        // Above the map too, which it also reaches across, and which stands higher.
        assert_eq!(moved.bottom(), 716.0 - 10.0);
        let no_map = Screen { zones: vec![s.zones[0]], ..s.clone() };
        assert_eq!(clear_of_floors(&no_map, pop, 30.0).bottom(), 746.0 - 10.0);
        assert_eq!(moved.x, pop.x);
        // Clear of the dock across, it is left where it is.
        let beside = Rect::new(870.0, 300.0, 300.0, 420.0);
        assert_eq!(clear_of_floors(&landscape(false), beside, 30.0), beside);
        // Taller than the room above the dock: as high as it may go.
        let tall = Rect::new(400.0, 100.0, 300.0, 760.0);
        assert_eq!(clear_of_floors(&s, tall, 30.0).y, 30.0);
    }

    #[test]
    fn pens_read_old_or_damaged_settings_as_the_defaults() {
        assert_eq!(Pens::from_value(&serde_json::Value::Null), Pens::default());
        let pens = Pens::from_value(&serde_json::json!({ "tool": "highlighter", "compact": true, "pen": { "color": 255, "width": 4.0, "opacity": 9.0 }, "rail": { "edge": "bottom", "cx": 0.5, "cy": 1.0 }, "dance": 1 }));
        assert_eq!(pens.tool, Tool::Highlighter);
        assert_eq!(pens.pen, InkSetting { color: 255, width: 4.0, opacity: 1.0, pressure: true });
        assert_eq!(pens.rail.edge, Edge::Bottom);
        assert_eq!(pens.quick(), 2);
        assert_eq!(pens.pencil, Pens::default().pencil, "what it does not say stays the default");
        assert_eq!(Pens::from_value(&pens.to_value()), pens);
        let mut p = Pens::default();
        for c in 0..12 {
            p.save_colour(c);
        }
        p.save_colour(5);
        assert_eq!(p.saved.len(), SAVED_MAX);
        assert_eq!(&p.saved[..3], &[5, 11, 10]);
    }

    #[test]
    fn the_grid_and_the_hex_field_read_as_the_spec_says() {
        let g = grid();
        assert_eq!(g.len(), 10);
        assert_eq!((g[0][0], g[0][11]), (0xff_ff_ff, 0));
        assert_eq!(hsl(0.0, 1.0, 0.5), 0xff_00_00);
        assert_eq!(hsl(120.0, 1.0, 0.5), 0x00_ff_00);
        assert_eq!(spectrum_at(0.5, 0.0), 0xff_ff_ff);
        assert_eq!(spectrum_at(0.5, 1.0), 0);
        assert_eq!(parse_hex("#FF5A36"), Some(0xff_5a_36));
        assert_eq!(parse_hex("f00"), Some(0xff_00_00));
        assert_eq!(parse_hex("zz"), None);
        assert_eq!(hex(0x0a_0b_0c), "#0a0b0c");
        for c in [0xff_5a_36, 0x19_71_c2, 0x2f_9e_44] {
            let (h, s, l) = to_hsl(c);
            assert_eq!(hsl(h, s, l), c);
        }
    }

    #[test]
    fn the_hand_moves_the_board_with_finger_and_pencil_and_the_other_tools_keep_their_rule() {
        for pencil_only in [true, false] {
            assert_eq!(one_touch(Tool::Hand, true, pencil_only), Touch::Move, "the Pencil moves with the Hand");
            assert_eq!(one_touch(Tool::Hand, false, pencil_only), Touch::Move, "a finger moves with the Hand");
        }
        for tool in [Tool::Lasso, Tool::Pen, Tool::Pencil, Tool::Highlighter, Tool::Eraser, Tool::Crop] {
            assert_eq!(one_touch(tool, true, true), Touch::Tool, "the Pencil works {tool:?}");
            assert_eq!(one_touch(tool, false, true), Touch::Move, "a finger moves the board, Draw with finger off");
            assert_eq!(one_touch(tool, true, false), Touch::Tool);
            assert_eq!(one_touch(tool, false, false), Touch::Tool, "a finger works {tool:?}, Draw with finger on");
        }
    }

    #[test]
    fn the_hand_sits_alone_above_a_divider() {
        assert_eq!(tool_centre(0), TOOL / 2.0);
        assert_eq!(tool_centre(1), TOOL + DIVIDER + TOOL / 2.0, "the lasso, after the Hand's divider");
        assert_eq!(tool_centre(5), 5.0 * TOOL + DIVIDER + TOOL / 2.0);
        // Six tools with four colours: 57 pt longer than the five without the Hand.
        assert_eq!(natural_length(6, 4), 527.0);
    }

    #[test]
    fn the_hand_is_kept_and_never_taken_for_the_last_pen() {
        let mut pens = Pens { tool: Tool::Hand, ..Pens::default() };
        let back = Pens::from_value(&pens.to_value());
        assert_eq!(back.tool, Tool::Hand);
        assert_eq!(back.last_ink, Tool::Pen);
        assert_eq!(back.ink_tool(), Tool::Pen, "colours go to the last pen while the Hand is in hand");
        pens.last_ink = Tool::Hand;
        assert_eq!(Pens::from_value(&pens.to_value()).last_ink, Tool::Pen);
    }
}
