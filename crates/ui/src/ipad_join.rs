//! What is circled made one topic: an alert over the board asks the topic's name, shows the outline it will make as
//! the name is typed, says why when it cannot be made, and puts it on the board as one change, which one undo takes
//! back. All by the circled things' ids (alcyo_board::graph::Graph::join_topic), never by their names.

use super::ipad_dialogs;
use super::*;
use super::ipad_card::Naming;
use alcyo_board::graph::JoinRefused;
use gpui_kit::{AnyElement, BoxShadow, FontWeight};

/// What is being made one topic, and what it was made from: the meeting, the page and the board as they were when
/// it was asked, so nothing is done to anything that has changed since.
pub(crate) struct Joining {
    ids: Vec<String>,
    meeting: u64,
    page: usize,
    before: Graph,
    /// How many rows of the outline are shown, a page more each time the rest is tapped.
    shown: usize,
}

/// The rows of the outline shown at first, and each time the rest is tapped. Every row is there to be scrolled to in
/// the alert's own words, its buttons below them and always in reach, so a second topic or the last note can be
/// checked before the change is made; only an outline longer than this is laid out a page at a time, so a vast board
/// does not lay out all its rows at once, and is read to its end by tapping for the rest.
const OUTLINE_PAGE: usize = 200;

/// Of an outline of `total` rows with `shown` asked for, how many are laid out, and how many are left to tap for.
pub(crate) fn outline_cut(total: usize, shown: usize) -> (usize, usize) {
    let laid = total.min(shown);
    (laid, total - laid)
}

/// Whether the alert opens with its name field typing: not when a request already gave the name, so the keyboard does
/// not cover the outline to check; tapping the field still edits it.
pub(crate) fn types_name_first(given: Option<&str>) -> bool {
    !given.is_some_and(|title| !title.trim().is_empty())
}

/// What is said when it cannot be made, as the key of the words.
pub(crate) fn refused_key(why: &JoinRefused) -> &'static str {
    match why {
        JoinRefused::NoTitle => "join-no-title",
        JoinRefused::TooFew => "join-too-few",
        JoinRefused::Gone(_) | JoinRefused::Changed => "join-changed",
        JoinRefused::Diagram(_) => "join-diagram",
        JoinRefused::Unsupported(_) => "join-unsupported",
    }
}

impl Workbench {
    /// Ask for the name of the topic the circled `ids` go under: `title` if a typed request gave one.
    pub(super) fn open_join(&mut self, ids: Vec<String>, title: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        if !self.editable() || self.replay.is_some() {
            return;
        }
        // One thing of its own circled (a title with what is under it) is renamed: its name is there to change.
        let one = match super::ipad_card::naming(&self.live.graph, &ids) {
            Naming::Rename(id) => self.live.graph.nodes.iter().find(|n| n.id == id).map(|n| n.label.clone()),
            _ => None,
        };
        let typing = types_name_first(title.as_deref());
        self.join_title.update(cx, |state, cx| {
            state.set_value(title.or(one).unwrap_or_default(), window, cx);
            if typing {
                state.focus(window, cx);
            }
        });
        // Named already: the keyboard goes and the board's focus holds the keys, which under the alert reach nothing
        // but Escape (Workbench::ipad_card_up), so a Return or a space just after does not make it.
        if !typing {
            window.focus(&self.focus, cx);
        }
        // Naming the topic, speech is the meeting's again.
        self.circle_voice = None;
        self.join = Some(Joining { ids, meeting: self.session().meeting(), page: self.live.page(), before: self.live.graph.clone(), shown: OUTLINE_PAGE });
        cx.notify();
    }

    /// The meeting or the page changed, or what was circled did, since it was asked: it is not done.
    fn join_stale(&self, joining: &Joining) -> bool {
        let pointed = self.ink.borrow().pointed.clone();
        !super::ipad_circle_edit::still_holds(joining.meeting, joining.page, &joining.ids, &joining.before, self.session().meeting(), self.live.page(), &pointed, &self.live.graph)
    }

    /// Make it, if it still can be: the board changes as one change and the circle goes. Else the alert stays, saying
    /// why, with what was typed.
    pub(super) fn apply_join(&mut self, cx: &mut Context<Self>) {
        let Some(joining) = self.join.as_ref() else { return };
        if !self.editable() || self.join_stale(joining) {
            cx.notify();
            return;
        }
        let title = self.join_title.read(cx).value().trim().to_string();
        let ids = joining.ids.clone();
        // Checked again where the change is made, under its lock: the board the session holds may have taken a change
        // this view has not been told of yet, and nothing circled may have moved meanwhile.
        let made = match super::ipad_card::naming(&self.live.graph, &ids) {
            // One thing of its own: renamed, by its id.
            Naming::Rename(id) if !title.is_empty() => self.session().edit_if_same(&ids, &joining.before, &[Op::Spelled(Ref::Id(id), title)]),
            _ => self.session().join_topic(&title, &ids, &joining.before).ok(),
        };
        let Some(graph) = made else {
            cx.notify();
            return;
        };
        self.join = None;
        self.lasso = None;
        let mut ink = self.ink.borrow_mut();
        ink.clear_circles();
        ink.circling = true;
        drop(ink);
        self.board_edited(graph, cx);
    }

