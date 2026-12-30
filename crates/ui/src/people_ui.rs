//! People (round 8, feature 2), as the design demo in promo/mockup/round8 shows them: who is in a meeting when it
//! starts, Settings › People with a page for each person, recording a voiceprint, and saving a meeting's speaker as
//! a person. A child of `app` beside ipad.rs; the saved people and their matching live in `alcyo_agent::people`.

use super::ipad_dialogs::{well, Look, MenuRow};
use super::*;
use alcyo_agent::people::{self as folk, Alias, People, Person, Problem, Voiceprint};
use gpui_kit::{AnyElement, BoxShadow, ElementId, FontWeight};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

/// More saved people than this, and the new meeting's grid gives way to a search and a list.
pub(super) const GRID_MOST: usize = 12;

/// The iPad's "who is in this meeting" card at its widest.
const WHO_W: f32 = 660.;

/// Where the iPad's "who is in this meeting" card goes in a window of `w` by `h` whose safe area leaves `safe_top` and `safe_bottom`: centred, as
/// wide as it is drawn or the window less its margins, never taller than what is left, its rows stacked once narrow.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct WhoFit {
    pub margin: f32,
    pub top: f32,
    pub bottom: f32,
    pub card_w: f32,
    pub max_h: f32,
    pub pad: f32,
    pub low: bool,
    pub stack: bool,
}

pub(super) fn who_fit(w: f32, h: f32, safe_top: f32, safe_bottom: f32) -> WhoFit {
    let margin: f32 = if w < 500. || h < 500. { 12. } else { 24. };
    let (top, bottom) = (margin.max(safe_top + 8.), margin.max(safe_bottom + 8.));
    let card_w = WHO_W.min(w - 2. * margin).max(0.);
    WhoFit { margin, top, bottom, card_w, max_h: (h - top - bottom).max(0.), pad: if card_w < 420. { 18. } else { 28. }, low: h < 500., stack: card_w < 440. }
}
/// The most people not saved the stepper counts to.
const OTHERS_MOST: usize = 8;

/// The fewest and most people not saved an exact count may add to `ticked` saved ones: together no more than the
/// voices a meeting tells apart ([`MOST_SPEAKERS`], what it keeps as its number), and one at least, never "exactly
/// nobody". With that many ticked already, none: the names are all kept, to say who is who.
fn others_bounds(ticked: usize) -> (usize, usize) {
    let most = MOST_SPEAKERS.saturating_sub(ticked).min(OTHERS_MOST);
    (usize::from(ticked == 0).min(most), most)
}

/// The people not saved an exact count adds, as its stepper shows them and the meeting starts with them.
fn others_counted(ticked: usize, others: usize) -> usize {
    let (fewest, most) = others_bounds(ticked);
    others.clamp(fewest, most)
}

/// Which of its sayings the new meeting's dialog shows under it, for `ticked` saved people.
#[derive(Clone, Copy, Debug, PartialEq)]
enum WhoSays {
    /// "N people: S saved, O not saved", N what the meeting keeps.
    Exact,
    /// Nobody ticked, Auto: up to 8 voices.
    Auto,
    /// Some ticked, Auto: them and anyone else heard, up to 8 in all.
    Named,
    /// As many ticked as voices are told apart, or more: their names, all kept to say who is who, and up to 8 voices.
    NamesOverVoices,
}

fn who_says(ticked: usize, exact: bool) -> WhoSays {
    match (ticked, exact) {
        (n, true) if n <= MOST_SPEAKERS => WhoSays::Exact,
        (0, false) => WhoSays::Auto,
        (n, false) if n < MOST_SPEAKERS => WhoSays::Named,
        _ => WhoSays::NamesOverVoices,
    }
}

/// How many voices an exact count tells apart, the number the meeting keeps: at most [`MOST_SPEAKERS`], however
/// many names are ticked.
fn exact_voices(ticked: usize, others: usize) -> usize {
    (ticked + others_counted(ticked, others)).min(MOST_SPEAKERS)
}

fn alpha(color: u32, a: f32) -> Hsla {
    let mut c: Hsla = rgb(color).into();
    c.a = a;
    c
}

fn name_id(prefix: &str, part: impl std::fmt::Display) -> ElementId {
    ElementId::Name(format!("{prefix}-{part}").into())
}

/// The colours an avatar takes, by the name, as the demo's: a soft fill and its letter.
fn avatar_colors(name: &str) -> (u32, u32) {
    const PAIRS: [(u32, u32); 6] = [(0xfa_d2_e2, 0xc2_18_5b), (0xd4_e1_fc, 0x2f_4f_d0), (0xd0_ef_db, 0x23_8a_3a), (0xff_e2_bd, 0xc8_62_00), (0xe2_d6_fa, 0x62_3a_dc), (0xdf_df_e6, 0x45_45_4c)];
    // A saved person takes the colour of their place in the list, so neighbours differ; anyone else by their name.
    let at = SAVED_ORDER.with(|o| o.borrow().iter().position(|n| n == name));
    let (soft, strong) = PAIRS[at.unwrap_or_else(|| name.chars().map(|c| c as usize).sum::<usize>()) % PAIRS.len()];
    if theme::is_dark() {
        (strong, 0xff_ff_ff)
    } else {
        (soft, strong)
    }
}

/// How long the new person's name rests before spellings heard are suggested for it.
const NAME_SETTLES: Duration = Duration::from_millis(1500);

thread_local! {
    /// The saved people's names in their list's order, for their avatars' colours.
    pub(super) static SAVED_ORDER: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
    /// The saved people as the board last wrote them, to find what a rename changed.
    static BOARD_ROSTER: std::cell::RefCell<Option<alcyo_board::names::Roster>> = const { std::cell::RefCell::new(None) };
}

/// A round avatar with the person's initial.
pub(super) fn avatar(name: &str, size: f32) -> gpui_kit::Div {
    let (bg, fg) = avatar_colors(name);
    div()
        .flex_none()
        .size(px(size))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(if theme::is_dark() { alpha(bg, 0.35) } else { rgb(bg).into() })
        .text_color(rgb(fg))
        .text_size(px(size * 0.42))
        .font_weight(FontWeight::BOLD)
        .child(folk::initial(name))
}

/// A recording of someone's voice, for a voiceprint.
pub(super) struct Recorder {
    /// Whose voice: a saved person, or the person being added.
    pub(super) person: Option<String>,
    /// The first time, in a sheet of its own; afterwards in place on the person's page.
    pub(super) sheet: bool,
    pub(super) state: RecState,
    samples: Arc<Mutex<Vec<f32>>>,
    level: Arc<AtomicU32>,
    stop: Arc<AtomicBool>,
    started: Instant,
    /// Adding a sample to the voiceprint there is, rather than starting over.
    pub(super) adding: bool,
    /// What the check found, once it is done.
    result: Arc<Mutex<Option<Result<Voiceprint, (Vec<Problem>, folk::Sample)>>>>,
    /// The level over time, as it was heard, for the meter.
    pub(super) meter: Vec<f32>,
    /// Why the microphone could not be opened, if it could not.
    failed: Arc<Mutex<Option<String>>>,
}

impl Drop for Recorder {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum RecState {
    Ready,
    Recording,
    Checking,
    Good,
    Poor,
}

/// The new meeting's dialog: who is ticked, and how many others.
pub(super) struct Who {
    pub(super) ticked: Vec<String>,
    pub(super) exact: bool,
    pub(super) others: usize,
    /// Start listening as soon as the meeting starts (the long list's switch).
    pub(super) listen: bool,
}

pub(super) struct PeopleUi {
    pub(super) all: People,
    path: Option<PathBuf>,
    /// Settings › People: whose page is open.
    pub(super) open: Option<String>,
    pub(super) who: Option<Who>,
    /// The new person's sheet is out.
    pub(super) adding: bool,
    /// A meeting's speaker being saved as a person.
    pub(super) save_as: Option<String>,
    /// Into this saved person, rather than a new one.
    pub(super) save_into: Option<String>,
    pub(super) recorder: Option<Recorder>,
    /// Asking before a person's voiceprint goes.
    pub(super) deleting: Option<String>,
    /// Asking before a person goes.
    pub(super) removing: Option<String>,
    pub(super) name: Entity<InputState>,
    pub(super) note: Entity<InputState>,
    /// The name in Latin letters, on the desktop's person page.
    pub(super) latin: Entity<InputState>,
    pub(super) alias: Entity<InputState>,
    pub(super) search: Entity<InputState>,
    desk_scroll: super::VirtualList,
    voice_bytes: std::cell::Cell<Option<u64>>,
    /// The alias field is out.
    pub(super) typing_alias: bool,
    /// The name or note on a person's page is being changed.
    pub(super) editing: bool,
    /// On the desktop, whose name, note and Latin spelling the fields hold.
    pub(super) desk_loaded: Option<String>,
    /// Other names typed for the speaker being saved, and those taken off.
    pub(super) save_aliases: Vec<Alias>,
    pub(super) save_dropped: Vec<String>,
    /// The speaker saved as a person a moment ago, and when.
    pub(super) saved_now: Option<(String, Instant)>,
    /// When the new person's name was last typed: spellings heard are suggested once it has settled.
    named_at: Option<Instant>,
    /// Misheard spellings found in past meetings, by person id, once looked for.
    suggestions: HashMap<String, Vec<(String, usize)>>,
    /// Recent transcripts' lines, to look for misheard spellings in, read once.
    corpus: Option<Arc<Vec<String>>>,
}

impl PeopleUi {
    pub(super) fn new(folder: Option<PathBuf>, window: &mut Window, cx: &mut App) -> Self {
        let path = folder.map(|f| People::path(&f));
        let all = path.as_deref().map(People::load).unwrap_or_default();
        Self {
            all,
            path,
            open: None,
            who: None,
            adding: false,
            save_as: None,
            save_into: None,
            recorder: None,
            deleting: None,
            removing: None,
            name: cx.new(|cx| InputState::new(window, cx)),
            note: cx.new(|cx| InputState::new(window, cx)),
            latin: cx.new(|cx| InputState::new(window, cx)),
            alias: cx.new(|cx| InputState::new(window, cx)),
            search: cx.new(|cx| InputState::new(window, cx)),
            desk_scroll: super::VirtualList::new(),
            voice_bytes: std::cell::Cell::new(None),
            typing_alias: false,
            editing: false,
            desk_loaded: None,
            save_aliases: vec![],
            save_dropped: vec![],
            saved_now: None,
            named_at: None,
            suggestions: HashMap::new(),
            corpus: None,
        }
    }

    pub(super) fn save(&self) -> Result<()> {
        self.voice_bytes.set(None);
        match &self.path {
            Some(path) => self.all.save(path),
            None => Ok(()),
        }
    }

    pub(super) fn clear(&mut self) {
        self.all = People::default();
        self.open = None;
        self.voice_bytes.set(None);
    }

    fn voiceprint_kb(&self) -> u64 {
        let bytes = self.voice_bytes.get().unwrap_or_else(|| {
            let bytes = self.all.voiceprint_bytes();
            self.voice_bytes.set(Some(bytes));
            bytes
        });
        bytes.div_ceil(1024)
    }

}

/// The level meter's latest reading, kept as the bits of an f32.
fn store_level(level: &AtomicU32, v: f32) {
    level.store(v.to_bits(), Ordering::Relaxed);
}

fn read_level(level: &AtomicU32) -> f32 {
    f32::from_bits(level.load(Ordering::Relaxed))
}

/// Who said a sentence, and how that was decided.
#[derive(Debug, Default, PartialEq)]
pub(super) struct Named {
    pub name: Option<String>,
    pub how: &'static str,
    /// A speaker this meeting had named, found to be a saved person and renamed everywhere: from, to.
    pub renamed: Option<(String, String)>,
    /// The saved person this sentence was recognised as, by its voice or its voice's.
    pub person: Option<String>,
}

/// Who said a sentence heard while speakers are told apart, of `seconds` with its voiceprint and the diarization
/// model's slot, if any. In order: the one person ticked when the meeting has only them; a saved person's voice
/// (when `recognise` is on); a voice this meeting has heard; the name its slot last had; whoever spoke `last`. A
/// sentence nothing can tell, as the first words of a meeting are when they are too short for a voiceprint, starts a
/// speaker of its own rather than being left without one, and its slot keeps that name for the voice that follows.
/// `slots` holds the name each slot last had.
///
/// The last speaker's name is only borrowed for a slot not yet named: shown for that sentence, but not written to the
/// slot nor added to their speech, as nothing said it was them. Otherwise the slot kept it, and every later voice in
/// it, however unlike, joined theirs (AISHELL-4: a new slot's first 1.07 s and 0.602 s). The slot is named by the
/// first sentence its voice can tell: someone new, or the last speaker after all.
///
/// Short sentences say little about a voice, so a speaker the meeting named is renamed to a saved person later, all
/// their lines with them: once a sentence of their slot is recognised as that person and the speaker's speech so far
/// is more like that person than like anyone else ([`slot_was_theirs`]), or once they have said enough that all their
/// speech together is clearly that person's ([`folk::compare_speaker`]). One speaker is renamed at a time.
///
/// A device's diagnostics get each sentence's best saved voice, its score, the runner-up and the bar
/// ("speech.person"), and how the speaker it went to compares, all their speech together ("speech.person.speaker").
#[allow(clippy::too_many_arguments)]
pub(super) fn name_speaker(live: &mut Live, people: &[Person], recognise: bool, slots: &mut HashMap<usize, String>, last: Option<String>, print: Option<&[f32]>, seconds: f64, slot: Option<usize>) -> Named {
    let ticked = live.people();
    let mut named = Named { how: "nobody yet", ..Named::default() };
    // A meeting of one, who was ticked: every line is theirs.
    if live.participants() == Some(1) && ticked.len() == 1 {
        if let Some(person) = people.iter().find(|p| p.id == ticked[0]) {
            named.name = Some(person.name.clone());
            named.how = "only person";
        }
    }
    let known = if recognise { folk::known(people, &ticked) } else { vec![] };
    let saved = |name: &str| known.iter().any(|k| k.name == name);
    let slot_name = slot.and_then(|slot| slots.get(&slot)).cloned();
    if let (None, Some(print)) = (&named.name, print) {
        // A sentence more like one of the meeting's unnamed speakers than like anyone saved is not a saved person's.
        let unnamed: Vec<Vec<f32>> = live.heard().into_iter().filter(|(name, _, _)| !saved(name)).map(|(_, c, _)| to_f32(&c)).collect();
        let m = folk::compare_among(&known, print, seconds, &unnamed);
        if !known.is_empty() {
            let who = |at: Option<(usize, f32)>| at.map(|(i, score)| serde_json::json!({ "name": known[i].name, "score": (score * 1000.0).round() / 1000.0 }));
            alcyo_diag::event("speech.person", serde_json::json!({
                "seconds": (seconds * 100.0).round() / 100.0, "best": who(m.best), "runner_up": who(m.runner_up), "threshold": m.threshold,
                "short": seconds < folk::RECOGNISE_SECONDS, "recognised": m.person.map(|i| known[i].name.clone()),
            }));
        }
        if let Some(i) = m.person {
            let person = known[i].name.clone();
            // The name the slot had before the voice could tell, such as a first word's: this person too, unless the
            // speech heard under that name is more like someone else's.
            if let Some(before) = slot_name.as_deref().filter(|n| *n != person && !saved(n)) {
                if slot_was_theirs(live, &known, i, before) {
                    live.rename_speaker(before, &person);
                    named.renamed = Some((before.to_string(), person.clone()));
                }
            }
            named.name = Some(live.join_known_voice(print, &person));
            named.person = Some(person);
            named.how = "saved voice";
        } else if let Some(heard) = live.identify_voice(print, seconds, slot_name.as_deref()) {
            named.how = "voice";
            named.name = Some(heard);
        }
    }
    if named.name.is_none() {
        named.name = slot_name.clone();
        named.how = "slot";
    }
    // Borrowed for a slot not yet named (a named one went by its name above): for this sentence only.
    let borrowed = named.name.is_none() && last.is_some() && slot.is_some();
    if named.name.is_none() {
        named.name = last;
        named.how = "last speaker";
    }
    if named.name.is_none() {
        named.name = Some(alcyo_board::speakers::next_name(live.speakers().iter().map(String::as_str)));
        named.how = "new speaker";
    }
    if let (Some(print), Some(name), false) = (print, &named.name, borrowed) {
        live.add_heard(name, print, seconds);
    }
    if named.renamed.is_none() && !known.is_empty() {
        settle_speakers(live, &known, &mut named);
    }
    if let Some((from, to)) = &named.renamed {
        for name in slots.values_mut().filter(|name| *name == from) {
            *name = to.clone();
        }
    }
    if let (Some(slot), Some(name), false) = (slot, &named.name, borrowed) {
        slots.insert(slot, name.clone());
    }
    named
}

/// Whether the speaker a slot was named before its voice could tell is the saved person `known[i]`, just recognised
/// in that slot. The slot says so, unless the speech heard under that name is more like another saved person or
/// another of the meeting's speakers, or hardly like this person at all ([`SLOT_FLOOR`]). A second of short lines
/// says little, but the slot stays with one person while at most eight talk.
fn slot_was_theirs(live: &Live, known: &[folk::Known], i: usize, before: &str) -> bool {
    let heard = live.heard();
    let Some((_, mine, _)) = heard.iter().find(|(name, _, _)| name == before) else { return true };
    let mine = to_f32(mine);
    let like = |v: &[f32]| v.iter().zip(&mine).map(|(a, b)| a * b).sum::<f32>();
    let person = &known[i].name;
    let theirs = heard.iter().filter(|(name, _, _)| name == person).map(|(_, c, _)| like(&to_f32(c))).fold(like(&known[i].centroid), f32::max);
    let others = known.iter().filter(|k| k.name != *person).map(|k| like(&k.centroid));
    let others = others.chain(heard.iter().filter(|(name, _, _)| name != before && name != person).map(|(_, c, _)| like(&to_f32(c))));
    theirs >= SLOT_FLOOR && others.fold(f32::MIN, f32::max) < theirs
}

/// Less alike than this with the saved voice, the speech a slot was first named for is not taken to be theirs.
/// Two seconds of one person's short lines scored 0.26 or more with their own saved voice nine times in ten, a median
/// of 0.52 (two meetings of four, `examples/voiceprint-match.rs`).
const SLOT_FLOOR: f32 = 0.25;

/// A speaker this meeting named whose speech, all of it together, is now clearly a saved person's is renamed to them:
/// the speaker of this sentence first, then the others.
fn settle_speakers(live: &mut Live, known: &[folk::Known], named: &mut Named) {
    let saved = |name: &str| known.iter().any(|k| k.name == name);
    let heard: Vec<(String, Vec<f32>, f64)> = live.heard().into_iter().filter(|(name, _, _)| !saved(name)).map(|(name, c, s)| (name, to_f32(&c), s)).collect();
    let mut order: Vec<&(String, Vec<f32>, f64)> = heard.iter().collect();
    order.sort_by_key(|(name, _, _)| Some(name) != named.name.as_ref());
    for (name, centroid, seconds) in order {
        let others: Vec<Vec<f32>> = heard.iter().filter(|(other, _, _)| other != name).map(|(_, c, _)| c.clone()).collect();
        let m = folk::compare_speaker(known, centroid, *seconds, &others);
        let this = Some(name) == named.name.as_ref();
        if this {
            let who = |at: Option<(usize, f32)>| at.map(|(i, score)| serde_json::json!({ "name": known[i].name, "score": (score * 1000.0).round() / 1000.0 }));
            alcyo_diag::event("speech.person.speaker", serde_json::json!({
                "speaker": name, "seconds": (seconds * 100.0).round() / 100.0, "best": who(m.best), "runner_up": who(m.runner_up), "threshold": m.threshold,
                "recognised": m.person.map(|i| known[i].name.clone()),
            }));
        }
        let Some(i) = m.person else { continue };
        let person = known[i].name.clone();
        live.rename_speaker(name, &person);
        live.add_recognised(&person);
        named.renamed = Some((name.clone(), person.clone()));
        if this {
            named.name = Some(person.clone());
            named.person = Some(person);
            named.how = "voice, then saved voice";
        }
        return;
    }
}

fn to_f32(v: &[f64]) -> Vec<f32> {
    v.iter().map(|x| *x as f32).collect()
}

impl Workbench {
    fn models(&self) -> alcyo_audio::Models {
        alcyo_audio::Models::new(self.packs.places.dirs())
    }

    /// Whether the voice pack that tells speakers apart, and makes voiceprints, is here.
    pub(super) fn voiceprints_usable(&self) -> bool {
        self.packs.usable(alcyo_models::voice::Pack::Spk)
    }

    /// The people of this meeting whose names the model hears: ticked when it started, and recognised in it.
    pub(super) fn meeting_people(&self) -> Vec<&Person> {
        folk::in_meeting(&self.people.all.people, &self.live.people(), &self.live.recognised())
    }

    /// The glossary the model hears: the user's, with this meeting's people.
    pub(super) fn meeting_glossary(&self) -> Glossary {
        // The meeting's scene pack rides beside it, hints only: it never rewrites the transcript (#389).
        Glossary { pack: self.scene_hints(), ..folk::glossary_with(&Glossary::parse(&self.form.saved.glossary), &self.meeting_people()) }
    }

    /// Tell the model this meeting's people, as they change.
    pub(super) fn refresh_people(&mut self) {
        let glossary = self.meeting_glossary();
        self.session().set_glossary(glossary);
    }

    /// The saved person named for the first time in this meeting: kept with them, and their names reach the model.
    pub(super) fn person_recognised(&mut self, name: &str) {
        let id = self.live.id().to_string();
        if self.people.all.recognised(&id, &[name.to_string()]) {
            let _ = self.people.save();
        }
        self.refresh_people();
    }

    /// Add a line as heard, its names written the way this meeting's people are saved. Gives its id.
    pub(super) fn add_heard_line(&mut self, speaker: Option<&str>, text: &str, asr_ms: Option<u128>) -> String {
        let people = self.meeting_people();
        match folk::rewrite(text, &people) {
            Some((written, fixes)) => {
                let names: Vec<serde_json::Value> = fixes.iter().map(|f| serde_json::json!({ "heard": f.heard, "name": f.name, "misheard": f.misheard })).collect();
                let heard = self.heard.clone().unwrap_or_else(|| text.to_string());
                let id = self.live.add_corrected_line(speaker, &written, &heard, serde_json::Value::from(names), asr_ms);
                id
            }
            None => self.live.add_line(speaker, text, asr_ms),
        }
    }

    /// The line's text after its names were put right, if they were.
    pub(super) fn line_text_now(&self, id: &str) -> Option<String> {
        let i = self.live.line_index(id)?;
        self.live.lines[i]["text"].as_str().map(str::to_string)
    }

    // ---------- the new meeting's dialog ----------

    /// New meeting: ask who is in it first.
    pub(super) fn ask_who(&mut self, cx: &mut Context<Self>) {
        self.people.who = Some(Who { ticked: vec![], exact: false, others: 2, listen: true });
        self.ipad.menu = None;
        cx.notify();
    }

    /// Whether the new meeting's dialog is the topmost thing over the window: up, with none of the sheets it opens
    /// (adding someone, saving a speaker, a voice being recorded, a removal to confirm) over it, which keep their keys.
    pub(super) fn who_on_top(&self) -> bool {
        let p = &self.people;
        p.who.is_some() && !p.adding && p.save_as.is_none() && !p.recorder.as_ref().is_some_and(|r| r.sheet) && p.deleting.is_none() && p.removing.is_none()
    }

