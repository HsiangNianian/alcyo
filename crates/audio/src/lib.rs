//! The audio chain: microphone or file -> 16 kHz mono -> Silero VAD -> split where the speaker changes ->
//! a recognizer and CAM++ -> a finished sentence. Any of the recognizers may be missing; SenseVoice, when
//! there, decides which language a sentence is in.
//! It knows nothing about boards; callers receive each sentence through a callback.

/// A meeting's audio kept as it is heard, and read back.
pub use alcyo_keep as keep;
pub mod background;
pub mod file;
pub mod play;
pub mod stretch;
use anyhow::{anyhow, Context, Result};
use sherpa_onnx::{OfflineRecognizer, OfflineRecognizerConfig, OfflineSenseVoiceModelConfig, OfflineTransducerModelConfig, SileroVadModelConfig, SpeakerEmbeddingExtractor, SpeakerEmbeddingExtractorConfig, VadModelConfig, VoiceActivityDetector, Wave};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use std::thread;
use std::time::{Duration, Instant};

pub mod system;
pub mod awake;
mod listen;
pub mod permission;
pub mod device_sound;
#[cfg(target_os = "ios")]
mod sck;
mod turns;
pub use turns::Latency;
mod drafts;
pub use drafts::{Draft, DraftWith, MODEL as DRAFT_MODEL};
pub use listen::{capture, computer_sounds, device_sound, microphones, watch_session, Input, Listen, NoMicrophone, SessionEvent, Sources, Warning};
#[cfg(target_os = "ios")]
pub use listen::record_session;

/// Where the speech models are: one folder or several, each laid out like `resources/voice`, searched in turn for
/// each model. The app looks in the voice packs it downloaded first, then in what came with it (the voice detector,
/// or every model in a checkout).
#[derive(Clone, Debug, PartialEq)]
pub struct Models(Vec<PathBuf>);

impl Models {
    pub fn new(dirs: Vec<PathBuf>) -> Self {
        Self(dirs)
    }

    /// The first folder that has `path` (a file or a folder in it), or else the first folder.
    pub fn dir_of(&self, path: &str) -> PathBuf {
        self.0.iter().find(|d| d.join(path).exists()).or(self.0.first()).cloned().unwrap_or_default()
    }

    /// `path` in the first folder that has it.
    pub fn file(&self, path: &str) -> PathBuf {
        self.dir_of(path).join(path)
    }

    /// The folder holding `path`, a model's main file, from the first folder that has that file: a model's folder
    /// with only an unfinished download in it does not count.
    pub fn folder_of(&self, path: &str) -> PathBuf {
        let file = self.file(path);
        file.parent().map(Path::to_path_buf).unwrap_or(file)
    }
}

/// `path` as sherpa-onnx is given it, when there is a model there to load: a file, not empty. A download in
/// progress waits as `<name>.part` and takes its name only once verified, so a file under its own name is whole.
/// sherpa-onnx is never handed a path to nothing: it would only log "Errors in config!" (TestFlight 0.36.0).
pub fn model_file(path: &Path) -> Option<String> {
    let whole = std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.len() > 0);
    whole.then(|| path.to_string_lossy().into_owned())
}

/// The speaker model under the models' folders.
pub const SPEAKER_MODEL: &str = "speaker/campplus_zh_en.onnx";

/// How often an ear without the speaker or diarization model looks again for it, so one downloaded while listening
/// is used from then on.
const LOOK_AGAIN: Duration = Duration::from_secs(5);

impl From<&Models> for Models {
    fn from(models: &Models) -> Self {
        models.clone()
    }
}

impl From<&Path> for Models {
    fn from(dir: &Path) -> Self {
        Self(vec![dir.to_path_buf()])
    }
}

impl From<&PathBuf> for Models {
    fn from(dir: &PathBuf) -> Self {
        Self(vec![dir.clone()])
    }
}

impl From<PathBuf> for Models {
    fn from(dir: PathBuf) -> Self {
        Self(vec![dir])
    }
}

pub const SAMPLE_RATE: i32 = alcyo_keep::SAMPLE_RATE;
/// What an ear says when there is nothing to recognize speech with.
pub const NO_RECOGNIZER: &str = "no speech recognizer: neither a speech model nor the system's recognizer is there";
const VAD_WINDOW: usize = 512;

/// Where the diarization model is given audio from, the ear having had `fed` samples and keeping those from
/// `kept_from`: after what it last heard (`heard_until`), and, in speech (`onset`, where it began), from its start if
/// the model has not heard that yet; otherwise from the last window.
fn turns_from(heard_until: Option<usize>, fed: usize, kept_from: usize, onset: Option<usize>) -> usize {
    let heard = heard_until.unwrap_or(0);
    let from = heard.max(fed - VAD_WINDOW).max(kept_from);
    match onset {
        Some(onset) => heard.max(onset).max(kept_from).min(from),
        None => from,
    }
}
/// Same pause as the desktop app: this long a silence ends a sentence.
const MIN_SILENCE: f32 = 0.45;
const MAX_SPEECH: f32 = 10.0;
/// Once a sentence is this long, in seconds, a short dip in loudness is enough to end it. People who
/// talk continuously rarely pause for `MIN_SILENCE`, and waiting for `MAX_SPEECH` leaves the board behind.
const SOFT_MAX: f32 = 4.0;
/// How many quiet windows of 32 ms make a dip. Right after `SOFT_MAX` it takes a breath, so the gaps
/// between words don't cut a clause in half; the longer the sentence runs, the shorter the dip needed.
const SOFT_PAUSE: usize = 10;
const SOFT_PAUSE_MIN: usize = 4;
/// A window is quiet below this share of the sentence's median loudness.
const QUIET_RATIO: f32 = 0.3;
/// Taken from before speech was detected, or the first word is lost: the detector only reports speech
/// after `min_speech_duration` and its own delay. SenseVoice also reads a first word better after some silence.
const PREROLL: usize = SAMPLE_RATE as usize;
/// The most audio kept for one unbroken stretch of speech. Soft cuts do not empty the detector's own
/// buffer, so past this it is flushed without resetting its clock.
const RETAIN: usize = SAMPLE_RATE as usize * 30;

/// Levels only the detector's copy: quiet speech can be recognizable yet below Silero's input range.
struct VadLevel {
    peak: f32,
    gain: f32,
}

impl Default for VadLevel {
    fn default() -> Self {
        Self { peak: 0.0, gain: 1.0 }
    }
}

impl VadLevel {
    fn apply(&mut self, samples: &mut [f32]) {
        self.peak = samples.iter().fold(self.peak * 0.95, |peak, x| peak.max(x.abs()));
        let target = if self.peak >= 0.08 { 1.0 } else { (0.2 / self.peak.max(0.025)).clamp(1.0, 8.0) };
        // Fast reduction, gradual increase: the quiet onset of normal speech must not be boosted 8x.
        let rise = if rms(samples) >= 0.0005 { 0.125 } else { 0.0 };
        self.gain = target.min(self.gain + rise);
        for sample in samples {
            *sample *= self.gain;
        }
    }
}

fn rms(samples: &[f32]) -> f32 {
    (samples.iter().map(|x| x * x).sum::<f32>() / samples.len().max(1) as f32).sqrt()
}

/// Below this a window of the sentence is quiet: a share of its median loudness. The quiet-room floor stays
/// below speech itself; an absolute floor cuts quiet words in half.
fn quiet_level(loudness: &[f32]) -> f32 {
    if loudness.is_empty() {
        return 0.0;
    }
    let mut sorted = loudness.to_vec();
    sorted.sort_by(f32::total_cmp);
    let median = sorted[loudness.len() / 2];
    (median * QUIET_RATIO).max(0.003_f32.min(median * 0.5))
}

/// What two readings agree on from the start, ending at the last whole word or character they share. A
/// draft built of it never takes back what it showed, unless a later reading disagrees with both.
fn agreed_start(before: &str, after: &str) -> String {
    let shared: String = before.chars().zip(after.chars()).take_while(|(a, b)| a == b).map(|(a, _)| a).collect();
    if shared.chars().count() == after.chars().count() {
        return shared;
    }
    // A Latin word cut in the middle is not shown until the readings agree on all of it.
    match shared.char_indices().rev().find(|(_, c)| !c.is_ascii_alphanumeric()) {
        Some((i, c)) if after.as_bytes().get(shared.len()).is_some_and(u8::is_ascii_alphanumeric) => shared[..i + c.len_utf8()].trim_end().to_string(),
        None if after.as_bytes().get(shared.len()).is_some_and(u8::is_ascii_alphanumeric) => String::new(),
        _ => shared.trim_end().to_string(),
    }
}

/// How many windows at the start are quiet, before speech begins, keeping one of them in front of it. Quiet
/// is 20 dB below the loud part, its 90th percentile: the audio kept from before speech was detected is
/// mostly silence, so a share of its median would be a share of the silence itself.
fn quiet_lead(loudness: &[f32]) -> usize {
    if loudness.is_empty() {
        return 0;
    }
    let mut sorted = loudness.to_vec();
    sorted.sort_by(f32::total_cmp);
    let loud = sorted[(sorted.len() - 1) * 9 / 10];
    let quiet = loud * ONSET_RATIO;
    loudness.iter().take_while(|&&r| r < quiet).count().saturating_sub(1)
}

/// Given each window's loudness, whether the sentence can end at the dip it finishes on, and how many
/// windows at the end belong to the next one.
fn soft_break(loudness: &[f32]) -> Option<usize> {
    let n = loudness.len();
    if n * VAD_WINDOW < (SOFT_MAX * SAMPLE_RATE as f32) as usize {
        return None;
    }
    let quiet = quiet_level(loudness);
    let run = loudness.iter().rev().take_while(|&&r| r < quiet).count();
    // One window less per second past SOFT_MAX.
    let over = (n * VAD_WINDOW) as f32 / SAMPLE_RATE as f32 - SOFT_MAX;
    let need = (SOFT_PAUSE as f32 - over).round().clamp(SOFT_PAUSE_MIN as f32, SOFT_PAUSE as f32) as usize;
    // After a cut only the tail is kept, so this does not fire again on the same dip.
    (run >= need).then_some(run / 2)
}

/// The latency the diarization model runs at; see [`Latency`]. `ALCYO_DIARIZATION` set to slow, medium,
/// fast, long or off chooses another without building again: `long` halves the model's work for 0.35 s
/// more on each line, for a slow machine.
const LATENCY: Latency = Latency::Slow;

/// The latency from `ALCYO_DIARIZATION`, or [`LATENCY`]; `None` when it is off.
fn chosen_latency() -> Option<Latency> {
    match std::env::var("ALCYO_DIARIZATION").ok().as_deref().map(str::trim) {
        Some("off") => None,
        Some("slow") => Some(Latency::Slow),
        Some("medium") => Some(Latency::Medium),
        Some("fast") => Some(Latency::Fast),
        Some("long") => Some(Latency::Long),
        Some(other) if !other.is_empty() => {
            eprintln!("ALCYO_DIARIZATION is slow, medium, fast, long or off, not {other}; using the default");
            Some(LATENCY)
        }
        _ => Some(LATENCY),
    }
}

