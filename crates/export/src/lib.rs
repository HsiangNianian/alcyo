//! Writing a meeting out as a file. Everything is taken from a frozen copy, so carrying on with the
//! meeting while a file is written cannot change it.

pub mod animate;
pub mod float;
#[cfg(target_vendor = "apple")]
mod apple;
pub mod ink;
mod live;
pub mod markdown;
#[cfg(windows)]
mod media_foundation;
pub mod mp4;
pub mod pdf;
pub mod replay_page;
pub mod share;
mod webm;

use anyhow::{bail, Context, Result};
use alcyo_board::glyphs::{Glyphs, HanziSource};
use alcyo_board::graph::Graph;
use alcyo_meetings::{Live, PageImage, ViewOnly};
use chrono::TimeZone;
use serde_json::Value;
use std::path::{Path, PathBuf};

/// The kept sound's sample rate: 16 kHz, one channel.
pub const SOUND_RATE: u32 = 16_000;

/// Whether this build makes MP4 video: on Apple's platforms and on Windows, whose system encoders write H.264 and AAC
/// (VideoToolbox and AudioToolbox, Media Foundation). Elsewhere the video with sound is WebM only.
pub const MP4: bool = cfg!(any(target_vendor = "apple", windows));

/// Whether MP4 video can be made on this machine: where the build makes it, and on Windows only when Media Foundation
/// is there, which the N editions lack without the Media Feature Pack (`mp4_missing`).
#[cfg(windows)]
pub fn mp4() -> bool {
    media_foundation::available()
}

#[cfg(not(windows))]
pub fn mp4() -> bool {
    MP4
}

/// The build makes MP4 video but this machine can't: a Windows without Media Foundation. The export panel says so,
/// beside the WebM video, which still works.
pub fn mp4_missing() -> bool {
    MP4 && !mp4()
}

/// A meeting's kept sound, ready to go into a file: its pieces as `(when each began, in ms since the epoch,
/// and how long it is, in ms)`, laid end to end, the whole of it as Opus packets, and as samples for a format
/// that carries other sound than Opus.
pub struct Sound {
    pub pieces: Vec<(f64, f64)>,
    /// The identification header, the look-ahead in samples at 16 kHz, and evenly long packets.
    pub head: Vec<u8>,
    pub pre_skip: u64,
    pub packet_ms: u64,
    pub packets: Vec<Vec<u8>>,
    /// The sound itself, at `SOUND_RATE`, for the MP4's AAC.
    pub samples: Vec<f32>,
}

impl Sound {
    /// How long the sound is, in ms.
    fn ms(&self) -> f64 {
        self.packets.len() as f64 * self.packet_ms as f64
    }

    fn pre_skip_ns(&self) -> u64 {
        self.pre_skip * 1_000_000_000 / 16_000
    }

    /// The sound alone, as a WebM file a browser plays.
    fn webm(&self) -> Vec<u8> {
        let audio = webm::Audio { head: &self.head, pre_skip_ns: self.pre_skip_ns(), packet_ms: self.packet_ms, packets: &self.packets };
        webm::write(None, Some(audio), self.packets.len() as f64 * self.packet_ms as f64)
    }

