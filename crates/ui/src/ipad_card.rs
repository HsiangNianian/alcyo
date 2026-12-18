//! The iPad's transcript and circle cards (#341): the transcript as the panel of round 9b (a card, a side or bottom
//! sheet, or a tab at the edge, placed by `ipad_panels`), or in a narrow window as a sheet along the bottom with
//! three heights; and the card that comes up under a Pencil circle with what was caught, what is being said
//! about it, and the common things to do to it. A child of `app` beside ipad.rs, whose frame and glass it uses.

use super::ipad::{arrive, glass, spring, who, Frame, Grab, Mode, DOCK_H, MOVE};
use super::ipad_panels as panels;
use super::*;
use alcyo_agent::lasso::Verb;
use gpui_kit::component::spinner::Spinner;
use gpui_kit::{AnyElement, BoxShadow, FontWeight};

/// How long what a spoken command matched shows before it is done, and how long the toast after it stays.
const HEARD_SHOWN: Duration = Duration::from_millis(700);
const TOAST_SHOWN: Duration = Duration::from_secs(6);

/// A command being said over a circle (feedback 1204, item 7), and what became of it.
pub(super) struct LassoCmd {
    /// The words so far, or the whole sentence once heard.
    pub(super) text: String,
    pub(super) phase: Phase,
    /// When the phase began, or the words last changed.
    pub(super) since: Instant,
    /// What was circled when it was said.
    pub(super) pointed: Vec<String>,
    pub(super) seq: u64,
    /// The sentence and its meeting, to be a line after all when someone else's speech was taken for a command.
    sentence: Option<(u64, alcyo_audio::Sentence, Option<[u64; 2]>)>,
    /// The stretch of speech whose sentence was heard: a late draft of it is not a new command.
    finished: Option<usize>,
    /// When it was said, on the meeting's clock, kept out of the replay's sound.
    span: Option<(f64, f64)>,
    /// Where the card was, for the toast that takes its place.
    pub(super) at: Cell<(f32, f32)>,
}

/// Where the last command said over a circle ended, and which stretch of speech it was a slice of (`Event::Spoken`'s
/// `speech`), to keep out of the sound what lies between it and the next slice (`circle_gap`).
#[derive(Clone, Debug, PartialEq)]
pub(super) struct CircleTail {
    /// The meeting it was said in (the session's) and which one is shown, and the circle.
    pub(super) meeting: u64,
    pub(super) live: String,
    pub(super) pointed: Vec<String>,
    pub(super) speech: u64,
    /// Where it ended on the meeting's clock, in ms.
    pub(super) said_end: u64,
}

/// Where this command's stretch starts instead when it is the next speaker's slice of the same stretch of speech as
/// the last command (seen 2026-12-18: one sentence cut between two speakers, [0, 310] and [520, 4928] ms kept out, the
/// 210 ms between heard in the replay page; and the same with listening stopped before the second slice came): from
/// where that one ended, so the gap between them is kept out too and nothing more. The same meeting and circle;
/// otherwise none, and the command keeps only its own stretch.
pub(super) fn circle_gap(last: Option<&CircleTail>, now: &CircleTail, from: u64) -> Option<u64> {
    let last = last?;
    (last.meeting == now.meeting && last.live == now.live && last.pointed == now.pointed && last.speech == now.speech && last.said_end < from).then_some(last.said_end)
}

pub(super) enum Phase {
    /// The words are arriving.
    Listening,
    /// Read as one of the known things to do, about to be done.
    Doing(Verb),
    /// Asked of the model, as no verb in it was known.
    Asking,
    /// Done: the toast says what, and whether Undo can take it back.
    Applied { said: String, undo: bool },
    /// Neither the verbs nor the model made anything of it; the circle stays.
    /// Not done, and why (a message id): neither the verbs nor the model made anything of it, or it would have taken
    /// off something not circled. The circle stays.
    Failed(&'static str),
}

/// What the model may be asked about at once: as many things as a line can point at (`graph::MAX_POINTED`).
pub(crate) fn model_may_take(circled: usize) -> bool {
    circled <= alcyo_board::graph::MAX_POINTED
}

/// What a closed circle keeps of what it took in, in the order taken: on the desktop, where the next line points at
/// it, the latest eight; on the iPad, where the card acts on it, all of it.
pub(crate) fn keep_circled(pointed: &mut Vec<String>, ipad: bool) {
    if !ipad {
        let over = pointed.len().saturating_sub(alcyo_board::graph::MAX_POINTED);
        pointed.drain(..over);
    }
}

/// Why a spoken command that would remove was refused: only the card's Remove, tapped, removes.
const SPOKEN_REMOVE: &str = "lasso-remove-tap";

/// Whether a command spoken over a circle would remove anything: the word for it, or any removal among what the
/// model read it as, with whatever else. Such a command is not done, none of it.
fn spoken_removes(verb: &Verb, ops: Option<&[Op]>) -> bool {
    match ops {
        Some(ops) => ops.iter().any(|op| matches!(op, Op::D(_))),
        None => *verb == Verb::Remove,
    }
}

/// Whether a spoken command's refusal is short enough to go on one line beside its words on the card: only "not
/// understood"; any other is given in full, wrapped.
fn reason_beside_words(why: &str) -> bool {
    why == "lasso-not-understood"
}

/// The card's button a command is the same as, by its id.
fn button_for(verb: &Verb) -> Option<&'static str> {
    match verb {
        Verb::Mark("高亮") => Some("ipad-circle-highlight"),
        Verb::Group => Some("ipad-circle-group"),
        Verb::Note(_) => Some("ipad-circle-note"),
        Verb::NewBoard => Some("ipad-circle-board"),
        Verb::Remove => Some("ipad-circle-remove"),
        Verb::Mark(_) => None,
    }
}

fn button_icon(verb: &Verb) -> &'static str {
    match verb {
        Verb::Mark(_) => "ipad/mark",
        Verb::Group => "ipad/tidy",
        Verb::Note(_) => "ipad/transcript",
        Verb::NewBoard => "ipad/crop",
        Verb::Remove => "ipad/x",
    }
}

/// What a command does, as its button says it; a mark no button makes, as it is being done.
fn action_name(verb: &Verb) -> &'static str {
    match verb {
        Verb::Mark("高亮") => t("ipad-highlight"),
        Verb::Group => t("ipad-group"),
        Verb::Note(_) => t("ipad-note"),
        Verb::NewBoard => t("ipad-new-board"),
        Verb::Remove => t("ipad-remove"),
        Verb::Mark(_) => t("lasso-doing-mark"),
    }
}

fn doing(verb: &Verb) -> &'static str {
    match verb {
        Verb::Mark("高亮") => t("lasso-doing-highlight"),
        Verb::Mark(_) => t("lasso-doing-mark"),
        Verb::Group => t("lasso-doing-group"),
        Verb::Note(_) => t("lasso-doing-note"),
        Verb::NewBoard => t("lasso-doing-new-board"),
        Verb::Remove => t("lasso-doing-remove"),
    }
}

fn done(verb: &Verb, n: usize) -> String {
    match verb {
        Verb::Mark("高亮") => ta!("lasso-done-highlight", n = n),
        Verb::Mark(_) => ta!("lasso-done-mark", n = n),
        Verb::Group => ta!("lasso-done-group", n = n),
        Verb::Note(_) => t("lasso-done-note").to_string(),
        Verb::NewBoard => t("lasso-done-new-board").to_string(),
        Verb::Remove => ta!("lasso-done-remove", n = n),
    }
}

/// The lock tag in the command well: what is said here is not kept as a line.
fn not_kept() -> gpui_kit::Div {
    let accent = pal().accent;
    div()
        .flex_none()
        .flex()
        .items_center()
        .gap(px(5.))
        .px(px(8.))
        .py(px(3.))
        .rounded(px(8.))
        .bg(alpha(accent, if theme::is_dark() { 0.12 } else { 0.1 }))
        .text_size(px(11.5))
        .font_weight(FontWeight::SEMIBOLD)
        .whitespace_nowrap()
        .child(icon("ipad/lock").size(px(13.)))
        .child(t("lasso-not-kept"))
}

