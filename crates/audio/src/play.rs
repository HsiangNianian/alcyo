//! A meeting's kept audio played back, for its replay: 16 kHz mono through the computer's output, at the
//! device's own rate and channels. Faster or slower, voices keep their pitch (see `stretch`). Without an output it
//! keeps time all the same, so the replay runs on.

use crate::stretch::Stretch;
use crate::SAMPLE_RATE;
use anyhow::{anyhow, Context, Result};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Instant;

/// Where playback is, in seconds, shared with the output's thread as the bits of an f64.
#[derive(Clone)]
struct Shared {
    at: Arc<AtomicU64>,
    playing: Arc<AtomicBool>,
    /// How fast it plays, as the bits of an f64: 1 as it was said.
    speed: Arc<AtomicU64>,
    /// A place to play from, in seconds, for the output's thread to take up: NaN when there is none.
    jump: Arc<AtomicU64>,
    /// Silenced: it goes on playing, unheard.
    muted: Arc<AtomicBool>,
}

impl Default for Shared {
    fn default() -> Self {
        Self { at: Arc::default(), playing: Arc::default(), speed: Arc::new(AtomicU64::new(1f64.to_bits())), jump: Arc::new(AtomicU64::new(f64::NAN.to_bits())), muted: Arc::default() }
    }
}

impl Shared {
    fn get(&self) -> f64 {
        f64::from_bits(self.at.load(Ordering::Relaxed))
    }

    fn set(&self, seconds: f64) {
        self.at.store(seconds.to_bits(), Ordering::Relaxed);
    }

    fn speed(&self) -> f64 {
        f64::from_bits(self.speed.load(Ordering::Relaxed))
    }
}

pub struct Player {
    shared: Shared,
    seconds: f64,
    /// The output, while there is one; it stops when this goes.
    _stream: Option<cpal::Stream>,
    /// Without an output, the time playing went on from, and where it was then.
    clock: Option<(Instant, f64)>,
}

impl Player {
    /// Ready to play `samples` from the start, paused.
    pub fn new(samples: Vec<f32>) -> Self {
        Self::shared(Arc::new(samples))
    }

    /// Ready to play samples shared with something else, as an import shares the recording it hears.
    pub fn shared(samples: Arc<Vec<f32>>) -> Self {
        let seconds = samples.len() as f64 / f64::from(SAMPLE_RATE);
        let shared = Shared::default();
        let stream = match open(samples, shared.clone()) {
            Ok(stream) => Some(stream),
            Err(e) => {
                eprintln!("no sound for the replay, which keeps time without it: {e:#}");
                None
            }
        };
        Self { shared, seconds, _stream: stream, clock: None }
    }

    /// Whether the sound is heard, or only its time kept.
    pub fn audible(&self) -> bool {
        self._stream.is_some()
    }

    pub fn seconds(&self) -> f64 {
        self.seconds
    }

    pub fn playing(&self) -> bool {
        if !self.shared.playing.load(Ordering::Relaxed) {
            return false;
        }
        if self._stream.is_none() && self.clock.is_some() && self.at() >= self.seconds {
            self.shared.playing.store(false, Ordering::Relaxed);
            self.shared.set(self.seconds);
            return false;
        }
        true
    }

    /// Where playback is, in seconds; it stops at the end.
    pub fn at(&self) -> f64 {
        let at = match self.clock {
            Some((since, from)) if self._stream.is_none() => from + since.elapsed().as_secs_f64() * self.shared.speed(),
            _ => self.shared.get(),
        };
        at.min(self.seconds)
    }

    pub fn play(&mut self) {
        if self.at() >= self.seconds {
            self.seek(0.0);
        }
        if self._stream.is_none() {
            self.clock = Some((Instant::now(), self.shared.get()));
        }
        self.shared.playing.store(true, Ordering::Relaxed);
    }

    pub fn pause(&mut self) {
        let at = self.at();
        self.shared.playing.store(false, Ordering::Relaxed);
        self.shared.set(at);
        self.clock = None;
    }

