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
    /// What was circled when it was said, and which circle that was: an answer for it does nothing to another.
    pub(super) pointed: Vec<String>,
    circle: super::ipad_circle_edit::CircleKey,
    pub(super) seq: u64,
    /// The sentence and its meeting, to be a line after all when someone else's speech was taken for a command.
    sentence: Option<(u64, alcyo_audio::Sentence, Option<[u64; 2]>)>,
    /// The stretch of speech whose sentence was heard: a late draft of it is not a new command.
    finished: Option<usize>,
    /// The place kept in the transcript for the sentence, should it be added after all.
    held: Option<Held>,
    /// When it was said, on the meeting's clock, kept out of the replay's sound.
    span: Option<(f64, f64)>,
    /// Where the card was, for the toast that takes its place.
    pub(super) at: Cell<(f32, f32)>,
    /// Its words were taken once into the typed request ([`Workbench::take_voice_draft`]): never again, even after
    /// that request is cancelled.
    drafted: bool,
}

/// The place kept in a meeting's transcript for a sentence taken as a command over a circle (`Live::hold_line`): in
/// which meeting and on which page, its line's id, and when it was said, written only once it is added.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Held {
    pub(super) live: String,
    pub(super) page: usize,
    pub(super) id: String,
    pub(super) said: [u64; 2],
}

/// Where undo stood just after a command over a circle changed the board, in which meeting: its Undo, or adding its
/// sentence to the transcript, takes back that change only while it is still the last (`Live::undo_mark`).
#[derive(Clone, Debug, PartialEq)]
pub(super) struct UndoMark {
    live: String,
    mark: u64,
}

/// Whether undo would take back the command's change and nothing else: the same meeting, and no change, undo or redo
/// since, of the board or the transcript, by hand or by the model. The undo stack's depth alone would not tell a
/// later change undone from none.
fn undo_still_last(mark: &UndoMark, live: &str, now: u64) -> bool {
    mark.live == live && mark.mark == now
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

impl LassoCmd {
    /// Only a draft's words so far: no sentence heard, nothing done.
    pub(super) fn drafted_only(&self) -> bool {
        self.sentence.is_none() && matches!(self.phase, Phase::Listening)
    }
}

pub(super) enum Phase {
    /// The words are arriving.
    Listening,
    /// Read as one of the known things to do, about to be done.
    Doing(Verb),
    /// Done: the toast says what, and how Undo can take it back, if it can.
    Applied { said: String, undo: Option<UndoMark> },
    /// Not done, and why (a message id): no verb in it was known (`NOT_UNDERSTOOD`, which the model is never asked to
    /// guess: its words can be taken into the typed request instead), a removal was said, or it would have taken off
    /// something not circled. The circle stays.
    Failed(&'static str),
}

/// Why a spoken command that would remove was refused: only the card's Remove, tapped, removes.
pub(super) const SPOKEN_REMOVE: &str = "lasso-remove-tap";
/// A sentence said over a circle with no verb known in it: not done, and the model not asked.
const NOT_UNDERSTOOD: &str = "lasso-not-understood";

/// Whether a spoken command's words may go into the typed request as its draft: one not understood (no verb known in
/// it, so nothing was done), said in this meeting over this very circle (the same round and page, the same things),
/// and not taken before.
pub(super) fn voice_draft_holds(phase: &Phase, drafted: bool, said_in: Option<u64>, circle: (super::ipad_circle_edit::CircleKey, &[String]), meeting: u64, now: (super::ipad_circle_edit::CircleKey, &[String])) -> bool {
    !drafted && matches!(phase, Phase::Failed(why) if *why == NOT_UNDERSTOOD) && said_in == Some(meeting) && circle == now
}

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
        Verb::Join => Some("ipad-circle-join"),
        Verb::Note(_) => Some("ipad-circle-note"),
        Verb::NewBoard => Some("ipad-circle-board"),
        Verb::Remove => Some("ipad-circle-remove"),
        Verb::Mark(_) => None,
    }
}

