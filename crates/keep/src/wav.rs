//! A meeting's kept sound as one WAV file, 16-bit PCM at 16 kHz mono: its pieces in the order a replay plays them,
//! end to end (a pause leaves no gap), each as it was heard (its look-ahead and padding taken off), with what was
//! hushed silent as a replay has it. Decoded and written a packet at a time, so a long meeting is never held whole,
//! into a file beside the target that only takes its place once it is all there.

use crate::{read_each, FRAME, SAMPLE_RATE};
use anyhow::{bail, Context, Result};
use std::fs::File;
use std::io::{BufWriter, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

/// The most sound a WAV holds: its sizes are 32-bit, and the header takes 36 bytes of them.
const MOST_BYTES: u64 = u32::MAX as u64 - 36;
const BYTES_PER_MS: f64 = SAMPLE_RATE as f64 * 2.0 / 1000.0;
/// A piece meant to be this long or more that gives no sound is damaged, not short.
const EMPTY_MS: f64 = 100.0;

/// What was written: how many samples, and how long that is.
#[derive(Debug, PartialEq)]
pub struct Written {
    pub samples: u64,
    pub ms: f64,
}

/// The stretches of one piece to hush, in its samples (see [`crate::hush`], whose fades this gives as well).
struct Hush(Vec<(usize, usize)>);

impl Hush {
    fn of(start: f64, spans: &[(f64, f64)]) -> Self {
        let per_ms = f64::from(SAMPLE_RATE) / 1000.0;
        Self(
            spans
                .iter()
                .map(|&(from, to)| ((((from - start) * per_ms).max(0.0)) as usize, (((to - start) * per_ms).max(0.0)) as usize))
                .filter(|(a, b)| b > a)
                .collect(),
        )
    }

    fn gain(&self, i: usize) -> f32 {
        let fade = FRAME;
        let mut gain = 1.0_f32;
        for &(a, b) in &self.0 {
            if i >= a.saturating_sub(fade) && i < b + fade {
                let g = if i < a { (a - i) as f32 / fade as f32 } else if i >= b { (i + 1 - b) as f32 / fade as f32 } else { 0.0 };
                gain *= g.min(1.0);
            }
        }
        gain
    }
}

/// Write the meeting's kept pieces, each `(its file, when it began in ms on the meeting's clock, how long it was
/// meant to be in ms)` in the order a replay plays them, to `target` as a WAV, with the stretches in `hushed` (the
/// meeting's clock) silent. Fails, leaving whatever was at `target` as it was, when there is no piece, a piece is
/// gone or cannot be read, the whole is too long for a WAV, or the file cannot be written; and refuses a target
/// that is one of the pieces, in their folder, or the meeting's own file beside it.
pub fn write_wav(files: &[(Option<PathBuf>, f64, f64)], hushed: &[(f64, f64)], target: &Path) -> Result<Written> {
    if files.is_empty() {
        bail!("This meeting kept no recording.");
    }
    let mut pieces = Vec::with_capacity(files.len());
    for (i, (path, start, ms)) in files.iter().enumerate() {
        let path = path.as_ref().filter(|p| p.is_file()).with_context(|| format!("Part {} of the recording is missing.", i + 1))?;
        pieces.push((path, *start, *ms));
    }
    refuse_sources(target, pieces.iter().map(|(p, ..)| p.as_path()))?;
    if pieces.iter().map(|(_, _, ms)| ms.max(0.0) * BYTES_PER_MS).sum::<f64>() > MOST_BYTES as f64 {
        bail!("The recording is too long for one WAV file.");
    }
    let name = target.file_name().context("the path has no file name")?.to_string_lossy();
    let temporary = target.with_file_name(format!(".{name}.part"));
    let written = (|| {
        let mut out = BufWriter::new(File::create(&temporary).with_context(|| format!("writing {}", target.display()))?);
        out.write_all(&header(0))?;
        let mut bytes = 0_u64;
        let mut run = Vec::with_capacity(FRAME * 12);
        for (i, (path, start, ms)) in pieces.iter().enumerate() {
            let hush = Hush::of(*start, hushed);
            let mut at = 0_usize;
            let given = read_each(path, |samples| {
                run.clear();
                for &s in samples {
                    let v = (s * hush.gain(at)).clamp(-1.0, 1.0);
                    run.extend_from_slice(&((v * 32767.0).round() as i16).to_le_bytes());
                    at += 1;
                }
                bytes += run.len() as u64;
                if bytes > MOST_BYTES {
                    bail!("The recording is too long for one WAV file.");
                }
                out.write_all(&run).context("writing the WAV")
            })
            .with_context(|| format!("Part {} of the recording could not be read.", i + 1))?;
            if given == 0 && *ms >= EMPTY_MS {
                bail!("Part {} of the recording is damaged: it holds no sound.", i + 1);
            }
        }
        out.seek(SeekFrom::Start(0))?;
        out.write_all(&header(bytes as u32))?;
        let file = out.into_inner().map_err(|e| e.into_error()).context("writing the WAV")?;
        file.sync_all().context("writing the WAV")?;
        Ok(Written { samples: bytes / 2, ms: bytes as f64 / BYTES_PER_MS })
    })();
    match written {
        Ok(written) => {
            std::fs::rename(&temporary, target).inspect_err(|_| {
                let _ = std::fs::remove_file(&temporary);
            })?;
            Ok(written)
        }
        Err(error) => {
            let _ = std::fs::remove_file(&temporary);
            Err(error)
        }
    }
}

/// A target that is a piece of the recording, lies in the pieces' folder, or is the meeting's own file (the folder's
/// name with `.json`, beside it) is refused: an export never takes the place of what it is made from.
fn refuse_sources<'a>(target: &Path, sources: impl Iterator<Item = &'a Path>) -> Result<()> {
    let real = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    // The target may not be there yet: its folder is.
    let target = match (target.parent().filter(|d| !d.as_os_str().is_empty()), target.file_name()) {
        (Some(dir), Some(name)) => real(dir).join(name),
        _ => real(target),
    };
    for source in sources {
        let source = real(source);
        let folder = source.parent().map(Path::to_path_buf).unwrap_or_default();
        let meeting = folder.with_extension("json");
        if target == source || target.starts_with(&folder) || target == meeting {
            bail!("Choose another place: that is where the meeting keeps its own files.");
        }
    }
    Ok(())
}

