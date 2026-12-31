//! Alcyo Paper Studio & Document Reader state, layout geometry, multi-page full-text search,
//! figure/table/equation gallery, reading progress, digest export, outline/reference extraction,
//! jump history, and keyboard-first navigation.
//!
//! Kept free of GPUI rendering so every behavior is exhaustively unit-testable on any host.

use alcyo_board::graph::{Graph, Kind};
use alcyo_board::spans::{rotate_point, RegionRow};
use std::collections::{BTreeSet, HashSet};
use std::time::{Duration, Instant};

/// Axis-aligned board-space bounding box for a page or dual-page spread.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpreadBounds {
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
}

/// Horizontal spacing between the two pages of a `DualPage` spread, in board units.
pub const DUAL_GUTTER: f32 = 28.0;
/// Breathing margin around a fitted page or spread, in screen points.
const PAGE_MARGIN: f32 = 36.0;
/// Default zoom step for `+`/`=`/`-`.
pub const READER_ZOOM_STEP: f32 = 1.15;
/// Smallest and largest zoom scales permitted by reader fit/zoom helpers.
pub const READER_MIN_ZOOM: f32 = 0.15;
pub const READER_MAX_ZOOM: f32 = 4.0;
/// Customizable writable study margins beside each imported document page, as fractions of page width.
pub const PAPER_MARGIN_MIN: f32 = 0.0;
pub const PAPER_MARGIN_MAX: f32 = 1.2;
pub const PAPER_MARGIN_STEP: f32 = 0.10;
/// Frame padding around the bounded fixed-layout document sheet, in screen points.
pub const STUDIO_PAD_X: f32 = 16.0;
pub const STUDIO_PAD_Y: f32 = 14.0;
/// Vertical gap between consecutive pages in the Paper Studio continuous reading stack.
pub const STUDIO_PAGE_GAP: f32 = 16.0;
/// Preset left/right margin combinations: `(i18n_key, left_ratio, right_ratio)`.
pub const MARGIN_PRESETS: [(&str, f32, f32); 4] = [
    ("reader-margin-none", 0.0, 0.0),
    ("reader-margin-balanced", 0.15, 0.25),
    ("reader-margin-study", 0.0, 0.75),
    ("reader-margin-wide", 0.30, 0.60),
];

/// User-customizable writable study margins flanking each imported document page.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PaperMargins {
    pub left: f32,
    pub right: f32,
}

impl Default for PaperMargins {
    fn default() -> Self {
        Self { left: 0.15, right: 0.25 }
    }
}

impl PaperMargins {
    pub fn clamped(self) -> Self {
        let round_step = |v: f32| {
            if !v.is_finite() {
                0.0
            } else {
                (v.clamp(PAPER_MARGIN_MIN, PAPER_MARGIN_MAX) * 20.0).round() / 20.0
            }
        };
        Self { left: round_step(self.left), right: round_step(self.right) }
    }

    pub fn step_left(&mut self, delta: f32) {
        self.left = self.clamped().left + delta;
        *self = self.clamped();
    }

    pub fn step_right(&mut self, delta: f32) {
        self.right = self.clamped().right + delta;
        *self = self.clamped();
    }

    pub fn matches(self, left: f32, right: f32) -> bool {
        (self.left - left).abs() < 0.01 && (self.right - right).abs() < 0.01
    }
}

/// Paper texture drawn on the writable left/right study margins of Paper Studio.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MarginPattern {
    #[default]
    Dots,
    Ruled,
    Blank,
}

impl MarginPattern {
    pub const ALL: [Self; 3] = [Self::Dots, Self::Ruled, Self::Blank];

    pub fn from_setting(s: &str) -> Self {
        match s {
            "dots" => Self::Dots,
            "ruled" => Self::Ruled,
            _ => Self::Blank,
        }
    }

    pub fn as_setting(self) -> &'static str {
        match self {
            Self::Dots => "dots",
            Self::Ruled => "ruled",
            Self::Blank => "blank",
        }
    }

    pub fn i18n_key(self) -> &'static str {
        match self {
            Self::Dots => "reader-pattern-dots",
            Self::Ruled => "reader-pattern-ruled",
            Self::Blank => "reader-pattern-blank",
        }
    }
}

/// Which outer edge of a Paper Studio margin wing is being dragged to resize.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MarginEdge {
    Left,
    Right,
}

/// Hit-test the outer vertical resize edge of either writable margin wing in board coordinates
/// with an explicit screen-point hit tolerance.
pub fn hit_margin_edge_with_tol(board_x: f32, board_y: f32, sheet: &StudioSheet, k: f32, screen_tol: f32) -> Option<MarginEdge> {
    if k <= 0.0 || board_y < sheet.y0() || board_y > sheet.y1() {
        return None;
    }
    let tol = screen_tol / k;
    if sheet.left_w > 1.0 && (board_x - sheet.x0()).abs() <= tol {
        Some(MarginEdge::Left)
    } else if sheet.right_w > 1.0 && (board_x - sheet.x1()).abs() <= tol {
        Some(MarginEdge::Right)
    } else {
        None
    }
}

/// Hit-test the outer vertical resize edge of either writable margin wing in board coordinates.
pub fn hit_margin_edge(board_x: f32, board_y: f32, sheet: &StudioSheet, k: f32) -> Option<MarginEdge> {
    hit_margin_edge_with_tol(board_x, board_y, sheet, k, 12.0)
}

/// Rewrite hardcoded Chinese figure/table/equation prefixes (`图 `, `表 `, `公式 `) to the active UI language.
pub fn localize_visual_label(label: &str, fig_lbl: &str, tab_lbl: &str, eq_lbl: &str, chinese: bool) -> String {
    let rewritten = if let Some(rest) = label.strip_prefix("图 ") {
        format!("{fig_lbl} {rest}")
    } else if let Some(rest) = label.strip_prefix("表 ") {
        format!("{tab_lbl} {rest}")
    } else if let Some(rest) = label.strip_prefix("公式 ") {
        format!("{eq_lbl} {rest}")
    } else {
        label.to_string()
    };
    if chinese {
        rewritten
    } else {
        rewritten.replace('：', ": ")
    }
}

/// Decide whether a finished touch pan gesture in Paper Studio should flip to the previous (`-1`) or next (`+1`) page.
pub fn swipe_page_dir(dx: f32, dy: f32, vx: f32, vy: f32, at_left_edge: bool, at_right_edge: bool) -> Option<i32> {
    let horizontal = (dx.abs() >= 72.0 && dx.abs() > dy.abs() * 1.6) || (vx.abs() >= 480.0 && vx.abs() > vy.abs() * 1.6);
    if !horizontal {
        return None;
    }
    let go_next = if dx.abs() >= 12.0 { dx < 0.0 } else { vx < 0.0 };
    if go_next {
        at_right_edge.then_some(1)
    } else {
        at_left_edge.then_some(-1)
    }
}

/// Compute the clamped, 5%-quantized margin ratio while dragging an outer study-margin edge.
pub fn dragged_margin_ratio(edge: MarginEdge, board_x: f32, sheet: &StudioSheet) -> f32 {
    let page_w = sheet.page_w.max(1.0);
    let raw = match edge {
        MarginEdge::Left => -board_x / page_w,
        MarginEdge::Right => (board_x - sheet.spread_w) / page_w,
    };
    let clamped = if raw.is_finite() { raw.clamp(PAPER_MARGIN_MIN, PAPER_MARGIN_MAX) } else { 0.0 };
    (clamped * 20.0).round() / 20.0
}

/// Hit-test the peeking previous/next page rectangles above and below the active sheet.
/// Returns `Some(-1)` for the previous page, `Some(1)` for the next page.
pub fn hit_peek_page(
    board_x: f32,
    board_y: f32,
    sheet: &StudioSheet,
    prev: Option<(f32, f32)>,
    next: Option<(f32, f32)>,
) -> Option<i32> {
    if let Some((pw, ph)) = prev {
        if board_x >= 0.0 && board_x <= pw && board_y >= -ph - STUDIO_PAGE_GAP && board_y <= -STUDIO_PAGE_GAP {
            return Some(-1);
        }
    }
    if let Some((nw, nh)) = next {
        let top = sheet.height() + STUDIO_PAGE_GAP;
        if board_x >= 0.0 && board_x <= nw && board_y >= top && board_y <= top + nh {
            return Some(1);
        }
    }
    None
}

/// Bounded fixed-layout reading & annotation sheet combining a document page (or dual spread)
/// with customizable left and right writable study margins.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StudioSheet {
    pub page_w: f32,
    pub page_h: f32,
    pub spread_w: f32,
    pub left_w: f32,
    pub right_w: f32,
    pub content_bottom: f32,
}

impl StudioSheet {
    pub fn new(primary: (f64, f64), companion: Option<(f64, f64)>, margins: PaperMargins, extent: Option<[f32; 4]>) -> Self {
        let page_w = primary.0.max(1.0) as f32;
        let page_h = primary.1.max(1.0) as f32;
        let spread_w = companion.map_or(page_w, |(nw, _)| page_w + DUAL_GUTTER + nw.max(1.0) as f32);
        let base_h = companion.map_or(page_h, |(_, nh)| page_h.max(nh.max(1.0) as f32));
        let m = margins.clamped();
        let mut left_w = page_w * m.left;
        let mut right_w = page_w * m.right;
        let mut content_bottom = base_h;
        if let Some(e) = extent {
            let extra_left = (-e[0]).max(0.0);
            if extra_left > 1.0 {
                left_w = left_w.max((extra_left + 16.0).min(page_w * 1.5));
            }
            let extra_right = (e[2] - spread_w).max(0.0);
            if extra_right > 1.0 {
                right_w = right_w.max((extra_right + 16.0).min(page_w * 1.8));
            }
            if e[3] > base_h + 1.0 {
                content_bottom = content_bottom.max(e[3] + 24.0);
            }
        }
        Self { page_w, page_h, spread_w, left_w, right_w, content_bottom }
    }

    pub fn x0(&self) -> f32 {
        -self.left_w
    }

    pub fn x1(&self) -> f32 {
        self.spread_w + self.right_w
    }

    pub fn y0(&self) -> f32 {
        0.0
    }

    pub fn y1(&self) -> f32 {
        self.content_bottom
    }

    pub fn width(&self) -> f32 {
        (self.x1() - self.x0()).max(1.0)
    }

    pub fn height(&self) -> f32 {
        (self.y1() - self.y0()).max(1.0)
    }
}

/// Effective free viewport `[left, top, width, height]` inside `insets` and clear of any tall
/// docked floating panel (`clear_of`), such as the iPad Transcript side card.
pub fn effective_free_rect(size: (f32, f32), insets: [f32; 4], clear_of: Option<[f32; 4]>) -> [f32; 4] {
    let [mut left, top, mut right, bottom] = insets;
    if let Some([cx, _cy, cw, ch]) = clear_of {
        if ch > size.1 * 0.45 && cw > 0.0 {
            if cx + cw / 2.0 >= size.0 / 2.0 {
                right = right.max(size.0 - cx + 12.0);
            } else {
                left = left.max(cx + cw + 12.0);
            }
        }
    }
    let w = (size.0 - left - right).max(1.0);
    let h = (size.1 - top - bottom).max(1.0);
    [left, top, w, h]
}

/// Which vertical edge of a fixed-layout document page to align to when landing on it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageEdge {
    Top,
    Bottom,
}

/// Fit camera for the bounded fixed-layout `StudioSheet`, aligned to `edge` when taller than the viewport.
pub fn fixed_fit_view_at(size: (f32, f32), insets: [f32; 4], clear_of: Option<[f32; 4]>, sheet: &StudioSheet, mode: FitMode, edge: PageEdge) -> ReaderView {
    let [left, top, free_w, free_h] = effective_free_rect(size, insets, clear_of);
    let avail_w = (free_w - 2.0 * STUDIO_PAD_X).max(1.0);
    let avail_h = (free_h - 2.0 * STUDIO_PAD_Y).max(1.0);
    let k_w = avail_w / sheet.width();
    let k_h = avail_h / sheet.height();
    let k = match mode {
        FitMode::FitWidth => k_w.min(1.35),
        FitMode::FitPage | FitMode::DualPage => k_w.min(k_h),
    }
    .clamp(READER_MIN_ZOOM, READER_MAX_ZOOM);
    let x = (sheet.x0() + sheet.x1()) / 2.0 - (left + free_w / 2.0) / k;
    let tall_notes = sheet.content_bottom > sheet.page_h * 1.25;
    let taller_than_view = sheet.height() * k + 2.0 * STUDIO_PAD_Y > free_h;
    let y = if taller_than_view {
        match edge {
            PageEdge::Top => sheet.y0() - (top + STUDIO_PAD_Y) / k,
            PageEdge::Bottom => sheet.y1() + STUDIO_PAD_Y / k - (top + free_h) / k,
        }
    } else if mode == FitMode::FitWidth || tall_notes {
        sheet.y0() - (top + STUDIO_PAD_Y) / k
    } else {
        (sheet.y0() + sheet.y1()) / 2.0 - (top + free_h / 2.0) / k
    };
    ReaderView { k, x, y }
}

/// Fit camera for the bounded fixed-layout `StudioSheet`.
pub fn fixed_fit_view(size: (f32, f32), insets: [f32; 4], clear_of: Option<[f32; 4]>, sheet: &StudioSheet, mode: FitMode) -> ReaderView {
    fixed_fit_view_at(size, insets, clear_of, sheet, mode, PageEdge::Top)
}

/// Clamp a camera view to the bounded `StudioSheet`, preventing shrinking into an infinite void
/// or panning the document off-screen.
pub fn clamp_fixed_view(v: ReaderView, size: (f32, f32), insets: [f32; 4], clear_of: Option<[f32; 4]>, sheet: &StudioSheet) -> ReaderView {
    let [left, top, free_w, free_h] = effective_free_rect(size, insets, clear_of);
    let min_k = fixed_fit_view(size, insets, clear_of, sheet, FitMode::FitPage).k;
    let k = v.k.clamp(min_k, READER_MAX_ZOOM);
    let x = if sheet.width() * k + 2.0 * STUDIO_PAD_X <= free_w {
        (sheet.x0() + sheet.x1()) / 2.0 - (left + free_w / 2.0) / k
    } else {
        let min_x = sheet.x0() - (left + STUDIO_PAD_X) / k;
        let max_x = sheet.x1() + STUDIO_PAD_X / k - (left + free_w) / k;
        let (lo, hi) = if min_x <= max_x { (min_x, max_x) } else { (max_x, min_x) };
        v.x.clamp(lo, hi)
    };
    let y = if sheet.height() * k + 2.0 * STUDIO_PAD_Y <= free_h {
        (sheet.y0() + sheet.y1()) / 2.0 - (top + free_h / 2.0) / k
    } else {
        let min_y = sheet.y0() - (top + STUDIO_PAD_Y) / k;
        let max_y = sheet.y1() + STUDIO_PAD_Y / k - (top + free_h) / k;
        let (lo, hi) = if min_y <= max_y { (min_y, max_y) } else { (max_y, min_y) };
        v.y.clamp(lo, hi)
    };
    ReaderView { k, x, y }
}

/// Clamp a board-space stroke point inside the document page + its left/right writable margins.
pub fn clamp_point_to_sheet(pt: [f32; 2], sheet: &StudioSheet) -> [f32; 2] {
    [pt[0].clamp(sheet.x0(), sheet.x1()), pt[1].clamp(sheet.y0(), sheet.y1())]
}

/// Whether a pointer press lands on the document page or its left/right study margins (with slop).
pub fn sheet_contains_with_slop(pt: [f32; 2], sheet: &StudioSheet, slop: f32) -> bool {
    pt[0] >= sheet.x0() - slop && pt[0] <= sheet.x1() + slop && pt[1] >= sheet.y0() - slop && pt[1] <= sheet.y1() + slop
}

/// Independent infinite workspace zoom limits (3% to 400%).
pub const WS_MIN_ZOOM: f32 = 0.03;
pub const WS_MAX_ZOOM: f32 = 4.0;
pub const SPLIT_RATIO_MIN: f32 = 0.28;
pub const SPLIT_RATIO_MAX: f32 = 0.76;
pub const SPLIT_RATIO_DEFAULT: f32 = 0.52;

/// Which pane of the split document + workspace view owns a point or gesture.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SplitPane {
    #[default]
    Pdf,
    Workspace,
}

/// Horizontal split geometry for the document pane (left) and infinite workspace (right).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SplitLayout {
    pub pdf_x: f32,
    pub pdf_w: f32,
    pub ws_x: f32,
    pub ws_w: f32,
    pub divider_x: f32,
}

impl SplitLayout {
    /// Compute split geometry across `total_w` starting at `origin_x`, clamping pane widths cleanly.
    pub fn compute(origin_x: f32, total_w: f32, ratio: f32) -> Self {
        let clamped_ratio = ratio.clamp(SPLIT_RATIO_MIN, SPLIT_RATIO_MAX);
        let mut pdf_w = total_w * clamped_ratio;
        if total_w >= 400.0 {
            pdf_w = pdf_w.clamp(180.0, total_w - 180.0);
        }
        let pdf_x = origin_x;
        let divider_x = origin_x + pdf_w;
        let ws_x = divider_x;
        let ws_w = (total_w - pdf_w).max(0.0);
        Self { pdf_x, pdf_w, ws_x, ws_w, divider_x }
    }

