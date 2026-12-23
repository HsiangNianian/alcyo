//! A new meeting from a recording (round 8, feature 3), as the design demo in promo/mockup/round8 shows it: the
//! recordings chosen, a form for who is in them, the languages and what to do with the board, then the import:
//! a progress card on the board and lines filling the transcript, or a fast replay drawing the board as it goes,
//! which ends as the meeting's normal replay. The hearing itself is in import_audio.rs.

use crate::import_audio::{self as imp, Mode, Pace, Running, Said as Heard};
use super::ipad_dialogs::{well, Look};
use super::people_ui::{avatar, now_ms_ui};
use super::*;
use alcyo_agent::people as folk;
use alcyo_audio::Sentence;
use alcyo_models::voice::Pack;
use gpui_kit::{AnyElement, BoxShadow, ElementId, FontWeight};
use std::collections::VecDeque;

fn alpha(color: u32, a: f32) -> Hsla {
    let mut c: Hsla = rgb(color).into();
    c.a = a;
    c
}

fn name_id(prefix: &str, part: impl std::fmt::Display) -> ElementId {
    ElementId::Name(format!("{prefix}-{part}").into())
}

/// The tint behind a chosen chip or card, as the demo's `--seltint`.
fn seltint() -> Hsla {
    if theme::is_dark() { rgb(0x1b_23_42).into() } else { alpha(pal().accent, 0.08) }
}

/// The orange of a stretch that failed, as the demo's: brighter on the iPad, lighter on a dark ground.
/// The stretches of an imported recording that could not be heard, still to be tried again or skipped: their
/// line in the transcript, and from and to in seconds.
pub(super) fn missing_in(lines: &[serde_json::Value]) -> Vec<(usize, f64, f64)> {
    lines
        .iter()
        .enumerate()
        .filter(|(_, l)| !l["skipped"].as_bool().unwrap_or(false) && !l["retrying"].as_bool().unwrap_or(false))
        .filter_map(|(i, l)| Some((i, l["missing"][0].as_f64()?, l["missing"][1].as_f64()?)))
        .collect()
}

/// About how long a voice pack takes to download, in seconds rounded to five, for saying so before an import.
fn pack_seconds(pack: Pack) -> u64 {
    const BYTES_PER_SECOND: f64 = 8_000_000.0;
    (((pack.size() as f64 / BYTES_PER_SECOND) / 5.0).round() as u64 * 5).max(5)
}

/// A count of tokens as people read it ("30K", "1.2M"); none below a thousand, too few to mention.
pub(super) fn token_count(tokens: f64) -> Option<String> {
    if tokens < 1_000.0 {
        None
    } else if tokens < 1_000_000.0 {
        Some(format!("{:.0}K", tokens / 1_000.0))
    } else {
        Some(format!("{:.1}M", tokens / 1_000_000.0))
    }
}

/// The first of them.
pub(super) fn first_missing(lines: &[serde_json::Value]) -> Option<(usize, f64, f64)> {
    missing_in(lines).into_iter().next()
}

pub(super) fn orange() -> u32 {
    if theme::is_dark() {
        0xf0_a0_40
    } else if crate::platform::ipad_layout() {
        0xc4_6a_00
    } else {
        0x9a_4d_00
    }
}

/// The red of a warning that stops something, lighter on a dark ground.
fn red() -> u32 {
    if theme::is_dark() { 0xff_5a_4f } else { pal().danger }
}

/// The demo's radio: a ring, or a thick ring of the accent round a dot of the ground when chosen.
fn dot_radio(on: bool, size: f32) -> gpui_kit::Div {
    let p = pal();
    div().flex_none().size(px(size)).rounded_full().map(|d| {
        if on {
            d.border(px(size * 0.32)).border_color(rgb(p.accent)).bg(rgb(p.surface))
        } else {
            d.border(px(1.5)).border_color(rgb(if theme::is_dark() { 0x5a_5a_5e } else { 0xc7_c7_cc }))
        }
    })
}

/// The desktop's radio: a 16 pt ring, a dot in it when chosen.
fn desk_radio(on: bool) -> gpui_kit::Div {
    let p = pal();
    div()
        .flex_none()
        .size(px(16.))
        .rounded_full()
        .border(px(1.5))
        .border_color(rgb(if on { p.text } else if theme::is_dark() { 0x6a_6a_6a } else { 0x9a_9a_9a }))
        .flex()
        .items_center()
        .justify_center()
        .when(on, |d| d.child(div().size(px(7.)).rounded_full().bg(rgb(p.text))))
}

/// A rounded box tinted orange, or red, for what to know before going on (the demo's `.warnline`).
fn warn_box(red_tint: bool) -> gpui_kit::Div {
    let p = pal();
    let tint = if red_tint { alpha(red(), 0.1) } else { alpha(orange(), 0.11) };
    div().flex().items_start().gap(px(10.)).px(px(14.)).py(px(11.)).rounded(px(14.)).bg(tint).text_color(rgb(p.text)).text_size(px(13.)).line_height(gpui_kit::relative(1.5))
}

/// The desktop's warning note: square corners, a pale orange.
fn desk_warn() -> gpui_kit::Div {
    let p = pal();
    let dark = theme::is_dark();
    div()
        .flex()
        .items_start()
        .gap(px(10.))
        .px(px(12.))
        .py(px(10.))
        .rounded(px(3.))
        .border_1()
        .border_color(if dark { alpha(0xf0_a0_40, 0.35) } else { rgb(0xf0_d9_b0).into() })
        .bg(if dark { alpha(0xf0_a0_40, 0.1) } else { rgb(0xfd_f6_ea).into() })
        .text_size(px(12.5))
        .line_height(gpui_kit::relative(1.5))
        .text_color(rgb(p.muted))
}

/// A ring that shows how far, its arc turning while the work goes on.
pub(super) fn spin_ring(share: f32, size: f32, width: f32, turning: bool) -> impl IntoElement {
    let (track, accent) = (alpha(0x7f_7f_7f, 0.22), pal().accent);
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let center = bounds.center();
            let r = f32::from(bounds.size.width.min(bounds.size.height)) / 2.0 - width / 2.0;
            let arc = |from: f32, to: f32| {
                let mut pb = PathBuilder::stroke(px(width));
                let steps = ((to - from).abs() * 40.0).ceil().max(2.0) as usize;
                for i in 0..=steps {
                    let a = from + (to - from) * i as f32 / steps as f32;
                    let p = center + point(px(r * a.cos()), px(r * a.sin()));
                    if i == 0 { pb.move_to(p) } else { pb.line_to(p) }
                }
                pb.build().ok()
            };
            if let Some(path) = arc(0.0, std::f32::consts::TAU) {
                window.paint_path(path, Background::from(track));
            }
            // Turning, the arc goes round once in 1.2 s; it is never shorter than a quarter, so it is seen to move.
            let turn = if turning { (now_ms_ui() % 1200) as f32 / 1200.0 * std::f32::consts::TAU } else { 0.0 };
            let share = if turning { share.clamp(0.25, 0.9) } else { share.clamp(0.0, 1.0) };
            let top = -std::f32::consts::FRAC_PI_2 + turn;
            if share > 0.0 {
                if let Some(path) = arc(top, top + std::f32::consts::TAU * share) {
                    window.paint_path(path, Background::from(rgb(accent)));
                }
            }
            if turning {
                window.request_animation_frame();
            }
        },
    )
    .flex_none()
    .size(px(size))
}

/// How long the ways to import take, for the recordings chosen.
pub(super) struct Estimates {
    /// Seconds of recording.
    pub(super) total: f64,
    /// The speed an importing replay can expect.
    pub(super) speed: f64,
    pub(super) hearing: f64,
}

impl Estimates {
    pub(super) fn minutes(&self, mode: Mode) -> u64 {
        ((imp::estimate(self.total, mode, self.speed, self.hearing) / 60.0).ceil() as u64).max(1)
    }
}

/// A recording chosen to import.
#[derive(Clone, Debug)]
pub(super) struct Recording {
    pub(super) path: PathBuf,
    pub(super) name: String,
    pub(super) seconds: f64,
    pub(super) bytes: u64,
    pub(super) on: bool,
}

/// The languages a recording may be in, with the voice pack that hears each.
/// Korean has no voice pack yet.
pub(super) const LANGUAGES: [(&str, &str, Option<Pack>); 4] = [("zh", "中文", Some(Pack::Zh)), ("en", "English", Some(Pack::En)), ("ja", "日本語", Some(Pack::Ja)), ("ko", "한국어", None)];

/// Whether Apple's recognizer hears an import: only where its helper is (`helper`: a Mac package's, the iPad's),
/// when chosen in Settings or when no voice pack hears. A `systemSpeech` setting carried to Linux or Windows, where
/// there is none, hears nothing and is not said to.
pub(super) fn apple_hears(helper: bool, system_speech: bool, packs_hear: bool) -> bool {
    helper && (system_speech || !packs_hear)
}

/// Whether anything here can hear a recording: Apple's recognizer where it is, or a voice pack.
pub(super) fn something_hears(helper: bool, packs_hear: bool) -> bool {
    helper || packs_hear
}

/// The pack to offer when nothing hears, and its language's name: Chinese's when Chinese is ticked (it hears the
/// English mixed in too) or when nothing ticked has a pack, else the first ticked language's.
pub(super) fn pack_to_offer(languages: &[&str]) -> (&'static str, Pack) {
    let chinese = ("中文", Pack::Zh);
    if languages.contains(&"zh") {
        return chinese;
    }
    LANGUAGES.iter().filter(|(id, ..)| languages.contains(id)).find_map(|(_, label, pack)| pack.map(|pack| (*label, pack))).unwrap_or(chinese)
}

/// How the audio crate says a recording it cannot read (crates/audio/src/file.rs): its format not recognised, no sound
/// track, no sample rate, or a kind of sound it has no decoder for. The import keeps that error as the whole message
/// (`{e:#}`): the phrase alone, or the phrase and its cause after ": ". Anything else (a file not opened, a break while
/// reading, a model, a stop, a part missing, other words that only begin alike) is not this and is said as it was.
const UNREADABLE_RECORDING: [&str; 4] = ["reading the recording's format", "no sound in the file", "the file does not say its sample rate", "this kind of sound cannot be read"];

/// Whether an import failed because its recording could not be read at all, from the error as kept.
pub(super) fn unreadable_recording(error: &str) -> bool {
    let error = error.trim();
    UNREADABLE_RECORDING.iter().any(|known| error.strip_prefix(known).is_some_and(|rest| rest.is_empty() || rest.starts_with(": ")))
}

/// An import's error as it is shown, in the interface's language as it is now: a recording that could not be read says
/// what to do; any other is shown as kept. Only shown, never written to the meeting.
pub(super) fn import_error_shown(error: &str) -> String {
    if unreadable_recording(error) {
        crate::i18n::t("import-recording-unreadable").to_string()
    } else {
        error.to_string()
    }
}

/// Whether an import, as saved (`state`), came in: done, or heard with its board still to draw. Failed or stopped, it
/// did not, and is never shown as imported.
pub(super) fn came_in(state: &serde_json::Value) -> bool {
    matches!(state.as_str(), Some("done" | "later"))
}

/// The form before an import.
pub(super) struct Form {
    pub(super) files: Vec<Recording>,
    pub(super) ticked: Vec<String>,
    pub(super) exact: bool,
    pub(super) others: usize,
    pub(super) languages: Vec<&'static str>,
    pub(super) mode: Mode,
    /// Several recordings as one meeting, one after another.
    pub(super) join: bool,
}

/// A sentence heard, or a line kept from before, waiting for the replay to reach it.
pub(super) enum Item {
    Heard(Sentence),
    /// A line already in the meeting, by its place, at this many seconds in, to be drawn.
    Kept(usize, f64),
    /// A stretch that could not be heard, from and to, in seconds.
    Gap(f64, f64),
    /// Where the next of several recordings joined into one meeting begins: its number, name, and seconds in.
    Part(usize, String, f64),
}

impl Item {
    fn start(&self) -> f64 {
        match self {
            Self::Heard(s) => s.start,
            Self::Kept(_, at) => *at,
            Self::Gap(at, _) => *at,
            Self::Part(_, _, at) => *at,
        }
    }
}

/// Where something heard at `start` seconds goes among what waits: after everything that begins no later, so a
/// recording's marker stays before the first line heard in it.
fn place(pending: &VecDeque<Item>, start: f64) -> usize {
    pending.iter().rposition(|i| i.start() <= start).map_or(0, |k| k + 1)
}

/// Whether the first thing waiting may go into the transcript now that the replay, or the hearing, is at `until`.
/// A recording's marker, or a missing stretch, waits for a line heard after it: a sentence is told apart a while
/// after it is said, and one that began before the marker must not come in under it.
fn ready(pending: &VecDeque<Item>, until: f64, heard_all: bool) -> bool {
    let Some(front) = pending.front() else { return false };
    if front.start() > until {
        return false;
    }
    match front {
        Item::Part(..) | Item::Gap(..) => heard_all || pending.iter().skip(1).any(|i| matches!(i, Item::Heard(_) | Item::Kept(..))),
        _ => true,
    }
}

/// Keep an importing replay's sound with its playhead, which goes at `speed` (0 while it waits).
fn follow_sound(job: &mut Job, speed: f64) {
    let Some(sound) = &mut job.sound else { return };
    match imp::follow(sound.at(), job.playhead, speed) {
        imp::Follow::Pause { from } => {
            if sound.playing() {
                sound.pause();
            }
            if let Some(at) = from {
                sound.seek(at);
            }
        }
        imp::Follow::Play { speed, from } => {
            if let Some(at) = from {
                sound.seek(at);
            }
            sound.set_speed(speed);
            if !sound.playing() && job.playhead < sound.seconds() {
                sound.play();
            }
        }
    }
}

/// One meeting being imported.
pub(super) struct Job {
    pub(super) meeting: String,
    pub(super) title: String,
    pub(super) file: String,
    pub(super) mode: Mode,
    /// When its sound starts, in ms since the epoch: its own timeline.
    pub(super) t0: u64,
    pub(super) seconds: f64,
    /// Heard so far, in seconds.
    pub(super) heard: f64,
    pub(super) heard_all: bool,
    pub(super) running: Option<Running>,
    pub(super) pending: VecDeque<Item>,
    /// None before the final board pass, Some(false) while it runs, Some(true) after its update.
    final_pass: Option<bool>,
    /// The session's meeting stamp the final pass was asked under, which its end names (`Update::WrappedUp`). The
    /// stamp moves on whenever the board is opened again, as on another page, so the end is matched to this job by
    /// it rather than by the stamp now.
    final_for: Option<u64>,
    /// Where the importing replay is, in seconds.
    pub(super) playhead: f64,
    pub(super) playing: bool,
    pub(super) pace: Pace,
    /// How fast the replay really goes, measured.
    pub(super) meter: imp::Meter,
    /// The speed it was expected to keep when it began, which the labels say until there is a measure.
    pub(super) expected: f64,
    pub(super) lines: usize,
    pub(super) error: Option<String>,
    pub(super) missing: Vec<(f64, f64)>,
    /// Slots of the diarization model, by name, for this recording.
    slots: HashMap<usize, String>,
    started: Instant,
    last_tick: Instant,
    /// The recordings, for trying a stretch again.
    pub(super) parts: Vec<(PathBuf, f64)>,
    /// Whose turn it is to run: jobs wait for the one before.
    pub(super) queued: bool,
    /// What it is doing before the first second is heard: reading the recording, or loading the models.
    pub(super) phase: Option<imp::Phase>,
    /// The language heard, as the card names it.
    pub(super) language: String,
    speech: crate::pipeline::Speech,
    /// The recording played with the importing replay, sped up to its speed with voices at their own pitch.
    sound: Option<alcyo_audio::play::Player>,
}