    /// Where each step falls in the sound, in ms.
    fn times_ms(&self, steps: &[Value]) -> Vec<f64> {
        alcyo_board::steps::sound_times(steps, &self.pieces).into_iter().map(|s| s * 1000.0).collect()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Markdown,
    Png,
    Svg,
    /// The whole meeting as the replay shows it, as a GIF for chats and documents: the same board at each moment as
    /// the videos, without sound, its quiet stretches cut short and the whole sped up to stay small (`live::gif`).
    Gif,
    /// The whole meeting as a WebM video (AV1 and Opus) with its kept sound, in real time: the board as it stood at
    /// each moment, as the replay shows it. For browsers and sites.
    LiveVideo,
    /// The same video as an MP4 (H.264 and AAC), which chat apps and phones play. Only where `MP4` is true.
    Mp4,
    Pdf,
    ReplayPage,
    /// The meeting's recording alone, 16-bit PCM at 16 kHz mono: written straight from the kept files
    /// (`alcyo_keep::wav`), never from a frozen board, so a meeting with no board has one too.
    Wav,
}

impl Kind {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Markdown => "md",
            Self::Png => "png",
            Self::Svg => "svg",
            Self::Gif => "gif",
            Self::LiveVideo => "webm",
            Self::Mp4 => "mp4",
            Self::Pdf => "pdf",
            Self::ReplayPage => "html",
            Self::Wav => "wav",
        }
    }

    /// Markdown and PDF cover the whole meeting; a picture is of the board on screen.
    pub fn needs_a_drawn_board(self) -> bool {
        matches!(self, Self::Png | Self::Svg | Self::Gif)
    }

    /// The videos are of the whole meeting with its sound, and need a recording.
    pub fn needs_sound(self) -> bool {
        matches!(self, Self::LiveVideo | Self::Mp4)
    }

    /// The recording alone, made from the kept files rather than rendered ([`Kind::Wav`]).
    pub fn is_recording(self) -> bool {
        self == Self::Wav
    }

    /// Whether this machine can make it: MP4 only where the system encodes it.
    pub fn available(self) -> bool {
        self != Self::Mp4 || mp4()
    }

    pub fn from_path(path: &Path) -> Option<Self> {
        match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
            "md" => Some(Self::Markdown),
            "png" => Some(Self::Png),
            "svg" => Some(Self::Svg),
            "pdf" => Some(Self::Pdf),
            "gif" => Some(Self::Gif),
            "webm" => Some(Self::LiveVideo),
            "mp4" => Some(Self::Mp4),
            "html" => Some(Self::ReplayPage),
            "wav" => Some(Self::Wav),
            _ => None,
        }
    }
}

/// One line of the transcript.
#[derive(Clone, Debug, PartialEq)]
pub struct Said {
    pub speaker: Option<String>,
    pub text: String,
    pub page: u64,
    /// A note about a hand-made change rather than something said.
    pub manual: bool,
    /// Others heard talking at the same time, whose words were lost under this line; an empty name is
    /// someone not yet named (#295).
    pub also: Vec<String>,
}

impl Said {
    /// The lines as kept, each line's text as `text_of` gives it: a note about a change made by hand can be
    /// shown in the reader's language rather than as kept.
    pub fn from_stored(lines: &[Value], text_of: &dyn Fn(&Value) -> String) -> Vec<Self> {
        // Deleted lines, and lines merged into another, are not part of the transcript (#362).
        alcyo_meetings::shown(lines)
            .map(|(_, l)| Self {
                speaker: l["speaker"].as_str().filter(|s| !s.is_empty()).map(str::to_string),
                text: text_of(l),
                page: l["page"].as_u64().unwrap_or(0),
                manual: l["manual"].as_bool().unwrap_or(false),
                also: l["also"].as_array().map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect()).unwrap_or_default(),
            })
            .collect()
    }

    /// "（同时在说：B）" or " (also speaking: B)" after the line, or nothing.
    pub fn also_note(&self, english: bool) -> String {
        if self.also.is_empty() {
            return String::new();
        }
        let someone = if english { "someone" } else { "有人" };
        let names: Vec<&str> = self.also.iter().map(|n| if n.is_empty() { someone } else { n.as_str() }).collect();
        if english { format!(" (also speaking: {})", names.join(", ")) } else { format!("（同时在说：{}）", names.join("、")) }
    }
}

