//! The iPad's Settings, as a form sheet over the meeting (#341) rather than a page in its place, so the
//! model or the language can change without leaving the board: tabs down the left as on the desktop, but
//! 46 pt rows and grouped inset lists as in iPadOS Settings. It rises from below on a spring while the
//! meeting behind steps back and dims; Done, a tap beside it, a swipe down or Escape puts it away.
//!
//! What each setting does is the workbench's own, shared with the desktop's Settings page; only the layout
//! is here. A child of `app`, so it reaches the workbench's state directly. The first run's introduction
//! (onboarding.rs) is laid over the screen from here too.

use super::*;
use gpui_kit::{AnyElement, BoxShadow, ElementId, FontWeight, SpringConfig, Stateful};

/// The remote provider an address is for, by its host, however much of the address was typed: `api.deepseek.com`,
/// `https://api.deepseek.com/v1` and the preset's own all name DeepSeek.
fn preset_for(base: &str) -> Option<&'static alcyo_agent::remote::Preset> {
    alcyo_agent::remote::preset_for(base)
}

/// The sheet's size, when the window has room for it, and its parts.
const SHEET_W: f32 = 800.0;
const SHEET_H: f32 = 732.0;
const NAV_W: f32 = 232.0;
const HEADER_H: f32 = 64.0;
const TAB_H: f32 = 46.0;
/// The page's margin beside the tabs, and on its own, single column, where the sheet is narrow.
const PAGE_PAD: f32 = 28.0;
const COMPACT_PAD: f32 = 20.0;
/// Narrower than this beside the tabs, the page could not hold its rows, as in Split View, Slide Over, Stage
/// Manager or an iPad mini: the sheet then shows the tabs or one tab, a column at a time, as iPhone Settings does.
const COMPACT_BELOW: f32 = 440.0;
/// The look's name and its segmented control, side by side while a row has room for both.
const LOOK_KEY_W: f32 = 150.0;
const LOOK_W: f32 = 270.0;
/// The least the sheet is high while the window has the room: less, and a tab shows too little of itself.
const SHEET_LEAST: f32 = 320.0;
/// What the tabs down the left need to be shown whole: the sheet's name over them, the version under them.
/// How high Done is to a finger, and the way back.
const DONE_H: f32 = 44.0;
const NAV_NEED: f32 = 20.0 + 4.0 + 30.0 + 14.0 + 8.0 * TAB_H + 7.0 * 2.0 + 8.0 + 22.0 + 20.0;
/// The sheet rising and sinking: critically damped, so it settles in about a third of a second without
/// overshooting.
const RISE: SpringConfig = SpringConfig::new(260., 32.25, 1.);
/// How long the sheet is still drawn after it was put away, for it to sink out of sight.
const SINK_FOR: Duration = Duration::from_millis(450);
/// How far the sheet must be pulled down to be put away.
const DISMISS_DRAG: f32 = 110.0;

/// What the sheet keeps for itself, beside the workbench's settings.
pub(super) struct Sheet {
    /// Settings was open at the last frame, and when it was put away, while it sinks.
    open: bool,
    sinking: Option<Instant>,
    /// It was opened over the meetings page, which stays under it.
    under_library: bool,
    /// The sheet is held to be pulled down: where the pointer took hold, and how far down it is now.
    drag: Option<(f32, f32)>,
    /// The glossary's own page is open over the Speech tab.
    glossary: bool,
    /// The third-party licenses & model terms page is open over the About tab.
    licenses: bool,
    /// The last check of the remote model, for which settings, and one under way.
    probe: Option<(String, Result<u128, String>)>,
    probing: Option<String>,
    /// The screen is being kept on, as last asked of the system.
    awake: bool,
    /// A new API key is being typed, in place of the saved one's ends.
    typing_key: bool,
    /// The menu that is out, by its id.
    pub(super) menu: Option<&'static str>,
    /// What Test connection last found with the settings as typed, and whether it is trying now.
    test: Option<Result<u128, String>>,
    testing: bool,
    /// How wide the sheet was drawn, for its pages to lay their rows out in the room they have.
    width: f32,
    /// Where the sheet is a single column: the list of tabs is shown, rather than the tab chosen.
    listing: bool,
    /// Each page's scroll, kept as it was left, page by page.
    scrolls: std::collections::HashMap<String, gpui_kit::ScrollHandle>,
    /// Where the sheet's top was last drawn, how far it moved since, and the foot of what is seen of it (above the
    /// keyboard): for a field it covers to be scrolled into sight.
    top: f32,
    moved: f32,
    seen_bottom: f32,
    /// The page, field, keyboard and sheet a field was last brought into sight for: once each, so a scroll by hand
    /// afterwards stays as it is put.
    revealed: Option<(String, gpui_kit::EntityId, i32, i32)>,
}

impl Sheet {
    pub(super) fn new() -> Self {
        Self { open: false, sinking: None, under_library: false, drag: None, glossary: false, licenses: false, probe: None, probing: None, awake: false, typing_key: false, menu: None, test: None, testing: false, width: SHEET_W, listing: false, scrolls: Default::default(), top: 0.0, moved: 0.0, seen_bottom: 0.0, revealed: None }
    }

    pub(super) fn is_listing(&self) -> bool {
        self.listing
    }

    pub(super) fn is_glossary(&self) -> bool {
        self.glossary
    }

    /// What shows once the sheet is put away: the page it was opened over.
    pub(super) fn after_closing(&self) -> Panel {
        after_settings(self.under_library)
    }

    /// Whether a row's words and what acts on them (a download, Use) go one under the other, as drawn now.
    pub(super) fn stacks_rows(&self) -> bool {
        rows_stack(row_room(self.width))
    }
}

/// Where the sheet goes in a window `h` high, given the safe area's top and what is covered at the bottom (the
/// higher of the safe area's bottom and the keyboard, not both): its top and its height. As the design has it, 12 pt
/// clear of either side where there is room; never past the keyboard, the page scrolling in what is left.
fn sheet_span(h: f32, safe_top: f32, below: f32) -> (f32, f32) {
    let room = (h - safe_top - below).max(0.0);
    let sheet_h = (room - 24.0).min(SHEET_H).max(SHEET_LEAST.min(room));
    (safe_top + ((room - sheet_h) / 2.0).max(0.0), sheet_h)
}

/// How far clear of what is seen of a page a field brought into sight is kept.
const REVEAL_MARGIN: f32 = 16.0;

/// How far a page's content goes up for its focused field (`top`..`bottom`, down the window) to be seen whole and
/// [`REVEAL_MARGIN`] clear within what is seen of the page (`seen_top`..`seen_bottom`): up for one under the
/// keyboard, down (less than nothing) for one over the top, its top first where it cannot be seen whole; nothing for
/// one in sight, or where nothing of the page is seen.
fn reveal_by(top: f32, bottom: f32, seen_top: f32, seen_bottom: f32) -> f32 {
    let (from, to) = (seen_top + REVEAL_MARGIN, seen_bottom - REVEAL_MARGIN);
    if to <= from {
        return 0.0;
    }
    if top < from || bottom - top > to - from {
        top - from
    } else if bottom > to {
        bottom - to
    } else {
        0.0
    }
}

/// Whether the tabs down the left are shown whole in a sheet `sheet_h` high. Where they are not, they scroll, and only
/// the sheet's name over them pulls it down, so a scroll is not taken for a pull.
fn tabs_fit(sheet_h: f32) -> bool {
    sheet_h >= NAV_NEED
}

/// How wide the sheet is in a window `w` wide: as the design has it, or as the window allows.
fn sheet_width(w: f32) -> f32 {
    SHEET_W.min(w - 32.0)
}

/// Whether the sheet is one column, the tabs or a tab, rather than the tabs beside the tab chosen.
fn compact(sheet_w: f32) -> bool {
    sheet_w - NAV_W < COMPACT_BELOW
}

/// How wide a tab's page is inside its margins.
fn page_w(sheet_w: f32) -> f32 {
    if compact(sheet_w) { sheet_w - 2.0 * COMPACT_PAD } else { sheet_w - NAV_W - 2.0 * PAGE_PAD }
}

/// The room inside a row of a group on the page, past its own padding.
fn row_room(sheet_w: f32) -> f32 {
    page_w(sheet_w) - 32.0
}

/// The look's name goes over its control, which then takes the row's width, where they would not fit side by side.
fn look_stacks(room: f32) -> bool {
    room < LOOK_KEY_W + 12.0 + LOOK_W
}

/// The board model's two ways go one under the other where side by side each would be too narrow for its name.
fn cards_stack(page: f32) -> bool {
    page < 420.0
}

/// A row's words and what acts on them go one under the other where the words would be left a sliver.
fn rows_stack(room: f32) -> bool {
    room < 340.0
}

/// Where a row is too narrow for its words and what acts on them side by side, the words go across it and the rest
/// under them, at their own width.
pub(super) fn stack_if(row: gpui_kit::Div, stacked: bool) -> gpui_kit::Div {
    row.when(stacked, |d| d.flex_col().items_start().gap(px(6.)).pt(px(10.)).pb(px(12.)))
}

/// A row's words: what is left beside the rest, or, stacked, the row's width at their own height, not a share of a
/// column's height that has none to give.
pub(super) fn words_beside(words: gpui_kit::Div, stacked: bool) -> gpui_kit::Div {
    if stacked { words.flex_none().w_full() } else { words.flex_1().min_w_0() }
}

/// What the iPad shows once Settings is put away: the meetings page when it was opened over it (from the page's
/// own button, the drawer, or by itself when no board model is set up yet), else the meeting it lay over. Going
/// to the meeting from the meetings page dropped people into the meeting under it, a blank new one after a cold
/// start.
pub(super) fn after_settings(under_library: bool) -> Panel {
    if under_library { Panel::Library } else { Panel::Transcript }
}

/// Whether putting Settings away saves the remote model as typed: when it is the way chosen, something of it changed,
/// and it is complete. The key may be kept already, as it is typed (keep_typed_key), with the remote model not yet
/// in use.
fn saves_on_close(remote_chosen: bool, typed: &alcyo_agent::settings::Settings, saved: &alcyo_agent::settings::Settings) -> bool {
    let changed = typed.base_url != saved.base_url || typed.model != saved.model || typed.api != saved.api || typed.api_key != saved.api_key || typed.enabled != saved.enabled;
    remote_chosen && changed && typed.is_complete()
}

/// A colour with some see-through.
fn tint(color: u32, a: f32) -> Hsla {
    let mut c: Hsla = rgb(color).into();
    c.a = a;
    c
}

/// The accent's soft fill, behind something chosen.
fn accent_soft() -> Hsla {
    rgb(if theme::is_dark() { 0x16_1c_33 } else { 0xee_f1_fd }).into()
}

/// What is written on the accent.
fn on_accent() -> u32 {
    if theme::is_dark() { 0x0b_10_20 } else { 0xff_ff_ff }
}

/// The system's grey fill for a small button or a segmented control.
fn fill(strength: f32) -> Hsla {
    tint(0x76_76_80, if theme::is_dark() { 0.24 } else { 0.12 } * strength)
}

fn ring(color: Hsla, width: f32) -> BoxShadow {
    BoxShadow { color, offset: point(px(0.), px(0.)), blur_radius: px(0.), spread_radius: px(width), inset: false }
}

fn shade(a: f32, y: f32, blur: f32) -> BoxShadow {
    BoxShadow { color: tint(0, a), offset: point(px(0.), px(y)), blur_radius: px(blur), spread_radius: px(0.), inset: false }
}

fn name(prefix: &str, part: impl std::fmt::Display) -> ElementId {
    ElementId::Name(format!("{prefix}-{part}").into())
}

/// A group's name over its rows, in small capitals, with something said at its right.
pub(super) fn label(text: &str, aside: Option<AnyElement>) -> gpui_kit::Div {
    div()
        .flex()
        .items_center()
        .justify_between()
        .px(px(4.))
        .font_family(theme::MONO)
        .text_size(px(10.5))
        .text_color(rgb(pal().faint))
        .child(text.to_uppercase())
        .when_some(aside, |d, aside| d.child(aside))
}

/// Rows that go together, inset on the chrome's grey, with a hairline between them that starts at the text.
pub(super) fn group(rows: Vec<AnyElement>) -> gpui_kit::Div {
    div().flex().flex_col().rounded(px(16.)).bg(rgb(pal().chrome)).overflow_hidden().children(rows.into_iter().enumerate().map(|(i, row)| {
        div().relative().when(i > 0, |d| d.child(div().absolute().top_0().left(px(16.)).right_0().h(px(1.)).bg(rgb(pal().line)))).child(row)
    }))
}

/// A row: at least 50 pt, its parts side by side.
fn row() -> gpui_kit::Div {
    div().min_h(px(50.)).flex().items_center().gap(px(12.)).px(px(16.)).text_size(px(15.))
}

/// A row's name in a column of its own, `w` wide.
fn key(text: &str, w: f32) -> gpui_kit::Div {
    // On a narrow page it takes no more than its share, wrapping, so what it names keeps room beside it.
    div().w(px(w)).max_w(gpui_kit::relative(0.42)).flex_none().text_color(rgb(pal().text)).child(text.to_string())
}

/// A setting's name with a line under it on what it does.
fn titled(title: &str, hint: Option<String>) -> gpui_kit::Div {
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(2.))
        .py(px(10.))
        .child(div().font_weight(FontWeight::MEDIUM).child(title.to_string()))
        .when_some(hint, |d, hint| d.child(div().text_size(px(12.5)).text_color(rgb(pal().faint)).line_height(gpui_kit::relative(1.3)).child(hint)))
}

fn chevron(name: &str) -> gpui_kit::Div {
    div().flex_none().text_color(rgb(if theme::is_dark() { 0x5a_5a_5e } else { 0xb4_b4_b8 })).child(icon(&format!("ipad/{name}")).size(px(16.)))
}

/// The system's switch, its knob gliding across and its green filling in.
pub(super) fn switch(id: &str, on: bool) -> gpui_kit::Div {
    let green = if theme::is_dark() { 0x30_d1_58 } else { 0x34_c7_59 };
    let off = tint(0x78_78_80, if theme::is_dark() { 0.32 } else { 0.16 });
    let key = id;
    div()
        .relative()
        .flex_none()
        .w(px(51.))
        .h(px(31.))
        .rounded_full()
        .bg(off)
        .child(div().absolute().size_full().rounded_full().bg(rgb(green)).with_spring(name(key, "fill"), SpringAnimation::new(motion::GLIDE).to(on), |d, v| d.opacity(v.0.clamp(0., 1.))))
        .child(
            div()
                .absolute()
                .top(px(2.))
                .size(px(27.))
                .rounded_full()
                .bg(rgb(0xff_ff_ff))
                .shadow(vec![shade(0.18, 2., 6.), ring(tint(0, 0.04), 0.5)])
                .with_spring(name(key, "knob"), SpringAnimation::new(motion::GLIDE).to(on), |d, v| d.left(px(2. + 20. * v.0))),
        )
}