    pub fn pane_at(&self, screen_x: f32) -> SplitPane {
        if screen_x >= self.divider_x {
            SplitPane::Workspace
        } else {
            SplitPane::Pdf
        }
    }

    pub fn hit_divider(&self, screen_x: f32, tol: f32) -> bool {
        (screen_x - self.divider_x).abs() <= tol
    }

    pub fn dragged_ratio(origin_x: f32, total_w: f32, screen_x: f32) -> f32 {
        if total_w <= 1.0 {
            return SPLIT_RATIO_DEFAULT;
        }
        ((screen_x - origin_x) / total_w).clamp(SPLIT_RATIO_MIN, SPLIT_RATIO_MAX)
    }
}

/// Zoom an unconstrained infinite-workspace camera around `local_at` (pixels from workspace origin).
pub fn zoomed_ws(v: ReaderView, local_at: [f32; 2], factor: f32) -> ReaderView {
    let k = (v.k * factor).clamp(WS_MIN_ZOOM, WS_MAX_ZOOM);
    let wx = v.x + local_at[0] / v.k;
    let wy = v.y + local_at[1] / v.k;
    ReaderView { k, x: wx - local_at[0] / k, y: wy - local_at[1] / k }
}

/// Adaptive grid spacing in world units so dot grids remain legible from 3% to 400% zoom.
#[allow(dead_code)]
pub fn adaptive_grid_step(k: f32, base: f32) -> f32 {
    let mut step = base.max(1.0);
    let eff = k.max(0.001);
    for _ in 0..16 {
        if step * eff >= 18.0 {
            break;
        }
        step *= 2.0;
    }
    step
}

/// Initial camera for the independent infinite workspace beside a document page.
pub fn initial_workspace_view(pdf_size: (f64, f64), ws_size: (f32, f32), ws_rects: &[[f32; 4]]) -> ReaderView {
    if !ws_rects.is_empty() && ws_size.0 > 40.0 && ws_size.1 > 40.0 {
        let mut x0 = f32::MAX;
        let mut y0 = f32::MAX;
        let mut x1 = f32::MIN;
        let mut y1 = f32::MIN;
        for r in ws_rects {
            x0 = x0.min(r[0]);
            y0 = y0.min(r[1]);
            x1 = x1.max(r[0] + r[2]);
            y1 = y1.max(r[1] + r[3]);
        }
        let pad = 32.0;
        let bw = (x1 - x0).max(1.0);
        let bh = (y1 - y0).max(1.0);
        let kx = (ws_size.0 - 2.0 * pad).max(1.0) / bw;
        let ky = (ws_size.1 - 2.0 * pad).max(1.0) / bh;
        let k = kx.min(ky).clamp(0.15, 1.0);
        let cx = (x0 + x1) / 2.0;
        let cy = (y0 + y1) / 2.0;
        return ReaderView { k, x: cx - ws_size.0 / (2.0 * k), y: cy - ws_size.1 / (2.0 * k) };
    }
    ReaderView { k: 0.85, x: pdf_size.0 as f32 + 32.0, y: -24.0 }
}

/// Choose a clean non-overlapping margin spot beside `pdf_w` at `crop_y0` for a newly cut clip.
pub fn smart_clip_drop(pdf_w: f64, crop_y0: f64, card_w: f64, card_h: f64, occupied: &[[f64; 4]]) -> [f64; 2] {
    let x = pdf_w + 36.0;
    let mut y = crop_y0.max(0.0);
    let gap = 16.0;
    for _ in 0..30 {
        let hit = occupied.iter().find(|r| x < r[0] + r[2] + gap && x + card_w + gap > r[0] && y < r[1] + r[3] + gap && y + card_h + gap > r[1]);
        match hit {
            Some(r) => y = r[1] + r[3] + gap,
            None => break,
        }
    }
    [x, y]
}

/// Duration in seconds for a smooth page-slide settle animation.
pub const PAGE_SLIDE_DURATION_S: f32 = 0.26;
/// Horizontal screen-space gap separating adjacent sliding pages.
pub const PAGE_SLIDE_GAP_PX: f32 = 28.0;

/// Center-to-center horizontal slide distance between adjacent pages in screen pixels.
pub fn page_slide_stride(sheet_screen_w: f32, viewport_w: f32) -> f32 {
    sheet_screen_w.max(viewport_w * 0.92).max(160.0) + PAGE_SLIDE_GAP_PX
}

/// Compute live horizontal page-follow offset while dragging with a finger at a clamped horizontal edge.
/// Returns `0.0` for vertical scrolls, diagonal gestures, or drags away from a non-edge position.
pub fn page_swipe_offset(dx: f32, dy: f32, at_left_edge: bool, at_right_edge: bool, has_prev: bool, has_next: bool) -> f32 {
    if dx.abs() <= 8.0 || dx.abs() <= dy.abs() * 1.15 {
        return 0.0;
    }
    if dx > 0.0 && at_left_edge {
        return if has_prev { dx } else { dx * 0.25 };
    }
    if dx < 0.0 && at_right_edge {
        return if has_next { dx } else { dx * 0.25 };
    }
    0.0
}

/// Decide on touch release whether a live horizontal swipe commits to a page turn or springs back.
pub fn page_swipe_commit(offset_x: f32, vx: f32, viewport_w: f32, has_prev: bool, has_next: bool) -> Option<i32> {
    let thresh = (viewport_w * 0.22).clamp(64.0, 220.0);
    if has_next && (offset_x <= -thresh || (vx <= -420.0 && offset_x <= -18.0)) {
        return Some(1);
    }
    if has_prev && (offset_x >= thresh || (vx >= 420.0 && offset_x >= 18.0)) {
        return Some(-1);
    }
    None
}

/// Remaining offset for a cubic ease-out page settle animation, or `None` once finished.
pub fn page_slide_remaining(start_offset: f32, elapsed_s: f32, duration_s: f32) -> Option<f32> {
    if start_offset.abs() < 0.25 || duration_s <= 0.0 || elapsed_s >= duration_s {
        return None;
    }
    let p = (elapsed_s / duration_s).clamp(0.0, 1.0);
    let left = (1.0 - p).powi(3);
    Some(start_offset * left)
}

/// Maximum number of locations kept in `JumpStack`.
const MAX_JUMPS: usize = 64;

/// Camera snapshot stored in `JumpStack` (mirrors `app::View` without creating a dependency cycle).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ReaderView {
    pub k: f32,
    pub x: f32,
    pub y: f32,
}

/// Reading fit mode for document pages.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FitMode {
    /// Fit the entire primary page inside the visible viewport.
    #[default]
    FitPage,
    /// Fill the viewport width with the page and align near the top edge.
    FitWidth,
    /// Display two consecutive document pages side-by-side when a companion page exists.
    DualPage,
}

impl FitMode {
    /// Number of document pages turned per `J`/`K`/page step in this mode.
    pub fn page_step(self) -> usize {
        match self {
            Self::DualPage => 2,
            Self::FitPage | Self::FitWidth => 1,
        }
    }
}

/// Page reading tint (`i`) for comfortable long reading sessions.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PaperTint {
    #[default]
    Normal,
    Sepia,
    Dim,
}

impl PaperTint {
    pub fn next(self) -> Self {
        match self {
            Self::Normal => Self::Sepia,
            Self::Sepia => Self::Dim,
            Self::Dim => Self::Normal,
        }
    }

    pub fn i18n_key(self) -> &'static str {
        match self {
            Self::Normal => "reader-paper-normal",
            Self::Sepia => "reader-paper-sepia",
            Self::Dim => "reader-paper-dim",
        }
    }

    pub fn as_setting(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::Sepia => "sepia",
            Self::Dim => "dim",
        }
    }

    pub fn from_setting(s: &str) -> Self {
        match s {
            "sepia" => Self::Sepia,
            "dim" => Self::Dim,
            _ => Self::Normal,
        }
    }
}

/// Vertical alignment targets for `H` / `M` / `L`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Top,
    Middle,
    Bottom,
}

/// Active inline bottom command bar mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CmdMode {
    Search,
    Goto,
}

/// Filter applied to the Paper Studio Pages drawer list.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PagesFilter {
    #[default]
    All,
    Annotated,
    Starred,
}

/// Active tab inside the collapsible left reader drawer (`Tab`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DrawerTab {
    #[default]
    Outline,
    Visuals,
    Notes,
    Pages,
    Refs,
    Matches,
}

/// Kind of study item surfaced inside the Paper Studio Notes hub.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StudyKind {
    Mark,
    Clip,
    Note,
}

/// One marked region, clipped card, or `[p.N]` side note aggregated across a document.
#[derive(Clone, Debug, PartialEq)]
pub struct StudyItem {
    pub kind: StudyKind,
    pub doc_page: usize,
    pub board_idx: usize,
    pub node_id: Option<String>,
    pub rect: Option<[f32; 4]>,
    pub badge: String,
    pub text: String,
}

/// Extract a sorted timeline of marked regions, clipped cards, and `[p.N]` notes across a document.
pub fn extract_study_items(boards: &[Graph], doc_pages: &[usize], notes: &[(usize, String)]) -> Vec<StudyItem> {
    let mut out = Vec::new();
    for (doc_page, &board_idx) in doc_pages.iter().enumerate() {
        let Some(graph) = boards.get(board_idx) else { continue };
        for node in &graph.nodes {
            match node.kind {
                Kind::Region if !node.marks.is_empty() => {
                    let rect = node.extra.get("at").and_then(|at| {
                        let (x, y, w, h) = (
                            at.get("x")?.as_f64()? as f32,
                            at.get("y")?.as_f64()? as f32,
                            at.get("w")?.as_f64()? as f32,
                            at.get("h")?.as_f64()? as f32,
                        );
                        (w > 0.0 && h > 0.0).then_some([x, y, w, h])
                    });
                    let raw = node.extra.get("text").and_then(|v| v.as_str()).unwrap_or(&node.label);
                    out.push(StudyItem {
                        kind: StudyKind::Mark,
                        doc_page,
                        board_idx,
                        node_id: Some(node.id.clone()),
                        rect,
                        badge: node.marks.join(", "),
                        text: raw.split_whitespace().collect::<Vec<_>>().join(" "),
                    });
                }
                Kind::Clip => {
                    let raw = node.extra.get("text").and_then(|v| v.as_str()).unwrap_or(&node.label);
                    out.push(StudyItem {
                        kind: StudyKind::Clip,
                        doc_page,
                        board_idx,
                        node_id: Some(node.id.clone()),
                        rect: None,
                        badge: "Clip".to_string(),
                        text: raw.split_whitespace().collect::<Vec<_>>().join(" "),
                    });
                }
                _ => {}
            }
        }
    }
    if !doc_pages.is_empty() {
        for (page_1based, raw) in notes {
            let doc_page = page_1based.saturating_sub(1).min(doc_pages.len().saturating_sub(1));
            let board_idx = doc_pages[doc_page];
            let stripped = raw
                .trim_start()
                .strip_prefix("[p.")
                .and_then(|rest| rest.split_once(']').map(|(_, tail)| tail))
                .unwrap_or(raw)
                .trim()
                .to_string();
            out.push(StudyItem {
                kind: StudyKind::Note,
                doc_page,
                board_idx,
                node_id: None,
                rect: None,
                badge: "Note".to_string(),
                text: stripped,
            });
        }
    }
    let rank = |k: StudyKind| match k {
        StudyKind::Mark => 0u8,
        StudyKind::Clip => 1,
        StudyKind::Note => 2,
    };
    out.sort_by_key(|item| (item.doc_page, rank(item.kind)));
    out
}

/// Return `(marks, clips, notes)` counts across extracted study items.
pub fn study_counts(items: &[StudyItem]) -> (usize, usize, usize) {
    items.iter().fold((0, 0, 0), |(m, c, n), item| match item.kind {
        StudyKind::Mark => (m + 1, c, n),
        StudyKind::Clip => (m, c + 1, n),
        StudyKind::Note => (m, c, n + 1),
    })
}

/// Visual/structured block kind surfaced in the Paper Studio gallery.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VisualKind {
    Figure,
    Table,
    Equation,
}

impl VisualKind {
    pub fn badge(self) -> &'static str {
        match self {
            Self::Figure => "Fig",
            Self::Table => "Tab",
            Self::Equation => "Eq",
        }
    }
}

/// One figure, table, or equation region on a document page that can be jumped to or pinned as a card.
#[derive(Clone, Debug, PartialEq)]
pub struct DocVisualItem {
    pub kind: VisualKind,
    pub doc_page: usize,
    pub board_idx: usize,
    pub node_id: String,
    pub label: String,
    pub rect: [f32; 4],
}

fn classify_visual_region(node: &alcyo_board::graph::NodeData) -> Option<VisualKind> {
    if let Some(role) = node.extra.get("role").and_then(|v| v.as_str()) {
        return match role {
            "figure" => Some(VisualKind::Figure),
            "table" => Some(VisualKind::Table),
            "equation" => Some(VisualKind::Equation),
            _ => None,
        };
    }
    let lbl = node.label.trim();
    let lower = lbl.to_lowercase();
    if lower.starts_with("figure") || lower.starts_with("fig.") || lower.starts_with("fig ") || lbl.starts_with('图') {
        return Some(VisualKind::Figure);
    }
    if lower.starts_with("table") || lower.starts_with("tab.") || lower.starts_with("tab ") || lbl.starts_with('表') {
        return Some(VisualKind::Table);
    }
    let eq_num = lbl.ends_with(')')
        && lbl
            .rfind('(')
            .is_some_and(|i| {
                let inner = &lbl[i + 1..lbl.len() - 1];
                !inner.is_empty() && inner.len() <= 5 && inner.chars().all(|c| c.is_ascii_digit() || c == '.')
            });
    if eq_num && lbl.contains('=') && lbl.chars().count() <= 120 {
        return Some(VisualKind::Equation);
    }
    None
}

/// Extract Figures, Tables, and Equations across a document's pages (prefers `extra["role"]`,
/// falls back to caption/equation heuristics for previously imported PDFs).
pub fn extract_visuals(boards: &[Graph], doc_pages: &[usize]) -> Vec<DocVisualItem> {
    let mut out = Vec::new();
    for (doc_page, &board_idx) in doc_pages.iter().enumerate() {
        let Some(graph) = boards.get(board_idx) else { continue };
        for node in &graph.nodes {
            if node.kind != Kind::Region {
                continue;
            }
            let Some(kind) = classify_visual_region(node) else { continue };
            let Some(at) = node.extra.get("at") else { continue };
            let (Some(x), Some(y), Some(w), Some(h)) = (
                at.get("x").and_then(|v| v.as_f64()),
                at.get("y").and_then(|v| v.as_f64()),
                at.get("w").and_then(|v| v.as_f64()),
                at.get("h").and_then(|v| v.as_f64()),
            ) else {
                continue;
            };
            if w <= 0.0 || h <= 0.0 {
                continue;
            }
            out.push(DocVisualItem {
                kind,
                doc_page,
                board_idx,
                node_id: node.id.clone(),
                label: node.label.clone(),
                rect: [x as f32, y as f32, w as f32, h as f32],
            });
        }
    }
    out
}

/// Return `(figures, tables, equations)` counts across extracted document visuals.
pub fn visual_counts(items: &[DocVisualItem]) -> (usize, usize, usize) {
    items.iter().fold((0, 0, 0), |(f, t, e), item| match item.kind {
        VisualKind::Figure => (f + 1, t, e),
        VisualKind::Table => (f, t + 1, e),
        VisualKind::Equation => (f, t, e + 1),
    })
}

/// Find an existing `Kind::Clip` node on `graph` whose source crop overlaps `rect` with IoU >= 0.75.
pub fn find_pinned_clip(graph: &Graph, rect: [f32; 4]) -> Option<String> {
    let [rx, ry, rw, rh] = [f64::from(rect[0]), f64::from(rect[1]), f64::from(rect[2]), f64::from(rect[3])];
    if rw <= 0.0 || rh <= 0.0 {
        return None;
    }
    let ra = rw * rh;
    for node in &graph.nodes {
        if node.kind != Kind::Clip {
            continue;
        }
        let Some(clip) = node.clip() else { continue };
        if clip.w <= 0.0 || clip.h <= 0.0 {
            continue;
        }
        let ix0 = clip.x.max(rx);
        let iy0 = clip.y.max(ry);
        let ix1 = (clip.x + clip.w).min(rx + rw);
        let iy1 = (clip.y + clip.h).min(ry + rh);
        let iw = (ix1 - ix0).max(0.0);
        let ih = (iy1 - iy0).max(0.0);
        let inter = iw * ih;
        let union = clip.w * clip.h + ra - inter;
        if union > 0.0 && inter / union >= 0.75 {
            return Some(node.id.clone());
        }
    }
    None
}

/// Index of the active outline entry for `cur_doc_page` (the last heading starting on or before it).
pub fn active_outline_idx(items: &[DocOutlineItem], cur_doc_page: usize) -> Option<usize> {
    items.iter().rposition(|item| item.doc_page <= cur_doc_page)
}

