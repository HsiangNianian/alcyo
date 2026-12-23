//! What Start listening does when the system has not allowed what listening needs (alcyo_audio::permission): the
//! system's prompt while the answer is open, and once it is no, Alcyo's own dialog, each time, with the way to the
//! settings where it is turned on. Coming back with it turned on, listening starts by itself. A child of `app`.

use super::ipad_dialogs::well;
use super::*;
use alcyo_audio::permission::{self, Access, Gate, Need, Permissions};
use gpui_kit::{AnyElement, BoxShadow, FontWeight};

/// How long a trip to Settings counts as one made to listen, across iPadOS ending the app when the switch changes.
const SETTINGS_TRIP: Duration = Duration::from_secs(15 * 60);

/// Where the press of Start listening stands as far as permission goes.
#[derive(Default)]
pub(crate) struct PermissionState {
    gate: Gate,
    /// Alcyo's own dialog is up, about this.
    explaining: Option<Need>,
    /// The dialog is up again after a trip to Settings that changed nothing: on a Mac the change can wait for a relaunch.
    still_off: bool,
    /// Whether a trip to Settings noted before a relaunch was looked at.
    resumed: bool,
    /// The dialog just came up, and the main window, perhaps hidden behind the tray or the floating window, should
    /// come forward to show it.
    bring_forward: bool,
}

impl PermissionState {
    /// Whether a trip to Settings noted before a relaunch was looked at yet.
    pub(super) fn looked_at_launch(&self) -> bool {
        self.resumed
    }

    /// Whether the main window should come forward for the dialog, once.
    pub(super) fn wants_window(&mut self) -> bool {
        std::mem::take(&mut self.bring_forward)
    }
}

fn alpha(color: u32, a: f32) -> Hsla {
    let mut c: Hsla = rgb(color).into();
    c.a = a;
    c
}

/// The note that Settings was opened to turn something on for listening, beside the first-run note, so a return that
/// is a fresh launch still listens.
fn trip_marker(models: &std::path::Path) -> PathBuf {
    models.parent().unwrap_or(models).join("listen-after-settings")
}

fn note_trip(models: &std::path::Path, on: bool) {
    let marker = trip_marker(models);
    if on {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let _ = std::fs::write(&marker, now.to_string());
    } else {
        let _ = std::fs::remove_file(&marker);
    }
}

fn trip_pending(models: &std::path::Path) -> bool {
    let Ok(text) = std::fs::read_to_string(trip_marker(models)) else { return false };
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    text.trim().parse::<u64>().is_ok_and(|then| now.saturating_sub(then) <= SETTINGS_TRIP.as_secs())
}

impl Workbench {
    /// What listening as set up now needs the system's permission for.
    fn listening_needs(&self) -> Vec<Need> {
        let mut needs = vec![];
        if self.sources().listen.microphone() {
            needs.push(Need::Microphone);
        }
        if self.sources().listen.computer() {
            needs.push(Need::ComputerSound);
        }
        // Apple's recognizer, when it is what hears: chosen, or standing in while no voice pack is here.
        if self.speech_helper.is_some() && (self.form.saved.system_speech || !self.packs.hears()) {
            needs.push(Need::Speech);
        }
        needs
    }

    /// Before listening starts: whether it may, and if not, the prompt or dialog that comes instead.
    pub(super) fn permission_allows_listening(&mut self) -> bool {
        let needs = self.listening_needs();
        let step = self.permission.gate.start(&permission::System, &needs);
        self.permission.still_off = false;
        self.permission_step(step)
    }

    /// Act on what the gate says; true only when listening should start now.
    fn permission_step(&mut self, step: permission::Step) -> bool {
        alcyo_diag::event("permission.step", serde_json::json!({ "step": format!("{step:?}") }));
        match step {
            permission::Step::Listen => {
                self.permission.explaining = None;
                note_trip(&self.models, false);
                true
            }
            permission::Step::Ask(need) => {
                self.permission.explaining = None;
                let answer = self.pipeline.events_sender();
                permission::System.request(need, Box::new(move |granted| drop(answer.send(Event::PermissionAnswered(granted)))));
                false
            }
            permission::Step::Explain(need) => {
                self.permission.explaining = Some(need);
                self.permission.bring_forward = true;
                false
            }
            permission::Step::Nothing => false,
        }
    }