fn button_icon(verb: &Verb) -> &'static str {
    match verb {
        Verb::Mark(_) => "ipad/mark",
        Verb::Group => "ipad/group",
        Verb::Join => "ipad/merge",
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
        Verb::Join => t("ipad-join"),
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
        Verb::Join => t("ipad-join"),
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
        Verb::Join => t("ipad-join").to_string(),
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

/// "Type what to change…": opens the request, and the keyboard with it, only when tapped; never Voice. The card's own
/// first offer, and again under a command that failed; `least` is how narrow it may get.
fn circle_type_button(least: Pixels, cx: &Context<Workbench>) -> gpui_kit::Stateful<gpui_kit::Div> {
    div()
        .id("ipad-circle-type")
        .flex_1()
        .min_w(least)
        .h(px(44.))
        .flex()
        .items_center()
        .gap(px(10.))
        .text_color(rgb(pal().accent))
        .cursor_pointer()
        .child(div().flex_none().child(icon("ipad/keyboard").size(px(18.))))
        .child(div().flex_1().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().font_weight(FontWeight::SEMIBOLD).child(t("circle-edit-open")))
        .on_click(cx.listener(|this, _, window, cx| this.open_circle_edit(window, cx)))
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
/// The circle card less its row of buttons: padding, the head, the field and the gaps between them.
const CIRCLE_CARD_BASE: f32 = 144.0;
/// A narrow window's newest line over its bottom bar, with its speaker, and the space under it: at most this tall.
const COMPACT_LAST_H: f32 = 80.0;
/// A button on the circle card: a whole finger's height, and the space between two.
const CIRCLE_BUTTON_H: f32 = 44.0;
const CIRCLE_BUTTON_GAP: f32 = 8.0;
/// The row under a failed command ([`circle_escape`]) after the card's gap less the row's pull up: typing what to
/// change, a finger's height, or Add to transcript alone.
const CIRCLE_ESCAPE_GAP: f32 = 14.0 - 6.0;
const CIRCLE_ESCAPE_RETRY_H: f32 = 44.0;
const CIRCLE_ESCAPE_SAID_H: f32 = 32.0;

/// How wide a button on the circle card is with `label`: its padding, icon and gap, and the words at 14 pt
/// semibold, a Han or kana character as a square, other letters at about six tenths of one. A little wider than
/// drawn, never narrower, so what is worked out from it is never short.
pub(super) fn circle_button_w(label: &str) -> f32 {
    let words: f32 = label.chars().map(|c| if c as u32 >= 0x2e80 { 14.5 } else { 8.6 }).sum();
    14.0 * 2.0 + 16.0 + 7.0 + words
}

/// How many rows the circle card's buttons take in `inner` points, each to the next row when it does not fit.
pub(super) fn circle_button_rows(inner: f32, labels: &[&str]) -> usize {
    let (mut rows, mut used) = (1, 0.0_f32);
    for w in labels.iter().map(|l| circle_button_w(l)) {
        let need = if used == 0.0 { w } else { used + CIRCLE_BUTTON_GAP + w };
        if need > inner && used > 0.0 {
            rows += 1;
            used = w;
        } else {
            used = need;
        }
    }
    rows
}

/// Whether a narrow window's newest line gives way to the circle card: only while there is one, and only when the
/// card would not have its whole height between the bars over it (`least`) and that line (`with_line`).
pub(super) fn last_line_gives_way(card_up: bool, card_h: f32, least: f32, with_line: f32) -> bool {
    card_up && with_line - least < card_h
}

/// How tall the circle card is `w` wide with these buttons, and the row under a failed command when it offers one
/// (`offer`, as [`circle_escape`] gives it): without it the buttons were pushed out of a card no taller, to be scrolled
/// to though there was room under it.
pub(super) fn circle_card_h(w: f32, labels: &[&str], offer: Option<(bool, bool)>) -> f32 {
    let rows = circle_button_rows(w - 32.0, labels) as f32;
    let escape = match offer {
        Some((true, _)) => CIRCLE_ESCAPE_GAP + CIRCLE_ESCAPE_RETRY_H,
        Some((false, true)) => CIRCLE_ESCAPE_GAP + CIRCLE_ESCAPE_SAID_H,
        _ => 0.0,
    };
    CIRCLE_CARD_BASE + rows * CIRCLE_BUTTON_H + (rows - 1.0) * CIRCLE_BUTTON_GAP + escape
}

/// What the circle card offers under its command: to try again (type what to change, the words said taken into it once,
/// or Voice for the next sentence) when it failed and Voice is not on again, and to put the words back in the
/// transcript when it was said and has failed. None for nothing to offer. A refusal of a button's has words of none, and still
/// offers the way on, so the card never holds only its refusal.
pub(super) fn circle_escape(failed: bool, voice: bool, said: bool) -> Option<(bool, bool)> {
    let retry = failed && !voice;
    let said = said && failed;
    (retry || said).then_some((retry, said))
}

/// Where the circle card goes for a circle spanning `top`..`bottom` on screen, `h` tall, between `least` (under the
/// bars) and `floor` (above the dock, the transcript sheet or its newest line): under the circle where it fits, else
/// over it, else at the top or the foot of the room, whichever covers less of the circle. Its top, which way it rises
/// in, and the most it may be tall: less than `h` only on a screen too short for it, where it scrolls.
/// A circle partly or wholly outside the room (the board zoomed or the window made smaller) still has the card in it.
pub(super) fn circle_card_place(top: f32, bottom: f32, h: f32, least: f32, floor: f32) -> (f32, f32, f32) {
    let room = (floor - least).max(CIRCLE_BUTTON_H * 2.0);
    let h = h.min(room);
    let (high, low) = (least, (floor - h).max(least));
    if bottom + 16.0 + h <= floor {
        return ((bottom + 16.0).clamp(high, low), 18.0, h);
    }
    if top - 16.0 - h >= least {
        return ((top - 16.0 - h).clamp(high, low), -18.0, h);
    }
    let covered = |at: f32| ((at + h).min(bottom) - at.max(top)).max(0.0);
    if covered(low) < covered(high) { (low, 18.0, h) } else { (high, -18.0, h) }
}

/// How far up from a narrow window's foot its bar (`bar` tall) and what is over it reach: the transcript's sheet
/// (`sheet` tall, the keyboard in it) when it is out, else the newest line when it shows.
pub(super) fn compact_cover(bar: f32, sheet: Option<f32>, last_line: bool) -> f32 {
    bar + match sheet {
        Some(sheet) => sheet,
        None if last_line => COMPACT_LAST_H,
        None => 0.0,
    }
}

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
            None => self.ipad_sheet_rest(f),
        }
    }

    /// The height the transcript's sheet rests at, at the detent nearest where it was left, whether or not it is being
    /// dragged now: what the board makes room for, so a drag does not fit it again at every frame.
    pub(super) fn ipad_sheet_rest(&self, f: &Frame) -> f32 {
        super::ipad::sheet_rest(self.ipad.sheet, f.detents())
    }

    /// What the circle card offers under a failed command for what is circled ([`circle_escape`]): as it draws it, and
    /// as tall as it is made for it.
    fn circle_offer(&self, pointed: &[String]) -> Option<(bool, bool)> {
        let command = self.lasso.as_ref().filter(|l| l.pointed == pointed && !matches!(l.phase, Phase::Applied { .. }));
        let failed = command.is_some_and(|l| matches!(l.phase, Phase::Failed(_)));
        let voice = super::ipad_circle_edit::hears_voice(self.circle_voice, self.circle_key(), pointed) && self.voice_take.armed();
        circle_escape(failed, voice, command.is_some_and(|l| l.sentence.is_some()))
    }

    /// The circle card's width, its buttons' words, how tall it is, and the room it has: under the bars, and clear of what is along
    /// the bottom: the dock; in a narrow window its bar and, over it, the transcript's sheet when it is out, or its
    /// newest line when it is away and leaves the card room ([`Workbench::last_line_hidden`]). The card is drawn over
    /// the sheet too, so it is never hidden by it: where above the sheet is too short for it whole, it comes down over
    /// the sheet as far as the bar or the keyboard, its words and buttons shown rather than a sliver of it.
    fn circle_card_room(&self, f: &Frame, pointed: &[String]) -> (f32, [&'static str; 6], f32, f32, f32) {
        let w = CIRCLE_CARD_W.min(f.w - 2.0 * f.margin);
        let rename = one_of_its_own(&self.live.graph, pointed);
        let labels = [t("ipad-highlight"), t("ipad-group"), t(if rename { "ipad-rename" } else { "ipad-join" }), t("ipad-note"), t("ipad-new-board"), t("ipad-remove")];
        let h = circle_card_h(w, &labels, self.circle_offer(pointed));
        let least = f.top() + 70.0;
        let floor = if matches!(f.mode, Mode::Compact { .. }) {
            let bar = 68.0 + (f.dock_bottom() - 16.0).max(0.0);
            let over_bar = if self.side_shown() {
                let sheet = self.ipad_sheet_height(f) + f.keyboard;
                if f.h - bar - sheet - 12.0 - least >= h { sheet } else { f.keyboard }
            } else if self.has_last_line() && !last_line_gives_way(true, h, least, f.h - bar - COMPACT_LAST_H - 12.0) {
                COMPACT_LAST_H
            } else {
                0.0
            };
            f.h - bar - over_bar - 12.0
        } else {
            f.h - f.dock_bottom() - DOCK_H - 12.0
        };
        (w, labels, h, least, floor)
    }

    /// How far up from a narrow window's foot what lies over the board reaches: its bar and, over it, the transcript's
    /// sheet (the keyboard in it) or the newest line. None in a wider window, whose board keeps clear of its dock and
    /// panels already ([`compact_cover`]). The selection's bar and the card written in keep above it where they fit.
    pub(super) fn compact_covered(&self, f: &Frame) -> Option<f32> {
        if !matches!(f.mode, Mode::Compact { .. }) {
            return None;
        }
        let bar = 68.0 + (f.dock_bottom() - 16.0).max(0.0);
        let sheet = self.side_shown().then(|| self.ipad_sheet_height(f) + f.keyboard);
        Some(compact_cover(bar, sheet, self.has_last_line() && !self.last_line_hidden(f)))
    }

    /// Whether a narrow window has a newest line to show over its bar.
    fn has_last_line(&self) -> bool {
        self.draft.is_some() || self.live.lines.iter().any(|l| !l["manual"].as_bool().unwrap_or(false) && !alcyo_meetings::is_gone(l))
    }

    /// Whether a narrow window's newest line is put away for now: while the circle card is up on a screen too short
    /// for both. Otherwise, and once the circle goes, it shows as ever.
    pub(super) fn last_line_hidden(&self, f: &Frame) -> bool {
        if self.writing_note() {
            return false;
        }
        let pointed = {
            let ink = self.ink.borrow();
            if !ink.circling || ink.pointed.is_empty() || ink.loops.is_empty() {
                return false;
            }
            ink.pointed.clone()
        };
        let (_, _, h, least, _) = self.circle_card_room(f, &pointed);
        let bar = 68.0 + (f.dock_bottom() - 16.0).max(0.0);
        last_line_gives_way(true, h, least, f.h - bar - COMPACT_LAST_H - 12.0)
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
            .child(div().flex_1().min_w_0().h_full().child(crate::scribble::field_fill(&self.input, Input::new(&self.input).appearance(false))))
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
        // Typing in it, it is shown above the keyboard, its field with it; only for its own field, so a rename or
        // another alert's does not move it.
        let typing_here = gpui_kit::Focusable::focus_handle(self.input.read(cx), cx).is_focused(window);
        let r = if typing_here && moving.is_none() && !resizing { panels::above_keyboard(r, f.h, f.keyboard, s.top, f.top() + 8.0) } else { r };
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
        // A note being written from it: its field is by what it goes under, and the card is away until it is done.
        if self.writing_note() {
            return None;
        }
        let (bounds, pointed) = {
            let ink = self.ink.borrow();
            if !ink.circling || ink.pointed.is_empty() {
                return None;
            }
            if ink.adding {
                let n = ink.pointed.len();
                drop(ink);
                return Some(self.circle_adding_bar(f, n, cx));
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
        let (w, labels, h, least, floor) = self.circle_card_room(f, &pointed);
        let join_label = labels[2];
        let (top, rises, most) = circle_card_place(bounds.1, bounds.3, h, least, floor);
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
        let may_add = self.circle_may_add(&pointed);
        let plain = group_is_plain(&self.live.graph, &pointed);
        let key = self.circle_key();
        // On while it waits for the command; off again once it has had it, tapped again for another.
        let voice = super::ipad_circle_edit::hears_voice(self.circle_voice, key, &pointed) && self.voice_take.armed();
        // Speech as the command for this circle is chosen here, and only for it; chosen again, it is the meeting's.
        let voice_chip = |on: bool| {
            div()
                .id("ipad-circle-voice")
                .flex_none()
                .h(px(32.))
                .px(px(10.))
                .flex()
                .items_center()
                .gap(px(6.))
                .rounded(px(16.))
                .text_size(px(13.))
                .cursor_pointer()
                .when(on, |d| d.bg(alpha(accent, 0.18)))
                .child(icon("ipad/waveform").size(px(15.)))
                .child(t("ipad-circle-voice"))
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.circle_voice = if on { None } else { Some(key) };
                    // From now, by when speech was said: none said before counts, queued or late.
                    this.voice_take = if on { super::ipad_circle_edit::VoiceTake::Off } else { super::ipad_circle_edit::VoiceTake::Armed { at: this.live.now(), before: None } };
                    cx.notify();
                }))
        };
        let failed = command.is_some_and(|l| matches!(l.phase, Phase::Failed(_)));
        let tint = if failed && !voice { danger } else { accent };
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
            // Said: the words, and that they were not understood. A button's refusal has no words: why, in full. Voice
            // tapped again since, it listens as before (below). Only the short "not understood" goes on one line beside
            // the words; any longer reason (a removal said, too many for the model, something not circled under it) is
            // given in full, wrapped, below.
            Some((Phase::Failed(why), text)) if !text.is_empty() && !voice && reason_beside_words(why) => well
                .child(div().flex_none().child(icon("ipad/warn").size(px(18.))))
                .child(quote(text, false))
                .child(div().flex_none().font_weight(FontWeight::SEMIBOLD).whitespace_nowrap().child(t(why))),
            Some((Phase::Failed(why), _)) if !voice => well
                .py(px(8.))
                .child(div().flex_none().child(icon("ipad/warn").size(px(18.))))
                .child(div().flex_1().min_w_0().text_size(px(14.)).line_height(gpui_kit::relative(1.35)).font_weight(FontWeight::SEMIBOLD).child(t(why))),
            // Speech asked to be the command for this circle: as before.
            _ if voice => well
                .child(wave(listening))
                .child(div().flex_1().min_w_0().opacity(0.75).overflow_hidden().whitespace_nowrap().text_ellipsis().child(if listening { t("ipad-say-what-to-do") } else { t("ipad-listen-to-say") }))
                .when(listening, |d| d.child(not_kept()))
                .child(voice_chip(true)),
            // Else the first thing offered is to type what to do; the keyboard comes only when it is tapped, and what
            // anyone says goes on being the meeting's.
            _ => well
                .child(circle_type_button(px(0.), cx))
                .child(voice_chip(false)),
        };
        // Under a command that failed: what can be done instead, typing what to change or Voice for the next sentence,
        // each only when tapped (the keyboard, a request); and under one the model is still reading too, a way to
        // put someone else's speech, taken for a command, back in the transcript. No more saying what to say.
        let offer = self.circle_offer(&pointed);
        let retry = offer.is_some_and(|(retry, _)| retry);
        let chip = retry.then(|| voice_chip(false));
        // Under a failure, as wide as its words need at least, the row wrapping before it is any narrower.
        let type_button = retry.then(|| circle_type_button(px(120.), cx));
        let escape = offer.map(|(_, said)| {
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(10.))
                .mt(px(-6.))
                .mx(px(2.))
                .child(div().flex_1().min_w_0().flex().items_center().gap(px(10.)).children(type_button).children(chip))
                .when(said, |d| d.child(to_transcript_button("ipad-lasso-to-transcript", cx)))
        });
        let mut solid = card_fill();
        solid.a = 0.96;
        let card = glass(div(), true)
            .bg(solid)
            .id("ipad-circle-card")
            .occlude()
            .w(px(w))
            .max_h(px(most))
            .overflow_y_scroll()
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
                    .child(div().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().text_color(rgb(pal().text)).font_weight(FontWeight::SEMIBOLD).child(ta!("ipad-circled", n = pointed.len())))
                    .child(div().flex_1().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().child(names.join(", ")))
                    // Add to selection: the card goes, what is circled stays lit, and the next circle adds to it. A
                    // whole finger's height, its words giving way before its plus in a narrow card; the head no taller
                    // for it. Waits while speech or typing is about what is circled.
                    .child(
                        div()
                            .id("ipad-circle-add")
                            .min_w(px(44.))
                            .h(px(44.))
                            .my(px(-6.))
                            .px(px(12.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .gap(px(6.))
                            .overflow_hidden()
                            .rounded_full()
                            .bg(soft(1.))
                            .text_color(rgb(pal().text))
                            .font_weight(FontWeight::SEMIBOLD)
                            .map(|d| if may_add { d.cursor_pointer().active(|d| d.bg(soft(2.2))) } else { d.opacity(0.4) })
                            .child(div().flex_none().child(icon("ipad/plus").size(px(16.))))
                            .child(div().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().child(t("ipad-circle-add")))
                            .on_click(cx.listener(|this, _, _, cx| {
                                cx.stop_propagation();
                                let pointed = this.ink.borrow().pointed.clone();
                                if pointed.is_empty() || !this.circle_may_add(&pointed) {
                                    return;
                                }
                                // Speech is the meeting's again while adding, and after: Voice is tapped again for
                                // the whole selection.
                                this.circle_voice = None;
                                this.voice_take = super::ipad_circle_edit::VoiceTake::Off;
                                this.ink.borrow_mut().adding = true;
                                cx.notify();
                            })),
                    )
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
            // The buttons go on to the next row rather than off the card, in any language and window.
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(CIRCLE_BUTTON_GAP))
                    .child(button("ipad-circle-highlight", "mark", t("ipad-highlight"), false).on_click(cx.listener({
                        let ids = ids.clone();
                        move |this, _, _, cx| {
                            let ops: Vec<Op> = ids.iter().map(|id| Op::M(Ref::Id(id.clone()), "高亮".into(), None)).collect();
                            this.ipad_circle_done(&ops, cx);
                        }
                    })))
                    // Plain text shows no group: the button is not offered for it (One topic is), rather than make one
                    // that shows nothing.
                    .when(!plain, |d| d.child(button("ipad-circle-group", "group", t("ipad-group"), false).on_click(cx.listener({
                        let ids = ids.clone();
                        move |this, _, _, cx| {
                            // A group of its own each time: not the last one made, nor any of that name.
                            let name = alcyo_agent::lasso::fresh_group_name(&this.live.graph, t("ipad-group-name"));
                            let ops = vec![Op::G(name, ids.iter().map(|id| Ref::Id(id.clone())).collect())];
                            this.ipad_circle_done(&ops, cx);
                        }
                    }))))
                    // Two or more things of their own made one topic, named first, with an outline of what it makes.
                    // One thing of its own (a title and all under it) is renamed there instead.
                    .child(button("ipad-circle-join", "merge", join_label, false).on_click(cx.listener({
                        let ids = ids.clone();
                        move |this, _, window, cx| this.open_join(ids.clone(), None, window, cx)
                    })))
                    .child(button("ipad-circle-note", "transcript", t("ipad-note"), false).on_click(cx.listener({
                        let ids = ids.clone();
                        // Only a draft: the note is written in the field and put there by its check or Return, under
                        // the first thing circled; nothing is on the board before.
                        move |this, _, window, cx| {
                            let Some(first) = ids.first().cloned() else { return };
                            this.lasso = None;
                            this.start_note(&first, window, cx);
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
            .when(undo.is_some(), |d| {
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
                            if let Some(Phase::Applied { undo: Some(mark), .. }) = this.lasso.take().map(|l| l.phase) {
                                this.undo_command(&mark, cx);
                            }
                            cx.notify();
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
        // Typing a request, speech is the meeting's.
        if self.circle_edit.is_some() || self.join.is_some() {
            return false;
        }
        let ink = self.ink.borrow();
        let key = (ink.circle_round, self.live.page());
        ink.circling && !ink.adding && super::ipad_circle_edit::hears_voice(self.circle_voice, key, &ink.pointed)
    }

    /// Whether the card's Add to selection may be tapped ([`super::ipad_circle_edit::may_add`]): not while a command
    /// said over this circle is arriving with Voice on, or matched and about to be done, nor while a request or one
    /// topic's name is being typed.
    fn circle_may_add(&self, pointed: &[String]) -> bool {
        let voice = super::ipad_circle_edit::hears_voice(self.circle_voice, self.circle_key(), pointed) && self.voice_take.armed();
        let busy = self.lasso.as_ref().is_some_and(|l| {
            l.pointed == pointed && match l.phase {
                Phase::Doing(_) => true,
                Phase::Listening => voice,
                _ => false,
            }
        });
        super::ipad_circle_edit::may_add(busy, self.circle_edit.is_some() || self.join.is_some())
    }

    /// While adding to what is circled, in place of the card: a bar under the top bars saying so, with how many are
    /// circled, and Cancel to have the card back as it was. The circle stays lit on the board under it.
    fn circle_adding_bar(&self, f: &Frame, n: usize, cx: &mut Context<Self>) -> AnyElement {
        let w = 440f32.min(f.w - 2.0 * f.margin);
        let accent = pal().accent;
        let bar = glass(div(), true)
            .id("ipad-circle-adding")
            .occlude()
            .w(px(w))
            .h(px(56.))
            .pl(px(16.))
            .pr(px(6.))
            .rounded(px(28.))
            .flex()
            .items_center()
            .gap(px(10.))
            .text_size(px(14.))
            .child(div().flex_none().text_color(rgb(accent)).child(icon("pen/lasso").size(px(18.))))
            .child(div().flex_1().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().font_weight(FontWeight::SEMIBOLD).child(ta!("ipad-circle-adding", n = n)))
            .child(
                div()
                    .id("ipad-circle-adding-cancel")
                    .flex_none()
                    .h(px(44.))
                    .px(px(14.))
                    .flex()
                    .items_center()
                    .rounded_full()
                    .bg(soft(1.))
                    .active(|d| d.bg(soft(2.2)))
                    .cursor_pointer()
                    .whitespace_nowrap()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(t("cancel"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        this.ink.borrow_mut().adding = false;
                        cx.notify();
                    })),
            );
        div()
            .absolute()
            .left(px((f.w - w) / 2.0))
            .top(px(f.top() + 70.0))
            .child(arrive("ipad-circle-adding-in", div().child(bar), 0., -12., 0.))
            .into_any_element()
    }

    /// The words of a command as they arrive, before its sentence is finished.
    pub(super) fn lasso_draft(&mut self, draft: alcyo_audio::Draft) {
        let pointed = self.ink.borrow().pointed.clone();
        let circle = self.circle_key();
        match &mut self.lasso {
            // A late draft of a sentence already heard is not a new command.
            Some(l) if l.finished.is_some_and(|u| draft.utterance <= u) && l.circle == circle => {}
            Some(l) if matches!(l.phase, Phase::Listening) && l.circle == circle => {
                l.text = draft.text;
                l.since = Instant::now();
            }
            _ => {
                self.lasso_seq += 1;
                let at = self.lasso.as_ref().map(|l| l.at.get()).unwrap_or_default();
                self.lasso = Some(LassoCmd { text: draft.text, phase: Phase::Listening, since: Instant::now(), pointed, circle, seq: self.lasso_seq, sentence: None, finished: None, held: None, span: None, at: Cell::new(at), drafted: false });
            }
        }
    }

    /// A sentence said over a circle: read as a command and done when its verb is known here, refused when it would
    /// remove, and else only shown, with nothing done and no model asked to guess (its words can be taken into the
    /// typed request, [`Workbench::take_voice_draft`]); never written in the transcript, sent to the board model as a
    /// line, or kept in its history. Only when it was said is kept, so
    /// a replay and a video with sound are silent there.
    pub(super) fn lasso_heard(&mut self, meeting: u64, sentence: alcyo_audio::Sentence, said: Option<[u64; 2]>, speech: u64, cx: &mut Context<Self>) {
        let pointed = self.ink.borrow().pointed.clone();
        let text = sentence.text.trim().to_string();
        // Kept out of the replay's sound where it was said in the samples (said_over), not when the ear got to it.
        let [from, to] = super::said_over(said.filter(|_| self.live.clock.is_none()), self.live.now(), sentence.ended.elapsed().as_millis() as u64, sentence.seconds);
        // Its place in the transcript, kept now, so the lines after it stay after it if it is added after all.
        let held = self.live.hold_line().map(|id| Held { live: self.live.id().to_string(), page: self.live.page(), id, said: [from, to] });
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
        self.lasso = Some(LassoCmd {
            text: text.clone(),
            phase: if refused {
                Phase::Failed(SPOKEN_REMOVE)
            } else {
                command.as_ref().map_or(Phase::Failed(NOT_UNDERSTOOD), |c| Phase::Doing(c.verb.clone()))
            },
            since: Instant::now(),
            pointed: pointed.clone(),
            circle: self.circle_key(),
            seq,
            sentence: Some((meeting, sentence, said)),
            finished: Some(utterance),
            held,
            span: Some(span),
            at: Cell::new(at),
            drafted: false,
        });
        match command {
            Some(_) if refused => {}
            // What it matched shows a moment before it is done, so voice and the buttons read as one.
            Some(command) => {
                cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(HEARD_SHOWN).await;
                    let _ = this.update(cx, |this, cx| this.lasso_do(seq, &command.verb, cx));
                })
                .detach();
            }
            // Not known here: shown with its words, nothing done; the model is not asked to guess what it means.
            None => {}
        }
        cx.notify();
    }

    /// Do a command to what is still circled, as the card's buttons do, and leave the lasso in hand.
    fn lasso_do(&mut self, seq: u64, verb: &Verb, cx: &mut Context<Self>) {
        let Some((pointed, circle)) = self.lasso.as_ref().filter(|l| l.seq == seq).map(|l| (l.pointed.clone(), l.circle)) else { return };
        // The circle must still be the one it was said over: not another, nor the same things circled again; and
        // speech must still be its command, not turned off for typing or closed meanwhile (`circle_voice`).
        if !lasso_still_holds(&pointed, circle, &self.ink.borrow().pointed, self.circle_key(), self.circle_voice) || !self.editable() {
            self.lasso = None;
            cx.notify();
            return;
        }
        // Spoken, a removal is not done: only the card's Remove removes.
        if spoken_removes(verb, None) {
            if let Some(l) = self.lasso.as_mut() {
                l.phase = Phase::Failed(SPOKEN_REMOVE);
                l.since = Instant::now();
            }
            cx.notify();
            return;
        }
        let n = pointed.len();
        let text = self.lasso.as_ref().map(|l| l.text.clone()).unwrap_or_default();
        let before = self.live.undo_mark();
        let (said, undo) = match verb {
            Verb::NewBoard => {
                self.circle_to_new_board(&pointed, cx);
                (t("lasso-done-new-board").to_string(), false)
            }
            // Merging said aloud is asked as the button asks it: the topic's name and its outline, then Make or
            // Cancel. Nothing is done here; the alert opens with the next frame, which has the window it needs.
            Verb::Join => {
                self.lasso = None;
                self.join_asked = Some(pointed);
                cx.notify();
                return;
            }
            // A group said over plain text would show nothing: what to do instead is said, nothing is made.
            Verb::Group if group_is_plain(&self.live.graph, &pointed) => {
                let why = plain_group_guide(&self.live.graph, &pointed);
                if let Some(l) = self.lasso.as_mut() {
                    l.phase = Phase::Failed(why);
                    l.since = Instant::now();
                }
                cx.notify();
                return;
            }
            verb => {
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
        // Undo is offered for the change this made, only if it made one.
        let now = self.live.undo_mark();
        let undo = (undo && now != before).then(|| UndoMark { live: self.live.id().to_string(), mark: now });
        if let Some(l) = self.lasso.as_mut() {
            l.phase = Phase::Applied { said, undo };
            l.since = Instant::now();
        }
        cx.notify();
    }

    /// Someone else's speech was taken for a command: it goes back to being a line of the meeting, as if nothing
    /// had been circled, in the place kept for it, so after the lines said before it and before those said since,
    /// however late it is added; and what it did is undone, if that is still the last change. Never into another
    /// meeting than the one it was said in.
    fn lasso_to_transcript(&mut self, cx: &mut Context<Self>) {
        let Some(mut l) = self.lasso.take() else { return };
        self.lasso_seq += 1;
        // A request drafted from these words goes with them: they are a line now, not a request to send.
        if self.circle_edit.as_ref().is_some_and(|e| e.from_voice() == Some(l.seq)) {
            self.circle_edit = None;
        }
        let here = l.held.as_ref().is_none_or(|h| h.live == self.live.id());
        if let Phase::Applied { undo: Some(mark), .. } = &l.phase {
            self.undo_command(mark, cx);
        }
        if let Some((from, to)) = l.span.filter(|_| here) {
            self.live.hush(from, to, false);
        }
        let mut ink = self.ink.borrow_mut();
        ink.clear_circles();
        ink.circling = true;
        drop(ink);
        if let Some((meeting, sentence, said)) = l.sentence.take() {
            alcyo_diag::event("lasso.to_transcript", serde_json::json!({ "utterance": sentence.utterance, "held": l.held.is_some(), "here": here }));
            if here {
                self.hear_line(meeting, sentence, said, l.held.as_ref(), cx);
            }
        }
        cx.notify();
    }

    /// The words of the sentence said over this circle and not understood, to start the typed request with, and its
    /// command's number; taken once only ([`voice_draft_holds`]). None for anything else: another meeting, page or
    /// circle, a command done or refused, words already taken.
    pub(super) fn take_voice_draft(&mut self) -> Option<(String, u64)> {
        let (circle, meeting) = (self.circle_key(), self.session().meeting());
        let pointed = self.ink.borrow().pointed.clone();
        let l = self.lasso.as_mut()?;
        let said_in = l.sentence.as_ref().map(|(meeting, ..)| *meeting);
        if !voice_draft_holds(&l.phase, l.drafted, said_in, (l.circle, &l.pointed[..]), meeting, (circle, &pointed[..])) {
            return None;
        }
        l.drafted = true;
        Some((l.text.clone(), l.seq))
    }

    /// Take back what a command over a circle did, if that is still the last change; if anything changed since, the
    /// board is left as it is and the toast says so, so no later change, the model's or anyone's, is undone instead.
    fn undo_command(&mut self, mark: &UndoMark, cx: &mut Context<Self>) {
        if undo_still_last(mark, self.live.id(), self.live.undo_mark()) {
            self.step(false, cx);
        } else {
            self.notice = Some(t("lasso-undo-later-change").into());
        }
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
    pub(super) fn ipad_circle_done(&mut self, ops: &[Op], cx: &mut Context<Self>) {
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
                self.circle_refused("circle-remove-uncircled", pointed, cx);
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

impl Workbench {
    /// Whether a note asked for on the circle card is being written: its edit still open, not one closed with its
    /// board.
    fn writing_note(&self) -> bool {
        self.note_under.is_some() && self.ink.borrow().editing
    }

    /// Why something asked of the circle was not done, said on its card, the circle kept to try something else.
    pub(super) fn circle_refused(&mut self, why: &'static str, pointed: &[String], cx: &mut Context<Self>) {
        let refused = Phase::Failed(why);
        match self.lasso.as_mut() {
            Some(l) => {
                l.phase = refused;
                l.since = Instant::now();
            }
            None => {
                self.lasso_seq += 1;
                let (circle, seq) = (self.circle_key(), self.lasso_seq);
                self.lasso = Some(LassoCmd { text: String::new(), phase: refused, since: Instant::now(), pointed: pointed.to_vec(), circle, seq, sentence: None, finished: None, held: None, span: None, at: Cell::new(Default::default()), drafted: false });
            }
        }
        cx.notify();
    }
}

/// Whether nothing of what is circled would show being grouped (`board_layout::group_shows`): plain text only, for
/// which the card offers One topic, not Group.
pub(super) fn group_is_plain(graph: &alcyo_board::graph::Graph, pointed: &[String]) -> bool {
    !pointed.is_empty() && !pointed.iter().any(|id| alcyo_board::board_layout::group_shows(graph, id))
}

/// Asked for a group that would show nothing, what to do instead, by what is circled: one thing of its own can be
/// renamed; several can be made one topic.
pub(super) fn plain_group_guide(graph: &alcyo_board::graph::Graph, pointed: &[String]) -> &'static str {
    if one_of_its_own(graph, pointed) { "circle-group-plain-one" } else { "circle-group-plain-many" }
}

/// Whether what is circled is one thing of its own (with what is under it): what renaming takes.
pub(super) fn one_of_its_own(graph: &alcyo_board::graph::Graph, pointed: &[String]) -> bool {
    matches!(naming(graph, pointed), Naming::Rename(_))
}

/// What naming what is circled does, on the iPad's card and alert, the desktop's bar and a typed request alike.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Naming {
    /// One thing of its own (with what is under it): only its words change, by this id.
    Rename(String),
    /// This many things of their own, made one topic.
    Join(usize),
    /// Neither, and why.
    Refused(alcyo_board::graph::JoinRefused),
}

/// What naming what is circled does ([`Naming`]). As `Graph::own_roots` has it, but one box of a flow diagram, or one
/// thing written in one, is renamed as any one thing is (RC.3: a box's note alone, circled, was offered One topic, of
/// "0 things", and could not be renamed). Its links, its place and what is under it stay; several of a diagram are
/// still not made one topic.
pub(crate) fn naming(graph: &alcyo_board::graph::Graph, pointed: &[String]) -> Naming {
    use alcyo_board::graph::JoinRefused;
    match graph.own_roots(pointed) {
        Ok(roots) if roots.len() == 1 => Naming::Rename(roots[0].clone()),
        Ok(roots) if roots.len() >= 2 => Naming::Join(roots.len()),
        Ok(_) => Naming::Refused(JoinRefused::TooFew),
        Err(JoinRefused::Diagram(id)) => one_in_diagram(graph, pointed).map_or(Naming::Refused(JoinRefused::Diagram(id)), Naming::Rename),
        Err(why) => Naming::Refused(why),
    }
}

/// The one thing of its own circled, of a diagram among them: none if there are more, or one is gone, a page's block
/// or a clip. One circled under another circled goes with it, as in `Graph::own_roots`.
fn one_in_diagram(graph: &alcyo_board::graph::Graph, pointed: &[String]) -> Option<String> {
    use alcyo_board::graph::Kind;
    let node = |id: &str| graph.nodes.iter().find(|n| n.id == id);
    let mut one: Option<&String> = None;
    for id in pointed {
        let n = node(id)?;
        if matches!(n.kind, Kind::Region | Kind::Clip) {
            return None;
        }
        let under_circled = std::iter::successors(n.parent.as_ref(), |p| node(p).and_then(|m| m.parent.as_ref())).take(graph.nodes.len()).any(|p| pointed.contains(p));
        if !under_circled {
            if one.is_some_and(|o| o != id) {
                return None;
            }
            one = Some(id);
        }
    }
    one.cloned()
}

/// The example the request's field gives: renaming for one thing, one topic for several.
pub(super) fn request_example(graph: &alcyo_board::graph::Graph, pointed: &[String]) -> &'static str {
    if one_of_its_own(graph, pointed) { "circle-edit-placeholder-one" } else { "circle-edit-placeholder" }
}

/// Whether a command said over a circle may still be done when it is read: the same things circled in the same
/// circle (not circled again, nor another page), and speech still turned on for it.
pub(super) fn lasso_still_holds(said_over: &[String], said_in: super::ipad_circle_edit::CircleKey, pointed: &[String], now: super::ipad_circle_edit::CircleKey, voice: Option<super::ipad_circle_edit::CircleKey>) -> bool {
    said_over == pointed && said_in == now && super::ipad_circle_edit::hears_voice(voice, now, pointed)
}

#[cfg(test)]
mod tests {
    use super::{circle_button_rows, circle_card_h, circle_escape, circle_card_place, voice_draft_holds, Phase, NOT_UNDERSTOOD, circle_gap, group_is_plain, lasso_still_holds, last_line_gives_way, reason_beside_words, spoken_removes, undo_still_last, CircleTail, UndoMark, CIRCLE_BUTTON_GAP, CIRCLE_BUTTON_H, CIRCLE_CARD_BASE, CIRCLE_CARD_W, CIRCLE_ESCAPE_GAP, CIRCLE_ESCAPE_RETRY_H, CIRCLE_ESCAPE_SAID_H, COMPACT_LAST_H, SPOKEN_REMOVE};
    use alcyo_agent::lasso::Verb;
    use alcyo_board::graph::{Op, Ref};

    /// Five lines of plain text circled (tiny3): Group would show nothing, so it is not offered and not made when
    /// said or typed; with a topic among them, it is as before.
    #[test]
    fn plain_text_is_not_offered_a_group_that_shows_nothing() {
        let mut g = alcyo_board::graph::Graph::default();
        g.apply(&alcyo_board::graph::parse_ops("T 「沿途提醒」\nL n1 「出门检查胎压」\nL n1 「留意桥面结冰」\nL n1 「水壶装满」\nL n1 「带上充电宝」\nL n1 「准备反光衣」"));
        let ids = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert!(group_is_plain(&g, &ids(&["n2", "n3", "n4", "n5", "n6"])));
        assert!(!group_is_plain(&g, &ids(&["n1", "n2"])), "a topic among them");
        assert!(!group_is_plain(&g, &[]));
        // Asked for anyway, it says what does work: rename the one, or make the several one topic; and the field's
        // example is the same.
        assert_eq!(super::plain_group_guide(&g, &ids(&["n2"])), "circle-group-plain-one");
        assert_eq!(super::plain_group_guide(&g, &ids(&["n2", "n3"])), "circle-group-plain-many");
        assert_eq!(super::request_example(&g, &ids(&["n2"])), "circle-edit-placeholder-one");
        assert_eq!(super::request_example(&g, &ids(&["n2", "n3", "n4"])), "circle-edit-placeholder");
    }

    /// RC.3, a night ride's board: 「签到」 linked to 「领水」 (a flow diagram), and under 签到 its note
    /// 「集合地点：东门，6:30」. The note alone circled was offered One topic, said "0 things", and could not be
    /// renamed. One box, or one thing written in one, is renamed as any one thing is, by its own id and only its words;
    /// several of the diagram are still not made one topic, and say why; what is gone or a clip is never renamed.
    #[test]
    fn one_box_of_a_diagram_or_its_note_is_renamed_as_any_one_thing() {
        use super::{naming, one_of_its_own, request_example, Naming};
        use alcyo_board::graph::{Clip, Graph, JoinRefused};
        let mut g = Graph::default();
        g.apply(&alcyo_board::graph::parse_ops("E 「签到」 -> 「领水」\nK 「签到」 「集合地点：东门，6:30」\nT 「装备」\nL 「装备」 「头灯」\nT 「返程」"));
        let id = |g: &Graph, label: &str| g.nodes.iter().find(|n| n.label == label).unwrap().id.clone();
        let (check_in, water, note, gear, lamp, home) = (id(&g, "签到"), id(&g, "领水"), id(&g, "集合地点：东门，6:30"), id(&g, "装备"), id(&g, "头灯"), id(&g, "返程"));
        let ids = |v: &[&String]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        // The note alone, the box alone, the box with its note: one thing, renamed by its own id; the request's example
        // is renaming's, and the desktop's and the iPad's offer is Rename (`one_of_its_own`).
        assert_eq!(naming(&g, &ids(&[&note])), Naming::Rename(note.clone()));
        assert_eq!(naming(&g, &ids(&[&check_in])), Naming::Rename(check_in.clone()));
        assert_eq!(naming(&g, &ids(&[&check_in, &note])), Naming::Rename(check_in.clone()), "the note goes with its box");
        assert!(one_of_its_own(&g, &ids(&[&note])));
        assert_eq!(request_example(&g, &ids(&[&note])), "circle-edit-placeholder-one");
        // Renamed as the alert and the request do: only that one's words; its links, its place and the rest as they were.
        let mut after = g.clone();
        after.apply(&[Op::Spelled(Ref::Id(note.clone()), "集合：东门 6:30".into())]);
        assert_eq!(after.edges, g.edges);
        for (was, now) in g.nodes.iter().zip(&after.nodes) {
            assert_eq!((&was.id, was.kind, &was.parent), (&now.id, now.kind, &now.parent));
            assert_eq!(now.label == was.label, now.id != note, "{}", now.id);
        }
        // Several of the diagram, or one with a point elsewhere: neither renamed nor made one topic, and why is the
        // diagram's (no count of none); the board's own refusal is as it was.
        assert_eq!(naming(&g, &ids(&[&check_in, &water])), Naming::Refused(JoinRefused::Diagram(check_in.clone())));
        assert_eq!(naming(&g, &ids(&[&note, &water])), Naming::Refused(JoinRefused::Diagram(note.clone())));
        assert_eq!(naming(&g, &ids(&[&check_in, &lamp])), Naming::Refused(JoinRefused::Diagram(check_in.clone())));
        assert!(!one_of_its_own(&g, &ids(&[&check_in, &water])));
        assert_eq!(g.clone().join_topic("集合", &ids(&[&note])), Err(JoinRefused::Diagram(note.clone())));
        assert_eq!(g.clone().join_topic("集合", &ids(&[&check_in, &water])), Err(JoinRefused::Diagram(check_in.clone())));
        // Gone, or a clip, never renamed, alone or with a box.
        let clip = g.add_clip("剪下的卡片", "", &Clip { src: String::new(), pw: 1.0, ph: 1.0, x: 0.0, y: 0.0, w: 1.0, h: 1.0 });
        let gone = "n99".to_string();
        assert_eq!(naming(&g, &ids(&[&clip])), Naming::Refused(JoinRefused::Unsupported(clip.clone())));
        assert_eq!(naming(&g, &ids(&[&gone])), Naming::Refused(JoinRefused::Gone(gone.clone())));
        for circled in [ids(&[&check_in, &clip]), ids(&[&clip, &note]), ids(&[&note, &gone]), ids(&[&gone, &check_in])] {
            assert!(matches!(naming(&g, &circled), Naming::Refused(_)), "{circled:?}");
        }
        // What is not of a diagram, as it was: one point renamed, two topics made one.
        assert_eq!(naming(&g, &ids(&[&lamp])), Naming::Rename(lamp.clone()));
        assert_eq!(naming(&g, &ids(&[&gear, &home])), Naming::Join(2));
    }

    /// Speech or the model's reading of it, arriving after the circle changed: circled again (the same ids, a new
    /// round), another page, closed, or speech turned off to type instead (or another meeting): nothing is written.
    #[test]
    fn a_late_command_writes_nothing_once_its_circle_or_voice_is_gone() {
        let ids = vec!["n2".to_string(), "n4".to_string()];
        let key = (3, 0);
        assert!(lasso_still_holds(&ids, key, &ids, key, Some(key)));
        assert!(!lasso_still_holds(&ids, key, &ids, (4, 0), Some((4, 0))), "the same ids circled again");
        assert!(!lasso_still_holds(&ids, key, &ids, (3, 1), Some(key)), "another page");
        assert!(!lasso_still_holds(&ids, key, &[], key, Some(key)), "the circle closed");
        assert!(!lasso_still_holds(&ids, key, &ids, key, None), "speech turned off, typing instead");
        assert!(!lasso_still_holds(&ids, key, &ids[..1], key, Some(key)), "other things circled");
    }

    /// A command's Undo, and adding its sentence to the transcript, take back its own change only while nothing has
    /// moved undo since: not once the model drew on, nor once that was undone by hand (the stack as deep as at the
    /// command again, which its depth alone would take as unchanged), nor in another meeting whose count is the same.
    #[test]
    fn a_commands_undo_takes_back_its_own_change_only() {
        use alcyo_board::graph::parse_ops;
        let mut live = alcyo_meetings::Live::new();
        let drawn = |live: &alcyo_meetings::Live, ops: &str| {
            let mut g = live.graph.clone();
            g.apply(&parse_ops(ops));
            g
        };
        let g = drawn(&live, "T 「发布」");
        live.change_board(g, serde_json::Value::Null);
        // The command's change.
        let g = drawn(&live, "N 「登录页」");
        live.change_board(g, serde_json::Value::Null);
        let mark = UndoMark { live: live.id().to_string(), mark: live.undo_mark() };
        assert!(undo_still_last(&mark, live.id(), live.undo_mark()));
        // The model draws the next line.
        let g = drawn(&live, "N 「验证码」");
        live.change_board(g, serde_json::Value::Null);
        assert!(!undo_still_last(&mark, live.id(), live.undo_mark()), "a later change is on top");
        // Undone by hand: the stack is as deep as at the command, but undo has moved, and nothing is risked.
        live.undo().unwrap();
        assert!(!undo_still_last(&mark, live.id(), live.undo_mark()));
        let other = alcyo_meetings::Live::new();
        assert!(!undo_still_last(&UndoMark { live: other.id().to_string(), mark: mark.mark }, live.id(), mark.mark), "another meeting");
    }

    const ZH: [&str; 6] = ["高亮", "分组", "合为一个主题", "备注", "新白板", "删除"];
    const EN: [&str; 6] = ["Highlight", "Group", "One topic", "Note", "New board", "Remove"];
    const DE: [&str; 6] = ["Hervorheben", "Gruppieren", "Ein Thema", "Notiz", "Neue Tafel", "Entfernen"];

    /// The card as wide as a window leaves it: 1133, 603 and 402 points, less 20 each side.
    fn card_w(window: f32) -> f32 {
        CIRCLE_CARD_W.min(window - 40.0)
    }

    /// Every button stays on the card: in a narrow window, or in longer words, they go on to more rows, never off
    /// the right edge; and the card is told as tall as they make it.
    #[test]
    fn the_buttons_wrap_rather_than_leave_the_card() {
        for labels in [ZH, EN, DE] {
            let wide = circle_button_rows(card_w(1133.0) - 32.0, &labels);
            let split = circle_button_rows(card_w(603.0) - 32.0, &labels);
            let tiny = circle_button_rows(card_w(402.0) - 32.0, &labels);
            assert!(wide <= split && split <= tiny && tiny <= 6, "{labels:?}: {wide} {split} {tiny}");
            assert!(tiny >= 2, "{labels:?} at 402 does not fit one row");
            assert!(circle_card_h(card_w(402.0), &labels, None) >= 144.0 + tiny as f32 * CIRCLE_BUTTON_H);
        }
        // One word wider than the card still has a row of its own, not none.
        assert_eq!(circle_button_rows(100.0, &["Zusammenfassungsknopf"]), 1);
    }

    /// Under the circle when it fits, over it when that fits, and otherwise kept between the bars and what is along
    /// the bottom, covering as little of the circle as it can; on a short screen no taller than the room, to scroll.
    #[test]
    fn the_card_keeps_clear_of_the_bottom_and_of_the_circle_where_it_can() {
        let fits = |(top, _, h): (f32, f32, f32), least: f32, floor: f32| top >= least - 0.01 && top + h <= floor + 0.01;
        // Wide, room below (1133 × 744).
        let placed = circle_card_place(310.0, 440.0, 182.0, 70.0, 744.0 - 16.0 - 60.0 - 12.0);
        assert_eq!(placed, (456.0, 18.0, 182.0));
        // Room above only.
        let placed = circle_card_place(420.0, 600.0, 182.0, 70.0, 656.0);
        assert!(placed.0 + placed.2 <= 404.0 && placed.1 < 0.0);
        // A 603 × 744 split view, the transcript sheet out at half: above the sheet, over the circle's top least.
        let h = circle_card_h(card_w(603.0), &ZH, None);
        let floor = 744.0 - 68.0 - 335.0 - 12.0;
        let placed = circle_card_place(265.0, 440.0, h, 70.0, floor);
        assert!(fits(placed, 70.0, floor), "{placed:?}");
        // 402 × 744 with the newest line over the bar: the card covers less of the circle at the top than at the foot.
        let h = circle_card_h(card_w(402.0), &ZH, None);
        let floor = 744.0 - 68.0 - 80.0 - 12.0;
        let placed = circle_card_place(287.0, 407.0, h, 70.0, floor);
        assert!(fits(placed, 70.0, floor), "{placed:?}");
        let covered = |at: f32| ((at + placed.2).min(407.0) - at.max(287.0)).max(0.0);
        assert!(covered(placed.0) <= covered(floor - placed.2));
        // 603 × 312, the transcript away: the newest line gives way while the card is up, and only then; the card then
        // has the room down to the bar, and scrolls within it to its last button.
        let (least, bar) = (70.0, 68.0);
        let h = circle_card_h(card_w(603.0), &ZH, None);
        let with_line = 312.0 - bar - COMPACT_LAST_H - 12.0;
        assert!(last_line_gives_way(true, h, least, with_line));
        assert!(!last_line_gives_way(false, h, least, with_line), "no circle, the line as ever");
        assert!(!last_line_gives_way(true, h, least, 744.0 - bar - COMPACT_LAST_H - 12.0), "room enough at 744");
        let floor = 312.0 - bar - 12.0;
        let placed = circle_card_place(120.0, 200.0, h, least, floor);
        assert!(placed.0 >= least && placed.0 + placed.2 <= floor && placed.2 < h, "{placed:?}");
        // Too short a screen for the whole card: as tall as the room, and it scrolls.
        let placed = circle_card_place(100.0, 200.0, 400.0, 70.0, 300.0);
        assert_eq!((placed.0, placed.2), (70.0, 230.0));
        // The circle partly or wholly out of the room, the window made smaller: the card is still all in it.
        let placed = circle_card_place(315.0, 614.0, 240.0, 70.0, 220.0);
        assert_eq!((placed.0, placed.2), (70.0, 150.0), "not 149 to 299, past the floor at 220");
        for (top, bottom) in [(-300.0, -100.0), (-50.0, 40.0), (500.0, 700.0), (60.0, 900.0)] {
            let placed = circle_card_place(top, bottom, 180.0, 70.0, 400.0);
            assert!(placed.0 >= 70.0 && placed.0 + placed.2 <= 400.0 + 0.01, "{top}..{bottom}: {placed:?}");
        }
    }

    /// A failed command's row under the card (type what to change, Voice, or Add to transcript) is in its height, so
    /// with room under the circle the card is placed whole, its buttons on it, not scrolled to (1133 × 744, 经费
    /// circled, a note already there given again); as before with nothing failed; and on a screen too short it still
    /// scrolls within the room.
    #[test]
    fn a_failed_command_s_row_is_made_room_for() {
        let w = card_w(1133.0);
        let plain = circle_card_h(w, &ZH, None);
        let rows = circle_button_rows(w - 32.0, &ZH) as f32;
        assert_eq!(plain, CIRCLE_CARD_BASE + rows * CIRCLE_BUTTON_H + (rows - 1.0) * CIRCLE_BUTTON_GAP, "nothing failed: as before");
        assert_eq!(circle_card_h(w, &ZH, circle_escape(false, false, false)), plain);
        let retry = circle_card_h(w, &ZH, circle_escape(true, false, false));
        assert_eq!(retry, plain + CIRCLE_ESCAPE_GAP + CIRCLE_ESCAPE_RETRY_H, "a button refused: type or Voice under it");
        assert_eq!(circle_card_h(w, &ZH, circle_escape(true, false, true)), retry, "said: Add to transcript beside them");
        assert_eq!(circle_card_h(w, &ZH, circle_escape(true, true, true)), plain + CIRCLE_ESCAPE_GAP + CIRCLE_ESCAPE_SAID_H, "Voice on again: Add to transcript alone");
        let floor = 744.0 - 16.0 - 60.0 - 12.0;
        let placed = circle_card_place(260.0, 312.0, retry, 70.0, floor);
        assert_eq!(placed.2, retry, "whole, with room under the circle: {placed:?}");
        assert!(placed.0 >= 312.0 && placed.0 + placed.2 <= floor, "{placed:?}");
        let placed = circle_card_place(100.0, 200.0, retry, 70.0, 260.0);
        assert!(placed.2 < retry && placed.0 >= 70.0 && placed.0 + placed.2 <= 260.0, "too short: it scrolls in the room: {placed:?}");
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

    /// Seen: "不要把这项删除" removed what was circled, unasked. Spoken, no removal is done: not the word for it, not
    /// a removal the model read, alone or with other changes. Everything else said is done as before.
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

    /// A sentence said over a circle that was not understood may start the typed request, once, in the meeting and over
    /// the very circle it was said over: not another meeting, page, round or set of things, not one done or refused
    /// (a removal said among them), and never twice, so a request cancelled starts empty.
    #[test]
    fn only_a_sentence_not_understood_over_this_circle_drafts_a_request_once() {
        let things = ["n1".to_string(), "n2".to_string()];
        let here = ((3, 0), &things[..]);
        let failed = Phase::Failed(NOT_UNDERSTOOD);
        assert!(voice_draft_holds(&failed, false, Some(7), here, 7, here));
        assert!(!voice_draft_holds(&failed, true, Some(7), here, 7, here), "taken already");
        assert!(!voice_draft_holds(&failed, false, Some(6), here, 7, here), "said in another meeting");
        assert!(!voice_draft_holds(&failed, false, None, here, 7, here), "a button's refusal: nothing said");
        assert!(!voice_draft_holds(&failed, false, Some(7), here, 7, ((4, 0), &things[..])), "circled again");
        assert!(!voice_draft_holds(&failed, false, Some(7), here, 7, ((3, 1), &things[..])), "another page");
        assert!(!voice_draft_holds(&failed, false, Some(7), here, 7, ((3, 0), &things[..1])), "other things");
        assert!(!voice_draft_holds(&Phase::Failed(super::SPOKEN_REMOVE), false, Some(7), here, 7, here), "a removal said");
        assert!(!voice_draft_holds(&Phase::Listening, false, Some(7), here, 7, here));
    }

    /// latearm38's card: a command not understood said why and only "say highlight…" and Add to transcript, so with
    /// Voice off after its one sentence there was no way on but speech, which was the meeting's. Failed, it offers typing
    /// and Voice again, and Add to transcript while it was said; a button's refusal (nothing said) the first two, never
    /// only the refusal. Voice tapped again, it listens, Add to transcript staying.
    #[test]
    fn a_failed_command_offers_typing_and_voice_again() {
        assert_eq!(circle_escape(true, false, true), Some((true, true)), "said, not understood");
        assert_eq!(circle_escape(true, false, false), Some((true, false)), "a button refused");
        assert_eq!(circle_escape(true, true, true), Some((false, true)), "Voice on again");
        assert_eq!(circle_escape(false, false, true), None, "nothing failed");
        assert_eq!(circle_escape(false, true, false), None);
    }
}
