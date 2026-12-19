//! Export diagnostic bundle (#360): a sheet that says what goes into one meeting's bundle, lets the sound and the
//! model's words be left out and the time be cut to its last minutes, says about how big it will be, and writes it
//! (crates/diag): saved where chosen on a desktop, handed to the share sheet on the iPad. Opened from the meeting's
//! Export, the iPad's ⋯ menu and a meeting card's menu. On the iPad it is a popover hanging from the toolbar's export
//! button (`ipad_diag_popover`); a desktop keeps the dialog. A child of `app`.

use super::*;
use alcyo_diag::bundle::{self, Options, LAST_MINUTES};
use gpui_kit::{AnyElement, BoxShadow, FontWeight};
use serde_json::{json, Value};

/// Where the sheet stands.
#[derive(Default)]
pub(crate) struct DiagState {
    pub(crate) options: Options,
    /// About how big the bundle will be, and for which choices.
    estimate: Option<(Options, u64)>,
    estimating: bool,
    // Open to the simulator's check here only (qa/ipad-wav-rc, never merged), as are start_diag_export and diag_choose.
    pub(crate) busy: bool,
    pub(crate) result: Option<Exported>,
    /// The stretch of speech whose drafts were last noted, so a draft is noted once, not as it grows.
    pub(crate) drafted: Option<usize>,
    /// On the iPad's popover, what is always in the bundle is shown (its ⓘ was tapped). Open to the simulator's
    /// check here only (qa/ipad-wav-rc, never merged).
    pub(crate) info: bool,
    /// Moved on each time the sheet is opened, a choice made (even back to what it was) or another meeting shown: a
    /// bundle asked for in an earlier round is not what the sheet asks for now.
    round: u64,
}

impl DiagState {
    /// The sheet asks anew: what was made or failed before is not said, nor what is still being asked for.
    fn new_round(&mut self) {
        self.round += 1;
        self.result = None;
    }

    /// Whether a bundle asked for in `round` is still what the sheet, `open` or not, asks for.
    fn still(&self, round: u64, open: bool) -> bool {
        open && self.round == round
    }

    /// Another meeting is shown: the last bundle, made or failed, was the one before's.
    pub(super) fn forget_result(&mut self) {
        self.new_round();
    }
}

impl Workbench {
    /// How the meeting is set up. Secrets are here by their names only to show whether they are set: the bundle masks
    /// them ([`alcyo_diag::redact`]).
    fn diag_settings(&self) -> Value {
        let s = &self.form.saved;
        let running = match self.session().local_model_up() {
            Ok(model) => json!(model.and_then(|m| m.file_name().map(|n| n.to_string_lossy().into_owned()))),
            Err(()) => json!("starting or stopping"),
        };
        json!({
            "participants": self.live.participants(),
            "speakers_heard": self.live.speakers().len(),
            "speech_language": s.speech_language,
            "system_speech": s.system_speech,
            "listen": s.listen,
            "input": s.input,
            "computer": s.computer,
            "diarize": s.diarize,
            "keep_audio": s.keep_audio,
            "turn_pages": s.turn_pages,
            "glossary_lines": s.glossary.lines().filter(|l| !l.trim().is_empty()).count(),
            "remote_enabled": s.enabled,
            "remote_base_url": s.base_url,
            "remote_provider": alcyo_agent::remote::provider_name(&s.base_url),
            "remote_api": alcyo_agent::remote::ApiKind::resolve(&s.api, &s.base_url).setting(),
            "remote_model": s.model,
            "api_key": s.api_key,
            "proxy": s.proxy,
            "proxy_url": s.proxy_url,
            "proxy_user": s.proxy_user,
            "proxy_password": s.proxy_password,
            "local_model_running": running,
            "interface_language": s.interface_language,
            "appearance": s.appearance,
            "ipad_layout": crate::platform::ipad_layout(),
        })
    }

    /// Every settings file: the settings folder's, the small files beside the meetings, and the models' choices.
    fn diag_configs(&self) -> Vec<(String, PathBuf)> {
        let mut out: Vec<(String, PathBuf)> = vec![];
        let mut add = |prefix: &str, dir: &std::path::Path, wanted: &dyn Fn(&str) -> bool| {
            let Ok(entries) = std::fs::read_dir(dir) else { return };
            let mut files: Vec<PathBuf> = entries.flatten().map(|e| e.path()).filter(|p| p.is_file()).collect();
            files.sort();
            for path in files {
                let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
                // The settings folder is the data folder on Apple's systems: each file once.
                if wanted(&name) && !out.iter().any(|(_, p)| *p == path) {
                    out.push((format!("{prefix}{name}"), path));
                }
            }
        };
        if let Ok(dir) = alcyo_agent::settings::config_dir() {
            add("", &dir, &|n| !n.ends_with(".lock") && !n.ends_with(".tmp"));
        }
        add("data/", &self.data, &|n| n.ends_with(".json") || n.ends_with(".txt") || !n.contains('.'));
        add("models/", &self.models, &|n| !n.ends_with(".gguf") && !n.ends_with(".part") && !n.ends_with(".bin") && !n.ends_with(".onnx"));
        out
    }

