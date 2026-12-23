//! Wires the audio chain to the board agent on background threads, and reports to the UI over a channel.

use alcyo_agent::{Backend, Guidance, Said, Session, Update};
use anyhow::{bail, Result};
use alcyo_audio::system::SystemSpeech;
use alcyo_audio::permission::{self, Need};
use alcyo_audio::{capture, play_wav, Ear, Language, Models, Recognizers, Sentence, Sources, Warning};
use alcyo_board::graph::Utterance;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

pub enum Event {
    Agent(Update),
    Level(f32),
    Heard { meeting: u64, speaker: Option<String>, text: String, asr_ms: Option<u128> },
    /// A sentence from the microphone or a recording. The window works out who said it, as it holds
    /// the meeting's voices, and passes it on to the model.
    /// `said`: when it was said, in milliseconds since the epoch, from where it lies in its listening's samples
    /// ([`SoundClock`]); none when that cannot be told.
    /// `speech` names the stretch of speech it is a slice of, as the ear cut it from one listening's sound: the next
    /// speaker's slice of the same carries the same, however late it comes (after listening stopped too); another
    /// stretch, listening or ear never does (SoundClock::speech).
    Spoken { meeting: u64, sentence: Sentence, said: Option<[u64; 2]>, speech: u64 },
    /// What is being said, while it is said (#291): shown until the sentence it belongs to arrives.
    /// `said_from`: when its speech began on the meeting's clock, as a sentence's `said` is, when known.
    Draft { meeting: u64, draft: alcyo_audio::Draft, said_from: Option<u64> },
    /// The file kept for a stretch of listening is finished: its name, how long it really is, and how long after it
    /// was begun the first sound came, in milliseconds ([`alcyo_meetings::Live::audio_kept`]).
    Kept { file: String, ms: f64, late_ms: f64 },
    Failed(String),
    /// What recognizes speech now, and why it isn't what was chosen, if it isn't.
    Hearing { with: String, note: Option<String> },
    /// Nothing can recognize speech yet: no voice pack is here and the platform has no recognizer of its own.
    NothingHears,
    /// A scripted source has finished and every queued line has been drawn. `meeting`: the one it was started for,
    /// as [`Pipeline::meeting_heard`] said then; once another is shown, nothing more is done for the script.
    /// `heard_to_end`: false when the recording played could not be read or was not heard to its end
    /// ([`end_and_wait`]), its sentences possibly missing.
    Done { meeting: u64, heard_to_end: bool },
    /// A listening that heard sound has been heard to its end (its file finished, when one is kept): every sentence of
    /// it has been said, as `Spoken` before this. The window, once it has taken those in, lets it go
    /// ([`Pipeline::heard_to_end`]).
    HeardToEnd { stream: u64 },
    /// The iPad's audio session was interrupted, or the interruption ended (listen.rs, watch_session).
    Session(alcyo_audio::SessionEvent),
    /// Listening that was paused by the system could not start again: the attempt ([`Pipeline::attempt`]), and why.
    ResumeFailed { attempt: u64, error: String },
    /// Listening could not start, or stopped by itself: the listening it was ([`Pipeline::is_current`]), why, and the
    /// permission it lacked, if that was why.
    ListenFailed { stop: Arc<AtomicBool>, error: String, blocked: Option<Need>, no_microphone: bool },
    /// Listening goes on without something the system would not allow, such as the computer's sound beside the
    /// microphone.
    Refused(Need),
    /// The system's permission prompt was answered (permission_ui.rs).
    PermissionAnswered(bool),
}

/// Which recognizer hears speech.
#[derive(Clone, Debug, PartialEq)]
pub struct Speech {
    /// The helper for the system's recognizer, where this platform has one.
    pub helper: Option<PathBuf>,
    /// Use the system's recognizer rather than the bundled models.
    pub system: bool,
    /// The meeting's language, which both the system's recognizer and the models follow: "zh-CN",
    /// "en-US", "ja-JP" or "auto".
    pub language: String,
}

impl Speech {
    /// Apple's helper sits beside the app's executable in a Mac package. The iPad has it built in, so any path
    /// stands for it there.
    pub fn helper_path() -> Option<PathBuf> {
        if cfg!(target_os = "ios") {
            return Some(PathBuf::from("built in"));
        }
        let helper = std::env::current_exe().ok()?.parent()?.join("alcyo-speech");
        helper.is_file().then_some(helper)
    }
}

/// An ear for the choice, falling back to whatever can hear: the models when the system's recognizer
/// fails, and the system's when there are no models.
pub(crate) fn ear_for(models: &Models, speech: &Speech) -> Result<(Ear, String, Option<String>)> {
    let system = |helper: &Path| -> Result<(Ear, String)> {
        let recognizer = SystemSpeech::start(helper, &speech.language)?;
        let with = format!("Apple {}", if recognizer.engine == "analyzer" { "SpeechAnalyzer" } else { "SFSpeechRecognizer" });
        Ok((Ear::with(models, Recognizers::system(Box::new(recognizer)))?, with))
    };
    let mut note = None;
    if let Some(helper) = speech.helper.as_deref().filter(|_| speech.system) {
        match system(helper) {
            Ok((ear, with)) => return Ok((ear, with, None)),
            Err(e) => note = Some(format!("{e:#}")),
        }
    }
    let models_there = Recognizers::load(models).hearing(Language::from_setting(&speech.language));
    if models_there.is_empty() {
        if let Some(helper) = speech.helper.as_deref().filter(|_| !speech.system) {
            let (ear, with) = system(helper)?;
            return Ok((ear, with, None));
        }
        // A package without speech models, such as a Mac's "-none" one, has nothing to fall back to.
        if let Some(why) = note {
            bail!(
                "{}{why}",
                crate::i18n::t("apple-s-speech-recognition-did-2")
            );
        }
    }
    let with = models_there.names().join(" + ");
    Ok((Ear::with(models, models_there)?, with, note))
}

/// When the ear is made: not as the window opens, but when there is sound to hear, so opening a meeting, typing or
/// renaming never sets off the system's speech permission prompt (the iPad, and a Mac hearing with Apple's
/// recognizer). Made once for the first sound; if that fails, not again for every piece of the same listening, but
/// on the next one, or as soon as another recognizer is chosen (a setting, a voice pack downloaded).
#[derive(Debug)]
struct EarWanted {
    /// The choice to make an ear for at the next sound, or None when one was made or tried for it.
    pending: Option<Speech>,
    /// The latest choice, tried again when a listening ends with no ear.
    chosen: Speech,
}

impl EarWanted {
    fn new(speech: Speech) -> Self {
        Self { pending: Some(speech.clone()), chosen: speech }
    }

    /// Sound came and there is no ear: the choice to make one for, once.
    fn for_sound(&mut self, has_ear: bool) -> Option<Speech> {
        if has_ear {
            return None;
        }
        self.pending.take()
    }

    /// Another recognizer chosen: made at the next sound.
    fn choose(&mut self, speech: Speech) {
        self.pending = Some(speech.clone());
        self.chosen = speech;
    }

    /// A listening ended: with no ear, the next one tries again.
    fn ended(&mut self, has_ear: bool) {
        if !has_ear && self.pending.is_none() {
            self.pending = Some(self.chosen.clone());
        }
    }