/// Build a compact side-linked note prefill referencing a region (`[p.N] 「excerpt」 `).
pub fn format_discuss_prefill(doc_page_1based: usize, region_text: &str) -> String {
    let compact: String = region_text.split_whitespace().collect::<Vec<_>>().join(" ");
    let compact = compact.replace(['「', '」'], "");
    if compact.is_empty() {
        return format!("[p.{doc_page_1based}] ");
    }
    let truncated = if compact.chars().count() > 48 {
        format!("{}…", compact.chars().take(48).collect::<String>())
    } else {
        compact
    };
    format!("[p.{doc_page_1based}] 「{truncated}」 ")
}

/// Semantic mark cycle used by Paper Studio (`m` key): Highlight -> Key finding -> Focus -> Critique -> Clear.
pub const SEMANTIC_MARKS: [&str; 4] = ["高亮", "星标", "圈出", "划掉"];

/// Advance a region's semantic mark along `SEMANTIC_MARKS`, returning `None` to clear after the last tag.
pub fn next_semantic_mark(current: &[String]) -> Option<&'static str> {
    let idx = current.iter().find_map(|m| SEMANTIC_MARKS.iter().position(|s| s == m));
    match idx {
        None => Some(SEMANTIC_MARKS[0]),
        Some(i) if i + 1 < SEMANTIC_MARKS.len() => Some(SEMANTIC_MARKS[i + 1]),
        Some(_) => None,
    }
}

/// Convert a paper's marked passages, clips, and `[p.N]` notes into deterministic, idempotent whiteboard ops
/// targeting `target_graph`. Items whose text already appears on `target_graph` are skipped so repeat clicks
/// never duplicate nodes.
pub fn format_study_to_board_ops(
    doc_name: &str,
    boards: &[Graph],
    doc_pages: &[usize],
    notes: &[(usize, String)],
    target_graph: &Graph,
) -> String {
    let items = extract_study_items(boards, doc_pages, notes);
    if items.is_empty() {
        return String::new();
    }
    let norm = |s: &str| {
        s.chars()
            .filter(|c| !c.is_whitespace() && !matches!(c, '「' | '」' | ',' | '，' | '.' | '。' | '!' | '！' | '?' | '？' | ':' | '：' | ';' | '；'))
            .flat_map(char::to_lowercase)
            .collect::<String>()
    };
    let clean_label = |s: &str| -> String {
        let joined = s.split_whitespace().collect::<Vec<_>>().join(" ").replace(['「', '」'], "");
        if joined.chars().count() > 24 {
            format!("{}…", joined.chars().take(23).collect::<String>())
        } else {
            joined
        }
    };
    let topic_label = {
        let base = clean_label(doc_name);
        if base.is_empty() { "Paper notes".to_string() } else { base }
    };
    let topic_norm = norm(&topic_label);
    let existing_topic = target_graph.nodes.iter().find(|n| n.kind == Kind::Topic && norm(&n.label) == topic_norm);
    let existing_labels: HashSet<String> = target_graph.nodes.iter().map(|n| norm(&n.label)).collect();

    let mut ops = Vec::new();
    let mut item_ops = Vec::new();
    let mut emitted_labels: HashSet<String> = HashSet::new();

    for item in items {
        let raw = item.text.trim();
        if raw.is_empty() {
            continue;
        }
        let body = format!("[p.{}] {}", item.doc_page + 1, clean_label(raw));
        let key = norm(&body);
        if key.is_empty() || existing_labels.contains(&key) || !emitted_labels.insert(key) {
            continue;
        }
        item_ops.push(format!("L 「{topic_label}」 「{body}」"));
        for mark in ["星标", "圈出", "划掉"] {
            if item.badge.contains(mark) {
                item_ops.push(format!("M 「{body}」 {mark}"));
                break;
            }
        }
    }
    if item_ops.is_empty() {
        return String::new();
    }
    if existing_topic.is_none() {
        ops.push(format!("T 「{topic_label}」"));
    }
    ops.extend(item_ops);
    ops.join("\n")
}

/// Format a clean Markdown citation blockquote for pasting into notes or papers.
pub fn format_cited_quote(doc_name: &str, doc_page_1based: usize, excerpt: &str) -> String {
    let clean: String = excerpt.split_whitespace().collect::<Vec<_>>().join(" ");
    let clean = clean.trim_matches('"').trim();
    format!("> \"{clean}\" — {doc_name} (p.{doc_page_1based})")
}

/// Scan the document name and first two pages for `arXiv:YYMM.NNNNN` and `DOI: 10.xxxx/...` identifiers.
pub fn extract_paper_identifiers(doc_name: &str, boards: &[Graph], doc_pages: &[usize]) -> Vec<(String, String)> {
    let mut corpus = vec![doc_name.to_string()];
    for &board_idx in doc_pages.iter().take(2) {
        if let Some(graph) = boards.get(board_idx) {
            for node in &graph.nodes {
                if node.kind == Kind::Region {
                    let txt = node.extra.get("text").and_then(|v| v.as_str()).unwrap_or(&node.label);
                    corpus.push(txt.to_string());
                }
            }
        }
    }
    let joined = corpus.join(" \n ");
    let lower = joined.to_ascii_lowercase();
    let mut found: Vec<(String, String)> = Vec::new();
    let push_unique = |out: &mut Vec<(String, String)>, kind: &str, val: String| {
        if !val.is_empty() && !out.iter().any(|(k, v)| k == kind && v.eq_ignore_ascii_case(&val)) {
            out.push((kind.to_string(), val));
        }
    };

    // arXiv:YYMM.NNNNN(vN)?
    let mut start = 0;
    while let Some(rel) = lower[start..].find("arxiv") {
        let idx = start + rel + 5;
        let rest = joined[idx..].trim_start_matches(|c: char| c.is_whitespace() || matches!(c, ':' | '/' | '：'));
        let id: String = rest.chars().take_while(|c| c.is_ascii_digit() || matches!(c, '.' | 'v' | 'V')).collect();
        let trimmed = id.trim_end_matches('.');
        let dot_ok = trimmed.split_once('.').is_some_and(|(a, b)| {
            a.len() == 4
                && a.chars().all(|c| c.is_ascii_digit())
                && b.chars().take_while(|c| c.is_ascii_digit()).count() >= 4
        });
        if dot_ok {
            push_unique(&mut found, "arXiv", trimmed.to_string());
        }
        start = idx;
    }

    // 10.xxxx/... DOI pattern
    let mut dstart = 0;
    while let Some(rel) = joined[dstart..].find("10.") {
        let idx = dstart + rel;
        let prev_ok = idx == 0
            || !joined[..idx]
                .chars()
                .next_back()
                .is_some_and(|c| c.is_ascii_alphanumeric());
        if prev_ok {
            let candidate: String = joined[idx..]
                .chars()
                .take_while(|c| !c.is_whitespace() && !matches!(c, ',' | ';' | ')' | ']' | '>' | '"' | '\'' | '。' | '，'))
                .collect();
            let candidate = candidate.trim_end_matches(['.', ':', ';']);
            if let Some((prefix, suffix)) = candidate.split_once('/') {
                let pnum = prefix.strip_prefix("10.").unwrap_or("");
                if pnum.len() >= 4 && pnum.chars().all(|c| c.is_ascii_digit()) && !suffix.is_empty() {
                    push_unique(&mut found, "DOI", candidate.to_string());
                }
            }
        }
        dstart = idx + 3;
    }
    found
}

/// Export a clean Markdown reading digest combining identifiers, bookmarked pages, outline,
/// semantic highlights, clips, and `[p.N]` notes.
pub fn format_reading_digest(
    doc_name: &str,
    boards: &[Graph],
    doc_pages: &[usize],
    notes: &[(usize, String)],
    bookmarks: &BTreeSet<usize>,
) -> String {
    let mut out = vec![format!("# {doc_name}")];
    let ids = extract_paper_identifiers(doc_name, boards, doc_pages);
    if !ids.is_empty() {
        out.push(String::new());
        let id_line = ids.iter().map(|(k, v)| format!("{k}: `{v}`")).collect::<Vec<_>>().join(" · ");
        out.push(id_line);
    }
    if !bookmarks.is_empty() {
        let pages_str = bookmarks.iter().map(|p| format!("p.{}", p + 1)).collect::<Vec<_>>().join(", ");
        out.push(String::new());
        out.push("## Bookmarked Pages".to_string());
        out.push(format!("- ★ {pages_str}"));
    }
    let outline = extract_outline(boards, doc_pages);
    if !outline.is_empty() {
        out.push(String::new());
        out.push("## Outline".to_string());
        for item in outline.iter().take(40) {
            let indent = "  ".repeat(usize::from(item.level.min(4)));
            out.push(format!("{indent}- {} (p.{})", item.title, item.doc_page + 1));
        }
    }
    let mut marked_lines = Vec::new();
    let mut clip_lines = Vec::new();
    for (doc_page, &board_idx) in doc_pages.iter().enumerate() {
        let Some(graph) = boards.get(board_idx) else { continue };
        for node in &graph.nodes {
            match node.kind {
                Kind::Region if !node.marks.is_empty() => {
                    let marks = node.marks.join(", ");
                    marked_lines.push(format!("- [p.{}] ({marks}) {}", doc_page + 1, node.label));
                }
                Kind::Clip => {
                    let text = node.extra.get("text").and_then(|v| v.as_str()).unwrap_or(&node.label);
                    clip_lines.push(format!("- [p.{}] {}", doc_page + 1, text.split_whitespace().collect::<Vec<_>>().join(" ")));
                }
                _ => {}
            }
        }
    }
    if !marked_lines.is_empty() {
        out.push(String::new());
        out.push("## Highlights".to_string());
        out.extend(marked_lines);
    }
    if !clip_lines.is_empty() {
        out.push(String::new());
        out.push("## Clipped Cards".to_string());
        out.extend(clip_lines);
    }
    if !notes.is_empty() {
        out.push(String::new());
        out.push("## Notes".to_string());
        for (page, text) in notes {
            out.push(format!("- [p.{page}] {text}"));
        }
    }
    out.join("\n")
}

/// Actions emitted by the Paper Studio keyboard state machine.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ReaderAction {
    Scroll { dx: f32, dy: f32 },
    HalfPage(i32),
    PageStepScroll(i32),
    AlignPage(Align),
    NextPage(usize),
    PrevPage(usize),
    GotoFirstPage,
    GotoLastPage,
    /// 0-based index into the document's `document_pages`.
    GotoPage(usize),
    SetFit(FitMode),
    ToggleDualPage,
    CycleTint,
    ToggleCrop,
    ToggleMark,
    CycleMarkTag,
    YankSelection,
    YankCitationQuote,
    PinSelection,
    DiscussSelection,
    ToggleBookmark,
    NextBookmark,
    ZoomBy(f32),
    ResetZoom,
    OpenSearch,
    OpenGoto,
    SearchStep(i32),
    JumpBack,
    JumpForward,
    ToggleDrawer,
    Escape,
}

/// Two-key (`gg`) and numeric count prefix (`12G`, `5j`) state machine for keyboard-first navigation.
#[derive(Clone, Debug, Default)]
pub struct ReaderKeys {
    pending_count: Option<u32>,
    pending_g: bool,
}

impl ReaderKeys {
    pub fn clear(&mut self) {
        self.pending_count = None;
        self.pending_g = false;
    }

    pub fn status(&self) -> Option<String> {
        match (self.pending_count, self.pending_g) {
            (Some(n), true) => Some(format!("{n}g")),
            (Some(n), false) => Some(n.to_string()),
            (None, true) => Some("g".to_string()),
            (None, false) => None,
        }
    }

    /// Interpret a keystroke when the board has focus on a document page.
    /// Returns `None` when the key should be ignored or left to standard handlers.
    pub fn handle_key(&mut self, key: &str, shift: bool, ctrl: bool, alt: bool, cmd: bool) -> Option<ReaderAction> {
        if ctrl || alt || cmd {
            self.clear();
            return None;
        }
        // Escape cancels pending chords first; otherwise signals closing reader UI.
        if key == "escape" && !shift {
            if self.pending_g || self.pending_count.is_some() {
                self.clear();
                return None;
            }
            return Some(ReaderAction::Escape);
        }
        // Numeric count prefix: 1..=9 start a count; 0 continues one (otherwise ResetZoom).
        if !shift && key.len() == 1 {
            let b = key.as_bytes()[0];
            if b.is_ascii_digit() && (b != b'0' || self.pending_count.is_some()) {
                let digit = (b - b'0') as u32;
                let next = self.pending_count.unwrap_or(0).saturating_mul(10).saturating_add(digit).min(9999);
                self.pending_count = Some(next);
                self.pending_g = false;
                return None;
            }
        }
        let count = self.pending_count.take().unwrap_or(1).max(1) as usize;
        let was_g = std::mem::take(&mut self.pending_g);

        // Second key of `gg`.
        if was_g && key == "g" && !shift {
            return Some(if count > 1 { ReaderAction::GotoPage(count - 1) } else { ReaderAction::GotoFirstPage });
        }

        let action = match (key, shift) {
            ("j", false) | ("down", false) => ReaderAction::Scroll { dx: 0.0, dy: 72.0 * count as f32 },
            ("k", false) | ("up", false) => ReaderAction::Scroll { dx: 0.0, dy: -72.0 * count as f32 },
            ("h", false) | ("left", false) => ReaderAction::Scroll { dx: -72.0 * count as f32, dy: 0.0 },
            ("l", false) | ("right", false) => ReaderAction::Scroll { dx: 72.0 * count as f32, dy: 0.0 },
            ("d", false) => ReaderAction::HalfPage(count as i32),
            ("u", false) => ReaderAction::HalfPage(-(count as i32)),
            ("space", false) => ReaderAction::PageStepScroll(1),
            ("space", true) => ReaderAction::PageStepScroll(-1),
            ("h", true) => ReaderAction::AlignPage(Align::Top),
            ("m", true) => ReaderAction::AlignPage(Align::Middle),
            ("l", true) => ReaderAction::AlignPage(Align::Bottom),
            ("j", true) | ("right", true) | ("]", false) | ("pagedown", false) => ReaderAction::NextPage(count),
            ("k", true) | ("left", true) | ("[", false) | ("pageup", false) => ReaderAction::PrevPage(count),
            ("home", false) => ReaderAction::GotoFirstPage,
            ("end", false) => ReaderAction::GotoLastPage,
            ("g", false) => {
                // Keep count for `<count>gg` if the user typed digits first.
                if count > 1 {
                    self.pending_count = Some(count as u32);
                }
                self.pending_g = true;
                return None;
            }
            ("g", true) => {
                if count > 1 {
                    ReaderAction::GotoPage(count - 1)
                } else {
                    ReaderAction::GotoLastPage
                }
            }
            ("a", false) => ReaderAction::SetFit(FitMode::FitPage),
            ("s", false) => ReaderAction::SetFit(FitMode::FitWidth),
            ("d", true) => ReaderAction::ToggleDualPage,
            ("i", false) => ReaderAction::CycleTint,
            ("c", false) => ReaderAction::ToggleCrop,
            ("x", false) => ReaderAction::ToggleMark,
            ("m", false) => ReaderAction::CycleMarkTag,
            ("y", false) => ReaderAction::YankSelection,
            ("q", false) => ReaderAction::YankCitationQuote,
            ("p", false) => ReaderAction::PinSelection,
            ("e", false) => ReaderAction::DiscussSelection,
            ("b", false) => ReaderAction::ToggleBookmark,
            ("b", true) => ReaderAction::NextBookmark,
            ("+", _) | ("=", false) => ReaderAction::ZoomBy(READER_ZOOM_STEP.powi(count.min(10) as i32)),
            ("-", false) => ReaderAction::ZoomBy((1.0 / READER_ZOOM_STEP).powi(count.min(10) as i32)),
            ("0", false) => ReaderAction::ResetZoom,
            ("/", false) => ReaderAction::OpenSearch,
            (":", _) | (";", true) => ReaderAction::OpenGoto,
            ("n", false) => ReaderAction::SearchStep(count as i32),
            ("n", true) => ReaderAction::SearchStep(-(count as i32)),
            ("o", false) => ReaderAction::JumpBack,
            ("o", true) => ReaderAction::JumpForward,
            ("tab", false) => ReaderAction::ToggleDrawer,
            _ => return None,
        };
        Some(action)
    }
}

/// Parse a leading `[p.N]` page reference from a side-linked note (1-based).
pub fn parse_page_note_ref(text: &str) -> Option<usize> {
    let rest = text.trim_start().strip_prefix("[p.")?;
    let (num, _) = rest.split_once(']')?;
    let page: usize = num.trim().parse().ok()?;
    (page >= 1).then_some(page)
}

