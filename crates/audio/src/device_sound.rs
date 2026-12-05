//! The iPad's own sound, as far as it can be worked out without one: from which iPadOS it can be heard, how a
//! piece of it as ScreenCaptureKit hands it over becomes mono samples, and when its silence is worth a word.
//! The capture itself is in sck.rs, which only builds for the iPad.

use std::time::{Duration, Instant};

/// The first iPadOS whose apps can hear what the iPad plays, through ScreenCaptureKit, without an extension.
pub const FIRST_IPADOS: u64 = 27;

/// Whether an iPad on this iPadOS (its major version) can hear its own sound, the framework being there.
pub fn allowed(major: u64, framework: bool) -> bool {
    major >= FIRST_IPADOS && framework
}

/// How a piece of sound is laid out, from its stream description: linear PCM only.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Format {
    pub rate: f64,
    pub channels: usize,
    pub bits: u32,
    pub float: bool,
    /// One buffer per channel, rather than the channels' samples side by side in one.
    pub planar: bool,
    pub big_endian: bool,
}

/// kAudioFormatLinearPCM, and its flags.
pub const LINEAR_PCM: u32 = u32::from_be_bytes(*b"lpcm");
const FLAG_FLOAT: u32 = 1;
const FLAG_BIG_ENDIAN: u32 = 2;
const FLAG_NON_INTERLEAVED: u32 = 32;

impl Format {
    /// From an AudioStreamBasicDescription's fields; None for anything but linear PCM this can read.
    pub fn of(rate: f64, format_id: u32, flags: u32, channels: u32, bits: u32) -> Option<Self> {
        let float = flags & FLAG_FLOAT != 0;
        let readable = match (float, bits) {
            (true, 32) | (false, 16) | (false, 32) => true,
            _ => false,
        };
        (format_id == LINEAR_PCM && readable && channels > 0 && rate > 0.0).then_some(Self {
            rate,
            channels: channels as usize,
            bits,
            float,
            planar: flags & FLAG_NON_INTERLEAVED != 0,
            big_endian: flags & FLAG_BIG_ENDIAN != 0,
        })
    }

    fn sample(&self, b: &[u8]) -> f32 {
        let word = |n: usize| -> [u8; 4] {
            let mut w = [0u8; 4];
            w[..n].copy_from_slice(&b[..n]);
            if self.big_endian {
                w[..n].reverse();
            }
            w
        };
        match (self.float, self.bits) {
            (true, _) => f32::from_le_bytes(word(4)),
            (false, 16) => {
                let w = word(2);
                f32::from(i16::from_le_bytes([w[0], w[1]])) / 32768.0
            }
            _ => i32::from_le_bytes(word(4)) as f32 / 2_147_483_648.0,
        }
    }
}

/// A piece as mono: the channels averaged, whether side by side in one buffer or one buffer each.
pub fn to_mono(format: &Format, buffers: &[&[u8]]) -> Vec<f32> {
    let width = (format.bits / 8) as usize;
    if format.planar {
        let channels: Vec<&[u8]> = buffers.iter().take(format.channels).copied().collect();
        let Some(frames) = channels.iter().map(|b| b.len() / width).min() else { return vec![] };
        let n = channels.len() as f32;
        (0..frames).map(|i| channels.iter().map(|b| format.sample(&b[i * width..])).sum::<f32>() / n).collect()
    } else {
        let Some(buffer) = buffers.first() else { return vec![] };
        let frame = width * format.channels;
        buffer.chunks_exact(frame).map(|f| f.chunks_exact(width).map(|s| format.sample(s)).sum::<f32>() / format.channels as f32).collect()
    }
}

/// Quieter than this is no sound: what an app whose sound is kept from recording gives, zeros.
const SOUND: f32 = 1e-4;

/// How long the iPad's sound may stay silent, from the start, before the person is told.
pub const HUSH_AFTER: Duration = Duration::from_secs(30);

/// Watches the iPad's sound for the silence of a meeting app that keeps its voices from being recorded (reported
/// with Zoom and Teams): nothing at all, or only zeros, for [`HUSH_AFTER`] from the start. Said once.
#[derive(Debug)]
pub struct Hush {
    since: Instant,
    heard: bool,
    told: bool,
}

impl Hush {
    pub fn new(now: Instant) -> Self {
        Self { since: now, heard: false, told: false }
    }

