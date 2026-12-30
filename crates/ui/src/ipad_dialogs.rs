//! Share and Import as the iPad shows them, in the dialog card of ipad.rs (#341): rounded all through, pill buttons,
//! fields and notes as grouped rows are in Settings, and nothing square left from the desktop's panels. A child of
//! `app` beside ipad.rs.

use super::*;
use gpui_kit::component::spinner::Spinner;
use gpui_kit::{AnyElement, BoxShadow, ElementId, FontWeight};
use std::rc::Rc;

/// How long "Copied" stands in for "Copy link" once the link is on the clipboard.
pub(super) const COPIED_FOR: Duration = Duration::from_secs(2);

fn alpha(color: u32, a: f32) -> Hsla {
    let mut c: Hsla = rgb(color).into();
    c.a = a;
    c
}

/// A grey that reads on the dialog's white, or its dark, as a group of rows does in Settings.
pub(super) fn well() -> Hsla {
    if theme::is_dark() { alpha(0xff_ff_ff, 0.08) } else { alpha(0x76_76_80, 0.1) }
}

/// The shadow and hairline of the iPad's floating menus.
pub(super) fn menu_shadow() -> Vec<BoxShadow> {
    let dark = theme::is_dark();
    vec![
        BoxShadow { color: alpha(0, if dark { 0.55 } else { 0.18 }), offset: point(px(0.), px(12.)), blur_radius: px(40.), spread_radius: px(0.), inset: false },
        BoxShadow { color: if dark { alpha(0xff_ff_ff, 0.1) } else { alpha(0, 0.08) }, offset: point(px(0.), px(0.)), blur_radius: px(0.), spread_radius: px(0.5), inset: false },
    ]
}

/// What a dialog's button does: the main thing to do, something beside it, or ending something.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Look {
    Main,
    Plain,
    Ending,
}

/// A button as the iPad draws one: a pill, 44 pt tall for a finger.
pub(super) fn pill(id: impl Into<gpui_kit::ElementId>, text: impl Into<gpui_kit::SharedString>, look: Look, glyph: Option<&str>) -> gpui_kit::Stateful<gpui_kit::Div> {
    let p = pal();
    div()
        .id(id)
        .flex_none()
        .h(px(44.))
        .flex()
        .items_center()
        .justify_center()
        .gap(px(8.))
        .px(px(20.))
        .rounded_full()
        .text_size(px(15.))
        .font_weight(FontWeight::SEMIBOLD)
        .whitespace_nowrap()
        .cursor_pointer()
        .map(|d| match look {
            Look::Main => d.bg(rgb(p.text)).text_color(rgb(p.paper)),
            Look::Plain => d.bg(well()).text_color(rgb(p.text)),
            Look::Ending => d.bg(alpha(p.danger, if theme::is_dark() { 0.22 } else { 0.1 })).text_color(rgb(p.danger)),
        })
        .active(|d| d.opacity(0.7))
        .when_some(glyph.map(str::to_string), |d, glyph| d.child(icon(&glyph).size(px(17.))))
        .child(text.into())
}

/// An icon button as the iPad draws one: round, 44 pt, with a soft fill under a finger.
pub(super) fn round_icon(id: impl Into<gpui_kit::ElementId>, glyph: &str) -> gpui_kit::Stateful<gpui_kit::Div> {
    let p = pal();
    div()
        .id(id)
        .flex_none()
        .size(px(44.))
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .cursor_pointer()
        .text_color(rgb(p.text))
        .hover(|d| d.bg(well()))
        .active(|d| d.bg(well()).opacity(0.7))
        .child(icon(glyph).size(px(19.)))
}

/// A switch as iOS draws one: a 51 × 31 pt capsule, green with its knob to the right when on, grey with it to the
/// left when off; dimmed when it cannot be changed. The caller says what a tap does.
pub(super) fn ios_switch(id: &'static str, on: bool, enabled: bool) -> gpui_kit::Stateful<gpui_kit::Div> {
    const GREEN: u32 = 0x34_c7_59;
    let dark = theme::is_dark();
    let track = if on { rgb(GREEN).into() } else if dark { alpha(0x78_78_80, 0.36) } else { alpha(0x78_78_80, 0.16) };
    let knob = div()
        .absolute()
        .top(px(2.))
        .size(px(27.))
        .rounded_full()
        .bg(rgb(0xff_ff_ff))
        .shadow(vec![
            BoxShadow { color: alpha(0, 0.15), offset: point(px(0.), px(3.)), blur_radius: px(8.), spread_radius: px(0.), inset: false },
            BoxShadow { color: alpha(0, 0.06), offset: point(px(0.), px(0.)), blur_radius: px(0.), spread_radius: px(0.5), inset: false },
        ])
        .with_spring(ElementId::Name(format!("{id}-knob").into()), gpui_kit::SpringAnimation::new(motion::GLIDE).to(if on { 1.0 } else { 0.0 }), |d, v| d.left(px(2. + 20. * v.clamp(0., 1.))));
    div()
        .id(id)
        .flex_none()
        .relative()
        .w(px(51.))
        .h(px(31.))
        .rounded_full()
        .bg(track)
        .when(enabled, |d| d.cursor_pointer())
        .when(!enabled, |d| d.opacity(0.45))
        .child(knob)
}

