//! Leaving a meeting whose sound is kept, while its last sentences are still being heard.
//!
//! Kept to a file, listening stops as the meeting is left (`leave`), and what the ear still holds of it comes a moment
//! later: said with that meeting ([`crate::pipeline::Event::Spoken`]), it would arrive when another is open and be lost.
//! So the window stays on the meeting until the ear has heard it to its end ([`crate::pipeline::Event::HeardToEnd`]),
//! then goes on to what was asked: another meeting opens by itself. It never gives up on its own: after a while it
//! says it is taking long, and switching now, with what is unfinished not kept, is the person's choice, as is staying.
//! Not kept, listening goes on into the next meeting as before, and nothing waits.

use super::*;
use gpui_kit::AnyElement;

/// What leaving was for, done once the meeting is heard to its end.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Next {
    NewMeeting,
    NewFrom(Vec<String>),
    Open(String),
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

/// Whether leaving waits: for kept sound still being heard, unless switching now was chosen.
fn must_wait(hearing_kept_sound: bool, switch_now: bool) -> bool {
    hearing_kept_sound && !switch_now
}

impl Workbench {
    /// Leaving, for `next`: whether to go on now. Not when kept sound is still being heard; then the window waits on
    /// this meeting and does `next` itself once it is heard to its end. Without `next` (an update's restart, a fresh
    /// import), it says to try again then, and does not do it later on its own.
    pub(super) fn tail_holds(&mut self, next: Option<Next>) -> bool {
        if !must_wait(self.pipeline.hearing_kept_sound(), std::mem::take(&mut self.tail_switch_now)) {
            self.tail_wait = None;
            return false;
        }
        let meeting = self.live.id().to_string();
        let since = self.tail_wait.as_ref().filter(|w| w.meeting == meeting).map_or_else(Instant::now, |w| w.since);
        self.tail_wait = Some(TailWait { meeting, next, since, reminder_set: false });
        true
    }

    /// Kept `stream` is heard to its end, its sentences taken in before this: on to what leaving was for, if nothing
    /// more is still being heard. An old listening's end does not let go of a newer one's.
    pub(super) fn tail_heard(&mut self, stream: u64, cx: &mut Context<Self>) {
        if !self.pipeline.heard_to_end(stream) || self.pipeline.hearing_kept_sound() {
            return;
        }
        let Some(wait) = self.tail_wait.take() else { return };
        if wait.meeting != self.live.id() {
            return;
        }
        self.go_on(wait.next, cx);
    }

    /// Listening again here: the meeting is not being left.
    pub(super) fn tail_stays(&mut self) {
        self.tail_wait = None;
    }

    fn go_on(&mut self, next: Option<Next>, cx: &mut Context<Self>) {
        match next {
            Some(Next::NewMeeting) => self.new_meeting(cx),
            Some(Next::NewFrom(topics)) => self.new_meeting_from(topics, cx),
            Some(Next::Open(id)) => self.open_meeting(&id, cx),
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
        let text = if goes_on { t("tail-wait") } else { t("tail-wait-again") };
        Some(
            float()
                .id("tail-notice")
                .max_w(px(560.))
                .pl_3()
                .pr_1()
                .py(px(4.))
                .gap_2()
                .text_ui()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .py(px(2.))
                        .flex()
                        .flex_col()
                        .child(div().flex().items_center().gap_2().child(div().size(px(8.)).flex_none().rounded_full().bg(rgb(pal().recording))).child(text))
                        .when(long, |d| d.child(div().text_small().text_color(rgb(pal().muted)).child(t("tail-wait-long")))),
                )
                .when(goes_on, |d| {
                    d.child(button("tail-switch-now", t("tail-switch-now")).on_click(cx.listener(|this, _, _, cx| {
                        if let Some(wait) = this.tail_wait.take() {
                            alcyo_diag::event("speech.tail_skipped", serde_json::json!({ "waited_ms": wait.since.elapsed().as_millis() as u64 }));
                            this.tail_switch_now = true;
                            this.go_on(wait.next, cx);
                            this.tail_switch_now = false;
                        }
                        cx.notify();
                    })))
                })
                .child(button("tail-stay", t("cancel")).on_click(cx.listener(|this, _, _, cx| {
                    this.tail_wait = None;
                    cx.notify();
                })))
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::must_wait;

    #[test]
    fn leaving_waits_only_for_kept_sound_still_heard_and_not_when_told_to_go() {
        assert!(must_wait(true, false), "kept sound still being heard: wait");
        assert!(!must_wait(true, true), "switching now was chosen");
        assert!(!must_wait(false, false), "nothing kept is being heard: leave as before");
    }
}