/// How long the diarization model keeps hearing after speech, in samples. Pauses between sentences stay in
/// what it hears: left out, it judged turns worse (F1 0.889 to 0.877 on the speaker eval). Only a longer
/// silence, as in a break, is left out, and it needs at least its latency and a step to give out the frames
/// at the end of a sentence.
const TAIL: usize = SAMPLE_RATE as usize * 10;
/// A window this far below the loud part of the audio before speech, 20 dB, is silence the diarization
/// model need not hear.
const ONSET_RATIO: f32 = 0.1;
/// A piece of a sentence shorter than this, in samples, is too short to read on its own, a quarter second: it is read
/// with the piece next to it (turns::split), never left out.
const MIN_PIECE: usize = SAMPLE_RATE as usize / 4;

/// Shorter than this says too little about a voice, so "yeah" and "right" carry no voiceprint.
const METER_RANGE_DB: f32 = 60.0;
const MIN_VOICEPRINT: usize = SAMPLE_RATE as usize * 4 / 5;

/// How full a level meter should be for a peak sample, from 0 to 1. Hearing is logarithmic: on a linear
/// scale ordinary speech, whose peaks are often below a tenth, barely moves the bar.
pub fn loudness(peak: f32) -> f32 {
    (1.0 + 20.0 * peak.max(1e-5).log10() / METER_RANGE_DB).clamp(0.0, 1.0)
}

pub struct Sentence {
    pub text: String,
    /// At unit length, so a dot product is the cosine similarity. Missing if it was too short to tell.
    pub voiceprint: Option<Vec<f32>>,
    pub asr_ms: u128,
    /// When the sentence was detected as over.
    pub ended: Instant,
    /// Where in the input it began, in seconds.
    pub start: f64,
    pub seconds: f64,
    /// Which recognizer wrote the text.
    pub engine: Engine,
    /// The diarization model's speaker slot, which stays with one person while at most eight talk. It counts
    /// on past 7 after the ear was finished and heard again, as the model then starts over and a slot may
    /// be someone else. Missing without the model, or when it heard nobody.
    pub slot: Option<usize>,
    /// Other slots heard talking at the same time, whose words are lost under this one's: speech over
    /// speech cannot be taken apart, but who interrupted can be shown.
    pub also: Vec<usize>,
    /// The stretch of speech it came from, which its drafts share (see [`Draft`]).
    pub utterance: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Engine {
    SenseVoice,
    Parakeet,
    /// ReazonSpeech, for Japanese.
    Reazon,
    /// The recognizer built into the system, such as Apple's.
    System,
}

/// The language a meeting is held in, as chosen in Settings. English is heard whatever is chosen, as
/// meetings in Chinese or Japanese are full of it; the choice settles what everything else is heard as.
/// A word or two heard as English is not taken for English unless English was chosen or is being spoken
/// (see [`short_english`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Language {
    /// SenseVoice tells each sentence's language and passes it on.
    #[default]
    Auto,
    /// Kana and Hangul are Chinese misheard, and are heard again as Chinese.
    Chinese,
    /// Parakeet hears everything.
    English,
    /// ReazonSpeech hears everything that isn't English, kana or not.
    Japanese,
}

impl Language {
    /// From the setting, which is also the system recognizer's locale: "zh-CN", "en-US", "ja-JP" or "auto".
    pub fn from_setting(setting: &str) -> Self {
        match setting.split(['-', '_']).next() {
            Some("zh") => Self::Chinese,
            Some("en") => Self::English,
            Some("ja") => Self::Japanese,
            _ => Self::Auto,
        }
    }
}

/// Who reads a sentence again after its first reading.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Again {
    English,
    Japanese,
    Chinese,
}

/// Who reads a sentence again, from what the first reading made of it. `long` is whether it is long
/// enough for ReazonSpeech.
fn read_again(language: Language, engine: Engine, text: &str, long: bool) -> Option<Again> {
    match engine {
        Engine::SenseVoice | Engine::Reazon if is_english(text) => Some(Again::English),
        Engine::SenseVoice if is_korean(text) || (language == Language::Chinese && is_japanese(text)) => Some(Again::Chinese),
        Engine::SenseVoice if long && (language == Language::Japanese || (language == Language::Auto && is_japanese(text))) => Some(Again::Japanese),
        _ => None,
    }
}

/// Shorter than this, a sentence is too little to change the language on: SenseVoice takes the first word
/// or two of Japanese for English ("Uh", "Okay.", "I.") and Parakeet then loses it, which cost FLEURS ja most
/// of its errors (#401). Every such sentence there was under 0.95 s.
const SHORT: usize = SAMPLE_RATE as usize * 6 / 5;
/// How long after a short sentence the next may begin and still be read with it. On FLEURS ja the next
/// began within 1.7 s but twice.
const JOIN_GAP: usize = SAMPLE_RATE as usize * 5 / 2;
/// The silence put between a short sentence and the next when they are read together.
const JOIN_PAUSE: usize = SAMPLE_RATE as usize / 4;

/// The language of what was said lately, from sentences long enough to tell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spoken {
    Chinese,
    English,
    Japanese,
}

impl Spoken {
    /// The language of recognized text, when it shows one.
    pub fn of(text: &str) -> Option<Self> {
        if is_japanese(text) {
            Some(Self::Japanese)
        } else if is_english(text) {
            Some(Self::English)
        } else if is_chinese(text) {
            Some(Self::Chinese)
        } else {
            None
        }
    }
}

/// What becomes of a short sentence whose first reading was English.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Fragment {
    /// Parakeet reads it, as English is what is being spoken, or nothing says otherwise.
    English,
    /// ReazonSpeech reads it, as the meeting is in Japanese.
    Japanese,
    /// The first reading stands: SenseVoice hears Chinese with English in it well enough.
    AsRead,
    /// It is read again with the next sentence, should one follow soon, so more than a word decides.
    Wait,
}

/// Where a short sentence heard as English goes, from the language chosen, the language spoken `lately`
/// and whether it `may_wait` for the next sentence. A word or two never switches away from the language
/// around it, and is English on its own only when English was chosen, or is being spoken, or nothing is
/// known yet. Long sentences are not asked: real English in a Chinese or Japanese meeting goes to Parakeet.
fn short_english(language: Language, lately: Option<Spoken>, may_wait: bool) -> Fragment {
    match (language, lately) {
        (Language::English, _) | (Language::Auto, Some(Spoken::English)) => Fragment::English,
        _ if may_wait => Fragment::Wait,
        (Language::Japanese, _) | (Language::Auto, Some(Spoken::Japanese)) => Fragment::Japanese,
        (Language::Chinese, _) | (Language::Auto, Some(Spoken::Chinese)) => Fragment::AsRead,
        (Language::Auto, None) => Fragment::English,
    }
}

/// Whether a sentence beginning at `start` in `slot` is read together with the short one waiting, which
/// ended at `held_end` in `held_slot`: it follows soon enough, and is not someone else's.
fn joins(held_end: usize, held_slot: Option<usize>, start: usize, slot: Option<usize>) -> bool {
    start <= held_end + JOIN_GAP && (held_slot.is_none() || slot.is_none() || held_slot == slot)
}

/// Whether text heard again as Chinese still isn't, and is better left out.
fn still_not_chinese(language: Language, text: &str) -> bool {
    is_korean(text) || (language == Language::Chinese && is_japanese(text))
}

/// Shorter than this, ReazonSpeech makes up words, so SenseVoice's reading stands.
const MIN_JAPANESE: usize = SAMPLE_RATE as usize * 3 / 10;

/// Whether recognized text is Chinese: it has Han characters, and no kana or Hangul, and is not mostly
/// English.
pub fn is_chinese(text: &str) -> bool {
    text.chars().any(|c| matches!(c as u32, 0x4E00..=0x9FFF | 0x3400..=0x4DBF)) && !is_japanese(text) && !is_korean(text) && !is_english(text)
}

/// Whether recognized text is Japanese: it has kana. Japanese written only in kanji is too rare to matter,
/// and telling it from Chinese would take more than the text.
pub fn is_japanese(text: &str) -> bool {
    text.chars().any(|c| matches!(c as u32, 0x3040..=0x309F | 0x30A0..=0x30FF | 0x31F0..=0x31FF | 0xFF66..=0xFF9D))
}

/// A recognizer outside this crate, such as the system's own, that takes a sentence and gives its text.
pub trait Recognizer: Send {
    fn recognize(&mut self, samples: &[f32]) -> Result<String>;
}

/// Text this short might have been made up from noise, so its sound is checked for a voice.
const NOISE_WORDS: usize = 12;
/// Real sentences measured 0.2 or more voiced on the ASR corpus; keyboard clicks, coughs and hiss 0.
const MIN_VOICED: f32 = 0.05;

/// The share of 30 ms frames that are voiced: loud enough, and periodic at a pitch a voice can have.
/// Speech is full of them; clicks, breath and hum are not.
pub fn voiced_share(samples: &[f32]) -> f32 {
    const FRAME: usize = 480;
    const LAGS: std::ops::RangeInclusive<usize> = 40..=200; // 400 Hz down to 80 Hz
    let frames: Vec<&[f32]> = samples.chunks_exact(FRAME).collect();
    if frames.is_empty() {
        return 0.0;
    }
    let loudest = frames.iter().map(|f| rms(f)).fold(0.0_f32, f32::max);
    let voiced = frames
        .iter()
        .filter(|f| {
            let energy: f32 = f.iter().map(|x| x * x).sum();
            if energy <= 0.0 || rms(f) < loudest * 0.1 {
                return false;
            }
            LAGS.clone().any(|lag| {
                let (a, b) = (&f[..FRAME - lag], &f[lag..]);
                let num: f32 = a.iter().zip(b).map(|(x, y)| x * y).sum();
                let den = (a.iter().map(|x| x * x).sum::<f32>() * b.iter().map(|x| x * x).sum::<f32>()).sqrt();
                den > 0.0 && num / den > 0.6
            })
        })
        .count();
    voiced as f32 / frames.len() as f32
}

/// Whether recognized text is Korean: it has Hangul. Nobody here speaks Korean, so SenseVoice heard
/// a short Chinese word that way, as with 哦 written 어.
pub fn is_korean(text: &str) -> bool {
    text.chars().any(|c| matches!(c as u32, 0x1100..=0x11FF | 0x3130..=0x318F | 0xAC00..=0xD7AF))
}

/// Whether recognized text is English rather than another language: letters, and no Chinese, Japanese
/// or Korean. Chinese with English terms stays with SenseVoice, which handles that mix.
pub fn is_english(text: &str) -> bool {
    let cjk = text.chars().any(|c| matches!(c as u32, 0x3040..=0x30FF | 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xAC00..=0xD7AF | 0xF900..=0xFAFF));
    let letters = text.chars().filter(char::is_ascii_alphabetic).count();
    !cjk && letters >= 2
}