/// The words of a meeting, for the formats that carry text.
#[derive(Clone, Debug)]
pub struct Doc {
    pub title: String,
    /// When the file is made, for Markdown (beside when the meeting began, where they differ).
    pub exported: String,
    /// When the meeting began, for PDF, the replay and Markdown.
    pub began: String,
    pub summary: String,
    pub boards: Vec<Graph>,
    pub lines: Vec<Said>,
    /// The language of the headings, which follows the interface as in the older app.
    pub english: bool,
    /// The meeting has imported pages or free-edit content that cannot be exported yet.
    pub omits_visuals: bool,
}

/// Everything needed to write any format, captured at one moment.
pub struct Frozen {
    pub doc: Doc,
    pages: Vec<ink::Composed>,
    current: usize,
    /// Every board with its record. A replay page lays out each step, so it does that on its own glyphs.
    replay_pages: Vec<replay_page::Page>,
    hanzi: HanziSource,
    /// The meeting's kept sound, for the formats that carry it, when the caller has read it.
    pub sound: Option<Sound>,
    /// The kept sound's pieces as the meeting lists them, `(when each began, in ms since the epoch, how long)`: where
    /// each step falls in the sound, for a GIF, which shows the replay without reading the sound itself.
    heard: Vec<(f64, f64)>,
}

/// A finished file, and whether anything had to be left out of it.
pub struct Output {
    pub bytes: Vec<u8>,
    pub text_left_out: bool,
}

fn stamp(when: chrono::DateTime<chrono::Local>) -> String {
    when.format("%Y-%m-%d %H:%M").to_string()
}

/// Laying out needs the glyphs, which the caller keeps; the slow drawing waits for `render`.
/// `images` are each board's page image, in the order of `Live::board_images`; `asset` reads any other
/// picture the meeting keeps, by its name, as clips brought from elsewhere are.
/// The text of a line as kept, for callers with nothing to show it in another language.
pub fn kept_text(line: &Value) -> String {
    line["text"].as_str().unwrap_or_default().to_string()
}

/// `text_of` gives each transcript line's text as it should read.
pub fn freeze(live: &Live, english: bool, text_of: &dyn Fn(&Value) -> String, glyphs: &mut Glyphs, hanzi: HanziSource, images: &[Option<PageImage>], asset: &dyn Fn(&str) -> Option<PageImage>) -> Frozen {
    let (doc, replay_pages) = words_and_boards(live, english, text_of, images, asset);
    let pages = replay_pages.iter().map(|p| ink::compose_board(&p.graph, &p.memory, p.image.as_ref(), &p.sources, glyphs)).collect();
    let heard = live.audio().into_iter().map(|(_, start, ms)| (start, ms)).collect();
    Frozen { doc, pages, current: live.page(), replay_pages, hanzi, sound: None, heard }
}

/// The meeting's words, and each board with its record, its page and the pictures its clips are cut from:
/// what a replay or a live page needs, without laying anything out.
pub fn words_and_boards(live: &Live, english: bool, text_of: &dyn Fn(&Value) -> String, images: &[Option<PageImage>], asset: &dyn Fn(&str) -> Option<PageImage>) -> (Doc, Vec<replay_page::Page>) {
    let boards = live.board_pages();
    let image_of = |i: usize| images.get(i).and_then(Option::as_ref);
    let began = live.created_at().and_then(|ms| chrono::Local.timestamp_millis_opt(ms as i64).single()).unwrap_or_else(chrono::Local::now);
    let pages = boards
        .iter()
        .zip(live.board_steps())
        .enumerate()
        .map(|(i, ((graph, memory), steps))| {
            // A board's clip pictures come from its own page, or from a picture the meeting keeps.
            let mut sources = ink::Sources::new();
            if let Some(page) = image_of(i) {
                sources.insert(String::new(), page.clone());
            }
            for clip in graph.nodes.iter().filter_map(|n| n.clip()).filter(|c| !c.src.is_empty()) {
                if !sources.contains_key(&clip.src) {
                    if let Some(image) = asset(&clip.src) {
                        sources.insert(clip.src.clone(), image);
                    }
                }
            }
            // Each step's lines as said by then, as the app's replay reads them.
            let steps = alcyo_board::steps::with_lines_said(steps, &live.lines);
            replay_page::Page { graph: graph.clone(), memory: memory.clone(), steps, image: image_of(i).cloned(), sources }
        })
        .collect();
    let doc = Doc {
        title: live.title().to_string(),
        exported: stamp(chrono::Local::now()),
        began: stamp(began),
        summary: live.summary().to_string(),
        boards: boards.into_iter().map(|(graph, _)| graph).collect(),
        lines: Said::from_stored(&live.lines, text_of),
        english,
        omits_visuals: live.read_only == Some(ViewOnly::ImportedContent),
    };
    (doc, pages)
}