/// Parse a `:page` jump command (e.g. `":12"`, `"12"`, `"p.3"`). Returns a 0-based index into `0..total`.
pub fn parse_goto(input: &str, total: usize) -> Option<usize> {
    if total == 0 {
        return None;
    }
    let trimmed = input.trim().trim_start_matches(':').trim();
    let trimmed = trimmed
        .strip_prefix("p.")
        .or_else(|| trimmed.strip_prefix("P."))
        .or_else(|| trimmed.strip_prefix('p'))
        .or_else(|| trimmed.strip_prefix('P'))
        .unwrap_or(trimmed)
        .trim();
    let num: usize = trimmed.parse().ok()?;
    if num == 0 {
        return Some(0);
    }
    Some((num - 1).min(total - 1))
}

/// Combined board-space bounds for a primary page and optional companion page (in `DualPage` mode).
pub fn spread_bounds(primary: (f64, f64), companion: Option<(f64, f64)>, mode: FitMode) -> SpreadBounds {
    let (pw, ph) = (primary.0.max(1.0), primary.1.max(1.0));
    match (mode, companion) {
        (FitMode::DualPage, Some((cw, ch))) => SpreadBounds { x0: 0.0, y0: 0.0, x1: pw + f64::from(DUAL_GUTTER) + cw.max(1.0), y1: ph.max(ch.max(1.0)) },
        _ => SpreadBounds { x0: 0.0, y0: 0.0, x1: pw, y1: ph },
    }
}

/// Compute the camera `ReaderView` for a document page (or dual-page spread) under `mode`.
pub fn reader_fit_view(size: (f32, f32), insets: [f32; 4], primary: (f64, f64), companion: Option<(f64, f64)>, mode: FitMode) -> ReaderView {
    let [left, top, right, bottom] = insets;
    let free_w = (size.0 - left - right - PAGE_MARGIN * 2.0).max(1.0);
    let free_h = (size.1 - top - bottom - PAGE_MARGIN * 2.0).max(1.0);
    let b = spread_bounds(primary, companion, mode);
    let bw = (b.x1 - b.x0) as f32;
    let bh = (b.y1 - b.y0) as f32;
    match mode {
        FitMode::FitWidth => {
            let k = (free_w / bw.max(1.0)).clamp(READER_MIN_ZOOM, READER_MAX_ZOOM);
            let x = b.x0 as f32 - (left + PAGE_MARGIN + (free_w - bw * k) / 2.0) / k;
            let y = b.y0 as f32 - (top + PAGE_MARGIN) / k;
            ReaderView { k, x, y }
        }
        FitMode::FitPage | FitMode::DualPage => {
            let k = (free_w / bw.max(1.0)).min(free_h / bh.max(1.0)).clamp(READER_MIN_ZOOM, READER_MAX_ZOOM);
            let x = (b.x0 + b.x1) as f32 / 2.0 - (left + PAGE_MARGIN + free_w / 2.0) / k;
            let y = (b.y0 + b.y1) as f32 / 2.0 - (top + PAGE_MARGIN + free_h / 2.0) / k;
            ReaderView { k, x, y }
        }
    }
}

/// Vertically align the camera to top, middle, or bottom of the current spread (`H`/`M`/`L`).
pub fn align_view(cur: ReaderView, size: (f32, f32), insets: [f32; 4], bounds: &SpreadBounds, align: Align) -> ReaderView {
    let [_, top, _, bottom] = insets;
    let free_h = (size.1 - top - bottom).max(1.0);
    let y = match align {
        Align::Top => bounds.y0 as f32 - (top + PAGE_MARGIN) / cur.k,
        Align::Middle => (bounds.y0 + bounds.y1) as f32 / 2.0 - (top + free_h / 2.0) / cur.k,
        Align::Bottom => bounds.y1 as f32 - (size.1 - bottom - PAGE_MARGIN) / cur.k,
    };
    ReaderView { y, ..cur }
}

/// One search match inside a document page, with exact board-space highlight rectangles.
#[derive(Clone, Debug, PartialEq)]
pub struct SearchHit {
    /// Board index inside `meeting.boards()`.
    pub board_idx: usize,
    /// 0-based index within the document's `document_pages`.
    pub doc_page: usize,
    /// Board node id of the matching `Region`.
    pub node_id: String,
    /// One or more board-space `[x, y, w, h]` highlight boxes.
    pub rects: Vec<[f32; 4]>,
    /// Short surrounding text snippet for display.
    pub snippet: String,
}

impl SearchHit {
    /// Combined bounding box of all rectangles in this hit.
    pub fn union_rect(&self) -> Option<[f32; 4]> {
        let mut iter = self.rects.iter().copied();
        let first = iter.next()?;
        let (mut x0, mut y0, mut x1, mut y1) = (first[0], first[1], first[0] + first[2], first[1] + first[3]);
        for r in iter {
            x0 = x0.min(r[0]);
            y0 = y0.min(r[1]);
            x1 = x1.max(r[0] + r[2]);
            y1 = y1.max(r[1] + r[3]);
        }
        Some([x0, y0, (x1 - x0).max(1.0), (y1 - y0).max(1.0)])
    }
}

/// Normalize text for forgiving search: collapse whitespace and lowercase, returning the folded string.
fn fold_query(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut last_space = true;
    for ch in s.chars() {
        if ch.is_whitespace() {
            if !last_space {
                out.push(' ');
                last_space = true;
            }
        } else {
            for lc in ch.to_lowercase() {
                out.push(lc);
            }
            last_space = false;
        }
    }
    if out.ends_with(' ') {
        out.pop();
    }
    out
}

/// Character span entry mapping a folded character back to its board-space rectangle on a line.
struct FoldChar {
    ch: char,
    row_idx: usize,
    angle: f64,
    x0: f64,
    x1: f64,
    y: f64,
    h: f64,
}

fn char_weight(c: char) -> f64 {
    if "iljtfI.,;:'!|()[]".contains(c) {
        0.6
    } else if "mwMW".contains(c) {
        1.4
    } else if !c.is_ascii() {
        1.9
    } else {
        1.0
    }
}

fn box_for_run(x0: f64, x1: f64, y: f64, h: f64, angle: f64) -> [f32; 4] {
    if angle.abs() < 1e-6 {
        return [x0 as f32, y as f32, (x1 - x0).max(1.0) as f32, h.max(1.0) as f32];
    }
    let pts = [rotate_point([x0, y], angle), rotate_point([x1, y], angle), rotate_point([x1, y + h], angle), rotate_point([x0, y + h], angle)];
    let (mut min_x, mut min_y, mut max_x, mut max_y) = (pts[0][0], pts[0][1], pts[0][0], pts[0][1]);
    for p in &pts[1..] {
        min_x = min_x.min(p[0]);
        min_y = min_y.min(p[1]);
        max_x = max_x.max(p[0]);
        max_y = max_y.max(p[1]);
    }
    [min_x as f32, min_y as f32, (max_x - min_x).max(1.0) as f32, (max_y - min_y).max(1.0) as f32]
}

fn merge_line_rects(chars: &[FoldChar]) -> Vec<[f32; 4]> {
    let mut rects = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let row = chars[i].row_idx;
        let angle = chars[i].angle;
        let (mut x0, mut x1, y, h) = (chars[i].x0, chars[i].x1, chars[i].y, chars[i].h);
        i += 1;
        while i < chars.len() && chars[i].row_idx == row && (chars[i].angle - angle).abs() < 1e-6 {
            x0 = x0.min(chars[i].x0);
            x1 = x1.max(chars[i].x1);
            i += 1;
        }
        rects.push(box_for_run(x0, x1, y, h, angle));
    }
    rects
}

fn snippet_around(folded: &[char], start: usize, end: usize) -> String {
    let pre = start.saturating_sub(18);
    let post = (end + 26).min(folded.len());
    let mut s = String::new();
    if pre > 0 {
        s.push('…');
    }
    for &c in &folded[pre..post] {
        s.push(c);
    }
    if post < folded.len() {
        s.push('…');
    }
    s
}

/// Find matches inside a region's structured `rows`, returning exact per-line board-space highlight rects.
fn search_rows(rows: &[RegionRow], query: &[char]) -> Vec<(Vec<[f32; 4]>, String)> {
    let mut stream: Vec<FoldChar> = Vec::new();
    let mut last_space = true;
    for (row_idx, row) in rows.iter().enumerate() {
        let angle = row.angle.unwrap_or(0.0);
        if row_idx > 0 && !last_space {
            // Line boundary behaves like a space unless broken by a trailing hyphen.
            let hyphen = stream.last().is_some_and(|fc| fc.ch == '-');
            if hyphen {
                stream.pop();
            } else if let Some(prev) = stream.last() {
                stream.push(FoldChar { ch: ' ', row_idx: prev.row_idx, angle: prev.angle, x0: prev.x1, x1: prev.x1, y: prev.y, h: prev.h });
                last_space = true;
            }
        }
        for (seg_idx, seg) in row.segs.iter().enumerate() {
            if seg_idx > 0 && !last_space {
                let prev_x1 = row.segs[seg_idx - 1].x + row.segs[seg_idx - 1].w;
                if seg.x - prev_x1 > row.h * 0.15 {
                    stream.push(FoldChar { ch: ' ', row_idx, angle, x0: prev_x1, x1: seg.x, y: row.y, h: row.h });
                    last_space = true;
                }
            }
            let raw: Vec<char> = seg.t.chars().collect();
            let total_w: f64 = raw.iter().map(|c| char_weight(*c)).sum::<f64>().max(1.0);
            let mut cursor = seg.x;
            for c in raw {
                let cw = seg.w * (char_weight(c) / total_w);
                let x0 = cursor;
                let x1 = cursor + cw;
                cursor = x1;
                if c.is_whitespace() {
                    if !last_space {
                        stream.push(FoldChar { ch: ' ', row_idx, angle, x0, x1, y: row.y, h: row.h });
                        last_space = true;
                    }
                } else {
                    for lc in c.to_lowercase() {
                        stream.push(FoldChar { ch: lc, row_idx, angle, x0, x1, y: row.y, h: row.h });
                    }
                    last_space = false;
                }
            }
        }
    }
    if stream.len() < query.len() || query.is_empty() {
        return Vec::new();
    }
    let folded_chars: Vec<char> = stream.iter().map(|fc| fc.ch).collect();
    let mut hits = Vec::new();
    let mut i = 0;
    while i + query.len() <= folded_chars.len() {
        if folded_chars[i..i + query.len()] == *query {
            let rects = merge_line_rects(&stream[i..i + query.len()]);
            let snippet = snippet_around(&folded_chars, i, i + query.len());
            hits.push((rects, snippet));
            i += query.len();
        } else {
            i += 1;
        }
    }
    hits
}

/// Full-text search across every page of a document, returning exact highlight boxes and snippets.
pub fn search_document(boards: &[Graph], doc_pages: &[usize], raw_query: &str) -> Vec<SearchHit> {
    let folded = fold_query(raw_query);
    if folded.is_empty() {
        return Vec::new();
    }
    let query: Vec<char> = folded.chars().collect();
    let mut hits = Vec::new();
    for (doc_page, &board_idx) in doc_pages.iter().enumerate() {
        let Some(graph) = boards.get(board_idx) else { continue };
        for node in &graph.nodes {
            if node.kind != Kind::Region {
                continue;
            }
            let rows = node.rows();
            if !rows.is_empty() {
                for (rects, snippet) in search_rows(&rows, &query) {
                    hits.push(SearchHit { board_idx, doc_page, node_id: node.id.clone(), rects, snippet });
                }
                continue;
            }
            // Fallback: search plain text / label and highlight the whole region box.
            let text = node.extra.get("text").and_then(|v| v.as_str()).unwrap_or(&node.label);
            let node_folded: Vec<char> = fold_query(text).chars().collect();
            if node_folded.len() < query.len() {
                continue;
            }
            let fallback_rect = node.extra.get("at").and_then(|at| {
                Some([at.get("x")?.as_f64()? as f32, at.get("y")?.as_f64()? as f32, at.get("w")?.as_f64()?.max(1.0) as f32, at.get("h")?.as_f64()?.max(1.0) as f32])
            });
            let Some(rect) = fallback_rect else { continue };
            let mut i = 0;
            while i + query.len() <= node_folded.len() {
                if node_folded[i..i + query.len()] == *query {
                    hits.push(SearchHit { board_idx, doc_page, node_id: node.id.clone(), rects: vec![rect], snippet: snippet_around(&node_folded, i, i + query.len()) });
                    i += query.len();
                } else {
                    i += 1;
                }
            }
        }
    }
    hits
}

/// One entry in the document's Outline tab.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocOutlineItem {
    pub title: String,
    pub doc_page: usize,
    pub board_idx: usize,
    pub level: u8,
}

fn is_section_heading(text: &str) -> bool {
    let t = text.trim();
    if t.is_empty() {
        return false;
    }
    if let Some(rest) = t.strip_prefix('§') {
        let mut chars = rest.chars();
        if chars.next().is_some_and(|c| c.is_ascii_digit()) {
            let after_num = rest.trim_start_matches(|c: char| c.is_ascii_digit() || c == '.');
            return after_num.starts_with(char::is_whitespace) && !after_num.trim().is_empty();
        }
    }
    if t.as_bytes().first().is_some_and(u8::is_ascii_digit) {
        let num = t.trim_start_matches(|c: char| c.is_ascii_digit() || c == '.');
        let prefix = &t[..t.len() - num.len()];
        let dots = prefix.chars().filter(|&c| c == '.').count();
        if dots <= 3 && prefix.bytes().any(|b| b.is_ascii_digit()) && num.starts_with(char::is_whitespace) {
            if let Some(first) = num.trim_start().chars().next() {
                if first.is_ascii_uppercase() || ('\u{4e00}'..='\u{9fff}').contains(&first) {
                    return true;
                }
            }
        }
    }
    const NAMES: &[&str] = &[
        "Abstract", "Introduction", "Related Work", "Method", "Methodology",
        "Experiment", "Experiments", "Result", "Results", "Discussion",
        "Conclusion", "Conclusions", "Appendix", "References", "Bibliography",
        "摘要", "引言", "相关工作", "方法", "实验", "结果", "讨论", "结论", "附录", "参考文献",
    ];
    NAMES.iter().any(|&name| {
        if let Some(rest) = t.strip_prefix(name) {
            rest.is_empty() || rest.starts_with(|c: char| c.is_whitespace() || c == ':' || c == '：')
        } else {
            false
        }
    })
}

/// Extract trailing `（§1.2）` section marker emitted by `pdf.rs` outline generation.
fn split_outline_sec_num(s: &str) -> (&str, Option<&str>) {
    if let Some(inner) = s.strip_suffix('）') {
        if let Some((head, num)) = inner.rsplit_once("（§") {
            if !num.is_empty() {
                return (head, Some(num));
            }
        }
    }
    (s, None)
}

/// Normalize heading text for matching paper-outline items to their page regions.
fn norm_heading(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(|c| c.to_lowercase()).collect()
}

/// Extract a navigable table of contents: prefers native PDF bookmarks stored in `extra["bookmarks"]`,
/// then falls back to the paper outline topic and heading-like regions across pages.
pub fn extract_outline(boards: &[Graph], doc_pages: &[usize]) -> Vec<DocOutlineItem> {
    // Prefer native PDF bookmarks (textbooks, specs, slides, papers with embedded outlines).
    if let Some(first) = doc_pages.first().and_then(|&idx| boards.get(idx)) {
        if let Some(arr) = first.extra.get("bookmarks").and_then(|v| v.as_array()) {
            let mut bm_items = Vec::new();
            for entry in arr {
                let Some(tuple) = entry.as_array() else { continue };
                let (Some(title), Some(page_no), level) = (
                    tuple.first().and_then(|v| v.as_str()).map(str::trim).filter(|t| !t.is_empty()),
                    tuple.get(1).and_then(|v| v.as_u64()).map(|n| n as u32),
                    tuple.get(2).and_then(|v| v.as_u64()).unwrap_or(0).min(3) as u8,
                ) else { continue };
                // Resolve 1-based PDF page number to imported board index (fallback to clamped doc_page).
                let target = doc_pages
                    .iter()
                    .enumerate()
                    .find(|(_, &bi)| boards.get(bi).and_then(|g| g.extra.get("underlay")).and_then(|u| u.get("no")).and_then(|v| v.as_u64()).map(|n| n as u32) == Some(page_no))
                    .map(|(dp, &bi)| (dp, bi))
                    .or_else(|| {
                        let dp = (page_no.saturating_sub(1) as usize).min(doc_pages.len().saturating_sub(1));
                        doc_pages.get(dp).map(|&bi| (dp, bi))
                    });
                if let Some((doc_page, board_idx)) = target {
                    bm_items.push(DocOutlineItem { title: title.to_string(), doc_page, board_idx, level });
                }
            }
            if !bm_items.is_empty() {
                return bm_items;
            }
        }
    }

    let mut items = Vec::new();
    let mut seen = HashSet::new();

    // Index heading-like regions across all document pages so outline items can resolve to their exact page.
    let mut region_headings: Vec<(usize, usize, String, String, u8)> = Vec::new();
    for (doc_page, &board_idx) in doc_pages.iter().enumerate() {
        let Some(graph) = boards.get(board_idx) else { continue };
        for node in &graph.nodes {
            if node.kind != Kind::Region {
                continue;
            }
            let text = node.label.trim();
            if text.is_empty() || text.chars().count() > 72 {
                continue;
            }
            if is_section_heading(text) {
                let dots = text.split_whitespace().next().map_or(0, |tok| tok.chars().filter(|&c| c == '.').count());
                let level = (dots.min(2)) as u8;
                region_headings.push((doc_page, board_idx, text.to_string(), norm_heading(text), level));
            }
        }
    }

    // Prefer the structured paper outline topic created by pdf.rs when present.
    if let Some(&first_idx) = doc_pages.first() {
        if let Some(first) = boards.get(first_idx) {
            if let Some(topic) = first.nodes.iter().find(|n| n.kind == Kind::Topic && (n.label == "Paper outline" || n.label == "论文结构")) {
                for child in first.nodes.iter().filter(|n| n.parent.as_deref() == Some(topic.id.as_str())) {
                    let clean = child.label.trim().to_string();
                    if clean.is_empty() {
                        continue;
                    }
                    let (head, sec_num) = split_outline_sec_num(&clean);
                    let level = sec_num.map_or(0, |n| n.chars().filter(|&c| c == '.').count().min(2) as u8);
                    let needle = norm_heading(head);
                    let target = region_headings
                        .iter()
                        .find(|(_, _, title, norm, _)| {
                            (sec_num.is_some_and(|n| title.starts_with(&format!("§{n}")) || title.starts_with(&format!("{n} ")) || title.starts_with(&format!("{n}."))))
                                || (!needle.is_empty() && (norm.contains(&needle) || needle.contains(norm.as_str())))
                        })
                        .map(|(dp, bi, _, _, _)| (*dp, *bi))
                        .unwrap_or((0, first_idx));
                    if seen.insert((target.0, needle.clone())) {
                        items.push(DocOutlineItem { title: clean, doc_page: target.0, board_idx: target.1, level });
                    }
                }
            }
        }
    }

    // Add any detected section headings that weren't already covered by the paper outline topic.
    for (doc_page, board_idx, title, norm, level) in region_headings {
        if seen.insert((doc_page, norm)) {
            items.push(DocOutlineItem { title, doc_page, board_idx, level });
        }
    }

    items.sort_by_key(|item| (item.doc_page, item.board_idx));
    items
}

