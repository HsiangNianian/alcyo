//! Starter ($1) vs Full Unlock ($29.9) UI gate, modal sheet, Settings › About plan card,
//! StoreKit 2 listener pump, and offline license key activation. A child of `app` beside `scenes_ui.rs`.

use super::*;
use crate::platform::{self, IapPurchaseOutcome};
use alcyo_agent::entitlement::{EntitlementState, Feature, UnlockSource};
use gpui_kit::{AnyElement, FontWeight};
use std::sync::mpsc::{channel, Receiver, Sender};

/// Events forwarded from StoreKit 2 background callbacks into the UI workbench.
pub(super) enum IapEvent {
    EntitlementChanged { unlocked: bool, tx_id: Option<String> },
    PurchaseFinished(IapPurchaseOutcome),
    RestoreFinished { unlocked: bool, tx_id: Option<String> },
}

/// State backing entitlement gating, the Unlock modal sheet, and the Settings › About plan card.
pub(super) struct EntitlementUi {
    pub state: EntitlementState,
    /// When `Some`, the Unlock Alcyo ($29.9) modal sheet is open highlighting the requested feature.
    pub unlock_feature: Option<Feature>,
    /// True while a StoreKit purchase or restore call is in flight.
    pub busy: bool,
    /// Inline status or error text shown in the Unlock sheet and About plan card.
    pub status: Option<String>,
    pub status_is_error: bool,
    /// Offline license key field for non-App-Store desktop builds.
    pub license_input: Entity<InputState>,
    tx: Sender<IapEvent>,
    rx: Receiver<IapEvent>,
}

impl EntitlementUi {
    pub(super) fn new(window: &mut Window, cx: &mut App) -> Self {
        let (tx, rx) = channel();
        let license_input = cx.new(|cx| InputState::new(window, cx).placeholder("ALCYO-XXXX-XXXX-XXXX-XXXX"));
        Self {
            state: EntitlementState::load(),
            unlock_feature: None,
            busy: false,
            status: None,
            status_is_error: false,
            license_input,
            tx,
            rx,
        }
    }
}

fn accent_soft(color: u32) -> Hsla {
    let mut c: Hsla = rgb(color).into();
    c.a = 0.12;
    c
}

fn modal_shadow() -> gpui_kit::BoxShadow {
    let mut color: Hsla = rgb(0x000000).into();
    color.a = 0.22;
    gpui_kit::BoxShadow {
        color,
        offset: gpui_kit::point(px(0.), px(10.)),
        blur_radius: px(32.),
        spread_radius: px(0.),
        inset: false,
    }
}

/// Map a `Feature` to its localized explanation key matching `EntitlementState::check`.
fn feature_reason_key(feature: &Feature) -> &'static str {
    match feature {
        Feature::ExtraMeetings { .. } => "unlock-reason-meetings",
        Feature::MeetingSearch => "unlock-reason-search",
        Feature::ScenePack(_) => "unlock-reason-scenes",
        Feature::PaperStudio => "unlock-reason-paper",
        Feature::ShareAndPresent => "unlock-reason-share",
        Feature::ExportFormat(_) => "unlock-reason-export",
        Feature::RemoteModel => "unlock-reason-remote",
    }
}

impl Workbench {
    /// Register the StoreKit 2 entitlement listener once on startup (no-op on Linux/Windows).
    pub(super) fn start_entitlement_listener(&self) {
        let tx = self.entitlement.tx.clone();
        platform::iap_start_listener(move |unlocked, tx_id| {
            let _ = tx.send(IapEvent::EntitlementChanged { unlocked, tx_id });
        });
    }