    /// The ear was let go ([`let_go`]): made again, for the latest choice, at the next sound.
    fn let_go(&mut self) {
        self.pending = Some(self.chosen.clone());
    }
}

/// Once the ear is let go, give the heap it freed back to the system: glibc keeps freed memory in its arenas, resident
/// though unused, and `malloc_trim(0)` returns the free pages of every arena. glibc only; elsewhere there is no such call.
#[cfg(all(target_os = "linux", target_env = "gnu"))]
fn trim_heap() {
    extern "C" {
        /// glibc's own (malloc.h). Thread-safe: it takes each arena's lock in turn, as malloc and free do.
        fn malloc_trim(pad: usize) -> std::ffi::c_int;
    }
    // SAFETY: no pointer is passed and no lock of ours is held; glibc returns only memory it holds free, so nothing
    // allocated is touched. The result (whether any was returned) is not needed.
    unsafe {
        malloc_trim(0);
    }
}

/// Whether the ear is let go, its models freed until the next sound makes one again ([`EarWanted`]): when the meeting
/// it last heard (`heard_in`) was left for another (`shown`, as the last [`Input::Left`] said; None when none was
/// left), and every listening it was given was heard to its end (`hearing` holds none). Asked where the queue says so,
/// as a meeting is left and as a listening ends, never after a while: a listening paused and resumed in the same
/// meeting keeps it, and so does one still being heard, the meeting left with its listening or its end still on the way.
fn let_go(has_ear: bool, hearing: &Hearing, heard_in: u64, shown: Option<u64>) -> bool {
    has_ear && hearing.now.is_none() && shown.is_some_and(|shown| shown != heard_in)
}

/// A piece of sound on its way to the ear, with the meeting its listening (or recording played) began in: what is
/// said in it belongs to that meeting however late the ear gets to it (loading, say, or after the meeting was left).
/// `stream` tells one listening, or recording played, from the next.
enum Input {
    /// `began_ms`: when the listening's first sample was taken, in milliseconds since the epoch, the time its kept
    /// file begins at too ([`SoundClock`]).
    Sound { stream: u64, meeting: u64, began_ms: f64, chunk: Vec<f32> },
    /// That listening ended, in line after its last piece: what the ear still holds of it is heard, and it starts
    /// afresh.
    /// `heard`, when someone waits for it (a recording played, [`end_and_wait`]), is told once the ear has dealt
    /// with this end, every sentence of the stream then said: how many sentences the ear has said in all. Dropped
    /// unsent if the ear is gone.
    End { stream: u64, heard: Option<Sender<usize>> },
    /// Another meeting is shown, `meeting` from now on, in line after the sound that came before: once the ear has
    /// heard all of the one before's, it is let go ([`let_go`]).
    Left { meeting: u64 },
}

/// Which listening the ear is hearing. A listening is the one meeting's it began in, so what the ear holds is
/// finished when its sound gives way to another listening's: no part of a sentence, a draft or who is speaking
/// carries from one into the next; and an end that comes after the next listening has begun does not cut that one.
#[derive(Debug, Default)]
struct Hearing {
    now: Option<u64>,
}

impl Hearing {
    /// Sound of `stream`: whether what the ear holds is to be finished first.
    fn sound(&mut self, stream: u64) -> bool {
        let finish = self.now.is_some_and(|now| now != stream);
        self.now = Some(stream);
        finish
    }

    /// `stream` ended: whether the ear finishes now. Not for a listening it is no longer hearing: that was finished
    /// when the next one's sound came.
    fn end(&mut self, stream: u64) -> bool {
        if self.now == Some(stream) {
            self.now = None;
            return true;
        }
        false
    }
}

pub struct Script {
    pub turns: Vec<Utterance>,
    pub wav: Option<PathBuf>,
}

struct ClearTail(Arc<AtomicU64>);
impl Drop for ClearTail {
    fn drop(&mut self) {
        self.0.store(0, Ordering::SeqCst);
    }
}

pub struct Pipeline {
    pub said: Sender<Said>,
    pub events: Receiver<Event>,
    session: Session,
    samples: Sender<Input>,
    /// Numbers each listening, and recording played, for [`Input`].
    streams: Arc<AtomicU64>,
    /// The listening that sound has come from and that is not yet heard to its end (0 when none).
    tail: Arc<AtomicU64>,
    /// The meeting sound is heard for, as [`Event::Spoken`] and [`Event::Draft`] say it: changed only when another
    /// meeting is shown ([`Pipeline::hear_for_another_meeting`]), not with the board model's stamp, which a page
    /// turned or a board added changes too (`Session::open`) while the meeting and its listening go on.
    heard_for: Arc<AtomicU64>,
    mic_stop: Option<Arc<AtomicBool>>,
    /// While set, what the microphone hears is passed on as silence: listening paused (the iPad's Lock Screen).
    paused: Arc<AtomicBool>,
    /// Counts the times listening started, so a failure is put down to the listening it belongs to.
    attempt: u64,
    event_tx: Sender<Event>,
    script_start: Sender<u64>,
    speech: Sender<Speech>,
    /// How many files of the meeting's sound are still being written: one stays open a moment after listening stops.
    writing: Arc<AtomicUsize>,
}