    /// A piece arrived.
    pub fn hear(&mut self, piece: &[f32]) {
        self.heard |= piece.iter().any(|s| s.abs() > SOUND);
    }

    pub fn heard(&self) -> bool {
        self.heard
    }

    /// Whether to say now that nothing has been heard: true once, when the time is up with nothing heard.
    pub fn tell(&mut self, now: Instant) -> bool {
        if self.heard || self.told || now.duration_since(self.since) < HUSH_AFTER {
            return false;
        }
        self.told = true;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ipad_s_sound_needs_ipados_27_and_the_framework() {
        assert!(!allowed(17, true));
        assert!(!allowed(26, true));
        assert!(allowed(27, true));
        assert!(allowed(28, true));
        assert!(!allowed(27, false), "no ScreenCaptureKit, no sound, whatever the version says");
    }

    #[test]
    fn only_linear_pcm_it_can_read_is_taken() {
        let float = Format::of(48_000.0, LINEAR_PCM, FLAG_FLOAT | FLAG_NON_INTERLEAVED, 2, 32).unwrap();
        assert!(float.float && float.planar && float.channels == 2);
        assert!(Format::of(48_000.0, LINEAR_PCM, 4, 1, 16).is_some());
        assert!(Format::of(48_000.0, u32::from_be_bytes(*b"aac "), 0, 2, 16).is_none());
        assert!(Format::of(48_000.0, LINEAR_PCM, 4, 2, 24).is_none());
        assert!(Format::of(48_000.0, LINEAR_PCM, FLAG_FLOAT, 0, 32).is_none());
    }

    #[test]
    fn channels_are_averaged_into_one() {
        // Two planar float channels: 0.5 and -0.25, then 1.0 and 0.0.
        let f = Format::of(48_000.0, LINEAR_PCM, FLAG_FLOAT | FLAG_NON_INTERLEAVED, 2, 32).unwrap();
        let left: Vec<u8> = [0.5f32, 1.0].iter().flat_map(|s| s.to_le_bytes()).collect();
        let right: Vec<u8> = [-0.25f32, 0.0].iter().flat_map(|s| s.to_le_bytes()).collect();
        assert_eq!(to_mono(&f, &[&left, &right]), vec![0.125, 0.5]);
        // The same side by side in one buffer.
        let f = Format { planar: false, ..f };
        let both: Vec<u8> = [0.5f32, -0.25, 1.0, 0.0].iter().flat_map(|s| s.to_le_bytes()).collect();
        assert_eq!(to_mono(&f, &[&both]), vec![0.125, 0.5]);
        // Sixteen-bit integers, one channel; and big-endian ones.
        let f = Format::of(16_000.0, LINEAR_PCM, 4, 1, 16).unwrap();
        let ints: Vec<u8> = [16384i16, -32768].iter().flat_map(|s| s.to_le_bytes()).collect();
        assert_eq!(to_mono(&f, &[&ints]), vec![0.5, -1.0]);
        let f = Format { big_endian: true, ..f };
        let ints: Vec<u8> = [16384i16, -32768].iter().flat_map(|s| s.to_be_bytes()).collect();
        assert_eq!(to_mono(&f, &[&ints]), vec![0.5, -1.0]);
        // A short or missing buffer gives what it can, not a panic.
        assert!(to_mono(&f, &[]).is_empty());
        let f = Format::of(48_000.0, LINEAR_PCM, FLAG_FLOAT | FLAG_NON_INTERLEAVED, 2, 32).unwrap();
        assert_eq!(to_mono(&f, &[&left, &right[..4]]).len(), 1);
    }

    #[test]
    fn silence_from_the_start_is_told_once_and_sound_is_never() {
        let t0 = Instant::now();
        let mut hush = Hush::new(t0);
        hush.hear(&[0.0; 160]);
        assert!(!hush.tell(t0 + Duration::from_secs(10)), "not yet");
        assert!(hush.tell(t0 + HUSH_AFTER), "zeros all along");
        assert!(!hush.tell(t0 + HUSH_AFTER * 2), "once");
        let mut voiced = Hush::new(t0);
        voiced.hear(&[0.0, 0.02, -0.01]);
        assert!(voiced.heard());
        assert!(!voiced.tell(t0 + HUSH_AFTER * 3));
    }
}
