//! Voice packs: the speech models no longer come with the app (only the voice detector and the meeting search model
//! do); the person picks the languages their meetings use and those packs download together in the background
//! (alcyo_models::voice). Here is what the window keeps of them and shows:
//!
//! - the first run's question, a page of its own on the desktop and a step of the iPad's first run (onboarding.rs),
//!   pre-ticked by the system's language, with the total, the free space, and the way out (Later, or Apple's
//!   recognizer on a Mac and the iPad);
//! - the download's progress on that page or step, then in a sidebar row with a popover (desktop) or a sheet (iPad);
//! - what happens when listening starts before a pack that hears is here: Apple's recognizer listens meanwhile on a
//!   Mac and the iPad, and elsewhere a note says so and can start listening by itself once it is;
//! - the packs that came with the person's old package downloading again after an update, said once;
//! - Settings › Speech's rows (download, delete, progress), Storage's, and the switches that need a pack.
//!
//! A pack that arrives while listening is not switched to; it hears from the next time listening starts. Updates to
//! a pack download by themselves. A child of `app`.

use super::*;
use alcyo_models::voice::{self, Choice, Got, Pack, Places, Status};
use gpui_kit::{AnyElement, ElementId, FontWeight};

/// The least a pack's track keeps in a download's list when its name and status take the row.
const PACK_TRACK_MIN: f32 = 24.;
/// The least a voice pack's name and what it is are given in Settings on the desktop, before what is beside them
/// goes on to a line of its own: a few words of the small type a line.
const PACK_WORDS_MIN: f32 = 200.;
/// How long a short note over the dock stays.
const NOTE_FOR: Duration = Duration::from_secs(6);
/// How long "ready" stays in the sidebar row after the last pack arrived.
const READY_FOR: Duration = Duration::from_secs(8);
/// How long the word about packs coming back after an update stays.
const TOLD_FOR: Duration = Duration::from_secs(14);

/// A note over the dock about listening and the packs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Note {
    /// Nothing can hear yet; the packs are downloading (Linux, Windows).
    Waiting,
    /// Apple's recognizer listens until the packs are here (a Mac, the iPad).
    Apple,
    /// A pack that hears arrived and listening started by itself.
    ReadyListening,
    /// The packs arrived while Apple's recognizer listened: they hear from the next start.
    ReadyNext,
    /// The download stopped, so nothing can hear.
    Stopped,
    /// No pack was chosen, so nothing can hear.
    NoneYet,
    /// Telling speakers apart is on, but its pack (the speaker and diarization models) is not downloaded: every line
    /// is heard, nobody is told apart until it is here (TestFlight 0.36.0).
    NoSpeakers,
}

/// What a tap on the iPad's note itself does, away from its buttons.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum NoteTap {
    /// The Voice packs sheet, for a download there is to show: coming, stopped, or arrived.
    Sheet,
    /// Settings › Speech, where packs are chosen: none is, so there is no download to show.
    Speech,
    Nothing,
}

/// What a tap on `note` does: the sheet only where there is a download to show in it; with no pack chosen, the place
/// to choose one; for the speakers' pack, the sheet only once it is coming (`spk_coming`), its own button before.
pub(super) fn note_tap(note: Note, spk_coming: bool) -> NoteTap {
    match note {
        Note::Waiting | Note::Apple | Note::Stopped | Note::ReadyListening | Note::ReadyNext => NoteTap::Sheet,
        Note::NoneYet => NoteTap::Speech,
        Note::NoSpeakers if spk_coming => NoteTap::Sheet,
        Note::NoSpeakers => NoteTap::Nothing,
    }
}

/// Whether the Voice packs sheet has anything to say: packs wanted, a download under way, or one that stopped. With
/// none of these, "ready" would be said of nothing (no pack chosen, none here), so it does not open.
pub(super) fn sheet_has_something(wanted: usize, under_way: bool, failed: bool) -> bool {
    wanted > 0 || under_way || failed
}

struct Job {
    events: Receiver<voice::Event>,
    cancel: Arc<AtomicBool>,
    got: Got,
    /// What it was started for: what was still to come then.
    asked: Vec<Pack>,
}

/// Whether a download that ended left behind what it was for: a pack it was asked for (`asked`) or fetched that is
/// still missing (`still`). Then it stops with Retry, rather than starting again every pump; even a download that
/// planned nothing for what it was asked (24 s, 188 starts, no request). What was asked for while it went
/// is not its own, and the next one fetches it.
fn ended_short(asked: &[Pack], fetched: &[Pack], still: &[Pack]) -> bool {
    still.iter().any(|p| asked.contains(p) || fetched.contains(p))
}

pub(super) struct Packs {
    pub(super) places: Places,
    pub(super) choice: Choice,
    status: Vec<(Pack, Status)>,
    job: Option<Job>,
    /// A download cancelled (or its pack deleted) whose thread has not yet said it stopped: no other starts until
    /// it has, so two never write the same files.
    stopping: Option<Job>,
    /// How far the last download got, kept while it is paused or stopped.
    got: Option<Got>,
    /// Why the last download stopped: it is not tried again by itself until Retry.
    pub(super) failed: Option<String>,
    pub(super) paused: bool,
    /// The source to use first on the next attempt, when the person asked for one.
    prefer: Option<&'static str>,
    /// The first run's question is being asked, and what is ticked in it.
    pub(super) asking: bool,
    pub(super) ticks: Vec<Pack>,
    /// The page or step shows the download, after Download was pressed.
    pub(super) showing_progress: bool,
    /// Free bytes where the packs go, and when that was looked at.
    free: Option<(u64, Instant)>,
    /// Listening starts by itself once a pack that hears is here.
    pub(super) armed: bool,
    pub(super) note: Option<(Note, Instant)>,
    /// A pack arrived while listening: the recognizers are loaded again at the next start.
    reload: bool,
    /// The details are open: the popover by the sidebar row, or the iPad's sheet.
    pub(super) details: bool,
    /// When the last download finished, for the row to say so a while.
    ready_at: Option<Instant>,
    /// Whether the last download finished bringing back the packs of the old package.
    restored: bool,
    /// When the one-time word about packs coming back after an update was first shown.
    told_at: Option<Instant>,
    /// Each pack's state as shown, held steady: a download that ends and starts again, or a row between one file
    /// and the next, would otherwise flicker between "Connecting…", "Starting…" and the bytes.
    shown: std::cell::RefCell<Vec<(Pack, crate::motion::Held<PackState>)>>,
}

impl Packs {
    /// What was chosen before, or, the first time, whether to ask: someone updating from a version that came with
    /// its speech models gets those back without being asked (`used_before`, `variant` of the old package when it is
    /// still known), nothing if they listened with Apple's recognizer.
    pub(super) fn new(places: Places, used_before: bool, apple: bool, variant: Option<String>, language: &str, locale: &str) -> Self {
        let choice = match Choice::load(&places.packs) {
            Some(choice) => choice,
            None => match voice::after_update(used_before, apple, variant.as_deref(), language) {
                Some(packs) => {
                    let wanted = voice::closed(&packs);
                    let restoring: Vec<Pack> = wanted.iter().copied().filter(|p| !places.status(*p).usable()).collect();
                    let choice = Choice { wanted, decided: true, told: restoring.is_empty(), restoring };
                    if let Err(e) = choice.save(&places.packs) {
                        eprintln!("{e:#}");
                    }
                    choice
                }
                None => Choice::default(),
            },
        };
        let status: Vec<(Pack, Status)> = Pack::ALL.iter().map(|p| (*p, places.status(*p))).collect();
        // A checkout carries every model: nothing to ask, unless asked to show it (ALCYO_VOICE_PACKS=ask).
        let forced = std::env::var("ALCYO_VOICE_PACKS").is_ok_and(|v| v == "ask");
        let asking = forced || !choice.decided && !status.iter().any(|(_, s)| *s == Status::BuiltIn);
        Self {
            places,
            choice,
            status,
            job: None,
            stopping: None,
            got: None,
            failed: None,
            paused: false,
            prefer: None,
            asking,
            ticks: voice::preset(locale),
            showing_progress: false,
            free: None,
            armed: false,
            note: None,
            reload: false,
            details: false,
            ready_at: None,
            restored: false,
            told_at: None,
            shown: Default::default(),
        }
    }

    pub(super) fn status(&self, pack: Pack) -> Status {
        self.status.iter().find(|(p, _)| *p == pack).map_or(Status::Missing, |(_, s)| *s)
    }

    pub(super) fn usable(&self, pack: Pack) -> bool {
        self.status(pack).usable()
    }

    /// Whether a pack that recognizes speech is here.
    pub(super) fn hears(&self) -> bool {
        [Pack::Zh, Pack::En, Pack::Ja].into_iter().any(|p| self.usable(p))
    }

    fn refresh(&mut self) {
        self.status = Pack::ALL.iter().map(|p| (*p, self.places.status(*p))).collect();
    }

    /// The download now, or how far the last one got while it is paused or stopped.
    pub(super) fn got(&self) -> Option<&Got> {
        self.job.as_ref().map(|j| &j.got).or(self.got.as_ref())
    }

    /// Whether the packs are under way in any sense: downloading, paused or stopped part way, or resumed and about
    /// to carry on (the paused download still letting go of its files, the next one not yet started).
    pub(super) fn under_way(&self) -> bool {
        self.job.is_some()
            || (self.paused || self.failed.is_some()) && self.got.is_some()
            || (self.got.is_some() || self.stopping.is_some()) && self.choice.decided && !self.to_fetch().is_empty()
    }

    /// Whether every pack asked for is here and nothing is going on: only then is it "ready". Never from a
    /// download that has merely ended, nor from an empty one, so a resume never shows "ready" on its way.
    pub(super) fn all_here(&self) -> bool {
        !self.under_way() && self.failed.is_none() && self.to_fetch().is_empty()
    }

    /// The download as shown: the one under way, the last one's progress, or, before either says anything,
    /// the packs still to fetch with nothing counted yet.
    pub(super) fn shown_got(&self) -> Got {
        self.got().cloned().unwrap_or_else(|| Got { packs: self.to_fetch().iter().map(|p| (*p, 0, p.size())).collect(), ..Default::default() })
    }

    /// The wanted packs not here as the catalogue has them.
    fn to_fetch(&self) -> Vec<Pack> {
        self.choice.wanted.iter().copied().filter(|p| !matches!(self.status(*p), Status::Downloaded | Status::BuiltIn)).collect()
    }

    fn save(&self) {
        if let Err(e) = self.choice.save(&self.places.packs) {
            eprintln!("{e:#}");
        }
    }

    /// Free bytes where the packs go, looked at again every few seconds.
    pub(super) fn free(&mut self) -> Option<u64> {
        // To try the low-space state without filling a disk: the free bytes to pretend.
        if let Some(free) = std::env::var("ALCYO_PACKS_FREE").ok().and_then(|v| v.parse().ok()) {
            return Some(free);
        }
        if self.free.is_none_or(|(_, at)| at.elapsed() > Duration::from_secs(5)) {
            let dir = self.places.packs.ancestors().find(|d| d.exists()).map(std::path::Path::to_path_buf).unwrap_or_default();
            self.free = alcyo_models::free_space(&dir).ok().map(|f| (f, Instant::now()));
        }
        self.free.map(|(f, _)| f)
    }

    /// Whether `bytes` more fit on the disk, leaving the downloader's margin.
    pub(super) fn fits(&mut self, bytes: u64) -> bool {
        self.free().is_none_or(|free| bytes + voice::SPACE_MARGIN <= free)
    }

    /// Where one pack is: what every place that offers it shows (Settings › Speech, a person's voice card, the
    /// Speakers switch, the import sheet), so they all agree, whichever started it.
    ///
    /// Held steady as shown: a pack goes back to waiting only once that has lasted, so nothing blinks.
    pub(super) fn state(&self, pack: Pack) -> PackState {
        let now = pack_state(pack, self.status(pack), self.choice.wanted.contains(&pack), self.job.as_ref().map(|j| &j.got), self.got.as_ref(), self.paused, self.failed.is_some());
        let mut shown = self.shown.borrow_mut();
        let held = match shown.iter_mut().find(|(p, _)| *p == pack) {
            Some((_, held)) => held,
            None => {
                shown.push((pack, crate::motion::Held::new(now)));
                &mut shown.last_mut().expect("just pushed").1
            }
        };
        held.update(now, Instant::now(), |_, now| !matches!(now, PackState::Waiting { .. }))
    }

    /// Whether a pack's state waits to be shown, so the window looks again in a moment.
    pub(super) fn settling(&self) -> bool {
        self.shown.borrow().iter().any(|(_, held)| held.settling())
    }

    /// The share of the download done, as a whole percent.
    pub(super) fn percent(&self) -> u32 {
        self.got().map_or(0, |g| (g.share() * 100.0).floor() as u32)
    }
}

/// Where one pack is, from whichever place it was asked for in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PackState {
    /// Here and usable (an outdated pack too, until its update is fetching).
    Here,
    /// In the download under way: bytes here of bytes in all.
    Downloading { here: u64, total: u64 },
    /// Asked for, and fetched after `after`, the pack downloading now; none when nothing is downloading yet (a
    /// stopped download letting go of its files, or the next one about to start).
    Waiting { after: Option<Pack> },
    /// Asked for; the download was paused.
    Paused { here: u64, total: u64 },
    /// Asked for; the download stopped on an error, until Retry.
    Failed { here: u64, total: u64 },
    /// Not here and not asked for: offered with Download.
    Missing,
}