#[derive(Default)]
pub(super) struct ImportUi {
    pub(super) form: Option<Form>,
    /// The replay an import ends in opens paused on the whole board, once its sound is read.
    pub(super) open_paused: bool,
    pub(super) jobs: Vec<Job>,
    /// A finished import said over the meetings page.
    pub(super) toast: Option<Finished>,
    /// A drawn import that finished, said over its board for a while: the meeting, and what it came to.
    pub(super) finished: Option<(String, String, Instant)>,
    /// Meetings whose offer to draw the board was put off, until they are opened again.
    pub(super) later: Vec<String>,
    /// A recording in the form being played, by its place in the form.
    pub(super) preview: Option<(usize, alcyo_audio::play::Player)>,
}

impl ImportUi {
    /// Silence the importing replays' sound, or let it be heard, as the replay bar's switch says.
    pub(super) fn set_muted(&mut self, muted: bool) {
        for sound in self.jobs.iter_mut().filter_map(|j| j.sound.as_mut()) {
            sound.set_muted(muted);
        }
    }
}

impl Job {
    pub(super) fn percent(&self) -> u32 {
        let done = if self.mode == Mode::DrawWhileImporting { self.playhead.min(self.heard) } else { self.heard };
        ((done / self.seconds.max(1.0)) * 100.0).clamp(0.0, 100.0) as u32
    }

    fn rate(&self) -> f64 {
        let secs = self.started.elapsed().as_secs_f64().max(0.5);
        self.heard / secs
    }

    /// The replay's speed as the labels say it: measured once it can be, expected until then.
    pub(super) fn shown_speed(&self) -> f64 {
        self.meter.speed().unwrap_or(self.expected)
    }

    /// Seconds left, about.
    pub(super) fn left(&self) -> f64 {
        let hear_left = if self.heard_all { 0.0 } else { (self.seconds - self.heard) / self.rate().max(0.5) };
        if self.mode == Mode::DrawWhileImporting {
            hear_left.max((self.seconds - self.playhead) / self.shown_speed().max(0.5))
        } else {
            hear_left
        }
    }

    /// Times real time the recording is heard at, once there is enough to tell.
    pub(super) fn hearing_rate(&self) -> Option<f64> {
        (self.started.elapsed().as_secs_f64() > 1.5 && self.heard > 0.0).then(|| self.rate())
    }

    pub(super) fn done(&self) -> bool {
        self.heard_all && self.pending.is_empty()
    }

    /// What it is doing before anything is heard: reading the recording and how far, loading the models, or
    /// starting (waiting its turn, or the thread not yet begun).
    pub(super) fn phase_said(&self) -> String {
        match self.phase {
            Some(imp::Phase::Reading(share)) => ta!("imp-reading-file", pct = (share * 100.0).floor() as u32),
            Some(imp::Phase::Loading) => t("imp-loading-models").to_string(),
            None => t("imp-starting").to_string(),
        }
    }
}

/// Where a job's final board pass stands once the pass asked under `stamp` ended, with the session's stamp `now`:
/// done, unless the board was opened again meanwhile while it is still on screen, which threw the pass's board away,
/// and the pass is asked for again.
fn final_pass_after(stamp: u64, now: u64, on_screen: bool) -> Option<bool> {
    if stamp != now && on_screen { None } else { Some(true) }
}

fn mb_of(bytes: u64) -> String {
    format!("{:.0} MB", (bytes as f64 / 1_000_000.0).max(1.0))
}

impl Workbench {
    /// Choose recordings to import: audio only, several at once.
    pub(super) fn pick_recordings(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let answer = cx.prompt_for_paths(gpui_kit::PathPromptOptions { files: true, directories: false, multiple: true, prompt: None });
        cx.spawn(async move |this, cx| {
            let answer = answer.await;
            let _ = this.update(cx, |this, cx| match answer {
                // Brought into the app at once: the picker's copies are the system's to take back.
                Ok(Ok(Some(paths))) => {
                    let paths = this.take_in(&paths);
                    if !paths.is_empty() {
                        this.import_recordings(&paths, cx);
                    }
                }
                Ok(Err(e)) => {
                    this.notice = Some(format!("{e:#}"));
                    cx.notify();
                }
                _ => {}
            });
        })
        .detach();
    }

