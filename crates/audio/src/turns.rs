//! Who is speaking, as they speak: Nemotron-3-Diarization (Streaming Sortformer) through our sherpa-onnx fork,
//! for #292. It hears the input continuously and says, for every 80 ms, how likely each of its speaker slots,
//! eight in this model, is to be talking. A sentence the detector cut out is split where one person stops and another goes
//! on, so two people in one breath get two lines; each piece carries the slot it belongs to, which names a
//! piece too short for a voiceprint.
//!
//! Speech over speech cannot be taken apart, so a voice heard under another's never cuts that sentence. Each
//! piece says instead who else was heard talking in it, for the transcript to show (#295).
//!
//! The model costs about half of real time on two threads, so it does not hear long silences: the ear
//! gives it what the detector calls speech, from the first window loud enough to be part of it, and the
//! pauses between, up to ten seconds of quiet. [`Timeline`] keeps where in the ear's input each stretch it
//! heard came from.
//!
//! It runs on a thread of its own. Should it take more than four fifths of real time on this machine while audio
//! piles up for it, it is caught up on and judged again once; so again, the ear stops splitting and names speakers by
//! voice alone, as before ([`Pace`]).

use sherpa_onnx::{OnlineSpeakerDiarization, OnlineSpeakerDiarizationConfig};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};
use std::path::Path;

/// Under `models`, as `fetch voice` and the packages put it.
pub const MODEL: &str = "speaker/nemotron-3-diarization.int8.onnx";

/// How long after a moment its speakers are known, as NVIDIA's settings put it: encoder frames per step and
/// frames looked ahead. A sentence is heard once this much has passed after it; the detector's own pause
/// already covers part of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Latency {
    /// 1.04 s, the most accurate.
    Slow,
    /// 0.64 s.
    Medium,
    /// 0.32 s, about three times the work of `Slow`.
    Fast,
    /// 1.76 s: steps twice as long as `Slow`'s, so the model runs half as often.
    Long,
}

impl Latency {
    fn frames(self) -> (i32, i32) {
        match self {
            Self::Slow => (9, 4),
            Self::Medium => (6, 2),
            Self::Fast => (3, 1),
            Self::Long => (18, 4),
        }
    }
}

/// A speaker slot counts as talking above this.
const ACTIVE: f32 = 0.5;
/// A run shorter than this, in frames of 80 ms, is a flicker and goes to its neighbour.
const MIN_RUN: usize = 3;
/// Someone talking under a piece for this many frames, 0.32 s, counts as speaking at the same time.
const MIN_ALSO: usize = 4;

/// A piece of a sentence, split where the speaker changes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Piece {
    /// Its first sample, counted from the sentence's start, and its length.
    pub from: usize,
    pub len: usize,
    /// The slot speaking it, if anyone was heard.
    pub slot: Option<usize>,
    /// Other slots heard talking at the same time.
    pub also: Vec<usize>,
}

impl Drop for Turns {
    /// Stop the model's thread and wait for it to end, so the model (C++, ONNX Runtime) is freed on it here, never
    /// left running while the process exits and its runtime is torn down under it (macOS: "mutex lock failed",
    /// SIGABRT). `stop` makes it drop what is queued; giving up the sender wakes it if it waits for an ask. At most
    /// the one ask under way is finished first. A model that stopped answering is not waited for, as ever.
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        drop(std::mem::replace(&mut self.ask, channel().0));
        if let Some(worker) = self.worker.take() {
            if !self.stalled {
                let _ = worker.join();
            }
        }
    }
}

/// Where the stretches of input the model heard came from: the model's samples follow one another, the
/// ear's have gaps where it heard silence.
#[derive(Debug, Default)]
pub(crate) struct Timeline {
    /// Each stretch's first sample in the ear's input and in the model's, and its length.
    runs: VecDeque<(usize, usize, usize)>,
    /// Samples the model has heard.
    fed: usize,
}

impl Timeline {
    /// The model hears `len` more samples, from the ear's sample `at` on.
    pub(crate) fn push(&mut self, at: usize, len: usize) {
        match self.runs.back_mut() {
            Some(run) if run.0 + run.2 == at => run.2 += len,
            _ => self.runs.push_back((at, self.fed, len)),
        }
        self.fed += len;
    }

    /// The ear's sample after the last one the model heard.
    pub(crate) fn end(&self) -> Option<usize> {
        self.runs.back().map(|run| run.0 + run.2)
    }

    /// The model's sample for the ear's: in a gap, the first heard after it.
    pub(crate) fn to_model(&self, ear: usize) -> usize {
        for &(at, model, len) in &self.runs {
            if ear < at {
                return model;
            }
            if ear < at + len {
                return model + (ear - at);
            }
        }
        self.fed
    }

    /// The ear's sample for the model's; past what it heard, the ear's sample after it.
    pub(crate) fn to_ear(&self, model: usize) -> usize {
        for &(at, start, len) in &self.runs {
            if model < start + len {
                return at + model.saturating_sub(start);
            }
        }
        self.end().unwrap_or(0)
    }

    /// Stretches that ended before the model's sample `model` are no longer needed.
    pub(crate) fn forget_before(&mut self, model: usize) {
        while self.runs.len() > 1 && self.runs[0].1 + self.runs[0].2 <= model {
            self.runs.pop_front();
        }
    }
}

