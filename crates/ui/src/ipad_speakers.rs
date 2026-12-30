//! The Speakers tab as the iPad shows it (round 6, C): one list, each row with a ⋯ menu that holds Mark on the board,
//! Use for next line, Rename… (an alert with a field) and Merge into ▸ (a list of the others, then a confirmation).
//! Come from a transcript line, a card on top shows that line and moves just it through a pull-down, someone new
//! included. A child of `app` beside ipad.rs.

use super::ipad_dialogs::{self, MenuRow};
use super::*;
use gpui_kit::{AnyElement, BoxShadow, FontWeight};

/// The ⋯ menu of each row, and the list of whom to merge into, by the row's place: a menu's id is static.
const ROW_MENUS: [&str; 24] = [
    "speaker-menu-0", "speaker-menu-1", "speaker-menu-2", "speaker-menu-3", "speaker-menu-4", "speaker-menu-5", "speaker-menu-6", "speaker-menu-7",
    "speaker-menu-8", "speaker-menu-9", "speaker-menu-10", "speaker-menu-11", "speaker-menu-12", "speaker-menu-13", "speaker-menu-14", "speaker-menu-15",
    "speaker-menu-16", "speaker-menu-17", "speaker-menu-18", "speaker-menu-19", "speaker-menu-20", "speaker-menu-21", "speaker-menu-22", "speaker-menu-23",
];
const MERGE_MENUS: [&str; 24] = [
    "speaker-merge-0", "speaker-merge-1", "speaker-merge-2", "speaker-merge-3", "speaker-merge-4", "speaker-merge-5", "speaker-merge-6", "speaker-merge-7",
    "speaker-merge-8", "speaker-merge-9", "speaker-merge-10", "speaker-merge-11", "speaker-merge-12", "speaker-merge-13", "speaker-merge-14", "speaker-merge-15",
    "speaker-merge-16", "speaker-merge-17", "speaker-merge-18", "speaker-merge-19", "speaker-merge-20", "speaker-merge-21", "speaker-merge-22", "speaker-merge-23",
];

/// An alert over the Speakers tab.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum SpeakerAlert {
    /// Rename this speaker, the new name typed in `speaker_name`.
    Rename(String),
    /// Merge the first into the second, once confirmed.
    Merge(String, String),
}

/// What the Rename alert's button does with the name typed: nothing yet (empty, or the same name), a rename, or a
/// merge into someone who already has that name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RenameAnswer {
    Nothing,
    Rename,
    Merge,
}

pub(crate) fn rename_answer(names: &[String], from: &str, typed: &str) -> RenameAnswer {
    let to = typed.trim();
    match () {
        _ if to.is_empty() || to == from => RenameAnswer::Nothing,
        _ if names.iter().any(|n| n == to) => RenameAnswer::Merge,
        _ => RenameAnswer::Rename,
    }
}

/// Return in the Rename alert's field: whom it renames, only when the alert's Rename would (`rename_answer`), and only
/// the speaker that alert is for, still in the meeting, and only while it can be edited. A name someone already has
/// is a merge, made only by tapping Merge; an empty or the same name, no alert, or a Merge alert: nothing. Never the
/// speaker chosen on the desktop's panel, whom Return there renames.
pub(crate) fn return_renames(names: &[String], alert: Option<&SpeakerAlert>, typed: &str, editable: bool) -> Option<String> {
    let Some(SpeakerAlert::Rename(from)) = alert else { return None };
    (editable && names.contains(from) && rename_answer(names, from, typed) == RenameAnswer::Rename).then(|| from.clone())
}

/// Whom `from` can be merged into: everyone else, in the order they first spoke.
pub(crate) fn merge_targets(names: &[String], from: &str) -> Vec<String> {
    names.iter().filter(|n| *n != from).cloned().collect()
}

/// The least of a name a speaker's row keeps on show beside what follows it (all of a shorter name): the line
/// count goes first, then the "next" chip, before the name is squeezed under this.
const NAME_KEEP: f32 = 72.0;
/// The gap between the name, the chip and the line count on a speaker's row.
const ROW_GAP: f32 = 8.0;
/// What a speaker's row takes from the panel's width besides its first line: the panel's padding (14 each side),
/// the row's (14 and 8), the avatar (26) and the ⋯ or chevron (30) with their gaps (12 each).
const ROW_CHROME: f32 = 2.0 * 14.0 + 14.0 + 8.0 + 26.0 + 30.0 + 2.0 * 12.0;

