//! A meeting's audio kept as it is heard: 16 kHz mono speech as Opus in an Ogg file, about 10 MB an hour.

use anyhow::{Context, Result};
use ogg::writing::{PacketWriteEndInfo, PacketWriter};
use std::fs::File;
use std::io::BufWriter;
use std::path::Path;

pub mod wav;

/// Speech is kept at this rate, mono.
pub const SAMPLE_RATE: i32 = 16_000;

/// 20 ms frames, as Opus likes for speech.
const FRAME: usize = SAMPLE_RATE as usize / 50;
/// Ogg Opus counts granules at 48 kHz whatever the rate.
const GRANULES_PER_SAMPLE: u64 = 48_000 / SAMPLE_RATE as u64;
const SERIAL: u32 = 0x626f_6172; // "boar"
/// What Opus is asked for: plenty for speech.
const BITRATE: i32 = 24_000;

pub struct Keeper {
    encoder: opus::Encoder,
    writer: PacketWriter<'static, BufWriter<File>>,
    /// Samples heard but not yet a whole frame.
    waiting: Vec<f32>,
    /// Samples encoded so far, which is where the file has got to: a page's position counts these (RFC 7845).
    written: u64,
    /// The encoder's look-ahead: the decoder gives the sound this much late, so the last page's position counts it
    /// as well, and the end is only heard once this much has been encoded after it.
    pre_skip: u64,
}

impl Keeper {
    /// Start a new file at `path`.
    pub fn create(path: &Path) -> Result<Self> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
        }
        let file = File::create(path).with_context(|| format!("creating {}", path.display()))?;
        let (encoder, pre_skip) = encoder()?;
        let mut writer = PacketWriter::new(BufWriter::new(file));
        writer.write_packet(opus_head(pre_skip), SERIAL, PacketWriteEndInfo::EndPage, 0).context("writing the Opus header")?;
        let vendor = b"Alcyo";
        let mut tags = b"OpusTags".to_vec();
        tags.extend_from_slice(&(vendor.len() as u32).to_le_bytes());
        tags.extend_from_slice(vendor);
        tags.extend_from_slice(&0_u32.to_le_bytes());
        writer.write_packet(tags, SERIAL, PacketWriteEndInfo::EndPage, 0).context("writing the Opus tags")?;
        Ok(Self { encoder, writer, waiting: vec![], written: 0, pre_skip: u64::from(pre_skip) })
    }

    /// Keep these samples, as many whole frames as they make; the rest waits for more.
    ///
    /// Frames are encoded where they lie. Draining each one off the front of what waited moved everything after
    /// it every time, so a whole recording given at once (an import) took time growing with its square: on an
    /// iPad mini, half an hour of sound kept a core busy for many minutes before a word of it was heard.
    pub fn write(&mut self, samples: &[f32]) -> Result<()> {
        let mut rest = samples;
        if !self.waiting.is_empty() {
            let take = (FRAME - self.waiting.len()).min(rest.len());
            self.waiting.extend_from_slice(&rest[..take]);
            rest = &rest[take..];
            if self.waiting.len() < FRAME {
                return Ok(());
            }
            let frame = std::mem::take(&mut self.waiting);
            self.frame(&frame, None)?;
        }
        let mut frames = rest.chunks_exact(FRAME);
        for frame in &mut frames {
            self.frame(frame, None)?;
        }
        self.waiting.extend_from_slice(frames.remainder());
        Ok(())
    }

    /// One frame, at the position of all encoded so far; the last says where the sound ends, look-ahead and all, so
    /// the file ends where the sound did.
    fn frame(&mut self, frame: &[f32], end: Option<u64>) -> Result<()> {
        let packet = self.encoder.encode_vec_float(frame, 4000).context("encoding the audio")?;
        self.written += frame.len() as u64;
        let (info, at) = match end {
            Some(end) => (PacketWriteEndInfo::EndStream, end),
            None => (PacketWriteEndInfo::NormalPacket, self.written),
        };
        self.writer.write_packet(packet, SERIAL, info, at * GRANULES_PER_SAMPLE).context("writing the audio")
    }

    /// Finish the file, and say how many seconds it holds.
    ///
    /// The last of the sound comes out of the decoder the look-ahead later, so silence is encoded after it until that
    /// is reached: the padding of the last frame, and a silent frame more when the padding is shorter than the
    /// look-ahead. With the last frame alone, an end within the look-ahead of a frame's end was lost.
    pub fn finish(mut self) -> Result<f64> {
        let mut last = std::mem::take(&mut self.waiting);
        let heard = self.written + last.len() as u64;
        let end = heard + self.pre_skip;
        last.resize(FRAME, 0.0);
        loop {
            let done = self.written + FRAME as u64 >= end;
            self.frame(&last, done.then_some(end))?;
            if done {
                break;
            }
            last.fill(0.0);
        }
        let mut file = self.writer.into_inner();
        std::io::Write::flush(&mut file).context("saving the audio")?;
        Ok(heard as f64 / f64::from(SAMPLE_RATE))
    }
}