pub trait Heard: FnMut(Sentence) {}
impl<F: FnMut(Sentence)> Heard for F {}

fn recognize(asr: &OfflineRecognizer, samples: &[f32]) -> String {
    let stream = asr.create_stream();
    stream.accept_waveform(SAMPLE_RATE, samples);
    asr.decode(&stream);
    stream.get_result().map(|r| r.text.trim().to_string()).unwrap_or_default()
}

/// Parakeet Unified EN, from `dir`, if its files are there.
pub fn load_parakeet(dir: &Path) -> Option<OfflineRecognizer> {
    let file = |name: &str| model_file(&dir.join(name));
    let mut config = OfflineRecognizerConfig::default();
    config.model_config.transducer = OfflineTransducerModelConfig { encoder: file("encoder.int8.onnx"), decoder: file("decoder.int8.onnx"), joiner: file("joiner.int8.onnx") };
    config.model_config.tokens = file("tokens.txt");
    config.model_config.model_type = Some("nemo_transducer".into());
    config.model_config.num_threads = 2;
    let t = &config.model_config.transducer;
    if t.encoder.is_none() || t.decoder.is_none() || t.joiner.is_none() || config.model_config.tokens.is_none() {
        return None;
    }
    let recognizer = OfflineRecognizer::create(&config);
    if recognizer.is_none() {
        eprintln!("Parakeet did not load, so SenseVoice recognizes English too");
    }
    recognizer
}

/// ReazonSpeech k2 v2, for Japanese, from `dir`, if its files are there.
pub fn load_reazon(dir: &Path) -> Option<OfflineRecognizer> {
    let file = |name: &str| model_file(&dir.join(name));
    let mut config = OfflineRecognizerConfig::default();
    config.model_config.transducer = OfflineTransducerModelConfig { encoder: file("encoder-epoch-99-avg-1.int8.onnx"), decoder: file("decoder-epoch-99-avg-1.int8.onnx"), joiner: file("joiner-epoch-99-avg-1.int8.onnx") };
    config.model_config.tokens = file("tokens.txt");
    config.model_config.num_threads = 2;
    let t = &config.model_config.transducer;
    if t.encoder.is_none() || t.decoder.is_none() || t.joiner.is_none() || config.model_config.tokens.is_none() {
        return None;
    }
    let recognizer = OfflineRecognizer::create(&config);
    if recognizer.is_none() {
        eprintln!("ReazonSpeech did not load, so Japanese is left to the other recognizers");
    }
    recognizer
}

/// SenseVoice, from `dir`, if its files are there.
fn load_sense_voice_if_there(dir: &Path) -> Option<OfflineRecognizer> {
    if model_file(&dir.join("model.int8.onnx")).is_none() || model_file(&dir.join("tokens.txt")).is_none() {
        return None;
    }
    let recognizer = load_sense_voice(dir);
    if let Err(e) = &recognizer {
        eprintln!("{e:#}");
    }
    recognizer.ok()
}

/// SenseVoice, from `dir`, telling the language by itself.
pub fn load_sense_voice(dir: &Path) -> Result<OfflineRecognizer> {
    load_sense_voice_for(dir, "auto")
}

/// SenseVoice, from `dir`, hearing one language: "zh", "en", "ja", or "auto" to tell.
pub fn load_sense_voice_for(dir: &Path, language: &str) -> Result<OfflineRecognizer> {
    for name in ["model.int8.onnx", "tokens.txt"] {
        if model_file(&dir.join(name)).is_none() {
            return Err(anyhow!("SenseVoice is not downloaded: {} is missing", dir.join(name).display()));
        }
    }
    let mut config = OfflineRecognizerConfig::default();
    config.model_config.sense_voice = OfflineSenseVoiceModelConfig { model: Some(dir.join("model.int8.onnx").to_string_lossy().to_string()), language: Some(language.into()), use_itn: true };
    config.model_config.tokens = Some(dir.join("tokens.txt").to_string_lossy().to_string());
    config.model_config.num_threads = 2;
    OfflineRecognizer::create(&config).context("loading SenseVoice")
}

/// Recognize a whole recording with one engine, for comparing them on the same audio.
pub fn transcribe(asr: &OfflineRecognizer, samples: &[f32]) -> String {
    recognize(asr, samples)
}

/// The recognizers an ear has. Each may be missing, but not all of them.
pub struct Recognizers {
    /// Takes every sentence when given, as the person chose it over the models.
    pub system: Option<Box<dyn Recognizer>>,
    /// Hears every language and says which one it was, so it routes the others.
    pub sense_voice: Option<OfflineRecognizer>,
    /// Recognizes English again, as it does English better.
    pub english: Option<OfflineRecognizer>,
    /// Recognizes Japanese again, as it does Japanese better.
    pub japanese: Option<OfflineRecognizer>,
    /// Where SenseVoice came from, so it can be loaded again told to hear Chinese.
    pub sense_voice_dir: Option<PathBuf>,
    /// SenseVoice for Chinese only, loaded the first time a sentence comes out as Korean.
    pub chinese: Option<OfflineRecognizer>,
    /// The language chosen, which settles who hears what.
    pub language: Language,
}

impl Recognizers {
    /// Whatever models are in `models`: `sense-voice/`, `parakeet-en/` and `reazon-ja/`, each from the first folder
    /// that has it.
    pub fn load(models: impl Into<Models>) -> Self {
        let models = models.into();
        let dir = models.folder_of("sense-voice/model.int8.onnx");
        let sense_voice = load_sense_voice_if_there(&dir);
        let sense_voice_dir = sense_voice.is_some().then_some(dir);
        let english = load_parakeet(&models.folder_of("parakeet-en/encoder.int8.onnx"));
        let japanese = load_reazon(&models.folder_of("reazon-ja/encoder-epoch-99-avg-1.int8.onnx"));
        Self { system: None, sense_voice, english, japanese, sense_voice_dir, chinese: None, language: Language::Auto }
    }

    /// The same recognizers, hearing `language`.
    pub fn hearing(self, language: Language) -> Self {
        Self { language, ..self }
    }

    /// Only the system's recognizer, for when it was chosen and nothing else needs loading.
    pub fn system(recognizer: Box<dyn Recognizer>) -> Self {
        Self { system: Some(recognizer), sense_voice: None, english: None, japanese: None, sense_voice_dir: None, chinese: None, language: Language::Auto }
    }

    /// The models there, by name, for saying what hears.
    pub fn names(&self) -> Vec<&'static str> {
        [(self.sense_voice.is_some(), "SenseVoice"), (self.english.is_some(), "Parakeet"), (self.japanese.is_some(), "ReazonSpeech")].into_iter().filter_map(|(there, name)| there.then_some(name)).collect()
    }

    pub fn is_empty(&self) -> bool {
        self.system.is_none() && self.sense_voice.is_none() && self.english.is_none() && self.japanese.is_none()
    }

    /// The text of a sentence and what wrote it, empty if nothing was understood. `lately` is the language
    /// spoken lately; nothing, when a short sentence heard as English `may_wait` to be read with the next.
    fn hear(&mut self, samples: &[f32], lately: Option<Spoken>, may_wait: bool) -> Option<(String, Engine)> {
        if let Some(system) = self.system.as_mut() {
            return Some(match system.recognize(samples) {
                Ok(text) => (text, Engine::System),
                Err(e) => {
                    eprintln!("the system recognizer failed: {e:#}");
                    (String::new(), Engine::System)
                }
            });
        }
        if self.language == Language::English {
            if let Some(english) = &self.english {
                return Some((recognize(english, samples), Engine::Parakeet));
            }
        }
        let (text, engine) = match (&self.sense_voice, &self.japanese, &self.english) {
            (Some(asr), _, _) => (recognize(asr, samples), Engine::SenseVoice),
            (None, Some(japanese), _) if samples.len() >= MIN_JAPANESE => (recognize(japanese, samples), Engine::Reazon),
            (None, Some(_), None) => return Some((String::new(), Engine::Reazon)),
            (None, _, Some(english)) => (recognize(english, samples), Engine::Parakeet),
            (None, _, None) => return Some((String::new(), Engine::SenseVoice)),
        };
        // What the first reading says about the language decides who reads it again.
        let long = samples.len() >= MIN_JAPANESE;
        let mut again = read_again(self.language, engine, &text, long);
        if again == Some(Again::English) && samples.len() < SHORT {
            again = match short_english(self.language, lately, may_wait) {
                Fragment::Wait => return None,
                Fragment::English => Some(Again::English),
                Fragment::Japanese if long && engine != Engine::Reazon => Some(Again::Japanese),
                Fragment::Japanese | Fragment::AsRead => None,
            };
        }
        let better = match again {
            Some(Again::Chinese) => return Some((self.as_chinese(samples), Engine::SenseVoice)),
            Some(Again::English) => self.english.as_ref().map(|e| (e, Engine::Parakeet)),
            Some(Again::Japanese) => self.japanese.as_ref().map(|j| (j, Engine::Reazon)),
            None => None,
        };
        if let Some((asr, better)) = better {
            let text = recognize(asr, samples);
            if !text.is_empty() {
                return Some((text, better));
            }
        }
        Some((text, engine))
    }
}

impl Recognizers {
    /// Whether a draft can be read: by SenseVoice, or by the one recognizer a package for one language has.
    fn can_draft(&self) -> bool {
        self.sense_voice.is_some() || self.japanese.is_some() || self.english.is_some()
    }

    /// The speech so far read once, for a draft: by SenseVoice when it is there, as it is fast and hears
    /// every language, otherwise by the recognizer there is.
    fn draft(&self, samples: &[f32]) -> String {
        match (&self.sense_voice, &self.japanese, &self.english) {
            (Some(asr), _, _) => recognize(asr, samples),
            // ReazonSpeech fails on audio this short rather than reading nothing.
            (None, Some(_), _) if samples.len() < MIN_JAPANESE => String::new(),
            (None, Some(asr), _) | (None, None, Some(asr)) => recognize(asr, samples),
            _ => String::new(),
        }
    }

    /// A sentence SenseVoice heard as Korean, or as Japanese when Chinese was chosen, is Chinese it
    /// misheard: read it again as Chinese. Should that fail as well, nothing is written rather than the
    /// wrong language.
    fn as_chinese(&mut self, samples: &[f32]) -> String {
        if self.chinese.is_none() {
            self.chinese = self.sense_voice_dir.as_ref().and_then(|dir| load_sense_voice_for(dir, "zh").map_err(|e| eprintln!("{e:#}")).ok());
        }
        let again = self.chinese.as_ref().map(|zh| recognize(zh, samples)).unwrap_or_default();
        if still_not_chinese(self.language, &again) { String::new() } else { again }
    }
}

/// How an ear drafts.
enum Drafter {
    Reread,
    Stream(drafts::Stream),
    /// The stream for Chinese, reading again otherwise.
    ByLanguage(drafts::Stream),
}