/// A radio: a ring, or the accent with a check when chosen.
pub(super) fn radio(on: bool, size: f32) -> gpui_kit::Div {
    div()
        .flex_none()
        .size(px(size))
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .map(|d| if on { d.bg(rgb(pal().accent)).text_color(rgb(on_accent())).child(icon("ipad/check").size(px(size * 0.6))) } else { d.border(px(1.5)).border_color(rgb(if theme::is_dark() { 0x48_48_4a } else { 0xc7_c7_cc })) })
}

/// A small round button, grey or in the accent.
pub(super) fn pill_button(id: impl Into<ElementId>, text: &str, accent: bool, glyph: Option<&str>) -> Stateful<gpui_kit::Div> {
    div()
        .id(id)
        .flex_none()
        .h(px(34.))
        .flex()
        .items_center()
        .gap(px(6.))
        .px(px(14.))
        .rounded_full()
        .text_size(px(13.5))
        .font_weight(FontWeight::SEMIBOLD)
        .whitespace_nowrap()
        .cursor_pointer()
        .map(|d| if accent { d.bg(accent_soft()).text_color(rgb(pal().accent)).hover(|d| d.opacity(0.84)) } else { d.bg(fill(1.)).text_color(rgb(pal().text)).hover(|d| d.bg(fill(1.45))) })
        .active(|d| d.opacity(0.7))
        .when_some(glyph, |d, glyph| d.child(icon(&format!("ipad/{glyph}")).size(px(15.))))
        .child(text.to_string())
}

/// The system's segmented control: the chosen part raised, gliding to another when chosen.
fn segmented(id: &'static str, w: f32, parts: Vec<(String, bool, Box<dyn Fn(&mut Workbench, &mut Window, &mut Context<Workbench>)>)>, cx: &mut Context<Workbench>) -> gpui_kit::Div {
    let n = parts.len().max(1);
    let chosen = parts.iter().position(|(_, on, _)| *on).unwrap_or(0);
    let part_w = (w - 4.0 - 2.0 * (n as f32 - 1.0)) / n as f32;
    let dark = theme::is_dark();
    let raised = div()
        .absolute()
        .top(px(2.))
        .h(px(30.))
        .w(px(part_w))
        .rounded(px(7.))
        .map(|d| if dark { d.bg(rgb(0x5a_5a_5e)) } else { d.bg(rgb(pal().surface)).shadow(vec![shade(0.12, 1., 3.), ring(tint(0, 0.04), 0.5)]) })
        .with_spring(name(id, "raised"), SpringAnimation::new(motion::GLIDE).to(2.0 + chosen as f32 * (part_w + 2.0)), |d, x| d.left(px(x)));
    div()
        .relative()
        .flex_none()
        .w(px(w))
        .h(px(34.))
        .flex()
        .p(px(2.))
        .gap(px(2.))
        .rounded(px(9.))
        .bg(fill(1.))
        .child(raised)
        .children(parts.into_iter().enumerate().map(|(i, (text, _, choose))| {
            div()
                .id(name(id, i))
                .relative()
                .flex_1()
                .h(px(30.))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(13.))
                .font_weight(FontWeight::MEDIUM)
                .whitespace_nowrap()
                .cursor_pointer()
                .child(text)
                .on_click(cx.listener(move |this, _, window, cx| choose(this, window, cx)))
        }))
}

/// A choice shown as its value and a chevron, as iPadOS shows one: the whole of it, past the setting's name, opens
/// the choices in a menu of its own (#341), a rounded card floating under it on a soft shadow, with rows a finger
/// can hit and a check by the one chosen. `open` is whether this menu is the one out.
/// `note`, when given, is a muted line under the choices that cannot be picked: why there are none, for one.
#[allow(clippy::too_many_arguments)]
fn menu_row<T: Clone + PartialEq + 'static>(id: &'static str, open: bool, shown: String, choices: Vec<(T, String)>, note: Option<&'static str>, chosen: T, choose: fn(&mut Workbench, T, &mut Window, &mut Context<Workbench>), cx: &mut Context<Workbench>) -> impl IntoElement {
    let p = pal();
    let dark = theme::is_dark();
    let trigger = div()
        .id(id)
        .relative()
        .flex_1()
        .min_w_0()
        .h(px(44.))
        .flex()
        .items_center()
        .justify_end()
        .gap(px(6.))
        .cursor_pointer()
        .text_size(px(15.))
        .text_color(rgb(if open { p.accent } else { p.muted }))
        .active(|d| d.opacity(0.6))
        .child(div().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().child(shown))
        .child(div().flex_none().child(icon("ipad/chevron-down").size(px(15.))))
        .on_click(cx.listener(move |this, _, _, cx| {
            this.sheet.menu = if open { None } else { Some(id) };
            cx.notify();
        }));
    if !open {
        return trigger;
    }
    let rows = choices.into_iter().enumerate().map(|(i, (value, text))| {
        let on = value == chosen;
        div()
            .id(name(id, i))
            .min_h(px(44.))
            .flex()
            .items_center()
            .gap(px(10.))
            .px(px(14.))
            .text_size(px(15.))
            .text_color(rgb(p.text))
            .cursor_pointer()
            .when(i > 0, |d| d.border_t_1().border_color(rgb(p.line)))
            .hover(|d| d.bg(fill(0.7)))
            .active(|d| d.bg(fill(1.4)))
            .child(div().flex_none().w(px(18.)).text_color(rgb(p.accent)).when(on, |d| d.child(icon("ipad/check").size(px(16.)))))
            .child(div().flex_1().min_w_0().when(on, |d| d.font_weight(FontWeight::SEMIBOLD)).child(text))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.sheet.menu = None;
                choose(this, value.clone(), window, cx);
                cx.notify();
            }))
    });
    let card = div()
        .id(name(id, "menu"))
        .occlude()
        .mt(px(6.))
        .w(px(260.))
        .max_h(px(420.))
        .overflow_y_scroll()
        .rounded(px(14.))
        .bg(rgb(if dark { 0x2c_2c_2e } else { p.surface }))
        .shadow(vec![shade(if dark { 0.55 } else { 0.18 }, 12., 40.), ring(if dark { tint(0xff_ff_ff, 0.1) } else { tint(0, 0.08) }, 0.5)])
        .py(px(4.))
        .children(rows)
        .when_some(note, |d, note| d.child(div().min_h(px(44.)).flex().items_center().px(px(14.)).text_size(px(14.)).text_color(rgb(p.faint)).child(note)))
        .on_mouse_down_out(cx.listener(|this, _, _, cx| {
            this.sheet.menu = None;
            cx.notify();
        }))
        .with_animation(name(id, "menu-in"), gpui_kit::Animation::new(Duration::from_millis(180)).with_easing(|t: f32| 1. - (1. - t).powi(3)), |d, t| d.opacity(t).mt(px(6. - 6. * (1. - t))));
    trigger.child(div().absolute().top_full().right_0().child(gpui_kit::deferred(gpui_kit::anchored().anchor(gpui_kit::Anchor::TopRight).snap_to_window_with_margin(px(12.)).child(card)).with_priority(1)))
}

/// What can be chosen for the Pencil's double tap and squeeze, as saved and as said.
fn pencil_actions() -> Vec<(String, String)> {
    alcyo_agent::settings::PENCIL_ACTIONS
        .iter()
        .map(|a| {
            let said = match *a {
                "undo" => t("ipad-pencil-undo"),
                "eraser" => t("ipad-pencil-eraser"),
                "tools" => t("ipad-pencil-tools"),
                _ => t("ipad-pencil-off"),
            };
            (a.to_string(), said.to_string())
        })
        .collect()
}

/// The languages speech can be heard in, as saved and as said.
fn speech_languages(system: bool) -> Vec<(String, String)> {
    let auto = if system { t("automatic") } else { t("automatic-experimental") };
    [("auto", auto), ("zh-CN", "中文"), ("en-US", "English (US)"), ("ja-JP", "日本語")].into_iter().map(|(code, said)| (code.to_string(), said.to_string())).collect()
}

/// Ask the system to keep the screen on, or to let it lock again by itself.
#[cfg(target_os = "ios")]
fn keep_screen_on(on: bool) {
    use objc2::msg_send;
    use objc2::runtime::{AnyClass, AnyObject, Bool};
    let Some(class) = AnyClass::get(c"UIApplication") else { return };
    // SAFETY: UIApplication's shared instance and its idleTimerDisabled property, on the main thread, where
    // the window draws.
    unsafe {
        let app: *mut AnyObject = msg_send![class, sharedApplication];
        if !app.is_null() {
            let _: () = msg_send![app, setIdleTimerDisabled: Bool::new(on)];
        }
    }
}

/// Elsewhere the screen is the system's to keep on.
#[cfg(not(target_os = "ios"))]
fn keep_screen_on(_on: bool) {}