    /// Start the meeting with the people ticked, or none when skipped.
    pub(super) fn start_with_people(&mut self, skip: bool, cx: &mut Context<Self>) {
        let Some(who) = self.people.who.take() else { return };
        self.new_meeting(cx);
        if !skip {
            self.live.set_people(&who.ticked);
            self.set_participants(who.exact.then(|| exact_voices(who.ticked.len(), who.others)), cx);
        }
        // The long list asks whether to listen at once; the grid's dialog starts the meeting quiet.
        if who.listen && self.people.all.people.len() > GRID_MOST && crate::platform::ipad_layout() && !self.pipeline.listening() {
            self.toggle_mic();
        }
        self.refresh_people();
        cx.notify();
    }

    fn toggle_tick(&mut self, id: &str) {
        if let Some(who) = self.people.who.as_mut() {
            if let Some(i) = who.ticked.iter().position(|x| x == id) {
                who.ticked.remove(i);
            } else {
                who.ticked.push(id.to_string());
            }
        }
    }

    /// What the new meeting's dialog says under it: who is expected, the important part in bold.
    /// The number said is the one the meeting starts with ([`exact_voices`]). Ticked past the voices told apart, the
    /// names are all kept, to say who is who, and it says so rather than a count larger than it keeps.
    fn who_summary(&self, ticked: &[String], exact: bool, others: usize) -> Vec<(String, bool)> {
        let names = || -> Vec<String> { ticked.iter().filter_map(|id| self.people.all.get(id).map(|p| p.name.clone())).collect() };
        match who_says(ticked.len(), exact) {
            WhoSays::Exact => {
                let others = others_counted(ticked.len(), others);
                vec![(ta!("ppl-total-bold", total = exact_voices(ticked.len(), others)), true), (ta!("ppl-total-rest", saved = ticked.len(), others = others), false)]
            }
            WhoSays::Auto => vec![(t("ppl-auto-a").to_string(), false), (t("ppl-auto-b").to_string(), true), (t("ppl-auto-c").to_string(), false)],
            WhoSays::Named => vec![(names_phrase(&names()), true), (t("ppl-auto-named-rest").to_string(), false)],
            WhoSays::NamesOverVoices => vec![(names_phrase(&names()), true), (t("ppl-names-over-voices").to_string(), false)],
        }
    }