    /// Play faster or slower, from where it is, without a break: 2 is twice as fast, up to 32. Voices keep their
    /// pitch.
    pub fn set_speed(&mut self, speed: f64) {
        let at = self.at();
        self.shared.speed.store(speed.clamp(0.25, 32.0).to_bits(), Ordering::Relaxed);
        if self.clock.is_some() {
            self.clock = Some((Instant::now(), at));
        }
    }

    pub fn speed(&self) -> f64 {
        self.shared.speed()
    }

    /// Silence the sound, or let it be heard again, without stopping: the time goes on either way, so the sound
    /// comes back where the replay is. It fades over a few milliseconds rather than clicking.
    pub fn set_muted(&mut self, muted: bool) {
        self.shared.muted.store(muted, Ordering::Relaxed);
    }

    pub fn muted(&self) -> bool {
        self.shared.muted.load(Ordering::Relaxed)
    }

    pub fn seek(&mut self, seconds: f64) {
        let seconds = seconds.clamp(0.0, self.seconds);
        self.shared.set(seconds);
        self.shared.jump.store(seconds.to_bits(), Ordering::Relaxed);
        if self.clock.is_some() {
            self.clock = Some((Instant::now(), seconds));
        }
    }
}

/// What the output plays, a sample at a time at the device's rate: the recording stretched to the speed asked for,
/// at 16 kHz, read between two of its samples, and faded out while muted.
struct Out {
    samples: Arc<Vec<f32>>,
    shared: Shared,
    stretch: Stretch,
    before: f32,
    after: f32,
    between: f64,
    /// 16 kHz samples per device sample.
    step: f64,
    /// How loud it is now, 0 to 1, moving toward silence while muted and back.
    gain: f32,
    /// How far the gain moves in one device sample: the whole way in about 15 ms.
    fade: f32,
}

impl Out {
    fn new(samples: Arc<Vec<f32>>, shared: Shared, rate: f64) -> Self {
        let gain = if shared.muted.load(Ordering::Relaxed) { 0.0 } else { 1.0 };
        Self { samples, shared, stretch: Stretch::new(), before: 0.0, after: 0.0, between: 1.0, step: f64::from(SAMPLE_RATE) / rate, gain, fade: (1.0 / (0.015 * rate)) as f32 }
    }

    fn next(&mut self) -> f32 {
        let v = self.sound();
        let target = if self.shared.muted.load(Ordering::Relaxed) { 0.0 } else { 1.0 };
        self.gain = if self.gain < target { (self.gain + self.fade).min(target) } else { (self.gain - self.fade).max(target) };
        v * self.gain
    }

    /// The next sample at full loudness, moving the place on as it goes.
    fn sound(&mut self) -> f32 {
        let shared = &self.shared;
        if !shared.playing.load(Ordering::Relaxed) {
            return 0.0;
        }
        let rate16 = f64::from(SAMPLE_RATE);
        let jump = f64::from_bits(shared.jump.swap(f64::NAN.to_bits(), Ordering::Relaxed));
        if !jump.is_nan() {
            self.stretch.seek(jump * rate16);
            (self.before, self.after, self.between) = (0.0, 0.0, 1.0);
        }
        if self.stretch.position() >= self.samples.len() as f64 {
            shared.playing.store(false, Ordering::Relaxed);
            shared.set(self.samples.len() as f64 / rate16);
            return 0.0;
        }
        self.between += self.step;
        while self.between >= 1.0 {
            self.before = self.after;
            self.after = self.stretch.next(&self.samples, shared.speed());
            self.between -= 1.0;
        }
        shared.set(self.stretch.position() / rate16);
        self.before + (self.after - self.before) * self.between as f32
    }
}