    /// Drain StoreKit 2 callbacks into `EntitlementState` during the regular UI pump tick.
    pub(super) fn pump_entitlement(&mut self, changed: &mut bool) {
        while let Ok(event) = self.entitlement.rx.try_recv() {
            *changed = true;
            match event {
                IapEvent::EntitlementChanged { unlocked, tx_id } => {
                    if let Err(e) = self.entitlement.state.apply_storekit_entitlement(unlocked, tx_id) {
                        self.entitlement.status = Some(format!("{e:#}"));
                        self.entitlement.status_is_error = true;
                    } else if unlocked {
                        self.entitlement.unlock_feature = None;
                    }
                }
                IapEvent::PurchaseFinished(outcome) => {
                    self.entitlement.busy = false;
                    match outcome {
                        IapPurchaseOutcome::Purchased(tx_id) => {
                            match self.entitlement.state.apply_storekit_entitlement(true, tx_id) {
                                Ok(()) => {
                                    self.entitlement.status = Some(t("unlock-status-purchased").to_string());
                                    self.entitlement.status_is_error = false;
                                    self.entitlement.unlock_feature = None;
                                }
                                Err(e) => {
                                    self.entitlement.status = Some(format!("{e:#}"));
                                    self.entitlement.status_is_error = true;
                                }
                            }
                        }
                        IapPurchaseOutcome::Cancelled => {
                            self.entitlement.status = None;
                            self.entitlement.status_is_error = false;
                        }
                        IapPurchaseOutcome::Pending => {
                            self.entitlement.status = Some(t("unlock-status-pending").to_string());
                            self.entitlement.status_is_error = false;
                        }
                        IapPurchaseOutcome::Error(msg) => {
                            self.entitlement.status = Some(msg);
                            self.entitlement.status_is_error = true;
                        }
                    }
                }
                IapEvent::RestoreFinished { unlocked, tx_id } => {
                    self.entitlement.busy = false;
                    if let Err(e) = self.entitlement.state.apply_storekit_entitlement(unlocked, tx_id) {
                        self.entitlement.status = Some(format!("{e:#}"));
                        self.entitlement.status_is_error = true;
                    } else if unlocked {
                        self.entitlement.status = Some(t("unlock-status-restored").to_string());
                        self.entitlement.status_is_error = false;
                        self.entitlement.unlock_feature = None;
                    } else {
                        self.entitlement.status = Some(t("unlock-status-none").to_string());
                        self.entitlement.status_is_error = false;
                    }
                }
            }
        }
    }

    /// Number of active meetings counted toward the Starter 1-meeting limit.
    /// Existing meetings are never locked, hidden, or deleted.
    pub(super) fn active_meetings_count(&self) -> usize {
        let live_unsaved = self.live.has_content() && !self.library.iter().any(|m| m.id == self.live.id());
        self.library.len() + usize::from(live_unsaved)
    }

    /// Centralized UI gate. Returns `true` when allowed; otherwise opens the Unlock Alcyo ($29.9) modal sheet.
    pub(super) fn require_feature(&mut self, feature: Feature, cx: &mut Context<Self>) -> bool {
        let decision = self.entitlement.state.check(feature.clone());
        if decision.allowed {
            return true;
        }
        self.entitlement.unlock_feature = Some(feature);
        self.entitlement.status = None;
        self.entitlement.status_is_error = false;
        cx.notify();
        false
    }

    pub(super) fn close_unlock_sheet(&mut self, cx: &mut Context<Self>) {
        self.entitlement.unlock_feature = None;
        cx.notify();
    }

    pub(super) fn start_unlock_purchase(&mut self, cx: &mut Context<Self>) {
        if self.entitlement.busy {
            return;
        }
        if !platform::iap_available() {
            self.entitlement.status = Some(t("unlock-status-unavailable").to_string());
            self.entitlement.status_is_error = true;
            cx.notify();
            return;
        }
        self.entitlement.busy = true;
        self.entitlement.status = Some(t("unlock-status-working").to_string());
        self.entitlement.status_is_error = false;
        let tx = self.entitlement.tx.clone();
        platform::iap_purchase(move |outcome| {
            let _ = tx.send(IapEvent::PurchaseFinished(outcome));
        });
        cx.notify();
    }

    pub(super) fn start_unlock_restore(&mut self, cx: &mut Context<Self>) {
        if self.entitlement.busy {
            return;
        }
        if !platform::iap_available() {
            self.entitlement.status = Some(t("unlock-status-unavailable").to_string());
            self.entitlement.status_is_error = true;
            cx.notify();
            return;
        }
        self.entitlement.busy = true;
        self.entitlement.status = Some(t("unlock-status-working").to_string());
        self.entitlement.status_is_error = false;
        let tx = self.entitlement.tx.clone();
        platform::iap_restore(move |unlocked, tx_id| {
            let _ = tx.send(IapEvent::RestoreFinished { unlocked, tx_id });
        });
        cx.notify();
    }