/// One choice in an iPad floating menu.
pub(super) struct MenuRow {
    pub(super) label: String,
    pub(super) glyph: Option<&'static str>,
    /// Shown chosen, with a check.
    pub(super) checked: bool,
    /// A hairline above it, between groups.
    pub(super) apart: bool,
    /// Not a choice: a line of small grey text at the top, saying what the menu is for.
    pub(super) heading: bool,
    /// Drawn in the tint, its background tinted too: the choice the menu is mostly for.
    pub(super) tint: bool,
    /// Its icon at the right end, as iPadOS context menus put them.
    pub(super) right: bool,
    /// A line of smaller grey text under the label: what the choice is for.
    pub(super) sub: Option<String>,
    pub(super) act: Rc<dyn Fn(&mut Workbench, &mut Window, &mut Context<Workbench>)>,
}

impl MenuRow {
    pub(super) fn new(label: impl Into<String>, act: impl Fn(&mut Workbench, &mut Window, &mut Context<Workbench>) + 'static) -> Self {
        Self { label: label.into(), glyph: None, checked: false, apart: false, heading: false, tint: false, right: false, sub: None, act: Rc::new(act) }
    }

    /// A line of small grey text at the top of a menu, not a choice.
    pub(super) fn heading(text: impl Into<String>) -> Self {
        Self { label: text.into(), glyph: None, checked: false, apart: false, heading: true, tint: false, right: false, sub: None, act: Rc::new(|_, _, _| {}) }
    }

    pub(super) fn glyph(mut self, glyph: &'static str) -> Self {
        self.glyph = Some(glyph);
        self
    }

    pub(super) fn checked(mut self, checked: bool) -> Self {
        self.checked = checked;
        self
    }

    pub(super) fn apart(mut self) -> Self {
        self.apart = true;
        self
    }

    pub(super) fn tint(mut self) -> Self {
        self.tint = true;
        self
    }

    pub(super) fn sub(mut self, text: impl Into<String>) -> Self {
        self.sub = Some(text.into());
        self
    }

    pub(super) fn icon_right(mut self) -> Self {
        self.right = true;
        self
    }
}

/// A short note in a rounded box of its own: what to know before going on.
fn note(lines: Vec<&'static str>) -> gpui_kit::Div {
    let p = pal();
    div()
        .flex()
        .gap(px(10.))
        .p(px(14.))
        .rounded(px(16.))
        .bg(alpha(p.danger, if theme::is_dark() { 0.14 } else { 0.06 }))
        .child(div().flex_none().pt(px(1.)).text_color(rgb(p.danger)).child(icon("ipad/lock").size(px(16.))))
        .child(div().flex_1().min_w_0().flex().flex_col().gap(px(6.)).text_size(px(13.)).line_height(gpui_kit::relative(1.4)).text_color(rgb(p.muted)).children(lines))
}