pub struct Ear {
    vad: VoiceActivityDetector,
    asr: Recognizers,
    speaker: Option<SpeakerEmbeddingExtractor>,
    pending: Vec<f32>,
    /// The sentence being said, from the moment speech was detected and with some audio before it.
    speech: Vec<f32>,
    /// The loudness of each window of `speech`.
    loudness: Vec<f32>,
    /// Everything before this sample, counted like `fed`, was already heard.
    sent_until: usize,
    recent: Vec<f32>,
    in_speech: bool,
    speech_start: usize,
    fed: usize,
    /// Where in the input the speech detector's own count of samples began: it starts again from 0 when the
    /// detector is reset at the end of a stream (see [`Ear::finish`]).
    vad_base: usize,
    level: VadLevel,
    /// The original samples: recognition must not hear the detector's gain.
    audio: VecDeque<f32>,
    /// Who is talking, when the diarization model is there.
    turns: Option<turns::Turns>,
    /// The diarization model to load, with the folder it is in, once the first audio comes: loading waits
    /// until then so that choosing another latency first never loads two.
    turns_wanted: Option<(PathBuf, Latency)>,
    /// When speech last ended, counted like `fed`: the diarization model hears on for `TAIL` after it.
    quiet_since: usize,
    /// Wait for the diarization model at every step, rather than take what it has given so far.
    wait_for_turns: bool,
    /// How drafts are made while speech goes on, and who is told of them.
    drafter: Option<Drafter>,
    on_draft: Option<Box<dyn FnMut(Draft) + Send>>,
    /// The stretch of speech being heard now, counting from 0: a sentence ends it.
    utterance: usize,
    /// Where it began to be loud, counted like `fed`.
    onset: usize,
    /// The last draft given and how much speech it read, so the next is given only when it says more.
    last_draft: (usize, usize, String),
    /// Time spent drafting, to see what it costs.
    drafting: Duration,
    /// Whether the last sentence heard was Chinese, which in automatic mode settles how the next is drafted;
    /// before any, it is read again, which drafts every language.
    last_chinese: bool,
    /// The stretch being drafted and whether it is drafted by the stream.
    draft_streams: (usize, bool),
    /// The last reading of the speech so far, when drafts are read again: only what two readings in a row
    /// agree on is shown, as a recognizer reading a sentence whole often changes its start once it hears
    /// more.
    last_reading: (usize, String),
    /// Sentences waiting for `turns` to know who said them, with where they start.
    waiting: VecDeque<(Vec<f32>, usize, usize)>,
    /// The language spoken lately, from the last sentence long enough to tell.
    lately: Option<Spoken>,
    /// A short sentence heard as English, waiting to be read with the next (see [`short_english`]).
    held: Option<Held>,
    /// Where the models are, to look again for the speaker and diarization models while they are missing.
    models: Models,
    /// When the missing speaker model was last looked for; None once it is loaded.
    speaker_looked: Option<Instant>,
    /// The diarization wanted and missing, and when it was last looked for.
    turns_missing: Option<(Latency, Instant)>,
}

/// A sentence waiting to be read, with where it starts, its speaker slots and its stretch of speech.
struct Held {
    samples: Vec<f32>,
    start: usize,
    slot: Option<usize>,
    also: Vec<usize>,
    utterance: usize,
}

/// The speaker model, when it is there; said in the log when it is not, without asking sherpa-onnx for a file that is
/// not there.
fn load_speaker(models: &Models) -> Option<SpeakerEmbeddingExtractor> {
    if model_file(&models.file(SPEAKER_MODEL)).is_none() {
        eprintln!("the speaker model is not downloaded, so speakers will not be told apart until it is");
        return None;
    }
    let speaker = load_speaker_quietly(models);
    if speaker.is_none() {
        eprintln!("the speaker model did not load, so speakers will not be told apart");
    }
    speaker
}

fn load_speaker_quietly(models: &Models) -> Option<SpeakerEmbeddingExtractor> {
    let model = model_file(&models.file(SPEAKER_MODEL))?;
    SpeakerEmbeddingExtractor::create(&SpeakerEmbeddingExtractorConfig { model: Some(model), num_threads: 1, ..Default::default() })
}

impl Ear {
    /// `models` holds `silero_vad.onnx`, `speaker/` and the recognizers' folders (see [`Recognizers::load`]).
    /// Without the speaker model, speech is still heard, but speakers are not told apart.
    pub fn load(models: impl Into<Models>) -> Result<Self> {
        let models = models.into();
        Self::with(&models, Recognizers::load(models.clone()))
    }

    /// An ear with the recognizers given, and the detector and speaker model from `models`.
    pub fn with(models: impl Into<Models>, asr: Recognizers) -> Result<Self> {
        if asr.is_empty() {
            return Err(anyhow!(NO_RECOGNIZER));
        }
        let models: Models = models.into();
        let vad_path = models.file("silero_vad.onnx");
        let Some(vad_model) = model_file(&vad_path) else {
            return Err(anyhow!("the speech detector is not downloaded ({} is missing)", vad_path.display()));
        };
        let vad_config = VadModelConfig {
            silero_vad: SileroVadModelConfig {
                model: Some(vad_model),
                threshold: 0.5,
                min_silence_duration: MIN_SILENCE,
                min_speech_duration: 0.25,
                window_size: VAD_WINDOW as i32,
                max_speech_duration: MAX_SPEECH,
            },
            sample_rate: SAMPLE_RATE,
            num_threads: 1,
            ..Default::default()
        };
        let vad = VoiceActivityDetector::create(&vad_config, 60.0).context("loading the speech detector")?;
        let speaker = load_speaker(&models);
        let turns_wanted = chosen_latency().map(|latency| (models.dir_of(turns::MODEL), latency));
        Ok(Self {
            vad,
            asr,
            speaker,
            pending: vec![],
            speech: vec![],
            loudness: vec![],
            sent_until: 0,
            recent: vec![],
            in_speech: false,
            speech_start: 0,
            fed: 0,
            vad_base: 0,
            level: VadLevel::default(),
            audio: VecDeque::new(),
            turns: None,
            turns_wanted,
            quiet_since: 0,
            drafter: None,
            on_draft: None,
            utterance: 0,
            onset: 0,
            last_draft: (usize::MAX, 0, String::new()),
            drafting: Duration::ZERO,
            last_reading: (usize::MAX, String::new()),
            last_chinese: false,
            draft_streams: (usize::MAX, false),
            wait_for_turns: false,
            waiting: VecDeque::new(),
            lately: None,
            held: None,
            speaker_looked: None,
            turns_missing: None,
            models,
        })
        .map(|mut ear| {
            if ear.speaker.is_none() {
                ear.speaker_looked = Some(Instant::now());
            }
            ear
        })
    }

    /// Tell speakers apart at this latency instead, or not split sentences at all with `None`.
    pub fn turns(mut self, models: impl Into<Models>, latency: Option<Latency>) -> Self {
        let models: Models = models.into();
        self.turns = None;
        self.turns_wanted = latency.map(|l| (models.dir_of(turns::MODEL), l));
        self
    }

    /// Draft what is being said while it is said, `with` the way given, and tell `on_draft` of each draft
    /// that says more than the last. Without a recognizer able to draft, nothing is drafted.
    pub fn drafts(mut self, with: DraftWith, on_draft: Box<dyn FnMut(Draft) + Send>) -> Self {
        self.drafter = match with {
            DraftWith::Reread => self.asr.can_draft().then_some(Drafter::Reread),
            DraftWith::Stream(dir) => drafts::Stream::load(&dir).map(Drafter::Stream).or_else(|| {
                eprintln!("the streaming model in {} did not load, so nothing is drafted", dir.display());
                None
            }),
            // A package without the streaming model, such as one for English or Japanese only, reads again.
            DraftWith::ByLanguage(dir) => match drafts::Stream::load(&dir) {
                Some(stream) if self.asr.can_draft() => Some(Drafter::ByLanguage(stream)),
                _ => self.asr.can_draft().then_some(Drafter::Reread),
            },
        };
        // The system's recognizer drafts on its own, once it can (#291).
        if self.asr.system.is_some() {
            self.drafter = None;
        }
        self.on_draft = Some(on_draft);
        self
    }

    /// How many samples it has been given in all, the count a sentence's `start` is in: from when it was made, on
    /// across every stream it has heard (each one's end made up to a whole window).
    pub fn samples_given(&self) -> usize {
        self.fed + self.pending.len()
    }

    /// The time spent drafting so far, in seconds.
    pub fn drafting_seconds(&self) -> f64 {
        self.drafting.as_secs_f64()
    }

    /// Wait for the diarization model at every step, which runs on its own thread, as a recording heard
    /// faster than real time needs: lines then come out when they would live, on a machine fast enough,
    /// and the results do not depend on how busy this one is. Without it, input given faster than real
    /// time piles up for the model and soon counts as a machine too slow for it.
    pub fn wait_for_turns(mut self) -> Self {
        self.wait_for_turns = true;
        self
    }

    /// Whether speakers are told apart: the speaker model is loaded.
    pub fn tells_speakers_apart(&self) -> bool {
        self.speaker.is_some()
    }

    /// The speaker and diarization models, when missing, looked for again now and then: downloaded while listening,
    /// they are used from then on, without starting again.
    fn look_for_models(&mut self) {
        if self.speaker_looked.is_some_and(|at| at.elapsed() >= LOOK_AGAIN) {
            self.speaker = load_speaker_quietly(&self.models);
            self.speaker_looked = if self.speaker.is_some() {
                eprintln!("the speaker model is here now: speakers are told apart from now on");
                None
            } else {
                Some(Instant::now())
            };
        }
        if let Some((latency, at)) = self.turns_missing {
            if at.elapsed() >= LOOK_AGAIN {
                let dir = self.models.dir_of(turns::MODEL);
                self.turns = model_file(&dir.join(turns::MODEL)).and_then(|_| turns::Turns::load(&dir, latency));
                self.turns_missing = if self.turns.is_some() {
                    eprintln!("the diarization model is here now: sentences are split between speakers from now on");
                    None
                } else {
                    Some((latency, Instant::now()))
                };
            }
        }
    }

