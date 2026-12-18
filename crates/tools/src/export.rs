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
    let root = PathBuf::from(args.next().context("usage: export <root> <meeting.json> <out>...")?);
    let meeting = PathBuf::from(args.next().context("usage: export <root> <meeting.json> <out>...")?);
    let raw: serde_json::Value = serde_json::from_slice(&std::fs::read(&meeting)?)?;
    let serde_json::Value::Object(raw) = raw else { bail!("{} is not a meeting", meeting.display()) };
    let mut glyphs = Glyphs::from_checkout(&root)?;
    // Images are kept in a folder named after the meeting, beside its file; a copy elsewhere has none.
    let store = meeting.ancestors().nth(3).map(|data| Store::new(data.to_path_buf()));
    let id = raw.get("id").and_then(serde_json::Value::as_str).unwrap_or_default().to_string();
    let images: Vec<Option<PageImage>> = Live::from_loaded(Loaded { raw: raw.clone(), origin: Origin::Current, revision: 0 })
        .board_images()
        .iter()
        .map(|r| r.as_ref().and_then(|r| store.as_ref().and_then(|s| s.page_image(&id, r).ok()).or_else(|| decode_data_url(r).ok())))
        .collect();
    let mut chosen: Option<Kind> = None;
    let mut args = args.peekable();
    while let Some(out) = args.next() {
        if out == "--kind" {
            let ext = args.next().context("--kind needs a format, such as wav")?;
            chosen = Some(Kind::from_path(Path::new(&format!("x.{ext}"))).with_context(|| format!("no format {ext}"))?);
            continue;
        }
        let kind = match chosen {
            Some(kind) => kind,
            None => Kind::from_path(Path::new(&out)).with_context(|| format!("no format for {out}"))?,
        };
        let out = alcyo_export::with_extension(PathBuf::from(&out), kind).to_string_lossy().into_owned();
        let path = Path::new(&out);
        let live = Live::from_loaded(Loaded { raw: raw.clone(), origin: Origin::Current, revision: 0 });
        // The recording alone, straight from its files: no board is frozen or needed.
        if kind.is_recording() {
            let files: Vec<(Option<PathBuf>, f64, f64)> = live.audio().into_iter().map(|(name, start, ms)| (sound_file(store.as_ref(), &meeting, &id, &name), start, ms)).collect();
            let written = alcyo_keep::wav::write_wav(&files, &live.hushed(), path)?;
            println!("{{\"file\":{},\"samples\":{},\"ms\":{}}}", serde_json::Value::from(out.as_str()), written.samples, written.ms.round());
            continue;
        }
        let asset = |name: &str| store.as_ref().and_then(|s| s.page_image(&id, name).ok()).or_else(|| decode_data_url(name).ok());
        let mut frozen = freeze(&live, false, &alcyo_export::kept_text, &mut glyphs, HanziSource::Directory(root.join("assets/hanzi")), &images, &asset);
        let files: Vec<(Option<PathBuf>, f64, f64)> = live.audio().into_iter().map(|(name, start, ms)| (meeting.parent().map(|dir| dir.join(&id).join(name)), start, ms)).collect();
        if (kind.needs_sound() || kind == Kind::ReplayPage) && !files.is_empty() {
            let (mut samples, pieces) = alcyo_keep::read_pieces(&files);
            alcyo_keep::hush(&mut samples, &pieces, &live.hushed());
            let encoded = alcyo_keep::encode(&samples)?;
            frozen.sound = Some(Sound { pieces, head: encoded.head, pre_skip: encoded.pre_skip, packet_ms: alcyo_keep::PACKET_MS, packets: encoded.packets, samples });
        }
        let output = frozen.render(kind)?;
        write_file(path, &output.bytes)?;
        println!("{{\"file\":{},\"bytes\":{},\"text_left_out\":{}}}", serde_json::Value::from(out.as_str()), output.bytes.len(), output.text_left_out);
    }
    Ok(())
}

/// Where a kept piece of sound is, as the app finds it: through the store's own check of its name when the meeting is
/// in one, else beside a copy of the meeting, in the folder named after it. A name that is not a kept piece's is none.
fn sound_file(store: Option<&Store>, meeting: &Path, id: &str, name: &str) -> Option<PathBuf> {
    if let Some(path) = store.and_then(|s| s.audio_path(id, name).ok()).filter(|p| p.is_file()) {
        return Some(path);
    }
    let plain = !name.is_empty() && !name.contains(['/', '\\']) && name != ".." && name.ends_with(".opus");
    plain.then(|| meeting.parent().map(|dir| dir.join(id).join(name))).flatten()
}