/// About how wide `text` is at `size`: a Han, kana or Hangul character is as wide as the size, anything else a
/// little over half. Only to decide what fits on a row, so a rough figure, on the generous side.
pub(crate) fn text_w(text: &str, size: f32) -> f32 {
    text.chars().map(|c| if (c as u32) >= 0x2e80 { size } else if c.is_ascii_uppercase() || c == 'm' || c == 'w' { 0.68 * size } else { 0.56 * size }).sum()
}

/// What a speaker's first line shows beside the name, in `room` (its width): `(chip, count)`. Each is shown only
/// while the name keeps [`NAME_KEEP`] (or all of itself if shorter); the line count gives way first, then the
/// "next" chip (`chip` is 0 for a row without one). Nothing ever lies over the name.
pub(crate) fn row_fit(room: f32, name: f32, chip: f32, count: f32) -> (bool, bool) {
    let keep = name.min(NAME_KEEP);
    let has_chip = chip > 0.0;
    let need = |chip_on: bool, count_on: bool| keep + if chip_on { ROW_GAP + chip } else { 0.0 } + if count_on { ROW_GAP + count } else { 0.0 };
    if need(has_chip, true) <= room {
        (has_chip, true)
    } else if need(has_chip, false) <= room {
        (has_chip, false)
    } else {
        (false, false)
    }
}

/// A name as the tab says it: a speaker known only by a letter is "Speaker A".
fn shown(name: &str) -> String {
    if name.chars().count() == 1 { ta!("speaker-letter", name = name.to_string()) } else { name.to_string() }
}

impl Workbench {
    /// Give `from`'s lines, voice and board marks to `to`: a rename, or a merge when `to` is someone already there.
    pub(super) fn rename_speaker_to(&mut self, from: &str, to: &str, window: &mut Window, cx: &mut Context<Self>) {
        let to = to.trim().to_string();
        if !self.editable() || to.is_empty() || to == from {
            return;
        }
        self.session().rename_speaker(from, &to);
        self.live.rename_speaker(from, &to);
        // The board's labels name them by the new name; someone saved by that name becomes that person.
        self.board_names_follow(true, cx);
        self.speaker_hovered = None;
        if self.speaker.as_deref() == Some(from) {
            self.speaker = Some(to.clone());
        }
        for name in self.slots.values_mut().filter(|name| **name == from) {
            *name = to.clone();
        }
        self.choose_speaker(to, window, cx);
    }

    /// Mark a speaker's lines on the board, or stop marking them.
    fn mark_speaker(&mut self, name: String, window: &mut Window, cx: &mut Context<Self>) {
        if self.speaker_chosen.as_deref() == Some(name.as_str()) {
            self.speaker_chosen = None;
            cx.notify();
        } else {
            self.choose_speaker(name, window, cx);
        }
    }

    /// The alert's answer, tapped, or Return in its field for a plain rename (`return_renames`): the alert goes and
    /// the change is made, as one.
    fn speaker_alert_answer(&mut self, go: &SpeakerAlert, window: &mut Window, cx: &mut Context<Self>) {
        self.speaker_alert = None;
        match go {
            SpeakerAlert::Rename(from) => {
                let to = self.speaker_name.read(cx).value().to_string();
                self.rename_speaker_to(from, &to, window, cx);
            }
            SpeakerAlert::Merge(from, to) => self.rename_speaker_to(from, to, window, cx),
        }
        // The board has the keys again, unless the answer opened another card (ipad_card_closed).
        self.ipad_card_closed(window, cx);
        cx.notify();
    }

    /// Return in the iPad's speaker name field: the Rename alert's own rename, or nothing (`return_renames`).
    pub(super) fn speaker_alert_return(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let typed = self.speaker_name.read(cx).value().to_string();
        if let Some(from) = return_renames(&self.live.speakers(), self.speaker_alert.as_ref(), &typed, self.editable()) {
            self.speaker_alert_answer(&SpeakerAlert::Rename(from), window, cx);
        }
    }

    fn open_speaker_alert(&mut self, alert: SpeakerAlert, window: &mut Window, cx: &mut Context<Self>) {
        if let SpeakerAlert::Rename(from) = &alert {
            let from = from.clone();
            self.speaker_name.update(cx, |state, cx| {
                state.set_value(from, window, cx);
                state.focus(window, cx);
            });
        }
        self.speaker_alert = Some(alert);
        cx.notify();
    }