impl Workbench {
    /// The iPad's whole screen: the meeting, and over it the Settings sheet or the first run's introduction.
    pub(super) fn ipad_layers(&mut self, parts: ipad::Parts, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let open = self.panel == Panel::Settings;
        // An address and model never typed start as the first provider's, written in rather than only hinted, so
        // the provider row names the one the fields are for and a key is all that is left to give.
        if open && !self.sheet.open {
            // A key the keychain would not give at launch is asked for again, so it shows here if it is there.
            self.reload_secrets(cx);
            let empty = |input: &Entity<InputState>, cx: &App| input.read(cx).value().trim().is_empty();
            if empty(&self.form.base_url, cx) && empty(&self.form.model, cx) {
                let first = &REMOTE_PRESETS[0];
                self.form.base_url.update(cx, |s, cx| s.set_value(first.base_url, window, cx));
                self.form.model.update(cx, |s, cx| s.set_value(first.model, window, cx));
                self.form.api = first.api.setting().to_string();
            }
        }
        if open {
            self.sheet.sinking = None;
        } else if self.sheet.open {
            self.sheet.sinking = Some(Instant::now());
            self.sheet.drag = None;
            self.sheet.glossary = false;
            self.sheet.licenses = false;
            self.sheet.typing_key = false;
            self.sheet.menu = None;
            self.sheet.listing = false;
        }
        self.sheet.open = open;
        self.sync_speech_probe(cx);
        if self.sheet.sinking.is_some_and(|at| at.elapsed() >= SINK_FOR) {
            self.sheet.sinking = None;
        }
        // While listening, the screen stays on if asked to.
        let awake = self.pipeline.listening() && self.form.saved.keep_screen_on;
        if awake != self.sheet.awake {
            self.sheet.awake = awake;
            keep_screen_on(awake);
        }
        // Under the sheet the meeting stays as it was, its chrome and all.
        if open {
            self.panel = Panel::Transcript;
        }
        // Under the sheet: the meetings page it was opened from, or the meeting.
        if !open && self.sheet.sinking.is_none() {
            self.sheet.under_library = self.panel == Panel::Library;
        }
        let on_home = self.sheet.under_library && (open || self.sheet.sinking.is_some()) || self.panel == Panel::Library;
        let screen = if on_home {
            // The meetings page is no board for the list to stay out over: back from it, the board is not under a veil.
            if self.ipad_sidebar_shown() {
                self.ipad_toggle_sidebar();
            }
            if open {
                self.panel = Panel::Library;
            }
            let home = self.home_screen(parts, window, cx);
            if open {
                self.panel = Panel::Transcript;
            }
            home
        } else {
            let screen = self.ipad_screen(parts, window, cx);
            self.home_zoom_over(screen, window, cx)
        };
        if open {
            self.panel = Panel::Settings;
        }
        let shown = open || self.sheet.sinking.is_some();
        // The voice packs: a toast under the status bar after an update, a note over the dock while Apple's recognizer
        // listens for them, and their sheet.
        let packs_note = self.packs_dock_note(cx);
        let packs_toast = self.ipad_packs_toast(cx);
        let packs_sheet = self.ipad_packs_sheet(window, cx);
        // Centred over the board where it shows between the palette and the transcript card, as the notices are;
        // over the meetings page, on the screen.
        let (left, right) = if on_home { (0.0, 0.0) } else { self.ipad_centred_band(&super::ipad::Frame::of(window)) };
        let screen = if packs_note.is_some() || packs_toast.is_some() || packs_sheet.is_some() {
            div()
                .relative()
                .size_full()
                .child(screen)
                .when_some(packs_toast, |d, toast| d.child(div().absolute().top(px(12.)).left(px(left)).right(px(right)).flex().justify_center().child(toast)))
                .when_some(packs_note, |d, note| d.child(div().absolute().bottom(px(96.)).left(px(left)).right(px(right)).px(px(12.)).flex().justify_center().child(note)))
                .when_some(packs_sheet, |d, sheet| d.child(sheet))
                .into_any_element()
        } else {
            screen
        };
        let intro = self.onboarding(window, cx);
        if !shown && intro.is_none() {
            return screen;
        }
        if self.sheet.sinking.is_some() {
            window.request_animation_frame();
        }
        div()
            .relative()
            .size_full()
            // Escape in one of the sheet's fields, which is outside the meeting's own keys, puts it away too.
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" && this.panel == Panel::Settings && !this.focus.is_focused(window) {
                    this.close_sheet(window, cx);
                }
            }))
            .child(screen)
            .when(shown, |d| d.child(self.sheet_layer(open, window, cx)))
            .when_some(intro, |d, intro| d.child(intro))
            .into_any_element()
    }

    /// Put the sheet away, keeping what was typed for the remote model as iPadOS settings keep what is typed.
    /// Done, a tap on the scrim around the sheet, a pull down and Escape all come here, so each keeps the same.
    fn close_sheet(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let typed = self.form_settings(cx);
        // Remote is chosen where it is picked, or where it is the only way, as on an iPad with too little memory for
        // the local model, whose card is shown chosen without ever being tapped.
        if saves_on_close(self.remote_chosen(), &typed, &self.form.saved) {
            self.save_settings(window, cx);
        }
        self.sheet.licenses = false;
        self.panel = self.sheet.after_closing();
        self.sync_speech_probe(cx);
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// Check the saved remote model answers, once for each change to it, to say so over its fields.
    fn probe_remote(&mut self, cx: &mut Context<Self>) {
        let saved = &self.form.saved;
        if !(saved.enabled && saved.is_complete()) {
            return;
        }
        let key = format!("{}|{}|{}|{}", saved.base_url, saved.api, saved.model, saved.key_hint().unwrap_or_default());
        if self.sheet.probing.as_ref() == Some(&key) || self.sheet.probe.as_ref().is_some_and(|(k, _)| *k == key) {
            return;
        }
        let provider = Provider::from_settings(saved);
        self.sheet.probing = Some(key.clone());
        let answer = cx.background_executor().spawn(async move {
            let hello = Utterance { speaker: None, text: "Hello".into(), pointing: vec![] };
            propose(&provider, &Graph::default(), &[], &hello, Guidance::default(), None).map(|r| r.ms).map_err(|e| format!("{e:#}"))
        });
        cx.spawn(async move |this, cx| {
            let answer = answer.await;
            let _ = this.update(cx, |this, cx| {
                if this.sheet.probing.as_ref() == Some(&key) {
                    this.sheet.probing = None;
                    this.sheet.probe = Some((key, answer));
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Try the remote model with the settings as typed, saved or not: one short request to the address, with the
    /// key, for the model, so a wrong address, key or model name each shows here before anything is drawn with it.
    fn test_remote(&mut self, cx: &mut Context<Self>) {
        let settings = self.form_settings(cx);
        if !settings.is_complete() {
            self.sheet.test = Some(Err(t("fill-in-the-address-model").to_string()));
            cx.notify();
            return;
        }
        let provider = Provider::from_settings(&settings);
        self.sheet.testing = true;
        self.sheet.test = None;
        let answer = cx.background_executor().spawn(async move {
            let hello = Utterance { speaker: None, text: "Hello".into(), pointing: vec![] };
            propose(&provider, &Graph::default(), &[], &hello, Guidance::default(), None).map(|r| r.ms).map_err(|e| format!("{e:#}"))
        });
        cx.spawn(async move |this, cx| {
            let answer = answer.await;
            let _ = this.update(cx, |this, cx| {
                this.sheet.testing = false;
                this.sheet.test = Some(answer.map_err(|error| ta!("could-not-connect", error = error)));
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// The remote group's last row: Test connection, and what it found, said in full where it can be read.
    fn remote_test_row(&self, cx: &mut Context<Self>) -> gpui_kit::Div {
        let p = pal();
        let status: AnyElement = match (&self.sheet.test, self.sheet.testing) {
            (_, true) => div().text_color(rgb(p.faint)).child(t("ipad-checking")).with_animation("ipad-testing", motion::pulse(), |d, v| d.opacity(v)).into_any_element(),
            (Some(Ok(ms)), _) => div()
                .flex()
                .items_center()
                .gap(px(6.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(if theme::is_dark() { 0x30_d1_58 } else { 0x24_8a_3d }))
                .child(icon("ipad/check").size(px(15.)))
                .child(ta!("connected-in-ms", ms = *ms as u64))
                .into_any_element(),
            (Some(Err(error)), _) => div().text_color(rgb(p.danger)).line_height(gpui_kit::relative(1.35)).child(error.clone()).into_any_element(),
            (None, false) => div().text_color(rgb(p.faint)).child(t("ipad-test-hint")).into_any_element(),
        };
        row()
            .min_h(px(56.))
            .py(px(8.))
            .child(div().flex_1().min_w_0().text_size(px(13.)).child(status))
            .child(
                pill_button("ipad-test-remote", t("ipad-test-connection"), true, None)
                    .when(self.sheet.testing, |d| d.opacity(0.5).cursor_default())
                    .when(!self.sheet.testing, |d| d.on_click(cx.listener(|this, _, _, cx| this.test_remote(cx)))),
            )
    }

    /// The sheet, the scrim under it, and the meeting stepping back behind both.
    fn sheet_layer(&mut self, open: bool, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let size = window.viewport_size();
        let (w, h) = (f32::from(size.width), f32::from(size.height));
        let safe = crate::platform::safe_area(window);
        let (safe_top, safe_bottom) = (f32::from(safe.top), f32::from(safe.bottom));
        // As big as the design has it, or as the window allows: an 11" iPad upright, or a smaller window, and clear of
        // the keyboard while it is up, which covers the safe area's bottom rather than adding to it.
        let sheet_w = sheet_width(w);
        let (top, sheet_h) = sheet_span(h, safe_top, safe_bottom.max(ipad::keyboard(window)));
        self.sheet.moved = top - self.sheet.top;
        self.sheet.top = top;
        self.sheet.seen_bottom = top + sheet_h;
        let left = ((w - sheet_w) / 2.0).round();
        let drag = self.sheet.drag.map_or(0.0, |(_, dy)| dy);
        let travel = h - top + 40.0;
        let dark = theme::is_dark();
        self.sheet.width = sheet_w;
        let compact = compact(sheet_w);

        // The meeting behind dims. It does not step back as UIKit's would: GPUI cannot scale what it draws, and a
        // frame closing in over it cut off what was at its edges.
        // Settings is modal (TestFlight 1209, item 1): the scrim takes every touch, the Pencil's, a scroll and a
        // hover over it, so nothing behind it, the board or its panels, moves while the sheet is up. A tap or a
        // drag that starts on it puts the sheet away as Done does, by the same `close_sheet`, which keeps what was
        // typed. The drag goes nowhere after that: it was claimed as it began.
        let behind = div()
            .id("ipad-sheet-scrim")
            .occlude()
            .absolute()
            .inset_0()
            .bg(tint(0x0a_0a_0a, if dark { 0.5 } else { 0.3 }))
            .on_mouse_down(MouseButton::Left, cx.listener(|this, e: &MouseDownEvent, window, cx| {
                if crate::platform::touch_is_pencil() && crate::scribble::claims(e.position, window) {
                    return;
                }
                cx.stop_propagation();
                this.close_sheet(window, cx);
            }))
            .on_scroll(|_, _, cx| cx.stop_propagation())
            .when(open, |d| d.child(self.ipad_scrim_catch(|this, window, cx| this.close_sheet(window, cx), cx)))
            .with_spring("ipad-sheet-scrim-fade", SpringAnimation::new(RISE).to(open).from(false), |d, v| d.opacity(v.0.clamp(0., 1.)));

        let sheet = div()
            .id("ipad-sheet")
            .occlude()
            .absolute()
            .left(px(left))
            .w(px(sheet_w))
            .h(px(sheet_h))
            .flex()
            .rounded(px(30.))
            .overflow_hidden()
            .bg(rgb(pal().surface))
            .shadow(vec![shade(if dark { 0.6 } else { 0.28 }, 30., 80.), ring(if dark { tint(0xff_ff_ff, 0.1) } else { tint(0, 0.08) }, 0.5)])
            // One column where it is narrow: the tabs, or the tab chosen with the way back to them.
            .map(|d| match (compact, self.sheet.listing) {
                (false, _) => d.child(self.sheet_nav(sheet_h, false, cx)).child(self.sheet_body(window, cx)),
                (true, true) => d.child(self.sheet_nav(sheet_h, true, cx)),
                (true, false) => d.child(self.sheet_body(window, cx)),
            })
            .with_spring("ipad-sheet-rise", SpringAnimation::new(RISE).to(open).from(false), move |d, v| d.top(px(top + drag + (1.0 - v.0) * travel)));

        div()
            .absolute()
            .top_0()
            .left_0()
            .w(px(w))
            .h(px(h))
            .child(behind)
            .child(sheet)
            .child(self.sheet_pull(cx))
            .into_any_element()
    }

    /// Pulled down by its top or its tabs, the sheet follows the finger, and goes once it is far enough. The
    /// window hears the pull wherever the finger goes, over the sheet or off it, and however quickly it ends.
    fn sheet_pull(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.entity().downgrade();
        canvas(
            |_, _, _| (),
            move |_, (), window: &mut Window, _| {
                let moved = this.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                    if phase != gpui_kit::DispatchPhase::Capture {
                        return;
                    }
                    let _ = moved.update(cx, |this, cx| {
                        if let Some((from, dy)) = this.sheet.drag.as_mut() {
                            // Upward it gives only a little, as a sheet does.
                            let pulled = f32::from(event.position.y) - *from;
                            *dy = if pulled >= 0.0 { pulled } else { -(-pulled).sqrt() * 2.0 };
                            cx.notify();
                        }
                    });
                });
                let released = this.clone();
                window.on_mouse_event(move |_: &MouseUpEvent, phase, window, cx| {
                    if phase != gpui_kit::DispatchPhase::Capture {
                        return;
                    }
                    let _ = released.update(cx, |this, cx| {
                        if let Some((_, dy)) = this.sheet.drag.take() {
                            if dy > DISMISS_DRAG {
                                this.close_sheet(window, cx);
                            }
                            cx.notify();
                        }
                    });
                });
            },
        )
        .absolute()
        .size(px(0.))
    }

    /// Where the sheet can be taken hold of to pull it down.
    fn grip<E: InteractiveElement>(&self, el: E, cx: &mut Context<Self>) -> E {
        el.on_mouse_down(MouseButton::Left, cx.listener(|this, event: &MouseDownEvent, _, cx| {
            this.sheet.drag = Some((f32::from(event.position.y), 0.0));
            cx.notify();
        }))
    }

    /// Done, which puts the sheet away keeping what was typed: drawn 40 pt high as it was, taken by a touch over
    /// the whole 44 pt around it.
    fn sheet_done(&self, cx: &mut Context<Self>) -> Stateful<gpui_kit::Div> {
        div()
            .id("ipad-sheet-done")
            .flex_none()
            .h(px(DONE_H))
            .flex()
            .items_center()
            .cursor_pointer()
            .hover(|d| d.opacity(0.88))
            .active(|d| d.opacity(0.8))
            .child(div().h(px(40.)).flex().items_center().px(px(18.)).rounded_full().bg(rgb(pal().accent)).text_color(rgb(on_accent())).text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).whitespace_nowrap().child(t("done")))
            .on_click(cx.listener(|this, _, window, cx| this.close_sheet(window, cx)))
    }

    /// With the keyboard up, the field typed in on this page scrolled into sight above it: as the keyboard comes, as
    /// another field takes the keys, as the keyboard or the sheet changes height; once for each, from where they were
    /// last drawn, so it does not draw again for it and a scroll by hand afterwards is left alone. Nothing without the
    /// keyboard, on the desktop among it, nor for a field not drawn yet.
    fn reveal_field(&mut self, page: &str, scroll: &gpui_kit::ScrollHandle, window: &Window, cx: &App) {
        let keyboard = ipad::keyboard(window);
        let fields = [&self.form.base_url, &self.form.key, &self.form.model, &self.form.glossary_name, &self.form.glossary_heard, &self.scenes.name, &self.people.name, &self.people.latin, &self.people.note, &self.people.alias, &self.people.search];
        let focused = fields.into_iter().find(|f| gpui_kit::Focusable::focus_handle(f.read(cx), cx).is_focused(window));
        let Some(field) = focused.filter(|_| keyboard > 0.0) else {
            self.sheet.revealed = None;
            return;
        };
        let seen = scroll.bounds();
        let at = field.read(cx).input_bounds();
        if f32::from(seen.size.height) <= 0.0 || f32::from(at.size.height) <= 0.0 {
            return;
        }
        let key = (page.to_string(), field.entity_id(), keyboard.round() as i32, self.sheet.seen_bottom.round() as i32);
        if self.sheet.revealed.as_ref() == Some(&key) {
            return;
        }
        self.sheet.revealed = Some(key);
        // Drawn last where the sheet was then; it moves with the sheet.
        let moved = self.sheet.moved;
        let top = f32::from(seen.origin.y) + moved;
        let by = reveal_by(f32::from(at.origin.y) + moved, f32::from(at.origin.y + at.size.height) + moved, top, (f32::from(seen.origin.y + seen.size.height) + moved).min(self.sheet.seen_bottom));
        if by != 0.0 {
            let offset = scroll.offset();
            scroll.set_offset(point(offset.x, (offset.y - px(by)).min(px(0.))));
        }
    }

    /// A page going out of sight, for another tab, the tabs or the page it was pushed from, takes its field's keys
    /// with it: nothing hidden keeps them, so the keyboard goes, and they are not handed to the board either, whose
    /// shortcuts would act behind the sheet. What was typed stays in the field, saved as before.
    fn leave_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sheet.menu = None;
        if !self.focus.is_focused(window) {
            window.blur(cx);
        }
    }

    /// The tabs down the left, under the sheet's name, with the version at the foot. They scroll where the sheet is
    /// short. Where it is `compact`, they are the whole sheet, each going to its tab, with Done by the name.
    fn sheet_nav(&self, sheet_h: f32, compact: bool, cx: &mut Context<Self>) -> AnyElement {
        let tabs: [(SettingsTab, &str, u32, &str); 8] = [
            (SettingsTab::General, "sliders", 0x63_63_66, t("general")),
            (SettingsTab::Scenes, "scene", 0x7d_5b_d0, t("scene-tab")),
            (SettingsTab::People, "people", 0xf0_8c_2e, t("ppl-people")),
            (SettingsTab::Model, "sparkle", 0x3b_5b_db, t("board-model")),
            (SettingsTab::Speech, "waveform", 0xe8_43_2a, t("speech")),
            (SettingsTab::Storage, "import", 0x34_a8_53, t("storage")),
            (SettingsTab::Shortcuts, "keyboard", 0x8e_8e_93, t("shortcuts")),
            (SettingsTab::About, "info", 0x0a_7e_a4, t("about")),
        ];
        let chosen = tabs.iter().position(|(tab, ..)| *tab == self.settings_tab).unwrap_or(0);
        let dark = theme::is_dark();
        // The chosen tab's raised fill glides to another when it is chosen.
        let raised = div()
            .absolute()
            .left_0()
            .right_0()
            .h(px(TAB_H))
            .rounded(px(12.))
            .bg(rgb(if dark { 0x1c_1c_1e } else { pal().surface }))
            .when(!dark, |d| d.shadow(vec![shade(0.07, 1., 3.), ring(tint(0, 0.05), 0.5)]))
            .with_spring("ipad-sheet-tab", SpringAnimation::new(motion::GLIDE).to(chosen as f32 * (TAB_H + 2.0)), |d, y| d.top(px(y)));
        let list = div().relative().flex().flex_col().gap(px(2.)).child(raised).children(tabs.into_iter().map(|(tab, glyph, color, text)| {
            div()
                .id(name("ipad-sheet-tab", text))
                .relative()
                .h(px(TAB_H))
                .flex()
                .items_center()
                .gap(px(12.))
                .px(px(12.))
                .rounded(px(12.))
                .text_size(px(15.5))
                .font_weight(FontWeight::MEDIUM)
                .cursor_pointer()
                .hover(|d| d.bg(fill(0.55)))
                .child(div().flex_none().size(px(30.)).flex().items_center().justify_center().rounded(px(8.)).bg(rgb(color)).text_color(rgb(0xff_ff_ff)).child(icon(&format!("ipad/{glyph}")).size(px(18.))))
                .child(text)
                .when(tab == SettingsTab::Scenes && !self.form.saved.scenes_seen, |d| d.child(div().flex_1()).child(div().px(px(6.)).py(px(1.)).rounded(px(5.)).bg(tint(0x3b_5b_db, if theme::is_dark() { 0.3 } else { 0.12 })).text_color(rgb(if theme::is_dark() { 0x9f_b4_ff } else { 0x3b_5b_db })).map(|d| if crate::i18n::chinese() { d.text_size(px(11.)).font_weight(FontWeight::SEMIBOLD) } else { d.font_family(theme::MONO).text_size(px(9.5)) }).child(t("ppl-new-badge"))))
                .when(compact, |d| d.when(!(tab == SettingsTab::Scenes && !self.form.saved.scenes_seen), |d| d.child(div().flex_1())).child(chevron("chevron-right")))
                .on_click(cx.listener(move |this, _, window, cx| {
                    if this.settings_tab != tab {
                        this.leave_page(window, cx);
                    }
                    this.settings_tab = tab;
                    if tab == SettingsTab::Scenes && !this.form.saved.scenes_seen {
                        this.form.saved.scenes_seen = true;
                        let _ = this.form.saved.save();
                    }
                    this.sheet.listing = false;
                    this.people.open = None;
                    this.scenes.ipad_pack = None;
                    this.sheet.glossary = false;
                    this.sheet.licenses = false;
                    this.sheet.menu = None;
                    this.sync_speech_probe(cx);
                    cx.notify();
                }))
        }));
        let heading = div().flex_none().mt(px(4.)).mx(px(10.)).mb(px(14.)).text_size(px(24.)).font_weight(FontWeight::BOLD).child(t("settings"));
        // Where the tabs are the whole sheet, its top is the name and Done. Where they are the whole sheet or are too
        // many for it, only that top pulls the sheet down, and the tabs under it scroll.
        let whole = !compact && tabs_fit(sheet_h);
        let heading = if compact {
            self.grip(div().id("ipad-sheet-nav-top").flex_none().flex().items_center().pr(px(4.)).child(heading.flex_1().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis()).child(self.sheet_done(cx)), cx).into_any_element()
        } else if whole {
            heading.into_any_element()
        } else {
            self.grip(div().id("ipad-sheet-nav-top").flex_none().child(heading), cx).into_any_element()
        };
        let nav = div()
            .id("ipad-sheet-nav")
            .map(|d| if compact { d.flex_1().min_w_0().rounded(px(30.)) } else { d.flex_none().w(px(NAV_W)).rounded_l(px(30.)) })
            .h(px(sheet_h))
            .flex()
            .flex_col()
            .pt(px(20.))
            .px(px(12.))
            .pb(px(20.))
            .bg(rgb(pal().chrome))
            // The sheet's corners do not clip what is in it, so the tabs' fill is rounded with them.
            .child(heading)
            .child(div().id("ipad-sheet-tabs").flex_1().min_h_0().overflow_y_scroll().pb(px(8.)).child(list))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .px(px(12.))
                    .text_size(px(12.))
                    .text_color(rgb(pal().faint))
                    .child(theme::app_mark(22.))
                    .child(ta!("ipad-version", version = alcyo_update::VERSION)),
            );
        if whole { self.grip(nav, cx).into_any_element() } else { nav.into_any_element() }
    }

    /// The chosen tab: its name and Done over its settings.
    fn sheet_body(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let tab = self.settings_tab;
        let glossary = self.sheet.glossary && tab == SettingsTab::Speech;
        let licenses = self.sheet.licenses && tab == SettingsTab::About;
        let person = (tab == SettingsTab::People).then(|| self.people.open.as_deref().and_then(|id| self.people.all.get(id)).map(|p| p.name.clone())).flatten();
        let pack = self.scenes.ipad_pack.filter(|_| tab == SettingsTab::Scenes);
        let sub_page = glossary || licenses || person.is_some() || pack.is_some();
        // In one column a tab has the way back to the tabs where the tabs would be beside it.
        let compact = compact(self.sheet.width);
        let to_tabs = compact && !sub_page;
        let back_to = if glossary { t("speech") } else if licenses { t("about") } else if pack.is_some() { t("scene-tab") } else { t("ppl-people") };
        let title = match tab {
            _ if glossary => t("ipad-glossary"),
            _ if licenses => t("about-third-party"),
            SettingsTab::Scenes => pack.map_or(t("scene-tab"), scenes_ui::full),
            SettingsTab::People => person.as_deref().unwrap_or(t("ppl-people")),
            SettingsTab::Model => t("board-model"),
            SettingsTab::Speech => t("speech"),
            SettingsTab::General => t("general"),
            SettingsTab::Storage => t("storage"),
            SettingsTab::Shortcuts => t("shortcuts"),
            SettingsTab::About => t("about"),
        };
        let header = div()
            .id("ipad-sheet-header")
            .flex_none()
            .h(px(HEADER_H))
            .flex()
            .items_center()
            .gap(px(4.))
            .pl(px(if sub_page || to_tabs { 14. } else { 28. }))
            .pr(px(16.))
            .border_b_1()
            .border_color(rgb(pal().line))
            .when(sub_page, |d| {
                d.child(
                    div()
                        .id("ipad-sheet-back")
                        .flex()
                        .items_center()
                        .h(px(44.))
                        .pr(px(6.))
                        .text_color(rgb(pal().accent))
                        .text_size(px(15.))
                        .cursor_pointer()
                        .hover(|d| d.opacity(0.75))
                        .child(icon("ipad/chevron-left").size(px(22.)))
                        .child(back_to)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.leave_page(window, cx);
                            this.sheet.glossary = false;
                            this.sheet.licenses = false;
                            this.scenes.ipad_pack = None;
                            this.people.open = None;
                            this.people.editing = false;
                            this.people.recorder = None;
                            this.sync_speech_probe(cx);
                            cx.notify();
                        })),
                )
                .child(div().w(px(10.)))
            })
            .when(to_tabs, |d| {
                d.child(
                    div()
                        .id("ipad-sheet-to-tabs")
                        .flex_shrink_0()
                        .max_w(gpui_kit::relative(0.4))
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .flex()
                        .items_center()
                        .h(px(44.))
                        .pr(px(6.))
                        .text_color(rgb(pal().accent))
                        .text_size(px(15.))
                        .cursor_pointer()
                        .hover(|d| d.opacity(0.75))
                        .child(div().flex_none().child(icon("ipad/chevron-left").size(px(22.))))
                        .child(div().min_w_0().overflow_hidden().text_ellipsis().child(t("settings")))
                        .on_click(cx.listener(|this, _, window, cx| {
                            // Only the view goes: what was typed stays in its fields, saved as before when the sheet
                            // is put away.
                            this.leave_page(window, cx);
                            this.sheet.listing = true;
                            this.sync_speech_probe(cx);
                            cx.notify();
                        })),
                )
                .child(div().w(px(6.)))
            })
            // A page pushed under a tab has its title in the middle, as iPadOS does, and no Done.
            // In one column a pushed page's title too sits in line, cut short rather than over the way back or Done.
            .map(|d| if sub_page && !compact { d.relative().child(div().absolute().left_0().right_0().top_0().bottom_0().flex().items_center().justify_center().text_size(px(17.)).font_weight(FontWeight::SEMIBOLD).child(title.to_string())) } else { d.child(div().map(|d| if sub_page { d.text_size(px(17.)).font_weight(FontWeight::SEMIBOLD) } else { d.text_size(px(19.)).font_weight(FontWeight::BOLD) }).when(compact, |d| d.min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis()).child(title.to_string())) })
            .child(div().flex_1())
            .when(!sub_page, |d| d.child(self.sheet_done(cx)));
        let header = self.grip(header, cx);
        let content: Vec<AnyElement> = match tab {
            _ if glossary => self.sheet_glossary(cx),
            _ if licenses => self.sheet_licenses(cx),
            SettingsTab::Model => self.sheet_model(cx),
            SettingsTab::Speech => self.sheet_speech(cx),
            SettingsTab::General => self.sheet_general(window, cx),
            SettingsTab::Storage => self.sheet_storage(cx),
            SettingsTab::Shortcuts => self.sheet_shortcuts(cx),
            SettingsTab::About => self.sheet_about(cx),
            SettingsTab::People => self.sheet_people(cx),
            SettingsTab::Scenes => self.sheet_scenes(cx),
        };
        let page = if glossary { "glossary".to_string() } else if licenses { "licenses".to_string() } else if let Some(pack) = pack { format!("scene-{}", pack.id()) } else if let Some(id) = self.people.open.clone().filter(|_| tab == SettingsTab::People) { format!("person-{id}") } else { format!("{}", tab as u8) };
        // Another tab's settings slide in a little from below and fade in, a tab at a time.
        let scroll = self.sheet.scrolls.entry(page.clone()).or_default().clone();
        self.reveal_field(&page, &scroll, window, cx);
        let body = div()
            .id(name("ipad-sheet-page", &page))
            .track_scroll(&scroll)
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(18.))
                    .pt(px(20.))
                    .px(px(if compact { COMPACT_PAD } else { PAGE_PAD }))
                    .pb(px(24.))
                    .children(content)
                    .with_spring(name("ipad-sheet-in", &page), SpringAnimation::new(motion::SETTLE).to(true).from(false), |d, v| {
                        let v = v.0.clamp(0., 1.);
                        d.opacity(v).mt(px(10. * (1. - v)))
                    }),
            );
        div().flex_1().min_w_0().flex().flex_col().child(header).child(body).into_any_element()
    }

    /// Board model: where the board is drawn, remote or on this iPad, with what each needs under it.
    fn sheet_model(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        self.probe_remote(cx);
        let p = pal();
        // Only where the model can run: on the iPad, one with memory enough for it (platform::local_models).
        let local_possible = crate::platform::local_models();
        let remote = self.form.remote || !local_possible;
        let stack_cards = cards_stack(page_w(self.sheet.width));
        let option = |id: &'static str, glyph: &str, title: &str, text: &str, on: bool| {
            div()
                .id(id)
                .relative()
                // One under the other, each its own height, the column's width; side by side, half each.
                .map(|d| if stack_cards { d.flex_none() } else { d.flex_1().min_w_0() })
                .flex()
                .flex_col()
                .gap(px(6.))
                .p(px(16.))
                .rounded(px(18.))
                .cursor_pointer()
                // A ring as a shadow, so choosing does not move what is inside; GPUI fills a shadow, so the card is
                // filled over it.
                .map(|d| if on { d.bg(accent_soft()).shadow(vec![ring(rgb(p.accent).into(), 2.)]) } else { d.bg(rgb(p.surface)).shadow(vec![ring(rgb(p.line).into(), 1.)]) })
                .child(div().absolute().top(px(14.)).right(px(14.)).child(radio(on, 22.)))
                .child(div().flex().items_center().gap(px(8.)).pr(px(28.)).text_size(px(16.)).font_weight(FontWeight::SEMIBOLD).child(icon(&format!("ipad/{glyph}")).size(px(20.))).child(title.to_string()))
                .child(div().text_size(px(13.)).line_height(gpui_kit::relative(1.45)).text_color(rgb(p.muted)).child(text.to_string()))
        };
        // Side by side while each is wide enough for its name beside its radio, else one under the other.
        let options = div()
            .flex()
            .when(stack_cards, |d| d.flex_col())
            .gap(px(12.))
            .child(option("ipad-use-remote", "cloud", t("remote"), t("ipad-remote-card"), remote).on_click(cx.listener(|this, _, window, cx| {
                if !this.require_feature(alcyo_agent::entitlement::Feature::RemoteModel, cx) {
                    return;
                }
                this.form.remote = true;
                if !this.form.saved.enabled && this.form_settings(cx).is_complete() {
                    this.save_settings(window, cx);
                }
                cx.notify();
            })))
            .child(if local_possible {
                option("ipad-use-local", "chip", t("ipad-on-this-ipad"), t("ipad-local-card"), !remote).on_click(cx.listener(|this, _, window, cx| {
                    this.form.remote = false;
                    // A model already here is used at once; otherwise one is downloaded below.
                    let here = alcyo_models::current(&this.models).and_then(|path| alcyo_models::catalog().into_iter().find(|m| path.ends_with(&m.file)));
                    match here {
                        Some(model) => this.use_model(&model, cx),
                        None if this.form.saved.enabled => this.save_settings(window, cx),
                        None => {}
                    }
                    cx.notify();
                }))
            } else {
                // Shown, but this iPad has too little memory for the model.
                option("ipad-use-local", "chip", t("ipad-on-this-ipad"), t("ipad-local-card"), false).cursor_default().opacity(0.55)
            });
        let mut out = vec![
            div().text_size(px(14.)).line_height(gpui_kit::relative(1.5)).text_color(rgb(p.muted)).child(t("ipad-model-intro")).into_any_element(),
            options.into_any_element(),
            self.board_compare_table("ipad-board-compare", cx),
        ];
        // Remote: the provider and its address, model and key, and whether it answers.
        let saved = &self.form.saved;
        let probe_key = format!("{}|{}|{}|{}", saved.base_url, saved.api, saved.model, saved.key_hint().unwrap_or_default());
        let checked: Option<AnyElement> = if !(saved.enabled && saved.is_complete()) {
            None
        } else if self.sheet.probing.as_ref() == Some(&probe_key) {
            Some(div().text_color(rgb(p.faint)).child(t("ipad-checking")).with_animation("ipad-probing", motion::pulse(), |d, v| d.opacity(v)).into_any_element())
        } else {
            match self.sheet.probe.as_ref().filter(|(k, _)| *k == probe_key) {
                Some((_, Ok(ms))) => Some(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(if theme::is_dark() { 0x30_d1_58 } else { 0x24_8a_3d }))
                        .child(icon("ipad/check").size(px(14.)))
                        .child(ta!("ipad-connected", ms = *ms as u64).to_uppercase())
                        .into_any_element(),
                ),
                Some((_, Err(error))) => Some(
                    div()
                        .id("ipad-probe-failed")
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(p.danger))
                        .child(t("ipad-not-connected").to_uppercase())
                        .tooltip({
                            let error = error.clone();
                            move |window, cx| Tooltip::new(error.clone()).build(window, cx)
                        })
                        .into_any_element(),
                ),
                None => None,
            }
        };
        let base = self.form.base_url.read(cx).value().to_string();
        let provider = preset_for(&base).map(|p| p.name.to_string());
        let mut providers: Vec<(String, String)> = REMOTE_PRESETS.iter().map(|p| (p.name.to_string(), p.name.to_string())).collect();
        providers.push((String::new(), t("ipad-other-provider").to_string()));
        let provider_row = row().child(key(t("ipad-provider"), 96.)).child(menu_row(
            "ipad-provider-menu",
            self.sheet.menu == Some("ipad-provider-menu"),
            provider.clone().unwrap_or_else(|| t("ipad-other-provider").to_string()),
            providers,
            None,
            provider.unwrap_or_default(),
            |this, choice, window, cx| {
                this.sheet.test = None;
                this.choose_remote_preset(REMOTE_PRESETS.iter().find(|p| p.name == choice), window, cx);
            },
            cx,
        ));
        // The field's own inset taken back, so its text lines up with the values above and below it.
        let field = |input: &Entity<InputState>| div().flex_1().min_w_0().ml(px(-10.)).font_family(theme::MONO).text_size(px(13.5)).text_color(rgb(p.muted)).child(crate::scribble::field(input, Input::new(input).appearance(false)));
        let key_empty = self.form.key.read(cx).value().is_empty();
        let hint = self.form.saved.key_hint().map(|hint| hint.replace('…', "••••••••••••••••"));
        let kept = if alcyo_agent::settings::Settings::secrets_in_file() { t("ipad-key-file") } else { t("ipad-keychain") };
        let key_row = row()
            .child(key(t("api-key"), 96.))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .font_family(theme::MONO)
                    .text_size(px(13.5))
                    .text_color(rgb(p.muted))
                    // The saved key's ends in place of the empty field, until it is tapped or written on to type a new one.
                    .map(|d| match hint.filter(|_| key_empty && !self.sheet.typing_key) {
                        Some(hint) => {
                            let this = cx.entity().downgrade();
                            let hint_el = div().id("ipad-key-hint").w_full().cursor_text().child(hint).on_click(cx.listener(|this, _, window, cx| {
                                this.sheet.typing_key = true;
                                this.form.key.update(cx, |s, cx| s.focus(window, cx));
                                cx.notify();
                            }));
                            d.child(crate::scribble::label(&self.form.key, hint_el, move |window, cx| {
                                let _ = this.update(cx, |this, cx| {
                                    this.sheet.typing_key = true;
                                    this.form.key.update(cx, |s, cx| s.focus(window, cx));
                                    cx.notify();
                                });
                            }))
                        }
                        None => d.child(crate::scribble::field(&self.form.key, Input::new(&self.form.key).appearance(false))),
                    }),
            )
            .when(self.form.saved.key_hint().is_some(), |d| d.child(div().flex_none().flex().items_center().gap(px(4.)).font_family(theme::MONO).text_size(px(11.)).text_color(rgb(p.faint)).child(icon("ipad/lock").size(px(12.))).child(kept)))
            // A long press to paste is hard to reach in these fields: the clipboard goes in at a tap, and is kept at once.
            .child(pill_button("ipad-paste-key", t("ipad-paste"), false, None).on_click(cx.listener(|this, _, window, cx| {
                let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) else { return };
                // A key has no spaces: any copied with it, or a line break, are not part of it.
                let key: String = text.split_whitespace().collect();
                if key.is_empty() {
                    return;
                }
                this.sheet.test = None;
                this.sheet.typing_key = true;
                this.form.key.update(cx, |s, cx| s.set_value(key, window, cx));
                this.keep_typed_key(cx);
                cx.notify();
            })));
        let endpoint_row = row().child(key(t("ipad-endpoint"), 96.)).child(field(&self.form.base_url)).child(pill_button("ipad-paste-endpoint", t("ipad-paste"), false, None).on_click(cx.listener(|this, _, window, cx| {
            let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) else { return };
            let address = text.trim();
            if address.is_empty() {
                return;
            }
            this.sheet.test = None;
            this.form.base_url.update(cx, |s, cx| s.set_value(address.to_string(), window, cx));
            cx.notify();
        })));
        // The model as typed, or picked from what the service lists; with nothing listed, the menu says why.
        let model_row = {
            let typed = self.form.model.read(cx).value().trim().to_string();
            // With nothing listed, the menu holds one muted line saying why, which is not a model to pick.
            let offered: Vec<(String, String)> = self.form.models.models.iter().map(|id| (id.clone(), id.clone())).collect();
            let note = offered.is_empty().then(|| self.form.models.empty_note());
            let open = self.sheet.menu == Some("ipad-model-menu");
            self.models_menu_shown(open, cx);
            div()
                .flex()
                .flex_col()
                .child(
                    row().child(key(t("model"), 96.)).child(field(&self.form.model)).child(div().flex_none().w(px(40.)).flex().child(menu_row(
                        "ipad-model-menu",
                        open,
                        String::new(),
                        offered,
                        note,
                        typed,
                        |this, id: String, window, cx| {
                            this.sheet.test = None;
                            this.form.model.update(cx, |s, cx| s.set_value(id, window, cx));
                        },
                        cx,
                    ))),
                )
                .when_some(self.model_list_hint(), |d, hint| d.child(div().pb(px(8.)).text_size(px(12.)).text_color(rgb(p.faint)).child(hint)))
        };
        // The keychain would not read or keep the key: said here rather than the key seeming to vanish.
        let keychain_problem = alcyo_agent::settings::Settings::secrets_problem().filter(|_| self.form.saved.api_key.is_empty() || alcyo_agent::settings::Settings::secrets_in_file());
        // Only what the chosen way needs: a remote model's provider and key, or the models on this iPad and what
        // their graphics compiled.
        if remote {
            self.watch_models(cx);
            out.push(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .child(label(t("remote"), checked.map(|c| div().text_size(px(11.)).child(c).into_any_element())))
                    .child(group(vec![
                        provider_row.into_any_element(),
                        endpoint_row.into_any_element(),
                        model_row.into_any_element(),
                        key_row.into_any_element(),
                        self.remote_test_row(cx).into_any_element(),
                    ]))
                    .into_any_element(),
            );
            if let Some(note) = self.form.note.clone().filter(|_| self.sheet.probing.is_none()) {
                out.push(div().px(px(4.)).mt(px(-8.)).text_size(px(12.5)).text_color(rgb(p.faint)).child(note).into_any_element());
            }
            if let Some(problem) = keychain_problem {
                out.push(div().px(px(4.)).mt(px(-8.)).text_size(px(12.5)).text_color(rgb(p.danger)).child(ta!("ipad-keychain-problem", error = problem)).into_any_element());
            }
            return out;
        }
        // On this iPad: the models that fit it, each to download or to use.
        let free = {
            let mut at = self.models.clone();
            while !at.exists() && at.pop() {}
            alcyo_models::free_space(&at).ok()
        };
        let current = alcyo_models::current(&self.models);
        let using_remote = self.form.saved.enabled && self.form.saved.is_complete();
        let recommended = alcyo_models::recommended();
        let busy = self.download.as_ref().map(|d| (d.id, d.progress.as_ref().map_or(0.0, |p| p.done as f32 / p.total.max(1) as f32)));
        let stacked = self.sheet.stacks_rows();
        let models = alcyo_models::catalog().into_iter().enumerate().map(|(i, model)| {
            let installed = alcyo_models::installed(&model, &self.models);
            let active = !using_remote && current.as_ref().is_some_and(|path| path.ends_with(&model.file));
            let what = match model.id {
                "qwen3-4b-2507" => t("ipad-model-draws"),
                "qwen3.5-4b" => t("ipad-model-reads"),
                _ => t("ipad-model-other"),
            };
            let downloading = busy.filter(|(id, _)| *id == model.id).map(|(_, f)| f);
            let (fetch, choose) = (model.clone(), model.clone());
            let right: AnyElement = match () {
                _ if downloading.is_some() => {
                    let fraction = downloading.unwrap_or(0.0);
                    div()
                        .flex_none()
                        .flex()
                        .items_center()
                        .gap(px(12.))
                        .child(div().w(px(110.)).h(px(4.)).rounded(px(2.)).bg(rgb(p.track)).overflow_hidden().child(div().h_full().rounded(px(2.)).bg(rgb(p.accent)).with_spring(name("ipad-download", model.id), SpringAnimation::new(motion::GLIDE).to(fraction), |d, f| d.w(px(110. * f.clamp(0., 1.))))))
                        .child(div().w(px(36.)).font_family(theme::MONO).text_size(px(11.)).text_color(rgb(p.faint)).child(format!("{} %", (fraction * 100.0).round() as u32)))
                        .into_any_element()
                }
                // In use only once it came up: one that did not start says so, with Retry and the way to its file.
                _ if active && self.status == ModelStatus::Failed => div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(div().text_size(px(13.5)).text_color(rgb(p.danger)).child(t("model-did-not-start-short")))
                    .child(pill_button(name("ipad-retry-model", i), t("vp-retry"), true, None).on_click(cx.listener(|this, _, _, cx| this.start_model_again(cx))))
                    .child(pill_button(name("ipad-model-storage", i), t("storage"), false, None).on_click(cx.listener(|this, _, _, cx| {
                        this.settings_tab = SettingsTab::Storage;
                        cx.notify();
                    })))
                    .into_any_element(),
                _ if active => div().flex_none().flex().items_center().gap(px(6.)).text_size(px(13.5)).text_color(rgb(p.accent)).child(icon("ipad/check").size(px(16.))).child(t("in-use")).into_any_element(),
                _ if installed => pill_button(name("ipad-use-model", i), t("use"), false, None).on_click(cx.listener(move |this, _, _, cx| this.use_model(&choose, cx))).into_any_element(),
                _ if busy.is_some() => div().into_any_element(),
                _ => pill_button(name("ipad-get-model", i), if self.download_failed.as_deref() == Some(model.id) { t("vp-retry") } else { t("download") }, true, Some("download")).on_click(cx.listener(move |this, _, _, cx| this.start_download(fetch.clone(), cx))).into_any_element(),
            };
            stack_if(row().min_h(px(62.)), stacked)
                .child(
                    div()
                        .map(|d| words_beside(d, stacked))
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.))
                                .font_weight(FontWeight::MEDIUM)
                                .child(model.label)
                                .when(model.id == recommended, |d| d.child(div().px(px(7.)).py(px(2.)).rounded(px(6.)).bg(accent_soft()).text_color(rgb(p.accent)).text_size(px(11.)).font_weight(FontWeight::SEMIBOLD).child(t("recommended-2")))),
                        )
                        .child(div().text_size(px(12.5)).text_color(rgb(p.faint)).child(format!("{} · {what}", gigabytes(model.size)))),
                )
                .child(right)
                .into_any_element()
        });
        out.push(
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(label(t("ipad-on-this-ipad"), free.map(|free| div().child(ta!("ipad-free", size = gigabytes(free)).to_uppercase()).into_any_element())))
                .child(group(models.collect()))
                .child(div().px(px(4.)).child(self.model_facts("model-facts-ipad-board", super::model_facts::board_facts(), cx)))
                .into_any_element(),
        );
        // Hardware acceleration selector with pre-flight probe on desktop builds.
        if !cfg!(target_os = "ios") {
            use alcyo_agent::accel_probe::AccelMode;
            let saved_mode = AccelMode::from_str_lossy(&self.form.saved.gpu_accel);
            let probing_target = self.form.accel_probe.job.as_ref().map(|j| j.target);
            let probe_error = self.form.accel_probe.error.clone();
            let has_local_model = current.is_some() && self.binaries.join(alcyo_agent::LLAMA_SERVER).is_file();
            let mode_buttons = div().flex().flex_wrap().gap(px(6.)).children(AccelMode::desktop_modes().iter().copied().map(|mode| {
                let on = mode == saved_mode;
                pill_button(name("sheet-accel-mode", mode.as_str()), super::accel_mode_label(mode), on, None).on_click(cx.listener(move |this, _, _, cx| {
                    this.select_accel_mode(mode, cx);
                }))
            }));
            let mut accel_rows = vec![
                stack_if(row().min_h(px(58.)), stacked)
                    .child(
                        div()
                            .map(|d| words_beside(d, stacked))
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(div().font_weight(FontWeight::MEDIUM).child(t("accel-title")))
                            .child(div().text_size(px(12.5)).text_color(rgb(p.faint)).child(t("accel-hint"))),
                    )
                    .child(mode_buttons)
                    .into_any_element(),
            ];
            if let Some(target) = probing_target {
                accel_rows.push(
                    row()
                        .min_h(px(46.))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .items_center()
                                .gap(px(8.))
                                .text_size(px(13.))
                                .text_color(rgb(p.muted))
                                .child(Spinner::new().xsmall())
                                .child(ta!("accel-probing", mode = super::accel_mode_label(target))),
                        )
                        .child(pill_button("sheet-accel-cancel", t("accel-cancel"), false, None).on_click(cx.listener(|this, _, _, cx| this.cancel_accel_probe(cx))))
                        .into_any_element(),
                );
            } else if let Some(err) = probe_error {
                let color = if err == t("accel-no-model-note") { p.muted } else { p.danger };
                accel_rows.push(row().min_h(px(42.)).child(div().flex_1().text_size(px(12.5)).text_color(rgb(color)).child(err)).into_any_element());
            } else if !has_local_model {
                accel_rows.push(row().min_h(px(42.)).child(div().flex_1().text_size(px(12.5)).text_color(rgb(p.faint)).child(t("accel-no-model-note"))).into_any_element());
            }
            out.push(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .child(label(t("accel-title"), None))
                    .child(group(accel_rows))
                    .into_any_element(),
            );
        }
        // What the graphics compiled, model by model as found on disk, each to clear by itself.
        let entries = self.compile_cache_view();
        let rows: Vec<AnyElement> = if entries.is_empty() {
            vec![row().min_h(px(52.)).child(div().flex_1().text_size(px(13.5)).text_color(rgb(p.faint)).child(t("compile-cache-empty"))).into_any_element()]
        } else {
            entries
                .into_iter()
                .enumerate()
                .map(|(i, (entry, title, used))| {
                    let kind = entry.kind.clone();
                    let right: AnyElement = if used {
                        div().flex_none().text_size(px(13.5)).text_color(rgb(p.faint)).child(t("compile-cache-in-use")).into_any_element()
                    } else {
                        pill_button(name("ipad-clear-cache", i), t("compile-cache-clear"), false, None).on_click(cx.listener(move |this, _, _, cx| this.clear_compile_cache(kind.clone(), cx))).into_any_element()
                    };
                    row()
                        .min_h(px(58.))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap(px(2.))
                                .child(div().font_weight(FontWeight::MEDIUM).overflow_hidden().text_ellipsis().whitespace_nowrap().child(title))
                                .child(div().text_size(px(12.5)).text_color(rgb(p.faint)).child(Self::compile_cache_detail(&entry))),
                        )
                        .child(right)
                        .into_any_element()
                })
                .collect()
        };
        out.push(
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(label(t("compile-cache"), None))
                .child(group(rows))
                .child(div().px(px(4.)).text_size(px(12.5)).line_height(gpui_kit::relative(1.4)).text_color(rgb(p.faint)).child(t("compile-cache-hint")))
                .into_any_element(),
        );
        if let Some(note) = self.form.note.clone().filter(|_| self.sheet.probing.is_none()) {
            out.push(div().px(px(4.)).mt(px(-8.)).text_size(px(12.5)).text_color(rgb(p.faint)).child(note).into_any_element());
        }
        out
    }

    /// Speech: what hears it, in which language, through which microphone, and what is kept.
    fn sheet_speech(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let p = pal();
        let apple = self.speech_helper.is_some() || cfg!(target_os = "ios");
        let system = apple && self.form.saved.system_speech;
        let choice = |id: &'static str, title: &str, hint: &str, on: bool, enabled: bool| {
            row()
                .id(id)
                .min_h(px(64.))
                .when(enabled, |d| d.cursor_pointer().hover(|d| d.bg(fill(0.45))))
                .when(!enabled, |d| d.opacity(0.4))
                .child(radio(on, 24.))
                .child(titled(title, Some(hint.to_string())))
        };
        let recognizers = group(vec![
            choice("ipad-speech-apple", t("ipad-apple-speech"), t("ipad-apple-speech-hint"), system, apple).when(apple, |d| d.on_click(cx.listener(|this, _, _, cx| this.choose_speech(true, None, cx)))).into_any_element(),
            choice("ipad-speech-models", t("ipad-alcyo-speech"), t("ipad-alcyo-speech-hint"), !system, true).on_click(cx.listener(|this, _, _, cx| this.choose_speech(false, None, cx))).into_any_element(),
        ]);
        // Where the sound comes from (round D1): the iPad's own sound shown before iPadOS 27 too, greyed, saying why.
        let listen = Listen::from_setting(&self.form.saved.listen);
        let sources = group(
            Listen::available()
                .iter()
                .map(|&choice_of| {
                    let usable = choice_of.usable();
                    let id = match choice_of {
                        Listen::Microphone => "ipad-listen-microphone",
                        Listen::Computer => "ipad-listen-device",
                        Listen::Both => "ipad-listen-both",
                    };
                    let hint = if usable { listen_hint(choice_of) } else { t("ipad-needs-ipados-27") };
                    choice(id, listen_name(choice_of), hint, listen == choice_of, usable)
                        .when(usable, |d| d.on_click(cx.listener(move |this, _, _, cx| this.choose_listening(move |s| s.listen = choice_of.setting().into(), cx))))
                        .into_any_element()
                })
                .collect(),
        );
        let sources_note = if alcyo_audio::device_sound() { t("ipad-device-sound-note") } else { t("ipad-device-sound-needs-27") };
        let language = self.form.saved.speech_language.clone();
        let languages = speech_languages(system);
        let shown = languages.iter().find(|(code, _)| *code == language).map_or_else(|| language.clone(), |(_, said)| said.clone());
        let listening = self.pipeline.listening();
        let active = listening || self.speech_probe.is_some();
        let level = if listening { self.level } else { self.speech_probe_level };
        // The microphone's level, live on Settings › Speech or while listening.
        let meter = div().flex_none().flex().items_center().gap(px(2.5)).h(px(16.)).children([5.0_f32, 10., 15., 8., 11.].into_iter().enumerate().map(|(i, tall)| {
            let h = if active { (3.0 + tall * (0.25 + 0.75 * level) * (0.7 + 0.3 * ((i as f32) * 1.9 + level * 6.0).sin().abs())).min(16.) } else { tall };
            div().w(px(3.)).h(px(h)).rounded(px(2.)).bg(rgb(p.recording)).when(!active, |d| d.opacity(0.45))
        }));
        let devices = group(vec![
            row()
                .child(key(t("recognition-language"), 120.))
                .child(menu_row("ipad-speech-language", self.sheet.menu == Some("ipad-speech-language"), shown, languages, None, language, |this, code: String, _, cx| this.choose_speech(this.form.saved.system_speech, Some(&code), cx), cx))
                .into_any_element(),
            row().child(key(t("microphone-2"), 120.)).child(div().flex_1().text_color(rgb(p.muted)).child(t("ipad-microphone-name"))).child(meter).into_any_element(),
        ]);
        let glossary = self.glossary();
        let names: Vec<String> = glossary.terms.iter().take(3).map(|term| term.text.clone()).collect();
        let glossary_hint = if names.is_empty() { t("ipad-glossary-hint").to_string() } else { ta!("ipad-glossary-hint-names", names = format!("{}{}", names.join(", "), if glossary.terms.len() > 3 { "…" } else { "" })) };
        let count = glossary.terms.len();
        let speakers_here = self.packs.usable(alcyo_models::voice::Pack::Spk);
        let spk_state = self.packs.state(alcyo_models::voice::Pack::Spk);
        let spk_coming = if speakers_here { None } else { self.pack_progress(alcyo_models::voice::Pack::Spk, "ipad-diarize-spk", cx) };
        let speakers = titled(t("tell-speakers-apart-by-voice"), (!speakers_here).then(|| if spk_coming.is_some() { t("vp-spk-coming") } else { t("vp-needs-spk") }.to_string()));
        // Without its pack the switch is grey, and the pack is offered beside it, or how far it has got: under its
        // words where the row is narrow, the switch staying at its end.
        let spk_get = (!speakers_here && !spk_state.under_way()).then(|| pill_button("ipad-diarize-get", &ta!("vp-download-size", size = voice_packs::mb(alcyo_models::voice::Pack::Spk.size())), true, Some("download")).on_click(cx.listener(|this, _, _, cx| this.packs_download(&[alcyo_models::voice::Pack::Spk], cx))).into_any_element());
        let spk_aside: Vec<AnyElement> = spk_coming.into_iter().chain(spk_get).collect();
        let speakers_row = if self.sheet.stacks_rows() {
            row().child(speakers.when(!spk_aside.is_empty(), |d| d.child(div().flex().flex_wrap().items_center().gap(px(8.)).pt(px(6.)).children(spk_aside))))
        } else {
            row().child(speakers).children(spk_aside)
        };
        let keep = group(vec![
            speakers_row
                .child(switch("ipad-diarize", self.form.saved.diarize && speakers_here).id("ipad-diarize-switch").when(!speakers_here, |d| d.opacity(0.4)).when(speakers_here, |d| d.cursor_pointer()).on_click(cx.listener(move |this, _, _, cx| {
                    if !speakers_here {
                        return;
                    }
                    this.form.saved.diarize = !this.form.saved.diarize;
                    if let Err(e) = this.form.saved.save() {
                        this.form.note = Some(format!("{e:#}"));
                    }
                    cx.notify();
                })))
                .into_any_element(),
            row()
                .min_h(px(64.))
                .child(titled(t("ipad-keep-sound"), Some(t("ipad-keep-sound-hint").into())))
                .child(switch("ipad-keep-audio", self.form.saved.keep_audio).id("ipad-keep-audio-switch").cursor_pointer().on_click(cx.listener(|this, _, _, cx| {
                    let on = !this.form.saved.keep_audio;
                    this.set_keep_audio(on, cx);
                })))
                .into_any_element(),
            row()
                .id("ipad-glossary-row")
                .cursor_pointer()
                .child(titled(t("ipad-glossary"), Some(glossary_hint)))
                .when(count > 0, |d| d.child(div().font_family(theme::MONO).text_size(px(11.)).text_color(rgb(p.faint)).child(count.to_string())))
                .child(chevron("chevron-right"))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.sheet.glossary = true;
                    cx.notify();
                }))
                .into_any_element(),
        ]);
        let packs = self.sheet_packs(cx);
        let mut out = vec![
            div().flex().flex_col().gap(px(8.)).child(label(t("ipad-recognize-with"), None)).child(recognizers).into_any_element(),
            self.speech_compare_table("ipad-speech-compare", cx),
        ];
        out.extend(packs);
        out.extend([
            div().flex().flex_col().gap(px(8.)).child(label(t("sound-from"), None)).child(sources).into_any_element(),
            div().mt(px(-8.)).px(px(4.)).text_size(px(12.5)).line_height(gpui_kit::relative(1.45)).text_color(rgb(p.muted)).child(sources_note).into_any_element(),
            devices.into_any_element(),
            div().mt(px(-8.)).px(px(4.)).text_size(px(12.5)).line_height(gpui_kit::relative(1.45)).text_color(rgb(p.muted)).child(t("ipad-speech-note")).into_any_element(),
            keep.into_any_element(),
        ]);
        out
    }

    /// General: the look and the language, what happens while listening, and the Pencil.
    fn sheet_general(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        // The board's hand, as the desktop's General page shows it, written out again when the hand changes.
        let (sample, sample_w, sample_h, sample_started) = self.hand_sample();
        let look = self.form.saved.appearance.clone();
        // Where the row has no room for the look's name beside its control, the control goes under the name, the
        // row's width, its three parts still a finger wide.
        let room = row_room(self.sheet.width);
        let look_stacked = look_stacks(room);
        let appearance = segmented(
            "ipad-appearance",
            if look_stacked { room } else { LOOK_W },
            [("auto", t("system")), ("light", t("light")), ("dark", t("dark"))]
                .into_iter()
                .map(|(id, text)| (text.to_string(), look == id, Box::new(move |this: &mut Workbench, _: &mut Window, cx: &mut Context<Workbench>| this.choose_appearance(id, cx)) as Box<dyn Fn(&mut Workbench, &mut Window, &mut Context<Workbench>)>))
                .collect(),
            cx,
        );
        let language = self.form.saved.interface_language.clone();
        let chosen = if language == "zh" { "zh-Hans".to_string() } else { language };
        let languages: Vec<(String, String)> = std::iter::once(("auto", t("system"))).chain(crate::i18n::LANGUAGES.iter().copied()).map(|(code, said)| (code.to_string(), said.to_string())).collect();
        let shown = languages.iter().find(|(code, _)| *code == chosen).map_or_else(|| t("system").to_string(), |(_, said)| said.clone());
        let saved = &self.form.saved;
        let setting = |id: &'static str, title: &str, hint: &str, on: bool, flip: fn(&mut Workbench, &mut Context<Workbench>), cx: &mut Context<Workbench>| {
            row().min_h(px(64.)).child(titled(title, Some(hint.to_string()))).child(switch(id, on).id(name(id, "switch")).cursor_pointer().on_click(cx.listener(move |this, _, _, cx| flip(this, cx))))
        };
        fn saving(this: &mut Workbench, cx: &mut Context<Workbench>) {
            if let Err(e) = this.form.saved.save() {
                this.form.note = Some(format!("{e:#}"));
            }
            cx.notify();
        }
        let look_group = group(vec![
            if look_stacked {
                div().flex().flex_col().gap(px(10.)).px(px(16.)).py(px(12.)).text_size(px(15.)).child(div().text_color(rgb(pal().text)).child(t("appearance"))).child(appearance).into_any_element()
            } else {
                row().min_h(px(58.)).child(key(t("appearance"), LOOK_KEY_W)).child(div().flex_1()).child(appearance).into_any_element()
            },
            row()
                .child(key(t("language"), 150.))
                .child(menu_row("ipad-interface-language", self.sheet.menu == Some("ipad-interface-language"), shown, languages, None, chosen, |this, code: String, window, cx| this.choose_language(&code, window, cx), cx))
                .into_any_element(),
        ]);
        let listening = group(vec![
            setting("ipad-fade-tools", t("ipad-fade-tools"), t("ipad-fade-tools-hint"), saved.fade_tools, |this, cx| {
                this.form.saved.fade_tools = !this.form.saved.fade_tools;
                saving(this, cx);
            }, cx)
            .into_any_element(),
            setting("ipad-reduce-motion", t("reduce-motion"), t("ipad-reduce-motion-hint"), saved.reduce_motion, |this, cx| {
                let on = !this.form.saved.reduce_motion;
                this.set_reduce_motion(on, cx);
            }, cx)
            .into_any_element(),
            setting("ipad-keep-screen-on", t("ipad-keep-screen-on"), t("ipad-keep-screen-on-hint"), saved.keep_screen_on, |this, cx| {
                this.form.saved.keep_screen_on = !this.form.saved.keep_screen_on;
                saving(this, cx);
            }, cx)
            .into_any_element(),
            setting("ipad-map-auto-hide", t("ipad-map-auto-hide"), t("ipad-map-auto-hide-hint"), self.ipad_map_auto_hide(), |this, cx| {
                let on = !this.ipad_map_auto_hide();
                this.ipad_set_map_auto_hide(on);
                saving(this, cx);
            }, cx)
            .into_any_element(),
        ]);
        let menu_out = self.sheet.menu;
        let pencil_menu = |id: &'static str, chosen: String, set: fn(&mut Workbench, String, &mut Window, &mut Context<Workbench>), cx: &mut Context<Workbench>| {
            let actions = pencil_actions();
            let shown = actions.iter().find(|(a, _)| *a == chosen).map(|(_, said)| said.clone()).unwrap_or_default();
            menu_row(id, menu_out == Some(id), shown, actions, None, chosen, set, cx)
        };
        let pencil = group(vec![
            setting("ipad-pencil-only", t("ipad-pencil-only"), t("ipad-pencil-only-hint"), saved.pencil_only, |this, cx| {
                this.form.saved.pencil_only = !this.form.saved.pencil_only;
                saving(this, cx);
            }, cx)
            .into_any_element(),
            row()
                .child(key(t("ipad-double-tap"), 190.))
                .child(pencil_menu("ipad-double-tap-menu", saved.pencil_double_tap.clone(), |this, action, _, cx| {
                    this.form.saved.pencil_double_tap = action;
                    saving(this, cx);
                }, cx))
                .into_any_element(),
            row()
                .child(key(t("ipad-squeeze"), 190.))
                .child(pencil_menu("ipad-squeeze-menu", saved.pencil_squeeze.clone(), |this, action, _, cx| {
                    this.form.saved.pencil_squeeze = action;
                    saving(this, cx);
                }, cx))
                .into_any_element(),
        ]);
        // How the board is written, together and near the top: white paper or colours, the sample, written as chosen,
        // then the hands, each choice a whole row to tap, the chosen one checked.
        let hand_choice = |checked: bool, id: &'static str, title: &str, choose: fn(&mut Workbench, &mut Context<Workbench>), cx: &mut Context<Workbench>| {
            row()
                .id(name(id, "row"))
                .min_h(px(52.))
                .cursor_pointer()
                .child(div().flex_1().min_w_0().text_color(rgb(pal().text)).child(title.to_string()))
                .child(radio(checked, 22.))
                .on_click(cx.listener(move |this, _, _, cx| choose(this, cx)))
        };
        let hint = |text: &str| div().px(px(4.)).text_size(px(12.5)).line_height(gpui_kit::relative(1.45)).text_color(rgb(pal().faint)).child(text.to_string());
        let hand = div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(label(t("board-look"), None))
            .child(group(vec![
                hand_choice(saved.board_mono, "ipad-board-look-mono", t("board-look-mono"), |this, cx| this.choose_mono(true, cx), cx).into_any_element(),
                hand_choice(!saved.board_mono, "ipad-board-look-colour", t("board-look-colour"), |this, cx| this.choose_mono(false, cx), cx).into_any_element(),
            ]))
            .child(hint(t("board-look-hint")))
            // Live preview strip in the interface's language using the fixed built-in handwriting fonts.
            .child(group(vec![div().px(px(16.)).py(px(12.)).bg(rgb(crate::theme::board().paper)).child(crate::splash::written(sample, sample_w, sample_h, sample_started, super::HAND_SAMPLE_WRITING, window)).into_any_element()]));
        let (search_said, search_failed) = self.search_status().unwrap_or_else(|| (t("ipad-search-off").to_string(), false));
        vec![
            look_group.into_any_element(),
            // Right under the look of the app, where it is found first.
            hand.into_any_element(),
            listening.into_any_element(),
            // The floating board: whether leaving the app while listening floats it, and Slide Over, which keeps the
            // whole app in sight over another, as the other way.
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(label(t("ipad-float-board"), None))
                .child(group(vec![setting("ipad-float-on-leave", t("ipad-float-on-leave"), t("ipad-float-on-leave-hint"), saved.float_on_leave, |this, cx| {
                    this.form.saved.float_on_leave = !this.form.saved.float_on_leave;
                    saving(this, cx);
                }, cx)
                .into_any_element()]))
                .child(div().px(px(4.)).text_size(px(12.5)).line_height(gpui_kit::relative(1.45)).text_color(rgb(pal().faint)).child(t("ipad-float-slide-over")))
                .into_any_element(),
            div().flex().flex_col().gap(px(8.)).child(label(t("ipad-pencil-touch"), None)).child(pencil).into_any_element(),
            // Search: by meaning, with its model running inside the app, or by the words themselves when it is off or
            // cannot run; the line under it says which, and why.
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(label(t("search"), None))
                .child(group(vec![setting("ipad-search-meaning", t("ipad-search-by-meaning"), t("ipad-search-by-meaning-hint"), saved.meeting_search, |this, cx| {
                    let on = !this.form.saved.meeting_search;
                    this.set_meeting_search(on, cx);
                }, cx)
                .into_any_element()]))
                .child(div().px(px(4.)).text_size(px(12.5)).line_height(gpui_kit::relative(1.45)).text_color(rgb(if search_failed { pal().danger } else { pal().faint })).child(search_said))
                .into_any_element(),
        ]
    }

    /// Shortcuts, for a keyboard attached to the iPad: each group's in a list, a tap to set one's keys.
    fn sheet_shortcuts(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let p = pal();
        let mut out = vec![div().text_size(px(14.)).line_height(gpui_kit::relative(1.5)).text_color(rgb(p.muted)).child(t("click-a-shortcut-then-press")).into_any_element()];
        for group_of in [Group::Meeting, Group::Board, Group::App] {
            let rows = ACTIONS
                .iter()
                .enumerate()
                .filter(|(_, a)| a.2 == group_of)
                .map(|(i, (action, ..))| {
                    let action = *action;
                    let waiting = self.recording_keys == Some(action);
                    let shown = if waiting { t("press-keys").to_string() } else { self.keys.label(action).unwrap_or_else(|| t("none-2").to_string()) };
                    let note = self.keys_note.clone().filter(|_| waiting);
                    row()
                        .child(titled(action.name(), note))
                        .when(self.keys.changed(action) && !waiting, |d| {
                            d.child(pill_button(name("ipad-shortcut-reset", i), t("reset"), false, None).on_click(cx.listener(move |this, _, _, cx| {
                                this.keys.reset(action);
                                this.save_shortcuts();
                                cx.notify();
                            })))
                        })
                        .child(
                            div()
                                .id(name("ipad-shortcut", i))
                                .flex_none()
                                .min_w(px(96.))
                                .h(px(30.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .px(px(10.))
                                .rounded(px(8.))
                                .font_family(theme::MONO)
                                .text_size(px(12.))
                                .cursor_pointer()
                                .map(|d| if waiting { d.bg(rgb(p.accent)).text_color(rgb(on_accent())) } else { d.bg(fill(1.)).text_color(rgb(p.muted)) })
                                .child(shown)
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.recording_keys = Some(action);
                                    this.keys_note = None;
                                    // The keys go to the board's handler, which takes them while a shortcut waits.
                                    window.focus(&this.focus, cx);
                                    cx.notify();
                                })),
                        )
                        .into_any_element()
                })
                .collect();
            out.push(div().flex().flex_col().gap(px(8.)).child(label(group_of.name(), None)).child(group(rows)).into_any_element());
        }
        if !self.keys.custom().is_empty() {
            out.push(
                div()
                    .flex()
                    .child(pill_button("ipad-shortcuts-reset-all", t("reset-all-shortcuts"), false, None).on_click(cx.listener(|this, _, _, cx| {
                        this.keys.reset_all();
                        this.recording_keys = None;
                        this.keys_note = None;
                        this.save_shortcuts();
                        cx.notify();
                    })))
                    .into_any_element(),
            );
        }
        out
    }

    /// The glossary's own page over Speech, in the sheet's grouped rows: the fields that add a name (or change
    /// the one tapped) at the top, then the names, each to tap to change or to delete; or all of it as text, for
    /// pasting many at once. Import and export, which go through Files and the share sheet, at the head.
    fn sheet_glossary(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let p = pal();
        let glossary = self.glossary();
        let as_text = self.form.glossary_as_text;
        let editing = self.form.glossary_editing;
        type Pick = Box<dyn Fn(&mut Workbench, &mut Window, &mut Context<Workbench>)>;
        let view = segmented(
            "ipad-glossary-view",
            170.,
            vec![
                (t("list").to_string(), !as_text, Box::new(|this: &mut Workbench, _: &mut Window, cx: &mut Context<Workbench>| {
                    this.form.glossary_as_text = false;
                    cx.notify();
                }) as Pick),
                (t("text").to_string(), as_text, Box::new(|this: &mut Workbench, window: &mut Window, cx: &mut Context<Workbench>| {
                    this.cancel_glossary_edit(window, cx);
                    this.form.glossary_as_text = true;
                    cx.notify();
                }) as Pick),
            ],
            cx,
        );
        let head = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(view)
            .child(div().flex_1())
            .child(pill_button("ipad-glossary-import", t("import"), false, Some("import")).on_click(cx.listener(|this, _, window, cx| this.import_glossary(window, cx))))
            .child(
                pill_button("ipad-glossary-export", t("export"), false, Some("export"))
                    .when(glossary.is_empty(), |d| d.opacity(0.4).cursor_default())
                    .when(!glossary.is_empty(), |d| d.on_click(cx.listener(|this, _, window, cx| this.export_glossary(window, cx)))),
            );
        let mut out = vec![
            div().text_size(px(14.)).line_height(gpui_kit::relative(1.5)).text_color(rgb(p.muted)).child(t("names-as-they-should-be-2")).into_any_element(),
            head.into_any_element(),
        ];
        if let Some(note) = self.form.glossary_note.clone() {
            out.push(div().mt(px(-8.)).px(px(4.)).text_size(px(12.5)).text_color(rgb(p.faint)).child(note).into_any_element());
        }
        if as_text {
            out.push(
                group(vec![div().h(px(280.)).p(px(12.)).text_size(px(14.)).child(crate::scribble::area(&self.form.glossary, Textarea::new(&self.form.glossary))).into_any_element()]).into_any_element(),
            );
            out.push(div().mt(px(-8.)).px(px(4.)).text_size(px(12.5)).line_height(gpui_kit::relative(1.45)).text_color(rgb(p.faint)).child(t("one-name-a-line-ways")).into_any_element());
            return out;
        }
        // Adding, or changing the name tapped below.
        let field = |input: &Entity<InputState>| div().flex_1().min_w_0().ml(px(-10.)).text_size(px(15.)).child(crate::scribble::field(input, Input::new(input).appearance(false)));
        let submit = pill_button("ipad-glossary-submit", if editing.is_some() { t("save") } else { t("add") }, true, editing.is_none().then_some("plus"))
            .on_click(cx.listener(|this, _, window, cx| this.submit_glossary_term(window, cx)));
        let actions = row()
            .min_h(px(54.))
            .justify_end()
            .when(editing.is_some(), |d| d.child(pill_button("ipad-glossary-cancel", t("cancel"), false, None).on_click(cx.listener(|this, _, window, cx| this.cancel_glossary_edit(window, cx)))))
            .child(submit);
        out.push(
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(label(if editing.is_some() { t("ipad-glossary-change") } else { t("ipad-glossary-add") }, None))
                .child(group(vec![
                    row().child(key(t("ipad-glossary-name"), 120.)).child(field(&self.form.glossary_name)).into_any_element(),
                    row().child(key(t("ipad-glossary-heard"), 120.)).child(field(&self.form.glossary_heard)).into_any_element(),
                    actions.into_any_element(),
                ]))
                .into_any_element(),
        );
        // The names: a tap changes one, the bin deletes it.
        let count = glossary.terms.len();
        let rows: Vec<AnyElement> = if glossary.is_empty() {
            vec![row().child(div().text_color(rgb(p.faint)).child(t("ipad-glossary-empty"))).into_any_element()]
        } else {
            glossary
                .terms
                .iter()
                .enumerate()
                .map(|(i, term)| {
                    let chosen = editing == Some(i);
                    row()
                        .id(name("ipad-glossary-term", i))
                        .min_h(px(54.))
                        .pr(px(4.))
                        .cursor_pointer()
                        .when(chosen, |d| d.bg(accent_soft()))
                        .active(|d| d.bg(fill(1.)))
                        .on_click(cx.listener(move |this, _, window, cx| this.edit_glossary_term(i, window, cx)))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap(px(2.))
                                .py(px(8.))
                                .child(div().font_weight(FontWeight::MEDIUM).text_color(rgb(if chosen { p.accent } else { p.text })).overflow_hidden().whitespace_nowrap().text_ellipsis().child(term.text.clone()))
                                .when(!term.heard.is_empty(), |d| d.child(div().text_size(px(12.5)).text_color(rgb(p.faint)).overflow_hidden().whitespace_nowrap().text_ellipsis().child(term.heard.join(" · ")))),
                        )
                        .child(
                            div()
                                .id(name("ipad-glossary-remove", i))
                                .flex_none()
                                .size(px(44.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .rounded_full()
                                .text_color(rgb(p.danger))
                                .cursor_pointer()
                                .active(|d| d.bg(fill(1.)))
                                .child(icon("ipad/trash").size(px(18.)))
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    cx.stop_propagation();
                                    this.remove_glossary_term(i, window, cx);
                                })),
                        )
                        .into_any_element()
                })
                .collect()
        };
        out.push(
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(label(t("ipad-glossary"), (count > 0).then(|| div().child(count.to_string()).into_any_element())))
                .child(group(rows))
                .into_any_element(),
        );
        out
    }

    /// About: the app, its version, and where its meetings are kept.
    fn sheet_about(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let p = pal();
        let app = row()
            .min_h(px(84.))
            .gap(px(16.))
            .child(div().flex_none().size(px(60.)).rounded(px(14.)).shadow(vec![shade(0.12, 2., 8.)]).child(theme::app_icon(60.)))
            .child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(div().text_size(px(19.)).font_weight(FontWeight::BOLD).child("Alcyo"))
                    .child(div().font_family(theme::MONO).text_size(px(12.)).text_color(rgb(p.faint)).child(ta!("version-number", version = alcyo_update::VERSION)))
                    .child(div().pt(px(2.)).text_size(px(13.)).text_color(rgb(p.muted)).child(t("ipad-about-line"))),
            );
        let mut out = vec![group(vec![app.into_any_element()]).into_any_element()];
        out.push(self.entitlement_plan_section(true, cx));
        let mut rows: Vec<AnyElement> = vec![];
        rows.push(row().child(titled(t("meetings"), None)).child(div().font_family(theme::MONO).text_size(px(12.)).text_color(rgb(p.faint)).child(self.library.len().to_string())).into_any_element());
        // A desktop build laid out as the iPad can still show its folder; the iPad's Files app shows its own.
        if let (false, Some(store)) = (cfg!(target_os = "ios"), self.store.as_ref()) {
            let folder = store.folder();
            rows.push(
                row()
                    .child(titled(t("ipad-meetings-folder"), Some(folder.display().to_string())))
                    .child(pill_button("ipad-open-data", t("open-folder"), false, None).on_click(cx.listener(move |_, _, _, cx| {
                        let _ = std::fs::create_dir_all(&folder);
                        cx.open_with_system(&folder);
                    })))
                    .into_any_element(),
            );
        }
        out.push(group(rows).into_any_element());
        out.push(
            group(vec![row()
                .id("ipad-about-licenses")
                .min_h(px(58.))
                .cursor_pointer()
                .hover(|d| d.bg(fill(0.45)))
                .child(titled(t("about-third-party"), Some(t("about-third-party-sub").to_string())))
                .child(chevron("chevron-right"))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.sheet.licenses = true;
                    cx.notify();
                }))
                .into_any_element()])
            .into_any_element(),
        );
        out.push(
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(label(t("about-acknowledgments"), None))
                .child(group(vec![row()
                    .min_h(px(64.))
                    .child(titled(&super::model_facts::ACKNOWLEDGMENTS.join(", "), Some(t("about-acknowledgments-note").to_string())))
                    .into_any_element()]))
                .into_any_element(),
        );
        out
    }

    /// Third-party software, AI models, fonts, and acknowledgments pushed under About.
    fn sheet_licenses(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let p = pal();
        let link = |id: String, text: String, url: &'static str, cx: &mut Context<Self>| {
            div()
                .id(ElementId::Name(id.into()))
                .min_h(px(34.))
                .flex()
                .items_center()
                .cursor_pointer()
                .text_size(px(13.5))
                .text_color(rgb(p.accent))
                .hover(|d| d.opacity(0.72))
                .child(format!("{text} ↗"))
                .on_click(cx.listener(move |_, _, _, cx| cx.open_url(url)))
        };
        let model_rows: Vec<AnyElement> = super::model_facts::speech_facts()
            .into_iter()
            .chain(super::model_facts::board_facts())
            .enumerate()
            .map(|(i, f)| {
                let a = f.about;
                let is_sv = a.name == "SenseVoiceSmall";
                row()
                    .min_h(px(58.))
                    .items_start()
                    .py(px(12.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(div().text_size(px(15.)).font_weight(FontWeight::MEDIUM).text_color(rgb(p.text)).child(a.name))
                            .when(is_sv, |d| {
                                d.child(div().text_size(px(12.5)).text_color(rgb(p.muted)).child(t("about-sensevoice-author")))
                                    .child(link(format!("ipad-sv-page-{i}"), "ModelScope".into(), super::model_facts::SENSE_VOICE_URL, cx))
                                    .child(link(format!("ipad-sv-lic-{i}"), t("about-model-license-link").into(), super::model_facts::SENSE_VOICE_LICENSE_URL, cx))
                            })
                            .when(!is_sv, |d| {
                                d.child(link(format!("ipad-mod-page-{i}"), t("model-facts-page").into(), a.page, cx))
                                    .map(|d| match a.terms {
                                        alcyo_models::about::Terms::Stated { name, url } => d.child(link(format!("ipad-mod-terms-{i}"), ta!("model-facts-terms", terms = name), url, cx)),
                                        alcyo_models::about::Terms::NotStated => d.child(div().text_size(px(12.5)).text_color(rgb(p.faint)).child(t("model-facts-terms-none"))),
                                    })
                            })
                            .when_some(a.conversion, |d, c| {
                                d.child(link(format!("ipad-mod-conv-{i}"), t("model-facts-converted").into(), c.url, cx))
                                    .when_some(c.terms, |d, (name, url)| d.child(link(format!("ipad-mod-ct-{i}"), ta!("model-facts-converted-terms", terms = name), url, cx)))
                            }),
                    )
                    .into_any_element()
            })
            .collect();
        let sw_rows: Vec<AnyElement> = super::model_facts::OPEN_SOURCE_SOFTWARE
            .iter()
            .enumerate()
            .map(|(i, item)| {
                row()
                    .id(ElementId::Name(format!("ipad-sw-{i}").into()))
                    .min_h(px(48.))
                    .cursor_pointer()
                    .hover(|d| d.bg(fill(0.45)))
                    .child(div().flex_1().min_w_0().text_size(px(15.)).text_color(rgb(p.text)).child(item.name))
                    .child(div().flex_none().font_family(theme::MONO).text_size(px(12.)).text_color(rgb(p.faint)).child(item.license))
                    .child(div().flex_none().text_size(px(13.)).text_color(rgb(p.accent)).child("↗"))
                    .on_click(cx.listener(move |_, _, _, cx| cx.open_url(item.url)))
                    .into_any_element()
            })
            .collect();
        let font_rows: Vec<AnyElement> = super::model_facts::FONTS_AND_DATA
            .iter()
            .enumerate()
            .map(|(i, item)| {
                row()
                    .id(ElementId::Name(format!("ipad-font-{i}").into()))
                    .min_h(px(48.))
                    .cursor_pointer()
                    .hover(|d| d.bg(fill(0.45)))
                    .child(div().flex_1().min_w_0().text_size(px(15.)).text_color(rgb(p.text)).child(item.name))
                    .child(div().flex_none().font_family(theme::MONO).text_size(px(12.)).text_color(rgb(p.faint)).child(item.license))
                    .child(div().flex_none().text_size(px(13.)).text_color(rgb(p.accent)).child("↗"))
                    .on_click(cx.listener(move |_, _, _, cx| cx.open_url(item.url)))
                    .into_any_element()
            })
            .collect();
        let ack_rows: Vec<AnyElement> = super::model_facts::ACKNOWLEDGMENTS
            .iter()
            .map(|name| row().min_h(px(46.)).child(div().flex_1().text_size(px(15.)).font_weight(FontWeight::MEDIUM).child(*name)).into_any_element())
            .collect();
        vec![
            div().flex().flex_col().gap(px(8.)).child(label(t("about-sec-models"), None)).child(group(model_rows)).into_any_element(),
            div().flex().flex_col().gap(px(8.)).child(label(t("about-sec-software"), None)).child(group(sw_rows)).into_any_element(),
            div().flex().flex_col().gap(px(8.)).child(label(t("about-sec-fonts"), None)).child(group(font_rows)).into_any_element(),
            div().flex().flex_col().gap(px(8.)).child(label(t("about-acknowledgments"), None)).child(group(ack_rows)).child(div().px(px(4.)).text_size(px(12.5)).text_color(rgb(p.faint)).child(t("about-acknowledgments-note"))).into_any_element(),
        ]
    }
}