    /// The new meeting's dialog: saved people to tick, how many others, and a way to import a recording instead.
    pub(super) fn who_dialog(&mut self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let who = self.people.who.as_ref()?;
        let ipad = crate::platform::ipad_layout();
        let (ticked, exact, others) = (who.ticked.clone(), who.exact, others_counted(who.ticked.len(), who.others));
        if !ipad {
            return Some(self.who_dialog_desktop(&ticked, exact, others, cx));
        }
        let p = pal();
        let people = self.people.all.people.clone();
        let many = people.len() > GRID_MOST;
        let empty = people.is_empty();
        let query = self.people.search.read(cx).value().trim().to_lowercase();
        let tick_mark = |on: bool| {
            div()
                .flex_none()
                .size(px(22.))
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .map(|d| if on { d.bg(rgb(p.accent)).text_color(rgb(p.paper)).child(icon("ipad/check").size(px(13.))) } else { d.border(px(1.5)).border_color(rgb(if theme::is_dark() { 0x5a_5a_5e } else { 0xc7_c7_cc })) })
        };
        let size = window.viewport_size();
        let safe = crate::platform::safe_area(window);
        let fit = who_fit(f32::from(size.width), f32::from(size.height), f32::from(safe.top), f32::from(safe.bottom));
        let body: AnyElement = if empty {
            // Nobody saved yet: one row saying what saving people does; its button below the words once narrow.
            div()
                .flex()
                .when(fit.stack, |d| d.flex_col().items_end())
                .when(!fit.stack, |d| d.items_center())
                .gap(px(if fit.stack { 12. } else { 16. }))
                .p(px(if fit.stack { 16. } else { 22. }))
                .rounded(px(18.))
                .bg(well())
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .when(fit.stack, |d| d.w_full())
                        .flex()
                        .items_center()
                        .gap(px(if fit.stack { 12. } else { 16. }))
                        .child(div().flex_none().size(px(if fit.stack { 40. } else { 52. })).rounded_full().flex().items_center().justify_center().bg(rgb(p.surface)).text_color(rgb(p.muted)).child(icon("ipad/people").size(px(if fit.stack { 20. } else { 24. }))))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap(px(3.))
                                .child(div().text_size(px(15.5)).font_weight(FontWeight::SEMIBOLD).child(t("ppl-none-saved")))
                                .child(div().text_size(px(13.)).text_color(rgb(p.muted)).line_height(gpui_kit::relative(1.5)).child(t("ppl-none-saved-hint"))),
                        ),
                )
                .child(super::sheet::pill_button("who-add-people", t("ppl-add-people"), true, Some("person-plus")).on_click(cx.listener(|this, _, window, cx| {
                    this.people.who = None;
                    this.open_people_settings(None, cx);
                    this.start_adding(window, cx);
                })))
                .into_any_element()
        } else if many {
            return Some(self.who_sheet_many(&people, &ticked, exact, others, &query, cx));
        } else {
            let tiles = people.iter().map(|person| {
                let on = ticked.contains(&person.id);
                let id = person.id.clone();
                div()
                    .id(name_id("who-tile", &person.id))
                    .relative()
                    .w(px(143.))
                    .pt(px(14.))
                    .pb(px(12.))
                    .px(px(10.))
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(7.))
                    .rounded(px(18.))
                    .cursor_pointer()
                    .map(|d| if on { d.bg(alpha(p.accent, if theme::is_dark() { 0.16 } else { 0.08 })).border(px(2.)).border_color(rgb(p.accent)) } else { d.bg(well()).border(px(2.)).border_color(gpui_kit::transparent_black()) })
                    .child(div().absolute().top(px(9.)).right(px(9.)).child(tick_mark(on)))
                    .child(avatar(&person.name, 44.))
                    .child(div().text_size(px(14.5)).font_weight(FontWeight::MEDIUM).text_color(rgb(p.text)).max_w_full().truncate().child(person.name.clone()))
                    .child(div().text_size(px(11.5)).text_color(rgb(p.faint)).max_w_full().truncate().child(if person.voice.is_some() { sub2(person) } else { t("ppl-no-voice-yet").to_string() }))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.toggle_tick(&id);
                        cx.notify();
                    }))
            });
            let add = div()
                .id("who-add-person")
                .w(px(143.))
                .pt(px(14.))
                .pb(px(12.))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(7.))
                .rounded(px(18.))
                .border(px(1.5))
                .border_color(rgb(p.line))
                .cursor_pointer()
                .text_color(rgb(p.accent))
                .child(div().h(px(44.)).flex().items_center().child(icon("ipad/person-plus").size(px(24.))))
                .child(div().text_size(px(14.5)).font_weight(FontWeight::MEDIUM).child(t("ppl-add-person")))
                .child(div().text_size(px(11.5)).text_color(rgb(p.faint)).child(t("ppl-in-settings")))
                .on_click(cx.listener(|this, _, window, cx| {
                    this.people.who = None;
                    this.open_people_settings(None, cx);
                    this.start_adding(window, cx);
                }));
            div().flex().flex_wrap().gap(px(10.)).children(tiles).child(add).into_any_element()
        };
        let others_row = div()
            .flex()
            .when(fit.stack, |d| d.flex_col().items_start())
            .when(!fit.stack, |d| d.items_center())
            .gap(px(if fit.stack { 10. } else { 14. }))
            .px(px(18.))
            .py(px(14.))
            .rounded(px(16.))
            .bg(well())
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .when(fit.stack, |d| d.w_full())
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(div().text_size(px(15.5)).font_weight(FontWeight::MEDIUM).child(if empty { t("ppl-in-this-meeting-count") } else { t("ppl-others-not-saved") }))
                    .child(div().text_size(px(12.5)).text_color(rgb(p.faint)).line_height(gpui_kit::relative(1.4)).child(if exact { t("ppl-known-number-reliable") } else { t("ppl-tells-apart-up-to-8") })),
            )
            .child(self.who_count_ipad(exact, others, cx));
        // Importing a recording instead, as a card of its own (the import demo's entry A).
        let import = div()
            .id("who-import")
            .flex()
            .items_center()
            .gap(px(14.))
            .px(px(16.))
            .py(px(14.))
            .rounded(px(16.))
            .border(px(2.))
            .border_color(rgb(p.accent))
            .bg(alpha(p.accent, if theme::is_dark() { 0.16 } else { 0.08 }))
            .cursor_pointer()
            .active(|d| d.opacity(0.8))
            .child(div().flex_none().size(px(42.)).rounded_full().flex().items_center().justify_center().bg(rgb(p.accent)).text_color(rgb(p.paper)).child(icon("ipad/audio").size(px(20.))))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(div().text_size(px(15.5)).font_weight(FontWeight::SEMIBOLD).child(t("ppl-import-instead")))
                    .child(div().text_size(px(13.)).text_color(rgb(p.muted)).line_height(gpui_kit::relative(1.4)).child(t("ppl-import-instead-hint"))),
            )
            .child(div().flex_none().text_color(rgb(p.faint)).child(icon("ipad/chevron-right").size(px(16.))))
            .on_click(cx.listener(|this, _, window, cx| {
                this.people.who = None;
                this.pick_recordings(window, cx);
            }));
        // Skip and Start stay at the card's foot, whatever scrolls above them; the summary above them once narrow.
        let buttons = div()
            .flex_none()
            .flex()
            .items_center()
            .gap(px(10.))
            .child(super::ipad_dialogs::pill("who-skip", t("ppl-skip"), Look::Plain, None).on_click(cx.listener(|this, _, _, cx| this.start_with_people(true, cx))))
            .child(super::ipad_dialogs::pill("who-start", t("ppl-start-meeting"), Look::Main, None).on_click(cx.listener(|this, _, _, cx| this.start_with_people(false, cx))));
        let footer = div()
            .flex_none()
            .flex()
            .when(fit.stack, |d| d.flex_col().items_end().gap(px(8.)))
            .when(!fit.stack, |d| d.items_center().gap(px(10.)))
            .px(px(fit.pad))
            .pt(px(12.))
            .pb(px(16.))
            .border_t_1()
            .border_color(rgb(p.line))
            .child(div().flex_1().min_w_0().when(fit.stack, |d| d.w_full()).text_size(px(13.5)).text_color(rgb(p.muted)).line_height(gpui_kit::relative(1.4)).child(rich(&self.who_summary(&ticked, exact, others))))
            .child(buttons);
        let content = div()
            .flex()
            .flex_col()
            .gap(px(14.))
            .px(px(fit.pad))
            .pt(px(2.))
            .pb(px(16.))
            .child(div().mt(px(-2.)).text_size(px(14.)).text_color(rgb(p.muted)).line_height(gpui_kit::relative(1.5)).child(t("ppl-who-hint")))
            .child(body)
            .child(others_row)
            .child(import);
        let dark = theme::is_dark();
        let head = div()
            .flex_none()
            .flex()
            .items_start()
            .gap(px(12.))
            .pt(px(if fit.low { 14. } else { 22. }))
            .pb(px(if fit.low { 0. } else { 4. }))
            .px(px(fit.pad))
            .child(div().flex_1().min_w_0().pt(px(2.)).text_size(px(if fit.low { 20. } else { 23. })).font_weight(FontWeight::BOLD).text_color(rgb(p.text)).child(t("ppl-who-title")))
            .child(
                div()
                    .id(name_id("who", "close"))
                    .flex_none()
                    .size(px(34.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .bg(well())
                    .text_color(rgb(p.muted))
                    .cursor_pointer()
                    .child(icon("x").size(px(13.)))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.people.who = None;
                        cx.notify();
                    })),
            );
        // Centred in what the window leaves, never taller than that: only the middle scrolls.
        let card = div()
            .id(name_id("who", "card"))
            .occlude()
            .w(px(fit.card_w))
            .max_h(px(fit.max_h))
            .flex()
            .flex_col()
            .rounded(px(26.))
            .overflow_hidden()
            .bg(rgb(p.surface))
            .shadow(vec![
                BoxShadow { color: alpha(0, if dark { 0.6 } else { 0.24 }), offset: point(px(0.), px(24.)), blur_radius: px(70.), spread_radius: px(0.), inset: false },
                BoxShadow { color: if dark { alpha(0xff_ff_ff, 0.1) } else { alpha(0, 0.08) }, offset: point(px(0.), px(0.)), blur_radius: px(0.), spread_radius: px(0.5), inset: false },
            ])
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(head)
            .child(div().id(name_id("who", "body")).flex_1().min_h_0().overflow_y_scroll().pt(px(8.)).child(content))
            .child(footer)
            .with_animation(name_id("who", "in"), gpui_kit::Animation::new(Duration::from_millis(240)).with_easing(|t: f32| 1. - (1. - t).powi(3)), |d, t| d.opacity(t).mt(px(16. * (1. - t))));
        Some(
            div()
                .id(name_id("who", "veil"))
                .occlude()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .pt(px(fit.top))
                .pb(px(fit.bottom))
                .px(px(fit.margin))
                .flex()
                .items_center()
                .justify_center()
                .bg(alpha(0, if dark { 0.5 } else { 0.22 }))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.people.who = None;
                    cx.notify();
                }))
                .child(card)
                .into_any_element(),
        )
    }

    /// The iPad's Auto | Exactly, and the stepper beside it once exact.
    fn who_count_ipad(&self, exact: bool, others: usize, cx: &mut Context<Self>) -> gpui_kit::Div {
        let p = pal();
        let (fewest, most) = others_bounds(self.people.who.as_ref().map_or(0, |w| w.ticked.len()));
        let stepper = div()
            .flex_none()
            .flex()
            .items_center()
            .h(px(36.))
            .rounded(px(10.))
            .bg(if theme::is_dark() { alpha(0xff_ff_ff, 0.06) } else { alpha(0x76_76_80, 0.08) })
            .child(div().id("who-less").w(px(40.)).h_full().flex().items_center().justify_center().cursor_pointer().when(others <= fewest, |d| d.opacity(0.35)).child(icon("minus").size(px(14.))).on_click(cx.listener(|this, _, _, cx| {
                if let Some(who) = this.people.who.as_mut() {
                    let n = who.ticked.len();
                    who.others = others_counted(n, others_counted(n, who.others).saturating_sub(1));
                }
                cx.notify();
            })))
            .child(div().w(px(32.)).text_center().text_size(px(16.)).font_weight(FontWeight::SEMIBOLD).child(others.to_string()))
            .child(div().id("who-more").w(px(40.)).h_full().flex().items_center().justify_center().cursor_pointer().when(others >= most, |d| d.opacity(0.35)).child(icon("plus").size(px(14.))).on_click(cx.listener(|this, _, _, cx| {
                if let Some(who) = this.people.who.as_mut() {
                    let n = who.ticked.len();
                    who.others = others_counted(n, others_counted(n, who.others) + 1);
                }
                cx.notify();
            })));
        let seg = |id: &'static str, text: &str, on: bool, exact_now: bool| {
            div()
                .id(id)
                .h(px(32.))
                .px(px(14.))
                .flex()
                .items_center()
                .rounded(px(8.))
                .text_size(px(14.))
                .cursor_pointer()
                .when(on, |d| d.bg(rgb(if theme::is_dark() { 0x5a_5a_5e } else { p.surface })).font_weight(FontWeight::MEDIUM).shadow(vec![BoxShadow { color: alpha(0, 0.1), offset: point(px(0.), px(1.)), blur_radius: px(3.), spread_radius: px(0.), inset: false }]))
                .child(text.to_string())
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(who) = this.people.who.as_mut() {
                        who.exact = exact_now;
                    }
                    cx.notify();
                }))
        };
        // On a narrow screen the stepper goes under Auto | Exactly rather than past the card's edge.
        div()
            .max_w_full()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(10.))
            .child(div().flex_none().flex().p(px(2.)).gap(px(2.)).rounded(px(10.)).bg(if theme::is_dark() { alpha(0xff_ff_ff, 0.06) } else { alpha(0x76_76_80, 0.12) }).child(seg("who-auto", t("ppl-auto"), !exact, false)).child(seg("who-exact", t("ppl-exactly"), exact, true)))
            // Nothing to add once as many are ticked as voices are told apart: no stepper.
            .when(exact && most > 0, |d| d.child(stepper))
    }

    /// More saved people than the grid holds: a form sheet with a search and a list (demo 1 · B).
    fn who_sheet_many(&mut self, people: &[Person], ticked: &[String], exact: bool, others: usize, query: &str, cx: &mut Context<Self>) -> AnyElement {
        let p = pal();
        let shown: Vec<&Person> = people.iter().filter(|person| query.is_empty() || person.name.to_lowercase().contains(query) || person.latin.to_lowercase().contains(query) || person.aliases.iter().any(|a| a.text.to_lowercase().contains(query))).collect();
        let rows: Vec<AnyElement> = shown
            .iter()
            .map(|person| {
                let on = ticked.contains(&person.id);
                let id = person.id.clone();
                div()
                    .id(name_id("who-row", &person.id))
                    .min_h(px(56.))
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .px(px(18.))
                    .cursor_pointer()
                    .when(on, |d| d.bg(alpha(p.accent, if theme::is_dark() { 0.14 } else { 0.07 })))
                    .child(avatar(&person.name, 30.))
                    .child(div().flex_1().min_w_0().flex().flex_col().child(div().text_size(px(15.5)).truncate().child(person.name.clone())).when(!sub2(person).is_empty(), |d| d.child(div().text_size(px(12.5)).text_color(rgb(p.faint)).truncate().child(sub2(person)))))
                    .child(Self::voice_badge(person))
                    .child(div().flex_none().size(px(22.)).rounded_full().flex().items_center().justify_center().map(|d| if on { d.bg(rgb(p.accent)).text_color(rgb(p.paper)).child(icon("ipad/check").size(px(13.))) } else { d.border(px(1.5)).border_color(rgb(if theme::is_dark() { 0x5a_5a_5e } else { 0xc7_c7_cc })) }))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.toggle_tick(&id);
                        cx.notify();
                    }))
                    .into_any_element()
            })
            .collect();
        let edit = div().id("who-edit-settings").font_family(theme::SANS).text_size(px(13.)).text_color(rgb(p.accent)).cursor_pointer().child(t("ppl-edit-in-settings")).on_click(cx.listener(|this, _, _, cx| {
            this.people.who = None;
            this.open_people_settings(None, cx);
        }));
        let add_row = div()
            .id("who-add-row")
            .min_h(px(52.))
            .flex()
            .items_center()
            .gap(px(12.))
            .px(px(18.))
            .text_color(rgb(p.accent))
            .cursor_pointer()
            .child(div().w(px(30.)).flex().justify_center().child(icon("ipad/person-plus").size(px(18.))))
            .child(div().text_size(px(15.5)).child(t("ppl-add-person")))
            .on_click(cx.listener(|this, _, window, cx| {
                this.people.who = None;
                this.open_people_settings(None, cx);
                this.start_adding(window, cx);
            }))
            .into_any_element();
        let mut list = rows;
        list.push(add_row);
        let listen = self.people.who.as_ref().is_some_and(|w| w.listen);
        let listen_row = div()
            .min_h(px(52.))
            .flex()
            .items_center()
            .gap(px(12.))
            .px(px(18.))
            .child(div().flex_1().text_size(px(15.5)).child(t("ppl-listen-right-away")))
            .child(super::ipad_dialogs::ios_switch("who-listen", listen, true).on_click(cx.listener(|this, _, _, cx| {
                if let Some(who) = this.people.who.as_mut() {
                    who.listen = !who.listen;
                }
                cx.notify();
            })))
            .into_any_element();
        let import_row = div()
            .id("who-import-row")
            .min_h(px(52.))
            .flex()
            .items_center()
            .gap(px(12.))
            .px(px(18.))
            .text_color(rgb(p.accent))
            .cursor_pointer()
            .child(icon("ipad/import").size(px(18.)))
            .child(div().text_size(px(15.5)).child(t("ppl-import-instead-dots")))
            .on_click(cx.listener(|this, _, window, cx| {
                this.people.who = None;
                this.pick_recordings(window, cx);
            }))
            .into_any_element();
        // The list scrolls; the count of others, the summary, the switch and the import stay in view below it.
        let content = div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .px(px(26.))
            .pt(px(18.))
            .pb(px(10.))
            .child(div().h(px(40.)).px(px(13.)).flex().items_center().gap(px(10.)).rounded(px(12.)).bg(well()).text_color(rgb(p.faint)).child(icon("ipad/search").size(px(16.))).child(div().flex_1().text_size(px(14.5)).text_color(rgb(p.text)).child(placeheld(&self.people.search, 14.5, t("ppl-search"), cx))))
            .child(super::sheet::label(t("ppl-whos-here"), Some(edit.into_any_element())).pt(px(12.)))
            .child(super::sheet::group(list));
        let footer = div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .px(px(26.))
            .pt(px(6.))
            .pb(px(22.))
            .border_t_1()
            .border_color(rgb(p.line))
            .bg(rgb(p.surface))
            .child(super::sheet::label(t("ppl-not-saved-head"), None).pt(px(6.)))
            .child(div().flex().items_center().gap(px(12.)).px(px(18.)).min_h(px(56.)).rounded(px(16.)).bg(rgb(p.chrome)).child(div().flex_1().text_size(px(15.5)).child(t("ppl-others"))).child(self.who_count_ipad(exact, others, cx)))
            .child(div().px(px(6.)).text_size(px(12.5)).text_color(rgb(p.faint)).line_height(gpui_kit::relative(1.5)).child(rich(&self.who_summary(ticked, exact, others))))
            .child(div().pt(px(6.)).child(super::sheet::group(vec![listen_row, import_row])));
        self.r8_sheet_footed("who-many", &t("ppl-new-meeting"), Some((t("ppl-start").to_string(), true, |this, _, cx| this.start_with_people(false, cx))), 580., Some(840.), content, Some(footer), |this, cx| {
            this.people.who = None;
            cx.notify();
        }, cx)
    }

    /// The new meeting's dialog on the desktop (demo 1 · A, desktop): a square-cornered dialog with a ticked list.
    fn who_dialog_desktop(&mut self, ticked: &[String], exact: bool, others: usize, cx: &mut Context<Self>) -> AnyElement {
        let p = pal();
        let (fewest, most) = others_bounds(ticked.len());
        let people = self.people.all.people.clone();
        let empty = people.is_empty();
        let rows: Vec<AnyElement> = people
            .iter()
            .enumerate()
            .map(|(i, person)| {
                let on = ticked.contains(&person.id);
                let id = person.id.clone();
                let aka: Vec<&str> = person.aliases.iter().filter(|a| !a.misheard).map(|a| a.text.as_str()).take(3).collect();
                // The name first, cut only where the row has no room for it, its spelling in Latin letters after it,
                // and the other names on a line of their own under it: before, the other names took their whole width
                // over the name, and the badge went past the row. The badge gives way before the name, its words cut
                // as far as its icon. All of it is in the row's tooltip.
                let (voice, voice_color) = Self::voice_state(person);
                let mut whole = person.name.clone();
                if !person.latin.is_empty() {
                    whole = format!("{whole} ({})", person.latin);
                }
                let every_alias = Self::aka(person);
                let whole = [whole.as_str(), every_alias.as_str(), voice.as_str()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("\n");
                desk_row(i)
                    .id(name_id("who-drow", &person.id))
                    .cursor_pointer()
                    .when(on, |d| d.bg(alpha(p.accent, if theme::is_dark() { 0.14 } else { 0.06 })))
                    .child(checkbox(on))
                    .child(avatar(&person.name, 20.))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(WHO_NAME_LEAST))
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(
                                div()
                                    .flex()
                                    .items_baseline()
                                    .gap(px(5.))
                                    .min_w_0()
                                    .child(div().flex_none().max_w_full().text_size(px(13.5)).truncate().child(person.name.clone()))
                                    .when(!person.latin.is_empty(), |d| d.child(div().flex_1().min_w_0().text_size(px(12.)).text_color(rgb(p.faint)).truncate().child(person.latin.clone()))),
                            )
                            .when(!aka.is_empty(), |d| d.child(div().font_family(theme::MONO).text_size(px(11.5)).text_color(rgb(p.faint)).truncate().child(aka.join(" · ")))),
                    )
                    .child(
                        div()
                            .flex_shrink_1()
                            .min_w(px(13.))
                            .flex()
                            .items_center()
                            .gap(px(4.))
                            .text_size(px(12.))
                            .text_color(rgb(voice_color))
                            .child(div().flex_none().child(icon("ipad/waveform").size(px(13.))))
                            .child(div().min_w_0().truncate().child(voice)),
                    )
                    .tooltip(move |window, cx| gpui_kit::component::tooltip::Tooltip::new(whole.clone()).build(window, cx))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.toggle_tick(&id);
                        cx.notify();
                    }))
                    .into_any_element()
            })
            .collect();
        let edit = div().id("who-edit").font_family(theme::SANS).text_size(px(12.)).font_weight(FontWeight::MEDIUM).text_color(rgb(p.accent)).cursor_pointer().child(t("ppl-edit-dots")).on_click(cx.listener(|this, _, _, cx| {
            this.people.who = None;
            this.open_people_settings(None, cx);
        }));
        let saved = if empty {
            desk_note(
                "ipad/people",
                div()
                    .child(div().font_weight(FontWeight::MEDIUM).text_color(rgb(p.text)).child(t("ppl-none-saved-dot")))
                    .child(div().child(t("ppl-none-saved-desk")))
                    .child(div().id("who-open-settings").font_weight(FontWeight::MEDIUM).text_color(rgb(p.accent)).cursor_pointer().child(t("ppl-open-settings")).on_click(cx.listener(|this, _, _, cx| {
                        this.people.who = None;
                        this.open_people_settings(None, cx);
                    }))),
            )
            .into_any_element()
        } else {
            div().flex().flex_col().child(desk_caption(t("ppl-saved-people"), Some(edit.into_any_element()))).child(desk_card(rows)).into_any_element()
        };
        let seg = |id: &'static str, text: &str, on: bool, exact_now: bool| {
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
                .child(text.to_string())
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(who) = this.people.who.as_mut() {
                        who.exact = exact_now;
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
            .child(div().id("who-less").w(px(28.)).h_full().flex().items_center().justify_center().cursor_pointer().text_color(rgb(p.muted)).when(others <= fewest, |d| d.opacity(0.3)).child(icon("minus").size(px(12.))).on_click(cx.listener(|this, _, _, cx| {
                if let Some(who) = this.people.who.as_mut() {
                    let n = who.ticked.len();
                    who.others = others_counted(n, others_counted(n, who.others).saturating_sub(1));
                }
                cx.notify();
            })))
            .child(div().min_w(px(30.)).h_full().flex().items_center().justify_center().border_l_1().border_r_1().border_color(rgb(p.line)).text_size(px(13.)).font_weight(FontWeight::MEDIUM).child(others.to_string()))
            .child(div().id("who-more").w(px(28.)).h_full().flex().items_center().justify_center().cursor_pointer().text_color(rgb(p.muted)).when(others >= most, |d| d.opacity(0.3)).child(icon("plus").size(px(12.))).on_click(cx.listener(|this, _, _, cx| {
                if let Some(who) = this.people.who.as_mut() {
                    let n = who.ticked.len();
                    who.others = others_counted(n, others_counted(n, who.others) + 1);
                }
                cx.notify();
            })));
        let count = desk_row(0)
            .child(div().flex_1().min_w_0().flex().flex_col().gap(px(2.)).child(div().text_size(px(13.5)).child(t("ppl-tell-apart-by-voice"))).child(div().text_size(px(12.)).text_color(rgb(p.muted)).child(if exact { t("ppl-known-number-short") } else { t("ppl-auto-up-to-8") })))
            .child(div().flex().p(px(2.)).gap(px(2.)).border_1().border_color(rgb(p.line)).rounded(px(3.)).bg(rgb(p.chrome)).child(seg("who-auto", t("ppl-auto"), !exact, false)).child(seg("who-exact", t("ppl-exactly"), exact, true)))
            // Nothing to add once as many are ticked as voices are told apart: no stepper.
            .when(exact && most > 0, |d| d.child(stepper));
        let body = div()
            .flex()
            .flex_col()
            .gap(px(16.))
            .child(saved)
            .child(div().flex().flex_col().child(desk_caption(if empty { t("ppl-how-many-people") } else { t("ppl-others-not-saved") }, None)).child(desk_card(vec![count.into_any_element()])));
        let footer = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .text_size(px(12.5))
                    .text_color(rgb(p.muted))
                    .line_height(gpui_kit::relative(1.4))
                    .child(rich(&self.who_summary(ticked, exact, others)))
                    .child(div().id("who-import").flex().font_weight(FontWeight::MEDIUM).text_color(rgb(p.accent)).cursor_pointer().child(t("ppl-import-instead-dots")).on_click(cx.listener(|this, _, window, cx| {
                        this.people.who = None;
                        this.pick_recordings(window, cx);
                    }))),
            )
            .child(button("who-skip", t("ppl-skip")).h(px(32.)).on_click(cx.listener(|this, _, _, cx| this.start_with_people(true, cx))))
            .child(Quiet::new("who-start").solid().label(t("ppl-start-meeting")).h(px(32.)).on_click(cx.listener(|this, _, _, cx| this.start_with_people(false, cx))));
        self.desk_dialog("who", &t("ppl-who-title"), Some(t("ppl-who-hint")), 640., body, Some(footer), |this, cx| {
            this.people.who = None;
            cx.notify();
        }, cx)
    }

    /// A dialog as the desktop draws one: square corners and a hairline, its title and what it is for at the
    /// top with a close button, the body, and a footer under a line.
    pub(super) fn desk_dialog(&self, id: &'static str, title: &str, sub: Option<&str>, w: f32, body: gpui_kit::Div, footer: Option<gpui_kit::Div>, close: fn(&mut Self, &mut Context<Self>), cx: &mut Context<Self>) -> AnyElement {
        let p = pal();
        let dark = theme::is_dark();
        let card = div()
            .id(name_id(id, "dlg"))
            .occlude()
            .w(px(w))
            .max_w_full()
            .max_h(gpui_kit::relative(0.92))
            .flex()
            .flex_col()
            .rounded(px(3.))
            .border_1()
            .border_color(rgb(p.line))
            .bg(rgb(p.surface))
            .shadow(vec![BoxShadow { color: alpha(0, if dark { 0.5 } else { 0.18 }), offset: point(px(0.), px(20.)), blur_radius: px(60.), spread_radius: px(0.), inset: false }])
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_start()
                    .gap(px(10.))
                    .px(px(20.))
                    .pt(px(18.))
                    .pb(px(4.))
                    .child(div().flex_1().min_w_0().flex().flex_col().gap(px(4.)).child(div().text_size(px(16.)).font_weight(FontWeight::MEDIUM).child(title.to_string())).when_some(sub, |d, sub| d.child(div().text_size(px(13.)).text_color(rgb(p.muted)).line_height(gpui_kit::relative(1.5)).child(sub.to_string()))))
                    // A question to confirm has only its two buttons, no close cross.
                    .when(id != "ppl-confirm", |d| d.child(Quiet::new(name_id(id, "x")).icon("x", 14.).square(px(28.)).on_click(cx.listener(move |this, _, _, cx| close(this, cx))))),
            )
            .child(div().id(name_id(id, "body")).flex_1().min_h_0().overflow_y_scroll().child(body.px(px(20.)).pt(px(12.)).pb(px(4.))))
            .when_some(footer, |d, f| d.child(f.flex_none().mt(px(12.)).px(px(20.)).pt(px(14.)).pb(px(16.)).border_t_1().border_color(rgb(p.line))));
        div()
            .id(name_id(id, "veil"))
            .occlude()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .p(px(24.))
            .flex()
            .items_center()
            .justify_center()
            .bg(alpha(0x11_11_11, if dark { 0.45 } else { 0.18 }))
            .on_click(cx.listener(move |this, _, _, cx| close(this, cx)))
            .child(card)
            .into_any_element()
    }

    /// A sheet as iPadOS shows a form: Cancel at the left, its title in the middle, the thing to do at the right.
    pub(super) fn r8_sheet(&self, id: &'static str, title: &str, done: Option<(String, bool, fn(&mut Self, &mut Window, &mut Context<Self>))>, w: f32, h: Option<f32>, content: gpui_kit::Div, cancel: fn(&mut Self, &mut Context<Self>), cx: &mut Context<Self>) -> AnyElement {
        self.r8_sheet_footed(id, title, done, w, h, content.px(px(26.)).py(px(18.)), None, cancel, cx)
    }

    /// The sheet with a footer that stays at its bottom while the rest scrolls; `content` comes with its own padding.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn r8_sheet_footed(&self, id: &'static str, title: &str, done: Option<(String, bool, fn(&mut Self, &mut Window, &mut Context<Self>))>, w: f32, h: Option<f32>, content: gpui_kit::Div, footer: Option<gpui_kit::Div>, cancel: fn(&mut Self, &mut Context<Self>), cx: &mut Context<Self>) -> AnyElement {
        let p = pal();
        let dark = theme::is_dark();
        let ipad = crate::platform::ipad_layout();
        let head = div()
            .flex_none()
            .h(px(58.))
            .flex()
            .items_center()
            .px(px(18.))
            .border_b_1()
            .border_color(rgb(p.line))
            .child(div().id(name_id(id, "cancel")).w(px(120.)).text_size(px(16.)).text_color(rgb(p.accent)).cursor_pointer().child(t("cancel")).on_click(cx.listener(move |this, _, _, cx| cancel(this, cx))))
            .child(div().flex_1().text_center().text_size(px(16.5)).font_weight(FontWeight::BOLD).child(title.to_string()))
            .child(div().w(px(120.)).flex().justify_end().when_some(done, |d, (label, enabled, act)| {
                d.child(
                    div()
                        .id(name_id(id, "done"))
                        .text_size(px(16.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(if enabled { rgb(p.accent).into() } else { alpha(p.accent, 0.4) })
                        .when(enabled, |d| d.cursor_pointer().on_click(cx.listener(move |this, _, window, cx| act(this, window, cx))))
                        .child(label),
                )
            }));
        let card = div()
            .id(name_id(id, "sheet"))
            .occlude()
            .w(px(w))
            .max_w_full()
            .when_some(h, |d, h| d.h(px(h)))
            .max_h(gpui_kit::relative(0.92))
            .flex()
            .flex_col()
            .rounded(px(if ipad { 22. } else { 14. }))
            .overflow_hidden()
            .bg(rgb(p.surface))
            .shadow(vec![BoxShadow { color: alpha(0, if dark { 0.6 } else { 0.26 }), offset: point(px(0.), px(24.)), blur_radius: px(70.), spread_radius: px(0.), inset: false }])
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(head)
            .child(div().id(name_id(id, "body")).flex_1().min_h_0().overflow_y_scroll().child(content))
            .when_some(footer, |d, f| d.child(f.flex_none().rounded_b(px(if ipad { 22. } else { 14. }))))
            .with_animation(name_id(id, "in"), gpui_kit::Animation::new(Duration::from_millis(260)).with_easing(|t: f32| 1. - (1. - t).powi(3)), |d, t| d.opacity(t).mt(px(30. * (1. - t))));
        div()
            .id(name_id(id, "veil"))
            .occlude()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .p(px(24.))
            .flex()
            .items_center()
            .justify_center()
            .bg(alpha(0x0a_0a_0a, if dark { 0.45 } else { 0.25 }))
            .child(card)
            .into_any_element()
    }

    // ---------- Settings › People ----------

    /// Settings on People, on someone's page or the list.
    pub(super) fn open_people_settings(&mut self, person: Option<String>, cx: &mut Context<Self>) {
        self.settings_tab = SettingsTab::People;
        self.people.open = person;
        self.people.editing = false;
        self.people.typing_alias = false;
        if self.panel != Panel::Settings {
            self.toggle_panel(Panel::Settings, cx);
        }
        cx.notify();
    }

    fn sorted_people(&self) -> Vec<Person> {
        self.people.all.people.clone()
    }

    /// The line under a person's name in the list: their other names.
    fn aka(person: &Person) -> String {
        person.aliases.iter().filter(|a| !a.misheard).map(|a| a.text.as_str()).collect::<Vec<_>>().join(" · ")
    }

    /// The badge at a person's row: their voice, or none.
    fn voice_badge(person: &Person) -> gpui_kit::Div {
        let (text, color) = Self::voice_state(person);
        div().flex_none().flex().items_center().gap(px(4.)).text_size(px(12.)).text_color(rgb(color)).whitespace_nowrap().child(icon("ipad/waveform").size(px(13.))).child(text)
    }

    /// What a person's voice badge says, and in which colour: a voiceprint, one to record again, or none.
    fn voice_state(person: &Person) -> (String, u32) {
        match &person.voice {
            Some(v) if voice_poor(v) => (t("ppl-voice-rerecord").to_string(), orange()),
            Some(_) => (t("ppl-voice").to_string(), good()),
            None => (t("ppl-no-voice").to_string(), pal().faint),
        }
    }

    /// Settings › People on the iPad: the list, or a person's page over it.
    pub(super) fn sheet_people(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        if let Some(id) = self.people.open.clone() {
            if self.people.all.get(&id).is_some() {
                return self.person_page(&id, cx);
            }
            self.people.open = None;
        }
        self.people_list(cx)
    }

    /// The link at the right of a list's heading, in the body font.
    fn head_link(&self, id: &'static str, text: &str, act: fn(&mut Self, &mut Window, &mut Context<Self>), cx: &mut Context<Self>) -> AnyElement {
        div().id(id).font_family(theme::SANS).text_size(px(13.)).text_color(rgb(pal().accent)).cursor_pointer().child(text.to_string()).on_click(cx.listener(move |this, _, window, cx| act(this, window, cx))).into_any_element()
    }

    fn people_list(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let p = pal();
        let people = self.sorted_people();
        let mut out = vec![];
        if people.is_empty() {
            out.push(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(12.))
                    .pt(px(108.))
                    .px(px(50.))
                    .child(div().size(px(72.)).rounded_full().flex().items_center().justify_center().bg(well()).text_color(rgb(p.muted)).child(icon("ipad/people").size(px(32.))))
                    .child(div().text_size(px(19.)).font_weight(FontWeight::SEMIBOLD).child(t("ppl-empty-title")))
                    .child(div().max_w(px(400.)).text_center().text_size(px(14.)).text_color(rgb(p.muted)).line_height(gpui_kit::relative(1.55)).child(t("ppl-empty-hint")))
                    .child(div().mt(px(6.)).child(super::ipad_dialogs::pill("ppl-empty-add", t("ppl-add-a-person"), Look::Main, Some("ipad/person-plus")).on_click(cx.listener(|this, _, window, cx| this.start_adding(window, cx)))))
                    .into_any_element(),
            );
            return out;
        }
        let add = self.head_link("ppl-add", t("ppl-plus-add-person"), |this, window, cx| this.start_adding(window, cx), cx);
        out.push(super::sheet::label(&ta!("ppl-count", n = people.len()), Some(add)).into_any_element());
        let rows: Vec<AnyElement> = people
            .iter()
            .map(|person| {
                let id = person.id.clone();
                div()
                    .id(name_id("ppl-row", &person.id))
                    .min_h(px(60.))
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .px(px(18.))
                    .cursor_pointer()
                    .active(|d| d.bg(well()))
                    .child(avatar(&person.name, 30.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(div().flex().items_baseline().gap(px(6.)).child(div().text_size(px(15.5)).child(person.name.clone())).when(!person.latin.is_empty(), |d| d.child(div().text_size(px(13.)).text_color(rgb(p.faint)).child(person.latin.clone()))))
                            .child(div().text_size(px(12.5)).text_color(rgb(p.faint)).truncate().child(Self::aka(person))),
                    )
                    .child(Self::voice_badge(person))
                    .child(div().text_color(rgb(p.faint)).child(icon("ipad/chevron-right").size(px(15.))))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.people.open = Some(id.clone());
                        this.people.editing = false;
                        this.people.typing_alias = false;
                        cx.notify();
                    }))
                    .into_any_element()
            })
            .collect();
        out.push(group_inset(rows, 60.).into_any_element());
        out.push(div().px(px(6.)).text_size(px(12.5)).text_color(rgb(p.faint)).line_height(gpui_kit::relative(1.5)).child(t("ppl-list-hint")).into_any_element());
        let on = self.form.saved.recognise_people;
        out.push(
            div()
                .pt(px(8.))
                .child(super::sheet::group(vec![div()
                    .id("ppl-recognise")
                    .min_h(px(60.))
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .px(px(18.))
                    .cursor_pointer()
                    .child(div().flex_1().flex().flex_col().gap(px(2.)).child(div().text_size(px(15.5)).child(t("ppl-recognise"))).child(div().text_size(px(12.5)).text_color(rgb(p.faint)).child(t("ppl-recognise-hint"))))
                    .child(super::sheet::switch("ppl-recognise-switch", on))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.form.saved.recognise_people = !this.form.saved.recognise_people;
                        let _ = this.form.saved.save();
                        cx.notify();
                    }))
                    .into_any_element()]))
                .into_any_element(),
        );
        let kb = self.people.voiceprint_kb();
        out.push(
            div()
                .flex()
                .items_start()
                .gap(px(8.))
                .px(px(6.))
                .text_size(px(12.5))
                .line_height(gpui_kit::relative(1.5))
                .text_color(rgb(p.faint))
                .child(div().pt(px(2.)).child(icon("ipad/lock").size(px(12.))))
                .child(div().flex_1().min_w_0().child(ta!("ppl-stay-ipad", n = self.people.all.voiceprints(), kb = kb)))
                .into_any_element(),
        );
        out
    }

    /// A person's page: their name and note, their voice, and the other names they go by.
    fn person_page(&mut self, id: &str, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let p = pal();
        let Some(person) = self.people.all.get(id).cloned() else { return vec![] };
        let editing = self.people.editing;
        let mut out = vec![];
        let edit_pen = div()
            .id("ppl-edit")
            .size(px(32.))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .text_color(rgb(if editing { p.accent } else { p.faint }))
            .cursor_pointer()
            .active(|d| d.bg(well()))
            .child(icon(if editing { "ipad/check" } else { "ipad/pen" }).size(px(17.)))
            .on_click(cx.listener(|this, _, window, cx| this.toggle_person_edit(window, cx)));
        let name_row = div()
            .min_h(px(70.))
            .flex()
            .items_center()
            .gap(px(12.))
            .px(px(18.))
            .py(px(8.))
            .child(avatar(&person.name, 44.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(if editing {
                        field_input(&self.people.name, 18.).into_any_element()
                    } else {
                        let this = cx.entity().downgrade();
                        let label = div().text_size(px(18.)).font_weight(FontWeight::MEDIUM).child(person.name.clone());
                        crate::scribble::label(&self.people.name, label, move |window, cx| {
                            let _ = this.update(cx, |this, cx| {
                                if !this.people.editing {
                                    this.toggle_person_edit(window, cx);
                                }
                                this.people.name.update(cx, |s, cx| s.focus(window, cx));
                                cx.notify();
                            });
                        })
                    })
                    .child(div().text_size(px(12.5)).text_color(rgb(p.faint)).child(t("ppl-name-written"))),
            )
            .child(edit_pen);
        let mut rows = vec![name_row.into_any_element()];
        if editing {
            rows.push(div().min_h(px(52.)).flex().items_center().justify_between().gap(px(12.)).px(px(18.)).text_size(px(15.5)).child(t("ppl-latin")).child(div().w(px(240.)).text_color(rgb(p.faint)).child(placeheld(&self.people.latin, 15.5, "Li Xiang", cx))).into_any_element());
        }
        rows.push(
            div()
                .min_h(px(52.))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(12.))
                .px(px(18.))
                .text_size(px(15.5))
                .child(t("ppl-role-note"))
                .child(if editing {
                    div().w(px(240.)).text_color(rgb(p.faint)).child(placeheld(&self.people.note, 15.5, t("ppl-note-placeholder"), cx)).into_any_element()
                } else {
                    let this = cx.entity().downgrade();
                    let label = div().text_color(rgb(p.faint)).child(if person.note.is_empty() { "—".to_string() } else { person.note.clone() });
                    crate::scribble::label(&self.people.note, label, move |window, cx| {
                        let _ = this.update(cx, |this, cx| {
                            if !this.people.editing {
                                this.toggle_person_edit(window, cx);
                            }
                            this.people.note.update(cx, |s, cx| s.focus(window, cx));
                            cx.notify();
                        });
                    })
                })
                .into_any_element(),
        );
        out.push(super::sheet::group(rows).into_any_element());
        out.push(super::sheet::label(t("ppl-voice"), person.voice.is_some().then(|| div().text_size(px(10.5)).child(t("ppl-used-to-recognise")).into_any_element())).pt(px(4.)).into_any_element());
        out.push(self.voice_card(&person, cx));
        out.push(super::sheet::label(t("ppl-also-called"), Some(div().text_size(px(10.5)).child(t("ppl-nicknames")).into_any_element())).pt(px(4.)).into_any_element());
        out.push(self.alias_card(&person, cx));
        out.extend(self.alias_suggest(&person, cx));
        out.push(self.board_note(&person.name));
        out.push(
            div()
                .flex()
                .justify_center()
                .pt(px(6.))
                .child(
                    div()
                        .id("ppl-remove")
                        .text_size(px(14.))
                        .text_color(rgb(p.danger))
                        .cursor_pointer()
                        .child(ta!("ppl-delete-person", name = person.name.clone()))
                        .on_click({
                            let id = person.id.clone();
                            cx.listener(move |this, _, _, cx| {
                                this.people.removing = Some(id.clone());
                                cx.notify();
                            })
                        }),
                )
                .into_any_element(),
        );
        out
    }

    /// The note on where a person's names go: to the board model, with the name in bold.
    fn board_note(&self, name: &str) -> AnyElement {
        let p = pal();
        let desk = !crate::platform::ipad_layout();
        let text = rich(&[(if desk { t("ppl-board-note-desk-a") } else { t("ppl-board-note-a") }.to_string(), false), (name.to_string(), true), (t("ppl-board-note-b").to_string(), false)]);
        if desk {
            return desk_note("ipad/sparkle", text).into_any_element();
        }
        div()
            .flex()
            .items_start()
            .gap(px(12.))
            .px(px(16.))
            .py(px(13.))
            .rounded(px(14.))
            .bg(alpha(p.accent, if theme::is_dark() { 0.14 } else { 0.08 }))
            .child(div().pt(px(2.)).text_color(rgb(p.accent)).child(icon("ipad/sparkle").size(px(15.))))
            .child(div().flex_1().min_w_0().text_size(px(13.)).text_color(rgb(p.muted)).line_height(gpui_kit::relative(1.55)).child(text))
            .into_any_element()
    }

    fn toggle_person_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.people.open.clone() else { return };
        if self.people.editing {
            let name = self.people.name.read(cx).value().trim().to_string();
            let note = self.people.note.read(cx).value().trim().to_string();
            let latin = self.people.latin.read(cx).value().trim().to_string();
            let old = self.people.all.get(&id).map(|p| p.name.clone()).unwrap_or_default();
            if let Some(person) = self.people.all.get_mut(&id) {
                if !name.is_empty() {
                    person.name = name.clone();
                }
                person.note = note;
                person.latin = latin;
            }
            // This meeting knows them by their old name: it follows.
            if !name.is_empty() && name != old && self.live.speakers().contains(&old) {
                self.rename_speaker_quietly(&old, &name, window, cx);
            }
            let _ = self.people.save();
            self.refresh_people();
            self.people.editing = false;
        } else if let Some(person) = self.people.all.get(&id) {
            let (name, note, latin) = (person.name.clone(), person.note.clone(), person.latin.clone());
            self.people.name.update(cx, |s, cx| s.set_value(name, window, cx));
            self.people.note.update(cx, |s, cx| s.set_value(note, window, cx));
            self.people.latin.update(cx, |s, cx| s.set_value(latin, window, cx));
            self.people.editing = true;
        }
        cx.notify();
    }

    fn rename_speaker_quietly(&mut self, from: &str, to: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.rename_speaker_to(from, to, window, cx);
    }

    /// A button in a voice card or sheet: a pill on the iPad, a square button on the desktop.
    fn act_button(&self, id: impl Into<ElementId>, label: &str, glyph: Option<&'static str>, look: Act, big: bool, act: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static, cx: &mut Context<Self>) -> AnyElement {
        let p = pal();
        let id: ElementId = id.into();
        if !crate::platform::ipad_layout() {
            let b = Quiet::new(id).h(px(if big { 34. } else { 32. }));
            let b = match look {
                Act::Main | Act::Tint => b.solid(),
                Act::Plain => b.outline(),
            };
            let b = match glyph {
                Some(g) => b.icon(g, 13.),
                None => b,
            };
            return b.label(label.to_string()).on_click(cx.listener(move |this, _, window, cx| act(this, window, cx))).into_any_element();
        }
        div()
            .id(id)
            .flex_none()
            .h(px(if big { 44. } else { 36. }))
            .px(px(if big { 22. } else { 15. }))
            .flex()
            .items_center()
            .gap(px(7.))
            .rounded_full()
            .text_size(px(if big { 15. } else { 14. }))
            .font_weight(if big { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM })
            .whitespace_nowrap()
            .cursor_pointer()
            .map(|d| match look {
                Act::Main => d.bg(rgb(p.text)).text_color(rgb(p.paper)),
                Act::Tint => d.bg(alpha(p.accent, if theme::is_dark() { 0.2 } else { 0.12 })).text_color(rgb(p.accent)),
                Act::Plain => d.bg(well()).text_color(rgb(p.text)),
            })
            .active(|d| d.opacity(0.7))
            .when_some(glyph, |d, g| d.child(icon(g).size(px(16.))))
            .child(label.to_string())
            .on_click(cx.listener(move |this, _, window, cx| act(this, window, cx)))
            .into_any_element()
    }

    /// The round picture at the left of a voice card's heading, and the heading.
    fn voice_head(kind: VoiceLook, title: String, sub: String, trailing: Option<AnyElement>) -> gpui_kit::Div {
        let p = pal();
        let (bg, fg, glyph) = match kind {
            VoiceLook::None => (well(), rgb(p.muted).into(), "ipad/mic"),
            VoiceLook::Recording => (rgb(p.recording).into(), rgb(0xff_ff_ff).into(), "ipad/mic"),
            VoiceLook::Good => (alpha(good(), 0.14), rgb(good()).into(), "ipad/check"),
            VoiceLook::Poor => (alpha(orange(), 0.15), rgb(orange()).into(), "ipad/warn"),
        };
        let fg: Hsla = fg;
        div()
            .flex()
            .items_center()
            .gap(px(12.))
            .child(div().flex_none().size(px(42.)).rounded_full().flex().items_center().justify_center().bg(bg).text_color(fg).child(icon(glyph).size(px(19.))))
            .child(div().flex_1().min_w_0().flex().flex_col().gap(px(2.)).child(div().text_size(px(15.5)).font_weight(FontWeight::MEDIUM).child(title)).child(div().text_size(px(12.5)).text_color(rgb(p.faint)).line_height(gpui_kit::relative(1.4)).child(sub)))
            .when_some(trailing, |d, t| d.child(t))
    }

    /// A voiceprint's samples, once there are two or more: each with its length, when it was recorded, its
    /// picture, and a control that takes it away (the rest stay, and are averaged again). `whose` is a saved
    /// person, or none for the person being added. With one sample the card's head is that sample.
    fn sample_list(&self, voice: &Voiceprint, whose: Option<String>, cx: &mut Context<Self>) -> Option<AnyElement> {
        let parts = voice.parts();
        if parts.len() < 2 {
            return None;
        }
        let p = pal();
        let ipad = crate::platform::ipad_layout();
        let rows = parts.iter().enumerate().map(|(i, part)| {
            let whose = whose.clone();
            let trash = div()
                .id(name_id("ppl-sample-delete", i))
                .flex_none()
                .size(px(if ipad { 34. } else { 28. }))
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .text_color(rgb(p.danger))
                .cursor_pointer()
                .active(|d| d.bg(well()))
                .child(icon("ipad/trash").size(px(if ipad { 16. } else { 14. })))
                .on_click(cx.listener(move |this, _, _, cx| {
                    match whose.as_deref() {
                        Some(id) => {
                            if let Some(person) = this.people.all.get_mut(id) {
                                person.voice = person.voice.as_ref().and_then(|v| v.without(i));
                            }
                            let _ = this.people.save();
                            this.refresh_people();
                        }
                        None => {
                            if let Some(d) = this.adding_draft.as_mut() {
                                d.voice = d.voice.as_ref().and_then(|v| v.without(i));
                            }
                        }
                    }
                    cx.notify();
                }));
            div()
                .flex()
                .items_center()
                .gap(px(12.))
                .py(px(8.))
                .when(i > 0, |d| d.border_t_1().border_color(rgb(p.line)))
                .child(
                    div()
                        .flex_none()
                        .w(px(if ipad { 150. } else { 136. }))
                        .flex()
                        .flex_col()
                        .child(div().text_size(px(if ipad { 14.5 } else { 13. })).whitespace_nowrap().child(ta!("ppl-sample-n", n = i + 1)))
                        .child(div().text_size(px(12.)).text_color(rgb(p.faint)).whitespace_nowrap().text_ellipsis().overflow_hidden().child(ta!("ppl-sample-facts", s = part.seconds.round() as u64, when = when_short(part.recorded)))),
                )
                .child(wave(&part.bars, 20.))
                .child(div().flex_none().font_family(theme::MONO).text_size(px(12.)).text_color(rgb(p.faint)).child(crate::import_audio::clock(part.seconds)))
                .child(trash)
        });
        Some(
            div()
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(div().flex().flex_col().px(px(12.)).rounded(px(if ipad { 12. } else { 3. })).bg(rgb(p.surface)).border_1().border_color(rgb(p.line)).children(rows))
                .child(div().px(px(4.)).text_size(px(12.)).text_color(rgb(p.faint)).line_height(gpui_kit::relative(1.45)).child(t("ppl-samples-note")))
                .into_any_element(),
        )
    }

    /// A person's voice: none yet, recording in place, or recorded with how good it is.
    fn voice_card(&mut self, person: &Person, cx: &mut Context<Self>) -> AnyElement {
        let p = pal();
        let ipad = crate::platform::ipad_layout();
        let usable = self.voiceprints_usable();
        let recording_here = self.people.recorder.as_ref().is_some_and(|r| !r.sheet && r.person.as_deref() == Some(person.id.as_str()));
        let card = div().flex().flex_col().gap(px(12.)).px(px(18.)).pt(px(16.)).pb(px(18.)).map(|d| if ipad { d.rounded(px(16.)).bg(rgb(p.chrome)) } else { d });
        let card = if ipad { card } else { card.border_1().border_color(rgb(p.line)).rounded(px(3.)).bg(rgb(p.surface)) };
        if recording_here {
            return card.child(self.recorder_body(true, cx)).into_any_element();
        }
        let id = person.id.clone();
        let Some(voice) = person.voice.clone() else {
            // The pack's download is the one Settings › Speech shows: already coming, this says how far.
            let coming = (!usable).then(|| self.pack_progress(alcyo_models::voice::Pack::Spk, "ppl-spk", cx)).flatten();
            let hint = if usable { ta!("ppl-record-hint", name = person.name.clone()) } else if coming.is_some() { t("vp-spk-coming").to_string() } else { t("vp-needs-spk").to_string() };
            let record = if usable {
                self.act_button("ppl-record", t("ppl-record"), Some("ipad/mic"), Act::Tint, false, move |this, _, cx| this.start_recorder(Some(id.clone()), ipad, false, cx), cx)
            } else if let Some(coming) = coming {
                coming
            } else {
                self.act_button("ppl-get-spk", &ta!("vp-download-size", size = super::voice_packs::mb(alcyo_models::voice::Pack::Spk.size())), Some("ipad/download"), Act::Tint, false, |this, _, cx| this.packs_download(&[alcyo_models::voice::Pack::Spk], cx), cx)
            };
            return card
                .child(Self::voice_head(VoiceLook::None, t("ppl-no-voiceprint").to_string(), hint, Some(record)))
                .child(privacy_line(if ipad { t("ppl-privacy-ipad") } else { t("ppl-privacy-computer") }))
                .into_any_element();
        };
        let poor = voice_poor(&voice);
        let met = person.recognised_in.len();
        let secs = voice.seconds.round() as u64;
        let when = when_short(voice.recorded);
        let facts = if met > 0 { ta!("ppl-voice-facts", s = secs, when = when, met = met) } else { ta!("ppl-voice-facts-new", s = secs, when = when) };
        let (id2, id3, id4) = (person.id.clone(), person.id.clone(), person.id.clone());
        let head = if poor {
            let (title, sub) = poor_words(&voice_problems(&voice), secs);
            Self::voice_head(VoiceLook::Poor, title, sub, None)
        } else {
            let trash = div().id("ppl-voice-delete").flex_none().size(px(36.)).flex().items_center().justify_center().rounded_full().text_color(rgb(p.danger)).cursor_pointer().active(|d| d.bg(well())).child(icon("ipad/trash").size(px(18.))).on_click(cx.listener(move |this, _, _, cx| {
                this.people.deleting = Some(id2.clone());
                cx.notify();
            }));
            Self::voice_head(VoiceLook::Good, t("ppl-voiceprint-ready").to_string(), facts, Some(trash.into_any_element()))
        };
        let buttons = if poor {
            div().flex().gap(px(8.)).child(self.act_button("ppl-rerecord", t("ppl-record-again"), Some("ipad/mic"), Act::Main, false, move |this, _, cx| this.start_recorder(Some(id3.clone()), false, false, cx), cx)).child(self.act_button("ppl-add-sample", t("ppl-add-sample"), Some("ipad/plus"), Act::Plain, false, move |this, _, cx| this.start_recorder(Some(id4.clone()), false, true, cx), cx))
        } else {
            div().flex().gap(px(8.)).child(self.act_button("ppl-rerecord", t("ppl-re-record"), Some("ipad/refresh"), Act::Plain, false, move |this, _, cx| this.start_recorder(Some(id3.clone()), false, false, cx), cx)).child(self.act_button("ppl-add-sample", t("ppl-add-sample"), Some("ipad/plus"), Act::Plain, false, move |this, _, cx| this.start_recorder(Some(id4.clone()), false, true, cx), cx))
        };
        let list = self.sample_list(&voice, Some(person.id.clone()), cx);
        card.child(head)
            .map(|d| match list {
                // Several samples: each in the list, with its own picture.
                Some(list) => d.child(list),
                None => d.child(div().flex().items_center().gap(px(12.)).child(wave(&voice.bars, 30.)).child(div().flex_none().font_family(theme::MONO).text_size(px(12.5)).text_color(rgb(p.faint)).child(crate::import_audio::clock(voice.seconds)))),
            })
            .child(voice_tiles(&voice_problems(&voice), voice.seconds))
            .child(buttons)
            .into_any_element()
    }

    /// The other names someone goes by, as chips, misheard ones marked.
    fn alias_card(&mut self, person: &Person, cx: &mut Context<Self>) -> AnyElement {
        let p = pal();
        let desk = !crate::platform::ipad_layout();
        let id = person.id.clone();
        let chips = person.aliases.iter().enumerate().map(|(i, alias)| {
            let id = id.clone();
            alias_chip(&format!("ppl-alias-{i}"), alias).child(alias_x(name_id("ppl-alias-x", i)).on_click(cx.listener(move |this, _, _, cx| {
                if let Some(person) = this.people.all.get_mut(&id) {
                    if i < person.aliases.len() {
                        person.aliases.remove(i);
                    }
                }
                let _ = this.people.save();
                this.people.suggestions.clear();
                this.refresh_people();
                cx.notify();
            })))
        }).collect::<Vec<_>>();
        let add = self.alias_add_chip("ppl-alias-add", cx);
        let wrap = div().flex().flex_wrap().gap(px(if desk { 6. } else { 8. })).children(chips).child(add);
        if desk {
            return wrap.into_any_element();
        }
        div().px(px(16.)).py(px(14.)).rounded(px(16.)).bg(rgb(p.chrome)).child(wrap).into_any_element()
    }

    /// The chip that adds another name: "+ Add", or the field being typed in.
    fn alias_add_chip(&self, id: &'static str, cx: &mut Context<Self>) -> AnyElement {
        let p = pal();
        let desk = !crate::platform::ipad_layout();
        if self.people.typing_alias {
            let empty = self.people.alias.read(cx).value().is_empty();
            return div()
                .relative()
                .h(px(if desk { 28. } else { 32. }))
                .w(px(if desk { 230. } else { 250. }))
                .px(px(if desk { 10. } else { 13. }))
                .flex()
                .items_center()
                .map(|d| if desk { d.rounded(px(2.)).border_1() } else { d.rounded_full().border(px(2.)) })
                .border_color(rgb(p.accent))
                .bg(rgb(p.surface))
                .when(empty, |d| d.child(div().absolute().left(px(if desk { 10. } else { 13. })).text_size(px(if desk { 12.5 } else { 14. })).text_color(rgb(p.faint)).whitespace_nowrap().child(t("ppl-alias-placeholder"))))
                .child(div().flex_1().min_w_0().child(field_input(&self.people.alias, if desk { 12.5 } else { 14. })))
                .into_any_element();
        }
        let chip = div()
            .id(id)
            .h(px(if desk { 28. } else { 32. }))
            .px(px(if desk { 10. } else { 13. }))
            .flex()
            .items_center()
            .gap(px(5.))
            .map(|d| if desk { d.rounded(px(2.)).border_1().border_color(rgb(p.line)).bg(rgb(p.surface)) } else { d.rounded_full().border(px(1.5)).border_dashed().border_color(rgb(if theme::is_dark() { 0x5a_5a_5e } else { 0xb0_b0_b0 })) })
            .text_color(rgb(p.accent))
            .text_size(px(if desk { 12.5 } else { 14. }))
            .cursor_pointer()
            .child(icon("plus").size(px(12.)))
            .child(t("add"))
            .on_click(cx.listener(|this, _, window, cx| {
                this.people.typing_alias = true;
                this.people.alias.update(cx, |s, cx| {
                    s.set_value("", window, cx);
                    s.focus(window, cx);
                });
                cx.notify();
            }));
        let this = cx.entity().downgrade();
        crate::scribble::label(&self.people.alias, chip, move |window, cx| {
            let _ = this.update(cx, |this, cx| {
                this.people.typing_alias = true;
                this.people.alias.update(cx, |s, cx| {
                    s.set_value("", window, cx);
                    s.focus(window, cx);
                });
                cx.notify();
            });
        })
    }

    /// Spellings heard in past meetings that sound like a person's name, to add with a tap.
    fn alias_suggest(&mut self, person: &Person, cx: &mut Context<Self>) -> Option<AnyElement> {
        let p = pal();
        let desk = !crate::platform::ipad_layout();
        let suggestions = self.suggestions_for(&person.id);
        if suggestions.is_empty() {
            return None;
        }
        let id = person.id.clone();
        Some(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(8.))
                .px(px(if desk { 2. } else { 6. }))
                .pt(px(if desk { 8. } else { 2. }))
                .child(div().text_size(px(if desk { 12. } else { 12.5 })).text_color(rgb(if desk { p.muted } else { p.faint })).child(ta!("ppl-heard-close", name = person.name.clone())))
                .children(suggestions.into_iter().map(|(text, n)| {
                    let id = id.clone();
                    let t2 = text.clone();
                    small_chip(name_id("ppl-suggest", &text), format!("{text} · {n}×")).on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(person) = this.people.all.get_mut(&id) {
                            person.aliases.push(Alias { text: t2.clone(), misheard: true });
                        }
                        let _ = this.people.save();
                        this.people.suggestions.clear();
                        this.refresh_people();
                        cx.notify();
                    }))
                }))
                .into_any_element(),
        )
    }
    /// Enter in the alias field: add it, as a nickname unless it sounds like the name.
    pub(super) fn submit_alias(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.people.alias.read(cx).value().trim().to_string();
        if self.people.save_as.is_some() && !self.people.adding {
            if !text.is_empty() && !self.people.save_aliases.iter().any(|a| a.text == text) {
                self.people.save_aliases.push(Alias { text: text.clone(), misheard: false });
                self.people.save_dropped.retain(|d| *d != text);
            }
            self.people.alias.update(cx, |s, cx| s.set_value("", window, cx));
            if text.is_empty() {
                self.people.typing_alias = false;
            }
            cx.notify();
            return;
        }
        let target = if self.people.adding { Some(String::new()) } else if crate::platform::ipad_layout() { self.people.open.clone() } else { self.desk_person() };
        if text.is_empty() {
            self.people.typing_alias = false;
            cx.notify();
            return;
        }
        let draft_name = self.people.name.read(cx).value().trim().to_string();
        let push = |person: &mut Person| {
            if person.name != text && !person.aliases.iter().any(|a| a.text == text) {
                let misheard = !folk::suggest_misheard(person, &[], [text.as_str()]).is_empty();
                person.aliases.push(Alias { text: text.clone(), misheard });
            }
        };
        match target.as_deref() {
            Some("") => {
                let draft = self.adding_draft.get_or_insert_with(Person::default);
                draft.name = draft_name;
                push(draft);
            }
            Some(id) => {
                if let Some(person) = self.people.all.get_mut(id) {
                    push(person);
                }
                let _ = self.people.save();
                self.refresh_people();
            }
            None => {}
        }
        self.people.suggestions.clear();
        self.people.alias.update(cx, |s, cx| s.set_value("", window, cx));
        cx.notify();
    }

    /// Misheard spellings of a person's name heard in recent meetings, looked for once.
    fn suggestions_for(&mut self, id: &str) -> Vec<(String, usize)> {
        if let Some(found) = self.people.suggestions.get(id) {
            return found.clone();
        }
        let Some(person) = self.people.all.get(id).cloned().or_else(|| (id.is_empty()).then(|| self.adding_draft.clone()).flatten()) else { return vec![] };
        let corpus = self.corpus();
        let others: Vec<&str> = self.people.all.people.iter().filter(|p| p.id != person.id).map(|p| p.name.as_str()).collect();
        let found = folk::suggest_misheard(&person, &others, corpus.iter().map(String::as_str));
        self.people.suggestions.insert(id.to_string(), found.clone());
        found
    }

    /// What was said in recent meetings, from their files, read once a session.
    fn corpus(&mut self) -> Arc<Vec<String>> {
        if let Some(c) = &self.people.corpus {
            return c.clone();
        }
        let mut lines = vec![];
        if let Some(store) = &self.store {
            if let Ok(list) = store.list() {
                for info in list.iter().take(60) {
                    if let Ok(Some(loaded)) = store.load(&info.id) {
                        if let Some(said) = loaded.raw.get("lines").and_then(serde_json::Value::as_array) {
                            lines.extend(said.iter().filter(|l| !l["manual"].as_bool().unwrap_or(false)).filter_map(|l| alcyo_meetings::edit::heard_text(l).to_string().into()));
                        }
                    }
                }
            }
        }
        lines.extend(self.live.lines.iter().map(|l| alcyo_meetings::edit::heard_text(l).to_string()));
        let corpus = Arc::new(lines);
        self.people.corpus = Some(corpus.clone());
        corpus
    }

    // ---------- adding someone ----------

    pub(super) fn start_adding(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.people.adding = true;
        self.people.desk_loaded = None;
        self.adding_draft = Some(Person::default());
        self.people.typing_alias = false;
        for field in [&self.people.name, &self.people.note, &self.people.alias] {
            field.update(cx, |s, cx| s.set_value("", window, cx));
        }
        self.people.name.update(cx, |s, cx| s.focus(window, cx));
        self.people.suggestions.remove("");
        cx.notify();
    }

    fn finish_adding(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let name = self.people.name.read(cx).value().trim().to_string();
        if name.is_empty() {
            return;
        }
        let mut person = self.adding_draft.take().unwrap_or_default();
        person.name = name;
        person.note = self.people.note.read(cx).value().trim().to_string();
        let id = self.people.all.add(person, now_ms_ui());
        let _ = self.people.save();
        self.people.adding = false;
        self.people.open = Some(id);
        self.people.suggestions.clear();
        self.refresh_people();
        cx.notify();
    }

    /// The new person's sheet (Settings path): name, note, other names with spellings heard, and a voice.
    pub(super) fn adding_sheet(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.people.adding {
            return None;
        }
        // Recording their voice, the recording's sheet takes this one's place.
        if self.people.recorder.as_ref().is_some_and(|r| r.sheet && r.person.is_none()) {
            return None;
        }
        let p = pal();
        let ipad = crate::platform::ipad_layout();
        let name = self.people.name.read(cx).value().trim().to_string();
        // The draft follows the name field, for its suggestions.
        if let Some(d) = self.adding_draft.as_mut() {
            if d.name != name {
                d.name = name.clone();
                self.people.suggestions.remove("");
                self.people.named_at = Some(Instant::now());
                // Look again once the name has settled, for its suggestions.
                cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(NAME_SETTLES + Duration::from_millis(50)).await;
                    let _ = this.update(cx, |_, cx| cx.notify());
                })
                .detach();
            }
        }
        let settling = self.people.named_at.is_some_and(|at| at.elapsed() < NAME_SETTLES);
        let draft = self.adding_draft.clone().unwrap_or_default();
        let suggestions = if name.is_empty() { vec![] } else { self.suggestions_for("") };
        let field = |label: &str, input: &Entity<InputState>, size: f32, placeholder: &str, cx: &App| div().flex().flex_col().gap(px(3.)).px(px(18.)).py(px(10.)).child(div().text_size(px(12.5)).text_color(rgb(p.faint)).child(label.to_string())).child(placeheld(input, size, placeholder, cx));
        let chips = draft.aliases.iter().enumerate().map(|(i, a)| {
            alias_chip(&format!("add-alias-{i}"), a).child(alias_x(name_id("add-alias-x", i)).on_click(cx.listener(move |this, _, _, cx| {
                if let Some(d) = this.adding_draft.as_mut() {
                    if i < d.aliases.len() {
                        d.aliases.remove(i);
                    }
                }
                cx.notify();
            })))
        }).collect::<Vec<_>>();
        let add_chip = self.alias_add_chip("add-alias-add", cx);
        let suggest_row = if suggestions.is_empty() || settling {
            div().px(px(6.)).text_size(px(12.5)).text_color(rgb(p.faint)).line_height(gpui_kit::relative(1.5)).child(if name.is_empty() || settling { t("ppl-suggest-later").to_string() } else { t("ppl-suggest-none").to_string() })
        } else {
            div().flex().flex_wrap().items_center().gap(px(8.)).px(px(6.)).child(div().text_size(px(12.5)).text_color(rgb(p.faint)).child(t("ppl-heard-in-meetings"))).children(suggestions.into_iter().map(|(text, n)| {
                let t2 = text.clone();
                small_chip(name_id("add-suggest", &text), format!("{text} · {n}× +")).on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(d) = this.adding_draft.as_mut() {
                        d.aliases.push(Alias { text: t2.clone(), misheard: true });
                    }
                    this.people.suggestions.remove("");
                    cx.notify();
                }))
            }))
        };
        let usable = self.voiceprints_usable();
        let shown_name = if name.is_empty() { "…".to_string() } else { name.clone() };
        let mut voice = div().flex().flex_col().gap(px(12.)).px(px(18.)).pt(px(16.)).pb(px(18.)).rounded(px(16.)).bg(rgb(p.chrome));
        // Another sample is recorded in place, in this card, and joins the list when it is good.
        let recording_here = self.people.recorder.as_ref().is_some_and(|r| !r.sheet && r.person.is_none());
        match draft.voice.clone() {
            Some(_) if recording_here => {
                voice = voice.child(self.recorder_body(true, cx));
            }
            Some(v) => {
                let secs = v.seconds.round() as u64;
                let again = self.act_button("add-rerecord", t("ppl-re-record"), Some("ipad/refresh"), Act::Plain, false, |this, _, cx| this.start_recorder(None, true, false, cx), cx);
                let more = self.act_button("add-sample", t("ppl-add-sample"), Some("ipad/plus"), Act::Plain, false, |this, _, cx| this.start_recorder(None, false, true, cx), cx);
                let list = self.sample_list(&v, None, cx);
                let trash = div().id("add-voice-delete").flex_none().size(px(36.)).flex().items_center().justify_center().rounded_full().text_color(rgb(p.danger)).cursor_pointer().active(|d| d.bg(well())).child(icon("ipad/trash").size(px(18.))).on_click(cx.listener(|this, _, _, cx| {
                    if let Some(d) = this.adding_draft.as_mut() {
                        d.voice = None;
                    }
                    cx.notify();
                }));
                let facts = if v.parts().len() > 1 { ta!("ppl-samples-facts", n = v.parts().len(), s = secs) } else { ta!("ppl-recorded-now", s = secs) };
                voice = voice
                    .child(Self::voice_head(VoiceLook::Good, t("ppl-voiceprint-ready").to_string(), facts, Some(trash.into_any_element())))
                    .map(|d| match list {
                        Some(list) => d.child(list),
                        None => d.child(div().flex().items_center().gap(px(12.)).child(wave(&v.bars, 30.)).child(div().flex_none().font_family(theme::MONO).text_size(px(12.5)).text_color(rgb(p.faint)).child(crate::import_audio::clock(v.seconds)))),
                    })
                    .child(voice_tiles(&voice_problems(&v), v.seconds))
                    .child(div().flex().gap(px(8.)).child(again).child(more));
            }
            None => {
                let coming = (!usable).then(|| self.pack_progress(alcyo_models::voice::Pack::Spk, "add-spk", cx)).flatten();
                let hint = if usable { ta!("ppl-record-hint", name = shown_name.clone()) } else if coming.is_some() { t("vp-spk-coming").to_string() } else { t("vp-needs-spk").to_string() };
                let record = if usable {
                    self.act_button("add-record", t("ppl-record"), Some("ipad/mic"), Act::Tint, false, |this, _, cx| this.start_recorder(None, true, false, cx), cx)
                } else if let Some(coming) = coming {
                    coming
                } else {
                    self.act_button("add-get-spk", &ta!("vp-download-size", size = super::voice_packs::mb(alcyo_models::voice::Pack::Spk.size())), Some("ipad/download"), Act::Tint, false, |this, _, cx| this.packs_download(&[alcyo_models::voice::Pack::Spk], cx), cx)
                };
                voice = voice
                    .child(Self::voice_head(VoiceLook::None, t("ppl-no-voiceprint").to_string(), hint, Some(record)))
                    .child(privacy_line(if ipad { t("ppl-privacy-ipad") } else { t("ppl-privacy-computer") }));
            }
        }
        let content = div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(div().flex().justify_center().pb(px(6.)).child(avatar(if name.is_empty() { "?" } else { &name }, 76.)))
            .child(div().flex().flex_col().rounded(px(16.)).bg(rgb(p.chrome)).child(field(t("ppl-name-field"), &self.people.name, 18., "", cx)).child(div().mx(px(18.)).h(px(1.)).bg(rgb(p.line))).child(field(t("ppl-note-field"), &self.people.note, 15.5, t("ppl-note-placeholder"), cx)))
            .child(super::sheet::label(t("ppl-also-called"), None).pt(px(12.)))
            .child(div().flex().flex_wrap().gap(px(8.)).px(px(16.)).py(px(14.)).rounded(px(16.)).bg(rgb(p.chrome)).children(chips).child(add_chip))
            .child(suggest_row)
            .child(super::sheet::label(t("ppl-voice"), Some(div().text_size(px(10.5)).child(t("ppl-optional")).into_any_element())).pt(px(12.)))
            .child(voice)
            .child(div().px(px(6.)).text_size(px(12.5)).text_color(rgb(p.faint)).line_height(gpui_kit::relative(1.5)).child(t("ppl-or-later")));
        let enabled = !name.is_empty();
        Some(self.r8_sheet("add-person", t("ppl-new-person"), Some((t("add").to_string(), enabled, |this, window, cx| this.finish_adding(window, cx))), 610., Some(840.), content, |this, cx| {
            this.people.adding = false;
            this.adding_draft = None;
            this.people.recorder = None;
            this.people.typing_alias = false;
            cx.notify();
        }, cx))
    }

    // ---------- recording a voiceprint ----------

    /// Get ready to record someone's voice (`None`: the person being added), in a sheet of its own or in place.
    pub(super) fn start_recorder(&mut self, person: Option<String>, sheet: bool, adding: bool, cx: &mut Context<Self>) {
        self.stop_speech_probe();
        if self.pipeline.listening() {
            self.info = Some(t("ppl-stop-listening-first").to_string());
            cx.notify();
            return;
        }
        self.people.recorder = Some(Recorder {
            person,
            sheet,
            state: RecState::Ready,
            samples: Arc::default(),
            level: Arc::new(AtomicU32::new(0)),
            stop: Arc::new(AtomicBool::new(false)),
            started: Instant::now(),
            adding,
            result: Arc::default(),
            meter: vec![],
            failed: Arc::default(),
        });
        // In place it starts at once; the sheet waits for its button, so the text can be read first.
        if !sheet {
            self.record_now(cx);
        }
        cx.notify();
    }

    fn record_now(&mut self, cx: &mut Context<Self>) {
        let mut sources = self.sources();
        sources.listen = alcyo_audio::Listen::Microphone;
        let Some(r) = self.people.recorder.as_mut() else { return };
        r.state = RecState::Recording;
        r.started = Instant::now();
        r.stop.store(false, Ordering::Relaxed);
        r.samples.lock().unwrap_or_else(|e| e.into_inner()).clear();
        r.meter.clear();
        let (samples, level, stop) = (r.samples.clone(), r.level.clone(), r.stop.clone());
        let failed = r.failed.clone();
        // ALCYO_VOICEPRINT_WAV reads a recording in place of the microphone, in real time, for checking off-screen.
        let wav = std::env::var_os("ALCYO_VOICEPRINT_WAV").map(PathBuf::from);
        std::thread::spawn(move || {
            let (tx, rx) = std::sync::mpsc::channel::<Vec<f32>>();
            if let Some(wav) = wav {
                let level_end = level.clone();
                let keep = std::thread::spawn(move || {
                    while let Ok(piece) = rx.recv() {
                        store_level(&level, alcyo_audio::loudness(piece.iter().fold(0.0_f32, |m, x| m.max(x.abs()))));
                        samples.lock().unwrap_or_else(|e| e.into_inner()).extend(piece);
                    }
                });
                if let Ok(decoded) = alcyo_audio::file::decode(&wav) {
                    for piece in decoded.samples.chunks(alcyo_audio::SAMPLE_RATE as usize / 10) {
                        if stop.load(Ordering::Relaxed) {
                            break;
                        }
                        let _ = tx.send(piece.to_vec());
                        std::thread::sleep(Duration::from_millis(100));
                    }
                }
                drop(tx);
                let _ = keep.join();
                // The recording is over: silence, as a microphone would hear then.
                store_level(&level_end, 0.0);
                return;
            }
            let keep = std::thread::spawn(move || {
                while let Ok(piece) = rx.recv() {
                    store_level(&level, alcyo_audio::loudness(piece.iter().fold(0.0_f32, |m, x| m.max(x.abs()))));
                    samples.lock().unwrap_or_else(|e| e.into_inner()).extend(piece);
                }
            });
            if let Err(e) = alcyo_audio::capture(&stop, &tx, &sources, |_| {}) {
                eprintln!("recording a voiceprint: {e:#}");
                *failed.lock().unwrap_or_else(|e| e.into_inner()) = Some(format!("{e:#}"));
            }
            drop(tx);
            let _ = keep.join();
        });
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_millis(80)).await;
            let more = this
                .update(cx, |this, cx| {
                    let Some(r) = this.people.recorder.as_mut() else { return false };
                    if r.state != RecState::Recording {
                        return false;
                    }
                    if let Some(e) = r.failed.lock().unwrap_or_else(|e| e.into_inner()).take() {
                        // No microphone to record with: say so, and stay ready to try again.
                        r.state = RecState::Ready;
                        this.notice = Some(ta!("ppl-mic-failed", error = e));
                        cx.notify();
                        return false;
                    }
                    r.meter.push(read_level(&r.level));
                    // The reading takes READ_SECONDS: recording stops there, so the time never runs past it.
                    if r.started.elapsed().as_secs_f64() >= folk::READ_SECONDS {
                        this.stop_recorder(cx);
                        return false;
                    }
                    cx.notify();
                    true
                })
                .unwrap_or(false);
            if !more {
                break;
            }
        })
        .detach();
    }

    /// Stop recording, and check what was heard.
    pub(super) fn stop_recorder(&mut self, cx: &mut Context<Self>) {
        let models = self.models();
        let Some(r) = self.people.recorder.as_mut() else { return };
        if r.state != RecState::Recording {
            return;
        }
        r.stop.store(true, Ordering::Relaxed);
        r.state = RecState::Checking;
        let have = match (r.adding, r.person.as_deref()) {
            (false, _) => None,
            (true, Some(id)) => self.people.all.get(id).and_then(|p| p.voice.clone()),
            // The person being added: the voice recorded for them so far.
            (true, None) => self.adding_draft.as_ref().and_then(|d| d.voice.clone()),
        };
        let (samples, result) = (r.samples.clone(), r.result.clone());
        let task = cx.background_executor().spawn(async move {
            // The microphone's last piece arrives after the stop.
            std::thread::sleep(Duration::from_millis(250));
            let heard = samples.lock().unwrap_or_else(|e| e.into_inner()).clone();
            let measured = match alcyo_audio::file::Voiceprinter::load(models) {
                Some(printer) => printer.measure(&heard),
                None => alcyo_audio::file::measure_level(&heard),
            };
            let sample = folk::Sample { prints: measured.prints, seconds: measured.seconds, level_db: measured.level_db, envelope: measured.envelope };
            let got = folk::enrol(have.as_ref(), &sample, now_ms_ui()).map_err(|problems| (problems, sample));
            *result.lock().unwrap_or_else(|e| e.into_inner()) = Some(got);
        });
        cx.spawn(async move |this, cx| {
            task.await;
            let _ = this.update(cx, |this, cx| {
                let mut keep = false;
                if let Some(r) = this.people.recorder.as_mut() {
                    let good = matches!(&*r.result.lock().unwrap_or_else(|e| e.into_inner()), Some(Ok(_)));
                    r.state = if good { RecState::Good } else { RecState::Poor };
                    keep = good && !r.sheet;
                }
                // In place, a good recording is kept at once: the card turns into the voice it made.
                if keep {
                    this.keep_recording(false, cx);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Keep the voiceprint recorded, even one not good enough when asked to.
    pub(super) fn keep_recording(&mut self, anyway: bool, cx: &mut Context<Self>) {
        let Some(r) = self.people.recorder.take() else { return };
        let got = r.result.lock().unwrap_or_else(|e| e.into_inner()).take();
        let voice = match got {
            Some(Ok(v)) => Some(v),
            Some(Err((problems, sample))) if anyway && !sample.prints.is_empty() => {
                let mut part = folk::part_of(&sample, now_ms_ui());
                // Kept anyway: other voices stay on record as a spread too wide; otherwise it is one voice.
                part.spread = if problems.contains(&Problem::OtherVoices) { 0.0 } else { 1.0 };
                // Added to the samples there are when it was recorded as another sample, as a good one is.
                let have = match (r.adding, r.person.as_deref()) {
                    (false, _) => None,
                    (true, Some(id)) => self.people.all.get(id).and_then(|p| p.voice.clone()),
                    (true, None) => self.adding_draft.as_ref().and_then(|d| d.voice.clone()),
                };
                Some(folk::add(have.as_ref(), part))
            }
            _ => None,
        };
        if let Some(voice) = voice {
            match r.person.as_deref() {
                Some(id) => {
                    if let Some(p) = self.people.all.get_mut(id) {
                        p.voice = Some(voice);
                    }
                    let _ = self.people.save();
                }
                None => {
                    if let Some(d) = self.adding_draft.as_mut() {
                        d.voice = Some(voice);
                    }
                }
            }
        }
        cx.notify();
    }

    /// What recording shows: the text to read, the level, how far it is, and then how it went.
    fn recorder_body(&mut self, inline: bool, cx: &mut Context<Self>) -> AnyElement {
        let p = pal();
        let Some(r) = self.people.recorder.as_ref() else { return div().into_any_element() };
        let state = r.state;
        // The time shown stops at the reading's length, where recording stops too.
        let elapsed = r.started.elapsed().as_secs_f64().min(folk::READ_SECONDS);
        let ipad = crate::platform::ipad_layout();
        let meter = r.meter.clone();
        let who = match r.person.as_deref() {
            Some(id) => self.people.all.get(id).map(|p| p.name.clone()).unwrap_or_default(),
            None => self.people.name.read(cx).value().trim().to_string(),
        };
        // How it went: its problems, length and loudness bars.
        let (problems, seconds, bars): (Vec<Problem>, f64, Vec<u8>) = match &*r.result.lock().unwrap_or_else(|e| e.into_inner()) {
            Some(Ok(v)) => (vec![], v.seconds, v.bars.clone()),
            Some(Err((pb, s))) => (pb.clone(), s.seconds, folk::bars(&s.envelope)),
            None => (vec![], elapsed, vec![]),
        };
        let text = t("ppl-read-text").to_string();
        let progress = if state == RecState::Ready { 0.0 } else { (elapsed / folk::READ_SECONDS).clamp(0.0, 1.0) as f32 };
        let read_chars = if state == RecState::Recording { (text.chars().count() as f32 * progress) as usize } else { text.chars().count() };
        let (done, rest): (String, String) = (text.chars().take(read_chars).collect(), text.chars().skip(read_chars).collect());
        let bar = |progress: f32| div().h(px(4.)).rounded_full().bg(rgb(p.line)).child(div().h_full().rounded_full().bg(rgb(p.accent)).w(gpui_kit::relative(progress)));
        let read_box = div()
            .px(px(if inline { 16. } else { 22. }))
            .py(px(if inline { 14. } else { 20. }))
            .rounded(px(if ipad { 14. } else { 3. }))
            .border_1()
            .border_color(rgb(p.line))
            .bg(rgb(p.surface))
            .text_size(px(if inline { if ipad { 19. } else { 16. } } else { 25. }))
            .line_height(gpui_kit::relative(1.5))
            .child(gpui_kit::StyledText::new(format!("{done}{rest}")).with_highlights(vec![(done.len()..done.len() + rest.len(), gpui_kit::HighlightStyle { color: Some(rgb(p.faint).into()), ..Default::default() })]));
        // The level as heard, newest at the right, and short grey bars for what is still to come.
        let meter_bars = |n: usize, h: f32, w: f32, gap: f32| {
            let bars: Vec<f32> = meter.iter().rev().take(n).rev().copied().collect();
            let rest = n.saturating_sub(bars.len());
            div()
                .h(px(h))
                .flex()
                .items_center()
                .gap(px(gap))
                .overflow_hidden()
                .children(bars.into_iter().map(move |v| div().flex_none().w(px(w)).rounded_full().bg(rgb(p.recording)).h(px((v * 0.85 * h).clamp(4.0, h)))))
                .children((0..rest).map(move |_| div().flex_none().w(px(w)).h(px(4.)).rounded_full().bg(rgb(p.line))))
        };
        let clock = |s: f64| crate::import_audio::clock(s);
        if inline {
            // In place, on a person's page: a row with the stop button, the level and the time (demo 3 · A).
            let mut out = div().flex().flex_col().gap(px(12.));
            match state {
                RecState::Ready | RecState::Recording | RecState::Checking => {
                    out = out
                        .child(Self::voice_head(VoiceLook::Recording, ta!("ppl-recording-who", name = who), t("ppl-read-aloud-hint").to_string(), None))
                        .child(read_box)
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(14.))
                                .child(
                                    div()
                                        .id("rec-stop")
                                        .flex_none()
                                        .size(px(46.))
                                        .rounded_full()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .bg(rgb(p.recording))
                                        .when(state == RecState::Checking, |d| d.opacity(0.5))
                                        .when(state == RecState::Recording, |d| d.cursor_pointer().on_click(cx.listener(|this, _, _, cx| this.stop_recorder(cx))))
                                        .child(div().size(px(15.)).rounded(px(3.)).bg(rgb(0xff_ff_ff))),
                                )
                                .child(div().flex_1().min_w_0().child(meter_bars(64, 44., 4., 3.)))
                                .child(div().flex_none().text_size(px(14.)).whitespace_nowrap().child(format!("{} / {}", clock(elapsed), clock(folk::READ_SECONDS)))),
                        )
                        .child(bar(progress));
                }
                RecState::Good | RecState::Poor => {
                    let secs = seconds.round() as u64;
                    let (title, sub) = if state == RecState::Good { (t("ppl-voiceprint-ready").to_string(), ta!("ppl-recorded-now", s = secs)) } else { poor_words(&problems, secs) };
                    out = out
                        .child(Self::voice_head(if state == RecState::Good { VoiceLook::Good } else { VoiceLook::Poor }, title, sub, None))
                        .child(div().flex().items_center().gap(px(12.)).child(wave(&bars, 30.)).child(div().flex_none().font_family(theme::MONO).text_size(px(12.5)).text_color(rgb(p.faint)).child(clock(seconds))))
                        .child(voice_tiles(&problems, seconds))
                        .child(div().flex().flex_wrap().gap(px(8.)).child(self.act_button("rec-retry", t("ppl-record-again"), Some("ipad/mic"), Act::Main, false, |this, _, cx| this.record_now(cx), cx)).child(self.act_button("rec-anyway", t("ppl-keep-anyway"), None, Act::Plain, false, |this, _, cx| this.keep_recording(true, cx), cx)).child(self.act_button("rec-discard", t("cancel"), None, Act::Plain, false, |this, _, cx| {
                            // Not kept: the voice stays as it was, its samples with it.
                            this.people.recorder = None;
                            cx.notify();
                        }, cx)));
                }
            }
            return out.into_any_element();
        }
        // In a sheet of its own (demo 3 · B).
        let steps_on = match state {
            RecState::Ready => 1,
            RecState::Recording | RecState::Checking => 2,
            _ => 3,
        };
        let mut out = div()
            .flex()
            .flex_col()
            .min_h(px(if ipad { 640. } else { 600. }))
            .child(div().flex().items_center().gap(px(6.)).child(div().font_family(theme::MONO).text_size(px(11.)).text_color(rgb(p.faint)).child(t("ppl-read-aloud"))).children((0..3).map(move |i| div().w(px(26.)).h(px(4.)).rounded_full().bg(if i < steps_on { rgb(p.text) } else { rgb(p.line) }))))
            .child(div().pt(px(14.)).pb(px(10.)).text_size(px(14.)).text_color(rgb(p.muted)).child(if ipad { t("ppl-read-hint-ipad") } else { t("ppl-read-hint-computer") }))
            .child(read_box);
        let bottom: Option<gpui_kit::Div> = match state {
            RecState::Ready => {
                out = out.child(
                    div()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(px(12.))
                        .pt(px(26.))
                        .child(
                            div()
                                .id("rec-start")
                                .size(px(84.))
                                .rounded_full()
                                .flex()
                                .items_center()
                                .justify_center()
                                .bg(rgb(p.recording))
                                .text_color(rgb(0xff_ff_ff))
                                .cursor_pointer()
                                .shadow(vec![BoxShadow { color: alpha(p.recording, 0.18), offset: point(px(0.), px(0.)), blur_radius: px(0.), spread_radius: px(6.), inset: false }])
                                .child(icon("ipad/mic").size(px(34.)))
                                .on_click(cx.listener(|this, _, _, cx| this.record_now(cx))),
                        )
                        .child(div().text_size(px(14.)).text_color(rgb(p.muted)).child(t("ppl-tap-then-read"))),
                );
                None
            }
            RecState::Recording | RecState::Checking => {
                out = out.child(
                    div()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(px(14.))
                        .pt(px(18.))
                        .child(meter_bars(46, 70., 5., 4.))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(18.))
                                .child(div().text_size(px(22.)).child(clock(elapsed)))
                                .child(
                                    div()
                                        .id("rec-stop")
                                        .size(px(64.))
                                        .rounded_full()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .bg(rgb(p.recording))
                                        .when(state == RecState::Checking, |d| d.opacity(0.5))
                                        .when(state == RecState::Recording, |d| d.cursor_pointer().on_click(cx.listener(|this, _, _, cx| this.stop_recorder(cx))))
                                        .child(div().size(px(20.)).rounded(px(4.)).bg(rgb(0xff_ff_ff))),
                                )
                                .child(div().text_size(px(14.)).text_color(rgb(p.faint)).child(format!("/ {}", clock(folk::READ_SECONDS)))),
                        )
                        .child(div().w_full().child(bar(progress))),
                );
                None
            }
            RecState::Good | RecState::Poor => {
                let good = state == RecState::Good;
                let advice = if problems.contains(&Problem::TooShort) && problems.len() == 1 { ta!("ppl-too-short", s = seconds.round() as u64) } else if problems.contains(&Problem::OtherVoices) && !problems.contains(&Problem::TooQuiet) { t("ppl-others-why").to_string() } else if ipad { t("ppl-closer-ipad").to_string() } else { t("ppl-closer-computer").to_string() };
                out = out.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(14.))
                        .pt(px(16.))
                        .child(div().flex().items_center().gap(px(12.)).child(wave(&bars, 40.)).child(div().flex_none().font_family(theme::MONO).text_size(px(13.)).text_color(rgb(p.faint)).child(clock(seconds))))
                        .child(voice_tiles(&problems, seconds))
                        .child(if good {
                            privacy_line(if ipad { t("ppl-kept-ipad") } else { t("ppl-kept-computer") })
                        } else {
                            div()
                                .flex()
                                .items_start()
                                .gap(px(10.))
                                .px(px(14.))
                                .py(px(11.))
                                .rounded(px(if ipad { 12. } else { 3. }))
                                .bg(alpha(orange(), if theme::is_dark() { 0.16 } else { 0.1 }))
                                .text_size(px(13.))
                                .line_height(gpui_kit::relative(1.5))
                                .child(div().flex_none().pt(px(2.)).text_color(rgb(orange())).child(icon("ipad/warn").size(px(15.))))
                                .child(div().flex_1().min_w_0().child(advice))
                        }),
                );
                Some(if good {
                    div().flex().justify_center().gap(px(10.)).child(self.act_button("rec-again", t("ppl-record-again"), Some("ipad/refresh"), Act::Plain, true, |this, _, cx| this.record_now(cx), cx)).child(self.act_button("rec-save", t("ppl-save-voiceprint"), None, Act::Main, true, |this, _, cx| this.keep_recording(false, cx), cx))
                } else {
                    div().flex().justify_center().gap(px(10.)).child(self.act_button("rec-anyway", t("ppl-keep-anyway"), None, Act::Plain, true, |this, _, cx| this.keep_recording(true, cx), cx)).child(self.act_button("rec-retry", t("ppl-record-again"), Some("ipad/mic"), Act::Main, true, |this, _, cx| this.record_now(cx), cx))
                })
            }
        };
        out.child(div().flex_1()).when_some(bottom, |d, b| d.child(b.pt(px(20.)))).into_any_element()
    }

    /// The first recording of someone's voice, in a sheet of its own.
    pub(super) fn recorder_sheet(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.people.recorder.as_ref().is_some_and(|r| r.sheet) {
            return None;
        }
        let r = self.people.recorder.as_ref()?;
        let who = match r.person.as_deref() {
            Some(id) => self.people.all.get(id).map(|p| p.name.clone()).unwrap_or_default(),
            None => self.people.name.read(cx).value().trim().to_string(),
        };
        let good = r.state == RecState::Good;
        let body = div().child(self.recorder_body(false, cx)).pt(px(0.));
        Some(self.r8_sheet("voice", &ta!("ppl-voice-of", name = who), Some((t("save").to_string(), good, |this, _, cx| this.keep_recording(false, cx))), 610., Some(752.), body, |this, cx| {
            if let Some(r) = this.people.recorder.take() {
                r.stop.store(true, Ordering::Relaxed);
            }
            cx.notify();
        }, cx))
    }

    /// Asking before a voiceprint, or a person, goes: an iOS alert on the iPad, a small dialog on the desktop.
    pub(super) fn people_confirm(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let p = pal();
        let dark = theme::is_dark();
        let (id, whole) = match (&self.people.deleting, &self.people.removing) {
            (Some(id), _) => (id.clone(), false),
            (_, Some(id)) => (id.clone(), true),
            _ => return None,
        };
        let name = self.people.all.get(&id).map(|p| p.name.clone()).unwrap_or_default();
        let title = if whole { ta!("ppl-delete-person-q", name = name) } else { ta!("ppl-delete-voice-q", name = name) };
        let message = if whole { t("ppl-delete-person-hint") } else { t("ppl-delete-voice-hint") };
        let cancel = |this: &mut Self, cx: &mut Context<Self>| {
            this.people.deleting = None;
            this.people.removing = None;
            cx.notify();
        };
        let go = move |this: &mut Self, cx: &mut Context<Self>| {
            if whole {
                this.people.all.remove(&id);
                this.people.open = None;
                this.people.desk_loaded = None;
            } else if let Some(p) = this.people.all.get_mut(&id) {
                p.voice = None;
            }
            let _ = this.people.save();
            this.people.deleting = None;
            this.people.removing = None;
            this.refresh_people();
            cx.notify();
        };
        if !crate::platform::ipad_layout() {
            let footer = div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(div().flex_1())
                .child(button("ppl-confirm-cancel", t("cancel")).h(px(32.)).on_click(cx.listener(move |this, _, _, cx| cancel(this, cx))))
                .child(Quiet::new("ppl-confirm-delete").danger().label(t("delete")).h(px(32.)).on_click(cx.listener(move |this, _, _, cx| go(this, cx))));
            return Some(self.desk_dialog("ppl-confirm", &title, Some(message), 420., div(), Some(footer), |this, cx| {
                this.people.deleting = None;
                this.people.removing = None;
                cx.notify();
            }, cx));
        }
        let answer = |id: &'static str, text: &'static str, color: u32, bold: bool| {
            div().id(id).flex_1().h(px(44.)).flex().items_center().justify_center().text_size(px(16.)).text_color(rgb(color)).when(bold, |d| d.font_weight(FontWeight::SEMIBOLD)).cursor_pointer().active(|d| d.bg(well())).child(text)
        };
        let card = div()
            .id("ppl-alert")
            .occlude()
            .w(px(290.))
            .flex()
            .flex_col()
            .rounded(px(14.))
            .overflow_hidden()
            .bg(if dark { rgb(0x2c_2c_2e).into() } else { alpha(0xf6_f6_f5, 0.97) })
            .shadow(vec![BoxShadow { color: alpha(0, if dark { 0.6 } else { 0.25 }), offset: point(px(0.), px(20.)), blur_radius: px(60.), spread_radius: px(0.), inset: false }])
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(div().flex().flex_col().items_center().gap(px(3.)).px(px(16.)).pt(px(19.)).pb(px(15.)).child(div().text_center().text_size(px(17.)).font_weight(FontWeight::SEMIBOLD).child(title)).child(div().text_center().text_size(px(13.)).line_height(gpui_kit::relative(1.4)).text_color(rgb(if dark { 0xdd_dd_dd } else { 0x33_33_33 })).child(message.to_string())))
            .child(
                div()
                    .flex()
                    .border_t_1()
                    .border_color(rgb(p.line))
                    .child(answer("ppl-confirm-cancel", t("cancel"), p.accent, false).on_click(cx.listener(move |this, _, _, cx| cancel(this, cx))))
                    .child(div().w(px(1.)).bg(rgb(p.line)))
                    .child(answer("ppl-confirm-delete", t("delete"), p.danger, true).on_click(cx.listener(move |this, _, _, cx| go(this, cx)))),
            );
        Some(
            div()
                .id("ppl-alert-veil")
                .occlude()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .bg(alpha(0, if dark { 0.5 } else { 0.22 }))
                .on_click(cx.listener(move |this, _, _, cx| cancel(this, cx)))
                .child(card)
                .into_any_element(),
        )
    }
    // ---------- saving a meeting's speaker as a person ----------

    pub(super) fn ask_save_as(&mut self, speaker: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.people.save_as = Some(speaker.to_string());
        self.people.save_into = None;
        self.people.desk_loaded = None;
        self.people.save_aliases.clear();
        self.people.save_dropped.clear();
        self.people.typing_alias = false;
        let guess = if is_letter(speaker) { String::new() } else { speaker.to_string() };
        self.people.name.update(cx, |s, cx| {
            s.set_value(guess, window, cx);
            s.focus(window, cx);
        });
        cx.notify();
    }

    /// Save the speaker: a new person, or a voice added to someone saved; this meeting's lines and board follow.
    fn finish_save_as(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(speaker) = self.people.save_as.clone() else { return };
        let typed = self.people.name.read(cx).value().trim().to_string();
        let into_name = self.people.save_into.as_deref().and_then(|id| self.people.all.get(id)).map(|p| p.name.clone());
        let (aliases, _) = self.save_as_aliases(&speaker, into_name.as_deref().unwrap_or(&typed));
        self.people.save_as = None;
        self.people.typing_alias = false;
        let (print, _) = self.live.voice_of(&speaker).unwrap_or_default();
        let lines = self.live.speaker_impact(&speaker).0;
        let voice = (!print.is_empty()).then(|| {
            folk::add(
                None,
                folk::VoiceSample {
                    centroid: print.iter().map(|x| *x as f32).collect(),
                    // About four seconds a line, as people speak.
                    seconds: (lines as f64 * 4.0).min(600.0),
                    level_db: -24.0,
                    spread: 0.6,
                    recorded: now_ms_ui(),
                    bars: vec![],
                },
            )
        });
        // A name someone saved already has is that person: the voice goes to them.
        let same = self.people.all.people.iter().find(|p| p.name == typed).map(|p| p.id.clone());
        let id = match self.people.save_into.take().or(same) {
            Some(id) => {
                if let Some(p) = self.people.all.get_mut(&id) {
                    if let (Some(old), Some(new)) = (p.voice.clone(), voice.clone()) {
                        // The meeting's voice is one more sample of theirs.
                        p.voice = Some(folk::add(Some(&old), new.parts().remove(0)));
                    } else if p.voice.is_none() {
                        p.voice = voice;
                    }
                    for a in aliases {
                        if a.text != p.name && !p.aliases.iter().any(|x| x.text == a.text) {
                            p.aliases.push(a);
                        }
                    }
                }
                id
            }
            None => {
                let name = self.people.name.read(cx).value().trim().to_string();
                if name.is_empty() {
                    return;
                }
                // The names this meeting wrote for them, as recognition heard them, are how they may be misheard.
                let person = Person { name, voice, aliases, ..Default::default() };
                self.people.all.add(person, now_ms_ui())
            }
        };
        let Some(person) = self.people.all.get(&id).cloned() else { return };
        let _ = self.people.save();
        // This meeting: the speaker takes the name, counts as recognised, and its lines write the name the person's way.
        if speaker != person.name {
            self.rename_speaker_to(&speaker, &person.name, window, cx);
            // What the board wrote for the speaker by their letter ("Speaker B: …") takes the name too.
            self.rename_on_board(&speaker, &person.name);
            // Saving is not choosing them: the board is not marked for them.
            self.speaker_chosen = None;
        }
        self.live.add_recognised(&person.name);
        let mut ticked = self.live.people();
        if !ticked.contains(&id) {
            ticked.push(id.clone());
            self.live.set_people(&ticked);
        }
        self.correct_meeting_names(&person);
        self.people.saved_now = Some((person.name.clone(), Instant::now()));
        self.people.suggestions.clear();
        self.refresh_people();
        cx.notify();
    }

    /// Write a person's names their way in every line of this meeting, each as an edit that can be undone.
    fn correct_meeting_names(&mut self, person: &Person) {
        let fixes: Vec<(usize, String, serde_json::Value)> = alcyo_meetings::shown(&self.live.lines)
            .filter(|(_, l)| alcyo_meetings::edit::editable(l))
            .filter_map(|(i, l)| {
                let (text, fixes) = folk::rewrite(l["text"].as_str()?, &[person])?;
                let names: Vec<serde_json::Value> = fixes.iter().map(|f| serde_json::json!({ "heard": f.heard, "name": f.name, "misheard": f.misheard })).collect();
                Some((i, text, serde_json::Value::from(names)))
            })
            .collect();
        for (i, text, names) in fixes {
            self.live.correct_names(i, &text, names);
        }
    }

    /// The other names a speaker being saved will have: those typed, and how this meeting's transcript wrote the
    /// name typed, unless taken off.
    fn save_as_aliases(&self, speaker: &str, name: &str) -> (Vec<Alias>, Vec<String>) {
        let mut out = self.people.save_aliases.clone();
        let mut heard_here = vec![];
        if !name.is_empty() {
            let others: Vec<&str> = self.people.all.people.iter().map(|p| p.name.as_str()).collect();
            let said: Vec<String> = self.live.lines.iter().map(|l| alcyo_meetings::edit::heard_text(l).to_string()).collect();
            // The whole name, and a first name on its own: 美雅 is how Maya of Maya Chen is heard.
            let mut found: Vec<(String, usize)> = vec![];
            for part in std::iter::once(name).chain(name.split_whitespace().filter(|w| *w != name && w.chars().count() >= 3)) {
                let draft = Person { name: part.to_string(), aliases: out.clone(), ..Default::default() };
                found.extend(folk::suggest_misheard(&draft, &others, said.iter().map(String::as_str)).into_iter().filter(|(t, _)| t != name));
            }
            for (text, _) in found.into_iter().take(3) {
                heard_here.push(text.clone());
                if !out.iter().any(|a| a.text == text) {
                    out.push(Alias { text, misheard: true });
                }
            }
        }
        if !is_letter(speaker) && speaker != name && !out.iter().any(|a| a.text == speaker) {
            heard_here.push(speaker.to_string());
            out.push(Alias { text: speaker.to_string(), misheard: true });
        }
        out.retain(|a| !self.people.save_dropped.contains(&a.text));
        heard_here.retain(|h| out.iter().any(|a| &a.text == h));
        (out, heard_here)
    }

    /// Save a meeting's speaker as a person: their name or someone saved, the voice from this meeting, and the
    /// other names they go by (demo 4 · B).
    pub(super) fn save_as_sheet(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let speaker = self.people.save_as.clone()?;
        let p = pal();
        let lines = self.live.speaker_impact(&speaker).0;
        let shown = if is_letter(&speaker) { ta!("speaker-letter", name = speaker.clone()) } else { speaker.clone() };
        let typed = self.people.name.read(cx).value().trim().to_string();
        let into = self.people.save_into.clone().and_then(|id| self.people.all.get(&id).cloned());
        let name = into.as_ref().map(|p| p.name.clone()).unwrap_or(typed.clone());
        let (aliases, heard_here) = self.save_as_aliases(&speaker, &name);
        // The voice from this meeting, drawn by how much was said in each of the speaker's lines.
        let said: Vec<usize> = self.live.lines.iter().filter(|l| l["speaker"].as_str() == Some(speaker.as_str()) && !alcyo_meetings::is_gone(l)).map(|l| l["text"].as_str().unwrap_or_default().chars().count()).collect();
        let bars: Vec<u8> = if said.is_empty() {
            vec![]
        } else {
            // Seventy bars across the lines, each as loud as its line is long, with the wobble of speech.
            (0..70).map(|i| {
                let n = said[i * said.len() / 70];
                let wobble = (i * 37 % 41) as f32 / 41.0;
                ((20.0 + (n as f32 * 2.0).min(60.0)) * (0.45 + 0.55 * wobble)).min(100.0) as u8
            }).collect()
        };
        let seconds = (lines as f64 * 4.0).min(600.0);
        let name_row = match &into {
            Some(person) => div()
                .min_h(px(52.))
                .flex()
                .items_center()
                .gap(px(12.))
                .px(px(18.))
                .child(avatar(&person.name, 26.))
                .child(div().flex_1().text_size(px(15.5)).child(person.name.clone()))
                .child(alias_x("save-into-clear".into()).on_click(cx.listener(|this, _, _, cx| {
                    this.people.save_into = None;
                    cx.notify();
                }))),
            None => div().min_h(px(52.)).flex().items_center().gap(px(12.)).px(px(18.)).child(avatar(if typed.is_empty() { &shown } else { &typed }, 26.)).child(div().flex_1().min_w_0().child(field_input(&self.people.name, 15.5))),
        };
        let choose_rows: Vec<MenuRow> = self
            .people
            .all
            .people
            .iter()
            .map(|o| {
                let id = o.id.clone();
                MenuRow::new(o.name.clone(), move |this, _, cx| {
                    this.people.save_into = Some(id.clone());
                    cx.notify();
                })
            })
            .collect();
        let choose_trigger = div()
            .id("save-into-menu")
            .min_h(px(56.))
            .w_full()
            .flex()
            .items_center()
            .gap(px(12.))
            .pl(px(56.))
            .pr(px(18.))
            .cursor_pointer()
            .child(div().flex_1().flex().flex_col().gap(px(1.)).child(div().text_size(px(12.5)).text_color(rgb(p.faint)).child(t("ppl-or-add-voice"))).child(div().text_size(px(15.5)).text_color(rgb(p.accent)).child(t("ppl-choose-saved"))))
            .child(div().text_color(rgb(p.faint)).child(icon("ipad/chevron-right").size(px(15.))));
        let choose = self.ipad_menu("save-into-menu", choose_trigger, choose_rows, false, cx).w_full();
        let chips = aliases.iter().enumerate().map(|(i, a)| {
            let text = a.text.clone();
            alias_chip(&format!("save-alias-{i}"), a).child(alias_x(name_id("save-alias-x", i)).on_click(cx.listener(move |this, _, _, cx| {
                this.people.save_aliases.retain(|x| x.text != text);
                this.people.save_dropped.push(text.clone());
                cx.notify();
            })))
        }).collect::<Vec<_>>();
        let add_chip = self.alias_add_chip("save-alias-add", cx);
        let note = match heard_here.first() {
            Some(h) if !name.is_empty() => ta!("ppl-save-heard-note", heard = h.clone(), n = lines, name = name.clone()),
            _ => ta!("ppl-save-fixes", name = if name.is_empty() { "…".to_string() } else { name.clone() }, n = lines),
        };
        let content = div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(super::sheet::label(&ta!("ppl-who-is", name = shown.clone()), None))
            .child(super::sheet::group(vec![name_row.into_any_element(), choose.into_any_element()]))
            .child(super::sheet::label(t("ppl-voice-from-meeting"), None).pt(px(12.)))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .px(px(18.))
                    .pt(px(16.))
                    .pb(px(18.))
                    .rounded(px(16.))
                    .bg(rgb(p.chrome))
                    .child(div().flex().items_center().gap(px(12.)).child(wave(&bars, 30.)).child(div().flex_none().font_family(theme::MONO).text_size(px(12.5)).text_color(rgb(p.faint)).child(crate::import_audio::clock(seconds))))
                    .child(div().flex().gap(px(8.)).child(quality_tile(t("ppl-taken-from"), ta!("ppl-n-lines", n = lines), None)).child(quality_tile(t("ppl-clean-speech"), crate::import_audio::clock(seconds), Some(true))).child(quality_tile(t("ppl-overlap"), t("ppl-left-out").to_string(), Some(true)))),
            )
            .child(super::sheet::label(t("ppl-also-called"), None).pt(px(12.)))
            .child(div().flex().flex_wrap().gap(px(8.)).px(px(16.)).py(px(14.)).rounded(px(16.)).bg(rgb(p.chrome)).children(chips).child(add_chip))
            .child(div().px(px(6.)).text_size(px(12.5)).text_color(rgb(p.faint)).line_height(gpui_kit::relative(1.5)).child(note));
        let enabled = !name.is_empty();
        Some(self.r8_sheet("save-as", t("ppl-save-as-title"), Some((t("save").to_string(), enabled, |this, window, cx| this.finish_save_as(window, cx))), 610., Some(720.), content, |this, cx| {
            this.people.save_as = None;
            this.people.typing_alias = false;
            cx.notify();
        }, cx))
    }

    // ---------- in a meeting ----------

    /// What the transcript says under a line whose names were put right: "heard as 李想", or an alias.
    pub(super) fn names_note(&self, line: &serde_json::Value) -> Option<gpui_kit::Div> {
        let names = line["names"].as_array().filter(|n| !n.is_empty())?;
        let p = pal();
        let parts: Vec<String> = names
            .iter()
            .filter_map(|n| {
                let (heard, name) = (n["heard"].as_str()?, n["name"].as_str()?);
                Some(if n["misheard"].as_bool().unwrap_or(false) { ta!("ppl-heard-as", heard = heard.to_string()) } else { ta!("ppl-said-alias", heard = heard.to_string(), name = name.to_string()) })
            })
            .collect();
        Some(div().flex().items_center().gap(px(5.)).text_size(px(12.)).text_color(rgb(p.faint)).child(icon("ipad/sparkle").size(px(11.))).child(parts.join(" · ")))
    }

    /// A line's text with the names put right underlined, as the demo's dotted mark.
    pub(super) fn names_marked(line: &serde_json::Value, text: String) -> gpui_kit::StyledText {
        let p = pal();
        let mut marks = vec![];
        if let Some(names) = line["names"].as_array() {
            let mut taken: Vec<std::ops::Range<usize>> = vec![];
            for n in names {
                let Some(name) = n["name"].as_str().filter(|s| !s.is_empty()) else { continue };
                for (at, _) in text.match_indices(name) {
                    let r = at..at + name.len();
                    if !taken.iter().any(|t| t.start < r.end && r.start < t.end) {
                        taken.push(r.clone());
                        marks.push((r, gpui_kit::HighlightStyle { underline: Some(gpui_kit::UnderlineStyle { thickness: px(1.), color: Some(alpha(p.faint, 0.9)), wavy: false }), ..Default::default() }));
                    }
                }
            }
        }
        marks.sort_by_key(|(r, _)| r.start);
        gpui_kit::StyledText::new(text).with_highlights(marks)
    }

    /// Whether a speaker of this meeting is a saved person recognised by voice.
    pub(super) fn recognised_here(&self, name: &str) -> bool {
        self.live.recognised().iter().any(|n| n == name)
    }

    /// Whether a speaker was saved as a person a moment ago, here.
    pub(super) fn saved_just_now(&self, name: &str) -> bool {
        self.people.saved_now.as_ref().is_some_and(|(n, at)| n == name && at.elapsed() < Duration::from_secs(600))
    }

    /// People ticked for this meeting who have not spoken yet.
    pub(super) fn expected_not_heard(&self) -> Vec<Person> {
        let speakers = self.live.speakers();
        self.live.people().iter().filter_map(|id| self.people.all.get(id)).filter(|p| !speakers.contains(&p.name)).cloned().collect()
    }

    /// Under the Speakers list: who was ticked when the meeting started, and how many others.
    pub(super) fn ticked_line(&self) -> Option<String> {
        let ticked: Vec<String> = self.live.people().iter().filter_map(|id| self.people.all.get(id)).map(|p| p.name.clone()).collect();
        if ticked.is_empty() {
            return None;
        }
        let others = self.live.participants().unwrap_or(0).saturating_sub(ticked.len());
        let names = ticked.join(if crate::i18n::chinese() { "、" } else { ", " });
        Some(if others > 0 { ta!("ppl-ticked-others", names = names, n = others) } else { ta!("ppl-ticked", names = names) })
    }

    /// The meeting's people under its name on the iPad, "李翔, Maya +2", once some were ticked.
    pub(super) fn meeting_people_line(&self) -> Option<String> {
        let ticked: Vec<String> = self.live.people().iter().filter_map(|id| self.people.all.get(id)).map(|p| p.name.clone()).collect();
        if ticked.is_empty() {
            return None;
        }
        let total = self.live.participants().unwrap_or(0).max(ticked.len()).max(self.live.speakers().len());
        // A name in Latin letters is said by its first word: "Maya" for Maya Chen.
        let short: Vec<String> = ticked.iter().take(2).map(|n| if n.is_ascii() { n.split(' ').next().unwrap_or(n).to_string() } else { n.clone() }).collect();
        let names = short.join(if crate::i18n::chinese() { "、" } else { ", " });
        Some(if total > short.len() { ta!("ppl-names-plus", names = names, more = total - short.len(), n = total) } else { names })
    }

    /// Everything of the people's that goes over the window.
    pub(super) fn people_overlays(&mut self, window: &Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut out = vec![];
        out.extend(self.who_dialog(window, cx));
        out.extend(self.adding_sheet(cx));
        out.extend(self.save_as_sheet(cx));
        out.extend(self.recorder_sheet(cx));
        out.extend(self.people_confirm(cx));
        out
    }

    /// On the desktop, Settings › People edits the person shown in place: their fields hold that person's
    /// name, note and Latin spelling. Called as the window draws, which may set the fields.
    /// The saved names changed: the board on screen is written again, its names marked.
    fn board_names_changed(&mut self, cx: &mut Context<Self>) {
        let graph = self.ink.borrow().graph.clone();
        if let Some(graph) = graph {
            self.next_batch += 1;
            self.ink.borrow_mut().update(&graph, self.next_batch);
            cx.notify();
        }
    }

    /// Someone saved was renamed, added or removed, or (`renamed`) a speaker of this meeting was renamed: the board
    /// writes everyone by their name as it is now (alcyo_board::names).
    pub(super) fn board_names_follow(&mut self, renamed: bool, cx: &mut Context<Self>) {
        let now = alcyo_agent::roster(&self.people.all.people);
        let before = BOARD_ROSTER.with(|r| r.replace(Some(now.clone())));
        if !self.editable() || (!renamed && before.as_ref().is_none_or(|b| *b == now)) {
            return;
        }
        let changed = self.live.refresh_names(before.as_ref().unwrap_or(&now), &now);
        if changed || renamed {
            let graph = self.live.graph.clone();
            self.session().set_graph(graph.clone());
            self.next_batch += 1;
            self.ink.borrow_mut().update(&graph, self.next_batch);
            cx.notify();
        }
    }

    pub(super) fn sync_people_fields(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // The saved names, in order, for the avatars' colours and for the board to mark them.
        let names: Vec<String> = self.people.all.people.iter().map(|p| p.name.clone()).collect();
        if SAVED_ORDER.with(|o| *o.borrow() != names) {
            alcyo_board::compose::set_marked_names(&names);
            SAVED_ORDER.with(|o| *o.borrow_mut() = names);
            self.board_names_follow(false, cx);
            self.board_names_changed(cx);
        }
        if crate::platform::ipad_layout() || self.panel != Panel::Settings || self.settings_tab != SettingsTab::People || self.people.adding || self.people.save_as.is_some() {
            return;
        }
        let Some(id) = self.desk_person() else { return };
        if self.people.desk_loaded.as_deref() == Some(id.as_str()) {
            return;
        }
        if let Some(person) = self.people.all.get(&id).cloned() {
            self.people.name.update(cx, |s, cx| s.set_value(person.name.clone(), window, cx));
            self.people.note.update(cx, |s, cx| s.set_value(person.note.clone(), window, cx));
            self.people.latin.update(cx, |s, cx| s.set_value(person.latin.clone(), window, cx));
        }
        self.people.desk_loaded = Some(id);
    }

    /// A field typed in: on the desktop's person page, the person changes with it.
    pub(super) fn people_field_typed(&mut self, cx: &mut Context<Self>) {
        if crate::platform::ipad_layout() || self.settings_tab != SettingsTab::People || self.people.adding || self.people.save_as.is_some() {
            return;
        }
        let Some(id) = self.people.desk_loaded.clone() else { return };
        let name = self.people.name.read(cx).value().trim().to_string();
        let note = self.people.note.read(cx).value().trim().to_string();
        let latin = self.people.latin.read(cx).value().trim().to_string();
        let Some(person) = self.people.all.get_mut(&id) else { return };
        if (person.name == name || name.is_empty()) && person.note == note && person.latin == latin {
            return;
        }
        if !name.is_empty() {
            person.name = name;
        }
        person.note = note;
        person.latin = latin;
        let _ = self.people.save();
        self.refresh_people();
    }

    /// Whom the desktop's person page shows: the one chosen, else the first.
    fn desk_person(&self) -> Option<String> {
        self.people.open.clone().filter(|id| self.people.all.get(id).is_some()).or_else(|| self.people.all.people.first().map(|p| p.id.clone()))
    }
}

