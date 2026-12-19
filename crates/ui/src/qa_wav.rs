//! A one-off check on the iOS simulator only, never in an app anyone installs (qa/ipad-wav-rc, never merged): with
//! `ALCYO_QA_WAV=1` set (the ipados-oldest workflow's wav run), in the sandbox's own data folder, a made-up meeting is
//! made as New meeting makes it, given made-up lines and a recording kept as listening keeps one (the app's own
//! `Keeper`), but of a made-up tone of a fixed length, nobody's voice and no microphone. The diagnostic bundle's
//! popover is looked at as it opens (nothing asked for, the whole meeting), with the last 5 minutes chosen, and with
//! its ⓘ opened as a tap opens it; nothing is exported from it. The export panel is opened, its WAV row looked at, More formats opened and the WAV row
//! looked at again below them, and the export started from there as tapping that row starts it
//! (`start_export(Wav)`): the path iOS answers, the WAV written from the kept file, and the system's share sheet
//! (UIActivityViewController) presented over the window. No share target is chosen: the sheet is looked at twice and
//! left as it is.
//!
//! Before that export, a file of one meeting must not be offered on another: the WAV row's export is started on the
//! made-up meeting (A) and, before the main thread is given back, New meeting makes an empty one (B) as its button
//! does. Once the WAV is written, B's export panel is looked at (04a): nothing busy, no result, no Share again, no share
//! sheet, though A's WAV was written where iOS gave it, and A's recording is as it was. Then A is opened again as its
//! card opens it, an export started there, B' made and A opened again, all before the main thread is given back:
//! back on A, nothing of that export is said or shared (04b). After the sheet of the export proper, it is put away as
//! a tap beside it does, and New meeting made over A's result: B'' is shown without it (05). Between, on A, the
//! diagnostic bundle is asked for as its button asks (`start_diag_export`) and its time changed to the last 5 minutes
//! in the same turn: the path iOS gives is not written to, and neither the bundle nor a share sheet comes (04c).
//!
//! Each look prints what it found and names the screenshot taken of it; the next step waits for the workflow to have
//! saved that picture (`shot-<name>` in the data folder), as the keyboard and Pencil checks do. The WAV is read back:
//! its header, its length against the tone's, that it is not silent; the kept file is compared, byte for byte, with
//! itself before the export. Nothing of the product's paths is changed here.

use super::*;
use std::sync::Mutex;

