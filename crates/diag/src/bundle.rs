//! One meeting's diagnostic bundle: a `.zip` with everything a developer needs to see what happened in it.
//!
//! ```text
//! manifest.json                 version, build, commit, system, device, memory, storage, models, what is inside
//! meeting/meeting.json          the meeting as kept, secrets taken out
//! meeting/settings.json         how it was set up: people, language, where sound came from, the model
//! transcript/transcript.jsonl   each line: when, who, what, how long hearing and drawing it took
//! transcript/transcript.txt     the same to read
//! board/page-N/steps.jsonl      every change of board N: when, after which line, the line's operations, the change
//! board/page-N/graph.json       board N as it is now, its hand annotations and their anchors with it
//! board/page-N/annotations.json the hand annotations alone
//! board/page-N/final.png|.svg   board N as it looks
//! board/consolidations.jsonl    each rewrite of the board: before, after, how long
//! board/redraws.jsonl           each redraw after an edit of the transcript: scope, request, before, after
//! events/events.jsonl           the events of the meeting's time, filtered to it ([`crate::event`])
//! logs/app.log                  when each line of the app log was written in the meeting's time, and how long
//! config/…                      every settings file, secrets masked ([`crate::redact`])
//! audio/audio-….opus            the meeting's sound, when it was kept and is asked for
//! ```
//!
//! A meeting's time runs from when it began (or its first line) to its last change, or to now while it is open, a
//! minute either side; "the last N minutes" keeps only the end of it. Events put down to another meeting are left out.
//!
//! Only the last N minutes is a bundle of those minutes alone ([`Options::whole`]), from N minutes before the meeting's
//! end to its end: the lines said in them, the board's changes made in them by how many things each touched, their
//! events by kind, time, size and whether they failed, the app log's times, the settings that are the app's own
//! choices, the device and the versions. Nothing of no known time goes in, nor anything that holds the rest of the
//! meeting: not the meeting as kept, its title, a board, its picture, a board before and after a rewrite, the sound,
//! what the model was told and said, nor the settings files. The sound and the model's words go only in a
//! bundle of the whole meeting, and only when asked for each time; the sound never when part of it was kept out of
//! the meeting (`hushed`), as a command said over a circle: the WAV export, which keeps that silent, is for that.
//!
//! What the model was told and said, a board before and after, and the error of a model's work go in only from events
//! known to be this meeting's ([`crate::Owner`]): an event of no meeting, one written before owners were (whose
//! meeting was the one open when it ended), or one whose meeting was left before it ended keeps its sizes and times
//! alone. The app log says no meeting, so none of its words goes in: only when each line was written and how long
//! it was, as its first line says. The logs themselves stay as they are.

use crate::device::ModelFile;
use crate::redact;
use anyhow::{Context, Result};
use chrono::{Local, TimeZone};
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};

/// What goes in, as the export sheet chooses it. Off by default, each time it is opened: the sound and the model's
/// words are asked for, and only for the whole meeting ([`Options::allowed`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Options {
    /// The meeting's sound, when it was kept.
    pub audio: bool,
    /// What was asked of the model and what it said, word for word. Without it a request keeps its size and times.
    pub prompts: bool,
    /// Only the meeting's last so many minutes, for sending what just went wrong.
    pub last_minutes: Option<u32>,
}

impl Options {
    /// A bundle of the whole meeting, not of its last minutes.
    pub fn whole(&self) -> bool {
        self.last_minutes.is_none()
    }

    /// What of these a bundle of `meeting` (`Live::snapshot`) takes: the sound and the model's words only for the
    /// whole meeting, the sound only when none of it was kept out of the meeting.
    pub fn allowed(&self, meeting: &Value) -> Self {
        Self { audio: self.audio && self.whole() && !hushed(meeting), prompts: self.prompts && self.whole(), last_minutes: self.last_minutes }
    }

    /// Choose the time: a window takes neither the sound nor the model's words, and they are asked for again after.
    pub fn choose_time(&mut self, last_minutes: Option<u32>) {
        self.last_minutes = last_minutes;
        if last_minutes.is_some() {
            self.audio = false;
            self.prompts = false;
        }
    }
}

/// Part of the meeting's sound was kept out of it: the raw files still hold it.
pub fn hushed(meeting: &Value) -> bool {
    meeting["hushed"].as_array().is_some_and(|h| !h.is_empty())
}

/// The choices of "only the last N minutes", `None` for all of it.
pub const LAST_MINUTES: [Option<u32>; 4] = [Some(5), Some(15), Some(30), None];

/// A board as it looks, drawn by the caller (crates/export).
#[derive(Clone, Debug, Default)]
pub struct Board {
    pub png: Option<Vec<u8>>,
    pub svg: Option<String>,
}

/// Everything a bundle is made from.
#[derive(Clone, Debug, Default)]
pub struct Input {
    /// The meeting as it would be saved now (`Live::snapshot`).
    pub meeting: Value,
    /// The folder with its pictures and sound.
    pub meeting_dir: Option<PathBuf>,
    /// How the meeting is set up.
    pub settings: Value,
    /// The logs folder ([`crate::logs_dir`]).
    pub logs: PathBuf,
    /// Settings files: their name in the bundle, and where they are.
    pub configs: Vec<(String, PathBuf)>,
    /// Secrets known to the app (the API key, the proxy's password): never written anywhere in the bundle.
    pub secrets: Vec<String>,
    /// Each board drawn, in order.
    pub boards: Vec<Board>,
    /// The app and the device ([`crate::device::describe`]).
    pub environment: Value,
    pub models: Vec<ModelFile>,
    pub now_ms: u64,
    /// The meeting is open now, so its time runs to now.
    pub open_now: bool,
}

/// How far either side of a meeting's time its events and log are taken.
const MARGIN_MS: u64 = 60_000;
/// Fields of an event left out unless prompts are asked for: what was said to the model and by it.
const PRIVATE: [&str; 5] = ["prompt", "response", "thinking", "outline", "error_reply"];
/// The fields of an event kept as they are in a bundle of the last minutes.
const PLAIN: [&str; 5] = ["t", "mono", "kind", "meeting", "owned"];
/// The others kept there, any words of them as their length ([`quiet`]): how long, how big, whether it failed.
const MEASURES: [&str; 8] = ["ms", "attempt", "ok", "before_nodes", "after_nodes", "avail_mem", "purpose", "error"];
/// The settings kept as they are in a bundle of the last minutes: the app's own choices, words only as one of those it
/// offers (a settings file edited by hand may say anything), not names, addresses, hosts or files.
const PLAIN_SETTINGS: [(&str, &[&str]); 14] = [
    ("participants", &[]),
    ("speakers_heard", &[]),
    ("speech_language", &["auto", "zh-CN", "en-US", "ja-JP"]),
    ("system_speech", &[]),
    ("listen", &["microphone", "computer", "both"]),
    ("diarize", &[]),
    ("keep_audio", &[]),
    ("turn_pages", &[]),
    ("glossary_lines", &[]),
    ("remote_enabled", &[]),
    ("remote_api", &["openai", "anthropic"]),
    ("interface_language", &["auto", "en", "zh", "zh-Hans", "zh-Hant", "ja", "ko", "es", "fr", "de", "pt", "ru", "it"]),
    ("appearance", &["auto", "light", "dark"]),
    ("ipad_layout", &[]),
];
/// What the bundle's app log says first.
pub(crate) const LOG_NOTE: &str = "# For privacy, the app log's words are left out: it says no meeting, and an error may quote what the model was told or said. Each line: when it was written, and how long it was.";
/// The largest settings file carried.
const CONFIG_LIMIT: u64 = 1 << 20;