/// A speaker known only by a letter or two, as diarization names them.
pub(super) fn is_letter(name: &str) -> bool {
    name.chars().count() <= 2 && name.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
}

/// A chip for another name: misheard ones outlined in orange and marked "heard".
fn alias_chip(id: &str, alias: &Alias) -> gpui_kit::Stateful<gpui_kit::Div> {
    let p = pal();
    let desk = !crate::platform::ipad_layout();
    let heard_line = if theme::is_dark() { alpha(0xe0_a4_3a, 0.6) } else { alpha(0xe0_a4_3a, 0.75) };
    div()
        .id(ElementId::Name(id.to_string().into()))
        .h(px(if desk { 28. } else { 32. }))
        .pl(px(if desk { 10. } else { 13. }))
        .pr(px(if desk { 8. } else { 6. }))
        .flex()
        .items_center()
        .gap(px(6.))
        .map(|d| if desk { d.rounded(px(2.)) } else { d.rounded_full() })
        .bg(rgb(p.surface))
        .border_1()
        .border_color(if alias.misheard { heard_line } else { rgb(p.line).into() })
        .text_size(px(if desk { 12.5 } else { 14. }))
        .whitespace_nowrap()
        .child(alias.text.clone())
        .when(alias.misheard, |d| d.child(div().font_family(theme::MONO).text_size(px(10.)).text_color(rgb(p.faint)).child(if desk { t("ppl-heard-tag").to_string() } else { t("ppl-heard-tag").to_uppercase() })))
}