impl Pipeline {
    pub fn start(backend: Backend, guidance: Option<Guidance>, voice_models: Models, speech: Speech, script: Script) -> Self {
        let (event_tx, events) = channel();
        let (said, said_rx) = channel::<Said>();
        let (drained_tx, drained_rx) = channel::<()>();
        let (ready_tx, ready_rx) = channel::<()>();
        let (samples, samples_rx) = channel::<Input>();
        let streams = Arc::new(AtomicU64::new(0));
        let tail = Arc::new(AtomicU64::new(0));
        let ear_tail = tail.clone();
        // The recording played's listening, while it plays and until its end is heard: some of its sound coming while
        // no ear could hear it (no voice pack, or none would start) clears it, and so the recording was not heard
        // ([`watch_heard`]). The microphone's listenings, at the same time or not, touch it never.
        let watched = Arc::new(AtomicU64::new(0));
        let ear_watched = watched.clone();
        let (updates_tx, updates_rx) = channel::<Update>();
        let session = Session::start(backend, guidance, said_rx, ready_tx, drained_tx, updates_tx);
        let tx = event_tx.clone();
        thread::spawn(move || {
            while let Ok(update) = updates_rx.recv() {
                let _ = tx.send(Event::Agent(update));
            }
        });

        let tx = event_tx.clone();
        let (speech_tx, speech_rx) = channel::<Speech>();
        thread::spawn(move || {
            let _clear_tail = ClearTail(ear_tail.clone());
            // The meeting of the sound the ear is hearing now: its sentences and drafts are said with it, whatever
            // meeting is open by the time they come.
            let hearing_for = Arc::new(AtomicU64::new(0));
            // Where what the ear hears lies in its listening's samples, so a sentence is said when it was said, not
            // when the ear got to it (loading, or behind); a draft too, which comes on the ear's own thread.
            let clock = Arc::new(std::sync::Mutex::new(SoundClock::default()));
            let load = |speech: &Speech| match ear_for(&voice_models, speech) {
                Ok((ear, with, note)) => {
                    let _ = tx.send(Event::Hearing { with, note });
                    let (drafts, hearing_for, placed) = (tx.clone(), hearing_for.clone(), clock.clone());
                    let draft_with = alcyo_audio::DraftWith::ByLanguage(voice_models.folder_of(&format!("{}/encoder.int8.onnx", alcyo_audio::DRAFT_MODEL)));
                    Some(ear.drafts(draft_with, Box::new(move |draft| {
                        let said_from = placed.lock().ok().and_then(|c| c.said(draft.spoken_from, 0.0)).map(|[from, _]| from);
                        let _ = drafts.send(Event::Draft { meeting: hearing_for.load(Ordering::SeqCst), draft, said_from });
                    })))
                }
                // Before any voice pack is here, that is said where listening starts, not as an error.
                Err(e) if e.to_string() == alcyo_audio::NO_RECOGNIZER => {
                    let _ = tx.send(Event::NothingHears);
                    None
                }
                Err(e) => {
                    let _ = tx.send(Event::Failed(format!("{e:#}")));
                    None
                }
            };
            // Made when there is sound to hear ([`EarWanted`]), never as the window opens.
            let mut wanted = EarWanted::new(speech);
            let mut ear: Option<Ear> = None;
            let mut hearing = Hearing::default();
            // The meeting shown since one was last left ([`Input::Left`]).
            let mut shown: Option<u64> = None;
            let said_by = clock.clone();
            // How many sentences it has said, for [`end_and_wait`].
            let sentences = std::cell::Cell::new(0_usize);
            let mut heard = |sentence: Sentence| {
                sentences.set(sentences.get() + 1);
                let (said, speech) = match said_by.lock() {
                    Ok(mut clock) => (clock.said(sentence.start, sentence.seconds), clock.speech(sentence.utterance)),
                    Err(_) => (None, 0),
                };
                let _ = tx.send(Event::Spoken { meeting: hearing_for.load(Ordering::SeqCst), sentence, said, speech });
            };
            loop {
                // A new choice replaces the ear; what the old one was hearing is finished first.
                if let Some(speech) = speech_rx.try_iter().last() {
                    if let Some(old) = ear.as_mut() {
                        old.finish(&mut heard);
                    }
                    // The old one goes first, so two sets of models are never loaded at once.
                    drop(ear.take());
                    clock.lock().expect("the sound clock").ear_gone();
                    wanted.choose(speech);
                }
                match samples_rx.recv_timeout(Duration::from_millis(100)) {
                    Ok(Input::Sound { stream, meeting, began_ms, chunk }) => {
                        let level = chunk.iter().fold(0.0_f32, |m, s| m.max(s.abs()));
                        let _ = tx.send(Event::Level(level));
                        // Another listening: what the ear holds is the one before's, heard and said with its meeting,
                        // and the ear starts afresh for this one.
                        if hearing.sound(stream) {
                            if let Some(ear) = ear.as_mut() {
                                ear.finish(&mut heard);
                            }
                        }
                        hearing_for.store(meeting, Ordering::SeqCst);
                        clock.lock().expect("the sound clock").listening(stream, began_ms);
                        // The first sound makes the ear; what comes while it loads waits in the queue, each piece with
                        // its meeting, so none is lost or heard as another meeting's.
                        if let Some(speech) = wanted.for_sound(ear.is_some()) {
                            ear = load(&speech);
                        }
                        if let Some(ear) = ear.as_mut() {
                            clock.lock().expect("the sound clock").ear_at(ear.samples_given());
                            ear.feed(&chunk, &mut heard);
                        } else if !chunk.is_empty() {
                            heard_by_no_ear(&ear_watched, stream);
                        }
                        clock.lock().expect("the sound clock").heard(chunk.len());
                    }
                    Ok(Input::End { stream, heard: told }) => {
                        if hearing.end(stream) {
                            if let Some(ear) = ear.as_mut() {
                                ear.finish(&mut heard);
                            }
                        }
                        wanted.ended(ear.is_some());
                        // Whatever the ear made of it (none if no voice pack hears, or none could be made), its
                        // sentences have gone before this. Still waited for until the window has taken them in.
                        if ear_tail.load(Ordering::SeqCst) == stream {
                            let _ = tx.send(Event::HeardToEnd { stream });
                        }
                        // Its sentences are on their way to the window, before this.
                        if let Some(told) = told {
                            let _ = told.send(sentences.get());
                        }
                    }
                    Ok(Input::Left { meeting }) => shown = Some(meeting),
                    Err(RecvTimeoutError::Timeout) => continue,
                    Err(RecvTimeoutError::Disconnected) => return,
                }
                // The meeting it heard was left and all of its listening heard to the end, its last sentences said
                // before this: the ear goes, as for another recognizer, so a meeting with nothing to hear holds no
                // models, and the next sound makes a fresh one (and tells speakers apart again, if it had given up).
                if let_go(ear.is_some(), &hearing, hearing_for.load(Ordering::SeqCst), shown) {
                    drop(ear.take());
                    // Only here, with the ear dropped and nothing being heard (`let_go`), before taking the clock's lock.
                    #[cfg(all(target_os = "linux", target_env = "gnu"))]
                    trim_heap();
                    clock.lock().expect("the sound clock").ear_gone();
                    wanted.let_go();
                    alcyo_diag::event("speech.ear", serde_json::json!({ "what": "let go, the meeting it heard left" }));
                }
            }
        });

        // Scripted sources run in real time, so timings resemble a live meeting.
        let tx = event_tx.clone();
        let to_model = said.clone();
        let feed = samples.clone();
        let stamp = session.stamp();
        let heard_for = Arc::new(AtomicU64::new(1));
        let script_heard_for = heard_for.clone();
        let script_streams = streams.clone();
        let script_watched = watched.clone();
        let scripted = !script.turns.is_empty() || script.wav.is_some();
        let working = session.working();
        let (script_start, script_go) = channel::<u64>();
        thread::spawn(move || {
            if !scripted {
                return;
            }
            // A meeting starts once the window has opened its own, or the first line would belong to
            // none; and once the model is up, or lines queued during loading would all merge. The script is that
            // meeting's, as the window said when it opened it, never one shown later (another, or this one again).
            let Ok(meeting) = script_go.recv() else { return };
            let _ = ready_rx.recv();
            let shown = || script_heard_for.load(Ordering::SeqCst) == meeting;
            let mut heard_to_end = true;
            let mut said = None;
            if let Some(path) = script.wav.as_ref().filter(|_| shown()) {
                // Played as listening is heard: every piece the meeting's it began playing in, then its end.
                let stream = script_streams.fetch_add(1, Ordering::SeqCst) + 1;
                // Watched before its first piece goes to the ear.
                watch_heard(&script_watched, stream);
                let (raw, played) = channel::<Vec<f32>>();
                let (out, playing_for) = (feed.clone(), script_heard_for.clone());
                let tag = thread::spawn(move || {
                    let mut began_ms = None;
                    for chunk in played {
                        // Another meeting shown: the rest is not played, nor heard among that meeting's own sound.
                        if playing_for.load(Ordering::SeqCst) != meeting {
                            break;
                        }
                        let began_ms = *began_ms.get_or_insert_with(|| first_sample_ms(chunk.len()));
                        let _ = out.send(Input::Sound { stream, meeting, began_ms, chunk });
                    }
                });
                let result = play_wav(path, &raw);
                drop(raw);
                let _ = tag.join();
                // What the recording said is on its way before the cases, the wait for the board and Done: an ear
                // behind under load once said the last sentences after Done (283 s, the last at 287.5 s).
                said = end_and_wait(&feed, stream);
                let heard = said.is_some();
                // Sound of it given to no ear: its end is told all the same, with nothing said.
                let unheard = !heard_by_an_ear(&script_watched, stream);
                // A file that could not be read, one stopped partway, a recording not heard to its end, or one played
                // with nothing to hear it, is not the whole meeting: said once, as what went wrong, and again with
                // Done, so neither a person nor a script takes it for whole. Stopped because another meeting is shown,
                // it is not said to that one: Done says the script's meeting was left.
                heard_to_end = played_whole(result.is_ok(), heard, unheard);
                if shown() {
                    if let Err(e) = result {
                        let _ = tx.send(Event::Failed(format!("{e:#}")));
                    } else if unheard {
                        let _ = tx.send(Event::Failed(NO_EAR_HEARD.into()));
                    } else if !heard {
                        let _ = tx.send(Event::Failed("the recording played was not heard to its end: its last sentences may be missing".into()));
                    }
                }
            }
            let cases = !script.turns.is_empty();
            say_cases(script.turns, meeting, &script_heard_for, &stamp, &tx, &to_model, || thread::sleep(Duration::from_millis(2500)));
            // Lines can merge into one request, so this waits for silence rather than a count, and not while the model is
            // still working, as on a board rewrite between two lines; only for the script's own meeting, still shown,
            // and only when it was given something to draw.
            if shown() && board_has_work(said, cases) {
                alcyo_agent::wait_until_drained(&drained_rx, &working, Duration::from_secs(240), Duration::from_secs(12));
            }
            let _ = tx.send(Event::Done { meeting, heard_to_end });
        });

        // On the iPad, a call or Siri taking the microphone, and giving it back, for the window to pause and resume.
        let interrupted = event_tx.clone();
        alcyo_audio::watch_session(move |event| drop(interrupted.send(Event::Session(event))));

        Self { said, events, session, samples, streams, tail, heard_for, mic_stop: None, paused: Arc::default(), attempt: 0, event_tx, script_start, speech: speech_tx, writing: Arc::default() }
    }