impl Frozen {
    pub fn render(self, kind: Kind) -> Result<Output> {
        self.render_with(kind, None).map(|(output, _)| output)
    }

    /// The file in `kind`, and beside it the same thing in `also` when that comes from the same work: a PNG with an
    /// SVG, from the same drawing; an MP4 with the WebM video, from the same plan. The share sheet offers the second
    /// to the apps that don't take the first (`share::friendly`). It is left out, and said why on the log, if it could
    /// not be made, or if it is no rendering of the same thing.
    pub fn render_with(self, kind: Kind, also: Option<Kind>) -> Result<(Output, Option<Vec<u8>>)> {
        let Self { doc, pages, current, replay_pages, hanzi, sound, heard } = self;
        let text_only = |bytes: Vec<u8>| Output { bytes, text_left_out: false };
        let extra = |made: Result<Vec<u8>>| match made {
            Ok(bytes) => Some(bytes),
            Err(error) => {
                eprintln!("could not make the share sheet's copy: {error:#}");
                None
            }
        };
        match kind {
            Kind::Markdown => Ok((text_only(markdown::markdown(&doc, current).into_bytes()), None)),
            Kind::Pdf => {
                let drawn: Vec<ink::Drawn> = pages.into_iter().map(ink::Composed::draw).collect();
                Ok((pdf::pdf(&doc, &drawn)?, None))
            }
            Kind::ReplayPage => {
                let mut glyphs = Glyphs::load(hanzi)?;
                Ok((text_only(replay_page::replay_page(&doc, &replay_pages, &mut glyphs, sound.as_ref()).into_bytes()), None))
            }
            Kind::LiveVideo | Kind::Mp4 => {
                let sound = sound.context("This meeting kept no sound.")?;
                let mut glyphs = Glyphs::load(hanzi)?;
                // The board as it stood at each moment, as the replay shows it, on the sound's clock.
                let scene = live::Meeting::new(&replay_pages, &|steps| sound.times_ms(steps), current, &mut glyphs)?;
                if scene.is_empty() {
                    bail!("The board is empty.");
                }
                let plan = live::plan(&scene, sound.ms());
                let video = |kind: Kind| if kind == Kind::Mp4 { live::mp4(&scene, &plan, &sound) } else { live::webm(&scene, &plan, &sound) };
                let output = text_only(video(kind)?);
                let also = also.filter(|a| a.needs_sound() && *a != kind && a.available()).and_then(|a| extra(video(a)));
                Ok((output, also))
            }
            // The GIF shows the meeting as the videos do, timed as the replay plays it: on the sound's clock when the
            // meeting kept some, at the replay's own pace when not. It has no sound, so it is sped up to stay small.
            Kind::Gif => {
                let mut glyphs = Glyphs::load(hanzi)?;
                let pieces = sound.as_ref().map_or(heard, |s| s.pieces.clone());
                let moments = |steps: &[Value]| {
                    let times = if pieces.is_empty() { alcyo_board::steps::paced_ms(steps) } else { alcyo_board::steps::sound_times(steps, &pieces).into_iter().map(|s| s * 1000.0).collect() };
                    live::gif_times(&times)
                };
                let scene = live::Meeting::new(&replay_pages, &moments, current, &mut glyphs)?;
                if scene.is_empty() {
                    bail!("The board is empty.");
                }
                Ok((text_only(live::gif(&scene)?), None))
            }
            Kind::Wav => bail!("A WAV is written from the kept recording, not from the boards."),
            Kind::Png | Kind::Svg => {
                let page = pages.into_iter().nth(current).context("no board to export")?;
                let drawn = page.draw();
                if drawn.strokes.is_empty() && drawn.page.is_none() {
                    bail!("The board is empty.");
                }
                let picture = |kind: Kind| if kind == Kind::Png { ink::png(&drawn) } else { Ok(ink::svg(&drawn, &doc.title).into_bytes()) };
                let output = text_only(picture(kind)?);
                let also = also.filter(|a| matches!(a, Kind::Png | Kind::Svg) && *a != kind).and_then(|a| extra(picture(a)));
                Ok((output, also))
            }
        }
    }
}
impl Frozen {
    /// Every board as it looks, as a PNG (`None` if it could not be drawn) and an SVG: for a diagnostic bundle.
    pub fn every_board(self) -> Vec<(Option<Vec<u8>>, String)> {
        let title = self.doc.title.clone();
        self.pages
            .into_iter()
            .map(|page| {
                let drawn = page.draw();
                (ink::png(&drawn).ok(), ink::svg(&drawn, &title))
            })
            .collect()
    }
}