/// Summary row for a page in the Pages tab.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocPageInfo {
    pub doc_page: usize,
    pub board_idx: usize,
    pub pdf_page_no: Option<u32>,
    pub region_count: usize,
    pub mark_count: usize,
    pub annotation_count: usize,
    pub title_hint: Option<String>,
}

/// Build compact per-page summaries for the reader's Pages tab.
pub fn page_summaries(boards: &[Graph], doc_pages: &[usize]) -> Vec<DocPageInfo> {
    doc_pages
        .iter()
        .enumerate()
        .filter_map(|(doc_page, &board_idx)| {
            let graph = boards.get(board_idx)?;
            let pdf_page_no = graph.extra.get("underlay").and_then(|u| u.get("no")).and_then(|v| v.as_u64()).map(|n| n as u32);
            let mut region_count = 0;
            let mut mark_count = 0;
            let mut title_hint = None;
            for node in &graph.nodes {
                mark_count += node.marks.len();
                if node.kind == Kind::Region {
                    region_count += 1;
                    if title_hint.is_none() {
                        let t = node.label.trim();
                        if !t.is_empty() && is_section_heading(t) {
                            title_hint = Some(t.chars().take(36).collect());
                        }
                    }
                }
            }
            let annotation_count = graph.annotations().len();
            Some(DocPageInfo { doc_page, board_idx, pdf_page_no, region_count, mark_count, annotation_count, title_hint })
        })
        .collect()
}

/// Numbered bibliography entry extracted from `extra["references"]`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RefEntry {
    pub number: u32,
    pub text: String,
}

/// Extract numbered references stored by `pdf.rs` on the document's pages.
pub fn extract_references(boards: &[Graph], doc_pages: &[usize]) -> Vec<RefEntry> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for &board_idx in doc_pages {
        let Some(arr) = boards.get(board_idx).and_then(|g| g.extra.get("references")).and_then(|v| v.as_array()) else { continue };
        for item in arr {
            let Some(pair) = item.as_array() else { continue };
            let (Some(n), Some(text)) = (pair.first().and_then(|v| v.as_u64()), pair.get(1).and_then(|v| v.as_str())) else { continue };
            let num = n as u32;
            if seen.insert(num) {
                out.push(RefEntry { number: num, text: text.to_string() });
            }
        }
    }
    out.sort_by_key(|r| r.number);
    out
}

/// A resolved citation or figure/table/equation cross-reference inside a selected region.
#[derive(Clone, Debug, PartialEq)]
pub enum CrossRef {
    Citation { number: u32, text: String },
    Target { label: String, doc_page: usize, board_idx: usize, node_id: String, rect: Option<[f32; 4]> },
}

/// One in-body passage that cites a numbered bibliography entry (`[N]`).
#[derive(Clone, Debug, PartialEq)]
pub struct RefUsage {
    pub doc_page: usize,
    pub board_idx: usize,
    pub node_id: String,
    pub rect: Option<[f32; 4]>,
    pub snippet: String,
}

fn node_at_rect(node: &alcyo_board::graph::NodeData) -> Option<[f32; 4]> {
    let at = node.extra.get("at")?;
    let (x, y, w, h) = (
        at.get("x")?.as_f64()? as f32,
        at.get("y")?.as_f64()? as f32,
        at.get("w")?.as_f64()? as f32,
        at.get("h")?.as_f64()? as f32,
    );
    (w > 0.0 && h > 0.0).then_some([x, y, w, h])
}

/// Find every in-body `Kind::Region` that cites bibliography entry `ref_num` (skips bibliography self-entries).
pub fn find_ref_usages(ref_num: u32, boards: &[Graph], doc_pages: &[usize]) -> Vec<RefUsage> {
    let self_prefix = format!("[{ref_num}]");
    let mut out = Vec::new();
    for (doc_page, &board_idx) in doc_pages.iter().enumerate() {
        let Some(graph) = boards.get(board_idx) else { continue };
        for node in &graph.nodes {
            if node.kind != Kind::Region {
                continue;
            }
            let text = node.extra.get("text").and_then(|v| v.as_str()).unwrap_or(&node.label);
            let trimmed = text.trim_start();
            if trimmed.starts_with(&self_prefix) {
                continue;
            }
            if !bracket_citations(trimmed).contains(&ref_num) {
                continue;
            }
            let compact: String = trimmed.split_whitespace().collect::<Vec<_>>().join(" ");
            let snippet = if compact.chars().count() > 72 {
                format!("{}…", compact.chars().take(72).collect::<String>())
            } else {
                compact
            };
            out.push(RefUsage {
                doc_page,
                board_idx,
                node_id: node.id.clone(),
                rect: node_at_rect(node),
                snippet,
            });
        }
    }
    out
}

/// Extract bracketed citation group contents like `"12"`, `"1, 3"`, `"2-4"`.
fn bracket_citations(text: &str) -> Vec<u32> {
    let mut nums = Vec::new();
    let mut rest = text;
    while let Some(open) = rest.find('[') {
        rest = &rest[open + 1..];
        let Some(close) = rest.find(']') else { break };
        let inner = &rest[..close];
        rest = &rest[close + 1..];
        if inner.is_empty() || !inner.chars().all(|c| c.is_ascii_digit() || c == ',' || c == '-' || c == '–' || c.is_whitespace()) {
            continue;
        }
        for part in inner.split(',') {
            let p = part.trim();
            if let Some((a, b)) = p.split_once('-').or_else(|| p.split_once('–')) {
                if let (Ok(lo), Ok(hi)) = (a.trim().parse::<u32>(), b.trim().parse::<u32>()) {
                    if lo <= hi && hi - lo <= 10 && hi <= 999 {
                        nums.extend(lo..=hi);
                    }
                }
            } else if let Ok(n) = p.parse::<u32>() {
                if n <= 999 {
                    nums.push(n);
                }
            }
        }
    }
    nums
}

/// Extract `(VisualKind, number_str)` mentions like `Figure 3`, `Fig. 2`, `Table 1`, `Eq. (3)`, `图 3`, `表 1`, `公式 2`.
fn cross_ref_mentions(text: &str) -> Vec<(VisualKind, String)> {
    const PREFIXES: &[(&str, VisualKind, bool)] = &[
        ("figure", VisualKind::Figure, true),
        ("fig.", VisualKind::Figure, true),
        ("fig", VisualKind::Figure, true),
        ("table", VisualKind::Table, true),
        ("tab.", VisualKind::Table, true),
        ("tab", VisualKind::Table, true),
        ("equation", VisualKind::Equation, true),
        ("eq.", VisualKind::Equation, true),
        ("eq", VisualKind::Equation, true),
        ("图", VisualKind::Figure, false),
        ("表", VisualKind::Table, false),
        ("公式", VisualKind::Equation, false),
        ("式", VisualKind::Equation, false),
    ];
    let mut out = Vec::new();
    let bytes = text.as_bytes();
    for (idx, _) in text.char_indices() {
        let slice = &text[idx..];
        let lower = slice.to_lowercase();
        for &(pat, kind, ascii_word) in PREFIXES {
            if !lower.starts_with(pat) {
                continue;
            }
            if ascii_word && idx > 0 && bytes[idx - 1].is_ascii_alphanumeric() {
                continue;
            }
            let after = &slice[pat.len()..];
            if ascii_word && !after.starts_with(char::is_whitespace) && !pat.ends_with('.') && !after.starts_with('(') {
                continue;
            }
            let mut rest = after.trim_start();
            if kind == VisualKind::Equation {
                rest = rest.strip_prefix('(').or_else(|| rest.strip_prefix('（')).unwrap_or(rest).trim_start();
            }
            let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
            if !digits.is_empty() && digits.len() <= 3 {
                out.push((kind, digits));
                break;
            }
        }
    }
    out
}

/// Parse numeric citations (`[12]`, `[1, 3]`, `[2-4]`) and figure/table/equation mentions
/// (`Figure 3`, `Fig. 2`, `Table 1`, `Eq. (2)`, `图 3`, `表 1`, `公式 2`).
pub fn find_citations(text: &str, refs: &[RefEntry], boards: &[Graph], doc_pages: &[usize]) -> Vec<CrossRef> {
    let mut out = Vec::new();
    let mut seen_refs = HashSet::new();
    for n in bracket_citations(text) {
        if seen_refs.insert(n) {
            if let Some(entry) = refs.iter().find(|r| r.number == n) {
                out.push(CrossRef::Citation { number: n, text: entry.text.clone() });
            }
        }
    }

    let mut seen_targets = HashSet::new();
    for (kind, num) in cross_ref_mentions(text) {
        let key = (kind.badge(), num.clone());
        if !seen_targets.insert(key) {
            continue;
        }
        let eq_paren = format!("({num})");
        let eq_paren_fw = format!("（{num}）");
        let found = doc_pages.iter().enumerate().find_map(|(doc_page, &board_idx)| {
            let graph = boards.get(board_idx)?;
            graph.nodes.iter().find(|n| {
                if n.kind != Kind::Region {
                    return false;
                }
                let lbl = n.label.trim().to_lowercase();
                match kind {
                    VisualKind::Table => {
                        (lbl.starts_with("table") || lbl.starts_with("tab.") || lbl.starts_with('表')) && contains_word_num(&lbl, &num)
                    }
                    VisualKind::Figure => {
                        (lbl.starts_with("figure") || lbl.starts_with("fig.") || lbl.starts_with("fig ") || lbl.starts_with('图')) && contains_word_num(&lbl, &num)
                    }
                    VisualKind::Equation => {
                        classify_visual_region(n) == Some(VisualKind::Equation)
                            && (lbl.contains(&eq_paren) || lbl.contains(&eq_paren_fw) || contains_word_num(&lbl, &num))
                    }
                }
            }).map(|n| (doc_page, board_idx, n.id.clone(), n.label.clone(), node_at_rect(n)))
        });
        if let Some((doc_page, board_idx, node_id, label, rect)) = found {
            out.push(CrossRef::Target { label, doc_page, board_idx, node_id, rect });
        }
    }
    out
}

fn contains_word_num(haystack: &str, num: &str) -> bool {
    let bytes = haystack.as_bytes();
    let nb = num.as_bytes();
    let mut i = 0;
    while i + nb.len() <= bytes.len() {
        if &bytes[i..i + nb.len()] == nb {
            let before_ok = i == 0 || !bytes[i - 1].is_ascii_digit();
            let after_ok = i + nb.len() == bytes.len() || !bytes[i + nb.len()].is_ascii_digit();
            if before_ok && after_ok {
                return true;
            }
        }
        i += 1;
    }
    false
}

/// Bounded Vim-style jump list for `o` (back) and `O` (forward).
#[derive(Clone, Debug, Default)]
pub struct JumpStack {
    back: Vec<(usize, Option<ReaderView>)>,
    forward: Vec<(usize, Option<ReaderView>)>,
}

impl JumpStack {
    pub fn push(&mut self, board_idx: usize, view: Option<ReaderView>) {
        if self.back.last().is_some_and(|(p, v)| *p == board_idx && same_view(*v, view)) {
            return;
        }
        self.back.push((board_idx, view));
        if self.back.len() > MAX_JUMPS {
            self.back.remove(0);
        }
        self.forward.clear();
    }

    pub fn back(&mut self, cur_board: usize, cur_view: Option<ReaderView>) -> Option<(usize, Option<ReaderView>)> {
        let dest = self.back.pop()?;
        self.forward.push((cur_board, cur_view));
        if self.forward.len() > MAX_JUMPS {
            self.forward.remove(0);
        }
        Some(dest)
    }

    pub fn forward(&mut self, cur_board: usize, cur_view: Option<ReaderView>) -> Option<(usize, Option<ReaderView>)> {
        let dest = self.forward.pop()?;
        self.back.push((cur_board, cur_view));
        if self.back.len() > MAX_JUMPS {
            self.back.remove(0);
        }
        Some(dest)
    }

    pub fn can_back(&self) -> bool {
        !self.back.is_empty()
    }

    pub fn can_forward(&self) -> bool {
        !self.forward.is_empty()
    }
}

fn same_view(a: Option<ReaderView>, b: Option<ReaderView>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => (a.k - b.k).abs() < 0.01 && (a.x - b.x).abs() < 8.0 && (a.y - b.y).abs() < 8.0,
        _ => false,
    }
}

/// Complete live state of the Alcyo Paper Studio & Document Reader.
#[derive(Clone, Debug, Default)]
pub struct ReaderState {
    pub doc_id: Option<String>,
    pub mode: FitMode,
    pub tint: PaperTint,
    pub drawer_open: bool,
    pub margins_open: bool,
    pub annotate_open: bool,
    pub drawer_tab: DrawerTab,
    pub cmd: Option<CmdMode>,
    pub query: String,
    pub hits: Vec<SearchHit>,
    pub active_hit: usize,
    pub jumps: JumpStack,
    pub keys: ReaderKeys,
    pub cite_open: bool,
    pub visited_pages: HashSet<usize>,
    pub pages_filter: PagesFilter,
    pub bookmarks: BTreeSet<usize>,
    pub visual_filter: Option<VisualKind>,
    pub study_filter: Option<StudyKind>,
    pub ref_usage_cursor: Option<(u32, usize)>,
    pub overscroll: OverscrollFlip,
}

/// Vertical overscroll distance (in screen points) past the clamped page edge required to flip pages.
pub const OVERSCROLL_FLIP_THRESHOLD: f32 = 140.0;
/// Cooldown after an overscroll page flip so inertia never skips multiple pages at once.
pub const OVERSCROLL_FLIP_COOLDOWN: Duration = Duration::from_millis(450);

/// Pure state machine turning deliberate vertical overscroll at a document edge into page flips.
#[derive(Clone, Copy, Debug, Default)]
pub struct OverscrollFlip {
    accum: f32,
    last_flip: Option<Instant>,
    last_input: Option<Instant>,
}

impl OverscrollFlip {
    /// Reset accumulated overscroll without clearing cooldown.
    pub fn reset(&mut self) {
        self.accum = 0.0;
    }

    /// Feed vertical overscroll in screen points (`> 0` past bottom edge, `< 0` past top edge).
    /// Returns `Some(1)` for next page or `Some(-1)` for previous page once threshold is crossed.
    pub fn push(&mut self, overscroll_px: f32, now: Instant) -> Option<i32> {
        if overscroll_px.abs() < 0.5 {
            self.accum = 0.0;
            return None;
        }
        if self.last_flip.is_some_and(|t| now.saturating_duration_since(t) < OVERSCROLL_FLIP_COOLDOWN) {
            self.accum = 0.0;
            return None;
        }
        if self.last_input.is_some_and(|t| now.saturating_duration_since(t) > Duration::from_millis(320))
            || self.accum * overscroll_px < 0.0
        {
            self.accum = 0.0;
        }
        self.last_input = Some(now);
        self.accum += overscroll_px;
        if self.accum >= OVERSCROLL_FLIP_THRESHOLD {
            self.accum = 0.0;
            self.last_flip = Some(now);
            Some(1)
        } else if self.accum <= -OVERSCROLL_FLIP_THRESHOLD {
            self.accum = 0.0;
            self.last_flip = Some(now);
            Some(-1)
        } else {
            None
        }
    }
}