    pub fn feed(&mut self, samples: &[f32], heard: &mut impl Heard) {
        if let Some((models, latency)) = self.turns_wanted.take() {
            if model_file(&models.join(turns::MODEL)).is_none() {
                eprintln!("the diarization model is not downloaded, so a sentence is not split between speakers until it is");
                self.turns_missing = Some((latency, Instant::now()));
            } else {
                self.turns = turns::Turns::load(&models, latency);
                if self.turns.is_none() {
                    eprintln!("the diarization model did not load, so a sentence is not split between speakers");
                }
            }
        }
        self.look_for_models();
        self.pending.extend_from_slice(samples);
        while self.pending.len() >= VAD_WINDOW {
            let chunk: Vec<f32> = self.pending.drain(..VAD_WINDOW).collect();
            self.fed += VAD_WINDOW;
            self.audio.extend(&chunk);
            let was_speaking = self.in_speech;
            let mut leveled = chunk.clone();
            self.level.apply(&mut leveled);
            self.vad.accept_waveform(&leveled);

            if self.in_speech {
                self.speech.extend_from_slice(&chunk);
                self.loudness.push(rms(&chunk));
                if let Some(back) = soft_break(&self.loudness) {
                    self.soft_cut(back, heard);
                }
            } else {
                self.recent.extend_from_slice(&chunk);
                let extra = self.recent.len().saturating_sub(PREROLL);
                self.recent.drain(..extra);
            }
            if self.vad.detected() && !self.in_speech {
                self.in_speech = true;
                self.speech = std::mem::take(&mut self.recent);
                self.speech_start = self.fed - self.speech.len();
                self.loudness = self.speech.chunks(VAD_WINDOW).map(rms).collect();
                self.onset = self.speech_start + quiet_lead(&self.loudness) * VAD_WINDOW;
            }
            if self.in_speech {
                self.draft();
            }
            if self.in_speech && self.fed - self.speech_start >= RETAIN - PREROLL {
                self.vad.flush();
            }
            self.drain(heard);
            if was_speaking && !self.in_speech {
                self.quiet_since = self.fed;
            }
            self.feed_turns();
            self.release(false, heard);
            self.release_held(false, heard);
            let keep_from = if self.in_speech { self.sent_until } else { self.fed.saturating_sub(PREROLL) };
            let discard = keep_from.saturating_sub(self.fed - self.audio.len()).min(self.audio.len());
            self.audio.drain(..discard);
            let oldest = self.waiting.front().map_or(keep_from, |w| w.1.min(keep_from));
            if let Some(turns) = self.turns.as_mut() {
                turns.forget_before(oldest);
            }
        }
    }

    /// End a sentence at a dip. What was sent stays recorded in `sent_until`, so the detector's own
    /// segment, which still holds it, is not heard twice.
    fn soft_cut(&mut self, back: usize, heard: &mut impl Heard) {
        let keep = (back * VAD_WINDOW).min(self.speech.len());
        let head: Vec<f32> = self.speech.drain(..self.speech.len() - keep).collect();
        let windows = self.loudness.len();
        self.loudness.drain(..windows - back.min(windows));
        self.sent_until = self.fed - keep;
        self.hear(&head, self.sent_until - head.len(), heard);
        self.onset = self.sent_until;
    }

    /// Give the diarization model what it should hear of the input so far: speech, from the first window
    /// loud enough to belong to it, and up to `TAIL` of quiet after it. A longer silence, as in a break, is
    /// left out, as the model costs about half of real time, so a meeting can be left listening.
    fn feed_turns(&mut self) {
        let Some(turns) = self.turns.as_mut() else { return };
        if !self.in_speech && self.fed >= self.quiet_since + TAIL {
            return;
        }
        let kept_from = self.fed - self.audio.len();
        // The audio before the detector heard speech, from its first loud window.
        let onset = self.in_speech.then(|| self.speech_start + quiet_lead(&self.loudness) * VAD_WINDOW);
        let from = turns_from(turns.heard_until(), self.fed, kept_from, onset);
        if from >= self.fed {
            return;
        }
        let samples: Vec<f32> = self.audio.iter().skip(from - kept_from).copied().collect();
        turns.accept(from, &samples);
    }

    /// Draft the speech heard so far, when a draft is wanted and there is more to say.
    fn draft(&mut self) {
        if self.on_draft.is_none() || self.drafter.is_none() {
            return;
        }
        let kept_from = self.fed - self.speech.len();
        let from = self.onset.saturating_sub(kept_from).min(self.speech.len());
        let spoken = self.speech.len() - from;
        let (utterance, read, _) = self.last_draft;
        // How this stretch is drafted is settled when it begins, so a draft never changes hands midway.
        if self.draft_streams.0 != self.utterance {
            let chinese = match self.asr.language {
                Language::Chinese => true,
                Language::English | Language::Japanese => false,
                Language::Auto => self.last_chinese,
            };
            self.draft_streams = (self.utterance, chinese);
        }
        let began = Instant::now();
        let text = match self.drafter.as_mut() {
            Some(Drafter::Stream(stream)) => stream.hear(self.utterance, &self.speech[from..]),
            Some(Drafter::ByLanguage(stream)) if self.draft_streams.1 => stream.hear(self.utterance, &self.speech[from..]),
            Some(Drafter::Reread | Drafter::ByLanguage(_)) => {
                // Reading again costs as much as all the speech so far, so the longer it runs, the more must
                // come before the next read: a quarter more, and never less than a step.
                // The first read waits for a step of speech too: a recognizer reading a few windows reads
                // nothing, and ReazonSpeech fails outright on them.
                if spoken < drafts::REREAD_STEP || (utterance == self.utterance && spoken < read + drafts::REREAD_STEP.max(read / 4)) {
                    return;
                }
                let reading = self.asr.draft(&self.speech[from..]);
                let agreed = if self.last_reading.0 == self.utterance { agreed_start(&self.last_reading.1, &reading) } else { String::new() };
                self.last_reading = (self.utterance, reading);
                agreed
            }
            None => return,
        };
        self.drafting += began.elapsed();
        let same = utterance == self.utterance && text == self.last_draft.2;
        self.last_draft = (self.utterance, spoken, text.clone());
        if text.is_empty() || same {
            return;
        }
        let seconds = |at: usize| at as f64 / f64::from(SAMPLE_RATE);
        let draft = Draft { text, utterance: self.utterance, spoken_from: seconds(self.onset), at: seconds(self.fed) };
        if let Some(tell) = self.on_draft.as_mut() {
            tell(draft);
        }
    }

    /// A sentence the detector cut out: heard now, or once the diarization model knows who said it. It
    /// ends the stretch of speech its drafts were of.
    fn hear(&mut self, samples: &[f32], start: usize, heard: &mut impl Heard) {
        let utterance = self.utterance;
        self.utterance += 1;
        if samples.len() < VAD_WINDOW {
            return;
        }
        if self.turns.is_some() {
            self.waiting.push_back((samples.to_vec(), start, utterance));
            self.release(false, heard);
        } else {
            self.hear_piece(samples, start, None, vec![], utterance, heard);
        }
    }

    /// Hear the waiting sentences whose speakers are known, or all of them at the end, each split where
    /// the speaker changes.
    fn release(&mut self, all: bool, heard: &mut impl Heard) {
        let Some(turns) = self.turns.as_mut() else {
            // Turned off while sentences waited: they are heard whole.
            while let Some((samples, start, utterance)) = self.waiting.pop_front() {
                self.hear_piece(&samples, start, None, vec![], utterance, heard);
            }
            return;
        };
        turns.take(self.wait_for_turns);
        // Waiting at every step is for measuring, where the machine's load must not change the result.
        let pace = if self.wait_for_turns { turns::Pace::Keeps } else { turns.pace() };
        // Numbers only, for the log, and worked out only for it: when, how much waits for the model, and its pace.
        let at_s = |fed: usize| (fed as f64 / f64::from(SAMPLE_RATE) * 1000.0).round() / 1000.0;
        if pace == turns::Pace::GiveUp {
            eprintln!("the diarization model cannot keep up on this machine, so sentences are no longer split between speakers");
            let (queued_s, judged_s, took_share, judged_again) = turns.pace_seen();
            alcyo_diag::event("speech.diarization", serde_json::json!({ "what": "too slow, given up", "waiting": self.waiting.len(), "at_s": at_s(self.fed), "queued_s": queued_s, "judged_s": judged_s, "took_share": took_share, "judged_again": judged_again }));
            self.turns = None;
            return self.release(all, heard);
        }
        if turns.stalled() {
            eprintln!("the diarization model stopped answering, so sentences are no longer split between speakers");
            alcyo_diag::event("speech.diarization", serde_json::json!({ "what": "stalled, given up", "waiting": self.waiting.len() }));
            self.turns = None;
            return self.release(all, heard);
        }
        // Fallen behind for a while, as when the board model loads: what waits is heard with what is known of it, and the
        // model starts a new stream rather than giving up on telling speakers apart. It once gave up for good, and a
        // meeting's later sentences were named by voice alone, growing one-line speakers (2026-11-26).
        // Too slow as well, it is caught up on the same way, and its pace judged again from nothing ([`turns::Pace`]).
        let behind = matches!(pace, turns::Pace::Behind | turns::Pace::SlowBehind);
        if behind {
            eprintln!("the diarization model fell behind; dropping what it has not heard and starting a new stream");
            let backlog: usize = self.waiting.iter().map(|(samples, _, _)| samples.len()).sum();
            let what = if pace == turns::Pace::SlowBehind { "too slow and behind, catching up and judging again" } else { "behind, catching up" };
            let (queued_s, judged_s, took_share, judged_again) = turns.pace_seen();
            alcyo_diag::event("speech.diarization", serde_json::json!({ "what": what, "waiting": self.waiting.len(), "backlog_s": backlog as f64 / f64::from(SAMPLE_RATE), "at_s": at_s(self.fed), "queued_s": queued_s, "judged_s": judged_s, "took_share": took_share, "judged_again": judged_again }));
        }
        while let Some((samples, start, _)) = self.waiting.front() {
            let Some(turns) = self.turns.as_ref() else { break };
            if !all && !behind && start + samples.len() > turns.known_until(self.fed) {
                break;
            }
            let pieces = turns.split(*start, samples.len());
            let (samples, start, utterance) = self.waiting.pop_front().expect("a waiting sentence");
            // Every sample of the sentence, in pieces none too short to read (turns::split): none is left out.
            for piece in pieces {
                self.hear_piece(&samples[piece.from..piece.from + piece.len], start + piece.from, piece.slot, piece.also, utterance, heard);
            }
        }
        if behind {
            if let Some(turns) = self.turns.as_mut() {
                if pace == turns::Pace::SlowBehind {
                    turns.catch_up_and_judge_again();
                } else {
                    turns.catch_up();
                }
            }
        }
    }

    /// A sentence to read, with the short one waiting before it when it follows soon enough.
    fn hear_piece(&mut self, samples: &[f32], start: usize, slot: Option<usize>, also: Vec<usize>, utterance: usize, heard: &mut impl Heard) {
        if let Some(held) = self.held.take() {
            if joins(held.start + held.samples.len(), held.slot, start, slot) {
                let mut joined = held.samples;
                joined.resize(joined.len() + JOIN_PAUSE, 0.0);
                joined.extend_from_slice(samples);
                let mut with = held.also;
                with.extend(also.into_iter().filter(|s| !with.contains(s)).collect::<Vec<_>>());
                let span = start + samples.len() - held.start;
                return self.read(&joined, held.start, span, held.slot.or(slot), with, utterance, false, heard);
            }
            self.read(&held.samples, held.start, held.samples.len(), held.slot, held.also, held.utterance, false, heard);
        }
        self.read(samples, start, samples.len(), slot, also, utterance, true, heard);
    }