/// `<the meeting's title>.png`, so a chat or the Files app shows a name that says what it is; `alcyo-20260102-0304.md`
/// for a meeting with no title, or with the store's own [`alcyo_meetings::UNTITLED`] (that exactly: a title of the
/// person's is theirs, whatever it says), so two such meetings are not both `Untitled meeting.wav`. What a file name
/// cannot hold is left out of the title.
pub fn file_name(kind: Kind, title: &str) -> String {
    let mut stem: String = title.chars().map(|c| if c.is_control() || r#"/\:*?"<>|"#.contains(c) { ' ' } else { c }).collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ");
    stem = stem.trim_start_matches('.').chars().take(80).collect::<String>();
    // 80 characters of four bytes are more than a file name holds (255 bytes), with an extension of five.
    stem = within(&stem, STEM_BYTES).trim().to_string();
    if stem.is_empty() || title == alcyo_meetings::UNTITLED {
        stem = format!("alcyo-{}", chrono::Local::now().format("%Y%m%d-%H%M"));
    }
    format!("{stem}.{}", kind.extension())
}

/// The most bytes of a title a file name is given: 80 Chinese characters, and room for any extension.
const STEM_BYTES: usize = 240;

/// `text` cut to at most `bytes` bytes, at the end of a character.
fn within(text: &str, bytes: usize) -> &str {
    let end = text.char_indices().map(|(i, c)| i + c.len_utf8()).take_while(|&end| end <= bytes).last().unwrap_or(0);
    &text[..end]
}

/// Where the share sheet's copy of `path` in another format goes: beside it, with the same name.
pub fn beside(path: &Path, kind: Kind) -> PathBuf {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let lower = name.to_ascii_lowercase();
    let stem = Kind::from_path(path).filter(|k| lower.ends_with(&format!(".{}", k.extension()))).map_or(name.as_str(), |k| &name[..name.len() - k.extension().len() - 1]);
    path.with_file_name(format!("{stem}.{}", kind.extension()))
}

/// A picker may hand back the name without the extension that was suggested.
pub fn with_extension(path: PathBuf, kind: Kind) -> PathBuf {
    let has = path.to_str().is_some_and(|p| p.to_ascii_lowercase().ends_with(&format!(".{}", kind.extension())));
    if has {
        path
    } else {
        let mut name = path.into_os_string();
        name.push(".");
        name.push(kind.extension());
        name.into()
    }
}

/// Where a save panel's answer is written, for a file ending in `.{extension}`.
#[derive(Debug, PartialEq)]
pub enum Target {
    /// As the panel gave it, ending so: the panel asked before a file there is replaced.
    Chosen(PathBuf),
    /// With the extension added, a name nobody was asked about: taken now by an empty file of the app's own, so that
    /// nothing comes there before it is written over. Removed if the export fails.
    Claimed(PathBuf),
    /// With the extension added, something is already there: not replaced, nothing written.
    Taken(PathBuf),
}

/// Where to write `chosen`, the path a save panel gave for a file ending in `.{extension}` ([`Target`]).
pub fn target_for(chosen: PathBuf, extension: &str) -> std::io::Result<Target> {
    if chosen.to_str().is_some_and(|p| p.to_ascii_lowercase().ends_with(&format!(".{}", extension.to_ascii_lowercase()))) {
        return Ok(Target::Chosen(chosen));
    }
    let mut name = chosen.into_os_string();
    name.push(".");
    name.push(extension);
    let path = PathBuf::from(name);
    match std::fs::OpenOptions::new().write(true).create_new(true).open(&path) {
        Ok(_) => Ok(Target::Claimed(path)),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Ok(Target::Taken(path)),
        Err(e) => Err(e),
    }
}

/// A new file beside `target` to write it in, under a short name nothing has, however long the target's: made only if
/// no file or link is there, else tried under another. Only this file is ever removed after.
pub fn temporary_beside(target: &Path) -> Result<(std::fs::File, PathBuf)> {
    target.file_name().context("the path has no file name")?;
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    for attempt in 0..100_u32 {
        let path = target.with_file_name(format!(".alcyo-{}-{stamp}-{attempt}.part", std::process::id()));
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file) => return Ok((file, path)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e).with_context(|| format!("writing {}", target.display())),
        }
    }
    bail!("Could not find a free name to write {} under.", target.display())
}

