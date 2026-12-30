//! The iPad's pen rail (round 9, direction A; 5A of TestFlight 0.36.1): one glass capsule of tools and colours.
//! Drag it by its glass, anywhere that is not a control; let go near an edge and it docks there, re-oriented, in
//! the stretch of that edge nothing else floats over; let go elsewhere and it floats. "…" › Minimise folds it into
//! a puck. The selected tool opens its options, the wheel a colour
//! picker, "…" a menu. Where it goes is worked out in `ipad_rail`; this draws it and takes its touches.

use super::ipad::{alpha, arrive, glass, soft, spring, Drag, Frame, Grab, CARD_H, MOVE};
use super::ipad_rail::{self as rail, Edge, Placement, Side, Spot, Tool, Zone};
use super::*;
use gpui_kit::{AnyElement, BoxShadow, Focusable as _, FontWeight};

/// A popover of the rail's.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Pop {
    Tool(Tool),
    Picker,
    Menu,
}

/// The colour picker's tabs.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub(super) enum Tab {
    #[default]
    Grid,
    Spectrum,
    Sliders,
}

/// Popover sizes (round 9 §5–7).
const TOOL_POP_W: f32 = 300.0;
const PICKER_W: f32 = 324.0;
const MENU_W: f32 = 300.0;
/// How far a popover stands off the rail, and the arrow pointing back at it.
const POP_GAP: f32 = 14.0;
const ARROW: f32 = 14.0;

/// What the rail keeps on the screen beside the saved `Pens`.
pub(super) struct RailChrome {
    pub(super) pop: Option<Pop>,
    pub(super) tab: Tab,
    /// The eyedropper is out: the next tap on a stroke takes its colour. And where the finger is, with the colour
    /// under it, for the loupe.
    pub(super) eyedropper: bool,
    pub(super) loupe: Option<(Point<Pixels>, Option<u32>)>,
    pub(super) scroll: gpui_kit::ScrollHandle,
    /// The dock's width, as last laid out, for the rail to keep clear of it.
    pub(super) dock_w: Rc<Cell<f32>>,
    /// The rail and the puck as last placed, and the screen they were placed on.
    pub(super) at: Option<(Placement, Placement, rail::Screen)>,
    /// The hex field of the picker's sliders, made when first shown.
    pub(super) hex: Option<Entity<InputState>>,
    /// A slider or the spectrum being dragged.
    pub(super) sliding: Option<&'static str>,
    /// The tool the eraser was taken up from, for the Pencil's double tap to go back to.
    pub(super) before_eraser: Option<Tool>,
    /// A stroke is being watched for a hold that straightens it.
    pub(super) watching: bool,
    read: bool,
}

impl RailChrome {
    pub(super) fn new() -> Self {
        Self { pop: None, tab: Tab::Grid, eyedropper: false, loupe: None, scroll: gpui_kit::ScrollHandle::new(), dock_w: Rc::new(Cell::new(530.0)), at: None, hex: None, sliding: None, before_eraser: None, watching: false, read: false }
    }
}

/// The fill of a popover.
fn pop_fill() -> Hsla {
    if theme::is_dark() { alpha(0x24_24_26, 0.94) } else { alpha(0xff_ff_ff, 1.0) }
}

fn pop_surface(el: gpui_kit::Stateful<gpui_kit::Div>, w: f32) -> gpui_kit::Stateful<gpui_kit::Div> {
    let dark = theme::is_dark();
    let rim = BoxShadow { color: if dark { alpha(0xff_ff_ff, 0.12) } else { alpha(0, 0.06) }, offset: point(px(0.), px(0.)), blur_radius: px(0.), spread_radius: px(0.5), inset: true };
    let drop = BoxShadow { color: alpha(0, if dark { 0.6 } else { 0.18 }), offset: point(px(0.), px(18.)), blur_radius: px(50.), spread_radius: px(0.), inset: false };
    el.occlude().w(px(w)).rounded(px(20.)).bg(pop_fill()).shadow(vec![rim, drop]).text_color(rgb(pal().text))
}

/// A colour on the screen, from one the board keeps: as it is drawn on the board's paper (theme::board), not
/// as the dark theme would turn it for the glass around it, so a swatch is the ink the pen lays down.
fn shown(color: u32) -> Hsla {
    rgb(theme::board().ink(color)).into()
}

/// The thin edge a swatch or ink of the board's needs to be seen on the rail's glass, if it does.
fn edge_on_glass(color: u32) -> Option<Hsla> {
    let dark = theme::is_dark();
    rail::needs_edge(theme::board().ink(color), if dark { 0x1c_1c_1e } else { 0xff_ff_ff }).then(|| if dark { alpha(0xff_ff_ff, 0.55) } else { alpha(0, 0.45) })
}

fn shown_a(color: u32, a: f32) -> Hsla {
    let mut c = shown(color);
    c.a = a;
    c
}

/// A checkerboard under what has some see-through, in quads.
fn checker(bounds: Bounds<Pixels>, cell: f32, window: &mut Window) {
    let (light, dark) = if theme::is_dark() { (alpha(0x5a_5a_5e, 1.0), alpha(0x3a_3a_3c, 1.0)) } else { (alpha(0xff_ff_ff, 1.0), alpha(0xd8_d8_dc, 1.0)) };
    window.paint_quad(gpui_kit::fill(bounds, light));
    let (w, h) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
    let (cols, rows) = ((w / cell).ceil() as usize, (h / cell).ceil() as usize);
    for r in 0..rows {
        for c in 0..cols {
            if (r + c) % 2 == 1 {
                let cw = cell.min(w - c as f32 * cell);
                let ch = cell.min(h - r as f32 * cell);
                window.paint_quad(gpui_kit::fill(Bounds::new(bounds.origin + point(px(c as f32 * cell), px(r as f32 * cell)), size(px(cw), px(ch))), dark));
            }
        }
    }
}

/// The colour wheel: a ring of every hue around a dot of the colour in use.
fn wheel(color: u32, chosen: bool) -> gpui_kit::Div {
    let ring = canvas(
        |_, _, _| (),
        move |bounds: Bounds<Pixels>, (), window: &mut Window, _| {
            let c = bounds.center();
            let (outer, inner) = (12.0_f32, 8.0_f32);
            let n = 48;
            for i in 0..n {
                let a0 = i as f32 / n as f32 * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
                let a1 = (i + 1) as f32 / n as f32 * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2 + 0.01;
                let at = |r: f32, a: f32| c + point(px(r * a.cos()), px(r * a.sin()));
                let mut pb = PathBuilder::fill();
                pb.move_to(at(inner, a0));
                pb.line_to(at(outer, a0));
                pb.line_to(at(outer, a1));
                pb.line_to(at(inner, a1));
                pb.close();
                if let Ok(path) = pb.build() {
                    window.paint_path(path, rgb(rail::hsl(i as f32 / n as f32 * 360.0, 0.9, 0.55)));
                }
            }
        },
    )
    .absolute()
    .size_full();
    div()
        .relative()
        .size(px(24.))
        .flex()
        .items_center()
        .justify_center()
        .child(ring)
        .child(div().size(px(14.)).rounded_full().bg(shown(color)))
        .when(chosen, |d| d.child(div().absolute().size(px(33.)).left(px(-4.5)).top(px(-4.5)).rounded_full().border(px(2.)).border_color(rgb(pal().text))))
}

impl Workbench {
    /// Read the rail's saved state once, and take up the tool it had in hand.
    pub(super) fn rail_read(&mut self) {
        if self.ipad.rail.read {
            return;
        }
        self.ipad.rail.read = true;
        self.ipad.pens = rail::Pens::from_value(&self.form.saved.pen);
        if self.editable() {
            self.rail_sync();
        }
    }

    /// Keep what the rail has now in the saved settings.
    pub(super) fn rail_save(&mut self) {
        self.form.saved.pen = self.ipad.pens.to_value();
        if let Err(e) = self.form.saved.save() {
            eprintln!("pen settings: {e:#}");
        }
    }

    /// The tool in hand on the board, as the rail shows it.
    pub(super) fn rail_tool(&self) -> Option<Tool> {
        let ink = self.ink.borrow();
        if ink.cropping {
            Some(Tool::Crop)
        } else if ink.circling {
            Some(Tool::Lasso)
        } else if ink.marking && ink.mark_tool == ERASER {
            Some(Tool::Eraser)
        } else if ink.marking && ink.mark_look.is_some() {
            Some(self.ipad.pens.tool).filter(|t| t.inks())
        } else if self.ipad.pens.tool == Tool::Hand {
            // Nothing down on the board: the Hand is in hand.
            Some(Tool::Hand)
        } else {
            None
        }
    }

    /// Take up a tool from the rail.
    pub(super) fn rail_take(&mut self, tool: Tool) {
        if tool == Tool::Eraser && self.ipad.pens.tool != Tool::Eraser {
            self.ipad.rail.before_eraser = Some(self.ipad.pens.tool);
        }
        self.ipad.pens.tool = tool;
        if tool.inks() {
            self.ipad.pens.last_ink = tool;
        }
        self.rail_sync();
    }

    /// Put the rail's tool in hand on the board, with its look.
    pub(super) fn rail_sync(&mut self) {
        let pens = &self.ipad.pens;
        let mut ink = self.ink.borrow_mut();
        ink.put_tools_down();
        ink.snap_hold = pens.snap_shapes;
        ink.erase_part = None;
        match pens.tool {
            // The Hand puts every tool down: a touch moves the board, a tap selects.
            Tool::Hand => {}
            Tool::Lasso => ink.circling = true,
            Tool::Crop => ink.cropping = true,
            Tool::Eraser => {
                ink.marking = true;
                ink.mark_tool = ERASER;
                ink.erase_part = pens.erase_part.then_some(pens.eraser_width);
            }
            tool => {
                let s = pens.ink(tool);
                ink.marking = true;
                ink.mark_tool = if tool == Tool::Highlighter { "yellow" } else { "pen-black" };
                ink.mark_look = Some(MarkLook { color: s.color, width: s.width, alpha: s.opacity, pencil: tool == Tool::Pencil, pressure: tool != Tool::Highlighter && s.pressure });
            }
        }
    }