enum Body {
    Text(String),
    Bytes(Vec<u8>),
    File(PathBuf),
}

struct Entry {
    path: String,
    body: Body,
}

impl Entry {
    fn text(path: impl Into<String>, text: String) -> Self {
        Self { path: path.into(), body: Body::Text(text) }
    }

    fn size(&self) -> u64 {
        match &self.body {
            Body::Text(t) => t.len() as u64,
            Body::Bytes(b) => b.len() as u64,
            Body::File(p) => p.metadata().map_or(0, |m| m.len()),
        }
    }

    /// Already compressed: stored as it is.
    fn packed(&self) -> bool {
        [".opus", ".png", ".ogg", ".m4a", ".jpg"].iter().any(|x| self.path.ends_with(x))
    }
}

fn ms_at(v: &Value) -> Option<u64> {
    v.as_f64().filter(|x| *x > 0.0).map(|x| x as u64).or_else(|| v.as_u64())
}

/// The meeting's time, in Unix milliseconds: see the module's notes.
pub fn range(input: &Input, options: &Options) -> (u64, u64) {
    let m = &input.meeting;
    let lines = m["lines"].as_array().map(Vec::as_slice).unwrap_or_default();
    let line_times: Vec<u64> = lines.iter().filter_map(|l| ms_at(&l["at"])).collect();
    let step_times: Vec<u64> = all_steps(m).iter().flatten().filter_map(|s| ms_at(&s["t"])).collect();
    let start = [ms_at(&m["createdAt"]), line_times.iter().min().copied()].into_iter().flatten().min().unwrap_or(input.now_ms);
    let end = if input.open_now {
        input.now_ms
    } else {
        [ms_at(&m["updatedAt"]), line_times.iter().max().copied(), step_times.iter().max().copied()].into_iter().flatten().max().unwrap_or(input.now_ms)
    };
    match options.last_minutes {
        Some(n) => (end.saturating_sub(u64::from(n) * 60_000).max(start.saturating_sub(MARGIN_MS)), end),
        None => (start.saturating_sub(MARGIN_MS), end + MARGIN_MS),
    }
}

/// Each board's record of changes, as the meeting keeps them.
fn all_steps(m: &Value) -> Vec<Vec<Value>> {
    match m["pages"].as_array().filter(|p| !p.is_empty()) {
        Some(pages) => pages.iter().map(|p| p["steps"].as_array().cloned().unwrap_or_default()).collect(),
        None => vec![m["steps"].as_array().cloned().unwrap_or_default()],
    }
}

/// Each board as it is now.
fn all_graphs(m: &Value) -> Vec<Value> {
    match m["pages"].as_array().filter(|p| !p.is_empty()) {
        Some(pages) => pages.iter().enumerate().map(|(i, p)| if Some(i as u64) == m["page"].as_u64() && !m["graph"].is_null() { m["graph"].clone() } else { p["graph"].clone() }).collect(),
        None => vec![m["graph"].clone()],
    }
}

fn iso(ms: u64) -> String {
    Local.timestamp_millis_opt(ms as i64).single().map_or_else(String::new, |t| t.to_rfc3339_opts(chrono::SecondsFormat::Millis, false))
}

/// The day a log file is for, local time, of a moment.
fn day(ms: u64) -> Option<chrono::NaiveDate> {
    Local.timestamp_millis_opt(ms as i64).single().map(|t| t.date_naive())
}

/// When an event happened, read from its start without reading the rest.
fn event_time(line: &str) -> Option<u64> {
    let digits = line.strip_prefix("{\"t\":")?;
    let end = digits.find(|c: char| !c.is_ascii_digit())?;
    digits[..end].parse().ok()
}

/// When an app log line was written, from its start; `None` for a line that goes on from the one before.
fn log_time(line: &str) -> Option<u64> {
    let stamp = line.split(' ').next()?;
    chrono::DateTime::parse_from_rfc3339(stamp).ok().map(|t| t.timestamp_millis() as u64)
}

/// The log files of `prefix` for the days of `from..to`, a day either side for clocks that moved.
fn files_for(logs: &Path, prefix: &str, from: u64, to: u64) -> Vec<PathBuf> {
    let (Some(first), Some(last)) = (day(from), day(to)) else { return vec![] };
    let (first, last) = (first - chrono::Duration::days(1), last + chrono::Duration::days(1));
    crate::writer::log_files(logs).into_iter().filter(|(d, p, _)| *d >= first && *d <= last && p.file_name().is_some_and(|n| n.to_string_lossy().starts_with(prefix))).map(|(_, p, _)| p).collect()
}

/// The events of the meeting's time, as the bundle keeps them: another meeting's left out, secrets masked, and what
/// was said to the model only when `prompts`.
fn events(input: &Input, id: &str, from: u64, to: u64, options: &Options) -> Vec<Value> {
    let prompts = options.prompts;
    let mut out = vec![];
    for path in files_for(&input.logs, "events-", from, to) {
        let Ok(file) = std::fs::File::open(&path) else { continue };
        for line in BufReader::new(file).lines().map_while(std::result::Result::ok) {
            if !event_time(&line).is_some_and(|t| (from..=to).contains(&t)) {
                continue;
            }
            let Ok(mut event) = serde_json::from_str::<Value>(&line) else { continue };
            if event["meeting"].as_str().is_some_and(|m| m != id) {
                continue;
            }
            let sure = event["meeting"] == id && event[crate::OWNED] == true;
            let kind = event["kind"].as_str().unwrap_or_default();
            let boards = kind == "board.consolidate" || kind == "board.redraw";
            // The model's work, whose error may say anything it was told or said.
            let work = ["model.", "board.", "lasso.", "summary."].iter().any(|k| kind.starts_with(k));
            if let Some(map) = event.as_object_mut() {
                let mut left_out = false;
                if !sure || !prompts {
                    let before = map.len();
                    map.retain(|k, _| !PRIVATE.contains(&k.as_str()));
                    left_out |= map.len() != before;
                    if work && map.remove("error").is_some() {
                        left_out = true;
                    }
                }
                if (!sure || !options.whole()) && boards {
                    for side in ["before", "after"] {
                        if let Some(board) = map.remove(side) {
                            map.insert(format!("{side}_nodes"), json!(board["nodes"].as_array().map(Vec::len)));
                            left_out = true;
                        }
                    }
                }
                if !options.whole() {
                    let before = map.len();
                    map.retain(|k, _| PLAIN.contains(&k.as_str()) || MEASURES.contains(&k.as_str()));
                    left_out |= map.len() != before;
                    for (key, value) in map.iter_mut() {
                        if MEASURES.contains(&key.as_str()) {
                            left_out |= quiet(value);
                        }
                    }
                }
                if left_out {
                    map.insert("text_left_out".into(), json!(true));
                }
            }
            redact::json(&mut event);
            out.push(event);
        }
    }
    out.sort_by_key(|e| e["t"].as_u64().unwrap_or(0));
    out
}

/// A number, yes or no and nothing kept as they are; words, a list or a group given only as how long it is, whatever
/// it holds. Whether it was.
fn quiet(value: &mut Value) -> bool {
    let size = match value {
        Value::String(s) => format!("({} characters)", s.chars().count()),
        Value::Array(all) => format!("({} items)", all.len()),
        Value::Object(map) => format!("({} items)", map.len()),
        _ => return false,
    };
    *value = json!(size);
    true
}

/// How many things a board change touched, in place of them.
fn touched(d: &Value) -> usize {
    match d {
        Value::Object(map) => map.values().map(touched).sum(),
        Value::Array(all) => all.len(),
        _ => 0,
    }
}