    /// What the bundle is made from, as far as the window holds it: the rest (the device, the models' hashes, the
    /// boards drawn) is worked out off its thread.
    fn diag_input(&mut self) -> bundle::Input {
        let s = &self.form.saved;
        let secrets = [s.api_key.clone(), s.proxy_password.clone()].into_iter().filter(|s| !s.is_empty()).collect();
        let meeting_dir = self.store.as_ref().map(|store| store.folder().join(self.live.id()));
        let settings = self.diag_settings();
        let configs = self.diag_configs();
        bundle::Input {
            meeting: Value::Object(self.live.snapshot()),
            meeting_dir,
            settings,
            logs: alcyo_diag::logs_dir(&self.data),
            configs,
            secrets,
            boards: vec![],
            environment: Value::Null,
            models: vec![],
            now_ms: alcyo_diag::now_ms(),
            open_now: true,
        }
    }

    /// The sheet came up, or a choice changed: work out again about how big the bundle will be, off the window's thread.
    pub(crate) fn diag_estimate(&mut self, cx: &mut Context<Self>) {
        if self.diag.estimating {
            return;
        }
        self.diag.estimating = true;
        let options = self.diag.options;
        let input = self.diag_input();
        let meeting = self.live.id().to_string();
        let size = cx.background_executor().spawn(async move { bundle::estimate(&input, &options) });
        cx.spawn(async move |this, cx| {
            let size = size.await;
            let _ = this.update(cx, |this, cx| {
                this.diag.estimating = false;
                // Another meeting's size is not this one's.
                let ours = this.live.id() == meeting;
                if ours {
                    this.diag.estimate = Some((options, size));
                }
                // Changed meanwhile: once more, for what is chosen now.
                if (!ours || this.diag.options != options) && this.panel == Panel::Diagnostics {
                    this.diag_estimate(cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn diag_choose(&mut self, change: impl FnOnce(&mut Options), cx: &mut Context<Self>) {
        change(&mut self.diag.options);
        self.diag.new_round();
        self.diag_estimate(cx);
        cx.notify();
    }

    /// Open the sheet: fresh, with its size worked out. Nothing chosen before, here or for another meeting, is kept:
    /// the sound and the model's words are asked for each time.
    pub(crate) fn diag_opened(&mut self, cx: &mut Context<Self>) {
        self.diag.options = Options::default();
        self.diag.estimate = None;
        self.diag.new_round();
        self.diag.info = false;
        self.diag_estimate(cx);
    }

    /// Why the sound cannot go in the bundle, if it cannot ([`Options::allowed`] holds to it too).
    fn diag_audio_blocked(&self) -> Option<&'static str> {
        if self.live.audio().is_empty() {
            Some(t("diag-no-audio"))
        } else if !self.live.hushed().is_empty() {
            Some(t("diag-audio-hushed"))
        } else if !self.diag.options.whole() {
            Some(t("diag-whole-only"))
        } else {
            None
        }
    }

    /// What is always in the bundle, or in one of the last minutes what it holds, and its heading.
    fn diag_scope(&self) -> (&'static str, &'static str) {
        if self.diag.options.whole() { (t("diag-always"), t("diag-always-list")) } else { (t("diag-window"), t("diag-window-list")) }
    }

    /// Write the bundle: where the person chooses on a desktop, aside and then to the share sheet on the iPad. The
    /// meeting is captured on the click, as an export is.
    pub(crate) fn start_diag_export(&mut self, cx: &mut Context<Self>) {
        if self.diag.busy {
            return;
        }
        let mut input = self.diag_input();
        // What goes in, rather than what was asked for.
        let options = self.diag.options.allowed(&input.meeting);
        let whole = options.whole();
        // The boards are drawn only for the whole meeting: the last minutes take no picture.
        let frozen = whole.then(|| {
            let images: Vec<Option<alcyo_meetings::PageImage>> = self
                .live
                .board_images()
                .iter()
                .map(|r| {
                    r.as_ref().and_then(|r| match &self.store {
                        Some(store) => store.page_image(self.live.id(), r).ok(),
                        None => alcyo_meetings::decode_data_url(r).ok(),
                    })
                })
                .collect();
            let (store, id) = (self.store.clone(), self.live.id().to_string());
            let asset = move |name: &str| match &store {
                Some(store) => store.page_image(&id, name).ok(),
                None => alcyo_meetings::decode_data_url(name).ok(),
            };
            alcyo_export::freeze(&self.live, !crate::i18n::chinese(), &crate::i18n::line_text, &mut self.ink.borrow_mut().glyphs, self.hanzi.clone(), &images, &asset)
        });
        // The last minutes' file is not named for the meeting, whose title may be from before them.
        let name = bundle::file_name(if whole { self.live.title() } else { "" }, chrono::Local::now());
        let round = self.diag.round;
        let directory = self.export_dir.clone().unwrap_or_else(|| {
            let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map_or_else(|| self.data.clone(), PathBuf::from);
            Some(home.join("Documents")).filter(|d| d.is_dir()).unwrap_or(home)
        });
        let answer = cx.prompt_for_new_path(&directory, Some(&name));
        alcyo_diag::event("diag.export", json!({ "audio": options.audio, "prompts": options.prompts, "last_minutes": options.last_minutes }));
        self.diag.busy = true;
        self.diag.result = None;
        let (data, models) = (self.data.clone(), self.models.clone());
        cx.spawn(async move |this, cx| {
            let chosen = match answer.await {
                Ok(Ok(chosen)) => chosen,
                Ok(Err(error)) => {
                    let _ = this.update(cx, |this, cx| this.finish_diag(round, Some(Exported::Failed(format!("{error:#}"))), cx));
                    return;
                }
                Err(_) => None,
            };
            // Chosen otherwise or put away while the path was asked for: nothing is written, least of all over a file of
            // what is chosen now.
            let still = this.update(cx, |this, _| this.diag.still(round, this.panel == Panel::Diagnostics)).unwrap_or(false);
            let Some(path) = chosen.filter(|_| still) else {
                let _ = this.update(cx, |this, cx| this.finish_diag(round, None, cx));
                return;
            };
            // ".zip" added, as for an export, when it is not there: never over a file already there by that name.
            let (path, claimed) = match super::export_target(path, "zip") {
                Ok(found) => found,
                Err(why) => {
                    let _ = this.update(cx, |this, cx| this.finish_diag(round, Some(Exported::Failed(why)), cx));
                    return;
                }
            };
            let target = path.clone();
            let written = cx
                .background_executor()
                .spawn(async move {
                    // What was just noted, on disk before it is read.
                    alcyo_diag::flush(Duration::from_secs(2));
                    input.environment = alcyo_diag::device::describe(&data);
                    input.models = alcyo_diag::device::model_files(&models, &alcyo_diag::logs_dir(&data).join("model-hashes.json"));
                    input.boards = frozen.map(|f| f.every_board().into_iter().map(|(png, svg)| bundle::Board { png, svg: Some(svg) }).collect()).unwrap_or_default();
                    bundle::write(&input, &options, &target)
                })
                .await;
            // The place held is let go whether or not the window is still there to say so.
            if claimed && written.is_err() {
                super::let_go(&path);
            }
            let _ = this.update(cx, |this, cx| {
                let result = match written {
                    Ok(written) => {
                        alcyo_diag::event("diag.exported", json!({ "bytes": written.bytes, "files": written.files }));
                        this.export_dir = path.parent().map(PathBuf::from);
                        Exported::Saved { path, text_left_out: false }
                    }
                    Err(error) => {
                        eprintln!("diagnostic bundle failed: {error:#}");
                        Exported::Failed(format!("{error:#}"))
                    }
                };
                this.finish_diag(round, Some(result), cx);
            });
        })
        .detach();
        cx.notify();
    }

    /// A bundle asked for in `round` is done: no longer busy, whatever is shown, but said and shared only if the sheet
    /// is still open and asks for it ([`DiagState::still`]): not after a choice, put away, or another meeting.
    fn finish_diag(&mut self, round: u64, result: Option<Exported>, cx: &mut Context<Self>) {
        self.diag.busy = false;
        let still = self.diag.still(round, self.panel == Panel::Diagnostics);
        self.diag.result = result.filter(|_| still);
        if let Some(Exported::Saved { path, .. }) = &self.diag.result {
            crate::platform::share_file(path);
        }
        cx.notify();
    }

    /// A choice that can be turned off, with what it holds.
    fn diag_switch(&self, id: &'static str, title: &'static str, hint: &'static str, on: bool, enabled: bool, set: fn(&mut Options, bool), cx: &Context<Self>) -> AnyElement {
        let ipad = crate::platform::ipad_layout();
        let p = pal();
        let switch = Switch::new(id).checked(on && enabled).accessibility_label(title);
        let switch = if enabled { switch.on_click(cx.listener(move |this, on: &bool, _, cx| this.diag_choose(|o| set(o, *on), cx))).into_any_element() } else { div().opacity(0.4).child(switch).into_any_element() };
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap_3()
            .py(px(if ipad { 12. } else { 8. }))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(div().when(ipad, |d| d.text_size(px(15.))).when(!ipad, |d| d.text_ui()).child(title))
                    .child(div().text_small().text_color(rgb(p.muted)).child(hint)),
            )
            .child(switch)
            .into_any_element()
    }

    pub(crate) fn diag_panel(&self, cx: &mut Context<Self>) -> gpui_kit::Stateful<gpui_kit::Div> {
        let ipad = crate::platform::ipad_layout();
        let p = pal();
        let o = self.diag.options;
        let audio_blocked = self.diag_audio_blocked();
        let (scope_title, scope) = self.diag_scope();
        // On the iPad, rows grouped on a soft grey as Settings has them (#341); on a desktop, hairlines between.
        let group = |rows: Vec<AnyElement>| {
            let mut list = div().flex().flex_col();
            let last = rows.len().saturating_sub(1);
            for (i, row) in rows.into_iter().enumerate() {
                list = list.child(div().when(ipad, |d| d.px(px(16.))).when(i < last, |d| d.border_b_1().border_color(rgb(p.line))).child(row));
            }
            if ipad { list.rounded(px(16.)).bg(ipad_dialogs::well()) } else { list.border_t_1().border_b_1().border_color(rgb(p.line)) }
        };
        let label = |text: &'static str| div().pt_1().text_small().font_weight(FontWeight::MEDIUM).text_color(rgb(p.muted)).child(text);
        let choices = group(vec![
            self.diag_switch("diag-audio", t("diag-audio"), audio_blocked.unwrap_or(t("diag-audio-hint")), o.audio, audio_blocked.is_none(), |o, on| o.audio = on, cx),
            self.diag_switch("diag-prompts", t("diag-prompts"), if o.whole() { t("diag-prompts-hint") } else { t("diag-whole-only") }, o.prompts, o.whole(), |o, on| o.prompts = on, cx),
        ]);
        let always = div()
            .flex()
            .gap(px(10.))
            .when(ipad, |d| d.p(px(14.)).rounded(px(16.)).bg(ipad_dialogs::well()))
            .child(div().flex_none().pt(px(2.)).text_color(rgb(p.accent)).child(icon("ipad/check").size(px(15.))))
            .child(div().flex_1().min_w_0().flex().flex_col().gap(px(2.)).child(div().text_small().font_weight(FontWeight::MEDIUM).child(scope_title)).child(div().text_small().text_color(rgb(p.muted)).line_height(gpui_kit::relative(1.4)).child(scope)).child(div().text_small().font_weight(FontWeight::MEDIUM).child(t("diag-check"))));
        let minutes = div().flex().flex_wrap().gap_2().children(LAST_MINUTES.iter().enumerate().map(|(i, choice)| {
            let chosen = o.last_minutes == *choice;
            let text: String = match choice {
                Some(n) => ta!("diag-last-minutes", n = *n),
                None => t("diag-whole-meeting").to_string(),
            };
            let choice = *choice;
            let pick = cx.listener(move |this, _, _, cx| this.diag_choose(|o| o.choose_time(choice), cx));
            if ipad {
                ipad_dialogs::pill(("diag-minutes", i), text, if chosen { ipad_dialogs::Look::Main } else { ipad_dialogs::Look::Plain }, None).h(px(36.)).px(px(16.)).text_size(px(14.)).on_click(pick).into_any_element()
            } else {
                Quiet::new(("diag-minutes", i)).outline().label(text).choice(chosen).on_click(pick).into_any_element()
            }
        }));
        let size = match self.diag.estimate {
            Some((for_options, bytes)) if for_options == o || !self.diag.estimating => ta!("diag-estimate", size = crate::storage::human(bytes)),
            _ => t("diag-estimating").to_string(),
        };
        let busy = self.diag.busy;
        let go_label = if busy { t("exporting") } else { t("diag-export") };
        let go = if ipad {
            ipad_dialogs::pill("diag-go", go_label, ipad_dialogs::Look::Main, Some("ipad/export")).when(!busy, |d| d.on_click(cx.listener(|this, _, _, cx| this.start_diag_export(cx)))).when(busy, |d| d.opacity(0.5)).into_any_element()
        } else {
            button("diag-go", go_label).disabled(busy).on_click(cx.listener(|this, _, _, cx| this.start_diag_export(cx))).into_any_element()
        };
        let footer = div().flex().items_center().justify_between().gap_3().pt_1().child(div().text_small().text_color(rgb(p.muted)).child(size)).child(go);
        let result = self.diag.result.as_ref().map(|result| match result {
            Exported::Saved { path, .. } if ipad => {
                let shared = path.clone();
                let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(div().flex_1().min_w_0().flex().flex_col().gap_1().child(div().text_small().font_weight(FontWeight::MEDIUM).child(t("ipad-export-ready"))).child(div().text_small().text_color(rgb(p.faint)).overflow_hidden().whitespace_nowrap().text_ellipsis().child(name)))
                    .child(ipad_dialogs::pill("diag-share-again", t("ipad-share-again"), ipad_dialogs::Look::Plain, Some("ipad/export")).on_click(move |_, _, _| crate::platform::share_file(&shared)))
                    .into_any_element()
            }
            Exported::Saved { path, .. } => {
                let shown = path.clone();
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(div().text_small().child(ta!("saved-to-path", path = path.display().to_string())))
                    .child(button("diag-reveal", t("show-in-folder")).on_click(cx.listener(move |_, _, _, cx| cx.reveal_path(&shown))))
                    .into_any_element()
            }
            Exported::Failed(error) => div().text_small().text_color(rgb(p.danger)).child(crate::ta!("could-not-export", error = format!("{error}"))).into_any_element(),
        });
        div()
            .id("diag-panel")
            .flex_1()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap_3()
            // Each part keeps its height and the sheet scrolls, so no words are squeezed out.
            .child(div().flex_none().text_small().text_color(rgb(p.muted)).line_height(gpui_kit::relative(1.4)).child(t("diag-intro")))
            .child(choices.flex_none())
            .child(always.flex_none())
            .child(label(t("diag-time")).flex_none())
            .child(minutes.flex_none())
            .child(footer.flex_none())
            .when_some(result, |d, result| d.child(div().flex_none().child(result)))
    }
}

/// The iPad's popover: how wide it is at most.
const POP_W: f32 = 360.;
/// What the popover keeps clear of the window's safe edges, the keyboard, and the home indicator.
const POP_GAP: f32 = 12.;
/// The least it is ever given to scroll in.
const POP_LEAST: f32 = 120.;

/// Where the iPad's popover goes, in points.
#[derive(Clone, Copy, Debug, PartialEq)]
struct PopPlace {
    width: f32,
    /// From the window's right edge to the popover's.
    right: f32,
    /// Its arrow, from the popover's left edge: under the export button, kept off the rounded corners.
    arrow_x: f32,
    /// The most it may be high, from `top`, before it scrolls.
    max_h: f32,
}

/// The popover in a window `w` × `h` with `safe` insets (top, right, bottom, left) and `keyboard` covering its bottom,
/// hanging at `top` from a button `button_from_right` from the right edge: as wide as it can be up to [`POP_W`], kept
/// inside the safe area, its arrow under the button.
fn pop_place(w: f32, h: f32, safe: [f32; 4], keyboard: f32, top: f32, button_from_right: f32) -> PopPlace {
    let [_, safe_right, safe_bottom, safe_left] = safe.map(|v| v.max(0.0));
    let (left_gap, right_gap) = (safe_left + POP_GAP, safe_right + POP_GAP);
    let width = POP_W.min(w - left_gap - right_gap).max(0.0);
    let right = (button_from_right - 40.).max(right_gap).min((w - width - left_gap).max(right_gap));
    let arrow_x = (width - (button_from_right - right)).clamp(24., (width - 24.).max(24.));
    let max_h = (h - top - safe_bottom.max(keyboard.max(0.0)) - POP_GAP).max(POP_LEAST);
    PopPlace { width, right, arrow_x, max_h }
}

impl Workbench {
    /// The bundle on the iPad (round 6, C): no modal, a compact popover hanging from the toolbar's export button with
    /// an arrow, as Files and Pages do for export options. The two choices are iOS switches, the time a pull-down
    /// with checkmarks, what is always included folded behind an ⓘ, and Export… a full-width button. A touch
    /// outside puts it away.
    pub(crate) fn ipad_diag_popover(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let p = pal();
        let dark = theme::is_dark();
        let f = ipad::Frame::of(window);
        // Where the export button is: in the floating bar at the top right, the transcript's button after it when
        // wide; in a narrow window, the ⋯ that holds it.
        let button_from_right = match f.mode {
            ipad::Mode::Wide => f.margin + 4. + 44. + 2. + 9. + 2. + 22.,
            ipad::Mode::Upright => f.margin + 4. + 22.,
            ipad::Mode::Compact { .. } => 12. + 22.,
        };
        let top = match f.mode {
            ipad::Mode::Compact { .. } => f.top() + 60.,
            _ => f.top() + 14. + ipad::TARGET,
        } + 10.;
        let safe = [f.safe.top, f.safe.right, f.safe.bottom, f.safe.left].map(f32::from);
        let place = pop_place(f.w, f.h, safe, f.keyboard, top, button_from_right);
        let (right, arrow_x, width) = (place.right, place.arrow_x, place.width);
        let o = self.diag.options;
        let audio_blocked = self.diag_audio_blocked();
        let (scope_title, scope) = self.diag_scope();
        let card_bg: Hsla = if dark { rgb(0x2c_2c_2e).into() } else { rgb(0xf6_f6_f4).into() };
        let cell: Hsla = if dark { alpha(0xff_ff_ff, 0.07) } else { rgb(0xff_ff_ff).into() };
        let group = |rows: Vec<AnyElement>| {
            let last = rows.len().saturating_sub(1);
            div().flex().flex_col().rounded(px(12.)).bg(cell).children(rows.into_iter().enumerate().map(move |(i, row)| div().pl(px(16.)).child(div().pr(px(14.)).when(i < last, |d| d.border_b_1().border_color(rgb(p.line))).child(row))))
        };
        let row = || div().min_h(px(46.)).py(px(8.)).flex().items_center().gap(px(12.));
        let text = |title: &'static str, hint: Option<&'static str>| {
            div().flex_1().min_w_0().flex().flex_col().gap(px(1.)).child(div().text_size(px(15.)).text_color(rgb(p.text)).child(title)).when_some(hint, |d, hint| d.child(div().text_size(px(12.5)).text_color(rgb(p.muted)).child(hint)))
        };
        let audio_ok = audio_blocked.is_none();
        let audio_on = o.audio && audio_ok;
        let audio = ipad_dialogs::ios_switch("diag-audio", audio_on, audio_ok).when(audio_ok, |d| d.on_click(cx.listener(move |this, _, _, cx| this.diag_choose(|o| o.audio = !audio_on, cx))));
        let whole = o.whole();
        let prompts_on = o.prompts && whole;
        let prompts = ipad_dialogs::ios_switch("diag-prompts", prompts_on, whole).when(whole, |d| d.on_click(cx.listener(move |this, _, _, cx| this.diag_choose(|o| o.prompts = !prompts_on, cx))));
        let minutes_text = |choice: Option<u32>| -> String {
            match choice {
                Some(n) => ta!("diag-last-minutes", n = n),
                None => t("diag-whole-meeting").to_string(),
            }
        };
        let times: Vec<ipad_dialogs::MenuRow> = LAST_MINUTES
            .iter()
            .map(|choice| {
                let choice = *choice;
                ipad_dialogs::MenuRow::new(minutes_text(choice), move |this, _, cx| this.diag_choose(|o| o.choose_time(choice), cx)).checked(o.last_minutes == choice)
            })
            .collect();
        let pull = div()
            .id("diag-time")
            .flex_none()
            .h(px(32.))
            .px(px(6.))
            .flex()
            .items_center()
            .gap(px(4.))
            .rounded(px(8.))
            .cursor_pointer()
            .text_size(px(15.))
            .text_color(rgb(p.accent))
            .child(minutes_text(o.last_minutes))
            .child(icon("ipad/updown").size(px(15.)));
        let choices = group(vec![
            row().child(text(t("diag-audio"), audio_blocked)).child(audio).into_any_element(),
            row().child(text(t("diag-prompts"), Some(if whole { t("diag-prompts-off") } else { t("diag-whole-only") }))).child(prompts).into_any_element(),
            row().child(text(t("diag-time"), None)).child(self.ipad_menu("diag-time", pull, times, false, cx)).into_any_element(),
        ]);
        let info = self.diag.info;
        let always = group(vec![div()
            .flex()
            .flex_col()
            .child(
                row()
                    .id("diag-info")
                    .cursor_pointer()
                    .child(text(scope_title, None))
                    .child(div().flex_none().text_color(rgb(p.accent)).child(icon("ipad/info").size(px(20.))))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.diag.info = !this.diag.info;
                        cx.notify();
                    })),
            )
            // The last minutes: what goes in, always in sight; the ⓘ adds only the privacy note to it.
            .when(!whole, |d| d.child(div().pb(px(12.)).text_size(px(12.5)).line_height(gpui_kit::relative(1.45)).text_color(rgb(p.muted)).child(scope)))
            .when(info, |d| {
                d.child(div().pb(px(12.)).flex().flex_col().gap(px(6.)).text_size(px(12.5)).line_height(gpui_kit::relative(1.45)).text_color(rgb(p.muted)).when(whole, |d| d.child(scope)).child(t("diag-privacy")))
            })
            .into_any_element()]);
        let size = match self.diag.estimate {
            Some((for_options, bytes)) if for_options == o || !self.diag.estimating => ta!("diag-estimate", size = crate::storage::human(bytes)),
            _ => t("diag-estimating").to_string(),
        };
        let title = self.live.title().to_string();
        let head = div()
            .flex()
            .items_center()
            .gap(px(12.))
            .px(px(4.))
            .pb(px(12.))
            .child(div().flex_none().size(px(40.)).rounded(px(10.)).bg(rgb(if dark { 0xf2_f2_f2 } else { 0x11_11_11 })).text_color(rgb(if dark { 0x11_11_11 } else { 0xff_ff_ff })).flex().items_center().justify_center().child(icon("ipad/zip").size(px(22.))))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(div().text_size(px(16.)).font_weight(FontWeight::SEMIBOLD).text_color(rgb(p.text)).child(t("diag-title")))
                    .child(div().text_size(px(12.5)).text_color(rgb(p.muted)).overflow_hidden().text_ellipsis().whitespace_nowrap().child(if title.is_empty() { size } else { format!("{title} · {size}") })),
            );
        let result = self.diag.result.as_ref().map(|result| match result {
            Exported::Saved { path, .. } => {
                let shared = path.clone();
                group(vec![row()
                    .child(div().flex_none().size(px(28.)).rounded(px(7.)).bg(rgb(0x34_c7_59)).text_color(rgb(0xff_ff_ff)).flex().items_center().justify_center().child(icon("ipad/check").size(px(16.))))
                    .child(text(t("diag-ready"), None))
                    .child(div().id("diag-share-again").flex_none().text_size(px(15.)).text_color(rgb(p.accent)).cursor_pointer().active(|d| d.opacity(0.6)).child(t("ipad-share-again")).on_click(move |_, _, _| crate::platform::share_file(&shared)))
                    .into_any_element()])
                .into_any_element()
            }
            Exported::Failed(error) => div().px(px(4.)).text_size(px(12.5)).text_color(rgb(p.danger)).child(crate::ta!("could-not-export", error = format!("{error}"))).into_any_element(),
        });
        let busy = self.diag.busy;
        let go = div()
            .id("diag-go")
            .h(px(46.))
            .w_full()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(12.))
            .bg(rgb(p.accent))
            .text_color(rgb(0xff_ff_ff))
            .text_size(px(16.))
            .font_weight(FontWeight::SEMIBOLD)
            .child(if busy { t("exporting") } else { t("diag-export-dots") })
            .when(busy, |d| d.opacity(0.5))
            .when(!busy, |d| d.cursor_pointer().active(|d| d.opacity(0.7)).on_click(cx.listener(|this, _, _, cx| this.start_diag_export(cx))));
        let arrow_color = card_bg;
        let arrow = canvas(
            |_, _, _| (),
            move |bounds, (), window: &mut Window, _| {
                let (x, y) = (bounds.origin.x + px(arrow_x), bounds.origin.y);
                let mut pb = PathBuilder::fill();
                pb.move_to(point(x - px(13.), y + px(11.)));
                pb.line_to(point(x, y - px(1.)));
                pb.line_to(point(x + px(13.), y + px(11.)));
                pb.close();
                if let Ok(path) = pb.build() {
                    window.paint_path(path, Background::from(arrow_color));
                }
            },
        )
        .absolute()
        .top(px(-10.))
        .left_0()
        .w(px(width))
        .h(px(12.));
        let card = div()
            .id("diag-popover")
            .occlude()
            .absolute()
            .top(px(top))
            .right(px(right))
            .w(px(width))
            .rounded(px(16.))
            .bg(card_bg)
            .shadow(vec![
                BoxShadow { color: alpha(0, if dark { 0.6 } else { 0.3 }), offset: point(px(0.), px(24.)), blur_radius: px(60.), spread_radius: px(-12.), inset: false },
                BoxShadow { color: if dark { alpha(0xff_ff_ff, 0.1) } else { alpha(0, 0.08) }, offset: point(px(0.), px(0.)), blur_radius: px(0.), spread_radius: px(0.5), inset: false },
            ])
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(arrow)
            // As high as the window leaves it, scrolling inside, each part at its own height; the time's menu is drawn
            // above it all, so it is not cut off.
            .child(
                div()
                    .id("diag-popover-body")
                    .max_h(px(place.max_h))
                    .overflow_y_scroll()
                    .p(px(14.))
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .child(head.flex_none())
                    .child(choices.flex_none())
                    .child(always.flex_none())
                    .when_some(result, |d, result| d.child(div().flex_none().child(result)))
                    .child(div().flex_none().px(px(4.)).text_size(px(12.5)).font_weight(FontWeight::MEDIUM).text_color(rgb(p.text)).child(t("diag-check")))
                    .child(go.flex_none()),
            )
            .with_animation("diag-popover-in", gpui_kit::Animation::new(Duration::from_millis(200)).with_easing(|t: f32| 1. - (1. - t).powi(3)), |d, t| d.opacity(t));
        div()
            .id("diag-popover-veil")
            .occlude()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .on_click(cx.listener(|this, _, _, cx| {
                this.panel = Panel::Transcript;
                cx.notify();
            }))
            .child(card)
            .into_any_element()
    }
}