/// When a voice was recorded, said briefly: today, yesterday, or how many days ago.
fn when_short(ms: u64) -> String {
    let ago = now_ms_ui().saturating_sub(ms);
    if ago < 600_000 {
        return t("ppl-just-now").to_string();
    }
    let days = ago / 86_400_000;
    match days {
        0 => t("ppl-today").to_string(),
        1 => t("ppl-yesterday").to_string(),
        n => ta!("ppl-days-ago", n = n),
    }
}

pub(super) fn now_ms_ui() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

impl Workbench {
    /// Settings › People on the desktop (demo 2 · A, desktop): in one framed panel, the list with a search and
    /// Add at the left, the person chosen at the right, edited in place.
    pub(super) fn desktop_people(&mut self, column: f32, window_h: f32, cx: &mut Context<Self>) -> AnyElement {
        let p = pal();
        if self.people.all.people.is_empty() {
            return div()
                .py(px(60.))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(10.))
                .child(div().text_color(rgb(p.faint)).child(icon("ipad/people").size(px(32.))))
                .child(div().text_size(px(16.)).font_weight(FontWeight::MEDIUM).child(t("ppl-empty-title")))
                .child(div().max_w(px(440.)).text_center().text_color(rgb(p.muted)).line_height(gpui_kit::relative(1.55)).child(t("ppl-empty-hint")))
                .child(div().mt(px(6.)).child(Quiet::new("ppl-empty-add").solid().icon("ipad/person-plus", 13.).label(t("ppl-add-a-person")).h(px(32.)).on_click(cx.listener(|this, _, window, cx| this.start_adding(window, cx)))))
                .into_any_element();
        }
        let id = self.desk_person().unwrap_or_default();
        let query = self.people.search.read(cx).value().trim().to_lowercase();
        let indices: Vec<_> = self.people.all.people.iter().enumerate()
            .filter(|(_, q)| query.is_empty() || q.name.to_lowercase().contains(&query) || q.latin.to_lowercase().contains(&query) || q.aliases.iter().any(|a| a.text.to_lowercase().contains(&query)))
            .map(|(i, _)| i)
            .collect();
        let keys: Vec<u64> = indices.iter().map(|&i| {
            let q = &self.people.all.people[i];
            super::row_key(&(&q.id, &q.name, q.aliases.len(), q.voice.is_some()))
        }).collect();
        self.people.desk_scroll.sync(keys);
        let workbench = cx.entity().downgrade();
        let selected = id.clone();
        let rows = gpui_kit::list(self.people.desk_scroll.state.clone(), move |index, _, cx| {
            workbench.update(cx, |this, cx| {
                let q = &this.people.all.people[indices[index]];
                let on = q.id == selected;
                let pick = q.id.clone();
                let aka: Vec<&str> = q.aliases.iter().filter(|a| !a.misheard).map(|a| a.text.as_str()).take(3).collect();
                let voice = q.voice.as_ref().map(|v| if voice_poor(v) { orange() } else { good() });
                div()
                    .id(name_id("ppl-drow", &q.id))
                    // The whole row is the person, not only as far as its words go.
                    .w_full()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .px(px(12.))
                    .py(px(8.))
                    .border_t_1()
                    .border_color(rgb(p.line))
                    .cursor_pointer()
                    .when(on, |d| d.bg(alpha(p.accent, if theme::is_dark() { 0.16 } else { 0.07 })))
                    .when(!on, |d| d.hover(|d| d.bg(rgb(p.hover))))
                    .child(avatar(&q.name, 20.))
                    .child(div().flex_1().min_w_0().flex().flex_col().gap(px(2.)).child(div().text_size(px(13.5)).truncate().child(q.name.clone())).child(div().text_size(px(12.)).text_color(rgb(p.muted)).truncate().child(aka.join(" · "))))
                    .when_some(voice, |d, c| d.child(div().flex_none().text_color(rgb(c)).child(icon("ipad/waveform").size(px(13.)))))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.people.open = Some(pick.clone());
                        this.people.typing_alias = false;
                        this.people.recorder = None;
                        cx.notify();
                    }))
                    .into_any_element()
            }).unwrap_or_else(|_| div().into_any_element())
        }).flex_1().min_h_0();

        let kb = self.people.voiceprint_kb();
        let split = people_split(column);
        let list = div()
            .flex_none()
            .flex()
            .flex_col()
            .border_color(rgb(p.line))
            .map(|d| match split {
                PeopleSplit::Side { list } => d.w(px(list)).h_full().border_r_1(),
                PeopleSplit::Stacked => d.w_full().h(px(people_list_stacked_h(window_h))).border_b_1(),
            })
            .child(
                div()
                    .flex_none()
                    .flex()
                    .gap(px(6.))
                    .px(px(12.))
                    .pt(px(12.))
                    .pb(px(10.))
                    .child(div().flex_1().min_w_0().h(px(30.)).flex().items_center().gap(px(6.)).px(px(8.)).border_1().border_color(rgb(p.line)).rounded(px(2.)).text_color(rgb(p.faint)).child(icon("search").size(px(13.))).child(div().flex_1().min_w_0().text_color(rgb(p.text)).child(placeheld(&self.people.search, 13., t("ppl-search"), cx))))
                    .child(button("ppl-desk-add", t("add")).h(px(30.)).on_click(cx.listener(|this, _, window, cx| this.start_adding(window, cx)))),
            )
            .child(rows)
            .child(div().flex_none().flex().items_center().gap(px(6.)).px(px(12.)).py(px(10.)).text_size(px(12.)).text_color(rgb(p.muted)).child(icon("ipad/lock").size(px(12.))).child(div().flex_1().min_w_0().child(ta!("ppl-stay-computer-short", kb = kb))));
        let detail = self.desk_person_page(&id, cx);
        div()
            .mt(px(16.))
            .h(px(700.))
            .flex()
            .when(split == PeopleSplit::Stacked, |d| d.flex_col())
            .border_1()
            .border_color(rgb(p.line))
            .rounded(px(3.))
            .bg(rgb(p.surface))
            .overflow_hidden()
            .child(list)
            .child(detail)
            .into_any_element()
    }

    /// The person chosen on the desktop: name and Latin spelling in fields, Delete person, the role, the voice and
    /// the other names, then what the board model is told.
    fn desk_person_page(&mut self, id: &str, cx: &mut Context<Self>) -> AnyElement {
        let p = pal();
        let Some(person) = self.people.all.get(id).cloned() else { return div().into_any_element() };
        let boxed = |w: Option<f32>, h: f32, size: f32, input: &Entity<InputState>, placeholder: &str, cx: &App| {
            div().when_some(w, |d, w| d.w(px(w))).when(w.is_none(), |d| d.flex_1().min_w_0()).h(px(h)).flex().items_center().px(px(10.)).border_1().border_color(rgb(p.line)).rounded(px(2.)).child(div().flex_1().min_w_0().child(placeheld(input, size, placeholder, cx)))
        };
        let remove = {
            let id = person.id.clone();
            div().id("ppl-desk-remove").flex_none().h(px(30.)).px(px(10.)).flex().items_center().gap(px(7.)).rounded(px(2.)).text_size(px(13.)).font_weight(FontWeight::MEDIUM).text_color(rgb(p.danger)).cursor_pointer().hover(|d| d.bg(rgb(p.hover))).child(icon("ipad/trash").size(px(13.))).child(t("ppl-delete-person-short")).on_click(cx.listener(move |this, _, _, cx| {
                this.people.removing = Some(id.clone());
                cx.notify();
            }))
        };
        let voice = self.voice_card(&person, cx);
        let aliases = self.alias_card(&person, cx);
        let suggest = self.alias_suggest(&person, cx);
        div()
            .id("ppl-desk-detail")
            .flex_1()
            .min_w_0()
            .min_h_0()
            .overflow_y_scroll()
            .px(px(22.))
            .py(px(18.))
            .flex()
            .flex_col()
            .gap(px(16.))
            .child(
                // The name first: it takes what room there is, at least enough to read and edit it; the Latin spelling
                // goes under it, and Delete under both, where the row is too narrow, rather than over them.
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(14.))
                    .child(avatar(&person.name, 44.))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(PERSON_NAME_LEAST))
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap(px(8.))
                            .child(div().flex_1().min_w(px(PERSON_NAME_LEAST)).max_w(px(260.)).child(boxed(None, 34., 15., &self.people.name, "", cx)))
                            .child(div().flex_none().w(px(150.)).text_color(rgb(p.faint)).child(boxed(None, 34., 13., &self.people.latin, t("ppl-latin"), cx))),
                    )
                    .child(remove),
            )
            .child(div().flex().items_center().gap(px(10.)).child(div().w(px(110.)).flex_none().text_color(rgb(p.muted)).text_size(px(13.)).child(t("ppl-role-note"))).child(boxed(None, 30., 13., &self.people.note, t("ppl-note-placeholder"), cx)))
            .child(div().flex().flex_col().child(desk_caption(t("ppl-voice"), None)).child(voice))
            .child(div().flex().flex_col().child(desk_caption(t("ppl-also-called"), Some(div().font_family(theme::SANS).child(t("ppl-nicknames-desk")).into_any_element()))).child(aliases).when_some(suggest, |d, s| d.child(s)))
            .child(self.board_note(&person.name))
            .into_any_element()
    }
}