/// The app log of the meeting's time, without its words ([`LOG_NOTE`]).
fn log(input: &Input, from: u64, to: u64) -> String {
    let mut out = format!("{LOG_NOTE}\n");
    for path in files_for(&input.logs, "app-", from, to) {
        let Ok(file) = std::fs::File::open(&path) else { continue };
        let mut inside = false;
        for line in BufReader::new(file).lines().map_while(std::result::Result::ok) {
            let stamp = log_time(&line).map(|t| (t, line.split(' ').next().unwrap_or_default()));
            if let Some((t, _)) = stamp {
                inside = (from..=to).contains(&t);
            }
            if inside {
                let (when, words) = stamp.map_or(("  goes on", line.as_str()), |(_, when)| (when, &line[when.len()..]));
                out.push_str(&format!("{when} ({} characters)\n", words.trim_start_matches(' ').chars().count()));
            }
        }
    }
    out
}

/// The transcript, a line of JSON each and as text, of the lines said within `from..to`; a line of no time only in
/// the `whole` meeting's. In its last minutes what was drawn for a line is how many operations, and its marks are
/// yes or no.
fn transcript(m: &Value, from: u64, to: u64, whole: bool) -> (String, String) {
    let (mut jsonl, mut text) = (String::new(), String::new());
    for (i, line) in m["lines"].as_array().map(Vec::as_slice).unwrap_or_default().iter().enumerate() {
        let at = ms_at(&line["at"]);
        if !at.map_or(whole, |t| (from..=to).contains(&t)) {
            continue;
        }
        let ops = if whole { line["ops"].clone() } else { json!(line["ops"].as_str().map(|o| o.lines().count())) };
        let mut row = json!({
            "index": i,
            "at": at,
            "when": at.map(iso),
            "speaker": line["speaker"],
            "text": line["text"],
            "page": line["page"],
            "asr_ms": line["heard"]["asrMs"],
            "model_ms": line["ms"],
            "ops": ops,
            "failed": line["failed"],
            "also": line["also"],
            "manual": line["manual"],
            "id": line["id"],
            // An edited line keeps what was heard; a deleted or merged one stays, marked (#362).
            "heard_text": line["heard"]["text"],
            "heard_speaker": line["heard"]["speaker"],
            "edited": line["edited"],
            "deleted": line["deleted"],
            "merged_into": line["mergedInto"],
        });
        if !whole {
            for mark in ["failed", "manual", "edited", "deleted"] {
                row[mark] = json!(!row[mark].is_null() && row[mark] != false);
            }
            row["also"] = json!(row["also"].as_array().map(|a| a.iter().filter(|v| v.is_string()).cloned().collect::<Vec<_>>()));
            row["merged_into"] = json!(row["merged_into"].as_u64());
        }
        jsonl.push_str(&row.to_string());
        jsonl.push('\n');
        let who = line["speaker"].as_str().unwrap_or("?");
        let when = at.map(iso).unwrap_or_default();
        let mut notes = vec![];
        if line["deleted"].as_bool().unwrap_or(false) {
            notes.push("deleted".to_string());
        }
        if let Some(into) = line["mergedInto"].as_u64() {
            notes.push(format!("merged into [{into}]"));
        }
        let heard_text = line["heard"]["text"].as_str().filter(|h| Some(*h) != line["text"].as_str());
        let heard_who = line["heard"]["speaker"].as_str().filter(|h| Some(*h) != line["speaker"].as_str());
        if heard_text.is_some() || heard_who.is_some() {
            let mut was = vec![];
            if let Some(h) = heard_who {
                was.push(format!("{h} said it"));
            }
            if let Some(h) = heard_text {
                was.push(h.to_string());
            }
            notes.push(format!("edited; heard: {}", was.join(": ")));
        }
        let note = if notes.is_empty() { String::new() } else { format!(" ({})", notes.join("; ")) };
        text.push_str(&format!("[{i}] {when} {who}: {}{note}\n", line["text"].as_str().unwrap_or_default()));
    }
    (jsonl, text)
}

/// A board's changes, each with the line it followed and the operations drawn for that line; in the last minutes
/// only those made within `from..to`, each by how many things it touched rather than with them or its line.
fn steps_jsonl(m: &Value, steps: &[Value], from: u64, to: u64, whole: bool) -> String {
    let lines = m["lines"].as_array().map(Vec::as_slice).unwrap_or_default();
    let mut out = String::new();
    for (i, step) in steps.iter().enumerate() {
        let after = step["line"].as_u64().map(|n| n as usize);
        if !whole {
            if !ms_at(&step["t"]).is_some_and(|t| (from..=to).contains(&t)) {
                continue;
            }
            let row = json!({ "step": i, "t": step["t"], "when": ms_at(&step["t"]).map(iso), "from": step["from"].as_array().map(|f| f.iter().filter_map(Value::as_u64).collect::<Vec<_>>()), "edit": step["edit"].as_u64(), "after_line": after.and_then(|n| n.checked_sub(1)), "touched": touched(&step["d"]) });
            out.push_str(&row.to_string());
            out.push('\n');
            continue;
        }
        let said = after.and_then(|n| n.checked_sub(1)).and_then(|n| lines.get(n));
        let row = json!({
            "step": i,
            "t": step["t"],
            "when": ms_at(&step["t"]).map(iso),
            // The lines this change was drawn from, where the step says, and the edit it redrew (#362).
            "from": step["from"],
            "edit": step["edit"],
            "after_line": after.and_then(|n| n.checked_sub(1)),
            "line_text": said.map(|l| l["text"].clone()),
            "ops": said.map(|l| l["ops"].clone()),
            "d": step["d"],
        });
        out.push_str(&row.to_string());
        out.push('\n');
    }
    out
}