impl PackState {
    /// Asked for and not here yet, in any sense: a place that offers the pack shows how it is going, not Download.
    pub(super) fn under_way(self) -> bool {
        !matches!(self, PackState::Here | PackState::Missing)
    }
}

/// The pack a download is fetching now: packs come one after another, so the first not yet complete.
/// Whether nothing can hear and nothing is on its way: no pack that recognizes speech, no recognizer of the system's,
/// none downloading or wanted, and no download stopped part way (which says so itself, with its retry).
pub(super) fn needs_pack(hears: bool, system: bool, coming: bool, stopped: bool) -> bool {
    !hears && !system && !coming && !stopped
}

pub(super) fn fetching_now(got: &Got) -> Option<Pack> {
    got.packs.iter().find(|(_, here, total)| here < total).map(|(pack, ..)| *pack)
}

/// What a row of a download's list says while its pack has no bytes yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Before {
    /// Its turn has come: the sources are being raced or the first bytes are on their way.
    Connecting,
    /// It comes after this pack, which is downloading.
    After(Pack),
}

/// [`Before`] for `pack` in the download `got`.
pub(super) fn before(got: &Got, pack: Pack) -> Before {
    match fetching_now(got) {
        Some(now) if now != pack => Before::After(now),
        _ => Before::Connecting,
    }
}

/// Whether the `i`th of a list of packs is Live captions with Chinese, whose captions they are, just above it: set in
/// under it then. Alone in its list (Chinese on this iPad, the captions still to get) it stands at the list's edge.
pub(super) fn under_chinese(list: &[Pack], i: usize) -> bool {
    list.get(i) == Some(&Pack::Live) && i > 0 && list.get(i - 1) == Some(&Pack::Zh)
}

/// What a pack waiting its turn says: after which pack, or starting.
pub(super) fn waiting_said(after: Option<Pack>) -> String {
    match after {
        Some(pack) => ta!("vp-after", pack = pack_name(pack)),
        None => t("vp-starting").to_string(),
    }
}

/// What a row of a download's list says while its pack has no bytes yet.
fn before_said(got: &Got, pack: Pack) -> String {
    match before(got, pack) {
        Before::Connecting => t("vp-connecting").to_string(),
        Before::After(now) => waiting_said(Some(now)),
    }
}

/// [`Packs::state`] from its parts: the pack's status on disk, whether it is wanted, the download under way and
/// the last one's progress, and whether that was paused or failed.
pub(super) fn pack_state(pack: Pack, status: Status, wanted: bool, now: Option<&Got>, last: Option<&Got>, paused: bool, failed: bool) -> PackState {
    let of = |g: Option<&Got>| g.and_then(|g| g.packs.iter().find(|(q, ..)| *q == pack).map(|(_, here, total)| (*here, *total))).filter(|(here, total)| here < total);
    let fetching = of(now);
    let active = now.and_then(fetching_now);
    if fetching.is_none() && status.usable() {
        return PackState::Here;
    }
    if fetching.is_none() && !wanted {
        return PackState::Missing;
    }
    let (here, total) = fetching.or(of(last)).unwrap_or((0, pack.size()));
    if paused {
        PackState::Paused { here, total }
    } else if failed && now.is_none() {
        PackState::Failed { here, total }
    } else if fetching.is_some() && active == Some(pack) {
        PackState::Downloading { here, total }
    } else {
        // In the download after another pack, or asked for while one goes: after the pack downloading now.
        PackState::Waiting { after: active.filter(|a| *a != pack) }
    }
}

/// A size as the packs show it: whole megabytes, or gigabytes to two places. A few bytes are "1 MB", never
/// "0 MB"; a size of nothing is not shown at all (see [`of_said`] and [`here_said`]).
pub(super) fn mb(bytes: u64) -> String {
    let mb = bytes as f64 / 1e6;
    if mb >= 1000.0 {
        format!("{:.2} GB", mb / 1000.0)
    } else {
        format!("{} MB", if bytes > 0 { (mb.round() as u64).max(1) } else { 0 })
    }
}

/// How much of how much a download has, as its heading says it: only the total while nothing is counted yet,
/// and nothing at all while not even that is known. Never "0 MB".
pub(super) fn of_said(done: u64, total: u64) -> String {
    match (done, total) {
        (_, 0) => String::new(),
        (0, total) => mb(total),
        (done, total) => ta!("vp-of", done = mb(done.min(total)), total = mb(total)),
    }
}

/// "here / total" as a pack's row says it, by the same rule as [`of_said`].
pub(super) fn here_said(here: u64, total: u64) -> String {
    match (here, total) {
        (_, 0) => String::new(),
        (0, total) => mb(total),
        (here, total) => format!("{} / {}", mb(here.min(total)), mb(total)),
    }
}

pub(super) fn pack_name(pack: Pack) -> &'static str {
    match pack {
        Pack::Zh => t("vp-zh-name"),
        Pack::Live => t("vp-live-name"),
        Pack::En => t("vp-en-name"),
        Pack::Ja => t("vp-ja-name"),
        Pack::Spk => t("vp-spk-name"),
    }
}

pub(super) fn pack_tag(pack: Pack) -> &'static str {
    match pack {
        Pack::Zh => t("vp-zh-tag"),
        Pack::Live => t("vp-live-tag"),
        Pack::En => t("vp-en-tag"),
        Pack::Ja => t("vp-ja-tag"),
        Pack::Spk => t("vp-spk-tag"),
    }
}

pub(super) fn pack_hint(pack: Pack) -> &'static str {
    match pack {
        Pack::Zh => t("vp-zh-hint"),
        Pack::Live => t("vp-live-hint"),
        Pack::En => t("vp-en-hint"),
        Pack::Ja => t("vp-ja-hint"),
        Pack::Spk => t("vp-spk-hint"),
    }
}

/// The pack a recognition language needs: "zh-CN", "en-US", "ja-JP"; none for automatic.
pub(super) fn pack_for_language(code: &str) -> Option<Pack> {
    match code {
        "zh-CN" => Some(Pack::Zh),
        "en-US" => Some(Pack::En),
        "ja-JP" => Some(Pack::Ja),
        _ => None,
    }
}

/// Where a download comes from, as said: the mirror is the official channel, never named by its host.
fn source_name(source: &str) -> String {
    if source == "Alcyo" { t("vp-official").to_string() } else { source.to_string() }
}

/// How long the rest will take, roughly.
fn time_left(got: &Got) -> Option<String> {
    if got.speed == 0 {
        return None;
    }
    let seconds = got.total().saturating_sub(got.done()) / got.speed;
    Some(if seconds < 60 { ta!("vp-seconds", n = (seconds.max(1) as f64 / 5.0).ceil() as u64 * 5) } else { ta!("vp-minutes", n = seconds.div_ceil(60)) })
}

fn speed(got: &Got) -> Option<String> {
    (got.speed > 0).then(|| if got.speed < 1_000_000 { format!("{} KB/s", got.speed / 1000) } else { format!("{:.1} MB/s", got.speed as f64 / 1e6) })
}

/// A ring that fills as `share` goes from 0 to 1, `size` across.
pub(super) fn ring(share: f32, size: f32, color: u32) -> impl IntoElement {
    let track = pal().track;
    let width = if size >= 40.0 { 5.0 } else if size >= 22.0 { 2.5 } else { 2.0 };
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let center = bounds.center();
            let r = f32::from(bounds.size.width.min(bounds.size.height)) / 2.0 - width / 2.0 - 0.5;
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
            let top = -std::f32::consts::FRAC_PI_2;
            if let Some(path) = arc(top, top + std::f32::consts::TAU) {
                window.paint_path(path, Background::from(rgb(track)));
            }
            let share = share.clamp(0.0, 1.0);
            if share > 0.0 {
                if let Some(path) = arc(top, top + std::f32::consts::TAU * share) {
                    window.paint_path(path, Background::from(rgb(color)));
                }
            }
        },
    )
    .flex_none()
    .size(px(size))
}

/// A bar that fills as `share` goes from 0 to 1.
pub(super) fn bar(share: f32, h: f32, color: u32) -> gpui_kit::Div {
    div().h(px(h)).w_full().rounded(px(h / 2.0)).bg(rgb(pal().track)).child(div().h_full().rounded(px(h / 2.0)).w(gpui_kit::relative(share.clamp(0.0, 1.0))).bg(rgb(color)))
}