impl Workbench {
    /// A menu as the iPad shows one (#341): a rounded card floating under its button with 44 pt rows, each with its
    /// icon, put away by a choice or a touch anywhere else. `trigger` opens and closes it; `above` opens it upward,
    /// as from a bar along the bottom.
    pub(super) fn ipad_menu(&self, id: &'static str, trigger: gpui_kit::Stateful<gpui_kit::Div>, rows: Vec<MenuRow>, above: bool, cx: &mut Context<Self>) -> gpui_kit::Div {
        let p = pal();
        let dark = theme::is_dark();
        let open = self.ipad.menu == Some(id);
        let trigger = trigger.when(open, |d| d.bg(well())).on_click(cx.listener(move |this, _, _, cx| {
            this.ipad.menu = if this.ipad.menu == Some(id) { None } else { Some(id) };
            cx.notify();
        }));
        let holder = div().relative().flex_none().child(trigger);
        if !open {
            return holder;
        }
        let rows = rows.into_iter().enumerate().map(|(i, row)| {
            if row.heading {
                return div()
                    .id(ElementId::Name(format!("{id}-{i}").into()))
                    .max_w(px(260.))
                    .px(px(14.))
                    .pt(px(8.))
                    .pb(px(8.))
                    .border_b_1()
                    .border_color(rgb(p.line))
                    .text_size(px(12.5))
                    .line_height(gpui_kit::relative(1.35))
                    .text_color(rgb(p.muted))
                    .child(row.label);
            }
            let act = row.act.clone();
            div()
                .id(ElementId::Name(format!("{id}-{i}").into()))
                .min_h(px(if row.sub.is_some() { 56. } else { 44. }))
                .flex()
                .items_center()
                .gap(px(12.))
                .px(px(14.))
                .text_size(px(15.))
                .text_color(rgb(p.text))
                .cursor_pointer()
                .when(row.apart, |d| d.border_t_1().border_color(rgb(p.line)))
                .hover(|d| d.bg(well()))
                .active(|d| d.bg(well()).opacity(0.8))
                .when(row.tint, |d| d.bg(alpha(p.accent, if dark { 0.2 } else { 0.1 })).text_color(rgb(p.accent)))
                .when(!row.right, |d| d.child(div().flex_none().w(px(20.)).flex().justify_center().text_color(rgb(if row.checked { p.accent } else { p.muted })).when_some(row.glyph, |d, glyph| d.child(icon(glyph).size(px(18.)))).when(row.glyph.is_none() && row.checked, |d| d.child(icon("ipad/check").size(px(16.))))))
                .child(div().flex_1().min_w_0().whitespace_nowrap().when(row.checked, |d| d.font_weight(FontWeight::SEMIBOLD).text_color(rgb(p.accent))).child(row.label).when_some(row.sub, |d, sub| d.child(div().mt(px(1.)).text_size(px(12.)).text_color(rgb(p.muted)).child(sub))))
                .when(row.right, |d| d.child(div().flex_none().w(px(20.)).flex().justify_center().text_color(rgb(if row.checked || row.tint { p.accent } else { p.text })).when_some(row.glyph, |d, glyph| d.child(icon(glyph).size(px(17.)))).when(row.glyph.is_none() && row.checked, |d| d.child(icon("ipad/check").size(px(16.))))))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.ipad.menu = None;
                    act(this, window, cx);
                    cx.notify();
                }))
        });
        let card = div()
            .id(ElementId::Name(format!("{id}-menu").into()))
            .occlude()
            .min_w(px(220.))
            .max_h(px(440.))
            .overflow_y_scroll()
            .rounded(px(14.))
            .bg(rgb(if dark { 0x2c_2c_2e } else { p.surface }))
            .shadow(menu_shadow())
            .py(px(4.))
            .children(rows)
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                this.ipad.menu = None;
                cx.notify();
            }))
            .with_animation(ElementId::Name(format!("{id}-menu-in").into()), gpui_kit::Animation::new(Duration::from_millis(180)).with_easing(|t: f32| 1. - (1. - t).powi(3)), move |d, t| d.opacity(t).mt(px(if above { 0. } else { 6. - 6. * (1. - t) })));
        let anchor = if above { gpui_kit::Anchor::BottomRight } else { gpui_kit::Anchor::TopRight };
        let place = if above { div().absolute().bottom_full().right_0().pb(px(8.)) } else { div().absolute().top_full().right_0().pt(px(6.)) };
        holder.child(place.child(gpui_kit::deferred(gpui_kit::anchored().anchor(anchor).snap_to_window_with_margin(px(12.)).child(card)).with_priority(1)))
    }

    /// Copy the share link, and say so on the button for a moment.
    pub(super) fn copy_share_link(&mut self, link: String, cx: &mut Context<Self>) {
        cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(link));
        self.share_copied = Some(Instant::now());
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(COPIED_FOR).await;
            let _ = this.update(cx, |_, cx| cx.notify());
        })
        .detach();
        cx.notify();
    }

    /// Whether the link was copied just now.
    pub(super) fn share_just_copied(&self) -> bool {
        self.share_copied.is_some_and(|at| at.elapsed() < COPIED_FOR)
    }

    /// Share, on the iPad: before sharing, what it does and a short note on who can see it; while sharing, the QR code
    /// in a rounded card on the left, and the address and the access code on the right, then the note and the buttons.
    pub(super) fn ipad_share_body(&self, cx: &mut Context<Self>) -> gpui_kit::Stateful<gpui_kit::Div> {
        let p = pal();
        let privacy = note(vec![t("share-privacy"), t("share-unencrypted")]);
        let Some(sharing) = &self.sharing else {
            return div()
                .id("share-panel")
                .flex()
                .flex_col()
                .gap(px(16.))
                .child(div().text_size(px(15.)).line_height(gpui_kit::relative(1.45)).text_color(rgb(p.muted)).child(t("share-intro")))
                .child(privacy)
                .when_some(self.share_note.clone(), |d, note| d.child(div().text_size(px(13.)).text_color(rgb(p.danger)).child(note)))
                .child(div().flex().justify_end().child(pill("share-start", t("share-start"), Look::Main, Some("ipad/live")).on_click(cx.listener(|this, _, _, cx| this.start_sharing(cx)))));
        };
        let share = sharing.share();
        let networks: Vec<(String, String)> = share
            .networks()
            .iter()
            .map(|n| {
                let name = match n.kind {
                    alcyo_share::Kind::WiFi => t("share-network-wifi").to_string(),
                    alcyo_share::Kind::Wired => t("share-network-wired").to_string(),
                    alcyo_share::Kind::Unknown => n.interface.clone(),
                };
                (name, share.address(n))
            })
            .collect();
        let chosen = self.share_address.min(networks.len().saturating_sub(1));
        let (link, code) = (share.link(&networks[chosen].1), share.code().to_string());
        let scan = if networks.len() > 1 { ta!("share-scan-on", network = networks[chosen].0.clone()) } else { t("share-scan").to_string() };
        let modules = crate::share::qr(&link).unwrap_or_default();
        // The QR code, drawn module by module, black on white whatever the theme, with the quiet margin a reader needs.
        let qr = canvas(
            |_, _, _| (),
            move |bounds: Bounds<Pixels>, (), window: &mut Window, _: &mut App| {
                let n = modules.len().max(1) as f32 + 8.0;
                let side = f32::from(bounds.size.width).min(f32::from(bounds.size.height));
                let unit = (side / n).floor().max(1.0);
                let margin = (side - unit * (n - 8.0)) / 2.0;
                let origin = bounds.origin + point(px(margin), px(margin));
                for (y, row) in modules.iter().enumerate() {
                    for (x, dark) in row.iter().enumerate() {
                        if *dark {
                            window.paint_quad(gpui_kit::fill(Bounds::new(origin + point(px(x as f32 * unit), px(y as f32 * unit)), size(px(unit), px(unit))), rgb(0x000000)));
                        }
                    }
                }
            },
        )
        .size(px(168.));
        let qr_card = div()
            .flex_none()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(8.))
            .child(div().p(px(6.)).rounded(px(20.)).bg(rgb(0xffffff)).border_1().border_color(rgb(p.line)).child(qr))
            .child(div().w(px(180.)).text_center().text_size(px(12.)).text_color(rgb(p.faint)).child(scan));
        // Each network with its address, in one rounded group; a phone on another network chooses its own here.
        let several = networks.len() > 1;
        let addresses = div().flex().flex_col().rounded(px(14.)).bg(well()).overflow_hidden().children(networks.iter().enumerate().map(|(i, (name, address))| {
            let on = i == chosen;
            div()
                .id(("share-address", i))
                .min_h(px(44.))
                .flex()
                .items_center()
                .gap(px(10.))
                .px(px(14.))
                .when(i > 0, |d| d.border_t_1().border_color(rgb(p.line)))
                .when(several && !on, |d| d.cursor_pointer())
                .child(div().w(px(64.)).flex_none().text_size(px(12.5)).text_color(rgb(p.muted)).overflow_hidden().text_ellipsis().whitespace_nowrap().child(name.clone()))
                .child(div().flex_1().min_w_0().font_family(theme::MONO).text_size(px(14.)).whitespace_nowrap().overflow_hidden().text_ellipsis().text_color(rgb(if on { p.text } else { p.faint })).child(address.trim_start_matches("http://").to_string()))
                .when(several && on, |d| d.child(icon("ipad/check").size(px(16.)).text_color(rgb(p.accent))))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.share_address = i;
                    cx.notify();
                }))
        }));
        let watching = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(div().size(px(8.)).rounded_full().bg(rgb(if self.watching > 0 { p.recording } else { p.faint })))
            .child(div().text_size(px(13.)).text_color(rgb(p.muted)).child(if self.watching > 0 { ta!("share-watching", n = self.watching) } else { t("share-none-watching").to_string() }));
        let details = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(14.))
            .child(div().flex().flex_col().gap(px(6.)).child(div().text_size(px(13.)).text_color(rgb(p.muted)).child(t("share-open"))).child(addresses))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(div().text_size(px(13.)).text_color(rgb(p.muted)).child(t("share-code")))
                    .child(div().font_family(theme::MONO).text_size(px(30.)).font_weight(FontWeight::SEMIBOLD).text_color(rgb(p.text)).child(code)),
            )
            .child(watching);
        let copied = self.share_just_copied();
        let copy = if copied {
            pill("share-copy", t("share-copied"), Look::Plain, None).text_color(rgb(p.accent))
        } else {
            pill("share-copy", t("share-copy-link"), Look::Plain, Some("ipad/copy")).on_click(cx.listener(move |this, _, _, cx| this.copy_share_link(link.clone(), cx)))
        };
        div()
            .id("share-panel")
            .flex()
            .flex_col()
            .gap(px(18.))
            .child(div().flex().gap(px(22.)).child(qr_card).child(details))
            .child(privacy)
            .child(div().flex().justify_end().gap(px(10.)).child(copy).child(pill("share-stop", t("share-stop"), Look::Ending, None).on_click(cx.listener(|this, _, _, cx| this.stop_sharing(cx)))))
    }

    /// Import, on the iPad: a rounded place to choose a file from Files, a rounded field for an arXiv paper with its
    /// button, and the same for each step after (reading, ready to place, a model to fetch first).
    pub(super) fn ipad_import_body(&self, cx: &mut Context<Self>) -> gpui_kit::Stateful<gpui_kit::Div> {
        let p = pal();
        let hint = |text: String| div().text_size(px(13.)).line_height(gpui_kit::relative(1.4)).text_color(rgb(p.muted)).child(text);
        let panel = div().id("import-panel").flex_1().overflow_y_scroll().flex().flex_col().gap(px(14.));
        let buttons = |children: Vec<AnyElement>| div().flex().flex_wrap().justify_end().gap(px(10.)).children(children);
        let can_add_here = self.live.read_only.is_none();
        match &self.import {
            ImportState::NeedsVision { add_on, path } => {
                let (fetch, retry) = (add_on.clone(), path.clone());
                let downloading = self.download.as_ref().filter(|d| d.id == add_on.id);
                let progress = downloading.map(|d| match &d.progress {
                    Some(p) if p.verifying => t("checking-what-was-already-downloaded").to_string(),
                    Some(p) if p.testing => t("finding-the-fastest-source").to_string(),
                    Some(p) => format!("{} / {}", gigabytes(p.done), gigabytes(p.total)),
                    None => t("starting").to_string(),
                });
                let ready = alcyo_models::installed(add_on, &self.models);
                let mut actions = vec![pill("import-cancel", t("cancel"), Look::Plain, None).on_click(cx.listener(|this, _, _, cx| this.stop_import(cx))).into_any_element()];
                if ready {
                    actions.push(pill("read-image", t("read-the-image"), Look::Main, None).on_click(cx.listener(move |this, _, _, cx| this.import_image_file(retry.clone(), cx))).into_any_element());
                } else if downloading.is_none() && self.download.is_none() {
                    actions.push(pill("get-vision", format!("{} · {}", t("download"), gigabytes(add_on.size)), Look::Main, Some("ipad/download")).on_click(cx.listener(move |this, _, _, cx| this.start_download(fetch.clone(), cx))).into_any_element());
                }
                panel
                    .child(div().text_size(px(15.)).text_color(rgb(p.text)).child(t("to-read-the-text-in")))
                    .child(hint(if downloading.is_some() { add_on.label.to_string() } else { t("one-download-and-then-images").to_string() }))
                    .when_some(progress, |d, text| d.child(div().text_size(px(13.)).font_family(theme::MONO).text_color(rgb(p.muted)).child(text)))
                    .child(buttons(actions))
            }
            ImportState::Reading { progress, .. } => panel
                .child(div().text_size(px(15.)).text_color(rgb(p.text)).child(progress.clone()))
                .child(hint(t("you-can-carry-on-with").to_string()))
                .child(buttons(vec![pill("stop-import", t("stop"), Look::Ending, None).on_click(cx.listener(|this, _, _, cx| this.stop_import(cx))).into_any_element()])),
            ImportState::Ready(preview) => {
                let mut actions = vec![pill("import-cancel", t("cancel"), Look::Plain, None)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.import_pages.update(cx, |state, cx| state.set_value("", window, cx));
                        this.stop_import(cx);
                    }))
                    .into_any_element()];
                if can_add_here {
                    actions.push(pill("import-here", t("add-to-this-meeting"), Look::Plain, None).on_click(cx.listener(|this, _, window, cx| this.place_import(false, window, cx))).into_any_element());
                }
                actions.push(pill("import-new", t("new-meeting"), Look::Main, Some("ipad/plus")).on_click(cx.listener(|this, _, window, cx| this.place_import(true, window, cx))).into_any_element());
                panel
                    .child(div().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).text_color(rgb(p.text)).child(format!("{} · {}", preview.name, ta!("board-count", n = preview.pages.len()))))
                    .child(hint(preview.ready.clone()))
                    .children(preview.details.iter().map(|d| div().text_size(px(13.)).text_color(rgb(p.warning)).child(d.clone())))
                    .when(preview.pages.len() > 1, |d| {
                        d.child(hint(t("pages-to-import").to_string())).child(div().h(px(44.)).flex().items_center().px(px(14.)).rounded(px(14.)).bg(well()).child(div().flex_1().min_w_0().h_full().child(crate::scribble::field_fill(&self.import_pages, Input::new(&self.import_pages).appearance(false)))))
                    })
                    .child(buttons(actions))
            }
            state => panel
                .when_some(if let ImportState::Failed(error) = state { Some(error.clone()) } else { None }, |d, error| d.child(div().text_size(px(13.5)).text_color(rgb(p.danger)).child(error)))
                .child(hint(t("a-pdf-page-or-an").to_string()))
                // Where a file comes from: Files, through the system's picker. The iPad has no drop on the window.
                .child(
                    div()
                        .id("import-pick")
                        .py(px(26.))
                        .px(px(20.))
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(px(12.))
                        .rounded(px(20.))
                        .border_1()
                        .border_dashed()
                        .border_color(rgb(p.faint))
                        .bg(well())
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| this.pick_import_file(cx)))
                        .child(div().text_color(rgb(p.muted)).child(icon("ipad/upload").size(px(28.))))
                        .child(pill("pick-import", t("choose-a-file"), Look::Main, None).on_click(cx.listener(|this, _, _, cx| {
                            cx.stop_propagation();
                            this.pick_import_file(cx);
                        })))
                        .child(div().text_center().text_size(px(12.5)).text_color(rgb(p.faint)).child(t("ipad-import-from-files"))),
                )
                .child(div().pt(px(4.)).text_size(px(13.)).text_color(rgb(p.muted)).child(t("an-arxiv-paper-by-link")))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .child(div().flex_1().min_w_0().h(px(44.)).flex().items_center().px(px(14.)).rounded(px(14.)).bg(well()).child(div().flex_1().min_w_0().h_full().child(crate::scribble::field_fill(&self.arxiv_input, Input::new(&self.arxiv_input).appearance(false)))))
                        .child(pill("import-arxiv", t("download-and-read"), Look::Plain, Some("ipad/download")).on_click(cx.listener(|this, _, window, cx| this.import_arxiv(window, cx)))),
                ),
        }
    }
}