/// The encoder for speech, and its look-ahead in samples.
fn encoder() -> Result<(opus::Encoder, u16)> {
    let mut encoder = opus::Encoder::new(SAMPLE_RATE as u32, opus::Channels::Mono, opus::Application::Voip).context("starting the Opus encoder")?;
    encoder.set_bitrate(opus::Bitrate::Bits(BITRATE)).context("setting the bitrate")?;
    let pre_skip = encoder.get_lookahead().unwrap_or(0).max(0) as u16;
    Ok((encoder, pre_skip))
}

/// The identification header (RFC 7845): version 1, one channel, the look-ahead (at 48 kHz), the input rate.
fn opus_head(pre_skip: u16) -> Vec<u8> {
    let mut head = b"OpusHead".to_vec();
    head.push(1);
    head.push(1);
    head.extend_from_slice(&(pre_skip * GRANULES_PER_SAMPLE as u16).to_le_bytes());
    head.extend_from_slice(&(SAMPLE_RATE as u32).to_le_bytes());
    head.extend_from_slice(&0_i16.to_le_bytes());
    head.push(0);
    head
}

/// Speech as Opus for a file of another kind, such as a video: the identification header that describes
/// it, the look-ahead a player drops from the front, in samples, and a packet for every 20 ms.
pub struct Encoded {
    pub head: Vec<u8>,
    pub pre_skip: u64,
    pub packets: Vec<Vec<u8>>,
}

/// How long each of `encode`'s packets is.
pub const PACKET_MS: u64 = 20;

/// Encode 16 kHz mono samples, the last packet padded with silence.
pub fn encode(samples: &[f32]) -> Result<Encoded> {
    let (mut encoder, pre_skip) = encoder()?;
    let mut packets = Vec::with_capacity(samples.len() / FRAME + 2);
    // The look-ahead's worth of silence after the end, so the last of the sound comes out.
    let tail = vec![0.0; usize::from(pre_skip)];
    let all: Vec<f32> = samples.iter().chain(&tail).copied().collect();
    for chunk in all.chunks(FRAME) {
        let mut frame = chunk.to_vec();
        frame.resize(FRAME, 0.0);
        packets.push(encoder.encode_vec_float(&frame, 4000).context("encoding the audio")?);
    }
    Ok(Encoded { head: opus_head(pre_skip), pre_skip: u64::from(pre_skip), packets })
}