    pub(super) fn activate_license_key_ui(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let key = self.entitlement.license_input.read(cx).value().to_string();
        match self.entitlement.state.activate_license_key(&key) {
            Ok(()) => {
                self.entitlement.license_input.update(cx, |s, cx| s.set_value("", window, cx));
                self.entitlement.status = Some(t("unlock-status-key-ok").to_string());
                self.entitlement.status_is_error = false;
                self.entitlement.unlock_feature = None;
            }
            Err(_) => {
                self.entitlement.status = Some(t("unlock-status-key-invalid").to_string());
                self.entitlement.status_is_error = true;
            }
        }
        cx.notify();
    }

    /// Shows the offline license key input on non-App-Store desktop builds.
    fn show_license_key_entry() -> bool {
        !EntitlementState::app_store_build() && !cfg!(target_os = "ios")
    }

    /// Plan card rendered in Settings › About on both Desktop and iPad.
    pub(super) fn entitlement_plan_section(&self, ipad: bool, cx: &mut Context<Self>) -> AnyElement {
        let p = pal();
        let is_full = self.entitlement.state.is_full();
        let busy = self.entitlement.busy;
        let badge = if is_full { t("plan-full-badge") } else { t("plan-starter-badge") };
        let source_note = match self.entitlement.state.record.source {
            Some(UnlockSource::StoreKit) => Some(t("plan-source-storekit")),
            Some(UnlockSource::LicenseKey) => Some(t("plan-source-key")),
            Some(UnlockSource::DevPreview) | None => None,
        };
        let badge_el = div()
            .px(px(8.))
            .py(px(2.))
            .rounded(px(999.))
            .map(|d| if is_full { d.bg(accent_soft(p.accent)) } else { d.bg(rgb(p.raised)) })
            .text_color(rgb(if is_full { p.accent } else { p.muted }))
            .text_size(px(11.5))
            .font_weight(FontWeight::SEMIBOLD)
            .child(badge);
        let mut actions = div().flex().flex_wrap().items_center().gap_2();
        if !is_full {
            let unlock_btn = Quiet::new(if ipad { "ipad-plan-unlock" } else { "desk-plan-unlock" })
                .solid()
                .label(if busy { t("unlock-status-working") } else { t("unlock-cta") })
                .on_click(cx.listener(|this, _, _, cx| this.start_unlock_purchase(cx)));
            actions = actions.child(unlock_btn);
        }
        let restore_btn = button(if ipad { "ipad-plan-restore" } else { "desk-plan-restore" }, t("unlock-restore"))
            .on_click(cx.listener(|this, _, _, cx| this.start_unlock_restore(cx)));
        actions = actions.child(restore_btn);

        let mut card = div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .px(px(16.))
            .py(px(14.))
            .when(ipad, |d| d.bg(rgb(p.surface)).rounded(px(16.)).border_1().border_color(rgb(p.line)))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.))
                    .child(div().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).text_color(rgb(p.text)).child(t("plan-title")))
                    .child(badge_el),
            )
            .child(div().text_size(px(13.)).line_height(gpui_kit::relative(1.45)).text_color(rgb(p.muted)).child(t("unlock-terms")))
            .when_some(source_note, |d, note| {
                d.child(div().text_size(px(12.)).text_color(rgb(p.faint)).child(note))
            })
            .child(actions);

        if Self::show_license_key_entry() && !is_full {
            card = card.child(
                div()
                    .pt(px(6.))
                    .border_t_1()
                    .border_color(rgb(p.line))
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(div().text_size(px(12.)).text_color(rgb(p.muted)).child(t("unlock-license-label")))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(div().flex_1().min_w_0().child(crate::scribble::field(&self.entitlement.license_input, Input::new(&self.entitlement.license_input))))
                            .child(button("plan-activate-key", t("unlock-license-activate")).on_click(cx.listener(|this, _, window, cx| this.activate_license_key_ui(window, cx)))),
                    ),
            );
        }

        if let Some(status) = &self.entitlement.status {
            card = card.child(
                div()
                    .text_size(px(12.5))
                    .text_color(rgb(if self.entitlement.status_is_error { p.danger } else { p.muted }))
                    .child(status.clone()),
            );
        }

        card.into_any_element()
    }

    /// Centered modal sheet shown when a gated feature is accessed under Starter enforcement.
    pub(super) fn unlock_modal(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = pal();
        let feature = self.entitlement.unlock_feature.as_ref();
        let reason = feature.map(feature_reason_key).map(t).unwrap_or("");
        let busy = self.entitlement.busy;

        let mut perks = div().flex().flex_col().gap(px(5.));
        for key in [
            "unlock-perk-meetings",
            "unlock-perk-search",
            "unlock-perk-scenes",
            "unlock-perk-paper",
            "unlock-perk-share",
            "unlock-perk-exports",
            "unlock-perk-remote",
        ] {
            perks = perks.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .text_size(px(13.))
                    .text_color(rgb(p.text))
                    .child(icon("check").size(px(13.)).text_color(rgb(p.accent)))
                    .child(t(key)),
            );
        }

        let mut dialog = div()
            .id("unlock-modal-card")
            .w(px(460.))
            .max_w(gpui_kit::relative(0.92))
            .flex()
            .flex_col()
            .gap(px(14.))
            .p(px(22.))
            .rounded(px(16.))
            .bg(rgb(p.surface))
            .border_1()
            .border_color(rgb(p.line))
            .shadow(vec![modal_shadow()])
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(div().text_size(px(18.)).font_weight(FontWeight::BOLD).text_color(rgb(p.text)).child(t("unlock-title")))
                    .child(
                        div()
                            .id("unlock-close")
                            .cursor_pointer()
                            .p(px(4.))
                            .rounded(px(6.))
                            .hover(|d| d.bg(rgb(p.hover)))
                            .child(icon("x").size(px(14.)).text_color(rgb(p.muted)))
                            .on_click(cx.listener(|this, _, _, cx| this.close_unlock_sheet(cx))),
                    ),
            )
            .when(!reason.is_empty(), |d| {
                d.child(
                    div()
                        .px(px(12.))
                        .py(px(9.))
                        .rounded(px(10.))
                        .bg(accent_soft(p.accent))
                        .text_size(px(13.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(p.text))
                        .child(reason),
                )
            })
            .child(perks)
            .child(div().text_size(px(12.5)).line_height(gpui_kit::relative(1.45)).text_color(rgb(p.muted)).child(t("unlock-terms")))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .child(
                        Quiet::new("unlock-buy")
                            .solid()
                            .label(if busy { t("unlock-status-working") } else { t("unlock-cta") })
                            .on_click(cx.listener(|this, _, _, cx| this.start_unlock_purchase(cx))),
                    )
                    .child(button("unlock-restore", t("unlock-restore")).on_click(cx.listener(|this, _, _, cx| this.start_unlock_restore(cx))))
                    .child(div().flex_1())
                    .child(button("unlock-later", t("unlock-not-now")).on_click(cx.listener(|this, _, _, cx| this.close_unlock_sheet(cx)))),
            );

        if Self::show_license_key_entry() {
            dialog = dialog.child(
                div()
                    .pt(px(8.))
                    .border_t_1()
                    .border_color(rgb(p.line))
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(div().text_size(px(12.)).text_color(rgb(p.muted)).child(t("unlock-license-label")))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(div().flex_1().min_w_0().child(crate::scribble::field(&self.entitlement.license_input, Input::new(&self.entitlement.license_input))))
                            .child(button("unlock-activate-key", t("unlock-license-activate")).on_click(cx.listener(|this, _, window, cx| this.activate_license_key_ui(window, cx)))),
                    ),
            );
        }

        if let Some(status) = &self.entitlement.status {
            dialog = dialog.child(
                div()
                    .text_size(px(12.5))
                    .text_color(rgb(if self.entitlement.status_is_error { p.danger } else { p.muted }))
                    .child(status.clone()),
            );
        }

        div()
            .id("unlock-modal-backdrop")
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(gpui_kit::rgba(0x00000066))
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| this.close_unlock_sheet(cx)))
            .child(dialog)
            .into_any_element()
    }
}