    pub(super) fn ipad_join_alert(&self, f: &super::ipad::Frame, cx: &mut Context<Self>) -> Option<AnyElement> {
        let joining = self.join.as_ref()?;
        let p = pal();
        let dark = theme::is_dark();
        let room = f.alert_room(320.0);
        let title = self.join_title.read(cx).value().trim().to_string();
        let shown_title = if title.is_empty() { "…" } else { title.as_str() };
        // How many things of their own were circled: one is renamed, two or more made one topic.
        let naming = super::ipad_card::naming(&self.live.graph, &joining.ids);
        let rename = matches!(naming, Naming::Rename(_));
        // The outline as it will be: with no name yet, its shape under a stand-in, the name asked for.
        let outline = match &naming {
            Naming::Rename(id) => {
                let mut after = self.live.graph.clone();
                after.apply(&[Op::Spelled(Ref::Id(id.clone()), shown_title.to_string())]);
                Ok(after.outline(id))
            }
            _ => self.live.graph.join_preview(shown_title, &joining.ids),
        };
        let why = if self.join_stale(joining) {
            Some(t("join-changed"))
        } else {
            match (&outline, title.is_empty()) {
                (Err(why), _) => Some(t(refused_key(why))),
                (Ok(_), true) => Some(t("join-no-title")),
                (Ok(_), false) => None,
            }
        };
        let enabled = why.is_none();
        let rows = outline.unwrap_or_default();
        let (laid, more) = outline_cut(rows.len(), joining.shown);
        let shown = rows.into_iter().take(laid).map(|(depth, label)| {
            div()
                // Its own height in the scroll, never squeezed to fit (its overflow would let it).
                .flex_none()
                .pl(px(depth as f32 * 14.0))
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .text_size(px(if depth == 0 { 14. } else { 13. }))
                .when(depth == 0, |d| d.font_weight(FontWeight::SEMIBOLD))
                .text_color(rgb(if depth == 0 { p.text } else { p.muted }))
                .child(if depth == 0 { label } else { format!("· {label}") })
        });
        let close = cx.listener(|this, _, window, cx| {
            this.join = None;
            this.ipad_card_closed(window, cx);
            cx.notify();
        });
        let answer = |id: &'static str, text: &'static str, color: u32, bold: bool| {
            div().id(id).flex_1().h(px(44.)).flex().items_center().justify_center().text_size(px(16.)).text_color(rgb(color)).when(bold, |d| d.font_weight(FontWeight::SEMIBOLD)).cursor_pointer().active(|d| d.bg(ipad_dialogs::well())).child(text)
        };
        let card = div()
            .id("join-alert")
            .occlude()
            .w(px(room.width))
            .max_h(px(room.height))
            .flex()
            .flex_col()
            .rounded(px(16.))
            .overflow_hidden()
            .bg(if dark { rgb(0x2c_2c_2e).into() } else { gpui_kit::Hsla::from(rgb(p.surface)) })
            .shadow(vec![BoxShadow { color: shade(if dark { 0.6 } else { 0.25 }), offset: point(px(0.), px(18.)), blur_radius: px(50.), spread_radius: px(0.), inset: false }])
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .id("join-alert-words")
                    // Its own height, given up only as far as the card's most allows.
                    .flex_shrink_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .px(px(18.))
                    .pt(px(20.))
                    .pb(px(16.))
                    .child(div().text_center().text_size(px(17.)).font_weight(FontWeight::SEMIBOLD).child(t(if rename { "join-rename-title" } else { "join-title" })))
                    .when_some(alert_message(&naming), |d, message| d.child(div().text_center().text_size(px(13.)).line_height(gpui_kit::relative(1.4)).text_color(rgb(p.muted)).child(message)))
                    .child(div().w_full().h(px(34.)).px(px(8.)).flex().items_center().rounded(px(8.)).bg(ipad_dialogs::well()).child(div().flex_1().min_w_0().h_full().child(crate::scribble::field_fill(&self.join_title, Input::new(&self.join_title).appearance(false)))))
                    .child(div().flex_none().flex().flex_col().gap(px(3.)).pt(px(4.)).children(shown).when(more > 0, |d| {
                        // The rest, a page at a time, in the same scroll.
                        d.child(div().id("join-more").flex_none().min_h(px(44.)).flex().items_center().text_size(px(13.)).text_color(rgb(p.accent)).cursor_pointer().child(ta!("join-more", n = more)).on_click(cx.listener(|this, _, _, cx| {
                            if let Some(joining) = this.join.as_mut() {
                                joining.shown += OUTLINE_PAGE;
                            }
                            cx.notify();
                        })))
                    }))
                    .when_some(why, |d, why| d.child(div().text_size(px(13.)).text_color(rgb(p.warning)).child(why))),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .border_t_1()
                    .border_color(rgb(p.line))
                    .child(answer("join-cancel", t("cancel"), p.accent, false).on_click(close))
                    .child(div().w(px(1.)).bg(rgb(p.line)))
                    .child(answer("join-go", t(if rename { "join-rename-apply" } else { "join-apply" }), p.accent, true).when(!enabled, |d| d.opacity(0.35)).when(enabled, |d| d.on_click(cx.listener(|this, _, window, cx| {
                        this.apply_join(cx);
                        this.ipad_card_closed(window, cx);
                    })))),
            );
        Some(
            div()
                .id("join-alert-veil")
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
                .bg(shade(if dark { 0.45 } else { 0.2 }))
                .on_click(cx.listener(|this, e: &gpui_kit::ClickEvent, window, cx| {
                    if crate::platform::touch_is_pencil() && crate::scribble::claims(e.position(), window) {
                        return;
                    }
                    this.join = None;
                    this.ipad_card_closed(window, cx);
                    cx.notify();
                }))
                .child(card)
                .into_any_element(),
        )
    }
}

