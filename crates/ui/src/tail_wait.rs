//! Leaving a meeting while its last sentences are still being heard.
//!
//! Listening stops as the meeting is left (`leave`; the next meeting opens quiet), and what the ear still holds of it
//! comes a moment later: said with that meeting ([`crate::pipeline::Event::Spoken`]), it would arrive when another is
//! open and be lost. So the window stays on the meeting until the ear has heard it to its end
//! ([`crate::pipeline::Event::HeardToEnd`]), then goes on to what was asked: another meeting opens by itself. It never
//! gives up on its own: after a while it says it is taking long, and switching now, with what is unfinished not kept,
//! is the person's choice, as is staying.

use super::*;
use gpui_kit::{AnyElement, SharedString};

/// What leaving was for, done once the meeting is heard to its end.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Next {
    NewMeeting,
    /// A template's topics, and the scene it was offered in.
    NewFrom(Vec<String>, Option<alcyo_agent::scene::Scene>),
    Open(String),
    /// Closing the window, or quitting from the tray, the menu or the Dock: the app quits, saved.
    Quit,
    /// What was read for import, as a new meeting: the pages chosen of it.
    Import(super::ImportChoice),
}

pub(super) struct TailWait {
    /// The meeting being heard to its end: waiting ends if it is no longer the one open.
    meeting: String,
    next: Option<Next>,
    since: Instant,
    /// The reminder that it is taking long is set to come once.
    reminder_set: bool,
}

/// After this, the wait says it is taking long, and goes on waiting.
const LONG: Duration = Duration::from_secs(30);

/// What a wait put away and brings back if it is cancelled: the Import panel, for an import waiting.
fn back_to(next: Option<&Next>) -> Option<Panel> {
    matches!(next, Some(Next::Import(_))).then_some(Panel::Import)
}

/// Whether leaving waits: for sound still being heard, unless switching now was chosen.
fn must_wait(hearing: bool, switch_now: bool) -> bool {
    hearing && !switch_now
}

impl Workbench {
    /// Leaving, for `next`: whether to go on now. Not when sound is still being heard; then the window waits on
    /// this meeting and does `next` itself once it is heard to its end. Without `next` (an update's restart, a fresh
    /// import), it says to try again then, and does not do it later on its own.
    pub(super) fn tail_holds(&mut self, next: Option<Next>) -> bool {
        if !must_wait(self.pipeline.hearing_the_tail(), std::mem::take(&mut self.tail_switch_now)) {
            self.tail_wait = None;
            return false;
        }
        let meeting = self.live.id().to_string();
        let since = self.tail_wait.as_ref().filter(|w| w.meeting == meeting).map_or_else(Instant::now, |w| w.since);
        self.tail_wait = Some(TailWait { meeting, next, since, reminder_set: false });
        self.clear_the_way();
        true
    }

    /// Waiting, the notice is over the board: the meetings' list floating over it on the iPad (or in a narrow window),
    /// a menu out from the rail, a page in place of the board, are put away so it is seen whole and its buttons reached.
    fn clear_the_way(&mut self) {
        if self.ipad_sidebar_shown() {
            self.ipad_toggle_sidebar();
        }
        self.ipad.rail.pop = None;
        self.sidebar_narrow = false;
        if !self.panel.beside_board() {
            self.panel = Panel::Transcript;
            self.start_side();
        }
    }

    /// `stream` is heard to its end, its sentences taken in before this: on to what leaving was for, if nothing
    /// more is still being heard. An old listening's end does not let go of a newer one's.
    pub(super) fn tail_heard(&mut self, stream: u64, cx: &mut Context<Self>) {
        if !self.pipeline.heard_to_end(stream) || self.pipeline.hearing_the_tail() {
            return;
        }
        let Some(wait) = self.tail_wait.take() else { return };
        if wait.meeting != self.live.id() {
            return;
        }
        self.switch_to(wait.next, cx);
    }

    /// Listening again here: the meeting is not being left.
    pub(super) fn tail_stays(&mut self) {
        self.tail_wait = None;
    }