impl ReaderState {
    /// Toggle the margins/options popover, keeping it mutually exclusive with citations.
    pub fn toggle_margins(&mut self) {
        self.margins_open = !self.margins_open;
        if self.margins_open {
            self.cite_open = false;
        }
    }

    /// Toggle the citations/cross-references popover, keeping it mutually exclusive with margins.
    pub fn toggle_citations(&mut self) {
        self.cite_open = !self.cite_open;
        if self.cite_open {
            self.margins_open = false;
        }
    }

    /// Keep search/jump state scoped to the active document; resets cleanly on switching documents.
    pub fn sync_doc(&mut self, doc_id: Option<&str>) {
        if self.doc_id.as_deref() == doc_id {
            return;
        }
        self.doc_id = doc_id.map(str::to_string);
        self.cmd = None;
        self.query.clear();
        self.hits.clear();
        self.active_hit = 0;
        self.jumps = JumpStack::default();
        self.keys.clear();
        self.cite_open = false;
        self.visited_pages.clear();
        self.pages_filter = PagesFilter::All;
        self.bookmarks.clear();
        self.visual_filter = None;
        self.study_filter = None;
        self.ref_usage_cursor = None;
        self.overscroll.reset();
        if doc_id.is_none() {
            self.drawer_open = false;
            self.annotate_open = false;
            self.margins_open = false;
        } else {
            self.mode = FitMode::FitWidth;
            self.annotate_open = false;
            self.margins_open = false;
        }
    }

    /// Toggle a page bookmark (0-based `doc_page`), returning `true` if now bookmarked.
    pub fn toggle_bookmark(&mut self, doc_page: usize) -> bool {
        if !self.bookmarks.remove(&doc_page) {
            self.bookmarks.insert(doc_page);
            true
        } else {
            false
        }
    }

    pub fn is_bookmarked(&self, doc_page: usize) -> bool {
        self.bookmarks.contains(&doc_page)
    }

    /// Return the next bookmarked 0-based `doc_page` strictly after `cur_doc_page`, wrapping to the first.
    pub fn next_bookmark(&self, cur_doc_page: usize) -> Option<usize> {
        self.bookmarks.range((cur_doc_page + 1)..).next().copied().or_else(|| self.bookmarks.first().copied())
    }

    /// Record a document page board index as visited during this reading session.
    pub fn mark_visited(&mut self, board_idx: usize) {
        self.visited_pages.insert(board_idx);
    }

    /// Return `(visited_pages_in_doc, total_doc_pages)`.
    pub fn progress(&self, doc_pages: &[usize]) -> (usize, usize) {
        let seen = doc_pages.iter().filter(|idx| self.visited_pages.contains(idx)).count();
        (seen, doc_pages.len())
    }

    /// Re-run search across the active document and select the first hit (preferring hits on `cur_doc_page` or later).
    pub fn set_search(&mut self, query: &str, boards: &[Graph], doc_pages: &[usize], cur_doc_page: usize) {
        self.query = query.to_string();
        self.hits = search_document(boards, doc_pages, query);
        self.active_hit = self.hits.iter().position(|h| h.doc_page >= cur_doc_page).unwrap_or(0);
    }

    pub fn clear_search(&mut self) {
        self.query.clear();
        self.hits.clear();
        self.active_hit = 0;
    }

    /// Step to the next (`delta > 0`) or previous (`delta < 0`) search hit, wrapping around.
    pub fn step_hit(&mut self, delta: i32) -> Option<&SearchHit> {
        let len = self.hits.len();
        if len == 0 {
            return None;
        }
        let next = (self.active_hit as isize + delta as isize).rem_euclid(len as isize) as usize;
        self.active_hit = next;
        self.hits.get(next)
    }

    pub fn active(&self) -> Option<&SearchHit> {
        self.hits.get(self.active_hit)
    }

    /// All search hit indices belonging to `board_idx` (for painting translucent/active highlight rects).
    pub fn hits_on_board(&self, board_idx: usize) -> Vec<(usize, bool, &[f32; 4])> {
        let mut out = Vec::new();
        for (i, hit) in self.hits.iter().enumerate() {
            if hit.board_idx != board_idx {
                continue;
            }
            let active = i == self.active_hit;
            for rect in &hit.rects {
                out.push((i, active, rect));
            }
        }
        out
    }
}

/// Whether the current zoom scale differs meaningfully from the fitted scale (more than 3%).
pub fn zoom_needs_reset(cur_k: f32, fit_k: f32) -> bool {
    fit_k > 0.0 && ((cur_k - fit_k).abs() / fit_k) > 0.03
}

#[cfg(test)]
mod tests {
    use super::*;
    use alcyo_board::graph::{Node, NodeData, Ordered};
    use alcyo_board::spans::Seg;
    use serde_json::{json, Map};

    fn region_node(id: &str, label: &str, text: Option<&str>, at: [i64; 4], rows: Option<Vec<RegionRow>>) -> Node {
        let mut extra = Map::new();
        extra.insert("at".into(), json!({ "x": at[0], "y": at[1], "w": at[2], "h": at[3] }));
        if let Some(t) = text {
            extra.insert("text".into(), json!(t));
        }
        if let Some(r) = rows {
            extra.insert("rows".into(), json!(r));
        }
        Ordered::new(NodeData { id: id.into(), label: label.into(), aliases: vec![], kind: Kind::Region, parent: None, group: None, marks: vec![], icon: None, ink: "ink".into(), extra })
    }

    fn doc_page(no: u32, nodes: Vec<Node>) -> Graph {
        let mut g = Graph::default();
        g.extra.insert("underlay".into(), json!({ "w": 900, "h": 1200, "no": no }));
        g.nodes = nodes;
        g
    }

    #[test]
    fn reader_key_chords_and_counts() {
        let mut rk = ReaderKeys::default();
        assert_eq!(rk.handle_key("g", false, false, false, false), None);
        assert_eq!(rk.status().as_deref(), Some("g"));
        assert_eq!(rk.handle_key("g", false, false, false, false), Some(ReaderAction::GotoFirstPage));

        assert_eq!(rk.handle_key("1", false, false, false, false), None);
        assert_eq!(rk.handle_key("2", false, false, false, false), None);
        assert_eq!(rk.status().as_deref(), Some("12"));
        assert_eq!(rk.handle_key("g", true, false, false, false), Some(ReaderAction::GotoPage(11)));

        assert_eq!(rk.handle_key("5", false, false, false, false), None);
        assert_eq!(rk.handle_key("j", false, false, false, false), Some(ReaderAction::Scroll { dx: 0.0, dy: 360.0 }));

        assert_eq!(rk.handle_key("d", false, false, false, false), Some(ReaderAction::HalfPage(1)));
        assert_eq!(rk.handle_key("u", false, false, false, false), Some(ReaderAction::HalfPage(-1)));
        assert_eq!(rk.handle_key("h", true, false, false, false), Some(ReaderAction::AlignPage(Align::Top)));
        assert_eq!(rk.handle_key("m", true, false, false, false), Some(ReaderAction::AlignPage(Align::Middle)));
        assert_eq!(rk.handle_key("l", true, false, false, false), Some(ReaderAction::AlignPage(Align::Bottom)));
        assert_eq!(rk.handle_key("a", false, false, false, false), Some(ReaderAction::SetFit(FitMode::FitPage)));
        assert_eq!(rk.handle_key("s", false, false, false, false), Some(ReaderAction::SetFit(FitMode::FitWidth)));
        assert_eq!(rk.handle_key("d", true, false, false, false), Some(ReaderAction::ToggleDualPage));
        assert_eq!(rk.handle_key("i", false, false, false, false), Some(ReaderAction::CycleTint));
        assert_eq!(rk.handle_key("c", false, false, false, false), Some(ReaderAction::ToggleCrop));
        assert_eq!(rk.handle_key("x", false, false, false, false), Some(ReaderAction::ToggleMark));
        assert_eq!(rk.handle_key("y", false, false, false, false), Some(ReaderAction::YankSelection));
        assert_eq!(rk.handle_key("p", false, false, false, false), Some(ReaderAction::PinSelection));
        assert_eq!(rk.handle_key("e", false, false, false, false), Some(ReaderAction::DiscussSelection));
        assert_eq!(rk.handle_key("tab", false, false, false, false), Some(ReaderAction::ToggleDrawer));
        assert_eq!(rk.handle_key("/", false, false, false, false), Some(ReaderAction::OpenSearch));
        assert_eq!(rk.handle_key(":", true, false, false, false), Some(ReaderAction::OpenGoto));
        assert_eq!(rk.handle_key("n", false, false, false, false), Some(ReaderAction::SearchStep(1)));
        assert_eq!(rk.handle_key("n", true, false, false, false), Some(ReaderAction::SearchStep(-1)));
        assert_eq!(rk.handle_key("o", false, false, false, false), Some(ReaderAction::JumpBack));
        assert_eq!(rk.handle_key("o", true, false, false, false), Some(ReaderAction::JumpForward));
        assert_eq!(rk.handle_key("0", false, false, false, false), Some(ReaderAction::ResetZoom));
        assert_eq!(rk.handle_key("escape", false, false, false, false), Some(ReaderAction::Escape));
        // Ctrl modifiers fall through cleanly.
        assert_eq!(rk.handle_key("j", false, true, false, false), None);
        // Escape clears pending chord before bubbling.
        assert_eq!(rk.handle_key("g", false, false, false, false), None);
        assert_eq!(rk.handle_key("escape", false, false, false, false), None);
        assert_eq!(rk.status(), None);
    }

    #[test]
    fn parse_goto_accepts_colon_and_p_prefix() {
        assert_eq!(parse_goto(":1", 10), Some(0));
        assert_eq!(parse_goto("5", 10), Some(4));
        assert_eq!(parse_goto("p.3", 10), Some(2));
        assert_eq!(parse_goto("99", 10), Some(9));
        assert_eq!(parse_goto("0", 10), Some(0));
        assert_eq!(parse_goto("abc", 10), None);
        assert_eq!(parse_goto("1", 0), None);
    }

    #[test]
    fn fit_mode_and_dual_page_geometry() {
        let p1 = (900.0, 1200.0);
        let p2 = (900.0, 1200.0);
        let fit_w = reader_fit_view((1000.0, 700.0), [0.0; 4], p1, None, FitMode::FitWidth);
        let fit_p = reader_fit_view((1000.0, 700.0), [0.0; 4], p1, None, FitMode::FitPage);
        assert!(fit_w.k > fit_p.k, "FitWidth fills horizontal room larger than FitPage");
        assert!(fit_w.y < 0.0, "FitWidth starts near top of page");

        let dual = spread_bounds(p1, Some(p2), FitMode::DualPage);
        assert_eq!(dual.x1, 1800.0 + f64::from(DUAL_GUTTER));
        assert_eq!(dual.y1, 1200.0);

        let dual_view = reader_fit_view((1000.0, 700.0), [0.0; 4], p1, Some(p2), FitMode::DualPage);
        assert!(dual_view.k < fit_p.k);

        let aligned_top = align_view(fit_w, (1000.0, 700.0), [0.0; 4], &SpreadBounds { x0: 0.0, y0: 0.0, x1: 900.0, y1: 1200.0 }, Align::Top);
        let aligned_bot = align_view(fit_w, (1000.0, 700.0), [0.0; 4], &SpreadBounds { x0: 0.0, y0: 0.0, x1: 900.0, y1: 1200.0 }, Align::Bottom);
        assert!(aligned_bot.y > aligned_top.y);
    }

