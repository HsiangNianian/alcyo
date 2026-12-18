//! Write a saved meeting out, as the app's Export panel does: `export <root> <meeting.json> [--kind <ext>] <out>...`
//! The format follows each file's extension, or `--kind` (`--kind wav` for the recording alone, as the app's
//! "Recording (WAV)", with or without a board); `.webm` (and `.mp4`, on a Mac or Windows) is the whole meeting in real time with
//! its sound, which a replay page (`.html`) carries too when the meeting kept some.

use anyhow::{bail, Context, Result};
use alcyo_board::glyphs::{Glyphs, HanziSource};
use alcyo_export::{freeze, write_file, Kind, Sound};
use alcyo_meetings::{decode_data_url, Live, Loaded, Origin, PageImage, Store};
use std::path::{Path, PathBuf};

pub fn run(mut args: impl Iterator<Item = String>) -> Result<()> {
    let root = PathBuf::from(args.next().context("usage: export <root> <meeting.json> [--kind <format>] <out>...")?);
    let meeting = PathBuf::from(args.next().context("usage: export <root> <meeting.json> [--kind <format>] <out>...")?);
    let outputs = outputs(args)?;
    let raw: serde_json::Value = serde_json::from_slice(&std::fs::read(&meeting)?)?;
    let serde_json::Value::Object(raw) = raw else { bail!("{} is not a meeting", meeting.display()) };
    let id = raw.get("id").and_then(serde_json::Value::as_str).unwrap_or_default().to_string();
    // Only what is drawn needs the hand and the pictures: the recording alone loads neither.
    let mut drawing: Option<(Glyphs, Vec<Option<PageImage>>)> = None;
    // Images are kept in a folder named after the meeting, beside its file; a copy elsewhere has none.
    let store = meeting.ancestors().nth(3).map(|data| Store::new(data.to_path_buf()));
    for (kind, out) in outputs {
        let path = Path::new(&out);
        let live = Live::from_loaded(Loaded { raw: raw.clone(), origin: Origin::Current, revision: 0 });
        // The recording alone, straight from its files, which are only ever the ones beside this meeting's file.
        if kind.is_recording() {
            let dir = meeting.parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(Path::new("."));
            let files = live.audio().into_iter().map(|(name, start, ms)| Ok((Some(alcyo_meetings::audio_path_in(dir, &id, &name)?), start, ms))).collect::<Result<Vec<_>>>()?;
            let written = alcyo_keep::wav::write_wav(&files, &live.hushed(), path, &[meeting.as_path()])?;
            // To stderr only, as for the other files with sound: stdout stays one line of JSON per file.
            if live.sound_may_hold_commands() {
                eprintln!("warning: {out}: this meeting used spoken circle commands; older recordings may still contain them. Listen before sharing a file with sound.");
            }
            println!("{{\"file\":{},\"samples\":{},\"ms\":{}}}", serde_json::Value::from(out.as_str()), written.samples, written.ms.round());
            continue;
        }
        if drawing.is_none() {
            let images = live.board_images().iter().map(|r| r.as_ref().and_then(|r| store.as_ref().and_then(|s| s.page_image(&id, r).ok()).or_else(|| decode_data_url(r).ok()))).collect();
            drawing = Some((Glyphs::from_checkout(&root)?, images));
        }
        let (glyphs, images) = drawing.as_mut().expect("just made");
        let asset = |name: &str| store.as_ref().and_then(|s| s.page_image(&id, name).ok()).or_else(|| decode_data_url(name).ok());
        let mut frozen = freeze(&live, false, &alcyo_export::kept_text, glyphs, HanziSource::Directory(root.join("assets/hanzi")), &*images, &asset);
        let files: Vec<(Option<PathBuf>, f64, f64)> = live.audio().into_iter().map(|(name, start, ms)| (meeting.parent().map(|dir| dir.join(&id).join(name)), start, ms)).collect();
        if (kind.needs_sound() || kind == Kind::ReplayPage) && !files.is_empty() {
            let (mut samples, pieces) = alcyo_keep::read_pieces(&files);
            alcyo_keep::hush(&mut samples, &pieces, &live.hushed());
            // To stderr only: stdout stays one line of JSON per file.
            if live.sound_may_hold_commands() {
                eprintln!("warning: {out}: this meeting used spoken circle commands; older recordings may still contain them. Listen before sharing a file with sound.");
            }
            let encoded = alcyo_keep::encode(&samples)?;
            frozen.sound = Some(Sound { pieces, head: encoded.head, pre_skip: encoded.pre_skip, packet_ms: alcyo_keep::PACKET_MS, packets: encoded.packets, samples });
        }
        let output = frozen.render(kind)?;
        write_file(path, &output.bytes)?;
        println!("{{\"file\":{},\"bytes\":{},\"text_left_out\":{}}}", serde_json::Value::from(out.as_str()), output.bytes.len(), output.text_left_out);
    }
    Ok(())
}

/// What to write, each with its format: from the file's extension, its path as given, as ever; or, after
/// `--kind <format>`, in that format, the extension added when it is missing. Anything else that looks like an option,
/// a format there is not, or `--kind` with nothing after it, is an error.
fn outputs(args: impl Iterator<Item = String>) -> Result<Vec<(Kind, String)>> {
    let (mut chosen, mut out) = (None, vec![]);
    // The --kind last given, while no file has followed it.
    let mut waiting: Option<String> = None;
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        if arg == "--kind" {
            let name = args.next().context("--kind needs a format, such as wav")?;
            let kind = Kind::from_path(Path::new(&format!("x.{name}"))).filter(|_| !name.is_empty() && !name.contains(['.', '/', '\\'])).with_context(|| format!("no format {name}"))?;
            chosen = Some(kind);
            waiting = Some(name);
            continue;
        }
        if arg.starts_with("--") {
            bail!("unknown option {arg}");
        }
        waiting = None;
        out.push(match chosen {
            Some(kind) => (kind, alcyo_export::with_extension(PathBuf::from(&arg), kind).to_string_lossy().into_owned()),
            None => (Kind::from_path(Path::new(&arg)).with_context(|| format!("no format for {arg}"))?, arg),
        });
    }
    if let Some(name) = waiting {
        bail!("--kind {name} names no file to write");
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> std::vec::IntoIter<String> {
        list.iter().map(|s| s.to_string()).collect::<Vec<_>>().into_iter()
    }

    /// Without --kind each file is written as named, in the format its extension says; with it, in that format, the
    /// extension added when missing. A wrong option or format, or --kind with no file, is an error.
    #[test]
    fn outputs_are_as_named_or_as_the_kind_says() {
        let got = outputs(args(&["a.md", "--kind", "wav", "rec", "b.WAV"])).unwrap();
        assert_eq!(got, vec![(Kind::Markdown, "a.md".into()), (Kind::Wav, "rec.wav".into()), (Kind::Wav, "b.WAV".into())]);
        assert_eq!(outputs(args(&["Plan.PNG"])).unwrap(), vec![(Kind::Png, "Plan.PNG".into())]);
        for wrong in [&["--kind"][..], &["--kind", "mp3", "x"], &["--kind", "wav"], &["--sort", "x.md"], &["x.txt"], &["--kind", "../wav", "x"]] {
            assert!(outputs(args(wrong)).is_err(), "{wrong:?}");
        }
    }
}
