//! Leaving a meeting while its last sentences are still being heard.
//!
//! Listening stops as the meeting is left (`leave`; the next meeting opens quiet), and what the ear still holds of it
//! comes a moment later: said with that meeting ([`crate::pipeline::Event::Spoken`]), it would arrive when another is
//! open and be lost. So the window stays on the meeting until the ear has heard it to its end
//! ([`crate::pipeline::Event::HeardToEnd`]), then goes on to what was asked: another meeting opens by itself. It never
//! gives up on its own: after a while it says it is taking long, and switching now, with what is unfinished not kept,
//! is the person's choice, as is staying.

use super::*;
use gpui_kit::AnyElement;

/// What leaving was for, done once the meeting is heard to its end.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Next {
    NewMeeting,
    NewFrom(Vec<String>),
    Open(String),
    /// Closing the window, or quitting from the tray, the menu or the Dock: the app quits, saved.
    Quit,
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
            Some(Next::NewFrom(topics)) => self.new_meeting_from(topics, cx),
            Some(Next::Open(id)) => self.open_meeting(&id, cx),
            Some(Next::Quit) => self.quit_app(cx),
            None => {}
        }
    }

    /// Over the board with the other notices, on the desktop and the iPad alike.
    pub(super) fn tail_notice(&mut self, float: impl Fn() -> gpui_kit::Div, cx: &mut Context<Self>) -> Option<AnyElement> {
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
        let goes_on = wait.next.is_some();
        let (text, now) = match wait.next {
            Some(Next::Quit) => (t("tail-wait-quit"), t("tail-quit-now")),
            Some(_) => (t("tail-wait"), t("tail-switch-now")),
            None => (t("tail-wait-again"), t("tail-switch-now")),
        };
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
                        .child(div().flex_1().min_w_0().flex().flex_col().child(text).when(long, |d| d.child(div().text_small().text_color(rgb(pal().muted)).child(t("tail-wait-long"))))),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .justify_end()
                        .gap_2()
                        .child(button("tail-stay", t("cancel")).on_click(cx.listener(|this, _, _, cx| {
                            // Staying on this meeting: its last sentences still come to it, and nothing switches later.
                            this.tail_wait = None;
                            cx.notify();
                        })))
                        .when(goes_on, |d| {
                            d.child(button("tail-switch-now", now).on_click(cx.listener(|this, _, _, cx| {
                                if let Some(wait) = this.tail_wait.take() {
                                    alcyo_diag::event("speech.tail_skipped", serde_json::json!({ "waited_ms": wait.since.elapsed().as_millis() as u64 }));
                                    this.tail_switch_now = true;
                                    this.switch_to(wait.next, cx);
                                    this.tail_switch_now = false;
                                }
                                cx.notify();
                            })))
                        }),
                )
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::must_wait;

    #[test]
    fn leaving_waits_only_for_sound_still_heard_and_not_when_told_to_go() {
        assert!(must_wait(true, false), "sound still being heard: wait");
        assert!(!must_wait(true, true), "switching now was chosen");
        assert!(!must_wait(false, false), "nothing is being heard: leave as before");
    }
}
