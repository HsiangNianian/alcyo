//! Write a saved meeting out, as the app's Export panel does: `export <root> <meeting.json> <out>...`
//! The format follows each file's extension; `.webm` (and `.mp4`, on a Mac or Windows) is the whole meeting in real time with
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
    for out in args {
        let path = Path::new(&out);
        let kind = Kind::from_path(path).with_context(|| format!("no format for {out}"))?;
        let live = Live::from_loaded(Loaded { raw: raw.clone(), origin: Origin::Current, revision: 0 });
        let asset = |name: &str| store.as_ref().and_then(|s| s.page_image(&id, name).ok()).or_else(|| decode_data_url(name).ok());
        let mut frozen = freeze(&live, false, &alcyo_export::kept_text, &mut glyphs, HanziSource::Directory(root.join("assets/hanzi")), &images, &asset);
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