    /// Recordings to import, from the picker or dropped on the window: the form for them.
    pub(super) fn import_recordings(&mut self, paths: &[PathBuf], cx: &mut Context<Self>) {
        let mut files: Vec<Recording> = self.imports.form.take().map(|f| f.files).unwrap_or_default();
        for path in paths.iter().filter(|p| !alcyo_audio::file::is_audio(p)) {
            crate::incoming::release(path);
        }
        for path in paths.iter().filter(|p| alcyo_audio::file::is_audio(p)) {
            if files.iter().any(|f| &f.path == path) {
                continue;
            }
            let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            let seconds = alcyo_audio::file::duration(path).unwrap_or(0.0);
            let bytes = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
            files.push(Recording { path: path.clone(), name, seconds, bytes, on: true });
        }
        if files.is_empty() {
            self.notice = Some(t("imp-audio-only").to_string());
            cx.notify();
            return;
        }
        let language = self.form.saved.speech_language.clone();
        let mut languages: Vec<&'static str> = match language.as_str() {
            l if l.starts_with("zh") => vec!["zh", "en"],
            l if l.starts_with("ja") => vec!["ja"],
            l if l.starts_with("en") => vec!["en"],
            _ => vec!["zh", "en"],
        };
        languages.retain(|l| LANGUAGES.iter().any(|(id, ..)| id == l));
        let mode = if self.needs_model { Mode::DrawLater } else { Mode::DrawWhileImporting };
        self.imports.form = Some(Form { files, ticked: vec![], exact: false, others: 1, languages, mode, join: false });
        // The form lies over the meetings page, not over a page of its own or Settings.
        self.panel = if matches!(self.panel, Panel::Import | Panel::Settings) { Panel::Library } else { self.panel };
        cx.notify();
    }

    fn hearing_speed(&self) -> f64 {
        if self.uses_apple() { imp::APPLE_SPEED } else { imp::PACK_SPEED }
    }

    /// Apple's recognizer hears the import: only where it is (a Mac package's helper, the iPad).
    fn uses_apple(&self) -> bool {
        apple_hears(self.speech_helper.is_some(), self.form.saved.system_speech, self.packs.hears())
    }

    /// Something here can hear a recording: a voice pack, or Apple's recognizer where it is.
    fn can_hear(&self) -> bool {
        something_hears(self.speech_helper.is_some(), self.packs.hears())
    }

    /// Nothing here hears a recording: the pack to get, for the languages ticked, downloaded from the form, which
    /// stays as it is with its recordings until the pack is here; while it comes, how far it has got.
    fn no_hearing_note(&self, languages: &[&'static str], cx: &Context<Self>) -> Option<gpui_kit::Div> {
        if self.can_hear() {
            return None;
        }
        let p = pal();
        let (language, pack) = pack_to_offer(languages);
        let coming = self.packs.state(pack).under_way();
        let said = if coming { ta!("vp-wait-note", percent = self.packs.percent()) } else { ta!("vp-needs-pack", language = language.to_string(), size = super::voice_packs::mb(pack.size())) };
        Some(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(div().font_weight(FontWeight::MEDIUM).child(t("vp-none-yet")))
                .child(said)
                .when(!coming, |d| {
                    d.child(div().id("imp-get-pack").font_weight(FontWeight::MEDIUM).text_color(rgb(p.accent)).cursor_pointer().child(ta!("vp-download-size", size = super::voice_packs::mb(pack.size()))).on_click(cx.listener(move |this, _, _, cx| this.packs_download(&[pack], cx))))
                }),
        )
    }

    /// Seconds the board model takes for a line, about: a remote model is quicker than one on this device.
    fn line_seconds(&self) -> f64 {
        if self.form.saved.enabled { imp::REMOTE_LINE_SECONDS } else { imp::LOCAL_LINE_SECONDS }
    }

    /// The speed an importing replay at `chosen` can expect, held to the hearing and the model: what the form,
    /// its summary, the hint and the title say.
    pub(super) fn expected_import_speed(&self, chosen: f64, heard_all: bool) -> f64 {
        imp::expected_speed(chosen, if heard_all { f64::INFINITY } else { self.hearing_speed() }, self.line_seconds())
    }

    /// Whether a language's voice pack is here, and the size of the one to download if not (`None` when there is
    /// no pack for it at all).
    fn language_pack(&self, id: &str, pack: Option<Pack>) -> (bool, Option<String>) {
        if self.uses_apple() {
            return (true, None);
        }
        match pack {
            Some(pack) => {
                let here = self.packs.usable(pack) || (id == "en" && self.packs.usable(Pack::Zh));
                (here, (!here).then(|| super::voice_packs::mb(pack.size())))
            }
            None => (false, None),
        }
    }

    /// What a language's chip says beside it while its pack is not here: its size, or, when it is already
    /// coming, how far the one download every place shares has got.
    fn language_pack_said(&self, pack: Option<Pack>, size: Option<String>) -> Option<String> {
        use super::voice_packs::PackState;
        Some(match pack.map(|pack| self.packs.state(pack)) {
            Some(PackState::Downloading { here, total }) => format!("{} %", (here as f64 * 100.0 / total.max(1) as f64).floor() as u32),
            Some(PackState::Waiting { after }) => super::voice_packs::waiting_said(after),
            Some(PackState::Paused { .. }) => t("vp-paused").to_string(),
            Some(PackState::Failed { .. }) => t("vp-stopped-short").to_string(),
            _ => return size,
        })
    }

    fn form_toggle_language(&mut self, id: &'static str, pack: Option<Pack>, cx: &mut Context<Self>) {
        let (here, _) = self.language_pack(id, pack);
        if let Some(f) = self.imports.form.as_mut() {
            if let Some(i) = f.languages.iter().position(|l| *l == id) {
                f.languages.remove(i);
            } else {
                f.languages.push(id);
            }
        }
        if let (false, Some(pack)) = (here, pack) {
            self.packs_download(&[pack], cx);
        }
        cx.notify();
    }

    /// Play a recording chosen to import, from its start; a second tap stops it.
    fn preview_recording(&mut self, i: usize, cx: &mut Context<Self>) {
        if self.imports.preview.as_ref().is_some_and(|(at, _)| *at == i) {
            self.imports.preview = None;
            cx.notify();
            return;
        }
        self.imports.preview = None;
        let Some(path) = self.imports.form.as_ref().and_then(|f| f.files.get(i)).map(|f| f.path.clone()) else { return };
        let decoding = cx.background_executor().spawn(async move { alcyo_audio::file::decode(&path).map(|d| d.samples) });
        cx.spawn(async move |this, cx| {
            let Ok(samples) = decoding.await else { return };
            let _ = this.update(cx, |this, cx| {
                if this.imports.form.is_none() {
                    return;
                }
                let mut player = alcyo_audio::play::Player::new(samples);
                player.play();
                this.imports.preview = Some((i, player));
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn close_import_form(&mut self, cx: &mut Context<Self>) {
        // Recordings brought in for the form go with it.
        for file in self.imports.form.take().map(|f| f.files).unwrap_or_default() {
            crate::incoming::release(&file.path);
        }
        self.imports.preview = None;
        cx.notify();
    }

    pub(super) fn open_model_settings(&mut self, cx: &mut Context<Self>) {
        self.close_import_form(cx);
        self.settings_tab = SettingsTab::Model;
        if self.panel != Panel::Settings {
            self.toggle_panel(Panel::Settings, cx);
        }
        cx.notify();
    }

    /// What the form's footer says: the meeting, how long, and what happens to the board, with how long that takes.
    fn form_summary(&self, form: &Form, est: &Estimates) -> Vec<(String, bool)> {
        let chosen: Vec<&Recording> = form.files.iter().filter(|f| f.on).collect();
        let several = chosen.len() > 1;
        let title = if several && !form.join { ta!("imp-n-recordings", n = chosen.len()) } else { chosen.first().map(|f| imp::title_of(&f.name)).unwrap_or_default() };
        let how = match form.mode {
            Mode::DrawWhileImporting => ta!("imp-sum-draw", speed = imp::speed_label(est.speed), min = est.minutes(Mode::DrawWhileImporting)),
            Mode::DrawLater => ta!("imp-sum-later", min = est.minutes(Mode::DrawLater)),
            Mode::TranscriptOnly => ta!("imp-sum-only", min = est.minutes(Mode::TranscriptOnly)),
        };
        vec![(title, true), (format!(" · {} · {how}", imp::clock(est.total)), false)]
    }

    fn form_estimates(&self, form: &Form) -> Estimates {
        let total: f64 = form.files.iter().filter(|f| f.on).map(|f| f.seconds).sum();
        let speed = self.expected_import_speed(imp::DEFAULT_SPEED, false);
        Estimates { total, speed, hearing: self.hearing_speed() }
    }

    /// The import form: recordings, who is in them, languages, and the board. A sheet on the iPad, a dialog on the
    /// desktop; either way its footer stays put and the rest scrolls.
    pub(super) fn import_form(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        // Without a board model only the transcript can be imported now.
        let no_model = self.needs_model;
        if let Some(form) = self.imports.form.as_mut().filter(|f| no_model && f.mode != Mode::TranscriptOnly) {
            form.mode = Mode::TranscriptOnly;
        }
        self.imports.form.as_ref()?;
        Some(if crate::platform::ipad_layout() { self.import_form_ipad(cx) } else { self.import_form_desk(cx) })
    }

    fn import_form_ipad(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let form = self.imports.form.as_ref().expect("a form");
        let p = pal();
        let dark = theme::is_dark();
        let no_model = self.needs_model;
        let est = self.form_estimates(form);
        let chosen = form.files.iter().filter(|f| f.on).count();
        let playing = self.imports.preview.as_ref().map(|(i, _)| *i);
        let rows: Vec<AnyElement> = form
            .files
            .iter()
            .enumerate()
            .map(|(i, f)| {
                let on = f.on;
                div()
                    .id(name_id("imp-file", i))
                    .min_h(px(58.))
                    .flex()
                    .items_center()
                    .gap(px(14.))
                    .pl(px(16.))
                    .pr(px(8.))
                    .py(px(11.))
                    .cursor_pointer()
                    .child(super::sheet::radio(on, 22.))
                    .child(div().flex_none().size(px(36.)).rounded(px(10.)).flex().items_center().justify_center().bg(alpha(p.accent, 0.13)).text_color(rgb(p.accent)).when(!on, |d| d.opacity(0.4)).child(icon("ipad/audio").size(px(18.))))
                    .child(div().flex_1().min_w_0().flex().flex_col().when(!on, |d| d.opacity(0.4)).child(div().text_size(px(15.)).truncate().child(f.name.clone())).child(div().font_family(theme::MONO).text_size(px(12.5)).text_color(rgb(p.faint)).child(format!("{} · {}", imp::clock(f.seconds), mb_of(f.bytes)))))
                    .child(
                        div()
                            .id(name_id("imp-play", i))
                            .flex_none()
                            .size(px(36.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_full()
                            .text_color(rgb(if playing == Some(i) { p.accent } else { p.faint }))
                            .child(icon(if playing == Some(i) { "pause" } else { "ipad/play" }).size(px(14.)))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.preview_recording(i, cx);
                            })),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(f) = this.imports.form.as_mut().and_then(|form| form.files.get_mut(i)) {
                            f.on = !f.on;
                        }
                        cx.notify();
                    }))
                    .into_any_element()
            })
            .chain(std::iter::once(
                div()
                    .id("imp-add-files")
                    .min_h(px(44.))
                    .flex()
                    .items_center()
                    .gap(px(14.))
                    .px(px(16.))
                    .py(px(6.))
                    .text_color(rgb(p.accent))
                    .cursor_pointer()
                    .child(div().w(px(22.)))
                    .child(div().w(px(36.)).flex().justify_center().child(icon("plus").size(px(16.))))
                    .child(div().text_size(px(15.)).child(t("imp-add-recordings")))
                    .on_click(cx.listener(|this, _, window, cx| this.pick_recordings(window, cx)))
                    .into_any_element(),
            ))
            .collect();
        let rows = div().flex().flex_col().rounded(px(16.)).bg(well()).overflow_hidden().children(rows.into_iter().enumerate().map(|(i, row)| div().relative().when(i > 0, |d| d.child(div().absolute().top_0().left(px(66.)).right(px(16.)).h(px(0.5)).bg(rgb(p.line)))).child(row)));
        // The segmented control the demo uses for a choice of two.
        let seg = |id: ElementId, text: String, on: bool, act: fn(&mut Form)| {
            div()
                .id(id)
                .h(px(34.))
                .px(px(13.))
                .flex()
                .items_center()
                .rounded(px(9.))
                .text_size(px(14.))
                .whitespace_nowrap()
                .cursor_pointer()
                .when(on, |d| d.bg(rgb(if dark { 0x4a_4a_4e } else { 0xff_ff_ff })).font_weight(FontWeight::MEDIUM).shadow(vec![BoxShadow { color: alpha(0, 0.12), offset: point(px(0.), px(1.)), blur_radius: px(3.), spread_radius: px(0.), inset: false }]))
                .child(text)
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(f) = this.imports.form.as_mut() {
                        act(f);
                    }
                    cx.notify();
                }))
        };
        let segs = |a, b| div().flex_none().flex().p(px(3.)).gap(px(2.)).rounded(px(12.)).bg(well()).child(a).child(b);
        let join_row = (chosen > 1).then(|| {
            div()
                .flex()
                .items_center()
                .gap(px(12.))
                .pt(px(10.))
                .px(px(4.))
                .child(div().flex_1().text_size(px(15.)).child(ta!("imp-n-become", n = chosen)))
                .child(segs(seg("imp-separate".into(), ta!("imp-n-meetings", n = chosen), !form.join, |f| f.join = false), seg("imp-join".into(), t("imp-join-one").to_string(), form.join, |f| f.join = true)))
        });
        let chips = self.people.all.people.iter().map(|person| {
            let on = form.ticked.contains(&person.id);
            let id = person.id.clone();
            div()
                .id(name_id("imp-who", &person.id))
                .h(px(38.))
                .pl(px(4.))
                .pr(px(12.))
                .flex()
                .items_center()
                .gap(px(6.))
                .rounded_full()
                .when(on, |d| d.bg(seltint()).border(px(1.5)).border_color(rgb(p.accent)))
                .when(!on, |d| d.bg(well()).border(px(1.5)).border_color(gpui_kit::transparent_black()))
                .cursor_pointer()
                .child(avatar(&person.name, 28.))
                .child(div().text_size(px(14.)).child(person.name.clone()))
                .when(on, |d| d.child(div().text_color(rgb(p.accent)).child(icon("ipad/check").size(px(12.)))))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(f) = this.imports.form.as_mut() {
                        if let Some(i) = f.ticked.iter().position(|x| *x == id) {
                            f.ticked.remove(i);
                        } else {
                            f.ticked.push(id.clone());
                        }
                    }
                    cx.notify();
                }))
        });
        let (exact, others) = (form.exact, form.others);
        let stepper = div()
            .flex_none()
            .flex()
            .items_center()
            .h(px(40.))
            .rounded(px(12.))
            .bg(well())
            .child(div().id("imp-less").w(px(44.)).h_full().flex().items_center().justify_center().cursor_pointer().when(others == 0, |d| d.opacity(0.3)).child(icon("minus").size(px(14.))).on_click(cx.listener(|this, _, _, cx| {
                if let Some(f) = this.imports.form.as_mut() {
                    f.others = f.others.saturating_sub(1);
                }
                cx.notify();
            })))
            .child(div().w(px(30.)).text_center().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).child(others.to_string()))
            .child(div().id("imp-more").w(px(44.)).h_full().flex().items_center().justify_center().cursor_pointer().when(others >= 8, |d| d.opacity(0.3)).child(icon("plus").size(px(14.))).on_click(cx.listener(|this, _, _, cx| {
                if let Some(f) = this.imports.form.as_mut() {
                    f.others = (f.others + 1).min(8);
                }
                cx.notify();
            })));
        // On a narrow screen Auto | Exactly and the stepper go under the words rather than past the sheet's edge.
        let others_row = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(10.))
            .pt(px(12.))
            .child(div().flex_1().min_w(px(120.)).text_size(px(15.)).child(t("ppl-others-not-saved")))
            .child(segs(seg("imp-auto".into(), t("ppl-auto").to_string(), !exact, |f| f.exact = false), seg("imp-exact".into(), t("ppl-exactly").to_string(), exact, |f| f.exact = true)))
            .when(exact, |d| d.child(stepper));
        let langs: Vec<AnyElement> = LANGUAGES
            .iter()
            .map(|(id, label, pack)| {
                let on = form.languages.contains(id);
                let (here, size) = self.language_pack(id, *pack);
                let size = self.language_pack_said(*pack, size);
                let (id_s, pack) = (*id, *pack);
                div()
                    .id(name_id("imp-lang", id))
                    .h(px(38.))
                    .px(px(14.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .rounded_full()
                    .border(px(1.5))
                    .border_color(if on { rgb(p.accent).into() } else { gpui_kit::transparent_black() })
                    .bg(if on { seltint() } else { well() })
                    .cursor_pointer()
                    .when(on, |d| d.child(icon("ipad/check").size(px(12.))))
                    .child(div().text_size(px(14.5)).child(label.to_string()))
                    .when(!here, |d| d.child(div().text_color(rgb(p.accent)).child(icon("ipad/down").size(px(13.)))).child(div().font_family(theme::MONO).text_size(px(12.)).text_color(rgb(p.faint)).child(size.unwrap_or_else(|| "—".into()))))
                    .on_click(cx.listener(move |this, _, _, cx| this.form_toggle_language(id_s, pack, cx)))
                    .into_any_element()
            })
            .collect();
        let apple_note = self.uses_apple().then(|| div().pt(px(8.)).px(px(6.)).text_size(px(12.5)).text_color(rgb(p.muted)).line_height(gpui_kit::relative(1.4)).child(t("imp-apple-note")));
        let mode = form.mode;
        let mode_card = |m: Mode, title: &str, hint: &str, time: String| {
            let on = mode == m;
            let greyed = no_model && m != Mode::TranscriptOnly;
            div()
                .id(name_id("imp-mode", m.name()))
                .flex()
                .items_start()
                .gap(px(13.))
                .px(px(15.))
                .py(px(11.))
                .rounded(px(16.))
                .border(px(2.))
                .border_color(if on { rgb(p.accent).into() } else { gpui_kit::transparent_black() })
                .bg(if on { seltint() } else { well() })
                .when(greyed, |d| d.opacity(0.4))
                .when(!greyed, |d| d.cursor_pointer())
                .child(div().pt(px(1.)).child(dot_radio(on, 22.)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(div().flex().items_baseline().justify_between().gap(px(10.)).child(div().text_size(px(15.)).font_weight(if on { FontWeight::BOLD } else { FontWeight::SEMIBOLD }).child(title.to_string())).child(div().flex_none().font_family(theme::MONO).text_size(px(11.5)).text_color(rgb(p.faint)).child(time)))
                        .child(div().mt(px(2.)).text_size(px(12.)).text_color(rgb(p.muted)).line_height(gpui_kit::relative(1.45)).child(hint.to_string())),
                )
                .when(!greyed, |d| {
                    d.on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(f) = this.imports.form.as_mut() {
                            f.mode = m;
                        }
                        cx.notify();
                    }))
                })
        };
        let draw_time = ta!("imp-done-in", min = est.minutes(Mode::DrawWhileImporting), speed = imp::speed_label(est.speed));
        let hear_time = ta!("imp-transcript-in", min = est.minutes(Mode::DrawLater));
        let only_time = ta!("imp-done-in-plain", min = est.minutes(Mode::TranscriptOnly));
        let lines = imp::lines_in(est.total);
        // What drawing costs, for a model paid by the token: not for one on this device, nor when it is too small to matter.
        let tokens = lines as f64 * imp::TOKENS_PER_LINE;
        let remote = !self.session().local() && !alcyo_models::net::is_local(&self.form.saved.base_url);
        let cost = (self.form.saved.enabled && remote && !no_model && mode == Mode::DrawWhileImporting).then(|| token_count(tokens)).flatten().map(|tokens| div().pt(px(8.)).px(px(6.)).text_size(px(12.5)).text_color(rgb(p.muted)).child(ta!("imp-cost", lines = lines, tokens = tokens)));
        let no_model_note = no_model.then(|| {
            warn_box(true)
                .mt(px(10.))
                .child(div().flex_none().pt(px(2.)).text_color(rgb(red())).child(icon("ipad/warn").size(px(15.))))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(t("imp-no-model"))
                        .child(div().id("imp-model-link").text_color(rgb(p.accent)).font_weight(FontWeight::MEDIUM).cursor_pointer().child(t("imp-set-up-model")).on_click(cx.listener(|this, _, _, cx| this.open_model_settings(cx)))),
                )
        });
        let hear_note = self.no_hearing_note(&form.languages, cx).map(|note| warn_box(true).mt(px(10.)).child(div().flex_none().pt(px(2.)).text_color(rgb(red())).child(icon("ipad/warn").size(px(15.)))).child(note));
        let ja_note = form.languages.contains(&"ja").then(|| self.language_pack("ja", Some(Pack::Ja))).filter(|(here, _)| !here).map(|(_, size)| {
            warn_box(false).mt(px(10.)).child(div().flex_none().pt(px(2.)).text_color(rgb(orange())).child(icon("ipad/down").size(px(15.)))).child(div().flex_1().min_w_0().child(ta!("imp-pack-first", size = size.unwrap_or_default(), secs = pack_seconds(Pack::Ja))))
        });
        let head = |text: &str, aside: Option<AnyElement>| {
            div()
                .flex()
                .items_center()
                .justify_between()
                .px(px(6.))
                .pt(px(20.))
                .pb(px(9.))
                .font_family(theme::MONO)
                .text_size(px(11.))
                .text_color(rgb(p.faint))
                .child(text.to_uppercase())
                .when_some(aside, |d, a| d.child(a))
        };
        let link = |id: &'static str, text: &str| div().id(id).font_family(theme::SANS).text_size(px(13.)).text_color(rgb(p.accent)).cursor_pointer().child(text.to_string());
        let content = div()
            .flex()
            .flex_col()
            .child(head(t("imp-recordings"), Some(div().child(ta!("imp-in-all", total = imp::clock(est.total))).into_any_element())).pt(px(6.)))
            .child(rows)
            .when_some(join_row, |d, r| d.child(r))
            .child(head(t("imp-whos-in-it"), Some(link("imp-people-link", t("imp-add-people-settings")).on_click(cx.listener(|this, _, _, cx| {
                this.close_import_form(cx);
                this.open_people_settings(None, cx);
            })).into_any_element())))
            .child(div().flex().flex_wrap().gap(px(8.)).children(chips))
            .child(others_row)
            .child(head(t("imp-languages"), Some(div().child(if self.uses_apple() { t("imp-from-apple") } else { t("imp-from-packs") }).into_any_element())))
            .child(div().flex().flex_wrap().gap(px(8.)).children(langs))
            .when_some(ja_note, |d, n| d.child(n))
            .when_some(apple_note, |d, n| d.child(n))
            .when_some(hear_note, |d, n| d.child(n))
            .child(head(t("imp-the-board"), None))
            .child(div().flex().flex_col().gap(px(8.)).child(mode_card(Mode::DrawWhileImporting, t("imp-draw-while"), t("imp-draw-while-hint"), draw_time)).child(mode_card(Mode::DrawLater, t("imp-draw-later"), t("imp-draw-later-hint"), hear_time)).child(mode_card(Mode::TranscriptOnly, t("imp-transcript-only"), t("imp-transcript-only-hint"), only_time)))
            .when_some(no_model_note, |d, n| d.child(n))
            .when_some(cost, |d, c| d.child(c));
        let can = chosen > 0 && !form.languages.is_empty() && self.can_hear();
        let footer = div()
            .flex()
            .items_center()
            .gap(px(10.))
            .pl(px(28.))
            .pr(px(22.))
            .pt(px(14.))
            .pb(px(20.))
            .border_t_1()
            .border_color(rgb(p.line))
            .child(div().flex_1().min_w_0().text_size(px(13.5)).text_color(rgb(p.muted)).line_height(gpui_kit::relative(1.4)).child(super::people_ui::rich(&self.form_summary(form, &est))))
            .child(super::ipad_dialogs::pill("imp-go", t("import"), Look::Main, Some("ipad/import")).px(px(22.)).when(!can, |d| d.opacity(0.35)).when(can, |d| d.on_click(cx.listener(|this, _, window, cx| this.begin_import(window, cx)))));
        self.r8_sheet_footed("import-form", t("imp-title"), Some((t("import").to_string(), can, |this, window, cx| this.begin_import(window, cx))), 640., Some(964.), content.px(px(22.)).pb(px(12.)), Some(footer), |this, cx| this.close_import_form(cx), cx)
    }

    /// The import form as the desktop draws it (demo 2 · A, desktop): a square-cornered dialog, the people and
    /// the languages side by side, the board's three ways as rows with how long each takes.
    fn import_form_desk(&mut self, cx: &mut Context<Self>) -> AnyElement {
        use super::people_ui::{checkbox, desk_caption, desk_card, desk_row};
        let form = self.imports.form.as_ref().expect("a form");
        let p = pal();
        let no_model = self.needs_model;
        let est = self.form_estimates(form);
        let chosen = form.files.iter().filter(|f| f.on).count();
        let several = form.files.len() > 1;
        let rows: Vec<AnyElement> = form
            .files
            .iter()
            .enumerate()
            .map(|(i, f)| {
                desk_row(i)
                    .id(name_id("imp-dfile", i))
                    .cursor_pointer()
                    .child(checkbox(f.on))
                    .child(div().flex_none().text_color(rgb(p.accent)).child(icon("ipad/audio").size(px(15.))))
                    .child(div().flex_1().min_w_0().text_size(px(13.5)).truncate().child(f.name.clone()))
                    .child(div().flex_none().font_family(theme::MONO).text_size(px(11.5)).text_color(rgb(p.faint)).child(format!("{} · {}", imp::clock(f.seconds), mb_of(f.bytes))))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(f) = this.imports.form.as_mut().and_then(|form| form.files.get_mut(i)) {
                            f.on = !f.on;
                        }
                        cx.notify();
                    }))
                    .into_any_element()
            })
            .collect();
        let lnk = |id: &'static str, text: &str| div().id(id).font_family(theme::SANS).text_size(px(12.)).font_weight(FontWeight::MEDIUM).text_color(rgb(p.accent)).cursor_pointer().child(text.to_string());
        let dchip = |id: ElementId, on: bool| {
            div()
                .id(id)
                .h(px(28.))
                .px(px(10.))
                .flex()
                .items_center()
                .gap(px(6.))
                .rounded(px(2.))
                .border_1()
                .border_color(rgb(if on { p.text } else { p.line }))
                .bg(rgb(p.surface))
                .text_size(px(12.5))
                .whitespace_nowrap()
                .cursor_pointer()
                .when(on, |d| d.font_weight(FontWeight::MEDIUM).child(icon("ipad/check").size(px(11.))))
        };
        let people = self.people.all.people.iter().map(|person| {
            let on = form.ticked.contains(&person.id);
            let id = person.id.clone();
            dchip(name_id("imp-dwho", &person.id), on).child(person.name.clone()).on_click(cx.listener(move |this, _, _, cx| {
                if let Some(f) = this.imports.form.as_mut() {
                    if let Some(i) = f.ticked.iter().position(|x| *x == id) {
                        f.ticked.remove(i);
                    } else {
                        f.ticked.push(id.clone());
                    }
                }
                cx.notify();
            }))
        });
        let langs = LANGUAGES.iter().map(|(id, label, pack)| {
            let on = form.languages.contains(id);
            let (here, _) = self.language_pack(id, *pack);
            let (id_s, pack) = (*id, *pack);
            dchip(name_id("imp-dlang", id), on).child(label.to_string()).when(!here, |d| d.child(div().text_color(rgb(p.accent)).child(icon("ipad/down").size(px(11.))))).on_click(cx.listener(move |this, _, _, cx| this.form_toggle_language(id_s, pack, cx)))
        });
        let (exact, others) = (form.exact, form.others);
        let seg = |id: &'static str, text: String, on: bool, act: fn(&mut Form)| {
            div()
                .id(id)
                .h(px(26.))
                .px(px(11.))
                .flex()
                .items_center()
                .rounded(px(2.))
                .text_size(px(12.5))
                .cursor_pointer()
                .text_color(rgb(if on { p.text } else { p.muted }))
                .when(on, |d| d.bg(rgb(p.surface)).font_weight(FontWeight::MEDIUM).border_1().border_color(rgb(p.line)))
                .child(text)
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(f) = this.imports.form.as_mut() {
                        act(f);
                    }
                    cx.notify();
                }))
        };
        let stepper = div()
            .flex()
            .items_center()
            .h(px(28.))
            .border_1()
            .border_color(rgb(p.line))
            .rounded(px(2.))
            .bg(rgb(p.surface))
            .child(div().id("imp-dless").w(px(28.)).h_full().flex().items_center().justify_center().cursor_pointer().text_color(rgb(p.muted)).when(others == 0, |d| d.opacity(0.3)).child(icon("minus").size(px(12.))).on_click(cx.listener(|this, _, _, cx| {
                if let Some(f) = this.imports.form.as_mut() {
                    f.others = f.others.saturating_sub(1);
                }
                cx.notify();
            })))
            .child(div().min_w(px(30.)).h_full().flex().items_center().justify_center().border_l_1().border_r_1().border_color(rgb(p.line)).text_size(px(13.)).font_weight(FontWeight::MEDIUM).child(others.to_string()))
            .child(div().id("imp-dmore").w(px(28.)).h_full().flex().items_center().justify_center().cursor_pointer().text_color(rgb(p.muted)).when(others >= 8, |d| d.opacity(0.3)).child(icon("plus").size(px(12.))).on_click(cx.listener(|this, _, _, cx| {
                if let Some(f) = this.imports.form.as_mut() {
                    f.others = (f.others + 1).min(8);
                }
                cx.notify();
            })));
        let others_row = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .mt(px(10.))
            .child(div().flex_1().text_size(px(13.)).text_color(rgb(p.muted)).child(t("ppl-others-not-saved")))
            .child(div().flex().p(px(2.)).gap(px(2.)).border_1().border_color(rgb(p.line)).rounded(px(3.)).bg(rgb(p.chrome)).child(seg("imp-dauto", t("ppl-auto").to_string(), !exact, |f| f.exact = false)).child(seg("imp-dexact", t("ppl-exactly").to_string(), exact, |f| f.exact = true)))
            .when(exact, |d| d.child(stepper));
        let join_row = (chosen > 1).then(|| {
            let join = form.join;
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .mt(px(10.))
                .child(div().flex_1().text_size(px(13.)).text_color(rgb(p.muted)).child(ta!("imp-n-become", n = chosen)))
                .child(
                    div()
                        .flex()
                        .p(px(2.))
                        .gap(px(2.))
                        .border_1()
                        .border_color(rgb(p.line))
                        .rounded(px(3.))
                        .bg(rgb(p.chrome))
                        .child(seg("imp-dseparate", ta!("imp-n-meetings", n = chosen), !join, |f| f.join = false))
                        .child(seg("imp-djoin", t("imp-join-one").to_string(), join, |f| f.join = true)),
                )
        });
        let mode = form.mode;
        let speed = imp::speed_label(est.speed);
        let mode_row = |i: usize, m: Mode, title: &str, hint: String| {
            let on = mode == m;
            let greyed = no_model && m != Mode::TranscriptOnly;
            desk_row(i)
                .id(name_id("imp-dmode", m.name()))
                .when(greyed, |d| d.opacity(0.4))
                .when(!greyed, |d| d.cursor_pointer())
                .child(desk_radio(on))
                .child(div().flex_1().min_w_0().flex().flex_col().gap(px(2.)).child(div().text_size(px(13.5)).child(title.to_string())).child(div().text_size(px(12.)).text_color(rgb(p.muted)).line_height(gpui_kit::relative(1.4)).child(hint)))
                .child(div().flex_none().font_family(theme::MONO).text_size(px(11.5)).text_color(rgb(p.faint)).child(ta!("imp-about-min", min = est.minutes(m))))
                .when(!greyed, |d| {
                    d.on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(f) = this.imports.form.as_mut() {
                            f.mode = m;
                        }
                        cx.notify();
                    }))
                })
                .into_any_element()
        };
        let modes = desk_card(vec![
            mode_row(0, Mode::DrawWhileImporting, t("imp-draw-while"), ta!("imp-draw-while-desk", speed = speed.clone())),
            mode_row(1, Mode::DrawLater, t("imp-draw-later"), t("imp-draw-later-desk").to_string()),
            mode_row(2, Mode::TranscriptOnly, t("imp-transcript-only"), t("imp-transcript-only-desk").to_string()),
        ]);
        let no_model_note = no_model.then(|| {
            desk_warn()
                .mt(px(8.))
                .child(div().flex_none().pt(px(2.)).text_color(rgb(orange())).child(icon("ipad/warn").size(px(14.))))
                .child(div().flex_1().min_w_0().child(t("imp-no-model-desk")).child(div().id("imp-dmodel-link").font_weight(FontWeight::MEDIUM).text_color(rgb(p.accent)).cursor_pointer().child(t("imp-settings-model")).on_click(cx.listener(|this, _, _, cx| this.open_model_settings(cx)))))
        });
        let ja = form.languages.contains(&"ja") && !self.language_pack("ja", Some(Pack::Ja)).0;
        let hear_note = self.no_hearing_note(&form.languages, cx).map(|note| desk_warn().mt(px(8.)).child(div().flex_none().pt(px(2.)).text_color(rgb(orange())).child(icon("ipad/warn").size(px(14.)))).child(note));
        let body = div()
            .flex()
            .flex_col()
            .gap(px(16.))
            .child(div().flex().flex_col().child(desk_caption(t("imp-recordings"), Some(lnk("imp-dadd", t("imp-add-dots")).on_click(cx.listener(|this, _, window, cx| this.pick_recordings(window, cx))).into_any_element()))).child(desk_card(rows)).when_some(join_row, |d, r| d.child(r)))
            .child(
                div()
                    .flex()
                    .gap(px(20.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(desk_caption(t("imp-whos-in-it"), Some(lnk("imp-dpeople", t("imp-people-dots")).on_click(cx.listener(|this, _, _, cx| {
                                this.close_import_form(cx);
                                this.open_people_settings(None, cx);
                            })).into_any_element())))
                            .child(div().flex().flex_wrap().gap(px(6.)).children(people))
                            .child(others_row),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(desk_caption(t("imp-languages"), None))
                            .child(div().flex().flex_wrap().gap(px(6.)).children(langs))
                            .when(ja, |d| d.child(div().pt(px(8.)).px(px(2.)).text_size(px(12.)).text_color(rgb(p.muted)).line_height(gpui_kit::relative(1.5)).child(ta!("imp-pack-first-desk", size = super::voice_packs::mb(Pack::Ja.size())))))
                            .when(self.uses_apple(), |d| d.child(div().pt(px(8.)).px(px(2.)).text_size(px(12.)).text_color(rgb(p.muted)).line_height(gpui_kit::relative(1.5)).child(t("imp-apple-note"))))
                            .when_some(hear_note, |d, n| d.child(n)),
                    ),
            )
            .child(div().flex().flex_col().child(desk_caption(t("imp-the-board"), None)).child(modes).when_some(no_model_note, |d, n| d.child(n)));
        let can = chosen > 0 && !form.languages.is_empty() && self.can_hear();
        let footer = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(div().flex_1().min_w_0().text_size(px(12.5)).text_color(rgb(p.muted)).line_height(gpui_kit::relative(1.4)).child(super::people_ui::rich(&self.form_summary(form, &est))))
            .child(button("imp-dcancel", t("cancel")).h(px(32.)).on_click(cx.listener(|this, _, _, cx| this.close_import_form(cx))))
            .child(Quiet::new("imp-dgo").solid().icon("import", 13.).label(t("import")).h(px(32.)).disabled(!can).on_click(cx.listener(|this, _, window, cx| this.begin_import(window, cx))));
        let _ = several;
        self.desk_dialog("import-form", t("imp-title"), Some(t("imp-desk-sub")), 720., body, Some(footer), |this, cx| this.close_import_form(cx), cx)
    }

    /// Import what the form says: a meeting for each recording, or one for them all.
    pub(super) fn begin_import(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Nothing to hear it with: no meeting made, no recording copied; the form stays, its note says what to get.
        if !self.can_hear() {
            cx.notify();
            return;
        }
        let Some(form) = self.imports.form.take() else { return };
        let Some(store) = self.store.clone() else { return };
        // Speakers to tell apart and no speaker models: said, with the download.
        self.packs_note_speakers();
        let (chosen, left): (Vec<Recording>, Vec<Recording>) = form.files.into_iter().partition(|f| f.on);
        for file in left {
            crate::incoming::release(&file.path);
        }
        let named: Vec<(String, f64)> = chosen.iter().map(|f| (f.name.clone(), f.seconds)).collect();
        let plans = imp::plan(&named, form.join);
        let language = match form.languages.as_slice() {
            [one] => match *one {
                "zh" => "zh-CN",
                "en" => "en-US",
                "ja" => "ja-JP",
                "ko" => "ko-KR",
                _ => "auto",
            },
            _ => "auto",
        }
        .to_string();
        let language_label = form.languages.iter().filter_map(|l| LANGUAGES.iter().find(|(id, ..)| id == l).map(|(_, label, _)| label.to_string())).collect::<Vec<_>>().join(" + ");
        let speech = crate::pipeline::Speech { helper: self.speech_helper.clone(), system: self.form.saved.system_speech, language };
        let mode = if self.needs_model && form.mode != Mode::TranscriptOnly { Mode::DrawLater } else { form.mode };
        let total = form.ticked.len() + form.others;
        let expected = self.expected_import_speed(imp::DEFAULT_SPEED, false);
        let mut first = None;
        let n = plans.len();
        for (k, plan) in plans.into_iter().enumerate() {
            let t0 = now_ms_ui().saturating_sub((plan.seconds * 1000.0) as u64);
            let mut live = Live::new();
            live.set_title(&plan.title);
            live.set_people(&form.ticked);
            if form.exact && total > 0 {
                live.set_participants(Some(total.min(MOST_SPEAKERS)));
            }
            let file = chosen[plan.parts[0].0].name.clone();
            live.set_import_info(serde_json::json!({ "file": file, "state": "importing", "mode": mode.name(), "seconds": plan.seconds }));
            // Separators between the recordings joined into one meeting.
            let id = live.id().to_string();
            let audio = format!("audio-{t0}.opus");
            let keep = store.audio_path(&id, &audio).ok();
            let parts: Vec<(PathBuf, f64)> = plan.parts.iter().map(|(i, at)| (chosen[*i].path.clone(), *at)).collect();
            // Each recording joined into the meeting begins with a line naming it, in its place in time.
            let separators: VecDeque<Item> = if plan.parts.len() > 1 { plan.parts.iter().enumerate().map(|(i, (f, at))| Item::Part(i + 1, chosen[*f].name.clone(), *at)).collect() } else { VecDeque::new() };
            let snapshot = live.snapshot();
            if let Err(e) = store.save(&id, snapshot, &live.origin, live.revision) {
                self.notice = Some(format!("{e:#}"));
                continue;
            }
            let job = Job {
                meeting: id.clone(),
                title: plan.title.clone(),
                file,
                mode,
                t0,
                seconds: plan.seconds,
                heard: 0.0,
                heard_all: false,
                running: None,
                pending: separators,
                final_pass: None,
                final_for: None,
                playhead: 0.0,
                playing: true,
                pace: Pace::new(imp::DEFAULT_SPEED),
                meter: imp::Meter::default(),
                expected,
                lines: 0,
                error: None,
                missing: vec![],
                slots: HashMap::new(),
                started: Instant::now(),
                last_tick: Instant::now(),
                parts,
                queued: true,
                phase: None,
                language: language_label.clone(),
                speech: speech.clone(),
                sound: None,
            };
            let _ = keep;
            self.imports.jobs.push(job);
            if k == 0 {
                first = Some(id);
            }
        }
        self.run_next_import();
        self.refresh_library();
        // The first meeting opens; with several, the meetings page shows them all going.
        if let Some(id) = first.filter(|_| n == 1) {
            self.open_meeting(&id, cx);
            self.panel = Panel::Transcript;
        } else {
            self.panel = Panel::Library;
        }
        let _ = window;
        cx.notify();
    }

    /// The meetings page lists what is in the store now.
    fn refresh_library(&mut self) {
        if let Some(Ok(list)) = self.store.as_ref().map(|s| s.list()) {
            self.library = list;
        }
    }

    /// Start the next import waiting, one at a time.
    fn run_next_import(&mut self) {
        if self.imports.jobs.iter().any(|j| j.running.is_some()) {
            return;
        }
        let models = alcyo_audio::Models::new(self.packs.places.dirs());
        let Some(store) = self.store.clone() else { return };
        if let Some(job) = self.imports.jobs.iter_mut().find(|j| j.queued) {
            job.queued = false;
            job.started = Instant::now();
            let keep = store.audio_path(&job.meeting, &format!("audio-{}.opus", job.t0)).ok();
            job.running = Some(imp::start(imp::Job { parts: job.parts.clone(), keep, only: None }, models, job.speech.clone()));
        }
    }

    /// Take what the imports heard; release lines the replay reached. Called on every pump.
    pub(super) fn pump_imports(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.imports.jobs.is_empty() {
            return;
        }
        let open = self.live.id().to_string();
        let mut finished = vec![];
        for j in 0..self.imports.jobs.len() {
            let mut got = vec![];
            if let Some(running) = &self.imports.jobs[j].running {
                loop {
                    match running.said.try_recv() {
                        Ok(said) => got.push(said),
                        Err(std::sync::mpsc::TryRecvError::Empty) => break,
                        // Its thread ended without saying how: a failure, said, not a card turning for ever.
                        Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                            if !got.iter().any(|s| matches!(s, Heard::Done | Heard::Failed(_))) {
                                got.push(Heard::Failed(t("imp-stopped-unexpectedly").to_string()));
                            }
                            break;
                        }
                    }
                }
            }
            for said in got {
                let job = &mut self.imports.jobs[j];
                match said {
                    Heard::Phase(phase) => job.phase = Some(phase),
                    Heard::Read { seconds, samples } => {
                        job.seconds = seconds;
                        // Drawn while importing, the replay plays the recording as it goes.
                        if job.mode == Mode::DrawWhileImporting {
                            let mut sound = alcyo_audio::play::Player::shared(samples);
                            sound.set_muted(self.form.saved.replay_muted);
                            job.sound = Some(sound);
                        }
                        let (meeting, t0, ms) = (job.meeting.clone(), job.t0, seconds * 1000.0);
                        self.with_meeting(&meeting, |live| live.add_audio(&format!("audio-{t0}.opus"), t0 as f64, ms));
                    }
                    Heard::Sentence(s) => {
                        let at = place(&job.pending, s.start);
                        job.pending.insert(at, Item::Heard(s));
                    }
                    Heard::Heard(at) => {
                        job.heard = at.max(job.heard);
                        job.phase = None;
                    }
                    Heard::Missing(a, b) => {
                        // In its place in time, so the transcript reads in order.
                        job.missing.push((a, b));
                        let at = place(&job.pending, a);
                        job.pending.insert(at, Item::Gap(a, b));
                    }
                    Heard::Done => {
                        job.heard_all = true;
                        job.heard = job.seconds;
                        job.running = None;
                    }
                    Heard::Failed(e) => {
                        job.error = Some(e);
                        job.heard_all = true;
                        job.running = None;
                    }
                }
            }
            let job = &mut self.imports.jobs[j];
            let here = job.meeting == open;
            // Off screen, or not drawing: lines go in as they are heard.
            if job.mode != Mode::DrawWhileImporting || !here {
                // And the replay's sound waits, or goes once it is no longer drawn.
                if job.mode != Mode::DrawWhileImporting {
                    job.sound = None;
                }
                if let Some(sound) = job.sound.as_mut().filter(|s| s.playing()) {
                    sound.pause();
                }
                if here {
                    // What was heard a while back is settled: a sentence still being heard, and told apart, may begin before.
                    let job = &self.imports.jobs[j];
                    let until = if job.heard_all { f64::INFINITY } else { job.heard - 15.0 };
                    self.release_import(j, until, false, cx);
                } else if job.heard_all {
                    self.release_offscreen(j);
                }
            } else {
                self.advance_import(j, window, cx);
            }
            // Drawing on screen, it is over once the model has drawn the last line too.
            let drawing = self.imports.jobs[j].mode == Mode::DrawWhileImporting && self.imports.jobs[j].meeting == open;
            let drawn = !drawing || self.lines_waiting() == 0;
            if drawn && (self.imports.jobs[j].done() || self.imports.jobs[j].error.is_some() && self.imports.jobs[j].pending.is_empty()) {
                if drawing && self.imports.jobs[j].error.is_none() && self.imports.jobs[j].final_pass.is_none() {
                    self.imports.jobs[j].final_for = Some(self.session().meeting());
                    let started = self.session().wrap_up_now();
                    self.imports.jobs[j].final_pass = Some(!started);
                }
                if !drawing || self.imports.jobs[j].final_pass != Some(false) {
                    finished.push(j);
                }
            }
        }
        for j in finished.into_iter().rev() {
            self.finish_import(j, window, cx);
        }
        self.run_next_import();
        if !self.imports.jobs.is_empty() {
            window.request_animation_frame();
        }
    }

    /// The final board pass asked under the meeting stamp `stamp` ended.
    pub(super) fn import_board_finished(&mut self, stamp: u64) {
        let now = self.session().meeting();
        let open = self.live.id().to_string();
        if let Some(job) = self.imports.jobs.iter_mut().find(|j| j.final_pass == Some(false) && j.final_for == Some(stamp)) {
            job.final_pass = final_pass_after(stamp, now, job.meeting == open);
        }
    }

    /// Do something to an imported meeting, open or in its file.
    fn with_meeting(&mut self, id: &str, change: impl FnOnce(&mut Live)) {
        if self.live.id() == id {
            change(&mut self.live);
            return;
        }
        let Some(store) = self.store.clone() else { return };
        if let Ok(Some(loaded)) = store.load(id) {
            let mut live = Live::from_loaded(loaded);
            change(&mut live);
            let _ = store.save(id, live.snapshot(), &live.origin, live.revision);
        }
    }

    /// Add the lines heard up to `until` seconds to the open meeting; drawn by the model when `draw`.
    fn release_import(&mut self, j: usize, until: f64, draw: bool, cx: &mut Context<Self>) {
        loop {
            let job = &self.imports.jobs[j];
            if !ready(&job.pending, until, job.heard_all) {
                break;
            }
            let item = self.imports.jobs[j].pending.pop_front().expect("a front");
            let t0 = self.imports.jobs[j].t0;
            match item {
                Item::Heard(s) => {
                    self.live.clock = Some(t0 + (s.start * 1000.0) as u64);
                    let speaker = self.import_speaker(j, &s);
                    let text = self.as_glossary_writes(&s.text);
                    let id = self.add_heard_line(speaker.as_deref(), &text, Some(s.asr_ms));
                    self.keep_heard_text();
                    self.imports.jobs[j].lines += 1;
                    if let Some(i) = self.live.line_index(&id) {
                        self.live.lines[i]["said"] = serde_json::json!([t0 + (s.start * 1000.0) as u64, t0 + ((s.start + s.seconds) * 1000.0) as u64]);
                        if draw {
                            self.send_import_line(i, s.ended, (s.start, s.start + s.seconds));
                        } else {
                            self.live.lines[i]["ms"] = serde_json::json!(0);
                            if self.imports.jobs[j].mode == Mode::DrawLater {
                                self.live.lines[i]["undrawn"] = serde_json::json!(true);
                            }
                        }
                    }
                }
                Item::Part(n, name, at) => {
                    self.live.add_note(&crate::note!("note-import-part", n = n, name = name));
                    if let Some(line) = self.live.lines.last_mut() {
                        line["at"] = serde_json::json!(t0 + (at * 1000.0) as u64);
                        line["part"] = serde_json::json!(n);
                    }
                }
                Item::Gap(a, b) => {
                    self.live.add_note(&crate::note!("note-import-missing", span = imp::span(a, b)));
                    if let Some(line) = self.live.lines.last_mut() {
                        line["missing"] = serde_json::json!([a, b]);
                        line["at"] = serde_json::json!(t0 + (a * 1000.0) as u64);
                    }
                }
                Item::Kept(i, at) => {
                    if draw {
                        if let Some(line) = self.live.lines.get_mut(i) {
                            line["ms"] = serde_json::Value::Null;
                            if let Some(f) = line.as_object_mut() {
                                f.remove("undrawn");
                            }
                        }
                        self.send_import_line(i, Instant::now(), (at, at));
                    }
                }
            }
        }
        self.live.clock = self.importing_clock();
        cx.notify();
    }

    /// The model's turn for a line of an import, as if it were said now.
    fn send_import_line(&mut self, i: usize, ended: Instant, span: (f64, f64)) {
        let line = &self.live.lines[i];
        let (id, speaker, text) = (line["id"].as_str().map(str::to_string), line["speaker"].as_str().map(str::to_string), line["text"].as_str().unwrap_or_default().to_string());
        let renames = self.session().renames_seen();
        let meeting = self.session().meeting();
        let line = alcyo_board::graph::Utterance { speaker, text, pointing: vec![] };
        let _ = self.pipeline.said.send(alcyo_agent::Said { id, line, ended, asr_ms: None, meeting, renames, span: Some(span) });
    }

    /// Who said a sentence of an import, as when it is heard live (see [`super::people_ui::name_speaker`]).
    fn import_speaker(&mut self, j: usize, s: &Sentence) -> Option<String> {
        if !self.form.saved.diarize {
            return None;
        }
        let last = self.live.lines.iter().rev().find_map(|l| l["speaker"].as_str().map(str::to_string));
        let mut slots = std::mem::take(&mut self.imports.jobs[j].slots);
        let recognised = self.live.recognised();
        let named = super::people_ui::name_speaker(&mut self.live, &self.people.all.people, self.form.saved.recognise_people, &mut slots, last, s.voiceprint.as_deref(), s.seconds, s.slot);
        self.imports.jobs[j].slots = slots;
        if let Some((from, to)) = &named.renamed {
            self.session().rename_speaker(from, to);
        }
        if let Some(person) = named.person.as_ref().filter(|p| !recognised.contains(p)) {
            self.person_recognised(person);
        }
        named.name
    }

    /// A job finished while its meeting is not open: its lines go into its file, to draw when it is opened.
    fn release_offscreen(&mut self, j: usize) {
        let Some(store) = self.store.clone() else { return };
        let job = &mut self.imports.jobs[j];
        if job.pending.is_empty() {
            return;
        }
        let Ok(Some(loaded)) = store.load(&job.meeting) else { return };
        let mut live = Live::from_loaded(loaded);
        let mut slots: HashMap<usize, String> = HashMap::new();
        let mode = job.mode;
        while let Some(item) = job.pending.pop_front() {
            let s = match item {
                Item::Heard(s) => s,
                Item::Gap(a, b) => {
                    live.add_note(&crate::note!("note-import-missing", span = imp::span(a, b)));
                    if let Some(line) = live.lines.last_mut() {
                        line["missing"] = serde_json::json!([a, b]);
                        line["at"] = serde_json::json!(job.t0 + (a * 1000.0) as u64);
                    }
                    continue;
                }
                Item::Part(n, name, at) => {
                    live.add_note(&crate::note!("note-import-part", n = n, name = name));
                    if let Some(line) = live.lines.last_mut() {
                        line["at"] = serde_json::json!(job.t0 + (at * 1000.0) as u64);
                        line["part"] = serde_json::json!(n);
                    }
                    continue;
                }
                Item::Kept(..) => continue,
            };
            live.clock = Some(job.t0 + (s.start * 1000.0) as u64);
            let speaker = if self.form.saved.diarize {
                let last = live.lines.iter().rev().find_map(|l| l["speaker"].as_str().map(str::to_string));
                super::people_ui::name_speaker(&mut live, &self.people.all.people, self.form.saved.recognise_people, &mut slots, last, s.voiceprint.as_deref(), s.seconds, s.slot).name
            } else {
                None
            };
            let people = folk::in_meeting(&self.people.all.people, &live.people(), &live.recognised());
            let id = match folk::rewrite(&s.text, &people) {
                Some((written, fixes)) => {
                    let names: Vec<serde_json::Value> = fixes.iter().map(|f| serde_json::json!({ "heard": f.heard, "name": f.name, "misheard": f.misheard })).collect();
                    live.add_corrected_line(speaker.as_deref(), &written, &s.text, serde_json::Value::from(names), Some(s.asr_ms))
                }
                None => live.add_line(speaker.as_deref(), &s.text, Some(s.asr_ms)),
            };
            if let Some(i) = live.line_index(&id) {
                live.lines[i]["said"] = serde_json::json!([job.t0 + (s.start * 1000.0) as u64, job.t0 + ((s.start + s.seconds) * 1000.0) as u64]);
                live.lines[i]["ms"] = serde_json::json!(0);
                if mode != Mode::TranscriptOnly {
                    live.lines[i]["undrawn"] = serde_json::json!(true);
                }
            }
            job.lines += 1;
        }
        live.clock = None;
        let mut info = live.import_info();
        info["state"] = serde_json::json!(if mode == Mode::TranscriptOnly { "done" } else { "later" });
        live.set_import_info(info);
        let _ = store.save(&job.meeting, live.snapshot(), &live.origin, live.revision);
    }

    /// The importing replay goes on: the playhead moves at the pace the model and the recognizer allow.
    fn advance_import(&mut self, j: usize, window: &mut Window, cx: &mut Context<Self>) {
        let waiting = self.lines_waiting();
        let job = &mut self.imports.jobs[j];
        let now = Instant::now();
        let dt = now.duration_since(job.last_tick).as_secs_f64().min(0.5);
        job.last_tick = now;
        if !job.playing {
            follow_sound(job, 0.0);
            return;
        }
        let lead = job.heard - job.playhead;
        let speed = job.pace.update(dt, waiting, lead, job.heard_all);
        let before = job.playhead;
        let limit = if job.heard_all { job.seconds } else { job.heard };
        job.playhead = (job.playhead + dt * speed).min(limit);
        job.meter.step(dt, job.playhead - before);
        // The sound goes with the playhead: it waits when the playhead does.
        let moving = if job.playhead < limit { speed } else { 0.0 };
        follow_sound(job, moving);
        let until = job.playhead;
        self.release_import(j, until, true, cx);
        let _ = window;
    }

    /// The clock new steps take while an import draws: where its replay is on the recording.
    pub(super) fn importing_clock(&self) -> Option<u64> {
        let id = self.live.id();
        self.imports.jobs.iter().find(|j| j.meeting == id && j.mode == Mode::DrawWhileImporting).map(|j| j.t0 + (j.playhead * 1000.0) as u64)
    }

    /// An import is over: its meeting says so, a toast says so, and a drawn one becomes the meeting's replay.
    fn finish_import(&mut self, j: usize, window: &mut Window, cx: &mut Context<Self>) {
        let job = self.imports.jobs.remove(j);
        // The meeting keeps its own sound now: the recordings brought in for it go.
        for (path, _) in &job.parts {
            crate::incoming::release(path);
        }
        let here = self.live.id() == job.meeting;
        // A stretch tried again: heard now, its warning goes; still not, it comes back to be tried or skipped.
        if job.parts.is_empty() && job.mode == Mode::TranscriptOnly {
            let (a, b, lines_heard) = (job.playhead, job.seconds, job.lines);
            let clear_retrying = |live: &mut Live| {
                for l in live.lines.iter_mut().filter(|l| l["retrying"].as_bool().unwrap_or(false)) {
                    let (from, to) = (l["missing"][0].as_f64().unwrap_or(-1.0), l["missing"][1].as_f64().unwrap_or(-1.0));
                    if from >= a - 0.5 && to <= b + 0.5 {
                        if let Some(f) = l.as_object_mut() {
                            f.remove("retrying");
                        }
                        if lines_heard > 0 {
                            l["skipped"] = serde_json::json!(true);
                        }
                    }
                }
                let info = live.import_info();
                live.set_import_info(info);
            };
            if here {
                clear_retrying(&mut self.live);
            } else {
                self.with_meeting(&job.meeting, clear_retrying);
            }
            if let Some(e) = &job.error {
                self.notice = Some(ta!("imp-failed", name = job.title.clone(), error = import_error_shown(e)));
            }
            cx.notify();
            return;
        }
        let state = match (&job.error, job.mode) {
            (Some(_), _) => "failed",
            (None, Mode::DrawLater) => "later",
            _ => "done",
        };
        if here {
            let mut info = self.live.import_info();
            info["state"] = serde_json::json!(state);
            if let Some(e) = &job.error {
                info["error"] = serde_json::json!(e);
            }
            self.live.set_import_info(info);
            self.live.clock = None;
        } else {
            let e = job.error.clone();
            self.with_meeting(&job.meeting, |live| {
                let mut info = live.import_info();
                if info["state"] == "importing" {
                    info["state"] = serde_json::json!(state);
                }
                if let Some(e) = e {
                    info["error"] = serde_json::json!(e);
                }
                live.set_import_info(info);
            });
        }
        if let Some(e) = &job.error {
            self.notice = Some(ta!("imp-failed", name = job.file.clone(), error = import_error_shown(e)));
        } else if !job.parts.is_empty() {
            // What it came to: lines, speakers, and boards when drawn.
            let (lines, speakers, boards) = self.import_counts(&job.meeting);
            let missing = job.missing.first().copied();
            self.imports.toast = Some(Finished {
                meeting: job.meeting.clone(),
                title: match missing {
                    Some((a, b)) => ta!("imp-except", span = imp::span(a, b)),
                    None => ta!("imp-finished", name = job.title.clone()),
                },
                sub: match (missing, job.mode) {
                    (Some(_), _) => t("imp-damaged").to_string(),
                    (None, Mode::DrawLater) => ta!("imp-finished-later", lines = lines, n = speakers),
                    (None, _) => ta!("imp-finished-sub", lines = lines, n = speakers),
                },
                failed: missing.is_some(),
                at: Instant::now(),
            });
            if here && job.mode == Mode::DrawWhileImporting {
                self.imports.toast = None;
                self.imports.finished = Some((job.meeting.clone(), ta!("imp-done-sub", dur = imp::clock(job.seconds), n = speakers, lines = lines, boards = boards), Instant::now()));
            }
        }
        self.refresh_library();
        // Drawn while importing: now the meeting's own replay, at its normal speed, with sound.
        if here && job.mode == Mode::DrawWhileImporting && job.error.is_none() {
            self.replay_speed = 1.0;
            self.imports.open_paused = false;
            self.start_replay(window, cx);
            // It opens on the whole board, paused, as the demo shows it, once its sound is read: play starts it over.
            self.imports.open_paused = true;
        }
        cx.notify();
    }

    /// Lines, speakers and boards of a meeting, open or in its file.
    fn import_counts(&self, id: &str) -> (usize, usize, usize) {
        let count = |live: &Live| (live.lines.iter().filter(|l| !l["manual"].as_bool().unwrap_or(false) && !alcyo_meetings::is_gone(l)).count(), live.speakers().len(), live.pages());
        if self.live.id() == id {
            return count(&self.live);
        }
        self.store.as_ref().and_then(|s| s.load(id).ok().flatten()).map(|loaded| count(&Live::from_loaded(loaded))).unwrap_or_default()
    }

    /// Draw an imported meeting's board now, as a fast replay of the lines kept to draw later.
    pub(super) fn draw_imported(&mut self, cx: &mut Context<Self>) {
        let info = self.live.import_info();
        let Some(t0) = self.live.audio().first().map(|(_, start, _)| *start as u64) else { return };
        let seconds = info["seconds"].as_f64().unwrap_or_else(|| self.live.recorded_secs());
        let pending: VecDeque<Item> = self
            .live
            .lines
            .iter()
            .enumerate()
            .filter(|(_, l)| l["undrawn"].as_bool().unwrap_or(false) && !alcyo_meetings::is_gone(l))
            .map(|(i, l)| Item::Kept(i, (l["at"].as_f64().unwrap_or(t0 as f64) - t0 as f64) / 1000.0))
            .collect();
        if pending.is_empty() {
            return;
        }
        let expected = self.expected_import_speed(imp::DEFAULT_SPEED, true);
        let mut info2 = info.clone();
        info2["state"] = serde_json::json!("importing");
        info2["mode"] = serde_json::json!("draw");
        self.live.set_import_info(info2);
        self.imports.jobs.push(Job {
            meeting: self.live.id().to_string(),
            title: self.live.title().to_string(),
            file: info["file"].as_str().unwrap_or_default().to_string(),
            mode: Mode::DrawWhileImporting,
            t0,
            seconds,
            heard: seconds,
            heard_all: true,
            running: None,
            pending,
            final_pass: None,
            final_for: None,
            playhead: 0.0,
            playing: true,
            pace: Pace::new(imp::DEFAULT_SPEED),
            meter: imp::Meter::default(),
            expected,
            lines: 0,
            error: None,
            missing: vec![],
            slots: HashMap::new(),
            started: Instant::now(),
            last_tick: Instant::now(),
            parts: vec![],
            queued: false,
            phase: None,
            language: String::new(),
            speech: crate::pipeline::Speech { helper: self.speech_helper.clone(), system: self.form.saved.system_speech, language: self.form.saved.speech_language.clone() },
            sound: None,
        });
        self.hear_imported(cx);
        cx.notify();
    }

    /// Read the kept sound of the open meeting being drawn, for its importing replay to play.
    fn hear_imported(&mut self, cx: &mut Context<Self>) {
        let id = self.live.id().to_string();
        let files = self.sound_files();
        cx.spawn(async move |this, cx| {
            let samples = cx.background_executor().spawn(async move { alcyo_audio::keep::read_pieces(&files).0 }).await;
            let _ = this.update(cx, |this, _| {
                if samples.is_empty() {
                    return;
                }
                let muted = this.form.saved.replay_muted;
                if let Some(job) = this.imports.jobs.iter_mut().find(|j| j.meeting == id && j.mode == Mode::DrawWhileImporting && j.sound.is_none()) {
                    let mut sound = alcyo_audio::play::Player::new(samples);
                    sound.set_muted(muted);
                    job.sound = Some(sound);
                }
            });
        })
        .detach();
    }

    /// Try a missing stretch again: what is heard of it now joins the transcript.
    pub(super) fn retry_missing(&mut self, line: usize, cx: &mut Context<Self>) {
        if !self.can_hear() {
            self.notice = Some(t("vp-none-yet").to_string());
            cx.notify();
            return;
        }
        let Some((a, b)) = self.live.lines.get(line).and_then(|l| Some((l["missing"][0].as_f64()?, l["missing"][1].as_f64()?))) else { return };
        let audio = self.live.audio();
        let Some((_, first_start, _)) = audio.first().cloned() else { return };
        let t0 = first_start as u64;
        let Some(store) = self.store.as_ref() else { return };
        let parts: Vec<(PathBuf, f64)> = audio
            .iter()
            .filter_map(|(file, start, _)| {
                let path = store.audio_path(self.live.id(), file).ok()?;
                Some((path, (start - first_start).max(0.0) / 1000.0))
            })
            .collect();
        if parts.is_empty() {
            return;
        }
        if let Some(l) = self.live.lines.get_mut(line) {
            l["retrying"] = serde_json::json!(true);
        }
        let models = alcyo_audio::Models::new(self.packs.places.dirs());
        let speech = crate::pipeline::Speech { helper: self.speech_helper.clone(), system: self.form.saved.system_speech, language: self.form.saved.speech_language.clone() };
        let running = imp::start(imp::Job { parts, keep: None, only: Some((a, b)) }, models, speech.clone());
        let expected = imp::DEFAULT_SPEED;
        self.imports.jobs.push(Job {
            meeting: self.live.id().to_string(),
            title: self.live.title().to_string(),
            file: String::new(),
            mode: Mode::TranscriptOnly,
            t0,
            seconds: b,
            heard: a,
            heard_all: false,
            running: Some(running),
            pending: VecDeque::new(),
            final_pass: None,
            final_for: None,
            playhead: a,
            playing: true,
            pace: Pace::new(imp::DEFAULT_SPEED),
            meter: imp::Meter::default(),
            expected,
            lines: 0,
            error: None,
            missing: vec![],
            slots: HashMap::new(),
            started: Instant::now(),
            last_tick: Instant::now(),
            parts: vec![],
            queued: false,
            phase: None,
            language: String::new(),
            speech,
            sound: None,
        });
        cx.notify();
    }

    /// The import of the open meeting, if one is going.
    pub(super) fn open_import(&self) -> Option<&Job> {
        let id = self.live.id();
        self.imports.jobs.iter().find(|j| j.meeting == id)
    }

    /// Whether an import is drawing the open meeting with the board model, or its final board pass runs: work the
    /// iPad's background task is held for (background_draw.rs).
    pub(super) fn import_draws(&self) -> bool {
        let open = self.live.id();
        self.imports.jobs.iter().any(|j| j.error.is_none() && (j.final_pass == Some(false) || (j.mode == Mode::DrawWhileImporting && j.meeting == open && !j.queued)))
    }

    pub(super) fn import_of(&self, meeting: &str) -> Option<&Job> {
        self.imports.jobs.iter().find(|j| j.meeting == meeting)
    }

    /// Stop drawing the import of the open meeting: what is left is drawn later.
    pub(super) fn stop_import_drawing(&mut self, cx: &mut Context<Self>) {
        let id = self.live.id().to_string();
        if let Some(j) = self.imports.jobs.iter().position(|j| j.meeting == id && j.mode == Mode::DrawWhileImporting) {
            self.imports.jobs[j].mode = Mode::DrawLater;
            let mut info = self.live.import_info();
            info["mode"] = serde_json::json!("later");
            self.live.set_import_info(info);
            self.release_import(j, f64::INFINITY, false, cx);
        }
        self.live.clock = None;
        cx.notify();
    }

    pub(super) fn cancel_import(&mut self, cx: &mut Context<Self>) {
        let id = self.live.id().to_string();
        if let Some(j) = self.imports.jobs.iter().position(|j| j.meeting == id) {
            let job = self.imports.jobs.remove(j);
            if let Some(r) = &job.running {
                r.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
            }
            // Its thread may still be reading them; a file it has open stays readable once unlinked.
            for (path, _) in &job.parts {
                crate::incoming::release(path);
            }
            let mut info = self.live.import_info();
            info["state"] = serde_json::json!("stopped");
            self.live.set_import_info(info);
        }
        self.live.clock = None;
        cx.notify();
    }

    // ---------- what an import shows ----------

    /// The stretches of the open meeting that could not be heard and are neither tried again nor skipped, with
    /// the place of each one's line.
    fn open_missing(&self) -> Vec<(usize, f64, f64)> {
        missing_in(&self.live.lines)
    }

    /// Leave a missing stretch out: its line stays in the transcript, the warning goes.
    pub(super) fn skip_missing(&mut self, line: usize, cx: &mut Context<Self>) {
        if let Some(l) = self.live.lines.get_mut(line) {
            l["skipped"] = serde_json::json!(true);
        }
        // Saved with the meeting.
        let info = self.live.import_info();
        self.live.set_import_info(info);
        cx.notify();
    }

    /// Lines said in the open meeting, not notes.
    fn said_lines(&self) -> usize {
        self.live.lines.iter().filter(|l| !l["manual"].as_bool().unwrap_or(false) && !alcyo_meetings::is_gone(l)).count()
    }

    /// What the progress card shows for the open meeting, if anything: an import going without drawing, one
    /// with a stretch that could not be heard, or a transcript ready to draw.
    fn card_state(&self) -> Option<CardState> {
        if let Some(job) = self.open_import() {
            // Drawing as it goes, the replay shows the progress; a retry shows none.
            if job.mode == Mode::DrawWhileImporting || job.parts.is_empty() {
                return None;
            }
            return Some(if self.open_missing().is_empty() { CardState::Running } else { CardState::Failed });
        }
        let info = self.live.import_info();
        if info.is_null() {
            return None;
        }
        if !self.open_missing().is_empty() {
            return Some(CardState::Failed);
        }
        let undrawn = self.live.lines.iter().any(|l| l["undrawn"].as_bool().unwrap_or(false));
        (info["state"] == "later" && undrawn && !self.needs_model && !self.imports.later.contains(&self.live.id().to_string())).then_some(CardState::Ready)
    }

    /// The card on the board while a recording is heard and not drawn as it goes (demo 3 · A): how far, the
    /// stretches heard, who and how many lines; a stretch that failed, or the transcript ready to draw.
    pub(super) fn import_card(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let state = self.card_state()?;
        let p = pal();
        let job = self.open_import();
        let info = self.live.import_info();
        let seconds = job.map_or_else(|| info["seconds"].as_f64().unwrap_or_else(|| self.live.recorded_secs()), |j| j.seconds);
        let heard = job.map_or(seconds, |j| j.heard);
        let file = job.map_or_else(|| info["file"].as_str().unwrap_or_default().to_string(), |j| j.file.clone());
        let pct = ((heard / seconds.max(1.0)) * 100.0).clamp(0.0, 100.0) as u32;
        let speakers = self.live.speakers().len();
        let lines = self.said_lines();
        let missing = self.open_missing();
        let first = missing.first().copied();
        let ipad = crate::platform::ipad_layout();
        let title = match state {
            CardState::Running => t("imp-importing-title"),
            CardState::Failed => t("imp-err-title"),
            CardState::Ready => t("imp-ready-title"),
        };
        let left = job.map(|j| match (j.phase, j.hearing_rate()) {
            (Some(_), _) | (None, None) => j.phase_said(),
            (None, Some(rate)) => ta!("imp-left-rate", min = ((j.left() / 60.0).ceil() as u64).max(1), rate = imp::speed_label(rate)),
        });
        let failed_text = first.map(|(_, a, b)| ta!("imp-failed-span", span = imp::span(a, b)));
        let retry = move |this: &mut Self, cx: &mut Context<Self>| {
            if let Some((i, ..)) = first {
                this.retry_missing(i, cx);
            }
        };
        let skip = move |this: &mut Self, cx: &mut Context<Self>| {
            for (i, ..) in this.open_missing() {
                this.skip_missing(i, cx);
            }
        };
        let speed = self.expected_import_speed(imp::DEFAULT_SPEED, true);
        if !ipad {
            // The desktop's card (demo 3 · A, desktop): a float with a thin bar and the numbers in a row.
            let stat = |label: &str, value: String| div().flex().gap(px(5.)).child(label.to_string()).child(div().font_weight(FontWeight::MEDIUM).text_color(rgb(p.text)).child(value));
            let recognised = self.live.recognised().join(", ");
            let head_meta = match state {
                CardState::Ready => imp::clock(seconds),
                _ => match job.filter(|j| j.hearing_rate().is_some()) {
                    Some(j) => ta!("imp-of-left", heard = imp::clock(heard), total = imp::clock(seconds), min = ((j.left() / 60.0).ceil() as u64).max(1)),
                    None => format!("{} / {}", imp::clock(heard), imp::clock(seconds)),
                },
            };
            let bar_color = if state == CardState::Failed { if theme::is_dark() { 0xf0_a0_40 } else { 0xc4_6a_00 } } else { p.accent };
            return Some(
                div()
                    .id("import-card")
                    .occlude()
                    .w(px(520.))
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .px(px(20.))
                    .py(px(18.))
                    .rounded(px(3.))
                    .border_1()
                    .border_color(rgb(p.line))
                    .bg(rgb(p.surface))
                    .shadow(vec![BoxShadow { color: alpha(0, 0.1), offset: point(px(0.), px(10.)), blur_radius: px(30.), spread_radius: px(0.), inset: false }])
                    .text_size(px(13.))
                    .child(div().flex().items_baseline().gap(px(10.)).child(div().flex_1().min_w_0().text_size(px(16.)).font_weight(FontWeight::MEDIUM).child(if state == CardState::Ready { title } else { t("imp-importing-title") })).child(div().flex_none().font_family(theme::MONO).text_size(px(11.5)).text_color(rgb(p.faint)).child(head_meta)))
                    // Blue as far as heard; a stretch that failed in orange where it is in the recording.
                    .child(
                        div()
                            .relative()
                            .h(px(4.))
                            .w_full()
                            .rounded(px(2.))
                            .bg(rgb(p.track))
                            .child(div().h_full().rounded(px(2.)).w(gpui_kit::relative(pct as f32 / 100.0)).bg(rgb(p.accent)))
                            .children(missing.iter().map(|&(_, a, b)| {
                                let (from, to) = ((a / seconds.max(1.0)).clamp(0.0, 1.0) as f32, (b / seconds.max(1.0)).clamp(0.0, 1.0) as f32);
                                div().absolute().top_0().h_full().left(gpui_kit::relative(from)).w(gpui_kit::relative((to - from).max(0.01))).bg(rgb(bar_color))
                            })),
                    )
                    .child(div().flex().flex_wrap().gap(px(18.)).text_color(rgb(p.muted)).child(stat(t("speakers"), speakers.to_string())).child(stat(t("imp-lines"), lines.to_string())).when(!recognised.is_empty(), |d| d.child(stat(t("imp-recognised"), recognised))))
                    .when(state == CardState::Failed, |d| {
                        d.child(
                            desk_warn()
                                .child(div().flex_none().pt(px(2.)).text_color(rgb(orange())).child(icon("ipad/warn").size(px(14.))))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .flex()
                                        .flex_wrap()
                                        .gap_x(px(8.))
                                        .child(first.map(|(_, a, b)| ta!("imp-failed-span-desk", span = imp::span(a, b))).unwrap_or_default())
                                        .child(div().id("import-retry-part").font_weight(FontWeight::MEDIUM).text_color(rgb(p.accent)).cursor_pointer().child(t("imp-retry-part")).on_click(cx.listener(move |this, _, _, cx| retry(this, cx))))
                                        .child(div().id("import-skip-part").font_weight(FontWeight::MEDIUM).text_color(rgb(p.muted)).cursor_pointer().child(t("imp-skip")).on_click(cx.listener(move |this, _, _, cx| skip(this, cx)))),
                                ),
                        )
                    })
                    .when(state == CardState::Ready, |d| {
                        d.child(
                            div()
                                .flex()
                                .gap(px(8.))
                                .child(Quiet::new("import-draw-now").solid().icon("ipad/sparkle", 13.).label(t("imp-draw-board-now")).h(px(32.)).on_click(cx.listener(|this, _, _, cx| this.draw_imported(cx))))
                                .child(button("import-later", t("imp-later")).h(px(32.)).on_click(cx.listener(|this, _, _, cx| this.draw_later(cx)))),
                        )
                    })
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .into_any_element(),
            );
        }
        let segments = 24usize;
        let orange = orange();
        let chunk = |i: usize| -> Hsla {
            let (a, b) = (seconds * i as f64 / segments as f64, seconds * (i + 1) as f64 / segments as f64);
            if missing.iter().any(|(_, x, y)| *x < b && *y > a) {
                rgb(orange).into()
            } else if b <= heard + 0.01 {
                rgb(p.accent).into()
            } else if a < heard {
                alpha(p.accent, 0.45)
            } else {
                alpha(0x7f_7f_7f, 0.22)
            }
        };
        let stat = |label: &str, value: String| div().flex_1().flex().flex_col().gap(px(2.)).px(px(14.)).py(px(11.)).rounded(px(14.)).bg(well()).child(div().text_size(px(12.)).text_color(rgb(p.faint)).child(label.to_string())).child(div().text_size(px(20.)).font_weight(FontWeight::SEMIBOLD).whitespace_nowrap().child(value));
        let badge = match state {
            CardState::Running => spin_ring(pct as f32 / 100.0, 42., 4., true).into_any_element(),
            CardState::Failed => div().flex_none().size(px(42.)).rounded_full().flex().items_center().justify_center().bg(alpha(orange, 0.15)).text_color(rgb(orange)).child(icon("ipad/warn").size(px(19.))).into_any_element(),
            CardState::Ready => div().flex_none().size(px(42.)).rounded_full().flex().items_center().justify_center().bg(alpha(super::people_ui::good(), 0.14)).text_color(rgb(super::people_ui::good())).child(icon("ipad/check").size(px(19.))).into_any_element(),
        };
        let with = if self.uses_apple() { t("imp-with-apple").to_string() } else { ta!("imp-with-pack", language = job.map(|j| j.language.clone()).unwrap_or_default()) };
        let model = self.model_name();
        let draw_min = ((seconds / speed.max(1.0) / 60.0).ceil() as u64).max(1);
        Some(
            super::ipad::glass(div(), true)
                .id("import-card")
                .occlude()
                .w(px(560.))
                .flex()
                .flex_col()
                .gap(px(14.))
                .px(px(24.))
                .py(px(22.))
                .rounded(px(24.))
                .child(div().flex().items_center().gap(px(12.)).child(badge).child(div().flex_1().min_w_0().flex().flex_col().gap(px(2.)).child(div().text_size(px(20.)).font_weight(FontWeight::SEMIBOLD).child(title)).child(div().text_size(px(13.)).text_color(rgb(p.muted)).truncate().child(format!("{file} · {}", imp::clock(seconds))))))
                .when(state != CardState::Ready, |d| {
                    d.child(
                        div()
                            .flex()
                            .items_end()
                            .gap(px(12.))
                            .child(div().text_size(px(34.)).line_height(px(40.)).font_weight(FontWeight::SEMIBOLD).child(format!("{pct}%")))
                            .child(div().pb(px(7.)).text_size(px(14.)).text_color(rgb(p.muted)).child(if state == CardState::Failed { t("imp-rest-carried-on").to_string() } else { left.clone().unwrap_or_default() })),
                    )
                    .child(div().flex().gap(px(2.)).h(px(10.)).children((0..segments).map(|i| div().flex_1().h_full().rounded(px(2.)).bg(chunk(i)))))
                })
                .child(div().flex().gap(px(10.)).child(stat(t("imp-heard-so-far"), imp::clock(heard))).child(stat(t("speakers"), speakers.to_string())).child(stat(t("imp-lines"), lines.to_string())))
                .map(|d| match state {
                    CardState::Running => d.child(div().flex().items_start().gap(px(8.)).text_size(px(12.5)).text_color(rgb(p.faint)).line_height(gpui_kit::relative(1.45)).child(div().flex_none().pt(px(2.)).child(icon("ipad/waveform").size(px(12.)))).child(div().flex_1().min_w_0().child(ta!("imp-carries-on", with = with)))),
                    CardState::Failed => d
                        .child(warn_box(false).child(div().flex_none().pt(px(2.)).text_color(rgb(orange)).child(icon("ipad/warn").size(px(15.)))).child(div().flex_1().min_w_0().child(failed_text.clone().unwrap_or_default())))
                        .child(
                            div()
                                .flex()
                                .gap(px(10.))
                                .child(super::ipad_dialogs::pill("import-retry-part", t("imp-try-again"), Look::Main, Some("ipad/refresh")).h(px(36.)).px(px(15.)).text_size(px(14.)).on_click(cx.listener(move |this, _, _, cx| retry(this, cx))))
                                .child(super::ipad_dialogs::pill("import-skip-part", t("imp-skip"), Look::Plain, None).h(px(36.)).px(px(15.)).text_size(px(14.)).on_click(cx.listener(move |this, _, _, cx| skip(this, cx)))),
                        ),
                    CardState::Ready => d
                        .child(
                            div()
                                .flex()
                                .gap(px(10.))
                                .child(super::ipad_dialogs::pill("import-draw-now", t("imp-draw-board-now"), Look::Main, Some("ipad/sparkle")).px(px(22.)).on_click(cx.listener(|this, _, _, cx| this.draw_imported(cx))))
                                .child(super::ipad_dialogs::pill("import-later", t("imp-later"), Look::Plain, None).px(px(22.)).on_click(cx.listener(|this, _, _, cx| this.draw_later(cx)))),
                        )
                        .child(div().text_size(px(12.5)).text_color(rgb(p.faint)).line_height(gpui_kit::relative(1.45)).child(ta!("imp-draw-note", speed = imp::speed_label(speed), model = model.clone(), min = draw_min))),
                })
                .on_click(|_, _, cx| cx.stop_propagation())
                .into_any_element(),
        )
    }

    /// Put the offer to draw away for now; the meeting's card keeps saying the board is still to draw.
    fn draw_later(&mut self, cx: &mut Context<Self>) {
        self.imports.later.push(self.live.id().to_string());
        cx.notify();
    }

    /// How the open meeting's import stands, for the title: going, with how far and how fast it draws, or done.
    pub(super) fn import_title(&self) -> Option<(String, bool)> {
        if let Some(job) = self.open_import().filter(|j| !j.parts.is_empty() || j.mode == Mode::DrawWhileImporting) {
            let ipad = crate::platform::ipad_layout();
            return Some((
                if job.mode == Mode::DrawWhileImporting && ipad {
                    if job.heard_all && job.parts.is_empty() { t("imp-drawing-board").to_string() } else { ta!("imp-chip-drawn", speed = imp::speed_label(job.shown_speed())) }
                } else {
                    ta!("imp-importing-pct", pct = job.percent())
                },
                true,
            ));
        }
        let info = self.live.import_info();
        let seconds = info["seconds"].as_f64()?;
        if !came_in(&info["state"]) {
            return None;
        }
        Some((ta!("imp-chip-done", dur = imp::clock(seconds), n = self.live.speakers().len()), false))
    }

    /// The pill at the top while an import draws: "Importing · 37%", how long is left, and a stop. Once all is
    /// heard only the drawing is left, and it says so.
    pub(super) fn import_pill(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let job = self.open_import().filter(|j| j.mode == Mode::DrawWhileImporting)?;
        let p = pal();
        let pct = job.percent();
        let drawing = job.heard_all;
        let started = job.meter.speed().is_some();
        let left = if !started { job.phase_said() } else { ta!("imp-min-left", min = ((job.left() / 60.0).ceil() as u64).max(1)) };
        Some(
            super::ipad::glass(div(), false)
                .id("import-pill")
                .occlude()
                .h(px(38.))
                .flex()
                .items_center()
                .gap(px(10.))
                .pl(px(14.))
                .pr(px(8.))
                .rounded_full()
                .child(div().size(px(7.)).rounded_full().bg(rgb(p.accent)).with_animation("import-pill-dot", motion::pulse(), |d, t| d.opacity(t)))
                .child(div().font_family(theme::MONO).text_size(px(13.)).whitespace_nowrap().child(if drawing { t("imp-drawing-board").to_string() } else { ta!("imp-importing-pct", pct = pct) }))
                .child(div().w(px(110.)).h(px(5.)).rounded(px(3.)).bg(alpha(0x7f_7f_7f, 0.25)).child(div().h_full().rounded(px(3.)).bg(rgb(p.accent)).w(gpui_kit::relative(pct as f32 / 100.0))))
                .child(div().text_size(px(12.5)).text_color(rgb(p.faint)).whitespace_nowrap().child(left))
                .child(div().id("import-pill-stop").size(px(26.)).rounded_full().flex().items_center().justify_center().bg(well()).cursor_pointer().child(icon("x").size(px(11.))).on_click(cx.listener(|this, _, _, cx| this.cancel_import(cx))))
                .into_any_element(),
        )
    }

    /// What is said at the top while an import draws (demo 4 · A): how it replays at first, a stretch that could
    /// not be heard, and that it finished.
    pub(super) fn import_notice(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let p = pal();
        let ipad = crate::platform::ipad_layout();
        let here = self.live.id().to_string();
        if self.imports.finished.as_ref().is_some_and(|(id, _, at)| *id != here || at.elapsed() > Duration::from_secs(10)) {
            self.imports.finished = None;
        }
        let job = self.open_import().filter(|j| j.mode == Mode::DrawWhileImporting);
        let missing = job.and_then(|j| j.missing.first().copied()).filter(|_| !self.open_missing().is_empty());
        let (kind, title, sub, act): (&str, String, String, Option<(&'static str, &'static str)>) = if let Some((a, b)) = missing {
            ("warn", ta!("imp-part-failed-title", span = imp::span(a, b)), t("imp-part-failed-sub").to_string(), Some(("import-notice-retry", t("imp-retry-part"))))
        } else if let Some(job) = job.filter(|j| j.started.elapsed() < Duration::from_secs(8) && !j.heard_all) {
            ("fast", ta!("imp-hint-title", speed = imp::speed_label(job.expected)), t("imp-hint-sub").to_string(), None)
        } else if let Some((_, text, _)) = &self.imports.finished {
            ("ok", t("imp-done-title").to_string(), text.clone(), None)
        } else {
            return None;
        };
        let retry = move |this: &mut Self, cx: &mut Context<Self>| {
            if let Some((i, ..)) = this.open_missing().first().copied() {
                this.retry_missing(i, cx);
            }
        };
        if !ipad {
            // The desktop says it in one line at the top of the board.
            return Some(
                div()
                    .id("import-notice")
                    .occlude()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .px(px(14.))
                    .py(px(10.))
                    .rounded(px(3.))
                    .border_1()
                    .border_color(rgb(p.line))
                    .bg(rgb(p.surface))
                    .shadow(vec![BoxShadow { color: alpha(0, 0.08), offset: point(px(0.), px(8.)), blur_radius: px(24.), spread_radius: px(0.), inset: false }])
                    .text_size(px(13.))
                    .whitespace_nowrap()
                    .child(div().text_color(rgb(match kind { "ok" => super::people_ui::good(), "warn" => orange(), _ => p.accent })).child(icon(match kind { "ok" => "ipad/check", "warn" => "ipad/warn", _ => "ipad/fast" }).size(px(14.))))
                    .child(format!("{title} · {sub}"))
                    .when_some(act, |d, (id, label)| d.child(div().id(id).font_weight(FontWeight::MEDIUM).text_color(rgb(p.accent)).cursor_pointer().child(label).on_click(cx.listener(move |this, _, _, cx| retry(this, cx)))))
                    .into_any_element(),
            );
        }
        let (bg, fg): (Hsla, u32) = match kind {
            "ok" => (rgb(0x1f_8a_4c).into(), 0xff_ff_ff),
            "warn" => (rgb(orange()).into(), 0xff_ff_ff),
            _ => (rgb(p.accent).into(), p.paper),
        };
        Some(
            super::ipad::glass(div(), true)
                .id("import-notice")
                .occlude()
                .flex()
                .items_center()
                .gap(px(12.))
                .p(px(10.))
                .pr(px(16.))
                .rounded(px(24.))
                .child(div().flex_none().size(px(34.)).rounded_full().flex().items_center().justify_center().bg(bg).text_color(rgb(fg)).child(icon(match kind { "ok" => "ipad/check", "warn" => "ipad/warn", _ => "ipad/fast" }).size(px(16.))))
                .child(div().flex().flex_col().gap(px(1.)).child(div().text_size(px(14.5)).font_weight(FontWeight::SEMIBOLD).whitespace_nowrap().child(title)).child(div().text_size(px(12.5)).text_color(rgb(p.muted)).whitespace_nowrap().child(sub)))
                .when_some(act, |d, (id, label)| d.child(super::ipad_dialogs::pill(id, label, Look::Plain, None).h(px(36.)).px(px(15.)).text_size(px(14.)).ml(px(6.)).on_click(cx.listener(move |this, _, _, cx| retry(this, cx)))))
                .into_any_element(),
        )
    }

    /// The dock while an import draws: the replay bar, its track striped as far as heard and solid as far as
    /// drawn, with the speeds and Exit. The chosen speed is lit; when the replay goes slower than chosen, it
    /// says how fast it really goes.
    pub(super) fn import_bar(&self, bare: bool, cx: &mut Context<Self>) -> Option<AnyElement> {
        let job = self.open_import()?;
        if job.mode != Mode::DrawWhileImporting {
            return None;
        }
        let p = pal();
        let dark = theme::is_dark();
        let total = job.seconds.max(1.0);
        let (heard, played) = ((job.heard / total).clamp(0.0, 1.0) as f32, (job.playhead / total).clamp(0.0, 1.0) as f32);
        let playing = job.playing;
        let chosen = job.pace.chosen;
        let measured = job.meter.speed();
        let slower = measured.filter(|m| *m < chosen * 0.85);
        let orange = if dark { 0xf0_a0_40 } else { 0xc4_6a_00 };
        let gaps: Vec<(f32, f32)> = job.missing.iter().map(|(a, b)| ((*a / total) as f32, ((*b - *a) / total) as f32)).collect();
        let striped = div().absolute().top_0().left_0().h_full().w(gpui_kit::relative(heard)).rounded(px(3.)).overflow_hidden().bg(alpha(p.accent, 0.22)).child(stripes(alpha(p.accent, 0.35)));
        let knob = if bare { 16. } else { 0. };
        let track = div()
            .relative()
            .flex_1()
            .min_w(px(80.))
            .h(px(if bare { 6. } else { 5. }))
            .rounded(px(if bare { 3. } else { 2. }))
            .bg(if bare { alpha(0x7f_7f_7f, 0.22) } else { rgb(if dark { 0x33_33_33 } else { 0xe8_e8_e4 }).into() })
            .child(striped)
            .child(div().absolute().top_0().left_0().h_full().rounded(px(3.)).w(gpui_kit::relative(played)).bg(rgb(p.accent)))
            .children(gaps.into_iter().map(move |(at, w)| div().absolute().top(px(-2.)).bottom(px(-2.)).left(gpui_kit::relative(at)).w(gpui_kit::relative(w.max(0.004))).rounded(px(2.)).bg(rgb(orange))))
            .when(bare, |d| d.child(div().absolute().top(px(-5.)).left(gpui_kit::relative(played)).ml(px(-knob / 2.)).size(px(knob)).rounded_full().bg(rgb(0xff_ff_ff)).shadow(vec![BoxShadow { color: alpha(0, 0.35), offset: point(px(0.), px(1.)), blur_radius: px(4.), spread_radius: px(0.), inset: false }])));
        // The sound heard or silent, beside the speeds.
        let mute = self.mute_button("import-mute", cx);
        let chips = imp::SPEEDS.iter().map(|&s| {
            let on = (s - chosen).abs() < 0.01;
            let label = match slower {
                Some(m) if on => ta!("imp-auto-speed", speed = imp::speed_label(m)),
                _ => format!("{}×", imp::speed_label(s)),
            };
            div()
                .id(name_id("import-speed", s as u32))
                .flex_none()
                .h(px(if bare { 32. } else { 26. }))
                .px(px(11.))
                .flex()
                .items_center()
                .rounded(px(if bare { 16. } else { 2. }))
                .font_family(theme::MONO)
                .text_size(px(if bare { 13. } else { 12. }))
                .font_weight(FontWeight::SEMIBOLD)
                .whitespace_nowrap()
                .cursor_pointer()
                .map(|d| match (on, bare) {
                    (true, _) => d.bg(rgb(p.accent)).text_color(rgb(p.paper)),
                    (false, true) => d.bg(well()),
                    (false, false) => d.bg(rgb(p.chrome)).border_1().border_color(rgb(p.line)),
                })
                .child(label)
                .on_click(cx.listener(move |this, _, _, cx| {
                    let id = this.live.id().to_string();
                    if let Some(job) = this.imports.jobs.iter_mut().find(|j| j.meeting == id) {
                        job.pace.choose(s);
                    }
                    cx.notify();
                }))
        });
        let toggle = cx.listener(|this, _, _, cx| {
            let id = this.live.id().to_string();
            if let Some(job) = this.imports.jobs.iter_mut().find(|j| j.meeting == id) {
                job.playing = !job.playing;
            }
            cx.notify();
        });
        let time = format!("{} / {}", imp::clock(job.playhead), imp::clock(job.seconds));
        if !bare {
            // The desktop's compact bar (demo 4 · A, desktop): square corners, a hairline, small controls.
            return Some(
                div()
                    .id("import-bar")
                    .occlude()
                    .w(px(640.))
                    .max_w(gpui_kit::relative(0.9))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .px(px(8.))
                    .py(px(6.))
                    .rounded(px(3.))
                    .border_1()
                    .border_color(rgb(p.line))
                    .bg(rgb(p.surface))
                    .shadow(vec![BoxShadow { color: alpha(0, 0.07), offset: point(px(0.), px(6.)), blur_radius: px(20.), spread_radius: px(0.), inset: false }])
                    .child(div().id("import-play").flex_none().size(px(30.)).rounded(px(2.)).flex().items_center().justify_center().bg(rgb(p.strong)).text_color(rgb(p.on_strong)).cursor_pointer().child(icon(if playing { "pause" } else { "play" }).size(px(13.))).on_click(toggle))
                    .child(div().flex_none().font_family(theme::MONO).text_size(px(11.5)).text_color(rgb(p.faint)).child(time))
                    .child(track)
                    .child(mute)
                    .children(chips)
                    .child(button("import-exit", t("imp-exit")).h(px(32.)).on_click(cx.listener(|this, _, _, cx| this.stop_import_drawing(cx))))
                    .into_any_element(),
            );
        }
        Some(
            div()
                .id("import-bar")
                .occlude()
                .w_full()
                .h(px(60.))
                .flex()
                .items_center()
                .gap(px(10.))
                .child(div().id("import-play").flex_none().size(px(44.)).rounded_full().flex().items_center().justify_center().bg(rgb(p.text)).text_color(rgb(p.paper)).cursor_pointer().child(icon(if playing { "pause" } else { "play" }).size(px(17.))).on_click(toggle))
                .child(div().flex_none().font_family(theme::MONO).text_size(px(12.5)).text_color(rgb(p.muted)).whitespace_nowrap().child(time))
                .child(track)
                .child(mute)
                .children(chips)
                .child(div().id("import-exit").flex_none().h(px(40.)).px(px(16.)).flex().items_center().rounded_full().bg(well()).text_size(px(14.5)).font_weight(FontWeight::MEDIUM).cursor_pointer().child(t("imp-exit")).on_click(cx.listener(|this, _, _, cx| this.stop_import_drawing(cx))))
                .into_any_element(),
        )
    }

    /// The meeting card on the meetings page while its recording is imported: how far, and what it is doing.
    pub(super) fn import_badge(&self, meeting: &str) -> Option<String> {
        let job = self.import_of(meeting)?;
        Some(if job.queued { t("imp-waiting").to_string() } else { ta!("imp-sub-importing", min = ((job.left() / 60.0).ceil() as u64).max(1)) })
    }

    /// How far a meeting's import has been heard, 0 to 1, and whether a stretch of it failed: for its card.
    pub(super) fn import_progress(&self, meeting: &str) -> Option<(f32, bool)> {
        let job = self.import_of(meeting)?;
        // Drawing on screen, as far as the replay is, as its chip says; otherwise as far as heard.
        let share = if job.mode == Mode::DrawWhileImporting && self.live.id() == meeting { job.percent() as f64 / 100.0 } else { job.heard / job.seconds.max(1.0) };
        Some(((share as f32).clamp(0.0, 1.0), !job.missing.is_empty()))
    }

    /// The import menu on the meetings page and in the sidebar: a recording, or a document or image.
    pub(super) fn import_menu_rows(&self) -> Vec<super::ipad_dialogs::MenuRow> {
        use super::ipad_dialogs::MenuRow;
        // The iPad says what each is for, its icon at the right; the desktop names the files, its icon at the left.
        let ipad = crate::platform::ipad_layout();
        let recording = MenuRow::new(t("imp-menu-recording"), |w, window, cx| w.pick_recordings(window, cx)).glyph("ipad/audio").sub(if ipad { t("imp-menu-recording-sub") } else { t("imp-menu-recording-files") });
        let document = MenuRow::new(t("imp-menu-document"), |w, _, cx| w.pick_import_file(cx)).glyph("ipad/file").sub(t("imp-menu-document-sub")).apart();
        if ipad {
            vec![recording.icon_right(), document.icon_right()]
        } else {
            vec![recording, document]
        }
    }

    /// An import said over the meetings page (demo 3 · B): going on in the background with a way to see it, or
    /// done, with a way to open it. A finished one is said for a few seconds.
    pub(super) fn import_toast(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.imports.toast.as_ref().is_some_and(|t| t.at.elapsed() > Duration::from_secs(8)) {
            self.imports.toast = None;
        }
        let p = pal();
        let (id, kind, title, sub, act) = match self.imports.toast.clone() {
            Some(done) => (done.meeting, if done.failed { "warn" } else { "ok" }, done.title, done.sub, if done.failed { t("imp-retry") } else { t("imp-open") }),
            None => {
                let job = self.imports.jobs.iter().find(|j| !j.parts.is_empty() && !j.queued)?;
                (job.meeting.clone(), "go", ta!("imp-bg-title", name = job.title.clone()), t("imp-bg-sub").to_string(), t("imp-show"))
            }
        };
        let (bg, fg): (Hsla, u32) = match kind {
            "ok" => (rgb(0x1f_8a_4c).into(), 0xff_ff_ff),
            "warn" => (rgb(orange()).into(), 0xff_ff_ff),
            _ => (rgb(p.accent).into(), p.paper),
        };
        let main = kind == "ok";
        Some(
            super::ipad::glass(div(), true)
                .id("import-toast")
                .occlude()
                .flex()
                .items_center()
                .gap(px(12.))
                .p(px(10.))
                .pl(px(12.))
                .rounded(px(24.))
                .child(div().flex_none().size(px(34.)).rounded_full().flex().items_center().justify_center().bg(bg).text_color(rgb(fg)).child(icon(match kind { "ok" => "ipad/check", "warn" => "ipad/warn", _ => "ipad/import" }).size(px(16.))))
                .child(div().flex().flex_col().gap(px(1.)).child(div().text_size(px(14.5)).font_weight(FontWeight::SEMIBOLD).whitespace_nowrap().child(title)).child(div().text_size(px(12.5)).text_color(rgb(p.muted)).whitespace_nowrap().child(sub)))
                .child(super::ipad_dialogs::pill("import-toast-open", act, if main { Look::Main } else { Look::Plain }, None).h(px(36.)).px(px(15.)).text_size(px(14.)).ml(px(6.)).on_click(cx.listener(move |this, _, _, cx| {
                    this.imports.toast = None;
                    this.open_meeting(&id, cx);
                    this.panel = Panel::Transcript;
                    cx.notify();
                })))
                .into_any_element(),
        )
    }

    /// The transcript's line for a missing stretch: its span, and Retry.
    pub(super) fn missing_retry(&self, i: usize, line: &serde_json::Value, cx: &mut Context<Self>) -> Option<AnyElement> {
        line["missing"].as_array()?;
        if line["skipped"].as_bool().unwrap_or(false) {
            return None;
        }

        let retrying = line["retrying"].as_bool().unwrap_or(false);
        Some(
            div()
                .id(name_id("missing-retry", i))
                .mt(px(4.))
                .flex()
                .items_center()
                .gap(px(6.))
                .text_size(px(12.5))
                .text_color(rgb(orange()))
                .when(!retrying, |d| d.cursor_pointer().on_click(cx.listener(move |this, _, _, cx| this.retry_missing(i, cx))))
                .child(icon("refresh").size(px(12.)))
                .child(if retrying { t("imp-retrying") } else { t("imp-retry") })
                .into_any_element(),
        )
    }
}