/// What the alert says under its title. One thing circled, a line or a title with what is under it, has only its own
/// name changed: said as that alone. Two or more are made one topic: how many, then what that does. What cannot be
/// either says nothing here, neither a count of none nor what One topic would do: only why, under its outline.
fn alert_message(naming: &Naming) -> Option<String> {
    match naming {
        Naming::Rename(_) => Some(t("join-rename-message").to_string()),
        Naming::Join(count) => Some(format!("{} {}", ta!("join-count", n = *count), t("join-message"))),
        Naming::Refused(_) => None,
    }
}

fn shade(a: f32) -> gpui_kit::Hsla {
    let mut c: gpui_kit::Hsla = rgb(0).into();
    c.a = a;
    c
}

#[cfg(test)]
mod tests {
    use super::{alert_message, outline_cut, refused_key, types_name_first, Naming, OUTLINE_PAGE};
    use alcyo_board::graph::JoinRefused;

    /// Every reason it cannot be made is said, in words of its own.
    #[test]
    fn every_refusal_is_said() {
        for why in [JoinRefused::NoTitle, JoinRefused::TooFew, JoinRefused::Gone("n1".into()), JoinRefused::Diagram("n2".into()), JoinRefused::Unsupported("n3".into())] {
            let key = refused_key(&why);
            assert_ne!(crate::i18n::t(key), key, "{why:?}");
        }
        for key in ["join-title", "join-message", "join-apply", "join-placeholder", "join-changed", "ipad-join", "join-rename-title", "join-rename-message", "join-rename-apply"] {
            assert_ne!(crate::i18n::t(key), key);
        }
    }

    /// One thing circled is only renamed, and the alert says just that, never that a lone line is a title with
    /// things under it, nor how many were circled; two or more still say how many, and that they are made one topic.
    #[test]
    fn a_rename_says_only_that_its_name_changes() {
        let one = alert_message(&Naming::Rename("n1".into())).unwrap();
        assert_eq!(one, crate::i18n::t("join-rename-message"));
        assert!(!one.contains(&*crate::ta!("join-count", n = 1)), "{one}");
        let two = alert_message(&Naming::Join(2)).unwrap();
        assert_eq!(two, format!("{} {}", crate::ta!("join-count", n = 2), crate::i18n::t("join-message")));
        assert!(!two.contains(&*crate::i18n::t("join-rename-message")), "{two}");
        // Refused (several boxes of a diagram): no count of none, no word of making one topic.
        assert_eq!(alert_message(&Naming::Refused(JoinRefused::Diagram("n1".into()))), None);
    }

    /// Found on an iPad mini 6 in landscape: a request that named the topic opened the alert typing, and the
    /// keyboard left one row of its outline in view.
    #[test]
    fn a_name_given_is_checked_not_typed() {
        assert!(!types_name_first(Some("出门准备")), "named by the request: the outline, no keyboard");
        assert!(types_name_first(None), "the card's button, a spoken merge, a rename: the name typed at once");
        assert!(types_name_first(Some("  ")), "a name of nothing is no name");
    }

    /// Found on 34 boards of the Eval: a 17-row outline cut at 12 hid the second topic (row 15) and the note to check
    /// (row 17) behind "5 more". Now every row of such an outline is laid out; only past a page is the rest tapped for,
    /// until none is left.
    #[test]
    fn an_outline_is_shown_whole_or_a_page_at_a_time() {
        assert_eq!(outline_cut(17, OUTLINE_PAGE), (17, 0), "the Eval's 17 rows, all of them");
        assert_eq!(outline_cut(0, OUTLINE_PAGE), (0, 0));
        let total = 2 * OUTLINE_PAGE + 5;
        let mut shown = OUTLINE_PAGE;
        let mut seen = vec![outline_cut(total, shown)];
        while seen.last().unwrap().1 > 0 {
            shown += OUTLINE_PAGE;
            seen.push(outline_cut(total, shown));
        }
        assert_eq!(seen, [(OUTLINE_PAGE, OUTLINE_PAGE + 5), (2 * OUTLINE_PAGE, 5), (total, 0)], "tapped for twice, all of it");
    }
}