    /// Read the short sentence waiting on its own, once nothing follows it soon enough, or at the end.
    fn release_held(&mut self, all: bool, heard: &mut impl Heard) {
        let Some(held) = &self.held else { return };
        let until = held.start + held.samples.len() + JOIN_GAP;
        let next = self.waiting.front().map(|w| w.1).or(self.in_speech.then_some(self.onset));
        let alone = all || next.map_or(self.fed >= until, |at| at > until);
        if alone {
            let held = self.held.take().expect("a sentence held");
            self.read(&held.samples, held.start, held.samples.len(), held.slot, held.also, held.utterance, false, heard);
        }
    }

    /// Read a sentence `span` samples long from `start`, unless it waits for the next one.
    #[allow(clippy::too_many_arguments)]
    fn read(&mut self, samples: &[f32], start: usize, span: usize, slot: Option<usize>, also: Vec<usize>, utterance: usize, may_wait: bool, heard: &mut impl Heard) {
        let ended = Instant::now();
        let Some((text, engine)) = self.asr.hear(samples, self.lately, may_wait) else {
            self.held = Some(Held { samples: samples.to_vec(), start, slot, also, utterance });
            return;
        };
        // A word or two out of clicks, breath or hum: the recognizers find words in anything, but
        // speech is voiced, and these are not.
        if text.chars().count() <= NOISE_WORDS && voiced_share(samples) < MIN_VOICED {
            return;
        }
        if !text.is_empty() {
            self.last_chinese = is_chinese(&text);
            if samples.len() >= SHORT {
                self.lately = Spoken::of(&text).or(self.lately);
            }
            let asr_ms = ended.elapsed().as_millis();
            heard(Sentence { text, voiceprint: self.voiceprint(samples), asr_ms, ended, start: start as f64 / f64::from(SAMPLE_RATE), seconds: span as f64 / f64::from(SAMPLE_RATE), engine, slot, also, utterance });
        }
    }

    fn drain(&mut self, heard: &mut impl Heard) {
        while let Some(segment) = self.vad.front() {
            let start = self.vad_base + usize::try_from(segment.start()).unwrap_or(0);
            let length = segment.samples().len();
            let skip = self.sent_until.saturating_sub(start).min(length);
            let offset = (start + skip).saturating_sub(self.fed - self.audio.len());
            let samples: Vec<f32> = self.audio.iter().skip(offset).take(length - skip).copied().collect();
            self.hear(&samples, start + skip, heard);
            self.sent_until = start + length;
            self.vad.pop();
            self.in_speech = self.vad.detected();
            self.speech.clear();
            self.loudness.clear();
        }
        // The detector no longer hears speech but gave no segment, as it was too short to keep.
        if !self.vad.detected() && self.in_speech && self.vad.is_empty() {
            self.in_speech = false;
            self.speech.clear();
            self.loudness.clear();
        }
    }

    fn voiceprint(&self, samples: &[f32]) -> Option<Vec<f32>> {
        let extractor = self.speaker.as_ref()?;
        if samples.len() < MIN_VOICEPRINT {
            return None;
        }
        let stream = extractor.create_stream()?;
        stream.accept_waveform(SAMPLE_RATE, samples);
        stream.input_finished();
        if !extractor.is_ready(&stream) {
            return None;
        }
        let mut print = extractor.compute(&stream)?;
        let length = print.iter().map(|x| x * x).sum::<f32>().sqrt();
        if !length.is_finite() || length == 0.0 {
            return None;
        }
        print.iter_mut().for_each(|x| *x /= length);
        Some(print)
    }

    /// The input ended: whatever is still buffered counts as a sentence.
    pub fn finish(&mut self, heard: &mut impl Heard) {
        if !self.pending.is_empty() {
            self.feed(&vec![0.0; VAD_WINDOW - self.pending.len()], heard);
        }
        self.vad.flush();
        self.drain(heard);
        if let Some(turns) = self.turns.as_mut() {
            turns.finish();
        }
        self.release(true, heard);
        self.release_held(true, heard);
        // The ear may hear again, as when listening resumes: that is a new stream for the model.
        if let Some(turns) = self.turns.as_mut() {
            turns.restart();
        }
        // And for the speech detector: what it remembers of a loud stream before kept a quiet voice that
        // starts the next one from being heard at all (ja-fleurs-05 after ja-fleurs-04), and so does a
        // level brought down for it.
        self.vad.reset();
        self.vad_base = self.fed;
        self.level = VadLevel::default();
        // Nor is what came just before the end the start of what the next stream says: it was the pre-roll a
        // sentence there would begin with, and drafts and a sentence cut at a dip would hear it.
        self.recent.clear();
        // Nor is the language spoken before: the next stream may be another meeting, and a word heard as
        // English at its start would be read in the last one's language (zh-en-ascend-00004 after ja-fleurs-11).
        self.lately = None;
        self.in_speech = false;
        self.speech.clear();
        self.loudness.clear();
    }
}

/// Feed a mono WAV in real time, so timings resemble a live meeting: 20 ms pieces, each followed by a wait until the
/// sound sent so far is due by the monotonic clock ([`wav_pace`]), so the time a send and a wake-up take does not add
/// up over a long file, and the last, shorter piece counts for its own length.
pub fn play_wav(path: &Path, samples: &Sender<Vec<f32>>) -> Result<()> {
    let wave = Wave::read(&path.to_string_lossy()).with_context(|| format!("cannot read {}", path.display()))?;
    feed_wav(wave.samples(), samples, thread::sleep)
}

/// [`play_wav`]'s feed of `wave`, each wait taken by `sleep`. Once nothing takes the sound any more it stops at once,
/// the rest neither waited for nor sent, and says how far it got: a recording not played to its end is never a
/// success.
fn feed_wav(wave: &[f32], samples: &Sender<Vec<f32>>, mut sleep: impl FnMut(Duration)) -> Result<()> {
    let stopped = |sent: usize| anyhow!("the recording stopped being played at {:.1} s of {:.1} s", sent as f64 / SAMPLE_RATE as f64, wave.len() as f64 / SAMPLE_RATE as f64);
    let mut start = Instant::now();
    let mut sent = 0;
    for chunk in wave.chunks(320) {
        samples.send(chunk.to_vec()).map_err(|_| stopped(sent))?;
        sent += chunk.len();
        let (wait, shift) = wav_pace(sent, start.elapsed());
        start += shift;
        if !wait.is_zero() {
            sleep(wait);
        }
    }
    samples.send(vec![0.0; SAMPLE_RATE as usize]).map_err(|_| stopped(sent))?;
    Ok(())
}

/// How far behind its sound's own time a real-time WAV feed may fall and still catch up, sending what is due without
/// waiting, as a microphone's buffer hands over what built up in a short stall. Further behind (the process stopped,
/// or starved of the CPU for longer), it counts its time from then on instead, rather than sending seconds of sound
/// at once; no sound is dropped either way.
const WAV_CATCH_UP: Duration = Duration::from_secs(1);

/// After `sent` samples, `elapsed` since the feed's start (at [`SAMPLE_RATE`]): how long to wait before the next
/// piece, none when it is already due, and how much later to count the start from, past [`WAV_CATCH_UP`].
fn wav_pace(sent: usize, elapsed: Duration) -> (Duration, Duration) {
    // In whole nanoseconds, exact at 16 kHz (62 500 a sample), so nothing drifts by rounding either.
    let due = Duration::from_nanos(sent as u64 * 1_000_000_000 / SAMPLE_RATE as u64);
    match elapsed.checked_sub(due) {
        None => (due - elapsed, Duration::ZERO),
        Some(late) if late > WAV_CATCH_UP => (Duration::ZERO, late),
        Some(_) => (Duration::ZERO, Duration::ZERO),
    }
}

#[cfg(test)]
mod wav_pace_tests {
    use super::*;

    /// A feed whose sound stops being taken (the script's meeting left) stops at that piece, waiting no more for the
    /// rest of the file, and fails; one taken to the end sends every piece, then a second of silence. Counted in
    /// waits asked for, not in time.
    #[test]
    fn a_feed_nobody_takes_stops_at_once_and_is_no_success() {
        let minute = vec![0.0_f32; SAMPLE_RATE as usize * 60];
        let (samples, taken) = std::sync::mpsc::channel();
        let mut taken = Some(taken);
        let mut waits = 0;
        let result = feed_wav(&minute, &samples, |_| {
            waits += 1;
            if waits == 2 {
                taken = None;
            }
        });
        let error = result.expect_err("a recording not played to its end is no success").to_string();
        assert_eq!(waits, 2, "no wait after the sound stopped being taken, of 3000 in the minute");
        assert!(error.contains("of 60.0 s"), "{error}");
        let (samples, taken) = std::sync::mpsc::channel();
        feed_wav(&[0.25; 1000], &samples, |_| {}).unwrap();
        let sizes: Vec<usize> = taken.try_iter().map(|piece| piece.len()).collect();
        assert_eq!(sizes, [320, 320, 320, 40, SAMPLE_RATE as usize]);
    }

    /// A feed on a made-up clock: each send takes `send`, each wait wakes `late` after it was asked to, and `stall`
    /// stops it once, for that long, after the piece at its index. When each piece was sent, as the clock read then,
    /// and when the feed finished.
    fn feed(len: usize, send: Duration, late: Duration, stall: Option<(usize, Duration)>) -> (Vec<Duration>, Duration) {
        let (mut now, mut start, mut sent, mut at) = (Duration::ZERO, Duration::ZERO, 0, vec![]);
        let pieces = len.div_ceil(320);
        for i in 0..pieces {
            at.push(now);
            now += send;
            sent += (len - i * 320).min(320);
            if let Some((_, gap)) = stall.filter(|(after, _)| *after == i) {
                now += gap;
            }
            let (wait, shift) = wav_pace(sent, now - start);
            start += shift;
            if !wait.is_zero() {
                now += wait + late;
            }
        }
        (at, now)
    }

    /// A minute and a hundred samples, each wake-up 3 ms late and each send 1 ms: the feed ends within one piece's
    /// slip of the sound's own length, where waiting 20 ms after each piece ends four minutes' worth of 4 ms later.
    #[test]
    fn a_slow_wake_up_does_not_add_up_and_the_last_piece_counts_its_own_length() {
        let len = 60 * SAMPLE_RATE as usize + 100;
        let sound = Duration::from_nanos(len as u64 * 1_000_000_000 / SAMPLE_RATE as u64);
        let (at, end) = feed(len, Duration::from_millis(1), Duration::from_millis(3), None);
        assert_eq!(at.len(), 3001, "3000 whole pieces and the last, of 100");
        assert!(end >= sound && end - sound <= Duration::from_millis(4), "ended {:?} after the sound", end - sound);
        // Each piece is sent no later than one slip after its own time.
        for (i, t) in at.iter().enumerate() {
            let due = Duration::from_millis(20 * i as u64);
            assert!(*t >= due && *t - due <= Duration::from_millis(4), "piece {i} at {t:?}");
        }
        // The last piece waits 100 samples' worth (6.25 ms), not 20 ms: the feed is not held for sound it lacks.
        assert_eq!(wav_pace(len, sound - Duration::from_micros(6250)).0, Duration::from_micros(6250));
    }