    /// The system's prompt was answered.
    pub(super) fn permission_answered(&mut self, granted: bool) {
        let needs = self.listening_needs();
        let step = self.permission.gate.answered(&permission::System, &needs, granted);
        if self.permission_step(step) {
            self.listen_now();
        }
    }

    /// Listening failed, or goes on without something, for want of `need`, which could not be told before trying.
    pub(super) fn permission_refused(&mut self, need: Need) {
        let step = self.permission.gate.refused(need);
        self.permission_step(step);
    }

    /// The app is in front again: listening that was refused starts now if it is allowed. A trip to Settings that
    /// changed nothing shows the dialog again, saying when a relaunch is wanted.
    pub(super) fn permission_returned(&mut self, cx: &mut Context<Self>) {
        if !std::mem::replace(&mut self.permission.resumed, true) && trip_pending(&self.models) {
            self.permission.gate = Gate::resumed(true);
        }
        if !self.permission.gate.waiting() || self.pipeline.listening() {
            return;
        }
        let needs = self.listening_needs();
        let opened = self.permission.gate.opened_settings();
        let step = self.permission.gate.returned(&permission::System, &needs);
        if step == permission::Step::Listen {
            // Apple's recognizer was refused when the ear was made, and the models, if any, heard instead.
            if needs.contains(&Need::Speech) {
                self.packs_reload_ear();
            }
            self.listen_now();
            cx.notify();
            return;
        }
        let off = needs.iter().copied().find(|&need| permission::System.access(need) == Access::Denied);
        if let (true, Some(need), None) = (opened, off, self.permission.explaining) {
            self.permission.explaining = Some(need);
            self.permission.still_off = true;
            cx.notify();
        }
    }

    /// Start listening in the meeting open now, as Start listening would have.
    fn listen_now(&mut self) {
        if self.editable() && !self.pipeline.listening() {
            self.toggle_mic();
        }
    }

    /// Listening that started and failed: it is no longer shown as listening, and why is said.
    pub(super) fn listen_failed(&mut self, stop: &std::sync::Arc<std::sync::atomic::AtomicBool>, error: String, blocked: Option<Need>, no_microphone: bool) {
        if !self.pipeline.is_current(stop) {
            return;
        }
        self.toggle_mic();
        eprintln!("listening failed: {error}");
        alcyo_diag::event("listen.failed", serde_json::json!({ "error": error, "blocked": blocked.map(|n| format!("{n:?}")), "no_microphone": no_microphone }));
        if let Some(need) = blocked {
            self.permission_refused(need);
        } else if no_microphone {
            self.notice = Some(t("perm-no-microphone").to_string());
        } else {
            self.notice = Some(error);
        }
    }

    fn permission_close(&mut self, cx: &mut Context<Self>) {
        // A resume from a pause that was refused is given up: not left shown as paused with nothing to go on.
        if !self.pipeline.listening() {
            self.paused = false;
        }
        self.permission.explaining = None;
        self.permission.still_off = false;
        self.permission.gate.cancel();
        note_trip(&self.models, false);
        cx.notify();
    }

    fn permission_open_settings(&mut self, need: Need, cx: &mut Context<Self>) {
        if let Some(url) = permission::settings_url(need) {
            cx.open_url(url);
        }
        self.permission.gate.open_settings();
        note_trip(&self.models, true);
        self.permission.explaining = None;
        cx.notify();
    }

    /// The dialog's title and what it says.
    fn permission_text(&self, need: Need) -> (String, String) {
        let ipad = cfg!(target_os = "ios");
        let mac = cfg!(target_os = "macos");
        let (title, body, hint) = match need {
            Need::Microphone => (
                t("perm-mic-title"),
                t("perm-mic-body"),
                if ipad {
                    t("perm-hint-ipad-mic")
                } else if mac {
                    t("perm-hint-mac-mic")
                } else if cfg!(windows) {
                    t("perm-hint-windows-mic")
                } else {
                    t("perm-hint-linux-mic")
                },
            ),
            Need::Speech => (t("perm-speech-title"), t("perm-speech-body"), if ipad { t("perm-hint-ipad-speech") } else { t("perm-hint-mac-speech") }),
            Need::ComputerSound => (t("perm-computer-title"), t("perm-computer-body"), if mac { t("perm-hint-mac-computer") } else { t("perm-hint-settings") }),
        };
        let mut text = format!("{body} {hint}");
        // A Mac can want a relaunch: always for the computer's sound, and whenever a switch turned on did not take.
        if mac && (self.permission.still_off || need == Need::ComputerSound) {
            text = format!("{text} {}", t("perm-mac-relaunch"));
        }
        (title.to_string(), text)
    }