/// Text with parts in bold, as the dialogs' summaries have them.
pub(super) fn rich(parts: &[(String, bool)]) -> gpui_kit::StyledText {
    let p = pal();
    let mut text = String::new();
    let mut marks = vec![];
    for (part, bold) in parts {
        let start = text.len();
        text.push_str(part);
        if *bold {
            marks.push((start..text.len(), gpui_kit::HighlightStyle { font_weight: Some(FontWeight::SEMIBOLD), color: Some(rgb(p.text).into()), ..Default::default() }));
        }
    }
    gpui_kit::StyledText::new(text).with_highlights(marks)
}

/// Names said together: "李翔 and Maya Chen", "李翔, Maya Chen and 2 more", or the Chinese "李翔、Maya Chen 等 4 人".
pub(super) fn names_phrase(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [a, b] => ta!("ppl-names-two", a = a.clone(), b = b.clone()),
        [a, b, ..] => ta!("ppl-names-more", a = a.clone(), b = b.clone(), more = names.len() - 2, n = names.len()),
    }
}

/// What a person goes by besides the name, for a line under it: their name in Latin letters, else their role.
pub(super) fn sub2(person: &Person) -> String {
    if person.latin.is_empty() { person.note.clone() } else { person.latin.clone() }
}

/// A field without a frame, its text `size` pt and starting where the label above it starts.
pub(super) fn field_input(state: &Entity<InputState>, size: f32) -> gpui_kit::Div {
    use gpui_kit::component::Sizable as _;
    // The field keeps 8 px of its own on each side; the text lines up with what is above it.
    div().ml(px(-8.)).mr(px(-8.)).child(crate::scribble::field(state, Input::new(state).appearance(false).with_size(gpui_kit::component::Size::Size(px(size / 0.875)))))
}