/// A WAV's header for `bytes` of 16-bit PCM at 16 kHz mono.
fn header(bytes: u32) -> [u8; 44] {
    let rate = SAMPLE_RATE as u32;
    let mut h = [0_u8; 44];
    let parts: [&[u8]; 13] = [
        b"RIFF",
        &(36_u32.saturating_add(bytes)).to_le_bytes(),
        b"WAVE",
        b"fmt ",
        &16_u32.to_le_bytes(),
        &1_u16.to_le_bytes(),
        &1_u16.to_le_bytes(),
        &rate.to_le_bytes(),
        &(rate * 2).to_le_bytes(),
        &2_u16.to_le_bytes(),
        &16_u16.to_le_bytes(),
        b"data",
        &bytes.to_le_bytes(),
    ];
    let mut at = 0;
    for part in parts {
        h[at..at + part.len()].copy_from_slice(part);
        at += part.len();
    }
    h
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Keeper;

    fn dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("alcyo-wav-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("m1")).unwrap();
        dir
    }

    /// A kept piece of `seconds` of a steady tone, as the app keeps one.
    fn piece(at: &Path, seconds: f64) -> PathBuf {
        let mut keeper = Keeper::create(at).unwrap();
        let n = (seconds * f64::from(SAMPLE_RATE)) as usize;
        let tone: Vec<f32> = (0..n).map(|i| (i as f32 * 0.05).sin() * 0.4).collect();
        keeper.write(&tone).unwrap();
        keeper.finish().unwrap();
        at.to_path_buf()
    }

    fn samples_of(wav: &[u8]) -> Vec<i16> {
        wav[44..].chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect()
    }

    /// Two pieces with a pause between them: one after the other, no gap, each its own length as heard, in a WAV whose
    /// header says what it holds.
    #[test]
    fn the_pieces_go_end_to_end_in_a_wav() {
        let d = dir("pieces");
        let (a, b) = (piece(&d.join("m1/audio-1.opus"), 1.0), piece(&d.join("m1/audio-2.opus"), 0.5));
        let (heard_a, heard_b) = (crate::read(&a).unwrap().len(), crate::read(&b).unwrap().len());
        let target = d.join("out.wav");
        let files = [(Some(a), 10_000.0, 1000.0), (Some(b), 60_000.0, 500.0)];
        let written = write_wav(&files, &[], &target).unwrap();
        let wav = std::fs::read(&target).unwrap();
        assert_eq!(written.samples as usize, heard_a + heard_b);
        assert_eq!(&wav[..4], b"RIFF");
        assert_eq!(&wav[8..16], b"WAVEfmt ");
        assert_eq!(u32::from_le_bytes(wav[24..28].try_into().unwrap()), 16_000);
        assert_eq!((u16::from_le_bytes([wav[22], wav[23]]), u16::from_le_bytes([wav[34], wav[35]])), (1, 16));
        assert_eq!(u32::from_le_bytes(wav[40..44].try_into().unwrap()) as usize, 2 * (heard_a + heard_b));
        assert_eq!(wav.len(), 44 + 2 * (heard_a + heard_b));
        assert!(!d.join(".out.wav.part").exists());
    }

    /// What was hushed is silent where a replay has it, fading in and out as there; the rest is as heard.
    #[test]
    fn a_hushed_stretch_is_silent_in_the_wav() {
        let d = dir("hushed");
        let a = piece(&d.join("m1/audio-1.opus"), 1.0);
        let target = d.join("out.wav");
        write_wav(&[(Some(a.clone()), 10_000.0, 1000.0)], &[(10_250.0, 10_500.0)], &target).unwrap();
        let out = samples_of(&std::fs::read(&target).unwrap());
        assert!(out[4_400..7_600].iter().all(|s| *s == 0));
        assert!(out[1_000..3_000].iter().any(|s| s.abs() > 1_000) && out[9_000..12_000].iter().any(|s| s.abs() > 1_000));
        let mut heard = crate::read(&a).unwrap();
        crate::hush(&mut heard, &[(10_000.0, heard.len() as f64 / 16.0)], &[(10_250.0, 10_500.0)]);
        let expected: Vec<i16> = heard.iter().map(|s| (s.clamp(-1.0, 1.0) * 32767.0).round() as i16).collect();
        assert_eq!(out, expected, "as a replay hushes it");
    }

    /// A piece gone, damaged or too long fails, and a file already at the target is left as it was, with nothing
    /// half written beside it; nor is a piece of the recording, its folder or the meeting's file written over.
    #[test]
    fn nothing_is_said_to_be_saved_that_was_not_and_nothing_kept_is_lost() {
        let d = dir("fails");
        let a = piece(&d.join("m1/audio-1.opus"), 0.5);
        let bad = d.join("m1/audio-2.opus");
        std::fs::write(&bad, b"OggS but not really").unwrap();
        std::fs::write(d.join("m1.json"), b"{}").unwrap();
        let target = d.join("out.wav");
        std::fs::write(&target, b"kept").unwrap();
        let kept = || std::fs::read(&target).unwrap() == b"kept" && !d.join(".out.wav.part").exists();
        assert!(write_wav(&[], &[], &target).is_err() && kept(), "no recording");
        assert!(write_wav(&[(Some(a.clone()), 0.0, 500.0), (None, 1.0, 500.0)], &[], &target).is_err() && kept(), "a piece not there");
        assert!(write_wav(&[(Some(a.clone()), 0.0, 500.0), (Some(d.join("m1/gone.opus")), 1.0, 500.0)], &[], &target).is_err() && kept());
        assert!(write_wav(&[(Some(a.clone()), 0.0, 500.0), (Some(bad.clone()), 1.0, 500.0)], &[], &target).is_err() && kept(), "a damaged piece");
        assert!(write_wav(&[(Some(a.clone()), 0.0, 400.0 * 3_600_000.0)], &[], &target).is_err() && kept(), "too long");
        let before = std::fs::read(&a).unwrap();
        for over in [a.clone(), d.join("m1/new.wav"), d.join("m1.json")] {
            assert!(write_wav(&[(Some(a.clone()), 0.0, 500.0)], &[], &over).is_err(), "{}", over.display());
        }
        assert_eq!(std::fs::read(&a).unwrap(), before);
        assert_eq!(std::fs::read(d.join("m1.json")).unwrap(), b"{}");
        // And once all is well the file is replaced whole.
        write_wav(&[(Some(a), 0.0, 500.0)], &[], &target).unwrap();
        assert_eq!(&std::fs::read(&target).unwrap()[..4], b"RIFF");
    }

    /// Read a packet at a time, a file gives what reading it whole gives.
    #[test]
    fn reading_a_packet_at_a_time_gives_the_whole() {
        let d = dir("each");
        let a = piece(&d.join("m1/audio-1.opus"), 0.73);
        let mut each = vec![];
        let n = read_each(&a, |run| {
            assert!(run.len() <= FRAME * 6, "a packet at a time");
            each.extend_from_slice(run);
            Ok(())
        })
        .unwrap();
        assert_eq!(n as usize, each.len());
        assert_eq!(each.len(), (0.73 * 16_000.0) as usize);
    }
}