    /// A meeting was opened on the iPad: a new one with the last pen in hand (you came to write), a past one with
    /// the Hand (you came to read, and the first touch should leave no mark). Stepping back into the meeting that
    /// was open keeps what was in hand; that never comes here.
    pub(super) fn rail_on_open(&mut self, fresh: bool) {
        if !crate::platform::ipad_layout() {
            return;
        }
        self.rail_read();
        let tool = if fresh { self.ipad.pens.last_ink } else { Tool::Hand };
        self.ipad.rail.pop = None;
        if self.editable() {
            self.rail_take(tool);
        } else {
            self.ipad.pens.tool = tool;
        }
        self.rail_save();
    }

    /// The Pencil's double tap or squeeze set to the eraser: the eraser, or back to what was in hand before it.
    pub(super) fn rail_toggle_eraser(&mut self) {
        let now = self.rail_tool();
        let before = if now == Some(Tool::Eraser) { self.ipad.rail.before_eraser.take() } else { None };
        self.rail_take(rail::eraser_toggled(now, before, self.ipad.pens.last_ink));
    }

    /// Set the current ink tool's colour (taking it up again if the eraser or lasso was in hand).
    pub(super) fn rail_colour(&mut self, color: u32) {
        let tool = self.ipad.pens.ink_tool();
        self.ipad.pens.ink_mut(tool).color = pal().kept(color);
        if self.ipad.pens.tool != tool || self.rail_tool() != Some(tool) {
            self.rail_take(tool);
        } else {
            self.rail_sync();
        }
    }

    /// Fold the rail into its puck, the puck's middle where the grabber was.
    pub(super) fn rail_minimise(&mut self) {
        if let Some((p, _, s)) = self.ipad.rail.at.clone() {
            let (cx, cy) = p.rect.centre();
            self.ipad.pens.puck = Spot { edge: p.edge, cx: cx / s.w.max(1.0), cy: cy / s.h.max(1.0) };
        }
        self.ipad.pens.minimised = true;
        self.ipad.rail.pop = None;
    }

    /// Open the rail out of its puck, centred where the puck was.
    pub(super) fn rail_expand(&mut self) {
        let mut spot = self.ipad.pens.puck;
        if let Some((_, puck, s)) = self.ipad.rail.at.clone() {
            spot = rail::spot_of(&s, &puck);
        }
        if spot.edge != Edge::Float {
            self.ipad.pens.vertical = spot.edge.vertical(self.ipad.pens.vertical);
        }
        self.ipad.pens.rail = spot;
        self.ipad.pens.minimised = false;
    }

    /// The screen as the rail sees it: what floats over the board, as zones to keep clear of. The dock, the
    /// transcript panel (or its tab) and the map come from where the layout puts them (`ipad_dock_rect`,
    /// `ipad_card_rect`, `ipad_map_place`), so wherever it puts them the rail keeps clear.
    pub(super) fn ipad_rail_screen(&self, f: &Frame, map_shown: bool) -> rail::Screen {
        let top = f.top() + 10.0 + CARD_H + 6.0;
        let mut zones = vec![Zone { rect: self.ipad_dock_rect(f), floor: true }];
        let card = self.ipad_card_rect(f);
        // A bottom sheet runs under the bottom lane, as the dock does.
        let bottom_sheet = self.side_shown() && self.ipad_panels_now().is_some_and(|(_, l)| l.panel.mode == super::ipad_panels::Mode::Bottom);
        zones.push(Zone { rect: card, floor: bottom_sheet });
        if let Some(map) = self.ipad_map_place(f).filter(|_| map_shown) {
            zones.push(Zone { rect: map, floor: map.y > f.h / 2.0 });
        }
        rail::Screen { w: f.w, h: f.h, top, zones, bars: Self::ipad_bars_for(f, self.reader_doc_context().is_some()) }
    }

    /// How many tools the rail has now: crop joins them on an imported page.
    fn rail_tools(&self) -> Vec<Tool> {
        let mut tools = vec![Tool::Hand, Tool::Lasso, Tool::Pen, Tool::Pencil, Tool::Highlighter, Tool::Eraser];
        if self.live.graph.underlay().is_some() {
            tools.push(Tool::Crop);
        }
        tools
    }

    /// How many tools the rail shows now.
    pub(super) fn rail_tool_count(&self) -> usize {
        self.rail_tools().len()
    }

    /// Place the rail and the puck on this screen, and keep where they went.
    pub(super) fn rail_place(&mut self, f: &Frame, map_shown: bool) -> (Placement, Placement) {
        let s = self.ipad_rail_screen(f, map_shown);
        let natural = rail::natural_length(self.rail_tools().len(), self.ipad.pens.quick());
        let vertical = self.ipad.pens.vertical;
        let p = rail::place(&s, self.ipad.pens.rail, vertical, natural, rail::thickness(vertical));
        let puck = rail::place(&s, self.ipad.pens.puck, true, rail::PUCK, rail::PUCK);
        self.ipad.rail.at = Some((p, puck, s));
        (p, puck)
    }

    /// The room the rail takes from the board's sides: docked or floating along the left or the right.
    pub(super) fn rail_room(&self, f: &Frame) -> (f32, f32) {
        let Some((p, puck, _)) = self.ipad.rail.at.as_ref() else { return (0.0, 0.0) };
        let r = if self.ipad.pens.minimised { puck.rect } else { p.rect };
        if !(self.ipad.pens.minimised || p.vertical) || r.h < 1.0 {
            return (0.0, 0.0);
        }
        if r.centre().0 < f.w / 2.0 && r.x < f.w * 0.2 {
            (r.right(), 0.0)
        } else if r.centre().0 > f.w / 2.0 && r.right() > f.w * 0.8 {
            (0.0, f.w - r.x)
        } else {
            (0.0, 0.0)
        }
    }

    /// A drag on the rail or the puck let go: dock to the edge the finger is near, or float where it was let go.
    /// A tap on the puck opens it; one on the rail's glass does nothing ("…" › Minimise folds it).
    pub(super) fn rail_drop(&mut self, drag: &Drag, cx: &mut Context<Self>) {
        let Some((p, puck, s)) = self.ipad.rail.at.clone() else { return };
        let minimised = self.ipad.pens.minimised;
        if !drag.moved {
            let (x, y) = (f32::from(drag.from.x), f32::from(drag.from.y));
            let _ = (x, y, &p);
            if minimised {
                self.rail_expand();
            } else {
                return;
            }
            self.rail_save();
            cx.notify();
            return;
        }
        let rect = self.rail_dragged(drag, if minimised { &puck } else { &p });
        let spot = rail::spot_for(&s, (f32::from(drag.now.x), f32::from(drag.now.y)), rect);
        if minimised {
            self.ipad.pens.puck = spot;
        } else {
            if spot.edge != Edge::Float {
                self.ipad.pens.vertical = spot.edge.vertical(self.ipad.pens.vertical);
            }
            self.ipad.pens.rail = spot;
        }
        self.rail_save();
        cx.notify();
    }

    /// Where a dragged rail is: where it began, moved with the finger, kept on the screen.
    fn rail_dragged(&self, drag: &Drag, p: &Placement) -> rail::Rect {
        let (dx, dy) = drag.delta();
        let mut r = p.rect;
        r.x = drag.start.0 + dx;
        r.y = drag.start.1 + dy;
        if let Some((_, _, s)) = self.ipad.rail.at.as_ref() {
            r.x = r.x.clamp(0.0, (s.w - r.w).max(0.0));
            r.y = r.y.clamp(0.0, (s.h - r.h).max(0.0));
        }
        r
    }

    /// The rail, or its puck; with the ghost of where a drag would dock it, and its popover.
    pub(super) fn ipad_rail(&mut self, f: &Frame, map_shown: bool, cx: &mut Context<Self>) -> AnyElement {
        let (p, puck) = self.rail_place(f, map_shown);
        let minimised = self.ipad.pens.minimised;
        // Moving the rail closes any popover of its.
        if self.ipad.drag.as_ref().is_some_and(|d| d.grab == Grab::Palette && d.moved) {
            self.ipad.rail.pop = None;
        }
        let dragging = self.ipad.drag.as_ref().filter(|d| d.grab == Grab::Palette && d.moved);
        let place = if minimised { puck } else { p };
        let (x, y) = match dragging {
            Some(drag) => {
                let r = self.rail_dragged(drag, &place);
                (r.x, r.y)
            }
            None => (place.rect.x, place.rect.y),
        };
        let snap = dragging.is_some();
        let ghost = dragging.and_then(|drag| {
            let (_, _, s) = self.ipad.rail.at.as_ref()?;
            let rect = self.rail_dragged(drag, &place);
            let spot = rail::spot_for(s, (f32::from(drag.now.x), f32::from(drag.now.y)), rect);
            if spot.edge == Edge::Float {
                return None;
            }
            let vertical = spot.edge.vertical(true);
            let at = if minimised { rail::place(s, spot, true, rail::PUCK, rail::PUCK) } else { rail::place(s, spot, vertical, p.natural, rail::thickness(vertical)) };
            // The free stretch of that edge the rail would dock in.
            let thick = at.rect.w.min(at.rect.h);
            let band = rail::lane(s, spot.edge, thick);
            let middle = if matches!(spot.edge, Edge::Left | Edge::Right) { at.rect.centre().1 } else { at.rect.centre().0 };
            let run = rail::free_runs(s, spot.edge, thick).into_iter().find(|r| middle >= r.0 - 0.5 && middle <= r.1 + 0.5);
            let lane = match (run, spot.edge) {
                (Some((a, b)), Edge::Left | Edge::Right) => rail::Rect::new(band.x, a, band.w, b - a),
                (Some((a, b)), _) => rail::Rect::new(a, band.y, b - a, band.h),
                (None, _) => band,
            };
            Some((at, lane))
        });
        let body = if minimised { self.rail_puck(cx) } else { self.rail_body(&p, cx) };
        let (w, h) = (place.rect.w, place.rect.h);
        let lifted = snap.then(|| BoxShadow { color: alpha(0, 0.45), offset: point(px(0.), px(16.)), blur_radius: px(40.), spread_radius: px(0.), inset: false });
        let held = div().w(px(w)).h(px(h)).child(arrive(if minimised { "ipad-rail-puck-in" } else { "ipad-rail-in" }, div().size_full().child(body), 0., 0., 0.0)).when_some(lifted, |d, s| d.rounded(px(28.)).shadow(vec![s]));
        let mut layer = div().absolute().inset_0();
        if let Some((at, lane)) = ghost {
            let accent = pal().accent;
            let ghost = div().absolute().left(px(at.rect.x)).top(px(at.rect.y)).w(px(at.rect.w)).h(px(at.rect.h)).rounded(px(if minimised { rail::PUCK / 2.0 } else { 28.0 })).border(px(1.5)).border_dashed().border_color(alpha(accent, 0.8)).bg(alpha(accent, 0.07));
            // A bar along the free stretch of that edge, on the screen's side of the lane.
            let bar = match at.edge {
                Edge::Left => div().left(px(lane.x - 9.0)).top(px(lane.y)).w(px(4.)).h(px(lane.h)),
                Edge::Right => div().left(px(lane.right() + 5.0)).top(px(lane.y)).w(px(4.)).h(px(lane.h)),
                Edge::Top => div().left(px(lane.x)).top(px(lane.y - 9.0)).w(px(lane.w)).h(px(4.)),
                _ => div().left(px(lane.x)).top(px(lane.bottom() + 5.0)).w(px(lane.w)).h(px(4.)),
            };
            layer = layer.child(ghost).child(bar.absolute().rounded(px(2.)).bg(alpha(accent, 0.9)));
        }
        let moving = div().absolute().top_0().left_0().child(div().child(held).with_spring("ipad-rail-y", spring(MOVE, y, snap), |d, v| d.relative().top(px(v)))).with_spring("ipad-rail-x", spring(MOVE, x, snap), |d, v| d.relative().left(px(v)));
        layer.child(moving).into_any_element()
    }