/// What the ear asks of the model's thread.
enum Ask {
    Hear(Vec<f32>),
    /// The input ended: give out the frames still held back.
    Finish,
    /// Start a new stream.
    Reset,
}

/// What the model's thread gives back for each [`Ask`].
struct Answer {
    /// Which stream it belongs to, counting resets.
    generation: usize,
    first_frame: usize,
    probs: Vec<f32>,
    /// Audio heard and the time it took, in seconds.
    heard: f64,
    took: f64,
    /// Audio dropped unheard, to catch up ([`Turns::catch_up`]): it says nothing of the model's pace.
    skipped: bool,
}

/// The model runs on a thread of its own, so the recognizers never wait for it. `None` if the system gives
/// no thread: the ear then hears without it. Once `stop` is set, what is still queued is dropped; the thread ends,
/// freeing the model, when `stop` is set or the sender is gone ([`Turns`]' drop joins it).
fn spawn(model: OnlineSpeakerDiarization, stop: Arc<AtomicBool>, skip_to: Arc<AtomicUsize>) -> Option<(Sender<Ask>, Receiver<Answer>, thread::JoinHandle<()>)> {
    let (ask, asked) = channel::<Ask>();
    let (answer, answers) = channel::<Answer>();
    let rate = f64::from(model.sample_rate());
    let worker = thread::Builder::new()
        .name("diarization".into())
        .spawn(move || {
            let mut model = model;
            let mut generation = 0;
            for ask in asked {
                if stop.load(Ordering::SeqCst) {
                    return;
                }
                let began = Instant::now();
                // Audio queued for a stream since given up on, to catch up: dropped, but answered for, so what is
                // waiting is still counted right.
                if let Ask::Hear(samples) = &ask {
                    if generation < skip_to.load(Ordering::Relaxed) {
                        let heard = samples.len() as f64 / rate;
                        if answer.send(Answer { generation, first_frame: 0, probs: vec![], heard, took: 0.0, skipped: true }).is_err() {
                            return;
                        }
                        continue;
                    }
                }
                let heard = match ask {
                    Ask::Hear(samples) => {
                        model.accept_waveform(&samples);
                        samples.len() as f64 / rate
                    }
                    Ask::Finish => {
                        model.input_finished();
                        0.0
                    }
                    Ask::Reset => {
                        model.reset();
                        generation += 1;
                        0.0
                    }
                };
                let got = model.frames();
                let took = began.elapsed().as_secs_f64();
                if answer.send(Answer { generation, first_frame: got.first_frame, probs: got.probs, heard, took, skipped: false }).is_err() {
                    return;
                }
            }
        })
        .map_err(|e| eprintln!("no thread for the diarization model: {e}"))
        .ok()?;
    Some((ask, answers, worker))
}

/// The model is too slow for this machine when, over this much audio, it took more than `TOO_SLOW` of its
/// length: with the recognizers on the same processor, it would fall ever further behind. A minute and a half, so a
/// while of something else taking the processor (the board model loading) is caught up on instead ([`Turns::behind`]).
const JUDGED_OVER: f64 = 90.0;
const TOO_SLOW: f64 = 0.8;
/// More audio than this waiting for the model, in seconds, is dropped to catch up: the queue must not grow
/// while the pace above is still being judged.
const BACKLOG: f64 = 10.0;
/// What to do about the model's pace, from the last whole stretch judged ([`Pacing`]) and the audio waiting for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Pace {
    /// Nothing piling up: go on, even past `TOO_SLOW`, as the queue says it still keeps up.
    Keeps,
    /// Behind, as while the board model loads: catch up ([`Turns::catch_up`]), as ever.
    Behind,
    /// Too slow over a whole stretch and behind, the first time: catch up, and judge the pace again over a stretch of
    /// its own ([`Turns::catch_up_and_judge_again`]).
    SlowBehind,
    /// Too slow over a whole stretch and behind again, on a stretch judged after the first, with none judged keeping up
    /// between: stop telling speakers apart, so a model that cannot keep up is not caught up on for ever.
    GiveUp,
}

/// The model's pace lately: the audio it heard and the time it took, over the last [`JUDGED_OVER`] s of it, with their
/// sums kept as they come and go, so judging it never walks the stretch. A 40 min meeting on 3.9 CPUs once gave up at
/// 1646.5 s, just past `TOO_SLOW` with nothing piling up (2026-12-19): too slow now ends it only when it is behind too,
/// twice, over stretches judged apart.
#[derive(Default)]
pub(crate) struct Pacing {
    stretch: VecDeque<(f64, f64)>,
    heard: f64,
    took: f64,
    /// Answers to streams before this one are not counted ([`Pacing::judge_again`]): what the model was still hearing
    /// of the stream left behind is no part of the stretch judged anew.
    from_generation: usize,
    /// Judged too slow and behind once, with no whole stretch judged keeping up since.
    judged_again: bool,
}

impl Pacing {
    /// An answer to stream `generation`, for `heard` s of audio, which took `took` s.
    fn note(&mut self, generation: usize, heard: f64, took: f64) {
        if heard <= 0.0 || generation < self.from_generation {
            return;
        }
        self.stretch.push_back((heard, took));
        self.heard += heard;
        self.took += took;
        while let Some(&(h, t)) = self.stretch.front() {
            if self.heard - h <= JUDGED_OVER {
                break;
            }
            self.stretch.pop_front();
            self.heard -= h;
            self.took -= t;
        }
    }