/// A tick box, filled when ticked.
fn tick_box(on: bool, dim: bool) -> gpui_kit::Div {
    div()
        .flex_none()
        .size(px(15.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(3.))
        .map(|d| if on { d.bg(rgb(pal().text)).text_color(rgb(pal().paper)).child(icon("check").size(px(12.))) } else { d.border_1().border_color(rgb(pal().faint)) })
        .when(dim, |d| d.opacity(0.4))
}

impl Workbench {
    /// The recognizers loaded again, to hear with what is here now.
    pub(super) fn packs_reload_ear(&mut self) {
        let saved = &self.form.saved;
        self.pipeline.set_speech(Speech { helper: self.speech_helper.clone(), system: saved.system_speech, language: saved.speech_language.clone() });
        self.hearing = None;
    }

    /// Start downloading what is wanted and not here.
    fn packs_start_job(&mut self) {
        let todo = self.packs.to_fetch();
        // One download at a time: a second press, anywhere, joins the one under way (what it adds is fetched
        // after it), and none starts while a cancelled one is still letting go of its files.
        if todo.is_empty() || self.packs.job.is_some() || self.packs.stopping.is_some() {
            return;
        }
        let (tx, events) = channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let (places, prefer, stop) = (self.packs.places.clone(), self.packs.prefer.take(), cancel.clone());
        // What is on disk already counts from the first frame: a resumed download goes on from its bytes.
        let start = voice::on_disk(&todo, &places);
        let asked = todo.clone();
        std::thread::spawn(move || {
            voice::fetch(&todo, &places, prefer, &stop, &mut |event| {
                let _ = tx.send(event);
            });
        });
        alcyo_diag::event("voice_packs.download", serde_json::json!({ "packs": self.packs.to_fetch().iter().map(|p| p.id()).collect::<Vec<_>>() }));
        self.packs.failed = None;
        self.packs.paused = false;
        self.packs.job = Some(Job { events, cancel, got: Got { checking: true, ..start }, asked });
        self.packs.got = None;
    }

    /// Download `packs`, with what they come with, and keep them from now on.
    pub(super) fn packs_download(&mut self, packs: &[Pack], cx: &mut Context<Self>) {
        self.packs.choice.want(packs);
        self.packs.choice.decided = true;
        self.packs.save();
        self.packs.failed = None;
        self.packs.paused = false;
        // A download under way goes on; what was added is fetched after it, by the next look.
        self.packs_start_job();
        cx.notify();
    }

    /// Pause at once: the download is told to stop and set aside until its thread lets go of its files, and how
    /// far it got is kept to show, so Resume can carry on straight away from there.
    pub(super) fn packs_pause(&mut self, cx: &mut Context<Self>) {
        if let Some(job) = &self.packs.job {
            self.packs.got = Some(Got { speed: 0, checking: false, ..job.got.clone() });
        }
        self.packs_stop_job();
        self.packs.paused = true;
        cx.notify();
    }

    /// Carry on after a pause or a failure, from where it stopped; `prefer` names the source to try first. If the
    /// paused download has not let go yet, the next starts the moment it has (pump_packs); until then what was
    /// here stays on show, never "ready" nor nothing.
    pub(super) fn packs_retry(&mut self, prefer: Option<&'static str>, cx: &mut Context<Self>) {
        self.packs.paused = false;
        self.packs.failed = None;
        self.packs.prefer = prefer;
        self.packs_start_job();
        cx.notify();
    }

    /// Stop the download and no longer want what had not arrived; what did arrive is kept.
    pub(super) fn packs_cancel(&mut self, cx: &mut Context<Self>) {
        self.packs_stop_job();
        for pack in self.packs.to_fetch() {
            self.packs.choice.unwant(pack);
        }
        self.packs.save();
        self.packs.got = None;
        self.packs.failed = None;
        self.packs.paused = false;
        self.packs.details = false;
        self.storage_changed(cx);
    }

    /// Stop the download under way, kept aside until its thread says it has stopped.
    fn packs_stop_job(&mut self) {
        if let Some(job) = self.packs.job.take() {
            job.cancel.store(true, Ordering::Relaxed);
            if let Some(old) = self.packs.stopping.replace(job) {
                old.cancel.store(true, Ordering::Relaxed);
            }
        }
    }

    /// No longer ask for a pack still waiting its turn.
    pub(super) fn packs_forget(&mut self, pack: Pack, cx: &mut Context<Self>) {
        self.packs.choice.unwant(pack);
        self.packs.save();
        cx.notify();
    }

    /// What a place that offers `pack` shows while it is asked for and not here: how far it is with a stop,
    /// waiting its turn, paused with Resume, stopped with Retry. None when it is here or not asked for (the place
    /// shows its own Download). Every place reads [`Packs::state`], so all agree on one download.
    pub(super) fn pack_progress(&self, pack: Pack, id: &str, cx: &mut Context<Self>) -> Option<AnyElement> {
        let p = pal();
        let id = |what: &str| ElementId::Name(format!("{id}-{what}").into());
        let figures = |here: u64, total: u64, tone: u32, color: u32, words: Option<&str>| {
            let text = match words {
                Some(w) => format!("{w} · {}", here_said(here, total)),
                None => here_said(here, total),
            };
            div().w(px(130.)).flex().flex_col().gap_1().child(div().font_family(theme::MONO).text_size(px(11.)).text_color(rgb(tone)).whitespace_nowrap().child(text)).child(bar(here as f32 / total.max(1) as f32, 3., color))
        };
        let stop = |what: &str| div().id(id(what)).flex_none().size(px(28.)).flex().items_center().justify_center().rounded_full().text_color(rgb(p.accent)).cursor_pointer().child(icon("x").size(px(13.)));
        let row = || div().flex_none().flex().items_center().gap_3();
        Some(match self.packs.state(pack) {
            PackState::Here | PackState::Missing => return None,
            PackState::Downloading { here, total } => row().child(figures(here, total, p.faint, p.accent, None)).child(stop("stop").on_click(cx.listener(|this, _, _, cx| this.packs_pause(cx)))).into_any_element(),
            // Its turn not come yet, or starting: said over an empty bar where its progress will show, so it reads as
            // under way, and stopped as a download is.
            PackState::Waiting { after } => row()
                .child(div().w(px(130.)).flex().flex_col().gap_1().child(div().font_family(theme::MONO).text_size(px(11.)).text_color(rgb(p.faint)).whitespace_nowrap().child(waiting_said(after))).child(bar(0., 3., p.accent)))
                .child(stop("forget").on_click(cx.listener(move |this, _, _, cx| this.packs_forget(pack, cx))))
                .into_any_element(),
            PackState::Paused { here, total } => row().child(figures(here, total, p.faint, p.faint, Some(t("vp-paused")))).child(sheet::pill_button(id("resume"), t("vp-resume"), true, None).on_click(cx.listener(|this, _, _, cx| this.packs_retry(None, cx)))).into_any_element(),
            PackState::Failed { here, total } => row().child(figures(here, total, p.warning, p.warning, Some(t("vp-stopped-short")))).child(sheet::pill_button(id("retry"), t("vp-retry"), true, None).on_click(cx.listener(|this, _, _, cx| this.packs_retry(None, cx)))).into_any_element(),
        })
    }

    /// Delete a pack (Chinese takes its live captions with it) and stop keeping it. Returns bytes freed.
    pub(super) fn packs_delete(&mut self, pack: Pack, cx: &mut Context<Self>) -> u64 {
        // Its download stops first, so no file is written while it goes.
        self.packs_stop_job();
        self.packs.choice.unwant(pack);
        self.packs.save();
        let freed = match self.packs.places.delete(pack) {
            Ok(bytes) => bytes,
            Err(e) => {
                self.notice = Some(format!("{e:#}"));
                0
            }
        };
        self.packs.refresh();
        self.packs.got = None;
        if self.pipeline.listening() {
            self.packs.reload = true;
        } else {
            self.packs_reload_ear();
        }
        self.storage_changed(cx);
        freed
    }

    /// The first run's question answered without downloading: Later, or Apple's recognizer where there is one.
    pub(super) fn packs_skip(&mut self, cx: &mut Context<Self>) {
        self.packs.asking = false;
        self.packs.choice.decided = true;
        self.packs.save();
        if self.speech_helper.is_some() && !self.form.saved.system_speech {
            self.choose_speech(true, None, cx);
        }
        cx.notify();
    }

    /// The first run's question answered: download what is ticked, and show how it goes.
    pub(super) fn packs_first_download(&mut self, cx: &mut Context<Self>) {
        let ticks = voice::closed(&self.packs.ticks);
        if ticks.is_empty() {
            return;
        }
        self.packs.showing_progress = true;
        // The packs are what was chosen to hear with; Apple's recognizer listens only until they are here.
        if self.form.saved.system_speech {
            self.choose_speech(false, None, cx);
        }
        self.packs_download(&ticks, cx);
    }

    /// Tick or untick a pack on the first run: Chinese brings its live captions.
    pub(super) fn packs_tick(&mut self, pack: Pack, cx: &mut Context<Self>) {
        let ticks = &mut self.packs.ticks;
        if let Some(i) = ticks.iter().position(|p| *p == pack) {
            ticks.remove(i);
        } else {
            ticks.push(pack);
            if pack == Pack::Zh && !ticks.contains(&Pack::Live) {
                ticks.push(Pack::Live);
            }
            if pack == Pack::Live && !ticks.contains(&Pack::Zh) {
                ticks.push(Pack::Zh);
            }
        }
        cx.notify();
    }

    /// The first run is over on the desktop page: on into the app, the download going on.
    pub(super) fn packs_first_done(&mut self, cx: &mut Context<Self>) {
        self.packs.asking = false;
        self.packs.showing_progress = false;
        cx.notify();
    }

    /// Whether listening would be refused for want of a voice pack, as `packs_before_listening` would find it now:
    /// the empty board says so before the listen button is pressed (listen.png).
    pub(super) fn packs_missing(&self) -> bool {
        needs_pack(self.packs.hears(), self.speech_helper.is_some(), self.packs.under_way() || !self.packs.to_fetch().is_empty(), self.packs.failed.is_some())
    }

    /// Before listening starts: the recognizers loaded again if a pack came meanwhile, and whether anything can hear.
    /// Where nothing can (no pack, and no recognizer of the system's), listening does not start and a note says why;
    /// pressed again while it waits to start by itself, it no longer waits.
    pub(super) fn packs_before_listening(&mut self) -> bool {
        if self.packs.armed {
            self.packs.armed = false;
            self.packs.note = None;
            return false;
        }
        if std::mem::take(&mut self.packs.reload) {
            self.packs_reload_ear();
        }
        let apple = self.speech_helper.is_some();
        if self.packs.hears() || apple && self.form.saved.system_speech {
            self.packs_note_speakers();
            return true;
        }
        if apple {
            // Apple's recognizer hears meanwhile; said while the packs come.
            if self.packs.under_way() {
                self.packs.note = Some((Note::Apple, Instant::now()));
            }
            self.packs_note_speakers();
            return true;
        }
        let note = if self.packs.failed.is_some() {
            Note::Stopped
        } else if self.packs.under_way() || !self.packs.to_fetch().is_empty() {
            Note::Waiting
        } else {
            Note::NoneYet
        };
        self.packs.note = Some((note, Instant::now()));
        false
    }

    /// As listening or an import starts: when telling speakers apart is on and its pack is not here, say so, with
    /// the download (`packs_dock_note`), unless something more pressing is said already.
    pub(super) fn packs_note_speakers(&mut self) {
        if self.form.saved.diarize && !self.packs.usable(Pack::Spk) && self.packs.note.is_none() {
            alcyo_diag::event("voice_packs.no_speakers", serde_json::json!({ "coming": self.packs.state(Pack::Spk).under_way() }));
            self.packs.note = Some((Note::NoSpeakers, Instant::now()));
        }
    }

    /// Follow the download, and start what is wanted and not here (an update, a download an earlier run left).
    pub(super) fn pump_packs(&mut self, changed: &mut bool) {
        // A cancelled or paused download lets go once its thread says so; what it got that far is kept on disk.
        if let Some(stopping) = &self.packs.stopping {
            let mut gone = false;
            while let Ok(event) = stopping.events.try_recv() {
                gone |= matches!(event, voice::Event::Cancelled | voice::Event::Failed(_) | voice::Event::Done);
            }
            // A thread that ended without a word (its sender dropped) has let go too.
            gone |= matches!(stopping.events.try_recv(), Err(std::sync::mpsc::TryRecvError::Disconnected));
            if gone {
                self.packs.stopping = None;
                self.packs.refresh();
                *changed = true;
            }
        }
        // Then what is wanted and not here starts, in the same pump a paused one let go in, so a resume carries
        // on at once. Only a download that really starts asks for a repaint: one waiting for a cancelled one to
        // let go would otherwise repaint the window every pump.
        if self.packs.job.is_none() && !self.packs.paused && self.packs.failed.is_none() && self.packs.choice.decided && !self.packs.to_fetch().is_empty() {
            self.packs_start_job();
            *changed |= self.packs.job.is_some();
        }
        let mut events = vec![];
        if let Some(job) = &self.packs.job {
            loop {
                match job.events.try_recv() {
                    Ok(event) => events.push(event),
                    Err(std::sync::mpsc::TryRecvError::Empty) => break,
                    // Its thread ended without saying how: stopped, with Retry, not "Connecting…" for ever.
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        if !events.iter().any(|e| matches!(e, voice::Event::Done | voice::Event::Failed(_) | voice::Event::Cancelled)) {
                            events.push(voice::Event::Failed("the download stopped unexpectedly".into()));
                        }
                        break;
                    }
                }
            }
        }
        for event in events {
            *changed = true;
            match event {
                voice::Event::Progress(got) => {
                    if let Some(job) = &mut self.packs.job {
                        job.got = got;
                    }
                }
                voice::Event::Ready(pack) => {
                    self.packs.refresh();
                    alcyo_diag::event("voice_packs.ready", serde_json::json!({ "pack": pack.id() }));
                    // The listening ear looks for the speaker models itself and uses them from now on (alcyo_audio's
                    // Ear::look_for_models): the note has nothing left to say.
                    if pack == Pack::Spk && self.packs.note.is_some_and(|(n, _)| n == Note::NoSpeakers) {
                        self.packs.note = None;
                    }
                    let listening = self.pipeline.listening();
                    // Never switched mid-meeting: it hears from the next time listening starts.
                    if listening {
                        self.packs.reload = true;
                        if self.packs.note.is_some_and(|(n, _)| n == Note::Apple) || self.speech_helper.is_some() && self.packs.hears() {
                            self.packs.note = Some((Note::ReadyNext, Instant::now()));
                        }
                    } else {
                        self.packs_reload_ear();
                    }
                    if self.packs.armed && self.packs.hears() && !listening {
                        self.packs.armed = false;
                        self.packs.note = Some((Note::ReadyListening, Instant::now()));
                        if self.editable() {
                            self.toggle_mic();
                        }
                    }
                }
                voice::Event::Failed(error) => {
                    eprintln!("voice packs: {error}");
                    alcyo_diag::event("voice_packs.failed", serde_json::json!({ "error": error }));
                    self.packs.got = self.packs.job.take().map(|j| j.got);
                    // Paused by the person: not a failure.
                    if !self.packs.paused {
                        self.packs.failed = Some(error);
                    }
                }
                voice::Event::Cancelled => {
                    self.packs.got = self.packs.job.take().map(|j| j.got);
                }
                voice::Event::Done => {
                    let asked = self.packs.job.as_ref().map(|j| j.asked.clone()).unwrap_or_default();
                    self.packs.got = self.packs.job.take().map(|j| j.got);
                    self.packs.refresh();
                    // Done, and still not all here (a file that is not what the catalogue says): stopped, with
                    // Retry, rather than starting again at once, and again, every pump.
                    // Packs asked for while it went are fetched by the next one, as ever.
                    let fetched: Vec<Pack> = self.packs.got.as_ref().map(|g| g.packs.iter().map(|(p, ..)| *p).collect()).unwrap_or_default();
                    if ended_short(&asked, &fetched, &self.packs.to_fetch()) {
                        self.packs.failed = Some("the download ended with packs still missing".into());
                    }
                    self.packs.ready_at = Some(Instant::now());
                    self.packs.restored = !self.packs.choice.restoring.is_empty();
                    if self.packs.restored {
                        self.packs.choice.restoring.clear();
                        self.packs.save();
                    }
                    self.storage.changed();
                }
            }
        }
        // Notes go by themselves, all but those waiting on something.
        if self.packs.note.is_some_and(|(n, at)| !matches!(n, Note::Waiting | Note::Stopped | Note::NoneYet | Note::NoSpeakers) && at.elapsed() > NOTE_FOR) {
            self.packs.note = None;
            *changed = true;
        }
        // While armed, the note goes once the button says it.
        if self.packs.armed && self.packs.note.is_some_and(|(n, _)| n == Note::Waiting) {
            self.packs.note = None;
            *changed = true;
        }
        if self.packs.ready_at.is_some_and(|at| at.elapsed() > READY_FOR) {
            self.packs.ready_at = None;
            self.packs.restored = false;
            *changed = true;
        }
        if self.packs.told_at.is_some_and(|at| at.elapsed() > TOLD_FOR) {
            self.packs.told_at = None;
            *changed = true;
        }
    }

    /// Note that the word about packs coming back after an update is shown, once.
    fn packs_tell(&mut self) -> bool {
        if self.packs.choice.restoring.is_empty() {
            return false;
        }
        if !self.packs.choice.told {
            self.packs.choice.told = true;
            self.packs.save();
            self.packs.told_at = Some(Instant::now());
        }
        self.packs.told_at.is_some()
    }

    /// The packs being brought back, by name, and their size.
    fn packs_restoring_said(&self) -> (String, String) {
        let list = &self.packs.choice.restoring;
        let names = list.iter().map(|p| pack_name(*p)).collect::<Vec<_>>().join(if crate::i18n::chinese() { "、" } else { ", " });
        (names, mb(list.iter().map(|p| p.size()).sum()))
    }

    // ---------- the desktop's first run ----------

    /// The first run's page on the desktop, while the question is asked: in place of everything else.
    pub(super) fn packs_first_page(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.packs.asking {
            return None;
        }
        let body = if self.packs.showing_progress { self.packs_first_progress(cx) } else { self.packs_first_question(cx) };
        let bar = title_bar().child(div().pl_3().text_ui().font_weight(FontWeight::MEDIUM).child("Alcyo"));
        Some(
            div()
                .id("voice-packs-first")
                .size_full()
                .flex()
                .flex_col()
                .font(theme::interface_font())
                .bg(rgb(pal().paper))
                .text_color(rgb(pal().text))
                .child(bar)
                .child(
                    div()
                        .id("voice-packs-first-body")
                        .relative()
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .child(div().absolute().size_full().child(ground_layer(&self.ground)))
                        .child(div().relative().flex().justify_center().py(px(56.)).px_6().child(div().w(px(560.)).max_w_full().flex().flex_col().child(body))),
                )
                .into_any_element(),
        )
    }

    fn packs_first_question(&mut self, cx: &mut Context<Self>) -> gpui_kit::Div {
        let p = pal();
        let ticks = voice::closed(&self.packs.ticks);
        let on = |pack: Pack| ticks.contains(&pack);
        let need = self.packs.places.missing_bytes(&ticks);
        let free = self.packs.free();
        let low = !self.packs.fits(need);
        let apple = self.speech_helper.is_some();
        let card = |pack: Pack, cx: &mut Context<Self>| {
            let ticked = on(pack);
            div()
                .id(ElementId::Name(format!("vp-card-{}", pack.id()).into()))
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(4.))
                .p(px(12.))
                .rounded(px(3.))
                .bg(rgb(p.surface))
                .cursor_pointer()
                .map(|d| if ticked { d.border_2().border_color(rgb(p.text)).p(px(11.)) } else { d.border_1().border_color(rgb(p.line)) })
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(tick_box(ticked, false))
                        .child(div().flex_1().min_w_0().text_size(px(16.)).font_weight(FontWeight::MEDIUM).child(pack_name(pack)))
                        .child(div().font_family(theme::MONO).text_meta().text_color(rgb(p.faint)).child(mb(pack.size()))),
                )
                .child(div().text_small().font_weight(FontWeight::MEDIUM).child(pack_tag(pack)))
                .child(div().text_small().text_color(rgb(p.muted)).line_height(gpui_kit::relative(1.4)).child(pack_hint(pack)))
                .on_click(cx.listener(move |this, _, _, cx| this.packs_tick(pack, cx)))
                .when(pack == Pack::Zh, |d| {
                    let live = on(Pack::Live);
                    d.child(
                        div()
                            .id("vp-card-live")
                            .mt_2()
                            .pt_2()
                            .border_t_1()
                            .border_color(rgb(p.line))
                            .flex()
                            .items_start()
                            .gap_2()
                            .when(!on(Pack::Zh), |d| d.opacity(0.45))
                            .child(div().pt(px(1.)).child(tick_box(live, false)))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .gap(px(2.))
                                    .child(div().flex().gap_2().text_small().child(pack_name(Pack::Live)).child(div().font_family(theme::MONO).text_meta().text_color(rgb(p.faint)).child(format!("+{}", mb(Pack::Live.size())))))
                                    .child(div().text_meta().text_color(rgb(p.muted)).child(pack_hint(Pack::Live))),
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                cx.stop_propagation();
                                this.packs_tick(Pack::Live, cx);
                            })),
                    )
                })
        };
        let cards = div().flex().gap_2().child(card(Pack::Zh, cx)).child(card(Pack::En, cx)).child(card(Pack::Ja, cx));
        let speakers = div()
            .flex()
            .items_center()
            .gap_3()
            .px_4()
            .py_3()
            .rounded(px(3.))
            .border_1()
            .border_color(rgb(p.line))
            .bg(rgb(p.surface))
            .child(icon("people").size(px(15.)).text_color(rgb(p.muted)))
            .child(div().flex_1().min_w_0().flex().flex_col().gap(px(2.)).child(div().text_ui().child(pack_name(Pack::Spk))).child(div().text_small().text_color(rgb(p.muted)).child(pack_hint(Pack::Spk))))
            .child(div().font_family(theme::MONO).text_meta().text_color(rgb(p.faint)).child(mb(Pack::Spk.size())))
            .child(Switch::new("vp-first-spk").checked(on(Pack::Spk)).accessibility_label(pack_name(Pack::Spk)).on_click(cx.listener(|this, _, _, cx| this.packs_tick(Pack::Spk, cx))));
        let search = mb(alcyo_models::embedding().size);
        // A row of its own above the total and the buttons: opened, its list pushes them down, still together at the end,
        // rather than leaving them beside the list's middle (1024×700) or out of reach below it (720×568).
        let facts = self.model_facts("model-facts-first", super::model_facts::speech_facts(), cx);
        let total = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(2.))
            .child(div().text_small().text_color(rgb(if low { p.danger } else { p.text })).child(match free {
                Some(free) => format!("{} · {}", ta!("vp-need", size = mb(need)), ta!("vp-free", size = mb(free))),
                None => ta!("vp-need", size = mb(need)),
            }))
            .child(div().text_meta().text_color(rgb(p.faint)).child(ta!("vp-bundled", size = search)))
            // What is to download here is speech only: the board model, much bigger, comes apart (2026-12-18: 539 MB
            // read as all there was to get).
            .when_some(self.board_model_to_get(), |d, size| d.child(div().text_meta().text_color(rgb(p.faint)).child(ta!("vp-board-model-apart", size = size))));
        let nothing = ticks.is_empty();
        let later = if apple {
            Quiet::new("vp-first-apple").outline().label(t("vp-apple-use")).on_click(cx.listener(|this, _, _, cx| this.packs_skip(cx)))
        } else {
            Quiet::new("vp-first-later").outline().label(t("vp-later")).on_click(cx.listener(|this, _, _, cx| this.packs_skip(cx)))
        };
        let download = Quiet::new("vp-first-download")
            .solid()
            .label(if nothing { t("vp-download").to_string() } else { ta!("vp-download-size", size = mb(need)) })
            .disabled(low || nothing)
            .on_click(cx.listener(|this, _, _, cx| this.packs_first_download(cx)));
        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(div().font_family(theme::MONO).text_label().text_color(rgb(p.faint)).child(t("vp-kicker").to_uppercase()))
            .child(div().mt(px(-8.)).text_size(px(22.)).font_weight(FontWeight::MEDIUM).child(t("vp-title")))
            .child(div().text_ui().text_color(rgb(p.muted)).line_height(gpui_kit::relative(1.5)).child(t("vp-lead")))
            .child(cards)
            .child(speakers)
            .when(apple, |d| {
                d.child(div().flex().items_start().gap_2().px_3().py(px(10.)).rounded(px(3.)).bg(rgb(p.chrome)).text_small().text_color(rgb(p.muted)).child(icon("apple").size(px(14.)).text_color(rgb(p.text))).child(div().flex_1().min_w_0().child(t("vp-apple-now"))))
            })
            .child(facts)
            .when(low, |d| d.child(div().text_small().text_color(rgb(p.danger)).child(ta!("vp-low-space", need = mb(need), free = mb(free.unwrap_or(0))))))
            .child(div().flex().items_center().gap_2().child(total).child(later).child(download))
    }

    /// The first run's page once Download was pressed: how far it is, and on into the app.
    fn packs_first_progress(&mut self, cx: &mut Context<Self>) -> gpui_kit::Div {
        let p = pal();
        let done = self.packs.all_here();
        let apple = self.speech_helper.is_some();
        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(div().font_family(theme::MONO).text_label().text_color(rgb(p.faint)).child(t("vp-kicker").to_uppercase()))
            .child(div().mt(px(-8.)).text_size(px(22.)).font_weight(FontWeight::MEDIUM).child(if done {
                t("vp-all-ready")
            } else if self.packs.failed.is_some() {
                t("vp-stopped")
            } else {
                t("vp-downloading")
            }))
            .child(div().text_ui().text_color(rgb(p.muted)).line_height(gpui_kit::relative(1.5)).child(if done {
                t("vp-all-ready-hint")
            } else if apple {
                t("vp-carry-on")
            } else {
                t("vp-carry-on-plain")
            }))
            .child(div().rounded(px(3.)).border_1().border_color(rgb(p.line)).bg(rgb(p.surface)).child(self.packs_progress_body(true, cx)))
            // Long labels, in German say, go on to a line of their own on a narrow page rather than out of it.
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .justify_end()
                    .items_center()
                    .gap_2()
                    .child(div().flex_1().min_w_0().text_meta().text_color(rgb(p.faint)).when(!done && self.packs.failed.is_none(), |d| d.min_w(px(160.)).child(t("vp-resume-note"))))
                    .when(!done, |d| d.children(self.packs_controls("vp-first", cx)))
                    .child(Quiet::new("vp-first-continue").solid().label(if done { t("vp-done") } else { t("vp-continue") }).on_click(cx.listener(|this, _, _, cx| this.packs_first_done(cx)))),
            )
    }

    /// Pause or Resume and Cancel, or Retry and ModelScope after a failure.
    fn packs_controls(&self, id: &'static str, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let name = |what: &str| ElementId::Name(format!("{id}-{what}").into());
        if self.packs.failed.is_some() {
            return vec![
                Quiet::new(name("retry")).solid().icon("refresh", 13.).label(t("vp-retry")).on_click(cx.listener(|this, _, _, cx| this.packs_retry(None, cx))).into_any_element(),
                Quiet::new(name("modelscope")).label(t("vp-try-modelscope")).on_click(cx.listener(|this, _, _, cx| this.packs_retry(Some("ModelScope"), cx))).into_any_element(),
            ];
        }
        let paused = self.packs.paused;
        vec![
            Quiet::new(name("cancel")).label(t("vp-cancel")).on_click(cx.listener(|this, _, _, cx| this.packs_cancel(cx))).into_any_element(),
            Quiet::new(name("pause"))
                .outline()
                .label(if paused { t("vp-resume") } else { t("vp-pause") })
                .on_click(cx.listener(move |this, _, _, cx| if paused { this.packs_retry(None, cx) } else { this.packs_pause(cx) }))
                .into_any_element(),
        ]
    }

    /// The whole download: how much of how much, a bar, where from, then each pack.
    fn packs_progress_body(&self, big: bool, _cx: &mut Context<Self>) -> gpui_kit::Div {
        let p = pal();
        let got = self.packs.shown_got();
        let (failed, paused) = (self.packs.failed.is_some(), self.packs.paused);
        let done = self.packs.all_here();
        let tone = if failed { p.warning } else if paused { p.faint } else { p.text };
        // The desktop's popover and first page wrap their words within the card; the iPad's step as it was.
        let desk = !crate::platform::ipad_layout();
        let head = div()
            .flex()
            .items_baseline()
            .gap_2()
            .child(div().text_size(px(if big { 17. } else { 14. })).font_weight(FontWeight::MEDIUM).child(if done { of_said(0, got.total()) } else { of_said(got.done(), got.total()) }))
            .child(div().flex_1().when(desk, |d| d.min_w_0()).text_small().text_color(rgb(p.muted)).child(if done {
                String::new()
            } else if paused {
                t("vp-paused").to_string()
            } else if got.checking && got.speed == 0 {
                t("vp-checking").to_string()
            } else {
                time_left(&got).map(|time| ta!("vp-left", time = time)).unwrap_or_default()
            }))
            .when_some(speed(&got).filter(|_| !done && !paused && !failed), |d, s| d.child(div().font_family(theme::MONO).text_meta().text_color(rgb(p.faint)).child(s)))
            .when(done, |d| d.child(icon("check").size(px(15.)).text_color(rgb(0x1f_8a_4c))));
        // Where it comes from, or why it stopped: wrapped within the card in every language, never written past it.
        let source = div().flex().when(desk, |d| d.flex_wrap()).items_start().gap_2().text_small().text_color(rgb(if failed { p.warning } else { p.muted })).map(|d| {
            if failed {
                d.child(icon("cloud-off").size(px(14.))).child(div().flex_1().when(desk, |d| d.min_w_0()).child(t("vp-unreachable")))
            } else if done {
                d.child(icon("cloud-off").size(px(0.))).child(t("vp-checked"))
            } else {
                let from = got.source.as_deref().map(source_name).unwrap_or_else(|| t("vp-official").to_string());
                let on_modelscope = got.source.as_deref() == Some("ModelScope");
                d.child(ta!("vp-from", source = from)).when(!on_modelscope, |d| d.child(div().text_color(rgb(p.faint)).child(format!("· {}", t("vp-fallback")))))
            }
        });
        let rows = got.packs.iter().map(|(pack, here, total)| {
            let share = if *total == 0 { 1.0 } else { *here as f32 / *total as f32 };
            let state = if here >= total {
                div().text_color(rgb(0x1f_8a_4c)).child(t("vp-ready"))
            } else if *here > 0 {
                div().text_color(rgb(if failed { p.warning } else { p.muted })).child(if failed {
                    t("vp-stopped-short").to_string()
                } else if paused {
                    t("vp-paused").to_string()
                } else {
                    here_said(*here, *total)
                })
            } else if failed {
                div().text_color(rgb(p.warning)).child(t("vp-stopped-short"))
            } else if paused {
                div().text_color(rgb(p.faint)).child(t("vp-paused"))
            } else {
                div().text_color(rgb(p.faint)).child(before_said(&got, *pack))
            };
            div()
                .flex()
                .items_center()
                .gap_3()
                .px_4()
                .py(px(9.))
                .border_t_1()
                .border_color(rgb(p.line))
                // The name and the status take the width they need first (the name at least its column, so the
                // tracks line up); the track takes what is left and ends before the status, never under it. In
                // too little room the status gives way with an ellipsis, and the track keeps a stub.
                .child(div().min_w(px(if big { 150. } else { 116. })).flex_none().flex().items_baseline().gap_2().text_small().whitespace_nowrap().child(pack_name(*pack)).child(div().font_family(theme::MONO).text_meta().text_color(rgb(p.faint)).child(mb(pack.size()))))
                .child(div().flex_1().min_w(px(PACK_TRACK_MIN)).child(bar(share, 3., if here >= total { 0x1f_8a_4c } else { tone })))
                .child(div().min_w(px(if big { 120. } else { 100. })).flex_shrink(1.).flex().justify_end().text_small().overflow_hidden().child(state.min_w_0().whitespace_nowrap().text_ellipsis().overflow_hidden()))
        });
        div()
            .flex()
            .flex_col()
            .child(div().flex().flex_col().gap_2().px_4().py_3().child(head).child(bar(if done { 1.0 } else { got.share() }, 4., tone)).child(source))
            .children(rows)
    }

    // ---------- the desktop's sidebar row and popover ----------

    /// The sidebar's row while packs download, are paused or stopped, or have just arrived; with its popover, and
    /// the one-time bubble after an update.
    pub(super) fn packs_side_row(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let p = pal();
        let restoring = !self.packs.choice.restoring.is_empty();
        let ready = self.packs.ready_at.is_some() && !self.packs.under_way();
        if !self.packs.under_way() && !ready && self.packs.failed.is_none() {
            return None;
        }
        let failed = self.packs.failed.is_some();
        let share = self.packs.got().map_or(0.0, Got::share);
        let row = div()
            .id("vp-side-row")
            .flex()
            .flex_none()
            .items_center()
            .gap_2()
            .h(px(30.))
            .px_2()
            .rounded(px(2.))
            .cursor_pointer()
            .text_ui()
            .hover(|d| d.bg(rgb(p.hover)))
            .when(self.packs.details, |d| d.bg(rgb(p.selected)))
            .map(|d| {
                if failed {
                    d.text_color(rgb(p.warning))
                        .child(icon("cloud-off").size(px(14.)))
                        // Cut with an ellipsis in a long language; the popover says it all, and Retry stays whole.
                        .child(div().flex_1().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().child(t("vp-row-stopped")))
                        .child(div().id("vp-side-retry").flex_none().text_small().text_color(rgb(p.accent)).child(t("vp-retry")).on_click(cx.listener(|this, _, _, cx| {
                            cx.stop_propagation();
                            this.packs_retry(None, cx);
                        })))
                } else if ready {
                    d.child(icon("check").size(px(14.)).text_color(rgb(0x1f_8a_4c))).child(div().flex_1().min_w_0().child(if self.packs.restored { t("vp-back-done-row") } else { t("vp-all-ready") }))
                } else {
                    d.child(ring(share, 15., if self.packs.paused { p.faint } else { p.text }))
                        .child(div().flex_1().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().child(if restoring { t("vp-back-row") } else { t("vp-packs") }))
                        .child(div().font_family(theme::MONO).text_meta().text_color(rgb(p.faint)).child(if self.packs.paused { t("vp-paused").to_lowercase() } else { format!("{}%", self.packs.percent()) }))
                }
            })
            .on_click(cx.listener(|this, _, _, cx| {
                this.packs.details = !this.packs.details;
                cx.notify();
            }));
        let telling = !ready && self.packs_tell();
        let pop = self.packs_popover_up().then(|| self.packs_popover(cx));
        let bubble = (telling && !self.packs.details).then(|| {
            let (names, size) = self.packs_restoring_said();
            div()
                .occlude()
                .w(px(300.))
                .flex()
                .flex_col()
                .gap_1()
                .p_3()
                .bg(rgb(p.raised))
                .border_1()
                .border_color(rgb(p.raised_line))
                .rounded(px(3.))
                .shadow(theme::shadow(theme::Lift::Float))
                .text_small()
                .child(div().font_weight(FontWeight::MEDIUM).child(t("vp-back-title")))
                .child(div().text_color(rgb(p.muted)).line_height(gpui_kit::relative(1.45)).child(ta!("vp-back-why", packs = names, size = size)))
        });
        let floating = pop.or(bubble.map(IntoElement::into_any_element));
        Some(
            div()
                .relative()
                .child(row)
                .when_some(floating, |d, card| {
                    d.child(gpui_kit::deferred(gpui_kit::anchored().anchor(gpui_kit::Anchor::BottomLeft).offset(point(px(SIDEBAR_W - 8.), px(30.))).snap_to_window_with_margin(px(8.)).child(card)).with_priority(2))
                })
                .into_any_element(),
        )
    }

    /// Whether the sidebar's popover is drawn, the sidebar being out: asked for, with packs downloading or stopped,
    /// and not once they have arrived ([`Self::packs_side_row`]).
    pub(super) fn packs_popover_up(&self) -> bool {
        let ready = self.packs.ready_at.is_some() && !self.packs.under_way();
        self.packs.details && !ready && (self.packs.under_way() || self.packs.failed.is_some())
    }

    fn packs_popover(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let p = pal();
        let failed = self.packs.failed.is_some();
        div()
            .id("vp-popover")
            .occlude()
            .w(px(440.))
            .flex()
            .flex_col()
            .bg(rgb(p.raised))
            .border_1()
            .border_color(rgb(p.raised_line))
            .rounded(px(3.))
            .shadow(theme::shadow(theme::Lift::Float))
            .child(div().px_4().pt_3().text_ui().font_weight(FontWeight::MEDIUM).child(if failed { t("vp-stopped") } else { t("vp-downloading") }))
            .child(self.packs_progress_body(false, cx))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .px_3()
                    .py_2()
                    .border_t_1()
                    .border_color(rgb(p.line))
                    .children(self.packs_controls("vp-pop", cx))
                    // At the right, or on a line of its own when the buttons' words are long.
                    .child(div().id("vp-pop-settings").ml_auto().text_small().text_color(rgb(p.accent)).cursor_pointer().child(t("vp-speech-settings")).on_click(cx.listener(|this, _, _, cx| {
                        this.packs.details = false;
                        this.settings_tab = SettingsTab::Speech;
                        if this.panel != Panel::Settings {
                            this.toggle_panel(Panel::Settings, cx);
                        }
                        cx.notify();
                    }))),
            )
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                this.packs.details = false;
                cx.notify();
            }))
            .into_any_element()
    }

    // ---------- the note over the dock ----------

    /// The note over the dock about listening while the packs are not here yet, on the desktop and the iPad.
    pub(super) fn packs_dock_note(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (note, _) = self.packs.note?;
        let p = pal();
        let ipad = crate::platform::ipad_layout();
        let percent = self.packs.percent();
        let share = self.packs.got().map_or(0.0, Got::share);
        let ok = || icon("check").size(px(16.)).text_color(rgb(0x1f_8a_4c));
        let (lead, title, text): (AnyElement, String, Option<String>) = match note {
            Note::Waiting => (ring(share, 28., p.text).into_any_element(), ta!("vp-wait-note", percent = percent), Some(t("vp-wait-hint").to_string())),
            Note::Apple => (icon("apple").size(px(16.)).into_any_element(), t("vp-apple-listening").to_string(), Some(ta!("vp-apple-until", percent = percent))),
            Note::ReadyListening => (ok().into_any_element(), t("vp-ready-listening").to_string(), None),
            Note::ReadyNext => (ok().into_any_element(), t("vp-all-ready").to_string(), Some(t("vp-ready-next").to_string())),
            Note::Stopped => (icon("cloud-off").size(px(16.)).text_color(rgb(p.warning)).into_any_element(), ta!("vp-stopped-at", percent = percent), Some(ta!("vp-stopped-hint", percent = percent))),
            Note::NoneYet => (icon("download").size(px(16.)).into_any_element(), t("vp-none-yet").to_string(), Some(t("vp-none-yet-hint").to_string())),
            Note::NoSpeakers => (
                icon("users").size(px(16.)).text_color(rgb(p.warning)).into_any_element(),
                t("vp-no-speakers").to_string(),
                Some(if self.packs.state(Pack::Spk).under_way() { t("vp-no-speakers-coming") } else { t("vp-no-speakers-hint") }.to_string()),
            ),
        };
        // In the order they stand: the main action last, at the right (as iPadOS and macOS put it), and the row
        // to the right of the note (TestFlight 0.36.1, item 4).
        let mut actions: Vec<AnyElement> = match note {
            Note::Waiting => vec![
                Quiet::new("vp-arm").solid().label(t("vp-start-when-ready")).on_click(cx.listener(|this, _, _, cx| {
                    cx.stop_propagation();
                    this.packs.armed = true;
                    this.packs.note = None;
                    cx.notify();
                })).into_any_element(),
                Quiet::new("vp-note-dismiss").label(t("vp-not-now")).on_click(cx.listener(|this, _, _, cx| {
                    cx.stop_propagation();
                    this.packs.note = None;
                    cx.notify();
                })).into_any_element(),
            ],
            Note::Stopped => vec![
                Quiet::new("vp-note-retry").solid().icon("refresh", 13.).label(t("vp-retry")).on_click(cx.listener(|this, _, _, cx| {
                    cx.stop_propagation();
                    this.packs.note = None;
                    this.packs_retry(None, cx);
                })).into_any_element(),
                Quiet::new("vp-note-dismiss").label(t("vp-not-now")).on_click(cx.listener(|this, _, _, cx| {
                    cx.stop_propagation();
                    this.packs.note = None;
                    cx.notify();
                })).into_any_element(),
            ],
            Note::NoneYet => vec![
                Quiet::new("vp-note-choose").solid().label(t("vp-choose")).on_click(cx.listener(|this, _, _, cx| {
                    cx.stop_propagation();
                    this.packs.note = None;
                    this.packs_open_settings(cx);
                })).into_any_element(),
                Quiet::new("vp-note-dismiss").label(t("vp-not-now")).on_click(cx.listener(|this, _, _, cx| {
                    cx.stop_propagation();
                    this.packs.note = None;
                    cx.notify();
                })).into_any_element(),
            ],
            // The download Settings › Speech offers for the pack, from here; once it is coming, only the way to close.
            Note::NoSpeakers => {
                let coming = self.packs.state(Pack::Spk).under_way();
                let mut actions = vec![];
                if !coming {
                    actions.push(Quiet::new("vp-note-get-spk").solid().icon("download", 13.).label(ta!("vp-download-size", size = mb(Pack::Spk.size()))).on_click(cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        this.packs_download(&[Pack::Spk], cx);
                    })).into_any_element());
                }
                actions.push(Quiet::new("vp-note-dismiss").label(if coming { t("done") } else { t("vp-not-now") }).on_click(cx.listener(|this, _, _, cx| {
                    cx.stop_propagation();
                    this.packs.note = None;
                    cx.notify();
                })).into_any_element());
                actions
            }
            _ => vec![],
        };
        // Built main-first above, read in the order a row of buttons is: the main one last.
        actions.reverse();
        let words = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(2.))
            .child(div().text_ui().font_weight(FontWeight::MEDIUM).child(title))
            .when_some(text, |d, text| d.child(div().text_small().text_color(rgb(p.muted)).line_height(gpui_kit::relative(1.4)).child(text)))
            .when(!actions.is_empty(), |d| d.child(div().flex().flex_wrap().justify_end().gap_2().pt_2().children(actions)));
        // As wide as its words, up to 460, and never wider than the room it is centred in: narrower, they wrap.
        let card = div().id("vp-note").occlude().flex().items_start().gap_3().min_w_0().max_w(px(460.)).px(px(14.)).py(px(11.)).child(div().pt(px(1.)).child(lead)).child(words);
        let card = if ipad {
            // Tapped itself, away from its buttons: what the note is about (`note_tap`), never a sheet of nothing.
            let tap = note_tap(note, self.packs.state(Pack::Spk).under_way());
            ipad::glass(card.rounded(px(18.)), false).when(tap != NoteTap::Nothing, |d| d.cursor_pointer()).on_click(cx.listener(move |this, _, _, cx| match tap {
                NoteTap::Sheet => {
                    this.packs.details = true;
                    cx.notify();
                }
                NoteTap::Speech => {
                    this.packs.note = None;
                    this.packs_open_settings(cx);
                }
                NoteTap::Nothing => {}
            }))
        } else {
            card.bg(rgb(p.raised)).border_1().border_color(rgb(p.raised_line)).rounded(px(3.)).shadow(theme::shadow(theme::Lift::Float))
        };
        Some(card.into_any_element())
    }

    pub(super) fn packs_open_settings(&mut self, cx: &mut Context<Self>) {
        self.settings_tab = SettingsTab::Speech;
        if self.panel != Panel::Settings {
            self.toggle_panel(Panel::Settings, cx);
        }
        cx.notify();
    }

    // ---------- Settings › Speech on the desktop ----------

    /// A pack's row in Settings › Speech: what it is, and download, delete or how far it is.
    fn packs_settings_row(&self, pack: Pack, cx: &mut Context<Self>) -> AnyElement {
        let p = pal();
        let status = self.packs.status(pack);
        // The same state every other place that offers the pack reads.
        let state = self.packs.state(pack);
        let sub = pack == Pack::Live;
        let dim = sub && !self.packs.usable(Pack::Zh) && !state.under_way();
        let id = |what: &str| ElementId::Name(format!("vp-set-{what}-{}", pack.id()).into());
        let figures = |here: u64, total: u64, words: Option<&str>| {
            let speed = if words.is_none() { self.packs.got().and_then(speed).map(|s| format!(" · {s}")).unwrap_or_default() } else { String::new() };
            let text = format!("{}{}{speed}", words.map(|w| format!("{w} · ")).unwrap_or_default(), here_said(here, total));
            div().w(px(170.)).flex().flex_col().gap_1().child(bar(here as f32 / total.max(1) as f32, 3., p.text)).child(div().font_family(theme::MONO).text_meta().text_color(rgb(p.faint)).child(text))
        };
        let right: AnyElement = match (status, state) {
            (_, PackState::Downloading { here, total }) => div().flex().items_center().gap_2().child(figures(here, total, None)).child(Quiet::new(id("pause")).label(t("vp-pause")).on_click(cx.listener(|this, _, _, cx| this.packs_pause(cx)))).into_any_element(),
            (_, PackState::Paused { here, total }) => div().flex().items_center().gap_2().child(figures(here, total, Some(t("vp-paused")))).child(Quiet::new(id("resume")).label(t("vp-resume")).on_click(cx.listener(|this, _, _, cx| this.packs_retry(None, cx)))).into_any_element(),
            (_, PackState::Failed { here, total }) => div().flex().items_center().gap_2().child(figures(here, total, Some(t("vp-stopped-short")))).child(Quiet::new(id("retry")).label(t("vp-retry")).on_click(cx.listener(|this, _, _, cx| this.packs_retry(None, cx)))).into_any_element(),
            (_, PackState::Waiting { after }) => div()
                .flex()
                .items_center()
                .gap_2()
                .child(div().font_family(theme::MONO).text_meta().text_color(rgb(p.faint)).child(waiting_said(after)))
                .child(Quiet::new(id("forget")).label(t("vp-cancel")).on_click(cx.listener(move |this, _, _, cx| this.packs_forget(pack, cx))))
                .into_any_element(),
            (Status::BuiltIn, _) => div().flex().items_center().gap_3().child(div().font_family(theme::MONO).text_meta().text_color(rgb(p.faint)).child(mb(pack.size()))).child(div().text_small().text_color(rgb(p.faint)).child(t("vp-built-in"))).into_any_element(),
            (Status::Downloaded | Status::Outdated, _) => div()
                .flex()
                .items_center()
                .gap_3()
                .child(div().font_family(theme::MONO).text_meta().text_color(rgb(p.faint)).child(mb(pack.size())))
                .when(status == Status::Outdated, |d| d.child(div().text_small().text_color(rgb(p.muted)).child(t("vp-updating"))))
                .child(Quiet::new(id("delete")).icon("trash", 13.).label(t("vp-delete")).on_click(cx.listener(move |this, _, _, cx| { this.packs_delete(pack, cx); })))
                .into_any_element(),
            (Status::Missing, _) => div()
                .flex()
                .items_center()
                .gap_3()
                .child(div().font_family(theme::MONO).text_meta().text_color(rgb(p.faint)).child(mb(pack.size())))
                .child(Quiet::new(id("get")).outline().icon("download", 13.).label(t("vp-download")).on_click(cx.listener(move |this, _, _, cx| {
                    let with = if pack == Pack::Live { vec![Pack::Zh, Pack::Live] } else { vec![pack] };
                    this.packs_download(&with, cx);
                })))
                .into_any_element(),
        };
        // On the desktop the name and what it is keep room enough to read, a few words a line: where the window
        // leaves less beside the figures and their button, those go on to a line of their own, at the right, whole.
        // In a wide window all is on one line, as before. The iPad's as it was.
        let desk = !crate::platform::ipad_layout();
        div()
            .flex()
            .items_center()
            .gap_4()
            .when(desk, |d| d.flex_wrap().gap_y_2())
            .px_4()
            .py_3()
            .when(sub, |d| d.pl(px(36.)))
            .when(dim, |d| d.opacity(0.5))
            .child(
                div()
                    .flex_1()
                    .map(|d| if desk { d.min_w(px(PACK_WORDS_MIN)) } else { d.min_w_0() })
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(div().flex().items_baseline().gap_2().child(div().text_ui().child(pack_name(pack))).when(!sub, |d| d.child(div().text_small().text_color(rgb(p.muted)).child(pack_tag(pack)))))
                    .child(div().text_small().text_color(rgb(p.muted)).child(if sub { format!("{} {}", pack_hint(pack), t("vp-with-zh")) } else { pack_hint(pack).to_string() })),
            )
            .map(|d| if desk { d.child(div().flex_none().ml_auto().child(right)) } else { d.child(right) })
            .into_any_element()
    }

    /// Settings › Speech's voice packs: the caption's aside, the rows, and the line under them.
    pub(super) fn packs_settings_section(&mut self, cx: &mut Context<Self>) -> (String, Vec<AnyElement>, AnyElement) {
        let p = pal();
        let here: u64 = Pack::ALL.iter().map(|pack| self.packs.places.on_disk(*pack)).sum();
        let aside = if here == 0 { String::new() } else { ta!("vp-on-computer", size = mb(here)) };
        let rows = [Pack::Zh, Pack::Live, Pack::Spk, Pack::En, Pack::Ja].into_iter().map(|pack| self.packs_settings_row(pack, cx)).collect();
        let failed = self.packs.failed.clone();
        let foot = div()
            .flex()
            .flex_col()
            .gap_2()
            .px_1()
            .pt_2()
            .when_some(failed, |d, _| {
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .text_small()
                        .text_color(rgb(p.warning))
                        .child(icon("cloud-off").size(px(14.)))
                        .child(div().flex_1().when(!crate::platform::ipad_layout(), |d| d.min_w_0()).child(t("vp-unreachable")))
                        .children(self.packs_controls("vp-set", cx)),
                )
            })
            .child(div().text_small().text_color(rgb(p.muted)).child(format!("{} {}", t("vp-src-note"), ta!("vp-bundled", size = mb(alcyo_models::embedding().size)))))
            .child(self.model_facts("model-facts-speech", super::model_facts::speech_facts(), cx))
            .into_any_element();
        (aside, rows, foot)
    }

    // ---------- the iPad ----------

    /// The iPad's first-run step: the language cards, then how the download goes.
    pub(super) fn ipad_packs_step(&mut self, cx: &mut Context<Self>) -> gpui_kit::Div {
        if self.packs.showing_progress {
            return self.ipad_packs_step_progress(cx);
        }
        let p = pal();
        let ticks = voice::closed(&self.packs.ticks);
        let on = |pack: Pack| ticks.contains(&pack);
        let need = self.packs.places.missing_bytes(&ticks);
        let free = self.packs.free();
        let low = !self.packs.fits(need);
        let soft = if theme::is_dark() { 0x16_1c_33 } else { 0xee_f1_fd };
        let card = |pack: Pack, tall: bool, cx: &mut Context<Self>| {
            let ticked = on(pack);
            div()
                .id(ElementId::Name(format!("vp-ipad-card-{}", pack.id()).into()))
                .relative()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(3.))
                .p(px(16.))
                .rounded(px(18.))
                .cursor_pointer()
                .map(|d| if ticked { d.bg(rgb(soft)).border_2().border_color(rgb(p.accent)).p(px(15.)) } else { d.bg(rgb(p.surface)).border_1().border_color(rgb(p.line)) })
                .when(tall, |d| d.h_full())
                .child(
                    div()
                        .absolute()
                        .top(px(14.))
                        .right(px(14.))
                        .size(px(22.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_full()
                        .map(|d| if ticked { d.bg(rgb(p.accent)).text_color(rgb(0xff_ff_ff)).child(icon("ipad/check").size(px(13.))) } else { d.border(px(1.5)).border_color(rgb(if theme::is_dark() { 0x48_48_4a } else { 0xc7_c7_cc })) }),
                )
                .child(div().text_size(px(20.)).font_weight(FontWeight::BOLD).child(pack_name(pack)))
                .child(div().text_size(px(12.5)).font_weight(FontWeight::MEDIUM).child(pack_tag(pack)))
                .child(div().pr(px(24.)).text_size(px(13.)).line_height(gpui_kit::relative(1.4)).text_color(rgb(p.muted)).child(pack_hint(pack)))
                .when(tall, |d| d.child(div().flex_1()))
                .child(div().pt_1().font_family(theme::MONO).text_size(px(11.)).text_color(rgb(p.faint)).child(mb(pack.size())))
                .on_click(cx.listener(move |this, _, _, cx| this.packs_tick(pack, cx)))
                .when(pack == Pack::Zh, |d| {
                    d.child(
                        div()
                            .id("vp-ipad-live")
                            .mt_2()
                            .pt_2()
                            .border_t_1()
                            .border_color(rgb(p.line))
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .when(!on(Pack::Zh), |d| d.opacity(0.45))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(icon("ipad/cc").size(px(16.)).text_color(rgb(p.accent)))
                                    .child(div().flex_1().text_size(px(13.5)).font_weight(FontWeight::MEDIUM).child(pack_name(Pack::Live)))
                                    .child(div().font_family(theme::MONO).text_size(px(10.5)).text_color(rgb(p.faint)).child(format!("+{}", mb(Pack::Live.size()))))
                                    .child(sheet::switch("vp-ipad-live-switch", on(Pack::Live))),
                            )
                            .child(div().text_size(px(12.)).text_color(rgb(p.faint)).child(pack_hint(Pack::Live)))
                            .on_click(cx.listener(|this, _, _, cx| {
                                cx.stop_propagation();
                                this.packs_tick(Pack::Live, cx);
                            })),
                    )
                })
        };
        // Chinese beside English over Japanese where there is room; one under another where there is not (an iPad
        // mini, Split View), or the two on the right squeeze to a word a line and stretch the Chinese one.
        let grid = if self.intro.narrow {
            div().flex().flex_col().gap(px(12.)).child(card(Pack::Zh, false, cx)).child(card(Pack::En, false, cx)).child(card(Pack::Ja, false, cx))
        } else {
            div().flex().gap(px(12.)).child(div().flex_1().flex().child(card(Pack::Zh, true, cx))).child(div().flex_1().flex().flex_col().gap(px(12.)).child(card(Pack::En, false, cx)).child(card(Pack::Ja, false, cx)))
        };
        let speakers = div()
            .id("vp-ipad-spk")
            .flex()
            .items_center()
            .gap(px(12.))
            .px(px(16.))
            .py(px(12.))
            .rounded(px(18.))
            .border_1()
            .border_color(rgb(p.line))
            .bg(rgb(p.surface))
            .cursor_pointer()
            .child(div().size(px(36.)).flex().items_center().justify_center().rounded(px(10.)).bg(rgb(p.chrome)).child(icon("ipad/people").size(px(18.))))
            .child(div().flex_1().min_w_0().flex().flex_col().child(div().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).child(pack_name(Pack::Spk))).child(div().text_size(px(13.)).text_color(rgb(p.muted)).child(pack_hint(Pack::Spk))))
            .child(div().font_family(theme::MONO).text_size(px(11.)).text_color(rgb(p.faint)).child(mb(Pack::Spk.size())))
            .child(sheet::switch("vp-ipad-spk-switch", on(Pack::Spk)))
            .on_click(cx.listener(|this, _, _, cx| this.packs_tick(Pack::Spk, cx)));
        let nothing = ticks.is_empty();
        let sum = div()
            .flex()
            .gap_2()
            .text_size(px(13.5))
            .text_color(rgb(if low { p.danger } else { p.muted }))
            .child(ta!("vp-need", size = mb(need)))
            .when_some(free, |d, free| d.child("·").child(ta!("vp-free-ipad", size = mb(free))));
        let facts = self.model_facts("model-facts-ipad-first", super::model_facts::speech_facts(), cx);
        div()
            .flex_1()
            .flex()
            .flex_col()
            .gap(px(16.))
            .child(Self::intro_heading(self.intro.narrow, t("vp-title"), Some(t("vp-lead"))))
            .child(grid)
            .child(speakers)
            .child(div().flex_1())
            .child(sum)
            .child(facts)
            .when(low, |d| d.child(div().flex().gap_2().text_size(px(13.)).text_color(rgb(p.danger)).child(t("vp-low-space-ipad"))))
            .child(
                div()
                    .flex()
                    .items_center()
                    .flex_wrap().gap(px(18.))
                    .child(Self::intro_button("vp-ipad-download", &if nothing { t("vp-download").to_string() } else { ta!("vp-download-size", size = mb(need)) }, false).when(low || nothing, |d| d.opacity(0.35)).on_click(cx.listener(move |this, _, _, cx| {
                        if !low && !nothing {
                            this.packs_first_download(cx);
                        }
                    })))
                    .child(Self::intro_link("vp-ipad-skip", t("vp-apple-skip")).on_click(cx.listener(|this, _, _, cx| {
                        this.packs_skip(cx);
                        this.intro_go(2, cx);
                    }))),
            )
            .child(div().flex().items_start().gap_2().text_size(px(12.5)).line_height(gpui_kit::relative(1.45)).text_color(rgb(p.faint)).child(icon("ipad/apple").size(px(13.))).child(div().flex_1().min_w_0().child(t("vp-apple-now"))))
    }

    fn ipad_packs_step_progress(&mut self, cx: &mut Context<Self>) -> gpui_kit::Div {
        let p = pal();
        let done = self.packs.all_here();
        let paused = self.packs.paused;
        div()
            .flex_1()
            .flex()
            .flex_col()
            .gap(px(16.))
            .child(Self::intro_heading(self.intro.narrow, if done { t("vp-all-ready") } else { t("vp-getting") }, Some(if done { t("vp-all-ready-hint") } else { t("vp-carry-on") })))
            .child(div().rounded(px(18.)).border_1().border_color(rgb(p.line)).bg(rgb(p.surface)).overflow_hidden().child(self.packs_progress_body(true, cx)))
            .child(div().flex_1())
            .child(
                div()
                    .flex()
                    .items_center()
                    .flex_wrap().gap(px(18.))
                    .child(Self::intro_button("vp-ipad-continue", if done { t("vp-next") } else { t("vp-continue") }, false).on_click(cx.listener(|this, _, _, cx| {
                        this.packs.showing_progress = false;
                        this.packs.asking = false;
                        this.intro_go(2, cx);
                    })))
                    .when(!done && self.packs.failed.is_none(), |d| {
                        d.child(Self::intro_link("vp-ipad-pause", if paused { t("vp-resume") } else { t("vp-pause") }).on_click(cx.listener(move |this, _, _, cx| if paused { this.packs_retry(None, cx) } else { this.packs_pause(cx) })))
                            .child(Self::intro_link("vp-ipad-cancel", t("vp-cancel")).text_color(rgb(p.faint)).on_click(cx.listener(|this, _, _, cx| {
                                this.packs_cancel(cx);
                                this.packs.showing_progress = false;
                            })))
                    })
                    .when(self.packs.failed.is_some(), |d| d.child(Self::intro_link("vp-ipad-retry", t("vp-retry")).on_click(cx.listener(|this, _, _, cx| this.packs_retry(None, cx))))),
            )
            .when(!done, |d| d.child(div().flex().items_start().gap_2().text_size(px(12.5)).line_height(gpui_kit::relative(1.45)).text_color(rgb(p.faint)).child(icon("info").size(px(13.))).child(div().flex_1().min_w_0().child(t("vp-src-note")))))
    }

    /// The iPad's toast under the status bar after an update: getting the packs back, back, or failed with Retry.
    pub(super) fn ipad_packs_toast(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let p = pal();
        let restoring = !self.packs.choice.restoring.is_empty();
        let back = self.packs.restored && self.packs.ready_at.is_some();
        let failed = restoring && self.packs.failed.is_some();
        let telling = restoring && self.packs_tell();
        if !(telling || back || failed) {
            return None;
        }
        let (names, size) = self.packs_restoring_said();
        let (lead, title, text): (AnyElement, String, String) = if back {
            (icon("ipad/check").size(px(18.)).text_color(rgb(0x1f_8a_4c)).into_any_element(), t("vp-back-done").into(), t("vp-all-ready-hint").into())
        } else if failed {
            (icon("ipad/cloud-off").size(px(18.)).text_color(rgb(p.warning)).into_any_element(), t("vp-back-failed").into(), t("vp-back-apple").into())
        } else {
            (icon("ipad/download").size(px(18.)).into_any_element(), t("vp-back-title").into(), ta!("vp-back-percent", percent = self.packs.percent()))
        };
        let _ = (names, size);
        let card = div()
            .id("vp-ipad-toast")
            .occlude()
            .flex()
            .items_center()
            .gap(px(12.))
            .px(px(16.))
            .py(px(10.))
            .min_w(px(360.))
            .rounded_full()
            .cursor_pointer()
            .child(lead)
            .child(div().flex_1().min_w_0().flex().flex_col().child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).child(title)).child(div().text_size(px(12.5)).text_color(rgb(p.muted)).child(text)))
            .when(!back && !failed, |d| d.child(ring(self.packs.got().map_or(0.0, Got::share), 24., p.accent)))
            .when(failed, |d| d.child(div().id("vp-ipad-toast-retry").text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).text_color(rgb(p.accent)).child(t("vp-retry")).on_click(cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.packs_retry(None, cx);
            }))))
            .on_click(cx.listener(|this, _, _, cx| {
                this.packs.details = true;
                cx.notify();
            }));
        Some(ipad::glass(card, false).into_any_element())
    }

    /// The iPad's Voice packs sheet, from the toast, the note or Settings: a ring, each pack, the source, and Pause,
    /// Retry or Cancel.
    pub(super) fn ipad_packs_sheet(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.packs.details {
            return None;
        }
        // Nothing chosen, coming or stopped: no sheet, rather than one saying an empty choice is ready.
        if !sheet_has_something(self.packs.choice.wanted.len(), self.packs.under_way(), self.packs.failed.is_some()) {
            self.packs.details = false;
            return None;
        }
        let p = pal();
        let got = self.packs.shown_got();
        let failed = self.packs.failed.is_some();
        let paused = self.packs.paused;
        let done = self.packs.all_here();
        let size = window.viewport_size();
        let (w, h) = (f32::from(size.width), f32::from(size.height));
        let link = |id: &'static str, text: &str, bold: bool| div().id(id).min_w(px(80.)).text_size(px(16.)).text_color(rgb(p.accent)).cursor_pointer().when(bold, |d| d.font_weight(FontWeight::SEMIBOLD)).child(text.to_string());
        let navbar = div()
            .flex()
            .items_center()
            .h(px(56.))
            .px(px(18.))
            .border_b_1()
            .border_color(rgb(p.line))
            .child(div().min_w(px(80.)).when(!done && !failed, |d| d.child(link("vp-sheet-pause", if paused { t("vp-resume") } else { t("vp-pause") }, false).on_click(cx.listener(move |this, _, _, cx| if paused { this.packs_retry(None, cx) } else { this.packs_pause(cx) })))))
            .child(div().flex_1().flex().justify_center().text_size(px(17.)).font_weight(FontWeight::SEMIBOLD).child(t("vp-packs")))
            .child(div().min_w(px(80.)).flex().justify_end().child(link("vp-sheet-done", t("vp-done"), true).on_click(cx.listener(|this, _, _, cx| {
                this.packs.details = false;
                cx.notify();
            }))));
        let hero_mark: AnyElement = if done {
            div().size(px(64.)).flex().items_center().justify_center().rounded_full().bg(rgb(0x1f_8a_4c)).text_color(rgb(0xff_ff_ff)).child(icon("ipad/check").size(px(30.))).into_any_element()
        } else if failed {
            div().size(px(64.)).flex().items_center().justify_center().rounded_full().bg(rgb(0xfd_f0_e1)).text_color(rgb(0xc4_6a_00)).child(icon("ipad/cloud-off").size(px(30.))).into_any_element()
        } else {
            ring(got.share(), 64., p.accent).into_any_element()
        };
        let hero = div()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(6.))
            .py(px(18.))
            .child(hero_mark)
            .child(div().pt_2().text_size(px(17.)).font_weight(FontWeight::SEMIBOLD).child(if done {
                t("vp-all-ready").to_string()
            } else if failed {
                t("vp-stopped").to_string()
            } else {
                of_said(got.done(), got.total())
            }))
            .child(div().text_size(px(13.5)).text_color(rgb(p.muted)).child(if done {
                t("vp-all-ready-hint").to_string()
            } else if failed {
                t("vp-unreachable").to_string()
            } else if paused {
                t("vp-paused").to_string()
            } else {
                [time_left(&got).map(|time| ta!("vp-left", time = time)), speed(&got)].into_iter().flatten().collect::<Vec<_>>().join(" · ")
            }));
        let group = |rows: Vec<AnyElement>| div().flex().flex_col().rounded(px(14.)).bg(rgb(p.chrome)).overflow_hidden().children(rows.into_iter().enumerate().map(|(i, r)| div().when(i > 0, |d| d.border_t_1().border_color(rgb(p.line))).child(r)));
        let head = |text: String| div().px(px(4.)).pt(px(14.)).pb(px(6.)).font_family(theme::MONO).text_size(px(10.5)).text_color(rgb(p.faint)).child(text.to_uppercase());
        let rows: Vec<AnyElement> = got
            .packs
            .iter()
            .map(|(pack, here, total)| {
                let share = if *total == 0 { 1.0 } else { *here as f32 / *total as f32 };
                let state = if here >= total {
                    t("vp-ready").to_string()
                } else if *here > 0 {
                    if failed { format!("{} {}%", t("vp-stopped-short"), (share * 100.0) as u32) } else if paused { t("vp-paused").to_string() } else { here_said(*here, *total) }
                } else if failed {
                    t("vp-stopped-short").to_string()
                } else if paused {
                    t("vp-paused").to_string()
                } else {
                    before_said(&got, *pack)
                };
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .px(px(16.))
                    .py(px(12.))
                    .child(div().flex().items_baseline().gap_2().text_size(px(15.)).child(pack_name(*pack)).when(*pack == Pack::Live, |d| d.child(div().text_size(px(12.)).text_color(rgb(p.faint)).child(pack_tag(*pack)))).child(div().flex_1()).child(div().text_size(px(13.)).text_color(rgb(if here >= total { 0x1f_8a_4c } else if failed && *here > 0 { p.warning } else { p.muted })).child(state)))
                    .when(here < total, |d| d.child(bar(share, 3., if failed { p.warning } else if paused { p.faint } else { p.accent })))
                    .into_any_element()
            })
            .collect();
        let n = rows.len();
        let source = got.source.clone().unwrap_or_else(|| "Alcyo".into());
        let source_row = |name: &str, hint: &str, on: bool| div().flex().items_center().gap_3().px(px(16.)).py(px(10.)).child(div().flex_1().flex().flex_col().child(div().text_size(px(15.)).child(name.to_string())).child(div().text_size(px(12.5)).text_color(rgb(p.faint)).child(hint.to_string()))).child(div().w(px(18.)).text_color(rgb(p.accent)).when(on, |d| d.child(icon("ipad/check").size(px(16.))))).into_any_element();
        let body = div()
            .id("vp-sheet-body")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(px(24.))
            .pb(px(24.))
            .child(hero)
            .when(failed, |d| {
                d.child(group(vec![div().id("vp-sheet-retry").flex().items_center().justify_center().gap_2().py(px(13.)).text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).text_color(rgb(p.accent)).cursor_pointer().child(icon("ipad/refresh").size(px(16.))).child(t("vp-retry")).on_click(cx.listener(|this, _, _, cx| this.packs_retry(None, cx))).into_any_element(), div().id("vp-sheet-modelscope").flex().justify_center().py(px(13.)).text_size(px(15.)).text_color(rgb(p.accent)).cursor_pointer().child(t("vp-try-modelscope")).on_click(cx.listener(|this, _, _, cx| this.packs_retry(Some("ModelScope"), cx))).into_any_element()]))
                    .child(div().px(px(4.)).pt_2().text_size(px(12.5)).text_color(rgb(p.faint)).child(format!("{} {}", t("vp-kept-note"), t("vp-back-apple"))))
            })
            .when(n > 0, |d| d.child(head(ta!("vp-n-packs", n = n))).child(group(rows)))
            .when(!done && !failed, |d| {
                d.child(head(t("vp-source").to_string()))
                    .child(group(vec![source_row(t("vp-official"), t("vp-faster-auto"), source == "Alcyo"), source_row("ModelScope", t("vp-faster-auto"), source == "ModelScope")]))
                    .child(div().px(px(4.)).pt_2().text_size(px(12.5)).text_color(rgb(p.faint)).child(t("vp-src-note")))
                    .child(div().pt(px(18.)).child(group(vec![div().id("vp-sheet-cancel").flex().justify_center().py(px(13.)).text_size(px(15.)).text_color(rgb(p.danger)).cursor_pointer().child(t("vp-cancel-download")).on_click(cx.listener(|this, _, _, cx| this.packs_cancel(cx))).into_any_element()])))
            });
        let sheet_w = 540f32.min(w - 40.);
        let sheet_h = 640f32.min(h - 80.);
        Some(
            div()
                .id("vp-sheet-layer")
                .occlude()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .bg(gpui_kit::hsla(0., 0., 0., 0.28))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.packs.details = false;
                    cx.notify();
                }))
                .child(
                    div()
                        .id("vp-sheet")
                        .occlude()
                        .w(px(sheet_w))
                        .h(px(sheet_h))
                        .flex()
                        .flex_col()
                        .rounded(px(16.))
                        .bg(rgb(p.surface))
                        .overflow_hidden()
                        .on_click(|_, _, cx| cx.stop_propagation())
                        .child(navbar)
                        .child(body),
                )
                .into_any_element(),
        )
    }

    /// The iPad's Settings › Speech rows for the packs: what is on this iPad, then what can be added.
    pub(super) fn sheet_packs(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let p = pal();
        // Where the page is narrow, the size and the download go under the pack's words rather than beside them.
        let stacked = self.sheet.stacks_rows();
        // Live captions are Chinese's: set in under it when it is the row just above, else said to be Chinese.
        let row = |pack: Pack, under: bool, cx: &mut Context<Self>| {
            let status = self.packs.status(pack);
            let id = |what: &str| ElementId::Name(format!("vp-ipad-set-{what}-{}", pack.id()).into());
            // The same state every other place that offers the pack reads.
            let right: AnyElement = if let Some(progress) = self.pack_progress(pack, &format!("vp-ipad-set-{}", pack.id()), cx) {
                progress
            } else if status.usable() {
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(div().font_family(theme::MONO).text_size(px(11.)).text_color(rgb(p.faint)).child(mb(pack.size())))
                    .when(status == Status::BuiltIn, |d| d.child(div().text_size(px(12.5)).text_color(rgb(p.faint)).child(t("vp-built-in"))))
                    .when(status != Status::BuiltIn, |d| d.child(div().id(id("delete")).text_color(rgb(p.danger)).cursor_pointer().child(icon("ipad/trash").size(px(18.))).on_click(cx.listener(move |this, _, _, cx| { this.packs_delete(pack, cx); }))))
                    .into_any_element()
            } else {
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(div().font_family(theme::MONO).text_size(px(11.)).text_color(rgb(p.faint)).child(mb(pack.size())))
                    .child(sheet::pill_button(id("get"), t("vp-download"), true, Some("download")).on_click(cx.listener(move |this, _, _, cx| {
                        let with = if pack == Pack::Live { vec![Pack::Zh, Pack::Live] } else { vec![pack] };
                        this.packs_download(&with, cx);
                    })))
                    .into_any_element()
            };
            let line = div().min_h(px(60.)).flex().items_center().gap(px(12.)).px(px(16.));
            sheet::stack_if(line, stacked)
                .when(under, |d| d.pl(px(32.)))
                .child(sheet::words_beside(div(), stacked).flex().flex_col().gap(px(2.)).py(px(8.)).child(div().flex().items_baseline().gap_2().text_size(px(15.)).font_weight(FontWeight::MEDIUM).child(pack_name(pack)).when(!under, |d| d.child(div().text_size(px(13.)).font_weight(FontWeight::NORMAL).text_color(rgb(p.muted)).child(pack_tag(pack))))).child(div().text_size(px(12.5)).text_color(rgb(p.faint)).child(pack_hint(pack))))
                .child(right)
                .into_any_element()
        };
        let (have, rest): (Vec<Pack>, Vec<Pack>) = [Pack::Zh, Pack::Live, Pack::Spk, Pack::En, Pack::Ja].into_iter().partition(|pack| self.packs.usable(*pack));
        let here: u64 = Pack::ALL.iter().map(|pack| self.packs.places.on_disk(*pack)).sum();
        let mut out = vec![];
        if !have.is_empty() {
            let rows: Vec<AnyElement> = have.iter().enumerate().map(|(i, pack)| row(*pack, under_chinese(&have, i), cx)).collect();
            out.push(div().flex().flex_col().gap(px(8.)).child(sheet::label(t("vp-on-this-ipad"), (here > 0).then(|| div().child(ta!("vp-on-ipad", size = mb(here))).into_any_element()))).child(sheet::group(rows)).child(div().px(px(4.)).text_size(px(12.5)).text_color(rgb(p.faint)).child(t("vp-delete-zh-note"))).into_any_element());
        }
        if !rest.is_empty() {
            let rows: Vec<AnyElement> = rest.iter().enumerate().map(|(i, pack)| row(*pack, under_chinese(&rest, i), cx)).collect();
            out.push(div().flex().flex_col().gap(px(8.)).child(sheet::label(t("vp-available"), None)).child(sheet::group(rows)).into_any_element());
        }
        let failed = self.packs.failed.is_some();
        out.push(
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .mt(px(-8.))
                .px(px(4.))
                .when(failed, |d| d.child(div().id("vp-ipad-set-retry").flex().gap_2().items_center().text_size(px(13.)).text_color(rgb(p.warning)).child(icon("ipad/cloud-off").size(px(15.))).child(div().flex_1().child(t("vp-unreachable"))).child(div().text_color(rgb(p.accent)).font_weight(FontWeight::SEMIBOLD).cursor_pointer().child(t("vp-retry"))).on_click(cx.listener(|this, _, _, cx| this.packs_retry(None, cx)))))
                .child(div().text_size(px(12.5)).line_height(gpui_kit::relative(1.45)).text_color(rgb(p.faint)).child(format!("{} {}", t("vp-src-note"), ta!("vp-bundled", size = mb(alcyo_models::embedding().size)))))
                .child(self.model_facts("model-facts-ipad-speech", super::model_facts::speech_facts(), cx))
                .into_any_element(),
        );
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A download that ended with what it was for still missing stops, with Retry: one asked for live captions
    /// that planned nothing (Chinese here, 24 s and 188 starts), or one that fetched a pack and left it short.
    /// What was asked for while it went is the next one's, and a download that brought everything is done.
    #[test]
    fn a_download_that_ended_short_stops_and_one_asked_for_meanwhile_still_comes() {
        assert!(ended_short(&[Pack::Live], &[], &[Pack::Live]), "planned nothing: stopped, not started every frame");
        assert!(ended_short(&[Pack::Zh], &[Pack::Zh], &[Pack::Zh]), "fetched and still short");
        assert!(!ended_short(&[Pack::Zh], &[Pack::Zh], &[Pack::En]), "English, asked for meanwhile, comes next");
        assert!(!ended_short(&[Pack::Live], &[Pack::Live], &[]), "all here: done");
        assert!(!ended_short(&[], &[], &[]));
    }

    /// The iPad with no pack chosen (a cold start, the model page done, a new meeting, the red listen button): the note
    /// says none is chosen, and tapping it, Not now or Choose never says "Voice packs ready" of nothing. Tapped itself
    /// it goes where packs are chosen; its buttons keep their taps (`cx.stop_propagation`). A download, stopped or
    /// arrived, still opens the sheet as before.
    /// Live captions are set in under Chinese only when Chinese is the row just above them: with Chinese on this iPad
    /// and the captions still to get, they head the list they are in, not indented under nothing.
    #[test]
    fn live_captions_are_set_in_only_under_chinese() {
        assert!(under_chinese(&[Pack::Zh, Pack::Live, Pack::Spk], 1));
        assert!(!under_chinese(&[Pack::Live, Pack::Spk, Pack::En, Pack::Ja], 0), "Chinese elsewhere: at the edge");
        assert!(!under_chinese(&[Pack::Spk, Pack::Live], 1));
        assert!(!under_chinese(&[Pack::Zh, Pack::Spk], 1));
        assert!(!under_chinese(&[], 0));
    }

    #[test]
    fn a_note_of_no_pack_never_opens_a_sheet_saying_ready() {
        assert_eq!(note_tap(Note::NoneYet, false), NoteTap::Speech);
        assert_eq!(note_tap(Note::NoneYet, true), NoteTap::Speech);
        for note in [Note::Waiting, Note::Apple, Note::Stopped, Note::ReadyListening, Note::ReadyNext] {
            assert_eq!(note_tap(note, false), NoteTap::Sheet, "{note:?}");
        }
        assert_eq!(note_tap(Note::NoSpeakers, false), NoteTap::Nothing, "its own Download button, not a sheet of nothing");
        assert_eq!(note_tap(Note::NoSpeakers, true), NoteTap::Sheet);
        // Opened by any way, the sheet has nothing to say of an empty choice with nothing coming or stopped.
        assert!(!sheet_has_something(0, false, false));
        assert!(sheet_has_something(1, false, false), "packs wanted: here (ready) or to come");
        assert!(sheet_has_something(0, true, false), "a download under way");
        assert!(sheet_has_something(0, false, true), "one that stopped, with Retry");
    }

    #[test]
    fn sizes_read_as_the_design_writes_them() {
        assert_eq!(mb(239_549_735), "240 MB");
        assert_eq!(mb(797_000_000), "797 MB");
        assert_eq!(mb(1_362_000_000), "1.36 GB");
    }

    #[test]
    fn a_language_needs_its_own_pack() {
        assert_eq!(pack_for_language("zh-CN"), Some(Pack::Zh));
        assert_eq!(pack_for_language("ja-JP"), Some(Pack::Ja));
        assert_eq!(pack_for_language("auto"), None);
    }

    #[test]
    fn every_place_reads_one_state_for_a_pack() {
        let spk = Pack::Spk.size();
        let now = Got { packs: vec![(Pack::Zh, 240, 240), (Pack::Spk, 35, spk)], ..Default::default() };
        let st = |status, wanted, now: Option<&Got>, last: Option<&Got>, paused, failed| pack_state(Pack::Spk, status, wanted, now, last, paused, failed);
        // Downloading, wherever it was started: the voice card reads what Settings › Speech reads.
        assert_eq!(st(Status::Missing, true, Some(&now), None, false, false), PackState::Downloading { here: 35, total: spk });
        // Asked for while something else downloads: waiting its turn, not offered again.
        let other = Got { packs: vec![(Pack::En, 10, 600)], ..Default::default() };
        assert_eq!(st(Status::Missing, true, Some(&other), None, false, false), PackState::Waiting { after: Some(Pack::En) });
        assert!(PackState::Waiting { after: None }.under_way());
        // In the download, behind the pack fetching now: it says which, not a bare "queued".
        let behind = Got { packs: vec![(Pack::Zh, 40, 240), (Pack::Spk, 0, spk)], ..Default::default() };
        assert_eq!(st(Status::Missing, true, Some(&behind), None, false, false), PackState::Waiting { after: Some(Pack::Zh) });
        // Its turn, before its first byte: downloading, not waiting.
        let first = Got { packs: vec![(Pack::Spk, 0, spk)], checking: true, ..Default::default() };
        assert_eq!(st(Status::Missing, true, Some(&first), None, false, false), PackState::Downloading { here: 0, total: spk });
        // Nothing downloading yet (a stopped download letting go): starting, not after anything.
        assert_eq!(st(Status::Missing, true, None, None, false, false), PackState::Waiting { after: None });
        // Paused (before or after its thread said so) and failed keep how far it got.
        assert_eq!(st(Status::Missing, true, Some(&now), None, true, false), PackState::Paused { here: 35, total: spk });
        assert_eq!(st(Status::Missing, true, None, Some(&now), true, false), PackState::Paused { here: 35, total: spk });
        assert_eq!(st(Status::Missing, true, None, Some(&now), false, true), PackState::Failed { here: 35, total: spk });
        // Cancelled: no longer wanted, offered with Download again.
        assert_eq!(st(Status::Missing, false, None, Some(&now), false, false), PackState::Missing);
        assert!(!PackState::Missing.under_way());
        // Here: done, whatever the last download said.
        assert_eq!(st(Status::Downloaded, true, None, Some(&now), false, false), PackState::Here);
        // An update fetching shows its progress.
        assert_eq!(st(Status::Outdated, true, Some(&now), None, false, false), PackState::Downloading { here: 35, total: spk });
        // A finished pack in a download still going is here.
        let done = Got { packs: vec![(Pack::Spk, spk, spk), (Pack::En, 1, 600)], ..Default::default() };
        assert_eq!(st(Status::Downloaded, true, Some(&done), None, false, false), PackState::Here);
    }

    #[test]
    fn a_row_without_bytes_says_what_it_waits_for() {
        let got = Got { packs: vec![(Pack::Zh, 239, 239), (Pack::Live, 0, 167), (Pack::Spk, 0, 132)], checking: true, ..Default::default() };
        // Chinese is done; live captions' turn has come, before its first byte (the sources are being raced).
        assert_eq!(fetching_now(&got), Some(Pack::Live));
        assert_eq!(before(&got, Pack::Live), Before::Connecting);
        // Telling speakers apart comes after live captions.
        assert_eq!(before(&got, Pack::Spk), Before::After(Pack::Live));
        // All done: nothing is waited for.
        let done = Got { packs: vec![(Pack::Zh, 239, 239)], ..Default::default() };
        assert_eq!(fetching_now(&done), None);
    }

    #[test]
    fn the_time_left_rounds_up() {
        let got = Got { packs: vec![(Pack::Zh, 0, 84_000_000)], speed: 8_400_000, ..Default::default() };
        assert_eq!(time_left(&got).as_deref(), Some("10 s"));
        let got = Got { packs: vec![(Pack::En, 0, 665_000_000)], speed: 8_400_000, ..Default::default() };
        assert_eq!(time_left(&got).as_deref(), Some("2 min"));
    }

    #[test]
    fn the_board_says_a_voice_pack_is_needed_only_when_listening_would_be_refused() {
        // Nothing to hear with and nothing coming: the welcome says so before listen is pressed.
        assert!(needs_pack(false, false, false, false));
        // A pack here, the system's recognizer, a download under way or wanted, or one stopped (said by its own row).
        assert!(!needs_pack(true, false, false, false));
        assert!(!needs_pack(false, true, false, false));
        assert!(!needs_pack(false, false, true, false));
        assert!(!needs_pack(false, false, false, true));
    }
}