/// A meeting's kept pieces of sound, each `(its file, when it began in ms since the epoch, how long it was
/// meant to be in ms)`, read and laid end to end; with each piece's start and its length as read, in ms.
/// A file that is gone or unreadable is heard as silence of its length, so the rest stays in step.
pub fn read_pieces(files: &[(Option<std::path::PathBuf>, f64, f64)]) -> (Vec<f32>, Vec<(f64, f64)>) {
    let per_ms = f64::from(SAMPLE_RATE) / 1000.0;
    let (mut samples, mut pieces) = (Vec::new(), Vec::new());
    for (path, start, ms) in files {
        let piece = match path.as_deref().map(read) {
            Some(Ok(piece)) => piece,
            Some(Err(e)) => {
                eprintln!("a piece of the meeting's sound could not be read: {e:#}");
                vec![0.0; (ms * per_ms) as usize]
            }
            None => vec![0.0; (ms * per_ms) as usize],
        };
        pieces.push((*start, piece.len() as f64 / per_ms));
        samples.extend(piece);
    }
    (samples, pieces)
}

/// Silence the stretches in `spans`, in milliseconds on the clock `pieces` start on, in samples read with
/// [`read_pieces`]: what was said over a circle on the iPad is a command, not part of the meeting, so a replay
/// or a video with sound plays nothing there (feedback 1204). The stretch keeps its length, so the board and the
/// transcript stay in time with the sound; its edges fade over 20 ms so they do not click.
pub fn hush(samples: &mut [f32], pieces: &[(f64, f64)], spans: &[(f64, f64)]) {
    let per_ms = f64::from(SAMPLE_RATE) / 1000.0;
    let fade = FRAME;
    let mut offset = 0_usize;
    for &(start, ms) in pieces {
        let len = ((ms * per_ms).round() as usize).min(samples.len().saturating_sub(offset));
        for &(from, to) in spans {
            let a = (((from - start) * per_ms).max(0.0) as usize).min(len);
            let b = (((to - start) * per_ms).max(0.0) as usize).min(len);
            if b <= a {
                continue;
            }
            for i in a.saturating_sub(fade)..(b + fade).min(len) {
                let gain = if i < a { (a - i) as f32 / fade as f32 } else if i >= b { (i + 1 - b) as f32 / fade as f32 } else { 0.0 };
                samples[offset + i] *= gain.min(1.0);
            }
        }
        offset += len;
    }
}

/// The samples of a kept file, at 16 kHz mono, as they were heard: the encoder's look-ahead taken off the
/// front, and the padding of the last frame off the end.
pub fn read(path: &Path) -> Result<Vec<f32>> {
    let mut samples = vec![];
    read_each(path, |run| {
        samples.extend_from_slice(run);
        Ok(())
    })?;
    Ok(samples)
}

/// As [`read`], a packet's worth at a time to `each`, nothing more kept: a long file is never held whole. Each
/// packet is given once the next is read, so the last, whose page says where the sound ends, can be cut there.
/// Says how many samples were given.
pub fn read_each(path: &Path, each: impl FnMut(&[f32]) -> Result<()>) -> Result<u64> {
    decode_each(path, false, each)
}

/// As [`read_each`], for a file to be taken as whole: it must begin with Opus's two headers and end where its stream
/// says it ends, and hold some sound. A file cut short (its last page never written) or with nothing in it is an
/// error, not what was read of it. A replay reads with [`read`], which takes what there is.
pub fn read_each_whole(path: &Path, each: impl FnMut(&[f32]) -> Result<()>) -> Result<u64> {
    decode_each(path, true, each)
}