/// What the progress card is showing.
#[derive(Clone, Copy, PartialEq)]
enum CardState {
    Running,
    Failed,
    Ready,
}

/// An import that finished, said over the meetings page.
#[derive(Clone)]
pub(super) struct Finished {
    pub(super) meeting: String,
    pub(super) title: String,
    pub(super) sub: String,
    pub(super) failed: bool,
    pub(super) at: Instant,
}

/// Diagonal stripes across a track, for the part that is heard.
fn stripes(color: Hsla) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let h = f32::from(bounds.size.height);
            let w = f32::from(bounds.size.width);
            let mut x = -h;
            while x < w {
                let mut pb = PathBuilder::fill();
                let o = bounds.origin;
                pb.move_to(o + point(px(x), px(h)));
                pb.line_to(o + point(px(x + h), px(0.)));
                pb.line_to(o + point(px(x + h + 5.), px(0.)));
                pb.line_to(o + point(px(x + 5.), px(h)));
                pb.close();
                if let Ok(path) = pb.build() {
                    window.paint_path(path, Background::from(color));
                }
                x += 10.;
            }
        },
    )
    .absolute()
    .size_full()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A recording the audio crate could not read says what to do, in the language shown, from the error as kept: a
    /// meeting saved before (the list cuts a long reason at 160 characters) reads the same. Any other failure is shown
    /// as it was kept: a file not opened, a break while reading, a part, a model, a stop, an older wording, none.
    #[test]
    fn only_a_recording_that_could_not_be_read_is_said_in_the_language_shown() {
        for error in [
            "reading the recording's format: unsupported feature: core (probe): no suitable format reader found",
            "reading the recording's format: malformed stream: riff: invalid riff form",
            "  no sound in the file\n",
            "the file does not say its sample rate",
            "this kind of sound cannot be read: unsupported codec: core (codec):unsupported codec",
            "reading the recording's format: unsupported feature: core (probe): no suitable form…",
        ] {
            assert!(unreadable_recording(error), "{error}");
            assert_eq!(import_error_shown(error), crate::i18n::t("import-recording-unreadable"), "{error}");
        }
        for error in [
            "opening /tmp/a.wav: No such file or directory (os error 2)",
            "reading the recording: io error: unexpected end",
            "reading audio.wav: Invalid data found when processing input",
            "it stopped unexpectedly; try importing it again.",
            "the import stopped unexpectedly",
            "the board model did not start: out of memory",
            "a stretch could not be heard: no sound in the file",
            "no sound in the filename",
            "reading the recording's format settings failed",
            "",
        ] {
            assert!(!unreadable_recording(error), "{error}");
            assert_eq!(import_error_shown(error), error, "kept as it was");
        }
    }

    #[test]
    fn a_final_pass_ends_by_its_own_stamp_and_is_asked_again_when_its_board_was_dropped() {
        // Ended under the stamp it was asked under: done, on screen or not.
        assert_eq!(final_pass_after(4, 4, true), Some(true));
        // The board was opened again meanwhile, as on another page or after leaving and coming back: the pass's board
        // was thrown away, so the import asks again rather than waiting for an end that names the new stamp.
        assert_eq!(final_pass_after(4, 6, true), None);
        // Off screen, the job ends without drawing.
        assert_eq!(final_pass_after(4, 6, false), Some(true));
    }

    fn said(start: f64) -> Item {
        Item::Heard(Sentence { text: format!("at {start}"), voiceprint: None, asr_ms: 0, ended: Instant::now(), start, seconds: 1.0, engine: alcyo_audio::Engine::SenseVoice, slot: None, also: vec![], utterance: 0 })
    }

    fn names(pending: &VecDeque<Item>) -> Vec<String> {
        pending
            .iter()
            .map(|i| match i {
                Item::Heard(s) => s.text.clone(),
                Item::Part(n, ..) => format!("part {n}"),
                Item::Gap(a, _) => format!("gap {a}"),
                Item::Kept(i, _) => format!("kept {i}"),
            })
            .collect()
    }

    #[test]
    fn only_an_import_that_came_in_is_shown_as_imported() {
        use serde_json::json;
        assert!(came_in(&json!("done")) && came_in(&json!("later")));
        assert!(!came_in(&json!("failed")) && !came_in(&json!("stopped")) && !came_in(&json!("importing")) && !came_in(&json!(null)));
    }

    #[test]
    fn apple_is_said_to_hear_only_where_it_is() {
        // Linux or Windows: no helper. No pack: nothing hears, whatever systemSpeech says; a pack: the pack.
        assert!(!apple_hears(false, false, false) && !apple_hears(false, true, false) && !apple_hears(false, true, true));
        assert!(!something_hears(false, false));
        assert!(something_hears(false, true));
        // A Mac or the iPad: Apple when chosen, or as the fallback with no pack; the pack otherwise.
        assert!(apple_hears(true, true, true) && apple_hears(true, false, false) && !apple_hears(true, false, true));
        assert!(something_hears(true, false));
    }

    #[test]
    fn the_pack_offered_is_the_one_the_languages_ticked_need() {
        assert_eq!(pack_to_offer(&["zh", "en"]), ("中文", Pack::Zh));
        assert_eq!(pack_to_offer(&["en"]), ("English", Pack::En));
        assert_eq!(pack_to_offer(&["ja"]), ("日本語", Pack::Ja));
        // Korean has no pack of its own: Chinese's, as with nothing ticked.
        assert_eq!(pack_to_offer(&["ko"]), ("中文", Pack::Zh));
        assert_eq!(pack_to_offer(&[]), ("中文", Pack::Zh));
    }

    #[test]
    fn markers_come_before_their_own_lines() {
        // Three recordings joined: a marker for each, the first one's too.
        let mut pending: VecDeque<Item> = [Item::Part(1, "a.m4a".into(), 0.0), Item::Part(2, "b.mp3".into(), 67.0), Item::Part(3, "c.wav".into(), 101.0)].into_iter().collect();
        for start in [0.0, 3.0, 70.0, 67.0, 40.0, 102.0] {
            let at = place(&pending, start);
            pending.insert(at, said(start));
        }
        assert_eq!(names(&pending), ["part 1", "at 0", "at 3", "at 40", "part 2", "at 67", "at 70", "part 3", "at 102"]);
        let at = place(&pending, 50.0);
        pending.insert(at, Item::Gap(50.0, 60.0));
        assert_eq!(names(&pending)[4], "gap 50");
    }

    #[test]
    fn a_marker_waits_for_a_line_after_it() {
        let mut pending: VecDeque<Item> = [Item::Part(2, "b.mp3".into(), 67.0), Item::Part(3, "c.wav".into(), 101.0)].into_iter().collect();
        // Heard past both, but no line of theirs yet: the lines before may still come.
        assert!(!ready(&pending, 120.0, false));
        assert!(ready(&pending, 120.0, true), "all heard: nothing more comes");
        pending.insert(1, said(68.0));
        assert!(ready(&pending, 120.0, false));
        assert!(!ready(&pending, 60.0, false), "not reached yet");
        assert!(!ready(&VecDeque::new(), 10.0, true));
    }
}