    /// Whether, over a whole stretch, the model took more than `TOO_SLOW` of the audio's length.
    fn too_slow(&self) -> bool {
        self.heard >= JUDGED_OVER && self.took > self.heard * TOO_SLOW
    }

    /// What to do, `behind` being whether too much waits for the model. A whole stretch judged keeping up gives back
    /// the look again.
    fn verdict(&mut self, behind: bool) -> Pace {
        let slow = self.too_slow();
        if self.heard >= JUDGED_OVER && !slow {
            self.judged_again = false;
        }
        match (slow, behind) {
            (true, true) if self.judged_again => Pace::GiveUp,
            (true, true) => Pace::SlowBehind,
            (false, true) => Pace::Behind,
            (_, false) => Pace::Keeps,
        }
    }

    /// Judge the pace again from nothing, over answers to `generation` and later streams only.
    fn judge_again(&mut self, generation: usize) {
        self.judged_again = true;
        self.stretch.clear();
        self.heard = 0.0;
        self.took = 0.0;
        self.from_generation = generation;
    }
}

/// Waiting at every step, as measuring does, gives up after this: a model that stopped answering must not
/// hang a run.
const STALLED: Duration = Duration::from_secs(60);

pub(crate) struct Turns {
    ask: Sender<Ask>,
    answers: Receiver<Answer>,
    /// Tells the model's thread to drop what is queued and end, when this is dropped.
    stop: Arc<AtomicBool>,
    /// The model's thread, joined when this is dropped.
    worker: Option<thread::JoinHandle<()>>,
    /// Audio queued for streams before this one is dropped unheard ([`Turns::catch_up`]).
    skip_to: Arc<AtomicUsize>,
    /// Samples sent and samples answered for, to see how much waits for the model.
    sent: usize,
    answered_samples: usize,
    rate: f64,
    /// The model stopped answering while waited for.
    stalled: bool,
    /// Asks sent and answers taken: when they match, the model has heard everything it was given.
    asked: usize,
    answered: usize,
    timeline: Timeline,
    /// Each frame's speaker probabilities, from frame `first` on.
    frames: VecDeque<Vec<f32>>,
    first: usize,
    /// Samples per frame.
    shift: usize,
    /// How many times the stream restarted. Slots after a restart may be other people, so they are
    /// numbered on from the ones before.
    generation: usize,
    width: usize,
    /// Audio heard and time taken lately, to tell whether this machine keeps up.
    pacing: Pacing,
    /// Samples sent before the last catch-up: dropped, so not waiting, however late their answers come.
    dropped: usize,
    /// Where a stream begun to catch up goes on from, in the ear's samples, until it is given audio: where the one
    /// given up on had got to, so the ear does not feed it the same sentence again from its start.
    caught_up_at: Option<usize>,
}

impl Turns {
    pub(crate) fn load(models: &Path, latency: Latency) -> Option<Self> {
        let path = models.join(MODEL);
        crate::model_file(&path)?;
        let (chunk_length, chunk_right_context) = latency.frames();
        let config = OnlineSpeakerDiarizationConfig {
            model: Some(path.to_string_lossy().into_owned()),
            num_threads: 2,
            chunk_length,
            chunk_right_context,
            ..Default::default()
        };
        let model = OnlineSpeakerDiarization::create(&config)?;
        let shift = (model.frame_shift() * model.sample_rate() as f32).round() as usize;
        let width = usize::try_from(model.num_speakers()).unwrap_or(4).max(1);
        let rate = f64::from(model.sample_rate());
        let stop = Arc::new(AtomicBool::new(false));
        let skip_to = Arc::new(AtomicUsize::new(0));
        let (ask, answers, worker) = spawn(model, stop.clone(), skip_to.clone())?;
        Some(Self { ask, answers, stop, worker: Some(worker), skip_to, sent: 0, answered_samples: 0, rate, stalled: false, asked: 0, answered: 0, timeline: Timeline::default(), frames: VecDeque::new(), first: 0, shift: shift.max(1), generation: 0, width, pacing: Pacing::default(), dropped: 0, caught_up_at: None })
    }

    fn send(&mut self, ask: Ask) {
        if self.ask.send(ask).is_ok() {
            self.asked += 1;
        }
    }

    /// Turns with no model behind them: the test answers the asks itself, as the model's thread would.
    #[cfg(test)]
    fn answered_by_hand(ask: Sender<Ask>, answers: Receiver<Answer>, skip_to: Arc<AtomicUsize>, rate: f64) -> Self {
        Self { ask, answers, stop: Arc::default(), worker: None, skip_to, sent: 0, answered_samples: 0, rate, stalled: false, asked: 0, answered: 0, timeline: Timeline::default(), frames: VecDeque::new(), first: 0, shift: 160, generation: 0, width: 4, pacing: Pacing::default(), dropped: 0, caught_up_at: None }
    }

    /// Hear `samples`, which begin at the ear's sample `at`.
    pub(crate) fn accept(&mut self, at: usize, samples: &[f32]) {
        self.timeline.push(at, samples.len());
        self.sent += samples.len();
        self.send(Ask::Hear(samples.to_vec()));
    }

    /// The ear's sample after the last one heard; just after catching up, after the last one given up on.
    pub(crate) fn heard_until(&self) -> Option<usize> {
        self.timeline.end().or(self.caught_up_at)
    }