struct Check {
    started: Instant,
    step: u8,
    last: Instant,
    shot: Option<(&'static str, f32)>,
    /// The kept recording and its bytes and time, before the export.
    kept: Option<(PathBuf, Vec<u8>, Option<std::time::SystemTime>)>,
    /// When the export was started, for how long the sheet took.
    exported_at: Option<Instant>,
    /// An export left to finish while another meeting is shown: the next look waits until it is no longer busy, and
    /// SETTLE after (`idle_at`), for a share sheet that should not come.
    wait_export: bool,
    idle_at: Option<Instant>,
    /// The made-up meeting (A), and when an export of it was last asked for, by the wall clock, for its file's time.
    meeting_a: String,
    asked_at: Option<std::time::SystemTime>,
    results: Vec<(String, bool)>,
}

const SETTLE: Duration = Duration::from_secs(3);
/// As the keyboard check (run 50336887296): once a screenshot took 104 s.
const SHOT_WAIT: Duration = Duration::from_secs(210);
/// How long the export may take to write the WAV and bring up the share sheet, by the monotonic clock: past this it
/// is looked at anyway, and the check fails as it reads. Waiting is never counted as passing.
const SHEET_WAIT: Duration = Duration::from_secs(90);
const SHOTS: usize = 11;
const CHECKS: usize = 34;
/// The step whose look waits for the WAV and the sheet.
const SHEET_STEP: u8 = 19;
/// The step that says how it all went.
const DONE_STEP: u8 = 24;

/// The made-up tone: 3 s of 440 Hz at a third of full scale, at the rate sound is kept.
const TONE_MS: u64 = 3000;
const TONE_HZ: f32 = 440.0;
const TONE_LEVEL: f32 = 0.33;
const RATE: u64 = alcyo_audio::SAMPLE_RATE as u64;
/// What the WAV may differ from the tone by: one 20 ms Opus frame.
const FRAME_SAMPLES: u64 = RATE / 50;
const TITLE: &str = "示例会议 · WAV 导出";
const LINES: [&str; 2] = ["这是一条虚构的示例发言。", "录音是一段合成的固定时长音调。"];

static CHECK: Mutex<Option<Check>> = Mutex::new(None);

fn on() -> bool {
    std::env::var("ALCYO_QA_WAV").is_ok_and(|v| v == "1")
}

fn data_dir() -> Option<PathBuf> {
    std::env::var_os("ALCYO_DATA").map(PathBuf::from)
}

fn shot_taken(shot: &str) -> Option<bool> {
    Some(data_dir()?.join(format!("shot-{shot}")).exists())
}

fn tone() -> Vec<f32> {
    let n = RATE * TONE_MS / 1000;
    (0..n).map(|i| TONE_LEVEL * (2.0 * std::f32::consts::PI * TONE_HZ * i as f32 / RATE as f32).sin()).collect()
}

/// A 16-bit PCM WAV of `samples`, mono at the kept rate: the tone as made, for comparing by ear with the export.
fn pcm_wav(samples: &[f32]) -> Vec<u8> {
    let data = (samples.len() * 2) as u32;
    let mut out = Vec::with_capacity(44 + data as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16_u32.to_le_bytes());
    out.extend_from_slice(&1_u16.to_le_bytes());
    out.extend_from_slice(&1_u16.to_le_bytes());
    out.extend_from_slice(&(RATE as u32).to_le_bytes());
    out.extend_from_slice(&(RATE as u32 * 2).to_le_bytes());
    out.extend_from_slice(&2_u16.to_le_bytes());
    out.extend_from_slice(&16_u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data.to_le_bytes());
    for s in samples {
        out.extend_from_slice(&((s.clamp(-1.0, 1.0) * 32767.0).round() as i16).to_le_bytes());
    }
    out
}

/// What a WAV file says of itself: format, channels, rate, bits, and its samples' count and loudness (RMS, 0..1).
struct Wav {
    format: u16,
    channels: u16,
    rate: u32,
    bits: u16,
    samples: u64,
    rms: f64,
}

fn read_wav(bytes: &[u8]) -> Option<Wav> {
    if bytes.len() < 12 || &bytes[..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return None;
    }
    let u16_at = |i: usize| Some(u16::from_le_bytes(bytes.get(i..i + 2)?.try_into().ok()?));
    let u32_at = |i: usize| Some(u32::from_le_bytes(bytes.get(i..i + 4)?.try_into().ok()?));
    let (mut at, mut fmt, mut data) = (12, None, None);
    while at + 8 <= bytes.len() {
        let size = u32_at(at + 4)? as usize;
        match &bytes[at..at + 4] {
            b"fmt " => fmt = Some((u16_at(at + 8)?, u16_at(at + 10)?, u32_at(at + 12)?, u16_at(at + 22)?)),
            b"data" => data = Some(bytes.get(at + 8..at + 8 + size)?),
            _ => {}
        }
        at += 8 + size + size % 2;
    }
    let (format, channels, rate, bits) = fmt?;
    let data = data?;
    let n = data.len() / 2;
    let sum: f64 = data.chunks_exact(2).map(|b| f64::from(i16::from_le_bytes([b[0], b[1]])) / 32768.0).map(|v| v * v).sum();
    Some(Wav { format, channels, rate, bits, samples: n as u64, rms: if n == 0 { 0.0 } else { (sum / n as f64).sqrt() } })
}

/// Where iOS has the WAV of the made-up meeting written (gpui-pre-ios's new_export_path): its file is there however
/// little the app says of it.
fn a_wav_path() -> PathBuf {
    alcyo_export::with_extension(std::env::temp_dir().join("Export").join(alcyo_export::file_name(ExportKind::Wav, TITLE)), ExportKind::Wav)
}

/// The WAV written there since `asked`: as the tone, 16 kHz mono 16-bit, within a frame of its length, not silent.
fn a_wav_written(asked: Option<std::time::SystemTime>) -> (bool, serde_json::Value) {
    let path = a_wav_path();
    let bytes = std::fs::read(&path).unwrap_or_default();
    let modified = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
    let fresh = matches!((modified, asked), (Some(m), Some(a)) if m >= a);
    let wav = read_wav(&bytes);
    let want = RATE * TONE_MS / 1000;
    let good = fresh && wav.as_ref().is_some_and(|w| w.format == 1 && w.channels == 1 && w.rate == RATE as u32 && w.bits == 16 && w.samples.abs_diff(want) <= FRAME_SAMPLES && w.rms > 0.1);
    (good, serde_json::json!({ "path": path, "bytes": bytes.len(), "written_since_asked": fresh, "samples": wav.as_ref().map(|w| w.samples), "rms": wav.as_ref().map(|w| (w.rms * 1000.0).round() / 1000.0) }))
}

/// Diagnostic bundles in iOS's export folder written since `asked`: by their name's start and end.
fn bundles_since(asked: Option<std::time::SystemTime>) -> Vec<String> {
    let Ok(list) = std::fs::read_dir(std::env::temp_dir().join("Export")) else { return vec![] };
    list.filter_map(Result::ok)
        .filter(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let since = e.metadata().and_then(|m| m.modified()).ok().zip(asked).is_some_and(|(m, a)| m >= a);
            name.starts_with("alcyo-diag-") && name.ends_with(".zip") && since
        })
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect()
}