/// "Add to transcript": a command that was someone else's speech becomes a line after all.
fn to_transcript_button(id: &'static str, cx: &mut Context<Workbench>) -> gpui_kit::Stateful<gpui_kit::Div> {
    div()
        .id(id)
        .flex_none()
        .h(px(32.))
        .flex()
        .items_center()
        .px(px(12.))
        .rounded_full()
        .text_size(px(13.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(pal().accent))
        .whitespace_nowrap()
        .cursor_pointer()
        .hover(|d| d.bg(soft(1.)))
        .active(|d| d.bg(soft(2.)))
        .child(t("lasso-to-transcript"))
        .on_click(cx.listener(|this, _, _, cx| this.lasso_to_transcript(cx)))
}

/// The circle card's width at most, and how far below the circle it comes up.
const CIRCLE_CARD_W: f32 = 612.0;
const CIRCLE_CARD_H: f32 = 182.0;

fn alpha(color: u32, a: f32) -> Hsla {
    let mut c: Hsla = rgb(color).into();
    c.a = a;
    c
}

fn soft(strength: f32) -> Hsla {
    if theme::is_dark() { alpha(0xff_ff_ff, 0.1 * strength) } else { alpha(0x00_00_00, 0.06 * strength) }
}

/// What glass the card is: the same as the card's own fill, for the fade over its scrolled lines.
/// How tall a tab of the transcript's segmented control is: a whole finger's (or the Pencil's) target.
const TAB_H: f32 = 44.0;

fn card_fill() -> Hsla {
    if theme::is_dark() { alpha(0x18_18_1a, 0.88) } else { alpha(0xff_ff_ff, 0.88) }
}

impl Workbench {
    /// The transcript sheet's height now: where it rests, or where a finger has it, stretched past its ends
    /// with some resistance.
    pub(super) fn ipad_sheet_height(&self, f: &Frame) -> f32 {
        let detents = f.detents();
        match self.ipad.drag.as_ref().filter(|d| d.grab == Grab::Sheet && d.moved) {
            Some(drag) => {
                let h = drag.start.0 - drag.delta().1;
                let (low, high) = (detents[0], detents[2]);
                if h > high {
                    high + (h - high) * 0.3
                } else if h < low {
                    low - (low - h) * 0.3
                } else {
                    h
                }
            }
            None => {
                let at = self.ipad.sheet;
                detents.into_iter().min_by(|a, b| (a - at).abs().total_cmp(&(b - at).abs())).unwrap_or(detents[1])
            }
        }
    }

    /// Transcript, Summary and Speakers as the system's segmented control. Each part is a full 44 pt for a finger or
    /// the Pencil, edge to edge of its share of the control, and nothing that moves the card listens there: a tap on
    /// a part always switches to it (the card is moved by its grip, `ipad_grip`). `control_w` wide: the panel's width
    /// less [`panels::TABS_SIDE`] each side; the labels shrink to fit it rather than be cut (`panels::tabs_fit`).
    fn ipad_tabs(&self, control_w: f32, cx: &mut Context<Self>) -> gpui_kit::Div {
        let side_panel = if self.panel.beside_board() { self.panel } else { Panel::Transcript };
        let dark = theme::is_dark();
        let count = self.live.speakers().len();
        let wide = control_w + 2.0 * panels::TABS_SIDE >= 400.0;
        let parts = [(Panel::Transcript, "ipad-tab-transcript", t("transcript-2").to_string()), (Panel::Summary, "ipad-tab-summary", t("summary-2").to_string()), (Panel::Speakers, "ipad-tab-speakers", if wide && count > 0 { format!("{} {count}", t("speakers")) } else { t("speakers").to_string() })];
        let labels: Vec<&str> = parts.iter().map(|(_, _, l)| l.as_str()).collect();
        let fit = panels::tabs_fit(control_w, &labels);
        let (font, pad) = (fit.font, fit.pad);
        // Laid out by flex so they follow the panel's width as it springs: equal parts grow from nothing; parts as
        // wide as their labels need grow from that, sharing what is left.
        let equal = fit.parts.windows(2).all(|p| (p[0] - p[1]).abs() < 0.01);
        let basis: Vec<f32> = labels.iter().map(|l| if equal { 0.0 } else { panels::label_w(l, font) + 2.0 * pad }).collect();
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .px(px(panels::TABS_INSET))
            .gap(px(panels::TABS_GAP))
            .rounded(px(12.))
            .bg(alpha(0x76_76_80, if dark { 0.24 } else { 0.12 }))
            .children(parts.into_iter().zip(basis).map(|((panel, id, label), basis)| {
                let on = side_panel == panel;
                // The part as it is touched, the whole height of the control; what shows it chosen sits inside.
                let face = div()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .px(px(pad))
                    .rounded(px(9.))
                    .when(on, |d| {
                        if dark {
                            d.bg(rgb(0x5a_5a_5e))
                        } else {
                            d.bg(rgb(pal().surface)).shadow(vec![
                                BoxShadow { color: alpha(0, 0.12), offset: point(px(0.), px(1.)), blur_radius: px(3.), spread_radius: px(0.), inset: false },
                                BoxShadow { color: alpha(0, 0.04), offset: point(px(0.), px(0.)), blur_radius: px(0.), spread_radius: px(0.5), inset: false },
                            ])
                        }
                    })
                    .child(div().min_w_0().overflow_hidden().text_ellipsis().child(label));
                div()
                    .id(id)
                    .flex_basis(px(basis))
                    .flex_grow(1.)
                    .flex_shrink(1.)
                    .min_w_0()
                    .h(px(TAB_H))
                    .py(px(4.))
                    .text_size(px(font))
                    .font_weight(FontWeight::MEDIUM)
                    .whitespace_nowrap()
                    .cursor_pointer()
                    .child(face)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.panel = panel;
                        this.transcript_open = true;
                        cx.notify();
                    }))
            }))
    }

    /// The grip along the top of the transcript card or sheet: the one place a drag moves it. A strip the width of the
    /// card, with the system's grabber in its middle, so the tabs under it are only ever tapped.
    fn ipad_grip(&self, grab: Grab, h: f32, cx: &mut Context<Self>) -> gpui_kit::Div {
        div()
            .relative()
            .flex_none()
            .w_full()
            .h(px(h))
            .flex()
            .items_center()
            .justify_center()
            .cursor_grab()
            .child(div().w(px(40.)).h(px(5.)).rounded(px(3.)).bg(soft(2.3)))
            .child(self.ipad_drag_area(grab, cx))
    }

    /// The box to type a line for the board, with who it goes in as beside it.
    fn ipad_typing(&self, named: bool, cx: &mut Context<Self>) -> gpui_kit::Div {
        let dark = theme::is_dark();
        let speakers = self.live.speakers();
        let chip = self.speaker.clone().map(|name| {
            let picked = name.clone();
            div()
                .id("ipad-typing-as")
                .flex_none()
                .h(px(32.))
                .flex()
                .items_center()
                .gap(px(6.))
                .pl(px(4.))
                .pr(px(10.))
                .rounded_full()
                .bg(rgb(pal().surface))
                .shadow(vec![BoxShadow { color: if dark { alpha(0xff_ff_ff, 0.12) } else { alpha(0, 0.08) }, offset: point(px(0.), px(0.)), blur_radius: px(0.), spread_radius: px(0.5), inset: false }])
                .text_color(rgb(pal().text))
                .text_size(px(12.5))
                .font_weight(FontWeight::MEDIUM)
                .cursor_pointer()
                .child(who(&speakers, &name, 22., true))
                .when(named, |d| d.child(ta!("typing-as", name = name.clone())))
                .child(icon("ipad/chevron-down").size(px(14.)))
                .on_click(cx.listener(move |this, _, window, cx| this.choose_speaker(picked.clone(), window, cx)))
        });
        div()
            .h(px(44.))
            .flex()
            .items_center()
            .gap(px(8.))
            .pl(px(14.))
            .pr(px(6.))
            .rounded(px(14.))
            .bg(alpha(0x76_76_80, 0.1))
            .child(div().flex_1().min_w_0().child(crate::scribble::field(&self.input, Input::new(&self.input).appearance(false))))
            .when_some(chip, |d, chip| d.child(chip))
    }

    /// The body of the transcript, summary or speakers, with the transcript's oldest lines fading under the
    /// top edge as they scroll away.
    fn ipad_card_body(&self, transcript: AnyElement, summary: Option<AnyElement>, speakers: Option<AnyElement>) -> Option<gpui_kit::Div> {
        let side_panel = if self.panel.beside_board() { self.panel } else { Panel::Transcript };
        let body = match side_panel {
            Panel::Summary => summary,
            Panel::Speakers => speakers,
            _ => Some(transcript),
        }?;
        let fill = card_fill();
        let mut clear = fill;
        clear.a = 0.0;
        Some(
            div()
                .relative()
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .child(body)
                .when(side_panel == Panel::Transcript, |d| d.child(div().absolute().top_0().left_0().right_0().h(px(36.)).bg(gpui_kit::linear_gradient(180., gpui_kit::linear_color_stop(fill, 0.), gpui_kit::linear_color_stop(clear, 1.))))),
        )
    }

    /// The transcript: in landscape and upright the panel of round 9b (direction M-A), a card that snaps to a
    /// corner, a side sheet or a bottom sheet, resized from its edges and folded into a tab at the edge; in a narrow
    /// window a sheet along the bottom.
    pub(super) fn ipad_transcript(&self, f: &Frame, transcript: AnyElement, summary: Option<AnyElement>, speakers: Option<AnyElement>, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if matches!(f.mode, Mode::Compact { .. }) {
            return self.ipad_sheet(f, transcript, summary, speakers, window, cx);
        }
        let Some((s, l)) = self.ipad_panels_now() else { return div().into_any_element() };
        if s.folded {
            return self.ipad_panel_tab(s, l, cx);
        }
        let p = l.panel;
        let moving = self.ipad.drag.as_ref().filter(|d| d.grab == Grab::Card && d.moved);
        let resizing = self.ipad.drag.as_ref().is_some_and(|d| matches!(d.grab, Grab::Resize(_)));
        let r = match moving {
            Some(drag) => self.ipad_panel_dragged(drag),
            None => panels::panel_rect(s, &p),
        };
        // The tabs fill the panel less the same space each side; it is put away from the toolbar's transcript
        // button only, so there is no chevron here.
        let tabs = div().flex_none().flex().px(px(panels::TABS_SIDE)).pb(px(8.)).child(self.ipad_tabs(r.w - 2.0 * panels::TABS_SIDE, cx));
        // The grip carries the panel: a drag on it moves it. The tabs below only switch, and give way to Cancel and
        // Done while a line is edited or lines are picked (#362).
        let side_panel = if self.panel.beside_board() { self.panel } else { Panel::Transcript };
        let on_transcript = side_panel == Panel::Transcript;
        let edit_bar = self.ipad_edit_header(cx).filter(|_| on_transcript);
        let header = div().flex_none().flex().flex_col().child(self.ipad_grip(Grab::Card, 20., cx)).map(|d| match edit_bar {
            Some(bar) => d.child(bar),
            None => d.child(tabs),
        });
        let typing = match self.ipad_select_bar(cx).filter(|_| on_transcript) {
            Some(bar) => Some(bar),
            None => (on_transcript && self.editable() && self.edit.editing.is_none()).then(|| div().flex_none().p(px(12.)).flex().flex_col().gap(px(8.)).when_some(self.draw_all_bar(cx), |d, bar| d.child(bar)).child(self.ipad_typing(r.w >= 400.0, cx))),
        };
        let card = div()
            .size_full()
            .flex()
            .flex_col()
            .child(header)
            .when_some(self.ipad_card_body(transcript, summary, speakers), |d, body| d.child(body))
            .when_some(typing, |d, typing| d.child(typing));
        // Hovered or touched on its glass, or on a handle, the handles show.
        let surface = self.ipad_reveal_on(glass(div(), true).id("ipad-card").occlude().size_full().overflow_hidden().rounded(px(26.)).child(card), false, cx);
        // The handles: hidden until the panel is hovered or touched, then faded in; a resize keeps them.
        let handles = if moving.is_some() { None } else { Some(self.ipad_panel_handles(p.mode, p.side, self.ipad.panel_reveal.shown() || resizing, cx)) };
        let boxed = div().relative().size_full().child(surface).when_some(handles, |d, h| d.child(h));
        let sized = div().h_full().child(boxed).with_spring("ipad-card-w", spring(MOVE, r.w, moving.is_some() || resizing), |d, v| d.w(px(v)));
        let sized = div().child(sized).with_spring("ipad-card-h", spring(MOVE, r.h, moving.is_some() || resizing), |d, v| d.h(px(v)));
        let snap = moving.is_some() || resizing;
        // While moved it lies over everything else, with a deeper shadow.
        let lifted = moving.is_some().then(|| BoxShadow { color: alpha(0, 0.45), offset: point(px(0.), px(16.)), blur_radius: px(40.), spread_radius: px(0.), inset: false });
        div()
            .absolute()
            .top_0()
            .left_0()
            .child(div().child(arrive("ipad-card-in", div().when_some(lifted, |d, s| d.rounded(px(26.)).shadow(vec![s])).child(sized), 24., 0., 0.12)).with_spring("ipad-card-y", spring(MOVE, r.y, snap), |d, v| d.relative().top(px(v))))
            .with_spring("ipad-card-x", spring(MOVE, r.x, snap), |d, v| d.left(px(v)))
            .into_any_element()
    }

    /// The panel's handles, each a drag area over a finger's width with a small mark on it: a card has bars on its
    /// sides and bottom and brackets at its bottom corners, a side sheet a bar on its inner edge, a bottom sheet one
    /// on its top. They show only when `shown`, fading in and out; hidden, they still take a drag.
    fn ipad_panel_handles(&self, mode: panels::Mode, side: panels::Side, shown: bool, cx: &mut Context<Self>) -> AnyElement {
        use panels::Handle;
        let dark = theme::is_dark();
        let bar_ink = match (dark, mode == panels::Mode::Sheet) {
            (true, true) => alpha(0xff_ff_ff, 0.35),
            (true, false) => alpha(0xff_ff_ff, 0.22),
            (false, _) => alpha(0, 0.18),
        };
        let bracket_ink = if dark { alpha(0xff_ff_ff, 0.32) } else { alpha(0, 0.25) };
        let handles: Vec<Handle> = match mode {
            panels::Mode::Float => vec![Handle::Left, Handle::Right, Handle::Bottom, Handle::BottomLeft, Handle::BottomRight],
            panels::Mode::Sheet if side == panels::Side::Left => vec![Handle::Right],
            panels::Mode::Sheet => vec![Handle::Left],
            panels::Mode::Bottom => vec![Handle::Top],
        };
        let mut marks = div().absolute().inset_0();
        let mut areas = div().absolute().inset_0();
        for handle in handles {
            // Where it is taken hold of, 4 outside the edge; and the mark on it.
            let (area, mark, cursor) = match handle {
                Handle::Left | Handle::Right => {
                    let area = div().absolute().top(px(24.)).bottom(px(24.)).w(px(14.)).map(|d| if handle == Handle::Left { d.left(px(-4.)) } else { d.right(px(-4.)) });
                    let mark = div().absolute().top(px(24.)).bottom(px(24.)).w(px(14.)).map(|d| if handle == Handle::Left { d.left(px(-4.)) } else { d.right(px(-4.)) }).flex().items_center().justify_center().child(div().w(px(4.)).h(px(40.)).rounded(px(2.)).bg(bar_ink));
                    (area, mark, gpui_kit::CursorStyle::ResizeLeftRight)
                }
                Handle::Bottom | Handle::Top => {
                    let area = div().absolute().left(px(24.)).right(px(24.)).h(px(14.)).map(|d| if handle == Handle::Bottom { d.bottom(px(-4.)) } else { d.top(px(-4.)) });
                    let mark = div().absolute().left(px(24.)).right(px(24.)).h(px(14.)).map(|d| if handle == Handle::Bottom { d.bottom(px(-4.)) } else { d.top(px(-4.)) }).flex().items_center().justify_center().child(div().w(px(40.)).h(px(4.)).rounded(px(2.)).bg(bar_ink));
                    (area, mark, gpui_kit::CursorStyle::ResizeUpDown)
                }
                Handle::BottomLeft | Handle::BottomRight => {
                    let left = handle == Handle::BottomLeft;
                    let area = div().absolute().size(px(26.)).bottom(px(-4.)).map(|d| if left { d.left(px(-4.)) } else { d.right(px(-4.)) });
                    let bracket = div().absolute().size(px(10.)).bottom(px(9.)).border_b(px(2.5)).border_color(bracket_ink).map(|d| if left { d.left(px(9.)).border_l(px(2.5)).rounded_bl(px(8.)) } else { d.right(px(9.)).border_r(px(2.5)).rounded_br(px(8.)) });
                    let mark = div().absolute().size(px(26.)).bottom(px(-4.)).map(|d| if left { d.left(px(-4.)) } else { d.right(px(-4.)) }).child(bracket);
                    (area, mark, if left { gpui_kit::CursorStyle::ResizeUpRightDownLeft } else { gpui_kit::CursorStyle::ResizeUpLeftDownRight })
                }
            };
            marks = marks.child(mark);
            // Over the board at the panel's edge, it keeps a press there from drawing.
            let area = area.id(gpui_kit::ElementId::Name(format!("ipad-panel-{handle:?}").into())).occlude().cursor(cursor).child(self.ipad_drag_area(Grab::Resize(handle), cx));
            areas = areas.child(self.ipad_reveal_on(area, false, cx));
        }
        div().absolute().inset_0().child(Self::ipad_reveal_fade("ipad-panel-handles-fade", marks, shown)).child(areas).into_any_element()
    }

    /// The panel folded into its tab at the edge: the transcript's icon and how many lines it has. A tap opens it;
    /// a drag slides it along the edge, or across to the other.
    fn ipad_panel_tab(&self, s: &panels::Stage, l: &panels::Layout, cx: &mut Context<Self>) -> AnyElement {
        let r = panels::tab_rect(s, &l.panel);
        let sliding = self.ipad.drag.as_ref().is_some_and(|d| d.grab == Grab::Tab && d.moved);
        let lines = self.live.lines.iter().filter(|l| !alcyo_meetings::is_gone(l)).count();
        // Latin words cannot be turned on their side here, so only a language that can be written downwards says it.
        let word = Some(t("ipad-panel-tab-word").to_string()).filter(|w| !w.chars().any(|c| c.is_ascii_alphabetic())).unwrap_or_default();
        let accent = pal().accent;
        let tab = glass(div(), false)
            .id("ipad-panel-tab")
            .occlude()
            .relative()
            .w(px(panels::TAB_W))
            .h(px(panels::TAB_H))
            .rounded(px(20.))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(8.))
            .cursor_grab()
            .text_color(rgb(pal().text))
            .child(icon("ipad/transcript").size(px(18.)))
            .when(!word.is_empty(), |d| d.child(div().flex().flex_col().items_center().text_size(px(12.5)).font_weight(FontWeight::MEDIUM).line_height(px(15.)).children(word.chars().map(|c| div().child(c.to_string())))))
            .child(div().min_w(px(18.)).h(px(18.)).px(px(5.)).rounded(px(9.)).bg(rgb(accent)).text_color(rgb(0x0b_0b_0b)).text_size(px(11.)).font_weight(FontWeight::SEMIBOLD).flex().items_center().justify_center().child(lines.to_string()))
            .child(self.ipad_drag_area(Grab::Tab, cx));
        div()
            .absolute()
            .top_0()
            .left_0()
            .child(div().child(arrive("ipad-tab-in", tab, if l.panel.tab_side == panels::Side::Left { -24. } else { 24. }, 0., 0.)).with_spring("ipad-tab-y", spring(MOVE, r.y, sliding), |d, v| d.relative().top(px(v))))
            .with_spring("ipad-tab-x", spring(MOVE, r.x, false), |d, v| d.left(px(v)))
            .into_any_element()
    }

    /// In a narrow window: the transcript as a sheet along the bottom with a grabber, resting at a
    /// one-line peek, half, or nearly the whole height, sprung between them and stretched with resistance
    /// past its ends. The dock rides its top edge.
    fn ipad_sheet(&self, f: &Frame, transcript: AnyElement, summary: Option<AnyElement>, speakers: Option<AnyElement>, _window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let compact = matches!(f.mode, Mode::Compact { .. });
        // In a narrow window the sheet comes out from the speech bubble, and otherwise the newest line shows.
        if compact && !self.side_shown() {
            return div().into_any_element();
        }
        let height = self.ipad_sheet_height(f) + f.keyboard;
        let dragging = self.ipad.drag.as_ref().is_some_and(|d| d.grab == Grab::Sheet && d.moved);
        let side_panel = if self.panel.beside_board() { self.panel } else { Panel::Transcript };
        let on_transcript = side_panel == Panel::Transcript;
        let edit_bar = self.ipad_edit_header(cx).filter(|_| on_transcript);
        let typing = match self.ipad_select_bar(cx).filter(|_| on_transcript) {
            Some(bar) => Some(bar.pb(px(f.dock_bottom().max(30.0)))),
            None => (on_transcript && self.editable() && self.edit.editing.is_none()).then(|| div().flex_none().pt(px(12.)).px(px(16.)).pb(px(f.dock_bottom().max(30.0) + f.keyboard)).flex().flex_col().gap(px(8.)).when_some(self.draw_all_bar(cx), |d, bar| d.child(bar)).child(self.ipad_typing(true, cx))),
        };
        let sheet = glass(div(), true)
            .id("ipad-sheet")
            .occlude()
            .size_full()
            .rounded_t(px(30.))
            .overflow_hidden()
            .flex()
            .flex_col()
            .child(
                div()
                    .relative()
                    .flex_none()
                    .flex()
                    .flex_col()
                    // Moved by its grip only, a strip over the tabs, so a tap on a tab is never taken for a drag.
                    .child(self.ipad_grip(Grab::Sheet, if compact { 24. } else { 34. }, cx))
                    .when_some(edit_bar, |d, bar| d.child(bar))
                    // The tabs across the sheet, the same space each side; the bar's transcript button puts it away.
                    .child(div().flex().pb(px(4.)).px(px(16.)).when(self.ipad_edit_header_shown() && on_transcript, |d| d.hidden()).child(self.ipad_tabs(f.w - 32.0, cx))),
            )
            .when_some(self.ipad_card_body(transcript, summary, speakers), |d, body| d.child(div().flex_1().min_h_0().flex().flex_col().px(px(6.)).child(body)))
            .when_some(typing, |d, typing| d.child(typing));
        // In a narrow window it sits on the bottom bar.
        let above = if compact { 68.0 + (f.dock_bottom() - 16.0).max(0.0) } else { 0.0 };
        div()
            .absolute()
            .left_0()
            .right_0()
            .bottom(px(above))
            .child(arrive("ipad-sheet-in", div().size_full().child(sheet), 0., 40., 0.1))
            .with_spring("ipad-sheet-h", spring(MOVE, height, dragging), |d, v| d.h(px(v)))
            .into_any_element()
    }

    /// The card that comes up under a Pencil circle: how many were caught and which, what is being said now as
    /// the command for them, and the common things to do: highlight, group, a note, a board of their own, or
    /// away. It rises from the circle's lowest point, or opens above it where there is no room below. Once a
    /// spoken command is done it shrinks to a toast in its place, with Undo (feedback 1204, item 7).
    pub(super) fn ipad_circle_card(&self, f: &Frame, cx: &mut Context<Self>) -> Option<AnyElement> {
        if let Some(toast) = self.lasso_toast(cx) {
            return Some(toast);
        }
        let (bounds, pointed) = {
            let ink = self.ink.borrow();
            if !ink.circling || ink.pointed.is_empty() {
                return None;
            }
            let v = ink.shown();
            let loop_ = ink.loops.last()?;
            let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
            for p in loop_ {
                let sx = f32::from(ink.canvas.origin.x) + (p[0] - v.x) * v.k;
                let sy = f32::from(ink.canvas.origin.y) + (p[1] - v.y) * v.k;
                (x0, y0, x1, y1) = (x0.min(sx), y0.min(sy), x1.max(sx), y1.max(sy));
            }
            ((x0, y0, x1, y1), ink.pointed.clone())
        };
        // The first few names: the line shows no more, however many are circled.
        let names: Vec<String> = pointed.iter().take(12).filter_map(|id| self.live.graph.nodes.iter().find(|n| &n.id == id)).map(|n| n.label.clone()).collect();
        let w = CIRCLE_CARD_W.min(f.w - 2.0 * f.margin);
        let floor = f.h - f.dock_bottom() - DOCK_H - 12.0;
        let below = bounds.3 + 16.0;
        let (top, rises) = if below + CIRCLE_CARD_H <= floor { (below, 18.0) } else { ((bounds.1 - 16.0 - CIRCLE_CARD_H).max(f.top() + 70.0), -18.0) };
        let left = ((bounds.0 + bounds.2) / 2.0 - w / 2.0).clamp(f.margin, f.w - f.margin - w);
        let listening = self.pipeline.listening();
        let command = self.lasso.as_ref().filter(|l| l.pointed == pointed && !matches!(l.phase, Phase::Applied { .. }));
        if let Some(l) = command {
            l.at.set((left, top));
        }
        let accent = pal().accent;
        let danger = pal().danger;
        let level = self.ipad.level;
        let dark = theme::is_dark();
        // The button a spoken command matched lights up: voice and touch are the same five things.
        let lit = command.and_then(|l| match &l.phase {
            Phase::Doing(verb) => button_for(verb),
            _ => None,
        });
        let button = move |id: &'static str, icon_name: &'static str, label: &'static str, danger: bool| {
            let on = lit == Some(id);
            div()
                .id(id)
                .flex_none()
                .h(px(44.))
                .flex()
                .items_center()
                .gap(px(7.))
                .px(px(14.))
                .rounded_full()
                .bg(if on { rgb(accent).into() } else { soft(1.) })
                .when(on, |d| d.text_color(if dark { rgb(0x0b_0b_0c) } else { rgb(pal().paper) }))
                .text_size(px(14.))
                .font_weight(FontWeight::SEMIBOLD)
                .whitespace_nowrap()
                .cursor_pointer()
                .active(|d| d.bg(soft(2.2)))
                .when(danger && !on, |d| d.text_color(rgb(pal().danger)))
                .when(danger, |d| d.ml_auto())
                .child(icon(&format!("ipad/{icon_name}")).size(px(16.)))
                .child(label)
        };
        let ids = pointed.clone();
        let failed = command.is_some_and(|l| matches!(l.phase, Phase::Failed(_)));
        let tint = if failed { danger } else { accent };
        let wave = |live: bool| {
            div().flex_none().flex().items_center().gap(px(2.5)).h(px(16.)).children((0..4).map(move |i| {
                let h = if live { 4.0 + level * 12.0 * (0.55 + 0.45 * ((i as f32) * 1.9).sin().abs()) } else { 4.0 };
                div().w(px(3.)).h(px(h.min(16.))).rounded(px(2.)).bg(rgb(accent))
            }))
        };
        let quote = |text: &str, caret: bool| div().flex_1().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().child(if caret { format!("“{text}”▍") } else { format!("“{text}”") });
        let busy = |label: &'static str| div().flex_none().flex().items_center().gap(px(6.)).font_weight(FontWeight::SEMIBOLD).whitespace_nowrap().child(Spinner::new().xsmall().color(rgb(accent).into())).child(label);
        // What is being said now is the command; it types in as the words arrive, and is never a line.
        let mut well = div()
            .flex()
            .items_center()
            .gap(px(12.))
            .px(px(14.))
            .min_h(px(52.))
            .rounded(px(16.))
            .border_1()
            .border_dashed()
            .border_color(alpha(tint, 0.45))
            .bg(alpha(tint, if dark { 0.12 } else { 0.08 }))
            .text_color(rgb(tint))
            .text_size(px(16.));
        well = match command.map(|l| (&l.phase, l.text.as_str())) {
            Some((Phase::Listening, text)) if !text.is_empty() => well.child(wave(listening)).child(quote(text, true)).child(not_kept()),
            Some((Phase::Doing(verb), text)) => well.child(wave(false)).child(quote(text, false)).child(busy(doing(verb))),
            Some((Phase::Asking, text)) => well.child(wave(false)).child(quote(text, false)).child(busy(t("lasso-asking"))),
            // Said: the words, and that they were not understood. A button's refusal has no words: why, in full.
            // Only the short "not understood" goes on one line beside the words; any longer reason (a removal said,
            // too many for the model, something not circled under it) is given in full, wrapped, below.
            Some((Phase::Failed(why), text)) if !text.is_empty() && reason_beside_words(why) => well
                .child(div().flex_none().child(icon("ipad/warn").size(px(18.))))
                .child(quote(text, false))
                .child(div().flex_none().font_weight(FontWeight::SEMIBOLD).whitespace_nowrap().child(t(why))),
            Some((Phase::Failed(why), _)) => well
                .py(px(8.))
                .child(div().flex_none().child(icon("ipad/warn").size(px(18.))))
                .child(div().flex_1().min_w_0().text_size(px(14.)).line_height(gpui_kit::relative(1.35)).font_weight(FontWeight::SEMIBOLD).child(t(why))),
            _ => well
                .child(wave(listening))
                .child(div().flex_1().min_w_0().opacity(0.75).overflow_hidden().whitespace_nowrap().text_ellipsis().child(if listening { t("ipad-say-what-to-do") } else { t("ipad-listen-to-say") }))
                .when(listening, |d| d.child(not_kept())),
        };
        // Under a command that failed, or one the model is still reading: the words it knows, and a way to put
        // someone else's speech, taken for a command, back in the transcript.
        let escape = command.filter(|l| matches!(l.phase, Phase::Failed(_) | Phase::Asking) && l.sentence.is_some()).map(|l| {
            div()
                .flex()
                .items_start()
                .gap(px(12.))
                .mt(px(-6.))
                .mx(px(2.))
                .child(div().flex_1().min_w_0().text_size(px(13.)).line_height(gpui_kit::relative(1.4)).text_color(rgb(pal().muted)).when(matches!(l.phase, Phase::Failed(_)), |d| d.child(t("lasso-try"))))
                .child(to_transcript_button("ipad-lasso-to-transcript", cx))
        });
        let mut solid = card_fill();
        solid.a = 0.96;
        let card = glass(div(), true)
            .bg(solid)
            .id("ipad-circle-card")
            .occlude()
            .w(px(w))
            .p(px(16.))
            .rounded(px(24.))
            .flex()
            .flex_col()
            .gap(px(14.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .text_size(px(14.))
                    .text_color(rgb(pal().muted))
                    .child(div().text_color(rgb(accent)).child(icon("pen/lasso").size(px(18.))))
                    .child(div().text_color(rgb(pal().text)).font_weight(FontWeight::SEMIBOLD).child(ta!("ipad-circled", n = pointed.len())))
                    .child(div().flex_1().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().child(names.join(", ")))
                    // Put away: the circle goes, the circle tool stays in hand.
                    .child(
                        div()
                            .id("ipad-circle-close")
                            .flex_none()
                            .size(px(32.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_full()
                            .cursor_pointer()
                            .hover(|d| d.bg(soft(1.)))
                            .child(icon("ipad/x").size(px(16.)))
                            .on_click(cx.listener(|this, _, _, cx| {
                                let mut ink = this.ink.borrow_mut();
                                ink.clear_circles();
                                ink.circling = true;
                                drop(ink);
                                this.lasso = None;
                                cx.notify();
                            })),
                    ),
            )
            .child(well)
            .when_some(escape, |d, escape| d.child(escape))
            .child(
                div()
                    .flex()
                    .gap(px(8.))
                    .child(button("ipad-circle-highlight", "mark", t("ipad-highlight"), false).on_click(cx.listener({
                        let ids = ids.clone();
                        move |this, _, _, cx| {
                            let ops: Vec<Op> = ids.iter().map(|id| Op::M(Ref::Id(id.clone()), "高亮".into(), None)).collect();
                            this.ipad_circle_done(&ops, cx);
                        }
                    })))
                    .child(button("ipad-circle-group", "tidy", t("ipad-group"), false).on_click(cx.listener({
                        let ids = ids.clone();
                        move |this, _, _, cx| {
                            let ops = vec![Op::G(t("ipad-group-name").to_string(), ids.iter().map(|id| Ref::Id(id.clone())).collect())];
                            this.ipad_circle_done(&ops, cx);
                        }
                    })))
                    .child(button("ipad-circle-note", "transcript", t("ipad-note"), false).on_click(cx.listener({
                        let ids = ids.clone();
                        move |this, _, window, cx| {
                            let Some(first) = ids.first().cloned() else { return };
                            let note = t("ipad-note-text").to_string();
                            this.ipad_circle_done(&[Op::K(Ref::Id(first.clone()), note.clone())], cx);
                            // The note is written straight away, in its own words.
                            let made = this.live.graph.nodes.iter().find(|n| n.label == note && n.parent.as_deref() == Some(first.as_str())).map(|n| n.id.clone());
                            if let Some(id) = made {
                                this.ink.borrow_mut().selected = Some(id.clone());
                                this.start_label(&id, window, cx);
                            }
                        }
                    })))
                    .child(button("ipad-circle-board", "crop", t("ipad-new-board"), false).on_click(cx.listener({
                        let ids = ids.clone();
                        move |this, _, _, cx| {
                            this.lasso = None;
                            this.circle_to_new_board(&ids, cx);
                        }
                    })))
                    .child(button("ipad-circle-remove", "x", t("ipad-remove"), true).on_click(cx.listener({
                        let ids = ids.clone();
                        move |this, _, _, cx| {
                            let ops: Vec<Op> = ids.iter().map(|id| Op::D(Ref::Id(id.clone()))).collect();
                            this.ipad_circle_done(&ops, cx);
                        }
                    }))),
            );
        Some(
            div()
                .absolute()
                .left(px(left))
                .top(px(top))
                .child(arrive(gpui_kit::ElementId::Name(format!("ipad-circle-card-{}", pointed.join("-")).into()), div().child(card), 0., rises, 0.08))
                .into_any_element(),
        )
    }

    /// What is circled goes onto a board of its own, as the card's button and the spoken "new board" do.
    fn circle_to_new_board(&mut self, ids: &[String], cx: &mut Context<Self>) {
        if !self.editable() || self.replay.is_some() {
            return;
        }
        let label = ids.iter().filter_map(|id| self.live.graph.nodes.iter().find(|n| &n.id == id)).map(|n| n.label.clone()).collect::<Vec<_>>().join(", ");
        self.ink.borrow_mut().clear_circles();
        if self.live.split_nodes(ids, &crate::note!("note-moved-to-new-board", t = label)) {
            self.show_new_board(cx);
        }
        self.ink.borrow_mut().circling = true;
        cx.notify();
    }

    /// The card shrunk to a toast once a spoken command is done: what it did, that the lasso is still in hand, and
    /// Undo. It stays a few seconds, or until the next circle.
    fn lasso_toast(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let l = self.lasso.as_ref()?;
        let Phase::Applied { said, undo } = &l.phase else { return None };
        let (left, top) = l.at.get();
        let p = pal();
        let dark = theme::is_dark();
        let mut solid = card_fill();
        solid.a = 0.96;
        let toast = glass(div(), true)
            .bg(solid)
            .id("ipad-lasso-toast")
            .occlude()
            .flex()
            .items_center()
            .gap(px(14.))
            .py(px(8.))
            .pl(px(16.))
            .pr(px(8.))
            .rounded(px(26.))
            .text_size(px(15.))
            .text_color(rgb(p.text))
            .child(div().flex_none().size(px(26.)).rounded_full().bg(rgb(p.accent)).text_color(if dark { rgb(0x0b_0b_0c) } else { rgb(p.paper) }).flex().items_center().justify_center().child(icon("ipad/check").size(px(16.))))
            .child(div().flex().flex_col().child(said.clone()).child(div().text_size(px(13.)).text_color(rgb(p.muted)).child(t("lasso-still-in-hand"))))
            .when(l.sentence.is_some(), |d| d.child(to_transcript_button("ipad-lasso-toast-to-transcript", cx)))
            .when(*undo, |d| {
                d.child(
                    div()
                        .id("ipad-lasso-undo")
                        .flex_none()
                        .h(px(38.))
                        .flex()
                        .items_center()
                        .gap(px(7.))
                        .px(px(14.))
                        .rounded_full()
                        .bg(soft(1.))
                        .text_size(px(14.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .cursor_pointer()
                        .active(|d| d.bg(soft(2.2)))
                        .child(icon("ipad/undo").size(px(16.)))
                        .child(t("undo"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.lasso = None;
                            this.step(false, cx);
                        })),
                )
            });
        Some(div().absolute().left(px(left)).top(px(top)).child(arrive(gpui_kit::ElementId::Name(format!("ipad-lasso-toast-{}", l.seq).into()), div().child(toast), 0., 8., 0.08)).into_any_element())
    }

    /// The command as the transcript panel shows it, in place of the faint draft line: its own colour, dashed, with
    /// the lasso, and only while the circle is there. It is never a line of the meeting.
    pub(super) fn lasso_row(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let _ = cx;
        // A button's refusal is the card's to say, not a command in the transcript.
        let l = self.lasso.as_ref().filter(|l| !matches!(l.phase, Phase::Applied { .. }) && !(matches!(l.phase, Phase::Failed(_)) && l.text.is_empty()) && self.replay.is_none())?;
        let p = pal();
        let dark = theme::is_dark();
        let failed = matches!(l.phase, Phase::Failed(_));
        let tint = if failed { p.danger } else { p.accent };
        // Everything in the row wraps within the panel's width: the words said and why they were not done, however
        // long, in any language; nothing in it is wider than the panel, so the row never is.
        let foot = |glyph: &'static str, text: String, tint: u32| {
            div().mt(px(5.)).flex().items_start().gap(px(5.)).text_size(px(12.)).line_height(gpui_kit::relative(1.4)).text_color(rgb(tint)).child(div().flex_none().pt(px(2.)).child(icon(glyph).size(px(13.)))).child(div().flex_1().min_w_0().child(text))
        };
        let words = if l.text.is_empty() {
            div().mt(px(4.)).min_w_0().text_size(px(15.)).text_color(rgb(p.faint)).child(format!("{}▍", t("ipad-say-what-to-do")))
        } else {
            div().mt(px(4.)).min_w_0().text_size(px(15.)).line_height(gpui_kit::relative(1.45)).text_color(rgb(p.text)).child(if matches!(l.phase, Phase::Listening) { format!("{}▍", l.text) } else { l.text.clone() })
        };
        let row = div()
            .id("lasso-line")
            .min_w_0()
            .overflow_hidden()
            .ml(px(26.))
            .mt(px(6.))
            .mb(px(2.))
            .px(px(12.))
            .pt(px(9.))
            .pb(px(10.))
            .rounded(px(14.))
            .border_1()
            .border_dashed()
            .border_color(alpha(tint, 0.45))
            .bg(alpha(tint, if dark { 0.12 } else { 0.08 }))
            .text_color(rgb(p.accent))
            .child(div().flex().items_center().gap(px(6.)).text_size(px(11.5)).font_weight(FontWeight::SEMIBOLD).child(icon("pen/lasso").size(px(14.))).child(t("lasso-panel-tag")))
            .child(div().ml(px(20.)).mt(px(1.)).min_w_0().text_size(px(11.5)).opacity(0.8).child(t("lasso-panel-off")))
            .child(words)
            .when_some(
                match &l.phase {
                    Phase::Doing(verb) => Some(foot(button_icon(verb), format!("→ {}", action_name(verb)), p.accent)),
                    Phase::Asking => Some(foot("pen/lasso", t("lasso-asking").to_string(), p.accent)),
                    Phase::Failed(why) => Some(foot("ipad/warn", t(why).to_string(), p.danger)),
                    _ => None,
                },
                |d, foot| d.child(foot),
            );
        Some(row.into_any_element())
    }

    /// Whether what is said now is a command for a circle rather than a line of the meeting: on the iPad, with
    /// something circled, on a board that can be changed.
    pub(super) fn circle_hears(&self) -> bool {
        if !crate::platform::ipad_layout() || !self.editable() || self.replay.is_some() {
            return false;
        }
        let ink = self.ink.borrow();
        ink.circling && !ink.pointed.is_empty()
    }

    /// The words of a command as they arrive, before its sentence is finished.
    pub(super) fn lasso_draft(&mut self, draft: alcyo_audio::Draft) {
        let pointed = self.ink.borrow().pointed.clone();
        match &mut self.lasso {
            // A late draft of a sentence already heard is not a new command.
            Some(l) if l.finished.is_some_and(|u| draft.utterance <= u) && l.pointed == pointed => {}
            Some(l) if matches!(l.phase, Phase::Listening) && l.pointed == pointed => {
                l.text = draft.text;
                l.since = Instant::now();
            }
            _ => {
                self.lasso_seq += 1;
                let at = self.lasso.as_ref().map(|l| l.at.get()).unwrap_or_default();
                self.lasso = Some(LassoCmd { text: draft.text, phase: Phase::Listening, since: Instant::now(), pointed, seq: self.lasso_seq, sentence: None, finished: None, span: None, at: Cell::new(at) });
            }
        }
    }

    /// A sentence said over a circle: read as a command and done, or asked of the model, but never written in the
    /// transcript, sent to the board model as a line, or kept in its history. Only when it was said is kept, so
    /// a replay and a video with sound are silent there.
    pub(super) fn lasso_heard(&mut self, meeting: u64, sentence: alcyo_audio::Sentence, said: Option<[u64; 2]>, speech: u64, cx: &mut Context<Self>) {
        let pointed = self.ink.borrow().pointed.clone();
        let text = sentence.text.trim().to_string();
        // Kept out of the replay's sound where it was said in the samples (said_over), not when the ear got to it.
        let [from, to] = super::said_over(said.filter(|_| self.live.clock.is_none()), self.live.now(), sentence.ended.elapsed().as_millis() as u64, sentence.seconds);
        // The next speaker's slice of the stretch of speech the last command was: from where that one ended, the gap
        // between them being the command's too. Only where both were placed by their samples.
        let placed = said.is_some() && self.live.clock.is_none();
        let tail = CircleTail { meeting, live: self.live.id().to_string(), pointed: pointed.clone(), speech, said_end: to };
        let from = if placed { circle_gap(self.circle_tail.as_ref(), &tail, from).unwrap_or(from) } else { from };
        self.circle_tail = placed.then_some(tail);
        let span = (from as f64, to as f64);
        self.live.hush(span.0, span.1, true);
        self.lasso_seq += 1;
        let seq = self.lasso_seq;
        let command = alcyo_agent::lasso::command(&text, &pointed);
        alcyo_diag::event("lasso.command", serde_json::json!({
            "utterance": sentence.utterance, "start": sentence.start, "end": sentence.start + sentence.seconds, "asr_ms": sentence.asr_ms as u64,
            "chars": text.chars().count(), "circled": pointed.len(), "verb": command.as_ref().map(|c| format!("{:?}", c.verb)),
        }));
        let at = self.lasso.as_ref().map(|l| l.at.get()).unwrap_or_default();
        let utterance = sentence.utterance;
        // A removal said is refused at once, never shown as being done; the circle and the way back to the transcript
        // stay, and the card's Remove can be tapped.
        let refused = command.as_ref().is_some_and(|c| spoken_removes(&c.verb, None));
        // No verb in it, and more circled than the model may be asked about: said, not sent cut down.
        let too_many = command.is_none() && !model_may_take(pointed.len());
        self.lasso = Some(LassoCmd {
            text: text.clone(),
            phase: if too_many {
                Phase::Failed("circle-too-many-for-model")
            } else if refused {
                Phase::Failed(SPOKEN_REMOVE)
            } else {
                command.as_ref().map_or(Phase::Asking, |c| Phase::Doing(c.verb.clone()))
            },
            since: Instant::now(),
            pointed: pointed.clone(),
            seq,
            sentence: Some((meeting, sentence, said)),
            finished: Some(utterance),
            span: Some(span),
            at: Cell::new(at),
        });
        match command {
            Some(_) if refused => {}
            // What it matched shows a moment before it is done, so voice and the buttons read as one.
            Some(command) => {
                cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(HEARD_SHOWN).await;
                    let _ = this.update(cx, |this, cx| this.lasso_do(seq, &command.verb, None, cx));
                })
                .detach();
            }
            None if too_many => {}
            None => self.session().command(seq, text, pointed),
        }
        cx.notify();
    }

    /// The model's reading of a command came back: done, or said it was not understood.
    pub(super) fn lasso_answered(&mut self, seq: u64, ops: Result<Vec<Op>, String>, cx: &mut Context<Self>) {
        if !self.lasso.as_ref().is_some_and(|l| l.seq == seq && matches!(l.phase, Phase::Asking)) {
            return;
        }
        match ops {
            Ok(ops) if !ops.is_empty() => self.lasso_do(seq, &Verb::Note(None), Some(ops), cx),
            other => {
                if let Err(e) = other {
                    eprintln!("lasso command: {e}");
                }
                if let Some(l) = self.lasso.as_mut() {
                    l.phase = Phase::Failed("lasso-not-understood");
                    l.since = Instant::now();
                }
                cx.notify();
            }
        }
    }

    /// Do a command to what is still circled, as the card's buttons do, and leave the lasso in hand. `ops` are the
    /// model's, when it was the model that read it.
    fn lasso_do(&mut self, seq: u64, verb: &Verb, ops: Option<Vec<Op>>, cx: &mut Context<Self>) {
        let Some(pointed) = self.lasso.as_ref().filter(|l| l.seq == seq).map(|l| l.pointed.clone()) else { return };
        // The circle must still be the one it was said over.
        if self.ink.borrow().pointed != pointed || !self.editable() {
            self.lasso = None;
            cx.notify();
            return;
        }
        // Spoken, a removal is not done, nor anything the model read with it: only the card's Remove removes.
        if spoken_removes(verb, ops.as_deref()) {
            if let Some(l) = self.lasso.as_mut() {
                l.phase = Phase::Failed(SPOKEN_REMOVE);
                l.since = Instant::now();
            }
            cx.notify();
            return;
        }
        let n = pointed.len();
        let text = self.lasso.as_ref().map(|l| l.text.clone()).unwrap_or_default();
        let (said, undo) = match (verb, ops) {
            (_, Some(ops)) => {
                let ops = self.session().name_command(ops, &text);
                if !self.edit_circled(ops, &pointed, cx) {
                    return;
                }
                (t("lasso-done-other").to_string(), true)
            }
            (Verb::NewBoard, None) => {
                self.circle_to_new_board(&pointed, cx);
                (t("lasso-done-new-board").to_string(), false)
            }
            (verb, None) => {
                let ops = alcyo_agent::lasso::Command { verb: verb.clone() }.ops(&pointed, t("ipad-group-name"), t("ipad-note-text"));
                let ops = self.session().name_command(ops, &text);
                if !self.edit_circled(ops, &pointed, cx) {
                    return;
                }
                (done(verb, n), true)
            }
        };
        let mut ink = self.ink.borrow_mut();
        ink.clear_circles();
        ink.circling = true;
        drop(ink);
        if let Some(l) = self.lasso.as_mut() {
            l.phase = Phase::Applied { said, undo };
            l.since = Instant::now();
        }
        cx.notify();
    }

    /// Someone else's speech was taken for a command: it goes back to being a line of the meeting, as if nothing
    /// had been circled, and anything it did is undone.
    fn lasso_to_transcript(&mut self, cx: &mut Context<Self>) {
        let Some(mut l) = self.lasso.take() else { return };
        self.lasso_seq += 1;
        if matches!(l.phase, Phase::Applied { undo: true, .. }) {
            self.step(false, cx);
        }
        if let Some((from, to)) = l.span {
            self.live.hush(from, to, false);
        }
        let mut ink = self.ink.borrow_mut();
        ink.clear_circles();
        ink.circling = true;
        drop(ink);
        if let Some((meeting, sentence, said)) = l.sentence.take() {
            alcyo_diag::event("lasso.to_transcript", serde_json::json!({ "utterance": sentence.utterance }));
            self.hear_sentence(meeting, sentence, said, cx);
        }
        cx.notify();
    }

    /// Put away a command whose circle went, a toast that has been shown long enough, or words that never became a
    /// sentence. Whether anything changed.
    pub(super) fn lasso_tick(&mut self) -> bool {
        let Some(l) = &self.lasso else { return false };
        let ink = self.ink.borrow();
        let same = ink.circling && ink.pointed == l.pointed;
        let gone = match l.phase {
            Phase::Applied { .. } => l.since.elapsed() > TOAST_SHOWN || !ink.pointed.is_empty() || !ink.circling,
            Phase::Listening => !same || l.since.elapsed() > DRAFT_KEPT,
            _ => !same,
        };
        drop(ink);
        if gone {
            self.lasso = None;
        }
        gone
    }
    /// A button on the circle card did its work: the board changes, and the circle goes, the Pencil still
    /// holding the circle tool for the next.
    fn ipad_circle_done(&mut self, ops: &[Op], cx: &mut Context<Self>) {
        let pointed = self.ink.borrow().pointed.clone();
        self.lasso = None;
        if !self.edit_circled(ops.to_vec(), &pointed, cx) {
            return;
        }
        let mut ink = self.ink.borrow_mut();
        ink.clear_circles();
        ink.circling = true;
        drop(ink);
        cx.notify();
    }
}