    /// The puck the rail folds into: the tool in hand, ringed in its ink.
    fn rail_puck(&self, cx: &mut Context<Self>) -> AnyElement {
        let tool = self.rail_tool().unwrap_or(self.ipad.pens.tool);
        let ring: Hsla = if tool.inks() { let c = self.ipad.pens.ink(tool).color; edge_on_glass(c).unwrap_or(shown(c)) } else if theme::is_dark() { alpha(0xff_ff_ff, 0.25) } else { alpha(0, 0.18) };
        glass(div(), false)
            .id("ipad-rail-puck")
            .occlude()
            .relative()
            .size(px(rail::PUCK))
            .rounded_full()
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .text_color(rgb(pal().text))
            .child(div().absolute().top(px(4.)).left(px(4.)).size(px(rail::PUCK - 8.0)).rounded_full().border(px(2.5)).border_color(ring))
            .child(icon(tool_icon(tool)).size(px(22.)))
            .child(self.ipad_drag_area(Grab::Palette, cx))
            .into_any_element()
    }

    /// The rail itself: the tools, the colours and "…", the grabber inside the edge facing the board.
    fn rail_body(&self, p: &Placement, cx: &mut Context<Self>) -> AnyElement {
        let pens = &self.ipad.pens;
        let in_hand = self.rail_tool();
        let ink_tool = pens.ink_tool();
        let current = pens.ink(ink_tool).color;
        let vertical = p.vertical;
        let scrolls = p.scrolls();
        let dark = theme::is_dark();
        let glass_fill = if dark { 0x1c_1c_1e } else { 0xff_ff_ff };
        let hand = in_hand == Some(Tool::Hand);
        let divider = || div().flex_none().map(|d| if vertical { d.w(px(24.)).h(px(1.)).my(px(6.)) } else { d.h(px(24.)).w(px(1.)).mx(px(6.)) }).bg(if dark { alpha(0xff_ff_ff, 0.12) } else { alpha(0, 0.1) }).into_any_element();
        let mut items: Vec<AnyElement> = vec![];
        for (i, tool) in self.rail_tools().into_iter().enumerate() {
            // The Hand alone above a divider: moving the board, against marking it.
            if i == 1 {
                items.push(divider());
            }
            let on = in_hand == Some(tool);
            // An ink tool is drawn in the colour it draws with (5A, as the owner asked): the pen black, the pencil
            // grey, the highlighter yellow. An ink too near the glass's own colour gets a thin edge so it is seen.
            let ink = tool.inks().then(|| theme::board().ink(pens.ink(tool).color));
            let edge = ink.filter(|c| rail::needs_edge(*c, glass_fill)).map(|_| if dark { alpha(0xff_ff_ff, 0.55) } else { alpha(0, 0.45) });
            let tip = tool_name(tool);
            let glyph = |color: Hsla| icon(tool_icon(tool)).size(px(22.)).text_color(color);
            items.push(
                div()
                    .id(("ipad-rail-tool", i))
                    .relative()
                    .flex_none()
                    .size(px(rail::TOOL))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(12.))
                    .cursor_pointer()
                    // Chosen: a soft rounded square behind it, not turned over.
                    .map(|d| if on { d.bg(soft(1.6)) } else { d.hover(|d| d.bg(soft(1.))).active(|d| d.bg(soft(2.))) })
                    .text_color(ink.map_or(rgb(pal().text).into(), |c| Hsla::from(rgb(c))))
                    .when_some(edge, |d, edge| {
                        // The edge: the glyph in a contrasting tone a hair to each side, under the glyph itself.
                        d.children([(-0.8, 0.0), (0.8, 0.0), (0.0, -0.8), (0.0, 0.8)].map(|(x, y)| div().absolute().left(px(11. + x)).top(px(11. + y)).child(glyph(edge))))
                    })
                    .child(div().relative().child(glyph(ink.map_or(rgb(pal().text).into(), |c| Hsla::from(rgb(c))))))
                    .tooltip(move |window, cx| Tooltip::new(tip).build(window, cx))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        // A tap on the tool in hand opens its options; again, closes them. The Hand has none, and
                        // a tap on it in hand does nothing.
                        if this.rail_tool() == Some(tool) && tool == Tool::Hand {
                            return;
                        }
                        if this.rail_tool() == Some(tool) && tool != Tool::Crop {
                            this.ipad.rail.pop = if this.ipad.rail.pop == Some(Pop::Tool(tool)) { None } else { Some(Pop::Tool(tool)) };
                        } else {
                            this.ipad.rail.pop = None;
                            this.rail_take(tool);
                            this.rail_save();
                        }
                        cx.notify();
                    }))
                    .into_any_element(),
            );
        }
        items.push(divider());
        // With the Hand, a colour means nothing: the colours step back to 28%, still there to take up the last pen
        // in one, and none is marked as chosen.
        let quick: Vec<u32> = rail::QUICK.iter().copied().take(pens.quick()).collect();
        let colour_on = |c: u32| !hand && current == c;
        let dim = if hand { 0.28 } else { 1.0 };
        for (i, c) in quick.iter().copied().enumerate() {
            let on = colour_on(c);
            items.push(
                div()
                    .id(("ipad-rail-colour", i))
                    .relative()
                    .flex_none()
                    .size(px(rail::SWATCH))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .opacity(dim)
                    .child(div().size(px(22.)).rounded_full().bg(shown(c)).border(px(if edge_on_glass(c).is_some() { 1. } else { 0.5 })).border_color(edge_on_glass(c).unwrap_or(if dark { alpha(0xff_ff_ff, 0.25) } else { alpha(0, 0.15) })))
                    .when(on, |d| d.child(div().absolute().top(px(4.)).left(px(4.)).size(px(26.)).rounded_full().border(px(2.)).border_color(rgb(pal().text))))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.ipad.rail.pop = None;
                        this.rail_colour(c);
                        this.rail_save();
                        cx.notify();
                    }))
                    .into_any_element(),
            );
        }
        let off_quick = !hand && !quick.contains(&current);
        items.push(
            div()
                .id("ipad-rail-wheel")
                .flex_none()
                .size(px(rail::SWATCH))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .opacity(dim)
                .child(wheel(current, off_quick))
                .tooltip(|window, cx| Tooltip::new(t("pen-colours")).build(window, cx))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.ipad.rail.pop = if this.ipad.rail.pop == Some(Pop::Picker) { None } else { Some(Pop::Picker) };
                    cx.notify();
                }))
                .into_any_element(),
        );
        items.push(divider());
        let more = div()
            .id("ipad-rail-more")
            .flex_none()
            .size(px(rail::MORE))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .cursor_pointer()
            .text_color(rgb(pal().text))
            .hover(|d| d.bg(soft(1.)))
            .active(|d| d.bg(soft(2.)))
            .child(icon("pen/more").size(px(22.)))
            .on_click(cx.listener(|this, _, _, cx| {
                this.ipad.rail.pop = if this.ipad.rail.pop == Some(Pop::Menu) { None } else { Some(Pop::Menu) };
                cx.notify();
            }));
        // The middle: in a row or a column, scrolling when the rail is shorter than it.
        let middle_id = if vertical { "ipad-rail-middle-v" } else { "ipad-rail-middle-h" };
        let middle = div()
            .id(middle_id)
            .flex()
            .items_center()
            .map(|d| if vertical { d.flex_col().w_full() } else { d.flex_row().h_full() })
            .map(|d| if scrolls { d.flex_1().min_h_0().min_w_0().track_scroll(&self.ipad.rail.scroll).map(|d| if vertical { d.overflow_y_scroll() } else { d.overflow_x_scroll() }) } else { d.flex_none() })
            .children(items);
        // The scroll area fades out at an end with more past it.
        let offset = self.ipad.rail.scroll.offset();
        let max = self.ipad.rail.scroll.max_offset();
        let (gone, left) = if vertical { (-f32::from(offset.y), f32::from(max.y) + f32::from(offset.y)) } else { (-f32::from(offset.x), f32::from(max.x) + f32::from(offset.x)) };
        let clear = alpha(glass_fill, 0.0);
        let solid = alpha(glass_fill, 0.95);
        let fade = |start: bool| {
            let angle = match (vertical, start) {
                (true, true) => 180.,
                (true, false) => 0.,
                (false, true) => 90.,
                (false, false) => 270.,
            };
            let d = div().absolute().bg(gpui_kit::linear_gradient(angle, gpui_kit::linear_color_stop(solid, 0.), gpui_kit::linear_color_stop(clear, 1.)));
            match (vertical, start) {
                (true, true) => d.top_0().left_0().right_0().h(px(18.)),
                (true, false) => d.bottom_0().left_0().right_0().h(px(18.)),
                (false, true) => d.left_0().top_0().bottom_0().w(px(18.)),
                (false, false) => d.right_0().top_0().bottom_0().w(px(18.)),
            }
        };
        let middle_wrap = div()
            .relative()
            .flex()
            .map(|d| if vertical { d.flex_col().w_full().flex_1().min_h_0() } else { d.flex_row().h_full().flex_1().min_w_0() })
            .child(middle)
            .when(scrolls && gone > 0.5, |d| d.child(fade(true)))
            .when(scrolls && left > 0.5, |d| d.child(fade(false)));
        let content = div()
            .flex()
            .items_center()
            .map(|d| if vertical { d.flex_col().w(px(rail::TOOL)).h_full().py(px(rail::PAD_ALONG)) } else { d.flex_row().h(px(rail::TOOL)).w_full().px(px(rail::PAD_ALONG)) })
            .child(middle_wrap)
            .child(more);
        // No grabber (5A): the rail is moved from anywhere on its glass that is not a control, which
        // `ipad_drag_accepts` tells apart (`Placement::drags`).
        let inner = div().size_full().flex().items_center().justify_center().child(content);
        let glass = glass(div(), false).id("ipad-rail").occlude().relative().size_full().rounded(px(26.)).overflow_hidden().child(inner);
        div().relative().size_full().child(glass).child(self.ipad_drag_area(Grab::Palette, cx)).into_any_element()
    }

    /// Where an item of the rail is now, on the screen: the middle of the tool, the wheel or "…".
    fn rail_item_at(&self, p: &Placement, pop: Pop) -> (f32, f32) {
        let tools = self.rail_tools();
        let quick = self.ipad.pens.quick();
        let along = match pop {
            Pop::Tool(tool) => rail::PAD_ALONG + rail::tool_centre(tools.iter().position(|t| *t == tool).unwrap_or(0)),
            Pop::Picker => rail::PAD_ALONG + tools.len() as f32 * rail::TOOL + 2.0 * rail::DIVIDER + quick as f32 * rail::SWATCH + rail::SWATCH / 2.0,
            Pop::Menu => p.length() - rail::PAD_ALONG - rail::MORE / 2.0,
        };
        let offset = self.ipad.rail.scroll.offset();
        let scrolled = if matches!(pop, Pop::Menu) || !p.scrolls() { 0.0 } else if p.vertical { f32::from(offset.y) } else { f32::from(offset.x) };
        let along = (along + scrolled).clamp(rail::PAD_ALONG, p.length() - rail::PAD_ALONG);
        let r = p.rect;
        if p.vertical { (r.centre().0, r.y + along) } else { (r.x + along, r.centre().1) }
    }

    /// The open popover, beside the rail on the board's side, pointing at what opened it; and the scrim that
    /// closes it on a tap of the board, without drawing.
    pub(super) fn rail_popover(&mut self, f: &Frame, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.ipad.rail.eyedropper {
            return Some(self.rail_eyedropper(cx));
        }
        let pop = self.ipad.rail.pop?;
        if self.ipad.pens.minimised || self.ipad.drag.as_ref().is_some_and(|d| d.grab == Grab::Palette && d.moved) {
            return None;
        }
        let (p, _, s) = self.ipad.rail.at.clone()?;
        let (body, w, h) = match pop {
            Pop::Tool(tool) => self.rail_tool_options(tool, cx),
            Pop::Picker => self.rail_picker(window, cx),
            Pop::Menu => self.rail_menu(cx),
        };
        let (ix, iy) = self.rail_item_at(&p, pop);
        let r = p.rect;
        // The board's side first, then right, left, top and bottom.
        let facing = match p.grabber {
            Side::Right => Side::Right,
            Side::Left => Side::Left,
            Side::Top => Side::Top,
            Side::Bottom => Side::Bottom,
        };
        let min_y = if h + 8.0 <= f.h - s.top { s.top } else { 30.0 };
        let fits = |side: Side| match side {
            Side::Right => r.right() + POP_GAP + w <= f.w - 8.0,
            Side::Left => r.x - POP_GAP - w >= 8.0,
            Side::Top => r.y - POP_GAP - h >= 30.0,
            Side::Bottom => r.bottom() + POP_GAP + h <= f.h - 8.0,
        };
        let side = [facing, Side::Right, Side::Left, Side::Top, Side::Bottom].into_iter().find(|s| fits(*s)).unwrap_or(facing);
        let (x, y) = match side {
            Side::Right => (r.right() + POP_GAP, (iy - h / 2.0).clamp(min_y, (f.h - 8.0 - h).max(min_y))),
            Side::Left => (r.x - POP_GAP - w, (iy - h / 2.0).clamp(min_y, (f.h - 8.0 - h).max(min_y))),
            Side::Top => ((ix - w / 2.0).clamp(8.0, f.w - 8.0 - w), r.y - POP_GAP - h),
            Side::Bottom => ((ix - w / 2.0).clamp(8.0, f.w - 8.0 - w), r.bottom() + POP_GAP),
        };
        // Never down over the dock (or a map low on the screen): up above it instead.
        let clear = rail::clear_of_floors(&s, rail::Rect::new(x, y, w, h), 30.0);
        let (x, y) = (clear.x, clear.y);
        // The arrow, pointing back at the item from the popover's edge.
        let fill = pop_fill();
        let arrow = canvas(
            |_, _, _| (),
            move |_, (), window: &mut Window, _| {
                let a = ARROW / 2.0;
                let (tip, b1, b2) = match side {
                    Side::Right => ((x - a, iy), (x + 1.0, iy - a), (x + 1.0, iy + a)),
                    Side::Left => ((x + w + a, iy), (x + w - 1.0, iy - a), (x + w - 1.0, iy + a)),
                    Side::Top => ((ix, y + h + a), (ix - a, y + h - 1.0), (ix + a, y + h - 1.0)),
                    Side::Bottom => ((ix, y - a), (ix - a, y + 1.0), (ix + a, y + 1.0)),
                };
                let mut pb = PathBuilder::fill();
                pb.move_to(point(px(tip.0), px(tip.1)));
                pb.line_to(point(px(b1.0), px(b1.1)));
                pb.line_to(point(px(b2.0), px(b2.1)));
                pb.close();
                if let Ok(path) = pb.build() {
                    window.paint_path(path, fill);
                }
            },
        )
        .absolute()
        .inset_0();
        // A touch that starts on it as a drag closes it too, and the rest of that touch goes nowhere: closing a
        // popover never draws.
        let scrim = div()
            .id("ipad-rail-scrim")
            .absolute()
            .inset_0()
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, e: &MouseDownEvent, window, cx| {
                    if crate::platform::touch_is_pencil() && crate::scribble::claims(e.position, window) {
                        return;
                    }
                    this.ipad.rail.pop = None;
                    cx.notify();
                }),
            )
            .child(self.ipad_scrim_catch(|w, _, _| w.ipad.rail.pop = None, cx));
        let arrow_ok = match side {
            Side::Right | Side::Left => iy > y + 20.0 && iy < y + h - 20.0,
            _ => ix > x + 20.0 && ix < x + w - 20.0,
        };
        Some(
            div()
                .absolute()
                .inset_0()
                .child(scrim)
                .when(arrow_ok, |d| d.child(arrow))
                .child(div().absolute().left(px(x)).top(px(y)).child(arrive(("ipad-rail-pop", pop_key(pop)), div().child(body), 0., 0., 0.)))
                .into_any_element(),
        )
    }

    /// A popover's header: an icon in a round, a title, and a close button.
    fn pop_header(&self, glyph: Option<AnyElement>, title: AnyElement, cx: &mut Context<Self>) -> gpui_kit::Div {
        div()
            .flex()
            .items_center()
            .gap(px(10.))
            .when_some(glyph, |d, g| d.child(g))
            .child(div().flex_1().min_w_0().child(title))
            .child(
                div()
                    .id("ipad-rail-pop-close")
                    .flex_none()
                    .size(px(28.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .bg(soft(1.2))
                    .text_color(rgb(pal().muted))
                    .cursor_pointer()
                    .child(icon("ipad/x").size(px(13.)))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.ipad.rail.pop = None;
                        cx.notify();
                    })),
            )
    }

    /// A label over a control, with its value at the right in mono.
    fn pop_label(label: &str, value: String) -> gpui_kit::Div {
        div()
            .flex()
            .items_center()
            .justify_between()
            .text_size(px(12.))
            .text_color(rgb(pal().muted))
            .child(label.to_string())
            .child(div().font_family(theme::MONO).text_size(px(12.)).child(value))
    }

    /// A slider from 0 to 1, `w` wide: a track (painted by `paint`) 28 tall with a white knob, dragged to `set`.
    fn pop_slider(&self, id: &'static str, value: f32, w: f32, paint: impl Fn(Bounds<Pixels>, &mut Window) + 'static, set: fn(&mut Workbench, f32), cx: &mut Context<Self>) -> gpui_kit::Div {
        let track = canvas(|_, _, _| (), move |bounds: Bounds<Pixels>, (), window: &mut Window, _| paint(bounds, window)).absolute().inset_0();
        let knob = div()
            .absolute()
            .top(px(1.))
            .left(px(1.0 + value.clamp(0.0, 1.0) * (w - 28.0)))
            .size(px(26.))
            .rounded_full()
            .bg(rgb(0xff_ff_ff))
            .shadow(vec![BoxShadow { color: alpha(0, 0.3), offset: point(px(0.), px(1.)), blur_radius: px(4.), spread_radius: px(0.), inset: false }]);
        div().relative().flex_none().h(px(28.)).w(px(w)).child(div().absolute().inset_0().rounded(px(14.)).overflow_hidden().child(track)).child(knob).child(self.value_area(id, set, cx))
    }

    /// Something dragged across to choose a share of its width (and height), by finger or mouse.
    fn value_area(&self, id: &'static str, set: fn(&mut Workbench, f32), cx: &mut Context<Self>) -> impl IntoElement {
        self.area_2d(id, move |w, x, _| set(w, x), cx)
    }

    fn area_2d(&self, id: &'static str, set: impl Fn(&mut Workbench, f32, f32) + 'static, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.entity().downgrade();
        let set = Rc::new(set);
        canvas(
            |_, _, _| (),
            move |bounds: Bounds<Pixels>, (), window: &mut Window, _| {
                let share = move |at: Point<Pixels>| {
                    let x = f32::from(at.x - bounds.origin.x) / f32::from(bounds.size.width).max(1.0);
                    let y = f32::from(at.y - bounds.origin.y) / f32::from(bounds.size.height).max(1.0);
                    (x.clamp(0.0, 1.0), y.clamp(0.0, 1.0))
                };
                let (down, moved, up, touch) = (this.clone(), this.clone(), this.clone(), this.clone());
                let (s1, s2, s3, s4) = (set.clone(), set.clone(), set.clone(), set.clone());
                window.on_mouse_event(move |e: &MouseDownEvent, phase, _, cx| {
                    if phase == gpui_kit::DispatchPhase::Capture && e.button == MouseButton::Left && bounds.contains(&e.position) {
                        let (x, y) = share(e.position);
                        let _ = down.update(cx, |w, cx| {
                            if w.ipad_board_inert() {
                                return;
                            }
                            w.ipad.rail.sliding = Some(id);
                            s1(w, x, y);
                            cx.notify();
                        });
                    }
                });
                window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx| {
                    if phase == gpui_kit::DispatchPhase::Capture && e.pressed_button == Some(MouseButton::Left) {
                        let (x, y) = share(e.position);
                        let _ = moved.update(cx, |w, cx| {
                            if w.ipad.rail.sliding == Some(id) {
                                s2(w, x, y);
                                cx.notify();
                            }
                        });
                    }
                });
                window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                    if phase == gpui_kit::DispatchPhase::Capture {
                        let _ = up.update(cx, |w, _| {
                            if w.ipad.rail.sliding == Some(id) {
                                w.ipad.rail.sliding = None;
                                w.rail_save();
                            }
                        });
                    }
                });
                window.on_mouse_event(move |e: &gpui_kit::TouchDragEvent, phase, window, cx| {
                    if phase != gpui_kit::DispatchPhase::Bubble {
                        return;
                    }
                    match e.phase {
                        gpui_kit::TouchPhase::Started if bounds.contains(&e.start_position) => {
                            // Not while the meetings list is out over it (TestFlight 0.36.2, item 3).
                            if touch.update(cx, |w, _| w.ipad_board_inert()).unwrap_or(true) {
                                return;
                            }
                            window.prevent_default();
                            let (x, y) = share(e.position);
                            let _ = touch.update(cx, |w, cx| {
                                w.ipad.rail.sliding = Some(id);
                                s3(w, x, y);
                                cx.notify();
                            });
                        }
                        gpui_kit::TouchPhase::Moved => {
                            let (x, y) = share(e.position);
                            let _ = touch.update(cx, |w, cx| {
                                if w.ipad.rail.sliding == Some(id) {
                                    s4(w, x, y);
                                    cx.notify();
                                }
                            });
                        }
                        gpui_kit::TouchPhase::Ended | gpui_kit::TouchPhase::Cancelled => {
                            let _ = touch.update(cx, |w, _| {
                                if w.ipad.rail.sliding == Some(id) {
                                    w.ipad.rail.sliding = None;
                                    w.rail_save();
                                }
                            });
                        }
                        _ => {}
                    }
                });
            },
        )
        .absolute()
        .inset_0()
    }
}