    /// The window is ready for a scripted meeting to begin, in the meeting shown now: the script is that one's.
    pub fn start_script(&self) {
        let _ = self.script_start.send(self.meeting_heard());
    }

    pub fn session(&self) -> &Session {
        &self.session
    }

    /// Whether a file of the meeting's sound is still being written, after listening stopped as well as during it.
    pub fn writing_sound(&self) -> bool {
        self.writing.load(Ordering::SeqCst) > 0
    }

    /// Hear with another recognizer from now on.
    pub fn set_speech(&self, speech: Speech) {
        let _ = self.speech.send(speech);
    }

    /// Whether sound of a listening that stopped (or goes on) is still being heard, or its file written: the
    /// meeting's last sentences are yet to come. [`Event::HeardToEnd`] says when they have.
    pub fn hearing_the_tail(&self) -> bool {
        self.tail.load(Ordering::SeqCst) != 0
    }

    /// The meeting sound is heard for now ([`Pipeline::heard_for`]).
    pub fn meeting_heard(&self) -> u64 {
        self.heard_for.load(Ordering::SeqCst)
    }

    /// Another meeting is shown: sound from now on is its, what came before still the one before's.
    pub fn hear_for_another_meeting(&self) {
        let meeting = self.heard_for.fetch_add(1, Ordering::SeqCst) + 1;
        // In line after the sound already sent, so the ear lets go only once it has heard that ([`let_go`]).
        let _ = self.samples.send(Input::Left { meeting });
    }

    /// The window has taken in every sentence of `stream` ([`Event::HeardToEnd`]): it is no longer waited for, unless
    /// another listening's sound has come since, which this end does not let go.
    pub fn heard_to_end(&self, stream: u64) -> bool {
        heard_to_end(&self.tail, stream)
    }

    pub fn listening(&self) -> bool {
        self.mic_stop.is_some()
    }

    /// Whether `stop` belongs to the listening going on now, rather than to one already stopped.
    pub fn is_current(&self, stop: &Arc<AtomicBool>) -> bool {
        self.mic_stop.as_ref().is_some_and(|current| Arc::ptr_eq(current, stop))
    }

    /// Where the window's own events can join the pipeline's, as the answer to a permission prompt does.
    pub fn events_sender(&self) -> Sender<Event> {
        self.event_tx.clone()
    }

    /// Pause listening, or go on. The microphone stays open, so the iPad keeps the app running in the background
    /// and listening can go on from there, which a closed one could not; what it hears meanwhile is silence, so
    /// the sentence it was in ends, and a kept recording stays in step with the meeting's clock.
    pub fn set_paused(&self, paused: bool) {
        self.paused.store(paused, Ordering::Relaxed);
    }

    /// Start or stop listening, to `sources`. With `keep`, what is heard is also saved there as it comes, and
    /// the file is finished when listening stops.
    pub fn toggle_mic(&mut self, sources: Sources, keep: Option<std::path::PathBuf>) {
        self.paused.store(false, Ordering::Relaxed);
        if let Some(stop) = self.mic_stop.take() {
            stop.store(true, Ordering::Relaxed);
            self.session.wrap_up();
            return;
        }
        self.start_mic(sources, keep, false);
    }

    /// Stop listening because the system took the microphone: as stopping, but the meeting is not wrapped up, as
    /// listening is to go on in it. What was heard before the cut still reaches the board.
    pub fn pause_mic(&mut self) {
        if let Some(stop) = self.mic_stop.take() {
            stop.store(true, Ordering::Relaxed);
        }
    }

    /// Listen again after [`Pipeline::pause_mic`]. Failing to is said as [`Event::ResumeFailed`], so the window can
    /// show the pause again rather than listening that hears nothing.
    pub fn resume_mic(&mut self, sources: Sources, keep: Option<std::path::PathBuf>) {
        if self.mic_stop.is_none() {
            self.start_mic(sources, keep, true);
        }
    }

    /// Which listening is the latest to have started.
    pub fn attempt(&self) -> u64 {
        self.attempt
    }