    /// What this meeting still had to say (its board model's failure, say) is not carried to the next one.
    fn switch_to(&mut self, next: Option<Next>, cx: &mut Context<Self>) {
        if next.is_some() {
            self.notice = None;
        }
        self.go_on(next, cx);
    }

    fn go_on(&mut self, next: Option<Next>, cx: &mut Context<Self>) {
        match next {
            Some(Next::NewMeeting) => self.new_meeting(cx),
            Some(Next::NewFrom(topics, offered_in)) => self.new_meeting_from(topics, offered_in, cx),
            Some(Next::Open(id)) => self.open_meeting(&id, cx),
            Some(Next::Quit) => self.quit_app(cx),
            Some(Next::Import(choice)) => self.place_read_import(true, choice, cx),
            None => {}
        }
    }

    /// What the wait says, and the reminder that it is taking long, set to come once: its words, the words added once
    /// it is long, and the answer that goes on now (none when there is nothing to go on to).
    /// Whether the wait for this meeting's last sentence is said over everything (its alert on the iPad).
    pub(super) fn tail_alert_up(&self) -> bool {
        self.tail_wait.as_ref().is_some_and(|w| w.meeting == self.live.id())
    }

    fn tail_words(&mut self, cx: &mut Context<Self>) -> Option<(SharedString, Option<SharedString>, Option<SharedString>)> {
        let live = self.live.id().to_string();
        let wait = self.tail_wait.as_mut().filter(|w| w.meeting == live)?;
        let long = wait.since.elapsed() >= LONG;
        if !long && !wait.reminder_set {
            wait.reminder_set = true;
            let left = LONG.saturating_sub(wait.since.elapsed());
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(left).await;
                let _ = this.update(cx, |_, cx| cx.notify());
            })
            .detach();
        }
        let (text, more, now) = match wait.next {
            Some(Next::Quit) => ("tail-wait-quit", "tail-wait-long-quit", Some("tail-quit-now")),
            Some(_) => ("tail-wait", "tail-wait-long", Some("tail-switch-now")),
            None => ("tail-wait-again", "tail-wait-long-plain", None),
        };
        Some((t(text).into(), long.then(|| t(more).into()), now.map(|now| t(now).into())))
    }

    fn tail_cancel(&mut self, cx: &mut Context<Self>) {
        // Staying on this meeting: its last sentences still come to it, and nothing switches later. What was put away
        // for the wait comes back: an import's preview, its pages as chosen.
        if let Some(panel) = self.tail_wait.take().and_then(|w| back_to(w.next.as_ref())) {
            if matches!(self.import, ImportState::Ready(_)) {
                self.panel = panel;
            }
        }
        cx.notify();
    }

    fn tail_now(&mut self, cx: &mut Context<Self>) {
        if let Some(wait) = self.tail_wait.take() {
            alcyo_diag::event("speech.tail_skipped", serde_json::json!({ "waited_ms": wait.since.elapsed().as_millis() as u64 }));
            self.tail_switch_now = true;
            self.switch_to(wait.next, cx);
            self.tail_switch_now = false;
        }
        cx.notify();
    }

    /// Over the board with the other notices, on the desktop. On the iPad it is an alert over everything instead
    /// ([`Self::ipad_tail_alert`]), as a sheet or the transcript there can cover the board.
    pub(super) fn tail_notice(&mut self, float: impl Fn() -> gpui_kit::Div, cx: &mut Context<Self>) -> Option<AnyElement> {
        if crate::platform::ipad_layout() {
            return None;
        }
        let (text, more, now) = self.tail_words(cx)?;
        // Two rows, so a long translation wraps and both buttons stay whole and within reach on a narrow window.
        Some(
            float()
                .id("tail-notice")
                .w_full()
                .max_w(px(560.))
                .px_3()
                .py(px(theme::space::S))
                .flex_col()
                .gap_2()
                .text_ui()
                .child(
                    div()
                        .flex()
                        .items_start()
                        .gap_2()
                        .child(div().mt(px(6.)).size(px(8.)).flex_none().rounded_full().bg(rgb(pal().recording)))
                        .child(div().flex_1().min_w_0().flex().flex_col().child(text).when_some(more, |d, more| d.child(div().text_small().text_color(rgb(pal().muted)).child(more)))),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .justify_end()
                        .gap_2()
                        .child(button("tail-stay", t("cancel")).on_click(cx.listener(|this, _, _, cx| this.tail_cancel(cx))))
                        .when_some(now, |d, now| d.child(button("tail-switch-now", now).on_click(cx.listener(|this, _, _, cx| this.tail_now(cx))))),
                )
                .into_any_element(),
        )
    }

    /// On the iPad: an alert over everything, the sheet and the transcript included, kept inside the safe area and
    /// above the keyboard, laid out afresh for each size the window takes (split view). Its answers are rows of their
    /// own, each at least 44 pt high, so long words wrap rather than push one off.
    pub(super) fn ipad_tail_alert(&mut self, f: &super::ipad::Frame, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !crate::platform::ipad_layout() {
            return None;
        }
        let (text, more, now) = self.tail_words(cx)?;
        let room = f.alert_room(300.0);
        let p = pal();
        let dark = theme::is_dark();
        let answer = |id: &'static str, text: SharedString, bold: bool| {
            div()
                .id(id)
                .w_full()
                .min_h(px(44.))
                .px(px(14.))
                .py(px(10.))
                .flex()
                .items_center()
                .justify_center()
                .text_center()
                .text_size(px(16.))
                .text_color(rgb(p.accent))
                .when(bold, |d| d.font_weight(gpui_kit::FontWeight::SEMIBOLD))
                .border_t_1()
                .border_color(rgb(p.line))
                .cursor_pointer()
                .active(|d| d.bg(super::ipad_dialogs::well()))
                .child(text)
        };
        let card = div()
            .id("tail-alert")
            .occlude()
            .w(px(room.width))
            .max_h(px(room.height))
            .flex()
            .flex_col()
            .rounded(px(16.))
            .overflow_hidden()
            .bg(if dark { rgb(0x2c_2c_2e).into() } else { gpui_kit::Hsla::from(rgb(p.surface)) })
            .on_click(|_, _, cx| cx.stop_propagation())
            // The words scroll when the room is short; the answers under them always show.
            .child(
                div()
                    .id("tail-alert-words")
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
                    .child(div().text_center().text_size(px(15.)).line_height(gpui_kit::relative(1.4)).child(text))
                    .when_some(more, |d, more| d.child(div().text_center().text_size(px(13.)).line_height(gpui_kit::relative(1.4)).text_color(rgb(p.muted)).child(more))),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_none()
                    .when_some(now, |d, now| d.child(answer("tail-alert-now", now, false).on_click(cx.listener(|this, _, _, cx| this.tail_now(cx)))))
                    .child(answer("tail-alert-cancel", t("cancel").into(), true).on_click(cx.listener(|this, _, _, cx| this.tail_cancel(cx)))),
            );
        Some(
            div()
                .id("tail-alert-veil")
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
                .bg({
                    let mut veil: gpui_kit::Hsla = rgb(0).into();
                    veil.a = if dark { 0.45 } else { 0.2 };
                    veil
                })
                .child(card)
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{back_to, must_wait, Next, Panel};

    #[test]
    fn cancelling_an_import_waiting_brings_its_preview_back_and_nothing_else() {
        assert_eq!(back_to(Some(&Next::Import(super::super::ImportChoice { file: "a.pdf".into(), pages: vec![2, 4] }))), Some(Panel::Import));
        assert_eq!(back_to(Some(&Next::NewMeeting)), None);
        assert_eq!(back_to(Some(&Next::Quit)), None);
        assert_eq!(back_to(None), None);
    }

    #[test]
    fn leaving_waits_only_for_sound_still_heard_and_not_when_told_to_go() {
        assert!(must_wait(true, false), "sound still being heard: wait");
        assert!(!must_wait(true, true), "switching now was chosen");
        assert!(!must_wait(false, false), "nothing is being heard: leave as before");
    }
}