    /// Alcyo's own dialog, while it is up: a small dialog on the desktop, an iOS alert on the iPad.
    pub(super) fn permission_dialog(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let need = self.permission.explaining?;
        let (title, message) = self.permission_text(need);
        let settings = permission::settings_url(need).map(|_| if cfg!(target_os = "macos") { t("perm-open-system-settings") } else { t("perm-open-settings") });
        let p = pal();
        if !crate::platform::ipad_layout() {
            let footer = div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(div().flex_1())
                .child(button("perm-cancel", if settings.is_some() { t("cancel") } else { t("done") }).h(px(32.)).on_click(cx.listener(|this, _, _, cx| this.permission_close(cx))))
                .when_some(settings, |d, label| d.child(Quiet::new("perm-settings").solid().label(label).h(px(32.)).on_click(cx.listener(move |this, _, _, cx| this.permission_open_settings(need, cx)))));
            return Some(self.desk_dialog("perm", &title, Some(&message), 440., div(), Some(footer), |this, cx| this.permission_close(cx), cx));
        }
        let dark = theme::is_dark();
        let answer = |id: &'static str, text: &'static str, color: u32, bold: bool| {
            div().id(id).flex_1().h(px(44.)).flex().items_center().justify_center().text_size(px(16.)).text_color(rgb(color)).when(bold, |d| d.font_weight(FontWeight::SEMIBOLD)).cursor_pointer().active(|d| d.bg(well())).child(text)
        };
        let card = div()
            .id("perm-alert")
            .occlude()
            .w(px(300.))
            .flex()
            .flex_col()
            .rounded(px(14.))
            .overflow_hidden()
            .bg(if dark { rgb(0x2c_2c_2e).into() } else { alpha(0xf6_f6_f5, 0.97) })
            .shadow(vec![BoxShadow { color: alpha(0, if dark { 0.6 } else { 0.25 }), offset: point(px(0.), px(20.)), blur_radius: px(60.), spread_radius: px(0.), inset: false }])
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(3.))
                    .px(px(16.))
                    .pt(px(19.))
                    .pb(px(15.))
                    .child(div().text_center().text_size(px(17.)).font_weight(FontWeight::SEMIBOLD).child(title))
                    .child(div().text_center().text_size(px(13.)).line_height(gpui_kit::relative(1.4)).text_color(rgb(if dark { 0xdd_dd_dd } else { 0x33_33_33 })).child(message)),
            )
            .child(
                div()
                    .flex()
                    .border_t_1()
                    .border_color(rgb(p.line))
                    .child(answer("perm-cancel", if settings.is_some() { t("cancel") } else { t("done") }, p.accent, false).on_click(cx.listener(|this, _, _, cx| this.permission_close(cx))))
                    .when_some(settings, |d, label| {
                        d.child(div().w(px(1.)).bg(rgb(p.line))).child(answer("perm-settings", label, p.accent, true).on_click(cx.listener(move |this, _, _, cx| this.permission_open_settings(need, cx))))
                    }),
            );
        Some(
            div()
                .id("perm-alert-veil")
                .occlude()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .bg(alpha(0, if dark { 0.5 } else { 0.22 }))
                .on_click(cx.listener(|this, _, _, cx| this.permission_close(cx)))
                .child(card)
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_trip_to_settings_is_remembered_for_a_while() {
        let dir = std::env::temp_dir().join(format!("alcyo-perm-trip-{}", std::process::id()));
        let models = dir.join("models");
        std::fs::create_dir_all(&models).unwrap();
        assert!(!trip_pending(&models));
        note_trip(&models, true);
        assert!(trip_pending(&models));
        std::fs::write(trip_marker(&models), "0").unwrap();
        assert!(!trip_pending(&models), "a trip long ago is not this one");
        note_trip(&models, false);
        assert!(!trip_pending(&models));
        let _ = std::fs::remove_dir_all(dir);
    }
}