    fn start_mic(&mut self, sources: Sources, keep: Option<std::path::PathBuf>, resuming: bool) {
        self.attempt += 1;
        let attempt = self.attempt;
        let stop = Arc::new(AtomicBool::new(false));
        self.mic_stop = Some(stop.clone());
        let tx = self.event_tx.clone();
        let warn = tx.clone();
        let quiet = self.paused.clone();
        let warn = move |warning: Warning| {
            // Paused (the shared pause, which passes silence), hearing nothing from the iPad is no news.
            if matches!(warning, Warning::DeviceSilent) && quiet.load(Ordering::Relaxed) {
                return;
            }
            let text = match warning {
                Warning::MicrophoneGone => crate::i18n::t("the-chosen-input-isn-t").to_string(),
                Warning::ComputerGone => crate::i18n::t("the-chosen-sound-output-isn-t").to_string(),
                Warning::ComputerFailed(error) => crate::ta!("the-device-s-sound-can-t", error = error),
                Warning::DeviceSilent => crate::i18n::t("ipad-device-silent").to_string(),
                Warning::DeviceStopped => crate::i18n::t("ipad-device-stopped").to_string(),
                Warning::ComputerRefused => {
                    let _ = warn.send(Event::Refused(Need::ComputerSound));
                    return;
                }
            };
            let _ = warn.send(Event::Failed(text));
        };
        let failed = tx.clone();
        let paused = self.paused.clone();
        // A listening is the meeting's it began in to its last piece, though what the microphone still gives after it
        // stopped comes when another meeting is open; a page turned in it changes nothing.
        let meeting = self.heard_for.load(Ordering::SeqCst);
        let capture = move |samples: &Sender<(u64, Vec<f32>)>| {
            // The computer stays awake for as long as this captures, and only that long: until listening stops, or
            // capture fails, whatever the window does meanwhile (awake.rs).
            let _awake = alcyo_audio::awake::Awake::while_listening();
            let (heard, gate) = channel::<Vec<f32>>();
            let out = samples.clone();
            let gate = thread::spawn(move || {
                for mut chunk in gate {
                    if paused.load(Ordering::Relaxed) {
                        chunk.fill(0.0);
                    }
                    let _ = out.send((meeting, chunk));
                }
            });
            // Said with the listening it belongs to, so the window stops showing it as listening (it heard nothing).
            if let Err(e) = capture(&stop, &heard, &sources, warn) {
                let error = format!("{e:#}");
                let blocked = permission::blocked(&e);
                let no_microphone = e.downcast_ref::<alcyo_audio::NoMicrophone>().is_some();
                let _ = failed.send(if resuming { Event::ResumeFailed { attempt, error } } else { Event::ListenFailed { stop: stop.clone(), error, blocked, no_microphone } });
            }
            // Every piece is through the gate before the stream is said to end.
            drop(heard);
            let _ = gate.join();
        };
        let stream = self.streams.fetch_add(1, Ordering::SeqCst) + 1;
        listen(capture, self.samples.clone(), stream, keep, self.tail.clone(), tx, self.writing.clone());
    }
}

/// Hear what `capture` hears until it returns, saving it to `keep` too when there is one, and then tell the ear
/// the stream ended. Listening that stops and starts again is a new stream for it: what it remembered of a loud
/// one before kept a quiet voice from being heard at all, and a sentence cut off by the stop was held until
/// listening resumed, to be heard with whatever came next. The end is told after the last piece is passed on,
/// so it does not overtake them.
/// When the first sample of a piece `len` samples long, come just now, was taken: in milliseconds since the epoch.
fn first_sample_ms(len: usize) -> f64 {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs_f64() * 1000.0;
    now - len as f64 * 1000.0 / f64::from(alcyo_audio::SAMPLE_RATE)
}

/// Where the ear's sentences lie in the listening they were heard in. A sentence's `start` counts the samples the ear
/// was given since it was made, across every listening (each one's end made up to a whole window) and from naught
/// again when another ear takes over midway; so where the ear stood when it began on this listening (and how far
/// into it) is kept, and a sentence put back on the listening's own samples, from its first: the kept file's.
#[derive(Debug, Default)]
struct SoundClock {
    stream: u64,
    began_ms: f64,
    /// Samples of the listening come so far.
    samples: usize,
    /// Where the ear's count stood, and how many of the listening's samples had come, when it began on them.
    ear_from: Option<(usize, usize)>,
    /// Ears put away so far, and the stretches of speech said (`speech`): kept across listenings.
    ears: u64,
    speeches: u64,
    /// The last sentence's listening, ear and stretch of speech.
    last: Option<(u64, u64, usize)>,
}

impl SoundClock {
    /// A piece of `stream`, its first sample taken at `began_ms`: a new listening starts the count afresh.
    fn listening(&mut self, stream: u64, began_ms: f64) {
        if stream != self.stream {
            *self = Self { stream, began_ms, ears: self.ears, speeches: self.speeches, last: self.last, ..Self::default() };
        }
    }

    /// The ear, its count at `given`, is about to be given the next piece: where it began on this listening, the
    /// first time.
    fn ear_at(&mut self, given: usize) {
        self.ear_from.get_or_insert((given, self.samples));
    }

    /// `len` samples of the listening have come.
    fn heard(&mut self, len: usize) {
        self.samples += len;
    }

    /// The ear was put away (another chosen): the next begins on the listening where it is then.
    fn ear_gone(&mut self) {
        self.ear_from = None;
        self.ears += 1;
    }

    /// Which stretch of speech a sentence of the ear's `utterance` is a slice of: the last one's while it is of the
    /// same utterance, listening and ear, else a new one. An ear's sentences come in order, each utterance's slices
    /// together, and those of a listening before the next's first sound; so this is what the ear cut from one
    /// listening, whenever its slices come.
    fn speech(&mut self, utterance: usize) -> u64 {
        let now = (self.stream, self.ears, utterance);
        if self.last != Some(now) {
            self.speeches += 1;
            self.last = Some(now);
        }
        self.speeches
    }

    /// When a sentence from `start` for `seconds` (on the ear's count) was said, in milliseconds since the epoch;
    /// none before the ear began on this listening.
    fn said(&self, start: f64, seconds: f64) -> Option<[u64; 2]> {
        let (given, at) = self.ear_from?;
        let rate = f64::from(alcyo_audio::SAMPLE_RATE);
        let into = start * rate - given as f64;
        if into < -1.0 {
            return None;
        }
        let from = self.began_ms + (at as f64 + into.max(0.0)) * 1000.0 / rate;
        Some([from.round() as u64, (from + seconds * 1000.0).round() as u64])
    }
}

/// The longest a recording played waits for the ear to hear it to its end ([`end_and_wait`]): far past what an ear
/// behind takes, so it only bounds a wait that something gone wrong would make endless.
const HEARD_TO_END_WAIT: Duration = Duration::from_secs(600);

/// Tell the ear `stream` ended, after the pieces already sent (one queue, in order), and wait, on this thread, for it
/// to have heard all of them and said their sentences. How many sentences the ear has said in all, once it says so:
/// None if the ear is gone (the end, and with it the sender, dropped unread), or after [`HEARD_TO_END_WAIT`].
fn end_and_wait(samples: &Sender<Input>, stream: u64) -> Option<usize> {
    let (told, heard) = channel();
    samples.send(Input::End { stream, heard: Some(told) }).ok()?;
    let said = heard.recv_timeout(HEARD_TO_END_WAIT).ok();
    if said.is_none() {
        eprintln!("the recording played was not heard to its end; going on");
    }
    said
}

/// Whether a scripted run waits for the board to draw: unless a recording heard to its end gave the ear nothing to
/// say (`said`, from [`end_and_wait`]) and no cases follow, when nothing was given to draw and the first line would
/// be waited for in vain. Not known (heard by no ear, or not to its end), it waits, as before.
fn board_has_work(said: Option<usize>, cases: bool) -> bool {
    cases || said != Some(0)
}

/// What a recording played with nothing to hear it says went wrong: no words of it, nor any path.
const NO_EAR_HEARD: &str = "the recording played was not heard: no speech recognizer could hear it (no voice pack installed, or none would start); install or check the voice packs, then play it again";

/// Whether a recording played was heard whole: read to its end (`read`), its end heard (`heard`, [`end_and_wait`]), and
/// none of its sound come while no ear could hear it (`unheard`). A silent recording, or one of no samples, heard by an
/// ear that says nothing, is whole.
fn played_whole(read: bool, heard: bool, unheard: bool) -> bool {
    read && heard && !unheard
}