    /// The tab: the line come from, if any, then everyone.
    pub(super) fn ipad_speakers_panel(&self, editable: bool, cx: &mut Context<Self>) -> gpui_kit::Stateful<gpui_kit::Div> {
        let p = pal();
        let names = self.live.speakers();
        let line_counts = self.live.speaker_line_counts();
        // Which rows are lit (marked, just saved, or with their menu open): the highlight fills the card's width,
        // takes its corners at the top and bottom, and the separators beside it go, as Settings' lists do.
        let lit: Vec<bool> = names
            .iter()
            .enumerate()
            .map(|(i, name)| self.speaker_chosen.as_deref() == Some(name.as_str()) || self.saved_just_now(name) || i < ROW_MENUS.len() && (self.ipad.menu == Some(ROW_MENUS[i]) || self.ipad.menu == Some(MERGE_MENUS[i])))
            .collect();
        // The room each row's first line has: full window width only in Compact mode (matching Frame::of),
        // else the docked/floating/upright panel's width.
        let room = self.ipad_panels_now().map_or(f32::INFINITY, |(s, l)| {
            let compact = !(s.w >= 900.0 && s.w >= s.h) && !(s.w >= 700.0 && s.h > s.w);
            let w = if compact { s.w } else { super::ipad_panels::panel_rect(s, &l.panel).w };
            w - ROW_CHROME
        });
        let rows: Vec<AnyElement> = names
            .iter()
            .enumerate()
            .map(|(i, name)| {
                let chosen = self.speaker_chosen.as_deref() == Some(name.as_str());
                let next = self.speaker.as_deref() == Some(name.as_str());
                let lines = line_counts.get(name.as_str()).copied().unwrap_or(0);
                let hovered = name.clone();
                let saved = self.people.all.by_name(name).is_some();
                let recognised = self.recognised_here(name);
                let just_saved = self.saved_just_now(name);
                // A saved person recognised by voice says so; a voice not saved offers to save it (round 8).
                // On a line of its own under the name, as wide as the row's text: it never lies over the chip or
                // the line count, and gives way with an ellipsis when even that is too narrow.
                let said = |text: &str| div().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().child(text.to_string());
                let sub: Option<AnyElement> = if just_saved {
                    Some(div().flex().items_center().gap(px(4.)).text_size(px(12.)).text_color(rgb(super::people_ui::good())).child(icon("ipad/check").flex_none().size(px(12.))).child(said(t("ppl-saved-just-now"))).into_any_element())
                } else if recognised {
                    Some(div().flex().items_center().gap(px(4.)).text_size(px(12.)).text_color(rgb(super::people_ui::good())).child(icon("ipad/waveform").flex_none().size(px(13.))).child(said(t("ppl-recognised-by-voice"))).into_any_element())
                } else if !saved && editable {
                    let save = name.clone();
                    Some(div().id(("speaker-save-link", i)).flex().text_size(px(12.5)).text_color(rgb(p.accent)).cursor_pointer().child(said(t("ppl-save-as-person"))).on_click(cx.listener(move |this, _, window, cx| this.ask_save_as(&save, window, cx))).into_any_element())
                } else if !saved {
                    Some(div().flex().text_size(px(12.5)).text_color(rgb(p.faint)).child(said(t("ppl-not-saved"))).into_any_element())
                } else {
                    None
                };
                // The first line: the name always, then what fits of the chip and the line count.
                let count_said = ta!("line-count", n = lines);
                let chip_w = if next { 7.0 * 2.0 + 13.0 + 4.0 + text_w(t("next"), 11.5) } else { 0.0 };
                let (show_chip, show_count) = row_fit(room, text_w(&shown(name), 15.5), chip_w, text_w(&count_said, 13.5));
                let mut row = div()
                    .id(("ipad-speaker", i))
                    .min_h(px(47.))
                    .py(px(5.))
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .pl(px(14.))
                    .pr(px(8.))
                    .when(lit[i], |d| {
                        let (top, bottom) = row_corners(i, names.len());
                        d.bg(alpha_of(p.accent, if theme::is_dark() { 0.18 } else { 0.1 })).when(top, |d| d.rounded_t(px(CARD_RADIUS))).when(bottom, |d| d.rounded_b(px(CARD_RADIUS)))
                    })
                    .when(separator_shown(i, &lit), |d| d.child(div().absolute().top_0().left(px(52.)).right_0().h(px(1.)).bg(rgb(p.line))))
                    .relative()
                    .on_hover(cx.listener(move |this, over: &bool, _, cx| this.hover_speaker(&hovered, *over, cx)))
                    .child(ipad::who(&names, name, 26., true).flex_none())
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(1.))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(ROW_GAP))
                                    .child(div().flex_1().min_w(px(0.)).text_size(px(15.5)).overflow_hidden().text_ellipsis().whitespace_nowrap().child(shown(name)))
                                    .when(show_chip, |d| {
                                        d.child(div().flex_none().flex().items_center().gap(px(4.)).px(px(7.)).h(px(22.)).rounded_full().bg(ipad_dialogs::well()).text_size(px(11.5)).text_color(rgb(p.muted)).whitespace_nowrap().child(icon("ipad/keyboard").size(px(13.))).child(t("next")))
                                    })
                                    .when(show_count, |d| d.child(div().flex_none().text_size(px(13.5)).text_color(rgb(p.faint)).whitespace_nowrap().child(count_said))),
                            )
                            .when_some(sub, |d, s| d.child(s)),
                    );
                if editable && i < ROW_MENUS.len() {
                    let (menu_id, merge_id) = (ROW_MENUS[i], MERGE_MENUS[i]);
                    let merging = self.ipad.menu == Some(merge_id);
                    let menu_rows = if merging {
                        let mut rows = vec![MenuRow::heading(ta!("speaker-merge-heading", name = shown(name)))];
                        rows.extend(merge_targets(&names, name).into_iter().map(|other| {
                            let (from, to) = (name.clone(), other.clone());
                            MenuRow::new(shown(&other), move |this, window, cx| this.open_speaker_alert(SpeakerAlert::Merge(from.clone(), to.clone()), window, cx))
                        }));
                        rows
                    } else {
                        // As the demo's menu: icons at the right, Save as a person… in the tint (round 8).
                        let (mark, rename) = (name.clone(), name.clone());
                        let mut rows = vec![
                            MenuRow::new(t("speaker-mark-on-board"), move |this, window, cx| this.mark_speaker(mark.clone(), window, cx)).glyph("ipad/mark").checked(chosen).icon_right(),
                            MenuRow::new(t("speaker-rename-dots"), move |this, window, cx| this.open_speaker_alert(SpeakerAlert::Rename(rename.clone()), window, cx)).glyph("ipad/pen").apart().icon_right(),
                        ];
                        if !saved {
                            let save = name.clone();
                            rows.push(MenuRow::new(t("ppl-save-as-person"), move |this, window, cx| this.ask_save_as(&save, window, cx)).glyph("ipad/person-plus").apart().tint().icon_right());
                        }
                        if names.len() > 1 {
                            rows.push(
                                MenuRow::new(t("speaker-merge-into"), move |this, _, cx| {
                                    // The same button now opens the list of whom to merge into.
                                    this.ipad.menu = Some(merge_id);
                                    cx.notify();
                                })
                                .glyph("ipad/chevron-right")
                                .apart()
                                .icon_right(),
                            );
                        }
                        rows
                    };
                    let id = if merging { merge_id } else { menu_id };
                    // A voice not saved has a menu of what to do with it; a saved person goes on, as a row does.
                    let dots = div()
                        .id(id)
                        .flex_none()
                        .size(px(30.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_full()
                        .cursor_pointer()
                        .text_color(rgb(p.faint))
                        .active(|d| d.opacity(0.6))
                        .child(icon(if saved { "ipad/chevron-right" } else { "ipad/more" }).size(px(if saved { 15. } else { 18. })));
                    row = row.child(self.ipad_menu(id, dots, menu_rows, false, cx));
                } else {
                    row = row.child(div().flex_none().w(px(30.)).flex().justify_center().text_color(rgb(p.faint)).child(icon("ipad/chevron-right").size(px(15.))));
                }
                row.into_any_element()
            })
            .collect();
        let list = div().flex().flex_col().rounded(px(CARD_RADIUS)).overflow_hidden().bg(ipad_dialogs::well()).children(rows);
        let caption = |text: String| div().px(px(4.)).pt(px(2.)).text_size(px(12.5)).line_height(gpui_kit::relative(1.5)).text_color(rgb(p.faint)).child(text);
        let head = |text: &str| div().px(px(4.)).pt(px(6.)).pb(px(2.)).text_size(px(11.)).text_color(rgb(p.faint)).child(text.to_uppercase());
        let ticked = self.ticked_line();
        div()
            .id("speakers-panel")
            .flex_1()
            .overflow_y_scroll()
            .p(px(14.))
            .flex()
            .flex_col()
            .gap(px(8.))
            .when(names.is_empty(), |d| d.child(div().pt(px(24.)).text_center().text_size(px(14.)).text_color(rgb(p.faint)).child(t("nobody-has-spoken-yet"))))
            .when_some(self.ipad_line_card(&names, editable, cx), |d, card| d.child(card))
            .when(!names.is_empty(), |d| d.child(head(t("ppl-in-this-meeting"))).child(list))
            .when(!names.is_empty() && ticked.is_none(), |d| d.child(caption(t("speaker-list-foot").to_string())))
            .when_some(self.expected_list(), |d, list| d.child(div().pt(px(8.)).child(list)))
            .when_some(ticked, |d, line| d.child(caption(line)))
    }

    /// The line come from the transcript, when it is still its speaker's: who said it and when, what was said, and a
    /// pull-down to give just this line to someone else, or to someone new.
    fn ipad_line_card(&self, names: &[String], editable: bool, cx: &mut Context<Self>) -> Option<AnyElement> {
        let p = pal();
        let i = self.speaker_line.filter(|_| editable)?;
        let line = self.live.lines.get(i)?;
        let from = line["speaker"].as_str().filter(|s| Some(*s) == self.speaker_chosen.as_deref())?.to_string();
        let said = line["text"].as_str().unwrap_or_default().to_string();
        let when = line["at"].as_f64().map(|ms| local_time(ms).rsplit(' ').next().unwrap_or_default().to_string());
        let someone_new = alcyo_board::speakers::next_name(names.iter().map(String::as_str));
        let mut rows = vec![MenuRow::heading(t("its-voice-moves-too-so"))];
        rows.extend(names.iter().filter(|n| **n != from).map(|name| {
            let to = name.clone();
            MenuRow::new(shown(name), move |this, window, cx| this.move_line(i, to.clone(), window, cx))
        }));
        let to = someone_new.clone();
        rows.push(MenuRow::new(ta!("someone-new-name", name = someone_new), move |this, window, cx| this.move_line(i, to.clone(), window, cx)).glyph("ipad/person-plus").apart());
        let pull = div()
            .id("move-line")
            .flex_none()
            .h(px(34.))
            .px(px(14.))
            .flex()
            .items_center()
            .gap(px(6.))
            .rounded_full()
            .bg(alpha_of(p.accent, if theme::is_dark() { 0.2 } else { 0.1 }))
            .text_color(rgb(p.accent))
            .text_size(px(14.))
            .font_weight(FontWeight::MEDIUM)
            .cursor_pointer()
            .max_w_full()
            .child(div().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().child(t("speaker-move-line")))
            .child(icon("ipad/chevron-down").flex_none().size(px(14.)));
        Some(
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .p(px(14.))
                .rounded(px(14.))
                .bg(ipad_dialogs::well())
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(ipad::who(names, &from, 22., true).flex_none())
                        .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().text_size(px(13.)).text_color(rgb(p.muted)).child(match when {
                            Some(when) => format!("{} · {when}", shown(&from)),
                            None => shown(&from),
                        })),
                )
                .child(div().text_size(px(15.)).line_height(gpui_kit::relative(1.45)).child(said))
                .child(div().flex().min_w_0().child(self.ipad_menu("speaker-move", pull, rows, false, cx)))
                .into_any_element(),
        )
    }

    /// Rename… and Merge as iOS alerts: a small card over a dimmed screen, the title, what it does, a field for the
    /// new name, and the two answers side by side under a hairline.
    pub(super) fn ipad_speaker_alert(&self, f: &super::ipad::Frame, cx: &mut Context<Self>) -> Option<AnyElement> {
        let alert = self.speaker_alert.clone()?;
        // Kept above the keyboard the field brings up, the field and the answers on screen.
        let room = f.alert_room(290.0);
        let p = pal();
        let dark = theme::is_dark();
        let names = self.live.speakers();
        let close = cx.listener(|this, _, window, cx| {
            this.speaker_alert = None;
            this.ipad_card_closed(window, cx);
            cx.notify();
        });
        let (title, message, field, action, danger, enabled): (String, String, bool, &'static str, bool, bool) = match &alert {
            SpeakerAlert::Rename(from) => {
                let to = self.speaker_name.read(cx).value().trim().to_string();
                let (lines, items, boards) = self.live.speaker_impact(from);
                let affects = ta!("affects-lines-transcript-lines-and", lines = lines, items = items, boards = boards);
                // A name someone already has makes it a merge, and says so.
                let answer = rename_answer(&names, from, &to);
                let merge = answer == RenameAnswer::Merge;
                let message = if merge { ta!("to-already-exists-so-from", from = from.clone(), to = to.clone()) } else { affects };
                (ta!("speaker-rename-title", name = shown(from)), message, true, if merge { t("merge") } else { t("rename") }, merge, answer != RenameAnswer::Nothing)
            }
            SpeakerAlert::Merge(from, to) => {
                let (lines, items, boards) = self.live.speaker_impact(from);
                let affects = ta!("affects-lines-transcript-lines-and", lines = lines, items = items, boards = boards);
                (
                    ta!("speaker-merge-title", from = shown(from), to = shown(to)),
                    format!("{}\n\n{affects}", ta!("speaker-merge-message", from = shown(from), to = shown(to))),
                    false,
                    t("merge"),
                    true,
                    true,
                )
            }
        };
        let go = alert.clone();
        let answer = |id: &'static str, text: &'static str, color: u32, bold: bool| {
            div().id(id).flex_1().h(px(44.)).flex().items_center().justify_center().text_size(px(16.)).text_color(rgb(color)).when(bold, |d| d.font_weight(FontWeight::SEMIBOLD)).cursor_pointer().active(|d| d.bg(ipad_dialogs::well()))
                .child(text)
        };
        let card = div()
            .id("speaker-alert")
            .occlude()
            .w(px(room.width))
            .max_h(px(room.height))
            .flex()
            .flex_col()
            .rounded(px(16.))
            .overflow_hidden()
            .bg(if dark { rgb(0x2c_2c_2e).into() } else { gpui_kit::Hsla::from(rgb(p.surface)) })
            .shadow(vec![BoxShadow { color: alpha_of(0, if dark { 0.6 } else { 0.25 }), offset: point(px(0.), px(18.)), blur_radius: px(50.), spread_radius: px(0.), inset: false }])
            .on_click(|_, _, cx| cx.stop_propagation())
            // The words scroll when a long name leaves too little room; the answers under them always show.
            .child(
                div()
                    .id("speaker-alert-words")
                    // Its own height, given up only as far as the card's most allows: the card has no height of its
                    // own for a share of it to be taken from.
                    .flex_shrink_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(6.))
                    .px(px(18.))
                    .pt(px(20.))
                    .pb(px(16.))
                    .child(div().text_center().text_size(px(17.)).font_weight(FontWeight::SEMIBOLD).child(title))
                    .child(div().text_center().text_size(px(13.)).line_height(gpui_kit::relative(1.4)).text_color(rgb(p.muted)).child(message))
                    .when(field, |d| d.child(div().mt(px(6.)).w_full().h(px(34.)).px(px(8.)).flex().items_center().rounded(px(8.)).bg(ipad_dialogs::well()).child(div().flex_1().min_w_0().h_full().child(crate::scribble::field_fill(&self.speaker_name, Input::new(&self.speaker_name).appearance(false)))))),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .border_t_1()
                    .border_color(rgb(p.line))
                    .child(answer("speaker-alert-cancel", t("cancel"), p.accent, false).on_click(close))
                    .child(div().w(px(1.)).bg(rgb(p.line)))
                    .child(answer("speaker-alert-go", action, if danger { p.danger } else { p.accent }, true).when(!enabled, |d| d.opacity(0.35)).when(enabled, |d| {
                        d.on_click(cx.listener(move |this, _, window, cx| this.speaker_alert_answer(&go, window, cx)))
                    })),
            );
        Some(
            div()
                .id("speaker-alert-veil")
                .occlude()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .pt(px(room.top))
                .pb(px(room.bottom))
                .px(px(room.side))
                .flex()
                .items_center()
                .justify_center()
                .bg(alpha_of(0, if dark { 0.45 } else { 0.2 }))
                .on_click(cx.listener(|this, e: &gpui_kit::ClickEvent, window, cx| {
                    if crate::platform::touch_is_pencil() && crate::scribble::claims(e.position(), window) {
                        return;
                    }
                    this.speaker_alert = None;
                    this.ipad_card_closed(window, cx);
                    cx.notify();
                }))
                .child(card)
                .into_any_element(),
        )
    }
}