    /// Stopped for half a second, the feed sends what came due at once and is back on time; stopped for five, it does
    /// not send five seconds at once, but carries on at its pace from then, every piece still sent.
    #[test]
    fn a_short_stall_is_caught_up_and_a_long_one_is_not_sent_in_one_burst() {
        let len = 10 * SAMPLE_RATE as usize;
        let sound = Duration::from_secs(10);
        let (at, end) = feed(len, Duration::ZERO, Duration::ZERO, Some((100, Duration::from_millis(500))));
        assert_eq!(at.len(), 500);
        assert_eq!(end, sound, "caught up");
        assert_eq!(at.iter().filter(|t| **t == at[101]).count(), 25, "the half second's pieces sent at once");
        let (at, end) = feed(len, Duration::ZERO, Duration::ZERO, Some((100, Duration::from_secs(5))));
        assert_eq!(at.len(), 500, "nothing dropped");
        // Behind by the stall less the 20 ms it would have waited anyway, and counted on from there.
        assert_eq!(end, sound + Duration::from_millis(4980), "counted on from the stall");
        assert!(at.windows(2).skip(101).all(|w| w[1] - w[0] == Duration::from_millis(20)), "no burst after it");
    }
}

#[cfg(test)]
mod onset_tests {
    use super::*;

    #[test]
    fn chinese_is_told_from_japanese_korean_and_english() {
        assert!(is_chinese("我们下周二再发布"));
        assert!(is_chinese("这个 API 要改一下"));
        assert!(!is_chinese("会議を始めます"));
        assert!(!is_chinese("회의를 시작합니다"));
        assert!(!is_chinese("Let's ship it on Friday."));
    }

    #[test]
    fn a_draft_shows_what_two_readings_agree_on() {
        assert_eq!(agreed_start("今天天气", "今天天气很好"), "今天天气");
        assert_eq!(agreed_start("今天天汽很", "今天天气很好"), "今天天");
        assert_eq!(agreed_start("we will ship on fri", "we will ship on friday"), "we will ship on");
        assert_eq!(agreed_start("hello", "help me"), "");
        assert_eq!(agreed_start("", "今天"), "");
    }

    #[test]
    fn the_silence_before_speech_is_left_out_but_one_window() {
        // A second of quiet room, then a third of a second of speech.
        let mut loudness = vec![0.002_f32; 31];
        loudness.extend([0.05, 0.08, 0.1, 0.09, 0.07, 0.1, 0.08, 0.06, 0.09, 0.1]);
        assert_eq!(quiet_lead(&loudness), 30);
    }

    #[test]
    fn a_soft_start_is_kept() {
        // Speech that rises slowly from the room: its quiet beginning is still well above the room.
        let mut loudness = vec![0.002_f32; 10];
        loudness.extend([0.012, 0.03, 0.06, 0.1, 0.1, 0.1]);
        assert_eq!(quiet_lead(&loudness), 9);
    }