fn pop_key(pop: Pop) -> usize {
    match pop {
        Pop::Tool(t) => t as usize,
        Pop::Picker => 10,
        Pop::Menu => 11,
    }
}

pub(super) fn tool_icon(tool: Tool) -> &'static str {
    match tool {
        Tool::Hand => "pen/hand",
        Tool::Lasso => "pen/lasso",
        Tool::Pen => "pen/pen",
        Tool::Pencil => "pen/pencil",
        Tool::Highlighter => "pen/highlighter",
        Tool::Eraser => "pen/eraser",
        Tool::Crop => "ipad/crop",
    }
}

pub(super) fn tool_name(tool: Tool) -> &'static str {
    match tool {
        Tool::Hand => t("pen-tool-hand"),
        Tool::Lasso => t("pen-tool-lasso"),
        Tool::Pen => t("pen-tool-pen"),
        Tool::Pencil => t("pen-tool-pencil"),
        Tool::Highlighter => t("pen-tool-highlighter"),
        Tool::Eraser => t("pen-tool-eraser"),
        Tool::Crop => t("cut-a-part-of-the"),
    }
}

/// The look of a selected width button, or a segment, in the light or the dark.
fn chosen_fill() -> (Hsla, Hsla) {
    if theme::is_dark() { (alpha(0xff_ff_ff, 0.12), alpha(0xff_ff_ff, 0.4)) } else { (alpha(0, 0.06), alpha(0, 0.25)) }
}