/// The output stream, reading the samples at `shared`'s place while it says to play.
fn open(samples: Arc<Vec<f32>>, shared: Shared) -> Result<cpal::Stream> {
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    // The iPad's default session is muted by the Ring/Silent switch: a replay plays as listening would.
    #[cfg(target_os = "ios")]
    if let Err(e) = crate::listen::record_session() {
        eprintln!("replay sound: {e:#}");
    }
    let host = cpal::default_host();
    let device = host.default_output_device().context("no sound output")?;
    let supported = device.default_output_config()?;
    let channels = usize::from(supported.channels());
    let rate = f64::from(supported.sample_rate());
    let config = supported.config();
    let mut out = Out::new(samples, shared, rate);
    let mut next = move || out.next();
    let on_error = |e: cpal::Error| eprintln!("replay sound: {e}");
    let stream = match supported.sample_format() {
        cpal::SampleFormat::F32 => {
            device.build_output_stream::<f32, _, _>(
                config,
                move |data: &mut [f32], _| {
                    for frame in data.chunks_mut(channels) {
                        let v = next();
                        frame.fill(v);
                    }
                },
                on_error,
                None,
            )?
        }
        cpal::SampleFormat::I16 => {
            device.build_output_stream::<i16, _, _>(
                config,
                move |data: &mut [i16], _| {
                    for frame in data.chunks_mut(channels) {
                        let v = next();
                        frame.fill((v.clamp(-1.0, 1.0) * 32767.0) as i16);
                    }
                },
                on_error,
                None,
            )?
        }
        other => return Err(anyhow!("unsupported sample format {other:?}")),
    };
    stream.play()?;
    Ok(stream)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn without_sound_the_player_keeps_time() {
        let mut player = Player { shared: Shared::default(), seconds: 10.0, _stream: None, clock: None };
        assert_eq!(player.at(), 0.0);
        player.seek(4.0);
        assert_eq!(player.at(), 4.0);
        player.play();
        std::thread::sleep(std::time::Duration::from_millis(60));
        let at = player.at();
        assert!(at > 4.04 && at < 4.5, "{at}");
        player.pause();
        let held = player.at();
        std::thread::sleep(std::time::Duration::from_millis(30));
        assert_eq!(player.at(), held, "paused, it holds");
        player.seek(99.0);
        assert_eq!(player.at(), 10.0, "never past the end");
        // Twice as fast, the time kept runs twice as fast.
        player.seek(1.0);
        player.set_speed(2.0);
        player.play();
        std::thread::sleep(std::time::Duration::from_millis(100));
        let at = player.at();
        assert!(at > 1.18 && at < 1.6, "{at}");
        assert_eq!(player.speed(), 2.0);
    }

    #[test]
    fn muted_the_output_is_silent_and_time_goes_on() {
        let rate = 48_000.0;
        // A steady tone, loud throughout.
        let samples: Vec<f32> = (0..SAMPLE_RATE * 4).map(|i| 0.5 * (i as f32 * 0.2).sin()).collect();
        let mut player = Player { shared: Shared::default(), seconds: 4.0, _stream: None, clock: None };
        let mut out = Out::new(Arc::new(samples), player.shared.clone(), rate);
        player.shared.playing.store(true, Ordering::Relaxed);
        let loudest = |out: &mut Out, n: usize| (0..n).map(|_| out.next().abs()).fold(0.0f32, f32::max);
        assert!(loudest(&mut out, 4800) > 0.3, "heard");
        let before = player.at();
        player.set_muted(true);
        assert!(player.muted());
        // It fades out within 20 ms rather than stopping dead, then says nothing.
        let fading: Vec<f32> = (0..960).map(|_| out.next().abs()).collect();
        assert!(fading[..48].iter().any(|v| *v > 0.05), "not cut at once");
        assert_eq!(loudest(&mut out, 48_000), 0.0, "silent while muted");
        let after = player.at();
        assert!(after - before > 1.0, "the time went on: {before} → {after}");
        // Unmuted, it is heard again from where the time is.
        player.set_muted(false);
        assert!(loudest(&mut out, 4800) > 0.3, "heard again");
        assert!(player.at() > after);
        // Muted before the output began, it begins silent.
        player.set_muted(true);
        player.seek(0.0);
        let mut fresh = Out::new(out.samples.clone(), player.shared.clone(), rate);
        assert_eq!(loudest(&mut fresh, 4800), 0.0);
    }

    #[test]
    fn headless_player_clears_playing_when_it_reaches_the_end() {
        let mut player = Player { shared: Shared::default(), seconds: 0.05, _stream: None, clock: None };
        player.play();
        assert!(player.playing());
        std::thread::sleep(std::time::Duration::from_millis(80));
        assert!(!player.playing(), "playback must stop once it reaches the end");
        assert_eq!(player.at(), 0.05);
    }
}