/// The corner radius of the grouped cards here.
const CARD_RADIUS: f32 = 14.0;

/// Which of its corners row `i` of `n` in a grouped card shares with the card: the first the top two, the last the
/// bottom two. A lit row's highlight takes those, so it never shows square past the card's round corners (a card's
/// clip is square: it does not round what is inside it).
pub(crate) fn row_corners(i: usize, n: usize) -> (bool, bool) {
    (i == 0, n > 0 && i == n - 1)
}

/// Whether the hairline above row `i` is drawn: not above the first, and not beside a lit row, whose highlight
/// already parts it from its neighbours.
pub(crate) fn separator_shown(i: usize, lit: &[bool]) -> bool {
    i > 0 && !lit.get(i).copied().unwrap_or(false) && !lit.get(i - 1).copied().unwrap_or(false)
}

fn alpha_of(color: u32, a: f32) -> gpui_kit::Hsla {
    let mut c: gpui_kit::Hsla = rgb(color).into();
    c.a = a;
    c
}

impl Workbench {
    /// The people ticked for this meeting who have not spoken yet, apart from the speakers.
    fn expected_list(&self) -> Option<AnyElement> {
        let p = pal();
        let expected = self.expected_not_heard();
        if expected.is_empty() {
            return None;
        }
        let rows = expected.iter().enumerate().map(|(i, person)| {
            div()
                .relative()
                .min_h(px(47.))
                .py(px(5.))
                .flex()
                .items_center()
                .gap(px(12.))
                .pl(px(14.))
                .pr(px(8.))
                .when(i > 0, |d| d.child(div().absolute().top_0().left(px(52.)).right_0().h(px(1.)).bg(rgb(p.line))))
                .child(super::people_ui::avatar(&person.name, 26.).opacity(0.5))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(1.))
                        .child(div().text_size(px(15.5)).overflow_hidden().text_ellipsis().whitespace_nowrap().child(person.name.clone()))
                        .child(div().flex().items_center().gap(px(4.)).text_size(px(12.)).text_color(rgb(if person.voice.is_some() { super::people_ui::good() } else { p.faint })).child(icon("ipad/waveform").flex_none().size(px(13.))).child(div().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().child(if person.voice.is_some() { t("ppl-has-voiceprint") } else { t("ppl-no-voiceprint-yet") }))),
                )
                .child(div().flex_none().text_size(px(13.5)).text_color(rgb(p.faint)).child("—"))
                .child(div().flex_none().w(px(30.)).flex().justify_center().text_color(rgb(p.faint)).child(icon("ipad/chevron-right").size(px(15.))))
        });
        Some(
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(div().px(px(4.)).pt(px(6.)).pb(px(2.)).text_size(px(11.)).text_color(rgb(p.faint)).child(t("ppl-expected").to_uppercase()))
                .child(div().flex().flex_col().rounded(px(14.)).overflow_hidden().bg(ipad_dialogs::well()).children(rows))
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    /// Return in the Rename alert's field renames the speaker the alert is for, as its Rename does, and nothing else:
    /// not a name someone has (Merge is only tapped), not an empty or the same name, not with no alert or a Merge
    /// alert up, not a speaker gone meanwhile, not when the meeting cannot be edited.
    #[test]
    fn return_renames_only_the_alerts_speaker_and_never_merges() {
        use super::{return_renames, SpeakerAlert};
        let names: Vec<String> = ["Speaker 1", "Speaker 2", "Ann"].iter().map(|s| s.to_string()).collect();
        let rename = SpeakerAlert::Rename("Speaker 1".into());
        assert_eq!(return_renames(&names, Some(&rename), " Bo ", true), Some("Speaker 1".into()));
        assert_eq!(return_renames(&names, Some(&rename), "Ann", true), None, "a merge: only by tapping Merge");
        assert_eq!(return_renames(&names, Some(&rename), "Speaker 2", true), None);
        assert_eq!(return_renames(&names, Some(&rename), "  ", true), None, "empty");
        assert_eq!(return_renames(&names, Some(&rename), "Speaker 1", true), None, "the same name");
        assert_eq!(return_renames(&names, Some(&rename), "Bo", false), None, "read only");
        assert_eq!(return_renames(&names, None, "Bo", true), None, "no alert: never the panel's chosen speaker");
        assert_eq!(return_renames(&names, Some(&SpeakerAlert::Merge("Speaker 1".into(), "Ann".into())), "Bo", true), None);
        assert_eq!(return_renames(&names, Some(&SpeakerAlert::Rename("Speaker 9".into())), "Bo", true), None, "gone meanwhile");
    }

    use super::*;

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    /// Rename… renames to a new name, merges into a name someone has, and does nothing for an empty or the same one.
    #[test]
    fn a_lit_row_takes_the_card_corners_it_touches_and_drops_its_hairlines() {
        assert_eq!(row_corners(0, 1), (true, true), "alone, all four");
        assert_eq!(row_corners(0, 2), (true, false));
        assert_eq!(row_corners(1, 2), (false, true));
        assert_eq!(row_corners(1, 3), (false, false));
        assert_eq!(row_corners(0, 0), (true, false));
        // Speaker B lit, last of two: no hairline between A and B.
        assert!(!separator_shown(1, &[false, true]));
        // A lit, first: none under it either.
        assert!(!separator_shown(1, &[true, false]));
        // Nothing lit: every row but the first has one.
        assert!(!separator_shown(0, &[false, false, false]));
        assert!(separator_shown(1, &[false, false, false]) && separator_shown(2, &[false, false, false]));
        // The middle lit of three: neither hairline beside it.
        assert!(!separator_shown(1, &[false, true, false]) && !separator_shown(2, &[false, true, false]));
    }

    /// A speaker's row at the widths the side panel takes, from its narrowest (280) to wide: the name always keeps
    /// room, the line count goes before the chip, and nothing is placed over anything else.
    #[test]
    fn a_narrow_row_drops_the_line_count_then_the_chip_never_the_name() {
        let row = |panel: f32, name: &str, next: bool, lines: &str| {
            let chip = if next { 7.0 * 2.0 + 13.0 + 4.0 + text_w("next", 11.5) } else { 0.0 };
            let name_w = text_w(name, 15.5);
            let count_w = text_w(lines, 13.5);
            let room = panel - ROW_CHROME;
            let fit = row_fit(room, name_w, chip, count_w);
            // What is shown fits beside the part of the name it keeps.
            let used = name_w.min(NAME_KEEP) + if fit.0 { ROW_GAP + chip } else { 0.0 } + if fit.1 { ROW_GAP + count_w } else { 0.0 };
            assert!(used <= room || fit == (false, false), "{panel} {name}: {fit:?} uses {used} of {room}");
            fit
        };
        // Wide, as 309: everything.
        assert_eq!(row(420.0, "简律纯", true, "16 lines"), (true, true));
        assert_eq!(row(360.0, "简律纯", true, "16 lines"), (true, true));
        // Narrower, as 310 to 312: the line count goes first, the chip stays.
        assert_eq!(row(300.0, "简律纯", true, "89 lines"), (true, false));
        // The narrowest a panel gets (a card, 260): a short name keeps the chip; a long one, cut short, stands alone.
        assert_eq!(row(260.0, "简律纯", true, "89 lines"), (true, false));
        assert_eq!(row(260.0, "Alexandra Kowalczyk", true, "189 lines"), (false, false));
        // No chip: the count stays while it fits, then goes.
        assert_eq!(row(320.0, "Speaker A", false, "16 lines"), (false, true));
        assert_eq!(row(230.0, "Speaker A", false, "16 lines"), (false, false));
        // Unknown width (not laid out yet): everything.
        assert_eq!(row_fit(f32::INFINITY, 300.0, 50.0, 60.0), (true, true));
        // Chinese counts too.
        assert_eq!(row(300.0, "简律纯", true, "89 行"), (true, true));
        for panel in [200.0, 260.0, 280.0, 300.0, 320.0, 360.0, 420.0, 600.0] {
            for name in ["简律纯", "Speaker A", "Alexandra Kowalczyk", "ジョン・スミス"] {
                let (chip, count) = row(panel, name, true, "16 lines");
                // Never the count without the chip it outranks.
                assert!(chip || !count, "{panel} {name}");
            }
        }
    }

    #[test]
    fn a_typed_name_renames_or_merges() {
        let all = names(&["A", "B", "Li Wei"]);
        assert_eq!(rename_answer(&all, "A", "  "), RenameAnswer::Nothing);
        assert_eq!(rename_answer(&all, "A", "A"), RenameAnswer::Nothing);
        assert_eq!(rename_answer(&all, "A", " Mia "), RenameAnswer::Rename);
        assert_eq!(rename_answer(&all, "A", "Li Wei"), RenameAnswer::Merge);
    }

    /// Merge into lists everyone but the speaker, in the order they spoke.
    #[test]
    fn merge_into_lists_the_others() {
        let all = names(&["A", "B", "C"]);
        assert_eq!(merge_targets(&all, "B"), names(&["A", "C"]));
        assert!(merge_targets(&names(&["A"]), "A").is_empty());
    }
}