/// The key window's root view controller, as UIKit has it now.
fn key_root() -> Option<*mut objc2::runtime::AnyObject> {
    use objc2::msg_send;
    use objc2::runtime::{AnyClass, AnyObject, Bool};
    // SAFETY: plain UIKit reads on the main thread (a frame is drawn there), each on what the one before gave.
    unsafe {
        let app: *mut AnyObject = msg_send![AnyClass::get(c"UIApplication")?, sharedApplication];
        let scenes: *mut AnyObject = msg_send![app, connectedScenes];
        let scenes: *mut AnyObject = msg_send![scenes, allObjects];
        let count: usize = msg_send![scenes, count];
        let window_scene = AnyClass::get(c"UIWindowScene")?;
        for i in 0..count {
            let scene: *mut AnyObject = msg_send![scenes, objectAtIndex: i];
            let is: Bool = msg_send![scene, isKindOfClass: window_scene];
            if !is.as_bool() {
                continue;
            }
            let windows: *mut AnyObject = msg_send![scene, windows];
            let n: usize = msg_send![windows, count];
            for w in 0..n {
                let window: *mut AnyObject = msg_send![windows, objectAtIndex: w];
                let key: Bool = msg_send![window, isKeyWindow];
                if key.as_bool() {
                    let root: *mut AnyObject = msg_send![window, rootViewController];
                    return (!root.is_null()).then_some(root);
                }
            }
        }
        None
    }
}

/// Whatever is presented over the window put away, at once, as a tap beside the share sheet puts it away: no target
/// is chosen. Whether there was one.
fn put_away() -> bool {
    use objc2::msg_send;
    use objc2::runtime::{AnyObject, Bool};
    let Some(root) = key_root() else { return false };
    // SAFETY: UIKit on the main thread, on the root view controller just read.
    unsafe {
        let over: *mut AnyObject = msg_send![root, presentedViewController];
        if over.is_null() {
            return false;
        }
        let done = block2::RcBlock::new(|| {});
        let _: () = msg_send![root, dismissViewControllerAnimated: Bool::NO, completion: &*done];
    }
    true
}

/// The view controller presented over the app's window now, topmost, and its class: what the system shows over it.
fn presented() -> Option<(String, bool)> {
    use objc2::msg_send;
    use objc2::runtime::{AnyClass, AnyObject, Bool};
    // SAFETY: plain UIKit reads on the main thread (a frame is drawn there), each on what the one before gave.
    unsafe {
        let app: *mut AnyObject = msg_send![AnyClass::get(c"UIApplication")?, sharedApplication];
        let scenes: *mut AnyObject = msg_send![app, connectedScenes];
        let scenes: *mut AnyObject = msg_send![scenes, allObjects];
        let count: usize = msg_send![scenes, count];
        let window_scene = AnyClass::get(c"UIWindowScene")?;
        for i in 0..count {
            let scene: *mut AnyObject = msg_send![scenes, objectAtIndex: i];
            let is: Bool = msg_send![scene, isKindOfClass: window_scene];
            if !is.as_bool() {
                continue;
            }
            let windows: *mut AnyObject = msg_send![scene, windows];
            let n: usize = msg_send![windows, count];
            for w in 0..n {
                let window: *mut AnyObject = msg_send![windows, objectAtIndex: w];
                let key: Bool = msg_send![window, isKeyWindow];
                if !key.as_bool() {
                    continue;
                }
                let mut top: *mut AnyObject = msg_send![window, rootViewController];
                let mut over = false;
                loop {
                    if top.is_null() {
                        return None;
                    }
                    let next: *mut AnyObject = msg_send![top, presentedViewController];
                    if next.is_null() {
                        break;
                    }
                    top = next;
                    over = true;
                }
                if !over {
                    return None;
                }
                let class: &AnyClass = msg_send![top, class];
                let sheet: Bool = msg_send![top, isKindOfClass: AnyClass::get(c"UIActivityViewController")?];
                return Some((class.name().to_string_lossy().into_owned(), sheet.as_bool()));
            }
        }
        None
    }
}