    #[test]
    fn nothing_is_left_out_of_a_loud_room() {
        assert_eq!(quiet_lead(&[0.05; 20]), 0);
        assert_eq!(quiet_lead(&[]), 0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// TestFlight 0.36.0: without the speaker pack, sherpa-onnx was handed a path to nothing and logged "Errors in
    /// config!". A model that is not there, or only part there, is never asked for.
    #[test]
    fn a_model_not_downloaded_is_not_loaded() {
        let root = std::env::temp_dir().join(format!("alcyo-models-missing-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("speaker")).unwrap();
        std::fs::create_dir_all(root.join("parakeet-en")).unwrap();
        std::fs::create_dir_all(root.join("reazon-ja")).unwrap();
        assert_eq!(model_file(&root.join(SPEAKER_MODEL)), None, "not there");
        std::fs::write(root.join("speaker/campplus_zh_en.onnx.part"), b"half").unwrap();
        assert_eq!(model_file(&root.join(SPEAKER_MODEL)), None, "still downloading");
        std::fs::write(root.join(SPEAKER_MODEL), b"").unwrap();
        assert_eq!(model_file(&root.join(SPEAKER_MODEL)), None, "empty");
        assert_eq!(model_file(&root.join("speaker")), None, "a folder");
        let models = Models::new(vec![root.clone()]);
        assert!(load_speaker(&models).is_none());
        // Parakeet with its encoder and tokens but no decoder or joiner: not loaded, rather than half configured.
        for name in ["encoder.int8.onnx", "tokens.txt"] {
            std::fs::write(root.join("parakeet-en").join(name), b"x").unwrap();
        }
        assert!(load_parakeet(&root.join("parakeet-en")).is_none());
        std::fs::write(root.join("reazon-ja/encoder-epoch-99-avg-1.int8.onnx"), b"x").unwrap();
        assert!(load_reazon(&root.join("reazon-ja")).is_none());
        assert!(load_sense_voice(&root.join("sense-voice")).is_err());
        assert!(drafts::Stream::load(&root.join("draft-zh")).is_none());
        assert!(turns::Turns::load(&root.join("speaker"), turns::Latency::Long).is_none());
        // No speech detector: an error that says so, not sherpa-onnx's.
        let ear = Ear::with(&models, Recognizers::system(Box::new(Silent)));
        assert!(ear.is_err_and(|e| format!("{e:#}").contains("not downloaded")));
        let _ = std::fs::remove_dir_all(&root);
    }

    struct Silent;

    impl Recognizer for Silent {
        fn recognize(&mut self, _: &[f32]) -> Result<String> {
            Ok(String::new())
        }
    }

    #[test]
    fn each_model_comes_from_the_first_folder_that_has_it() {
        let root = std::env::temp_dir().join(format!("alcyo-models-dirs-{}", std::process::id()));
        let (packs, bundled) = (root.join("packs"), root.join("bundled"));
        for dir in [packs.join("sense-voice"), bundled.join("sense-voice"), bundled.join("parakeet-en")] {
            std::fs::create_dir_all(dir).unwrap();
        }
        std::fs::write(bundled.join("silero_vad.onnx"), b"x").unwrap();
        std::fs::write(bundled.join("sense-voice/model.int8.onnx"), b"x").unwrap();
        // Only an unfinished download in the packs' folder: the finished copy is used.
        std::fs::write(packs.join("sense-voice/model.int8.onnx.part"), b"x").unwrap();
        let models = Models::new(vec![packs.clone(), bundled.clone()]);
        assert_eq!(models.file("silero_vad.onnx"), bundled.join("silero_vad.onnx"));
        assert_eq!(models.folder_of("sense-voice/model.int8.onnx"), bundled.join("sense-voice"));
        // Downloaded, it comes first.
        std::fs::write(packs.join("sense-voice/model.int8.onnx"), b"x").unwrap();
        assert_eq!(models.folder_of("sense-voice/model.int8.onnx"), packs.join("sense-voice"));
        // Nowhere: the first folder, where it would go.
        assert_eq!(models.file("reazon-ja/tokens.txt"), packs.join("reazon-ja/tokens.txt"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn english_goes_to_parakeet_and_chinese_with_english_terms_does_not() {
        assert!(is_english("The gateway forwards the request."));
        assert!(!is_english("小程序把请求发给后端的异步 API。"));
        assert!(!is_english("Account 下面有 User API。"));
        assert!(!is_english("はい、そうです"));
        assert!(!is_english("1."));
        assert!(!is_english(""));
    }

    #[test]
    fn sense_voice_can_be_told_to_hear_chinese() {
        let Some(models) = models() else { return };
        let zh = load_sense_voice_for(&models.join("sense-voice"), "zh").unwrap();
        // Silence comes out as nothing, Korean least of all.
        assert!(!is_korean(&recognize(&zh, &vec![0.0; SAMPLE_RATE as usize])));
    }

    #[test]
    fn the_setting_names_the_language() {
        assert_eq!(Language::from_setting("zh-CN"), Language::Chinese);
        assert_eq!(Language::from_setting("en-US"), Language::English);
        assert_eq!(Language::from_setting("ja_JP"), Language::Japanese);
        assert_eq!(Language::from_setting("auto"), Language::Auto);
        assert_eq!(Language::from_setting(""), Language::Auto);
    }

    #[test]
    fn the_language_chosen_decides_who_reads_again() {
        use Language::*;
        let sv = Engine::SenseVoice;
        // English is heard whatever was chosen.
        for language in [Auto, Chinese, Japanese] {
            assert_eq!(read_again(language, sv, "The gateway forwards it.", true), Some(Again::English), "{language:?}");
        }
        // Kana goes to ReazonSpeech when told apart, and is misheard Chinese when Chinese was chosen.
        assert_eq!(read_again(Auto, sv, "はい、そうです", true), Some(Again::Japanese));
        assert_eq!(read_again(Chinese, sv, "はい、そうです", true), Some(Again::Chinese));
        // Japanese chosen: ReazonSpeech hears what SenseVoice took for Chinese too, but not a short sound.
        assert_eq!(read_again(Japanese, sv, "会議を始めます", true), Some(Again::Japanese));
        assert_eq!(read_again(Japanese, sv, "会議", false), None);
        assert_eq!(read_again(Auto, sv, "会议开始", true), None);
        // Hangul is misheard Chinese, as before.
        assert_eq!(read_again(Auto, sv, "네", true), Some(Again::Chinese));
        // Chinese with English terms stays with SenseVoice.
        assert_eq!(read_again(Chinese, sv, "Account 下面有 User API。", true), None);
        assert!(still_not_chinese(Chinese, "はい") && !still_not_chinese(Auto, "はい") && still_not_chinese(Auto, "네"));
    }

    #[test]
    fn a_short_english_word_does_not_switch_away_from_the_language_around_it() {
        use Fragment as F;
        use Language::*;
        // Nothing heard yet: it waits for the next sentence, and is English only on its own (#401).
        assert_eq!(short_english(Auto, None, true), F::Wait);
        assert_eq!(short_english(Auto, None, false), F::English);
        // Inside Japanese, a word heard as English is Japanese the model was too short to tell.
        assert_eq!(short_english(Auto, Some(Spoken::Japanese), true), F::Wait);
        assert_eq!(short_english(Auto, Some(Spoken::Japanese), false), F::Japanese);
        // Inside Chinese, SenseVoice's reading stands: it hears "OK" in a Chinese sentence well.
        assert_eq!(short_english(Auto, Some(Spoken::Chinese), false), F::AsRead);
        // English being spoken, or chosen, is not doubted.
        assert_eq!(short_english(Auto, Some(Spoken::English), true), F::English);
        assert_eq!(short_english(English, Some(Spoken::Japanese), true), F::English);
        // A language chosen other than English keeps a lone word, whatever was spoken lately.
        for lately in [None, Some(Spoken::English), Some(Spoken::Chinese)] {
            assert_eq!(short_english(Japanese, lately, false), F::Japanese, "{lately:?}");
            assert_eq!(short_english(Japanese, lately, true), F::Wait, "{lately:?}");
        }
        for lately in [None, Some(Spoken::English), Some(Spoken::Japanese)] {
            assert_eq!(short_english(Chinese, lately, false), F::AsRead, "{lately:?}");
        }
    }

    #[test]
    fn the_language_spoken_is_told_from_the_text() {
        assert_eq!(Spoken::of("敵対的環境コースについて検索すると"), Some(Spoken::Japanese));
        assert_eq!(Spoken::of("我们下周再讨论这个问题"), Some(Spoken::Chinese));
        assert_eq!(Spoken::of("Account 下面有 User API。"), Some(Spoken::Chinese));
        assert_eq!(Spoken::of("Let's move on to the budget."), Some(Spoken::English));
        assert_eq!(Spoken::of("100"), None);
        assert_eq!(Spoken::of(""), None);
    }

    #[test]
    fn a_short_sentence_is_read_with_the_next_when_it_follows_soon_from_the_same_voice() {
        let second = SAMPLE_RATE as usize;
        let end = 2 * second;
        assert!(joins(end, None, end + second, None));
        assert!(joins(end, Some(1), end + JOIN_GAP, Some(1)));
        assert!(joins(end, None, end + second, Some(2)) && joins(end, Some(2), end + second, None));
        // Too late, or someone else.
        assert!(!joins(end, None, end + JOIN_GAP + 1, None));
        assert!(!joins(end, Some(1), end + second, Some(2)));
    }

    #[test]
    fn hangul_is_korean_and_nothing_else_is() {
        assert!(is_korean("어") && is_korean("네, 알겠습니다"));
        assert!(!is_korean("哦") && !is_korean("こんにちは") && !is_korean("Release notes") && !is_korean(""));
    }

    #[test]
    fn kana_goes_to_reazon_and_chinese_does_not() {
        assert!(is_japanese("はい、そうです"));
        assert!(is_japanese("サーバーを再起動します"));
        assert!(is_japanese("ｻｰﾊﾞｰ"));
        assert!(!is_japanese("小程序把请求发给后端"));
        assert!(!is_japanese("The gateway"));
    }

    struct Fixed(&'static str);

    impl Recognizer for Fixed {
        fn recognize(&mut self, _: &[f32]) -> Result<String> {
            Ok(self.0.to_string())
        }
    }

    #[test]
    fn the_system_recognizer_takes_every_sentence_and_nothing_is_no_ear() {
        let mut asr = Recognizers { system: Some(Box::new(Fixed("こんにちは"))), sense_voice: None, english: None, japanese: None, sense_voice_dir: None, chinese: None, language: Language::Auto };
        assert_eq!(asr.hear(&[0.0; 16_000], None, true), Some(("こんにちは".to_string(), Engine::System)));
        let none = Recognizers { system: None, sense_voice: None, english: None, japanese: None, sense_voice_dir: None, chinese: None, language: Language::Auto };
        assert!(none.is_empty());
        let error = Ear::with(Path::new("/nowhere"), none).err().expect("nothing to hear with");
        assert_eq!(error.to_string(), NO_RECOGNIZER, "the app tells this apart from other failures");
    }

    #[test]
    fn the_meter_shows_quiet_speech_and_nothing_for_silence() {
        assert_eq!(loudness(0.0), 0.0);
        assert_eq!(loudness(1.0), 1.0);
        assert!(loudness(0.03) > 0.45, "{}", loudness(0.03));
        assert!(loudness(0.3) > loudness(0.03));
    }

    #[test]
    fn the_detector_gain_is_bounded_and_leaves_silence_and_normal_levels_alone() {
        let mut level = VadLevel::default();
        let mut silent = [0.0; VAD_WINDOW];
        level.apply(&mut silent);
        assert_eq!(silent, [0.0; VAD_WINDOW]);
        let mut quiet = [0.002; VAD_WINDOW];
        level.apply(&mut quiet);
        assert!(quiet[0] > 0.002 && quiet[0] < 0.003, "the gain must rise gradually");
        for _ in 0..100 {
            quiet.fill(0.002);
            level.apply(&mut quiet);
        }
        assert!(quiet.iter().all(|&x| (x - 0.016).abs() < 1e-6));
        let mut normal = [0.5, -0.8, 1.0, -1.0];
        level.apply(&mut normal);
        assert_eq!(normal, [0.5, -0.8, 1.0, -1.0]);
        // A brief dip after a loud frame must not immediately amplify the noise floor.
        let mut dip = [0.001; VAD_WINDOW];
        level.apply(&mut dip);
        assert_eq!(dip, [0.001; VAD_WINDOW]);
    }

    #[test]
    fn a_soft_break_needs_a_long_sentence_and_a_dip() {
        let loud = vec![0.1_f32; 200];
        assert_eq!(soft_break(&loud), None);
        let quiet_speech: Vec<f32> = loud.iter().map(|r| r * 0.01).collect();
        assert_eq!(soft_break(&quiet_speech), None, "quiet speech is not a pause");
        let mut short = vec![0.1_f32; 60];
        short.extend([0.001; SOFT_PAUSE]);
        assert_eq!(soft_break(&short), None);
        // Just past SOFT_MAX a gap between words is not enough, and a breath is.
        let mut just = vec![0.1_f32; 120];
        just.extend([0.001; 6]);
        assert_eq!(soft_break(&just), None);
        just.extend([0.001; SOFT_PAUSE - 6]);
        assert_eq!(soft_break(&just), Some(SOFT_PAUSE / 2));
        let quiet_pause: Vec<f32> = just.iter().map(|r| r * 0.01).collect();
        assert_eq!(soft_break(&quiet_pause), soft_break(&just));
        // Near MAX_SPEECH a short dip is enough.
        let mut late = vec![0.1_f32; 310];
        late.extend([0.001; SOFT_PAUSE_MIN]);
        assert_eq!(soft_break(&late), Some(SOFT_PAUSE_MIN / 2));
        // A dip relative to the speaker's level counts even in a loud room.
        let mut loud_room = vec![0.4_f32; 200];
        loud_room.extend([0.05; SOFT_PAUSE]);
        assert!(soft_break(&loud_room).is_some());
    }

    /// Models and speech, from `ALCYO_VOICE_DIR`. CI runs these with the packaged models.
    fn models() -> Option<std::path::PathBuf> {
        std::env::var_os("ALCYO_VOICE_DIR").map(std::path::PathBuf::from)
    }

    fn hear_all(ear: &mut Ear, samples: &[f32]) -> Vec<String> {
        let mut said = vec![];
        let mut heard = |sentence: Sentence| said.push(sentence.text);
        for chunk in samples.chunks(SAMPLE_RATE as usize / 10) {
            ear.feed(chunk, &mut heard);
        }
        ear.finish(&mut heard);
        said
    }

    fn clicks(amplitude: f32) -> Vec<f32> {
        let mut seed = 11_u32;
        let mut noise = || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (f64::from(seed) / f64::from(u32::MAX) * 2.0 - 1.0) as f32
        };
        let mut v = vec![0.0; SAMPLE_RATE as usize * 4];
        let mut at = 1000;
        while at + 400 < v.len() {
            for k in 0..300 {
                v[at + k] += noise() * amplitude * (-(k as f32) / 40.0).exp();
            }
            at += 2000 + (noise().abs() * 2000.0) as usize;
        }
        v
    }

    #[test]
    fn a_voice_is_voiced_and_clicks_are_not() {
        let voice: Vec<f32> = (0..SAMPLE_RATE as usize)
            .map(|i| (1..=5).map(|h| (i as f32 * std::f32::consts::TAU * 150.0 * h as f32 / SAMPLE_RATE as f32).sin() / h as f32).sum::<f32>() * 0.2)
            .collect();
        assert!(voiced_share(&voice) > 0.9);
        assert!(voiced_share(&clicks(0.5)) < MIN_VOICED);
        assert_eq!(voiced_share(&[]), 0.0);
    }

    #[test]
    fn typing_on_a_keyboard_writes_nothing() {
        let Some(dir) = models() else { return };
        for amplitude in [0.05, 0.5] {
            let mut ear = Ear::load(&dir).unwrap();
            assert_eq!(hear_all(&mut ear, &clicks(amplitude)), Vec::<String>::new(), "clicks at {amplitude}");
        }
    }

    /// A recognizer that says the same thing of anything, with the detector from `ALCYO_VOICE_DIR`.
    fn fixed_ear(dir: &Path) -> Ear {
        let asr = Recognizers { system: Some(Box::new(Fixed("ok"))), sense_voice: None, english: None, japanese: None, sense_voice_dir: None, chinese: None, language: Language::Auto };
        Ear::with(dir, asr).unwrap().turns(dir, None)
    }

    #[test]
    fn a_finished_stream_leaves_nothing_for_the_next() {
        let Some(dir) = models() else { return };
        let mut ear = fixed_ear(&dir);
        let mut heard = |_: Sentence| {};
        // Loud enough to bring the detector's gain down, then a quiet hiss with no speech in it.
        let mut seed = 3_u32;
        let mut noise = |amplitude: f32| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (f64::from(seed) / f64::from(u32::MAX) * 2.0 - 1.0) as f32 * amplitude
        };
        let loud: Vec<f32> = (0..SAMPLE_RATE as usize).map(|_| noise(0.6)).collect();
        let hiss: Vec<f32> = (0..SAMPLE_RATE as usize).map(|_| noise(0.004)).collect();
        ear.feed(&loud, &mut heard);
        ear.feed(&hiss, &mut heard);
        assert!(!ear.recent.is_empty(), "the end of the stream is held as pre-roll while it goes on");
        ear.finish(&mut heard);
        assert!(ear.recent.is_empty(), "the next stream's first sentence must not begin with this one's audio");
        assert!(ear.speech.is_empty() && ear.loudness.is_empty() && !ear.in_speech);
        assert_eq!((ear.level.peak, ear.level.gain), (0.0, 1.0), "the detector's level starts afresh too");
        assert_eq!(ear.vad_base, ear.fed, "the detector counts from the end of the stream");
        // The next stream is heard from where it starts: nothing of it reaches back before the end.
        let end = ear.fed;
        ear.feed(&hiss[..VAD_WINDOW * 4], &mut heard);
        assert!(ear.recent.len() <= ear.fed - end);
    }

    #[test]
    fn silence_and_noise_produce_nothing() {
        let Some(dir) = models() else { return };
        let mut ear = Ear::load(&dir).unwrap();
        assert_eq!(hear_all(&mut ear, &vec![0.0; SAMPLE_RATE as usize * 3]), Vec::<String>::new());
        // Broadband noise and hum, at levels the detector's gain will boost.
        for amplitude in [0.001, 0.01] {
            let mut seed = 7_u32;
            let noise: Vec<f32> = (0..SAMPLE_RATE as usize * 4)
                .map(|i| {
                    seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    let white = f64::from(seed) / f64::from(u32::MAX) * 2.0 - 1.0;
                    let hum = (i as f64 * std::f64::consts::TAU * 50.0 / f64::from(SAMPLE_RATE)).sin();
                    ((white + hum) * amplitude) as f32
                })
                .collect();
            let mut ear = Ear::load(&dir).unwrap();
            assert_eq!(hear_all(&mut ear, &noise), Vec::<String>::new());
        }
    }
}