/// A field as `field_input` draws one, with its placeholder in the faint colour while it is empty.
pub(super) fn placeheld(state: &Entity<InputState>, size: f32, placeholder: &str, cx: &App) -> gpui_kit::Div {
    let empty = state.read(cx).value().is_empty();
    div()
        .relative()
        .when(empty, |d| d.child(div().absolute().left_0().top_0().bottom_0().flex().items_center().text_size(px(size)).text_color(rgb(pal().faint)).whitespace_nowrap().child(placeholder.to_string())))
        .child(field_input(state, size))
}

/// How Settings › People lays out on the desktop in a column so wide: the list beside the person, narrowed as far as
/// [`PEOPLE_LIST_LEAST`] to leave the person [`PERSON_LEAST`] (1024 with the sidebar out); else, narrower (720
/// wide, the sidebar out or away), the list over the person. Before, the list kept 290 whatever the window, and the
/// person had 114 (720 with the sidebar out): their name's field was 20 wide, Delete over the Latin spelling.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum PeopleSplit {
    Side { list: f32 },
    Stacked,
}

const PEOPLE_LIST_W: f32 = 290.0;
const PEOPLE_LIST_LEAST: f32 = 240.0;
/// The least the person beside the list is given: room to read and edit their name beside Delete, the Latin spelling
/// under it where it does not fit too.
const PERSON_LEAST: f32 = 460.0;
/// The list's height over the person, stacked, at most: its search, three or four people and the note under them.
pub(super) const PEOPLE_LIST_STACKED_H: f32 = 240.0;
/// The least of it: its search, a person and the note.
const PEOPLE_LIST_STACKED_LEAST: f32 = 120.0;
/// Where Settings › People's panel starts on the desktop's least window, at most: under Settings' title and its
/// tabs, in two rows there (216 at 720 x 480, the sidebar out or away), with a little to spare.
const PEOPLE_PANEL_TOP: f32 = 230.0;
/// What of the person shows under the list, stacked: the padding above them and their name's row.
const PERSON_HEAD_SHOWN: f32 = 80.0;

/// The list's height over the person, stacked, in a window `window_h` tall: as tall as it can be while the person's
/// name still shows under it in the window's first view, where it is taken to be edited.
pub(super) fn people_list_stacked_h(window_h: f32) -> f32 {
    (window_h - PEOPLE_PANEL_TOP - PERSON_HEAD_SHOWN).clamp(PEOPLE_LIST_STACKED_LEAST, PEOPLE_LIST_STACKED_H)
}
/// The least a person's name field is given, before the Latin spelling and then Delete go under it.
const PERSON_NAME_LEAST: f32 = 160.0;

/// How Settings › People lays out in Settings' column ([`PeopleSplit`]).
pub(super) fn people_split(column: f32) -> PeopleSplit {
    if column - PEOPLE_LIST_LEAST >= PERSON_LEAST {
        PeopleSplit::Side { list: (column - PERSON_LEAST).clamp(PEOPLE_LIST_LEAST, PEOPLE_LIST_W) }
    } else {
        PeopleSplit::Stacked
    }
}

/// The least a person's name is given in the desktop's new meeting dialog, before their voice badge gives way.
const WHO_NAME_LEAST: f32 = 140.0;

/// A row of a desktop card: a hairline above all but the first.
pub(super) fn desk_row(i: usize) -> gpui_kit::Div {
    div().min_h(px(44.)).flex().items_center().gap(px(12.)).px(px(14.)).py(px(8.)).when(i > 0, |d| d.border_t_1().border_color(rgb(pal().line)))
}

/// A desktop card: a hairline round rows, square corners.
pub(super) fn desk_card(rows: Vec<AnyElement>) -> gpui_kit::Div {
    let p = pal();
    div().flex().flex_col().border_1().border_color(rgb(p.line)).rounded(px(3.)).bg(rgb(p.surface)).overflow_hidden().children(rows)
}

/// The small capitals over a desktop card, something at its right.
pub(super) fn desk_caption(text: &str, aside: Option<AnyElement>) -> gpui_kit::Div {
    let p = pal();
    div()
        .flex()
        .items_center()
        .justify_between()
        .px(px(2.))
        .pb(px(8.))
        .child(div().font_family(theme::MONO).text_size(px(10.5)).text_color(rgb(p.faint)).child(text.to_uppercase()))
        .when_some(aside, |d, a| d.child(div().text_size(px(12.)).text_color(rgb(p.faint)).child(a)))
}

/// A note in a box on the desktop: its icon in the accent, then what it says.
pub(super) fn desk_note(glyph: &str, text: impl IntoElement) -> gpui_kit::Div {
    let p = pal();
    div()
        .flex()
        .items_start()
        .gap(px(10.))
        .px(px(12.))
        .py(px(10.))
        .border_1()
        .border_color(rgb(p.line))
        .rounded(px(3.))
        .bg(rgb(p.chrome))
        .text_size(px(12.5))
        .line_height(gpui_kit::relative(1.5))
        .text_color(rgb(p.muted))
        .child(div().flex_none().pt(px(2.)).text_color(rgb(p.accent)).child(icon(glyph).size(px(14.))))
        .child(div().flex_1().min_w_0().child(text))
}

/// The desktop's square checkbox.
pub(super) fn checkbox(on: bool) -> gpui_kit::Div {
    let p = pal();
    div()
        .flex_none()
        .size(px(16.))
        .rounded(px(2.))
        .flex()
        .items_center()
        .justify_center()
        .map(|d| if on { d.bg(rgb(p.text)).text_color(rgb(p.paper)).child(icon("ipad/check").size(px(11.))) } else { d.border(px(1.5)).border_color(rgb(if theme::is_dark() { 0x6a_6a_6a } else { 0x9a_9a_9a })).bg(rgb(p.surface)) })
}

/// The green of what is fine, lighter on a dark ground.
pub(super) fn good() -> u32 {
    if theme::is_dark() { 0x4c_c7_7f } else { 0x1f_8a_4c }
}

/// The orange of a warning, as the demo's.
pub(super) fn orange() -> u32 {
    if theme::is_dark() { 0xf0_a0_40 } else { 0x9a_4d_00 }
}

/// A picture of a voice's loudness: faint bars filling the width.
pub(super) fn wave(bars: &[u8], h: f32) -> gpui_kit::Div {
    let p = pal();
    let mut c: Hsla = rgb(p.faint).into();
    c.a = 0.55;
    div().flex_1().min_w_0().h(px(h)).overflow_hidden().flex().items_center().justify_between().gap(px(2.)).children(bars.iter().map(move |b| div().flex_none().w(px(3.)).rounded_full().bg(c).h(px((f32::from(*b) / 100.0 * h).max(3.0)))))
}

/// One of the three checks on a voice: what is checked, and how it came out, with a tick or a warning.
pub(super) fn quality_tile(label: &str, value: String, ok: Option<bool>) -> gpui_kit::Div {
    let p = pal();
    let desk = !crate::platform::ipad_layout();
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(2.))
        .px(px(12.))
        .py(px(9.))
        .rounded(px(if desk { 3. } else { 12. }))
        .bg(rgb(p.surface))
        .border_1()
        .border_color(rgb(p.line))
        .child(div().text_size(px(12.)).text_color(rgb(p.faint)).child(label.to_string()))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(5.))
                .text_size(px(14.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(rgb(match ok {
                    Some(true) => good(),
                    Some(false) => orange(),
                    None => p.text,
                }))
                .when_some(ok, |d, ok| d.child(icon(if ok { "ipad/check" } else { "ipad/warn" }).size(px(13.))))
                .child(value),
        )
}

/// How a voice card's button looks.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Act {
    Main,
    Tint,
    Plain,
}

/// The picture at the left of a voice card's heading.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum VoiceLook {
    None,
    Recording,
    Good,
    Poor,
}

/// What keeps a kept voiceprint from being a good one, as a new recording would be checked.
pub(super) fn voice_problems(voice: &Voiceprint) -> Vec<Problem> {
    let mut out = vec![];
    if voice.seconds < folk::MIN_SECONDS {
        out.push(Problem::TooShort);
    }
    if voice.level_db < folk::QUIET_DB {
        out.push(Problem::TooQuiet);
    }
    if voice.spread < folk::OTHER_VOICE {
        out.push(Problem::OtherVoices);
    }
    out
}

/// A kept voiceprint worth recording again.
pub(super) fn voice_poor(voice: &Voiceprint) -> bool {
    !voice_problems(voice).is_empty()
}

/// The heading of a voice not good enough, and what to do about it, by its worst problem.
pub(super) fn poor_words(problems: &[Problem], secs: u64) -> (String, String) {
    if problems.contains(&Problem::OtherVoices) {
        (t("ppl-too-noisy").to_string(), t("ppl-others-why").to_string())
    } else if problems.contains(&Problem::TooQuiet) {
        (t("ppl-too-quiet-title").to_string(), t("ppl-too-quiet-why").to_string())
    } else {
        (t("ppl-too-short-title").to_string(), ta!("ppl-too-short", s = secs))
    }
}