/// The fill of a tile, a row of More formats and its groups on the export sheet: white on the sheet's grey, or the
/// raised grey of iPadOS's dark grouped lists.
fn sheet_cell() -> Hsla {
    if theme::is_dark() { rgb(0x3a_3a_3c).into() } else { rgb(0xff_ff_ff).into() }
}

impl Workbench {
    /// What the export sheet says under its title: the meeting, its boards, and how much sound it kept.
    pub(super) fn export_meta(&self) -> String {
        let mut parts: Vec<String> = vec![];
        let title = self.live.title().trim();
        if !title.is_empty() {
            parts.push(super::shown_title(title));
        }
        parts.push(ta!("board-count", n = self.live.pages().max(1)));
        let minutes = (self.live.recorded_secs() / 60.0).round() as u64;
        if minutes > 0 {
            parts.push(ta!("export-minutes-recorded", n = minutes));
        }
        parts.join(" · ")
    }

    /// Export on the iPad, in a share sheet's shape (feedback 1204, item 8): the three most used formats as large
    /// tiles, then the other formats folded under More formats, grouped as Settings groups its rows, one short line
    /// each and no file extensions. The content rules stay: board formats need ink, the meeting's need content,
    /// and the video with sound only comes with a recording. One export at a time, as on a desktop.
    pub(super) fn ipad_export_body(&self, cx: &mut Context<Self>) -> gpui_kit::Stateful<gpui_kit::Div> {
        let p = pal();
        let dark = theme::is_dark();
        let drawn = !self.live.graph.nodes.is_empty() || self.live.graph.underlay().is_some();
        let content = self.live.has_content();
        let heard = !self.live.audio().is_empty();
        let busy = self.exporting;
        let made = match &self.exported {
            Some(Exported::Saved { path, .. }) => path.file_name().map(|n| n.to_string_lossy().into_owned()),
            _ => None,
        };
        let soft_accent = alpha(p.accent, if dark { 0.12 } else { 0.1 });
        let on_accent = if dark { rgb(0x0b_0b_0c) } else { rgb(p.paper) };
        let tile = |kind: ExportKind, glyph: &'static str, name: &'static str, line: &'static str, available: bool, cx: &mut Context<Self>| {
            let enabled = available && busy.is_none();
            let exporting = busy == Some(kind);
            // The tile whose file was just made carries a check, as the share sheet's chosen target does.
            let done = made.as_deref().is_some_and(|n| n.ends_with(&format!(".{}", kind.extension())));
            div()
                .id(ElementId::Name(format!("export-tile-{}", kind.extension()).into()))
                .relative()
                .flex_1()
                .min_w_0()
                .min_h(px(128.))
                .flex()
                .flex_col()
                .gap(px(3.))
                .pt(px(14.))
                .px(px(14.))
                .pb(px(13.))
                .rounded(px(18.))
                .bg(sheet_cell())
                .when(!enabled && !exporting, |d| d.opacity(0.4))
                .when(enabled, |d| d.cursor_pointer().active(|d| d.opacity(0.75)).on_click(cx.listener(move |this, _, _, cx| this.start_export(kind, cx))))
                .child(
                    div()
                        .size(px(44.))
                        .mb(px(9.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(12.))
                        .when(!exporting, |d| d.bg(soft_accent))
                        .text_color(rgb(p.accent))
                        .child(if exporting { Spinner::new().color(rgb(p.accent).into()).into_any_element() } else { icon(glyph).size(px(24.)).into_any_element() }),
                )
                .child(div().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).line_height(gpui_kit::relative(1.25)).text_color(rgb(p.text)).child(name))
                .child(div().text_size(px(12.5)).line_height(gpui_kit::relative(1.3)).text_color(rgb(p.muted)).child(if exporting { t("exporting") } else { line }))
                .when(done, |d| d.child(div().absolute().top(px(12.)).right(px(12.)).size(px(22.)).rounded_full().bg(rgb(p.accent)).text_color(on_accent).flex().items_center().justify_center().child(icon("ipad/check").size(px(14.)))))
        };
        let replay_line = if heard { t("exp-replay-short") } else { t("exp-replay-short-silent") };
        // The recording alone, always in sight under the tiles, not among the rest: shared or saved to Files as any
        // export. Why not, when it cannot be had.
        let wav_blocked = self.wav_blocked();
        let tiles = div()
            .flex()
            .gap(px(10.))
            .child(tile(ExportKind::Pdf, "ipad/file", t("whole-meeting-pdf"), t("exp-pdf-short"), content, cx))
            .child(tile(ExportKind::ReplayPage, "ipad/replay", t("replay-page"), replay_line, content, cx))
            .child(tile(ExportKind::Png, "ipad/image", t("png-image"), t("exp-png-short"), drawn, cx));
        // Ready: what was made, and the share sheet again; or why it could not be made.
        let result = self.exported.as_ref().map(|result| match result {
            Exported::Saved { path, text_left_out } => {
                let shared = path.clone();
                let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                div()
                    .flex()
                    .items_center()
                    .gap(px(14.))
                    .py(px(12.))
                    .pl(px(16.))
                    .pr(px(12.))
                    .rounded(px(16.))
                    .bg(soft_accent)
                    .child(div().flex_none().size(px(28.)).rounded_full().bg(rgb(p.accent)).text_color(on_accent).flex().items_center().justify_center().child(icon("ipad/check").size(px(16.))))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(div().text_size(px(14.)).font_weight(FontWeight::MEDIUM).line_height(gpui_kit::relative(1.35)).text_color(rgb(p.text)).child(t("ipad-export-ready")))
                            .child(div().text_size(px(12.5)).text_color(rgb(p.faint)).overflow_hidden().whitespace_nowrap().text_ellipsis().child(name))
                            .when(*text_left_out, |d| d.child(div().text_size(px(12.5)).text_color(rgb(p.warning)).child(t("no-usable-font-was-found")))),
                    )
                    .child(pill("share-export", t("ipad-share-again"), Look::Main, Some("ipad/export")).on_click(move |_, _, _| crate::platform::share_file(&shared)))
            }
            Exported::Failed(error) => div().px(px(4.)).text_size(px(13.)).text_color(rgb(p.danger)).child(crate::ta!("could-not-export", error = format!("{error}"))),
        });
        let open = self.export_more;
        let row = |kind: Option<ExportKind>, glyph: &'static str, name: &'static str, line: &'static str, available: bool, first: bool, cx: &mut Context<Self>| {
            let enabled = available && busy.is_none();
            let exporting = kind.is_some() && busy == kind;
            div()
                .id(ElementId::Name(format!("export-row-{name}").into()))
                .relative()
                .min_h(px(54.))
                .flex()
                .items_center()
                .gap(px(13.))
                .px(px(14.))
                .py(px(7.))
                .when(!enabled && !exporting, |d| d.opacity(0.4))
                .when(!first, |d| d.child(div().absolute().top_0().left(px(52.)).right_0().h(px(0.5)).bg(if dark { rgb(0x54_54_58) } else { rgb(p.line) })))
                .when(enabled, |d| {
                    d.cursor_pointer().active(|d| d.bg(well())).on_click(cx.listener(move |this, _, _, cx| match kind {
                        Some(kind) => this.start_export(kind, cx),
                        None => this.toggle_panel(Panel::Diagnostics, cx),
                    }))
                })
                .child(div().w(px(26.)).flex_none().flex().justify_center().text_color(rgb(p.accent)).child(if exporting { Spinner::new().xsmall().color(rgb(p.accent).into()).into_any_element() } else { icon(glyph).size(px(21.)).into_any_element() }))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(div().text_size(px(15.)).line_height(gpui_kit::relative(1.25)).text_color(rgb(p.text)).child(name))
                        .child(div().text_size(px(12.5)).text_color(rgb(p.muted)).overflow_hidden().whitespace_nowrap().text_ellipsis().child(if exporting { t("exporting") } else { line })),
                )
                .when(kind.is_none(), |d| d.child(div().flex_none().text_color(rgb(p.faint)).child(icon("ipad/chevron-right").size(px(16.)))))
        };
        let group = |head: &'static str, rows: Vec<gpui_kit::Stateful<gpui_kit::Div>>| {
            div()
                .flex_none()
                .flex()
                .flex_col()
                .gap(px(6.))
                .child(div().px(px(14.)).text_size(px(12.5)).text_color(rgb(p.muted)).child(head.to_uppercase()))
                .child(div().rounded(px(14.)).overflow_hidden().bg(sheet_cell()).children(rows))
        };
        let mut animation = vec![row(Some(ExportKind::Gif), "ipad/live", "GIF", t("exp-gif-replay-short"), drawn, true, cx)];
        // The whole meeting in real time, with what was said, once there is a recording: MP4 for chats, WebM for the web.
        if heard {
            // As on the desktop: a video needs a board drawn on, on any page.
            let video = self.live.drawn_on_any_board();
            if ExportKind::Mp4.available() {
                animation.push(row(Some(ExportKind::Mp4), "ipad/film", t("video-mp4-sound"), t("exp-mp4-sound-short"), video, false, cx));
            }
            animation.push(row(Some(ExportKind::LiveVideo), "ipad/audio", t("video-webm-sound"), t("exp-webm-sound-short"), video, false, cx));
        }
        let count = 3 + animation.len();
        let more = div()
            .id("export-more")
            .min_h(px(48.))
            .flex()
            .items_center()
            .gap(px(10.))
            .px(px(14.))
            .rounded(px(14.))
            .bg(sheet_cell())
            .text_size(px(15.))
            .text_color(rgb(p.text))
            .cursor_pointer()
            .when(busy.is_some(), |d| d.opacity(0.4))
            .active(|d| d.opacity(0.75))
            .child(div().flex_1().child(t("exp-more")))
            .child(div().text_size(px(14.)).text_color(rgb(p.faint)).child(count.to_string()))
            .child(div().text_color(rgb(p.faint)).child(icon(if open { "ipad/chevron-down" } else { "ipad/chevron-right" }).size(px(16.))))
            .on_click(cx.listener(|this, _, _, cx| {
                this.export_more = !this.export_more;
                cx.notify();
            }));
        // Each part keeps its height and the panel scrolls: shrunk to fit, a part clipped by its rounded corners would
        // vanish, as the recording's row did once More formats was open.
        div()
            .id("export-panel")
            .flex_1()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(px(16.))
            // Sound kept with a command said over a circle marked in it: above the files, as an older version may have
            // left the command in it.
            .when(self.live.sound_may_hold_commands(), |d| {
                d.child(div().id("export-circle-voice").flex_none().px(px(14.)).py(px(10.)).rounded(px(14.)).bg(alpha(p.warning, if dark { 0.16 } else { 0.12 })).text_size(px(13.5)).font_weight(FontWeight::MEDIUM).line_height(gpui_kit::relative(1.35)).text_color(rgb(p.warning)).child(t("export-circle-voice-warning")))
            })
            .when(self.live.read_only == Some(ViewOnly::ImportedContent), |d| d.child(div().flex_none().text_size(px(13.)).text_color(rgb(p.warning)).child(t("free-edit-content-is-not"))))
            .child(tiles.flex_none())
            // Why it cannot be had goes under the row, whole and at full strength, however narrow the window: the row
            // itself says what it is, as when it can.
            .child(
                div().flex_none().rounded(px(14.)).overflow_hidden().bg(sheet_cell()).child(row(Some(ExportKind::Wav), "ipad/audio", t("recording-wav"), t("exp-wav-short"), wav_blocked.is_none(), true, cx)).when_some(wav_blocked, |d, why| {
                    d.child(div().id("export-wav-why").pl(px(53.)).pr(px(14.)).pb(px(10.)).text_size(px(12.5)).line_height(gpui_kit::relative(1.35)).text_color(rgb(p.muted)).child(why))
                }),
            )
            .when_some(result, |d, result| d.child(result.flex_none()))
            .child(more.flex_none())
            .when(open, |d| {
                d.child(group(t("exp-share-meeting"), vec![row(Some(ExportKind::Markdown), "ipad/transcript", "Markdown", t("exp-md-short"), content, true, cx)]))
                    .child(group(t("exp-this-board"), vec![row(Some(ExportKind::Svg), "ipad/zoom", t("svg-vector"), t("exp-svg-short"), drawn, true, cx)]))
                    .child(group(t("exp-animation"), animation))
                    .child(group(t("exp-trouble"), vec![row(None, "ipad/zip", t("diag-title"), t("exp-diag-short"), true, true, cx)]))
            })
    }
}