fn alpha(color: u32, a: f32) -> Hsla {
    let mut c: Hsla = rgb(color).into();
    c.a = a;
    c
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A bundle asked for (the whole meeting, with its sound), then the last 5 minutes chosen and the whole meeting
    /// again, or the sheet put away, or another meeting shown: no longer the sheet's to say or share.
    #[test]
    fn a_bundle_is_the_sheets_only_while_nothing_changed() {
        let mut d = DiagState::default();
        let round = d.round;
        assert!(d.still(round, true));
        assert!(!d.still(round, false), "the sheet put away");
        d.new_round();
        d.new_round();
        assert!(!d.still(round, true), "chosen otherwise and back");
        d.result = Some(Exported::Failed("disk full".into()));
        d.forget_result();
        assert!(d.result.is_none() && !d.still(round, true) && d.still(d.round, true), "another meeting");
    }

    /// The popover in the windows it was cut off in (#492): 1133 × 744 wide, 744 × 550, 320 × 744. It stays inside
    /// the window with room to spare, scrolls in what is left below its top, and points at the export button; wide,
    /// it is where it always was.
    #[test]
    fn the_popover_stays_inside_the_window() {
        let wide = pop_place(1133., 744., [24., 0., 20., 0.], 0., 92., 103.);
        assert_eq!(wide, PopPlace { width: POP_W, right: 63., arrow_x: 320., max_h: 744. - 92. - 20. - POP_GAP });
        for (w, h, top, button) in [(1133., 744., 92., 103.), (744., 550., 94., 34.), (320., 744., 94., 34.), (200., 300., 94., 34.)] {
            let p = pop_place(w, h, [24., 0., 20., 0.], 0., top, button);
            let left = w - p.right - p.width;
            assert!(left >= POP_GAP && p.right >= POP_GAP, "{w}×{h}: {p:?}");
            assert!(p.width <= POP_W && p.width <= w - 2. * POP_GAP);
            assert!(top + p.max_h <= h - 20. || p.max_h == POP_LEAST, "{w}×{h}: below the home indicator");
            assert!((24. ..=(p.width - 24.).max(24.)).contains(&p.arrow_x), "{w}×{h}: the arrow on the card");
        }
        let narrow = pop_place(320., 744., [24., 0., 20., 0.], 0., 94., 34.);
        // Under the button would be 296 - 22 = 274, but the arrow keeps 24 from the card's rounded right corner.
        assert_eq!((narrow.width, narrow.right, narrow.arrow_x), (296., 12., 272.), "the arrow as near the button as the corner lets it");
        let typing = pop_place(1133., 744., [24., 0., 20., 0.], 300., 92., 103.);
        assert_eq!(typing.max_h, 744. - 92. - 300. - POP_GAP, "clear of the keyboard");
    }
}