    /// The input ended: the frames still held back come out, and this waits for them.
    pub(crate) fn finish(&mut self) {
        self.send(Ask::Finish);
        self.take(true);
    }

    /// Begin a new stream, once everything heard so far was given out.
    pub(crate) fn restart(&mut self) {
        self.send(Ask::Reset);
        self.caught_up_at = None;
        self.timeline = Timeline::default();
        self.frames.clear();
        self.first = 0;
        self.generation += 1;
    }

    /// Fallen behind for a moment, as while the board model loads and takes the processor: drop the audio still
    /// queued for the model and begin a new stream, rather than stop telling speakers apart for the rest of the
    /// meeting. The new stream's slots are numbered on from the old ones', and named again as their voices are known.
    pub(crate) fn catch_up(&mut self) {
        // Everything sent so far is dropped: the model's thread answers it unheard, and it no longer counts as waiting.
        // The new stream goes on from where the ear is, not from the start of the sentence it is in.
        let at = self.heard_until();
        self.dropped = self.sent;
        self.skip_to.store(self.generation + 1, Ordering::Relaxed);
        self.restart();
        self.caught_up_at = at;
    }

    /// Audio sent and not yet answered for, in samples, less what was dropped to catch up: answers come in the order
    /// asked, so all those of the audio dropped come before any of what was sent since, which alone waits.
    fn queued(&self) -> usize {
        self.sent.saturating_sub(self.answered_samples.max(self.dropped))
    }

    /// Take the frames the model has given back; with `wait`, until it has heard everything asked.
    pub(crate) fn take(&mut self, wait: bool) {
        loop {
            let answer = if wait && self.answered < self.asked {
                match self.answers.recv_timeout(STALLED) {
                    Ok(a) => a,
                    Err(_) => {
                        self.stalled = true;
                        return;
                    }
                }
            } else {
                match self.answers.try_recv() {
                    Ok(a) => a,
                    Err(_) => return,
                }
            };
            self.answered += 1;
            self.answered_samples += (answer.heard * self.rate).round() as usize;
            if !answer.skipped {
                self.pacing.note(answer.generation, answer.heard, answer.took);
            }
            if answer.generation != self.generation || answer.probs.is_empty() {
                continue;
            }
            if self.frames.is_empty() {
                self.first = answer.first_frame;
            }
            self.frames.extend(answer.probs.chunks(self.width).map(<[f32]>::to_vec));
        }
    }

    /// What to do about the model's pace now ([`Pace`]), without walking anything.
    pub(crate) fn pace(&mut self) -> Pace {
        let behind = self.behind();
        self.pacing.verdict(behind)
    }

    /// Too slow and behind the first time: catch up, as when behind, and judge the pace again over the new stream.
    pub(crate) fn catch_up_and_judge_again(&mut self) {
        self.catch_up();
        self.pacing.judge_again(self.generation);
    }

    /// For the diagnostic log, numbers only, worked out only for it: audio waiting for the model (s), the audio its
    /// pace is judged over (s), the time taken as a share of that, and whether it is being judged again.
    pub(crate) fn pace_seen(&self) -> (f64, f64, f64, bool) {
        let p = &self.pacing;
        let queued = self.queued() as f64 / self.rate;
        let r = |x: f64| (x * 1000.0).round() / 1000.0;
        (r(queued), r(p.heard), r(if p.heard > 0.0 { p.took / p.heard } else { 0.0 }), p.judged_again)
    }

    /// Whether too much audio waits for the model, as when something else took the processor for a while: it catches
    /// up ([`Turns::catch_up`]) rather than let the queue grow.
    pub(crate) fn behind(&self) -> bool {
        self.queued() as f64 / self.rate > BACKLOG
    }

    /// Whether the model stopped answering while waited for.
    pub(crate) fn stalled(&self) -> bool {
        self.stalled
    }

    /// Every sample of the ear's before this has its speakers known, or was never to be heard. `now` is
    /// the ear's sample after the last it was given.
    pub(crate) fn known_until(&self, now: usize) -> usize {
        let known = (self.first + self.frames.len()) * self.shift;
        if known >= self.timeline.fed { now } else { self.timeline.to_ear(known) }
    }

    /// Frames ending before the ear's sample `sample` are no longer needed.
    pub(crate) fn forget_before(&mut self, sample: usize) {
        let model = self.timeline.to_model(sample);
        let frame = model / self.shift;
        while self.first < frame && !self.frames.is_empty() {
            self.frames.pop_front();
            self.first += 1;
        }
        self.timeline.forget_before(self.first * self.shift);
    }