    #[test]
    fn search_finds_latin_and_cjk_with_exact_rects() {
        let rows_p1 = vec![
            RegionRow { y: 100.0, h: 16.0, segs: vec![Seg { t: "Attention is all you".into(), x: 50.0, w: 200.0 }], angle: None },
            RegionRow { y: 120.0, h: 16.0, segs: vec![Seg { t: "need for Transformers.".into(), x: 50.0, w: 200.0 }], angle: None },
        ];
        let rows_p2 = vec![RegionRow { y: 200.0, h: 18.0, segs: vec![Seg { t: "本文研究注意力机制。".into(), x: 60.0, w: 220.0 }], angle: None }];
        let boards = vec![
            doc_page(1, vec![region_node("n1", "Attention", None, [50, 100, 200, 36], Some(rows_p1))]),
            doc_page(2, vec![region_node("n2", "摘要", None, [60, 200, 220, 18], Some(rows_p2)), region_node("n3", "Fallback", Some("Transformer architecture"), [10, 300, 180, 24], None)]),
        ];
        let hits = search_document(&boards, &[0, 1], "you need");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].board_idx, 0);
        assert_eq!(hits[0].rects.len(), 2, "cross-line hit produces one rect per line");

        let cjk = search_document(&boards, &[0, 1], "注意力");
        assert_eq!(cjk.len(), 1);
        assert_eq!(cjk[0].doc_page, 1);
        assert!(cjk[0].rects[0][0] > 60.0 && cjk[0].rects[0][2] > 20.0);

        let fb = search_document(&boards, &[0, 1], "transformer");
        assert_eq!(fb.len(), 2, "matches both rows and fallback plain text");
    }

    #[test]
    fn jump_stack_back_forward_and_truncation() {
        let mut js = JumpStack::default();
        let v1 = Some(ReaderView { k: 1.0, x: 0.0, y: 0.0 });
        let v2 = Some(ReaderView { k: 1.2, x: 10.0, y: 20.0 });
        js.push(0, v1);
        js.push(0, v1); // duplicate ignored
        js.push(3, v2);
        assert_eq!(js.back(5, None), Some((3, v2)));
        assert_eq!(js.forward(3, v2), Some((5, None)));
        assert_eq!(js.back(5, None), Some((3, v2)));
        js.push(7, None); // truncates forward stack
        assert!(!js.can_forward());
        assert_eq!(js.back(7, None), Some((7, None)));
    }

    #[test]
    fn outline_and_citations_resolve_across_pages() {
        let mut p1 = doc_page(1, vec![
            region_node("n1", "1. Introduction", Some("See [1, 2] and Figure 1 for details (图 1, 表 2)."), [40, 40, 300, 30], None),
            region_node("n2", "Figure 1: Overview", None, [40, 200, 400, 220], None),
        ]);
        p1.extra.insert("references".into(), json!([[1, "Vaswani et al. Attention is all you need."], [2, "Devlin et al. BERT."]]));
        let p2 = doc_page(2, vec![
            region_node("n3", "2. Method", None, [40, 40, 200, 26], None),
            region_node("n4", "Table 2: Ablation results", None, [40, 300, 400, 180], None),
        ]);
        let boards = vec![p1, p2];
        let outline = extract_outline(&boards, &[0, 1]);
        assert!(outline.iter().any(|o| o.title == "1. Introduction" && o.doc_page == 0));
        assert!(outline.iter().any(|o| o.title == "2. Method" && o.doc_page == 1));

        let refs = extract_references(&boards, &[0, 1]);
        assert_eq!(refs.len(), 2);
        let cites = find_citations("See [1, 2] and Figure 1 and Table 2.", &refs, &boards, &[0, 1]);
        assert_eq!(cites.len(), 4);
        assert!(matches!(&cites[0], CrossRef::Citation { number: 1, .. }));
        assert!(matches!(&cites[2], CrossRef::Target { doc_page: 0, node_id, .. } if node_id == "n2"));
        assert!(matches!(&cites[3], CrossRef::Target { doc_page: 1, node_id, .. } if node_id == "n4"));

        let pages = page_summaries(&boards, &[0, 1]);
        assert_eq!(pages.len(), 2);
        assert_eq!(pages[0].pdf_page_no, Some(1));
        assert_eq!(pages[1].title_hint.as_deref(), Some("2. Method"));
    }

    #[test]
    fn reader_state_resets_per_doc_and_steps_hits() {
        let boards = vec![
            doc_page(1, vec![region_node("n1", "alpha beta alpha", None, [10, 10, 100, 20], None)]),
            doc_page(2, vec![region_node("n2", "alpha gamma", None, [10, 10, 100, 20], None)]),
        ];
        let mut st = ReaderState::default();
        st.sync_doc(Some("docA"));
        st.set_search("alpha", &boards, &[0, 1], 1);
        assert_eq!(st.hits.len(), 3);
        assert_eq!(st.active().map(|h| h.doc_page), Some(1));
        assert_eq!(st.step_hit(1).map(|h| h.doc_page), Some(0));
        assert_eq!(st.step_hit(-1).map(|h| h.doc_page), Some(1));
        st.sync_doc(Some("docB"));
        assert!(st.hits.is_empty() && st.query.is_empty());
    }

    #[test]
    fn native_bookmarks_and_paper_tint_cycle() {
        let mut p1 = doc_page(1, vec![]);
        p1.extra.insert("bookmarks".into(), json!([["Chapter 1", 1, 0], ["1.1 Background", 2, 1]]));
        let p2 = doc_page(2, vec![]);
        let outline = extract_outline(&[p1, p2], &[0, 1]);
        assert_eq!(outline.len(), 2);
        assert_eq!((outline[0].title.as_str(), outline[0].doc_page, outline[0].level), ("Chapter 1", 0, 0));
        assert_eq!((outline[1].title.as_str(), outline[1].doc_page, outline[1].level), ("1.1 Background", 1, 1));

        assert_eq!(PaperTint::Normal.next(), PaperTint::Sepia);
        assert_eq!(PaperTint::Sepia.next(), PaperTint::Dim);
        assert_eq!(PaperTint::Dim.next(), PaperTint::Normal);
    }

    #[test]
    fn parse_page_note_ref_and_matches_tab() {
        assert_eq!(parse_page_note_ref("[p.3] Key theorem"), Some(3));
        assert_eq!(parse_page_note_ref("  [p.12] Figure comparison"), Some(12));
        assert_eq!(parse_page_note_ref("[p.0] Invalid"), None);
        assert_eq!(parse_page_note_ref("No page tag [p.4]"), None);
        assert_eq!(parse_page_note_ref("plain text"), None);
        assert_ne!(DrawerTab::Matches, DrawerTab::Outline);
    }

    #[test]
    fn paper_studio_visuals_progress_discuss_and_digest() {
        let mut fig = region_node("r1", "Architecture diagram", None, [10, 20, 200, 120], None);
        fig.extra.insert("role".into(), json!("figure"));
        fig.marks.push("星标".into());
        let tbl = region_node("r2", "Table 1: Main results", None, [10, 160, 240, 100], None);
        let eq = region_node("r3", "L = L_ce + 0.1 * L_kl (2)", None, [20, 280, 200, 28], None);
        let mut p1 = doc_page(1, vec![fig, tbl, eq]);
        p1.extra.insert("bookmarks".into(), json!([["1 Introduction", 1, 0]]));
        let clip_node = alcyo_board::graph::Ordered::new(alcyo_board::graph::NodeData {
            id: "c1".into(),
            label: "Table 1".into(),
            aliases: vec![],
            kind: Kind::Clip,
            parent: None,
            group: None,
            marks: vec![],
            icon: None,
            ink: "ink".into(),
            extra: [("text".into(), json!("Baseline 72.1 vs Ours 78.4"))].into_iter().collect(),
        });
        p1.nodes.push(clip_node);
        let p2 = doc_page(2, vec![]);
        let boards = [p1, p2];

        let visuals = extract_visuals(&boards, &[0, 1]);
        assert_eq!(visuals.len(), 3);
        assert_eq!(visuals[0].kind, VisualKind::Figure);
        assert_eq!(visuals[1].kind, VisualKind::Table);
        assert_eq!(visuals[2].kind, VisualKind::Equation);
        assert_eq!(visual_counts(&visuals), (1, 1, 1));

        let mut rs = ReaderState::default();
        rs.sync_doc(Some("doc1"));
        rs.mark_visited(0);
        rs.visual_filter = Some(VisualKind::Table);
        assert_eq!(rs.progress(&[0, 1]), (1, 2));
        rs.sync_doc(Some("doc2"));
        assert_eq!(rs.progress(&[0, 1]), (0, 2));
        assert_eq!(rs.visual_filter, None);

        let prefill = format_discuss_prefill(3, "  Table 1:  Ablation 「delta」 +1.4%  ");
        assert_eq!(prefill, "[p.3] 「Table 1: Ablation delta +1.4%」 ");

        let mut bms = BTreeSet::new();
        bms.insert(1);
        let digest = format_reading_digest("Sparse MoE", &boards, &[0, 1], &[(1, "Strong routing gain".into())], &bms);
        assert!(digest.contains("# Sparse MoE"));
        assert!(digest.contains("## Bookmarked Pages"));
        assert!(digest.contains("p.2"));
        assert!(digest.contains("## Outline"));
        assert!(digest.contains("## Highlights"));
        assert!(digest.contains("Architecture diagram"));
        assert!(digest.contains("## Clipped Cards"));
        assert!(digest.contains("Baseline 72.1 vs Ours 78.4"));
        assert!(digest.contains("## Notes"));
        assert!(digest.contains("[p.1] Strong routing gain"));
    }

    #[test]
    fn bookmarks_cited_quotes_and_paper_identifiers() {
        let mut keys = ReaderKeys::default();
        assert_eq!(keys.handle_key("b", false, false, false, false), Some(ReaderAction::ToggleBookmark));
        assert_eq!(keys.handle_key("b", true, false, false, false), Some(ReaderAction::NextBookmark));
        assert_eq!(keys.handle_key("q", false, false, false, false), Some(ReaderAction::YankCitationQuote));

        let mut rs = ReaderState::default();
        rs.sync_doc(Some("paper-a"));
        assert!(!rs.is_bookmarked(0));
        assert!(rs.toggle_bookmark(2));
        assert!(rs.toggle_bookmark(0));
        assert_eq!(rs.next_bookmark(0), Some(2));
        assert_eq!(rs.next_bookmark(2), Some(0));
        assert!(!rs.toggle_bookmark(2));
        assert_eq!(rs.next_bookmark(0), Some(0));
        rs.pages_filter = PagesFilter::Starred;
        rs.sync_doc(Some("paper-b"));
        assert!(rs.bookmarks.is_empty());
        assert_eq!(rs.pages_filter, PagesFilter::All);

        assert_eq!(
            format_cited_quote("Attention", 4, "  \"Self-attention  scales well\"  "),
            "> \"Self-attention scales well\" — Attention (p.4)"
        );

        let p1 = doc_page(1, vec![
            region_node("h1", "arXiv:2501.12345v2 DOI: 10.1145/1234567.8901234.", None, [20, 20, 300, 30], None),
            region_node("h2", "See also arXiv:2501.12345v2", None, [20, 60, 300, 24], None),
        ]);
        let ids = extract_paper_identifiers("Test", &[p1], &[0]);
        assert_eq!(
            ids,
            vec![
                ("arXiv".to_string(), "2501.12345v2".to_string()),
                ("DOI".to_string(), "10.1145/1234567.8901234".to_string()),
            ]
        );
        let digest = format_reading_digest("Test", &[doc_page(1, vec![region_node("h1", "arXiv:2406.00001", None, [10, 10, 200, 20], None)])], &[0], &[], &BTreeSet::new());
        assert!(digest.contains("arXiv: `2406.00001`"));
    }

    #[test]
    fn semantic_mark_cycle_and_study_to_board_ops_are_idempotent() {
        let mut keys = ReaderKeys::default();
        assert_eq!(keys.handle_key("m", false, false, false, false), Some(ReaderAction::CycleMarkTag));
        assert_eq!(keys.handle_key("m", true, false, false, false), Some(ReaderAction::AlignPage(Align::Middle)));

        assert_eq!(next_semantic_mark(&[]), Some("高亮"));
        assert_eq!(next_semantic_mark(&["高亮".into()]), Some("星标"));
        assert_eq!(next_semantic_mark(&["星标".into()]), Some("圈出"));
        assert_eq!(next_semantic_mark(&["圈出".into()]), Some("划掉"));
        assert_eq!(next_semantic_mark(&["划掉".into()]), None);

        let mut p1 = doc_page(1, vec![
            region_node("r1", "Key throughput result", None, [20, 20, 260, 24], None),
        ]);
        p1.nodes[0].marks.push("星标".into());
        let boards = [p1];
        let notes = vec![(1usize, "[p.1] Compare against dense".to_string())];
        let mut target = Graph::default();
        let ops = format_study_to_board_ops("Sparse MoE", &boards, &[0], &notes, &target);
        assert!(ops.contains("T 「Sparse MoE」"), "{ops}");
        assert!(ops.contains("L 「Sparse MoE」 「[p.1] Key throughput result」"), "{ops}");
        assert!(ops.contains("M 「[p.1] Key throughput result」 星标"), "{ops}");
        assert!(ops.contains("L 「Sparse MoE」 「[p.1] Compare against dense」"), "{ops}");

        target.apply(&alcyo_board::graph::parse_ops(&ops));
        let second = format_study_to_board_ops("Sparse MoE", &boards, &[0], &notes, &target);
        assert!(second.is_empty(), "repeat synthesis must be idempotent, got: {second}");
    }

    #[test]
    fn find_pinned_clip_and_active_outline_idx() {
        let make_clip = |id: &str, x: f64, y: f64, w: f64, h: f64| {
            alcyo_board::graph::Ordered::new(alcyo_board::graph::NodeData {
                id: id.into(),
                label: "clip".into(),
                aliases: vec![],
                kind: Kind::Clip,
                parent: None,
                group: None,
                marks: vec![],
                icon: None,
                ink: "ink".into(),
                extra: [("clip".into(), json!({ "src": "p1.png", "pw": 900.0, "ph": 1200.0, "x": x, "y": y, "w": w, "h": h }))].into_iter().collect(),
            })
        };
        let g = doc_page(1, vec![make_clip("c1", 100.0, 200.0, 300.0, 200.0)]);
        assert_eq!(find_pinned_clip(&g, [100.0, 200.0, 300.0, 200.0]).as_deref(), Some("c1"));
        // Slight jitter still matches (IoU > 0.75).
        assert_eq!(find_pinned_clip(&g, [108.0, 206.0, 290.0, 194.0]).as_deref(), Some("c1"));
        // Partial overlap or disjoint box does not match.
        assert_eq!(find_pinned_clip(&g, [250.0, 200.0, 300.0, 200.0]), None);
        assert_eq!(find_pinned_clip(&g, [500.0, 500.0, 100.0, 100.0]), None);

        let outline = [
            DocOutlineItem { title: "1 Intro".into(), doc_page: 1, board_idx: 1, level: 0 },
            DocOutlineItem { title: "2 Method".into(), doc_page: 4, board_idx: 4, level: 0 },
            DocOutlineItem { title: "3 Results".into(), doc_page: 7, board_idx: 7, level: 0 },
        ];
        assert_eq!(active_outline_idx(&[], 0), None);
        assert_eq!(active_outline_idx(&outline, 0), None);
        assert_eq!(active_outline_idx(&outline, 1), Some(0));
        assert_eq!(active_outline_idx(&outline, 3), Some(0));
        assert_eq!(active_outline_idx(&outline, 4), Some(1));
        assert_eq!(active_outline_idx(&outline, 10), Some(2));
    }

    #[test]
    fn study_notes_hub_extracts_counts_and_resets_filter() {
        let mut r1 = region_node("r1", "Key claim", Some("  Main  claim text "), [10, 20, 100, 30], None);
        r1.marks.push("星标".into());
        let c1 = alcyo_board::graph::Ordered::new(alcyo_board::graph::NodeData {
            id: "c1".into(),
            label: "Table 1".into(),
            aliases: vec![],
            kind: Kind::Clip,
            parent: None,
            group: None,
            marks: vec![],
            icon: None,
            ink: "ink".into(),
            extra: [("text".into(), json!("78.4 vs 72.1"))].into_iter().collect(),
        });
        let p1 = doc_page(1, vec![r1, c1]);
        let p2 = doc_page(2, vec![]);
        let notes = vec![(2, "[p.2] Follow up on ablation".to_string())];
        let items = extract_study_items(&[p1, p2], &[0, 1], &notes);
        assert_eq!(items.len(), 3);
        assert_eq!(study_counts(&items), (1, 1, 1));
        assert_eq!(items[0].kind, StudyKind::Mark);
        assert_eq!(items[0].text, "Main claim text");
        assert_eq!(items[0].rect, Some([10.0, 20.0, 100.0, 30.0]));
        assert_eq!(items[1].kind, StudyKind::Clip);
        assert_eq!(items[2].kind, StudyKind::Note);
        assert_eq!(items[2].doc_page, 1);
        assert_eq!(items[2].text, "Follow up on ablation");

        let mut rs = ReaderState::default();
        rs.sync_doc(Some("a"));
        rs.study_filter = Some(StudyKind::Note);
        rs.sync_doc(Some("b"));
        assert_eq!(rs.study_filter, None);
    }

    #[test]
    fn equation_cross_refs_rects_and_reverse_citation_usages() {
        let mut p1 = doc_page(1, vec![
            region_node("b1", "Intro", Some("As shown in [2], [1, 3] and Eq. (2) (公式 2), see [12] too."), [20, 40, 300, 30], None),
            region_node("eq2", "L = L_ce + 0.1 * L_kl (2)", None, [20, 120, 260, 32], None),
            region_node("ref2", "[2] Devlin et al. BERT.", None, [20, 400, 280, 24], None),
        ]);
        p1.extra.insert("references".into(), json!([[1, "Ref 1"], [2, "Devlin et al."], [3, "Ref 3"]]));
        let p2 = doc_page(2, vec![
            region_node("b2", "Ablation", Some("Following [1-3] and Equation 2 we drop KL."), [20, 50, 300, 30], None),
        ]);
        let boards = [p1, p2];
        let refs = extract_references(&boards, &[0, 1]);

        let cites = find_citations("Compare Eq. (2) and 公式 2 with [2].", &refs, &boards, &[0, 1]);
        assert!(cites.iter().any(|c| matches!(c, CrossRef::Citation { number: 2, .. })));
        assert!(cites.iter().any(|c| matches!(c, CrossRef::Target { doc_page: 0, node_id, rect: Some(r), .. } if node_id == "eq2" && r[1] == 120.0)));
        assert_eq!(cites.iter().filter(|c| matches!(c, CrossRef::Target { .. })).count(), 1, "dedups Eq. (2) and 公式 2");

        let usages = find_ref_usages(2, &boards, &[0, 1]);
        assert_eq!(usages.len(), 2, "must find [2] and [1-3] while skipping bibliography self-entry and [12]");
        assert_eq!(usages[0].node_id, "b1");
        assert_eq!(usages[0].rect, Some([20.0, 40.0, 300.0, 30.0]));
        assert_eq!(usages[1].node_id, "b2");
        assert_eq!(usages[1].doc_page, 1);

        let mut rs = ReaderState::default();
        rs.sync_doc(Some("a"));
        rs.ref_usage_cursor = Some((2, 1));
        rs.sync_doc(Some("b"));
        assert_eq!(rs.ref_usage_cursor, None);
    }

    #[test]
    fn paper_margins_clamp_step_and_studio_sheet_bounds() {
        let mut m = PaperMargins { left: -0.5, right: 2.5 }.clamped();
        assert_eq!((m.left, m.right), (PAPER_MARGIN_MIN, PAPER_MARGIN_MAX));
        m.step_left(0.10);
        m.step_right(-0.10);
        assert!(m.matches(0.10, 1.10));

        let sheet = StudioSheet::new((600.0, 800.0), None, PaperMargins { left: 0.25, right: 0.60 }, None);
        assert!((sheet.x0() - -150.0).abs() < 1e-3);
        assert!((sheet.x1() - 960.0).abs() < 1e-3);
        assert!((sheet.width() - 1110.0).abs() < 1e-3);
        assert!((sheet.height() - 800.0).abs() < 1e-3);

        // AI notes extending right or downward expand the sheet gracefully.
        let expanded = StudioSheet::new((600.0, 800.0), None, PaperMargins { left: 0.0, right: 0.0 }, Some([0.0, 0.0, 900.0, 1100.0]));
        assert!(expanded.right_w >= 316.0);
        assert!(expanded.content_bottom >= 1124.0);

        // Point hit-testing & clamping include left/right margins and exclude the outer desk void.
        assert!(sheet_contains_with_slop([-140.0, 100.0], &sheet, 0.0), "left margin is writable");
        assert!(sheet_contains_with_slop([950.0, 100.0], &sheet, 0.0), "right margin is writable");
        assert!(!sheet_contains_with_slop([-400.0, 100.0], &sheet, 24.0), "far outer void rejected");
        assert_eq!(clamp_point_to_sheet([-500.0, 999.0], &sheet), [-150.0, 800.0]);
    }

    #[test]
    fn fixed_fit_and_clamp_prevent_infinite_void_and_avoid_transcript_panel() {
        let sheet = StudioSheet::new((600.0, 800.0), None, PaperMargins { left: 0.25, right: 0.60 }, None);
        let size = (1280.0, 860.0);
        let insets = [24.0, 64.0, 24.0, 80.0];
        let fit = fixed_fit_view(size, insets, None, &sheet, FitMode::FitPage);
        assert!(fit.k > 0.5, "sheet fits readably: {fit:?}");

        // Zooming way out clamps back to fit scale (never shrinks into a tiny postage stamp).
        let shrunk = clamp_fixed_view(ReaderView { k: 0.08, x: 5000.0, y: -5000.0 }, size, insets, None, &sheet);
        assert!((shrunk.k - fit.k).abs() < 1e-4, "min zoom clamped to fit: {shrunk:?} vs {fit:?}");
        assert!((shrunk.x - fit.x).abs() < 1e-2 && (shrunk.y - fit.y).abs() < 1e-2, "centered at fit scale");

        // Zoomed in, panning far outside clamps cleanly to sheet edges.
        let panned = clamp_fixed_view(ReaderView { k: 2.0, x: -9000.0, y: 9000.0 }, size, insets, None, &sheet);
        assert!(panned.x >= sheet.x0() - (insets[0] + STUDIO_PAD_X) / 2.0 - 1.0);
        assert!(panned.y <= sheet.y1() + STUDIO_PAD_Y / 2.0);

        // With a tall right-side Transcript card, effective_free_rect shrinks to keep sheet uncovered.
        let clear = effective_free_rect(size, insets, Some([940.0, 70.0, 320.0, 760.0]));
        assert!(clear[0] + clear[2] <= 940.0 - 11.0, "stays left of transcript card: {clear:?}");
        let with_panel = fixed_fit_view(size, insets, Some([940.0, 70.0, 320.0, 760.0]), &sheet, FitMode::FitPage);
        assert!(with_panel.k < fit.k, "scales down cleanly to fit beside panel: {with_panel:?} vs {fit:?}");
    }

    #[test]
    fn margin_pattern_round_trips_and_edge_drag_resizes_cleanly() {
        for p in MarginPattern::ALL {
            assert_eq!(MarginPattern::from_setting(p.as_setting()), p);
        }
        assert_eq!(MarginPattern::from_setting("unknown"), MarginPattern::Blank);

        let sheet = StudioSheet::new((600.0, 800.0), None, PaperMargins { left: 0.25, right: 0.60 }, None);
        assert_eq!(hit_margin_edge(-152.0, 400.0, &sheet, 1.0), Some(MarginEdge::Left));
        assert_eq!(hit_margin_edge(965.0, 400.0, &sheet, 1.0), Some(MarginEdge::Right));
        assert_eq!(hit_margin_edge(200.0, 400.0, &sheet, 1.0), None);
        assert_eq!(hit_margin_edge(-150.0, -50.0, &sheet, 1.0), None, "outside vertical range");
        assert_eq!(hit_margin_edge(-150.0, 400.0, &sheet, 0.0), None, "zero scale");

        // Zero-width margin wing cannot be edge-dragged.
        let no_left = StudioSheet::new((600.0, 800.0), None, PaperMargins { left: 0.0, right: 0.50 }, None);
        assert_eq!(hit_margin_edge(0.0, 400.0, &no_left, 1.0), None);

        // Ratios quantize to 0.05 increments and clamp cleanly to [PAPER_MARGIN_MIN, PAPER_MARGIN_MAX].
        assert!((dragged_margin_ratio(MarginEdge::Left, -212.0, &sheet) - 0.35).abs() < 1e-4);
        assert!((dragged_margin_ratio(MarginEdge::Right, 1085.0, &sheet) - 0.80).abs() < 1e-4);
        assert_eq!(dragged_margin_ratio(MarginEdge::Left, 999.0, &sheet), PAPER_MARGIN_MIN);
        assert_eq!(dragged_margin_ratio(MarginEdge::Right, 9999.0, &sheet), PAPER_MARGIN_MAX);

        // Peeking adjacent pages above and below the active sheet are clickable.
        let prev = Some((600.0, 800.0));
        let next = Some((600.0, 800.0));
        assert_eq!(hit_peek_page(100.0, -50.0, &sheet, prev, next), Some(-1));
        assert_eq!(hit_peek_page(100.0, sheet.height() + STUDIO_PAGE_GAP + 20.0, &sheet, prev, next), Some(1));
        assert_eq!(hit_peek_page(100.0, 400.0, &sheet, prev, next), None);
        assert_eq!(hit_peek_page(-50.0, -50.0, &sheet, prev, next), None);
    }

    #[test]
    fn hit_margin_edge_with_tol_supports_wider_touch_targets() {
        let sheet = StudioSheet::new((600.0, 800.0), None, PaperMargins { left: 0.25, right: 0.60 }, None);
        assert_eq!(hit_margin_edge(-174.0, 400.0, &sheet, 1.0), None);
        assert_eq!(hit_margin_edge_with_tol(-174.0, 400.0, &sheet, 1.0, 28.0), Some(MarginEdge::Left));
        assert_eq!(hit_margin_edge_with_tol(984.0, 400.0, &sheet, 1.0, 28.0), Some(MarginEdge::Right));
    }

    #[test]
    fn localize_visual_label_rewrites_chinese_prefixes_outside_chinese_ui() {
        assert_eq!(localize_visual_label("图 1：Overview", "Fig", "Tab", "Eq", false), "Fig 1: Overview");
        assert_eq!(localize_visual_label("表 2：Metrics", "Fig", "Tab", "Eq", false), "Tab 2: Metrics");
        assert_eq!(localize_visual_label("公式 (3)", "Fig", "Tab", "Eq", false), "Eq (3)");
        assert_eq!(localize_visual_label("Figure 9: Results", "Fig", "Tab", "Eq", false), "Figure 9: Results");
        assert_eq!(localize_visual_label("图 1：总览", "图", "表", "公式", true), "图 1：总览");
    }

    #[test]
    fn swipe_page_dir_handles_horizontal_swipes_edges_and_vertical_scrolls() {
        assert_eq!(swipe_page_dir(-120.0, 10.0, -200.0, 0.0, true, true), Some(1));
        assert_eq!(swipe_page_dir(120.0, -15.0, 200.0, 0.0, true, true), Some(-1));
        assert_eq!(swipe_page_dir(-120.0, 10.0, -600.0, 0.0, true, false), None);
        assert_eq!(swipe_page_dir(120.0, 10.0, 600.0, 0.0, false, true), None);
        assert_eq!(swipe_page_dir(-40.0, -140.0, -100.0, -500.0, true, true), None);
        assert_eq!(swipe_page_dir(-8.0, 0.0, -600.0, 10.0, true, true), Some(1));
        assert_eq!(swipe_page_dir(8.0, 0.0, 600.0, 10.0, true, true), Some(-1));
    }

    #[test]
    fn overscroll_flip_accumulates_respects_cooldown_and_resets() {
        let t0 = Instant::now();
        let mut f = OverscrollFlip::default();

        // Accumulate positive overscroll to flip forward.
        assert_eq!(f.push(60.0, t0), None);
        assert_eq!(f.push(60.0, t0 + Duration::from_millis(50)), None);
        assert_eq!(f.push(30.0, t0 + Duration::from_millis(100)), Some(1));

        // Cooldown suppresses immediate repeat.
        assert_eq!(f.push(200.0, t0 + Duration::from_millis(300)), None);

        // After cooldown, negative overscroll flips backward.
        let t1 = t0 + Duration::from_millis(600);
        assert_eq!(f.push(-80.0, t1), None);
        assert_eq!(f.push(-70.0, t1 + Duration::from_millis(40)), Some(-1));

        // Reversing direction resets accumulator.
        let t2 = t1 + Duration::from_millis(600);
        assert_eq!(f.push(100.0, t2), None);
        assert_eq!(f.push(-10.0, t2 + Duration::from_millis(20)), None);
        assert_eq!(f.push(-100.0, t2 + Duration::from_millis(40)), None);

        // Pausing >320ms resets accumulator.
        let t3 = t2 + Duration::from_millis(600);
        assert_eq!(f.push(100.0, t3), None);
        assert_eq!(f.push(60.0, t3 + Duration::from_millis(400)), None);

        // Non-boundary scroll (0.0) resets accumulator.
        let t4 = t3 + Duration::from_millis(1000);
        assert_eq!(f.push(100.0, t4), None);
        assert_eq!(f.push(0.0, t4 + Duration::from_millis(20)), None);
        assert_eq!(f.push(60.0, t4 + Duration::from_millis(40)), None);
    }

    #[test]
    fn fixed_fit_view_bottom_lands_at_bottom_clamp_edge() {
        let sheet = StudioSheet::new((600.0, 900.0), None, PaperMargins { left: 0.15, right: 0.25 }, None);
        let size = (1024.0, 640.0);
        let insets = [0.0, 46.0, 0.0, 0.0];

        let top_v = fixed_fit_view_at(size, insets, None, &sheet, FitMode::FitWidth, PageEdge::Top);
        let bot_v = fixed_fit_view_at(size, insets, None, &sheet, FitMode::FitWidth, PageEdge::Bottom);
        assert!(bot_v.y > top_v.y, "bottom entry must sit lower than top entry: {bot_v:?} vs {top_v:?}");
        assert!((bot_v.k - top_v.k).abs() < 1e-6);
        assert!((bot_v.x - top_v.x).abs() < 1e-6);

        let clamped = clamp_fixed_view(bot_v, size, insets, None, &sheet);
        assert!((clamped.y - bot_v.y).abs() < 1e-3, "bottom entry must match clamp edge: {clamped:?} vs {bot_v:?}");

        let fit_top = fixed_fit_view(size, insets, None, &sheet, FitMode::FitPage);
        let fit_bot = fixed_fit_view_at(size, insets, None, &sheet, FitMode::FitPage, PageEdge::Bottom);
        assert_eq!(fit_top, fit_bot, "when sheet fits within viewport, edge alignment is unchanged");
    }

    #[test]
    fn paper_tint_setting_round_trips() {
        for tint in [PaperTint::Normal, PaperTint::Sepia, PaperTint::Dim] {
            assert_eq!(PaperTint::from_setting(tint.as_setting()), tint);
        }
        assert_eq!(PaperTint::from_setting("unknown"), PaperTint::Normal);
    }

    #[test]
    fn reader_keys_supports_home_end_and_shift_arrows() {
        let mut keys = ReaderKeys::default();
        assert_eq!(keys.handle_key("home", false, false, false, false), Some(ReaderAction::GotoFirstPage));
        assert_eq!(keys.handle_key("end", false, false, false, false), Some(ReaderAction::GotoLastPage));
        assert_eq!(keys.handle_key("right", true, false, false, false), Some(ReaderAction::NextPage(1)));
        assert_eq!(keys.handle_key("left", true, false, false, false), Some(ReaderAction::PrevPage(1)));
        assert_eq!(keys.handle_key("3", false, false, false, false), None);
        assert_eq!(keys.handle_key("right", true, false, false, false), Some(ReaderAction::NextPage(3)));
    }

    #[test]
    fn toggle_margins_and_citations_are_mutually_exclusive() {
        let mut s = ReaderState::default();
        assert!(!s.margins_open && !s.cite_open);

        s.toggle_margins();
        assert!(s.margins_open && !s.cite_open);

        s.toggle_citations();
        assert!(!s.margins_open && s.cite_open);

        s.toggle_margins();
        assert!(s.margins_open && !s.cite_open);

        s.toggle_margins();
        assert!(!s.margins_open && !s.cite_open);

        s.toggle_citations();
        assert!(!s.margins_open && s.cite_open);

        s.toggle_citations();
        assert!(!s.margins_open && !s.cite_open);
    }

    #[test]
    fn split_layout_clamps_and_routes_panes() {
        let sl = SplitLayout::compute(100.0, 1000.0, 0.52);
        assert!((sl.pdf_x - 100.0).abs() < 1e-4);
        assert!((sl.pdf_w - 520.0).abs() < 1e-4);
        assert!((sl.divider_x - 620.0).abs() < 1e-4);
        assert!((sl.ws_x - 620.0).abs() < 1e-4);
        assert!((sl.ws_w - 480.0).abs() < 1e-4);
        assert_eq!(sl.pane_at(619.0), SplitPane::Pdf);
        assert_eq!(sl.pane_at(620.0), SplitPane::Workspace);
        assert!(sl.hit_divider(628.0, 12.0));
        assert!(!sl.hit_divider(640.0, 12.0));
        assert_eq!(SplitLayout::dragged_ratio(100.0, 1000.0, 100.0), SPLIT_RATIO_MIN);
        assert_eq!(SplitLayout::dragged_ratio(100.0, 1000.0, 1100.0), SPLIT_RATIO_MAX);
        let narrow = SplitLayout::compute(0.0, 420.0, 0.1);
        assert!(narrow.pdf_w >= 180.0 && narrow.ws_w >= 180.0);
    }

    #[test]
    fn zoomed_ws_clamps_range_and_preserves_anchor() {
        let v = ReaderView { k: 1.0, x: 100.0, y: 200.0 };
        let anchor = [200.0, 150.0];
        let z_in = zoomed_ws(v, anchor, 10.0);
        assert!((z_in.k - WS_MAX_ZOOM).abs() < 1e-6);
        let before = (v.x + anchor[0] / v.k, v.y + anchor[1] / v.k);
        let after = (z_in.x + anchor[0] / z_in.k, z_in.y + anchor[1] / z_in.k);
        assert!((before.0 - after.0).abs() < 1e-3 && (before.1 - after.1).abs() < 1e-3);
        let z_out = zoomed_ws(v, anchor, 0.001);
        assert!((z_out.k - WS_MIN_ZOOM).abs() < 1e-6);
    }

    #[test]
    fn adaptive_grid_step_stays_legible_down_to_3_percent() {
        assert_eq!(adaptive_grid_step(1.0, 24.0), 24.0);
        assert_eq!(adaptive_grid_step(0.25, 24.0), 96.0);
        let step_3 = adaptive_grid_step(0.03, 24.0);
        assert!(step_3 * 0.03 >= 18.0 && step_3 * 0.03 < 36.0, "step_3={step_3}");
    }

    #[test]
    fn initial_workspace_view_fits_content_or_sits_beside_pdf() {
        let empty = initial_workspace_view((600.0, 800.0), (500.0, 700.0), &[]);
        assert!((empty.k - 0.85).abs() < 1e-5);
        assert!((empty.x - 632.0).abs() < 1e-4);
        let populated = initial_workspace_view((600.0, 800.0), (500.0, 700.0), &[[700.0, 100.0, 200.0, 150.0], [900.0, 400.0, 250.0, 100.0]]);
        assert!(populated.k >= 0.15 && populated.k <= 1.0);
        let cx = populated.x + 250.0 / populated.k;
        let cy = populated.y + 350.0 / populated.k;
        assert!((cx - 925.0).abs() < 1.0 && (cy - 300.0).abs() < 1.0);
    }

    #[test]
    fn smart_clip_drop_avoids_overlaps() {
        let p0 = smart_clip_drop(600.0, 120.0, 240.0, 90.0, &[]);
        assert_eq!(p0, [636.0, 120.0]);
        let occupied = [[636.0, 120.0, 240.0, 90.0], [636.0, 226.0, 240.0, 60.0]];
        let p1 = smart_clip_drop(600.0, 140.0, 240.0, 90.0, &occupied);
        assert_eq!(p1, [636.0, 302.0]);
    }

    #[test]
    fn page_slide_helpers_track_commit_and_ease_smoothly() {
        let stride = page_slide_stride(500.0, 800.0);
        assert!((stride - (800.0 * 0.92 + PAGE_SLIDE_GAP_PX)).abs() < 1e-3);
        assert!((page_slide_stride(900.0, 800.0) - (900.0 + PAGE_SLIDE_GAP_PX)).abs() < 1e-3);

        // 1:1 follow when neighbor exists, rubber-band at ends, reject vertical/non-edge.
        assert_eq!(page_swipe_offset(-120.0, 10.0, true, true, true, true), -120.0);
        assert_eq!(page_swipe_offset(120.0, 10.0, true, true, true, true), 120.0);
        assert_eq!(page_swipe_offset(120.0, 10.0, true, true, false, true), 30.0);
        assert_eq!(page_swipe_offset(-120.0, 10.0, true, true, true, false), -30.0);
        assert_eq!(page_swipe_offset(-120.0, 10.0, true, false, true, true), 0.0);
        assert_eq!(page_swipe_offset(-60.0, 80.0, true, true, true, true), 0.0);
        assert_eq!(page_swipe_offset(-4.0, 0.0, true, true, true, true), 0.0);

        // Distance threshold, fast flick, and spring-back cancel.
        assert_eq!(page_swipe_commit(-200.0, 0.0, 800.0, true, true), Some(1));
        assert_eq!(page_swipe_commit(200.0, 0.0, 800.0, true, true), Some(-1));
        assert_eq!(page_swipe_commit(-30.0, -500.0, 800.0, true, true), Some(1));
        assert_eq!(page_swipe_commit(30.0, 500.0, 800.0, true, true), Some(-1));
        assert_eq!(page_swipe_commit(-80.0, -100.0, 800.0, true, true), None);
        assert_eq!(page_swipe_commit(-200.0, -800.0, 800.0, true, false), None);

        // Monotonic cubic ease-out decaying to None at duration.
        let r0 = page_slide_remaining(400.0, 0.0, 0.26).unwrap();
        let r1 = page_slide_remaining(400.0, 0.13, 0.26).unwrap();
        assert!((r0 - 400.0).abs() < 1e-3);
        assert!((r1 - 50.0).abs() < 1e-2 && r1 < r0);
        assert_eq!(page_slide_remaining(400.0, 0.26, 0.26), None);
        assert_eq!(page_slide_remaining(0.1, 0.05, 0.26), None);
    }

    #[test]
    fn zoom_needs_reset_detects_drift_beyond_three_percent() {
        assert!(!zoom_needs_reset(1.0, 1.0));
        assert!(!zoom_needs_reset(1.02, 1.0));
        assert!(!zoom_needs_reset(0.98, 1.0));
        assert!(zoom_needs_reset(1.04, 1.0));
        assert!(zoom_needs_reset(0.95, 1.0));
        assert!(!zoom_needs_reset(1.2, 0.0));
    }
}