fn decode_each(path: &Path, whole: bool, mut each: impl FnMut(&[f32]) -> Result<()>) -> Result<u64> {
    let file = File::open(path).with_context(|| format!("opening {}", path.display()))?;
    let mut reader = ogg::reading::PacketReader::new(std::io::BufReader::new(file));
    let mut decoder = opus::Decoder::new(SAMPLE_RATE as u32, opus::Channels::Mono).context("starting the Opus decoder")?;
    let (mut pre_skip, mut end) = (0_u64, None);
    let mut buffer = vec![0.0_f32; FRAME * 6];
    // The packet decoded last, not given yet, and where it starts among all the samples decoded.
    let mut held: Vec<f32> = Vec::with_capacity(FRAME * 6);
    let (mut at, mut given) = (0_u64, 0_u64);
    // Gives what of `run`, starting at `from`, is past the look-ahead and before `until`.
    let mut give = |run: &[f32], from: u64, until: Option<u64>, pre_skip: u64, given: &mut u64| -> Result<()> {
        let skip = pre_skip.saturating_sub(from).min(run.len() as u64) as usize;
        let stop = until.map_or(run.len(), |u| (u.saturating_sub(from) as usize).min(run.len()));
        if stop > skip {
            each(&run[skip..stop])?;
            *given += (stop - skip) as u64;
        }
        Ok(())
    };
    let mut index = 0;
    while let Some(packet) = reader.read_packet().context("reading the audio")? {
        index += 1;
        if index == 1 {
            // OpusHead: the look-ahead at 48 kHz, in bytes 10 and 11.
            if packet.data.len() >= 12 && packet.data.starts_with(b"OpusHead") {
                pre_skip = u64::from(u16::from_le_bytes([packet.data[10], packet.data[11]])) / GRANULES_PER_SAMPLE;
            } else if whole {
                anyhow::bail!("it does not begin as Opus audio does");
            }
            continue;
        }
        if index == 2 {
            if whole && !packet.data.starts_with(b"OpusTags") {
                anyhow::bail!("its second header is not Opus's");
            }
            continue;
        }
        if whole && end.is_some() {
            anyhow::bail!("it goes on past its end");
        }
        let n = decoder.decode_float(&packet.data, &mut buffer, false).context("decoding the audio")?;
        give(&held, at, None, pre_skip, &mut given)?;
        at += held.len() as u64;
        held.clear();
        held.extend_from_slice(&buffer[..n]);
        if packet.last_in_stream() {
            end = Some(packet.absgp_page() / GRANULES_PER_SAMPLE);
        }
    }
    if whole && end.is_none() {
        anyhow::bail!("it was cut short: its end was never written");
    }
    // The last page's position says where the sound ends, look-ahead and all; past it is the last frame's padding.
    give(&held, at, end, pre_skip, &mut given)?;
    if whole && given == 0 {
        anyhow::bail!("it holds no sound");
    }
    Ok(given)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hushed_stretch_is_silent_and_keeps_its_place() {
        // Two pieces, one second each, starting at 10 s and 20 s on the meeting's clock.
        let per_s = SAMPLE_RATE as usize;
        let mut samples = vec![0.5_f32; 2 * per_s];
        let pieces = [(10_000.0, 1000.0), (20_000.0, 1000.0)];
        // From 20.25 s to 20.5 s: in the second piece. Before and after, and anything outside, stays.
        hush(&mut samples, &pieces, &[(20_250.0, 20_500.0), (50_000.0, 51_000.0)]);
        assert_eq!(samples.len(), 2 * per_s, "nothing is cut out");
        let at = |s: f64| samples[per_s + (s * per_s as f64) as usize];
        assert_eq!((at(0.3), at(0.45)), (0.0, 0.0));
        assert_eq!((at(0.1), at(0.7)), (0.5, 0.5));
        assert!(at(0.245) > 0.0 && at(0.245) < 0.5, "the edge fades");
        assert!(samples[..per_s].iter().all(|&s| s == 0.5), "the first piece is untouched");
    }

    #[test]
    fn encoded_speech_decodes_to_its_length_and_more_is_silence() {
        let tone: Vec<f32> = (0..SAMPLE_RATE as usize + 50).map(|i| (i as f32 * 0.1).sin() * 0.3).collect();
        let encoded = encode(&tone).unwrap();
        assert!(encoded.head.starts_with(b"OpusHead"));
        let mut decoder = opus::Decoder::new(SAMPLE_RATE as u32, opus::Channels::Mono).unwrap();
        let mut out = vec![];
        let mut buffer = vec![0.0_f32; FRAME * 6];
        for p in &encoded.packets {
            let n = decoder.decode_float(p, &mut buffer, false).unwrap();
            out.extend_from_slice(&buffer[..n]);
        }
        let heard = &out[encoded.pre_skip as usize..];
        assert!(heard.len() >= tone.len(), "{} < {}", heard.len(), tone.len());
        let middle = SAMPLE_RATE as usize / 2;
        let error = (-6_i64..=6).map(|lag| (middle..middle + 400).map(|i| (heard[(i as i64 + lag) as usize] - tone[i]).abs()).sum::<f32>() / 400.0).fold(f32::MAX, f32::min);
        assert!(error < 0.02, "{error}");
    }

    #[test]
    fn a_missing_piece_is_silence_of_its_length() {
        let (samples, pieces) = read_pieces(&[(None, 5000.0, 250.0)]);
        assert_eq!(samples.len(), 4000);
        assert_eq!(pieces, [(5000.0, 250.0)]);
    }

    #[test]
    fn heard_audio_is_kept_as_an_ogg_opus_file_of_its_length() {
        let path = std::env::temp_dir().join(format!("alcyo-keep-{}.opus", std::process::id()));
        let mut keeper = Keeper::create(&path).unwrap();
        // Two and a bit seconds of a tone, in uneven pieces as a microphone sends them.
        let tone: Vec<f32> = (0..SAMPLE_RATE as usize * 2 + 100).map(|i| (i as f32 * 0.1).sin() * 0.3).collect();
        for piece in tone.chunks(1234) {
            keeper.write(piece).unwrap();
        }
        let seconds = keeper.finish().unwrap();
        assert!((seconds - 2.00625).abs() < 1e-9, "{seconds}");
        let bytes = std::fs::read(&path).unwrap();
        assert_eq!(&bytes[..4], b"OggS");
        assert!(bytes.windows(8).any(|w| w == b"OpusHead") && bytes.windows(8).any(|w| w == b"OpusTags"));
        assert!(bytes.len() < 12_000, "about 24 kbit/s: {} bytes for two seconds", bytes.len());
        // It reads back as long as it was heard, and sounds as it did.
        let back = read(&path).unwrap();
        assert_eq!(back.len(), tone.len());
        // Opus shifts the sound by a few samples (a fraction of a millisecond); within that, it is the same.
        let middle = SAMPLE_RATE as usize;
        let error = |lag: i64| (middle..middle + 400).map(|i| (back[(i as i64 + lag) as usize] - tone[i]).abs()).sum::<f32>() / 400.0;
        let best = (-6_i64..=6).map(error).fold(f32::MAX, f32::min);
        assert!(best < 0.02, "mean error {best} at the best of a few samples' shift");
        // ALCYO_KEEP_TEST leaves the file, to be checked with a real decoder.
        if std::env::var_os("ALCYO_KEEP_TEST").is_none() {
            let _ = std::fs::remove_file(&path);
        }
    }

    /// Each page of an Ogg file: its position, its flags, and how many packets end on it.
    fn pages(bytes: &[u8]) -> Vec<(u64, u8, u64)> {
        let (mut pages, mut i) = (vec![], 0);
        while i < bytes.len() {
            assert_eq!(&bytes[i..i + 4], b"OggS");
            let n = usize::from(bytes[i + 26]);
            let lacing = &bytes[i + 27..i + 27 + n];
            pages.push((u64::from_le_bytes(bytes[i + 6..i + 14].try_into().unwrap()), bytes[i + 5], lacing.iter().filter(|&&l| l < 255).count() as u64));
            i += 27 + n + lacing.iter().map(|&l| usize::from(l)).sum::<usize>();
        }
        pages
    }

    /// The end of the sound is heard to its last sample however much of the last frame it fills, also when that needs
    /// a frame more, and on a page of its own; a page before the last counts only the frames encoded, never the
    /// look-ahead, or a player takes the file for a stream joined midway; in pieces or at once, the file is the same.
    #[test]
    fn the_end_is_heard_whole_and_a_page_counts_only_what_was_encoded() {
        let dir = std::env::temp_dir();
        let (path, at_once) = (dir.join(format!("alcyo-keep-end-{}.opus", std::process::id())), dir.join(format!("alcyo-keep-end-once-{}.opus", std::process::id())));
        let pre_skip = u64::from(encoder().unwrap().1);
        let frame = FRAME as u64;
        for n in [0, 1, 216, 217, 319, 320, 3 * 320 + 250, 254 * 320 + 319, 255 * 320 + 300] {
            let tone: Vec<f32> = (0..n).map(|i| (i as f32 * 0.1).sin() * 0.3).collect();
            let mut keeper = Keeper::create(&path).unwrap();
            for piece in tone.chunks(777) {
                keeper.write(piece).unwrap();
            }
            assert_eq!(keeper.finish().unwrap(), n as f64 / f64::from(SAMPLE_RATE));
            let mut keeper = Keeper::create(&at_once).unwrap();
            keeper.write(&tone).unwrap();
            keeper.finish().unwrap();
            let bytes = std::fs::read(&path).unwrap();
            assert_eq!(bytes, std::fs::read(&at_once).unwrap(), "{n}");
            let pages = pages(&bytes);
            let (last, before) = pages[2..].split_last().unwrap();
            let (mut packets, mut previous) = (0, 0);
            for &(position, flags, ended) in before {
                packets += ended;
                assert_eq!(flags & 4, 0, "{n}");
                if ended > 0 {
                    assert_eq!(position, packets * frame * GRANULES_PER_SAMPLE, "{n}: a page counts the frames before it");
                    previous = position;
                }
            }
            packets += last.2;
            let end = (n as u64 + pre_skip) * GRANULES_PER_SAMPLE;
            assert_eq!((last.0, last.1 & 4), (end, 4), "{n}: the last page says where the sound ends");
            assert!(previous <= end && end <= packets * frame * GRANULES_PER_SAMPLE && end > (packets - 1) * frame * GRANULES_PER_SAMPLE, "{n}: within the last frame");
            let mut back = vec![];
            let read = read_each_whole(&path, |run| {
                back.extend_from_slice(run);
                Ok(())
            });
            if n == 0 {
                assert!(read.is_err(), "nothing in it");
                continue;
            }
            assert_eq!((read.unwrap(), back.len()), (n as u64, n), "{n}");
            if n > 960 {
                assert!(back[n - 40..].iter().any(|s| s.abs() > 0.05), "{n}: the last of it is the sound, not silence");
            }
        }
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(&at_once);
    }

    #[test]
    fn a_whole_recording_at_once_is_kept_as_in_pieces_and_quickly() {
        let dir = std::env::temp_dir();
        let (whole, pieces) = (dir.join(format!("alcyo-keep-whole-{}.opus", std::process::id())), dir.join(format!("alcyo-keep-pieces-{}.opus", std::process::id())));
        // A minute and a bit: what an import gives in one go, and what listening gives a little at a time.
        let tone: Vec<f32> = (0..SAMPLE_RATE as usize * 61 + 77).map(|i| (i as f32 * 0.05).sin() * 0.2).collect();
        let started = std::time::Instant::now();
        let mut keeper = Keeper::create(&whole).unwrap();
        keeper.write(&tone).unwrap();
        keeper.finish().unwrap();
        let took = started.elapsed();
        let mut keeper = Keeper::create(&pieces).unwrap();
        for piece in tone.chunks(333) {
            keeper.write(piece).unwrap();
        }
        keeper.write(&[]).unwrap();
        keeper.finish().unwrap();
        assert_eq!(std::fs::read(&whole).unwrap(), std::fs::read(&pieces).unwrap());
        // Encoding a minute takes well under a second; moving what waits after every frame took far longer.
        assert!(took < std::time::Duration::from_secs(20), "{took:?}");
        let _ = std::fs::remove_file(&whole);
        let _ = std::fs::remove_file(&pieces);
    }
}