    /// Where the `len` samples from the ear's sample `start` change hands: pieces holding every sample of them once,
    /// in order ([`whole_sentence`]). One piece with no slot when nobody was heard.
    pub(crate) fn split(&self, start: usize, len: usize) -> Vec<Piece> {
        let offset = self.generation * self.width;
        let numbered = |pieces: Vec<Piece>| pieces.into_iter().map(|p| Piece { slot: p.slot.map(|s| s + offset), also: p.also.iter().map(|s| s + offset).collect(), ..p }).collect();
        let whole = |rows: &[&[f32]]| {
            let slot = main_speaker(rows);
            Piece { from: 0, len, slot, also: also_speaking(rows, slot) }
        };
        let (ear_start, end) = (start, self.timeline.to_model(start + len));
        let start = self.timeline.to_model(start);
        if end <= start {
            return vec![whole(&[])];
        }
        let from = start / self.shift;
        let to = end.div_ceil(self.shift);
        let rows: Vec<&[f32]> = (from..to).filter_map(|f| f.checked_sub(self.first).and_then(|i| self.frames.get(i))).map(Vec::as_slice).collect();
        // Frames already forgotten or not yet known leave the sentence whole.
        if rows.len() != to - from {
            return numbered(vec![whole(&rows)]);
        }
        let pieces = changes(&rows);
        let edge = |frame: usize| self.timeline.to_ear((from + frame) * self.shift).saturating_sub(ear_start).min(len);
        let heard: Vec<Piece> = pieces.iter().map(|&(a, b, slot)| Piece { from: edge(a), len: edge(b) - edge(a), slot, also: also_speaking(&rows[a..b], slot) }).filter(|p| p.len > 0).collect();
        if heard.is_empty() {
            return numbered(vec![whole(&rows)]);
        }
        numbered(whole_sentence(heard, len))
    }
}

/// The pieces the model heard of a sentence `len` samples long, in order, made to hold all of it, each sample once:
/// what it did not hear at the start or the end goes with the piece next to it, as no change of speaker was heard
/// there (a stream begun again mid-sentence to catch up, 54cb407, heard only its end; nor is the quiet before speech
/// given to it), and a piece too short to read ([`crate::MIN_PIECE`]) goes with the one before it, or after it when it
/// is first. Diarization only says who: what the recognizer is given of the sentence is all of it.
fn whole_sentence(mut heard: Vec<Piece>, len: usize) -> Vec<Piece> {
    let last = heard.len().saturating_sub(1);
    let mut at = 0;
    for (i, p) in heard.iter_mut().enumerate() {
        let end = if i == last { len } else { (p.from + p.len).max(at) };
        (p.from, p.len) = (at, end - at);
        at = end;
    }
    let mut out: Vec<Piece> = vec![];
    for mut p in heard.into_iter().filter(|p| p.len > 0) {
        match out.last_mut() {
            Some(prev) if p.len < crate::MIN_PIECE => {
                prev.len += p.len;
                p.also.retain(|s| Some(*s) != prev.slot && !prev.also.contains(s));
                prev.also.extend(p.also);
            }
            Some(prev) if prev.len < crate::MIN_PIECE => {
                p.from = prev.from;
                p.len += prev.len;
                let before = std::mem::take(&mut prev.also);
                p.also.extend(before.into_iter().filter(|s| Some(*s) != p.slot));
                p.also.sort_unstable();
                p.also.dedup();
                *prev = p;
            }
            _ => out.push(p),
        }
    }
    out
}

/// The slot talking most over these frames.
fn main_speaker(rows: &[&[f32]]) -> Option<usize> {
    let width = rows.first()?.len();
    let talk: Vec<usize> = (0..width).map(|s| rows.iter().filter(|r| r[s] > ACTIVE).count()).collect();
    talk.iter().enumerate().filter(|(_, n)| **n > 0).max_by_key(|(_, n)| **n).map(|(s, _)| s)
}

/// The slots other than `slot` heard talking for `MIN_ALSO` frames or more of these.
fn also_speaking(rows: &[&[f32]], slot: Option<usize>) -> Vec<usize> {
    let width = rows.first().map_or(0, |r| r.len());
    (0..width).filter(|&s| Some(s) != slot && rows.iter().filter(|r| r[s] > ACTIVE).count() >= MIN_ALSO).collect()
}