/// Settings › Scenes in the sheet (#389): the scene new meetings start in, as grouped rows, and a pack pushed over
/// it, as on the desktop (scenes_ui.rs) but in the sheet's rows.
impl Workbench {
    fn sheet_scenes(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        use alcyo_agent::scene::Scene;
        let p = pal();
        let choices = self.scene_choices();
        if let Some(scene) = self.scenes.ipad_pack {
            return self.sheet_pack(scene, cx);
        }
        let rows = Scene::ALL
            .into_iter()
            .map(|s| {
                let general = s == Scene::General;
                let hint = if general { t("scene-general-line").to_string() } else { scenes_ui::joined(scenes_ui::hint(s), &ta!("scene-row-meta", n = choices.counts(s).0, people = choices.people(s).unwrap_or(0))) };
                row()
                    .id(name("ipad-scene-row", s.id()))
                    .cursor_pointer()
                    .child(
                        radio(s == choices.default, 22.).id(name("ipad-scene-default", s.id())).on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            let mut c = this.scene_choices();
                            c.default = s;
                            this.keep_choices(c, cx);
                        })),
                    )
                    .child(titled(scenes_ui::full(s), Some(hint)))
                    .when(!general, |d| d.child(chevron("chevron-right")))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if general {
                            let mut c = this.scene_choices();
                            c.default = s;
                            this.keep_choices(c, cx);
                        } else {
                            this.scenes.ipad_pack = Some(s);
                            this.scenes.long = false;
                        }
                        cx.notify();
                    }))
                    .into_any_element()
            })
            .collect();
        let foot = |text: &str| div().px(px(16.)).text_size(px(12.5)).text_color(rgb(p.faint)).line_height(gpui_kit::relative(1.35)).child(text.to_string());
        vec![
            div().flex().flex_col().gap(px(8.)).child(label(t("scene-new-meetings-use"), None)).child(group(rows)).child(foot(t("scene-ipad-foot"))).into_any_element(),
            foot(t("scene-later")).into_any_element(),
        ]
    }

    fn sheet_pack(&mut self, scene: alcyo_agent::scene::Scene, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let p = pal();
        let choices = self.scene_choices();
        let (on, all) = choices.counts(scene);
        let people = choices.people(scene).unwrap_or(1);
        let picture = self.example(scene, cx);
        let board = div()
            .relative()
            .h(px(330.))
            .bg(rgb(p.paper))
            .child(home::dots(14., 0.9, tint(p.line, 1.0), |_, _| 1.0).absolute().size_full())
            .when_some(picture, |d, image| d.child(div().absolute().size_full().child(home::picture(image, [10., 10., 10., 10.]).size_full())));
        let legend = div().flex().flex_wrap().gap_x_4().gap_y_2().px(px(16.)).py(px(12.)).children(scenes_ui::kinds(scene).iter().map(|(glyph, key)| div().flex().items_center().gap(px(7.)).text_size(px(13.)).child(scenes_ui::kind_glyph(glyph)).child(t(key))));
        let terms = choices.terms(scene);
        let shown: Vec<_> = if self.scenes.long { terms.clone() } else { terms.iter().take(4).cloned().collect() };
        let mut term_rows: Vec<AnyElement> = shown
            .into_iter()
            .map(|term| {
                let text = term.term.text.clone();
                let toggle = text.clone();
                row()
                    .child(titled(&text, (!term.term.heard.is_empty()).then(|| ta!("scene-heard-as", heard = term.term.heard.join("、")))))
                    .child(switch(&format!("ipad-scene-term-{text}"), term.on).id(name("ipad-scene-term", &text)).cursor_pointer().on_click(cx.listener(move |this, _, _, cx| {
                        let mut c = this.scene_choices();
                        c.toggle(scene, &toggle);
                        this.keep_choices(c, cx);
                    })))
                    .into_any_element()
            })
            .collect();
        if !self.scenes.long {
            term_rows.push(
                row()
                    .id("ipad-scene-all")
                    .cursor_pointer()
                    .hover(|d| d.bg(fill(0.45)))
                    .child(div().flex_1().child(ta!("scene-all-terms", n = all)))
                    .child(chevron("chevron-right"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.scenes.long = true;
                        cx.notify();
                    }))
                    .into_any_element(),
            );
        }
        term_rows.push(
            row()
                .gap(px(10.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .h(px(36.))
                        .px(px(12.))
                        .flex()
                        .items_center()
                        .rounded(px(10.))
                        .bg(ipad_dialogs::well())
                        .child(div().flex_1().min_w_0().h_full().text_size(px(15.)).child(crate::scribble::field_fill(&self.scenes.name, Input::new(&self.scenes.name).appearance(false)))),
                )
                .child(pill_button("ipad-scene-add", t("scene-add-term"), true, Some("plus")).on_click(cx.listener(move |this, _, window, cx| this.add_scene_term(scene, window, cx))))
                .into_any_element(),
        );
        let speakers = group(vec![row()
            .child(titled(t("scene-how-many"), Some(t("scene-up-to-8").to_string())))
            .child(pill_button("ipad-scene-less", "−", false, None).on_click(cx.listener(move |this, _, _, cx| this.step_people(scene, -1, cx))))
            .child(div().text_color(rgb(p.muted)).child(ta!("scene-about-people", n = people)))
            .child(pill_button("ipad-scene-more", "+", false, None).on_click(cx.listener(move |this, _, _, cx| this.step_people(scene, 1, cx))))
            .into_any_element()]);
        vec![
            div().flex().flex_col().gap(px(8.)).child(label(t("scene-board"), None)).child(div().flex().flex_col().rounded(px(16.)).overflow_hidden().border_1().border_color(rgb(p.line)).bg(rgb(p.surface)).child(board).child(legend)).into_any_element(),
            div().flex().flex_col().gap(px(8.)).child(label(t("scene-terms"), Some(div().child(ta!("scene-terms-on", on = on, all = all)).into_any_element()))).child(group(term_rows)).into_any_element(),
            speakers.into_any_element(),
        ]
    }
}