/// Written beside the target and moved into place, so a failure never leaves half a file behind.
pub fn write_file(path: &Path, bytes: &[u8]) -> Result<()> {
    use std::io::Write as _;
    let (mut file, temporary) = temporary_beside(path)?;
    let written = file.write_all(bytes).and_then(|()| file.sync_all()).with_context(|| format!("writing {}", path.display()));
    drop(file);
    written.and_then(|()| Ok(std::fs::rename(&temporary, path)?)).inspect_err(|_| {
        let _ = std::fs::remove_file(&temporary);
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn who_else_spoke_follows_the_line() {
        let lines = [serde_json::json!({ "speaker": "A", "text": "x", "also": ["B", ""] }), serde_json::json!({ "speaker": "A", "text": "y" })];
        let said = Said::from_stored(&lines, &|l| l["text"].as_str().unwrap_or_default().to_string());
        assert_eq!(said[0].also, vec!["B".to_string(), String::new()]);
        assert_eq!(said[0].also_note(false), "（同时在说：B、有人）");
        assert_eq!(said[0].also_note(true), " (also speaking: B, someone)");
        assert_eq!(said[1].also_note(false), "");
    }

    /// The recording alone is a format of its own, named by `.wav` as the tools' `--kind wav` names it, and is never
    /// rendered from the boards: a meeting with none has one too.
    #[test]
    fn the_recording_is_a_wav_and_needs_no_board() {
        assert_eq!(Kind::from_path(Path::new("x.WAV")), Some(Kind::Wav));
        assert_eq!(with_extension(PathBuf::from("Standup"), Kind::Wav), PathBuf::from("Standup.wav"));
        assert!(Kind::Wav.is_recording() && !Kind::Wav.needs_a_drawn_board() && !Kind::Wav.needs_sound());
        assert_eq!(crate::share::uti(Kind::Wav), "com.microsoft.waveform-audio");
    }

    #[test]
    fn a_missing_extension_is_added_and_a_right_one_kept() {
        assert_eq!(with_extension("/a/notes".into(), Kind::Pdf), PathBuf::from("/a/notes.pdf"));
        assert_eq!(with_extension("/a/notes.PDF".into(), Kind::Pdf), PathBuf::from("/a/notes.PDF"));
        assert_eq!(with_extension("/a/v1.2".into(), Kind::Svg), PathBuf::from("/a/v1.2.svg"));
        assert_eq!(with_extension("/a/notes".into(), Kind::Mp4), PathBuf::from("/a/notes.mp4"));
        assert_eq!(Kind::from_path(Path::new("/a/notes.svg")), Some(Kind::Svg));
        assert_eq!(Kind::from_path(Path::new("/a/notes.webm")), Some(Kind::LiveVideo));
        assert_eq!(Kind::from_path(Path::new("/a/notes.MP4")), Some(Kind::Mp4));
    }

    #[test]
    fn a_file_is_named_after_its_meeting() {
        assert_eq!(file_name(Kind::Png, "Weekly sync"), "Weekly sync.png");
        assert_eq!(file_name(Kind::Mp4, "  a/b: c?  "), "a b c.mp4");
        assert_eq!(file_name(Kind::Svg, "周会"), "周会.svg");
        assert_eq!(file_name(Kind::Png, &"汉".repeat(80)), format!("{}.png", "汉".repeat(80)), "80 Chinese characters, as they were");
        let four = file_name(Kind::LiveVideo, &"😀".repeat(80));
        assert!(four.len() <= 255 && four == format!("{}.webm", "😀".repeat(60)), "{}", four.len());
        assert!(file_name(Kind::Pdf, "").starts_with("alcyo-") && file_name(Kind::Pdf, "..").starts_with("alcyo-"));
        // A recording never named (RC.3, in Chinese: two meetings, both "Untitled meeting.wav") is named by when.
        let unnamed = file_name(Kind::Wav, alcyo_meetings::UNTITLED);
        assert!(unnamed.starts_with("alcyo-") && unnamed.ends_with(".wav") && !unnamed.contains("Untitled"), "{unnamed}");
        // A title someone gave is kept, though it says the same in their language or has the words in it.
        assert_eq!(file_name(Kind::Wav, "未命名会议"), "未命名会议.wav");
        assert_eq!(file_name(Kind::Wav, "Untitled meeting notes"), "Untitled meeting notes.wav");
        assert_eq!(file_name(Kind::Wav, "untitled meeting"), "untitled meeting.wav");
        assert_eq!(beside(Path::new("/t/Export/Weekly sync.svg"), Kind::Png), PathBuf::from("/t/Export/Weekly sync.png"));
        assert_eq!(beside(Path::new("/t/v1.2.webm"), Kind::Mp4), PathBuf::from("/t/v1.2.mp4"));
    }

    #[test]
    fn a_file_replaces_the_old_one_and_leaves_nothing_else() {
        let dir = std::env::temp_dir().join(format!("alcyo-export-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("out.md");
        write_file(&path, b"one").unwrap();
        write_file(&path, b"two").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"two");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// "qa-pre" given where qa-pre.wav is: not written over, as the panel asked only about "qa-pre". A name as given,
    /// with its extension, is the panel's to have asked about. A file named as the old temporary one stays.
    #[test]
    fn an_added_extension_never_replaces_a_file() {
        let dir = std::env::temp_dir().join(format!("alcyo-export-target-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("qa-pre.wav"), b"3 s").unwrap();
        assert_eq!(target_for(dir.join("qa-pre"), "wav").unwrap(), Target::Taken(dir.join("qa-pre.wav")));
        assert_eq!(std::fs::read(dir.join("qa-pre.wav")).unwrap(), b"3 s");
        assert_eq!(target_for(dir.join("qa-pre.WAV"), "wav").unwrap(), Target::Chosen(dir.join("qa-pre.WAV")));
        assert_eq!(target_for(dir.join("qa-old.test"), "zip").unwrap(), Target::Claimed(dir.join("qa-old.test.zip")));
        assert_eq!(std::fs::read(dir.join("qa-old.test.zip")).unwrap(), b"", "held, empty, until written");
        std::fs::write(dir.join(".note.png.part"), b"mine").unwrap();
        write_file(&dir.join("note.png"), b"png").unwrap();
        assert_eq!(std::fs::read(dir.join(".note.png.part")).unwrap(), b"mine");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 4);
        // A long Chinese title's file (232 bytes) is written, its temporary file named short whatever it is.
        let long = dir.join(file_name(Kind::Png, &"汉".repeat(76)));
        write_file(&long, b"png").unwrap();
        assert_eq!(std::fs::read(&long).unwrap(), b"png");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 5);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// The scene packs' example boards (crates/agent/scenes) use every element added for them: icons, a
    /// database's cylinder, to-do boxes, pros and cons, options in dashed boxes, a formula in its box and the
    /// captions of marks. Each is built step by step, as a meeting is, and written out in every format a board
    /// goes to. `ALCYO_SCENE_SHOTS=<dir>` keeps the pictures, to look at.
    #[test]
    fn the_scene_examples_draw_and_export_in_every_format() {
        let root = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
        let keep = std::env::var_os("ALCYO_SCENE_SHOTS").map(PathBuf::from);
        for pack in ["edu", "eng", "team"] {
            let data: Value = serde_json::from_str(&std::fs::read_to_string(root.join(format!("crates/agent/scenes/{pack}.json"))).unwrap()).unwrap();
            for lang in ["zh", "en"] {
                let mut live = Live::new();
                let mut graph = alcyo_board::graph::Graph::default();
                for line in data["example"][lang].as_array().unwrap() {
                    graph.apply(&alcyo_board::graph::parse_ops(line.as_str().unwrap()));
                    live.change_board(graph.clone(), Value::Null);
                }
                let frozen = || freeze(&live, lang == "en", &kept_text, &mut Glyphs::from_checkout(root).unwrap(), HanziSource::Directory(root.join("assets/hanzi")), &[], &|_| None);
                let md = String::from_utf8(frozen().render(Kind::Markdown).unwrap().bytes).unwrap();
                match pack {
                    "eng" => {
                        assert!(md.contains("[(\"Postgres\")]"), "a database is a cylinder in Mermaid: {md}");
                        assert!(md.contains("- [ ] "), "to-dos are boxes: {md}");
                        assert!(md.contains("- \\+ ") && md.contains("- − "), "pros and cons keep their bullets: {md}");
                    }
                    "team" => assert!(md.contains("~~") && md.contains(if lang == "zh" { "(不兼了)" } else { "(not any more)" }), "a strike keeps what was said of it: {md}"),
                    _ => assert!(md.contains("- [ ] "), "{md}"),
                }
                for kind in [Kind::Png, Kind::Svg, Kind::Gif, Kind::Pdf, Kind::ReplayPage] {
                    let out = frozen().render(kind).unwrap_or_else(|e| panic!("{pack} {lang} {kind:?}: {e:#}"));
                    assert!(out.bytes.len() > 1000, "{pack} {lang} {kind:?}");
                    if let Some(dir) = &keep {
                        std::fs::create_dir_all(dir).unwrap();
                        std::fs::write(dir.join(format!("{pack}-{lang}.{}", kind.extension())), &out.bytes).unwrap();
                    }
                }
            }
        }
    }

    #[test]
    fn stored_lines_keep_their_board_and_notes_stay_marked() {
        let lines = Said::from_stored(&[serde_json::json!({ "text": "a", "speaker": "A", "page": 1 }), serde_json::json!({ "text": "b", "manual": true })], &kept_text);
        assert_eq!(lines[0], Said { speaker: Some("A".into()), text: "a".into(), page: 1, manual: false, also: vec![] });
        assert!(lines[1].manual);
    }
}