/// The turns in a run of frames, as (first frame, end frame, slot). A change of speaker becomes a cut only
/// once the one before has stopped: someone heard under another's voice stays in that person's piece.
pub(crate) fn changes(rows: &[&[f32]]) -> Vec<(usize, usize, Option<usize>)> {
    let n = rows.len();
    let loudest = |r: &[f32]| r.iter().enumerate().filter(|(_, p)| **p > ACTIVE).max_by(|a, b| a.1.total_cmp(b.1)).map(|(s, _)| s);
    let mut label: Vec<Option<usize>> = rows.iter().map(|r| loudest(r)).collect();
    let Some(first) = label.iter().flatten().next().copied() else {
        return vec![(0, n, None)];
    };
    // Pauses belong to whoever spoke before them.
    let mut last = first;
    for l in &mut label {
        last = l.unwrap_or(last);
        *l = Some(last);
    }
    let label: Vec<usize> = label.into_iter().flatten().collect();

    let mut runs: Vec<(usize, usize, usize)> = vec![];
    for (i, &who) in label.iter().enumerate() {
        match runs.last_mut() {
            Some(run) if run.2 == who => run.1 = i + 1,
            _ => runs.push((i, i + 1, who)),
        }
    }
    // Flickers join the run before them, or the next when they come first.
    let mut kept: Vec<(usize, usize, usize)> = vec![];
    for run in runs {
        match kept.last_mut() {
            Some(prev) if run.1 - run.0 < MIN_RUN => prev.1 = run.1,
            Some(prev) if prev.2 == run.2 => prev.1 = run.1,
            _ => kept.push(run),
        }
    }
    if kept.len() > 1 && kept[0].1 - kept[0].0 < MIN_RUN {
        let head = kept.remove(0);
        kept[0].0 = head.0;
    }

    // At each change, the cut waits for the speaker before to stop; if they never do, the next run was
    // said under their voice and stays theirs.
    let mut pieces: Vec<(usize, usize, usize)> = vec![];
    for run in kept {
        let Some(prev) = pieces.last_mut() else {
            pieces.push(run);
            continue;
        };
        if prev.2 == run.2 {
            prev.1 = run.1;
            continue;
        }
        let still = (run.0..run.1).take_while(|&f| rows[f][prev.2] > ACTIVE).count();
        let cut = run.0 + still;
        if run.1 - cut < MIN_RUN {
            prev.1 = run.1;
        } else {
            prev.1 = cut;
            pieces.push((cut, run.1, run.2));
        }
    }
    pieces.into_iter().map(|(a, b, who)| (a, b, Some(who))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Dropping the turns ends the model's thread before the drop returns, so the model is freed then, not left
    /// running at the process's exit: while it waits for an ask (woken by the sender going), and with 20 s of
    /// audio queued (dropped, not heard). The thread holds `skip_to`; only this test's copy is left once it ended.
    /// Needs the voice models (ALCYO_VOICE_DIR), as CI has them.
    #[test]
    fn dropping_the_turns_ends_the_models_thread() {
        let Some(dir) = std::env::var_os("ALCYO_VOICE_DIR").map(std::path::PathBuf::from) else { return };
        let turns = Turns::load(&dir, Latency::Long).expect("the diarization model loads");
        let held = turns.skip_to.clone();
        drop(turns);
        assert_eq!(Arc::strong_count(&held), 1, "waiting for an ask, it ended");
        let mut turns = Turns::load(&dir, Latency::Long).expect("the diarization model loads");
        let held = turns.skip_to.clone();
        let second = vec![0.0_f32; 16_000];
        for _ in 0..20 {
            turns.send(Ask::Hear(second.clone()));
        }
        drop(turns);
        assert_eq!(Arc::strong_count(&held), 1, "with audio queued, it ended");
    }

    /// Turns that heard the ear's samples `heard` (each a stretch: first sample, length), whose frames say `who` spoke
    /// (a slot, or nobody), frame by frame, as the model gives them.
    fn heard_as(heard: &[(usize, usize)], who: &[Option<usize>]) -> Turns {
        let (ask, _asked) = channel::<Ask>();
        let (_answer, answers) = channel::<Answer>();
        let mut turns = Turns::answered_by_hand(ask, answers, Arc::default(), 16_000.0);
        for &(at, len) in heard {
            turns.timeline.push(at, len);
        }
        assert_eq!(turns.timeline.fed, who.len() * turns.shift, "a frame for every 10 ms heard");
        turns.frames = who.iter().map(|w| (0..turns.width).map(|s| if Some(s) == *w { 0.9 } else { 0.0 }).collect()).collect();
        turns
    }

    /// The pieces of the sentence of `len` samples from `start`, as (from, len, slot), checked to hold every sample of
    /// it once, in order, and none too short to read unless the sentence is.
    fn pieces(turns: &Turns, start: usize, len: usize) -> Vec<(usize, usize, Option<usize>)> {
        let got = turns.split(start, len);
        let mut at = 0;
        for p in &got {
            assert_eq!(p.from, at, "no gap, no overlap: {got:?}");
            assert!(p.len >= crate::MIN_PIECE || got.len() == 1, "a piece too short to read: {got:?}");
            at += p.len;
        }
        assert_eq!(at, len, "every sample of the sentence, to its end: {got:?}");
        got.iter().map(|p| (p.from, p.len, p.slot)).collect()
    }

    /// A sentence the model heard only part of keeps all of it for the recognizer, its unheard start or end with the
    /// piece next to it, and a change of speaker where it was heard: the start not heard after catching up mid-sentence
    /// (54cb407, the CI's 10 sentences reading with whole ones missing), with a change after; the end not heard yet when
    /// all is given out; none of it heard; and pieces too short to read, which were left out, kept with their neighbour.
    #[test]
    fn a_sentence_heard_in_part_is_given_whole_with_its_changes() {
        let one = |slot: usize, frames: usize| vec![Some(slot); frames];
        // Heard whole, one change halfway: cut there, as before.
        let t = heard_as(&[(0, 32_000)], &[one(0, 100), one(1, 100)].concat());
        assert_eq!(pieces(&t, 0, 32_000), [(0, 16_000, Some(0)), (16_000, 16_000, Some(1))]);
        // A new stream from 0.5 s in, mid-sentence: the first half second goes with the first speaker heard.
        let t = heard_as(&[(8_000, 24_000)], &one(0, 150));
        assert_eq!(pieces(&t, 0, 32_000), [(0, 32_000, Some(0))]);
        let t = heard_as(&[(8_000, 24_000)], &[one(0, 75), one(1, 75)].concat());
        assert_eq!(pieces(&t, 0, 32_000), [(0, 20_000, Some(0)), (20_000, 12_000, Some(1))]);
        // Its last half second not heard yet, the input ended: it goes with the last speaker heard.
        let t = heard_as(&[(0, 24_000)], &[one(0, 75), one(1, 75)].concat());
        assert_eq!(pieces(&t, 0, 32_000), [(0, 12_000, Some(0)), (12_000, 20_000, Some(1))]);
        // A stretch in the middle the model was not given (a gap in what it heard): still each sample once.
        let t = heard_as(&[(0, 8_000), (16_000, 16_000)], &[one(0, 50), one(1, 100)].concat());
        assert_eq!(pieces(&t, 0, 32_000), [(0, 16_000, Some(0)), (16_000, 16_000, Some(1))]);
        // None of it heard, the stream begun after it: whole, nobody named.
        let t = heard_as(&[(40_000, 16_000)], &one(0, 100));
        assert_eq!(pieces(&t, 0, 32_000), [(0, 32_000, None)]);
        // Under a quarter second of another voice at the end, or at the start: kept, with its neighbour.
        let t = heard_as(&[(0, 32_000)], &[one(0, 190), one(1, 10)].concat());
        assert_eq!(pieces(&t, 0, 32_000), [(0, 32_000, Some(0))]);
        let t = heard_as(&[(0, 32_000)], &[one(1, 10), one(0, 190)].concat());
        assert_eq!(pieces(&t, 0, 32_000), [(0, 32_000, Some(0))]);
        // Heard from 1.9 s of 2 s: the tenth of a second heard is too short to stand alone, and all of it is read.
        let t = heard_as(&[(30_400, 1_600)], &[one(0, 5), one(1, 5)].concat());
        assert_eq!(pieces(&t, 0, 32_000), [(0, 32_000, Some(0))]);
        // A sentence shorter than a piece may be, as it was heard, whole.
        let t = heard_as(&[(0, 3_200)], &one(2, 20));
        assert_eq!(pieces(&t, 0, 3_200), [(0, 3_200, Some(2))]);
    }

    /// Answers of 1 s each to stream `generation`, each taking `share` of a second.
    fn answers(p: &mut Pacing, generation: usize, share: f64, seconds: usize) {
        for _ in 0..seconds {
            p.note(generation, 1.0, share);
        }
    }

    /// The pace as answers come: just past TOO_SLOW with nothing piling up goes on (the 40 min meeting given up at
    /// 1646.5 s with no "behind"); too slow and behind is caught up on and judged again over a stretch of its own, the
    /// old stream's late answers left out; a whole stretch keeping up gives that look back; and too slow and behind
    /// on a second stretch of its own is given up. Behind alone catches up as before.
    #[test]
    fn too_slow_is_judged_again_once_and_a_stretch_keeping_up_gives_that_back() {
        let mut p = Pacing::default();
        answers(&mut p, 0, 0.9, 60);
        assert_eq!(p.verdict(true), Pace::Behind, "60 s is not a whole stretch: behind only");
        answers(&mut p, 0, 0.9, 40);
        assert_eq!(p.verdict(false), Pace::Keeps, "too slow, nothing piling up: goes on");
        assert_eq!(p.verdict(true), Pace::SlowBehind, "too slow and behind: judged again");
        p.judge_again(1);
        answers(&mut p, 0, 5.0, 120);
        assert_eq!(p.verdict(true), Pace::Behind, "the old stream's late answers judge nothing");
        answers(&mut p, 1, 0.95, 60);
        assert_eq!(p.verdict(true), Pace::Behind, "the new stretch is not whole yet");
        answers(&mut p, 1, 0.5, 100);
        assert_eq!(p.verdict(false), Pace::Keeps, "a whole stretch keeping up");
        answers(&mut p, 1, 0.95, 100);
        assert_eq!(p.verdict(true), Pace::SlowBehind, "keeping up in between gave the look back");
        p.judge_again(2);
        answers(&mut p, 2, 0.95, 100);
        assert_eq!(p.verdict(false), Pace::Keeps, "too slow again, nothing piling up: goes on");
        assert_eq!(p.verdict(true), Pace::GiveUp, "too slow and behind on a second stretch of its own: given up");
        let mut q = Pacing::default();
        answers(&mut q, 0, 0.1, 100);
        assert_eq!(q.verdict(true), Pace::Behind, "behind alone catches up as before");
    }

    /// One sentence 270 s long, the model hearing at half the speed the audio comes, as on 04e880f under a load of
    /// 1.35 cores: 10 s waited at 30.5 s, then "behind, catching up" at every 32 ms window (136 times), and 231.6 s
    /// waited by 142.8 s. Each window is fed as the ear feeds it ([`crate::turns_from`]) and the asks are answered as
    /// the model's thread answers them, those of a stream given up on at once, unheard. Caught up on, the stream
    /// must go on from where the ear is, not from the sentence's start again, and the audio dropped, answered late,
    /// must not be counted as waiting: nothing is sent twice, and it is not caught up on two windows running.
    #[test]
    fn catching_up_sends_nothing_twice_nor_counts_what_it_dropped() {
        let rate = 16_000.0;
        let (ask, asked) = channel::<Ask>();
        let (answer, answers) = channel::<Answer>();
        let skip_to = Arc::new(AtomicUsize::new(0));
        let mut turns = Turns::answered_by_hand(ask, answers, skip_to.clone(), rate);
        let window = crate::VAD_WINDOW;
        let reply = |generation: usize, heard: f64, took: f64, skipped: bool| Answer { generation, first_frame: 0, probs: vec![], heard, took, skipped };
        let (mut fed, mut generation, mut catch_ups, mut caught_at) = (0, 0, 0, None);
        let mut queue: VecDeque<Ask> = VecDeque::new();
        for w in 1..=270 * 16_000 / window {
            fed += window;
            let from = crate::turns_from(turns.heard_until(), fed, 0, Some(0));
            if from < fed {
                turns.accept(from, &vec![0.0; fed - from]);
            }
            queue.extend(asked.try_iter());
            // A reset, and audio of a stream given up on, are answered at once; audio heard, one ask every other window.
            let mut heard_one = false;
            while let Some(next) = queue.pop_front() {
                match next {
                    Ask::Reset => {
                        generation += 1;
                        answer.send(reply(generation, 0.0, 0.0, false)).unwrap();
                    }
                    Ask::Hear(s) if generation < skip_to.load(Ordering::Relaxed) => answer.send(reply(generation, s.len() as f64 / rate, 0.0, true)).unwrap(),
                    Ask::Hear(s) if w % 2 == 0 && !heard_one => {
                        heard_one = true;
                        answer.send(reply(generation, s.len() as f64 / rate, 2.0 * s.len() as f64 / rate, false)).unwrap();
                    }
                    other => {
                        queue.push_front(other);
                        break;
                    }
                }
            }
            turns.take(false);
            assert!(turns.sent <= fed, "{} s sent to the model of {} s heard, at {} s", turns.sent as f64 / rate, fed as f64 / rate, fed as f64 / rate);
            if turns.behind() {
                assert_ne!(caught_at, Some(w - 1), "caught up on at two windows running, at {} s", fed as f64 / rate);
                turns.catch_up();
                catch_ups += 1;
                caught_at = Some(w);
            }
        }
        assert!(catch_ups > 0, "half the speed falls behind");
    }

    #[test]
    fn the_timeline_maps_across_the_silence_left_out() {
        let mut t = Timeline::default();
        t.push(1000, 500);
        t.push(1500, 500);
        t.push(5000, 1000);
        assert_eq!(t.runs.len(), 2);
        assert_eq!((t.to_model(1200), t.to_model(3000), t.to_model(5500), t.to_model(9000)), (200, 1000, 1500, 2000));
        assert_eq!((t.to_ear(200), t.to_ear(1000), t.to_ear(1999), t.to_ear(2000)), (1200, 5000, 5999, 6000));
        assert_eq!(t.end(), Some(6000));
        t.forget_before(1200);
        assert_eq!(t.runs.len(), 1);
        assert_eq!(t.to_ear(1500), 5500);
    }

    /// Frames from a pattern per slot: `#` talking, `.` not.
    fn frames(slots: &[&str]) -> Vec<Vec<f32>> {
        let n = slots[0].len();
        (0..n).map(|i| slots.iter().map(|s| if s.as_bytes()[i] == b'#' { 0.9 } else { 0.05 }).collect()).collect()
    }

    fn run(slots: &[&str]) -> Vec<(usize, usize, Option<usize>)> {
        let f = frames(slots);
        let rows: Vec<&[f32]> = f.iter().map(Vec::as_slice).collect();
        changes(&rows)
    }

    #[test]
    fn one_speaker_is_one_piece() {
        assert_eq!(run(&["##########", ".........."]), vec![(0, 10, Some(0))]);
    }

    #[test]
    fn nobody_heard_is_one_piece_without_a_speaker() {
        assert_eq!(run(&["......", "......"]), vec![(0, 6, None)]);
    }

    #[test]
    fn a_change_of_speaker_is_cut() {
        assert_eq!(run(&["######......", "......######"]), vec![(0, 6, Some(0)), (6, 12, Some(1))]);
    }

    #[test]
    fn a_short_answer_between_two_turns_gets_its_own_piece() {
        assert_eq!(
            run(&["######....######", "......####......"]),
            vec![(0, 6, Some(0)), (6, 10, Some(1)), (10, 16, Some(0))]
        );
    }

    #[test]
    fn a_voice_under_another_never_cuts_it() {
        // The second slot is louder for a moment, but the first never stops.
        let mut f = frames(&["################", "......####......"]);
        for row in &mut f[6..10] {
            row[1] = 0.95;
        }
        let rows: Vec<&[f32]> = f.iter().map(Vec::as_slice).collect();
        assert_eq!(changes(&rows), vec![(0, 16, Some(0))]);
    }

    #[test]
    fn a_voice_under_another_is_named_as_also_speaking() {
        let mut f = frames(&["################", "......####......", "..#............."]);
        for row in &mut f[6..10] {
            row[1] = 0.95;
        }
        let rows: Vec<&[f32]> = f.iter().map(Vec::as_slice).collect();
        // The third slot's one frame is a flicker, not someone speaking.
        assert_eq!(also_speaking(&rows, Some(0)), vec![1]);
        assert_eq!(also_speaking(&rows[..6], Some(0)), Vec::<usize>::new());
    }

    #[test]
    fn the_cut_waits_for_the_one_before_to_stop() {
        // They overlap for two frames; the cut comes where the first stops.
        let mut f = frames(&["########......", "......########"]);
        for row in &mut f[6..8] {
            row[1] = 0.95;
        }
        let rows: Vec<&[f32]> = f.iter().map(Vec::as_slice).collect();
        assert_eq!(changes(&rows), vec![(0, 8, Some(0)), (8, 14, Some(1))]);
    }

    #[test]
    fn flickers_and_pauses_do_not_cut() {
        assert_eq!(run(&["####.#####..####", "....#..........."]), vec![(0, 16, Some(0))]);
    }
}