fn ask_for_landscape() {
    use objc2::msg_send;
    use objc2::runtime::{AnyClass, AnyObject};
    const LANDSCAPE: usize = (1 << 3) | (1 << 4);
    let (Some(app), Some(prefs)) = (AnyClass::get(c"UIApplication"), AnyClass::get(c"UIWindowSceneGeometryPreferencesIOS")) else { return };
    // SAFETY: plain UIKit calls on the main thread, each on what the one before gave.
    unsafe {
        let app: *mut AnyObject = msg_send![app, sharedApplication];
        let scenes: *mut AnyObject = msg_send![app, connectedScenes];
        let scene: *mut AnyObject = msg_send![scenes, anyObject];
        if scene.is_null() {
            return;
        }
        let made: *mut AnyObject = msg_send![prefs, alloc];
        let wanted: *mut AnyObject = msg_send![made, initWithInterfaceOrientations: LANDSCAPE];
        let refused = block2::RcBlock::new(|_error: *mut AnyObject| println!("{{\"qa_wav\":\"geometry request refused\"}}"));
        let _: () = msg_send![scene, requestGeometryUpdateWithPreferences: wanted, errorHandler: &*refused];
    }
}

impl Workbench {
    /// The made-up meeting, made as New meeting makes it, with its lines and a recording of the tone kept as listening
    /// keeps one; saved. Says where the recording is, and writes the tone as made beside the data for the artifact.
    fn qa_wav_meeting(&mut self, cx: &mut Context<Self>) -> Result<(PathBuf, f64), String> {
        self.new_meeting(cx);
        self.live.set_title(TITLE);
        for (i, text) in LINES.iter().enumerate() {
            self.live.add_line(Some(["Sample Speaker A", "Sample Speaker B"][i % 2]), text, None);
        }
        let store = self.store.clone().ok_or("no meeting store (a --synthetic run has none)")?;
        let start = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis());
        let name = format!("audio-{start}.opus");
        let path = store.audio_path(self.live.id(), &name).map_err(|e| format!("{e:#}"))?;
        let samples = tone();
        let seconds = (|| {
            let mut keeper = alcyo_audio::keep::Keeper::create(&path)?;
            keeper.write(&samples)?;
            keeper.finish()
        })()
        .map_err(|e| format!("{e:#}"))?;
        self.live.add_audio(&name, start as f64, TONE_MS as f64);
        self.flush()?;
        if let Some(data) = data_dir() {
            let _ = std::fs::write(data.join("qa-wav-tone-as-made.wav"), pcm_wav(&samples));
        }
        Ok((path, seconds))
    }

    pub(super) fn qa_wav(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !on() {
            return;
        }
        let mut check = CHECK.lock().expect("qa lock");
        let now = Instant::now();
        let check = check.get_or_insert_with(|| Check { started: now, step: 0, last: now, shot: None, kept: None, exported_at: None, wait_export: false, idle_at: None, meeting_a: String::new(), asked_at: None, results: vec![] });
        if check.step > DONE_STEP {
            return;
        }
        window.request_animation_frame();
        if now < check.last + SETTLE || (check.step == 0 && now < check.started + Duration::from_secs(4)) {
            return;
        }
        if let Some((shot, asked)) = check.shot {
            match shot_taken(shot) {
                Some(false) if now < check.last + SHOT_WAIT => return,
                Some(taken) => {
                    let seen = check.started.elapsed().as_secs_f32();
                    let r = |x: f32| (x * 10.0).round() / 10.0;
                    println!("{}", serde_json::json!({ "qa_wav": "shot ack", "shot": shot, "asked_s": r(asked), "ack_seen_s": r(seen), "waited_s": r(seen - asked), "ack": taken }));
                    check.results.push((format!("screenshot {shot} taken"), taken));
                }
                None => {}
            }
            check.shot = None;
        }
        // An export left to finish on another meeting: done, up to SHEET_WAIT from the tap, and SETTLE more.
        if check.wait_export {
            if (self.exporting.is_some() || self.diag.busy) && check.exported_at.is_some_and(|at| at.elapsed() < SHEET_WAIT) {
                return;
            }
            let idle = *check.idle_at.get_or_insert(now);
            if now < idle + SETTLE {
                return;
            }
            check.wait_export = false;
            check.idle_at = None;
        }
        // The export's look waits for the WAV and the sheet, up to SHEET_WAIT from the tap.
        if check.step == SHEET_STEP {
            let up = presented().is_some_and(|(_, sheet)| sheet);
            if !(up && self.exporting.is_none() && self.exported.is_some()) && check.exported_at.is_some_and(|at| at.elapsed() < SHEET_WAIT) {
                return;
            }
        }
        let at = check.started.elapsed().as_secs_f32();
        let size = window.viewport_size();
        let (w, h) = (f32::from(size.width), f32::from(size.height));
        let ok = |check: &mut Check, what: &str, passed: bool| check.results.push((what.to_string(), passed));
        let look = |check: &mut Check, what: &str, shot: &'static str, extra: serde_json::Value| {
            println!("{}", serde_json::json!({ "qa_wav": what, "shot": shot, "at_s": (at * 10.0).round() / 10.0, "window_w": w, "window_h": h, "language": crate::i18n::code(), "found": extra }));
            check.shot = Some((shot, at));
        };
        match check.step {
            0 => {
                ask_for_landscape();
                // The voice packs' first question, in this empty sandbox, is put aside as Later puts it: nothing is
                // downloaded, chosen or granted.
                if self.packs.asking {
                    self.packs.asking = false;
                    println!("{{\"qa_wav\":\"voice packs question put aside (sandbox)\"}}");
                }
                match self.qa_wav_meeting(cx) {
                    Ok((path, seconds)) => {
                        let bytes = std::fs::read(&path).unwrap_or_default();
                        let modified = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
                        println!("{}", serde_json::json!({ "qa_wav": "set up", "meeting": self.live.id(), "title": self.live.title(), "kept": path, "kept_bytes": bytes.len(), "kept_seconds": seconds, "tone_ms": TONE_MS, "tone_hz": TONE_HZ }));
                        ok(check, "a made-up meeting with one kept recording of the tone", self.live.audio().len() == 1 && !bytes.is_empty());
                        ok(check, "the recording kept is as long as the tone", (seconds * 1000.0 - TONE_MS as f64).abs() < 0.5);
                        check.kept = Some((path, bytes, modified));
                    }
                    Err(error) => {
                        println!("{}", serde_json::json!({ "qa_wav": "set up failed", "error": error }));
                        ok(check, "a made-up meeting with one kept recording of the tone", false);
                        ok(check, "the recording kept is as long as the tone", false);
                    }
                }
            }
            // The diagnostic bundle's popover, as the export panel's row opens it: nothing to be exported from it.
            1 => {
                self.toggle_panel(Panel::Diagnostics, cx);
            }
            2 => {
                let o = self.diag.options;
                look(check, "diagnostic bundle, as it opens", "00a-diag-defaults", serde_json::json!({ "panel": format!("{:?}", self.panel), "audio": o.audio, "prompts": o.prompts, "last_minutes": o.last_minutes }));
                ok(check, "the diagnostic bundle opens with sound and the model's words off, the whole meeting", self.panel == Panel::Diagnostics && o == alcyo_diag::bundle::Options::default());
            }
            // The last 5 minutes, as its menu chooses them.
            3 => {
                self.diag.options.choose_time(Some(5));
                self.diag_estimate(cx);
                cx.notify();
            }
            4 => {
                let o = self.diag.options;
                look(check, "diagnostic bundle, the last 5 minutes", "00b-diag-5min", serde_json::json!({ "panel": format!("{:?}", self.panel), "audio": o.audio, "prompts": o.prompts, "last_minutes": o.last_minutes }));
                ok(check, "the last 5 minutes chosen, sound and the model's words off", self.panel == Panel::Diagnostics && o.last_minutes == Some(5) && !o.audio && !o.prompts);
            }
            // Its ⓘ, as a tap on it opens it: the privacy note under what the last minutes hold.
            5 => {
                self.diag.info = true;
                cx.notify();
            }
            6 => {
                let o = self.diag.options;
                look(check, "diagnostic bundle, the last 5 minutes, ⓘ open", "00c-diag-info", serde_json::json!({ "panel": format!("{:?}", self.panel), "info": self.diag.info, "last_minutes": o.last_minutes }));
                ok(check, "the ⓘ is open over the last 5 minutes, nothing else changed", self.panel == Panel::Diagnostics && self.diag.info && o.last_minutes == Some(5) && !o.audio && !o.prompts);
            }
            // A's WAV, as its row starts it, and before the main thread is given back, New meeting as its button
            // makes one: an empty meeting, B, with no recording, its export panel opened as its button opens it.
            7 => {
                check.meeting_a = self.live.id().to_string();
                self.panel = Panel::Export;
                check.asked_at = Some(std::time::SystemTime::now());
                check.exported_at = Some(Instant::now());
                let heard = self.pipeline.meeting_heard();
                self.start_export(ExportKind::Wav, cx);
                let busy = self.exporting.is_some();
                self.new_meeting(cx);
                self.panel = Panel::Export;
                println!("{}", serde_json::json!({ "qa_wav": "A's WAV started, B made at once", "a": check.meeting_a, "b": self.live.id(), "busy_when_left": busy, "meeting_heard": [heard, self.pipeline.meeting_heard()] }));
                check.wait_export = true;
                cx.notify();
            }
            8 => {
                let sheet = presented();
                let (written, file) = a_wav_written(check.asked_at);
                let kept = check.kept.as_ref().is_some_and(|(p, before, modified)| std::fs::read(p).ok().as_deref() == Some(before.as_slice()) && std::fs::metadata(p).and_then(|m| m.modified()).ok() == *modified);
                let on_b = self.live.id() != check.meeting_a && self.live.audio().is_empty();
                look(check, "B's export panel, A's WAV done meanwhile", "04a-b-after-a-wav", serde_json::json!({ "meeting": self.live.id(), "panel": format!("{:?}", self.panel), "exporting": self.exporting.is_some(), "result": self.exported.is_some(), "wav_blocked": self.wav_blocked(), "presented": sheet.as_ref().map(|s| s.0.clone()), "a_wav": file, "kept_as_it_was": kept }));
                ok(check, "A's WAV, finished on B: no longer busy", self.exporting.is_none());
                ok(check, "B, with no recording, has its export panel up and says no result, no Share again", on_b && self.panel == Panel::Export && self.exported.is_none() && self.wav_blocked().is_some());
                ok(check, "no share sheet presented over B", sheet.is_none());
                ok(check, "A's WAV was written all the same, where iOS gave it, as the tone", written);
                ok(check, "A's kept recording is as it was, byte for byte and in time", kept);
            }
            // A again, as its card opens it.
            9 => {
                let a = check.meeting_a.clone();
                self.open_meeting(&a, cx);
                self.panel = Panel::Export;
                cx.notify();
            }
            // On A, with its earlier WAV said nowhere; then A's WAV again, B' made and A opened, before the main
            // thread is given back.
            10 => {
                ok(check, "back on A: its WAV finished on B is not said on it", self.live.id() == check.meeting_a && self.exported.is_none() && self.exporting.is_none());
                let a = check.meeting_a.clone();
                check.asked_at = Some(std::time::SystemTime::now());
                check.exported_at = Some(Instant::now());
                self.start_export(ExportKind::Wav, cx);
                self.new_meeting(cx);
                let b = self.live.id().to_string();
                self.open_meeting(&a, cx);
                self.panel = Panel::Export;
                println!("{}", serde_json::json!({ "qa_wav": "A's WAV started, B' made, A opened again at once", "a": a, "b": b, "shown": self.live.id() }));
                check.wait_export = true;
                cx.notify();
            }
            11 => {
                let sheet = presented();
                let (written, file) = a_wav_written(check.asked_at);
                look(check, "A's export panel, after A → B' → A", "04b-a-b-a", serde_json::json!({ "meeting": self.live.id(), "panel": format!("{:?}", self.panel), "exporting": self.exporting.is_some(), "result": self.exported.is_some(), "presented": sheet.as_ref().map(|s| s.0.clone()), "a_wav": file }));
                ok(check, "A → B' → A: the export no longer busy", self.exporting.is_none());
                ok(check, "A → B' → A: A, its export panel up, says no result of it, no Share again", self.live.id() == check.meeting_a && self.panel == Panel::Export && self.exported.is_none());
                ok(check, "A → B' → A: no share sheet presented", sheet.is_none());
                ok(check, "A → B' → A: the WAV was written all the same, as the tone", written);
            }
            // On A, the diagnostic sheet as its button opens it, the bundle asked for as its Export asks, and the last 5
            // minutes chosen from its menu before the main thread is given back: the bundle asked for is no longer the
            // sheet's.
            12 => {
                self.toggle_panel(Panel::Diagnostics, cx);
                check.asked_at = Some(std::time::SystemTime::now());
                check.exported_at = Some(Instant::now());
                self.start_diag_export(cx);
                let busy = self.diag.busy;
                self.diag_choose(|o| o.choose_time(Some(5)), cx);
                println!("{}", serde_json::json!({ "qa_wav": "diagnostic bundle asked for, the last 5 minutes chosen at once", "meeting": self.live.id(), "busy_when_changed": busy, "last_minutes": self.diag.options.last_minutes }));
                check.wait_export = true;
                cx.notify();
            }
            13 => {
                let sheet = presented();
                let written = bundles_since(check.asked_at);
                let o = self.diag.options;
                look(check, "diagnostic sheet, its bundle asked for before the time changed", "04c-diag-stale", serde_json::json!({ "panel": format!("{:?}", self.panel), "busy": self.diag.busy, "result": self.diag.result.is_some(), "last_minutes": o.last_minutes, "audio": o.audio, "presented": sheet.as_ref().map(|s| s.0.clone()), "bundles_written": written }));
                ok(check, "the bundle asked for, then chosen otherwise: no longer busy", !self.diag.busy);
                ok(check, "the sheet, now on the last 5 minutes, says no bundle and offers no Share again", self.panel == Panel::Diagnostics && self.diag.result.is_none() && o.last_minutes == Some(5) && !o.audio);
                ok(check, "no share sheet presented over the diagnostic sheet", sheet.is_none());
                ok(check, "no bundle written for the older choice", written.is_empty());
            }
            // The export panel, as its button opens it.
            14 => {
                self.panel = Panel::Export;
                cx.notify();
            }
            15 => {
                let blocked = self.wav_blocked();
                look(check, "export panel, WAV row", "01-wav-row", serde_json::json!({ "panel": format!("{:?}", self.panel), "wav_blocked": blocked, "wav_row": t("recording-wav"), "exporting": self.exporting.is_some() }));
                ok(check, "the export panel is up with its WAV row offered", self.panel == Panel::Export && blocked.is_none() && self.exporting.is_none());
                ok(check, "the interface is in Simplified Chinese", crate::i18n::code() == "zh-Hans");
            }
            // More formats, as a tap opens it.
            16 => {
                self.export_more = true;
                cx.notify();
            }
            17 => {
                let blocked = self.wav_blocked();
                look(check, "export panel, More formats open, WAV row", "01b-more-open", serde_json::json!({ "panel": format!("{:?}", self.panel), "more_open": self.export_more, "wav_blocked": blocked, "exporting": self.exporting.is_some() }));
                ok(check, "More formats is open with the WAV row still offered", self.panel == Panel::Export && self.export_more && blocked.is_none() && self.exporting.is_none());
            }
            // The WAV row, as a tap starts it, with More formats open.
            18 => {
                check.exported_at = Some(Instant::now());
                self.start_export(ExportKind::Wav, cx);
            }
            SHEET_STEP => {
                let took = check.exported_at.map(|at| (at.elapsed().as_secs_f32() * 10.0).round() / 10.0);
                let sheet = presented();
                let path = match &self.exported {
                    Some(Exported::Saved { path, .. }) => Some(path.clone()),
                    _ => None,
                };
                let failed = match &self.exported {
                    Some(Exported::Failed(why)) => Some(why.clone()),
                    _ => None,
                };
                let bytes = path.as_ref().and_then(|p| std::fs::read(p).ok()).unwrap_or_default();
                let wav = read_wav(&bytes);
                let want = RATE * TONE_MS / 1000;
                let kept = check.kept.as_ref().map(|(p, before, modified)| {
                    let now = std::fs::read(p).ok();
                    let modified_now = std::fs::metadata(p).and_then(|m| m.modified()).ok();
                    (now.as_deref() == Some(before.as_slice()), modified_now == *modified, p.clone())
                });
                let found = serde_json::json!({
                    "took_s": took, "exported": path, "failed": failed, "wav_bytes": bytes.len(),
                    "wav": wav.as_ref().map(|w| serde_json::json!({ "format": w.format, "channels": w.channels, "rate": w.rate, "bits": w.bits, "samples": w.samples, "ms": w.samples as f64 * 1000.0 / f64::from(w.rate.max(1)), "rms": (w.rms * 1000.0).round() / 1000.0 })),
                    "want_samples": want, "kept_same_bytes": kept.as_ref().map(|k| k.0), "kept_same_time": kept.as_ref().map(|k| k.1),
                    "presented": sheet.as_ref().map(|s| s.0.clone()), "presented_is_activity_sheet": sheet.as_ref().map(|s| s.1),
                });
                look(check, "share sheet presented", "02-sheet", found);
                ok(check, "the export was written, not failed", path.is_some() && failed.is_none() && self.exporting.is_none());
                ok(check, "the file written is a .wav outside the meeting's folder", path.as_ref().is_some_and(|p| p.extension().is_some_and(|e| e == "wav") && kept.as_ref().is_none_or(|k| k.2.parent() != p.parent())));
                ok(check, "the WAV is 16-bit PCM, mono, 16 kHz", wav.as_ref().is_some_and(|w| w.format == 1 && w.channels == 1 && w.rate == RATE as u32 && w.bits == 16));
                ok(check, "the WAV is as long as the tone, within one 20 ms frame", wav.as_ref().is_some_and(|w| w.samples.abs_diff(want) <= FRAME_SAMPLES));
                ok(check, "the WAV is not silent", wav.as_ref().is_some_and(|w| w.rms > 0.1));
                ok(check, "the kept recording is as it was, byte for byte and in time", kept.as_ref().is_some_and(|k| k.0 && k.1));
                ok(check, "the presented view controller is a UIActivityViewController", sheet.as_ref().is_some_and(|s| s.1));
            }
            20 => {
                let sheet = presented();
                let path = match &self.exported {
                    Some(Exported::Saved { path, .. }) => Some(path.clone()),
                    _ => None,
                };
                look(check, "share sheet, left as it is", "03-sheet-settled", serde_json::json!({ "presented": sheet.as_ref().map(|s| s.0.clone()), "presented_is_activity_sheet": sheet.as_ref().map(|s| s.1), "exported_still_there": path.as_ref().map(|p| p.is_file()) }));
                ok(check, "the sheet is still up, no target chosen, the file still there", sheet.as_ref().is_some_and(|s| s.1) && path.is_some_and(|p| p.is_file()));
            }
            // The sheet put away as a tap beside it does, nothing chosen.
            21 => {
                let was = put_away();
                println!("{}", serde_json::json!({ "qa_wav": "share sheet put away", "was_up": was }));
                cx.notify();
            }
            // A with its result and Share again; New meeting over it, its export panel opened.
            22 => {
                ok(check, "the sheet is put away, nothing over A", presented().is_none());
                ok(check, "A says its WAV, with Share again, before New meeting", self.live.id() == check.meeting_a && matches!(self.exported, Some(Exported::Saved { .. })));
                self.new_meeting(cx);
                self.panel = Panel::Export;
                cx.notify();
            }
            23 => {
                let sheet = presented();
                look(check, "B''s export panel, after A's result", "05-b-after-a-result", serde_json::json!({ "meeting": self.live.id(), "panel": format!("{:?}", self.panel), "result": self.exported.is_some(), "wav_blocked": self.wav_blocked(), "presented": sheet.as_ref().map(|s| s.0.clone()) }));
                ok(check, "B'' has its export panel up with no result of A's, no Share again", self.live.id() != check.meeting_a && self.panel == Panel::Export && self.exported.is_none() && self.live.audio().is_empty());
                ok(check, "no share sheet presented over B''", sheet.is_none());
            }
            _ => {
                let failed = check.results.iter().filter(|r| !r.1).count();
                let expected = CHECKS + if data_dir().is_some() { SHOTS } else { 0 };
                let steps: serde_json::Map<String, serde_json::Value> = check.results.iter().map(|(what, ok)| (what.clone(), (if *ok { "verified" } else { "NOT VERIFIED" }).into())).collect();
                let all = if w > h && failed == 0 && check.results.len() == expected { "verified" } else { "NOT VERIFIED" };
                println!("{}", serde_json::json!({ "qa_wav": "done", "window_w": w, "window_h": h, "landscape": w > h, "language": crate::i18n::code(), "steps": steps, "checked": check.results.len(), "expected": expected, "failed": failed, "all": all }));
            }
        }
        check.step += 1;
        check.last = Instant::now();
    }
}