fn ring(color: Hsla, width: f32) -> BoxShadow {
    BoxShadow { color, offset: point(px(0.), px(0.)), blur_radius: px(0.), spread_radius: px(width), inset: true }
}

impl Workbench {
    /// A small segmented control: the chosen part raised.
    fn pop_segments(&self, id: &'static str, parts: Vec<(&'static str, bool, Box<dyn Fn(&mut Workbench)>)>, cx: &mut Context<Self>) -> gpui_kit::Div {
        let dark = theme::is_dark();
        div().flex().flex_1().h(px(32.)).p(px(2.)).gap(px(2.)).rounded(px(9.)).bg(soft(1.2)).children(parts.into_iter().enumerate().map(|(i, (text, on, choose))| {
            div()
                .id((id, i))
                .flex_1()
                .h_full()
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(7.))
                .text_size(px(13.))
                .font_weight(if on { FontWeight::SEMIBOLD } else { FontWeight::NORMAL })
                .whitespace_nowrap()
                .cursor_pointer()
                .when(on, |d| d.bg(if dark { rgb(0x5a_5a_5e) } else { rgb(0xff_ff_ff) }))
                .child(text)
                .on_click(cx.listener(move |this, _, _, cx| {
                    choose(this);
                    cx.notify();
                }))
        }))
    }

    /// A tool's options (round 9 §5): its width, its opacity and how it draws; the eraser's mode; the lasso's hint.
    pub(super) fn rail_tool_options(&self, tool: Tool, cx: &mut Context<Self>) -> (AnyElement, f32, f32) {
        let inner = TOOL_POP_W - 32.0;
        let glyph = div().flex_none().size(px(30.)).flex().items_center().justify_center().rounded_full().bg(soft(1.2)).child(icon(tool_icon(tool)).size(px(17.))).into_any_element();
        let title = div().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).child(tool_name(tool)).into_any_element();
        let mut body = div().flex().flex_col().gap(px(14.)).child(self.pop_header(Some(glyph), title, cx));
        let mut h = 16.0 + 30.0 + 16.0;
        let pens = &self.ipad.pens;
        let widths_row = |chosen: f32, color: u32, a: f32, set: fn(&mut Workbench, f32), cx: &mut Context<Self>| {
            let (fill, edge) = chosen_fill();
            div().flex().justify_between().children(tool.widths().into_iter().enumerate().map(|(i, w)| {
                let on = (w - chosen).abs() < 0.01;
                let dot = (w * 1.9).clamp(4.0, 28.0);
                div()
                    .id(("ipad-rail-width", i))
                    .size(px(44.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(12.))
                    .cursor_pointer()
                    .when(on, |d| d.bg(fill).shadow(vec![ring(edge, 1.5)]))
                    .child(div().size(px(dot)).rounded_full().bg(shown_a(color, a.max(0.35))))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        set(this, w);
                        this.rail_sync();
                        this.rail_save();
                        cx.notify();
                    }))
            }))
        };
        match tool {
            Tool::Pen | Tool::Pencil | Tool::Highlighter => {
                let s = pens.ink(tool);
                let set_w: fn(&mut Workbench, f32) = |w, v| {
                    let tool = w.ipad.pens.ink_tool();
                    w.ipad.pens.ink_mut(tool).width = v;
                };
                let width_label = if s.width.fract() == 0.0 { format!("{:.0} pt", s.width) } else { format!("{} pt", s.width) };
                let color = s.color;
                let opacity_slider = self.pop_slider(
                    "ipad-rail-opacity",
                    (s.opacity - 0.05) / 0.95,
                    inner,
                    move |b, window| {
                        checker(b, 7.0, window);
                        window.paint_quad(gpui_kit::fill(b, gpui_kit::linear_gradient(90., gpui_kit::linear_color_stop(shown_a(color, 0.0), 0.), gpui_kit::linear_color_stop(shown_a(color, 1.0), 1.))));
                    },
                    |w, v| {
                        let tool = w.ipad.pens.ink_tool();
                        w.ipad.pens.ink_mut(tool).opacity = ((0.05 + v * 0.95) * 100.0).round() / 100.0;
                        w.rail_sync();
                    },
                    cx,
                );
                let (width, opacity, pencil, under, use_pressure) = (s.width, s.opacity, tool == Tool::Pencil, tool == Tool::Highlighter, tool != Tool::Highlighter && s.pressure);
                let wave_btn = |id: &'static str, tapered: bool, active: bool, cx: &mut Context<Self>| {
                    let (fill, edge) = chosen_fill();
                    let stroke_col = if active { pal().accent } else { pal().text };
                    let glyph = canvas(
                        |_, _, _| (),
                        move |b: Bounds<Pixels>, (), window: &mut Window, _| {
                            let (x0, y0) = (f32::from(b.origin.x), f32::from(b.origin.y));
                            let (w, h) = (f32::from(b.size.width), f32::from(b.size.height));
                            let pts: Vec<[f32; 2]> = (0..=28)
                                .map(|i| {
                                    let t = i as f32 / 28.0;
                                    [x0 + 10.0 + t * (w - 20.0), y0 + h / 2.0 + (t * std::f32::consts::TAU * 1.35).sin() * (h * 0.24)]
                                })
                                .collect();
                            let inked = if tapered {
                                let pr: Vec<f32> = (0..=28)
                                    .map(|i| {
                                        let t = i as f32 / 28.0;
                                        0.45 + 0.95 * (t * std::f32::consts::PI).sin().powf(0.8) * (0.65 + 0.35 * (t * std::f32::consts::TAU * 1.35).cos().abs())
                                    })
                                    .collect();
                                alcyo_board::pen::hand_pressured(&pts, &pr, 3.0, false)
                            } else {
                                alcyo_board::pen::hand(&pts, 2.2, false)
                            };
                            let shape = outline(&inked, 1.0);
                            let mut pb = PathBuilder::fill();
                            if let Some(first) = shape.first() {
                                pb.move_to(point(px(first[0]), px(first[1])));
                                shape[1..].iter().for_each(|p| pb.line_to(point(px(p[0]), px(p[1]))));
                                pb.close();
                            }
                            if let Ok(path) = pb.build() {
                                window.paint_path(path, shown_a(stroke_col, if active { 1.0 } else { 0.85 }));
                            }
                        },
                    )
                    .size_full();
                    div()
                        .id(id)
                        .w(px(56.))
                        .h(px(40.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(12.))
                        .cursor_pointer()
                        .map(|d| if active { d.bg(fill).shadow(vec![ring(edge, 1.5)]) } else { d.bg(soft(0.7)).hover(|d| d.bg(soft(1.1))) })
                        .child(glyph)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let tool = this.ipad.pens.ink_tool();
                            this.ipad.pens.ink_mut(tool).pressure = tapered;
                            this.rail_sync();
                            this.rail_save();
                            cx.notify();
                        }))
                };
                let pressure_row = (!under).then(|| {
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(8.))
                        .child(Self::pop_label(t("pen-pressure"), if use_pressure { t("pen-pressure-taper").into() } else { t("pen-pressure-uniform").into() }))
                        .child(div().flex().gap(px(8.)).child(wave_btn("ipad-rail-pressure-off", false, !use_pressure, cx)).child(wave_btn("ipad-rail-pressure-on", true, use_pressure, cx)))
                });
                let preview = canvas(
                    |_, _, _| (),
                    move |b: Bounds<Pixels>, (), window: &mut Window, _| {
                        let (x0, y0) = (f32::from(b.origin.x), f32::from(b.origin.y));
                        let (w, h) = (f32::from(b.size.width), f32::from(b.size.height));
                        let line: Vec<[f32; 2]> = (0..=60).map(|i| {
                            let t = i as f32 / 60.0;
                            [x0 + 18.0 + t * (w - 36.0), y0 + h / 2.0 + (t * std::f32::consts::TAU * 1.5).sin() * (h / 2.0 - 10.0).min(10.0)]
                        }).collect();
                        let inked = if use_pressure {
                            let press: Vec<f32> = (0..=60)
                                .map(|i| {
                                    let t = i as f32 / 60.0;
                                    let swell = 0.55 + 0.72 * (t * std::f32::consts::TAU * 1.5 + 0.4).sin().max(0.0);
                                    swell * (0.4 + 0.6 * (t * std::f32::consts::PI).sin().powf(0.45))
                                })
                                .collect();
                            alcyo_board::pen::hand_pressured(&line, &press, width, false)
                        } else {
                            alcyo_board::pen::hand(&line, width, under)
                        };
                        let shape = outline(&inked, 1.0);
                        let mut pb = PathBuilder::fill();
                        if let Some(first) = shape.first() {
                            pb.move_to(point(px(first[0]), px(first[1])));
                            shape[1..].iter().for_each(|p| pb.line_to(point(px(p[0]), px(p[1]))));
                            pb.close();
                        }
                        if let Ok(path) = pb.build() {
                            window.paint_path(path, shown_a(color, if pencil { opacity * 0.92 } else { opacity }));
                        }
                    },
                )
                .size_full();
                body = body
                    .child(div().flex().flex_col().gap(px(8.)).child(Self::pop_label(t("pen-width"), width_label)).child(widths_row(width, color, opacity, set_w, cx)))
                    .when_some(pressure_row, |d, row| d.child(row))
                    .child(div().flex().flex_col().gap(px(8.)).child(Self::pop_label(t("pen-opacity"), format!("{:.0}%", opacity * 100.0))).child(opacity_slider))
                    .child(div().h(px(46.)).rounded(px(12.)).bg(soft(0.8)).child(preview));
                h += 14.0 + 16.0 + 8.0 + 44.0 + 14.0 + 16.0 + 8.0 + 28.0 + 14.0 + 46.0;
                if !under {
                    h += 14.0 + 16.0 + 8.0 + 40.0;
                }
            }
            Tool::Eraser => {
                let part = pens.erase_part;
                let segments = self.pop_segments(
                    "ipad-rail-erase",
                    vec![
                        (t("pen-erase-part"), part, Box::new(|w: &mut Workbench| {
                            w.ipad.pens.erase_part = true;
                            w.rail_sync();
                            w.rail_save();
                        })),
                        (t("pen-erase-whole"), !part, Box::new(|w: &mut Workbench| {
                            w.ipad.pens.erase_part = false;
                            w.rail_sync();
                            w.rail_save();
                        })),
                    ],
                    cx,
                );
                body = body.child(div().flex().child(segments));
                h += 14.0 + 32.0;
                if part {
                    let set_w: fn(&mut Workbench, f32) = |w, v| w.ipad.pens.eraser_width = v;
                    let ew = pens.eraser_width;
                    body = body.child(div().flex().flex_col().gap(px(8.)).child(Self::pop_label(t("pen-width"), format!("{ew:.0} pt"))).child(widths_row(ew, if theme::is_dark() { 0xc4_c4_c4 } else { 0x55_55_55 }, 1.0, set_w, cx)));
                    h += 14.0 + 16.0 + 8.0 + 44.0;
                }
            }
            _ => {
                body = body.child(div().text_size(px(13.)).text_color(rgb(pal().muted)).child(t("ipad-circle-things")));
                h += 14.0 + 36.0;
            }
        }
        let el = pop_surface(div().id("ipad-rail-tool-pop"), TOOL_POP_W).p(px(16.)).child(body).into_any_element();
        (el, TOOL_POP_W, h)
    }

    /// The colour picker (round 9 §6): a grid, a spectrum or sliders, the opacity, the colour in use and the saved
    /// ones, and the eyedropper. It edits the current ink tool's colour, live.
    pub(super) fn rail_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) -> (AnyElement, f32, f32) {
        let inner = PICKER_W - 32.0;
        let tool = self.ipad.pens.ink_tool();
        let s = self.ipad.pens.ink(tool);
        let color = theme::board().ink(s.color);
        let tab = self.ipad.rail.tab;
        let eye = div()
            .id("ipad-rail-eyedropper")
            .flex_none()
            .size(px(30.))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .cursor_pointer()
            .map(|d| if self.ipad.rail.eyedropper { d.bg(rgb(pal().accent)).text_color(rgb(0xff_ff_ff)) } else { d.bg(soft(1.2)) })
            .child(icon("pen/eyedropper").size(px(16.)))
            .tooltip(|window, cx| Tooltip::new(t("pen-eyedropper")).build(window, cx))
            .on_click(cx.listener(|this, _, _, cx| {
                this.ipad.rail.eyedropper = true;
                this.ipad.rail.pop = None;
                cx.notify();
            }))
            .into_any_element();
        let segments = self
            .pop_segments(
                "ipad-rail-tab",
                vec![
                    (t("pen-grid"), tab == Tab::Grid, Box::new(|w: &mut Workbench| w.ipad.rail.tab = Tab::Grid)),
                    (t("pen-spectrum"), tab == Tab::Spectrum, Box::new(|w: &mut Workbench| w.ipad.rail.tab = Tab::Spectrum)),
                    (t("pen-sliders"), tab == Tab::Sliders, Box::new(|w: &mut Workbench| w.ipad.rail.tab = Tab::Sliders)),
                ],
                cx,
            )
            .into_any_element();
        let mut body = div().flex().flex_col().gap(px(14.)).child(self.pop_header(Some(eye), segments, cx));
        let mut h = 16.0 + 30.0;
        match tab {
            Tab::Grid => {
                let cell_w = inner / 12.0;
                let mut grid = div().flex().flex_col().rounded(px(10.)).overflow_hidden();
                for (r, row) in rail::grid().into_iter().enumerate() {
                    let mut cells = div().flex().h(px(20.));
                    for (c, cell) in row.into_iter().enumerate() {
                        let on = cell == color;
                        cells = cells.child(
                            div()
                                .id(("ipad-rail-grid", r * 12 + c))
                                .relative()
                                .w(px(cell_w))
                                .h_full()
                                .bg(rgb(cell))
                                .cursor_pointer()
                                .when(on, |d| d.child(div().absolute().inset_0().rounded(px(3.)).border(px(2.)).border_color(rgb(0xff_ff_ff)).shadow(vec![BoxShadow { color: alpha(0, 1.0), offset: point(px(0.), px(0.)), blur_radius: px(0.), spread_radius: px(1.5), inset: false }])))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.rail_colour(cell);
                                    this.rail_save();
                                    cx.notify();
                                })),
                        );
                    }
                    grid = grid.child(cells);
                }
                body = body.child(grid);
                h += 14.0 + 200.0;
            }
            Tab::Spectrum => {
                let (hue, _, light) = rail::to_hsl(color);
                let area = canvas(
                    |_, _, _| (),
                    |b: Bounds<Pixels>, (), window: &mut Window, _| {
                        let (cols, rows) = (72, 38);
                        let (w, h) = (f32::from(b.size.width) / cols as f32, f32::from(b.size.height) / rows as f32);
                        for r in 0..rows {
                            for c in 0..cols {
                                let col = rail::spectrum_at((c as f32 + 0.5) / cols as f32, (r as f32 + 0.5) / rows as f32);
                                window.paint_quad(gpui_kit::fill(Bounds::new(b.origin + point(px(c as f32 * w), px(r as f32 * h)), size(px(w + 0.6), px(h + 0.6))), rgb(col)));
                            }
                        }
                    },
                )
                .absolute()
                .inset_0();
                let (mx, my) = (hue / 360.0 * inner, (1.0 - light) * 186.0);
                let marker = div().absolute().left(px(mx - 11.0)).top(px(my - 11.0)).size(px(22.)).rounded_full().border(px(3.)).border_color(rgb(0xff_ff_ff)).bg(rgb(color)).shadow(vec![BoxShadow { color: alpha(0, 0.35), offset: point(px(0.), px(1.)), blur_radius: px(4.), spread_radius: px(0.), inset: false }]);
                let spectrum = div().relative().h(px(186.)).rounded(px(10.)).overflow_hidden().child(area).child(marker).child(self.area_2d("ipad-rail-spectrum", |w, x, y| w.rail_colour(rail::spectrum_at(x, y)), cx));
                body = body.child(spectrum);
                h += 14.0 + 186.0;
            }
            Tab::Sliders => {
                let hex = self.ipad.rail.hex.get_or_insert_with(|| {
                    let input = cx.new(|cx| InputState::new(window, cx));
                    cx.subscribe_in(&input, window, |this: &mut Workbench, input, event, _, cx| {
                        if matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                            if let Some(c) = rail::parse_hex(&input.read(cx).value()) {
                                this.rail_colour(c);
                                this.rail_save();
                                cx.notify();
                            }
                        }
                    })
                    .detach();
                    input
                });
                let text = rail::hex(color);
                let hex = hex.clone();
                if !hex.read(cx).focus_handle(cx).is_focused(window) && hex.read(cx).value() != text.as_str() {
                    hex.update(cx, |state, cx| state.set_value(text.clone(), window, cx));
                }
                let channel = |shift: u32| (color >> shift) & 0xff;
                let track_w = inner - 18.0 - 44.0;
                let mut rows = div().flex().flex_col().gap(px(8.));
                for (label, shift, id) in [("R", 16u32, "ipad-rail-r"), ("G", 8, "ipad-rail-g"), ("B", 0, "ipad-rail-b")] {
                    let v = channel(shift);
                    let (lo, hi) = (color & !(0xff << shift), color | (0xff << shift));
                    let set: fn(&mut Workbench, f32) = match shift {
                        16 => |w, v| w.rail_channel(16, v),
                        8 => |w, v| w.rail_channel(8, v),
                        _ => |w, v| w.rail_channel(0, v),
                    };
                    let slider = self.pop_slider(id, v as f32 / 255.0, track_w, move |b, window| window.paint_quad(gpui_kit::fill(b, gpui_kit::linear_gradient(90., gpui_kit::linear_color_stop(rgb(lo), 0.), gpui_kit::linear_color_stop(rgb(hi), 1.)))), set, cx);
                    rows = rows.child(div().flex().items_center().gap(px(8.)).child(div().w(px(10.)).text_size(px(12.)).text_color(rgb(pal().muted)).child(label)).child(slider).child(div().w(px(36.)).text_right().font_family(theme::MONO).text_size(px(12.)).child(v.to_string())));
                }
                rows = rows.child(div().flex().items_center().gap(px(8.)).child(div().text_size(px(12.)).text_color(rgb(pal().muted)).child("Hex")).child(div().w(px(110.)).h(px(32.)).px(px(8.)).flex().items_center().rounded(px(8.)).bg(soft(1.2)).font_family(theme::MONO).text_size(px(13.)).child(div().flex_1().min_w_0().h_full().child(crate::scribble::field_fill(&hex, Input::new(&hex).appearance(false))))));
                body = body.child(rows);
                h += 14.0 + 3.0 * 28.0 + 3.0 * 8.0 + 32.0;
            }
        }
        let opacity = s.opacity;
        let opacity_slider = self.pop_slider(
            "ipad-rail-picker-opacity",
            (opacity - 0.05) / 0.95,
            inner,
            move |b, window| {
                checker(b, 7.0, window);
                window.paint_quad(gpui_kit::fill(b, gpui_kit::linear_gradient(90., gpui_kit::linear_color_stop(alpha(color, 0.0), 0.), gpui_kit::linear_color_stop(alpha(color, 1.0), 1.))));
            },
            |w, v| {
                let tool = w.ipad.pens.ink_tool();
                w.ipad.pens.ink_mut(tool).opacity = ((0.05 + v * 0.95) * 100.0).round() / 100.0;
                w.rail_sync();
            },
            cx,
        );
        body = body.child(div().flex().flex_col().gap(px(8.)).child(Self::pop_label(t("pen-opacity"), format!("{:.0}%", opacity * 100.0))).child(opacity_slider));
        h += 14.0 + 16.0 + 8.0 + 28.0;
        // The colour in use, then the saved ones and a way to save this one.
        let current = canvas(|_, _, _| (), move |b: Bounds<Pixels>, (), window: &mut Window, _| {
            checker(b, 6.0, window);
            window.paint_quad(gpui_kit::fill(b, alpha(color, opacity)));
        })
        .absolute()
        .inset_0();
        let room = ((inner - 40.0 - 21.0 - 26.0) / 30.0).floor().max(0.0) as usize;
        let saved: Vec<u32> = self.ipad.pens.saved.iter().copied().take(room).collect();
        let footer = div()
            .flex()
            .items_center()
            .gap(px(4.))
            .child(div().relative().flex_none().size(px(40.)).rounded(px(10.)).overflow_hidden().child(current))
            .child(div().flex_none().w(px(1.)).h(px(28.)).mx(px(8.)).bg(soft(2.3)))
            .children(saved.into_iter().enumerate().map(|(i, c)| {
                let on = theme::board().ink(c) == color;
                div()
                    .id(("ipad-rail-saved", i))
                    .relative()
                    .flex_none()
                    .size(px(30.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .child(div().size(px(if on { 20. } else { 26. })).rounded_full().bg(shown(c)))
                    .when(on, |d| d.child(div().absolute().inset_0().rounded_full().border(px(2.)).border_color(rgb(pal().text))))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.rail_colour(c);
                        this.rail_save();
                        cx.notify();
                    }))
            }))
            .child(
                div()
                    .id("ipad-rail-save-colour")
                    .flex_none()
                    .size(px(26.))
                    .ml(px(2.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .border(px(1.))
                    .border_dashed()
                    .border_color(rgb(pal().faint))
                    .text_color(rgb(pal().muted))
                    .cursor_pointer()
                    .child(icon("ipad/plus").size(px(13.)))
                    .tooltip(|window, cx| Tooltip::new(t("pen-save-colour")).build(window, cx))
                    .on_click(cx.listener(|this, _, _, cx| {
                        let tool = this.ipad.pens.ink_tool();
                        let c = this.ipad.pens.ink(tool).color;
                        this.ipad.pens.save_colour(c);
                        this.rail_save();
                        cx.notify();
                    })),
            );
        let el = pop_surface(div().id("ipad-rail-picker"), PICKER_W)
            .p(px(16.))
            .child(body)
            .child(div().mx(px(-16.)).my(px(14.)).h(px(1.)).bg(soft(1.5)))
            .child(footer)
            .into_any_element();
        h += 14.0 + 1.0 + 14.0 + 40.0 + 16.0;
        (el, PICKER_W, h)
    }

    /// One of the sliders set a channel of the current colour, from 0 to 1.
    fn rail_channel(&mut self, shift: u32, v: f32) {
        let tool = self.ipad.pens.ink_tool();
        let color = theme::board().ink(self.ipad.pens.ink(tool).color);
        let c = (color & !(0xff << shift)) | (((v * 255.0).round() as u32 & 0xff) << shift);
        self.rail_colour(c);
    }

    /// The "…" menu (round 9 §7): its switches change in place, its actions close it.
    pub(super) fn rail_menu(&self, cx: &mut Context<Self>) -> (AnyElement, f32, f32) {
        let saved = &self.form.saved;
        let pens = &self.ipad.pens;
        let hand = self.rail_tool() == Some(Tool::Hand);
        let toggle = |on: bool| {
            let green = if theme::is_dark() { 0x30_d1_58 } else { 0x34_c7_59 };
            div()
                .relative()
                .flex_none()
                .w(px(44.))
                .h(px(26.))
                .rounded_full()
                .bg(if on { rgb(green).into() } else { soft(2.2) })
                .child(div().absolute().top(px(2.)).left(px(if on { 20. } else { 2. })).size(px(22.)).rounded_full().bg(rgb(0xff_ff_ff)).shadow(vec![BoxShadow { color: alpha(0, 0.2), offset: point(px(0.), px(1.)), blur_radius: px(3.), spread_radius: px(0.), inset: false }]))
        };
        let row = |id: &'static str, glyph: &'static str, label: &'static str, hint: Option<&'static str>, trailing: Option<AnyElement>| {
            div()
                .id(id)
                .min_h(px(44.))
                .flex()
                .items_center()
                .gap(px(12.))
                .px(px(14.))
                .py(px(8.))
                .cursor_pointer()
                .hover(|d| d.bg(soft(0.6)))
                .active(|d| d.bg(soft(1.4)))
                .child(div().flex_none().w(px(22.)).text_color(rgb(pal().muted)).child(icon(&format!("pen/{glyph}")).size(px(18.))))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(div().text_size(px(14.5)).line_height(px(19.)).child(label))
                        .when_some(hint, |d, hint| d.child(div().text_size(px(12.)).line_height(px(16.)).text_color(rgb(pal().faint)).child(hint))),
                )
                .when_some(trailing, |d, el| d.child(el))
        };
        let double = match saved.pencil_double_tap.as_str() {
            "undo" => t("ipad-pencil-undo"),
            "eraser" => t("ipad-pencil-eraser"),
            "tools" => t("ipad-pencil-tools"),
            _ => t("ipad-pencil-off"),
        };
        let value = div().flex_none().text_size(px(13.)).text_color(rgb(pal().muted)).child(format!("{double} ›")).into_any_element();
        let save = |this: &mut Workbench, cx: &mut Context<Workbench>| {
            if let Err(e) = this.form.saved.save() {
                eprintln!("pen settings: {e:#}");
            }
            cx.notify();
        };
        let body = div()
            .py(px(6.))
            .flex()
            .flex_col()
            .child(row("ipad-rail-finger", "finger", t("pen-draw-with-finger"), Some(t("pen-draw-with-finger-hint")), Some(toggle(!saved.pencil_only).into_any_element())).on_click(cx.listener(move |this, _, _, cx| {
                this.form.saved.pencil_only = !this.form.saved.pencil_only;
                save(this, cx);
            })))
            // The setting is the pens' alone: with the Hand, finger and Pencil move the board either way.
            .when(hand, |d| d.child(div().pl(px(14. + 22. + 12.)).pr(px(14.)).pb(px(8.)).text_size(px(12.)).line_height(px(16.)).text_color(rgb(pal().accent)).child(t("pen-hand-finger-note"))))
            .child(row("ipad-rail-auto", "shrink", t("pen-auto-minimise"), Some(t("pen-auto-minimise-hint")), Some(toggle(pens.auto_minimise).into_any_element())).on_click(cx.listener(|this, _, _, cx| {
                this.ipad.pens.auto_minimise = !this.ipad.pens.auto_minimise;
                this.rail_save();
                cx.notify();
            })))
            .child(row("ipad-rail-snap", "shapes", t("pen-snap-shapes"), Some(t("pen-snap-shapes-hint")), Some(toggle(pens.snap_shapes).into_any_element())).on_click(cx.listener(|this, _, _, cx| {
                this.ipad.pens.snap_shapes = !this.ipad.pens.snap_shapes;
                this.ink.borrow_mut().snap_hold = this.ipad.pens.snap_shapes;
                this.rail_save();
                cx.notify();
            })))
            .child(row("ipad-rail-double", "double-tap", t("ipad-double-tap"), None, Some(value)).on_click(cx.listener(move |this, _, _, cx| {
                const ORDER: [&str; 4] = ["undo", "eraser", "tools", "off"];
                let at = ORDER.iter().position(|a| *a == this.form.saved.pencil_double_tap).unwrap_or(0);
                this.form.saved.pencil_double_tap = ORDER[(at + 1) % ORDER.len()].to_string();
                save(this, cx);
            })))
            .child(row("ipad-rail-compact", "colours", t("pen-compact"), Some(t("pen-compact-hint")), Some(toggle(pens.compact).into_any_element())).on_click(cx.listener(|this, _, _, cx| {
                this.ipad.pens.compact = !this.ipad.pens.compact;
                this.rail_save();
                cx.notify();
            })))
            .child(div().my(px(6.)).h(px(1.)).bg(soft(1.5)))
            .child(row("ipad-rail-reset", "reset", t("pen-reset-position"), None, None).on_click(cx.listener(|this, _, _, cx| {
                let defaults = rail::Pens::default();
                this.ipad.pens.rail = Spot { edge: Edge::Left, cx: 0.0, cy: 0.5 };
                this.ipad.pens.vertical = true;
                this.ipad.pens.minimised = false;
                this.ipad.pens.puck = defaults.puck;
                this.ipad.rail.pop = None;
                this.rail_save();
                cx.notify();
            })))
            .child(row("ipad-rail-minimise", "shrink", t("pen-minimise"), None, None).on_click(cx.listener(|this, _, _, cx| {
                this.rail_minimise();
                this.rail_save();
                cx.notify();
            })));
        // Four rows with a hint under the label, one without, a rule, and two actions.
        // With the Hand, the note under the first row: two lines.
        let h = 12.0 + 4.0 * 67.0 + 44.0 + 13.0 + 2.0 * 44.0 + if hand { 40.0 } else { 0.0 };
        (pop_surface(div().id("ipad-rail-menu"), MENU_W).child(body).into_any_element(), MENU_W, h)
    }

    /// The colour of the stroke under a point on the screen, as the board keeps it: the topmost one within reach.
    fn stroke_colour_at(&self, at: Point<Pixels>) -> Option<u32> {
        let ink = self.ink.borrow();
        let p = ink.on_board(at);
        let k = ink.shown().k.max(0.01);
        let cards: Vec<Rect> = ink.clips.iter().map(|(r, _)| r.clone()).collect();
        let all = self.live.graph.annotations();
        all.iter().rev().find_map(|a| {
            let points = alcyo_board::compose::annotation_points(a, &cards, &ink.targets)?;
            let look = a.look();
            let reach = f64::from(look.width / 2.0 + 10.0 / k);
            erased(&points, &[p], reach).then_some(look.rgb)
        })
    }

    /// The eyedropper out: a loupe follows the finger, above it, with the colour under it; the next tap on a
    /// stroke takes its colour, and the picker comes back.
    fn rail_eyedropper(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let loupe = self.ipad.rail.loupe;
        let this = cx.entity().downgrade();
        let watch = canvas(
            |_, _, _| (),
            move |_, (), window: &mut Window, _| {
                let (moved, touched) = (this.clone(), this.clone());
                window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx| {
                    if phase == gpui_kit::DispatchPhase::Capture {
                        let _ = moved.update(cx, |w, cx| {
                            let c = w.stroke_colour_at(e.position);
                            w.ipad.rail.loupe = Some((e.position, c));
                            cx.notify();
                        });
                    }
                });
                window.on_mouse_event(move |e: &gpui_kit::TouchDragEvent, phase, window, cx| {
                    if phase != gpui_kit::DispatchPhase::Capture || touched.update(cx, |w, _| w.ipad_board_inert()).unwrap_or(true) {
                        return;
                    }
                    window.prevent_default();
                    let _ = touched.update(cx, |w, cx| {
                        match e.phase {
                            gpui_kit::TouchPhase::Ended => w.rail_pick(e.position),
                            gpui_kit::TouchPhase::Cancelled => {}
                            _ => {
                                let c = w.stroke_colour_at(e.position);
                                w.ipad.rail.loupe = Some((e.position, c));
                            }
                        }
                        cx.notify();
                    });
                });
            },
        )
        .absolute()
        .inset_0();
        let hint = div().absolute().top(px(84.)).left_0().right_0().flex().justify_center().child(glass(div(), false).px(px(16.)).py(px(9.)).rounded_full().text_size(px(13.5)).child(t("pen-eyedropper-hint")));
        let loupe_el = loupe.map(|(at, c)| {
            let fill: Hsla = match c {
                Some(c) => shown(c),
                None => rgb(theme::board().paper).into(),
            };
            div().absolute().left(at.x - px(27.)).top(at.y - px(27. + 70.)).size(px(54.)).rounded_full().bg(fill).border(px(3.)).border_color(rgb(0xff_ff_ff)).shadow(vec![BoxShadow { color: alpha(0, 0.4), offset: point(px(0.), px(6.)), blur_radius: px(18.), spread_radius: px(0.), inset: false }])
        });
        div()
            .id("ipad-rail-eyedropper-layer")
            .absolute()
            .inset_0()
            .occlude()
            .cursor_crosshair()
            .child(watch)
            .child(hint)
            .when_some(loupe_el, |d, l| d.child(l))
            .on_mouse_down(MouseButton::Left, cx.listener(|this, e: &MouseDownEvent, _, cx| {
                this.rail_pick(e.position);
                cx.notify();
            }))
            .into_any_element()
    }

    /// The eyedropper let go at a point: the stroke there gives its colour, and the picker comes back.
    fn rail_pick(&mut self, at: Point<Pixels>) {
        if !self.ipad.rail.eyedropper {
            return;
        }
        if let Some(c) = self.stroke_colour_at(at) {
            let tool = self.ipad.pens.ink_tool();
            self.ipad.pens.ink_mut(tool).color = c;
            self.rail_take(tool);
            self.rail_save();
        }
        self.ipad.rail.eyedropper = false;
        self.ipad.rail.loupe = None;
        self.ipad.rail.pop = Some(Pop::Picker);
    }

    /// While a stroke is drawn with snapping on, look now and then for the hold that straightens it.
    pub(super) fn rail_watch_hold(&mut self, cx: &mut Context<Self>) {
        let drawing = {
            let ink = self.ink.borrow();
            ink.snap_hold && ink.scribble.is_some() && !ink.snapped
        };
        if !drawing || self.ipad.rail.watching {
            return;
        }
        self.ipad.rail.watching = true;
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(60)).await;
                let go_on = this
                    .update(cx, |w, cx| {
                        let mut ink = w.ink.borrow_mut();
                        if ink.snap_if_held() {
                            cx.notify();
                        }
                        let on = ink.scribble.is_some() && !ink.snapped;
                        drop(ink);
                        if !on {
                            w.ipad.rail.watching = false;
                        }
                        on
                    })
                    .unwrap_or(false);
                if !go_on {
                    break;
                }
            }
        })
        .detach();
    }
}