#[cfg(test)]
mod reveal_tests {
    use super::{reveal_by, REVEAL_MARGIN};

    /// Found on a 1133 by 744 iPad, Chinese keyboard 428 high: the sheet seen from 96 (under its header) to 316, the
    /// remote model's name field at 456..474 under the keyboard. It goes up just so far as to be seen, a margin clear.
    #[test]
    fn a_field_under_the_keyboard_comes_up_just_into_sight() {
        let by = reveal_by(456.0, 474.0, 96.0, 316.0);
        assert_eq!(by, 474.0 - (316.0 - REVEAL_MARGIN));
        assert!(456.0 - by >= 96.0 + REVEAL_MARGIN && 474.0 - by <= 316.0 - REVEAL_MARGIN);
    }

    #[test]
    fn a_field_in_sight_stays_and_one_over_the_top_comes_down() {
        assert_eq!(reveal_by(150.0, 168.0, 96.0, 316.0), 0.0);
        assert_eq!(reveal_by(40.0, 58.0, 96.0, 316.0), 40.0 - (96.0 + REVEAL_MARGIN));
        // Taller than what is seen: its top first.
        assert_eq!(reveal_by(300.0, 600.0, 96.0, 316.0), 300.0 - (96.0 + REVEAL_MARGIN));
        // Nothing seen of the page: nothing done.
        assert_eq!(reveal_by(456.0, 474.0, 300.0, 316.0), 0.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn putting_settings_away_goes_back_to_where_it_was_opened() {
        // Opened over the meetings page (its own button, the drawer, or by itself for want of a board model on a
        // cold start, which lands there): back to the page, not into the blank meeting under it.
        assert_eq!(after_settings(true), Panel::Library);
        assert_eq!(after_settings(false), Panel::Transcript);
        let mut sheet = Sheet::new();
        assert_eq!(sheet.after_closing(), Panel::Transcript);
        sheet.under_library = true;
        assert_eq!(sheet.after_closing(), Panel::Library);
    }

    /// A tap outside the sheet puts it away through `close_sheet`, as Done does: what is saved on the way out is
    /// decided here, whichever closed it.
    #[test]
    fn putting_settings_away_saves_a_complete_changed_remote_model_only() {
        use alcyo_agent::settings::Settings;
        let saved = Settings::default();
        let typed = Settings { base_url: "http://127.0.0.1:9/v1".into(), api_key: "k".into(), model: "m".into(), enabled: true, ..Settings::default() };
        assert!(saves_on_close(true, &typed, &saved));
        assert!(!saves_on_close(false, &typed, &saved), "the local model is the way chosen");
        assert!(!saves_on_close(true, &typed, &typed.clone()), "nothing changed");
        let partial = Settings { model: String::new(), ..typed.clone() };
        assert!(!saves_on_close(true, &partial, &saved), "not complete");
    }

    /// The windows of the TestFlight round's screenshots (iprefsz, 93): a full-screen 11" iPad is laid out as before,
    /// an iPad mini upright keeps the tabs beside the page with the look's control under its name, and anything
    /// narrower is one column, where nothing is pressed into a sliver.
    #[test]
    fn settings_fit_the_window_they_are_in() {
        // Full screen, landscape: as the design has it, nothing moved.
        let wide = sheet_width(1133.);
        assert_eq!(wide, SHEET_W);
        assert!(!compact(wide));
        assert_eq!(page_w(wide), SHEET_W - NAV_W - 2. * PAGE_PAD);
        assert!(!look_stacks(row_room(wide)) && !cards_stack(page_w(wide)) && !rows_stack(row_room(wide)));
        // An iPad mini upright: the tabs stay, the look goes under its name, as wide as its row.
        let mini = sheet_width(744.);
        assert!(!compact(mini));
        assert!(look_stacks(row_room(mini)));
        assert!(!cards_stack(page_w(mini)) && !rows_stack(row_room(mini)));
        // Split View and Slide Over, and a short window: one column.
        for w in [600., 507., 375.] {
            assert!(compact(sheet_width(w)), "{w}");
        }
        let phone = sheet_width(375.);
        assert!(look_stacks(row_room(phone)) && cards_stack(page_w(phone)) && rows_stack(row_room(phone)));
    }

    /// At every width a sheet can be, whatever sits side by side has the room it needs, and what goes under its name
    /// is no wider than its row.
    #[test]
    fn no_row_is_pressed_narrower_than_it_needs_at_any_width() {
        for w in 320..=1400 {
            let sheet_w = sheet_width(w as f32);
            let (page, room) = (page_w(sheet_w), row_room(sheet_w));
            assert!(room > 0.0, "{w}");
            if !look_stacks(room) {
                assert!(LOOK_KEY_W + 12.0 + LOOK_W <= room, "{w}");
            } else {
                // Its three parts are each wider than a finger.
                assert!((room - 4.0 - 4.0) / 3.0 >= 44.0, "{w}");
            }
            if !cards_stack(page) {
                // Each way: its padding, the radio's room, and a name of some 9 characters at 16 pt.
                assert!((page - 12.0) / 2.0 >= 2.0 * 16.0 + 28.0 + 140.0, "{w}");
            }
            if !rows_stack(room) {
                // Words beside the widest thing at a row's end, a download with its size.
                assert!(room - 12.0 - 160.0 >= 160.0, "{w}");
            }
            if !compact(sheet_w) {
                assert!(page >= COMPACT_BELOW - 2.0 * PAGE_PAD, "{w}");
            }
        }
        // Rows of tabs, and the way back to them, are a finger high.
        assert!(TAB_H >= 44.0);
    }

    /// 1133 × 744 with 24 pt of safe area over and 20 under, as measured (93): the design's sheet, 12 pt clear, as
    /// before; under the Chinese keyboard, 428 pt, which covers the safe area's bottom rather than adding to it, the
    /// 292 pt left, a page still to scroll under its header, and tabs that scroll with only the top to pull.
    #[test]
    fn the_sheet_keeps_clear_of_the_keyboard_and_scrolls_in_what_is_left() {
        assert_eq!(sheet_span(744., 24., 20.), (36., 676.));
        assert!(tabs_fit(676.));
        assert_eq!(sheet_span(1366., 24., 20.).1, SHEET_H);
        let (top, sheet_h) = sheet_span(744., 24., 20f32.max(428.));
        assert_eq!((top, sheet_h), (24., 292.));
        assert!(sheet_h - HEADER_H >= 2.0 * 44.0, "a page to scroll");
        assert!(!tabs_fit(sheet_h));
        // At any height, with or without a keyboard, the sheet stays between the safe area's top and what covers the
        // bottom, and is as the design has it whenever there is the room.
        for h in 300..=1400 {
            for keyboard in [0.0_f32, 300., 428.] {
                let below = 20f32.max(keyboard);
                let (top, sheet_h) = sheet_span(h as f32, 24., below);
                if h as f32 >= 24. + below {
                    assert!(top >= 24. && top + sheet_h <= h as f32 - below + 0.01, "{h} {keyboard}");
                }
                if h as f32 - 24. - below - 24. >= SHEET_H {
                    assert_eq!(sheet_h, SHEET_H, "{h} {keyboard}");
                }
            }
        }
        assert!(DONE_H >= 44.0);
    }

    /// A sheet starts on its tab, not the list of tabs, laid out for the design's width until it is drawn; drawn
    /// narrow, its rows put what acts on them under their words.
    #[test]
    fn a_sheet_starts_on_its_tab_and_stacks_rows_once_narrow() {
        let mut sheet = Sheet::new();
        assert!(!sheet.listing);
        assert_eq!(sheet.width, SHEET_W);
        assert!(!sheet.stacks_rows());
        sheet.width = sheet_width(375.);
        assert!(sheet.stacks_rows());
    }
}