impl Workbench {
    /// A command over the circle, held to it as every way of giving one is and made under the board's own lock
    /// (`Session::edit_circled`), so the check is of the board it changes. Whether it was made. One that would take
    /// off something not circled is not done, any of it: the card says so, with the circle still there to circle the
    /// rest too. One with nothing left to make changes nothing, and says so when it was said.
    fn edit_circled(&mut self, ops: Vec<Op>, pointed: &[String], cx: &mut Context<Self>) -> bool {
        if !self.editable() {
            return false;
        }
        match self.session().edit_circled(ops, pointed) {
            Ok(graph) => {
                self.board_edited(graph, cx);
                true
            }
            Err(alcyo_agent::lasso::Circled::Uncircled(_)) => {
                let refused = Phase::Failed("circle-remove-uncircled");
                match self.lasso.as_mut() {
                    Some(l) => {
                        l.phase = refused;
                        l.since = Instant::now();
                    }
                    None => {
                        self.lasso_seq += 1;
                        let seq = self.lasso_seq;
                        self.lasso = Some(LassoCmd { text: String::new(), phase: refused, since: Instant::now(), pointed: pointed.to_vec(), seq, sentence: None, finished: None, span: None, at: Cell::new(Default::default()) });
                    }
                }
                cx.notify();
                false
            }
            Err(_) => {
                if let Some(l) = self.lasso.as_mut() {
                    l.phase = Phase::Failed("lasso-not-understood");
                    l.since = Instant::now();
                }
                cx.notify();
                false
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Seen: "不要把这项删除" removed what was circled, unasked. Spoken, no removal is done: not the word for it, not
    /// a removal the model read, alone or with other changes. Everything else said is done as before.
    /// A topic and ten notes circled at once on the iPad (QA, 3cc2c43): all eleven stay circled for the card, none
    /// dropped; the model is not asked about them, and nothing is cut to make it fit. On the desktop, where the
    /// next line points at what is circled, the latest eight as before.
    #[test]
    fn a_circle_on_the_ipad_keeps_all_it_took_in() {
        let eleven: Vec<String> = (1..=11).map(|i| format!("n{i}")).collect();
        let mut ipad = eleven.clone();
        keep_circled(&mut ipad, true);
        assert_eq!(ipad, eleven);
        assert!(!model_may_take(ipad.len()));
        let mut desktop = eleven.clone();
        keep_circled(&mut desktop, false);
        assert_eq!(desktop, eleven[3..].to_vec());
        assert!(model_may_take(desktop.len()) && model_may_take(1) && !model_may_take(9));
        assert_ne!(crate::i18n::t("circle-too-many-for-model"), "circle-too-many-for-model");
    }

    /// Seen: a removal said, refused, its reason ran past the card and the transcript panel. A long reason is never put
    /// on one line beside the words.
    #[test]
    fn a_long_reason_is_wrapped_not_put_beside_the_words() {
        assert!(reason_beside_words("lasso-not-understood"));
        for long in [SPOKEN_REMOVE, "circle-too-many-for-model", "circle-remove-uncircled"] {
            assert!(!reason_beside_words(long), "{long}");
        }
    }

    #[test]
    fn a_removal_spoken_is_never_done() {
        let d = |id: &str| Op::D(Ref::Id(id.into()));
        let mark = Op::M(Ref::Id("n1".into()), "高亮".into(), None);
        assert!(spoken_removes(&Verb::Remove, None));
        assert!(spoken_removes(&Verb::Note(None), Some(&[d("n1")])));
        assert!(spoken_removes(&Verb::Note(None), Some(&[mark.clone(), d("n2")])), "mixed: none of it");
        assert!(!spoken_removes(&Verb::Note(None), Some(&[mark])));
        assert!(!spoken_removes(&Verb::Group, None));
        assert!(!spoken_removes(&Verb::NewBoard, None));
        assert!(!spoken_removes(&Verb::Mark("高亮"), None));
        assert_ne!(crate::i18n::t(SPOKEN_REMOVE), SPOKEN_REMOVE);
        // However "不要把这项删除" is read, it removes nothing: taken for Remove, refused; not taken for a command (as it
        // ought to be), nothing to do or the model's reading, whose removals are refused above.
        if let Some(c) = alcyo_agent::lasso::command("不要把这项删除", &["n1".into()]) {
            let ops = c.ops(&["n1".into()], "G", "N");
            assert!(!spoken_removes(&Verb::Note(None), Some(&ops)) || spoken_removes(&c.verb, None), "{:?} would remove, unrefused", c.verb);
        }
    }

    fn tail(speech: u64, said_end: u64) -> CircleTail {
        CircleTail { meeting: 1, live: "m".into(), pointed: vec!["a".into(), "b".into()], speech, said_end }
    }

    /// The next speaker's slice of the same stretch of speech keeps the gap before it out too (seen: [0, 310] and
    /// [520, 4928]), from where the last ended; so too when listening stopped before it came, as it is the same stretch.
    #[test]
    fn a_sentences_next_slice_keeps_the_gap_before_it_out_too() {
        assert_eq!(circle_gap(Some(&tail(7, 310)), &tail(7, 4928), 520), Some(310));
    }

    /// Anything else keeps only its own stretch: no command before, another stretch of speech (the next utterance,
    /// another listening or ear), another circle or meeting, or slices that touch.
    #[test]
    fn a_command_not_the_next_slice_of_the_last_keeps_only_its_own_stretch() {
        let last = tail(7, 310);
        let now = tail(7, 4928);
        assert_eq!(circle_gap(None, &now, 520), None);
        assert_eq!(circle_gap(Some(&last), &tail(8, 4928), 520), None, "another stretch of speech");
        assert_eq!(circle_gap(Some(&last), &CircleTail { pointed: vec!["c".into()], ..now.clone() }, 520), None, "another circle");
        assert_eq!(circle_gap(Some(&last), &CircleTail { meeting: 2, ..now.clone() }, 520), None, "another meeting heard");
        assert_eq!(circle_gap(Some(&last), &CircleTail { live: "n".into(), ..now.clone() }, 520), None, "another meeting shown");
        assert_eq!(circle_gap(Some(&last), &now, 310), None, "nothing between");
    }
}