/// The three checks on a voice: its length, its loudness, and whether it is one voice.
pub(super) fn voice_tiles(problems: &[Problem], seconds: f64) -> gpui_kit::Div {
    let secs = seconds.round() as u64;
    let short = problems.contains(&Problem::TooShort);
    let quiet = problems.contains(&Problem::TooQuiet);
    let others = problems.contains(&Problem::OtherVoices);
    div()
        .flex()
        .gap(px(8.))
        .child(quality_tile(t("ppl-length"), if short { ta!("ppl-seconds-short", s = secs) } else { ta!("ppl-seconds", s = secs) }, Some(!short)))
        .child(quality_tile(t("ppl-loudness"), if quiet { t("ppl-too-quiet").to_string() } else { t("ppl-good").to_string() }, Some(!quiet)))
        .child(quality_tile(t("ppl-one-voice"), if others { t("ppl-others-heard").to_string() } else { t("ppl-yes").to_string() }, Some(!others)))
}

/// The lock and what stays where.
pub(super) fn privacy_line(text: &str) -> gpui_kit::Div {
    let p = pal();
    div().flex().items_start().gap(px(9.)).text_size(px(12.)).text_color(rgb(p.faint)).line_height(gpui_kit::relative(1.5)).child(div().flex_none().pt(px(2.)).child(icon("ipad/lock").size(px(13.)))).child(div().flex_1().min_w_0().child(text.to_string()))
}

/// The × on an alias chip.
pub(super) fn alias_x(id: ElementId) -> gpui_kit::Stateful<gpui_kit::Div> {
    let desk = !crate::platform::ipad_layout();
    div().id(id).flex_none().size(px(if desk { 14. } else { 20. })).rounded_full().flex().items_center().justify_center().text_color(rgb(pal().faint)).cursor_pointer().child(icon("x").size(px(11.)))
}

/// A small chip for a spelling heard in meetings.
pub(super) fn small_chip(id: ElementId, text: String) -> gpui_kit::Stateful<gpui_kit::Div> {
    let p = pal();
    let desk = !crate::platform::ipad_layout();
    div()
        .id(id)
        .h(px(if desk { 22. } else { 24. }))
        .px(px(9.))
        .flex()
        .items_center()
        .map(|d| if desk { d.rounded(px(2.)) } else { d.rounded_full() })
        .bg(rgb(p.surface))
        .border_1()
        .border_color(rgb(p.line))
        .text_size(px(12.))
        .text_color(rgb(p.text))
        .cursor_pointer()
        .hover(|d| d.border_color(rgb(p.accent)))
        .child(text)
}

/// A grouped list whose hairlines start after the avatar, `inset` from the left.
pub(super) fn group_inset(rows: Vec<AnyElement>, inset: f32) -> gpui_kit::Div {
    div().flex().flex_col().rounded(px(16.)).bg(rgb(pal().chrome)).overflow_hidden().children(rows.into_iter().enumerate().map(move |(i, row)| {
        div().relative().when(i > 0, |d| d.child(div().absolute().top_0().left(px(inset)).right_0().h(px(1.)).bg(rgb(pal().line)))).child(row)
    }))
}

impl Workbench {
    /// Write a speaker's new name where the board's labels name them by their letter, as "Speaker B: …".
    fn rename_on_board(&mut self, from: &str, to: &str) {
        let letter = from.chars().count() <= 2 && from.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit());
        let mut written = vec![ta!("speaker-letter", name = from.to_string())];
        if letter {
            for language in ["Speaker", "说话人"] {
                written.push(format!("{language} {from}"));
            }
        } else {
            written.push(from.to_string());
        }
        let mut graph = self.live.graph.clone();
        let mut changed = false;
        for node in &mut graph.nodes {
            for w in &written {
                if node.label.contains(w.as_str()) {
                    node.label = node.label.replace(w.as_str(), to);
                    changed = true;
                }
            }
        }
        if !changed {
            return;
        }
        let memory = self.live.memory.clone();
        self.live.change_board(graph.clone(), memory.clone());
        self.ink.borrow_mut().open(&graph, &memory);
        let history: Vec<alcyo_board::graph::Utterance> = self.live.history.iter().filter_map(|h| serde_json::from_value(h.clone()).ok()).collect();
        alcyo_diag::set_meeting(Some(self.live.id()));
        self.session().open(graph, history);
    }
}

#[cfg(test)]
mod who_fit_tests {
    use super::*;

    #[test]
    fn on_the_ipad_the_card_is_drawn_full_width_in_what_the_safe_area_leaves() {
        let fit = who_fit(1133., 744., 24., 20.);
        assert_eq!(fit, WhoFit { margin: 24., top: 32., bottom: 28., card_w: 660., max_h: 684., pad: 28., low: false, stack: false });
    }

    #[test]
    fn the_card_stays_inside_the_window_and_its_safe_area_however_small() {
        for (w, h) in [(1133., 744.), (744., 1133.), (1024., 768.), (600., 360.), (500., 300.), (375., 667.), (320., 480.)] {
            for (top, bottom) in [(24., 20.), (0., 0.), (47., 34.)] {
                let fit = who_fit(w, h, top, bottom);
                assert!(fit.card_w > 0. && fit.card_w <= WHO_W && fit.card_w + 2. * fit.margin <= w, "{w}x{h}: {fit:?}");
                assert!(fit.top >= top + 8. && fit.bottom >= bottom + 8. && fit.top >= fit.margin && fit.bottom >= fit.margin, "{w}x{h}: {fit:?}");
                // All the height the margins leave, so the card's middle has room to scroll even in a small window.
                assert_eq!(fit.top + fit.max_h + fit.bottom, h, "{w}x{h}: {fit:?}");
                assert!(fit.max_h >= 200., "{w}x{h} safe {top}/{bottom}: {fit:?}");
            }
        }
    }

    #[test]
    fn small_windows_get_small_margins_and_narrow_cards_stack_their_rows() {
        let phone = who_fit(375., 667., 24., 20.);
        assert_eq!((phone.margin, phone.card_w, phone.pad, phone.stack, phone.low), (12., 351., 18., true, false));
        let short = who_fit(600., 360., 24., 20.);
        assert_eq!((short.margin, short.card_w, short.pad, short.stack, short.low), (12., 576., 28., false, true));
        let tiny = who_fit(320., 480., 0., 0.);
        assert_eq!((tiny.margin, tiny.card_w, tiny.pad, tiny.stack, tiny.low), (12., 296., 18., true, true));
        assert!(!who_fit(1024., 768., 24., 20.).stack);
    }
}

#[cfg(test)]
mod who_count_tests {
    use super::*;

    /// The new meeting's count says what the meeting keeps (nine ticked and three more said: "12" was said while 8 was
    /// kept). Saved and not saved together never pass the voices told apart; an exact count is never nobody; nine
    /// ticked are all kept as names, and it says so rather than a count past 8.
    #[test]
    fn the_new_meetings_count_is_what_it_keeps() {
        assert_eq!(MOST_SPEAKERS, 8);
        assert_eq!(others_bounds(0), (1, 8), "nobody ticked: one at least, never exactly nobody");
        assert_eq!(others_bounds(1), (0, 7));
        assert_eq!(others_bounds(7), (0, 1));
        assert_eq!(others_bounds(8), (0, 0), "as many ticked as voices: none to add, no stepper");
        assert_eq!(others_bounds(9), (0, 0));
        assert_eq!(others_counted(0, 0), 1);
        assert_eq!(others_counted(9, 3), 0, "the three said more are not added past 8");
        assert_eq!(others_counted(6, 5), 2);
        assert_eq!(others_counted(3, 2), 2, "within: as said");
        for ticked in 0..=12 {
            for others in 0..=10 {
                let kept = exact_voices(ticked, others);
                assert!((1..=MOST_SPEAKERS).contains(&kept), "{ticked} + {others}: {kept}");
                let (fewest, most) = others_bounds(ticked);
                assert!(fewest <= most && ticked + most <= MOST_SPEAKERS.max(ticked), "{ticked}");
                if ticked <= MOST_SPEAKERS {
                    assert_eq!(kept, ticked + others_counted(ticked, others), "said as kept: {ticked} + {others}");
                }
            }
        }
        assert_eq!(exact_voices(9, 3), 8, "the meeting keeps 8");
        // What is said under the dialog.
        assert_eq!(who_says(0, false), WhoSays::Auto);
        assert_eq!(who_says(3, false), WhoSays::Named);
        assert_eq!(who_says(7, false), WhoSays::Named);
        assert_eq!(who_says(8, false), WhoSays::NamesOverVoices, "no one else heard past 8");
        assert_eq!(who_says(9, false), WhoSays::NamesOverVoices, "nine named, up to 8 voices");
        assert_eq!(who_says(0, true), WhoSays::Exact);
        assert_eq!(who_says(8, true), WhoSays::Exact, "8 people: 8 saved, 0 not saved");
        assert_eq!(who_says(9, true), WhoSays::NamesOverVoices, "never 12, nor 9");
    }
}

#[cfg(test)]
mod speaker_tests {
    use super::*;
    use alcyo_agent::people::{RECOGNISE, TICKED_BONUS};

    const SIZE: usize = 12;

    /// A voiceprint `score` alike with the saved voice along axis 0, the rest of it along `axis`.
    fn print(score: f32, axis: usize) -> Vec<f32> {
        let mut v = vec![0.0; SIZE];
        v[0] = score;
        v[axis] += (1.0 - score * score).sqrt();
        v
    }

    fn saved(name: &str, axis: usize) -> Person {
        let mut centroid = vec![0.0; SIZE];
        centroid[axis] = 1.0;
        Person { id: format!("id-{name}"), name: name.into(), voice: Some(Voiceprint { centroid, samples: 1, seconds: 15.0, ..Default::default() }), ..Default::default() }
    }

    struct Meeting {
        live: Live,
        people: Vec<Person>,
        slots: HashMap<usize, String>,
        last: Option<String>,
    }

    impl Meeting {
        fn new(people: Vec<Person>) -> Self {
            Self { live: Live::new(), people, slots: HashMap::new(), last: None }
        }

        /// Hear a sentence and add its line, as the app does.
        fn hear(&mut self, print: Option<Vec<f32>>, seconds: f64, slot: Option<usize>) -> Named {
            let named = name_speaker(&mut self.live, &self.people, true, &mut self.slots, self.last.clone(), print.as_deref(), seconds, slot);
            self.live.add_line(named.name.as_deref(), "said", None);
            self.last = named.name.clone();
            named
        }

        fn speakers(&self) -> Vec<String> {
            self.live.lines.iter().map(|l| l["speaker"].as_str().unwrap_or("NONE").to_string()).collect()
        }
    }

    /// AISHELL-4, four people, 270 s (04e880f): slot 1's first words were 1.07 s, too short to start a voice, and
    /// slot 2's 0.602 s had no voiceprint; both were given the last speaker, A, and each slot then kept A for every
    /// later voice, however unlike (47/50 lines pure by slot, 30/50 by name). A name borrowed for a slot not yet
    /// named is shown for that sentence only: it names no slot and adds nothing to that speaker's speech. A voice
    /// long enough then gets a speaker of its own, and one that truly is the last speaker's still joins them.
    #[test]
    fn a_new_slots_first_words_borrow_the_last_name_for_themselves_only() {
        let mut m = Meeting::new(vec![]);
        assert_eq!(m.hear(Some(mix(&[(1, 1.0)])), 2.79, Some(0)).name.as_deref(), Some("A"));
        let a_heard = m.live.heard();
        let first = m.hear(Some(mix(&[(2, 1.0)])), 1.07, Some(1));
        assert_eq!((first.name.as_deref(), first.how), (Some("A"), "last speaker"), "shown as the last speaker for now");
        let unvoiced = m.hear(None, 0.602, Some(2));
        assert_eq!((unvoiced.name.as_deref(), unvoiced.how), (Some("A"), "last speaker"));
        assert_eq!((m.slots.get(&1), m.slots.get(&2)), (None, None), "a borrowed name names no slot");
        assert_eq!(m.live.heard(), a_heard, "nor adds to that speaker's speech");
        // The same new voice, long enough now: a speaker of their own, and the slot theirs from then on.
        assert_eq!(m.hear(Some(mix(&[(2, 1.0)])), 2.4, Some(1)).name.as_deref(), Some("B"));
        assert_eq!(m.slots.get(&1).map(String::as_str), Some("B"));
        assert_eq!(m.hear(None, 0.5, Some(1)).name.as_deref(), Some("B"), "a named slot still names its short pieces");
        assert_eq!(m.hear(Some(mix(&[(3, 1.0)])), 2.0, Some(2)).name.as_deref(), Some("C"));
        // A, back in a slot new to them (a stream restarted): still A by voice, and the slot A's.
        assert_eq!(m.hear(Some(mix(&[(1, 0.98), (4, 0.2)])), 1.8, Some(5)).name.as_deref(), Some("A"));
        assert_eq!(m.slots.get(&5).map(String::as_str), Some("A"));
        assert_eq!(m.speakers(), ["A", "A", "A", "B", "B", "C", "A"]);
    }

    #[test]
    fn a_short_meeting_of_one_word_lines_still_has_a_speaker() {
        // "Cat." "Test.": too short for a voiceprint, or one too short to tell anyone by; nobody spoke before.
        let mut m = Meeting::new(vec![saved("简律纯", 0)]);
        m.live.set_people(&["id-简律纯".to_string()]);
        assert_eq!(m.hear(None, 0.6, Some(0)).how, "new speaker");
        m.hear(Some(print(0.2, 3)), 1.0, Some(0));
        m.hear(None, 0.5, None);
        assert_eq!(m.speakers(), ["A", "A", "A"]);
        assert_eq!(m.live.speakers(), ["A"]);
    }

    #[test]
    fn a_saved_voice_is_recognised_ticked_or_not() {
        for ticked in [false, true] {
            let mut m = Meeting::new(vec![saved("简律纯", 0), saved("Maya", 1)]);
            if ticked {
                m.live.set_people(&["id-简律纯".to_string()]);
            }
            // As alike as the same person's sentences of a few seconds mostly are with their saved voice.
            let named = m.hear(Some(print(0.6, 4)), 3.2, Some(0));
            assert_eq!((named.name.as_deref(), named.how), (Some("简律纯"), "saved voice"), "ticked {ticked}");
            assert_eq!(m.live.recognised(), ["简律纯"]);
        }
    }

    #[test]
    fn a_ticked_person_needs_a_little_less() {
        let score = RECOGNISE - TICKED_BONUS / 2.0;
        let mut m = Meeting::new(vec![saved("简律纯", 0)]);
        assert_eq!(m.hear(Some(print(score, 4)), 3.0, Some(0)).person, None);
        let mut m = Meeting::new(vec![saved("简律纯", 0)]);
        m.live.set_people(&["id-简律纯".to_string()]);
        assert_eq!(m.hear(Some(print(score, 4)), 3.0, Some(0)).person.as_deref(), Some("简律纯"));
    }

    #[test]
    fn someone_else_is_not_taken_for_a_saved_person() {
        // Another person's sentences score up to about 0.3 against a saved voice, now and then 0.45.
        let mut m = Meeting::new(vec![saved("简律纯", 0)]);
        m.live.set_people(&["id-简律纯".to_string()]);
        for (i, score) in [0.3, 0.12, 0.25, 0.3].into_iter().enumerate() {
            let named = m.hear(Some(print(score, 5 + i % 2)), 3.5, Some(1));
            assert_eq!(named.name.as_deref(), Some("A"), "{named:?}");
        }
        assert!(m.live.recognised().is_empty());
    }

    #[test]
    fn the_first_words_named_by_their_slot_become_the_person_once_recognised() {
        let mut m = Meeting::new(vec![saved("简律纯", 0)]);
        m.hear(None, 0.6, Some(0));
        m.hear(Some(print(0.7, 3)), 1.0, Some(0));
        let named = m.hear(Some(print(0.62, 4)), 3.0, Some(0));
        assert_eq!(named.renamed, Some(("A".to_string(), "简律纯".to_string())));
        assert_eq!(m.speakers(), ["简律纯", "简律纯", "简律纯"]);
        assert_eq!(m.live.speakers(), ["简律纯"]);
        // The slot goes on naming them.
        assert_eq!(m.hear(None, 0.5, Some(0)).name.as_deref(), Some("简律纯"));
    }

    #[test]
    fn a_voice_whose_sentences_together_are_a_saved_persons_is_renamed() {
        // Each sentence alone is under the bar, as mic sound often is; their average is well above it.
        let below = RECOGNISE - 0.06;
        let mut m = Meeting::new(vec![saved("简律纯", 0)]);
        assert_eq!(m.hear(Some(print(below, 3)), 3.0, Some(0)).name.as_deref(), Some("A"));
        let named = m.hear(Some(print(below, 4)), 2.5, Some(0));
        assert_eq!((named.name.as_deref(), named.how), (Some("简律纯"), "voice, then saved voice"));
        assert_eq!(named.renamed, Some(("A".to_string(), "简律纯".to_string())));
        assert_eq!(m.speakers(), ["简律纯", "简律纯"]);
        assert_eq!(m.live.recognised(), ["简律纯"]);
    }

    /// A voiceprint made of these parts, at unit length: (axis, amount).
    fn mix(parts: &[(usize, f32)]) -> Vec<f32> {
        let mut v = vec![0.0; SIZE];
        for (axis, x) in parts {
            v[*axis] += x;
        }
        let len = v.iter().map(|x| x * x).sum::<f32>().sqrt();
        v.iter().map(|x| x / len).collect()
    }

    /// Four people talked first, each in a slot and a voice of their own (axes 1 to 4): A, B, C and D.
    fn four_talked(m: &mut Meeting) {
        for (i, name) in ["A", "B", "C", "D"].into_iter().enumerate() {
            assert_eq!(m.hear(Some(mix(&[(i + 1, 1.0)])), 4.0, Some(i + 1)).name.as_deref(), Some(name));
        }
    }

    #[test]
    fn short_lines_given_a_new_speaker_become_the_saved_person_who_then_speaks_up() {
        // As on the iPad: "Delete", "Delete" went to a new Speaker E, then "Delete / Remove it." was recognised
        // as 简律纯 by voice. Short lines' voiceprints are unsteady: these score 0.35 with the saved voice.
        let mut m = Meeting::new(vec![saved("简律纯", 0)]);
        four_talked(&mut m);
        let delete = || mix(&[(0, 0.35), (7, 0.94)]);
        assert_eq!(m.hear(Some(delete()), 1.6, Some(0)).name.as_deref(), Some("E"));
        assert_eq!(m.hear(Some(delete()), 1.6, Some(0)).name.as_deref(), Some("E"));
        let named = m.hear(Some(mix(&[(0, 0.62), (8, 0.78)])), 2.6, Some(0));
        assert_eq!((named.name.as_deref(), named.renamed.clone()), (Some("简律纯"), Some(("E".to_string(), "简律纯".to_string()))));
        assert_eq!(m.speakers(), ["A", "B", "C", "D", "简律纯", "简律纯", "简律纯"]);
        assert!(!m.live.speakers().contains(&"E".to_string()));
        assert_eq!(m.live.recognised(), ["简律纯"]);
    }

    #[test]
    fn another_persons_short_lines_are_not_taken_for_the_saved_person() {
        // E's short lines sound like B, though in the slot 简律纯 is then recognised in: E stays E.
        let mut m = Meeting::new(vec![saved("简律纯", 0)]);
        four_talked(&mut m);
        let like_b = || mix(&[(0, 0.3), (2, 0.45), (7, 0.84)]);
        assert_eq!(m.hear(Some(like_b()), 1.6, Some(0)).name.as_deref(), Some("E"));
        m.hear(Some(like_b()), 1.6, Some(0));
        let named = m.hear(Some(mix(&[(0, 0.62), (8, 0.78)])), 2.6, Some(0));
        assert_eq!((named.name.as_deref(), named.renamed.clone()), (Some("简律纯"), None));
        assert_eq!(&m.speakers()[4..], ["E", "E", "简律纯"]);
        // Nor short lines in another slot, too little speech to compare on their own.
        let mut m = Meeting::new(vec![saved("简律纯", 0)]);
        four_talked(&mut m);
        m.hear(Some(mix(&[(0, 0.35), (7, 0.94)])), 1.6, Some(5));
        let named = m.hear(Some(mix(&[(0, 0.62), (8, 0.78)])), 2.6, Some(0));
        assert_eq!(named.renamed, None);
        assert_eq!(&m.speakers()[4..], ["E", "简律纯"]);
    }

    #[test]
    fn a_speaker_is_named_once_all_their_speech_is_clearly_a_saved_persons() {
        // Sentences each under the bar, in a slot of their own; their speech together clears it once there is
        // enough of it.
        let below = RECOGNISE - 0.08;
        let mut m = Meeting::new(vec![saved("简律纯", 0)]);
        four_talked(&mut m);
        assert_eq!(m.hear(Some(print(below, 7)), 1.6, Some(0)).name.as_deref(), Some("E"));
        // 2.8 s heard: not yet.
        assert_eq!(m.hear(Some(print(below, 8)), 1.2, Some(0)).name.as_deref(), Some("E"));
        let named = m.hear(Some(print(below, 9)), 2.4, Some(0));
        assert_eq!((named.name.as_deref(), named.how), (Some("简律纯"), "voice, then saved voice"));
        assert_eq!(&m.speakers()[4..], ["简律纯", "简律纯", "简律纯"]);
    }

    #[test]
    fn a_stranger_heard_in_two_parts_is_not_named_however_alike() {
        // One stranger, heard in two slots: each sentence 0.47 alike with 简律纯's voice, their speech together
        // over the bar, but more like the stranger's other part than like 简律纯, so never named.
        let mut m = Meeting::new(vec![saved("简律纯", 0)]);
        let stranger = |axis: usize| mix(&[(0, 0.47), (10, 0.47), (axis, 0.75)]);
        for (slot, axis) in [(5, 7), (6, 8), (5, 9), (6, 11)] {
            let named = m.hear(Some(stranger(axis)), 3.0, Some(slot));
            assert_eq!(named.person, None, "{named:?}");
        }
        assert!(m.live.recognised().is_empty());
    }

    #[test]
    fn a_meeting_of_one_ticked_person_is_all_theirs() {
        let mut m = Meeting::new(vec![saved("简律纯", 0)]);
        m.live.set_people(&["id-简律纯".to_string()]);
        m.live.set_participants(Some(1));
        assert_eq!(m.hear(None, 0.4, None).name.as_deref(), Some("简律纯"));
        assert_eq!(m.hear(Some(print(0.1, 3)), 4.0, Some(2)).name.as_deref(), Some("简律纯"));
    }

    #[test]
    fn with_recognition_off_nobody_saved_is_named() {
        let people = vec![saved("简律纯", 0)];
        let (mut live, mut slots) = (Live::new(), HashMap::new());
        let named = name_speaker(&mut live, &people, false, &mut slots, None, Some(&print(0.9, 3)), 4.0, Some(0));
        assert_eq!(named.name.as_deref(), Some("A"));
    }

    #[test]
    fn dropping_recorder_signals_capture_thread_to_stop() {
        let stop = Arc::new(AtomicBool::new(false));
        let recorder = Recorder {
            person: None,
            sheet: false,
            state: RecState::Recording,
            samples: Arc::default(),
            level: Arc::new(AtomicU32::new(0)),
            stop: stop.clone(),
            started: Instant::now(),
            adding: false,
            result: Arc::default(),
            meter: vec![],
            failed: Arc::default(),
        };
        assert!(!stop.load(Ordering::Relaxed));
        drop(recorder);
        assert!(stop.load(Ordering::Relaxed), "dropping Recorder must stop mic capture");
    }
}