/// Everything that goes in, before the manifest.
fn entries(input: &Input, options: &Options) -> Vec<Entry> {
    let m = &input.meeting;
    let id = m["id"].as_str().unwrap_or_default();
    let options = &options.allowed(m);
    let whole = options.whole();
    let (from, to) = range(input, options);
    let mut out = vec![];
    if whole {
        let mut meeting = m.clone();
        redact::json(&mut meeting);
        out.push(Entry::text("meeting/meeting.json", serde_json::to_string_pretty(&meeting).unwrap_or_default()));
    }
    let mut settings = input.settings.clone();
    if let Some(map) = settings.as_object_mut().filter(|_| !whole) {
        for (key, value) in map.iter_mut() {
            let offered = PLAIN_SETTINGS.iter().find(|(k, _)| *k == key.as_str()).map(|(_, offered)| *offered);
            if !offered.is_some_and(|offered| value.as_str().map_or(!value.is_array() && !value.is_object(), |v| offered.contains(&v))) {
                quiet(value);
            }
        }
    }
    redact::json(&mut settings);
    out.push(Entry::text("meeting/settings.json", serde_json::to_string_pretty(&settings).unwrap_or_default()));
    let (jsonl, text) = transcript(m, from, to, whole);
    out.push(Entry::text("transcript/transcript.jsonl", jsonl));
    out.push(Entry::text("transcript/transcript.txt", text));
    let graphs = all_graphs(m);
    for (i, steps) in all_steps(m).iter().enumerate() {
        let n = i + 1;
        out.push(Entry::text(format!("board/page-{n}/steps.jsonl"), steps_jsonl(m, steps, from, to, whole)));
        if !whole {
            continue;
        }
        let graph = graphs.get(i).cloned().unwrap_or(Value::Null);
        out.push(Entry::text(format!("board/page-{n}/annotations.json"), serde_json::to_string_pretty(&graph["annotations"]).unwrap_or_default()));
        out.push(Entry::text(format!("board/page-{n}/graph.json"), serde_json::to_string_pretty(&graph).unwrap_or_default()));
        if let Some(board) = input.boards.get(i) {
            if let Some(png) = &board.png {
                out.push(Entry { path: format!("board/page-{n}/final.png"), body: Body::Bytes(png.clone()) });
            }
            if let Some(svg) = &board.svg {
                out.push(Entry::text(format!("board/page-{n}/final.svg"), svg.clone()));
            }
        }
    }
    let events = events(input, id, from, to, options);
    let mut consolidations = String::new();
    let mut redraws = String::new();
    let mut kept = String::new();
    for mut event in events {
        let kind = event["kind"].clone();
        if kind == "board.consolidate" || kind == "board.redraw" {
            let file = if kind == "board.redraw" { &mut redraws } else { &mut consolidations };
            file.push_str(&event.to_string());
            file.push('\n');
            // The boards themselves are in their own file; the timeline keeps how big they were.
            for side in ["before", "after"] {
                let nodes = event[side]["nodes"].as_array().map(Vec::len);
                if let Some(map) = event.as_object_mut() {
                    if map.remove(side).is_some() {
                        map.insert(format!("{side}_nodes"), json!(nodes));
                    }
                }
            }
        }
        kept.push_str(&event.to_string());
        kept.push('\n');
    }
    // Whole boards: in the last minutes there are none, the timeline keeps their sizes.
    if whole {
        out.push(Entry::text("board/consolidations.jsonl", consolidations));
        out.push(Entry::text("board/redraws.jsonl", redraws));
    }
    out.push(Entry::text("events/events.jsonl", kept));
    out.push(Entry::text("logs/app.log", log(input, from, to)));
    // Settings files may hold words of the person's own, a glossary or a prompt: summed up in settings.json instead.
    for (name, path) in input.configs.iter().filter(|_| whole) {
        if path.metadata().map_or(true, |m| !m.is_file() || m.len() > CONFIG_LIMIT) {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(path) else { continue };
        out.push(Entry::text(format!("config/{name}"), redact::config_file(name, &text, &input.secrets)));
    }
    if options.audio {
        if let Some(dir) = &input.meeting_dir {
            let mut taken = std::collections::HashSet::new();
            for a in m["audio"].as_array().map(Vec::as_slice).unwrap_or_default() {
                let Some(file) = a["file"].as_str() else { continue };
                // Only plain file names, each once, and a file itself rather than a link: nothing from outside the
                // meeting's folder.
                if file.contains(['/', '\\']) || file.starts_with('.') || !taken.insert(file) {
                    continue;
                }
                let path = dir.join(file);
                if path.symlink_metadata().is_ok_and(|m| m.is_file()) && std::fs::File::open(&path).is_ok() {
                    out.push(Entry { path: format!("audio/{file}"), body: Body::File(path) });
                }
            }
        }
    }
    // Nothing the app knows to be secret leaves in a text.
    for entry in &mut out {
        if let Body::Text(text) = &mut entry.body {
            *text = redact::scrub(text, &input.secrets);
        }
    }
    out
}

fn manifest(input: &Input, options: &Options, entries: &[Entry]) -> String {
    let m = &input.meeting;
    let asked = *options;
    let options = &options.allowed(m);
    let (from, to) = range(input, options);
    let mut left_out = vec![];
    if asked.audio && !options.audio {
        left_out.push(if asked.whole() { "audio: part of the sound was kept out of the meeting (hushed)" } else { "audio: only with the whole meeting" });
    }
    if asked.prompts && !options.prompts {
        left_out.push("prompts: only with the whole meeting");
    }
    if !options.whole() {
        left_out.push("the last minutes alone: not the meeting as kept, its title, the boards as they are or look, whole boards of a rewrite, settings files, sound, the model's words; events keep their kind, times, sizes and whether they failed; settings only the choices the app offers, the rest as its length");
    }
    let title = if options.whole() { m["title"].clone() } else { Value::Null };
    let mut manifest = json!({
        "format": 1,
        "made": iso(input.now_ms),
        "environment": input.environment,
        "meeting": {
            "id": m["id"],
            "title": title,
            "created": ms_at(&m["createdAt"]).map(iso),
            "updated": ms_at(&m["updatedAt"]).map(iso),
            "lines": m["lines"].as_array().map_or(0, Vec::len),
            "boards": all_steps(m).len(),
            "open_now": input.open_now,
        },
        "range": { "from": from, "to": to, "from_iso": iso(from), "to_iso": iso(to) },
        "options": { "audio": options.audio, "prompts": options.prompts, "last_minutes": options.last_minutes },
        "left_out": left_out,
        "models": input.models.iter().map(ModelFile::json).collect::<Vec<_>>(),
        "contents": entries.iter().map(|e| json!({ "path": e.path, "bytes": e.size() })).collect::<Vec<_>>(),
    });
    redact::json(&mut manifest);
    redact::scrub(&serde_json::to_string_pretty(&manifest).unwrap_or_default(), &input.secrets)
}

/// About how big the bundle will be, in bytes: text packs to about a fifth.
pub fn estimate(input: &Input, options: &Options) -> u64 {
    entries(input, options).iter().map(|e| if matches!(e.body, Body::Text(_)) { e.size() / 5 } else { e.size() }).sum::<u64>() + 4096
}

/// What was written.
#[derive(Debug)]
pub struct Written {
    pub bytes: u64,
    pub files: usize,
}

/// Write the bundle to `out`, beside it first and moved into place, so a failure leaves nothing half written.
pub fn write(input: &Input, options: &Options, out: &Path) -> Result<Written> {
    let entries = entries(input, options);
    let manifest = manifest(input, options, &entries);
    let (file, part) = temporary_beside(out)?;
    let written = (|| -> Result<()> {
        let mut zip = zip::ZipWriter::new(file);
        // Dated when made, rather than the format's 1980.
        let now = Local::now();
        let when = {
            use chrono::{Datelike, Timelike};
            zip::DateTime::from_date_and_time(now.year() as u16, now.month() as u8, now.day() as u8, now.hour() as u8, now.minute() as u8, now.second() as u8).unwrap_or_default()
        };
        let deflated = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated).large_file(true).last_modified_time(when);
        let stored = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored).large_file(true).last_modified_time(when);
        zip.start_file("manifest.json", deflated)?;
        zip.write_all(manifest.as_bytes())?;
        for entry in &entries {
            zip.start_file(entry.path.as_str(), if entry.packed() { stored } else { deflated })?;
            match &entry.body {
                Body::Text(text) => zip.write_all(text.as_bytes())?,
                Body::Bytes(bytes) => zip.write_all(bytes)?,
                Body::File(path) => {
                    std::io::copy(&mut std::fs::File::open(path).with_context(|| format!("reading {}", path.display()))?, &mut zip)?;
                }
            }
        }
        zip.finish()?.sync_all()?;
        Ok(())
    })();
    if let Err(e) = written {
        let _ = std::fs::remove_file(&part);
        return Err(e);
    }
    std::fs::rename(&part, out).inspect_err(|_| {
        let _ = std::fs::remove_file(&part);
    })?;
    Ok(Written { bytes: out.metadata().map_or(0, |m| m.len()), files: entries.len() + 1 })
}

/// A new file beside `out` to write it in, under a name nothing has: made only if no file or link is there, else tried
/// under another. Only this file is ever removed after.
fn temporary_beside(out: &Path) -> Result<(std::fs::File, PathBuf)> {
    let name = out.file_name().context("the path has no file name")?.to_string_lossy().into_owned();
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    for attempt in 0..100_u32 {
        let path = out.with_file_name(format!(".alcyo-{}-{stamp}-{attempt}.part", std::process::id()));
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file) => return Ok((file, path)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e).with_context(|| format!("writing {}", out.display())),
        }
    }
    anyhow::bail!("Could not find a free name to write {} under.", out.display())
}