/// Watch `stream`, a recording played, for sound of it that no ear could hear ([`heard_by_no_ear`]).
fn watch_heard(watched: &AtomicU64, stream: u64) {
    watched.store(stream, Ordering::SeqCst);
}

/// Sound of `stream` came with no ear to hear it: the watch is cleared if it is that listening's, and no other's.
fn heard_by_no_ear(watched: &AtomicU64, stream: u64) {
    let _ = watched.compare_exchange(stream, 0, Ordering::SeqCst, Ordering::SeqCst);
}

/// Once its end is heard: whether all of watched `stream`'s sound came to an ear. The watch ends with it.
fn heard_by_an_ear(watched: &AtomicU64, stream: u64) -> bool {
    watched.swap(0, Ordering::SeqCst) == stream
}

/// `stream` is heard to its end: whether that was the listening waited for, now no longer.
fn heard_to_end(tail: &AtomicU64, stream: u64) -> bool {
    tail.compare_exchange(stream, 0, Ordering::SeqCst, Ordering::SeqCst).is_ok()
}

fn listen(capture: impl FnOnce(&Sender<(u64, Vec<f32>)>) + Send + 'static, samples: Sender<Input>, stream: u64, keep: Option<PathBuf>, tail: Arc<AtomicU64>, failed: Sender<Event>, writing: Arc<AtomicUsize>) {
    // What is heard goes on to the ear, each piece with its meeting, and into the file too when one is kept; then the
    // end, in line after the last piece, once the file is finished.
    let (raw, heard) = channel::<(u64, Vec<f32>)>();
    // Counted from before the file is begun until it is finished, so nothing reads it half written.
    let keeping = keep.is_some();
    if keeping {
        writing.fetch_add(1, Ordering::SeqCst);
    }
    thread::spawn(move || {
        let file = keep.as_ref().and_then(|path| path.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let begun = Instant::now();
        // When the first sound came, less its own length: how long the microphone took to give any.
        let mut late_ms = None;
        let mut began_ms = None;
        let mut keeper = keep.and_then(|path| match alcyo_audio::keep::Keeper::create(&path) {
            Ok(k) => Some(k),
            Err(e) => {
                let _ = failed.send(Event::Failed(crate::ta!("the-meeting-s-audio-can", error = format!("{e:#}"))));
                None
            }
        });
        for (meeting, chunk) in heard {
            if late_ms.is_none() {
                let length = chunk.len() as f64 * 1000.0 / f64::from(alcyo_audio::SAMPLE_RATE);
                late_ms = Some((begun.elapsed().as_secs_f64() * 1000.0 - length).max(0.0));
            }
            // Taken at the same moment as `late_ms`, so the sentences and the kept file are on one clock.
            let began_ms = *began_ms.get_or_insert_with(|| first_sample_ms(chunk.len()));
            // Sound came, so there is something to hear to its end: said before the piece goes on (`Pipeline::tail`).
            tail.store(stream, Ordering::SeqCst);
            if let Some(k) = keeper.as_mut() {
                if let Err(e) = k.write(&chunk) {
                    let _ = failed.send(Event::Failed(crate::ta!("the-meeting-s-audio-stopped", error = format!("{e:#}"))));
                    keeper = None;
                }
            }
            let _ = samples.send(Input::Sound { stream, meeting, began_ms, chunk });
        }
        if let Some(k) = keeper {
            match k.finish() {
                Ok(seconds) => {
                    let _ = failed.send(Event::Kept { file, ms: seconds * 1000.0, late_ms: late_ms.unwrap_or(0.0) });
                }
                Err(e) => {
                    let _ = failed.send(Event::Failed(crate::ta!("the-meeting-s-audio-could", error = format!("{e:#}"))));
                }
            }
        }
        if keeping {
            writing.fetch_sub(1, Ordering::SeqCst);
        }
        let _ = samples.send(Input::End { stream, heard: None });
    });
    thread::spawn(move || {
        capture(&raw);
        drop(raw);
    });
}

/// Say a script's cases one by one, each `pause` apart, while `meeting` (its meeting, from [`Pipeline::meeting_heard`])
/// is shown: once another is, or this one shown again, the rest are not said, to it or to any other. Each line goes
/// with the board model's stamp read before that is checked, so even one sent as the meeting changes is the old
/// meeting's (it is shown elsewhere first, then opened: `Workbench::show`), and dropped by both window and model.
fn say_cases(turns: Vec<Utterance>, meeting: u64, heard_for: &AtomicU64, stamp: &AtomicU64, tx: &Sender<Event>, to_model: &Sender<Said>, mut pause: impl FnMut()) {
    for turn in turns {
        let stamp = stamp.load(Ordering::SeqCst);
        if heard_for.load(Ordering::SeqCst) != meeting {
            return;
        }
        let _ = tx.send(Event::Heard { meeting: stamp, speaker: turn.speaker.clone(), text: turn.text.clone(), asr_ms: None });
        let _ = to_model.send(Said { id: None, line: turn, ended: Instant::now(), asr_ms: None, meeting: stamp, renames: 0, span: None });
        pause();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A recording played goes on to its cases, the wait for the board and Done only once the ear has dealt with its
    /// end, after every piece before it, however far behind; and never waits on an ear that is gone.
    #[test]
    fn a_recording_played_waits_for_the_ear_to_hear_it_to_the_end() {
        let (samples, queue) = channel::<Input>();
        let heard = Arc::new(AtomicUsize::new(0));
        let counted = heard.clone();
        // An ear behind: each piece takes a while; its sentences are said before the end is answered.
        let ear = thread::spawn(move || {
            for input in queue {
                match input {
                    Input::Sound { .. } => {
                        thread::sleep(Duration::from_millis(20));
                        counted.fetch_add(1, Ordering::SeqCst);
                    }
                    Input::End { heard: told, .. } => {
                        if let Some(told) = told {
                            let _ = told.send(3);
                        }
                        return;
                    }
                    Input::Left { .. } => {}
                }
            }
        });
        for _ in 0..10 {
            samples.send(Input::Sound { stream: 1, meeting: 1, began_ms: 0.0, chunk: vec![0.0; 512] }).unwrap();
        }
        assert_eq!(end_and_wait(&samples, 1), Some(3), "with how many sentences the ear said");
        assert_eq!(heard.load(Ordering::SeqCst), 10, "every piece heard before the end is answered");
        ear.join().unwrap();
        // The ear gone: the end is not sent, or is dropped unread, and nothing waits.
        assert_eq!(end_and_wait(&samples, 2), None);
        let (samples, queue) = channel::<Input>();
        let dropped = thread::spawn(move || drop(queue.recv()));
        assert_eq!(end_and_wait(&samples, 3), None, "an end dropped unread says so at once");
        dropped.join().unwrap();
    }

    /// A recording played with no ear to hear it (no voice pack, or none would start) is not heard, though its end
    /// is told; one an ear heard and said nothing of is, as before. Said plainly, without its words or a path.
    #[test]
    fn a_recording_no_ear_heard_is_not_taken_for_heard() {
        // No voice pack, or none would start: the end comes with nothing said, and that is not a whole recording.
        assert!(!played_whole(true, true, true));
        // An ear that heard it all and said nothing (silence, or a file of no samples): whole, as before.
        assert!(played_whole(true, true, false));
        assert!(!played_whole(false, true, false), "a file that could not be read");
        assert!(!played_whole(true, false, false), "its end not heard");
        // Only the recording's own listening counts: the microphone opened meanwhile (another stream) with no ear for
        // it, before, between and after the recording's pieces, leaves it heard; its own piece with none does not.
        let watched = AtomicU64::new(0);
        heard_by_no_ear(&watched, 7);
        watch_heard(&watched, 8);
        heard_by_no_ear(&watched, 7);
        heard_by_no_ear(&watched, 9);
        assert!(heard_by_an_ear(&watched, 8), "the microphone's streams leave the recording's watch alone");
        assert!(!heard_by_an_ear(&watched, 8), "the watch ended with its end");
        watch_heard(&watched, 10);
        heard_by_no_ear(&watched, 9);
        heard_by_no_ear(&watched, 10);
        heard_by_no_ear(&watched, 11);
        assert!(!heard_by_an_ear(&watched, 10), "a piece of its own given to no ear");
        watch_heard(&watched, 12);
        assert!(heard_by_an_ear(&watched, 12), "a later recording starts afresh");
        // Said in plain words, with nothing of the recording's.
        assert!(NO_EAR_HEARD.contains("voice pack") && !NO_EAR_HEARD.contains('/'));
        // Nothing was given to the board: no wait for a first line that cannot come, as for silence.
        assert!(!board_has_work(Some(0), false));
    }

    /// A recording nobody spoke in, or one that could not be read, heard to its end with no sentence and no cases
    /// after it: nothing waits 240 s for a first line. Any sentence, any case, or an end not heard: it waits as before.
    #[test]
    fn a_run_that_gave_the_board_nothing_does_not_wait_for_it() {
        assert!(!board_has_work(Some(0), false));
        assert!(board_has_work(Some(1), false), "a sentence said, the last one included");
        assert!(board_has_work(Some(0), true), "cases follow");
        assert!(board_has_work(None, false), "not heard to its end: not known, so waited for");
        assert!(board_has_work(None, true), "cases only");
    }

    /// A script's cases go to its own meeting only: a page turned (the board model's stamp) carries on, another
    /// meeting shown stops them, and none reaches it.
    #[test]
    fn a_scripts_cases_stop_once_another_meeting_is_shown() {
        let line = |text: &str| Utterance { speaker: None, text: text.into(), pointing: vec![] };
        let turns = vec![line("one"), line("two"), line("three"), line("four")];
        let (heard_for, stamp) = (AtomicU64::new(1), AtomicU64::new(10));
        let (tx, events) = channel();
        let (to_model, said) = channel();
        let mut paused = 0;
        say_cases(turns, 1, &heard_for, &stamp, &tx, &to_model, || {
            paused += 1;
            match paused {
                // A page turned: the same meeting, a new stamp.
                1 => stamp.store(11, Ordering::SeqCst),
                // Another meeting shown, then opened, as Workbench::show does.
                2 => {
                    heard_for.fetch_add(1, Ordering::SeqCst);
                    stamp.store(12, Ordering::SeqCst);
                }
                _ => {}
            }
        });
        let heard: Vec<(u64, String)> = events.try_iter().filter_map(|e| match e { Event::Heard { meeting, text, .. } => Some((meeting, text)), _ => None }).collect();
        assert_eq!(heard, [(10, "one".to_string()), (11, "two".to_string())], "none after the meeting changed");
        let to_model: Vec<u64> = said.try_iter().map(|s| s.meeting).collect();
        assert_eq!(to_model, [10, 11]);
        // Shown again later, it is not the script's either: a meeting shown is a new one each time.
        let (tx, events) = channel();
        say_cases(vec![line("five")], 1, &heard_for, &stamp, &tx, &channel().0, || {});
        assert!(events.try_recv().is_err());
    }

    /// No ear, and so no speech permission prompt, until there is sound: then one, once. Failing, not again for
    /// each piece of that listening, but at the next listening or for another recognizer chosen.
    #[test]
    fn the_ear_is_made_for_sound_once_and_tried_again_later() {
        let apple = Speech { helper: Some(PathBuf::from("built in")), system: true, language: "zh-CN".into() };
        let models = Speech { system: false, ..apple.clone() };
        let mut wanted = EarWanted::new(apple.clone());
        // Opened, typed in, renamed: nothing asks for it. The first sound does.
        assert_eq!(wanted.for_sound(false), Some(apple.clone()));
        // It failed (refused): the rest of that listening does not ask again.
        assert_eq!(wanted.for_sound(false), None);
        assert_eq!(wanted.for_sound(false), None);
        // The listening ended: the next one tries again.
        wanted.ended(false);
        assert_eq!(wanted.for_sound(false), Some(apple.clone()));
        // Made this time: nothing more is asked for while it hears, nor after.
        assert_eq!(wanted.for_sound(true), None);
        wanted.ended(true);
        assert_eq!(wanted.for_sound(true), None);
        // Another recognizer chosen (a setting, a voice pack downloaded): made at the next sound.
        wanted.choose(models.clone());
        assert_eq!(wanted.for_sound(false), Some(models.clone()));
        // Let go as a meeting was left: made again at the next sound, for the latest choice, once.
        wanted.let_go();
        assert_eq!(wanted.for_sound(false), Some(models));
        assert_eq!(wanted.for_sound(true), None);
    }

    /// The ear is let go only once the meeting it heard was left and its listening heard to the end: not while paused
    /// and resumed in the same meeting, not while the listening left with it is still on the way (its last sentences
    /// to come), and not when the next meeting's sound came before the old listening's late end.
    #[test]
    fn the_ear_is_let_go_once_its_meeting_is_left_and_heard_to_the_end() {
        let mut hearing = Hearing::default();
        hearing.sound(1);
        assert!(!let_go(true, &hearing, 1, None), "listening");
        hearing.end(1);
        assert!(!let_go(true, &hearing, 1, None), "paused, the meeting not left");
        hearing.sound(2);
        assert!(!let_go(true, &hearing, 1, Some(2)), "left, its listening still on the way");
        assert!(hearing.end(2));
        assert!(let_go(true, &hearing, 1, Some(2)), "left and heard to the end");
        assert!(!let_go(false, &hearing, 1, Some(2)), "no ear to let go");
        // Left, then the next meeting's listening begins before the old one's end: the ear is the new meeting's.
        let mut hearing = Hearing::default();
        hearing.sound(3);
        assert!(hearing.sound(4), "the old listening is finished by the new one's sound");
        assert!(!hearing.end(3), "its late end cuts nothing");
        assert!(!let_go(true, &hearing, 2, Some(2)), "hearing the meeting shown");
        assert!(hearing.end(4));
        assert!(!let_go(true, &hearing, 2, Some(2)), "stopped in the meeting shown: kept for it");
    }

    #[test]
    fn listening_that_stops_tells_the_ear_after_its_last_piece() {
        let kept = std::env::temp_dir().join(format!("alcyo-listen-{}.opus", std::process::id()));
        for keep in [None, Some(kept.clone())] {
            let (samples, heard) = channel();
            let (failed, events) = channel();
            let capture = |samples: &Sender<(u64, Vec<f32>)>| {
                for i in 0..50_u8 {
                    let _ = samples.send((7, vec![f32::from(i) / 100.0; 480]));
                }
            };
            let writing = Arc::new(AtomicUsize::new(0));
            let tail = Arc::new(AtomicU64::new(0));
            listen(capture, samples, 3, keep.clone(), tail.clone(), failed, writing.clone());
            let mut pieces = 0;
            loop {
                match heard.recv_timeout(Duration::from_secs(10)).expect("the ear is told the stream ended") {
                    Input::Sound { stream, meeting, .. } => {
                        assert_eq!((stream, meeting), (3, 7), "each piece with its listening and the meeting it came in");
                        assert_eq!(tail.load(Ordering::SeqCst), 3, "sound is waited for once it comes, keeping {keep:?}");
                        pieces += 1;
                    }
                    Input::End { stream, heard: told } => {
                        assert!(told.is_none(), "listening waits for nobody");
                        assert_eq!(stream, 3);
                        assert_eq!(writing.load(Ordering::SeqCst), 0, "the file is finished before the end is told");
                        break;
                    }
                    Input::Left { .. } => panic!("listening never says a meeting was left"),
                }
            }
            assert_eq!(pieces, 50, "every piece reaches the ear before the end does, keeping {keep:?}");
            assert!(heard.recv_timeout(Duration::from_millis(200)).is_err(), "the end is told once");
            let events: Vec<Event> = events.try_iter().collect();
            assert!(!events.iter().any(|e| matches!(e, Event::Failed(_))), "nothing failed");
            // Kept: told how long the file really is, from its samples (50 pieces of 30 ms).
            let kept: Vec<(f64, f64)> = events.iter().filter_map(|e| match e { Event::Kept { ms, late_ms, .. } => Some((*ms, *late_ms)), _ => None }).collect();
            match &keep {
                Some(_) => assert!(matches!(kept.as_slice(), [(ms, late)] if (ms - 1500.0).abs() < 1.0 && *late >= 0.0), "{kept:?}"),
                None => assert!(kept.is_empty()),
            }
        }
        let _ = std::fs::remove_file(kept);
    }

    /// A sentence is put on its listening's own samples, from the first: however late the ear got to it (it loaded
    /// for 8 s while the sound waited), after a listening before it (its end made up to a whole window), or with
    /// another ear taking over midway. Seen: 0.52 to 4.93 s into the file kept as 9.83 to 14.24 s.
    #[test]
    fn a_sentence_is_said_where_it_lies_in_its_listening() {
        let rate = alcyo_audio::SAMPLE_RATE as usize;
        let mut clock = SoundClock::default();
        assert_eq!(clock.said(0.0, 1.0), None, "no ear on it yet");
        // The first listening: the ear made at its first piece, then 8 s of pieces queued behind its loading.
        clock.listening(1, 1_000_000.0);
        clock.ear_at(0);
        for _ in 0..400 {
            clock.heard(rate / 50);
            clock.listening(1, 1_000_000.0);
            clock.ear_at(123_456);
        }
        assert_eq!(clock.said(0.52, 4.408), Some([1_000_520, 1_004_928]), "where it is in the samples, not when it was heard");
        // The next listening: the ear's count goes on from the last, made up to a whole window at its end.
        let given = 8 * rate + 300;
        clock.listening(2, 2_000_000.0);
        clock.ear_at(given);
        clock.heard(rate);
        assert_eq!(clock.said((given + rate / 2) as f64 / rate as f64, 1.0), Some([2_000_500, 2_001_500]));
        assert_eq!(clock.said(1.0, 1.0), None, "the listening before's");
        // Another ear chosen two seconds in: it counts from naught there.
        clock.listening(3, 3_000_000.0);
        clock.ear_at(given + rate);
        clock.heard(2 * rate);
        clock.ear_gone();
        clock.ear_at(0);
        clock.heard(rate);
        assert_eq!(clock.said(0.5, 0.5), Some([3_002_500, 3_003_000]));
    }

    /// The end of the listening waited for is told once, and no other listening's end takes its place.
    #[test]
    fn the_listening_waited_for_is_let_go_by_its_own_end_only() {
        let tail = AtomicU64::new(0);
        assert!(!heard_to_end(&tail, 4), "nothing kept was waited for");
        tail.store(5, Ordering::SeqCst);
        assert!(!heard_to_end(&tail, 4), "another listening's end");
        assert!(heard_to_end(&tail, 5));
        assert!(!heard_to_end(&tail, 5), "told once");
    }

    /// No sound, as when the microphone could not be had: nothing to wait for.
    #[test]
    fn a_listening_that_heard_nothing_is_not_waited_for() {
        let kept = std::env::temp_dir().join(format!("alcyo-listen-none-{}.opus", std::process::id()));
        let (samples, heard) = channel();
        let (failed, _events) = channel();
        let tail = Arc::new(AtomicU64::new(0));
        let writing = Arc::new(AtomicUsize::new(0));
        listen(|_: &Sender<(u64, Vec<f32>)>| {}, samples, 8, Some(kept.clone()), tail.clone(), failed, writing.clone());
        assert!(matches!(heard.recv_timeout(Duration::from_secs(10)), Ok(Input::End { stream: 8, heard: None })));
        assert_eq!(tail.load(Ordering::SeqCst), 0);
        assert_eq!(writing.load(Ordering::SeqCst), 0, "its file finished before the end");
        let _ = std::fs::remove_file(kept);
    }

    /// What the ear holds ends where its listening does: the next listening's first sound finishes it, and is
    /// heard, not dropped. A listening's end that comes after the next listening began (a kept file finishing late)
    /// does not cut the new one; its own end does.
    #[test]
    fn what_the_ear_holds_ends_where_its_listening_does() {
        let mut hearing = Hearing::default();
        assert!(!hearing.sound(1), "the first sound: nothing held yet");
        assert!(!hearing.sound(1), "the same listening goes on");
        assert!(hearing.end(1), "its end finishes it");
        assert!(!hearing.sound(2), "the next listening, after the end: nothing held");
        assert!(hearing.sound(3), "a new listening before the old one's end came: the old one is finished first");
        assert!(!hearing.end(2), "the old end, late, does not cut the new listening");
        assert!(!hearing.sound(3));
        assert!(hearing.end(3));
    }


    /// The slices of one utterance are one stretch of speech, a slice coming after its listening stopped too; another
    /// utterance, listening or ear is another, though the ear's utterances count from naught again.
    #[test]
    fn a_stretch_of_speech_is_one_utterance_of_one_listening_and_ear() {
        let mut clock = SoundClock::default();
        clock.listening(1, 1_000.0);
        let first = clock.speech(0);
        assert_eq!(clock.speech(0), first, "the next speaker's slice");
        let next = clock.speech(1);
        assert_ne!(next, first, "the next utterance");
        assert_eq!(clock.speech(1), next, "its slice heard as listening stopped: the clock is still the listening's");
        clock.listening(2, 9_000.0);
        assert_ne!(clock.speech(1), next, "another listening, the same number");
        let on = clock.speech(1);
        clock.ear_gone();
        assert_ne!(clock.speech(1), on, "another ear");
    }

    #[test]
    fn clear_tail_resets_tail_on_drop() {
        let tail = Arc::new(AtomicU64::new(42));
        {
            let _guard = ClearTail(tail.clone());
            assert_eq!(tail.load(Ordering::SeqCst), 42);
        }
        assert_eq!(tail.load(Ordering::SeqCst), 0);
    }

}