/// `alcyo-diag-<meeting title>-<yyyymmdd-hhmm>.zip`, the title kept to what any file system takes.
pub fn file_name(title: &str, when: chrono::DateTime<Local>) -> String {
    let mut safe: String = title.chars().map(|c| if c.is_control() || "/\\:*?\"<>|".contains(c) { '-' } else { c }).collect::<String>().trim().trim_matches('.').to_string();
    if safe.chars().count() > 60 {
        safe = safe.chars().take(60).collect::<String>().trim_end().to_string();
    }
    // Within what a file name holds (255 bytes) with the rest of it (29), however many bytes its characters take.
    while safe.len() > 200 {
        safe.pop();
    }
    if safe.is_empty() {
        safe = "meeting".into();
    }
    format!("alcyo-diag-{safe}-{}.zip", when.format("%Y%m%d-%H%M"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    const KEY: &str = "sk-live-0123456789abcdefSECRET";
    /// Everything asked for, of the whole meeting: as a person turns it on.
    const ALL: Options = Options { audio: true, prompts: true, last_minutes: None };
    const PASSWORD: &str = "pr0xy-pa55word!";

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("alcyo-bundle-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn an_edited_transcript_keeps_both_texts() {
        let m = json!({ "lines": [
            { "text": "那就先留着选项一。", "speaker": "D", "at": 1000, "heard": { "asrMs": 100, "text": "那就删掉选项一。", "speaker": "E" }, "edited": { "at": 2000, "kinds": ["text", "speaker"] } },
            { "text": "钱", "speaker": "D", "at": 1100, "mergedInto": 0 },
            { "text": "嗯", "speaker": "B", "at": 1200, "deleted": true },
        ] });
        let (jsonl, text) = transcript(&m, 0, u64::MAX, true);
        let rows: Vec<Value> = jsonl.lines().map(|l| serde_json::from_str(l).unwrap()).collect();
        assert_eq!(rows[0]["heard_text"], "那就删掉选项一。");
        assert_eq!(rows[0]["heard_speaker"], "E");
        assert_eq!(rows[1]["merged_into"], 0);
        assert_eq!(rows[2]["deleted"], true);
        assert!(text.contains("D: 那就先留着选项一。 (edited; heard: E said it: 那就删掉选项一。)"), "{text}");
        assert!(text.contains("钱 (merged into [0])") && text.contains("嗯 (deleted)"), "{text}");
    }

    /// A meeting of 20 minutes from `t0`, a line a minute, with an event and a log line a minute, another meeting's
    /// event between, a settings file and a kept recording, and the secrets scattered where a careless writer would
    /// copy them from.
    fn sample(dir: &Path) -> (Input, u64) {
        let t0: u64 = Local.with_ymd_and_hms(2026, 11, 26, 10, 0, 0).unwrap().timestamp_millis() as u64;
        let minute = 60_000;
        let logs = dir.join("logs");
        std::fs::create_dir_all(&logs).unwrap();
        let stamp = day(t0).unwrap().format("%Y%m%d").to_string();
        let mut events = String::new();
        let mut app = String::new();
        for i in 0..20 {
            let t = t0 + i * minute;
            events += &crate::record("model.request", json!({ "model": "local", "ms": 900 + i, "prompt": format!("prompt {i} with {KEY}"), "response": "N 「x」", "owned": true }), Some("m-1"), t, i as f64 * 60.0);
            events.push('\n');
            events += &crate::record("model.request", json!({ "model": "other" }), Some("m-2"), t + 1, 0.0);
            events.push('\n');
            app += &format!("{} line {i}\n  goes on {i}\n", iso(t));
        }
        events += &crate::record("board.consolidate", json!({ "before": { "nodes": [1, 2, 3] }, "after": { "nodes": [1] }, "ms": 5000, "owned": true }), Some("m-1"), t0 + 19 * minute + 5, 0.0);
        events.push('\n');
        // Long before: another day's events stay out.
        events += &crate::record("app.start", json!({}), None, t0 - 3 * 3_600_000, 0.0);
        events.push('\n');
        std::fs::write(logs.join(format!("events-{stamp}.jsonl")), events).unwrap();
        std::fs::write(logs.join(format!("app-{stamp}.log")), app + &format!("{} the key was {KEY}\n", iso(t0 + 2 * minute))).unwrap();
        let config = dir.join("remote.json");
        std::fs::write(&config, json!({ "baseUrl": "https://api.example", "apiKey": KEY, "proxyPassword": PASSWORD, "proxyUrl": format!("http://me:{PASSWORD}@proxy:8080"), "model": "m" }).to_string()).unwrap();
        let meeting_dir = dir.join("m-1");
        std::fs::create_dir_all(&meeting_dir).unwrap();
        std::fs::write(meeting_dir.join("audio-1.opus"), b"OggS fake sound").unwrap();
        let lines: Vec<Value> = (0..20).map(|i| json!({ "text": format!("line {i}"), "speaker": if i % 2 == 0 { "A" } else { "B" }, "at": t0 + i * minute, "ms": 800, "ops": format!("N 「n{i}」"), "heard": { "asrMs": 120 } })).collect();
        let steps: Vec<Value> = (0..20).map(|i| json!({ "t": t0 + i * minute + 900, "line": i + 1, "d": { "nodes": { "set": [{ "id": format!("n{i}"), "label": format!("n{i}") }] } } })).collect();
        let meeting = json!({
            "id": "m-1", "title": "Weekly / sync", "createdAt": t0, "updatedAt": t0 + 19 * minute + 1000,
            "lines": lines, "steps": steps, "page": 0,
            "pages": [{ "graph": { "nodes": [], "annotations": [{ "tool": "pen", "points": [[1.0, 2.0]], "anchor": "n1" }] }, "steps": steps }],
            "audio": [{ "file": "audio-1.opus", "start": t0, "ms": 20 * minute }, { "file": "../escape.opus", "start": t0, "ms": 1 }],
            "remote": { "apiKey": KEY },
        });
        let input = Input {
            meeting,
            meeting_dir: Some(meeting_dir),
            settings: json!({ "participants": 2, "language": "zh-CN", "listen": "microphone", "proxy": format!("http://me:{PASSWORD}@proxy:8080") }),
            logs,
            configs: vec![("remote.json".into(), config)],
            secrets: vec![KEY.into(), PASSWORD.into()],
            boards: vec![Board { png: Some(b"\x89PNG fake".to_vec()), svg: Some("<svg/>".into()) }],
            environment: json!({ "app": { "version": "0.34.1" } }),
            models: vec![ModelFile { name: "a.gguf".into(), bytes: 3, sha256: "abc".into() }],
            now_ms: t0 + 3 * 3_600_000,
            open_now: false,
        };
        (input, t0)
    }

    fn read_all(path: &Path) -> Vec<(String, Vec<u8>)> {
        let mut zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
        (0..zip.len())
            .map(|i| {
                let mut file = zip.by_index(i).unwrap();
                let name = file.name().unwrap().to_string();
                let mut bytes = vec![];
                file.read_to_end(&mut bytes).unwrap();
                (name, bytes)
            })
            .collect()
    }

    fn text_of<'a>(files: &'a [(String, Vec<u8>)], name: &str) -> &'a str {
        std::str::from_utf8(&files.iter().find(|(n, _)| n == name).unwrap_or_else(|| panic!("no {name}")).1).unwrap()
    }

    #[test]
    fn a_bundle_holds_the_whole_meeting() {
        let dir = scratch("whole");
        let (input, t0) = sample(&dir);
        let out = dir.join("out.zip");
        // A file of the person's own, named as the temporary file once was, stays as it is.
        std::fs::write(dir.join(".out.zip.part"), b"mine").unwrap();
        let written = write(&input, &ALL, &out).unwrap();
        assert_eq!(std::fs::read(dir.join(".out.zip.part")).unwrap(), b"mine");
        // To look at one, or try `alcyo-tools diag` on it.
        if let Some(keep) = std::env::var_os("ALCYO_KEEP_SAMPLE_BUNDLE") {
            std::fs::copy(&out, keep).unwrap();
        }
        let files = read_all(&out);
        let names: Vec<&str> = files.iter().map(|(n, _)| n.as_str()).collect();
        for name in ["manifest.json", "meeting/meeting.json", "meeting/settings.json", "transcript/transcript.jsonl", "transcript/transcript.txt", "board/page-1/steps.jsonl", "board/page-1/graph.json", "board/page-1/annotations.json", "board/page-1/final.png", "board/page-1/final.svg", "board/consolidations.jsonl", "events/events.jsonl", "logs/app.log", "config/remote.json", "audio/audio-1.opus"] {
            assert!(names.contains(&name), "{name} missing from {names:?}");
        }
        assert_eq!(written.files, files.len());
        assert!(!names.iter().any(|n| n.contains("escape")), "a sound file named outside the meeting's folder stays out");
        let manifest: Value = serde_json::from_str(text_of(&files, "manifest.json")).unwrap();
        assert_eq!(manifest["meeting"]["id"], "m-1");
        assert_eq!(manifest["models"][0]["sha256"], "abc");
        assert_eq!(manifest["environment"]["app"]["version"], "0.34.1");
        let events = text_of(&files, "events/events.jsonl");
        assert_eq!(events.lines().count(), 21, "this meeting's 20 requests and its consolidation; another meeting's and another time's left out");
        assert!(events.contains("\"before_nodes\":3") && !events.contains("\"before\":"), "the timeline keeps the size of a consolidation, not the board");
        assert!(text_of(&files, "board/consolidations.jsonl").contains("\"before\":{\"nodes\":[1,2,3]}"));
        assert!(events.contains("prompt 0"), "prompts go in when asked for");
        assert_eq!(text_of(&files, "transcript/transcript.jsonl").lines().count(), 20);
        let log = text_of(&files, "logs/app.log");
        assert!(log.starts_with(LOG_NOTE) && log.contains(&format!("{} (6 characters)\n  goes on (9 characters)\n", iso(t0 + 3 * 60_000))), "{log}");
        assert!(!log.contains("line 3") && !log.contains("goes on 3"), "times and sizes, not words");
        let steps = text_of(&files, "board/page-1/steps.jsonl");
        let first: Value = serde_json::from_str(steps.lines().next().unwrap()).unwrap();
        assert_eq!((first["after_line"].as_u64(), first["ops"].as_str()), (Some(0), Some("N 「n0」")));
        assert!(text_of(&files, "board/page-1/annotations.json").contains("\"anchor\": \"n1\""));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The test #360 asks for: no secret the app knows of is anywhere in a bundle, whatever was asked for.
    #[test]
    fn no_secret_is_anywhere_in_a_bundle() {
        let dir = scratch("secrets");
        let (input, _) = sample(&dir);
        for options in [ALL, Options { audio: false, prompts: false, last_minutes: Some(5) }] {
            let out = dir.join("out.zip");
            write(&input, &options, &out).unwrap();
            let raw = std::fs::read(&out).unwrap();
            for (name, bytes) in read_all(&out).iter().chain(std::iter::once(&("(the zip itself)".to_string(), raw))) {
                for secret in &input.secrets {
                    assert!(!bytes.windows(secret.len()).any(|w| w == secret.as_bytes()), "{secret} in {name}");
                }
            }
            let files = read_all(&out);
            if !options.whole() {
                assert!(!files.iter().any(|(n, _)| n.starts_with("config/")), "the last minutes take no settings file");
                continue;
            }
            let config: Value = serde_json::from_str(text_of(&files, "config/remote.json")).unwrap();
            assert_eq!(config["apiKey"], "set (30 characters, sk…ET)", "whether it is set, and its ends");
            assert_eq!(config["proxyPassword"], "set (15 characters, pr…d!)");
            assert_eq!(config["model"], "m");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_last_minutes_and_privacy_are_kept_to() {
        let dir = scratch("filter");
        let (input, t0) = sample(&dir);
        let out = dir.join("out.zip");
        write(&input, &Options { audio: false, prompts: false, last_minutes: Some(5) }, &out).unwrap();
        let files = read_all(&out);
        let transcript = text_of(&files, "transcript/transcript.jsonl");
        let first: Value = serde_json::from_str(transcript.lines().next().unwrap()).unwrap();
        // The meeting ends with its last change, 19 minutes and a second in: five minutes back reaches line 15.
        assert_eq!(first["index"], 15);
        assert_eq!(transcript.lines().count(), 5);
        let events = text_of(&files, "events/events.jsonl");
        assert!(events.lines().all(|l| serde_json::from_str::<Value>(l).unwrap()["t"].as_u64().unwrap() >= t0 + 14 * 60_000));
        assert!(!events.contains("\"prompt\"") && !events.contains("\"response\"") && events.contains("\"text_left_out\":true"), "{events}");
        assert!(events.contains("\"ms\":915"), "sizes and times stay");
        assert!(!files.iter().any(|(n, _)| n.starts_with("audio/")));
        assert!(!text_of(&files, "logs/app.log").contains("line 3\n"));
        assert_eq!(text_of(&files, "board/page-1/steps.jsonl").lines().count(), 5, "the board's changes of those minutes");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The block found in 0.36.4: a summary asked in m-2, m-1 opened 70 ms after, the reply 4.7 s later, put down to
    /// m-1 with m-2's prompt and reply. As this version writes it, as earlier ones did, and as an event of no meeting:
    /// none of the other meeting's words goes into m-1's bundle, nor into m-2's from where it is not sure, by default
    /// or not; their sizes and times do, and m-1's own requests keep theirs.
    #[test]
    fn only_words_known_to_be_the_meetings_go_in() {
        let dir = scratch("owner");
        let (mut input, t0) = sample(&dir);
        let stamp = day(t0).unwrap().format("%Y%m%d").to_string();
        let (t, words) = (t0 + 10 * 60_000, "WORDS OF ANOTHER MEETING");
        let late = [
            // This version: m-2's, no longer owned once m-1 opened.
            crate::record("model.request", json!({ "purpose": "summary", "ms": 4700, "prompt": words, "response": words }), Some("m-2"), t, 0.0),
            // An earlier one: put down to the meeting open when it ended, a retry's error quoting the reply.
            crate::record("model.request", json!({ "purpose": "summary", "attempt": 2, "ms": 4701, "prompt": words, "response": words, "error": format!("the model's reply is not JSON (x): y; it began: {words}") }), Some("m-1"), t + 1, 0.0),
            crate::record("model.request", json!({ "ms": 4702, "prompt": words, "thinking": words }), None, t + 2, 0.0),
            crate::record("board.consolidate", json!({ "ok": false, "ms": 4703, "before": { "nodes": [1, 2] }, "outline": words, "error": format!("bad; the reply began: {words}") }), Some("m-1"), t + 3, 0.0),
        ];
        let events = input.logs.join(format!("events-{stamp}.jsonl"));
        let mut kept = std::fs::read_to_string(&events).unwrap();
        kept += &(late.join("\n") + "\n");
        std::fs::write(&events, &kept).unwrap();
        let app = input.logs.join(format!("app-{stamp}.log"));
        let mut log = std::fs::read_to_string(&app).unwrap();
        // A reply quoted over 40 short lines, each stamped as the app log stamps them, and the rest of one cut off
        // where the day's log ended: no words of either go in, however they are laid out.
        log += &format!("{} summary failed: model answered: {{\"error\":\n", iso(t + 4));
        for _ in 0..40 {
            log += &format!("{} {}\n", iso(t + 4), &words[..4]);
        }
        log += &format!("{words}\n{} {words}}}\n", iso(t + 5));
        std::fs::write(&app, log).unwrap();
        for options in [ALL, Options::default()] {
            for meeting in ["m-1", "m-2"] {
                input.meeting["id"] = json!(meeting);
                let out = dir.join("out.zip");
                write(&input, &options, &out).unwrap();
                let files = read_all(&out);
                for (name, bytes) in &files {
                    assert!(!String::from_utf8_lossy(bytes).contains(words), "{meeting}: another meeting's words in {name}");
                }
                let events: Vec<Value> = text_of(&files, "events/events.jsonl").lines().map(|l| serde_json::from_str(l).unwrap()).collect();
                let at = |ms: u64| events.iter().find(|e| e["ms"] == ms);
                assert!(at(4702).is_some_and(|e| e["text_left_out"] == true), "an event of no meeting keeps its times");
                let log = text_of(&files, "logs/app.log");
                assert!(log.starts_with(LOG_NOTE) && !log.contains(&words[..4]) && log.contains(&format!("{} (4 characters)\n", iso(t + 4))), "{log}");
                if meeting == "m-2" {
                    assert!(at(4700).is_some_and(|e| e["text_left_out"] == true && e["purpose"] == "summary"), "the late request, as a request");
                    continue;
                }
                assert!(at(4700).is_none(), "the other meeting's own events stay out");
                let retry = at(4701).expect("its stats stay");
                assert!(retry.get("error").is_none() && retry["text_left_out"] == true && retry["attempt"] == 2);
                assert!(at(4703).is_some_and(|e| e["before_nodes"] == 2 && e.get("error").is_none() && e["ok"] == false));
                let consolidations = text_of(&files, "board/consolidations.jsonl");
                assert!(consolidations.contains("\"before_nodes\":2") && consolidations.contains("\"before\":{\"nodes\":[1,2,3]}"), "{consolidations}");
                assert_eq!(text_of(&files, "events/events.jsonl").contains("prompt 3"), options.prompts, "this meeting's own requests keep their words when asked for");
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_open_meeting_runs_to_now() {
        let dir = scratch("open");
        let (mut input, t0) = sample(&dir);
        input.open_now = true;
        input.now_ms = t0 + 30 * 60_000;
        assert_eq!(range(&input, &Options::default()), (t0 - MARGIN_MS, t0 + 31 * 60_000));
        assert_eq!(range(&input, &Options { last_minutes: Some(15), ..Options::default() }).0, t0 + 15 * 60_000);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_size_is_estimated_near_enough() {
        let dir = scratch("estimate");
        let (input, _) = sample(&dir);
        let out = dir.join("out.zip");
        let written = write(&input, &ALL, &out).unwrap();
        let estimate = estimate(&input, &ALL);
        assert!(estimate > written.bytes / 4 && estimate < written.bytes * 4, "{estimate} for {}", written.bytes);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// ci371's case: a meeting with a hushed second, the last 5 minutes asked for with the sound and the prompts on.
    /// Nothing from before those minutes goes in, in any file, nor the sound or the model's words; what was said in
    /// them does, as do the sizes and times around it.
    #[test]
    fn the_last_minutes_hold_those_minutes_alone() {
        let dir = scratch("window");
        let (mut input, t0) = sample(&dir);
        let minute = 60_000;
        // As short and plain as a name, a number or an error code can be.
        let (outside, inside) = ("OutsideWord9", "INSIDE-MARK");
        // The window: from five minutes before the last change, 19 minutes and a second in.
        let from = t0 + 14 * minute + 1000;
        let m = &mut input.meeting;
        m["title"] = json!(format!("title {outside}"));
        m["hushed"] = json!([[t0 + 17 * minute, t0 + 17 * minute + 1000]]);
        m["lines"][3]["text"] = json!(format!("line 3 {outside}"));
        m["lines"][17]["text"] = json!(format!("line 17 {inside}"));
        m["lines"][16]["ops"] = json!(format!("N 「{outside}」\nE 「a」 「b」"));
        m["lines"][18]["failed"] = json!(outside);
        m["lines"][18]["edited"] = json!({ outside: 1 });
        let lines = m["lines"].as_array_mut().unwrap();
        lines.push(json!({ "text": format!("just before {outside}"), "speaker": "A", "at": from - 1 }));
        lines.push(json!({ "text": format!("just in {inside}"), "speaker": "A", "at": from }));
        lines.push(json!({ "text": format!("no time {outside}") }));
        for steps in ["/pages/0/steps", "/steps"] {
            let steps = m.pointer_mut(steps).unwrap();
            steps[3]["d"] = json!({ "nodes": { "set": [{ "id": "n3", "label": outside }] } });
            steps[18]["d"] = json!({ "nodes": { "set": [{ "id": "n3", "label": outside }, { "id": "n18", "label": outside }] } });
        }
        m["pages"][0]["graph"] = json!({ "nodes": [{ "id": "n3", "label": outside }], "annotations": [] });
        input.boards = vec![Board { png: Some(outside.as_bytes().to_vec()), svg: Some(format!("<svg>{outside}</svg>")) }];
        std::fs::write(input.meeting_dir.as_ref().unwrap().join("audio-1.opus"), format!("OggS {outside}")).unwrap();
        let config = dir.join("glossary.txt");
        std::fs::write(&config, outside).unwrap();
        input.configs.push(("glossary.txt".into(), config));
        for key in ["proxy_user", "input", "remote_model", "speech_language", "appearance"] {
            input.settings[key] = json!(outside);
        }
        // A service of one's own is named by its host.
        input.settings["remote_base_url"] = json!(format!("https://{outside}.example/v1"));
        input.settings["remote_provider"] = json!(format!("{outside}.example"));
        input.settings["remote_api"] = json!("openai");
        input.settings["proxy"] = json!({ outside: [outside] });
        let stamp = day(t0).unwrap().format("%Y%m%d").to_string();
        let events = input.logs.join(format!("events-{stamp}.jsonl"));
        let mut kept = std::fs::read_to_string(&events).unwrap();
        for (kind, fields) in [
            ("speech.engine", json!({ "note": format!("{inside} said"), "model": "sense-voice.v2", "ms": 7001 })),
            ("board.consolidate", json!({ "before": { "nodes": [{ "label": outside }] }, "after": { "nodes": [] }, "ms": 7002, "owned": true })),
            ("board.tidy_said", json!({ "said": format!("\"{outside}\""), "ms": 7003, "owned": true })),
            ("audio.route", json!({ "reason": outside, "error": outside, outside: true, "ms": 7004 })),
        ] {
            kept += &(crate::record(kind, fields, Some("m-1"), t0 + 18 * minute, 0.0) + "\n");
        }
        // Just before the minutes, and after the meeting's end: neither is of them.
        kept += &(crate::record("speech.engine", json!({ "note": outside }), Some("m-1"), from - 1, 0.0) + "\n");
        kept += &(crate::record("speech.engine", json!({ "note": outside }), Some("m-1"), from + 5 * minute + 1, 0.0) + "\n");
        std::fs::write(&events, kept).unwrap();
        let out = dir.join("out.zip");
        write(&input, &Options { audio: true, prompts: true, last_minutes: Some(5) }, &out).unwrap();
        let files = read_all(&out);
        for (name, bytes) in &files {
            assert!(!String::from_utf8_lossy(bytes).contains(outside), "from outside the minutes, in {name}");
        }
        let names: Vec<&str> = files.iter().map(|(n, _)| n.as_str()).collect();
        for name in ["meeting/meeting.json", "board/page-1/graph.json", "board/page-1/annotations.json", "board/page-1/final.png", "board/page-1/final.svg", "board/consolidations.jsonl", "board/redraws.jsonl", "config/remote.json", "config/glossary.txt", "audio/audio-1.opus"] {
            assert!(!names.contains(&name), "{name} in {names:?}");
        }
        let transcript: Vec<Value> = text_of(&files, "transcript/transcript.jsonl").lines().map(|l| serde_json::from_str(l).unwrap()).collect();
        assert_eq!(transcript.iter().map(|l| l["index"].as_u64().unwrap()).collect::<Vec<_>>(), [15, 16, 17, 18, 19, 21], "the minutes' lines, from the first moment of them; none of no time");
        assert_eq!(transcript[1]["ops"], 2, "what was drawn for a line, as how many operations");
        assert!(text_of(&files, "transcript/transcript.txt").contains(&format!("line 17 {inside}")) && text_of(&files, "transcript/transcript.txt").contains(&format!("just in {inside}")));
        let steps: Vec<Value> = text_of(&files, "board/page-1/steps.jsonl").lines().map(|l| serde_json::from_str(l).unwrap()).collect();
        assert_eq!(steps.iter().map(|s| s["step"].as_u64().unwrap()).collect::<Vec<_>>(), [15, 16, 17, 18, 19]);
        assert!(steps[3]["touched"] == 2 && steps[3].get("d").is_none() && steps[3].get("line_text").is_none() && steps[3]["after_line"] == 18, "how many things a change touched, not them");
        assert_eq!((transcript[3]["failed"].as_bool(), transcript[3]["edited"].as_bool()), (Some(true), Some(true)), "marks as yes or no");
        let events: Vec<Value> = text_of(&files, "events/events.jsonl").lines().map(|l| serde_json::from_str(l).unwrap()).collect();
        let at = |ms: u64| events.iter().find(|e| e["ms"] == ms).unwrap_or_else(|| panic!("no event of {ms} ms"));
        assert!(at(7001).get("note").is_none() && at(7001).get("model").is_none() && at(7001)["text_left_out"] == true, "only what is measured");
        let keys: std::collections::BTreeSet<&str> = at(7004).as_object().unwrap().keys().map(String::as_str).collect();
        assert_eq!(keys, ["error", "kind", "meeting", "mono", "ms", "t", "text_left_out"].into(), "a failure stays one, as its length");
        assert_eq!(at(7004)["error"], "(12 characters)");
        assert!(at(7002)["before_nodes"] == 1 && at(7002).get("before").is_none());
        assert!(events.iter().all(|e| (from..=from + 5 * minute).contains(&e["t"].as_u64().unwrap())) && !events.iter().any(|e| e.get("prompt").is_some()));
        let settings: Value = serde_json::from_str(text_of(&files, "meeting/settings.json")).unwrap();
        assert_eq!((settings["participants"].as_u64(), settings["listen"].as_str(), settings["remote_api"].as_str()), (Some(2), Some("microphone"), Some("openai")), "the app's own choices as they are");
        assert_eq!((settings["input"].as_str(), settings["speech_language"].as_str(), settings["remote_provider"].as_str()), (Some("(12 characters)"), Some("(12 characters)"), Some("(20 characters)")), "anything else as its length");
        let manifest: Value = serde_json::from_str(text_of(&files, "manifest.json")).unwrap();
        assert_eq!(manifest["options"], json!({ "audio": false, "prompts": false, "last_minutes": 5 }), "what went in, not what was asked");
        assert_eq!((manifest["range"]["from"].as_u64(), manifest["range"]["to"].as_u64()), (Some(from), Some(from + 5 * minute)), "to the meeting's end, no further");
        assert!(manifest["meeting"]["title"].is_null() && manifest["left_out"].as_array().unwrap().len() == 3, "{manifest}");
        // The same meeting, the whole of it and everything asked for: all of it, but the sound, part of which was
        // kept out of the meeting.
        write(&input, &ALL, &out).unwrap();
        let files = read_all(&out);
        let names: Vec<&str> = files.iter().map(|(n, _)| n.as_str()).collect();
        assert!(names.contains(&"meeting/meeting.json") && names.contains(&"board/page-1/final.png") && !names.contains(&"audio/audio-1.opus"), "{names:?}");
        assert!(text_of(&files, "transcript/transcript.txt").contains(&format!("line 3 {outside}")) && text_of(&files, "events/events.jsonl").contains("prompt 3"));
        let manifest: Value = serde_json::from_str(text_of(&files, "manifest.json")).unwrap();
        assert_eq!(manifest["options"], json!({ "audio": false, "prompts": true, "last_minutes": null }));
        assert!(manifest["left_out"][0].as_str().unwrap().contains("hushed"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The sound goes only when asked for, of the whole meeting, none of it kept out: each file once, and only a file
    /// of the meeting's folder itself.
    #[test]
    fn the_sound_goes_only_when_asked_for_and_safe() {
        let dir = scratch("sound");
        let (mut input, t0) = sample(&dir);
        let out = dir.join("out.zip");
        let sound = |input: &Input, options: &Options| -> Vec<String> {
            write(input, options, &out).unwrap();
            read_all(&out).into_iter().map(|(n, _)| n).filter(|n| n.starts_with("audio/")).collect()
        };
        assert!(sound(&input, &Options::default()).is_empty(), "off unless asked for");
        assert!(!text_of(&read_all(&out), "events/events.jsonl").contains("prompt 0"), "the model's words too");
        input.meeting["audio"].as_array_mut().unwrap().push(json!({ "file": "audio-1.opus", "start": t0 + 1, "ms": 1 }));
        #[cfg(unix)]
        {
            std::fs::write(dir.join("elsewhere.opus"), b"OggS").unwrap();
            std::os::unix::fs::symlink(dir.join("elsewhere.opus"), input.meeting_dir.as_ref().unwrap().join("audio-2.opus")).unwrap();
            input.meeting["audio"].as_array_mut().unwrap().push(json!({ "file": "audio-2.opus", "start": t0, "ms": 1 }));
        }
        assert_eq!(sound(&input, &ALL), ["audio/audio-1.opus"], "a file named twice goes once; a link stays out");
        assert!(sound(&input, &Options { last_minutes: Some(30), ..ALL }).is_empty(), "the whole meeting's only");
        input.meeting["hushed"] = json!([[t0 + 1000, t0 + 2000]]);
        assert!(sound(&input, &ALL).is_empty(), "never with a stretch kept out");
        let mut chosen = ALL;
        chosen.choose_time(Some(5));
        chosen.choose_time(None);
        assert_eq!(chosen, Options::default(), "a window takes them off; back to the whole, they are asked for again");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_file_is_named_for_the_meeting_and_when() {
        let when = Local.with_ymd_and_hms(2026, 11, 26, 9, 5, 0).unwrap();
        assert_eq!(file_name("Weekly / sync: Q4?", when), "alcyo-diag-Weekly - sync- Q4--20261126-0905.zip");
        assert_eq!(file_name("  ", when), "alcyo-diag-meeting-20261126-0905.zip");
        assert_eq!(file_name("周会", when), "alcyo-diag-周会-20261126-0905.zip");
        assert_eq!(file_name(&"😀".repeat(60), when), format!("alcyo-diag-{}-20261126-0905.zip", "😀".repeat(50)), "within 255 bytes");
    }
}
