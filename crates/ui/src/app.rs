//! The window: the board, the transcript, and an input that accepts Chinese through the IME.

use alcyo_board::glyphs::{Glyphs, HanziSource, Pt, Writing};
use alcyo_board::board_layout::{target_at, Bounds as BoardBounds, Rect, StableLayout};
use alcyo_board::check::check;
use alcyo_board::compose::{annotation_look, compose, ink_boxes, InkBox, Owner, Style};
use alcyo_board::graph::{parse_ops, Annotation, Clip, Graph, Kind, Op, Ref, Utterance};
use alcyo_agent::sound::Glossary;
use alcyo_board::follow;
use alcyo_board::sugiyama::first_diagram;
use alcyo_agent::settings::Settings;
use alcyo_audio::{Listen, Sources};
use alcyo_agent::{propose, Backend, Guidance, LocalServer, Provider, Said, Update};
use alcyo_meetings::{Inbox, Tucked, default_dir, Info, Live, Loaded, Origin, Spoken, Store, ViewOnly};
use alcyo_board::pen::{marker, outline, Inked, Rng};
use crate::i18n::t;
use crate::ta;
use crate::theme::{self, icon, pal, Type as _};
use crate::motion;
use crate::compile_cache;
use crate::quiet::Quiet;
use gpui_kit::{AnimationExt as _, AppLifecyclePhase, SpringAnimation};
use crate::pipeline::{Event, Pipeline, Script, Speech};
use crate::resources;
use crate::shortcuts::{Action, Group, Keys, Shortcuts, ACTIONS, FIXED};
use alcyo_models::{Model, Outcome, Progress};
use alcyo_update::Release;
use crate::raster::Layer;
use anyhow::{Context as _, Result};
use alcyo_agent::summary::{self, Block, Line, Step};
use alcyo_agent::vision::VisionServer;
use alcyo_export::Kind as ExportKind;
use alcyo_import::pdf::NewPage;
use alcyo_board::spans::{span_at, Unit};
use alcyo_board::speakers::{by_of_edge, by_of_node, first_seen, initial, said_at, MOST_SPEAKERS};
use alcyo_board::steps::{clock, line_sound_spans, line_sound_times, lines_heard, replay_to, sound_times, steps_heard, Player};
use gpui_kit::base::input::{Textarea, TextareaState};
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::progress::Progress as ProgressBar;
use gpui_kit::component::separator::Separator;
use gpui_kit::component::slider::{Slider, SliderEvent, SliderState};
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::tag::Tag;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::TitleBar;
use gpui_kit::component::Sizable;
use gpui_kit::{
    canvas, div, point, prelude::*, px, rgb, size, App, Background, Bounds, Context, Entity, FillOptions, FocusHandle,
    DragMoveEvent, Hsla, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PathBuilder, PathStyle, Pixels, Point, Render, RenderImage,
    ScrollEvent, Window, WindowBounds, WindowOptions,
};
use serde::Deserialize;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

// The iPad's screen, a child of this module so it reaches the workbench's state; kept beside this file.
#[path = "ipad.rs"]
mod ipad;
#[path = "ipad_away.rs"]
mod ipad_away;
#[path = "ipad_card.rs"]
mod ipad_card;
#[path = "ipad_dialogs.rs"]
mod ipad_dialogs;
// The iPad's pen rail (round 9): its geometry and what it keeps, then the rail, its puck and its popovers.
#[path = "ipad_rail.rs"]
mod ipad_rail;
#[path = "ipad_pen.rs"]
mod ipad_pen;
// The transcript panel and the map on the iPad (round 9b, M-A): where they go, and what each screen keeps.
#[path = "ipad_panels.rs"]
mod ipad_panels;
#[path = "ipad_float.rs"]
mod ipad_float;
// The Speakers tab on the iPad: one list, a menu on each row.
#[path = "ipad_speakers.rs"]
mod ipad_speakers;
// What is circled made one topic, and a request typed over a circle, on the iPad.
#[path = "ipad_join.rs"]
mod ipad_join;
#[path = "ipad_circle_edit.rs"]
mod ipad_circle_edit;
#[path = "transcript_edit.rs"]
mod transcript_edit;
#[path = "tail_wait.rs"]
mod tail_wait;
// Settings › Storage, on the iPad and the desktop.
#[path = "storage_page.rs"]
mod storage_page;
// Export diagnostic bundle (#360), on the iPad and the desktop.
#[path = "diag_sheet.rs"]
mod diag_sheet;
// The iPad's meetings page, a grid of boards; beside the iPad's screen, for the same reason.
#[path = "home.rs"]
mod home;
// Presenter mode on the iPad: the room's picture on an external display, with the iPad's controls around it.
#[path = "presenter.rs"]
mod presenter;
// The floating window on a desktop: the board, the time and the last line over other apps while a meeting runs.
#[path = "float.rs"]
#[cfg_attr(target_os = "ios", allow(dead_code))]
mod float;
// The tray, the menu bar item and the Dock menu, and closing the main window while listening.
#[path = "tray.rs"]
#[cfg_attr(target_os = "ios", allow(dead_code))]
mod tray;
// The iPad's Settings sheet and first run, laid over its screen; beside this file too.
#[path = "sheet.rs"]
mod sheet;
#[path = "onboarding.rs"]
mod onboarding;
// Voice packs: the speech models, chosen and downloaded rather than carried in the package.
#[path = "voice_packs.rs"]
mod voice_packs;
// Sizes, sources and terms of the models, opened where they are downloaded or chosen (#446).
#[path = "model_facts.rs"]
mod model_facts;
// People (round 8): who is in a meeting, Settings › People, voiceprints, saving a speaker as a person.
#[path = "people_ui.rs"]
mod people_ui;
// Scene packs (#389): the scene a meeting is in, Settings › Scenes, and the tag by the title.
#[path = "scenes_ui.rs"]
mod scenes_ui;
// A new meeting from a recording (round 8).
#[path = "import_ui.rs"]
mod import_ui;
// What fingers do on the iPad's board: a tap that undoes, or a pinch.
#[path = "fingers.rs"]
mod fingers;
// Asking again for the microphone, and what else listening needs, each time listening starts.
#[path = "permission_ui.rs"]
mod permission_ui;

/// What the board stores, and what each is called on its button.
const MARKS: [(&str, &str); 5] = [("划掉", "Strike"), ("圈出", "Circle"), ("下划线", "Underline"), ("星标", "Star"), ("高亮", "Highlight")];
/// How much one press of a zoom key scales the board.
const ZOOM_STEP: f32 = 1.25;
/// Remote services filled in with one click: name, address, model and the API each speaks.
const REMOTE_PRESETS: &[alcyo_agent::remote::Preset] = alcyo_agent::remote::PRESETS;
/// The tool bar that floats over the board's lower edge: its height, and how far from the edge it floats.
const TOOLS_H: f32 = 44.0;
const TOOLS_GAP: f32 = 16.0;
/// The title bar's height, where the system does not put its own buttons in it.
const BAR_H: f32 = 40.0;
/// The sidebar's width, and the window width under which it gives its room to the board.
const SIDEBAR_W: f32 = 236.0;
const SIDEBAR_FROM: f32 = 900.0;
/// The welcome on an empty board: its width, its headline's size, and how long the pen takes over it.
const WELCOME_W: f32 = 560.0;
const WELCOME_SIZE: f32 = 34.0;
const WELCOME_WRITING: Duration = Duration::from_millis(1100);

/// The meetings page's content, at its widest.
const LIBRARY_W: f32 = 840.0;
/// The Meetings page's column at its widest, its padding either side, and below what width its rows leave out who was
/// there so the name keeps its room.
const LIBRARY_PAGE_W: f32 = 920.0;
const LIBRARY_PAD: f32 = 40.0;
const LIBRARY_COMPACT_W: f32 = 600.0;
/// A template card is never narrower than this; a row holds at most four.
const TEMPLATE_CARD_MIN: f32 = 176.0;
/// A row of the sidebar: a page, a meeting, and the sheet that raises the selected one.
const SIDE_ROW_H: f32 = 32.0;

/// The board is at least this wide before the zoom control floats beside the tool bar.
const ZOOM_TOOLS_FROM: f32 = 640.0;
/// The dock along the board's lower edge: how far it keeps from the sides, and between its parts.
const DOCK_EDGE: f32 = 12.0;
const DOCK_GAP: f32 = 12.0;
/// The button beside the listen button that says where the sound comes from.
const SOURCE_W: f32 = 24.0;

/// How the listen button is shown: with its name and key, with its name, or as its dot alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mic {
    Full,
    Named,
    Dot,
}

/// Where sound comes from, named in a word or two.
#[derive(Debug, PartialEq)]
enum Closing<E> {
    Go,
    Stay(E),
}

/// Whether the app goes once the meeting was saved, or tried: it stays the first time a save fails, so why is seen;
/// closed again after that (`refused`), it goes even if the save fails again, so a disk that will not write never
/// keeps it open. The save is tried each time, so what was said since is not left out when it can be written.
fn closing_saved<E>(saved: Result<(), E>, refused: bool) -> Closing<E> {
    match saved {
        Err(error) if !refused => Closing::Stay(error),
        _ => Closing::Go,
    }
}

/// The main window's usual size, and the least it may be: under that, the board and the transcript beside it have no
/// room left to be read.
const MAIN_SIZE: (f32, f32) = (1360.0, 860.0);
const MAIN_MIN: (f32, f32) = (720.0, 480.0);
/// On Windows the bounds a window is given are what it draws; its resize border lies outside them, unseen but still
/// what is grabbed to resize it: 8 px at the left, 4 above, 8 at the right and 8 below (GetWindowRect of a window drawn
/// from 0, 0 began at -8, -4). Left, top, right, bottom.
const WINDOWS_FRAME: [f32; 4] = [8.0, 4.0, 8.0, 8.0];

/// Where the main window opens, from what the primary display leaves clear of the taskbar or the Dock (`visible`: x,
/// y, width, height), and whether maximized. With room, as it always has: the usual size, at the corner. Without, the
/// size is what the room holds (never under the least), in the middle of it; on Windows it opens maximized instead,
/// as its own maximize button does, and that is the size it is restored to, its border too inside the room, so
/// restoring stays clear of the taskbar and can be resized from every edge. Not known (none, or empty), as it always
/// has.
///
/// On Windows the place is counted from the corner of the room, not of the screen: the toolkit gives it to the
/// system as the window's placement (SetWindowPlacement), which reads it so, and a taskbar at the left or the top is
/// already kept clear of. Elsewhere it is on the screen, and a Mac keeps a window off its menu bar itself.
/// Whether the open meeting is written when it changes: anything in it, or a file of it on disk already (`origin`
/// not New), whose turn to nothing must reach that file too: an import that heard nothing and failed or stopped, the
/// last stroke erased. A meeting never saved and still empty is not written. A first save on its way leaves the
/// meeting New until it lands; what changed meanwhile is written after it.
fn worth_writing(has_content: bool, origin: &Origin) -> bool {
    has_content || !matches!(origin, Origin::New)
}

/// [`worth_writing`] for the meeting itself: sound it kept counts as well as what is in it, so a new meeting that only
/// listened, nothing heard as words, is saved with its recording and found in the list. Sound only entered when
/// listening stopped, its file not finished, or finished with no samples, does not; nor is it content anywhere else.
fn worth_writing_live(live: &Live) -> bool {
    worth_writing(live.has_content() || live.kept_sound(), &live.origin)
}

/// Whether the meeting shown has something to look at, which the board model's settings and the page saying the model
/// gets ready must not cover: anything in it, or any sound noted with it, however short. Older meetings (0.36.3) and
/// imported recordings note their sound without its being told finished, so this is not [`Live::kept_sound`], which only
/// decides whether a new meeting is written.
fn shows_something(live: &Live) -> bool {
    live.has_content() || live.recorded_secs() > 0.0
}

/// A new meeting left with nothing in it but sound whose file was not finished yet: as it was, to be saved once the
/// file is told finished with sound in it (`Event::Kept`, which can come after the meeting was left).
struct LeftSound {
    files: Vec<String>,
    raw: serde_json::Map<String, serde_json::Value>,
    revision: u64,
}

/// The meeting left that a finished file was kept for, the file entered in it: given back to be saved when it now has
/// sound; held again while another file of it is still to come; let go when neither. A file of no meeting left finds
/// none, so one meeting's sound never goes to another.
fn left_sound_kept(left: &mut Vec<LeftSound>, file: &str, ms: f64, late_ms: f64) -> Option<Live> {
    let at = left.iter().position(|l| l.files.iter().any(|f| f == file))?;
    let held = left.remove(at);
    let mut live = Live::from_loaded(Loaded { raw: held.raw, origin: Origin::New, revision: held.revision });
    live.audio_kept(file, ms, late_ms);
    if live.kept_sound() {
        return Some(live);
    }
    let files = live.sound_to_come();
    if !files.is_empty() {
        let revision = live.revision;
        left.insert(at, LeftSound { files, raw: live.snapshot(), revision });
    }
    None
}

fn main_window_place(visible: Option<[f32; 4]>, windows: bool) -> ([f32; 4], bool) {
    let usual = [0.0, 0.0, MAIN_SIZE.0, MAIN_SIZE.1];
    let Some([x, y, w, h]) = visible.filter(|v| v[2] > 0.0 && v[3] > 0.0) else { return (usual, false) };
    let ([left, top, right, bottom], corner) = if windows { (WINDOWS_FRAME, [0.0, 0.0]) } else { ([0.0; 4], [x, y]) };
    // At the corner, as always: the border left of and above it was always off the room; the rest must be in it.
    if MAIN_SIZE.0 + right <= w && MAIN_SIZE.1 + bottom <= h {
        return (usual, false);
    }
    let (room_w, room_h) = (w - left - right, h - top - bottom);
    let width = room_w.min(MAIN_SIZE.0).max(MAIN_MIN.0);
    let height = room_h.min(MAIN_SIZE.1).max(MAIN_MIN.1);
    ([corner[0] + left + ((room_w - width) / 2.0).max(0.0), corner[1] + top + ((room_h - height) / 2.0).max(0.0), width, height], windows)
}

/// What was chosen of an import: its file (the preview's name) and the numbers of its pages wanted, in the document's
/// order. Carried while leaving waits (tail_wait.rs), the preview itself left whole.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct ImportChoice {
    file: String,
    pages: Vec<u32>,
}

/// The pages asked for by `wanted` (ranges; none: all), as places among pages `numbered` so: in the document's order,
/// each once, however the ranges were written.
fn chosen_pages(numbered: &[u32], wanted: &[(u32, u32)]) -> Vec<usize> {
    (0..numbered.len()).filter(|&i| wanted.is_empty() || wanted.iter().any(|(a, b)| (*a..=*b).contains(&numbered[i]))).collect()
}

/// The places of the pages numbered as `pages` among those `numbered` so, in the document's order.
fn picked_pages(numbered: impl Iterator<Item = u32>, pages: &[u32]) -> Vec<usize> {
    numbered.enumerate().filter(|(_, n)| pages.contains(n)).map(|(i, _)| i).collect()
}

/// The pages at `picked` taken out of `all`, moved, not copied. A paper's references are kept on its first page, and
/// stay with whichever page comes first now.
fn take_pages(all: Vec<NewPage>, picked: &[usize]) -> Vec<NewPage> {
    let references = all.first().and_then(|p| p.graph.extra.get("references").cloned());
    let mut all: Vec<Option<NewPage>> = all.into_iter().map(Some).collect();
    let mut pages: Vec<NewPage> = picked.iter().filter_map(|&i| all.get_mut(i).and_then(Option::take)).collect();
    if let (Some(first), Some(references)) = (pages.first_mut(), references) {
        first.graph.extra.entry("references").or_insert(references);
    }
    pages
}

/// The transcript's note for an import, saying how many boards came in: those chosen, the document's own page count
/// (`pages`) as it was.
fn note_with_boards(note: &alcyo_meetings::Note, boards: usize) -> alcyo_meetings::Note {
    let id = note.message["id"].as_str();
    match (id, note.message["args"].as_object()) {
        (Some(id), Some(args)) if args.contains_key("boards") => {
            let mut args = args.clone();
            args.insert("boards".into(), serde_json::json!(boards));
            crate::i18n::note(id, args)
        }
        _ => note.clone(),
    }
}

/// Whether placing an import waits for the board model to draw the lines still waiting: only into this meeting,
/// whose board the document's card goes on. As a new meeting it leaves this one as a new meeting does, its lines
/// kept as they are: the last sentence, come while the import waited for it, still being drawn must not stop it.
fn import_waits_for_drawing(fresh: bool, lines: &[serde_json::Value]) -> bool {
    !fresh && lines.iter().any(|l| l["ms"].is_null() && !l["manual"].as_bool().unwrap_or(false))
}

/// When a heard line was said, from `said` (where it lies in its listening's samples, the clock its kept file is on)
/// when known: else, as lines were before, up to when the ear heard it end (`ago` before the line showed at `at`),
/// which is late by however long the ear was behind (loading, recognising). A meeting on a clock of its own (a script)
/// goes the old way, its `at` not the time of day.
fn said_over(said: Option<[u64; 2]>, at: u64, ago: u64, seconds: f64) -> [u64; 2] {
    said.unwrap_or_else(|| {
        let to = at.saturating_sub(ago);
        [to.saturating_sub((seconds * 1000.0) as u64), to]
    })
}

/// Say `text` over the board as information (`Workbench::info`), unless something else is being said there: it is
/// never joined to another message, and said again it is still said once.
fn say_info(info: &mut Option<String>, text: &str) {
    if info.as_deref().is_none_or(|said| said == text) {
        *info = Some(text.to_string());
    }
}

/// Whether a sentence heard ends the draft shown: one of this meeting's, for the stretch drafted or a later one.
fn ends_draft(draft: Option<usize>, sentence: usize, this_meeting: bool) -> bool {
    this_meeting && draft.is_some_and(|d| sentence >= d)
}

fn listen_name(listen: Listen) -> &'static str {
    match listen {
        Listen::Microphone => t("microphone-2"),
        Listen::Computer => t("device-sound"),
        Listen::Both => t("both"),
    }
}

/// What listening this way hears, in a line.
fn listen_hint(listen: Listen) -> &'static str {
    match listen {
        Listen::Microphone => t("the-room-through-a-microphone"),
        Listen::Computer => t("what-this-device-plays-the"),
        Listen::Both => t("the-room-and-the-online"),
    }
}

/// What of the dock is shown under a board of some width.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Dock {
    /// The tools are named beside their icons.
    named: bool,
    mic: Mic,
    /// Undo, redo and tidy are on the tool bar.
    edit: bool,
    zoom: bool,
    /// The boards show only their number and the new-board button.
    page_compact: bool,
    /// The boards are shown at all: only a board too narrow for anything else goes without them.
    pages: bool,
    /// The tools sit in the middle, with room on both sides for what is beside them.
    centered: bool,
}

/// The fullest dock that fits a board `width` pixels wide, giving way in this order: the tools lose their
/// names, the zoom goes, the listen button loses its key, the boards keep only their number and the new-board
/// button, undo, redo and tidy go (their keys still work), the listen button keeps only its dot, and on a
/// board too narrow even for that the boards go. `tools` is how many board tools there are, Circle among
/// them; without `editable` there is no tool bar at all.
fn dock_plan(width: f32, tools: usize, editable: bool) -> Dock {
    // Each part's width as drawn, in pixels, a little generous.
    const MIC: [(Mic, f32); 3] = [(Mic::Full, 190.0 + SOURCE_W), (Mic::Named, 146.0 + SOURCE_W), (Mic::Dot, 44.0 + SOURCE_W)];
    const TOOL_NAMED: f32 = 86.0;
    const TOOL_ICON: f32 = 36.0;
    const EDIT: f32 = 12.0 + 3.0 * 36.0;
    const ZOOM: f32 = 134.0;
    const PAGE: f32 = 150.0;
    const PAGE_COMPACT: f32 = 92.0;
    let room = width - 2.0 * DOCK_EDGE;
    let bar = |named: bool, mic: Mic, edit: bool| {
        if !editable {
            return 0.0;
        }
        let mic_w = MIC.iter().find(|(m, _)| *m == mic).map_or(0.0, |(_, w)| *w);
        // The bar's padding and the rule after the listen button.
        22.0 + mic_w + tools as f32 * if named { TOOL_NAMED } else { TOOL_ICON } + if edit { EDIT } else { 0.0 }
    };
    // Named tools, listen button, edit tools, zoom, compact boards, boards at all.
    let steps = [
        (true, Mic::Full, true, true, false, true),
        (false, Mic::Full, true, true, false, true),
        (false, Mic::Full, true, false, false, true),
        (false, Mic::Named, true, false, false, true),
        (false, Mic::Named, true, false, true, true),
        (false, Mic::Named, false, false, true, true),
        (false, Mic::Dot, false, false, true, true),
        (false, Mic::Dot, false, false, true, false),
    ];
    let page_w = |compact: bool, shown: bool| if !shown { 0.0 } else if compact { PAGE_COMPACT + DOCK_GAP } else { PAGE + DOCK_GAP };
    let fits = |&(named, mic, edit, zoom, compact, shown): &(bool, Mic, bool, bool, bool, bool)| bar(named, mic, edit) + if zoom { ZOOM + DOCK_GAP } else { 0.0 } + page_w(compact, shown) <= room;
    let (named, mic, edit, zoom, page_compact, pages) = steps.iter().copied().find(|s| fits(s)).unwrap_or(steps[steps.len() - 1]);
    let side = if zoom { ZOOM } else { 0.0 }.max(page_w(page_compact, pages) - DOCK_GAP);
    let centered = (room - bar(named, mic, edit)) / 2.0 - DOCK_GAP >= side;
    Dock { named, mic, edit, zoom, page_compact, pages, centered }
}
/// The map of the board: the room it has for the board, the edge around that, the grip above it that it is
/// moved by, and how much of the board around its content it shows.
const MAP_W: f32 = 176.0;
const MAP_H: f32 = 116.0;
const MAP_PAD: f32 = 6.0;
const MAP_GRIP: f32 = 16.0;
const MAP_MARGIN: f32 = 40.0;
/// The whole map with its frame, and how close to the board's edge it may be put.
const MAP_PANEL_W: f32 = MAP_W + 2.0 * MAP_PAD + 2.0;
const MAP_PANEL_H: f32 = MAP_GRIP + MAP_H + MAP_PAD + 2.0;
const MAP_EDGE: f32 = 4.0;
/// The preferred corner of an automatically placed map.
const MAP_START: (bool, bool, f32, f32) = (true, false, 12.0, 12.0);
/// How far the board outside the view fades on the map.
const MAP_VEIL: f32 = 0.55;
/// Meetings listed in the sidebar; the rest are a click away on the meetings page.
const SIDEBAR_MEETINGS: usize = 30;
/// Room kept clear around the board when it is fitted to the canvas.
const BOARD_MARGIN: f32 = 28.0;
/// The spacing of the grid drawn on the canvas, as on the website.
/// The spacing of the dots under the ink, fixed on the screen like the website's sheet.
const GRID: f32 = 24.0;
const AUTOSAVE_AFTER: Duration = Duration::from_millis(500);
const RETRY_SAVE_AFTER: Duration = Duration::from_secs(5);
#[derive(Clone, Copy, PartialEq)]
enum MarkUnit {
    Word,
    Sentence,
    Block,
}

/// A board with this many things on it is full enough that a new topic is offered a board of its own.
const BUSY_BOARD: usize = 8;
/// Replies an offer of a board for a new topic stays for, if nobody takes it.
const TOPIC_HINT_REPLIES: u8 = 3;
/// Lines after turning to another board during which no other one is offered.
const QUIET_AFTER_TURNING: u8 = 3;
const TOOLBAR_W: f32 = 290.0;
const TOOLBAR_W_WITH_UNITS: f32 = 520.0;
const TOOLBAR_W_SPEAKER: f32 = 110.0;
const TOOLBAR_H: f32 = 36.0;
/// Room for rewriting and removing, which imported text does not offer.
const TOOLBAR_W_EDIT: f32 = 72.0;
/// A document's card also offers to open it.
const TOOLBAR_W_OPEN: f32 = 64.0;
/// The bar while a label is being rewritten.
const TOOLBAR_W_EDITING: f32 = 300.0;
/// On the iPad the words being written are a card: padded left and right, a gap, the check and the border around.
const IPAD_EDIT_PAD_L: f32 = 14.0;
const IPAD_EDIT_PAD_R: f32 = 6.0;
const IPAD_EDIT_GAP: f32 = 6.0;
const IPAD_EDIT_CHECK: f32 = 40.0;
const IPAD_EDIT_CHROME: f32 = IPAD_EDIT_PAD_L + IPAD_EDIT_GAP + IPAD_EDIT_CHECK + IPAD_EDIT_PAD_R + 2.0;
/// Its field, as wide as there is room for, up to this and down to this.
const IPAD_EDIT_FIELD: f32 = 260.0;
const IPAD_EDIT_FIELD_MIN: f32 = 120.0;

/// The iPad's card for the words being written on a board `canvas` wide, 8 clear on either side: its width and its
/// field's. The width is the card's own, all it holds counted, so it is placed where it fits.
fn ipad_edit_card(canvas: f32) -> (f32, f32) {
    let field = (canvas - 16.0 - IPAD_EDIT_CHROME).clamp(IPAD_EDIT_FIELD_MIN, IPAD_EDIT_FIELD);
    (field + IPAD_EDIT_CHROME, field)
}
/// A topic, an item or a box also offers to add a formula under it, by name, with a separator.
const TOOLBAR_W_FORMULA: f32 = 84.0;
/// The iPad's card for the words being written is this tall.
const IPAD_EDIT_H: f32 = 52.0;

/// The selection's bar: its width and rows. What it offers first (`first`: the marks, and the speaker, the document
/// or how much to mark where there are) and its actions (formula, change, remove) share a row where the board has
/// `room`; otherwise the bar is as wide as the room and wraps: what it offers first takes as many rows as it needs
/// (a speaker's or imported text's two), the actions one more under them.
fn bar_rows(first: f32, actions: f32, room: f32) -> (f32, usize) {
    if first + actions <= room {
        return (first + actions, 1);
    }
    let room = room.max(1.0);
    (room, ((first / room).ceil() as usize).max(1) + usize::from(actions > 0.0))
}

/// Across a board `w` wide, where the selection's bar may go, 8 in from either side: on the iPad, also clear of what
/// floats over the board's sides (`insets`, each with the board's margin: the rail, a panel such as the transcript
/// beside it), unless that leaves less than its narrowest card, when it is the whole board as before.
fn bar_span(w: f32, insets: [f32; 4], ipad: bool) -> (f32, f32) {
    let whole = (8.0, w - 8.0);
    if !ipad {
        return whole;
    }
    let (left, right) = ((insets[0] - BOARD_MARGIN).max(8.0), w - (insets[2] - BOARD_MARGIN).max(8.0));
    if right - left < IPAD_EDIT_FIELD_MIN + IPAD_EDIT_CHROME {
        whole
    } else {
        (left, right)
    }
}

/// Where a bar `height` tall goes for a node from `node.0` to `node.1` down the board: under it where it fits between
/// `top` and `floor`, else over it where it fits, else as near under it as the room allows, the node off the board
/// too. Always within the room; where the room is shorter than the bar (a short window, the keyboard up), at its top.
fn bar_y(node: (f32, f32), height: f32, top: f32, floor: f32) -> f32 {
    let (below, above) = (node.1 + 8.0, node.0 - height - 8.0);
    let fits = |y: f32| y >= top && y + height <= floor;
    let y = if fits(below) {
        below
    } else if fits(above) {
        above
    } else {
        below
    };
    y.min(floor - height).max(top)
}
const PREPARING_PAGE_AFTER: Duration = Duration::from_secs(5);
/// How much of the progress bar is estimated, ahead of the part that counts real tokens.
const ESTIMATED_SHARE: f32 = 0.7;
/// The width of the panel beside the board: the transcript, the summary and the speakers.
const SIDE_W: f32 = 340.0;
const JUMP_SHOWN: Duration = Duration::from_millis(2500);
const JUMP_SCROLLING: Duration = Duration::from_millis(300);
/// A heard line is typed in a few characters at a time, as the web demo does.
const TYPE_STEP: Duration = Duration::from_millis(28);
const TYPE_CHARS: usize = 3;

/// The line being typed into the transcript, and whether the list follows it to the bottom.
/// A draft with no sentence after it this long heard only noise, and goes.
const DRAFT_KEPT: Duration = Duration::from_secs(4);

struct Typing {
    line: usize,
    started: Instant,
    /// Typed lines appear whole; heard ones are typed in.
    animate: bool,
    /// The reader was at the newest line, so the list keeps it in view. Scrolled back, they are left there.
    follow: bool,
}

impl Typing {
    fn chars(&self) -> usize {
        TYPE_CHARS * (self.started.elapsed().as_millis() / TYPE_STEP.as_millis()).saturating_add(1) as usize
    }
}
/// How far everything else fades while one speaker is traced.
const TRACE_VEIL: f32 = 0.7;
const TRACE_MARK: f32 = 0.5;
/// A press that moves less than this is a click, not a pan.
const CLICK_SLOP: f32 = 4.0;
const MIN_ZOOM: f32 = 0.2;
const MAX_ZOOM: f32 = 4.0;
/// A new sharpness level is rendered once zooming has paused this long.
const RERASTER_AFTER: Duration = Duration::from_millis(120);
/// How long the view takes to move to where new content needs it, easing out.
const GLIDE: Duration = Duration::from_millis(450);
/// How long ink takes to make room for a line written in above it.
const SLIDE: Duration = Duration::from_millis(220);
/// How long after the user last moved the view new ink waits before taking the view back to it.
const READ_HOLD: Duration = Duration::from_secs(5);
/// Below this the whole board is too small to read: a 300-second meeting fit at 48% on a 1360×860 window, its notes
/// specks (2026-12-18). The automatic view then follows what was just drawn instead, at [`READING_ZOOM`].
const READABLE_ZOOM: f32 = 0.75;
/// The scale the automatic view reads a long board at.
const READING_ZOOM: f32 = 0.9;
/// Room left around what the automatic view follows, in screen points.
const READING_MARGIN: f32 = 24.0;
/// Writing speed in board units, as on the website's demo: a hand that knows what it is writing.
const PEN_PX_PER_SECOND: f32 = 1400.0;
/// A backlog is written faster, so what is waiting never takes longer than this to appear.
const PEN_BACKLOG: f32 = 3.5;
/// A mark made in one stroke (a star, a ring, an underline) takes at least this long, so it is seen being drawn.
const MARK_SECONDS: f32 = 0.35;

struct Queued {
    inked: Inked,
    style: Style,
    key: String,
    /// The batch this stroke belongs to, for end-to-end timing.
    batch: u64,
    /// Whether the stroke is a whole piece on its own, a mark rather than part of a word.
    alone: bool,
}

struct Stroke {
    key: String,
    shape: Vec<Pt>,
    style: Style,
    area: Area,
}

/// A rectangle on the board: left, top, right, bottom.
type Area = [f32; 4];

fn area_of(shape: &[Pt]) -> Area {
    shape.iter().fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |a, p| [a[0].min(p[0]), a[1].min(p[1]), a[2].max(p[0]), a[3].max(p[1])])
}

fn meets(a: Area, b: Area) -> bool {
    a[0] < b[2] && b[0] < a[2] && a[1] < b[3] && b[1] < a[3]
}

fn inside(a: Area, b: Area) -> bool {
    a[0] >= b[0] && a[1] >= b[1] && a[2] <= b[2] && a[3] <= b[3]
}

/// Highlights under the ink, and the ink, at one sharpness.
struct Tier {
    under: Layer,
    layer: Layer,
    level: f32,
}

impl Tier {
    fn new(level: f32) -> Self {
        Self { under: Layer::with_scale(level), layer: Layer::with_scale(level), level }
    }

    fn fill(&mut self, stroke: &Stroke) {
        let [_, r, g, b] = theme::board().ink(stroke.style.rgb).to_be_bytes();
        let target = if stroke.style.under { &mut self.under } else { &mut self.layer };
        target.fill(&stroke.shape, [r, g, b], (stroke.style.alpha * 255.0) as u8);
    }

    /// What was in `areas` painted again from `strokes`, in their order, highlights under the ink as ever; the rest
    /// of the tier, and its sharpness, as it is. The same tiles are taken off both layers, so a stroke that moved from
    /// one to the other (a highlight no longer under the ink) is painted where the other had nothing. Only strokes
    /// that can reach them are looked at again.
    fn repaint(&mut self, areas: &[Area], strokes: &[Arc<Stroke>]) {
        let mut tiles = self.under.tiles_meeting(areas);
        tiles.extend(self.layer.tiles_meeting(areas));
        self.under.wipe(&tiles);
        self.layer.wipe(&tiles);
        let Some(reach) = self.layer.area_of_tiles(&tiles) else { return };
        for stroke in strokes.iter().filter(|s| meets(s.area, reach)) {
            let target = if stroke.style.under { &mut self.under } else { &mut self.layer };
            let [_, r, g, b] = theme::board().ink(stroke.style.rgb).to_be_bytes();
            target.fill_on(&stroke.shape, [r, g, b], (stroke.style.alpha * 255.0) as u8, &tiles);
        }
    }

    fn release(self) -> Vec<Arc<RenderImage>> {
        let mut images = self.under.release();
        images.extend(self.layer.release());
        images
    }

    fn uploads(&self) -> usize {
        self.under.uploads + self.layer.uploads
    }
}

/// Board coordinates at the canvas origin, and screen pixels per board unit.
#[derive(Clone, Copy, PartialEq, Debug)]
struct View {
    x: f32,
    y: f32,
    k: f32,
}

/// Why the recording cannot be exported as a WAV, as the key of what is said, if it cannot: it is still being kept
/// (`keeping`: listening, or its file not yet finished), or none was (`kept` false). A board, drawn on or not, has
/// nothing to do with it: the row is offered on a blank board as on any.
fn wav_blocked_by(keeping: bool, kept: bool) -> Option<&'static str> {
    if keeping {
        Some("recording-wav-wait")
    } else if !kept {
        Some("recording-wav-none")
    } else {
        None
    }
}

fn desktop_map_position(
    [width, height]: [f32; 2],
    view: View,
    targets: &[Rect],
    pinned: Option<(bool, bool, f32, f32)>,
) -> Option<(bool, bool, f32, f32)> {
    if width < MAP_PANEL_W + 2.0 * MAP_EDGE || height < MAP_PANEL_H + 2.0 * MAP_EDGE {
        return None;
    }
    let clamp = |(right, bottom, x, y): (bool, bool, f32, f32)| {
        (right, bottom, x.clamp(MAP_EDGE, width - MAP_PANEL_W - MAP_EDGE),
            y.clamp(MAP_EDGE, height - MAP_PANEL_H - MAP_EDGE))
    };
    if let Some(position) = pinned {
        return Some(clamp(position));
    }

    let (_, _, x, y) = MAP_START;
    let bottom_gap = BOARD_MARGIN + TOOLS_H + TOOLS_GAP;
    [MAP_START, (false, false, x, y), (true, true, x, bottom_gap), (false, true, x, bottom_gap)]
        .into_iter()
        .filter(|&(_, bottom, _, y)| !bottom || height >= y + MAP_PANEL_H + MAP_EDGE)
        .map(clamp)
        .find(|&(right, bottom, x, y)| {
            let left = if right { width - x - MAP_PANEL_W } else { x };
            let top = if bottom { height - y - MAP_PANEL_H } else { y };
            !targets.iter().any(|target| {
                let x = (target.x as f32 - view.x) * view.k;
                let y = (target.y as f32 - view.y) * view.k;
                x < left + MAP_PANEL_W && x + target.w as f32 * view.k > left
                    && y < top + MAP_PANEL_H && y + target.h as f32 * view.k > top
            })
        })
}

/// A touch moving the board (`Ink::touch_pan`).
struct TouchPan {
    from: Point<Pixels>,
    view: View,
    /// Recent positions and when, for the speed it is let go at.
    trail: VecDeque<(Instant, Point<Pixels>)>,
    /// It went further than a tap's slop: it is a pan, not a tap.
    moved: bool,
}

/// How far a touch may wander and still be a tap, as GPUI's own recognizer has it.
const TAP_SLOP: f32 = 8.0;
/// How quickly a thrown board slows, as UIScrollView's normal rate: the speed kept after a millisecond.
const FLING_DECAY: f32 = 0.998;

struct Rebuilt {
    tier: Tier,
    /// The part of the board a detail tier covers; None for the whole-board base.
    cover: Option<Area>,
    /// How many finished strokes this rendering covers; later ones are added on arrival.
    covers: usize,
    generation: u64,
    ms: u128,
}

/// Everything the canvas needs while painting. Finished strokes live in textures.
/// What a board was laid out for besides the board itself: the canvas, the controls over it, and whether the user
/// was reading somewhere or drawing by hand (both keep it from being packed or tidied).
#[derive(Clone, Copy, Debug, PartialEq)]
struct LaidFor {
    size: (f32, f32),
    insets: [f32; 4],
    reading: bool,
    by_hand: bool,
}

/// Whether taking `graph` again would change nothing: it is the board shown, equal in full (a mark said twice is one
/// mark, #436), laid out for the same as now, and no defect was left then for a tidy to put right.
fn board_unchanged(shown: Option<&Graph>, laid: Option<LaidFor>, now: LaidFor, defect_left: bool, graph: &Graph) -> bool {
    !defect_left && laid == Some(now) && shown == Some(graph)
}

struct Ink {
    /// What the board shown was last laid out for, and whether a defect was left on it ([`board_unchanged`]).
    laid: Option<LaidFor>,
    defect_left: bool,
    glyphs: Glyphs,
    board: StableLayout,
    /// The whole board at the sharpness of the fit view. Cheap, and always ready when panning.
    base: Tier,
    /// Just around the viewport at the current zoom. Memory follows the window, not the board.
    detail: Option<(Tier, Area)>,
    /// The whole board at the map's size, kept only while the map is out.
    mini: Option<Tier>,
    /// The part of the board the floating window shows, at its size, kept only while it is open (float.rs); and
    /// pictures of it to let go of in that window.
    float: Option<Tier>,
    float_retired: Vec<Arc<RenderImage>>,
    /// Where the map last drew the board: the screen point of the board's origin, and screen pixels per board unit.
    map: Option<([f32; 2], f32)>,
    /// The view is being dragged about on the map, from a press that began there.
    map_drag: bool,
    retired: Vec<Arc<RenderImage>>,
    queue: VecDeque<Queued>,
    live: f32,
    finished: Vec<Arc<Stroke>>,
    /// Ink pushed along by something written in above it: each stroke where it now belongs, and how far
    /// back it started, eased into place before it joins the textures.
    sliding: Vec<(Arc<Stroke>, [f32; 2])>,
    slide_started: Instant,
    drawn: HashSet<String>,
    last: Option<Instant>,
    timings: Vec<Timing>,
    /// Whether what the board does is said on standard output, as JSON for the scripts that read it: only in the
    /// meeting a --case or --wav script runs in ([`script_meeting_shown`]), never in a meeting of the user's.
    tells: bool,
    graph: Option<Graph>,
    next_tidy_batch: u64,
    /// What a click can land on, in board coordinates.
    targets: Vec<Rect>,
    /// Where each thing's ink lies, in board coordinates.
    ink_boxes: Vec<InkBox>,
    /// Whose contributions stand out, and the color that marks them.
    trace: Option<(String, u32)>,
    /// Things an edit of the transcript touches, marked in the accent: pulsing while they are redrawn (#362).
    glow: Option<(Vec<String>, bool)>,
    /// The thing whose mark toolbar is open.
    selected: Option<String>,
    /// Where the selection was clicked, in board coordinates, to find the word there.
    selected_at: Option<(f64, f64)>,
    /// How much of imported text a mark covers.
    mark_unit: MarkUnit,
    /// The imported page under the board, with its size on the board.
    page: Option<(Arc<RenderImage>, f32, f32)>,
    /// The same page shrunk for the map: shrinking the full picture while painting turns its print into specks.
    page_small: Option<Arc<RenderImage>>,
    /// What the layout check wants the model to hear next time.
    hints: Option<String>,
    /// The content's extent, which the automatic view fits.
    extent: BoardBounds,
    /// None follows the whole board. Some keeps a view the content still fits in, or one the user chose.
    view: Option<View>,
    /// The user zoomed or panned: new content must not move the view until they return to latest.
    reading: bool,
    /// The view moves on its own from here, starting then, rather than jumping.
    glide: Option<(View, Instant)>,
    /// A label is being rewritten in the selection's bar.
    editing: bool,
    canvas: Bounds<Pixels>,
    /// What floats over each side of the canvas, as left, top, right and bottom. The whole board fits
    /// between them, while the board still runs on underneath.
    insets: [f32; 4],
    dpr: f32,
    zoomed_at: Instant,
    /// When the user last moved or zoomed the view by hand. Reading holds the view only for a while after.
    touched: Instant,
    /// Bumped when finished strokes are removed, which invalidates a rendering in progress.
    generation: u64,
    rebuilding: Option<Receiver<Rebuilt>>,
    drag: Option<(Point<Pixels>, View)>,
    /// Two fingers on the iPad panning and pinching the board: where their centroid is, as they move.
    fingers: fingers::TwoFingers,
    /// When two fingers last panned or pinched the board, so the tap their lifting may end in does not undo.
    pinched: Option<Instant>,
    /// One finger or the Pencil moving the board on the iPad, freely in any direction (GPUI's own touch pan keeps to
    /// one axis): where it began, the view then, and where it has been lately, for the throw when it lets go.
    touch_pan: Option<TouchPan>,
    /// The board coasting after a throw: its speed in screen points a second, and when it last moved.
    fling: Option<([f32; 2], Instant)>,
    /// The last tap on the board that a touch pan let through, to count a double tap.
    last_tap: Option<(Instant, Point<Pixels>, usize)>,
    /// Dragging draws a circle around things rather than moving the board.
    circling: bool,
    /// Circles drawn so far, and the one being drawn, in board coordinates.
    loops: Vec<Vec<[f32; 2]>>,
    drawing: Option<Vec<[f32; 2]>>,
    /// What the circles took in, first circled first; the next line carries it to the model.
    pointed: Vec<String>,
    /// On the iPad, Add to selection was tapped: the card is away, what is circled stays lit, and the next circle adds
    /// to it rather than replacing it. Gone once that circle closes, or with Cancel, Escape, the circle cleared or put
    /// down, or another page or meeting opened.
    adding: bool,
    /// Dragging cuts a box out of the imported page rather than moving the board.
    cropping: bool,
    /// The box being dragged out, from where it started to where the pointer is, in board coordinates.
    crop: Option<([f32; 2], [f32; 2])>,
    /// The clips on the board: each card where the layout put it, and what it was cut from.
    clips: Vec<(Rect, Clip)>,
    /// The page pictures clips are cut from, by the name the meeting stores them under; None if one could not be read.
    clip_images: HashMap<String, Option<Arc<RenderImage>>>,
    /// A clip card being dragged: which, where it was taken hold of and where the pointer is now, on the board.
    card_drag: Option<(String, [f32; 2], [f32; 2])>,
    /// There is an inbox to drop a card into.
    inbox_ready: bool,
    /// The next update moves ink straight to its new place instead of sliding it there, as when a card is
    /// put down: its picture is already there, and its frame must not trail behind.
    jump: bool,
    /// Dragging draws with a highlighter or the pen rather than moving the board.
    marking: bool,
    /// Which of them: one of the board's annotation tools.
    mark_tool: &'static str,
    /// The iPad's pens draw in a look of their own (round 9); None draws in the tool's.
    mark_look: Option<MarkLook>,
    /// The iPad's eraser takes only the part of a stroke it passes over, this wide; None takes whole strokes.
    erase_part: Option<f32>,
    /// Holding still at the end of a stroke straightens it (round 9): whether that is on, where and when the
    /// pen last came to rest, and whether this stroke has been straightened.
    snap_hold: bool,
    hold: Option<([f32; 2], Instant)>,
    snapped: bool,
    /// The line being drawn, in board coordinates.
    scribble: Option<Vec<[f32; 2]>>,
    /// When the line being drawn began, on the clock and in ms since the epoch, and when each of its points was
    /// reached, in ms from then: a replay draws it at the pace it was drawn.
    scribble_clock: (Instant, f64),
    scribble_times: Vec<f64>,
    /// What a hand is doing in a replay's step, drawn over the board: each stroke as far as it has got, and what the
    /// eraser is taking, as outlines on the board with their colour and how strongly they show.
    hand_ink: Vec<(Vec<Pt>, u32, f32)>,
    /// The eraser's pass so far in a replay, and how strongly it shows.
    hand_rub: Option<(Vec<[f32; 2]>, f32)>,
    /// The next update is a hand drawing or rubbing out on the board in view: the view stays where it is.
    by_hand: bool,
    /// Counts each circle: a new one, one added to, or the circles cleared. What was chosen for one circle (speech as
    /// its command) is not for the next, even over the same things.
    circle_round: u64,
    /// The user asked for the whole board (Fit): it is fitted however small, until they move the view.
    overview: bool,
    /// A meeting was just opened and not yet shown: once the canvas has its size, a long board is read where it was
    /// last written ([`Ink::read_opened`]).
    opened: bool,
    /// What search found on this board, to show once it is laid out on a sized canvas ([`Ink::land_found`]).
    sought: Option<Sought>,
    /// A replay is playing: it keeps the view it was given, and new ink never takes it elsewhere.
    replaying: bool,
    /// Where on the board the last update added or changed something, for the automatic view to follow.
    changed: Option<Changed>,
    /// Where the newest nodes are laid out ([`newest_area`]), found when first asked after the board was laid out (none,
    /// with no node to find there: a page of only hand ink or notes), so the frames that ask find it at once.
    newest: std::cell::OnceCell<Option<Changed>>,
    /// The name the page under the board is stored under, to show where a clip of it came from.
    page_src: Option<String>,
    zoom_test: Option<ZoomTest>,
    instant: bool,
    /// How fast the pen writes relative to its own pace: a replay's speed while one plays, 1 otherwise.
    pace: f32,
    /// When the last circle closed, for the iPad's circle to settle and what it caught to tint in.
    closed_at: Option<Instant>,
}

/// Now, in ms since the epoch, as steps are timed.
fn epoch_ms() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis() as f64
}

/// A scripted zoom sweep that reports what zooming costs.
struct ZoomTest {
    started: Option<Instant>,
    frames: Vec<f32>,
    last: Option<Instant>,
    base: f32,
    rebuilds: Vec<u128>,
    peak_rss: u64,
}

/// Quantized so a smooth zoom re-renders rarely: half-octave steps, rounded up to stay sharp.
fn raster_level(k: f32, dpr: f32) -> f32 {
    let steps = ((k * dpr).max(0.25).log2() * 2.0).ceil();
    2.0_f32.powf(steps / 2.0).clamp(0.25, 8.0)
}

struct Timing {
    id: u64,
    text: String,
    asr_ms: Option<u128>,
    llm_ms: u128,
    batch: usize,
    ended: Instant,
    arrived: Instant,
    first_ink: Option<Instant>,
    strokes: usize,
}

/// The view `v` zoomed by `factor` about `at` (a point on the canvas, in screen points from its corner): the
/// board point under it stays under it, unless the zoom is held at its limits.
fn zoomed(v: View, at: [f32; 2], factor: f32) -> View {
    let k = (v.k * factor).clamp(MIN_ZOOM, MAX_ZOOM);
    let (mx, my) = (v.x + at[0] / v.k, v.y + at[1] / v.k);
    View { k, x: mx - at[0] / k, y: my - at[1] / k }
}

/// What an update put on the board: the boxes of the nodes it added, and of those it reworded, each as one area.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Changed {
    added: Option<Area>,
    reworded: Option<Area>,
}

fn grow(area: Option<Area>, r: &Rect) -> Option<Area> {
    let (x0, y0, x1, y1) = (r.x as f32, r.y as f32, (r.x + r.w) as f32, (r.y + r.h) as f32);
    Some(area.map_or([x0, y0, x1, y1], |a| [a[0].min(x0), a[1].min(y0), a[2].max(x1), a[3].max(y1)]))
}

fn union(a: Option<Area>, b: Option<Area>) -> Option<Area> {
    match (a, b) {
        (Some(a), Some(b)) => Some([a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]),
        (a, b) => a.or(b),
    }
}

/// What an update added or reworded since `before`, by the clickable boxes the layout gave (`targets`). None when
/// nothing was, or when there was no board before (one just opened). One pass over each board and the boxes.
fn changed_area(before: Option<&Graph>, after: &Graph, targets: &[Rect]) -> Option<Changed> {
    let before: HashMap<&str, &str> = before?.nodes.iter().map(|n| (n.id.as_str(), n.label.as_str())).collect();
    let how: HashMap<&str, bool> = after
        .nodes
        .iter()
        .filter_map(|n| match before.get(n.id.as_str()) {
            None => Some((n.id.as_str(), true)),
            Some(was) if *was != n.label => Some((n.id.as_str(), false)),
            Some(_) => None,
        })
        .collect();
    if how.is_empty() {
        return None;
    }
    let mut out = Changed::default();
    for r in targets {
        match how.get(r.id.as_str()) {
            Some(true) => out.added = grow(out.added, r),
            Some(false) => out.reworded = grow(out.reworded, r),
            None => {}
        }
    }
    (out != Changed::default()).then_some(out)
}

/// The nodes written last on a board opened from its file, as if just added: the newest few by their number
/// (ids n1, n2, … count up as the board is written), where they are laid out.
fn newest_area(graph: &Graph, targets: &[Rect]) -> Option<Changed> {
    const NEWEST: usize = 3;
    let number = |id: &str| id.strip_prefix('n').and_then(|n| n.parse::<u64>().ok());
    let mut ids: Vec<(u64, &str)> = graph.nodes.iter().filter_map(|n| Some((number(&n.id)?, n.id.as_str()))).collect();
    ids.sort_unstable();
    let newest: HashSet<&str> = ids.iter().rev().take(NEWEST).map(|(_, id)| *id).collect();
    let added = targets.iter().filter(|r| newest.contains(r.id.as_str())).fold(None, grow)?;
    Some(Changed { added: Some(added), reworded: None })
}

/// Whether `area` of the board is all in view in `v`, within the free part of the canvas (`free`: left, top, width,
/// height in screen points).
fn shows(v: View, free: [f32; 4], area: Area) -> bool {
    let [left, top, w, h] = free;
    area[0] >= v.x + left / v.k && area[1] >= v.y + top / v.k && area[2] <= v.x + (left + w) / v.k && area[3] <= v.y + (top + h) / v.k
}

/// Whether `area` fits in the free part of the canvas at scale `k`, with the margin around it.
fn fits(area: Area, free: [f32; 4], k: f32) -> bool {
    (area[2] - area[0]) * k + 2.0 * READING_MARGIN <= free[2] && (area[3] - area[1]) * k + 2.0 * READING_MARGIN <= free[3]
}

/// A view at scale `k` showing `area` in the free part of the canvas: centred if it fits; else from its start (top
/// left), or from its end when `end`, for what was just written at the bottom.
fn reading_view(area: Area, free: [f32; 4], k: f32, end: bool) -> View {
    let [left, top, w, h] = free;
    let margin = READING_MARGIN / k;
    let along = |a0: f32, a1: f32, start: f32, room: f32, end: bool| {
        if (a1 - a0) * k + 2.0 * READING_MARGIN <= room {
            (a0 + a1) / 2.0 - (start + room / 2.0) / k
        } else if end {
            a1 + margin - (start + room) / k
        } else {
            a0 - margin - start / k
        }
    };
    View { k, x: along(area[0], area[2], left, w, false), y: along(area[1], area[3], top, h, end) }
}

/// Where the automatic view goes when it may read a long board (desktop, drawing live; [`Ink::auto_reads`]). `cur`
/// is where it is going now, `inside` whether the whole board's new bounds are in it, `fit_k` the scale the whole board
/// fits at. A board readable whole is fitted as before. Otherwise what this update wrote is read: all of it if it fits at
/// [`READING_ZOOM`], else what was added, from its end, as the newest is at the end; else what was reworded. A view
/// that already shows it readably stays. With nothing written (a tidy, a page turned) a readable view stays.
fn auto_view(cur: View, inside: bool, fit_k: f32, changed: Option<&Changed>, free: [f32; 4]) -> Option<View> {
    let readable = cur.k >= READABLE_ZOOM;
    if fit_k >= READABLE_ZOOM {
        return inside.then_some(cur);
    }
    let Some(changed) = changed else { return (inside || readable).then_some(cur) };
    let (area, end) = focus(changed, free)?;
    if readable && shows(cur, free, area) {
        return Some(cur);
    }
    Some(reading_view(area, free, READING_ZOOM, end))
}

/// What of an update the view reads: all of it if it fits at [`READING_ZOOM`], else what was added, from its end (the
/// newest is at the end), else what was reworded; and whether from its end.
fn focus(changed: &Changed, free: [f32; 4]) -> Option<(Area, bool)> {
    let all = union(changed.added, changed.reworded)?;
    Some(if fits(all, free, READING_ZOOM) {
        (all, false)
    } else if let Some(added) = changed.added {
        (added, true)
    } else {
        (all, false)
    })
}

/// Where "back to the latest" goes: on a long board (fitting whole below [`READABLE_ZOOM`]) that may be read there
/// (`auto_reads`: by itself, [`Ink::auto_reads`]; or asked, [`Ink::reads_by_hand`]) what was last written, at
/// [`READING_ZOOM`]; else the whole board (None).
fn latest_view(auto_reads: bool, fit_k: f32, changed: Option<&Changed>, free: [f32; 4]) -> Option<View> {
    if !auto_reads || fit_k >= READABLE_ZOOM {
        return None;
    }
    let (area, end) = focus(changed?, free)?;
    Some(reading_view(area, free, READING_ZOOM, end))
}

/// Whether the board offers its way back to the latest: when the view was moved off the board's ink (`away`), or when
/// a long board (whole below [`READABLE_ZOOM`]) is shown whole, too small to read, where the latest can be read by
/// hand (`by_hand`: not a replay nor an imported page) and there is something written to read (`located`: a node
/// laid out, not only hand ink or notes), asked last as it may look. A board readable whole offers none.
fn offers_back(away: bool, whole: bool, fit_k: f32, by_hand: bool, located: impl FnOnce() -> bool) -> bool {
    away || (whole && by_hand && fit_k < READABLE_ZOOM && located())
}

/// What search found on the board ([`Workbench::open_found`]), to show and briefly mark.
struct Sought {
    /// The item to show, then the block it is in, should the item not be laid out.
    ids: Vec<String>,
    /// When it was asked for: a view moved by hand since is not taken from them.
    asked: Instant,
    /// The one shown, and since when: it glows for [`JUMP_SHOWN`].
    shown: Option<(String, Instant)>,
}

/// Where all that was searched for (`query`) is in `text`, as [`said_line`] reads it (trimmed, ASCII letters in either
/// case), as a byte range of `text`: as typed; else with no space in either, so 第048项 finds 第 048 项. None
/// for nothing searched for.
fn found_at(text: &str, query: &str) -> Option<std::ops::Range<usize>> {
    let query = query.trim().to_ascii_lowercase();
    if query.is_empty() {
        return None;
    }
    if let Some(at) = text.to_ascii_lowercase().find(&query) {
        return Some(at..at + query.len());
    }
    let want: Vec<char> = query.chars().filter(|c| !c.is_whitespace()).collect();
    let kept: Vec<(usize, char)> = text.char_indices().filter(|(_, c)| !c.is_whitespace()).map(|(i, c)| (i, c.to_ascii_lowercase())).collect();
    let at = kept.windows(want.len()).position(|w| w.iter().map(|(_, c)| *c).eq(want.iter().copied()))?;
    let (last, c) = kept[at + want.len() - 1];
    Some(kept[at].0..last + c.len_utf8())
}

/// What a found passage shows on its card, `chars` characters of it: from its start when all that was searched for
/// (`query`, [`found_at`]), or else a word of it of two characters or more, is there; else a little before it on,
/// cut with "…", so what was found is seen (第 048 项 in 200 rows showed only the first 14): less before it when what
/// was found is long, so it is all there if it fits, and from its start when it does not. Found by meaning alone:
/// from its start, as before.
fn found_excerpt(text: &str, query: &str, chars: usize) -> String {
    let lower = text.to_ascii_lowercase();
    let query_lower = query.trim().to_ascii_lowercase();
    let word = || query_lower.split_whitespace().filter(|w| w.chars().count() >= 2).find_map(|w| lower.find(w).map(|at| at..at + w.len()));
    let Some(hit) = found_at(text, query).or_else(word) else { return text.chars().take(chars).collect() };
    let (before, upto) = (text[..hit.start].chars().count(), text[..hit.end].chars().count());
    if upto <= chars {
        return text.chars().take(chars).collect();
    }
    let lead = (chars / 4).min(before).min(chars.saturating_sub(1).saturating_sub(upto - before));
    let from = before - lead;
    let body: String = text.chars().skip(from).take(chars.saturating_sub(1)).collect();
    let more = text.chars().count() > from + body.chars().count();
    format!("…{body}{}", if more { "…" } else { "" })
}

/// The item of a found board block (`node`, indexed with its items and theirs under a topic,
/// [`alcyo_search::chunk::board`]) to show for what was searched for (`query`), ASCII letters in either case, as
/// [`said_line`] does for what was said: an item or an item's item holding all of it as typed, then the block itself
/// so; then, the same way, one holding all of it with no space in either ([`found_at`]); only then one holding any word
/// of it of two characters or more, items first; else, as when it was found by meaning and not by its words, the
/// block. None when the block is no longer on the board, as for an index older than it: then nothing is shown as found.
fn found_item(graph: &Graph, node: &str, query: &str) -> Option<String> {
    let block = graph.nodes.iter().find(|n| n.id == node)?;
    let asked = query;
    let query = query.trim().to_ascii_lowercase();
    let words: Vec<&str> = query.split_whitespace().filter(|w| w.chars().count() >= 2).collect();
    let under = |id: &str| graph.nodes.iter().filter(|n| n.parent.as_deref() == Some(id)).collect::<Vec<_>>();
    let mut items = vec![];
    if matches!(block.kind, Kind::Topic) {
        for child in under(&block.id) {
            items.push(child);
            items.extend(under(&child.id));
        }
    }
    items.push(block);
    let whole = |text: &str| !query.is_empty() && text.contains(query.as_str());
    let spaceless = |text: &str| found_at(text, asked).is_some();
    let any = |text: &str| words.iter().any(|w| text.contains(w));
    let find = |holds: &dyn Fn(&str) -> bool| items.iter().find(|n| holds(&n.label.to_ascii_lowercase())).map(|n| n.id.clone());
    Some(find(&whole).or_else(|| find(&spaceless)).or_else(|| find(&any)).unwrap_or_else(|| block.id.clone()))
}

/// The first of `ids` laid out (`targets`), with where it is: None when none of them is, or when the view was moved by
/// hand (`touched`) since it was asked for (`asked`), which is then left as they put it.
fn found_area(ids: &[String], targets: &[Rect], asked: Instant, touched: Instant) -> Option<(String, Area)> {
    if touched > asked {
        return None;
    }
    ids.iter().find_map(|id| Some((id.clone(), targets.iter().filter(|t| &t.id == id).fold(None, grow)?)))
}

/// Where the view goes to show what search found (`area`): nowhere when the view going on (`cur`) already shows it
/// readably; else at the scale it is at when that is readable, no more than [`READING_ZOOM`], and it fits so with its
/// margin; else at the largest scale from [`READABLE_ZOOM`] to [`READING_ZOOM`] it fits at, never zoomed in further for
/// a small thing, nor cut off where it could fit readably; centred then. Only something too big to fit readably is
/// shown at [`READABLE_ZOOM`] from its start.
fn found_view(cur: View, area: Area, free: [f32; 4]) -> Option<View> {
    let readable = cur.k >= READABLE_ZOOM;
    if readable && shows(cur, free, area) {
        return None;
    }
    if readable && cur.k <= READING_ZOOM && fits(area, free, cur.k) {
        return Some(reading_view(area, free, cur.k, false));
    }
    // The scale it just fits at with its margin, a hair under, so it is taken as fitting.
    let room = |side: f32, size: f32| if size > 0.0 { (side - 2.0 * READING_MARGIN) / size } else { f32::INFINITY };
    let just = room(free[2], area[2] - area[0]).min(room(free[3], area[3] - area[1])) * (1.0 - 1e-4);
    Some(reading_view(area, free, just.clamp(READABLE_ZOOM, READING_ZOOM), false))
}

/// Whether a closed shape holds a point, by counting crossings.
fn encloses(shape: &[[f32; 2]], p: [f32; 2]) -> bool {
    let mut inside = false;
    let mut j = shape.len() - 1;
    for i in 0..shape.len() {
        let (a, b) = (shape[i], shape[j]);
        if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0] {
            inside = !inside;
        }
        j = i;
    }
    inside
}

fn fill_builder() -> PathBuilder {
    PathBuilder::fill().with_style(PathStyle::Fill(FillOptions::non_zero()))
}

fn color(style: Style) -> Hsla {
    let mut c: Hsla = rgb(theme::board().ink(style.rgb)).into();
    c.a = style.alpha;
    c
}

impl Ink {
    fn retire_detail(&mut self) {
        if let Some((tier, _)) = self.detail.take() {
            self.retired.extend(tier.release());
        }
    }

    /// Ink taken away from `areas`, or given a new look there: every rendering of the board painted again there from
    /// what remains, tile by tile. The sharp one around the view keeps its sharpness and what it shows elsewhere,
    /// rather than giving way to the whole board blurred until another is made; one still being made from the ink as
    /// it was is given up, so it cannot bring back what was rubbed out.
    fn repaint(&mut self, areas: &[Area]) {
        if areas.is_empty() {
            return;
        }
        self.base.repaint(areas, &self.finished);
        if let Some((tier, cover)) = &mut self.detail {
            if areas.iter().any(|a| meets(*a, *cover)) {
                tier.repaint(areas, &self.finished);
            }
        }
        for tier in [&mut self.mini, &mut self.float].into_iter().flatten() {
            tier.repaint(areas, &self.finished);
        }
        self.generation += 1;
    }

    /// Take a new board: keep ink whose piece survives, redraw the rest stroke by stroke.
    fn update(&mut self, graph: &Graph, batch: u64) -> usize {
        let before = self.graph.replace(graph.clone());
        let mut layout = self.board.layout(graph, &mut first_diagram);
        if !self.reading && !self.by_hand {
            let [left, top, right, bottom] = self.insets;
            let width = f64::from(f32::from(self.canvas.size.width) - left - right);
            let height = f64::from(f32::from(self.canvas.size.height) - top - bottom);
            if let Some(mut packed) = StableLayout::compact_outline(graph, &layout, width, height) {
                layout = packed.layout(graph, &mut first_diagram);
                self.board = packed;
            }
        }
        let (mut pieces, mut unclear) = compose(graph, &layout, &mut self.glyphs);
        let mut report = check(graph, &layout, &unclear);
        // A real defect outweighs keeping things in place, unless the user is reading somewhere.
        if !report.hard.is_empty() && !self.reading {
            if self.tells {
                println!("{{\"auto_tidy\":{}}}", report.to_json());
            }
            self.board = StableLayout::default();
            layout = self.board.layout(graph, &mut first_diagram);
            (pieces, unclear) = compose(graph, &layout, &mut self.glyphs);
            report = check(graph, &layout, &unclear);
        }
        self.hints = report.hint();
        self.laid = Some(self.laid_for());
        self.defect_left = !report.hard.is_empty();
        self.targets = layout.targets();
        self.newest.take();
        self.clips = layout.clips.iter().filter_map(|r| Some((r.clone(), graph.nodes.iter().find(|n| n.id == r.id)?.clip()?))).collect();
        self.ink_boxes = ink_boxes(&pieces);
        if let Some(id) = &self.selected {
            if !graph.nodes.iter().any(|n| &n.id == id) {
                self.selected = None;
            }
        }
        self.changed = changed_area(before.as_ref(), graph, &self.targets);
        self.follow(&layout.bounds);
        self.extent = layout.bounds;
        self.keep_mini();
        self.settle_slides();
        let wanted: HashSet<&str> = pieces.iter().map(|p| p.key.as_str()).collect();
        // Ink that only moved, because something went in above it, keeps its strokes: they are taken by
        // what the piece is (its seed), and slide to where it now sits instead of being written again.
        let seed_of = |key: &str| key.rsplit_once('@').map_or(key, |(seed, _)| seed).to_string();
        let mut gone: HashMap<String, Vec<Arc<Stroke>>> = HashMap::new();
        for stroke in self.finished.iter().filter(|s| !wanted.contains(s.key.as_str())) {
            gone.entry(seed_of(&stroke.key)).or_default().push(stroke.clone());
        }
        // A piece already written may change its look in place, as words fade when they are crossed out.
        let styles: HashMap<&str, Style> = pieces.iter().filter_map(|p| p.lines.first().map(|l| (p.key.as_str(), l.style))).collect();
        let mut restyled = false;
        // Where ink comes off or changes its look, to be painted again there.
        let mut repaint: Vec<Area> = vec![];
        for stroke in &mut self.finished {
            if let Some(style) = styles.get(stroke.key.as_str()).filter(|s| **s != stroke.style) {
                *stroke = Arc::new(Stroke { key: stroke.key.clone(), shape: stroke.shape.clone(), style: *style, area: stroke.area });
                restyled = true;
                repaint.push(stroke.area);
            }
        }
        for queued in &mut self.queue {
            if let Some(style) = styles.get(queued.key.as_str()) {
                queued.style = *style;
            }
        }
        // Ink cannot be partly erased from a texture, so a removal, a move or a new look repaints what remains where
        // it was, on every rendering of the board.
        if restyled || self.drawn.iter().any(|k| !wanted.contains(k.as_str())) {
            repaint.extend(self.finished.iter().filter(|s| !wanted.contains(s.key.as_str())).map(|s| s.area));
            self.finished.retain(|s| wanted.contains(s.key.as_str()));
            self.repaint(&repaint);
            self.drawn.retain(|k| wanted.contains(k.as_str()));
        }
        let in_progress = self.queue.front().map(|q| q.key.clone());
        self.queue.retain(|q| wanted.contains(q.key.as_str()));
        // A batch whose strokes all went before being written (redrawn or rewritten away) is never done: its timing
        // goes with them, unreported, rather than waiting for ever or being given a time it did not take.
        let queue = &self.queue;
        still_writing(&mut self.timings, |batch| queue.iter().any(|q| q.batch == batch));
        if self.queue.front().map(|q| &q.key) != in_progress.as_ref() {
            self.live = 0.0;
        }
        let queued: HashSet<String> = self.queue.iter().map(|q| q.key.clone()).collect();
        let mut added = 0;
        let mut moved = vec![];
        for piece in pieces {
            if self.drawn.contains(&piece.key) || queued.contains(&piece.key) {
                continue;
            }
            let mut r = Rng::new(&piece.seed);
            // What a hand drew joins the board at once, exactly as it was drawn: it is not written out again. It slides
            // only when it is the same stroke moved, as with the thing it is anchored to; a stroke that only took over
            // another's place in the list (one before it was rubbed out) is put down where it is.
            if !piece.lines.is_empty() && piece.lines.iter().all(|l| l.hand) {
                let shapes: Vec<Vec<Pt>> = piece.lines.iter().map(|l| outline(&l.inked(&mut r), 1.0)).collect();
                let before = gone.remove(&piece.seed).filter(|b| b.len() == shapes.len());
                let shift = |old: &Stroke, new: &[Pt]| -> Option<[f32; 2]> {
                    let (a, b) = (old.shape.first()?, new.first()?);
                    let d = [a[0] - b[0], a[1] - b[1]];
                    (old.shape.len() == new.len() && old.shape.iter().zip(new).all(|(o, n)| (o[0] - n[0] - d[0]).abs() < 0.01 && (o[1] - n[1] - d[1]).abs() < 0.01)).then_some(d)
                };
                for (i, (line, shape)) in piece.lines.iter().zip(shapes).enumerate() {
                    let stroke = Arc::new(Stroke { key: piece.key.clone(), area: area_of(&shape), shape, style: line.style });
                    match before.as_ref().and_then(|b| shift(&b[i], &stroke.shape)).filter(|d| !self.jump && (d[0] != 0.0 || d[1] != 0.0)) {
                        Some(from) => moved.push((stroke, from)),
                        None => self.bake(stroke),
                    }
                }
                self.drawn.insert(piece.key);
                continue;
            }
            if let Some(before) = gone.remove(&piece.seed).filter(|b| b.len() == piece.lines.len()) {
                for (line, old) in piece.lines.iter().zip(before) {
                    let shape = outline(&line.inked(&mut r), 1.0);
                    let from = match (old.shape.first(), shape.first()) {
                        (Some(a), Some(b)) if !self.jump => [a[0] - b[0], a[1] - b[1]],
                        _ => [0.0, 0.0],
                    };
                    moved.push((Arc::new(Stroke { key: piece.key.clone(), area: area_of(&shape), shape, style: line.style }), from));
                }
                self.drawn.insert(piece.key);
                continue;
            }
            let alone = piece.lines.len() == 1;
            for line in &piece.lines {
                self.queue.push_back(Queued {
                    inked: line.inked(&mut r),
                    style: line.style,
                    key: piece.key.clone(),
                    batch,
                    alone,
                });
                added += 1;
            }
            self.drawn.insert(piece.key);
        }
        if !moved.is_empty() {
            self.sliding = moved;
            self.slide_started = Instant::now();
        }
        self.jump = false;
        added
    }

    /// What the board would be laid out for now ([`LaidFor`]).
    fn laid_for(&self) -> LaidFor {
        LaidFor { size: (f32::from(self.canvas.size.width), f32::from(self.canvas.size.height)), insets: self.insets, reading: self.reading, by_hand: self.by_hand }
    }

    /// The model's board, when it is the one shown and nothing it was laid out for has changed: what [`Ink::update`]
    /// would do with it is done without laying it out, composing or checking it again (nothing written since, the
    /// next board not jumping), and true is given. Else false, and nothing is done.
    fn keep_if_unchanged(&mut self, graph: &Graph) -> bool {
        if !board_unchanged(self.graph.as_ref(), self.laid, self.laid_for(), self.defect_left, graph) {
            return false;
        }
        self.changed = None;
        self.jump = false;
        true
    }

    /// Forget every position and lay the board out again in one go.
    fn tidy(&mut self) {
        let Some(graph) = self.graph.clone() else { return };
        self.board = StableLayout::default();
        self.next_tidy_batch += 1;
        let batch = u64::MAX - self.next_tidy_batch;
        // Everything moves: what was written last is no longer where it was.
        self.changed = None;
        self.show_latest();
        self.update(&graph, batch);
    }

    /// What to bring back out from under the veil when a speaker is traced: patches of ink, and what
    /// to mark with their color, both in board coordinates.
    /// Where these nodes are marked: their boxes, and their labels' ink.
    fn node_areas(&self, ids: &[String]) -> Vec<[f32; 4]> {
        let nodes: HashSet<&str> = ids.iter().map(String::as_str).collect();
        let marked = self.targets.iter().filter(|t| nodes.contains(t.id.as_str())).map(|t| [t.x as f32, t.y as f32, t.w as f32, t.h as f32]);
        let labels = self.ink_boxes.iter().filter(|b| b.label && matches!(&b.owner, Owner::Node(id) if nodes.contains(id.as_str()))).map(|b| [b.x, b.y, b.w, b.h]);
        marked.chain(labels).collect()
    }

    fn traced_areas(&self, who: &str) -> (Vec<[f32; 4]>, Vec<[f32; 4]>) {
        let Some(graph) = &self.graph else { return (vec![], vec![]) };
        let nodes: HashSet<&str> = graph.nodes.iter().filter(|n| by_of_node(n) == Some(who)).map(|n| n.id.as_str()).collect();
        let edges: HashSet<(&str, &str)> = graph.edges.iter().filter(|e| by_of_edge(e) == Some(who)).map(|e| (e.from.as_str(), e.to.as_str())).collect();
        let area = |b: &InkBox| [b.x, b.y, b.w, b.h];
        let raised = |b: &&InkBox| match &b.owner {
            Owner::Node(id) => nodes.contains(id.as_str()),
            Owner::Edge(from, to) => edges.contains(&(from.as_str(), to.as_str())),
        };
        let shown = self.ink_boxes.iter().filter(raised);
        let marked = self.targets.iter().filter(|t| nodes.contains(t.id.as_str())).map(|t| [t.x as f32, t.y as f32, t.w as f32, t.h as f32]);
        let labels = shown.clone().filter(|b| b.label).map(area);
        (shown.map(area).collect(), marked.chain(labels).collect())
    }

    /// A click rather than a drag: select what is under the pointer, or clear the selection.
    fn click(&mut self, at: Point<Pixels>) {
        let v = self.shown();
        let x = v.x + (f32::from(at.x) - f32::from(self.canvas.origin.x)) / v.k;
        let y = v.y + (f32::from(at.y) - f32::from(self.canvas.origin.y)) / v.k;
        self.selected = target_at(&self.targets, f64::from(x), f64::from(y)).map(|t| t.id.clone());
        self.selected_at = self.selected.as_ref().map(|_| (f64::from(x), f64::from(y)));
        self.mark_unit = MarkUnit::Block;
    }

    /// A point on the canvas, in board coordinates.
    fn on_board(&self, at: Point<Pixels>) -> [f32; 2] {
        let v = self.shown();
        [v.x + (f32::from(at.x) - f32::from(self.canvas.origin.x)) / v.k, v.y + (f32::from(at.y) - f32::from(self.canvas.origin.y)) / v.k]
    }

    /// A press with a tool in hand starts its stroke: a mark, a crop, a circle. True when it did, so the
    /// board stays put. Shared by the mouse and, on the iPad, a finger.
    fn tool_down(&mut self, at: Point<Pixels>) -> bool {
        let start = self.on_board(at);
        if self.marking {
            self.scribble = Some(vec![start]);
            self.scribble_clock = (Instant::now(), epoch_ms());
            self.scribble_times = vec![0.0];
            self.hold = Some((start, Instant::now()));
            self.snapped = false;
        } else if self.cropping {
            self.crop = Some((start, start));
        } else if self.circling {
            // One circle at a time on the iPad, with its card; a new one replaces it, unless it is added to.
            if ipad_circle_edit::circle_starts_afresh(crate::platform::ipad_layout(), self.adding) {
                self.loops.clear();
                self.pointed.clear();
                self.circle_round += 1;
            }
            self.drawing = Some(vec![start]);
        } else {
            return false;
        }
        true
    }

    /// The stroke a tool started goes on to `at`. True when there was one.
    fn tool_drag(&mut self, at: Point<Pixels>) -> bool {
        let at = self.on_board(at);
        let k = self.shown().k;
        if let Some(line) = self.scribble.as_mut() {
            // Straightened by a hold: from where it began to the pen, wherever the pen goes now.
            if self.snapped {
                line.truncate(1);
                line.push(at);
                self.scribble_times.truncate(1);
                self.scribble_times.push(self.scribble_clock.0.elapsed().as_secs_f64() * 1000.0);
                return true;
            }
            // Moving on from a rest starts the wait for the next one.
            if self.hold.is_none_or(|(p, _)| (p[0] - at[0]).hypot(p[1] - at[1]) * k > SNAP_STILL) {
                self.hold = Some((at, Instant::now()));
            }
            // A point every couple of screen pixels is plenty, and keeps a long line light.
            if line.last().is_none_or(|p| (p[0] - at[0]).hypot(p[1] - at[1]) * k >= 2.0) {
                line.push(at);
                self.scribble_times.push(self.scribble_clock.0.elapsed().as_secs_f64() * 1000.0);
            }
        } else if let Some((_, end)) = self.crop.as_mut() {
            *end = at;
        } else if let Some(shape) = self.drawing.as_mut() {
            shape.push(at);
        } else {
            return false;
        }
        true
    }

    /// Move the view by a touch's travel, `d` in screen points, from the view `from`.
    fn pan_from(&mut self, from: View, d: Point<Pixels>) {
        self.view = Some(View { x: from.x - f32::from(d.x) / from.k, y: from.y - f32::from(d.y) / from.k, k: from.k });
        self.reading = true;
        self.glide = None;
        self.touched = Instant::now();
    }

    /// A thrown board coasts on, slowing as a list in iPadOS does. True while it still moves.
    fn coast(&mut self) -> bool {
        let Some((v, last)) = self.fling else { return false };
        let now = Instant::now();
        let dt = (now - last).as_secs_f32().min(0.05);
        let keep = FLING_DECAY.powf(dt * 1000.0);
        let next = [v[0] * keep, v[1] * keep];
        let from = self.shown();
        self.pan_from(from, point(px((v[0] + next[0]) / 2.0 * dt), px((v[1] + next[1]) / 2.0 * dt)));
        self.fling = (next[0].hypot(next[1]) > 20.0).then_some((next, now));
        self.fling.is_some()
    }

    /// Whether a tool's stroke is being drawn.
    fn stroking(&self) -> bool {
        self.scribble.is_some() || self.crop.is_some() || self.drawing.is_some()
    }

    /// Forget the stroke a tool had begun, without putting it down.
    fn drop_stroke(&mut self) {
        self.scribble = None;
        self.crop = None;
        self.drawing = None;
    }

    /// Close the circle being drawn, and take in whatever has its middle inside it.
    /// Added to a selection, only what was not in it yet comes in; a circle round nothing new leaves it as it was.
    fn close_loop(&mut self) {
        // Adding ends here, whatever the circle took in: the card is back, with all of it.
        let adding = std::mem::take(&mut self.adding);
        let Some(shape) = self.drawing.take().filter(|s| s.len() >= 3) else { return };
        let inside: Vec<String> = self.targets.iter().filter(|t| encloses(&shape, [(t.x + t.w / 2.0) as f32, (t.y + t.h / 2.0) as f32])).map(|t| t.id.clone()).collect();
        if !ipad_circle_edit::take_in(&mut self.pointed, inside, adding) {
            return;
        }
        // On the desktop the next line points at what is circled, and a line points at eight at most: the latest are
        // kept. On the iPad the card acts on what is circled itself, so all of it is kept; only what goes to the model
        // is held to eight, and asking it with more is refused, never cut short (`ipad_circle_edit::model_may_take`).
        ipad_circle_edit::keep_circled(&mut self.pointed, crate::platform::ipad_layout());
        self.loops.push(shape);
        self.circle_round += 1;
        self.closed_at = Some(Instant::now());
    }

    fn stop_cropping(&mut self) {
        self.cropping = false;
        self.crop = None;
    }

    /// The stored page picture a clip is cut from. One the model cut names none: it is the page under the board.
    fn clip_source(&self, clip: &Clip) -> Option<String> {
        if clip.src.is_empty() {
            self.page_src.clone()
        } else {
            Some(clip.src.clone())
        }
    }

    fn stop_marking(&mut self) {
        self.marking = false;
        self.scribble = None;
    }

    /// A stroke held still long enough at its end becomes straight, from where it began to where the pen rests.
    /// True when it just did.
    fn snap_if_held(&mut self) -> bool {
        if !self.snap_hold || self.snapped || self.mark_tool == ERASER {
            return false;
        }
        let k = self.shown().k;
        let (Some(line), Some((at, since))) = (self.scribble.as_mut(), self.hold) else { return false };
        let long = line.first().is_some_and(|p| (p[0] - at[0]).hypot(p[1] - at[1]) * k > SNAP_MIN);
        if since.elapsed() < SNAP_AFTER || line.len() < 6 || !long {
            return false;
        }
        line.truncate(1);
        line.push(at);
        self.scribble_times.truncate(1);
        self.scribble_times.push(self.scribble_clock.0.elapsed().as_secs_f64() * 1000.0);
        self.snapped = true;
        true
    }

    /// One tool at a time: taking up crop, circle or a marker puts the others down.
    fn put_tools_down(&mut self) {
        self.clear_circles();
        self.stop_cropping();
        self.stop_marking();
        self.selected = None;
    }

    fn clear_circles(&mut self) {
        self.circle_round += 1;
        self.circling = false;
        self.adding = false;
        self.loops.clear();
        self.drawing = None;
        self.pointed.clear();
    }

    /// Where the toolbar goes, in canvas pixels: under the selection, kept inside the canvas and above `below`, where
    /// what lies over the board's foot begins this frame ([`Workbench::board_covered_from`]).
    fn toolbar_at(&self, below: f32) -> Option<(f32, f32)> {
        let id = self.selected.as_ref()?;
        let t = self.targets.iter().find(|t| &t.id == id)?;
        let v = self.shown();
        let (w, h) = (f32::from(self.canvas.size.width), f32::from(self.canvas.size.height));
        let x = (t.x as f32 - v.x) * v.k;
        let node = ((t.y as f32 - v.y) * v.k, (t.y as f32 + t.h as f32 - v.y) * v.k);
        let ipad = crate::platform::ipad_layout();
        let (left, right) = bar_span(w, self.insets, ipad);
        let (width, height) = match self.editing {
            true if ipad => (ipad_edit_card(right - left + 16.0).0, IPAD_EDIT_H),
            true => (TOOLBAR_W_EDITING, TOOLBAR_H),
            false => {
                let (width, rows) = self.bar_shape(id);
                (width, rows as f32 * TOOLBAR_H)
            }
        };
        // The bar floats between what the board keeps clear at the top (the iPad's bar) and at the bottom (the tool
        // bar, a sheet, the keyboard), short of its margin, so neither covers it; and above `below` too, as the board
        // is fitted above a narrow window's sheet or newest line only as far as a short window lets it
        // ([`ipad::compact_bottom`]). Where it cannot, it goes over them.
        let top = if ipad { (self.insets[1] - BOARD_MARGIN).max(8.0) } else { 8.0 };
        let floor = (h - (self.insets[3] - BOARD_MARGIN).max(TOOLS_H + TOOLS_GAP)).min(below) - 8.0;
        Some((x.clamp(left, (right - width).max(left)), bar_y(node, height, top, floor)))
    }

    /// The selection's bar for `id` on the board as wide as now: its width and rows ([`bar_rows`]). Imported text also
    /// offers how much to mark, which makes the bar wider, and cannot be changed or removed.
    fn bar_shape(&self, id: &str) -> (f32, usize) {
        let node = self.graph.as_ref().and_then(|g| g.nodes.iter().find(|n| n.id == id));
        let has_text = node.is_some_and(|n| !n.rows().is_empty());
        let raised = node.is_some_and(|n| by_of_node(n).is_some());
        let fixed = node.is_some_and(|n| n.kind == Kind::Region);
        let opens = node.is_some_and(|n| n.opens().is_some());
        let first = (if has_text { TOOLBAR_W_WITH_UNITS } else { TOOLBAR_W }) + if raised { TOOLBAR_W_SPEAKER } else { 0.0 } + if opens { TOOLBAR_W_OPEN } else { 0.0 };
        let actions = if fixed { 0.0 } else { TOOLBAR_W_EDIT + if node.is_some_and(takes_formula) { TOOLBAR_W_FORMULA } else { 0.0 } };
        let (left, right) = bar_span(f32::from(self.canvas.size.width), self.insets, crate::platform::ipad_layout());
        bar_rows(first, actions, right - left)
    }

    /// Draw what is on the board again, in the palette now in use.
    fn redraw(&mut self) {
        let level = self.base.level;
        self.retired.extend(std::mem::replace(&mut self.base, Tier::new(level)).release());
        self.retire_detail();
        for stroke in self.finished.clone() {
            self.base.fill(&stroke);
        }
        self.remake_mini();
    }

    /// Light and dark changed: repaint the ink in the new palette, and drop a sharper rendering still being
    /// made in the old one.
    fn recolor(&mut self) {
        self.generation += 1;
        self.rebuilding = None;
        self.redraw();
    }

    /// Show another meeting: nothing of the old board remains, and the new one appears at once
    /// rather than being rewritten stroke by stroke.
    fn open(&mut self, graph: &Graph, memory: &serde_json::Value) {
        let level = self.base.level;
        self.retired.extend(std::mem::replace(&mut self.base, Tier::new(level)).release());
        self.retire_detail();
        self.queue.clear();
        self.finished.clear();
        self.remake_mini();
        self.map_drag = false;
        self.sliding.clear();
        self.drawn.clear();
        self.timings.clear();
        self.targets.clear();
        self.newest.take();
        self.laid = None;
        self.live = 0.0;
        self.selected = None;
        // Adding to a selection was on the board before.
        self.adding = false;
        // A label or formula being written was for the board before: its field goes with the selection, and
        // nothing typed in it is put anywhere.
        self.editing = false;
        self.hints = None;
        self.view = None;
        self.reading = false;
        self.overview = false;
        self.opened = true;
        // What was found on the board before is not looked for on this one.
        self.sought = None;
        self.glide = None;
        self.drag = None;
        self.extent = BoardBounds::default();
        // An opened board is shown whole: nothing on it is new.
        self.graph = None;
        self.generation += 1;
        self.rebuilding = None;
        self.board = StableLayout::default();
        self.board.restore(memory);
        self.instant = true;
        self.show_hand(None);
        self.update(graph, 0);
    }

    /// Draw over the board what a hand is doing in a replay's step, as far as it has got; None draws nothing.
    /// Strokes are given as kept, and put where they lie on the board as laid out now.
    fn show_hand(&mut self, frame: Option<&alcyo_board::hand::Frame>) {
        self.hand_ink.clear();
        self.hand_rub = None;
        let Some(frame) = frame else { return };
        let cards: Vec<Rect> = self.clips.iter().map(|(r, _)| r.clone()).collect();
        // The very shape the stroke has once it joins the board (pen::hand), so finishing it changes nothing.
        let shape = |points: &[[f64; 2]], look: alcyo_board::graph::Look, left: f64| -> Option<(Vec<Pt>, u32, f32)> {
            let points: Vec<Pt> = points.iter().map(|p| [p[0] as f32, p[1] as f32]).collect();
            if points.len() < 2 {
                return None;
            }
            Some((outline(&alcyo_board::pen::hand(&points, look.width, look.under), 1.0), look.rgb, look.alpha * left as f32))
        };
        let drawing = frame.drawing.iter().filter_map(|a| shape(&alcyo_board::compose::annotation_points(a, &cards, &self.targets)?, a.look(), 1.0));
        let wiping = frame.wiping.iter().flat_map(|(look, pieces, left)| pieces.iter().filter_map(move |p| shape(p, *look, *left)));
        self.hand_ink = wiping.chain(drawing).collect();
        self.hand_rub = frame.rub.as_ref().map(|(points, left)| (points.iter().map(|p| [p[0] as f32, p[1] as f32]).collect(), *left as f32));
    }

    /// Whether anything is on the board to show: things laid out, a page under it, or strokes drawn by hand. An
    /// empty board, as a replay starts from, has no map.
    fn has_ink(&self) -> bool {
        self.graph.as_ref().is_some_and(|g| !g.nodes.is_empty() || g.has_annotations() || g.underlay().is_some()) || !self.hand_ink.is_empty()
    }

    /// Fit everything: never above actual size, so a small board is not blown up.
    fn fit(&self) -> View {
        let [left, top, right, bottom] = self.insets;
        let (w, h) = (f32::from(self.canvas.size.width), f32::from(self.canvas.size.height));
        let (free_w, free_h) = ((w - left - right).max(1.0), (h - top - bottom).max(1.0));
        let e = &self.extent;
        let bw = (e.x1 - e.x0) as f32 + 120.0;
        let bh = (e.y1 - e.y0) as f32 + 120.0;
        let k = (free_w / bw).min(free_h / bh).min(1.0);
        View { k, x: (e.x0 + e.x1) as f32 / 2.0 - (left + free_w / 2.0) / k, y: (e.y0 + e.y1) as f32 / 2.0 - (top + free_h / 2.0) / k }
    }

    /// The controls float somewhere new: unless the user chose the view, fit the board between them.
    fn set_insets(&mut self, insets: [f32; 4]) {
        if self.insets != insets {
            self.insets = insets;
            // A long board read where the talk is stays there; otherwise the board is fitted between the controls again.
            let reading_long = self.view.is_some_and(|v| v.k >= READABLE_ZOOM) && self.auto_reads() && self.fit().k < READABLE_ZOOM;
            if !self.reading && !reading_long {
                self.glide_from_here();
                self.view = None;
            }
        }
    }

    /// Where the view is going: the one kept, or the fit.
    fn target(&self) -> View {
        self.view.unwrap_or_else(|| self.fit())
    }

    /// The view on screen now: the target, or on the way to it. The scale changes by the same ratio each step
    /// and the centre moves in a straight line, so the board neither swings aside nor overshoots.
    fn shown(&self) -> View {
        let to = self.target();
        let Some((from, started)) = self.glide else { return to };
        let p = started.elapsed().as_secs_f32() / GLIDE.as_secs_f32();
        if p >= 1.0 || from.k <= 0.0 || to.k <= 0.0 {
            return to;
        }
        let e = 1.0 - (1.0 - p).powi(3);
        let (hw, hh) = (f32::from(self.canvas.size.width) / 2.0, f32::from(self.canvas.size.height) / 2.0);
        let centre = |v: View| (v.x + hw / v.k, v.y + hh / v.k);
        let (a, b) = (centre(from), centre(to));
        let k = from.k * (to.k / from.k).powf(e);
        let (cx, cy) = (a.0 + (b.0 - a.0) * e, a.1 + (b.1 - a.1) * e);
        View { k, x: cx - hw / k, y: cy - hh / k }
    }

    fn gliding(&self) -> bool {
        self.glide.is_some_and(|(_, started)| started.elapsed() < GLIDE)
    }

    /// The view is about to change on its own: move there from what is on screen instead of jumping.
    /// Opening a meeting or seeking a replay shows the result at once.
    fn glide_from_here(&mut self) {
        self.glide = (!self.instant).then(|| (self.shown(), Instant::now()));
    }

    /// New content keeps the view while it fits, so the board does not rescale with every line.
    fn follow(&mut self, next: &BoardBounds) {
        // Measured against where the view is going, so a move already under way is not cut short.
        let cur = self.target();
        // What a hand draws is drawn where it is looking, however far the rest of the board reaches: the view does
        // not move from under the pen, nor refit to what it added.
        if std::mem::take(&mut self.by_hand) {
            self.view = Some(cur);
            return;
        }
        let (w, h) = (f32::from(self.canvas.size.width), f32::from(self.canvas.size.height));
        let [left, top, right, bottom] = self.insets;
        let inside = self.extent.x1 > self.extent.x0
            && next.x0 as f32 >= cur.x + left / cur.k
            && next.y0 as f32 >= cur.y + top / cur.k
            && next.x1 as f32 <= cur.x + (w - right) / cur.k
            && next.y1 as f32 <= cur.y + (h - bottom) / cur.k;
        // Someone looking around keeps their view while what is new shows in it, or while they are still
        // moving about; after that, new ink out of sight brings the view back to follow the talk.
        if self.reading {
            // Having moved the view, they no longer ask for the whole board.
            self.overview = false;
            if inside || self.touched.elapsed() < READ_HOLD {
                return;
            }
            self.reading = false;
        }
        let view = if self.auto_reads() { auto_view(cur, inside, self.fit().k, self.changed.as_ref(), self.free()) } else { inside.then_some(cur) };
        if view.map(|v| v.k) != self.view.map(|v| v.k) {
            self.zoomed_at = Instant::now();
        }
        if view.is_none() {
            self.glide_from_here();
        }
        self.view = view;
    }

    /// A meeting just opened, its canvas now sized: a long board (whole below [`READABLE_ZOOM`]) is read where it was
    /// last written rather than shown whole at 7% (a 40-minute meeting, 273 nodes, 2026-12-18). Not once the view was
    /// moved or the whole board asked for, nor in a replay, on an imported page or on the iPad ([`Ink::auto_reads`]).
    fn read_opened(&mut self) {
        if !self.opened || f32::from(self.canvas.size.width) < 1.0 || f32::from(self.canvas.size.height) < 1.0 {
            return;
        }
        self.opened = false;
        if self.view.is_some() || self.reading || self.graph.is_none() {
            return;
        }
        let newest = self.graph.as_ref().and_then(|g| newest_area(g, &self.targets));
        self.view = latest_view(self.auto_reads(), self.fit().k, newest.as_ref(), self.free());
        self.changed = newest;
    }

    /// What search found on this board ([`Workbench::open_found`]), shown once it is laid out on a sized canvas,
    /// readably ([`found_view`]), on the desktop and the iPad alike, before a just opened board is read where it was
    /// last written ([`Ink::read_opened`]), which then leaves it. Not over a view moved by hand since it was asked, a
    /// label being written or a replay; given up when neither it nor its block is laid out. It glows a moment either way.
    fn land_found(&mut self) {
        let Some(sought) = &self.sought else { return };
        if sought.shown.is_some() || f32::from(self.canvas.size.width) < 1.0 || f32::from(self.canvas.size.height) < 1.0 {
            return;
        }
        let Some((id, area)) = found_area(&sought.ids, &self.targets, sought.asked, self.touched).filter(|_| !self.replaying) else {
            self.sought = None;
            return;
        };
        self.opened = false;
        if !self.editing {
            if let Some(view) = found_view(self.target(), area, self.free()) {
                self.glide_from_here();
                self.view = Some(view);
                // Read where it was asked for, as if moved there by hand: new ink does not take it away at once.
                self.reading = true;
                self.overview = false;
                self.zoomed_at = Instant::now();
                self.touched = Instant::now();
            }
        }
        if let Some(sought) = &mut self.sought {
            sought.shown = Some((id, Instant::now()));
        }
    }

    /// What search found, glowing for a moment once shown.
    fn found_glow(&self) -> Option<(Vec<String>, bool)> {
        let (id, since) = self.sought.as_ref()?.shown.as_ref()?;
        (since.elapsed() <= JUMP_SHOWN).then(|| (vec![id.clone()], false))
    }

    /// Whether what glows for search should change: it was shown and does not glow yet, or its moment is over.
    fn found_tick(&mut self) -> bool {
        let Some((_, since)) = self.sought.as_ref().and_then(|s| s.shown.as_ref()) else { return false };
        if since.elapsed() > JUMP_SHOWN {
            self.sought = None;
            return true;
        }
        self.glow.is_none()
    }

    /// Whether the automatic view may read a long board where the talk is rather than fit all of it: on the desktop,
    /// drawing live. Not when the user asked for the whole board, in a replay, on an imported page, or on the iPad.
    fn auto_reads(&self) -> bool {
        !self.overview && !self.replaying && self.page.is_none() && !crate::platform::ipad_layout()
    }

    /// The part of the canvas the controls leave free: left, top, width and height in screen points.
    fn free(&self) -> [f32; 4] {
        let [left, top, right, bottom] = self.insets;
        let (w, h) = (f32::from(self.canvas.size.width), f32::from(self.canvas.size.height));
        [left, top, (w - left - right).max(1.0), (h - top - bottom).max(1.0)]
    }

    /// Zoom around a point on the canvas, as the current app does.
    fn zoom_at(&mut self, at: Point<Pixels>, factor: f32) {
        let at = [f32::from(at.x) - f32::from(self.canvas.origin.x), f32::from(at.y) - f32::from(self.canvas.origin.y)];
        self.view = Some(zoomed(self.shown(), at, factor));
        self.reading = true;
        self.glide = None;
        self.zoomed_at = Instant::now();
        self.touched = Instant::now();
    }

    /// Whether the view was moved off the board's ink, so there is something to go back to: none on a board
    /// with nothing drawn yet, nor while all of it is still in view.
    fn away_from_latest(&self) -> bool {
        let e = &self.extent;
        if !self.reading || e.x1 <= e.x0 || e.y1 <= e.y0 || !self.has_ink() {
            return false;
        }
        let [x0, y0, x1, y1] = self.visible();
        !(e.x0 as f32 >= x0 && e.y0 as f32 >= y0 && e.x1 as f32 <= x1 && e.y1 as f32 <= y1)
    }

    /// Whether the latest can be read by hand here: on the desktop and the iPad alike, not in a replay nor on an imported
    /// page, which are shown whole.
    fn reads_by_hand(&self) -> bool {
        !self.replaying && self.page.is_none()
    }

    /// A long board shown whole, too small to read, where the latest could be read by hand ([`offers_back`]).
    fn long_shown_whole(&self) -> bool {
        let e = &self.extent;
        let whole = self.view.is_none() && !self.reading && e.x1 > e.x0 && e.y1 > e.y0;
        offers_back(false, whole, self.fit().k, self.reads_by_hand(), || self.latest_area().is_some())
    }

    /// What was last written: this update's, or with none recorded, the newest nodes ([`Ink::newest`]).
    fn latest_area(&self) -> Option<Changed> {
        self.changed.or_else(|| *self.newest.get_or_init(|| self.graph.as_ref().and_then(|g| newest_area(g, &self.targets))))
    }

    /// "Back to the latest", tapped: what was last written, readably, on a long board, on the desktop and the iPad, even
    /// when shown whole by Fit (0.37: 683 lines, 19%, and no way back but zooming in first); the whole board where that
    /// reads. What was last written is this update's, or, with none (a reply that changed nothing, a tidy, a page turned),
    /// the newest few nodes, found only now. Only asked for: following the talk goes on as it always did, and the iPad
    /// is not zoomed by itself.
    fn back_to_latest(&mut self) {
        let latest = self.latest_area();
        self.glide_from_here();
        self.reading = false;
        self.overview = false;
        self.view = latest_view(self.reads_by_hand(), self.fit().k, latest.as_ref(), self.free());
        self.zoomed_at = Instant::now();
    }

    /// Back to the latest: the whole board, or on a long one drawn live, what was last written, readably, at once rather
    /// than the whole board shrunk until the next line (2026-12-18: 186% to 12% for a minute).
    fn show_latest(&mut self) {
        self.glide_from_here();
        self.reading = false;
        self.overview = false;
        self.view = latest_view(self.auto_reads(), self.fit().k, self.changed.as_ref(), self.free());
        self.zoomed_at = Instant::now();
    }

    /// The whole board, however small, until the user moves the view (Fit, Ctrl+0).
    fn show_whole(&mut self) {
        self.glide_from_here();
        self.reading = false;
        self.overview = true;
        self.view = None;
        self.zoomed_at = Instant::now();
    }

    /// The board area visible now.
    fn visible(&self) -> Area {
        let v = self.shown();
        let (w, h) = (f32::from(self.canvas.size.width), f32::from(self.canvas.size.height));
        [v.x, v.y, v.x + w / v.k, v.y + h / v.k]
    }

    /// Everything on the board, with a little room around it.
    fn content(&self) -> Area {
        let e = &self.extent;
        [e.x0 as f32 - MAP_MARGIN, e.y0 as f32 - MAP_MARGIN, e.x1 as f32 + MAP_MARGIN, e.y1 as f32 + MAP_MARGIN]
    }

    /// Bring the map out or put it away. Out, it keeps its own small rendering of the finished ink, since the
    /// board's textures shrunk that far would break thin strokes into dots.
    fn set_map(&mut self, on: bool) {
        if on && self.mini.is_none() {
            self.mini = Some(Tier::new(self.map_level()));
            self.remake_mini();
        } else if !on {
            if let Some(tier) = self.mini.take() {
                self.retired.extend(tier.release());
            }
            self.map = None;
            self.map_drag = false;
        }
    }

    /// The sharpness the map's rendering needs: the scale the whole board has on it, in half-octave steps so
    /// that a growing board is rendered again only now and then.
    fn map_level(&self) -> f32 {
        let c = self.content();
        let k = (MAP_W / (c[2] - c[0]).max(1.0)).min(MAP_H / (c[3] - c[1]).max(1.0));
        let steps = ((k * self.dpr).clamp(1.0 / 64.0, 1.0).log2() * 2.0).ceil();
        2.0_f32.powf(steps / 2.0)
    }

    /// Render the map's ink again from the finished strokes, when what is on the board was replaced.
    fn remake_mini(&mut self) {
        self.remake_float();
        let Some(old) = self.mini.take() else { return };
        self.retired.extend(old.release());
        let mut tier = Tier::new(self.map_level());
        for stroke in &self.finished {
            tier.fill(stroke);
        }
        self.mini = Some(tier);
    }

    /// What lies under the ink on a small picture of the board (the map, the floating window): the imported page,
    /// shrunk for it, and the pictures on clip cards, with the board's origin at `origin` and `k` screen pixels per
    /// board unit.
    fn paint_backdrop(&self, window: &mut Window, origin: Point<Pixels>, k: f32, bounds: Bounds<Pixels>) {
        let page = self.page.as_ref().map(|(_, w, h)| (*w, *h)).zip(self.page_small.clone()).filter(|_| self.graph.as_ref().is_some_and(|g| g.underlay().is_some()));
        if let Some(((page_w, page_h), image)) = page {
            let area = Bounds::new(origin, size(px(page_w * k), px(page_h * k)));
            let _ = window.paint_image(area, area, gpui_kit::Corners::default(), image, 0, false);
        }
        // Clip cards show their pictures here too, as on the board.
        for (card, clip) in &self.clips {
            let src = if clip.src.is_empty() { self.page_src.as_ref() } else { Some(&clip.src) };
            let Some(Some(image)) = src.and_then(|src| self.clip_images.get(src).cloned()) else { continue };
            let at = |x: f64, y: f64| origin + point(px(x as f32 * k), px(y as f32 * k));
            let card_area = Bounds::new(at(card.x, card.y), size(px(card.w as f32 * k), px(card.h as f32 * k)));
            let scale = card.w / clip.w;
            let whole = Bounds::new(at(card.x - clip.x * scale, card.y - clip.y * scale), size(px((clip.pw * scale) as f32 * k), px((clip.ph * scale) as f32 * k)));
            window.with_content_mask(Some(gpui_kit::ContentMask { bounds: card_area.intersect(&bounds) }), |window| {
                let _ = window.paint_image(whole, whole, gpui_kit::Corners::default(), image, 0, false);
            });
        }
    }

    /// The board grew or shrank past what the map's rendering was made for: make it again at the new size.
    fn keep_mini(&mut self) {
        if self.mini.as_ref().is_some_and(|tier| tier.level != self.map_level()) {
            self.remake_mini();
        }
    }

    /// Move the view so that the point of the map under the pointer is in its middle, keeping the zoom. The
    /// middle stays on the board's content, so the view cannot be dragged away from all of it.
    fn look_from_map(&mut self, at: Point<Pixels>) {
        let Some(([ox, oy], km)) = self.map.filter(|(_, km)| *km > 0.0) else { return };
        let c = self.content();
        let x = ((f32::from(at.x) - ox) / km).clamp(c[0], c[2]);
        let y = ((f32::from(at.y) - oy) / km).clamp(c[1], c[3]);
        let k = self.shown().k;
        let (w, h) = (f32::from(self.canvas.size.width), f32::from(self.canvas.size.height));
        self.view = Some(View { k, x: x - w / (2.0 * k), y: y - h / (2.0 * k) });
        self.reading = true;
        self.glide = None;
        self.zoomed_at = Instant::now();
        self.touched = Instant::now();
    }

    /// Render finished ink at the sharpness this view needs, off the UI thread. Until it arrives
    /// the existing textures stretch, so zooming and panning never wait for the rasterizer.
    fn maintain_sharpness(&mut self) {
        if let Some(rx) = &self.rebuilding {
            let Ok(done) = rx.try_recv() else { return };
            self.rebuilding = None;
            if done.generation == self.generation {
                let mut tier = done.tier;
                for stroke in &self.finished[done.covers..] {
                    if done.cover.is_none_or(|c| meets(stroke.area, c)) {
                        tier.fill(stroke);
                    }
                }
                if let Some(cover) = done.cover {
                    self.retire_detail();
                    self.detail = Some((tier, cover));
                } else {
                    let old = std::mem::replace(&mut self.base, tier);
                    self.retired.extend(old.release());
                }
                if let Some(test) = &mut self.zoom_test {
                    test.rebuilds.push(done.ms);
                }
            }
        }
        // Not while the view is still moving: the next frame would want a different sharpness.
        if self.zoomed_at.elapsed() < RERASTER_AFTER || self.gliding() {
            return;
        }
        let k = self.shown().k;
        let base_wanted = raster_level(k.min(self.fit().k), self.dpr);
        let wanted = raster_level(k, self.dpr);
        let job = if base_wanted != self.base.level {
            Some((base_wanted, None))
        } else if wanted <= self.base.level {
            self.retire_detail();
            None
        } else {
            let view = self.visible();
            let current = self.detail.as_ref().is_some_and(|(t, cover)| t.level == wanted && inside(view, *cover));
            // One screen of margin on every side, so a short pan is already sharp.
            let (w, h) = (view[2] - view[0], view[3] - view[1]);
            (!current).then_some((wanted, Some([view[0] - w, view[1] - h, view[2] + w, view[3] + h])))
        };
        let Some((level, cover)) = job else { return };
        let strokes = self.finished.clone();
        let generation = self.generation;
        let (tx, rx) = channel();
        self.rebuilding = Some(rx);
        std::thread::spawn(move || {
            let started = Instant::now();
            let mut tier = Tier::new(level);
            for s in &strokes {
                if cover.is_none_or(|c: Area| meets(s.area, c)) {
                    tier.fill(s);
                }
            }
            let _ = tx.send(Rebuilt { tier, cover, covers: strokes.len(), generation, ms: started.elapsed().as_millis() });
        });
    }

    /// During a zoom test, says what each slow frame was doing, so a stall can be attributed.
    fn note_frame(&mut self, paint: Duration, uploads_before: usize) {
        // A seek or a new board can replace the textures in the middle of a frame, starting their count again.
        let uploads = (self.base.uploads() + self.detail.as_ref().map_or(0, |(t, _)| t.uploads())).saturating_sub(uploads_before);
        let k = self.shown().k;
        let detail = self.detail.is_some();
        let rebuilding = self.rebuilding.is_some();
        let Some(test) = &mut self.zoom_test else { return };
        let gap = test.frames.last().copied().unwrap_or(0.0);
        if gap > 50.0 || paint.as_millis() > 20 {
            eprintln!("slow frame: gap {gap:.0} ms, paint {} ms, uploads {uploads}, k {k:.2}, detail {detail}, rebuilding {rebuilding}", paint.as_millis());
        }
    }

    /// Advance the scripted sweep by one frame; returns true while it is running. It pauses at
    /// each extreme, because the sharper textures are only built once the view stops moving.
    fn sweep(&mut self) -> bool {
        if !self.queue.is_empty() {
            return false;
        }
        let k_fit = self.fit().k;
        let Some(test) = &mut self.zoom_test else { return false };
        let now = Instant::now();
        let started = *test.started.get_or_insert(now);
        if test.base == 0.0 {
            test.base = k_fit;
        }
        if let Some(last) = test.last.replace(now) {
            test.frames.push((now - last).as_secs_f32() * 1000.0);
        }
        let t = (now - started).as_secs_f32();
        let base = test.base;
        let ease = |from: f32, to: f32, p: f32| from * (to / from).powf(p.clamp(0.0, 1.0));
        // In to 4x, hold, pan across the board, hold, out to the minimum, hold, back to the fit.
        let (k, pan, moving) = match t {
            t if t < 2.0 => (ease(base, MAX_ZOOM, t / 2.0), 0.0, true),
            t if t < 3.0 => (MAX_ZOOM, 0.0, false),
            t if t < 6.0 => (MAX_ZOOM, (t - 3.0) * 800.0, false),
            t if t < 7.0 => (MAX_ZOOM, 2400.0, false),
            t if t < 9.0 => (ease(MAX_ZOOM, MIN_ZOOM, (t - 7.0) / 2.0), 0.0, true),
            t if t < 10.0 => (MIN_ZOOM, 0.0, false),
            t if t < 12.0 => (ease(MIN_ZOOM, base, (t - 10.0) / 2.0), 0.0, true),
            _ => (base, 0.0, false),
        };
        test.peak_rss = test.peak_rss.max(rss_mb());
        if t > 12.5 {
            let mut f = std::mem::take(&mut test.frames);
            f.sort_by(f32::total_cmp);
            let q = |p: f32| f[((f.len() - 1) as f32 * p) as usize];
            println!(
                "{{\"zoom_test\":true,\"strokes\":{},\"frames\":{},\"frame_p50\":{:.2},\"frame_p95\":{:.2},\"frame_p99\":{:.2},\"frame_max\":{:.1},\"rebuilds_ms\":{:?},\"peak_rss_mb\":{}}}",
                self.finished.len(), f.len(), q(0.5), q(0.95), q(0.99), f[f.len() - 1], test.rebuilds, test.peak_rss,
            );
            std::process::exit(0);
        }
        let e = &self.extent;
        let (w, h) = (f32::from(self.canvas.size.width), f32::from(self.canvas.size.height));
        self.view = Some(View { k, x: (e.x0 + e.x1) as f32 / 2.0 - w / (2.0 * k) + pan / k, y: (e.y0 + e.y1) as f32 / 2.0 - h / (2.0 * k) });
        self.reading = true;
        if moving {
            self.zoomed_at = now;
        }
        true
    }

    fn advance(&mut self) {
        if !self.sliding.is_empty() && (self.instant || self.slide_left().is_none()) {
            self.settle_slides();
        }
        if self.queue.is_empty() {
            self.instant = false;
        }
        let now = Instant::now();
        // The view gets there first, then the pen writes, so new ink is never started off screen.
        if self.gliding() && !self.instant {
            self.last = Some(now);
            return;
        }
        let dt = self.last.replace(now).map_or(0.016, |l| (now - l).as_secs_f32()).min(0.1);
        // Time to spend this frame, and the pen's speed for what is waiting.
        let mut budget = if self.instant { f32::MAX } else { dt * self.pace };
        let waiting: f32 = self.queue.iter().map(|q| q.inked.length).sum::<f32>() - self.queue.front().map_or(0.0, |q| q.inked.length * self.live);
        let speed = PEN_PX_PER_SECOND.max(waiting / PEN_BACKLOG);
        while budget > 0.0 {
            let Some(front) = self.queue.front() else { break };
            let (id, length) = (front.batch, front.inked.length);
            if let Some(t) = self.timings.iter_mut().find(|t| t.id == id && t.first_ink.is_none()) {
                t.first_ink = Some(now);
            }
            let rate = if front.alone { speed.min(length / MARK_SECONDS).max(1.0) } else { speed };
            let left = length * (1.0 - self.live) / rate;
            if left > budget {
                self.live += budget * rate / length.max(0.01);
                return;
            }
            budget -= left;
            self.live = 0.0;
            let done = self.queue.pop_front().expect("front exists");
            let shape = outline(&done.inked, 1.0);
            self.bake(Arc::new(Stroke { key: done.key, area: area_of(&shape), shape, style: done.style }));
            if !self.queue.iter().any(|q| q.batch == done.batch) {
                self.report(done.batch, now);
            }
        }
    }

    /// Put a finished stroke on the textures.
    fn bake(&mut self, stroke: Arc<Stroke>) {
        self.base.fill(&stroke);
        if let Some(mini) = &mut self.mini {
            mini.fill(&stroke);
        }
        if let Some(tier) = &mut self.float {
            tier.fill(&stroke);
        }
        if let Some((tier, cover)) = &mut self.detail {
            if meets(stroke.area, *cover) {
                tier.fill(&stroke);
            }
        }
        self.finished.push(stroke);
    }

    /// Ink that has slid into place joins the textures.
    fn settle_slides(&mut self) {
        for (stroke, _) in std::mem::take(&mut self.sliding) {
            self.bake(stroke);
        }
    }

    /// How far back sliding ink still is, eased out; None once it has arrived.
    fn slide_left(&self) -> Option<f32> {
        let k = self.slide_started.elapsed().as_secs_f32() / SLIDE.as_secs_f32();
        (!self.sliding.is_empty() && k < 1.0).then(|| (1.0 - k).powi(3))
    }

    fn report(&mut self, id: u64, now: Instant) {
        let Some(i) = self.timings.iter().position(|t| t.id == id) else { return };
        let t = self.timings.remove(i);
        if !self.tells {
            return;
        }
        let first = t.first_ink.unwrap_or(now);
        println!(
            "{{\"line\":{},\"batch\":{},\"asr_ms\":{},\"llm_ms\":{},\"to_board_ms\":{},\"to_first_ink_ms\":{},\"to_done_ms\":{},\"ui_delay_ms\":{},\"strokes\":{}}}",
            serde_json::Value::from(t.text),
            t.batch,
            t.asr_ms.map_or("null".to_string(), |v| v.to_string()),
            t.llm_ms,
            (t.arrived - t.ended).as_millis(),
            (first - t.ended).as_millis(),
            (now - t.ended).as_millis(),
            (first - t.arrived).as_millis(),
            t.strokes,
        );
    }
}

/// The map of the board, picked up by its grip. Nothing follows the pointer but the map itself.
#[derive(Clone)]
struct MapGrab;

impl Render for MapGrab {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        gpui_kit::Empty
    }
}

#[derive(Clone, Debug, PartialEq)]
enum SaveState {
    Idle,
    Dirty,
    Saving,
    Saved,
    Failed(String),
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Panel {
    Transcript,
    Library,
    Summary,
    Export,
    Import,
    Speakers,
    Settings,
    Share,
    /// Export diagnostic bundle (#360).
    Diagnostics,
}

impl Panel {
    /// Whether the panel is used alongside the board, so it lives in the side; the rest cover the board.
    fn beside_board(self) -> bool {
        matches!(self, Panel::Transcript | Panel::Summary | Panel::Speakers)
    }
}

/// The side panel as a launch and every meeting put on screen (new, opened, imported, switched to) start it: out, on
/// the transcript. A page covering the board (the meetings, Settings) stays; the side behind it is out on the
/// transcript when the board shows again. Put away or on the summary or the speakers for the last meeting lasts only
/// as long as that meeting is open; nothing of it is kept between runs.
fn side_at_start(page: Panel) -> (Panel, bool) {
    (if page.beside_board() { Panel::Transcript } else { page }, true)
}

/// The meeting search worker, and what it has said.
struct MeetingSearch {
    jobs: std::sync::mpsc::Sender<alcyo_search::service::Job>,
    events: Receiver<alcyo_search::service::Event>,
    /// Meetings looked at in the current round of indexing, of how many.
    indexing: Option<(usize, usize)>,
    /// Most meetings had no index when search started, so this round builds them all and takes a while: the
    /// board says so until it is done. With how many meetings there are.
    building: Option<usize>,
    /// Indexing is held while listening, when the CPU is for hearing and the board.
    held: bool,
    /// The query asked last, its ticket, and when it was typed, so a query waits for typing to pause.
    asked: String,
    typed_at: Option<Instant>,
    ticket: u64,
    /// A question has been asked and its answer has not come back yet.
    asking: bool,
    hits: Vec<alcyo_search::service::Found>,
    /// Meetings saved since they were last indexed, with when. Each is indexed again a while after its last
    /// save, and never while listening.
    saved: HashMap<String, Instant>,
    error: Option<String>,
    /// The board's guard against repeats uses the search model while this lives (alcyo_agent::semantic).
    _guard: BoardGuard,
}

/// The search model lent to the board's guard, taken back when meeting search stops: its worker, and the model
/// with it, would otherwise live on through the guard's handle.
struct BoardGuard(Option<u64>);

impl Drop for BoardGuard {
    fn drop(&mut self) {
        if let Some(token) = self.0 {
            alcyo_agent::semantic::uninstall(token);
        }
    }
}

/// How long the board's guard waits for the search model; past it the reply is written as the model gave it.
const BOARD_EMBED_WAIT: Duration = Duration::from_secs(3);

/// How long typing must pause before a query is asked, and a save before the meeting is indexed again.
const QUERY_AFTER: Duration = Duration::from_millis(350);
const REINDEX_AFTER: Duration = Duration::from_secs(10);

/// What the board model is doing. Kept as a state and put in words when shown, so it follows the
/// interface language; once the model is ready there is nothing to say.
#[derive(Clone, Copy, Debug, PartialEq)]
enum ModelStatus {
    Quiet,
    Starting,
    Loading,
    NoModel,
    /// The local model was started and did not come up: no longer loading, and the way to fix it is offered.
    Failed,
}

impl ModelStatus {
    fn text(self) -> Option<&'static str> {
        match self {
            ModelStatus::Quiet => None,
            ModelStatus::Starting => Some(t("starting")),
            ModelStatus::Loading => Some(t("loading-the-board-model")),
            ModelStatus::NoModel => Some(t("choose-a-board-model-to")),
            ModelStatus::Failed => Some(t("board-model-did-not-start")),
        }
    }

    /// Retry was asked for: a model that did not start is starting again, not in use, until the agent says.
    fn retried(self) -> ModelStatus {
        if self == ModelStatus::Failed {
            ModelStatus::Starting
        } else {
            self
        }
    }

    /// Where the status goes on word from the agent. A start that failed stops it saying the model is loading,
    /// which it otherwise said until the next line was drawn.
    fn after(self, update: &Update) -> ModelStatus {
        match update {
            Update::Loading => ModelStatus::Loading,
            Update::Ready | Update::Drawn { .. } => ModelStatus::Quiet,
            Update::NoModel => ModelStatus::NoModel,
            Update::Failed { message, .. } if alcyo_agent::no_model(message) => ModelStatus::NoModel,
            Update::StartFailed(_) => ModelStatus::Failed,
            // The first start went wrong some other way, before anything came up.
            Update::Broken(_) if matches!(self, ModelStatus::Starting | ModelStatus::Loading) => ModelStatus::Failed,
            _ => self,
        }
    }
}

/// The id of the settings page's scrolling body: one for each tab, and one for a scene's own page, as the iPad's sheet
/// names its pages. Its scroll is kept by the id, so with one id for all a tab opened where another was left, Speech
/// at its glossary after General was scrolled to Shouji's sample; now each opens at its top, by whichever way it is
/// opened, and keeps its own place while it is the one shown.
fn settings_page_id(tab: SettingsTab, scene: Option<alcyo_agent::scene::Scene>) -> String {
    match scene.filter(|_| tab == SettingsTab::Scenes) {
        Some(scene) => format!("settings-page-body-scene-{}", scene.id()),
        None => format!("settings-page-body-{}", tab as u8),
    }
}

/// The parts of the settings page.
#[derive(Clone, Copy, PartialEq)]
enum SettingsTab {
    Model,
    Speech,
    General,
    Storage,
    Shortcuts,
    About,
    /// Saved people (round 8).
    People,
    /// Scene packs (#389).
    Scenes,
}

/// What reads text in a picture on this computer: llama-server, a local model that can see, and its add-on.
#[derive(Clone)]
struct Vision {
    binaries: PathBuf,
    model: PathBuf,
    projector: PathBuf,
}

enum ImportSource {
    File(PathBuf),
    Arxiv(String),
    /// An image, with the local model and add-on that will read it.
    Image { path: PathBuf, binaries: PathBuf, model: PathBuf, projector: PathBuf },
}

/// A file read and ready. Nothing joins a meeting until a place for it is chosen.
struct ImportPreview {
    name: String,
    pages: Vec<NewPage>,
    title: Option<String>,
    /// What goes in the transcript.
    note: alcyo_meetings::Note,
    /// What was left out or is worth knowing.
    details: Vec<String>,
    /// What the file is good for in the meeting, shown before choosing where it goes.
    ready: String,
}

enum ImportUpdate {
    Progress(String),
    Finished(Result<ImportPreview, String>),
}

enum ImportState {
    Idle,
    Reading { progress: String, cancel: Arc<AtomicBool>, updates: Receiver<ImportUpdate> },
    Ready(ImportPreview),
    Failed(String),
    /// An image is waiting for the add-on that lets the local model read it.
    NeedsVision { path: PathBuf, add_on: Model },
}

/// A replay on screen. It only moves the ink: the meeting itself is not touched, so leaving puts
/// everything back.
struct Replaying {
    player: Player,
    /// Every board's steps as the meeting took them, each with its board, so the replay turns as it did.
    timeline: Vec<(usize, serde_json::Value)>,
    /// The timeline's steps alone, which time the replay.
    steps: Vec<serde_json::Value>,
    /// The board the replay is showing.
    shown: usize,
    /// Where things were placed, and how the board was being viewed, before it began.
    memory: serde_json::Value,
    /// Where each board keeps its things, by board, read once as the replay began ([`replay_layouts`]): each step
    /// starts from there, so a column pushed down by a long formula comes back once it is gone, as when jumped to.
    kept: Vec<StableLayout>,
    view: (Option<View>, bool),
    next_at: Instant,
    /// Where the progress track was last drawn, to turn a press on it into a step.
    track: Rc<std::cell::Cell<Bounds<Pixels>>>,
    /// The track is held, and the replay follows the pointer along it.
    held: bool,
    /// The meeting's kept sound, once read: the replay then runs on its clock, in real time.
    sound: Option<Sound>,
    /// The sound is still being read, and the replay waits for it.
    hearing: bool,
    /// The tool that was in hand when it began, put down for the replay and taken up again after.
    tools: Tools,
    /// What a hand is still doing in the step last shown: drawing a stroke, or rubbing strokes out.
    hand: Option<HandPlaying>,
}

/// A step of what a hand did, being played: the board shows it settled and the hand's work is drawn over it, frame
/// by frame, until it is done and joins the board.
struct HandPlaying {
    /// The step's place in the timeline.
    step: usize,
    play: alcyo_board::hand::Play,
    /// The board once it is done.
    after: Graph,
    /// How far into it, in ms at 1×. Without sound the frames move it on while the replay plays; with sound it
    /// follows the sound.
    ms: f64,
    last: Instant,
    /// Without sound: the replay is playing, so the hand moves on. Kept apart from the player's own, which
    /// stops at the last step while its hand still has work to do.
    going: bool,
}

/// Which tool is in hand on the board: marking with which marker, circling, or cropping.
#[derive(Clone, Copy)]
struct Tools {
    marking: bool,
    mark_tool: &'static str,
    circling: bool,
    cropping: bool,
}

/// A replay's sound, and where each of its steps falls in it.
struct Sound {
    player: alcyo_audio::play::Player,
    /// When each step happened, in seconds into the sound.
    times: Vec<f64>,
    /// When each transcript line was said, in seconds into the sound, so the transcript follows the sound
    /// even where nothing was drawn.
    lines: Vec<Option<f64>>,
    /// Its pieces' starts and lengths in ms, to find where each line was said in it.
    pieces: Vec<(f64, f64)>,
    /// Who spoke over each bar of the track, worked out again only when the meeting or the track's width changes.
    voices: Rc<std::cell::RefCell<VoiceTrack>>,
    /// How loud the sound is along its length, from 0 to 1, for the track.
    peaks: Rc<Vec<f32>>,
}

/// Who spoke when along a replay's sound, kept between frames: each line's stretch with its speaker's place
/// among the speakers, as of a change count of the meeting, and each bar's speaker for a number of bars.
#[derive(Default)]
struct VoiceTrack {
    changes: Option<u64>,
    voices: Vec<(f64, f64, usize)>,
    bars: Option<(usize, Rc<Vec<Option<usize>>>)>,
}

impl VoiceTrack {
    /// Each of `count` bars' speaker, for a sound `seconds` long.
    fn bars(&mut self, count: usize, seconds: f64) -> Rc<Vec<Option<usize>>> {
        match &self.bars {
            Some((n, bars)) if *n == count => bars.clone(),
            _ => {
                let bars = Rc::new(bar_speakers(&self.voices, count, seconds));
                self.bars = Some((count, bars.clone()));
                bars
            }
        }
    }
}

impl Sound {
    /// Where a step happened: the start for the empty board.
    fn time_of(&self, at: usize) -> f64 {
        at.checked_sub(1).and_then(|i| self.times.get(i)).copied().unwrap_or(0.0)
    }
}

/// How long the Settings sample of the hand takes to write.
const HAND_SAMPLE_WRITING: Duration = Duration::from_millis(1400);
/// Shouji's license, the SIL Open Font License with what was adapted from Yozai, shown in Settings beside the
/// choice: the packages carry it as a file too, but an iPad's user cannot open those.
const SHOUJI_LICENSE: &str = include_str!("../../../assets/licenses/handwritten-shouji-OFL.txt");

/// The sample's topic and two points, in the interface's language; the board's own marks around them stay as they
/// are. The pen does not write every script yet; then the hand is shown in English. The choice it shows is of the
/// Chinese hand, standard or Shouji, so there is always some Chinese to see it in: in English, the first point, which
/// shows first where the sample is cut short.
fn sample_words(glyphs: &mut Glyphs) -> [&'static str; 3] {
    let mut words = [t("sample-title"), t("sample-first-point"), t("sample-second-point")];
    if words.iter().flat_map(|s| s.chars()).any(|c| !c.is_whitespace() && glyphs.get(c).is_none()) {
        words = ["Weekly sync", "ship the beta on Friday", "ask Mia about the docs"];
    }
    let han = |s: &str| s.chars().any(|c| ('\u{3400}'..='\u{9fff}').contains(&c));
    if !words.iter().any(|s| han(s)) {
        words[1] = "周五前把会议板书发给大家";
    }
    words
}

/// A topic and a point under it, laid out and written as the board writes them, moved to start at (0, 0);
/// with how wide and tall they are.
fn hand_sample(glyphs: &mut Glyphs) -> (Vec<Inked>, f32, f32) {
    let mut g = Graph::default();
    let [title, first, second] = sample_words(glyphs);
    g.apply(&parse_ops(&format!("T 「{title}」\nL 「{title}」 「{first}」\nL 「{title}」 「{second}」")));
    let laid = StableLayout::default().layout(&g, &mut first_diagram);
    let (pieces, _) = compose(&g, &laid, glyphs);
    let mut strokes: Vec<Inked> = pieces
        .iter()
        .flat_map(|piece| {
            let mut r = Rng::new(&piece.seed);
            piece.lines.iter().map(move |line| line.inked(&mut r)).collect::<Vec<_>>()
        })
        .collect();
    let pad = 6.0;
    let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for p in strokes.iter().flat_map(|s| s.center.iter()) {
        (x0, y0, x1, y1) = (x0.min(p[0]), y0.min(p[1]), x1.max(p[0]), y1.max(p[1]));
    }
    if x0 > x1 {
        return (strokes, 1.0, 1.0);
    }
    for s in &mut strokes {
        for p in &mut s.center {
            p[0] += pad - x0;
            p[1] += pad - y0;
        }
    }
    (strokes, x1 - x0 + 2.0 * pad, y1 - y0 + 2.0 * pad)
}

/// A meeting's sound: its samples, its pieces' starts and lengths in ms, and its loudness along it.
type ReadSound = (Vec<f32>, Vec<(f64, f64)>, Vec<f32>);

/// A meeting's kept sound read from its files and laid end to end, with each piece's start and length in ms,
/// and how loud it is along its length.
fn read_sound(files: Vec<(Option<PathBuf>, f64, f64)>, hushed: Vec<(f64, f64)>) -> Result<ReadSound> {
    let (mut samples, pieces) = alcyo_audio::keep::read_pieces(&files);
    // What was said over a circle was a command, not the meeting: silent in the replay.
    alcyo_audio::keep::hush(&mut samples, &pieces, &hushed);
    if samples.is_empty() {
        anyhow::bail!("the meeting's sound is empty");
    }
    // The loudest moment in each of many short stretches, eased so quiet speech still shows.
    const STRETCHES: usize = 1200;
    let size = samples.len().div_ceil(STRETCHES).max(1);
    let mut peaks: Vec<f32> = samples.chunks(size).map(|c| c.iter().fold(0.0f32, |m, v| m.max(v.abs()))).collect();
    let loudest = peaks.iter().copied().fold(0.0f32, f32::max).max(1e-4);
    for p in &mut peaks {
        *p = (*p / loudest).sqrt();
    }
    Ok((samples, pieces, peaks))
}

#[derive(Debug, PartialEq)]
enum Exported {
    Saved { path: PathBuf, text_left_out: bool },
    Failed(String),
}

/// Where a save panel's answer for a file ending in `.{extension}` is written, and whether the app holds the place
/// there ([`alcyo_export::target_for`]); or what to say when nothing is written: a name the app added an extension to
/// is never taken from a file already there, which the panel did not ask about.
fn export_target(chosen: PathBuf, extension: &str) -> Result<(PathBuf, bool), String> {
    match alcyo_export::target_for(chosen, extension) {
        Ok(alcyo_export::Target::Chosen(path)) => Ok((path, false)),
        Ok(alcyo_export::Target::Claimed(path)) => Ok((path, true)),
        Ok(alcyo_export::Target::Taken(path)) => Err(crate::ta!("export-file-taken", file = path.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned()))),
        Err(error) => Err(format!("{error:#}")),
    }
}

/// The place held for an export that failed is let go: the empty file the app made there, nothing else.
fn let_go(path: &std::path::Path) {
    if std::fs::symlink_metadata(path).is_ok_and(|m| m.is_file() && m.len() == 0) {
        let _ = std::fs::remove_file(path);
    }
}

/// What an export finished in the background comes to: said, and shared, only where it was begun, `made_for` and
/// `shown` being [`Pipeline::meeting_heard`] then and now. Once another meeting was shown, even this one again, it is
/// not: its file stays where it was written.
fn landed(made_for: u64, shown: u64, result: Option<Exported>) -> Option<Exported> {
    result.filter(|_| made_for == shown)
}

/// A summary being written on another thread.
struct SummaryJob {
    cancel: Arc<AtomicBool>,
    updates: Receiver<SummaryUpdate>,
    /// What it is being made from, stored with the result.
    source: String,
    /// Text already there, or edited meanwhile, is never overwritten without asking.
    had_text: bool,
    edits: u64,
    step: Option<(usize, usize)>,
}

enum SummaryUpdate {
    Step(usize, usize),
    Finished(Result<String, String>),
}

#[derive(Default)]
struct ParsedSummary {
    source: String,
    blocks: Vec<Block>,
}

impl ParsedSummary {
    fn update(&mut self, text: &str) {
        if self.source != text {
            self.blocks = summary::blocks(text);
            self.source = text.to_owned();
        }
    }
}

struct SummaryPanel {
    editor: Entity<TextareaState>,
    reading: ParsedSummary,
    proposed: ParsedSummary,
    editing: bool,
    job: Option<SummaryJob>,
    /// A generated draft waiting for the choice to replace or keep. Text, then its source.
    draft: Option<(String, String)>,
    /// When the draft was written, in milliseconds since 1970: noted with it if it is used.
    draft_written: Option<i64>,
    /// What "undo" brings back after deleting: the text, its source, and when it was written.
    cleared: Option<(String, Option<String>, Option<i64>)>,
    edits: u64,
    note: Option<String>,
    /// The fingerprint of the meeting now: meeting, its change count, then the value.
    current: Option<(String, u64, String)>,
}

impl SummaryPanel {
    fn reset(&mut self) {
        if let Some(job) = self.job.take() {
            job.cancel.store(true, Ordering::Relaxed);
        }
        self.editing = false;
        self.draft = None;
        self.reading = ParsedSummary::default();
        self.proposed = ParsedSummary::default();
        self.cleared = None;
        self.note = None;
        self.edits += 1;
    }
}

#[derive(Clone)]
enum UpdateState {
    Idle,
    Checking,
    UpToDate,
    Available(Release),
    Installing { release: Release, progress: Option<Progress> },
    /// Installed; the next start runs it. Never restarted unasked, as a meeting may be under way.
    ReadyToRestart(Release),
    Failed(String),
}

/// What the title bar's update chip does when clicked.
#[derive(Clone, Copy, Debug, PartialEq)]
enum ChipAction {
    Install,
    /// Downloading, verifying or installing: shown, not clickable, so nothing starts twice or restarts early.
    Wait,
    Restart,
    /// An install or restart the user asked for did not finish: Settings › About says why and can try again.
    Details,
}

/// The title bar's update chip, where there is one: its words and what a click does. It stays in place from the
/// offer to the restart, with how far the download is, and after a failed install or restart (`install_failed`)
/// it leads to the details; a check failing, asked for or not, puts nothing there. Never the raw error.
fn update_chip(state: &UpdateState, install_failed: bool) -> Option<(String, ChipAction)> {
    match state {
        UpdateState::Available(release) => Some((ta!("update-to-version", version = release.version.to_string()), ChipAction::Install)),
        UpdateState::Installing { progress: None, .. } => Some((t("starting").to_string(), ChipAction::Wait)),
        UpdateState::Installing { progress: Some(p), .. } if p.total == 0 => Some((t("starting").to_string(), ChipAction::Wait)),
        UpdateState::Installing { progress: Some(p), .. } if p.done >= p.total => Some((t("verifying-and-installing").to_string(), ChipAction::Wait)),
        // Short of 100 until the whole package is in: it is verified after.
        UpdateState::Installing { progress: Some(p), .. } => {
            let percent = (p.done.saturating_mul(100) / p.total).min(99);
            Some((ta!("updating-percent", percent = percent.to_string()), ChipAction::Wait))
        }
        UpdateState::ReadyToRestart(_) => Some((t("restart-to-update").to_string(), ChipAction::Restart)),
        UpdateState::Failed(_) if install_failed => Some((t("update-failed").to_string(), ChipAction::Details)),
        _ => None,
    }
}

enum UpdateEvent {
    Checked(Result<Option<Release>, String>),
    Progress(Progress),
    Installed(Result<(), (UpdateStage, String)>),
}

/// Where an update failed.
#[derive(Clone, Copy, Debug, PartialEq)]
enum UpdateStage {
    Check,
    Download,
    Install,
    Start,
}

/// What a failed update (of `size` bytes) says in Settings › About, in the interface's language, with what to do next;
/// never the error's own words, which carry addresses and paths. A download said to go on from where it stopped, or
/// to have been discarded, only where the error says so, and the first only with something kept ("stopped at 0 of"
/// is nothing).
fn update_trouble(stage: UpdateStage, error: &str, size: u64) -> String {
    let error = error.to_lowercase();
    let kept = error.split_once("stopped at ").and_then(|(_, rest)| rest.split(' ').next()?.parse::<u64>().ok()).is_some_and(|bytes| bytes > 0);
    match stage {
        UpdateStage::Check => t("update-check-failed").to_string(),
        UpdateStage::Download if error.contains("not enough disk space") => ta!("update-no-space", size = crate::storage::human(size)),
        UpdateStage::Download if error.contains("failed verification") => t("update-discarded").to_string(),
        UpdateStage::Download if kept && error.contains("next attempt continues") => t("update-download-stopped").to_string(),
        UpdateStage::Download => t("update-download-failed").to_string(),
        UpdateStage::Install if error.contains("not signed by alcyo") => t("update-not-signed").to_string(),
        UpdateStage::Install if error.contains("cannot be written to") => t("update-not-writable").to_string(),
        UpdateStage::Install => t("update-install-failed").to_string(),
        UpdateStage::Start => t("update-start-failed").to_string(),
    }
}

/// A model being downloaded.
struct Download {
    id: &'static str,
    label: &'static str,
    cancel: Arc<AtomicBool>,
    updates: Receiver<DownloadUpdate>,
    progress: Option<Progress>,
    /// What it is fetching, to start it again.
    model: Model,
    /// The proxy it started through: another one stops it, to start again through the new one.
    proxy: alcyo_models::net::Proxy,
    /// Stopped to start again, not paused.
    restart: bool,
}

enum DownloadUpdate {
    Progress(Progress),
    Finished(Result<Outcome, String>),
}

struct SettingsForm {
    /// The glossary as text, one name a line, for pasting or editing many at once.
    glossary: Entity<TextareaState>,
    /// A name being added to the glossary or changed: how it is written, and the ways it is misheard.
    glossary_name: Entity<InputState>,
    glossary_heard: Entity<InputState>,
    /// The name being changed, by its place in the glossary; None while adding one.
    glossary_editing: Option<usize>,
    glossary_scroll: VirtualList,
    /// The glossary is shown as text rather than as a list.
    glossary_as_text: bool,
    /// What the last import or export did.
    glossary_note: Option<String>,
    /// Shouji's license is open under the Chinese handwriting.
    shouji_license: bool,
    base_url: Entity<InputState>,
    model: Entity<InputState>,
    key: Entity<InputState>,
    /// The API the remote service speaks, as Settings keeps it: set by choosing a service (see [`Settings::api`]).
    api: String,
    /// The models the service lists, offered under the model field.
    models: ModelList,
    remote: bool,
    /// How messy the board's hand is.
    messy: Entity<SliderState>,
    /// The proxy's address, when the user gives one, and why it cannot be used if it cannot.
    proxy_url: Entity<InputState>,
    /// The proxy's login, both optional.
    proxy_user: Entity<InputState>,
    proxy_password: Entity<InputState>,
    proxy_note: Option<String>,
    saved: Settings,
    note: Option<String>,
    probing: Option<Receiver<Result<u128, String>>>,
}

/// The models a remote service lists, offered under the model field: asked for the address, API and key as typed,
/// a moment after they stop changing, and again when the menu is opened after a failure, once for each opening.
#[derive(Default)]
struct ModelList {
    /// What the list shown is for: the address, API and key it was asked with.
    asked: String,
    /// What is waiting for the typing to pause, or being asked now.
    pending: Option<String>,
    models: Vec<String>,
    /// The service could not be asked: no key, a wrong address, offline, or turned away.
    failed: bool,
    /// Whether the iPad's model menu was out at the last frame: a failed list is asked again as it opens, never
    /// while it stays open. Asked at every frame, a failure redrew the menu, which asked again, and the menu
    /// flickered between "Listing models…" and the failure (TestFlight 1209, item 2).
    menu_open: bool,
}

impl ModelList {
    /// Note whether the menu is out, and say whether to ask again: only as it opens, after a failure, with nothing
    /// being asked already.
    fn retry_on_open(&mut self, open: bool) -> bool {
        let was = std::mem::replace(&mut self.menu_open, open);
        open && !was && self.failed && self.pending.is_none()
    }

    /// The muted line a menu shows in place of models while there are none: being asked, failed, or none listed.
    fn empty_note(&self) -> &'static str {
        if self.pending.is_some() {
            t("listing-models")
        } else if self.failed {
            t("could-not-list-models")
        } else {
            t("no-models-listed")
        }
    }
}

/// How long the address and key must stay as typed before the service is asked for its models.
const MODEL_LIST_PAUSE: Duration = Duration::from_millis(700);

/// Virtualized list state paired with per-row keys so updates invalidate only changed or shifted rows.
pub(super) struct VirtualList {
    pub(super) state: gpui_kit::ListState,
    keys: std::cell::RefCell<Vec<u64>>,
}

impl VirtualList {
    pub(super) fn new() -> Self {
        Self { state: scroll_list(), keys: std::cell::RefCell::new(vec![]) }
    }

    pub(super) fn sync(&self, keys: Vec<u64>) {
        self.sync_with_focus(keys, None);
    }

    /// The caller includes focus in the row key so changing it replaces the measured item.
    pub(super) fn sync_with_focus(&self, keys: Vec<u64>, focus: Option<(usize, FocusHandle)>) {
        let mut prev = self.keys.borrow_mut();
        let splice = |old: std::ops::Range<usize>, new: std::ops::Range<usize>| {
            self.state.splice_focusable(old, new.map(|i| {
                focus.as_ref().filter(|(row, _)| *row == i).map(|(_, handle)| handle.clone())
            }));
        };
        if self.state.item_count() != prev.len() {
            splice(0..self.state.item_count(), 0..keys.len());
            *prev = keys;
            return;
        }
        if *prev == keys {
            return;
        }
        let prefix = prev.iter().zip(&keys).take_while(|(a, b)| a == b).count();
        let old_rem = prev.len() - prefix;
        let new_rem = keys.len() - prefix;
        let suffix = prev[prefix..]
            .iter()
            .rev()
            .zip(keys[prefix..].iter().rev())
            .take(old_rem.min(new_rem))
            .take_while(|(a, b)| a == b)
            .count();
        let old_end = prev.len() - suffix;
        splice(prefix..old_end, prefix..keys.len() - suffix);
        *prev = keys;
    }
}

pub(super) fn row_key<T: std::hash::Hash>(value: &T) -> u64 {
    use std::hash::Hasher;
    let mut hasher = std::hash::DefaultHasher::new();
    value.hash(&mut hasher);
    hasher.finish()
}

/// The transcript's list, noting in `scrolled` each time the reader scrolls it ([`Workbench::transcript_scrolled`]).
fn transcript_list(scrolled: &Rc<Cell<bool>>) -> gpui_kit::ListState {
    let list = gpui_kit::ListState::new(0, gpui_kit::ListAlignment::Top, px(240.));
    let scrolled = scrolled.clone();
    list.set_scroll_handler(move |_, _, _| scrolled.set(true));
    list
}

/// Whether the transcript follows its newest line, from whether it did (`follow`), its rows, whether the reader has
/// scrolled it since (`scrolled`) and, if so, how far it then sits from its end (`gap`, none until laid out); and
/// whether that scroll was taken into account. Nothing but the reader's own scrolling changes it.
fn transcript_follows(follow: bool, items: usize, scrolled: bool, gap: Option<Pixels>) -> (bool, bool) {
    if items <= 1 {
        return (true, scrolled);
    }
    match (scrolled, gap) {
        (true, Some(gap)) => (gap <= px(24.), true),
        _ => (follow, false),
    }
}

/// Whether the transcript offers the way back to its newest line: only when it stopped following and something came
/// at the end since, and not while a line is being edited or a replay plays (each moves the list on its own).
fn transcript_offers_latest(follow: bool, unseen: bool, editing: bool, replaying: bool) -> bool {
    !follow && unseen && !editing && !replaying
}

/// How two boards differ, for whether an undo keeps the view ([`board_difference`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Difference {
    /// Not at all.
    Nothing,
    /// Only in what was drawn or rubbed out by hand.
    HandInk,
    /// In what is written, linked, grouped or kept beside.
    More,
}

/// How `a` differs from `b`, compared where they lie: nothing copied or written out. Nodes, links and groups in
/// order, the counts, and every other key kept beside the board by its name, whatever order it was kept in; the
/// strokes (`annotations`) only to tell no difference from the hand's.
fn board_difference(a: &Graph, b: &Graph) -> Difference {
    let rest = |g: &Graph| g.extra.iter().filter(|(k, _)| k.as_str() != "annotations").count();
    let same_rest = rest(a) == rest(b) && a.extra.iter().filter(|(k, _)| k.as_str() != "annotations").all(|(k, v)| b.extra.get(k) == Some(v));
    if a.nodes != b.nodes || a.edges != b.edges || a.groups != b.groups || a.next_node != b.next_node || a.next_group != b.next_group || !same_rest {
        Difference::More
    } else if a.extra.get("annotations") == b.extra.get("annotations") {
        Difference::Nothing
    } else {
        Difference::HandInk
    }
}

/// One frame of easing the transcript to its end ([`Workbench::follow_transcript`]).
#[derive(Clone, Copy, Debug, PartialEq)]
enum FollowStep {
    /// At the end, or nothing to follow: no frame wanted.
    Still,
    /// Move by this much and look again next frame.
    Ease(Pixels),
    /// Jump to the end; with `frame`, one more frame to show it, else none.
    Snap { frame: bool },
}

/// Frames the transcript eases for before it jumps to its end.
const FOLLOW_FRAMES: u8 = 30;
/// [`FollowEasing`] frames once it has jumped: no more frames until new content starts another.
const FOLLOW_SNAPPED: u8 = u8::MAX;

/// How the transcript follows to its end this frame, from the gap left (`gap`, none while the list is not laid out
/// or not shown) and how the easing went so far (`last`: the gap seen and frames taken, since the newest content).
/// Bounded whatever the gap does: it eases only while the gap shrinks, at most [`FOLLOW_FRAMES`] frames, then jumps once
/// and asks for nothing more. A gap that never closes (bounds measured before a line grew) kept a frame wanted every
/// tick, the whole board drawn over and over, and the window stopped answering for seconds (2026-12-18, L355).
fn follow_step(gap: Option<Pixels>, last: Option<(Pixels, u8)>, reduce_motion: bool) -> (FollowStep, Option<(Pixels, u8)>) {
    let Some(gap) = gap else { return (FollowStep::Snap { frame: false }, last) };
    if gap <= px(1.) {
        return (FollowStep::Still, None);
    }
    match last {
        Some((_, FOLLOW_SNAPPED)) => (FollowStep::Snap { frame: false }, last),
        Some((before, frames)) if reduce_motion || frames >= FOLLOW_FRAMES || gap > before - px(0.5) => (FollowStep::Snap { frame: true }, Some((gap, FOLLOW_SNAPPED))),
        None if reduce_motion => (FollowStep::Snap { frame: true }, Some((gap, FOLLOW_SNAPPED))),
        _ => (FollowStep::Ease(gap * 0.45), Some((gap, last.map_or(1, |(_, frames)| frames + 1)))),
    }
}

fn scroll_list() -> gpui_kit::ListState {
    gpui_kit::ListState::new(0, gpui_kit::ListAlignment::Top, px(240.))
}

struct Workbench {
    /// Saved people, and the dialogs and sheets about them (people_ui.rs).
    people: people_ui::PeopleUi,
    scenes: scenes_ui::ScenesUi,
    /// The person being added in Settings, before they are saved.
    adding_draft: Option<alcyo_agent::people::Person>,
    /// Recordings being imported (import_ui.rs).
    imports: import_ui::ImportUi,
    ink: Rc<RefCell<Ink>>,
    pipeline: Pipeline,
    input: Entity<InputState>,
    focus: FocusHandle,
    live: Live,
    /// None for a sample or a measurement, which must not touch real meetings.
    store: Option<Store>,
    /// Cards tucked away at the board's left edge, kept by the app so they follow from meeting to meeting.
    inbox: Option<Inbox>,
    /// What is in it, each with its picture as the window paints it.
    tray: Vec<(Tucked, Option<Arc<RenderImage>>)>,
    /// The empty board's headline in the board's pen, for the words it was written for: its strokes, size and
    /// when the pen began.
    welcome_line: Option<(String, Vec<Inked>, f32, f32, Instant)>,
    /// A few words in the board's hand for Settings: the hand they were written in, their strokes, how wide
    /// and tall they are, and when the writing began, so a new hand writes them out again.
    hand_sample: Option<((f32, Writing, &'static str), Vec<Inked>, f32, f32, Instant)>,
    /// A formula being written in the selection's bar, to go under this topic, item or box: the meeting, its board
    /// and the node it was asked for under. Nothing is on the board until it is put there.
    formula_under: Option<(String, usize, String)>,
    /// A note being written from the circle card, in the same field, to go under the first thing circled: the
    /// meeting, its board and that thing. Nothing is on the board until it is put there.
    note_under: Option<(String, usize, String)>,
    /// The file the audio is being kept in while listening, and when it began.
    keeping: Option<(String, f64)>,
    /// The board a document was opened from, and which document, for the way back.
    trail: Option<(usize, String)>,
    save: SaveState,
    saving: Option<(Receiver<Result<u64, String>>, u64)>,
    saved_changes: u64,
    seen_changes: u64,
    last_change: Instant,
    last_attempt: Option<Instant>,
    panel: Panel,
    settings_tab: SettingsTab,
    library: Vec<Info>,
    library_scroll: VirtualList,
    /// Meetings kept at the top of the list.
    pinned: Vec<String>,
    /// The meeting just taken off the list, which can still come back: its id and name.
    deleted_meeting: Option<(String, String)>,
    /// A pinned meeting whose delete is waiting to be confirmed in its row; one that is not pinned goes at once.
    confirm_delete: Option<String>,
    /// The keyboard shortcuts as they are now, the user's where they changed them.
    keys: Shortcuts,
    /// The window listing them is open.
    shortcuts_shown: bool,
    /// Which list of the models' sizes, sources and terms is open, if one is (model_facts).
    model_facts_open: Option<&'static str>,
    /// A shortcut waiting in Settings for the keys that will start it, and why the last keys pressed were not
    /// taken.
    recording_keys: Option<Action>,
    keys_note: Option<String>,
    /// The microphones, and the sound outputs that can be heard, as of opening Settings.
    inputs: Vec<alcyo_audio::Input>,
    outputs: Vec<alcyo_audio::Input>,
    /// The label being written for the selected thing on the board.
    label_input: Entity<InputState>,
    /// What the meeting list is narrowed to.
    library_query: Entity<InputState>,
    form: SettingsForm,
    summary: SummaryPanel,
    replay: Option<Replaying>,
    /// The meeting shown on the network while sharing is on, how many were watching when last drawn, and why
    /// sharing could not start, if it could not.
    sharing: Option<crate::share::Sharing>,
    watching: usize,
    /// Which of its addresses the QR code shows.
    share_address: usize,
    share_note: Option<String>,
    /// When the share link was last copied, for the button to say so a moment.
    share_copied: Option<Instant>,
    /// The replay speed last chosen, kept for the next replay while the app runs.
    replay_speed: f64,
    import: ImportState,
    arxiv_input: Entity<InputState>,
    /// Which of a read document's pages to import, as "1-5, 8"; empty for all.
    import_pages: Entity<InputState>,
    /// Who is speaking now, as far as anyone knows: lines with no voiceprint and typed lines go to them.
    speaker: Option<String>,
    /// What is being said now, shown faint under the transcript until its sentence arrives (#291).
    draft: Option<alcyo_audio::Draft>,
    /// Leaving this meeting, waiting for the last of its kept sound to be heard (tail_wait.rs).
    tail_wait: Option<tail_wait::TailWait>,
    /// Switching now was chosen, so leaving does not wait.
    tail_switch_now: bool,
    /// An import was kept: the pages typed for it are cleared on the next frame, which has the window to do it.
    clear_import_pages: bool,
    /// A command being said over a circle on the iPad, and what became of it (feedback 1204, item 7). It is never a
    /// line: not in `live.lines`, a `Said`, or the model's history.
    lasso: Option<ipad_card::LassoCmd>,
    /// Counts commands, so an answer for one that was put away is dropped.
    lasso_seq: u64,
    /// Where the last command said over a circle ended, for the next slice of its sentence (ipad_card::circle_gap).
    circle_tail: Option<ipad_card::CircleTail>,
    /// The reader was at the newest line when the draft came, so the list keeps it in view.
    draft_follow: bool,
    /// When the draft last changed: one that heard only noise gets no sentence, so it goes after a while.
    draft_at: Instant,
    /// The name each of the diarization model's speaker slots last had, which names a line too short for
    /// a voiceprint: a quick answer goes to whoever its slot is, not to whoever spoke last.
    slots: HashMap<usize, String>,
    /// The speaker being looked at in the speakers panel, and the name being written for them.
    speaker_chosen: Option<String>,
    /// The transcript line whose speaker was clicked, which can be given to someone else alone.
    speaker_line: Option<usize>,
    /// Rename… or Merge, asked as an alert over the iPad's Speakers tab.
    speaker_alert: Option<ipad_speakers::SpeakerAlert>,
    /// What is circled being made one topic, with the field its name is typed in (ipad_join.rs).
    join: Option<ipad_join::Joining>,
    join_title: Entity<InputState>,
    /// A request typed over what is circled, with its field (ipad_circle_edit.rs).
    circle_edit: Option<ipad_circle_edit::CircleEdit>,
    circle_request: Entity<InputState>,
    /// What a spoken "merge" was said over, to be asked as one topic at the next frame (ipad_card.rs).
    join_asked: Option<Vec<String>>,
    /// The circle speech was asked to be a command for, by its ids; none, and what is said is the meeting's.
    circle_voice: Option<ipad_circle_edit::CircleKey>,
    /// What Voice takes for it: the next stretch of speech begun after it was tapped, and no more.
    voice_take: ipad_circle_edit::VoiceTake,
    speaker_name: Entity<InputState>,
    /// Editing the transcript: a line's menu, the line edited in place, Select mode, redraws on their way (#362).
    edit: transcript_edit::EditState,
    /// The meeting's name while it is being changed in the title bar.
    title_input: Entity<InputState>,
    editing_title: bool,
    /// What recognizes speech, once the ear is ready.
    hearing: Option<String>,
    /// The system's recognizer, where there is one to choose.
    speech_helper: Option<PathBuf>,
    /// When the microphone went on, so the title bar can count the time; none while paused.
    listening_since: Option<Instant>,
    /// The file being kept now, finished before listening stopped had entered it: name, length and how late its sound
    /// began ([`alcyo_meetings::Live::audio_kept`]). One at most, and only that file.
    kept_early: Option<(String, f64, f64)>,
    /// New meetings left with nothing but sound still being finished (`hold_left_sound`), saved once it is.
    left_sound: Vec<LeftSound>,
    /// Listening was paused, to go on, and the meeting's time stands still: from the floating window, the tray or
    /// the Dock on a desktop, where the microphone goes off, or from the iPad's Lock Screen, where it stays open and
    /// passes silence (Pipeline::set_paused), as listening could not start again from the background.
    paused: bool,
    /// Since when an open-microphone pause (the iPad's) began, and what this stretch of listening has lasted before
    /// now, pauses included: the length of the audio kept of it.
    paused_since: Option<Instant>,
    span_ms: f64,
    /// The iPad's Live Activity, kept in step with listening.
    live_activity: crate::live_activity::LiveActivity,
    /// The iPad's local model drawing in the background, where iPadOS lets it (background_draw.rs).
    background_draw: crate::background_draw::BackgroundDrawing,
    /// The floating window (float.rs).
    float: float::Float,
    /// The tray icon or menu bar item (tray.rs).
    system_tray: tray::Tray,
    /// Listening while the iPad shows another app or is locked, and the system pausing it (ipad_away.rs).
    away: ipad_away::Away,
    clock_second: u64,
    /// The lines waiting for the board as the status shows them: steady while lines are drawn as others arrive.
    waiting_shown: motion::Held<usize>,
    preparing: Option<Preparing>,
    /// Whether the side panel is out. Choosing the summary or the speakers brings it out too.
    transcript_open: bool,
    /// The row or quiet button under the pointer, whose fill fades in while the others fade out.
    hovered: Option<gpui_kit::ElementId>,
    /// Where the sidebar's list starts and where its selected row is, as laid out in the last frame, for the
    /// selection's sheet to glide to.
    side_sheet: Rc<Cell<(Option<f32>, Option<f32>)>>,
    /// The top and bottom of the meeting list's visible part, for the sheet to hide behind its edges.
    side_list: Rc<Cell<Option<(f32, f32)>>>,
    /// Whether listening was on at the last frame, and when it last changed: the listen button glides between
    /// ink and red from then, both halves of it together.
    listen_flip: (bool, Option<Instant>),
    /// The website's halftone, drawn behind an empty board and the Meetings page.
    ground: crate::ground::Shared,
    /// The sidebar brought out over a narrow window, where it otherwise gives its room to the board.
    sidebar_narrow: bool,
    /// Where on the map the pointer took hold of it, from the map's corner, so it does not jump under the pointer.
    map_grab: Point<Pixels>,
    /// The map was dragged somewhere new, which is written down once it is let go.
    map_moved: bool,
    /// The speaker under the pointer, whose contributions stand out on the board.
    speaker_hovered: Option<String>,
    transcript_scroll: gpui_kit::ListState,
    /// The reader scrolled the transcript themselves (a wheel, a touch or a drag: the list's own scroll events) since
    /// whether it follows was last decided. Only that moves it off the newest line: a line typed in, a draft growing or
    /// lines coming faster than the list is laid out make the gap to the end grow too, and once taken for the reader
    /// scrolling back, the transcript stopped following for good with nobody touching it (a long meeting heard from a
    /// file, 2026-12-18: the file at L196, the screen at L73 for six minutes).
    transcript_scrolled: Rc<Cell<bool>>,
    /// How easing the transcript to its end went since the newest content ([`follow_step`]).
    transcript_easing: Cell<Option<(Pixels, u8)>>,
    /// The gap to the end the transcript was last sent to its end for, so a gap that stays is not chased every frame.
    transcript_end_gap: Option<Pixels>,
    transcript_focus_row: Option<usize>,
    /// Whether new transcript lines should keep the list at the tail, preserved while the list is hidden.
    transcript_follow: bool,
    /// Something came at the transcript's end while it was not following: the way back to it is offered.
    transcript_unseen: bool,
    /// The line just jumped to, shown for a moment.
    jumped_line: Option<(usize, Instant)>,
    /// The Tidy button's model pass, while it runs.
    tidying: Option<Tidying>,
    /// A tidy done by rule alone while the local model was busy listening: said where "Tidying…" is said, as a
    /// short result with the rest behind Details (`true` while they are open). Information, never an error.
    tidied_by_rule: Option<bool>,
    /// What that result says: by rule, or nothing more to tidy.
    tidy_said: TidySaid,
    /// The meeting the Home Screen's quick action last showed, once set.
    quick_recent: Option<Option<crate::quick_actions::Recent>>,
    /// Meeting search, while it is turned on and its model is here.
    search: Option<MeetingSearch>,
    search_tried: bool,
    /// Lines still being typed in. Several speakers heard in one stretch arrive together, and each line types
    /// at its own pace beside the others, as on the website.
    typing: Vec<Typing>,
    /// Lines typed in since the meeting opened, which settle from grey to ink as they finish.
    typed: Vec<usize>,
    /// Lines asked for by hand, and those of them that drew nothing.
    asked: AskedByHand,
    pdfium: PathBuf,
    /// Where the stroke data is, for work that needs its own copy.
    hanzi: HanziSource,
    exporting: Option<ExportKind>,
    /// Whether the iPad's export sheet has More formats open, for the session (feedback 1204, item 8).
    export_more: bool,
    exported: Option<Exported>,
    /// Where the last file went, to start the next save there.
    export_dir: Option<PathBuf>,
    /// Write the summary once the script has finished, for testing end to end.
    summarize_when_done: bool,
    /// A model given on the command line outranks the settings.
    forced_backend: bool,
    models: PathBuf,
    /// Where the package keeps the meeting search model.
    search_dir: PathBuf,
    /// Where the speech models that came with the app are.
    voice_dir: PathBuf,
    /// Settings › Storage.
    storage: storage_page::StorageState,
    diag: diag_sheet::DiagState,
    binaries: PathBuf,
    download: Option<Download>,
    /// Counts proxy changes, so a download restarts once typing stops rather than at every key.
    proxy_generation: u64,
    /// Counts edits of the API key field, so the key is kept once typing pauses rather than at every key.
    key_generation: u64,
    update: UpdateState,
    silent_check: bool,
    /// The failure shown is of an install or restart asked for, not of a check: the title bar points to it.
    update_install_failed: bool,
    update_events: Option<Receiver<UpdateEvent>>,
    /// The folder this copy is installed in; updates only apply to an installed copy.
    prefix: Option<PathBuf>,
    /// When to look for an update without being asked.
    check_at: Option<Instant>,
    data: PathBuf,
    /// Nothing can draw yet, so opening the app leads to choosing a model.
    needs_model: bool,
    /// The model whose download failed last, whose row offers to retry it.
    download_failed: Option<String>,
    /// Why that download stopped, as the words said for it ([`download_why`]).
    download_why: Option<&'static str>,
    notice: Option<String>,
    /// The iPad's floating board (Picture in Picture).
    ipad_float: ipad_float::Float,
    /// Something to know that went as it should, said over the board like a notice but not as an error.
    info: Option<String>,
    /// What the board model is doing, said in the title bar while it matters.
    status: ModelStatus,
    /// What recognition wrote for the line being added, when the glossary rewrote it.
    heard: Option<String>,
    /// Another board a line seemed to be about, offered rather than turned to: its place, number and title.
    page_hint: Option<(usize, u32, String)>,
    /// Lines left after turning to a board before another is offered, so the meeting does not bounce.
    page_quiet: u8,
    /// A topic the talk moved on to while the board was already full, offered a board of its own.
    topic_hint: Option<(String, String)>,
    /// Topics offered a board once, never again.
    topics_offered: std::collections::HashSet<String>,
    /// Replies since the topic was offered; left alone, the offer goes.
    topic_hint_age: u8,
    level: f32,
    next_batch: u64,
    /// The eraser's drag under way, rubbing out as it goes.
    rubbing: Option<Rubbing>,
    exit_when_done: bool,
    /// The scripted run's recording was heard to its end ([`Event::Done`]).
    script_heard_to_end: bool,
    /// A finished script's wrap-up under way: the board model's stamp its answer comes with, and the script's meeting
    /// ([`Event::Done`]).
    script_waiting_for_board: Option<(u64, u64)>,
    /// The script's meeting, once its summary is asked for (--summarize): only that summary ends the run.
    script_summary_for: Option<u64>,
    /// The meeting (as [`Pipeline::meeting_heard`] counts them) a --case or --wav script was started in: only there,
    /// while it is shown, is what happens said on standard output. None in a meeting of the user's own.
    script_meeting: Option<u64>,
    /// A failed save blocked closing once; the next attempt closes anyway.
    close_refused: bool,
    /// What the iPad's screen keeps for itself (ipad.rs), its Settings sheet (sheet.rs) and first run (onboarding.rs).
    ipad: ipad::Chrome,
    /// What the iPad's meetings page keeps (home.rs).
    home: home::Home,
    /// Presenter mode, on the iPad (presenter.rs).
    presenter: presenter::Presenter,
    sheet: sheet::Sheet,
    intro: onboarding::Intro,
    /// The voice packs: what is chosen and here, and their download (voice_packs.rs).
    packs: voice_packs::Packs,
    /// On the iPad, a board model chosen in Settings waits for a restart (`apply_backend`).
    switch: ModelSwitch,
    /// Start listening without the system's permission: its prompt, or Alcyo's dialog (permission_ui.rs).
    permission: permission_ui::PermissionState,
}

/// What draws the board, as far as switching it goes: a remote model, whose settings apply at once whichever it is,
/// a local model's file, or none.
#[derive(Clone, Debug, PartialEq)]
enum Engine {
    Remote,
    Local(PathBuf),
    None,
}

fn engine_of(backend: &Backend) -> Engine {
    match backend {
        Backend::Ready(_) => Engine::Remote,
        Backend::ManagedLocal(local) => Engine::Local(local.model.clone()),
        Backend::NoModel => Engine::None,
    }
}

/// The Tidy button's model pass under way (`Session::tidy`): how far it has come, and how to give it up.
struct Tidying {
    meeting: u64,
    cancel: Arc<std::sync::atomic::AtomicBool>,
    /// Where undo stood after the rule-based pass, so the model's pass undoes with it as one step.
    mark: u64,
    done: usize,
    total: usize,
    /// The rule pass changed nothing, nor moved anything: a model pass that changes nothing either makes the tidy
    /// one that did nothing, said so.
    rules_idle: bool,
    /// Asked of the local model, which only arranges.
    local: bool,
}

/// What the tidy's result in the status says: tidied by rule alone, or that there was nothing more to tidy, with why.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) enum TidySaid {
    #[default]
    ByRule,
    NothingMore(Vec<TidyWhy>),
}

/// Why a tidy changed nothing, each said only when true (TestFlight 0.36.2, item 5).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum TidyWhy {
    /// The rules, and the model where asked, found nothing to change.
    AlreadyTidy,
    /// The local model is drawing lines heard live or imported: it arranges the board once that is done.
    LocalAfterListening,
    /// Only a remote model consolidates the board; the local one arranges what is there, and none is set up.
    AddRemote,
    /// The model was asked and was not there to answer.
    ModelUnavailable,
}

/// The model's layer of a tidy, as far as whether it changed anything.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum TidyModel {
    /// No board model at all.
    NoModel,
    /// A board that is no outline (a page, a flow chart): no model pass applies.
    NotOutline,
    /// The local model is kept for listening or an import.
    HeldForListening,
    /// The model answered with no change; `local`: it was the local model, which only arranges.
    NoChange { local: bool },
    Unavailable,
    /// It changed the board.
    Changed,
}

/// Whether a tidy did nothing at all, and if so why: `rules` is whether the rule pass changed the board or moved
/// anything on it. None when something changed.
pub(super) fn tidy_did_nothing(rules: bool, model: TidyModel) -> Option<Vec<TidyWhy>> {
    if rules {
        return None;
    }
    Some(match model {
        TidyModel::Changed => return None,
        TidyModel::NoModel => vec![TidyWhy::AlreadyTidy, TidyWhy::AddRemote],
        TidyModel::NotOutline => vec![TidyWhy::AlreadyTidy],
        TidyModel::HeldForListening => vec![TidyWhy::LocalAfterListening],
        TidyModel::NoChange { local: true } => vec![TidyWhy::AlreadyTidy, TidyWhy::AddRemote],
        TidyModel::NoChange { local: false } => vec![TidyWhy::AlreadyTidy],
        TidyModel::Unavailable => vec![TidyWhy::ModelUnavailable],
    })
}

impl TidySaid {
    /// The pill's words.
    pub(super) fn text(&self) -> &'static str {
        match self {
            TidySaid::ByRule => t("tidied-by-rule"),
            TidySaid::NothingMore(_) => t("tidy-nothing-more"),
        }
    }

    /// The rest, behind Details.
    pub(super) fn details(&self) -> String {
        match self {
            TidySaid::ByRule => t("tidied-by-rule-details").to_string(),
            TidySaid::NothingMore(why) => why
                .iter()
                .map(|why| match why {
                    TidyWhy::AlreadyTidy => t("tidy-why-already-tidy"),
                    TidyWhy::LocalAfterListening => t("tidied-by-rule-details"),
                    TidyWhy::AddRemote => t("tidy-why-add-remote"),
                    TidyWhy::ModelUnavailable => t("tidy-why-model-unavailable"),
                })
                .collect::<Vec<_>>()
                .join(" "),
        }
    }
}

/// The spoken lines the board model could not draw, in the order they were said: what the status chip counts and
/// what "Draw all again" tries. Lines typed by hand and notes are not counted.
fn not_drawn_lines(lines: &[serde_json::Value]) -> Vec<usize> {
    lines.iter().enumerate().filter(|(_, l)| !l["manual"].as_bool().unwrap_or(false) && l["failed"].as_bool().unwrap_or(false)).map(|(i, _)| i).collect()
}

/// From how many undrawn lines one "Draw all again" is offered over the transcript (TestFlight 1209, item 7);
/// fewer are tried again one by one, from each line's own button.
const DRAW_ALL_FROM: usize = 3;

fn offers_draw_all(not_drawn: usize) -> bool {
    not_drawn >= DRAW_ALL_FROM
}

/// Whether going from the board model in use to the one chosen means stopping the one in use first, on the iPad:
/// between two that hold a model, local or remote, but not from none to the first, nor from one remote model's
/// settings to another's.
fn needs_swap(active: &Engine, chosen: &Engine) -> bool {
    active != chosen && *active != Engine::None && *chosen != Engine::None
}

/// The iPad's board model in use, and a switch to another.
#[derive(Default)]
pub(crate) struct ModelSwitch {
    /// What the settings in use chose, once applied.
    active: Option<Engine>,
    /// Another model was chosen: the one in use is to stop for it.
    wanted: bool,
    /// The model in use is stopping, for the one chosen to take over.
    swapping: bool,
    /// A switch that could not free the old model's memory: the choice is kept for the next launch, and not tried
    /// again in this one, as the person has been told to restart the app.
    failed: Option<Engine>,
}

/// The model whose start the preparing page is about: the one chosen in Settings.
fn preparing_model(models: &std::path::Path) -> Option<PathBuf> {
    alcyo_models::current(models)
}

/// The version a finished start is noted under (compile_cache). The desktop's driver keeps its shaders across
/// versions, so one start of a model counts for every version. The iPad's model runs inside the app, whose graphics
/// code comes with each version, so it counts for that version only.
fn shaders_version() -> Option<&'static str> {
    cfg!(target_os = "ios").then_some(alcyo_update::VERSION)
}

/// Whether the local model has started all the way here before, so its next start is not its first.
fn shaders_ready(models: &std::path::Path) -> bool {
    let root = compile_cache::root(models);
    compile_cache::adopt_older_note(&root);
    preparing_model(models).is_some_and(|model| compile_cache::ready(&root, &model, shaders_version()))
}

/// Note that the local model started all the way, so its next start, after the app came back from the background
/// or opened another meeting, is not taken for the first.
fn note_shaders_ready(models: &std::path::Path) {
    let Some(model) = preparing_model(models) else { return };
    if let Err(e) = compile_cache::note_ready(&compile_cache::root(models), &model, shaders_version().unwrap_or(alcyo_update::VERSION)) {
        eprintln!("could not note the model as ready: {e}");
    }
}

/// Where the graphics driver keeps what it compiles for `model`'s server: a folder of its own, beside the models.
fn shader_dir_for(model: &std::path::Path) -> Option<PathBuf> {
    let models = model.parent()?;
    Some(compile_cache::model_dir(&compile_cache::root(models), model))
}

/// Whether meetings are searched by what they mean, or why by their words instead.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ByMeaning {
    On,
    /// Turned off in Settings.
    Off,
    /// No search model in this build, or no llama.cpp to run it inside the app.
    NoModel,
    /// Not memory enough left to the app for the model beside what it holds already, the board model among it.
    NoMemory,
}

/// The words of a found passage `first..=last` to open the transcript at, of its lines still there (not deleted or
/// merged into another), ASCII letters in either case: the first holding all that was searched for (`query`) as it
/// reads now; else as it was heard before it was corrected; then, the same way, all of it with no space in either
/// ([`found_at`]: 第048项 is on the line saying 第 048 项, not the passage's first); only then one holding any word of
/// it of two characters or more, now and then as heard, so a short word on an earlier line does not win over the
/// whole; else, as when it was found by meaning and not by its words, the first of them. None when none of them is there, as for an index
/// older than the meeting: then no line is shown as found.
fn said_line(lines: &[serde_json::Value], first: usize, last: usize, query: &str) -> Option<usize> {
    let query = query.trim().to_ascii_lowercase();
    let words: Vec<&str> = query.split_whitespace().filter(|w| w.chars().count() >= 2).collect();
    let there: Vec<(usize, &serde_json::Value)> = alcyo_meetings::shown(lines).filter(|(i, _)| (first..=last).contains(i)).collect();
    let now = |l: &serde_json::Value| Some(l["text"].as_str().unwrap_or_default().to_ascii_lowercase());
    let heard = |l: &serde_json::Value| alcyo_meetings::edit::heard(l).map(|(heard, _)| heard.to_ascii_lowercase());
    let whole = |text: &str| !query.is_empty() && text.contains(query.as_str());
    let spaceless = |text: &str| found_at(text, &query).is_some();
    let any = |text: &str| words.iter().any(|w| text.contains(w));
    let find = |read: &dyn Fn(&serde_json::Value) -> Option<String>, holds: &dyn Fn(&str) -> bool| there.iter().find(|(_, l)| read(l).is_some_and(|t| holds(&t))).map(|(i, _)| *i);
    find(&now, &whole)
        .or_else(|| find(&heard, &whole))
        .or_else(|| find(&now, &spaceless))
        .or_else(|| find(&heard, &spaceless))
        .or_else(|| find(&now, &any))
        .or_else(|| find(&heard, &any))
        .or(there.first().map(|(i, _)| *i))
}

/// The search box's words changed to `text`: they are asked for (once typing pauses), what was found for the old
/// ones goes, and so does any answer still to come for them (`ticket` moves on now, not only when the new words are
/// sent, so an answer arriving while typing pauses, or for words since cleared, is never taken for theirs).
fn query_changed(asked: &mut String, hits: &mut Vec<alcyo_search::service::Found>, ticket: &mut u64, text: &str) -> bool {
    if text == asked {
        return false;
    }
    *asked = text.to_string();
    hits.clear();
    *ticket += 1;
    true
}

/// What the search box finds, as its hint says: on the iPad's meetings page, what was said, by meaning or by the words
/// themselves; on the desktop, what was said, written or decided while search by meaning runs, else meetings by name.
fn search_hint(ipad: bool, by_meaning: bool) -> &'static str {
    match (ipad, by_meaning) {
        (true, _) => "home-search",
        (false, true) => "search-what-was-said",
        (false, false) => "meeting-name",
    }
}

/// Search by meaning, decided from the switch, where the model runs (`in_app`, the iPad, where it needs llama.cpp
/// `built_in` and the memory for it), the model's size if it is here and how much memory the app has left.
fn by_meaning(switch: bool, in_app: bool, built_in: bool, model_bytes: Option<u64>, available: Option<u64>) -> ByMeaning {
    match model_bytes {
        _ if !switch => ByMeaning::Off,
        None => ByMeaning::NoModel,
        Some(_) if in_app && !built_in => ByMeaning::NoModel,
        Some(bytes) if in_app && !alcyo_llama::embed::fits(bytes, available) => ByMeaning::NoMemory,
        Some(_) => ByMeaning::On,
    }
}

/// The local model getting ready: a page says so, as a first start can take half a minute.
struct Preparing {
    started: Instant,
    /// No start has finished here yet, so the driver has shaders to compile.
    first_time: bool,
    done: u64,
    total: u64,
    /// The user chose to carry on without waiting, or the meeting shown had something in it (`step_aside_for`).
    dismissed: bool,
}

impl Preparing {
    /// Whether the page covers the meeting now: only one with nothing in it yet, as a first empty meeting is told why
    /// it waits. A meeting with lines, a board, drawing or a summary stays to be read and worked on, the wait said in
    /// the status as ever. `has_content` is asked only when the page would show.
    fn covers(&self, has_content: impl FnOnce() -> bool) -> bool {
        self.covers_on(crate::platform::ipad_layout(), has_content)
    }

    fn covers_on(&self, ipad: bool, has_content: impl FnOnce() -> bool) -> bool {
        self.shows_on(ipad) && !has_content()
    }

    /// The meeting shown has something in it: as if Carry on were chosen, so the page does not come back over it, nor
    /// over another meeting opened, until this start of the model ends (ready, failed, or started again). Once it has
    /// stepped aside (or Carry on was chosen), `has_content` is not asked again.
    fn step_aside_for(&mut self, has_content: impl FnOnce() -> bool) {
        if !self.dismissed && has_content() {
            self.dismissed = true;
        }
    }

    fn showing(&self) -> bool {
        self.shows_on(crate::platform::ipad_layout())
    }

    /// On the iPad a later start, as after the background, is only said in the status pill: the page over everything is
    /// for the first, which takes long enough to need explaining. The clock is read only when it decides.
    fn shows_on(&self, ipad: bool) -> bool {
        !self.dismissed && (self.first_time || (!ipad && self.started.elapsed() > PREPARING_PAGE_AFTER))
    }

    /// How far along, from 0 to 1. Compiling reports nothing, so until tokens are counted this is an
    /// estimate that keeps moving but slows down, and it never claims to be nearly done.
    fn fraction(&self) -> f32 {
        if self.done > 0 && self.total > 0 {
            return ESTIMATED_SHARE + (1.0 - ESTIMATED_SHARE) * self.done as f32 / self.total as f32;
        }
        ESTIMATED_SHARE * (1.0 - (-self.started.elapsed().as_secs_f32() / 15.0).exp())
    }
}

fn backend_from(settings: &Settings, local_only: bool, binaries: &std::path::Path, models: &std::path::Path) -> Backend {
    if settings.enabled && settings.is_complete() && !local_only {
        return Backend::Ready(Provider::from_settings(settings));
    }
    if !crate::platform::local_models() {
        return Backend::NoModel;
    }
    match alcyo_models::current(models) {
        Some(model) => Backend::ManagedLocal(Arc::new(LocalServer { binaries: binaries.to_path_buf(), shaders: shader_dir_for(&model), model })),
        None => Backend::NoModel,
    }
}

/// An image as the screen takes it: blue first, with alpha left straight.
/// An imported page's picture as the window paints it, and a copy small enough for the map, averaged down so
/// that its print stays grey lines.
fn page_render_image(bytes: &[u8]) -> Result<(Arc<RenderImage>, Arc<RenderImage>), String> {
    let mut picture = image::load_from_memory(bytes).map_err(|e| e.to_string())?.to_rgba8();
    for p in picture.pixels_mut() {
        p.0.swap(0, 2);
    }
    // Twice the map's size at most, which is what a dense screen shows of it.
    let shrink = (2.0 * MAP_W / picture.width().max(1) as f32).min(2.0 * MAP_H / picture.height().max(1) as f32).min(1.0);
    let small = image::imageops::thumbnail(&picture, ((picture.width() as f32 * shrink) as u32).max(1), ((picture.height() as f32 * shrink) as u32).max(1));
    Ok((Arc::new(RenderImage::new([image::Frame::new(picture)])), Arc::new(RenderImage::new([image::Frame::new(small)]))))
}

/// The eraser among the marking tools, and how wide it rubs, in board units.
const ERASER: &str = "eraser";
/// Holding the pen this still (screen points), for this long, at the end of a stroke at least this long
/// straightens it (round 9).
const SNAP_STILL: f32 = 6.0;
const SNAP_AFTER: Duration = Duration::from_millis(550);
const SNAP_MIN: f32 = 24.0;

/// How the iPad's pen in hand draws: colour (as the board keeps it), width, opacity, and the pencil's grain.
#[derive(Clone, Copy, Debug, PartialEq)]
struct MarkLook {
    color: u32,
    width: f32,
    alpha: f32,
    pencil: bool,
}
const ERASER_W: f32 = alcyo_board::hand::ERASER_W as f32;
/// How often the eraser rubs out what it has passed over while it moves: often enough to look live under the
/// pen, seldom enough that a board of many strokes is not laid out again at every point it reports.
const RUB_EVERY: Duration = Duration::from_millis(33);

/// The eraser's drag under way (#1204): strokes go as it passes over them, as in Notes and Freeform, while the
/// meeting records the whole drag as one change, so one undo brings back all it took.
#[derive(Clone, Copy, Debug, Default)]
struct Rubbing {
    /// Which drag: when it began, in ms since the epoch.
    drag: f64,
    /// How many points of the drag's line have been rubbed with.
    done: usize,
    /// Whether it took anything yet.
    took: bool,
    /// When it last rubbed.
    last: Option<Instant>,
    /// A rub is due once [`RUB_EVERY`] is up, for what came in meanwhile.
    due: bool,
}

/// Which points of the eraser's line to rub with next, from how many were rubbed with already (`done`) and how many
/// there are: the new ones, with the last point already used so the line between them is rubbed too. None when no
/// segment is new.
fn rub_span(done: usize, len: usize) -> Option<std::ops::Range<usize>> {
    if len < 2 || done >= len {
        return None;
    }
    Some(done.saturating_sub(1)..len)
}

/// The eraser's grey band along `line` (board positions), as one filled path, `at` putting a point on screen: round
/// at its ends and turns (pen::band), where a stroked path left spikes at sharp turns.
fn eraser_band(line: &[[f32; 2]], width: f32, at: impl Fn(&[f32; 2]) -> Point<Pixels>) -> PathBuilder {
    let mut pb = fill_builder();
    for shape in alcyo_board::pen::band(line, width) {
        if let Some(first) = shape.first() {
            pb.move_to(at(first));
            shape[1..].iter().for_each(|p| pb.line_to(at(p)));
            pb.close();
        }
    }
    pb
}

/// Whether an eraser dragged along `rub` passes within `reach` of a mark's line.
fn erased(mark: &[[f64; 2]], rub: &[[f32; 2]], reach: f64) -> bool {
    let near = |p: [f64; 2], a: [f64; 2], b: [f64; 2]| {
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let t = if dx == 0.0 && dy == 0.0 { 0.0 } else { (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0) };
        (p[0] - a[0] - t * dx).hypot(p[1] - a[1] - t * dy) <= reach
    };
    let segments = |line: &[[f64; 2]]| -> Vec<([f64; 2], [f64; 2])> { if line.len() == 1 { vec![(line[0], line[0])] } else { line.windows(2).map(|w| (w[0], w[1])).collect() } };
    let rub: Vec<[f64; 2]> = rub.iter().map(|p| [f64::from(p[0]), f64::from(p[1])]).collect();
    let cross = |(a, b): ([f64; 2], [f64; 2]), (c, d): ([f64; 2], [f64; 2])| {
        let side = |p: [f64; 2], q: [f64; 2], r: [f64; 2]| (q[0] - p[0]) * (r[1] - p[1]) - (q[1] - p[1]) * (r[0] - p[0]);
        side(a, b, c) * side(a, b, d) < 0.0 && side(c, d, a) * side(c, d, b) < 0.0
    };
    let (ours, theirs) = (segments(mark), segments(&rub));
    // Close to the line somewhere, or right across it.
    rub.iter().any(|&p| ours.iter().any(|&(a, b)| near(p, a, b)))
        || mark.iter().any(|&p| theirs.iter().any(|&(a, b)| near(p, a, b)))
        || ours.iter().any(|&m| theirs.iter().any(|&r| cross(m, r)))
}

fn mark_tool_name(tool: &str) -> &'static str {
    match tool {
        "pen" => t("red-pen"),
        "pen-black" => t("black-pen"),
        "pen-blue" => t("blue-pen"),
        "green" => t("green-highlighter"),
        "pink" => t("pink-highlighter"),
        _ => t("yellow-highlighter"),
    }
}

/// Whether the inbox is in use: the tray of cards along the board's left edge, and letting a card go there to
/// keep it. Off for now; the cards already kept stay on disk and come back when it is turned on again.
const INBOX_ON: bool = false;

/// How wide the strip along the board's left edge is where a card is let go to go into the inbox, and how
/// much of each card in the inbox shows there.
const TRAY_ZONE: f32 = 56.0;
const TRAY_PEEK: f32 = 14.0;
/// Every card in the tray is the same small size, its picture filling it.
const TRAY_CARD_W: f32 = 116.0;
const TRAY_CARD_H: f32 = 76.0;

/// The inbox's cards with their pictures read, for the tray.
fn tray_of(inbox: &Inbox, cards: Vec<Tucked>) -> Vec<(Tucked, Option<Arc<RenderImage>>)> {
    cards
        .into_iter()
        .map(|card| {
            let picture = inbox.image(&card).map_err(|e| format!("{e:#}")).and_then(|i| page_render_image(&i.bytes)).map(|(picture, _)| picture).ok();
            (card, picture)
        })
        .collect()
}

/// A card being dragged out of the inbox.
#[derive(Clone)]
struct TrayCard {
    id: String,
    picture: Option<Arc<RenderImage>>,
    w: f32,
    h: f32,
}

impl Render for TrayCard {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let k = (TRAY_CARD_W / self.w).min(1.0);
        div()
            .w(px(self.w * k))
            .h(px(self.h * k))
            .border_1()
            .border_color(rgb(pal().accent))
            .bg(rgb(pal().paper))
            .opacity(0.9)
            .when_some(self.picture.clone(), |d, picture| d.child(gpui_kit::img(picture).size_full()))
    }
}

/// A clip's part of the page picture as a PNG of its own, for the inbox to keep.
fn clip_png(bytes: &[u8], clip: &Clip) -> anyhow::Result<Vec<u8>> {
    let page = image::load_from_memory(bytes).context("reading the page picture")?;
    let (sx, sy) = (f64::from(page.width()) / clip.pw, f64::from(page.height()) / clip.ph);
    let x = (clip.x * sx).floor().max(0.0) as u32;
    let y = (clip.y * sy).floor().max(0.0) as u32;
    let w = ((clip.w * sx).ceil() as u32).clamp(1, page.width().saturating_sub(x).max(1));
    let h = ((clip.h * sy).ceil() as u32).clamp(1, page.height().saturating_sub(y).max(1));
    let mut png = std::io::Cursor::new(vec![]);
    page.crop_imm(x, y, w, h).write_to(&mut png, image::ImageFormat::Png).context("keeping the card's picture")?;
    Ok(png.into_inner())
}

/// The smallest box, in board units, taken as a clip rather than a slip of the pointer.
const CLIP_MIN: f64 = 12.0;
/// How many characters of a clip's text name it.
const CLIP_LABEL: usize = 40;

const IMAGE_TYPES: [&str; 5] = ["png", "jpg", "jpeg", "webp", "gif"];

/// Start a local model that can see, have it read the blocks of the image, and word what happened. `english` is
/// for what is written on the board, which follows the meeting; what the app says follows the interface.
fn read_image(path: &std::path::Path, binaries: &std::path::Path, model: &std::path::Path, projector: &std::path::Path, english: bool, cancel: &AtomicBool, tx: &std::sync::mpsc::Sender<ImportUpdate>) -> anyhow::Result<ImportPreview> {
    let name = path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned());
    let bytes = std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
    let _ = tx.send(ImportUpdate::Progress(t("import-starting-vision-image").to_string()));
    let shaders = shader_dir_for(model);
    let server = VisionServer::start(binaries, model, projector, shaders.as_deref())?;
    let imported = alcyo_import::image::import_image(&bytes, english, cancel, &mut |png| server.read(png), &mut |done, total| {
        let _ = tx.send(ImportUpdate::Progress(ta!("import-reading-image-block", name = name.clone(), done = done, total = total)));
    })?;
    let mut details = vec![ta!("import-regions-found", found = imported.found, read = imported.read)];
    if imported.capped {
        details.push(ta!("import-regions-capped", limit = alcyo_import::image::MAX_AREAS));
    }
    if imported.read == 0 {
        details.push(t("import-no-text-recognized").to_string());
    }
    let read = imported.read;
    let note = if imported.capped { crate::note!("note-imported-image-capped", name = name, read = read) } else { crate::note!("note-imported-image", name = name, read = read) };
    let ready = if read > 0 { ta!("import-image-ready", name = name.clone()) } else { ta!("import-image-no-text", name = name.clone()) };
    Ok(ImportPreview { name, pages: vec![imported.page], title: None, note, details, ready })
}

/// Download if need be, read the file, and word what happened.
fn read_import(source: ImportSource, vision: Option<Vision>, library: &std::path::Path, english: bool, cancel: &AtomicBool, tx: &std::sync::mpsc::Sender<ImportUpdate>) -> anyhow::Result<ImportPreview> {
    let (name, bytes) = match source {
        ImportSource::Image { path, binaries, model, projector } => return read_image(&path, &binaries, &model, &projector, english, cancel, tx),
        ImportSource::File(path) => {
            let name = path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned());
            (name, std::fs::read(&path).with_context(|| format!("reading {}", path.display()))?)
        }
        ImportSource::Arxiv(id) => {
            let _ = tx.send(ImportUpdate::Progress(ta!("import-downloading-arxiv", id = id.clone())));
            (format!("arXiv {id}"), alcyo_import::arxiv::download(&id, cancel)?)
        }
    };
    let mut imported = alcyo_import::pdf::import_pdf(&bytes, library, english, cancel, &mut |done, total| {
        let _ = tx.send(ImportUpdate::Progress(ta!("import-reading-page", name = name.clone(), done = done, total = total)));
    })?;
    // Pages with no text layer are pictures of text: where the local model can see, it reads them, so they
    // can be pointed at, marked and searched like the rest. Each keeps its page number.
    let mut read_scanned = 0;
    if let Some(vision) = vision.filter(|_| !imported.scanned_pages.is_empty()) {
        let _ = tx.send(ImportUpdate::Progress(t("import-starting-vision-scans").to_string()));
        let shaders = shader_dir_for(&vision.model);
        let server = VisionServer::start(&vision.binaries, &vision.model, &vision.projector, shaders.as_deref())?;
        let count = imported.scanned_pages.len();
        for (k, &i) in imported.scanned_pages.clone().iter().enumerate() {
            if cancel.load(Ordering::Relaxed) {
                anyhow::bail!("cancelled");
            }
            let page = &mut imported.pages[i];
            let number = page.graph.extra.get("underlay").and_then(|u| u.get("no")).cloned();
            let read = alcyo_import::image::import_image(&page.jpeg, english, cancel, &mut |png| server.read(png), &mut |done, total| {
                let _ = tx.send(ImportUpdate::Progress(ta!("import-reading-scan-block", page = k + 1, pages = count, done = done, total = total)));
            })?;
            if read.read > 0 {
                *page = read.page;
                if let (Some(number), Some(underlay)) = (number, page.graph.extra.get_mut("underlay")) {
                    underlay["no"] = number;
                }
                read_scanned += 1;
            }
        }
    }
    let mut details = vec![];
    if imported.refs_skipped > 0 {
        details.push(ta!("import-references-skipped", n = imported.refs_skipped));
    }
    if imported.unread > 0 {
        details.push(ta!("import-board-limit-reached", n = imported.unread));
    }
    if read_scanned > 0 {
        details.push(ta!("import-scans-read", n = read_scanned));
    }
    if imported.scanned > read_scanned {
        // Talk is matched against a page's words, so these can only be turned to by number.
        details.push(ta!("import-scans-not-read", n = imported.scanned - read_scanned));
    }
    let boards = imported.pages.len();
    // What was left out is shown when choosing where the file goes; the transcript keeps what came in.
    let note = crate::note!("note-imported-pdf", name = name, pages = imported.total, boards = boards);
    let ready = if imported.paper { ta!("import-paper-ready", name = name.clone()) } else { ta!("import-pages-ready", name = name.clone()) };
    Ok(ImportPreview { name, pages: imported.pages, title: imported.title, note, details, ready })
}

/// A meeting's title as it is shown. One no one has named is kept as `UNTITLED`, in English: the file keeps that
/// whatever the language, and it is what tells a meeting that names itself from its board apart, so only the
/// showing of it follows the interface's language.
pub(crate) fn shown_title(title: &str) -> String {
    if title.trim().is_empty() || title == alcyo_meetings::UNTITLED {
        t("quick-action-untitled").to_string()
    } else {
        title.to_string()
    }
}

/// The title typed over a meeting's `current` one, to keep: none when it is empty, the same, or the untitled name
/// as it is shown (`shown_untitled`), which kept would stop the meeting naming itself from its board.
fn renamed_to(current: &str, typed: &str, shown_untitled: &str) -> Option<String> {
    let typed = typed.trim();
    let untouched = typed == current || (current == alcyo_meetings::UNTITLED && typed == shown_untitled);
    (!typed.is_empty() && !untouched).then(|| typed.to_string())
}

fn gigabytes(bytes: u64) -> String {
    format!("{:.1} GB", bytes as f64 / 1e9)
}

/// The lines a model answer was for, with the transcript ids they were sent with.
fn spoken(lines: &[Utterance], ids: &[Option<String>]) -> Vec<Spoken> {
    lines.iter().enumerate().map(|(i, l)| Spoken { id: ids.get(i).cloned().flatten(), speaker: l.speaker.clone(), text: l.text.clone() }).collect()
}

fn fingerprint_of(live: &Live) -> String {
    summary::fingerprint(&live.boards(), &Line::spoken(&live.lines))
}

/// What is still to happen to a line, said under it; a line on the board needs nothing.
/// "Also speaking: …" for a line others were heard under, or nothing.
fn also_note(line: &serde_json::Value) -> Option<String> {
    let names: Vec<String> = line["also"]
        .as_array()?
        .iter()
        .filter_map(serde_json::Value::as_str)
        .map(|name| match name.chars().count() {
            0 => t("someone").to_string(),
            1 => ta!("speaker-letter", name = name.to_string()),
            _ => name.to_string(),
        })
        .collect();
    (!names.is_empty()).then(|| ta!("also-speaking", names = names.join(t("list-separator"))))
}

/// Why the board model could not draw a line, as far as what to offer next goes.
#[derive(Clone, Copy, Debug, PartialEq)]
enum LineFailure {
    /// No board model is chosen: choosing one is the way on, not trying again.
    NoModel,
    /// The local model was not there to answer (stopped, ended, restarting).
    Unavailable,
    /// The local model was started and did not come up: said plainly, with the way to its settings.
    DidNotStart,
    Other,
}

/// What a board model's download that stopped says, as the key of its words: the network, the disk, a file that
/// failed its check, or, when that cannot be told, a plain word that it did not finish. Each says what is kept and
/// what Retry does.
fn download_why(error: &str) -> &'static str {
    let lower = error.to_lowercase();
    let any = |signs: &[&str]| signs.iter().any(|sign| lower.contains(sign));
    if any(&["not enough disk space", "no space left", "disk full", "os error 28", "os error 112", "os error 39"]) {
        "model-download-no-space"
    } else if any(&["failed verification"]) {
        "model-download-check-failed"
    } else if any(&["all download sources failed", "dns", "failed to lookup", "resolve", "connect", "timed out", "timeout", "unreachable", "network", "os error 51", "os error 60", "os error 61", "os error 65", "os error 101", "os error 110", "os error 111", "os error 113", "broken pipe", "reset by peer"]) {
        "model-download-offline"
    } else {
        "model-download-failed"
    }
}

/// `text` with no user or password left in an address in it (`scheme://user:pass@host` → `scheme://host`), for the
/// log.
fn without_credentials(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find("://") {
        let (head, tail) = rest.split_at(at + 3);
        out.push_str(head);
        let end = tail.find(|c: char| c == '/' || c.is_whitespace()).unwrap_or(tail.len());
        rest = match tail[..end].rfind('@') {
            Some(user) => &tail[user + 1..],
            None => tail,
        };
    }
    out.push_str(rest);
    out
}

fn line_failure(message: &str) -> LineFailure {
    if alcyo_agent::no_model(message) {
        LineFailure::NoModel
    } else if alcyo_agent::unavailable(message) {
        LineFailure::Unavailable
    } else if alcyo_agent::did_not_start(message) {
        LineFailure::DidNotStart
    } else {
        LineFailure::Other
    }
}

/// Why a line asked for by hand put nothing new on the board, said lightly under it: the board stays as it was, and
/// without a word it read as if nothing had happened (blank.png). Said as it is, the board unchanged: not that what
/// the line says is on it, which an empty answer or an unchanged board does not show.
#[derive(Clone, Copy, Debug, PartialEq)]
enum DrewNothing {
    /// The model gave nothing to draw for it ("-", or nothing at all): the line is kept in the transcript.
    NothingNew,
    /// It answered, but the board came out the same.
    Unchanged,
}

impl DrewNothing {
    /// What an answer to a line came to: `ops` as the model's operations reached the window, and whether the board
    /// they made differs from the one before.
    fn of(ops: &str, changed: bool) -> Option<DrewNothing> {
        if ops.lines().all(|l| matches!(l.trim(), "" | "-")) {
            Some(DrewNothing::NothingNew)
        } else if !changed {
            Some(DrewNothing::Unchanged)
        } else {
            None
        }
    }

    fn text(self) -> &'static str {
        match self {
            DrewNothing::NothingNew => t("line-board-unchanged-said"),
            DrewNothing::Unchanged => t("line-board-unchanged"),
        }
    }
}

/// Lines asked of the board model by hand, typed or drawn again, by meeting and line id, until it answers; and those
/// whose answer drew nothing, which say so. Lines heard while listening are left out: many draw nothing, as they
/// should, and a note under each would be noise.
#[derive(Default)]
struct AskedByHand {
    waiting: Vec<(String, String)>,
    drew_nothing: Vec<(String, String, DrewNothing)>,
}

impl AskedByHand {
    /// Kept short: only the last few lines asked for matter.
    const KEPT: usize = 32;

    fn ask(&mut self, meeting: &str, line: &str) {
        self.drew_nothing.retain(|(m, l, _)| !(m == meeting && l == line));
        self.waiting.push((meeting.to_string(), line.to_string()));
        if self.waiting.len() > Self::KEPT {
            self.waiting.remove(0);
        }
    }

    /// The model answered these lines: any of them asked by hand that drew nothing says so.
    fn answered(&mut self, meeting: &str, lines: &[Option<String>], outcome: Option<DrewNothing>) {
        for line in lines.iter().flatten() {
            let Some(at) = self.waiting.iter().position(|(m, l)| m == meeting && l == line) else { continue };
            self.waiting.remove(at);
            if let Some(outcome) = outcome {
                self.drew_nothing.push((meeting.to_string(), line.clone(), outcome));
                if self.drew_nothing.len() > Self::KEPT {
                    self.drew_nothing.remove(0);
                }
            }
        }
    }

    /// The model could not answer them: the failure is said on the line instead.
    fn failed(&mut self, meeting: &str, lines: &[Option<String>]) {
        self.answered(meeting, lines, None);
    }

    fn note(&self, meeting: &str, line: &str) -> Option<DrewNothing> {
        self.drew_nothing.iter().find(|(m, l, _)| m == meeting && l == line).map(|(_, _, d)| *d)
    }
}

fn line_note(line: &serde_json::Value, model_loading: bool) -> String {
    if line["failed"].as_bool().unwrap_or(false) {
        t("not-drawn").to_string()
    } else if line["ms"].is_null() {
        if model_loading { t("waiting-for-the-model") } else { t("drawing") }.to_string()
    } else {
        String::new()
    }
}

/// How long hearing a line and the board model's answer to it took, for whoever hovers to ask: the model's time,
/// whatever it came to, not that anything was drawn.
fn line_timing(line: &serde_json::Value) -> Option<String> {
    let mut parts = vec![];
    if let Some(ms) = line["heard"]["asrMs"].as_u64() {
        parts.push(ta!("heard-in-ms", ms = ms));
    }
    if let Some(ms) = line["ms"].as_u64().filter(|ms| *ms > 0) {
        parts.push(ta!("board-model-in-ms", ms = ms));
    }
    (!parts.is_empty()).then(|| parts.join(" · "))
}

impl Workbench {
    /// A line was just added: type it in if it was heard, and keep the newest line in view unless the reader
    /// has scrolled back through the meeting.
    fn line_arrived(&mut self, animate: bool) {
        self.line_arrived_at(self.live.lines.len().saturating_sub(1), animate);
    }

    /// The same for the line at `line`: the last, or one put back in its place.
    fn line_arrived_at(&mut self, line: usize, animate: bool) {
        self.transcript_grew();
        let follow = self.near_transcript_tail();
        self.typing.retain(|t| t.line != line);
        self.typing.push(Typing { line, started: Instant::now(), animate, follow });
    }

    fn transcript_tail_gap(&self) -> Option<Pixels> {
        let list = &self.transcript_scroll;
        let footer = list.bounds_for_item(list.item_count().checked_sub(1)?)?;
        // ListState reports item bounds before applying the list's vertical padding.
        let padding = if crate::platform::ipad_layout() { px(18.) } else { px(32.) };
        Some((footer.bottom() + padding - list.viewport_bounds().bottom()).max(px(0.)))
    }

    /// Whether the transcript keeps its newest line in view: decided anew from where it sits only when the reader has
    /// scrolled it since ([`Workbench::transcript_scrolled`]), so they are never pulled back from reading, and follow
    /// again once they scroll to the end themselves.
    fn near_transcript_tail(&mut self) -> bool {
        let scrolled = self.transcript_scrolled.get();
        let (follow, decided) = transcript_follows(self.transcript_follow, self.transcript_scroll.item_count(), scrolled, if scrolled { self.transcript_tail_gap() } else { None });
        self.transcript_follow = follow;
        if decided {
            self.transcript_scrolled.set(false);
        }
        follow
    }

    /// Ease the transcript a step to its end; whether another frame is wanted. Bounded ([`follow_step`]); not while the
    /// transcript is not shown, when the scroll is only queued for its next layout.
    fn follow_transcript(&self, reduce_motion: bool) -> bool {
        let gap = if self.transcript_shown() { self.transcript_tail_gap() } else { None };
        let (step, easing) = follow_step(gap, self.transcript_easing.get(), reduce_motion);
        self.transcript_easing.set(easing);
        match step {
            FollowStep::Still => false,
            FollowStep::Ease(by) => {
                self.transcript_scroll.scroll_by(by);
                true
            }
            FollowStep::Snap { frame } => {
                self.transcript_scroll.scroll_to_end();
                frame
            }
        }
    }

    /// Back to the transcript's newest line, following it again: what the offer and Ctrl+End do.
    fn transcript_to_latest(&mut self, cx: &mut Context<Self>) {
        self.transcript_follow = true;
        self.transcript_unseen = false;
        self.transcript_scrolled.set(false);
        self.transcript_grew();
        self.transcript_scroll.scroll_to_end();
        cx.notify();
    }

    /// New content to follow (a line, a draft that changed): the easing may start again.
    fn transcript_grew(&mut self) {
        self.transcript_easing.set(None);
        self.transcript_end_gap = None;
    }

    /// Whether the transcript is on screen: the side panel out and showing it.
    fn transcript_shown(&self) -> bool {
        let panel = if self.panel.beside_board() { self.panel } else { Panel::Transcript };
        self.side_shown() && panel == Panel::Transcript
    }

    fn reveal_transcript_line(&mut self, line: usize) {
        if line < self.transcript_scroll.item_count()
            && !self.transcript_scroll.bounds_for_item(line).is_some_and(|bounds| {
                let viewport = self.transcript_scroll.viewport_bounds();
                bounds.top() >= viewport.top() && bounds.bottom() <= viewport.bottom()
            })
        {
            // The target can be outside the measured part of the list.
            self.transcript_scroll.scroll_to(gpui_kit::ListOffset { item_ix: line, offset_in_item: px(0.) });
            // Taken there to read an earlier line: the next lines do not take the reader away from it.
            self.transcript_follow = line + 2 >= self.transcript_scroll.item_count();
        }
    }

    fn session(&self) -> &alcyo_agent::Session {
        self.pipeline.session()
    }

    fn editable(&self) -> bool {
        self.live.read_only.is_none() && self.replay.is_none()
    }

    /// What to listen to, as saved.
    fn sources(&self) -> Sources {
        let saved = &self.form.saved;
        let chosen = |id: &str| Some(id.to_string()).filter(|i| !i.is_empty());
        Sources { listen: Listen::from_setting(&saved.listen), microphone: chosen(&saved.input), computer: chosen(&saved.computer) }
    }

    /// Turn the microphone on or off, counting the time it was on towards the meeting.
    fn toggle_mic(&mut self) {
        let was_listening = self.pipeline.listening();
        // Before a voice pack that hears is here, listening may have to wait for it.
        if !was_listening && !self.packs_before_listening() {
            return;
        }
        // Started or stopped by hand: a pause the system made is over (ipad_away.rs).
        self.forget_interruption();
        // Without the microphone's permission, the system asks or Alcyo's dialog says so, rather than listening to nothing.
        if !was_listening && !self.permission_allows_listening() {
            return;
        }
        self.draft = None;
        if !was_listening {
            self.tail_stays();
        }
        let path = if was_listening { None } else { self.keep_for_listening() };
        self.pipeline.toggle_mic(self.sources(), path);
        self.paused = false;
        if !was_listening {
            self.listening_since = Some(Instant::now());
            self.paused_since = None;
            self.span_ms = 0.0;
        } else {
            self.listening_stopped();
        }
    }

    /// With the setting on, a saved meeting keeps what it hears: a file for each time it listens. Where the file for
    /// listening that starts now goes, if one is kept.
    fn keep_for_listening(&mut self) -> Option<PathBuf> {
        let keep = (self.form.saved.keep_audio && self.editable()).then(|| {
            let start = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis());
            let name = format!("audio-{start}.opus");
            self.store.as_ref().and_then(|store| store.audio_path(self.live.id(), &name).ok()).map(|path| (name, start as f64, path))
        });
        keep.flatten().map(|(name, start, path)| {
            self.keeping = Some((name, start));
            path
        })
    }

    /// Listening stopped, by hand or by the system: its time counts towards the meeting, and its file, if kept, is
    /// the meeting's. Paused (the Lock Screen), the time listened is already counted; the audio kept lasted the
    /// pause too.
    fn listening_stopped(&mut self) {
        let ms = self.listening_since.take().map(|since| since.elapsed().as_secs_f64() * 1000.0);
        if let Some(ms) = ms {
            self.live.add_recorded(ms);
        }
        let paused = self.paused_since.take().map_or(0.0, |since| since.elapsed().as_secs_f64() * 1000.0);
        let span = std::mem::take(&mut self.span_ms) + ms.unwrap_or(0.0) + paused;
        if let Some((name, start)) = self.keeping.take() {
            self.live.add_audio(&name, start, span);
            if let Some((file, ms, late_ms)) = self.kept_early.take().filter(|(file, ..)| *file == name) {
                self.live.audio_kept(&file, ms, late_ms);
            }
        }
    }

    /// The listen button: go on when paused, else start or stop.
    fn press_listen(&mut self) {
        if self.paused {
            self.set_listening_paused(false);
        } else {
            self.toggle_mic();
        }
    }

    /// Pause listening, or go on, the meeting's time standing still meanwhile. On a desktop the microphone goes off
    /// and on again (float.rs, tray.rs). On the iPad it stays open and passes silence: the system keeps the app
    /// running in the background only while it records, and listening could not start again from there.
    fn set_listening_paused(&mut self, pause: bool) {
        if pause {
            if !self.pipeline.listening() || self.paused {
                return;
            }
            if cfg!(target_os = "ios") {
                self.pipeline.set_paused(true);
                if let Some(since) = self.listening_since.take() {
                    let ms = since.elapsed().as_secs_f64() * 1000.0;
                    self.live.add_recorded(ms);
                    self.span_ms += ms;
                }
                self.paused_since = Some(Instant::now());
            } else {
                self.toggle_mic();
            }
            self.paused = true;
        } else if self.paused {
            if self.pipeline.listening() {
                // Paused with the microphone open (the iPad's), still asked about as any start is (permission_ui.rs).
                if !self.permission_allows_listening() {
                    return;
                }
                self.pipeline.set_paused(false);
                if let Some(since) = self.paused_since.take() {
                    self.span_ms += since.elapsed().as_secs_f64() * 1000.0;
                }
                self.listening_since = Some(Instant::now());
                self.paused = false;
            } else if self.editable() {
                // Starting again ends the pause (toggle_mic).
                self.toggle_mic();
            }
        }
    }

    /// What the iPad's Live Activity shows now, or None when not listening.
    fn live_shown(&self) -> Option<crate::live_activity::Shown> {
        // Paused by the system (a call, Siri, another app taking the microphone), listening is still the meeting's:
        // the card stays, paused, rather than ending and having to start again from the background, which
        // ActivityKit does not allow.
        let by_system = self.paused_by_system();
        if !self.pipeline.listening() && !by_system {
            return None;
        }
        let last = self.live.lines.iter().rev().find(|l| !l["manual"].as_bool().unwrap_or(false) && !alcyo_meetings::is_gone(l));
        let field = |key: &str| last.and_then(|l| l[key].as_str()).unwrap_or_default().to_string();
        Some(crate::live_activity::Shown {
            title: shown_title(self.live.title()),
            speaker: field("speaker"),
            line: field("text"),
            paused: self.paused || by_system,
            elapsed: self.recorded().as_secs_f64(),
            board_waits: self.board_waits_for_return(),
        })
    }

    /// Keep the Live Activity in step, and do what its buttons and the Control Center control ask.
    fn pump_live_activity(&mut self, changed: &mut bool) {
        use crate::live_activity::Command;
        while let Some(command) = self.live_activity.command() {
            *changed = true;
            alcyo_diag::event("live_activity.command", serde_json::json!({ "command": format!("{command:?}") }));
            match command {
                Command::Pause => self.set_listening_paused(true),
                Command::Resume if self.paused_by_system() => self.resume_pressed(),
                Command::Resume => self.set_listening_paused(false),
                Command::Stop if self.pipeline.listening() => self.toggle_mic(),
                // Paused by the system, the microphone is already closed: stopping ends the meeting's listening.
                Command::Stop if self.paused_by_system() => {
                    self.forget_interruption();
                    self.session().wrap_up();
                }
                Command::Start if !self.pipeline.listening() && self.editable() => self.toggle_mic(),
                Command::Stop | Command::Start => {}
            }
        }
        let shown = self.live_shown();
        self.live_activity.sync(shown);
    }

    /// Show a meeting's files in the system's file manager: its folder, or its file when it has no folder yet.
    fn open_meeting_folder(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(store) = &self.store else { return };
        match store.meeting_paths(id) {
            Ok((_, folder)) if folder.is_dir() => cx.open_with_system(&folder),
            Ok((file, _)) => cx.reveal_path(&file),
            Err(e) => {
                self.notice = Some(format!("{e:#}"));
                cx.notify();
            }
        }
    }

    /// Draw every animation at rest, or let things move again.
    fn set_reduce_motion(&mut self, on: bool, cx: &mut Context<Self>) {
        self.form.saved.reduce_motion = on;
        if let Err(e) = self.form.saved.save() {
            self.form.note = Some(format!("{e:#}"));
        }
        cx.set_reduce_motion(motion::reduced(on));
        cx.notify();
    }

    fn set_keep_audio(&mut self, on: bool, cx: &mut Context<Self>) {
        self.form.saved.keep_audio = on;
        if let Err(e) = self.form.saved.save() {
            self.form.note = Some(format!("{e:#}"));
        }
        cx.notify();
    }

    /// Put the listening so far into the meeting before it is saved, and go on counting from here.
    fn count_listening(&mut self) {
        if let Some(since) = self.listening_since.replace(Instant::now()) {
            self.live.add_recorded(since.elapsed().as_secs_f64() * 1000.0);
        } else {
            self.listening_since = None;
        }
    }

    /// The time the microphone has been on for this meeting, counting now.
    fn recorded(&self) -> Duration {
        Duration::from_millis(self.live.recorded_ms() as u64) + self.listening_since.map_or(Duration::ZERO, |since| since.elapsed())
    }

    fn edit_title(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.editable() {
            return;
        }
        let title = shown_title(self.live.title());
        self.title_input.update(cx, |state, cx| {
            state.set_value(title, window, cx);
            state.focus(window, cx);
            state.select_all(window, cx);
        });
        self.editing_title = true;
        cx.notify();
    }

    fn finish_title(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !std::mem::take(&mut self.editing_title) {
            return;
        }
        let typed = self.title_input.read(cx).value().to_string();
        if let Some(title) = renamed_to(self.live.title(), &typed, t("quick-action-untitled")) {
            self.live.set_title(&title);
        }
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// Hear with Apple's recognizer or the speech models, in `language`, which both follow.
    fn choose_speech(&mut self, system: bool, language: Option<&str>, cx: &mut Context<Self>) {
        let saved = &mut self.form.saved;
        saved.system_speech = system;
        if let Some(language) = language {
            saved.speech_language = language.to_string();
        }
        if let Err(e) = saved.save() {
            self.form.note = Some(format!("{e:#}"));
        }
        self.pipeline.set_speech(Speech { helper: self.speech_helper.clone(), system, language: saved.speech_language.clone() });
        self.hearing = None;
        cx.notify();
    }

    fn glossary(&self) -> Glossary {
        Glossary::parse(&self.form.saved.glossary)
    }

    /// Keep `glossary` from now on: for hearing, in the settings file, and in the text view.
    fn set_glossary(&mut self, glossary: Glossary, window: &mut Window, cx: &mut Context<Self>) {
        let text = glossary.to_text();
        self.form.saved.glossary = text.clone();
        let _ = glossary;
        self.refresh_people();
        if let Err(e) = self.form.saved.save() {
            self.form.note = Some(format!("{e:#}"));
        }
        self.form.glossary.update(cx, |state, cx| {
            if state.value().as_ref() != text {
                state.set_value(text, window, cx);
            }
        });
        cx.notify();
    }

    /// Add the name in the fields below the list, or put it in place of the one being changed. A name already
    /// in the glossary gains the ways it is heard.
    fn submit_glossary_term(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.form.glossary_name.read(cx).value().trim().to_string();
        if name.is_empty() {
            return;
        }
        let heard_text = self.form.glossary_heard.read(cx).value().to_string();
        let mut heard: Vec<String> = vec![];
        for h in heard_text.split([',', '，', '、', ';', '；']).map(str::trim) {
            if !h.is_empty() && h != name && !heard.iter().any(|x| x == h) {
                heard.push(h.to_string());
            }
        }
        let term = alcyo_agent::sound::Term { text: name, heard };
        let mut glossary = self.glossary();
        match self.form.glossary_editing.take() {
            Some(i) if i < glossary.terms.len() => glossary.terms[i] = term,
            _ => {
                glossary.merge(Glossary { terms: vec![term], ..Glossary::default() });
            }
        }
        for field in [&self.form.glossary_name, &self.form.glossary_heard] {
            field.update(cx, |state, cx| state.set_value("", window, cx));
        }
        self.form.glossary_note = None;
        self.set_glossary(glossary, window, cx);
        self.form.glossary_name.update(cx, |state, cx| state.focus(window, cx));
    }

    fn edit_glossary_term(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(term) = self.glossary().terms.get(index).cloned() else { return };
        self.form.glossary_name.update(cx, |state, cx| state.set_value(term.text, window, cx));
        self.form.glossary_heard.update(cx, |state, cx| state.set_value(term.heard.join(", "), window, cx));
        self.form.glossary_editing = Some(index);
        self.form.glossary_name.update(cx, |state, cx| state.focus(window, cx));
        cx.notify();
    }

    fn cancel_glossary_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.form.glossary_editing = None;
        for field in [&self.form.glossary_name, &self.form.glossary_heard] {
            field.update(cx, |state, cx| state.set_value("", window, cx));
        }
        cx.notify();
    }

    fn remove_glossary_term(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let mut glossary = self.glossary();
        if index >= glossary.terms.len() {
            return;
        }
        glossary.terms.remove(index);
        match self.form.glossary_editing {
            Some(i) if i == index => self.cancel_glossary_edit(window, cx),
            Some(i) if i > index => self.form.glossary_editing = Some(i - 1),
            _ => {}
        }
        self.set_glossary(glossary, window, cx);
    }

    /// Add the names in a file: the glossary's own text, or a spreadsheet's rows saved as CSV or TSV.
    fn import_glossary(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let answer = cx.prompt_for_paths(gpui_kit::PathPromptOptions { files: true, directories: false, multiple: false, prompt: None });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = answer.await else { return };
            let Some(path) = paths.into_iter().next() else { return };
            let file = path.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
            let read = std::fs::read(&path).map(|bytes| String::from_utf8_lossy(&bytes).into_owned());
            let _ = this.update_in(cx, |this, window, cx| {
                let found = match read {
                    Ok(text) => Glossary::import(&text),
                    Err(e) => {
                        this.form.glossary_note = Some(ta!("could-not-read-the-glossary", error = format!("{e}")));
                        cx.notify();
                        return;
                    }
                };
                if found.is_empty() {
                    this.form.glossary_note = Some(ta!("no-names-found-in", file = file));
                    cx.notify();
                    return;
                }
                let mut glossary = this.glossary();
                let (added, updated) = glossary.merge(found);
                this.form.glossary_note = Some(ta!("glossary-imported", added = added, updated = updated, file = file));
                this.set_glossary(glossary, window, cx);
            });
        })
        .detach();
    }

    /// Save the glossary to a file: CSV, for a spreadsheet, when the name ends so; otherwise its own text.
    fn export_glossary(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let glossary = self.glossary();
        let directory = self.export_dir.clone().unwrap_or_else(|| {
            let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map_or_else(|| self.data.clone(), PathBuf::from);
            Some(home.join("Documents")).filter(|d| d.is_dir()).unwrap_or(home)
        });
        let answer = cx.prompt_for_new_path(&directory, Some("glossary.txt"));
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(path))) = answer.await else { return };
            let csv = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("csv"));
            let mut text = if csv { glossary.to_csv() } else { glossary.to_text() };
            if !text.ends_with('\n') {
                text.push('\n');
            }
            let file = path.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
            let written = std::fs::write(&path, text);
            if written.is_ok() {
                crate::platform::share_file(&path);
            }
            let _ = this.update(cx, |this, cx| {
                this.form.glossary_note = Some(match written {
                    Ok(()) => ta!("glossary-exported", count = glossary.terms.len(), file = file),
                    Err(e) => ta!("could-not-save-the-glossary", error = format!("{e}")),
                });
                cx.notify();
            });
        })
        .detach();
    }

    /// The glossary's card in Settings: a row a name with the ways it is misheard, and fields to add or change
    /// one; or all of it as text, for pasting many at once. Import and export are at its top.
    fn glossary_card(&self, cx: &mut Context<Self>) -> Vec<gpui_kit::AnyElement> {
        let glossary = self.glossary();
        let as_text = self.form.glossary_as_text;
        let editing = self.form.glossary_editing;
        let line = rgb(pal().line);
        let choice = |id: &'static str, label: &'static str, on: bool| Quiet::new(id).label(label).choice(on);
        let top = div()
            .flex()
            .items_center()
            .gap_3()
            .px_4()
            .py_3()
            .child(div().flex_1().min_w_0().text_small().text_color(rgb(pal().muted)).child(t("names-as-they-should-be-2")))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .p(px(2.))
                    .gap(px(2.))
                    .border_1()
                    .border_color(line)
                    .rounded(px(5.))
                    .bg(rgb(pal().paper))
                    .child(choice("glossary-list", t("list"), !as_text).on_click(cx.listener(|this, _, _, cx| {
                        this.form.glossary_as_text = false;
                        cx.notify();
                    })))
                    .child(choice("glossary-text", t("text"), as_text).on_click(cx.listener(|this, _, window, cx| {
                        this.cancel_glossary_edit(window, cx);
                        this.form.glossary_as_text = true;
                        cx.notify();
                    }))),
            )
            .child(Quiet::new("glossary-import").outline().icon("import", 13.).label(t("import")).tooltip(t("a-glossary-file-or-a")).on_click(cx.listener(|this, _, window, cx| this.import_glossary(window, cx))))
            .child(Quiet::new("glossary-export").outline().icon("file-down", 13.).label(t("export")).disabled(glossary.is_empty()).tooltip(t("as-text-or-as-csv")).on_click(cx.listener(|this, _, window, cx| this.export_glossary(window, cx))));
        let mut rows = vec![top.into_any_element()];
        if as_text {
            rows.push(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .px_4()
                    .py_3()
                    .child(div().h(px(220.)).border_1().border_color(line).rounded(px(6.)).bg(rgb(pal().paper)).p_2().text_ui().child(crate::scribble::area(&self.form.glossary, Textarea::new(&self.form.glossary))))
                    .child(div().text_small().text_color(rgb(pal().muted)).child(t("one-name-a-line-ways")))
                    .into_any_element(),
            );
            return rows;
        }
        if glossary.is_empty() {
            rows.push(div().px_4().py_4().text_ui().text_color(rgb(pal().faint)).child(t("no-names-yet-add-one")).into_any_element());
        } else {
            let keys: Vec<u64> = glossary.terms.iter().enumerate().map(|(i, term)| row_key(&(&term.text, &term.heard, editing == Some(i)))).collect();
            self.form.glossary_scroll.sync(keys);
            let workbench = cx.entity().downgrade();
            let list = gpui_kit::list(self.form.glossary_scroll.state.clone(), move |i, _, cx| {
                workbench.update(cx, |_, cx| {
                    let term = &glossary.terms[i];
                    let chosen = editing == Some(i);
                    div()
                        .id(("glossary-term", i))
                        .flex()
                        .items_center()
                        .gap_3()
                        .px_4()
                        .py(px(theme::space::S))
                        .when(i > 0, |d| d.border_t_1().border_color(line))
                        .when(chosen, |d| d.bg(rgb(pal().selected)))
                        .hover(|d| d.bg(rgb(pal().selected)))
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _, window, cx| this.edit_glossary_term(i, window, cx)))
                        .child(div().flex_none().w(px(180.)).overflow_hidden().text_ellipsis().whitespace_nowrap().text_ui().font_weight(gpui_kit::FontWeight::MEDIUM).child(term.text.clone()))
                        .child(div().flex_1().min_w_0().flex().flex_wrap().gap_1().children(term.heard.iter().map(|h| {
                            div().px(px(theme::space::S)).py(px(1.)).rounded(px(4.)).border_1().border_color(line).bg(rgb(pal().paper)).text_small().text_color(rgb(pal().muted)).child(h.clone())
                        })))
                        .child(Quiet::new(("glossary-remove", i)).icon("x", 10.).square(px(20.)).tooltip(t("delete")).on_click(cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            this.remove_glossary_term(i, window, cx);
                        })))
                        .into_any_element()
                }).unwrap_or_else(|_| div().into_any_element())
            })
            .with_sizing_behavior(gpui_kit::ListSizingBehavior::Infer)
            .w_full()
            .max_h(px(300.));
            rows.push(list.into_any_element());
        }
        rows.push(
            div()
                .flex()
                .items_center()
                .gap_2()
                .px_4()
                .py_3()
                .bg(rgb(pal().paper))
                .child(div().w(px(180.)).flex_none().child(crate::scribble::field(&self.form.glossary_name, Input::new(&self.form.glossary_name).small())))
                .child(div().flex_1().min_w_0().child(crate::scribble::field(&self.form.glossary_heard, Input::new(&self.form.glossary_heard).small())))
                .child(
                    Quiet::new("glossary-submit")
                        .solid()
                        .when(editing.is_none(), |b| b.icon("plus", 11.))
                        .label(if editing.is_some() { t("save") } else { t("add") })
                        .on_click(cx.listener(|this, _, window, cx| this.submit_glossary_term(window, cx))),
                )
                .when(editing.is_some(), |d| d.child(Quiet::new("glossary-cancel").label(t("cancel")).on_click(cx.listener(|this, _, window, cx| this.cancel_glossary_edit(window, cx)))))
                .into_any_element(),
        );
        rows
    }

    fn dirty(&self) -> bool {
        self.store.is_some() && self.live.read_only.is_none() && self.live.changes != self.saved_changes && worth_writing_live(&self.live)
    }

    fn pump(&mut self, cx: &mut Context<Self>) {
        self.pump_tray(cx);
        let mut changed = false;
        // What happens from here on is put down to the meeting open now, and memory is watched while listening.
        alcyo_diag::set_meeting(Some(self.live.id()));
        alcyo_diag::set_listening(self.pipeline.listening());
        {
            let mut ink = self.ink.borrow_mut();
            let before = (ink.base.level, ink.detail.as_ref().map(|(t, c)| (t.level, *c)));
            ink.maintain_sharpness();
            changed |= (ink.base.level, ink.detail.as_ref().map(|(t, c)| (t.level, *c))) != before;
            // Hints go to the model with the next line it is asked about.
            if let Some(hint) = ink.hints.take().filter(|_| self.replay.is_none()) {
                self.session().set_hint(hint);
            }
        }
        if let Some(since) = self.listening_since {
            let second = since.elapsed().as_secs();
            changed |= std::mem::replace(&mut self.clock_second, second) != second;
        }
        if cfg!(target_os = "ios") {
            self.pump_background_draw();
            self.pump_live_activity(&mut changed);
        }
        // On the iPad, an external display coming or going, looked for about once a second.
        if cfg!(target_os = "ios") && !self.away.hidden && self.ipad_second_passed() {
            self.watch_room_display(cx);
        }
        // On the iPad, the floating board: what its buttons asked for, and its next frame.
        if cfg!(target_os = "ios") {
            self.float_tick(&mut changed, cx);
        }
        // On the iPad, the bars step back a while after the last touch.
        changed |= crate::platform::ipad_layout() && self.form.saved.fade_tools && self.ipad.fade_changed(self.pipeline.listening());
        self.edit_tick(&mut changed, cx);
        // Once at launch: iPadOS ends an app whose microphone switch changes, so a return from Settings can be a launch.
        if !self.permission.looked_at_launch() {
            self.permission_returned(cx);
        }
        // Started from the tray or the floating window, the dialog is in the main window, which comes forward.
        if self.permission.wants_window() {
            self.show_main(cx);
        }
        while let Ok(event) = self.pipeline.events.try_recv() {
            changed = true;
            if let Event::Agent(update) = &event {
                self.status = self.status.after(update);
            }
            match event {
                Event::Agent(Update::Loading) => {
                    alcyo_diag::event("model.compile_cache", serde_json::json!({ "hit": shaders_ready(&self.models) }));
                    self.preparing = Some(Preparing { started: Instant::now(), first_time: !shaders_ready(&self.models), done: 0, total: 0, dismissed: false });
                }
                Event::Agent(Update::Preparing { done, total }) => {
                    if let Some(preparing) = &mut self.preparing {
                        (preparing.done, preparing.total) = (done, total);
                    }
                }
                Event::Agent(Update::Ready) => {
                    if self.preparing.take().is_some() {
                        note_shaders_ready(&self.models);
                        self.storage.changed();
                    }
                    self.needs_model = false;
                }
                // Said in the status (`ModelStatus::after`), which offers the model's settings; why is in the log,
                // and on the board with the line that was waiting.
                Event::Agent(Update::StartFailed(message)) => {
                    self.preparing = None;
                    eprintln!("the board model did not start: {message}");
                }
                Event::Agent(Update::NoModel) => {
                    self.preparing = None;
                    self.needs_model = true;
                    // Not over a meeting with something in it, its kept sound included: that can be replayed and exported.
                    if !shows_something(&self.live) {
                        self.panel = Panel::Settings;
                        self.settings_tab = SettingsTab::Model;
                    }
                }
                // Rises at once and falls away gently, so the bar reads as speech rather than flicker.
                Event::Level(peak) => self.level = alcyo_audio::loudness(peak).max(self.level * 0.9),
                Event::Heard { meeting, speaker, text, asr_ms } => {
                    if meeting == self.session().meeting() {
                        self.live.add_line(speaker.as_deref(), &text, asr_ms);
                        self.line_arrived(true);
                    }
                }
                Event::Draft { meeting, draft, said_from } => {
                    // A draft of a meeting left, coming late, is neither shown nor noted as this one's. The meeting is
                    // the one sound is heard for, which a page turned while listening does not change.
                    if meeting != self.pipeline.meeting_heard() {
                        continue;
                    }
                    if self.diag.drafted != Some(draft.utterance) {
                        self.diag.drafted = Some(draft.utterance);
                        alcyo_diag::event("speech.draft", serde_json::json!({ "utterance": draft.utterance }));
                    }
                    if self.circle_hears() && ipad_circle_edit::voice_hears_draft(self.voice_take, draft.utterance, said_from) {
                        // Said over a circle on the iPad after Voice: the command's words, never the draft line.
                        self.lasso_draft(draft);
                    } else if self.editable() {
                        self.draft_follow = self.near_transcript_tail();
                        self.transcript_grew();
                        self.draft = Some(draft);
                        self.draft_at = Instant::now();
                        // Someone is still talking: a turn held for the board waits for them to finish.
                        self.session().heard_speech();
                    }
                }
                Event::Spoken { meeting, sentence, said, speech } => {
                    // A sentence another meeting's sound gave, coming late, leaves this one's draft be.
                    let ours = meeting == self.pipeline.meeting_heard();
                    if ends_draft(self.draft.as_ref().map(|d| d.utterance), sentence.utterance, ours) {
                        self.draft = None;
                    }
                    if ours {
                        // To the board as it is now, on whatever page.
                        let meeting = self.session().meeting();
                        // Said over a circle on the iPad after Voice was tapped: a command for it, never a line (item 7). Only
                        // the next stretch of speech begun since, by its samples, with its other slices (voice_takes).
                        let takes = self.circle_hears() && {
                            let (takes, after) = ipad_circle_edit::voice_takes(self.voice_take, meeting, speech, sentence.utterance, said);
                            self.voice_take = after;
                            takes
                        };
                        if takes {
                            self.lasso_heard(meeting, sentence, said, speech, cx);
                        } else {
                            // Words a draft showed as the command, after all the meeting's: they go, the card of a
                            // command heard before (and its Add to transcript) staying.
                            if self.lasso.as_ref().is_some_and(|l| l.drafted_only()) {
                                self.lasso = None;
                            }
                            self.hear_sentence(meeting, sentence, said, cx);
                        }
                    }
                }
                Event::Agent(Update::Drawn { meeting, graph, ops, lines, ids, asr_ms, llm_ms, ended }) => {
                    if meeting != self.session().meeting() {
                        continue;
                    }
                    self.exit_replay(cx);
                    // Said, and timed, only for a script's meeting: a user's meeting writes nothing of itself out.
                    let tells = self.tells();
                    if tells {
                        println!("{{\"ops\":{},\"board\":{}}}", serde_json::json!(&ops), serde_json::json!(graph.describe()));
                    }
                    self.next_batch += 1;
                    let id = self.next_batch;
                    let arrived = Instant::now();
                    // A rewrite may have taken away what strokes were drawn over: they stay where they were.
                    let graph = if graph.has_loose_anchors() {
                        let before = self.ink.borrow().targets.clone();
                        self.session().settle_anchors(&before)
                    } else {
                        graph
                    };
                    let mut ink = self.ink.borrow_mut();
                    ink.tells = tells;
                    // The same board again (about half the replies in a long meeting, most of them "-"): not laid out
                    // anew. Everything else below goes on as for any reply.
                    let strokes = if ink.keep_if_unchanged(&graph) { 0 } else { ink.update(&graph, id) };
                    if strokes > 0 && tells {
                        let text = lines.last().map_or(String::new(), |l| l.text.clone());
                        ink.timings.push(Timing { id, text, asr_ms, llm_ms, batch: lines.len(), ended, arrived, first_ink: None, strokes });
                    }
                    let memory = ink.board.snapshot();
                    drop(ink);
                    self.offer_topic_board(&graph);
                    let outcome = DrewNothing::of(&ops, graph != self.live.graph);
                    self.asked.answered(self.live.id(), &ids, outcome);
                    self.live.model_drew(&spoken(&lines, &ids), graph, memory, &ops, llm_ms);
                }
                Event::Agent(Update::Failed { meeting, message, lines, ids }) => {
                    if meeting != self.session().meeting() {
                        continue;
                    }
                    eprintln!("model failed: {message}");
                    self.asked.failed(self.live.id(), &ids);
                    self.live.model_failed(&spoken(&lines, &ids));
                    // The local model not being there (stopped, ended, restarting) is said plainly; the details are in
                    // the log above, not an address and an error number on the board. With no model chosen at all,
                    // trying again cannot help: the way on is to choose one, which the status and the line offer.
                    self.notice = Some(match line_failure(&message) {
                        LineFailure::NoModel => {
                            self.needs_model = true;
                            t("no-board-model-line-kept").to_string()
                        }
                        LineFailure::Unavailable => t("local-model-missed-lines").to_string(),
                        LineFailure::DidNotStart => t("board-model-did-not-start-line").to_string(),
                        LineFailure::Other => crate::ta!("the-model-did-not-answer", error = format!("{message}")),
                    });
                }
                Event::Agent(Update::WrappedUp { meeting }) => {
                    self.import_board_finished(meeting);
                    if let Some((_, script)) = self.script_waiting_for_board.filter(|(stamp, _)| *stamp == meeting) {
                        self.script_waiting_for_board = None;
                        self.finish_script(script, cx);
                    }
                }
                Event::Agent(Update::Redrawn { meeting, edit, page, graph, scope, ms }) => {
                    if meeting == self.session().meeting() {
                        self.exit_replay(cx);
                        println!("{{\"redrawn\":{edit},\"scope\":\"{scope}\",\"ms\":{ms}}}");
                        self.redraw_answered(edit, page, Some(graph), None, cx);
                    }
                }
                Event::Agent(Update::RedrawFailed { meeting, edit, page, message }) => {
                    if meeting == self.session().meeting() {
                        self.redraw_answered(edit, page, None, Some(message), cx);
                    }
                }
                Event::Agent(Update::Commanded { meeting, seq, ops }) => {
                    if meeting == self.session().meeting() {
                        // Only a typed request asks the model; an answer for any other is no one's.
                        if self.circle_edit_asked(seq) {
                            self.circle_edit_answered(ops, cx);
                        }
                    }
                }
                Event::Agent(Update::Tidying { meeting, done, total }) => {
                    if let Some(tidying) = self.tidying.as_mut().filter(|t| t.meeting == meeting) {
                        (tidying.done, tidying.total) = (done, total);
                    }
                }
                Event::Agent(Update::Tidied { meeting, graph, ms }) => {
                    if self.tidying.as_ref().is_some_and(|t| t.meeting == meeting) {
                        if meeting == self.session().meeting() {
                            println!("{{\"tidied\":{},\"ms\":{ms}}}", matches!(graph, Ok(Some(_))));
                            self.tidied(graph, cx);
                        } else {
                            self.tidying = None;
                        }
                    }
                }
                Event::Agent(Update::SlowToStop) => {
                    self.notice = Some(t("local-model-slow-to-stop").to_string());
                }
                Event::NothingHears => {
                    alcyo_diag::event("speech.engine", serde_json::json!({ "with": null }));
                    self.hearing = None;
                }
                Event::Hearing { with, note } => {
                    alcyo_diag::event("speech.engine", serde_json::json!({ "with": with, "note": note }));
                    if let Some(note) = note {
                        self.notice = Some(crate::ta!("apple-s-speech-recognition-did", error = format!("{note}")));
                    }
                    self.hearing = Some(with);
                }
                Event::ListenFailed { stop, error, blocked, no_microphone } => self.listen_failed(&stop, error, blocked, no_microphone),
                Event::Refused(need) => self.permission_refused(need),
                Event::PermissionAnswered(granted) => self.permission_answered(granted),
                Event::Agent(Update::Broken(message)) | Event::Failed(message) => {
                    self.preparing = None;
                    eprintln!("failed: {message}");
                    // The board model not coming up is said plainly, with the way to its settings beside it (the
                    // notice's button); what llama-server said is in the log above.
                    self.notice = Some(if alcyo_agent::did_not_start(&message) { t("board-model-did-not-start-retry").to_string() } else { message });
                }
                Event::Session(event) => self.session_changed(event),
                Event::ResumeFailed { attempt, error } => self.resume_failed(attempt, error),
                Event::Kept { file, ms, late_ms } => {
                    // Usually after listening stopped and entered the file in this meeting. Before that, only the file
                    // still being kept now waits for it. Another meeting's file changes nothing here: only a new
                    // meeting left with nothing but that sound to come is saved with it now (`hold_left_sound`).
                    if self.live.audio_kept(&file, ms, late_ms) {
                        self.left_sound.retain(|held| !held.files.contains(&file));
                    } else if self.keeping.as_ref().is_some_and(|(name, _)| *name == file) {
                        self.kept_early = Some((file, ms, late_ms));
                    } else if let Some(mut live) = left_sound_kept(&mut self.left_sound, &file, ms, late_ms) {
                        self.save_left_sound(&mut live);
                    }
                }
                Event::HeardToEnd { stream } => self.tail_heard(stream, cx),
                Event::Done { meeting, heard_to_end } => {
                    self.script_heard_to_end = heard_to_end;
                    // Wrapped up only while the script's meeting is the one shown, never another opened since.
                    if meeting == self.pipeline.meeting_heard() && self.session().wrap_up_now() {
                        self.script_waiting_for_board = Some((self.session().meeting(), meeting));
                    } else {
                        self.finish_script(meeting, cx);
                    }
                }
            }
        }
        changed |= self.ink.borrow_mut().found_tick();
        if let Some((line, at)) = self.jumped_line {
            if at.elapsed() > JUMP_SHOWN {
                self.jumped_line = None;
                changed = true;
            } else if at.elapsed() < JUMP_SCROLLING {
                // A list scrolls only once it has been laid out, which the transcript may not have
                // been if another panel was showing.
                self.reveal_transcript_line(line);
                changed = true;
            }
        }
        if self.draft.is_some() && self.draft_at.elapsed() > DRAFT_KEPT {
            self.draft = None;
            changed = true;
        }
        changed |= self.lasso_tick();
        // The reader scrolled back while a line was being typed in or a draft grew: neither pulls them down again.
        if !self.near_transcript_tail() {
            self.draft_follow = false;
            self.typing.iter_mut().for_each(|t| t.follow = false);
        }
        if self.draft.is_some() && self.draft_follow && self.typing.is_empty() {
            changed |= self.follow_transcript(cx.reduce_motion());
        }
        if !self.typing.is_empty() {
            // The newest line decides whether the list follows.
            if self.typing.last().is_some_and(|t| t.follow) {
                self.follow_transcript(cx.reduce_motion());
            }
            // Each is kept a little past its last character, so the list is laid out before it stops following.
            let lines = &self.live.lines;
            for typing in &self.typing {
                let len = lines.get(typing.line).and_then(|l| l["text"].as_str()).map_or(0, |t| t.chars().count());
                if typing.animate && typing.chars() >= len && !self.typed.contains(&typing.line) {
                    self.typed.push(typing.line);
                    // Only the last few need it; an older line has long since settled.
                    if self.typed.len() > 32 {
                        self.typed.remove(0);
                    }
                }
            }
            self.typing.retain(|typing| {
                let len = lines.get(typing.line).and_then(|l| l["text"].as_str()).map_or(0, |t| t.chars().count());
                let typed = !typing.animate || typing.chars() >= len;
                !(typed && typing.started.elapsed() > JUMP_SCROLLING)
            });
            changed = true;
        }
        // A meeting with something in it is never covered while the model gets ready; looked at only until it is.
        if let Some(preparing) = &mut self.preparing {
            preparing.step_aside_for(|| shows_something(&self.live));
        }
        // The bar has to keep moving even while nothing is reported.
        changed |= self.preparing.as_ref().is_some_and(Preparing::showing);
        // A status held steady is shown as it is once it has lasted.
        changed |= self.waiting_shown.settling() || self.packs.settling();
        self.pump_probe(&mut changed);
        self.pump_import(&mut changed);
        self.pump_incoming(&mut changed, cx);
        self.pump_quick_actions(&mut changed, cx);
        self.pump_replay(&mut changed, cx);
        self.pump_share(&mut changed);
        self.pump_summary(&mut changed, cx);
        self.pump_download(&mut changed);
        self.pump_packs(&mut changed);
        self.pump_search(&mut changed);
        self.pump_update(&mut changed);
        if self.switch.wanted && !self.switch.swapping {
            self.swap_board_model(cx);
            changed = true;
        }
        // Where the map was dragged to is remembered once it is let go, not at every step of the way.
        if self.map_moved && !cx.has_active_drag() {
            self.map_moved = false;
            if let Err(e) = self.form.saved.save() {
                self.form.note = Some(format!("{e:#}"));
            }
        }
        changed |= self.autosave();
        if changed {
            cx.notify();
        }
    }

    /// Whether what happens is said on standard output now: only in a script's meeting, while it is shown.
    fn tells(&self) -> bool {
        script_meeting_shown(self.script_meeting, self.pipeline.meeting_heard())
    }

    /// Give the saves and the screen a moment, then leave. Only used by scripted runs, for `script`, the meeting the
    /// script was started in: once another meeting is shown (or that one again), the run says so and does nothing to
    /// the meeting on screen, neither summing it up nor leaving under it. One whose recording was not heard to its end
    /// says so on its done line, and is not summed up from what part of it was heard, nor when nothing was said.
    fn finish_script(&mut self, script: u64, cx: &mut Context<Self>) {
        if script != self.pipeline.meeting_heard() {
            println!("{{\"done\":true,\"rss_mb\":{},\"meeting_left\":true}}", rss_mb());
            return;
        }
        if self.script_heard_to_end {
            println!("{{\"done\":true,\"rss_mb\":{}}}", rss_mb());
        } else {
            println!("{{\"done\":true,\"rss_mb\":{},\"heard_to_end\":false}}", rss_mb());
        }
        let said = self.live.lines.iter().any(Line::is_spoken);
        if sums_up_script(self.summarize_when_done, self.script_heard_to_end, said) {
            self.panel = Panel::Summary;
            self.script_summary_for = Some(script);
            self.make_summary(cx);
        } else if self.exit_when_done {
            self.exit_soon(script, cx);
        }
    }

    /// Leave in a moment, unless by then another meeting than the script's is shown: with 0 only when the meeting was
    /// saved and its recording, if it had one, heard to its end ([`script_exit_code`]).
    fn exit_soon(&self, script: u64, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(6)).await;
            let left = this.update(cx, |this, _| (this.pipeline.meeting_heard() == script).then(|| (this.flush().is_ok(), this.script_heard_to_end)));
            let (saved, heard_to_end) = match left {
                Ok(None) => {
                    eprintln!("not leaving: another meeting is shown than the script's");
                    return;
                }
                Ok(Some(done)) => done,
                // The window gone first: nothing is known to be saved.
                Err(_) => (false, false),
            };
            println!("{{\"exit_save_ok\":{saved}}}");
            let code = script_exit_code(saved, heard_to_end);
            if code != 0 {
                eprintln!("leaving with {code}: {}", if saved { "the recording was not heard to its end" } else { "the meeting was not saved" });
            }
            std::process::exit(code);
        })
        .detach();
    }

    fn pump_summary(&mut self, changed: &mut bool, cx: &mut Context<Self>) {
        let Some(job) = &mut self.summary.job else { return };
        let mut finished = None;
        loop {
            match job.updates.try_recv() {
                Ok(SummaryUpdate::Step(done, total)) => {
                    job.step = Some((done, total));
                    *changed = true;
                }
                Ok(SummaryUpdate::Finished(result)) => {
                    finished = Some(result);
                    break;
                }
                Err(TryRecvError::Disconnected) => {
                    finished = Some(Err("the summary did not finish".to_string()));
                    break;
                }
                Err(TryRecvError::Empty) => break,
            }
        }
        let Some(result) = finished else { return };
        let job = self.summary.job.take().expect("checked above");
        *changed = true;
        match result {
            Ok(text) => {
                // Only the script's own summary (--summarize), in its meeting.
                if self.script_summary_for.is_some() && self.tells() {
                    println!("{{\"summary\":{}}}", serde_json::json!(&text));
                }
                if job.had_text || !self.live.summary().trim().is_empty() || self.summary.edits != job.edits {
                    self.summary.draft = Some((text, job.source));
                    self.summary.draft_written = Some(chrono::Utc::now().timestamp_millis());
                } else {
                    self.live.set_summary(&text, Some(&job.source));
                    self.live.note_summary_written(chrono::Utc::now().timestamp_millis());
                    self.summary.cleared = None;
                }
            }
            Err(error) => {
                eprintln!("summary failed: {error}");
                let error = if alcyo_agent::unavailable(&error) { t("local-model-not-answering").to_string() } else { error };
                self.summary.note = Some(crate::ta!("could-not-write-the-summary", error = format!("{error}")));
            }
        }
        // The script's own summary ends the run, not one asked for afterwards, here or in another meeting.
        if let Some(script) = self.script_summary_for.take().filter(|_| self.exit_when_done) {
            self.exit_soon(script, cx);
        }
    }

    fn make_summary(&mut self, cx: &mut Context<Self>) {
        if !self.editable() || self.summary.job.is_some() || self.summary.draft.is_some() {
            return;
        }
        // A local model that is loading, or was stopped, is waited for (and started) on the summary's own thread rather
        // than refused as "still loading"; one stopped under a request is asked again once it is back. Marked busy
        // throughout, so a memory warning does not stop it under the summary.
        let model = self.session().model();
        let lines = Line::spoken(&self.live.lines);
        // A meeting in a scene is summed up in its parts, as one from a template is in its topics.
        let english = alcyo_board::graph::is_english(lines.iter().map(|l| l.text.as_str()));
        let boards = alcyo_agent::scene::summary_boards(self.live.boards(), self.meeting_scene(), english);
        let source = summary::fingerprint(&self.live.boards(), &lines);
        let cancel = Arc::new(AtomicBool::new(false));
        let (tx, updates) = channel();
        let stop = cancel.clone();
        // Every try is this meeting's however late it ends, and owned only while it is the one shown.
        let owner = alcyo_diag::Owner::of(self.live.id());
        std::thread::spawn(move || {
            let _owner = owner.enter();
            let _busy = model.busy();
            let (_, result) = model.ask(
                || !stop.load(Ordering::Relaxed),
                |provider| {
                    summary::summarize(provider, &boards, &lines, &stop, &mut |Step::Writing { done, total }| {
                        let _ = tx.send(SummaryUpdate::Step(done, total));
                    })
                },
            );
            let _ = tx.send(SummaryUpdate::Finished(result.map_err(|e| format!("{e:#}"))));
        });
        self.summary.note = None;
        self.summary.job = Some(SummaryJob { cancel, updates, source, had_text: !self.live.summary().trim().is_empty(), edits: self.summary.edits, step: None });
        cx.notify();
    }

    /// A request already sent cannot be recalled, so whatever it returns is simply dropped with the job.
    fn stop_summary(&mut self, cx: &mut Context<Self>) {
        if let Some(job) = self.summary.job.take() {
            job.cancel.store(true, Ordering::Relaxed);
        }
        cx.notify();
    }

    fn edit_summary(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.summary.editing {
            self.summary.editing = false;
            window.focus(&self.focus, cx);
        } else if self.editable() {
            let text = self.live.summary().to_string();
            self.summary.editor.update(cx, |state, cx| state.set_value(text, window, cx));
            self.summary.editing = true;
            self.summary.editor.update(cx, |state, cx| state.focus(window, cx));
        }
        cx.notify();
    }

    /// Typing goes straight into the meeting, so nothing typed can be lost by leaving the panel.
    fn summary_typed(&mut self, cx: &mut Context<Self>) {
        if !self.summary.editing || !self.editable() {
            return;
        }
        let text = self.summary.editor.read(cx).value().to_string();
        if text != self.live.summary() {
            let source = self.live.summary_source().map(str::to_string).unwrap_or_else(|| fingerprint_of(&self.live));
            self.live.set_summary(&text, Some(&source));
            self.summary.edits += 1;
            self.summary.cleared = None;
            cx.notify();
        }
    }

    fn tick_todo(&mut self, line: usize, cx: &mut Context<Self>) {
        if !self.editable() {
            return;
        }
        let text = summary::toggle_todo(self.live.summary(), line);
        let source = self.live.summary_source().map(str::to_string);
        self.live.set_summary(&text, source.as_deref());
        self.summary.edits += 1;
        cx.notify();
    }

    fn clear_summary(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.editable() {
            return;
        }
        self.summary.cleared = Some((self.live.summary().to_string(), self.live.summary_source().map(str::to_string), self.live.summary_written()));
        self.summary.editing = false;
        self.summary.edits += 1;
        self.live.set_summary("", None);
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn undo_clear(&mut self, cx: &mut Context<Self>) {
        if let Some((text, source, written)) = self.summary.cleared.take() {
            if self.editable() {
                self.live.set_summary(&text, source.as_deref());
                if let Some(at) = written {
                    self.live.note_summary_written(at);
                }
                self.summary.edits += 1;
            }
        }
        cx.notify();
    }

    fn use_draft(&mut self, cx: &mut Context<Self>) {
        if let Some((text, source)) = self.summary.draft.take() {
            if self.editable() {
                self.live.set_summary(&text, Some(&source));
                self.live.note_summary_written(self.summary.draft_written.take().unwrap_or_else(|| chrono::Utc::now().timestamp_millis()));
                self.summary.edits += 1;
                self.summary.editing = false;
                self.summary.cleared = None;
            }
        }
        cx.notify();
    }

    fn copy_summary(&mut self, markdown: bool, cx: &mut Context<Self>) {
        let source = self.live.summary();
        let (text, what) = if markdown {
            (source.to_owned(), t("copied-the-markdown-source"))
        } else {
            (summary::plain_text(source), t("copied-as-plain-text"))
        };
        cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(text));
        self.summary.note = Some(what.to_string());
        cx.notify();
    }

    /// Send viewers the meeting as it changes, and notice when someone starts or stops watching.
    fn pump_share(&mut self, changed: &mut bool) {
        // Taken before `sharing` is borrowed: it reads all of `self`.
        let writing = self.writing();
        let Some(sharing) = &mut self.sharing else { return };
        // Too many wrong codes: someone is guessing, so the code is given up.
        if sharing.share().retired() {
            self.sharing = None;
            self.watching = 0;
            self.notice = Some(t("share-retired").into());
            *changed = true;
            return;
        }
        // Another meeting opened ends the share: viewers were let in to that one only. That is as it should be,
        // so it is said, not raised as an error.
        if !sharing.shows(&self.live) {
            self.sharing = None;
            self.watching = 0;
            self.info = Some(t("share-stopped-other-meeting").into());
            *changed = true;
            return;
        }
        sharing.offer(&self.live, self.store.as_ref(), !crate::i18n::chinese(), writing);
        let watching = sharing.share().viewers();
        if watching != self.watching {
            self.watching = watching;
            *changed = true;
        }
    }

    fn start_sharing(&mut self, cx: &mut Context<Self>) {
        match crate::share::Sharing::start(self.live.id(), self.hanzi.clone()) {
            Ok(sharing) => {
                self.sharing = Some(sharing);
                self.info = None;
                self.share_address = 0;
                self.share_note = None;
            }
            Err(e) => self.share_note = Some(ta!("share-failed", error = format!("{e:#}"))),
        }
        self.watching = 0;
        cx.notify();
    }

    fn stop_sharing(&mut self, cx: &mut Context<Self>) {
        self.sharing = None;
        self.watching = 0;
        cx.notify();
    }

    fn share_panel(&self, cx: &mut Context<Self>) -> gpui_kit::Stateful<gpui_kit::Div> {
        if crate::platform::ipad_layout() {
            return self.ipad_share_body(cx);
        }
        // Who can see what, and that the network carries it in the clear.
        let privacy = div().w_full().flex().flex_col().gap_1().p_3().rounded(px(6.)).bg(rgb(pal().danger_soft)).text_small().text_color(rgb(pal().text)).child(t("share-privacy")).child(div().font_weight(gpui_kit::FontWeight::MEDIUM).child(t("share-unencrypted")));
        let Some(sharing) = &self.sharing else {
            return div()
                .id("share-panel")
                .flex()
                .flex_col()
                .gap_3()
                .w(px(420.))
                .child(div().text_ui().text_color(rgb(pal().muted)).child(t("share-intro")))
                .child(privacy)
                .when_some(self.share_note.clone(), |d, note| d.child(div().text_small().text_color(rgb(pal().danger)).child(note)))
                .child(div().flex().child(Quiet::new("share-start").solid().label(t("share-start")).on_click(cx.listener(|this, _, _, cx| this.start_sharing(cx)))));
        };
        let share = sharing.share();
        // Each network this computer is on, by the name people know it by, with its address.
        let networks: Vec<(String, String)> = share
            .networks()
            .iter()
            .map(|n| {
                let name = match n.kind {
                    alcyo_share::Kind::WiFi => t("share-network-wifi").to_string(),
                    alcyo_share::Kind::Wired => t("share-network-wired").to_string(),
                    alcyo_share::Kind::Unknown => n.interface.clone(),
                };
                (name, share.address(n))
            })
            .collect();
        let chosen = self.share_address.min(networks.len().saturating_sub(1));
        let (link, code) = (share.link(&networks[chosen].1), share.code().to_string());
        let scan = if networks.len() > 1 { ta!("share-scan-on", network = networks[chosen].0.clone()) } else { t("share-scan").to_string() };
        // The QR code is for one network; a phone on another chooses its own here.
        let address_list = div().flex().flex_col().gap_1().children(networks.iter().enumerate().map(|(i, (name, address))| {
            let on = i == chosen;
            div()
                .id(("share-address", i))
                .flex()
                .items_baseline()
                .gap_2()
                .px_2()
                .py_1()
                .rounded(px(5.))
                .when(on && networks.len() > 1, |d| d.bg(rgb(pal().selected)))
                .when(!on, |d| d.cursor_pointer().hover(|d| d.bg(rgb(pal().selected))))
                .child(div().w(px(64.)).flex_none().text_small().text_color(rgb(pal().muted)).overflow_hidden().text_ellipsis().whitespace_nowrap().child(name.clone()))
                // A browser adds the scheme itself, and the address fits without it.
                .child(div().font_family(theme::MONO).text_ui().whitespace_nowrap().text_color(rgb(if on { pal().text } else { pal().faint })).child(address.trim_start_matches("http://").to_string()))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.share_address = i;
                    cx.notify();
                }))
        }));
        let modules = crate::share::qr(&link).unwrap_or_default();
        // The QR code, drawn module by module, with the quiet margin a reader needs around it.
        let qr = canvas(
            |_, _, _| (),
            move |bounds: Bounds<Pixels>, (), window: &mut Window, _: &mut App| {
                let n = modules.len().max(1) as f32 + 8.0;
                let side = f32::from(bounds.size.width).min(f32::from(bounds.size.height));
                let unit = (side / n).floor().max(1.0);
                // Whole pixels for a module keep it sharp; what is left over goes evenly round it.
                let margin = (side - unit * (n - 8.0)) / 2.0;
                let origin = bounds.origin + point(px(margin), px(margin));
                window.paint_quad(gpui_kit::fill(bounds, rgb(0xffffff)));
                for (y, row) in modules.iter().enumerate() {
                    for (x, dark) in row.iter().enumerate() {
                        if *dark {
                            window.paint_quad(gpui_kit::fill(Bounds::new(origin + point(px(x as f32 * unit), px(y as f32 * unit)), size(px(unit), px(unit))), rgb(0x000000)));
                        }
                    }
                }
            },
        )
        .size(px(176.))
        .flex_none()
        .rounded(px(6.));
        let copied = link.clone();
        div()
            .id("share-panel")
            .flex()
            .flex_col()
            .gap_4()
            .w(px(500.))
            .child(
                div()
                    .flex()
                    .gap_5()
                    .child(div().flex().flex_col().items_center().gap_1().child(div().p_1().rounded(px(8.)).border_1().border_color(rgb(pal().line)).bg(rgb(0xffffff)).child(qr)).child(div().max_w(px(184.)).text_center().text_small().text_color(rgb(pal().faint)).child(scan)))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap_3()
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .child(div().text_small().text_color(rgb(pal().muted)).child(t("share-open")))
                                    .child(address_list),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .child(div().text_small().text_color(rgb(pal().muted)).child(t("share-code")))
                                    .child(div().font_family(theme::MONO).text_size(px(26.)).font_weight(gpui_kit::FontWeight::SEMIBOLD).child(code)),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(div().size(px(7.)).rounded_full().bg(rgb(if self.watching > 0 { pal().recording } else { pal().faint })))
                                    .child(div().text_small().text_color(rgb(pal().muted)).child(if self.watching > 0 { ta!("share-watching", n = self.watching) } else { t("share-none-watching").to_string() })),
                            ),
                    ),
            )
            .child(privacy)
            .child(
                div()
                    .flex()
                    .gap_2()
                    // Says so for a moment once the link is on the clipboard.
                    .child(button("share-copy", if self.share_just_copied() { t("share-copied") } else { t("share-copy-link") }).on_click(cx.listener(move |this, _, _, cx| this.copy_share_link(copied.clone(), cx))))
                    .child(Quiet::new("share-stop").danger().label(t("share-stop")).on_click(cx.listener(|this, _, _, cx| this.stop_sharing(cx)))),
            )
    }

    fn pump_replay(&mut self, changed: &mut bool, cx: &mut Context<Self>) {
        let Some(replay) = &mut self.replay else { return };
        // With sound, the board follows the sound's clock.
        if let Some(sound) = &replay.sound {
            let playing = sound.player.playing();
            let heard = steps_heard(&sound.times, sound.player.at());
            if playing || replay.player.playing {
                *changed = true;
            }
            replay.player.playing = playing;
            if heard != replay.player.at {
                self.show_step(heard, false, cx);
            }
            *changed |= self.play_hand();
            return;
        }
        if replay.player.playing && Instant::now() >= replay.next_at {
            let next = replay.player.at + 1;
            self.seek_replay(next, cx);
            *changed = true;
        }
        *changed |= self.play_hand();
    }

    /// Move what a hand is doing in a replay on to where the replay has got, and draw it; once it is done, it
    /// joins the board. True while there is more of it to show.
    fn play_hand(&mut self) -> bool {
        let Some(replay) = &mut self.replay else { return false };
        let Some(hand) = &mut replay.hand else { return false };
        let (into, moving) = match &replay.sound {
            Some(sound) => ((sound.player.at() - sound.time_of(hand.step + 1)) * 1000.0, sound.player.playing()),
            None => {
                if hand.going {
                    hand.ms += hand.last.elapsed().as_secs_f64() * 1000.0 * replay.player.speed;
                }
                (hand.ms, hand.going)
            }
        };
        hand.last = Instant::now();
        hand.ms = into;
        let mut ink = self.ink.borrow_mut();
        if into >= hand.play.ms {
            let after = hand.after.clone();
            replay.hand = None;
            ink.show_hand(None);
            self.next_batch += 1;
            ink.update(&after, self.next_batch);
            return true;
        }
        ink.show_hand(Some(&hand.play.frame(into.max(0.0))));
        moving
    }

    /// A hand is at work in the replay and moving on: the board needs every frame.
    fn hand_moving(&self) -> bool {
        self.replay.as_ref().is_some_and(|r| {
            r.hand.as_ref().is_some_and(|h| match &r.sound {
                Some(sound) => sound.player.playing(),
                None => h.going,
            })
        })
    }

    fn wait_for_next_step(&mut self) {
        if let Some(replay) = &mut self.replay {
            replay.next_at = Instant::now() + Duration::from_secs_f64(replay.player.wait_ms(&replay.steps) / 1000.0);
        }
    }

    /// iPadOS is short of memory. What can be loaded again cheaply goes first: the meeting search's model. The board
    /// model goes only if nothing waits for it, as stopping it mid-meeting left lines undrawn and a summary failing
    /// (2026-11-26): not while listening, with lines on their way, or with a summary being written. The session
    /// checks again that no request is under way (`Session::shed_local`).
    fn memory_warning(&mut self) {
        eprintln!("memory warning: {:?} bytes left to the app", alcyo_llama::available_memory());
        // Kept for the same work the background task is held for (background_draw.rs): listening, lines to draw, a
        // summary, a tidy, an import drawing.
        let work = self.local_model_work();
        let kept = work.doing().is_some();
        alcyo_diag::event("mem.warning", serde_json::json!({ "listening": work.listening, "lines_waiting": work.lines, "summary": work.summary, "tidy": work.tidy, "import": work.import, "model_kept": kept }));
        if let Some(search) = &self.search {
            let _ = search.jobs.send(alcyo_search::service::Job::Unload);
        }
        if kept {
            return;
        }
        self.session().shed_local(t("ipad-model-unloaded-memory").to_string());
    }

    /// Say how many people take part in this meeting (`None`: Auto), kept with it: no more speakers are told apart.
    pub(crate) fn set_participants(&mut self, participants: Option<usize>, cx: &mut Context<Self>) {
        if self.editable() {
            self.live.set_participants(participants);
            cx.notify();
        }
    }

    /// Lines heard and on their way to the board: neither drawn, nor failed, nor typed by hand.
    pub(super) fn lines_waiting(&self) -> usize {
        self.live.lines.iter().filter(|l| l["ms"].is_null() && !l["manual"].as_bool().unwrap_or(false)).count()
    }

    fn start_replay(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.replay.is_some() {
            return;
        }
        // Said plainly which it is: listening, or lines the model has still to draw, which a replay would be cut short by.
        let waiting = self.lines_waiting();
        if self.pipeline.listening() || waiting > 0 {
            self.notice = Some(if self.pipeline.listening() { t("can-t-replay-while-listening").to_string() } else { ta!("can-t-replay-while-drawing", n = waiting) });
            cx.notify();
            return;
        }
        // A board drawn on by hand before strokes were kept in its steps has them drawn at the end of its replay.
        let boards = self.live.boards();
        let board_steps: Vec<Vec<serde_json::Value>> =
            self.live.board_steps().into_iter().enumerate().map(|(i, steps)| match boards.get(i) { Some(now) => alcyo_board::hand::with_untimed_strokes(&steps, now), None => steps }).collect();
        let timeline = alcyo_board::steps::timeline(&board_steps);
        // Each step's lines as said by then, not as many as there were when it was saved (a meeting drawn later).
        let steps = alcyo_board::steps::with_lines_said(timeline.iter().map(|(_, s)| s.clone()).collect(), &self.live.lines);
        let total = steps.len();
        // A meeting with a recording replays even with nothing drawn: its sound, with the transcript following.
        if total == 0 && !self.live.has_recording() {
            self.notice = Some(t("this-meeting-has-no-board").into());
            cx.notify();
            return;
        }
        let mut ink = self.ink.borrow_mut();
        let (memory, view) = (ink.board.snapshot(), (ink.view, ink.reading));
        let kept = replay_layouts(&self.live.board_layouts(), self.live.page(), &memory);
        // A replay is watched, not drawn on: whatever was in hand (the circle, a pen, the eraser) is put down for it.
        let tools = Tools { marking: ink.marking, mark_tool: ink.mark_tool, circling: ink.circling, cropping: ink.cropping };
        ink.put_tools_down();
        ink.pace = self.replay_speed as f32;
        ink.replaying = true;
        if total == 0 {
            // No step to grow it from: the board stays as it is.
            ink.open(&self.live.graph, &memory);
        } else {
            ink.open(&Graph::default(), &serde_json::Value::Null);
        }
        drop(ink);
        self.notice = None;
        self.panel = Panel::Transcript;
        let shown = timeline.first().map_or(self.live.page(), |(b, _)| *b);
        let audio = self.live.audio();
        let mut player = Player::new(total);
        player.playing = audio.is_empty();
        player.speed = self.replay_speed;
        let track: Rc<std::cell::Cell<Bounds<Pixels>>> = Rc::default();
        self.replay = Some(Replaying { player, timeline, steps, shown, memory, kept, view, next_at: Instant::now(), track: track.clone(), held: false, sound: None, hearing: !audio.is_empty(), tools, hand: None });
        self.show_board_image(shown);
        self.wait_for_next_step();
        if !audio.is_empty() {
            self.hear_replay(track, cx);
        }
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// Read the meeting's kept sound on another thread, then play the replay on its clock. `track` tells
    /// this replay from one begun since.
    /// The meeting's kept sound: each piece's file, when it began and how long it was.
    fn sound_files(&self) -> Vec<(Option<PathBuf>, f64, f64)> {
        let id = self.live.id();
        self.live.audio().into_iter().map(|(name, start, ms)| (self.store.as_ref().and_then(|s| s.audio_path(id, &name).ok()), start, ms)).collect()
    }

    fn hear_replay(&mut self, track: Rc<std::cell::Cell<Bounds<Pixels>>>, cx: &mut Context<Self>) {
        let (files, hushed) = (self.sound_files(), self.live.hushed());
        cx.spawn(async move |this, cx| {
            let read = cx.background_executor().spawn(async move { read_sound(files, hushed) }).await;
            let _ = this.update(cx, |this, cx| {
                let Some(replay) = this.replay.as_mut().filter(|r| Rc::ptr_eq(&r.track, &track)) else { return };
                replay.hearing = false;
                match read {
                    Ok((samples, pieces, peaks)) => {
                        let times = sound_times(&replay.steps, &pieces);
                        let lines = line_sound_times(&this.live.lines, &pieces);
                        let mut player = alcyo_audio::play::Player::new(samples);
                        player.set_speed(this.replay_speed);
                        player.set_muted(this.form.saved.replay_muted);
                        // A replay an import ends in opens paused on the whole board (round 8).
                        if !this.imports.open_paused {
                            player.play();
                        }
                        replay.sound = Some(Sound { player, times, lines, pieces, voices: Rc::default(), peaks: Rc::new(peaks) });
                    }
                    // With nothing drawn, the sound was all there was to replay.
                    Err(e) if replay.steps.is_empty() => {
                        eprintln!("nothing to replay: {e:#}");
                        this.exit_replay(cx);
                        this.notice = Some(t("replay-sound-unreadable").into());
                    }
                    Err(e) => {
                        eprintln!("replaying without sound: {e:#}");
                        replay.player.playing = true;
                        this.wait_for_next_step();
                    }
                }
                if std::mem::take(&mut this.imports.open_paused) {
                    if let Some(total) = this.replay.as_ref().map(|r| r.player.total) {
                        this.seek_replay(total, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Go to a step, and with sound, to the moment it happened.
    fn seek_replay(&mut self, at: usize, cx: &mut Context<Self>) {
        if let Some(sound) = self.replay.as_mut().and_then(|r| r.sound.as_mut()) {
            let at = at.min(sound.times.len());
            sound.player.seek(sound.time_of(at));
        }
        self.show_step(at, false, cx);
    }

    /// Go to a moment of the sound, and to the board as it was then.
    fn seek_sound(&mut self, seconds: f64, cx: &mut Context<Self>) {
        let Some(sound) = self.replay.as_mut().and_then(|r| r.sound.as_mut()) else { return };
        sound.player.seek(seconds);
        let at = steps_heard(&sound.times, sound.player.at());
        // Within the same step too, when a hand did it: a stroke there is shown as far as it had got.
        let again = self.replay.as_ref().and_then(|r| r.steps.get(at.checked_sub(1)?)).is_some_and(|s| alcyo_board::hand::hand_ms(s) > 0.0);
        self.show_step(at, again, cx);
        cx.notify();
    }

    /// Show the board as it was after `at` steps. `again` shows it afresh even when it is already there, as when the
    /// sound is moved within a step.
    fn show_step(&mut self, at: usize, again: bool, cx: &mut Context<Self>) {
        let Some(replay) = &mut self.replay else { return };
        let playing = replay.player.playing;
        let moved = match replay.player.seek(at) {
            Some(moved) => moved,
            None if again => 0,
            None => return,
        };
        if replay.sound.is_some() {
            // The sound plays on past the last step.
            replay.player.playing = playing;
        }
        let (board, count) = alcyo_board::steps::board_at(&replay.timeline, replay.player.at);
        let own: Vec<serde_json::Value> = replay.timeline.iter().filter(|(b, _)| *b == board).map(|(_, s)| s.clone()).collect();
        let graph = replay_to(&own, count);
        // What a hand did in the step just reached is played over the board rather than shown done: with sound,
        // from where the sound is in it; without, from its start when the replay plays on to it. A jump shows it done.
        let into = match &replay.sound {
            Some(sound) => replay.player.at.checked_sub(1).map(|i| (sound.player.at() - sound.time_of(i + 1)) * 1000.0),
            None => (moved == 1 && playing).then_some(0.0),
        };
        let play = into.zip(count.checked_sub(1)).and_then(|(into, last)| alcyo_board::hand::Play::new(&replay_to(&own, last), &own[last]).filter(|p| into < p.ms).map(|p| (p, into)));
        replay.hand = None;
        let turned = board != replay.shown;
        replay.shown = board;
        if turned {
            self.show_board_image(board);
        }
        self.next_batch += 1;
        let batch = self.next_batch;
        let shown = play.as_ref().map_or(&graph, |(p, _)| &p.settled);
        // Where this board keeps its things: every step starts from there (`StableLayout::return_to`), played on to,
        // jumped to or gone back to alike; nothing kept (an older meeting), as before.
        let kept = self.replay.as_ref().and_then(|r| r.kept.get(board));
        let mut ink = self.ink.borrow_mut();
        // Another board is laid out afresh, as it was when the meeting turned to it.
        if moved < 0 || turned {
            // Going back lays out from the start, from where the board keeps its things.
            ink.open(shown, &kept.map_or(serde_json::Value::Null, StableLayout::snapshot));
        } else {
            if let Some(kept) = kept {
                ink.board.return_to(kept);
            }
            // Writing out one step shows it being drawn; a jump just shows where things are.
            ink.instant = moved != 1;
            ink.update(shown, batch);
        }
        match play {
            Some((mut play, into)) => {
                // What the eraser takes is found where it lies on the board as laid out now.
                let cards: Vec<Rect> = ink.clips.iter().map(|(r, _)| r.clone()).collect();
                play.place(|a| alcyo_board::compose::annotation_points(a, &cards, &ink.targets).unwrap_or_default());
                ink.show_hand(Some(&play.frame(into.max(0.0))));
                let step = self.replay.as_ref().map_or(0, |r| r.player.at.saturating_sub(1));
                if let Some(replay) = &mut self.replay {
                    replay.hand = Some(HandPlaying { step, play, after: graph, ms: into, last: Instant::now(), going: playing });
                }
            }
            None => ink.show_hand(None),
        }
        drop(ink);
        self.wait_for_next_step();
        cx.notify();
    }

    fn toggle_replay(&mut self, cx: &mut Context<Self>) {
        let Some(replay) = &mut self.replay else { return };
        if replay.hearing {
            return;
        }
        if let Some(sound) = &mut replay.sound {
            if sound.player.playing() {
                sound.player.pause();
            } else {
                // Played to the end, it starts over; with nothing drawn the board stays as it is.
                if sound.player.at() >= sound.player.seconds() && replay.player.total > 0 {
                    replay.player.at = 0;
                    replay.hand = None;
                    self.ink.borrow_mut().open(&Graph::default(), &serde_json::Value::Null);
                }
                sound.player.play();
            }
            replay.player.playing = sound.player.playing();
            cx.notify();
            return;
        }
        if replay.player.toggle() {
            replay.hand = None;
            self.ink.borrow_mut().open(&Graph::default(), &serde_json::Value::Null);
        } else if let Some(hand) = &mut replay.hand {
            // A stroke half drawn waits with the replay, and goes on with it.
            hand.going = replay.player.playing;
        }
        self.wait_for_next_step();
        cx.notify();
    }

    /// Play the replay faster or slower, the sound and the board's writing alike, and keep that for the next one.
    fn set_replay_speed(&mut self, speed: f64, cx: &mut Context<Self>) {
        self.replay_speed = speed;
        self.ink.borrow_mut().pace = speed as f32;
        if let Some(replay) = &mut self.replay {
            replay.player.speed = speed;
            if let Some(sound) = &mut replay.sound {
                sound.player.set_speed(speed);
            }
        }
        self.wait_for_next_step();
        cx.notify();
    }

    /// Silence replays, or hear them again, this one and those after: the replay goes on either way.
    pub(super) fn toggle_replay_muted(&mut self, cx: &mut Context<Self>) {
        let muted = !self.form.saved.replay_muted;
        self.form.saved.replay_muted = muted;
        if let Err(e) = self.form.saved.save() {
            self.form.note = Some(format!("{e:#}"));
        }
        if let Some(sound) = self.replay.as_mut().and_then(|r| r.sound.as_mut()) {
            sound.player.set_muted(muted);
        }
        self.imports.set_muted(muted);
        cx.notify();
    }

    /// The replay bar's sound switch, a speaker or a speaker struck through, sized like the bar's other controls.
    pub(super) fn mute_button(&self, id: &'static str, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let muted = self.form.saved.replay_muted;
        let label = if muted { t("unmute") } else { t("mute") };
        let toggle = cx.listener(|this, _, _, cx| this.toggle_replay_muted(cx));
        if crate::platform::ipad_layout() {
            return ipad_dialogs::round_icon(id, if muted { "ipad/speaker-slash" } else { "ipad/speaker" })
                .role(gpui_kit::Role::Button)
                .aria_label(label)
                .on_click(toggle)
                .into_any_element();
        }
        Quiet::new(id).icon(if muted { "volume-off" } else { "volume" }, 14.).square(px(28.)).tooltip(label).on_click(toggle).into_any_element()
    }

    fn exit_replay(&mut self, cx: &mut Context<Self>) {
        let Some(replay) = self.replay.take() else { return };
        let mut ink = self.ink.borrow_mut();
        ink.open(&self.live.graph, &replay.memory);
        (ink.view, ink.reading) = replay.view;
        ink.pace = 1.0;
        ink.replaying = false;
        // The tool in hand before the replay is taken up again.
        let Tools { marking, mark_tool, circling, cropping } = replay.tools;
        (ink.marking, ink.mark_tool, ink.circling, ink.cropping) = (marking, mark_tool, circling, cropping);
        drop(ink);
        if replay.shown != self.live.page() {
            self.show_page_image();
        }
        cx.notify();
    }

    /// Carry on from this moment on a new board, with things where they are now. The original stays.
    fn fork_replay(&mut self, cx: &mut Context<Self>) {
        let Some(replay) = &self.replay else { return };
        if replay.player.at == 0 || self.live.read_only.is_some() {
            return;
        }
        let when = clock(replay.sound.as_ref().map_or_else(|| replay.player.elapsed_ms(&replay.steps), |s| s.player.at() * 1000.0));
        // The fork is of the board in view, from as far as that board had come.
        let (board, at) = alcyo_board::steps::board_at(&replay.timeline, replay.player.at);
        self.live.go_to_page(board);
        let memory = self.ink.borrow().board.snapshot();
        let (from, to) = (self.live.page() + 1, self.live.pages() + 1);
        let note = crate::note!("note-board-forked", to = to, from = from, when = when);
        self.replay = None;
        self.live.fork_page(at, memory, &note);
        let history: Vec<Utterance> = self.live.history.iter().filter_map(|h| serde_json::from_value(h.clone()).ok()).collect();
        alcyo_diag::set_meeting(Some(self.live.id()));
        self.session().open(self.live.graph.clone(), history);
        self.ink.borrow_mut().open(&self.live.graph, &self.live.memory);
        self.show_page_image();
        cx.notify();
    }

    /// The meeting is captured on the click, so what goes on while the dialog is open stays out of the file.
    /// Why the recording cannot be exported as a WAV now: none was kept, or it is still being kept (while listening,
    /// and for a moment after, until its file is finished).
    fn wav_blocked(&self) -> Option<&'static str> {
        // No recording names the switch that keeps one where it is set: the iPad's settings call it otherwise.
        wav_blocked_by(self.keeping.is_some() || self.pipeline.writing_sound(), !self.live.audio().is_empty()).map(|key| t(if key == "recording-wav-none" && crate::platform::ipad_layout() { "ipad-recording-wav-none" } else { key }))
    }

    /// Where the save panel opens: where the last export went, else Documents, else home.
    fn export_directory(&self) -> PathBuf {
        self.export_dir.clone().unwrap_or_else(|| {
            let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map_or_else(|| self.data.clone(), PathBuf::from);
            Some(home.join("Documents")).filter(|d| d.is_dir()).unwrap_or(home)
        })
    }

    /// The recording alone as a WAV, from its kept files a packet at a time, away from the window: no board is
    /// frozen, the board goes on as it is meanwhile. On the iPad the share sheet takes it, as any export.
    fn start_wav_export(&mut self, cx: &mut Context<Self>) {
        let kind = ExportKind::Wav;
        if let Some(why) = self.wav_blocked() {
            self.exported = Some(Exported::Failed(why.to_string()));
            cx.notify();
            return;
        }
        let (files, hushed) = (self.sound_files(), self.live.hushed());
        // The meeting's own file, wherever the store keeps it, is never written over.
        let own = self.store.as_ref().and_then(|s| s.meeting_paths(self.live.id()).ok()).map(|(file, _)| file);
        let answer = cx.prompt_for_new_path(&self.export_directory(), Some(&alcyo_export::file_name(kind, self.live.title())));
        let made_for = self.pipeline.meeting_heard();
        self.exporting = Some(kind);
        self.exported = None;
        cx.spawn(async move |this, cx| {
            let chosen = match answer.await {
                Ok(Ok(chosen)) => chosen,
                Ok(Err(error)) => {
                    let _ = this.update(cx, |this, cx| this.finish_export(made_for, Some(Exported::Failed(format!("{error:#}"))), cx));
                    return;
                }
                Err(_) => None,
            };
            let Some(path) = chosen else {
                let _ = this.update(cx, |this, cx| this.finish_export(made_for, None, cx));
                return;
            };
            let (path, claimed) = match export_target(path, kind.extension()) {
                Ok(found) => found,
                Err(why) => {
                    let _ = this.update(cx, |this, cx| this.finish_export(made_for, Some(Exported::Failed(why)), cx));
                    return;
                }
            };
            let target = path.clone();
            let written = cx.background_executor().spawn(async move { alcyo_audio::keep::wav::write_wav(&files, &hushed, &target, &own.iter().map(PathBuf::as_path).collect::<Vec<_>>()) }).await;
            // The place held is let go whether or not the window is still there to say so.
            if claimed && written.is_err() {
                let_go(&path);
            }
            let _ = this.update(cx, |this, cx| {
                let result = match written {
                    Ok(_) => {
                        this.export_dir = path.parent().map(PathBuf::from);
                        Exported::Saved { path, text_left_out: false }
                    }
                    Err(error) => {
                        // The details only in the log; a piece of the recording said by its number in the window's
                        // language.
                        eprintln!("export failed: {error:#}");
                        Exported::Failed(match error.downcast_ref::<alcyo_audio::keep::wav::PieceError>() {
                            Some(alcyo_audio::keep::wav::PieceError::Missing(part)) => crate::ta!("wav-part-missing", part = *part),
                            Some(alcyo_audio::keep::wav::PieceError::Damaged(part)) => crate::ta!("wav-part-damaged", part = *part),
                            None => format!("{error:#}"),
                        })
                    }
                };
                this.finish_export(made_for, Some(result), cx);
            });
        })
        .detach();
        cx.notify();
    }

    fn start_export(&mut self, kind: ExportKind, cx: &mut Context<Self>) {
        if self.exporting.is_some() {
            return;
        }
        if kind.is_recording() {
            self.start_wav_export(cx);
            return;
        }
        let images: Vec<Option<alcyo_meetings::PageImage>> = self
            .live
            .board_images()
            .iter()
            .map(|r| {
                r.as_ref().and_then(|r| match &self.store {
                    Some(store) => store.page_image(self.live.id(), r).ok(),
                    None => alcyo_meetings::decode_data_url(r).ok(),
                })
            })
            .collect();
        let (store, id) = (self.store.clone(), self.live.id().to_string());
        let asset = move |name: &str| match &store {
            Some(store) => store.page_image(&id, name).ok(),
            None => alcyo_meetings::decode_data_url(name).ok(),
        };
        let mut frozen = alcyo_export::freeze(&self.live, !crate::i18n::chinese(), &crate::i18n::line_text, &mut self.ink.borrow_mut().glyphs, self.hanzi.clone(), &images, &asset);
        // The video with sound needs it, and a replay page carries it when there is some.
        let sound = (kind.needs_sound() || kind == ExportKind::ReplayPage).then(|| self.sound_files()).filter(|f| !f.is_empty());
        // Where the share sheet takes the file (the iPad), a copy for the apps that don't take its format is made beside
        // it: a PNG with an SVG, the MP4 with the WebM video (alcyo_export::share).
        let friendly = if crate::platform::SHARE_SHEET { alcyo_export::share::friendly(kind) } else { None };
        let hushed = self.live.hushed();
        let answer = cx.prompt_for_new_path(&self.export_directory(), Some(&alcyo_export::file_name(kind, self.live.title())));
        let made_for = self.pipeline.meeting_heard();
        self.exporting = Some(kind);
        self.exported = None;
        cx.spawn(async move |this, cx| {
            let chosen = match answer.await {
                Ok(Ok(chosen)) => chosen,
                Ok(Err(error)) => {
                    let _ = this.update(cx, |this, cx| this.finish_export(made_for, Some(Exported::Failed(format!("{error:#}"))), cx));
                    return;
                }
                Err(_) => None,
            };
            let Some(path) = chosen else {
                let _ = this.update(cx, |this, cx| this.finish_export(made_for, None, cx));
                return;
            };
            let (path, claimed) = match export_target(path, kind.extension()) {
                Ok(found) => found,
                Err(why) => {
                    let _ = this.update(cx, |this, cx| this.finish_export(made_for, Some(Exported::Failed(why)), cx));
                    return;
                }
            };
            let target = path.clone();
            let written = cx
                .background_executor()
                .spawn(async move {
                    if let Some(files) = sound {
                        let (mut samples, pieces) = alcyo_audio::keep::read_pieces(&files);
                        alcyo_audio::keep::hush(&mut samples, &pieces, &hushed);
                        let encoded = alcyo_audio::keep::encode(&samples)?;
                        frozen.sound = Some(alcyo_export::Sound { pieces, head: encoded.head, pre_skip: encoded.pre_skip, packet_ms: alcyo_audio::keep::PACKET_MS, packets: encoded.packets, samples });
                    }
                    let (output, copy) = frozen.render_with(kind, friendly)?;
                    alcyo_export::write_file(&target, &output.bytes)?;
                    if let Some(other) = friendly {
                        // An older copy beside it is not this export's: it goes, whether or not a new one is made.
                        let beside = alcyo_export::beside(&target, other);
                        let _ = std::fs::remove_file(&beside);
                        if let Some(bytes) = copy {
                            if let Err(error) = alcyo_export::write_file(&beside, &bytes) {
                                eprintln!("could not write the share sheet's copy: {error:#}");
                            }
                        }
                    }
                    anyhow::Ok(output.text_left_out)
                })
                .await;
            if claimed && written.is_err() {
                let_go(&path);
            }
            let _ = this.update(cx, |this, cx| {
                let result = match written {
                    Ok(text_left_out) => {
                        this.export_dir = path.parent().map(PathBuf::from);
                        Exported::Saved { path, text_left_out }
                    }
                    Err(error) => {
                        eprintln!("export failed: {error:#}");
                        Exported::Failed(format!("{error:#}"))
                    }
                };
                this.finish_export(made_for, Some(result), cx);
            });
        })
        .detach();
        cx.notify();
    }

    /// An export begun when `made_for` was [`Pipeline::meeting_heard`] is done: no longer busy, whichever meeting is
    /// shown. On the iPad the file written aside goes to the share sheet (Save to Files, AirDrop, Mail); nothing happens
    /// there on a desktop. Only on the meeting it was made from ([`landed`]).
    fn finish_export(&mut self, made_for: u64, result: Option<Exported>, cx: &mut Context<Self>) {
        self.exporting = None;
        self.exported = landed(made_for, self.pipeline.meeting_heard(), result);
        if let Some(Exported::Saved { path, .. }) = &self.exported {
            crate::platform::share_file(path);
        }
        cx.notify();
    }

    fn pump_probe(&mut self, changed: &mut bool) {
        let Some(rx) = &self.form.probing else { return };
        match rx.try_recv() {
            Ok(result) => {
                self.form.note = Some(match result {
                    Ok(ms) => ta!("connected-in-ms", ms = ms),
                    Err(e) => crate::ta!("could-not-connect", error = format!("{e}")),
                });
                self.form.probing = None;
                *changed = true;
            }
            Err(TryRecvError::Disconnected) => self.form.probing = None,
            Err(TryRecvError::Empty) => {}
        }
    }

    fn check_for_update(&mut self) {
        if self.prefix.is_none() || self.update_events.is_some() {
            return;
        }
        let (tx, rx) = channel();
        self.update_install_failed = false;
        std::thread::spawn(move || {
            let _ = tx.send(UpdateEvent::Checked(alcyo_update::check().map_err(|e| format!("{e:#}"))));
        });
        self.update_events = Some(rx);
        self.update = UpdateState::Checking;
    }

    fn pump_update(&mut self, changed: &mut bool) {
        if self.check_at.is_some_and(|at| Instant::now() >= at) {
            self.check_at = None;
            self.silent_check = true;
            self.check_for_update();
            *changed = true;
        }
        let Some(rx) = &self.update_events else { return };
        let mut events = vec![];
        let mut ended = false;
        loop {
            match rx.try_recv() {
                Ok(event) => events.push(event),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    ended = true;
                    break;
                }
            }
        }
        for event in events {
            *changed = true;
            match event {
                UpdateEvent::Checked(Ok(Some(release))) => self.update = UpdateState::Available(release),
                UpdateEvent::Checked(Ok(None)) => self.update = UpdateState::UpToDate,
                // A check nobody asked for stays quiet: being offline is not worth a message.
                UpdateEvent::Checked(Err(_)) if self.silent_check => self.update = UpdateState::Idle,
                UpdateEvent::Checked(Err(error)) => self.update = UpdateState::Failed(update_trouble(UpdateStage::Check, &error, 0)),
                UpdateEvent::Progress(p) => {
                    if let UpdateState::Installing { progress, .. } = &mut self.update {
                        *progress = Some(p);
                    }
                }
                UpdateEvent::Installed(Ok(())) => {
                    if let UpdateState::Installing { release, .. } = &self.update {
                        self.update = UpdateState::ReadyToRestart(release.clone());
                    }
                }
                UpdateEvent::Installed(Err((stage, error))) => {
                    let size = if let UpdateState::Installing { release, .. } = &self.update { release.size } else { 0 };
                    self.update = UpdateState::Failed(update_trouble(stage, &error, size));
                    self.update_install_failed = true;
                }
            }
        }
        if ended {
            self.update_events = None;
            self.silent_check = false;
        }
    }

    /// Download and install in the background, so the meeting carries on meanwhile.
    fn install_update(&mut self, cx: &mut Context<Self>) {
        let (UpdateState::Available(release), Some(prefix)) = (self.update.clone(), self.prefix.clone()) else { return };
        if self.update_events.is_some() {
            return;
        }
        let dir = self.data.join("updates");
        let (tx, rx) = channel();
        let package = release.clone();
        std::thread::spawn(move || {
            let cancel = AtomicBool::new(false);
            let progress = tx.clone();
            let result = alcyo_update::fetch(&package, &dir, &cancel, &mut |p| {
                let _ = progress.send(UpdateEvent::Progress(p));
            })
            .map_err(|e| (UpdateStage::Download, format!("{e:#}")))
            .and_then(|archive| {
                let archive = archive.ok_or((UpdateStage::Download, String::from("the download was cancelled")))?;
                let installed = alcyo_update::install(&archive, &package, &prefix).map_err(|e| (UpdateStage::Install, format!("{e:#}")));
                // Used or rejected, this package is finished with; a bad one must not be reused.
                let _ = std::fs::remove_file(&archive);
                installed
            });
            let _ = tx.send(UpdateEvent::Installed(result));
        });
        self.update_events = Some(rx);
        self.update = UpdateState::Installing { release, progress: None };
        cx.notify();
    }

    /// Start the new version, once the meeting is safely saved.
    fn restart(&mut self, cx: &mut Context<Self>) {
        let Some(prefix) = self.prefix.clone() else { return };
        if !self.leave() {
            cx.notify();
            return;
        }
        match std::process::Command::new(alcyo_update::program(&prefix)).spawn() {
            Ok(_) => cx.quit(),
            Err(e) => {
                self.update = UpdateState::Failed(update_trouble(UpdateStage::Start, &e.to_string(), 0));
                self.update_install_failed = true;
            }
        }
        cx.notify();
    }

    fn pump_download(&mut self, changed: &mut bool) {
        let Some(download) = &mut self.download else { return };
        let mut finished = None;
        while let Ok(update) = download.updates.try_recv() {
            *changed = true;
            match update {
                DownloadUpdate::Progress(progress) => download.progress = Some(progress),
                DownloadUpdate::Finished(result) => finished = Some(result),
            }
        }
        let Some(result) = finished else { return };
        let (id, label, restart, model) = (download.id, download.label, download.restart, download.model.clone());
        self.download = None;
        // A model arrived, or what was left unfinished went.
        self.storage.changed();
        match result {
            // Stopped for a new proxy: on again from where it was, trying every source through it first.
            Ok(Outcome::Cancelled) if restart => self.begin_download(model),
            Ok(Outcome::Finished(_)) => {
                if let Some(model) = alcyo_models::catalog().iter().find(|m| m.id == id) {
                    if let Err(e) = alcyo_models::select(model, &self.models) {
                        self.notice = Some(format!("{e:#}"));
                    }
                }
                // A vision add-on is not a board model, so it leaves that choice alone.
                if alcyo_models::catalog().iter().any(|m| m.id == id) {
                    self.needs_model = false;
                }
                self.form.note = Some(ta!("name-is-ready", name = label.to_string()));
                if id == alcyo_models::embedding().id {
                    self.start_search();
                } else {
                    self.apply_backend();
                }
            }
            Ok(Outcome::Cancelled) => self.form.note = Some(t("paused-download-again-to-continue").into()),
            Err(error) => {
                // Why, in words a person can act on; the error itself stays in this computer's log, its addresses
                // without any user or password in them.
                let why = download_why(&error);
                eprintln!("model download failed: {}", without_credentials(&error));
                alcyo_diag::event("model.download_failed", serde_json::json!({ "model": id, "why": why, "error": without_credentials(&error) }));
                self.form.note = Some(t(why).to_string());
                // Its row says Retry, which goes on from what was downloaded.
                self.download_failed = Some(id.to_string());
                self.download_why = Some(why);
            }
        }
    }

    /// The meeting search model: the one that came with the app, or else one downloaded before it did (a
    /// checkout, or an install from before 0.29).
    fn embedding_file(&self) -> Option<PathBuf> {
        let file = alcyo_models::embedding().file;
        [self.search_dir.join(&file), self.models.join(&file)].into_iter().find(|path| path.is_file())
    }

    /// Start meeting search if it is on and its model is here, and bring every meeting's index up to date.
    fn start_search(&mut self) {
        let (Some(store), Some(data)) = (&self.store, self.models.parent()) else { return };
        if self.search.is_some() || !self.form.saved.meeting_search {
            return;
        }
        let Some(model) = self.embedding_file() else { return };
        let backend = if crate::platform::OWN_PROGRAMS {
            let binaries = self.binaries.clone();
            alcyo_search::service::Backend::Spawn(Box::new(move |args| {
                alcyo_agent::spawn_tied({
                    let mut cmd = alcyo_agent::server_command(&binaries);
                    cmd.args(args).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
                    cmd
                })
            }))
        } else {
            // The iPad starts no program: the model runs inside the app, through llama.cpp's own library beside the
            // board model's server, on the CPU. Without memory enough for it now, meetings are searched by their
            // words (ipad.rs) until there is.
            if self.search_by_meaning() != ByMeaning::On {
                return;
            }
            alcyo_search::service::Backend::InProcess(Box::new(|path| {
                let mut model = alcyo_llama::Embedder::load(path)?;
                Ok(Box::new(move |texts: &[String]| model.embed(texts)))
            }))
        };
        let (jobs, events) = alcyo_search::service::start_with(data, model, backend);
        // The board's guard against repeats asks the same model, through the worker, for as long as search runs.
        let guard = BoardGuard(alcyo_agent::semantic::install(Box::new(alcyo_search::service::embed_through(jobs.clone(), BOARD_EMBED_WAIT))));
        let all: Vec<String> = store.list().unwrap_or_default().into_iter().filter(|m| m.read_error.is_none()).map(|m| m.id).collect();
        let missing = alcyo_search::service::unindexed(data, &all);
        let building = (missing > 0 && missing * 2 >= all.len()).then_some(all.len());
        let _ = jobs.send(alcyo_search::service::Job::Index(all));
        self.search = Some(MeetingSearch { jobs, events, indexing: None, building, held: false, asked: String::new(), typed_at: None, ticket: 0, asking: false, hits: vec![], saved: HashMap::new(), error: None, _guard: guard });
    }

    /// Whether search by meaning can run here now, or why meetings are searched by their words instead.
    pub(crate) fn search_by_meaning(&self) -> ByMeaning {
        let bytes = self.embedding_file().and_then(|path| std::fs::metadata(path).ok()).map(|m| m.len());
        by_meaning(self.form.saved.meeting_search, !crate::platform::OWN_PROGRAMS, alcyo_llama::BUILT_IN, bytes, alcyo_llama::available_memory())
    }

    /// Whether the search box finds meetings by meaning now: search is running and has not failed. Otherwise, as when
    /// the iPad had no memory left for its model, it finds the words themselves.
    pub(crate) fn searching_by_meaning(&self) -> bool {
        self.search.as_ref().is_some_and(|s| s.error.is_none())
    }

    /// Turn meeting search on or off. On, it downloads its model first if the app came without it.
    fn set_meeting_search(&mut self, on: bool, cx: &mut Context<Self>) {
        self.form.saved.meeting_search = on;
        if let Err(e) = self.form.saved.save() {
            self.form.note = Some(format!("{e:#}"));
        }
        if on {
            if self.embedding_file().is_some() {
                self.start_search();
            } else if crate::platform::OWN_PROGRAMS {
                self.start_download(alcyo_models::embedding(), cx);
            }
        } else {
            // Dropping the worker's channel stops it, and its model with it.
            self.search = None;
        }
        cx.notify();
    }

    fn pump_search(&mut self, changed: &mut bool) {
        use alcyo_search::service::{Event as SearchEvent, Job};
        // While listening, the CPU is for hearing and the board; the meeting is read again once it stops.
        let listening = self.pipeline.listening();
        let library: Vec<String> = self.library.iter().filter(|m| m.read_error.is_none()).map(|m| m.id.clone()).collect();
        if self.search.is_none() && !self.search_tried {
            // At start, once: search that was turned on comes back on.
            self.search_tried = true;
            self.start_search();
        }
        let Some(search) = &mut self.search else { return };
        while let Ok(event) = search.events.try_recv() {
            *changed = true;
            match event {
                SearchEvent::Indexing { done, total } => {
                    search.indexing = (done < total).then_some((done, total));
                    if search.indexing.is_none() {
                        search.building = None;
                    }
                }
                SearchEvent::Indexed { .. } => {}
                SearchEvent::Found { ticket, hits } => {
                    if ticket == search.ticket {
                        search.hits = hits;
                        search.asking = false;
                        search.error = None;
                    }
                }
                SearchEvent::Failed(error) => {
                    search.indexing = None;
                    search.building = None;
                    search.asking = false;
                    search.error = Some(error);
                }
            }
        }
        // Indexing waits while listening, and goes on from where it stopped once listening stops.
        if search.held != listening {
            search.held = listening;
            let _ = search.jobs.send(Job::Hold(listening));
        }
        if !listening {
            let due: Vec<String> = search.saved.iter().filter(|(_, at)| at.elapsed() >= REINDEX_AFTER).map(|(id, _)| id.clone()).collect();
            if !due.is_empty() {
                search.saved.retain(|id, _| !due.contains(id));
                let _ = search.jobs.send(Job::Index(due));
            }
        }
        if search.typed_at.is_some_and(|at| at.elapsed() >= QUERY_AFTER) {
            search.typed_at = None;
            search.ticket += 1;
            search.asking = true;
            let _ = search.jobs.send(Job::Find { text: search.asked.clone(), meetings: library, limit: 8, ticket: search.ticket });
        }
    }

    /// Where meeting search stands, for the settings: downloading, indexing, ready, or what went wrong.
    fn search_status(&self) -> Option<(String, bool)> {
        if !self.form.saved.meeting_search {
            return None;
        }
        if !crate::platform::OWN_PROGRAMS {
            match self.search_by_meaning() {
                ByMeaning::Off => return None,
                ByMeaning::NoModel => return Some((t("ipad-search-no-model").to_string(), false)),
                ByMeaning::NoMemory if self.search.is_none() => return Some((t("ipad-search-no-memory").to_string(), false)),
                _ => {}
            }
            if let Some(error) = self.search.as_ref().and_then(|s| s.error.clone()) {
                return Some((crate::ta!("ipad-search-failed", error = error), true));
            }
        }
        let model = alcyo_models::embedding();
        if let Some(download) = self.download.as_ref().filter(|d| d.id == model.id) {
            let share = download.progress.as_ref().map_or(0.0, |p| p.done as f64 / p.total.max(1) as f64);
            return Some((ta!("downloading-the-model-percent", percent = (share * 100.0).round()), false));
        }
        if self.search.is_none() && self.embedding_file().is_none() {
            return Some((t("its-model-is-not-here").to_string(), true));
        }
        let search = self.search.as_ref()?;
        if let Some(error) = &search.error {
            return Some((error.clone(), true));
        }
        Some(match search.indexing {
            Some((done, total)) => (ta!("reading-meetings-of", done = done, total = total), false),
            None => (t("ready-type-in-the-meetings").to_string(), false),
        })
    }

    /// The library's query changed: ask again once typing pauses, or clear the results.
    fn search_typed(&mut self, text: &str) {
        // On the iPad search by meaning waits for memory enough for its model: once there is, a query starts it.
        if self.search.is_none() && !crate::platform::OWN_PROGRAMS && text.trim().chars().count() >= 2 {
            self.start_search();
        }
        let Some(search) = &mut self.search else { return };
        let text = text.trim();
        if text == search.asked {
            return;
        }
        query_changed(&mut search.asked, &mut search.hits, &mut search.ticket, text);
        search.typed_at = (text.chars().count() >= 2).then(Instant::now);
        search.asking = search.typed_at.is_some();
    }

    /// Open a found passage: its meeting, at its line (the one saying what was searched for, `query`, the words these
    /// results were found for), its board or the summary.
    fn open_found(&mut self, found: &alcyo_search::service::Found, query: &str, window: &mut Window, cx: &mut Context<Self>) {
        use alcyo_search::Source;
        self.open_meeting(&found.meeting, cx);
        if self.live.id() != found.meeting {
            return;
        }
        // Out of the search, the board has the keys again (Ctrl+K, Escape), as after a card closes; not taken from a
        // line or a label still being written in its own field.
        let held = |field: &Entity<InputState>| gpui_kit::Focusable::focus_handle(field.read(cx), cx).is_focused(window);
        let writing = self.edit.editing.as_ref().is_some_and(|(_, field)| held(field)) || (self.ink.borrow().editing && held(&self.label_input));
        if !writing {
            window.focus(&self.focus, cx);
        }
        match &found.source {
            Source::Transcript { first, last } => {
                self.panel = Panel::Transcript;
                self.transcript_open = true;
                if let Some(line) = said_line(&self.live.lines, *first, *last, query) {
                    self.jumped_line = Some((line, Instant::now()));
                }
            }
            Source::Board { page, node } => {
                if *page != self.live.page() {
                    self.go_to_page(*page, cx);
                }
                self.panel = Panel::Transcript;
                // On that board still, shown there and marked a moment; on no other, should the page not open.
                let mut ink = self.ink.borrow_mut();
                ink.sought = (self.live.page() == *page).then(|| found_item(&self.live.graph, node, query)).flatten().map(|item| Sought {
                    ids: if &item == node { vec![item] } else { vec![item, node.clone()] },
                    asked: Instant::now(),
                    shown: None,
                });
            }
            Source::Summary { .. } => self.panel = Panel::Summary,
        }
        cx.notify();
    }

    /// The search box says what it finds now ([`search_hint`]), in the language now: written only when that changes,
    /// as search by meaning is turned on or off, starts once its model is here, or fails, and as the language changes.
    fn sync_search_hint(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = (search_hint(crate::platform::ipad_layout(), self.searching_by_meaning()), crate::i18n::code());
        if self.home.hint != Some(now) {
            self.home.hint = Some(now);
            self.library_query.update(cx, |state, cx| state.set_placeholder(t(now.0), window, cx));
        }
    }

    /// Where what lies over the board's foot begins now, down the board, for the selection's bar to stay above it: the
    /// iPad's keyboard and, in a narrow window, its bar with the transcript's sheet or the newest line over it. Far
    /// below on the desktop, or with none.
    fn board_covered_from(&self, window: &Window) -> f32 {
        if !crate::platform::ipad_layout() {
            return f32::MAX;
        }
        let f = ipad::Frame::of(window);
        let origin = f32::from(self.ink.borrow().canvas.origin.y);
        let keyboard = if f.keyboard > 0.0 { f.h - f.keyboard - origin } else { f32::MAX };
        keyboard.min(self.compact_covered(&f).map_or(f32::MAX, |covered| f.h - covered - origin))
    }

    /// The size of the board model still to get, when none is here and no remote model draws: the recommended one's.
    pub(super) fn board_model_to_get(&self) -> Option<String> {
        let remote = self.form.saved.enabled && self.form.saved.is_complete();
        if remote || alcyo_models::current(&self.models).is_some() {
            return None;
        }
        alcyo_models::catalog().into_iter().find(|m| m.id == alcyo_models::recommended()).map(|m| gigabytes(m.size))
    }

    fn start_download(&mut self, model: Model, cx: &mut Context<Self>) {
        self.download_failed = None;
        self.download_why = None;
        self.begin_download(model);
        cx.notify();
    }

    fn begin_download(&mut self, model: Model) {
        if self.download.is_some() {
            return;
        }
        let (tx, updates) = channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let (flag, dir) = (cancel.clone(), self.models.clone());
        let proxy = alcyo_models::net::chosen();
        self.download = Some(Download { id: model.id, label: model.label, cancel, updates, progress: None, model: model.clone(), proxy, restart: false });
        self.form.note = None;
        std::thread::spawn(move || {
            let progress = tx.clone();
            let result = alcyo_models::download(&model, &dir, &flag, &mut |p| {
                let _ = progress.send(DownloadUpdate::Progress(p));
            });
            let _ = tx.send(DownloadUpdate::Finished(result.map_err(|e| format!("{e:#}"))));
        });
    }

    /// After the proxy setting changes, and once it has stayed the same a moment, a download still going
    /// through the old proxy stops and starts again through the new one.
    fn proxy_changed(&mut self, cx: &mut Context<Self>) {
        self.apply_proxy();
        self.proxy_generation += 1;
        let generation = self.proxy_generation;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(1500)).await;
            let _ = this.update(cx, |this, _| {
                if this.proxy_generation != generation {
                    return;
                }
                let now = alcyo_models::net::chosen();
                if let Some(download) = this.download.as_mut().filter(|d| !d.restart && d.proxy != now) {
                    download.restart = true;
                    download.cancel.store(true, Ordering::Relaxed);
                }
            });
        })
        .detach();
    }

    fn use_model(&mut self, model: &Model, cx: &mut Context<Self>) {
        match alcyo_models::select(model, &self.models) {
            Ok(()) => {
                self.form.remote = false;
                self.form.saved.enabled = false;
                if let Err(e) = self.form.saved.save() {
                    self.form.note = Some(format!("{e:#}"));
                }
                self.apply_backend();
            }
            Err(e) => self.form.note = Some(format!("{e:#}")),
        }
        // Which caches are in use, and the model chosen, changed.
        self.storage.changed();
        cx.notify();
    }

    fn finish_save(&mut self, result: Result<u64, String>, covers: u64) {
        self.last_attempt = Some(Instant::now());
        match result {
            Ok(revision) => {
                self.live.saved(revision);
                self.saved_changes = covers;
                if let Some(search) = &mut self.search {
                    search.saved.insert(self.live.id().to_string(), Instant::now());
                }
                self.save = if self.live.changes == covers { SaveState::Saved } else { SaveState::Dirty };
                self.list_saved();
            }
            Err(error) => {
                eprintln!("save failed: {error}");
                self.save = SaveState::Failed(error);
            }
        }
    }

    /// The meeting list's entry for this meeting as it was just saved, first in the list: made here on its
    /// first save, so the sidebar shows a new meeting without reading every file again.
    fn list_saved(&mut self) {
        let id = self.live.id().to_string();
        let now = chrono::Local::now().timestamp_millis() as f64;
        let lines = self.live.lines.iter().filter(|l| !l["manual"].as_bool().unwrap_or(false) && !alcyo_meetings::is_gone(l)).count();
        let entry = Info { id: id.clone(), title: self.live.title().to_string(), created_at: self.live.created_at().unwrap_or(now), updated_at: now, lines, pages: self.live.pages(), speakers: alcyo_meetings::speakers_of(&self.live.lines), read_error: None, import_failed: alcyo_meetings::import_failure(&self.live.import_info(), &self.live.lines) };
        self.library.retain(|m| m.id != id);
        self.library.insert(0, entry);
    }

    /// Save a short while after the last change. Failures stay on screen and are retried, and the
    /// meeting stays open with everything in it.
    fn autosave(&mut self) -> bool {
        let before = self.save.clone();
        if self.live.changes != self.seen_changes {
            self.seen_changes = self.live.changes;
            self.last_change = Instant::now();
            if !matches!(self.save, SaveState::Failed(_) | SaveState::Saving) && self.dirty() {
                self.save = SaveState::Dirty;
            }
        }
        if let Some((rx, covers)) = &self.saving {
            let covers = *covers;
            match rx.try_recv() {
                Ok(result) => {
                    self.saving = None;
                    self.finish_save(result, covers);
                }
                Err(TryRecvError::Disconnected) => {
                    self.saving = None;
                    self.finish_save(Err("the save did not finish".into()), covers);
                }
                Err(TryRecvError::Empty) => return self.save != before,
            }
        }
        let waited = match self.save {
            SaveState::Failed(_) => self.last_attempt.is_none_or(|t| t.elapsed() >= RETRY_SAVE_AFTER),
            _ => self.last_change.elapsed() >= AUTOSAVE_AFTER,
        };
        if self.dirty() && waited {
            self.start_save();
        }
        self.save != before
    }

    fn start_save(&mut self) {
        let Some(store) = self.store.clone() else { return };
        let covers = self.live.changes;
        let (id, snapshot, origin, revision) = (self.live.id().to_string(), self.live.snapshot(), self.live.origin.clone(), self.live.revision);
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let _ = tx.send(store.save(&id, snapshot, &origin, revision).map_err(|e| format!("{e:#}")));
        });
        self.saving = Some((rx, covers));
        if !matches!(self.save, SaveState::Failed(_)) {
            self.save = SaveState::Saving;
        }
    }

    /// Everything on disk before leaving this meeting. On failure the caller must stay.
    fn flush(&mut self) -> Result<(), String> {
        if let Some((rx, covers)) = self.saving.take() {
            let result = rx.recv().unwrap_or_else(|_| Err("the save did not finish".into()));
            self.finish_save(result, covers);
        }
        if self.dirty() {
            let store = self.store.clone().expect("dirty needs a store");
            let covers = self.live.changes;
            let id = self.live.id().to_string();
            let origin = self.live.origin.clone();
            let revision = self.live.revision;
            let result = store.save(&id, self.live.snapshot(), &origin, revision).map_err(|e| format!("{e:#}"));
            self.finish_save(result, covers);
        }
        self.hold_left_sound();
        match &self.save {
            SaveState::Failed(error) if self.dirty() => Err(error.clone()),
            _ => Ok(()),
        }
    }

    /// A new meeting with nothing in it but sound whose file is still being finished, as when it is left before the
    /// last of it is heard: held as it is, so it is saved once the file is told finished with sound in it, after
    /// another meeting is shown or this one left (`Event::Kept`). Anything else, or sound kept off, holds nothing.
    fn hold_left_sound(&mut self) {
        let id = self.live.id().to_string();
        self.left_sound.retain(|held| held.raw.get("id").and_then(serde_json::Value::as_str) != Some(id.as_str()));
        let files = self.live.sound_to_come();
        if self.store.is_some() && self.live.read_only.is_none() && matches!(self.live.origin, Origin::New) && !self.live.has_content() && !self.live.kept_sound() && !files.is_empty() {
            let revision = self.live.revision;
            self.left_sound.push(LeftSound { files, raw: self.live.snapshot(), revision });
        }
    }

    /// A meeting left before its sound was finished, now with it: saved, and the list read again so it is there.
    fn save_left_sound(&mut self, live: &mut Live) {
        let Some(store) = self.store.clone() else { return };
        let (id, revision) = (live.id().to_string(), live.revision);
        if let Err(e) = store.save(&id, live.snapshot(), &Origin::New, revision) {
            eprintln!("save failed: {e:#}");
            self.notice = Some(format!("{e:#}"));
            return;
        }
        if let Ok(list) = store.list() {
            self.library = list;
        }
    }

    /// Retry a board model that did not start: it is started again now, by the session, which says Loading and then
    /// that it is up or did not start. Until then it is starting, not in use. Nothing of its file or the settings is
    /// touched.
    fn start_model_again(&mut self, cx: &mut Context<Self>) {
        self.session().start_again();
        self.status = self.status.retried();
        cx.notify();
    }

    fn apply_backend(&mut self) {
        if !self.forced_backend {
            // On the iPad another board model takes over at once, without asking: the one in use stops and gives its
            // memory back first (swap_board_model, from the next pump), and the new one loads when a line needs it,
            // as at launch. Until then the one in use is left as it is.
            let chosen = engine_of(&backend_from(&self.form.saved, false, &self.binaries, &self.models));
            if cfg!(target_os = "ios") {
                if self.switch.failed.as_ref() == Some(&chosen) {
                    return;
                }
                if self.switch.swapping || self.switch.active.as_ref().is_some_and(|active| needs_swap(active, &chosen)) {
                    self.switch.wanted = true;
                    return;
                }
            }
            self.switch = ModelSwitch { active: Some(chosen), ..ModelSwitch::default() };
            let backend = backend_from(&self.form.saved, self.live.local_only(), &self.binaries, &self.models);
            // The agent says Ready only when it starts, so a remote model saved later would leave the
            // workbench waiting for a model it already has.
            self.needs_model = matches!(backend, Backend::NoModel);
            // Another model, or the same one set up again: it is started afresh when a line needs it.
            if self.status == ModelStatus::Failed {
                self.status = ModelStatus::Quiet;
            }
            self.session().set_backend(backend);
        }
    }

    /// Switch the iPad's board model to the one now chosen, without asking: the model in use stops and gives its memory
    /// back, and then the one chosen takes over, loading when a line next needs it with the status pill saying so. If
    /// the old one would not stop, or iPadOS has not given memory enough back (`os_proc_available_memory`, checked by
    /// the switcher), the choice stays for the next launch and the person is told how to get there.
    fn swap_board_model(&mut self, cx: &mut Context<Self>) {
        if self.switch.swapping || self.forced_backend {
            return;
        }
        self.switch.wanted = false;
        self.switch.swapping = true;
        let backend = backend_from(&self.form.saved, self.live.local_only(), &self.binaries, &self.models);
        let chosen = engine_of(&backend_from(&self.form.saved, false, &self.binaries, &self.models));
        let switcher = self.session().switcher();
        let to = backend.clone();
        let done = cx.background_executor().spawn(async move { switcher.switch(to).map_err(|e| format!("{e:#}")) });
        cx.spawn(async move |this, cx| {
            let done = done.await;
            let _ = this.update(cx, |this, cx| {
                this.switch.swapping = false;
                match done {
                    Ok(()) => {
                        let again = this.switch.wanted;
                        this.switch = ModelSwitch { active: Some(chosen), ..ModelSwitch::default() };
                        this.needs_model = matches!(backend, Backend::NoModel);
                        this.notice = None;
                        // Chosen again while this one was stopping: that choice goes next.
                        if again {
                            this.apply_backend();
                        }
                    }
                    Err(error) => {
                        eprintln!("switching the board model: {error}");
                        this.switch.wanted = false;
                        this.switch.failed = Some(chosen);
                        this.notice = Some(t("ipad-restart-failed").to_string());
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The compile cache as Settings lists it: each entry found on disk, what to call it, and whether it is in use by
    /// the model running now, so it is not cleared from under it.
    pub(crate) fn compile_cache_view(&self) -> Vec<(compile_cache::Entry, String, bool)> {
        let data = self.models.parent().unwrap_or(&self.models);
        let (running, busy) = match self.session().local_model_up() {
            Ok(model) => (model, false),
            Err(()) => (None, true),
        };
        let catalog = alcyo_models::catalog();
        compile_cache::entries(&compile_cache::root(&self.models), &compile_cache::system_dirs(data))
            .into_iter()
            .map(|entry| {
                let name = match &entry.kind {
                    compile_cache::Kind::Model(file) => catalog.iter().find(|m| m.file == *file).map_or_else(|| file.trim_end_matches(".gguf").to_string(), |m| m.label.to_string()),
                    compile_cache::Kind::Older => t("compile-cache-older").to_string(),
                    compile_cache::Kind::System => t("compile-cache-system").to_string(),
                };
                let used = compile_cache::in_use(&entry, running.as_deref(), busy);
                (entry, name, used)
            })
            .collect()
    }

    /// How big an entry is and when it was built, for its row.
    /// A model's own folder holding no more than the note that it was built (as on the iPad, where Metal keeps what it
    /// compiled for every model in one place) says when, and no size that would mislead.
    pub(crate) fn compile_cache_detail(entry: &compile_cache::Entry) -> String {
        let size = if entry.bytes < 1_000_000 { format!("{:.0} KB", (entry.bytes as f64 / 1e3).ceil()) } else { format!("{:.1} MB", entry.bytes as f64 / 1e6) };
        let when = entry.built.map(|at| {
            let when: chrono::DateTime<chrono::Local> = at.into();
            when.format("%Y-%m-%d %H:%M").to_string()
        });
        match (when, compile_cache::only_noted(entry, cfg!(target_os = "ios"))) {
            (Some(when), true) => ta!("compile-cache-built-when", when = when),
            (Some(when), false) => ta!("compile-cache-built", size = size, when = when),
            (None, true) => t("compile-cache-noted").to_string(),
            (None, false) => size,
        }
    }

    /// Clear one entry of the compile cache, or all of them (`None`), leaving what the running model uses: a model's
    /// next start compiles again what was cleared.
    pub(crate) fn clear_compile_cache(&mut self, which: Option<compile_cache::Kind>, cx: &mut Context<Self>) {
        let mut kept = vec![];
        for (entry, name, used) in self.compile_cache_view() {
            if which.as_ref().is_some_and(|kind| *kind != entry.kind) {
                continue;
            }
            if used {
                kept.push(name);
                continue;
            }
            if let Err(e) = compile_cache::clear(&entry) {
                self.form.note = Some(format!("{e:#}"));
                self.storage_changed(cx);
                return;
            }
        }
        self.form.note = match kept.first() {
            Some(_) if self.session().local_model_up().is_err() => Some(t("compile-cache-busy").to_string()),
            Some(name) => Some(ta!("compile-cache-kept", model = name.clone())),
            None => None,
        };
        self.storage_changed(cx);
    }

    /// The side panel as at a launch: out, on the transcript, and on the iPad laid out afresh (`side_at_start`).
    fn start_side(&mut self) {
        (self.panel, self.transcript_open) = side_at_start(self.panel);
        self.ipad.start_panel_afresh();
    }

    /// Put a meeting on screen. Anything still in flight for the previous one is discarded.
    fn show(&mut self, live: Live) {
        self.replay = None;
        self.start_side();
        if self.pipeline.listening() {
            self.toggle_mic();
        }
        // Another meeting (`show` is only for that: a document added to this one is `reshow`): sound from now on is
        // its, what came before still the one before's, however late it is heard.
        self.pipeline.hear_for_another_meeting();
        self.circle_tail = None;
        self.paused = false;
        self.editing_title = false;
        // A saved meeting comes on screen quiet: a stray press just now does not start listening (ipad.rs).
        self.ipad.shown_at = live.has_content().then(Instant::now);
        let history: Vec<Utterance> = live.history.iter().filter_map(|h| serde_json::from_value(h.clone()).ok()).collect();
        // The work asked from now on is the meeting shown's in the diagnostic events, before the next frame says so.
        alcyo_diag::set_meeting(Some(live.id()));
        self.session().open(live.graph.clone(), history);
        self.session().set_references(references_of(&live.boards()));
        // Quiet before the new board is laid out: open() lays it out, and a tidy there would be said.
        self.ink.borrow_mut().tells = self.tells();
        self.ink.borrow_mut().open(&live.graph, &live.memory);
        self.summary.reset();
        self.speaker = None;
        self.slots.clear();
        self.draft = None;
        self.speaker_chosen = None;
        self.speaker_line = None;
        self.speaker_hovered = None;
        // Nothing asked over a circle of the last meeting stays: no request, no topic being named, no speech taken
        // for a command.
        self.circle_edit = None;
        self.join = None;
        self.circle_voice = None;
        self.voice_take = Default::default();
        self.join_asked = None;
        self.jumped_line = None;
        self.typing.clear();
        self.typed.clear();
        self.transcript_scroll.reset(0);
        self.transcript_focus_row = None;
        self.transcript_follow = true;
        self.transcript_unseen = false;
        self.transcript_scrolled.set(false);
        // Redraws on their way, failed or put off belong to the meeting left: none shows against this one's lines,
        // whose own boards still behind are kept with them ([`alcyo_meetings::edit::behind`]).
        self.edit = Default::default();
        // What was exported from the meeting left, saved or failed, is not this one's: no file of its to share again.
        self.exported = None;
        self.diag.forget_result();
        self.live = live;
        self.live.adopt_summary_source(&fingerprint_of(&self.live));
        self.show_page_image();
        self.saved_changes = self.live.changes;
        self.seen_changes = self.live.changes;
        self.save = SaveState::Idle;
        self.last_attempt = None;
        self.notice = None;
        self.tidied_by_rule = None;
        self.apply_backend();
        self.start_in_scene();
        self.refresh_people();
        if let Some(store) = &self.store {
            let _ = store.remember_opened(self.live.id());
        }
    }

    /// The meeting on screen changed in place (a document added to it): the board model, the ink and the page are
    /// given it again, as when a page is turned, while listening, a pause, who is speaking and what is being said go
    /// on, and sound is still heard for it.
    fn reshow(&mut self) {
        let history: Vec<Utterance> = self.live.history.iter().filter_map(|h| serde_json::from_value(h.clone()).ok()).collect();
        alcyo_diag::set_meeting(Some(self.live.id()));
        self.session().open(self.live.graph.clone(), history);
        self.session().set_references(references_of(&self.live.boards()));
        self.ink.borrow_mut().open(&self.live.graph, &self.live.memory);
        self.show_page_image();
    }

    /// Leave the current meeting only if it is safely saved; otherwise stay and say why.
    fn leave(&mut self) -> bool {
        self.leave_for(None)
    }

    /// Leaving, for `next`, which is done by itself if the meeting's sound must be heard to its end first.
    fn leave_for(&mut self, next: Option<tail_wait::Next>) -> bool {
        // Listening stops before the meeting is saved, so its time and audio kept of it are noted in it, and its last
        // sentences come to it (the next meeting opens quiet: `show`).
        if self.pipeline.listening() {
            self.toggle_mic();
        }
        // Its last sentences, still being heard, are this meeting's: the window stays for them (tail_wait.rs).
        if self.tail_holds(next) {
            return false;
        }
        self.count_listening();
        match self.flush() {
            Ok(()) => true,
            Err(error) => {
                self.notice = Some(crate::ta!("staying-on-this-meeting-because", error = format!("{error}")));
                false
            }
        }
    }

    fn new_meeting(&mut self, cx: &mut Context<Self>) {
        if self.leave_for(Some(tail_wait::Next::NewMeeting)) {
            self.show(Live::new());
            self.panel = Panel::Transcript;
            self.rail_on_open(true);
        }
        cx.notify();
    }

    /// Keep this board's topics as a template, named after the meeting.
    fn save_template(&mut self, cx: &mut Context<Self>) {
        let topics: Vec<String> = self.live.graph.nodes.iter().filter(|n| n.kind == Kind::Topic).map(|n| n.label.clone()).collect();
        if topics.is_empty() {
            return;
        }
        let name = Some(self.live.title().to_string()).filter(|t| !t.is_empty()).unwrap_or_else(|| topics.join(" · "));
        self.form.saved.templates.retain(|(n, _)| *n != name);
        self.form.saved.templates.push((name, topics));
        if let Err(e) = self.form.saved.save() {
            self.notice = Some(format!("{e:#}"));
        }
        cx.notify();
    }

    fn forget_template(&mut self, index: usize, cx: &mut Context<Self>) {
        if index < self.form.saved.templates.len() {
            self.form.saved.templates.remove(index);
            if let Err(e) = self.form.saved.save() {
                self.notice = Some(format!("{e:#}"));
            }
        }
        cx.notify();
    }

    /// A new meeting with a template's topics already on the board, for the model to fill.
    fn new_meeting_from(&mut self, topics: Vec<String>, cx: &mut Context<Self>) {
        if self.leave_for(Some(tail_wait::Next::NewFrom(topics.clone()))) {
            let mut live = Live::new();
            let ops: String = topics.iter().map(|t| format!("T 「{t}」\n")).collect();
            let mut graph = Graph::default();
            graph.apply(&parse_ops(&ops));
            // Kept so the summary can follow the same structure.
            graph.extra.insert("template".into(), serde_json::json!(topics));
            live.change_board(graph, serde_json::Value::Null);
            self.show(live);
            self.panel = Panel::Transcript;
            self.rail_on_open(true);
        }
        cx.notify();
    }

    fn open_meeting(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(store) = self.store.clone() else { return };
        // Coming into a meeting again is no search: what one found and did not show yet is not shown over it now.
        self.ink.borrow_mut().sought = None;
        if id == self.live.id() {
            // Already open: come back to it from whatever page covers it, opened again as it starts; from the iPad's
            // list of meetings, the list put away, the panel beside the board as it was.
            if self.ipad_sidebar_shown() {
                self.ipad_toggle_sidebar();
            }
            if !self.panel.beside_board() {
                self.panel = Panel::Transcript;
                self.start_side();
            }
        } else if self.leave_for(Some(tail_wait::Next::Open(id.to_string()))) {
            match store.load(id) {
                Ok(Some(loaded)) => {
                    self.show(Live::from_loaded(loaded));
                    self.panel = Panel::Transcript;
                    self.rail_on_open(false);
                }
                Ok(None) => self.notice = Some(t("that-meeting-no-longer-exists").into()),
                Err(e) => self.notice = Some(crate::ta!("could-not-open-the-meeting", error = format!("{e:#}"))),
            }
        }
        cx.notify();
    }

    /// A line with its names written as the glossary has them. What was heard is kept for the line.
    fn as_glossary_writes(&mut self, heard: &str) -> String {
        let written = Glossary::parse(&self.form.saved.glossary).correct(heard);
        self.heard = (written != heard).then(|| heard.to_string());
        written
    }

    /// The text recognition gave, on the line just added, when the glossary changed it.
    fn keep_heard_text(&mut self) {
        if let (Some(heard), Some(line)) = (self.heard.take(), self.live.lines.last_mut()) {
            line["rawText"] = serde_json::Value::from(heard);
        }
    }

    /// When the model starts a topic on a board that already holds a good deal, offer the topic a board of
    /// its own. Each topic is offered once, and not just after a turn to another board.
    fn offer_topic_board(&mut self, drawn: &Graph) {
        if self.topic_hint.is_some() {
            self.topic_hint_age += 1;
            if self.topic_hint_age > TOPIC_HINT_REPLIES {
                self.topic_hint = None;
            }
        }
        let before = &self.live.graph;
        if before.nodes.len() < BUSY_BOARD || self.page_quiet > 0 {
            return;
        }
        let new = drawn.nodes.iter().find(|n| n.kind == Kind::Topic && !before.nodes.iter().any(|o| o.id == n.id) && !self.topics_offered.contains(&n.id));
        if let Some(topic) = new {
            self.topics_offered.insert(topic.id.clone());
            self.topic_hint = Some((topic.id.clone(), topic.label.chars().take(24).collect()));
            self.topic_hint_age = 0;
        }
    }

    /// Give the offered topic its own board, and carry on there.
    /// Start a blank board in this meeting and turn to it; the talk goes on there.
    fn new_board(&mut self, cx: &mut Context<Self>) {
        if !self.editable() || self.replay.is_some() {
            cx.notify();
            return;
        }
        self.live.add_board(&crate::note!("note-new-board"));
        self.page_hint = None;
        self.topic_hint = None;
        self.page_quiet = QUIET_AFTER_TURNING;
        let history: Vec<Utterance> = self.live.history.iter().filter_map(|h| serde_json::from_value(h.clone()).ok()).collect();
        alcyo_diag::set_meeting(Some(self.live.id()));
        self.session().open(self.live.graph.clone(), history);
        self.ink.borrow_mut().open(&self.live.graph, &self.live.memory);
        self.show_page_image();
        cx.notify();
    }

    fn split_topic(&mut self, cx: &mut Context<Self>) {
        let Some((id, label)) = self.topic_hint.take() else { return };
        if self.replay.is_some() || !self.live.split_topic(&id, &crate::note!("note-moved-to-new-board", t = label)) {
            cx.notify();
            return;
        }
        self.show_new_board(cx);
    }

    /// Show the board just made from what was taken off this one, to the model and on screen.
    fn show_new_board(&mut self, cx: &mut Context<Self>) {
        self.page_hint = None;
        self.page_quiet = QUIET_AFTER_TURNING;
        let history: Vec<Utterance> = self.live.history.iter().filter_map(|h| serde_json::from_value(h.clone()).ok()).collect();
        alcyo_diag::set_meeting(Some(self.live.id()));
        self.session().open(self.live.graph.clone(), history);
        self.ink.borrow_mut().open(&self.live.graph, &self.live.memory);
        self.show_page_image();
        cx.notify();
    }

    /// Follow the material being talked about. A line asking for a board, or agreeing to the one offered,
    /// turns to it and is not drawn; it stays in the transcript. Otherwise a board the line is clearly
    /// about is offered. True when the line was such a request.
    fn follow_pages(&mut self, text: &str, cx: &mut Context<Self>) -> bool {
        if self.live.pages() < 2 || self.replay.is_some() {
            return false;
        }
        let pages = follow::pages(&self.live.boards());
        let current = self.live.page();
        let agreed = self.page_hint.as_ref().map(|h| h.0).filter(|_| {
            let t = text.trim().trim_end_matches(|c: char| c.is_ascii_punctuation() || "。！？、".contains(c)).to_lowercase();
            ["跳过去", "翻过去", "过去看看", "切过去", "go there", "go to it", "switch to it", "そっちへ", "そっちに", "そこへ"].iter().any(|w| t == *w || t.ends_with(w))
        });
        if let Some(board) = follow::asked(text, &pages, current).or(agreed) {
            self.page_quiet = QUIET_AFTER_TURNING;
            self.live.turned_to(board);
            self.go_to_page(board, cx);
            return true;
        }
        if self.page_quiet > 0 {
            self.page_quiet -= 1;
            return false;
        }
        let about = follow::suggested(text, &pages, current);
        // Turning by itself, the line is drawn on the page it is about.
        if let Some(board) = about.filter(|_| self.form.saved.turn_pages) {
            self.page_quiet = QUIET_AFTER_TURNING;
            self.go_to_page(board, cx);
            return false;
        }
        self.page_hint = about.map(|b| (b, pages[b].number, pages[b].title.chars().take(32).collect()));
        false
    }

    fn go_to_page(&mut self, page: usize, cx: &mut Context<Self>) {
        if self.replay.is_some() {
            self.notice = Some(t("can-t-switch-boards-during").into());
            cx.notify();
            return;
        }
        self.live.go_to_page(page);
        self.page_hint = None;
        self.topic_hint = None;
        let history: Vec<Utterance> = self.live.history.iter().filter_map(|h| serde_json::from_value(h.clone()).ok()).collect();
        alcyo_diag::set_meeting(Some(self.live.id()));
        self.session().open(self.live.graph.clone(), history);
        self.ink.borrow_mut().open(&self.live.graph, &self.live.memory);
        self.show_page_image();
        cx.notify();
    }

    /// Open an imported document's first page, remembering the board it was opened from.
    fn open_document(&mut self, doc: &str, cx: &mut Context<Self>) {
        let Some(&first) = self.live.document_pages(doc).first() else {
            self.notice = Some(t("this-document-s-pages-are").into());
            cx.notify();
            return;
        };
        let from = self.live.page();
        self.go_to_page(first, cx);
        if self.live.page() == first {
            self.trail = Some((from, doc.to_string()));
        }
    }

    /// Back to the board the document was opened from.
    fn leave_document(&mut self, cx: &mut Context<Self>) {
        if let Some((from, _)) = self.trail.take() {
            self.go_to_page(from, cx);
        }
    }

    fn pump_import(&mut self, changed: &mut bool) {
        let ImportState::Reading { updates, progress, .. } = &mut self.import else { return };
        loop {
            match updates.try_recv() {
                Ok(ImportUpdate::Progress(text)) => {
                    *progress = text;
                    *changed = true;
                }
                Ok(ImportUpdate::Finished(result)) => {
                    self.import = match result {
                        Ok(preview) => ImportState::Ready(preview),
                        Err(error) => {
                            eprintln!("import failed: {error}");
                            ImportState::Failed(error)
                        }
                    };
                    *changed = true;
                    return;
                }
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => {
                    self.import = ImportState::Failed("the import did not finish".to_string());
                    *changed = true;
                    return;
                }
            }
        }
    }

    pub(super) fn pick_import_file(&mut self, cx: &mut Context<Self>) {
        let answer = cx.prompt_for_paths(gpui_kit::PathPromptOptions { files: true, directories: false, multiple: false, prompt: None });
        cx.spawn(async move |this, cx| {
            let answer = answer.await;
            let _ = this.update(cx, |this, cx| match answer {
                Ok(Ok(Some(paths))) => {
                    let paths = this.take_in(&paths);
                    if !paths.is_empty() {
                        this.import_paths(&paths, cx);
                    }
                }
                // The picker could not be shown: said, not nothing.
                Ok(Err(e)) => {
                    this.notice = Some(format!("{e:#}"));
                    cx.notify();
                }
                _ => {}
            });
        })
        .detach();
    }

    /// Picked files, brought into the app at once where the system may take them back (the iPad: see
    /// crate::incoming), with a word for any that could not be.
    pub(super) fn take_in(&mut self, paths: &[PathBuf]) -> Vec<PathBuf> {
        let (kept, problems) = crate::incoming::adopt_picked(paths);
        if !problems.is_empty() {
            self.notice = Some(problems.join("\n"));
        }
        kept
    }

    /// The Home Screen's quick actions: what was chosen there done here, and the meeting last worked on kept among
    /// them as it changes (TestFlight 0.36.1, item 3).
    fn pump_quick_actions(&mut self, changed: &mut bool, cx: &mut Context<Self>) {
        use crate::quick_actions::{route, Step};
        for action in crate::quick_actions::take() {
            *changed = true;
            match route(&action, self.pipeline.listening(), self.live.has_content()) {
                Step::Nothing => {}
                Step::Listen { new_meeting } => {
                    if new_meeting {
                        self.new_meeting(cx);
                    }
                    // A meeting that could not be left (still saving) is kept, and not listened to over.
                    if !self.live.has_content() && !self.pipeline.listening() && !(crate::platform::ipad_layout() && self.ipad_sound_intro_first()) {
                        self.press_listen();
                    }
                }
                Step::NewMeeting => {
                    if crate::platform::ipad_layout() {
                        self.ask_who(cx);
                    } else {
                        self.new_meeting(cx);
                    }
                }
                Step::Import => {
                    if self.panel != Panel::Import {
                        self.toggle_panel(Panel::Import, cx);
                    }
                }
                Step::Open(id) => self.open_meeting(&id, cx),
            }
        }
        if !cfg!(target_os = "ios") {
            return;
        }
        let recent = self.recent_meeting();
        if self.quick_recent.as_ref() != Some(&recent) {
            crate::quick_actions::set_recent(recent.as_ref());
            self.quick_recent = Some(recent);
        }
    }

    /// The meeting last worked on, as the Home Screen's quick action shows it: the one on screen when it has
    /// anything in it, else the one changed last.
    fn recent_meeting(&self) -> Option<crate::quick_actions::Recent> {
        let (id, title, created, speakers) = if self.store.is_some() && self.live.has_content() && self.live.read_only.is_none() {
            (self.live.id().to_string(), self.live.title().to_string(), self.live.created_at(), self.live.speakers().len())
        } else {
            let m = self.library.iter().filter(|m| m.read_error.is_none()).max_by(|a, b| a.updated_at.total_cmp(&b.updated_at))?;
            (m.id.clone(), m.title.clone(), Some(m.created_at), m.speakers.len())
        };
        let when = created.and_then(|ms| meeting_when(ms as i64));
        let subtitle = match when {
            Some(when) if speakers > 0 => ta!("ipad-meeting-started", when = when, n = speakers),
            Some(when) => when,
            None => String::new(),
        };
        let title = shown_title(&title);
        Some(crate::quick_actions::Recent { id, title, subtitle })
    }

    /// Files shared to the app from elsewhere, once they are in: recordings to the import form, a document or
    /// picture read as a picked one is.
    fn pump_incoming(&mut self, changed: &mut bool, cx: &mut Context<Self>) {
        let arrived = crate::incoming::take();
        if arrived.is_empty() {
            return;
        }
        *changed = true;
        let (mut audio, mut other, mut problems) = (vec![], vec![], vec![]);
        for result in arrived {
            match result {
                Ok(path) if alcyo_audio::file::is_audio(&path) => audio.push(path),
                Ok(path) => other.push(path),
                Err(problem) => problems.push(problem),
            }
        }
        if !problems.is_empty() {
            self.notice = Some(problems.join("\n"));
        }
        if !audio.is_empty() {
            self.import_recordings(&audio, cx);
        }
        // One document at a time, as the picker gives; the rest are let go.
        let mut other = other.into_iter();
        if let Some(first) = other.next() {
            if audio.is_empty() {
                self.import_paths(std::slice::from_ref(&first), cx);
            } else {
                crate::incoming::release(&first);
            }
        }
        for rest in other {
            crate::incoming::release(&rest);
        }
    }

    fn import_paths(&mut self, paths: &[PathBuf], cx: &mut Context<Self>) {
        // Recordings make meetings of their own (round 8).
        let audio: Vec<PathBuf> = paths.iter().filter(|p| alcyo_audio::file::is_audio(p)).cloned().collect();
        if !audio.is_empty() {
            self.import_recordings(&audio, cx);
            return;
        }
        self.panel = Panel::Import;
        match paths {
            [path] if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("pdf")) => self.start_import(ImportSource::File(path.clone()), cx),
            [path] if path.extension().and_then(|e| e.to_str()).is_some_and(|e| IMAGE_TYPES.contains(&e.to_ascii_lowercase().as_str())) => self.import_image_file(path.clone(), cx),
            [_] => {
                self.import = ImportState::Failed(t("you-can-import-pdfs-and").to_string());
                cx.notify();
            }
            _ => {
                self.import = ImportState::Failed(t("choose-one-file-at-a").to_string());
                cx.notify();
            }
        }
    }

    /// The local model and add-on that can read pictures, if both are here.
    fn vision(&self) -> Option<Vision> {
        let model = alcyo_models::current(&self.models)?;
        let add_on = alcyo_models::vision_for(&model.file_name()?.to_string_lossy())?;
        alcyo_models::installed(&add_on, &self.models).then(|| Vision { binaries: self.binaries.clone(), model, projector: self.models.join(&add_on.file) })
    }

    /// Reading an image takes a model on this device, whichever model draws the board.
    fn import_image_file(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let Some(model) = alcyo_models::current(&self.models) else {
            self.import = ImportState::Failed(t("reading-text-in-an-image").to_string());
            cx.notify();
            return;
        };
        let file = model.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
        let Some(add_on) = alcyo_models::vision_for(&file) else {
            self.import = ImportState::Failed(t("this-local-model-can-t").to_string());
            cx.notify();
            return;
        };
        if alcyo_models::installed(&add_on, &self.models) {
            let projector = self.models.join(&add_on.file);
            self.start_import(ImportSource::Image { path, binaries: self.binaries.clone(), model, projector }, cx);
        } else {
            self.import = ImportState::NeedsVision { path, add_on };
            cx.notify();
        }
    }

    fn import_arxiv(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let input = self.arxiv_input.read(cx).value().to_string();
        match alcyo_import::arxiv::parse(&input) {
            Some(id) => {
                self.arxiv_input.update(cx, |state, cx| state.set_value("", window, cx));
                self.start_import(ImportSource::Arxiv(id), cx);
            }
            None => {
                self.import = ImportState::Failed(t("that-s-not-an-arxiv").to_string());
                cx.notify();
            }
        }
    }

    /// Reading goes on elsewhere, and only prepares a preview, so the meeting carries on meanwhile.
    fn start_import(&mut self, source: ImportSource, cx: &mut Context<Self>) {
        if matches!(self.import, ImportState::Reading { .. }) {
            return;
        }
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = cancel.clone();
        let library = self.pdfium.clone();
        let english = !crate::i18n::chinese();
        let vision = self.vision();
        let (tx, updates) = channel();
        // A file brought in for this import goes once it is read (crate::incoming).
        let brought = match &source {
            ImportSource::File(path) | ImportSource::Image { path, .. } => Some(path.clone()),
            ImportSource::Arxiv(_) => None,
        };
        std::thread::spawn(move || {
            let result = read_import(source, vision, &library, english, &stop, &tx);
            if let Some(path) = brought {
                crate::incoming::release(&path);
            }
            let _ = tx.send(ImportUpdate::Finished(result.map_err(|e| format!("{e:#}"))));
        });
        self.import = ImportState::Reading { progress: t("reading-the-selected-file").to_string(), cancel, updates };
        cx.notify();
    }

    fn stop_import(&mut self, cx: &mut Context<Self>) {
        if let ImportState::Reading { cancel, .. } = &self.import {
            cancel.store(true, Ordering::Relaxed);
        }
        self.import = ImportState::Idle;
        cx.notify();
    }

    /// Put a read file in a meeting. Its pictures are kept first, so a failure leaves the preview ready.
    fn place_import(&mut self, fresh: bool, window: &mut Window, cx: &mut Context<Self>) {
        let spec = self.import_pages.read(cx).value().to_string();
        let Some(wanted) = page_ranges(&spec) else {
            self.notice = Some(t("write-pages-as-numbers-and").into());
            cx.notify();
            return;
        };
        let _ = window;
        let ImportState::Ready(preview) = &self.import else {
            cx.notify();
            return;
        };
        // The pages asked for, by their numbers: the preview and what was typed stay as they are until the pages are
        // kept, so a wait cancelled, a range that names none, the board still being drawn or a failed save leave any
        // pages to be chosen again.
        let numbers: Vec<u32> = preview.pages.iter().map(|p| page_number(&p.graph)).collect();
        let pages: Vec<u32> = chosen_pages(&numbers, &wanted).into_iter().map(|i| numbers[i]).collect();
        let choice = ImportChoice { file: preview.name.clone(), pages };
        self.place_read_import(fresh, choice, cx);
    }

    fn place_read_import(&mut self, fresh: bool, choice: ImportChoice, cx: &mut Context<Self>) {
        self.exit_replay(cx);
        // Another file read meanwhile (while this waited): its preview waits for the person, not this choice.
        let picked = match &self.import {
            ImportState::Ready(preview) if preview.name == choice.file => picked_pages(preview.pages.iter().map(|p| page_number(&p.graph)), &choice.pages),
            _ => {
                cx.notify();
                return;
            }
        };
        if picked.is_empty() {
            self.notice = Some(t("none-of-those-pages-are").into());
            self.panel = Panel::Import;
            cx.notify();
            return;
        }
        if import_waits_for_drawing(fresh, &self.live.lines) {
            self.notice = Some(t("the-model-is-still-drawing").into());
            cx.notify();
            return;
        }
        let Some(store) = self.store.clone() else { return };
        if fresh {
            // A new meeting: this one's last sentences come to it first, and the import is done by itself once they
            // have (tail_wait.rs), the preview kept meanwhile.
            if !self.leave_for(Some(tail_wait::Next::Import(choice))) {
                cx.notify();
                return;
            }
        }
        // Into this meeting it is like turning a page: listening, a pause, who is speaking and what is being said go on
        // (`reshow`, not `show`), and nothing here stops listening while the meeting is taken out below, which would
        // enter its time and audio in what stands in for it.
        let ImportState::Ready(preview) = std::mem::replace(&mut self.import, ImportState::Idle) else { return };
        let keep = if fresh { Live::new() } else { std::mem::take(&mut self.live) };
        let id = keep.id().to_string();
        let mut stored = vec![];
        for page in picked.iter().map(|&i| &preview.pages[i]) {
            match store.put_image(&id, "image/jpeg", &page.jpeg) {
                Ok(reference) => stored.push(reference),
                Err(error) => {
                    self.notice = Some(crate::ta!("the-imported-pages-could-not", error = format!("{error:#}")));
                    if !fresh {
                        self.live = keep;
                    }
                    // The preview back on screen, all its pages, to try again (after a wait it was put away).
                    self.import = ImportState::Ready(preview);
                    self.panel = Panel::Import;
                    cx.notify();
                    return;
                }
            }
        }
        // Only now are the pages chosen taken out of the preview: moved, not copied.
        let ImportPreview { name: file, pages: all, title, note, .. } = preview;
        let preview = ImportPreview { name: file, pages: take_pages(all, &picked), title, note: note_with_boards(&note, picked.len()), details: vec![], ready: String::new() };
        self.clear_import_pages = true;
        let mut live = keep;
        if fresh {
            if let Some(title) = &preview.title {
                live.set_title(title);
            }
        }
        // Into a board with something on it, the document goes as its own pages, with a card for it here
        // showing its first page, which opens them.
        let blank = live.graph.underlay().is_none() && !live.graph.nodes.iter().any(|n| n.ink == "ink");
        let name = preview.title.clone().filter(|t| !t.trim().is_empty()).unwrap_or_else(|| preview.name.clone());
        let doc = alcyo_meetings::new_id();
        let first = preview.pages.first().and_then(|p| p.graph.underlay()).zip(stored.first().cloned());
        let from = live.page();
        let carded = !fresh && !blank && first.is_some();
        if let (false, false, Some(((pw, ph), src))) = (fresh, blank, first) {
            let card = Clip { src, pw, ph, x: 0.0, y: 0.0, w: pw, h: ph };
            let graph = self.session().add_document_card(&name, &card, &doc);
            self.next_batch += 1;
            let mut ink = self.ink.borrow_mut();
            ink.update(&graph, self.next_batch);
            let memory = ink.board.snapshot();
            drop(ink);
            live.change_board(graph, memory);
        }
        let added = preview.pages.into_iter().map(|p| p.graph).zip(stored).collect();
        live.add_document(added, &preview.note, Some((doc.as_str(), name.as_str())));
        if fresh {
            self.show(live);
        } else {
            self.live = live;
            self.reshow();
        }
        // Arriving on the new pages, the way back is to the board the card was left on.
        self.trail = carded.then(|| (from, doc.clone()));
        self.live.changes += 1;
        self.panel = Panel::Transcript;
        cx.notify();
    }

    /// Put this board's imported page on screen. A page that cannot be read is said, and the rest shown.
    fn show_page_image(&mut self) {
        self.show_board_image(self.live.page());
    }

    /// The imported page's picture under a board, or none.
    fn show_board_image(&mut self, board: usize) {
        let reference = self.live.board_images().into_iter().nth(board).flatten();
        self.ink.borrow_mut().page_src.clone_from(&reference);
        let read = reference.map(|r| match &self.store {
            Some(store) => store.page_image(self.live.id(), &r),
            None => alcyo_meetings::decode_data_url(&r),
        });
        let picture = read.and_then(|image| match image.map_err(|e| format!("{e:#}")).and_then(|i| page_render_image(&i.bytes)) {
            Ok(picture) => Some(picture),
            Err(error) => {
                self.notice = Some(crate::ta!("the-imported-page-could-not", error = format!("{error}")));
                None
            }
        });
        let mut ink = self.ink.borrow_mut();
        let size = self.live.boards().get(board).and_then(Graph::underlay);
        let (picture, small) = picture.zip(size).map(|((picture, small), (w, h))| ((picture, w as f32, h as f32), small)).unzip();
        if let Some((old, _, _)) = std::mem::replace(&mut ink.page, picture) {
            ink.retired.push(old);
        }
        if let Some(old) = std::mem::replace(&mut ink.page_small, small) {
            ink.retired.push(old);
        }
    }

    /// Toggle a mark by hand. It is drawn at once, in the same pen as a mark from the model.
    fn mark(&mut self, id: &str, mark: &str, cx: &mut Context<Self>) {
        if !self.editable() {
            return;
        }
        let span = {
            let ink = self.ink.borrow();
            let unit = match ink.mark_unit {
                MarkUnit::Word => Some(Unit::Word),
                MarkUnit::Sentence => Some(Unit::Sentence),
                MarkUnit::Block => None,
            };
            let rows = self.live.graph.nodes.iter().find(|n| n.id == id).map_or(vec![], |n| n.rows());
            unit.zip(ink.selected_at).and_then(|(unit, (x, y))| span_at(&rows, x, y, mark, unit))
        };
        let graph = match span {
            Some(span) => self.session().toggle_span(id, span),
            None => self.session().toggle_mark(id, mark),
        };
        self.next_batch += 1;
        let mut ink = self.ink.borrow_mut();
        ink.update(&graph, self.next_batch);
        let memory = ink.board.snapshot();
        drop(ink);
        self.live.change_board(graph, memory);
        cx.notify();
    }

    /// Cut the box between two board points out of the imported page, and put it on the board as a clip card
    /// carrying the text printed inside it. Too small a box is taken as a slip and ignored.
    fn cut_clip(&mut self, from: [f32; 2], to: [f32; 2], cx: &mut Context<Self>) {
        self.ink.borrow_mut().stop_cropping();
        cx.notify();
        if !self.editable() {
            return;
        }
        let Some((pw, ph)) = self.live.graph.underlay() else { return };
        let Some(src) = self.live.board_images().into_iter().nth(self.live.page()).flatten() else { return };
        let (x0, y0) = (f64::from(from[0].min(to[0])).max(0.0), f64::from(from[1].min(to[1])).max(0.0));
        let (x1, y1) = (f64::from(from[0].max(to[0])).min(pw), f64::from(from[1].max(to[1])).min(ph));
        if x1 - x0 < CLIP_MIN || y1 - y0 < CLIP_MIN {
            return;
        }
        let clip = Clip { src, pw, ph, x: x0, y: y0, w: x1 - x0, h: y1 - y0 };
        let text = self.live.graph.text_in(&clip);
        let english = alcyo_board::graph::is_english(self.live.graph.nodes.iter().map(|n| n.label.as_str()));
        let label = match text.chars().count() {
            0 => {
                let page = self.live.graph.extra.get("underlay").and_then(|u| u.get("no")).and_then(serde_json::Value::as_u64);
                match (page, english) {
                    (Some(n), true) => format!("Clip of page {n}"),
                    (Some(n), false) => format!("第 {n} 页的摘录"),
                    (None, true) => "Clip".to_string(),
                    (None, false) => "摘录".to_string(),
                }
            }
            n if n > CLIP_LABEL => format!("{}…", text.chars().take(CLIP_LABEL).collect::<String>()),
            _ => text.clone(),
        };
        let (graph, id) = self.session().add_clip(&label, &text, &clip);
        self.next_batch += 1;
        let mut ink = self.ink.borrow_mut();
        ink.update(&graph, self.next_batch);
        ink.selected = Some(id);
        ink.selected_at = None;
        let memory = ink.board.snapshot();
        drop(ink);
        self.live.change_board(graph, memory);
    }

    /// Put a line drawn by hand on the board. On a clip it is kept on the clip; on the page it stays where it
    /// was drawn. Elsewhere the layout moves things about, so it is not kept.
    /// Lift the tool: a mark is put on the page, a crop cut, a circle closed. True when one was being drawn.
    fn tool_up(&mut self, cx: &mut Context<Self>) -> bool {
        let line = {
            let mut ink = self.ink.borrow_mut();
            let times = std::mem::take(&mut ink.scribble_times);
            let at = ink.scribble_clock.1;
            ink.scribble.take().map(|line| {
                // When it began and the time between its points, for a replay to draw it at its pace.
                let dt = if times.len() == line.len() { alcyo_board::hand::deltas(&times) } else { vec![] };
                (line, (at.round(), dt))
            })
        };
        if let Some((line, timing)) = line {
            self.annotate(&line, timing, cx);
            return true;
        }
        let cut = self.ink.borrow_mut().crop.take();
        if let Some((from, to)) = cut {
            self.cut_clip(from, to, cx);
            return true;
        }
        let mut b = self.ink.borrow_mut();
        // On the iPad a tap on the board with the circle in hand and nothing circled puts the circle down.
        if crate::platform::ipad_layout() && b.drawing.as_ref().is_some_and(|d| d.len() < 3) && b.loops.is_empty() {
            b.clear_circles();
            drop(b);
            cx.notify();
            return true;
        }
        if b.drawing.is_some() {
            b.close_loop();
            drop(b);
            cx.notify();
            return true;
        }
        false
    }

    /// `timing` is when the line began, in ms since the epoch, and the time from each of its points to the next.
    fn annotate(&mut self, line: &[[f32; 2]], timing: (f64, Vec<u32>), cx: &mut Context<Self>) {
        cx.notify();
        if !self.editable() || line.len() < 2 {
            self.rubbing = None;
            return;
        }
        let (at, dt) = timing;
        if self.ink.borrow().mark_tool == ERASER {
            let rub = alcyo_board::hand::Rub { points: line.iter().map(|p| [f64::from(p[0]), f64::from(p[1])]).collect(), at: Some(at), dt };
            // The line is still the stroke's while the last of it is rubbed.
            self.ink.borrow_mut().scribble = Some(line.to_vec());
            self.erase(&rub, cx);
            self.ink.borrow_mut().scribble = None;
            return;
        }
        let (tool, card) = {
            let ink = self.ink.borrow();
            let [x, y] = line[0];
            let card = ink.clips.iter().map(|(r, _)| r.clone()).find(|r| f64::from(x) >= r.x && f64::from(x) <= r.x + r.w && f64::from(y) >= r.y && f64::from(y) <= r.y + r.h);
            (ink.mark_tool, card)
        };
        let annotation = match card {
            Some(c) => Annotation { tool: tool.to_string(), on: Some(c.id.clone()), points: line.iter().map(|p| [(f64::from(p[0]) - c.x) / c.w, (f64::from(p[1]) - c.y) / c.h]).collect(), anchor: None, ..Default::default() },
            None => match self.live.graph.underlay() {
                Some((w, h)) if f64::from(line[0][0]) <= w && f64::from(line[0][1]) <= h && line[0][0] >= 0.0 && line[0][1] >= 0.0 => {
                    Annotation { tool: tool.to_string(), on: None, points: line.iter().map(|p| [f64::from(p[0]), f64::from(p[1])]).collect(), anchor: None, ..Default::default() }
                }
                // On the iPad the Pencil marks the board itself too. A line drawn over something holds on to it,
                // so it moves with it when the board is laid out again.
                _ if crate::platform::ipad_layout() => {
                    let points: Vec<[f64; 2]> = line.iter().map(|p| [f64::from(p[0]), f64::from(p[1])]).collect();
                    let anchor = alcyo_board::graph::anchor_for(&points, &self.ink.borrow().targets);
                    Annotation { tool: tool.to_string(), on: None, points, anchor, ..Default::default() }
                }
                _ => {
                    self.notice = Some(t("marks-go-on-an-imported").to_string());
                    return;
                }
            },
        };
        let annotation = Annotation { at: Some(at), dt, ..annotation };
        // The iPad's pens: their own colour, width and opacity.
        let look = self.ink.borrow().mark_look;
        let annotation = match look {
            Some(l) => Annotation { color: Some(l.color), width: Some(l.width), alpha: Some(l.alpha), pencil: l.pencil, ..annotation },
            None => annotation,
        };
        let graph = self.session().annotate(annotation);
        self.next_batch += 1;
        let mut ink = self.ink.borrow_mut();
        ink.by_hand = true;
        ink.update(&graph, self.next_batch);
        let memory = ink.board.snapshot();
        drop(ink);
        self.live.change_board(graph, memory);
    }

    /// Leave a clip card where it was dragged: moved by `by` from where the layout had it. Only that card moves.
    fn move_card(&mut self, id: &str, by: [f32; 2], cx: &mut Context<Self>) {
        cx.notify();
        if !self.editable() {
            return;
        }
        let Some(card) = self.ink.borrow().clips.iter().find(|(r, _)| r.id == id).map(|(r, _)| r.clone()) else { return };
        let graph = self.session().place(id, card.x + f64::from(by[0]), card.y + f64::from(by[1]));
        self.next_batch += 1;
        let mut ink = self.ink.borrow_mut();
        ink.jump = true;
        ink.update(&graph, self.next_batch);
        ink.selected = Some(id.to_string());
        let memory = ink.board.snapshot();
        drop(ink);
        self.live.change_board(graph, memory);
    }

    /// Put a clip card into the inbox: its part of the page as a picture of its own, its words, its marks and
    /// what was drawn on it. With `take` the card leaves the board; otherwise it stays and a copy goes.
    fn tuck(&mut self, id: &str, take: bool, cx: &mut Context<Self>) {
        cx.notify();
        let (Some(inbox), Some(store)) = (&self.inbox, &self.store) else { return };
        let Some(node) = self.live.graph.nodes.iter().find(|n| n.id == id).cloned() else { return };
        let Some(clip) = node.clip() else { return };
        let src = if clip.src.is_empty() { self.live.board_images().into_iter().nth(self.live.page()).flatten() } else { Some(clip.src.clone()) };
        let picture = src.context("the page under this board has no picture").and_then(|src| store.page_image(self.live.id(), &src)).and_then(|image| clip_png(&image.bytes, &clip));
        let png = match picture {
            Ok(png) => png,
            Err(e) => {
                self.notice = Some(crate::ta!("this-card-could-not-go", error = format!("{e:#}")));
                return;
            }
        };
        let text = node.extra.get("text").and_then(serde_json::Value::as_str).unwrap_or_default().to_string();
        let card = Tucked { id: String::new(), label: node.label.clone(), text, w: clip.w, h: clip.h, image: String::new(), marks: node.marks.clone(), annotations: self.live.graph.drawn_on(id), from: self.live.title().to_string() };
        match inbox.tuck(card, "image/png", &png) {
            Ok(card) => {
                let picture = page_render_image(&png).ok().map(|(picture, _)| picture);
                self.tray.push((card, picture));
            }
            Err(e) => {
                self.notice = Some(crate::ta!("this-card-could-not-go", error = format!("{e:#}")));
                return;
            }
        }
        if take {
            self.edit_board(&[Op::D(Ref::Id(id.to_string()))], cx);
        }
    }

    /// Put a card from the inbox on this board where it was dropped. The card stays in the inbox, for other
    /// boards too; its picture is kept with this meeting.
    fn bring(&mut self, id: &str, at: Point<Pixels>, cx: &mut Context<Self>) {
        cx.notify();
        if !self.editable() {
            return;
        }
        let (Some(inbox), Some(store)) = (&self.inbox, &self.store) else { return };
        let Some((card, _)) = self.tray.iter().find(|(c, _)| c.id == id).cloned() else { return };
        let src = inbox.image(&card).and_then(|image| store.put_image(self.live.id(), &image.mime, &image.bytes));
        let src = match src {
            Ok(src) => src,
            Err(e) => {
                self.notice = Some(crate::ta!("this-card-could-not-be", error = format!("{e:#}")));
                return;
            }
        };
        let clip = Clip { src, pw: card.w, ph: card.h, x: 0.0, y: 0.0, w: card.w, h: card.h };
        let (w, h) = clip.card_size();
        let point = self.ink.borrow().on_board(at);
        let corner = [f64::from(point[0]) - w / 2.0, f64::from(point[1]) - h / 2.0];
        let (graph, new) = self.session().add_card(&card.label, &card.text, &clip, &card.marks, &card.annotations, corner);
        self.next_batch += 1;
        let mut ink = self.ink.borrow_mut();
        ink.update(&graph, self.next_batch);
        ink.selected = Some(new);
        let memory = ink.board.snapshot();
        drop(ink);
        self.live.change_board(graph, memory);
    }

    /// Take a card out of the inbox for good.
    fn discard(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Some(inbox) = &self.inbox {
            if let Err(e) = inbox.remove(id) {
                self.notice = Some(format!("{e:#}"));
            }
            self.tray.retain(|(c, _)| c.id != id);
        }
        cx.notify();
    }

    /// The board with what `line` passes over rubbed out of `board`, the session's board as it is now: whole
    /// strokes, or with `part` (the iPad's eraser in part of stroke, round 9, its width) only what it passes over,
    /// the rest of each stroke staying as pieces of it. None when it passes over nothing. The session's board
    /// changes; the meeting's record does not (see [`Workbench::rub_settle`]).
    fn rub_out(&self, line: &[[f32; 2]], part: Option<f32>, board: &Graph) -> Option<Graph> {
        let ink = self.ink.borrow();
        let cards: Vec<Rect> = ink.clips.iter().map(|(r, _)| r.clone()).collect();
        let strokes = board.annotations();
        match part {
            None => {
                let hit: Vec<usize> = strokes
                    .iter()
                    .enumerate()
                    .filter_map(|(i, a)| {
                        // On its card, or where what it is anchored to has taken it.
                        let points = alcyo_board::compose::annotation_points(a, &cards, &ink.targets)?;
                        erased(&points, line, alcyo_board::hand::reach_of(a)).then_some(i)
                    })
                    .collect();
                drop(ink);
                (!hit.is_empty()).then(|| self.session().erase(&hit))
            }
            Some(width) => {
                let cuts: Vec<(usize, Vec<std::ops::Range<usize>>)> = strokes
                    .iter()
                    .enumerate()
                    .filter_map(|(i, a)| {
                        let points = alcyo_board::compose::annotation_points(a, &cards, &ink.targets)?;
                        let reach = (f64::from(width) + f64::from(a.look().width)) / 2.0;
                        if !erased(&points, line, reach) {
                            return None;
                        }
                        let gone: Vec<bool> = points.iter().map(|p| erased(&[*p], line, reach)).collect();
                        Some((i, alcyo_board::graph::kept_runs(&gone)))
                    })
                    .collect();
                drop(ink);
                (!cuts.is_empty()).then(|| self.session().cut_strokes(&cuts))
            }
        }
    }

    /// Rub out what the eraser passed over since it last did, under the pen as it moves (`lifting` false: at most
    /// every [`RUB_EVERY`]) or, as it lifts, the rest. The board on screen and the session's change at once; the
    /// meeting records the drag when it ends ([`Workbench::rub_settle`]), as one change.
    fn rub_live(&mut self, lifting: bool, cx: &mut Context<Self>) {
        if !self.editable() {
            return;
        }
        let (line, part, drag) = {
            let ink = self.ink.borrow();
            if ink.mark_tool != ERASER {
                return;
            }
            let Some(line) = ink.scribble.clone() else { return };
            (line, ink.erase_part, ink.scribble_clock.1)
        };
        // A new drag starts afresh. One left over, that ended without the tool lifting, is recorded first.
        if self.rubbing.is_some_and(|r| r.drag != drag) {
            let rub = alcyo_board::hand::Rub { points: vec![], at: Some(epoch_ms()), dt: vec![] };
            self.rub_settle(&rub, cx);
        }
        if self.rubbing.is_none() {
            self.rubbing = Some(Rubbing { drag, ..Default::default() });
        }
        let rubbing = self.rubbing.as_mut().expect("just set");
        if !lifting {
            if let Some(wait) = rubbing.last.map(|at| at.elapsed()).filter(|e| *e < RUB_EVERY).map(|e| RUB_EVERY - e) {
                // Too soon after the last: once it is time, what came in meanwhile is rubbed, even if the pen
                // has stopped by then.
                if !rubbing.due {
                    rubbing.due = true;
                    cx.spawn(async move |this, cx| {
                        cx.background_executor().timer(wait).await;
                        let _ = this.update(cx, |this, cx| {
                            if let Some(r) = this.rubbing.as_mut() {
                                r.due = false;
                                this.rub_live(false, cx);
                            }
                        });
                    })
                    .detach();
                }
                return;
            }
        }
        let Some(span) = rub_span(rubbing.done, line.len()) else { return };
        rubbing.done = line.len();
        rubbing.last = Some(Instant::now());
        let board = self.session().board();
        let Some(graph) = self.rub_out(&line[span], part, &board) else { return };
        if let Some(r) = self.rubbing.as_mut() {
            r.took = true;
        }
        self.next_batch += 1;
        let mut ink = self.ink.borrow_mut();
        ink.by_hand = true;
        ink.update(&graph, self.next_batch);
        drop(ink);
        cx.notify();
    }

    /// The eraser's drag is over: what it took goes into the meeting as one change, with its pass, `rub`, for a
    /// replay to rub them out as they were and for one undo to bring all of it back.
    fn rub_settle(&mut self, rub: &alcyo_board::hand::Rub, cx: &mut Context<Self>) {
        let Some(rubbing) = self.rubbing.take() else { return };
        if !rubbing.took {
            return;
        }
        let graph = self.session().board();
        let memory = self.ink.borrow().board.snapshot();
        self.live.erase_by_hand(graph, memory, rub);
        cx.notify();
    }

    /// The eraser lifted: the last of its line rubbed, and the drag recorded as one change.
    fn erase(&mut self, rub: &alcyo_board::hand::Rub, cx: &mut Context<Self>) {
        self.rub_live(true, cx);
        self.rub_settle(rub, cx);
    }

    /// The eraser's drag taken over (a second finger): what it took so far stays taken, recorded as one change.
    fn rub_cancelled(&mut self, line: &[[f32; 2]], cx: &mut Context<Self>) {
        let rub = alcyo_board::hand::Rub { points: line.iter().map(|p| [f64::from(p[0]), f64::from(p[1])]).collect(), at: Some(epoch_ms()), dt: vec![] };
        self.rub_settle(&rub, cx);
    }

    /// Read the page pictures that clips on the board are cut from and are not read yet.
    fn load_clip_images(&mut self) {
        let wanted: Vec<String> = {
            let ink = self.ink.borrow();
            ink.clips.iter().filter_map(|(_, c)| ink.clip_source(c)).filter(|src| !ink.clip_images.contains_key(src)).collect()
        };
        for src in wanted {
            let read = match &self.store {
                Some(store) => store.page_image(self.live.id(), &src),
                None => alcyo_meetings::decode_data_url(&src),
            };
            let picture = read.map_err(|e| format!("{e:#}")).and_then(|i| page_render_image(&i.bytes)).map(|(picture, _)| picture);
            if let Err(error) = &picture {
                eprintln!("clip picture: {error}");
            }
            self.ink.borrow_mut().clip_images.insert(src, picture.ok());
        }
    }

    /// Apply a change made by hand, as a mark is: at once, undoable and in the replay.
    fn edit_board(&mut self, ops: &[Op], cx: &mut Context<Self>) {
        if !self.editable() {
            return;
        }
        let graph = self.session().edit(ops);
        self.board_edited(graph, cx);
    }

    /// The session's board, changed by hand: shown, and kept in the meeting as one change, which one undo takes back.
    fn board_edited(&mut self, mut graph: Graph, cx: &mut Context<Self>) {
        if graph.has_loose_anchors() {
            let before = self.ink.borrow().targets.clone();
            graph = self.session().settle_anchors(&before);
        }
        self.next_batch += 1;
        let mut ink = self.ink.borrow_mut();
        ink.update(&graph, self.next_batch);
        let memory = ink.board.snapshot();
        drop(ink);
        self.live.change_board(graph, memory);
        cx.notify();
    }

    fn start_label(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(label) = self.live.graph.nodes.iter().find(|n| n.id == id).map(|n| n.label.clone()) else { return };
        self.formula_under = None;
        self.note_under = None;
        self.label_input.update(cx, |state, cx| {
            state.set_placeholder("", window, cx);
            state.set_value(label, window, cx);
            state.focus(window, cx);
            state.select_all(window, cx);
        });
        self.ink.borrow_mut().editing = true;
        cx.notify();
    }

    /// Write a formula to go under a topic, an item or a box, in the field a label is rewritten in, empty, with an
    /// example of what it reads (crate formula: \times, \boxed, \revise). Nothing is added until it is put there.
    fn start_formula(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if !self.editable() || !self.live.graph.nodes.iter().any(|n| n.id == id && takes_formula(n)) {
            return;
        }
        self.formula_under = Some((self.live.id().to_string(), self.live.page(), id.to_string()));
        self.note_under = None;
        self.label_input.update(cx, |state, cx| {
            state.set_value("", window, cx);
            state.set_placeholder(t("formula-example"), window, cx);
            state.focus(window, cx);
        });
        self.ink.borrow_mut().editing = true;
        cx.notify();
    }

    /// Write a note to go under `target`, the first of what is circled, in the field a formula is written
    /// in, empty, its placeholder naming where it goes, by `target` and its bar. Nothing is added until it is put
    /// there; the circle card is put away meanwhile.
    pub(super) fn start_note(&mut self, target: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(label) = self.live.graph.nodes.iter().find(|n| n.id == target).map(|n| n.label.clone()).filter(|_| self.editable()) else { return };
        self.formula_under = None;
        self.drop_note_notice();
        self.note_under = Some((self.live.id().to_string(), self.live.page(), target.to_string()));
        self.label_input.update(cx, |state, cx| {
            state.set_value("", window, cx);
            state.set_placeholder(ta!("ipad-note-for", label = label), window, cx);
            state.focus(window, cx);
        });
        let mut ink = self.ink.borrow_mut();
        ink.selected = Some(target.to_string());
        ink.editing = true;
        drop(ink);
        cx.notify();
    }

    /// That a note typed is on the board already, once its draft is done with: only that, never another notice.
    fn drop_note_notice(&mut self) {
        if self.notice.as_deref() == Some(t(NOTE_TAKEN)) {
            self.notice = None;
        }
    }

    /// The words or formula being written, when the board they were for went (another meeting or board opened, which
    /// closes the edit) and the field still has the keys: nothing typed stays, the input method's composition
    /// included, and the keys go back to the board. An edit still open, or the keys elsewhere, are left alone.
    fn drop_stale_label(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !stale_label(self.ink.borrow().editing, gpui_kit::Focusable::focus_handle(self.label_input.read(cx), cx).is_focused(window)) {
            return;
        }
        use gpui_kit::EntityInputHandler as _;
        self.formula_under = None;
        self.note_under = None;
        self.drop_note_notice();
        self.label_input.update(cx, |state, cx| {
            state.unmark_text(window, cx);
            state.set_value("", window, cx);
        });
        window.focus(&self.focus, cx);
    }

    /// Put the new label on the board, or leave the old one when `keep` is false or nothing changed.
    fn finish_label(&mut self, keep: bool, window: &mut Window, cx: &mut Context<Self>) {
        let formula = self.formula_under.take();
        let note = self.note_under.take();
        let id = {
            let mut ink = self.ink.borrow_mut();
            if !std::mem::take(&mut ink.editing) {
                return;
            }
            ink.selected.clone()
        };
        let label = self.label_input.read(cx).value().trim().to_string();
        // A formula goes under what it was asked for, as one change, only if that is still there, in this meeting
        // and on this board; the field is left empty, so nothing typed is kept.
        // A note, likewise, as one change held to the circle, its words as typed and never read as a command. Put
        // there, the circle goes, as after the card's other buttons; left, it stays for the next. Words already on the
        // board change nothing: that is said, and the draft stays open as it was, the keys where they were, to be
        // said another way.
        if let Some(under) = note {
            // What is circled now: the circle may have gone, or changed, while the note was written.
            let pointed = self.ink.borrow().pointed.clone();
            match note_to_add(&under, self.live.id(), self.live.page(), &self.live.graph, &pointed, &label).filter(|_| keep) {
                Some(Err(why)) => {
                    self.note_under = Some(under);
                    self.ink.borrow_mut().editing = true;
                    self.notice = Some(t(why).to_string());
                    cx.notify();
                    return;
                }
                done => {
                    self.ink.borrow_mut().selected = None;
                    self.drop_note_notice();
                    if let Some(Ok(op)) = done {
                        self.ipad_circle_done(&[op], cx);
                    }
                }
            }
            self.label_input.update(cx, |state, cx| state.set_value("", window, cx));
            window.focus(&self.focus, cx);
            cx.notify();
            return;
        }
        if let Some(under) = formula {
            if let Some(op) = formula_to_add(&under, self.live.id(), self.live.page(), &self.live.graph, &label).filter(|_| keep) {
                self.edit_board(&[op], cx);
                // Put there: its bar would come back over the formula just written, under what it was for.
                self.ink.borrow_mut().selected = None;
            }
            self.label_input.update(cx, |state, cx| state.set_value("", window, cx));
            window.focus(&self.focus, cx);
            cx.notify();
            return;
        }
        if let Some(id) = id.filter(|_| keep && !label.is_empty()) {
            self.edit_board(&[Op::Spelled(Ref::Id(id), label)], cx);
        }
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn remove(&mut self, id: &str, cx: &mut Context<Self>) {
        self.ink.borrow_mut().selected = None;
        self.edit_board(&[Op::D(Ref::Id(id.to_string()))], cx);
    }

    fn step(&mut self, forward: bool, cx: &mut Context<Self>) {
        if !self.editable() {
            return;
        }
        let snap = if forward { self.live.redo() } else { self.live.undo() };
        if let Some(snap) = snap {
            self.session().set_graph(snap.graph.clone());
            self.next_batch += 1;
            let mut ink = self.ink.borrow_mut();
            // A stroke or a rub undone or done again is a hand on the board in view, as it was when made: the view
            // stays where it is, zoomed as it was, and the board is not packed anew. Anything else steps as before.
            let by_hand = snap.lines.is_empty() && snap.pages.is_empty() && ink.graph.as_ref().is_some_and(|shown| board_difference(shown, &snap.graph) == Difference::HandInk);
            ink.by_hand |= by_hand;
            ink.board.restore(&snap.memory);
            ink.update(&snap.graph, self.next_batch);
            drop(ink);
            // An edit of the transcript came back or went with its board: the model hears the lines as they are.
            if !snap.lines.is_empty() {
                self.edit_undone(snap.edit);
            }
        }
        cx.notify();
    }

    /// The Tidy button, in up to two passes that undo as one step. By rule first, at once and for every board: empty
    /// topics go and the same point drawn again is folded into the first (`alcyo_board::tidy`), and the board is laid
    /// out again. Then the model, while the app waits: a remote one rewrites the board as its consolidation does, a
    /// local one only arranges the notes already on it. A local model is not asked while it is needed for lines
    /// heard live or imported: the rule pass is all a tidy does then.
    fn tidy(&mut self, cx: &mut Context<Self>) {
        if self.tidying.is_some() {
            return;
        }
        self.tidied_by_rule = None;
        let (cleaned, done) = alcyo_board::tidy::clean(&self.live.graph);
        alcyo_diag::event("board.tidy", serde_json::json!({ "empty_topics": done.empty_topics.len(), "merged": done.merged.len() }));
        if done.changed() {
            self.session().edited_board(cleaned.clone());
        }
        self.next_batch += 1;
        let mut ink = self.ink.borrow_mut();
        if done.changed() {
            ink.update(&cleaned, self.next_batch);
        }
        ink.tidy();
        let memory = ink.board.snapshot();
        drop(ink);
        let before = self.live.undo_mark();
        // Laid out again where everything already was: nothing moved either.
        let moved = memory != self.live.memory;
        self.live.change_board(cleaned, memory);
        // A rule pass that changed nothing made no step: the model's pass then makes its own, rather than joining
        // whatever was done before.
        let mark = Some(self.live.undo_mark()).filter(|mark| *mark != before).unwrap_or(u64::MAX);
        let rules = mark != u64::MAX || moved;
        let local = matches!(engine_of(&backend_from(&self.form.saved, false, &self.binaries, &self.models)), Engine::Local(_));
        let busy = self.pipeline.listening() || self.open_import().is_some();
        let model = if self.needs_model {
            // No model to ask: the rules are the whole tidy.
            Some(TidyModel::NoModel)
        } else if !alcyo_agent::consolidate::applies_to(&self.live.graph) {
            // A board that is no outline (a page, a flow chart): the rules are the whole tidy.
            Some(TidyModel::NotOutline)
        } else if local && busy {
            Some(TidyModel::HeldForListening)
        } else {
            let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
            if self.session().tidy(cancel.clone()) {
                self.tidying = Some(Tidying { meeting: self.session().meeting(), cancel, mark, done: 0, total: 0, rules_idle: !rules, local });
                None
            } else {
                Some(TidyModel::Unavailable)
            }
        };
        if let Some(model) = model {
            match tidy_did_nothing(rules, model) {
                // Nothing changed, and no step made: said so, neutrally, where "Tidied by rule" is said.
                Some(why) => self.say_tidy(TidySaid::NothingMore(why)),
                None if model == TidyModel::HeldForListening => self.say_tidy(TidySaid::ByRule),
                None => {}
            }
        }
        cx.notify();
    }

    /// Say the tidy's result in the status, its details put away.
    fn say_tidy(&mut self, said: TidySaid) {
        alcyo_diag::event("board.tidy_said", serde_json::json!({ "said": format!("{said:?}") }));
        self.tidy_said = said;
        self.tidied_by_rule = Some(false);
    }

    /// Give up the Tidy button's model pass: the rule-based pass stays.
    fn cancel_tidy(&mut self, cx: &mut Context<Self>) {
        if let Some(tidying) = self.tidying.take() {
            tidying.cancel.store(true, std::sync::atomic::Ordering::SeqCst);
            alcyo_diag::event("board.tidy_cancelled", serde_json::json!({ "done": tidying.done, "total": tidying.total }));
        }
        cx.notify();
    }

    /// What the status says while the model tidies: "Tidying the board", with how far it is when it goes in parts.
    fn tidying_text(&self) -> Option<String> {
        let tidying = self.tidying.as_ref()?;
        Some(if tidying.total > 1 { crate::ta!("tidying-the-board-parts", done = tidying.done + 1, total = tidying.total) } else { t("tidying-the-board").to_string() })
    }

    /// The model's tidy came back: its board goes on as part of the same undo step as the rules' pass.
    fn tidied(&mut self, graph: Result<Option<Graph>, String>, cx: &mut Context<Self>) {
        let Some(tidying) = self.tidying.take() else { return };
        // The model's board as it was: no change, and no undo step for it.
        let graph = match graph {
            Ok(Some(graph)) if graph == self.live.graph => Ok(None),
            other => other,
        };
        let model = match &graph {
            Ok(Some(_)) => TidyModel::Changed,
            Ok(None) => TidyModel::NoChange { local: tidying.local },
            Err(message) if alcyo_agent::unavailable(message) => TidyModel::Unavailable,
            Err(_) => TidyModel::Changed,
        };
        if let Some(why) = tidy_did_nothing(!tidying.rules_idle, model) {
            self.say_tidy(TidySaid::NothingMore(why));
            return;
        }
        match graph {
            Ok(Some(graph)) => {
                self.exit_replay(cx);
                self.next_batch += 1;
                let mut ink = self.ink.borrow_mut();
                ink.update(&graph, self.next_batch);
                ink.tidy();
                let memory = ink.board.snapshot();
                drop(ink);
                self.live.amend_board(tidying.mark, graph, memory);
            }
            Ok(None) => {}
            Err(message) => {
                eprintln!("tidying with the model failed: {message}");
                self.notice = Some(if alcyo_agent::unavailable(&message) { t("tidy-model-unavailable").to_string() } else { crate::ta!("tidy-model-failed", error = message) });
            }
        }
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let pressed = Keys::of(&event.keystroke);
        // A shortcut waiting in Settings for its keys takes the next ones pressed; Escape alone leaves it as it was.
        if let Some(action) = self.recording_keys {
            if pressed.modifier_only() {
                return;
            }
            if pressed.key == "escape" && !pressed.command && !pressed.shift && !pressed.alt {
                self.recording_keys = None;
                self.keys_note = None;
            } else {
                match self.keys.set(action, pressed) {
                    Ok(()) => {
                        self.recording_keys = None;
                        self.keys_note = None;
                        self.save_shortcuts();
                    }
                    Err(why) => self.keys_note = Some(why),
                }
            }
            cx.stop_propagation();
            cx.notify();
            return;
        }
        if self.shortcuts_shown && event.keystroke.key == "escape" {
            self.shortcuts_shown = false;
            cx.notify();
            return;
        }
        // The pen rail's popover, or its eyedropper, goes first.
        if event.keystroke.key == "escape" && (self.ipad.rail.pop.is_some() || self.ipad.rail.eyedropper) {
            self.ipad.rail.pop = None;
            self.ipad.rail.eyedropper = false;
            self.ipad.rail.loupe = None;
            cx.notify();
            return;
        }
        if event.keystroke.key == "escape" && self.ink.borrow().editing {
            self.finish_label(false, window, cx);
            return;
        }
        // A card over the iPad's board (the circle's request, naming one topic, renaming a speaker) has the keys: Escape
        // closes it, as its Cancel does, the circle kept; the board's own keys (Undo, Delete, Space to listen, Escape
        // clearing the circle) are not reached under it, whether its field has the keys or not. The field's own keys,
        // the input method's and Return, are the field's.
        if let Some(card) = self.ipad_card_up() {
            let keys = &event.keystroke.modifiers;
            if event.keystroke.key == "escape" && !(keys.control || keys.platform || keys.alt || keys.shift) {
                self.escape_ipad_card(card, window, cx);
                cx.stop_propagation();
            }
            return;
        }
        // Editing the transcript on the desktop: Escape closes its topmost part, and goes no further.
        if event.keystroke.key == "escape" && !crate::platform::ipad_layout() && self.escape_edit(window, cx) {
            cx.stop_propagation();
            return;
        }
        let keys = &event.keystroke;
        // Escape in a text field, such as a setting or the line being typed, leaves it: a page or a dialog
        // closes, and the board has the keys again.
        let plain = !(keys.modifiers.control || keys.modifiers.platform || keys.modifiers.alt || keys.modifiers.shift);
        if keys.key == "escape" && plain && !self.focus.is_focused(window) {
            if !self.panel.beside_board() {
                self.panel = Panel::Transcript;
            }
            window.focus(&self.focus, cx);
            cx.notify();
            return;
        }
        // Text fields keep their own undo.
        if !self.focus.is_focused(window) {
            return;
        }
        // Ctrl+End (⌘↓ on a Mac): the transcript back to its newest line, as its offer does.
        if ((keys.key == "end" && keys.modifiers.control) || (keys.key == "down" && keys.modifiers.platform)) && self.transcript_shown() && transcript_offers_latest(self.transcript_follow, true, self.edit.editing.is_some(), self.replay.is_some()) {
            self.transcript_to_latest(cx);
            cx.stop_propagation();
            return;
        }
        // A replay keeps its own keys, which cannot be changed: Escape, Space and the arrows.
        if let Some(at) = self.replay.as_ref().map(|r| r.player.at) {
            // With no step to go to, the arrows move through the sound instead.
            let heard_at = self.replay.as_ref().filter(|r| r.player.total == 0).and_then(|r| r.sound.as_ref()).map(|s| s.player.at());
            match keys.key.as_str() {
                "escape" => self.exit_replay(cx),
                "space" if plain => self.toggle_replay(cx),
                "left" if plain && heard_at.is_some() => self.seek_sound((heard_at.unwrap_or(0.0) - 5.0).max(0.0), cx),
                "right" if plain && heard_at.is_some() => self.seek_sound(heard_at.unwrap_or(0.0) + 5.0, cx),
                "left" if plain => self.seek_replay(at.saturating_sub(1), cx),
                "right" if plain => self.seek_replay(at + 1, cx),
                _ => match self.keys.action(&pressed) {
                    Some(Action::Replay) => self.exit_replay(cx),
                    Some(Action::Shortcuts) => {
                        self.shortcuts_shown = !self.shortcuts_shown;
                        cx.notify();
                    }
                    _ => {}
                },
            }
            return;
        }
        if let Some(action) = self.keys.action(&pressed) {
            self.run_action(action, window, cx);
            return;
        }
        if !plain {
            return;
        }
        match keys.key.as_str() {
            // Closes the nearest thing first: adding to what is circled (its card back), the selection, then a page or a
            // dialog.
            "escape" if self.ink.borrow().adding => {
                self.ink.borrow_mut().adding = false;
                cx.notify();
            }
            "escape" if self.ink.borrow().circling => {
                self.ink.borrow_mut().clear_circles();
                cx.notify();
            }
            "escape" if self.ink.borrow().marking => {
                self.ink.borrow_mut().stop_marking();
                cx.notify();
            }
            "escape" if self.ink.borrow().cropping => {
                self.ink.borrow_mut().stop_cropping();
                cx.notify();
            }
            "escape" => {
                let deselected = self.ink.borrow_mut().selected.take().is_some();
                if !deselected && !self.panel.beside_board() {
                    self.panel = Panel::Transcript;
                }
                cx.notify();
            }
            _ => {}
        }
    }

    /// What a shortcut does.
    fn run_action(&mut self, action: Action, window: &mut Window, cx: &mut Context<Self>) {
        match action {
            Action::Listen if self.editable() => {
                self.press_listen();
                cx.notify();
            }
            Action::TypeLine if self.editable() => self.focus_input(window, cx),
            Action::Undo => self.step(false, cx),
            Action::Redo => self.step(true, cx),
            Action::Tidy if self.editable() => self.tidy(cx),
            Action::ZoomIn => self.zoom_by(ZOOM_STEP, cx),
            Action::ZoomOut => self.zoom_by(1.0 / ZOOM_STEP, cx),
            Action::Fit => self.fit_board(cx),
            Action::Map => self.toggle_map(cx),
            Action::Replay => self.start_replay(window, cx),
            Action::NewMeeting if self.store.is_some() => self.ask_who(cx),
            Action::NewBoard => self.new_board(cx),
            Action::Search => self.search_meetings(window, cx),
            Action::Sidebar => self.toggle_sidebar(window, cx),
            Action::Settings => self.toggle_panel(Panel::Settings, cx),
            Action::Shortcuts => {
                self.shortcuts_shown = !self.shortcuts_shown;
                cx.notify();
            }
            Action::Float if !cfg!(target_os = "ios") => self.toggle_float(cx),
            _ => {}
        }
    }

    /// Every shortcut, grouped, over the dimmed window; a click outside or Esc closes it.
    fn shortcuts_window(&self, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let mut veil: Hsla = rgb(pal().strong).into();
        veil.a = 0.18;
        let cap = |text: String| div().flex().flex_none().items_center().h(px(22.)).px(px(7.)).border_1().border_color(rgb(pal().line)).rounded(px(2.)).bg(rgb(pal().paper)).font_family(theme::MONO).text_meta().child(text);
        let line = |name: String, keys: Option<String>| {
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap_4()
                .h(px(32.))
                .text_ui()
                .child(div().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().child(name))
                .child(match keys {
                    Some(keys) => cap(keys).into_any_element(),
                    None => div().text_small().text_color(rgb(pal().faint)).child(t("none")).into_any_element(),
                })
        };
        let group = |g: Group| {
            div()
                .flex()
                .flex_col()
                .child(div().pb_1().font_family(theme::MONO).text_meta().text_color(rgb(pal().faint)).child(g.name()))
                .children(ACTIONS.iter().filter(|a| a.2 == g).map(|a| line(a.0.name().to_string(), self.keys.label(a.0))))
        };
        div()
            .id("shortcuts-veil")
            .occlude()
            .absolute()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(veil)
            .on_click(cx.listener(|this, _, _, cx| {
                this.shortcuts_shown = false;
                cx.notify();
            }))
            .child(
                div()
                    .id("shortcuts-window")
                    .occlude()
                    .w(px(720.))
                    .max_h(gpui_kit::relative(0.85))
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .p_6()
                    .bg(rgb(pal().raised))
                    .border_1()
                    .border_color(rgb(pal().raised_line))
                    .rounded(px(3.))
                    .shadow(theme::shadow(theme::Lift::Sheet))
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(div().text_heading().child(t("keyboard-shortcuts")))
                            .child(div().flex().items_center().gap_2().text_small().text_color(rgb(pal().muted)).child(cap("Esc".into())).child(t("to-close"))),
                    )
                    .child(
                        div()
                            .flex()
                            .gap_8()
                            .child(div().flex_1().min_w_0().flex().flex_col().gap_4().child(group(Group::Meeting)).child(group(Group::App)))
                            .child(div().flex_1().min_w_0().child(group(Group::Board))),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(div().pb_1().font_family(theme::MONO).text_meta().text_color(rgb(pal().faint)).child(t("always-the-same")))
                            .children(FIXED.iter().map(|(k, id)| line(t(id).to_string(), Keys::parse(k).map(|k| k.label())))),
                    )
                    .child(
                        div().pt_1().child(button("shortcuts-change", t("change-shortcuts-in-settings")).on_click(cx.listener(|this, _, _, cx| {
                            this.shortcuts_shown = false;
                            this.settings_tab = SettingsTab::Shortcuts;
                            this.panel = Panel::Settings;
                            cx.notify();
                        }))),
                    ),
            )
            .into_any_element()
    }

    /// Choose how model downloads and remote models reach the internet.
    fn choose_proxy(&mut self, choice: &str, cx: &mut Context<Self>) {
        self.form.saved.proxy = choice.to_string();
        self.proxy_changed(cx);
        cx.notify();
    }

    /// Put the proxy setting to use and keep it. An address that cannot be used is kept as typed, with why,
    /// and the system's proxy is used meanwhile.
    fn apply_proxy(&mut self) {
        use alcyo_models::net::{self, Proxy};
        let saved = &self.form.saved;
        let (choice, address) = (saved.proxy.clone(), saved.proxy_url.clone());
        self.form.proxy_note = None;
        let address = match net::with_login(&address, &saved.proxy_user, &saved.proxy_password) {
            Ok(address) => address,
            Err(_) => {
                self.form.proxy_note = Some(t("a-username-cannot-contain-a").to_string());
                address
            }
        };
        let proxy = match Proxy::from_setting(&choice, &address) {
            Proxy::Custom(a) => match Proxy::check(&a) {
                Ok(()) => Proxy::Custom(a),
                Err(why) => {
                    self.form.proxy_note = Some(if why == "no scheme" {
                        t("the-address-must-start-with").to_string()
                    } else {
                        crate::ta!("this-address-cannot-be-used", error = format!("{why}"))
                    });
                    Proxy::System
                }
            },
            other => other,
        };
        net::set(proxy);
        if let Err(e) = self.form.saved.save() {
            self.form.note = Some(format!("{e:#}"));
        }
    }

    /// Keep the shortcuts as they are now.
    fn save_shortcuts(&mut self) {
        self.form.saved.shortcuts = self.keys.custom().to_vec();
        if let Err(e) = self.form.saved.save() {
            self.form.note = Some(format!("{e:#}"));
        }
    }

    /// Zoom around the middle of the board.
    fn zoom_by(&mut self, factor: f32, cx: &mut Context<Self>) {
        let mut ink = self.ink.borrow_mut();
        let middle = ink.canvas.center();
        ink.zoom_at(middle, factor);
        cx.notify();
    }

    fn fit_board(&mut self, cx: &mut Context<Self>) {
        self.ink.borrow_mut().show_whole();
        cx.notify();
    }

    /// Whether the sidebar is out. A narrow window keeps it away until it is asked for.
    fn sidebar_shown(&self, window: &Window) -> bool {
        // On the iPad the list floats over the board, and is put away again once used.
        if crate::platform::ipad_layout() {
            return self.ipad_sidebar_shown();
        }
        if f32::from(window.viewport_size().width) >= SIDEBAR_FROM { !self.form.saved.sidebar_hidden } else { self.sidebar_narrow }
    }

    /// Put the sidebar away or bring it back. In a window with room for it, the choice is remembered.
    fn toggle_sidebar(&mut self, window: &Window, cx: &mut Context<Self>) {
        if crate::platform::ipad_layout() {
            self.ipad_toggle_sidebar();
        } else if f32::from(window.viewport_size().width) >= SIDEBAR_FROM {
            self.form.saved.sidebar_hidden = !self.form.saved.sidebar_hidden;
            if let Err(e) = self.form.saved.save() {
                self.form.note = Some(format!("{e:#}"));
            }
        } else {
            self.sidebar_narrow = !self.sidebar_narrow;
        }
        cx.notify();
    }

    /// The map is being dragged by its grip: put it where the pointer has taken it, kept on the board. It
    /// keeps to whichever edges it is nearer, so it stays in its corner when the window changes size.
    fn move_map(&mut self, event: &DragMoveEvent<MapGrab>, cx: &mut Context<Self>) {
        let (grab, board) = (self.map_grab, event.bounds);
        let (w, h) = (f32::from(board.size.width), f32::from(board.size.height));
        let x = f32::from(event.event.position.x - board.origin.x - grab.x).clamp(MAP_EDGE, (w - MAP_PANEL_W - MAP_EDGE).max(MAP_EDGE));
        let y = f32::from(event.event.position.y - board.origin.y - grab.y).clamp(MAP_EDGE, (h - MAP_PANEL_H - MAP_EDGE).max(MAP_EDGE));
        let (right, bottom) = (x + MAP_PANEL_W / 2.0 > w / 2.0, y + MAP_PANEL_H / 2.0 > h / 2.0);
        self.form.saved.minimap_at = Some((right, bottom, if right { w - x - MAP_PANEL_W } else { x }, if bottom { h - y - MAP_PANEL_H } else { y }));
        self.map_moved = true;
        cx.notify();
    }

    /// Bring the map of the board out or close it, and remember which.
    /// Fold a group of meetings in the sidebar away, or open it again; the choice is kept across launches.
    /// Note what the pointer is over, for the fills that fade in under it.
    fn hover(&mut self, id: gpui_kit::ElementId, over: bool, cx: &mut Context<Self>) {
        if over {
            self.hovered = Some(id);
        } else if self.hovered.as_ref() == Some(&id) {
            self.hovered = None;
        } else {
            return;
        }
        cx.notify();
    }

    fn toggle_group(&mut self, group: &str, cx: &mut Context<Self>) {
        let folded = &mut self.form.saved.folded_groups;
        match folded.iter().position(|g| g == group) {
            Some(at) => {
                folded.remove(at);
            }
            None => folded.push(group.to_string()),
        }
        if let Err(e) = self.form.saved.save() {
            self.form.note = Some(format!("{e:#}"));
        }
        cx.notify();
    }

    fn toggle_map(&mut self, cx: &mut Context<Self>) {
        self.form.saved.minimap_hidden = !self.form.saved.minimap_hidden;
        if let Err(e) = self.form.saved.save() {
            self.form.note = Some(format!("{e:#}"));
        }
        self.ink.borrow_mut().set_map(!self.form.saved.minimap_hidden);
        cx.notify();
    }

    /// Whether the side panel is out: the transcript when it is open, the summary and the speakers whenever chosen.
    fn side_shown(&self) -> bool {
        self.transcript_open || matches!(self.panel, Panel::Summary | Panel::Speakers)
    }

    fn toggle_side(&mut self, cx: &mut Context<Self>) {
        if self.side_shown() {
            self.transcript_open = false;
            if self.panel.beside_board() {
                self.panel = Panel::Transcript;
            }
            if !crate::platform::ipad_layout() {
                self.transcript_put_away();
            }
        } else {
            self.transcript_open = true;
        }
        cx.notify();
    }

    /// The meetings page, with its search box ready to type in.
    fn search_meetings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.panel != Panel::Library {
            self.toggle_panel(Panel::Library, cx);
        }
        self.library_query.update(cx, |state, cx| state.focus(window, cx));
        cx.notify();
    }

    /// Bring out the transcript and its input, ready to type a line.
    fn focus_input(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.panel = Panel::Transcript;
        self.transcript_open = true;
        self.input.update(cx, |state, cx| state.focus(window, cx));
        cx.notify();
    }

    /// Take a meeting off the list; it can be brought back until the list is opened again.
    fn delete_meeting(&mut self, id: &str, cx: &mut Context<Self>) {
        self.confirm_delete = None;
        let Some(store) = &self.store else { return };
        match store.delete(id) {
            Ok(()) => {
                let title = self.library.iter().find(|m| m.id == id).map(|m| m.title.clone()).unwrap_or_default();
                self.library.retain(|m| m.id != id);
                if self.pinned.iter().any(|p| p == id) {
                    let _ = store.set_pinned(id, false);
                    self.pinned.retain(|p| p != id);
                }
                self.deleted_meeting = Some((id.to_string(), title));
            }
            Err(e) => self.notice = Some(crate::ta!("could-not-delete-the-meeting", error = format!("{e:#}"))),
        }
        cx.notify();
    }

    fn restore_meeting(&mut self, cx: &mut Context<Self>) {
        let (Some(store), Some((id, _))) = (&self.store, self.deleted_meeting.take()) else { return };
        match store.restore(&id).and_then(|()| store.list()) {
            Ok(list) => self.library = list,
            Err(e) => self.notice = Some(crate::ta!("could-not-bring-the-meeting", error = format!("{e:#}"))),
        }
        cx.notify();
    }

    fn pin_meeting(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(store) = &self.store else { return };
        let pinned = !self.pinned.iter().any(|p| p == id);
        match store.set_pinned(id, pinned) {
            Ok(()) => self.pinned = store.pinned(),
            Err(e) => self.notice = Some(format!("{e:#}")),
        }
        cx.notify();
    }

    fn toggle_panel(&mut self, panel: Panel, cx: &mut Context<Self>) {
        self.panel = match (self.panel == panel, panel) {
            // Settings on the iPad is a sheet: put away, it leaves what it was opened over.
            (true, Panel::Settings) if crate::platform::ipad_layout() => self.sheet.after_closing(),
            (true, _) => Panel::Transcript,
            (false, _) => panel,
        };
        self.confirm_delete = None;
        self.recording_keys = None;
        self.keys_note = None;
        if self.panel == Panel::Settings {
            self.inputs = alcyo_audio::microphones();
            self.outputs = alcyo_audio::computer_sounds();
        }
        if self.panel == Panel::Diagnostics {
            self.diag_opened(cx);
        }
        if self.panel == Panel::Library {
            if let Some(store) = &self.store {
                match store.list() {
                    Ok(list) => {
                        self.library = list;
                        self.pinned = store.pinned();
                        self.deleted_meeting = None;
                    }
                    Err(e) => self.notice = Some(crate::ta!("could-not-list-meetings", error = format!("{e:#}"))),
                }
            }
        }
        cx.notify();
    }

    fn form_settings(&self, cx: &App) -> Settings {
        let value = |input: &Entity<InputState>| input.read(cx).value().trim().to_string();
        let key = value(&self.form.key);
        Settings {
            base_url: value(&self.form.base_url),
            model: value(&self.form.model),
            api: self.form.api.clone(),
            // An empty field keeps the saved key, which is never shown again.
            api_key: if key.is_empty() { self.form.saved.api_key.clone() } else { key },
            enabled: self.form.remote || !crate::platform::local_models(),
            diarize: self.form.saved.diarize,
            recognise_people: self.form.saved.recognise_people,
            turn_pages: self.form.saved.turn_pages,
            glossary: self.form.saved.glossary.clone(),
            templates: self.form.saved.templates.clone(),
            system_speech: self.form.saved.system_speech,
            speech_language: self.form.saved.speech_language.clone(),
            interface_language: self.form.saved.interface_language.clone(),
            appearance: self.form.saved.appearance.clone(),
            listen: self.form.saved.listen.clone(),
            input: self.form.saved.input.clone(),
            computer: self.form.saved.computer.clone(),
            meeting_search: self.form.saved.meeting_search,
            messy: self.form.saved.messy,
            shouji: self.form.saved.shouji,
            board_mono: self.form.saved.board_mono,
            sidebar_hidden: self.form.saved.sidebar_hidden,
            minimap_hidden: self.form.saved.minimap_hidden,
            minimap_at: self.form.saved.minimap_at,
            folded_groups: self.form.saved.folded_groups.clone(),
            shortcuts: self.keys.custom().to_vec(),
            proxy: self.form.saved.proxy.clone(),
            proxy_url: self.form.saved.proxy_url.clone(),
            proxy_user: self.form.saved.proxy_user.clone(),
            proxy_password: self.form.saved.proxy_password.clone(),
            keep_audio: self.form.saved.keep_audio,
            reduce_motion: self.form.saved.reduce_motion,
            replay_muted: self.form.saved.replay_muted,
            ..self.form.saved.clone()
        }
    }

    /// Listen another way, or through another device, from now on, switching over at once if listening.
    fn choose_listening(&mut self, change: impl FnOnce(&mut Settings), cx: &mut Context<Self>) {
        change(&mut self.form.saved);
        if let Err(e) = self.form.saved.save() {
            self.form.note = Some(format!("{e:#}"));
        }
        if self.pipeline.listening() {
            self.toggle_mic();
            self.toggle_mic();
        }
        cx.notify();
    }

    fn choose_appearance(&mut self, appearance: &str, cx: &mut Context<Self>) {
        self.form.saved.appearance = appearance.to_string();
        if let Err(e) = self.form.saved.save() {
            self.form.note = Some(format!("{e:#}"));
        }
        // Read before choosing: choosing light or dark settles it at once.
        let was_dark = theme::is_dark();
        theme::choose(appearance);
        self.restyle(was_dark, cx);
    }

    /// Put the light or dark palette into effect now. Board ink is baked in the palette it was drawn in,
    /// so a change of light or dark repaints it.
    fn restyle(&mut self, was_dark: bool, cx: &mut Context<Self>) {
        theme::apply(cx);
        if theme::is_dark() != was_dark {
            self.ink.borrow_mut().recolor();
        }
        cx.refresh_windows();
    }

    /// Write in a neater or messier hand from now on. What is on the board is written again in it at once,
    /// where it was, and the view stays where it is.
    /// The Settings sample in the board's hand as it is now, written again from the start when the hand changed.
    fn hand_sample(&mut self) -> (Vec<Inked>, f32, f32, Instant) {
        // Written again in a new hand, or in the words of a new language.
        let made = (self.form.saved.messy, self.writing(), crate::i18n::code());
        let fresh = self.hand_sample.as_ref().is_some_and(|((m, writing, code), ..)| (*m - made.0).abs() < 0.001 && *writing == made.1 && *code == made.2);
        if !fresh {
            let (strokes, w, h) = hand_sample(&mut self.ink.borrow_mut().glyphs);
            self.hand_sample = Some((made, strokes, w, h, Instant::now()));
        }
        let (_, strokes, w, h, started) = self.hand_sample.clone().expect("made above");
        (strokes, w, h, started)
    }

    fn choose_messy(&mut self, messy: f32, cx: &mut Context<Self>) {
        let messy = (messy.clamp(0.0, 1.0) * 10.0).round() / 10.0;
        if (self.form.saved.messy - messy).abs() < 0.001 {
            return;
        }
        self.form.saved.messy = messy;
        if let Err(e) = self.form.saved.save() {
            self.form.note = Some(format!("{e:#}"));
        }
        let mut ink = self.ink.borrow_mut();
        ink.glyphs.set_messy(messy);
        // A replay writes each step afresh, in whatever hand is chosen by then.
        if self.replay.is_none() {
            let (view, reading) = (ink.view, ink.reading);
            ink.open(&self.live.graph, &self.live.memory);
            (ink.view, ink.reading) = (view, reading);
        }
        drop(ink);
        cx.notify();
    }

    /// Write Chinese in Shouji's hand (手记) from now on, or in the standard strokes. What is on the board is
    /// written again at once, as with the messiness; the meetings' pictures, the scenes' examples, exports and
    /// sharing take their strokes from `hanzi`, so they follow. No meeting's file changes.
    fn choose_shouji(&mut self, on: bool, cx: &mut Context<Self>) {
        if self.form.saved.shouji != on {
            self.form.saved.shouji = on;
            self.write_again(cx);
        }
    }

    /// The board on white paper in black ink, or in its colours, from now on: written again at once, the
    /// meetings' pictures, exports and sharing with it. What a hand drew, and the meetings' files, stay as they are.
    fn choose_mono(&mut self, on: bool, cx: &mut Context<Self>) {
        if self.form.saved.board_mono != on {
            self.form.saved.board_mono = on;
            self.write_again(cx);
        }
    }

    /// A line to open Shouji's license, and the license under it while it is open: in Settings on the computer
    /// and the iPad, each its own `id`.
    fn shouji_license_view(&self, id: &'static str, cx: &mut Context<Self>) -> gpui_kit::Div {
        let open = self.form.shouji_license;
        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(
                div()
                    .id(id)
                    .min_h(px(44.))
                    .flex()
                    .items_center()
                    .cursor_pointer()
                    .text_size(px(12.5))
                    .text_color(rgb(pal().muted))
                    .hover(|d| d.underline())
                    .child(if open { t("shouji-license-hide") } else { t("shouji-license-show") }.to_string())
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.form.shouji_license = !this.form.shouji_license;
                        cx.notify();
                    })),
            )
            .when(open, |d| d.child(div().text_size(px(11.5)).line_height(gpui_kit::relative(1.4)).text_color(rgb(pal().muted)).child(SHOUJI_LICENSE)))
    }

    /// How the board is written, as Settings has it.
    fn writing(&self) -> Writing {
        Writing { shouji: self.form.saved.shouji, mono: self.form.saved.board_mono }
    }

    /// The choice in Settings saved, and the board written again in it where it is, as with the messiness.
    fn write_again(&mut self, cx: &mut Context<Self>) {
        if let Err(e) = self.form.saved.save() {
            self.form.note = Some(format!("{e:#}"));
        }
        let writing = self.writing();
        theme::set_mono(writing.mono);
        // Everything else drawn from the board takes its strokes from here, so it follows.
        self.hanzi = self.hanzi.clone().with_writing(writing);
        self.welcome_line = None;
        let mut ink = self.ink.borrow_mut();
        ink.glyphs.set_writing(writing);
        ink.recolor();
        if self.replay.is_none() {
            let (view, reading) = (ink.view, ink.reading);
            ink.open(&self.live.graph, &self.live.memory);
            (ink.view, ink.reading) = (view, reading);
        }
        drop(ink);
        cx.notify();
        cx.refresh_windows();
    }

    fn choose_language(&mut self, language: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.form.saved.interface_language = language.to_string();
        crate::i18n::choose(language);
        // A field keeps the hint it was made with, so each is given the new language's.
        for (field, id) in [
            (&self.input, "type-a-line-for-the-board"),
            (&self.form.proxy_user, "username-optional"),
            (&self.form.proxy_password, "password-optional"),
            (&self.import_pages, "all-pages-or-e-g"),
            (&self.title_input, "meeting-name"),
        ] {
            field.update(cx, |field, cx| field.set_placeholder(t(id), window, cx));
        }
        if let Err(e) = self.form.saved.save() {
            self.form.note = Some(format!("{e:#}"));
        }
        cx.notify();
    }

    fn save_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let settings = self.form_settings(cx);
        if settings.enabled && !settings.is_complete() {
            self.form.note = Some(t("fill-in-the-address-model").into());
            cx.notify();
            return;
        }
        match settings.save() {
            Ok(()) => {
                self.form.saved = settings;
                self.form.key.update(cx, |state, cx| state.set_value("", window, cx));
                self.form.note = Some(t("saved").into());
                self.apply_backend();
            }
            Err(e) => {
                let error = format!("{e:#}");
                alcyo_diag::event("settings.save_failed", serde_json::json!({ "error": error }));
                self.form.note = Some(crate::ta!("could-not-save", error = error));
            }
        }
        cx.notify();
    }

    /// Whether the remote model is the one chosen: picked, or the only way, where no board model runs on the device
    /// (an iPad with too little memory), and its card is shown chosen without ever being tapped.
    pub(crate) fn remote_chosen(&self) -> bool {
        self.form.remote || !crate::platform::local_models()
    }

    /// The API key field was typed in: keep the key once typing pauses, so it is not lost if the app is quit (swiped
    /// away on the iPad) before Settings is put away or saved.
    fn key_typed(&mut self, cx: &mut Context<Self>) {
        self.key_generation += 1;
        let generation = self.key_generation;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(600)).await;
            let _ = this.update(cx, |this, cx| {
                if this.key_generation == generation {
                    this.keep_typed_key(cx);
                }
            });
        })
        .detach();
    }

    /// Keep the key in the field now, in the keychain, without waiting for Settings to be put away or saved. On the
    /// iPad, whose Settings have no Save, the remote model's address and model go with it once all three are filled in
    /// and remote is chosen, and it is used at once. When it cannot be kept, that is logged and said under the fields,
    /// and it is tried again at the next pause or when Settings is put away.
    pub(crate) fn keep_typed_key(&mut self, cx: &mut Context<Self>) {
        // Kept now: a pause still pending need not keep it again.
        self.key_generation += 1;
        let key = self.form.key.read(cx).value().trim().to_string();
        if key.is_empty() {
            return;
        }
        let mut next = self.form.saved.clone();
        next.api_key = key;
        let typed = self.form_settings(cx);
        if crate::platform::ipad_layout() && self.remote_chosen() && typed.is_complete() {
            next.base_url = typed.base_url;
            next.model = typed.model;
            next.enabled = true;
        }
        if next == self.form.saved {
            return;
        }
        match next.save() {
            Ok(()) => {
                let in_use = next.enabled && next.is_complete();
                self.form.saved = next;
                self.form.note = None;
                if in_use {
                    self.apply_backend();
                }
            }
            Err(e) => {
                let error = format!("{e:#}");
                alcyo_diag::event("settings.key_not_saved", serde_json::json!({ "error": error }));
                self.form.note = Some(crate::ta!("ipad-key-not-saved", error = error));
            }
        }
        cx.notify();
    }

    /// Read the key again where it could not be read at launch, as when iPadOS started the app before the iPad was
    /// unlocked, and use it once found.
    pub(crate) fn reload_secrets(&mut self, cx: &mut Context<Self>) {
        if !self.form.saved.reload_secrets() {
            return;
        }
        alcyo_diag::event("secrets.reloaded", serde_json::json!({}));
        self.apply_proxy();
        if self.form.saved.enabled && self.form.saved.is_complete() {
            self.apply_backend();
        }
        cx.notify();
    }

    /// Fill in a remote service: its address, model and API, or for a custom one (`None`) an OpenAI-compatible API
    /// and, if the fields were a preset's, empty ones to type into. The list of models goes with the service.
    pub(crate) fn choose_remote_preset(&mut self, preset: Option<&'static alcyo_agent::remote::Preset>, window: &mut Window, cx: &mut Context<Self>) {
        match preset {
            Some(p) => {
                self.form.base_url.update(cx, |s, cx| s.set_value(p.base_url, window, cx));
                self.form.model.update(cx, |s, cx| s.set_value(p.model, window, cx));
                self.form.api = p.api.setting().to_string();
                self.form.key.update(cx, |s, cx| s.focus(window, cx));
            }
            None => {
                self.form.api = alcyo_agent::remote::ApiKind::OpenAi.setting().to_string();
                if alcyo_agent::remote::preset_for(&self.form.base_url.read(cx).value()).is_some() {
                    self.form.base_url.update(cx, |s, cx| s.set_value("", window, cx));
                    self.form.model.update(cx, |s, cx| s.set_value("", window, cx));
                }
                self.form.base_url.update(cx, |s, cx| s.focus(window, cx));
            }
        }
        self.form.models = ModelList::default();
        cx.notify();
    }

    /// What the model list is asked with, as typed: the address, the API it speaks and the key (the saved one while
    /// the field is empty). Only ever compared, never shown or logged.
    fn model_list_request(&self, cx: &App) -> (String, String, alcyo_agent::remote::ApiKind) {
        let typed = self.form_settings(cx);
        let api = alcyo_agent::remote::ApiKind::resolve(&typed.api, &typed.base_url);
        (typed.base_url, typed.api_key, api)
    }

    /// Ask the service for its models once the address and key have stayed as typed for a moment. Called as the
    /// remote fields are drawn, on the desktop and the iPad alike.
    pub(crate) fn watch_models(&mut self, cx: &mut Context<Self>) {
        let (base, key, api) = self.model_list_request(cx);
        let asked = format!("{base}\n{}\n{key}", api.setting());
        if self.form.models.asked == asked || self.form.models.pending.as_ref() == Some(&asked) {
            return;
        }
        self.form.models.pending = Some(asked.clone());
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(MODEL_LIST_PAUSE).await;
            let _ = this.update(cx, |this, cx| {
                if this.form.models.pending.as_ref() == Some(&asked) {
                    this.list_models(asked, base, key, api, cx);
                }
            });
        })
        .detach();
    }

    /// Ask again for the models, when the menu is opened and the last try failed: the network or the key may have come
    /// back. The desktop's menu calls this once as it is built, which is once for each opening.
    pub(crate) fn models_menu_opened(&mut self, cx: &mut Context<Self>) {
        if self.form.models.failed && self.form.models.pending.is_none() {
            self.relist_models(cx);
        }
    }

    /// The iPad's model menu, drawn at every frame: whether it is out now. A failed list is asked again only as it
    /// opens (`ModelList::retry_on_open`).
    pub(crate) fn models_menu_shown(&mut self, open: bool, cx: &mut Context<Self>) {
        if self.form.models.retry_on_open(open) {
            self.relist_models(cx);
        }
    }

    fn relist_models(&mut self, cx: &mut Context<Self>) {
        let (base, key, api) = self.model_list_request(cx);
        let asked = format!("{base}\n{}\n{key}", api.setting());
        self.form.models.pending = Some(asked.clone());
        self.list_models(asked, base, key, api, cx);
    }

    fn list_models(&mut self, asked: String, base: String, key: String, api: alcyo_agent::remote::ApiKind, cx: &mut Context<Self>) {
        // Without a key, only a server on this computer (Ollama, LM Studio) can be asked.
        let askable = !base.trim().is_empty() && (!key.trim().is_empty() || alcyo_models::net::is_local(&base));
        if !askable {
            self.form.models = ModelList { asked, pending: None, models: vec![], failed: !base.trim().is_empty(), menu_open: self.form.models.menu_open };
            cx.notify();
            return;
        }
        let listed = cx.background_executor().spawn(async move { alcyo_agent::remote::offered_models(&base, &key, api) });
        cx.spawn(async move |this, cx| {
            let (models, why) = listed.await;
            let _ = this.update(cx, |this, cx| {
                if this.form.models.pending.as_ref() != Some(&asked) {
                    return;
                }
                if let Some(why) = &why {
                    alcyo_diag::event("model.list_failed", serde_json::json!({ "error": alcyo_diag::clip(why, 300) }));
                }
                this.form.models = ModelList { asked, pending: None, models, failed: why.is_some(), menu_open: this.form.models.menu_open };
                cx.notify();
            });
        })
        .detach();
    }

    /// The line under the model field when its list is empty for want of an answer.
    pub(crate) fn model_list_hint(&self) -> Option<&'static str> {
        (self.form.models.failed && self.form.models.models.is_empty() && self.form.models.pending.is_none()).then(|| t("could-not-list-models"))
    }

    fn test_settings(&mut self, cx: &mut Context<Self>) {
        let settings = self.form_settings(cx);
        if !settings.is_complete() {
            self.form.note = Some(t("fill-in-the-address-model").into());
            cx.notify();
            return;
        }
        let provider = Provider::from_settings(&settings);
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let hello = Utterance { speaker: None, text: "Hello".into(), pointing: vec![] };
            let reply = propose(&provider, &Graph::default(), &[], &hello, Guidance::default(), None);
            let _ = tx.send(reply.map(|r| r.ms).map_err(|e| format!("{e:#}")));
        });
        self.form.probing = Some(rx);
        self.form.note = Some(t("testing").into());
        cx.notify();
    }

    /// Every line the board model could not draw, sent again in the order they were said, each as its own button
    /// sends it.
    fn retry_all_lines(&mut self, cx: &mut Context<Self>) {
        // With no board model every one would fail again at once: the model's settings instead, as for one line.
        if self.needs_model {
            self.open_model_settings(cx);
            return;
        }
        for index in not_drawn_lines(&self.live.lines) {
            self.retry_line(index, cx);
        }
    }

    /// One bar for the lines not drawn, once there are a few of them (`offers_draw_all`): their count, as the status
    /// chip has it, and Draw all again. Shown over the field for typing a line, on the iPad and the desktop alike.
    pub(super) fn draw_all_bar(&self, cx: &mut Context<Self>) -> Option<gpui_kit::AnyElement> {
        if !self.editable() || self.replay.is_some() {
            return None;
        }
        let n = not_drawn_lines(&self.live.lines).len();
        if !offers_draw_all(n) {
            return None;
        }
        let ipad = crate::platform::ipad_layout();
        Some(
            div()
                .id("draw-all-again")
                .flex_none()
                .flex()
                .items_center()
                .justify_between()
                .gap_2()
                .min_h(px(if ipad { 40. } else { 30. }))
                .px(px(if ipad { 14. } else { 10. }))
                .rounded(px(if ipad { 20. } else { 4. }))
                .bg(ipad::alpha(pal().danger, 0.1))
                .text_size(px(if ipad { 13.5 } else { 12.5 }))
                .cursor_pointer()
                .active(|d| d.opacity(0.7))
                .child(div().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().text_color(rgb(pal().danger)).child(ta!("not-drawn-count", n = n)))
                .child(div().flex_none().flex().items_center().gap_1().font_weight(gpui_kit::FontWeight::SEMIBOLD).text_color(rgb(pal().accent)).when(ipad && !self.needs_model, |d| d.child(icon("ipad/redo").size(px(15.)))).child(if self.needs_model { t("choose-a-board-model") } else { t("draw-all-again") }))
                .on_click(cx.listener(|this, _, _, cx| this.retry_all_lines(cx)))
                .into_any_element(),
        )
    }

    fn retry_line(&mut self, index: usize, cx: &mut Context<Self>) {
        // Sent again with no board model, the line would only fail the same way: where one is chosen opens instead,
        // and the line stays marked until it can be drawn.
        if self.needs_model {
            self.open_model_settings(cx);
            return;
        }
        let Some((speaker, text)) = self.live.retry_line(index) else { return };
        let id = self.live.lines.get(index).and_then(|l| l["id"].as_str()).map(str::to_string);
        if let Some(id) = &id {
            self.asked.ask(self.live.id(), id);
        }
        let (meeting, renames) = (self.session().meeting(), self.session().renames_seen());
        let _ = self.pipeline.said.send(Said { id, line: Utterance { speaker, text, pointing: vec![] }, ended: Instant::now(), asr_ms: None, meeting, renames, span: None });
        cx.notify();
    }

    /// A sentence heard for the meeting: a line of the transcript, and what the board model hears next.
    pub(super) fn hear_sentence(&mut self, meeting: u64, sentence: alcyo_audio::Sentence, said: Option<[u64; 2]>, cx: &mut Context<Self>) {
        self.hear_line(meeting, sentence, said, None, cx);
    }

    /// A sentence heard, as a line: at the end, or, once taken for a command over a circle and now added to the
    /// transcript, in the place `held` kept for it (`Live::into_held`), with the stretch it was said over then. It
    /// is added as any line is (who said it, names put right, what was heard, who else spoke), then put there; on
    /// another page than its place's it stays at the end, as before.
    pub(super) fn hear_line(&mut self, meeting: u64, sentence: alcyo_audio::Sentence, said: Option<[u64; 2]>, held: Option<&ipad_card::Held>, cx: &mut Context<Self>) {
        // A line between: the next command is no slice of the last one's sentence.
        self.circle_tail = None;
        let speaker = self.who_spoke(sentence.voiceprint.as_deref(), sentence.seconds, sentence.slot);
        let also = self.also_speaking(&sentence.also, speaker.as_deref());
        let mut sentence = sentence;
        sentence.text = self.as_glossary_writes(&sentence.text);
        alcyo_diag::event("speech.line", serde_json::json!({
            "line": self.live.lines.len(), "utterance": sentence.utterance, "start": sentence.start, "end": sentence.start + sentence.seconds,
            "engine": format!("{:?}", sentence.engine), "asr_ms": sentence.asr_ms as u64, "speaker": speaker, "slot": sentence.slot, "also": also,
            "final": true, "chars": sentence.text.chars().count(),
        }));
        let mut id = self.add_heard_line(speaker.as_deref(), &sentence.text, Some(sentence.asr_ms));
        // The stretch it was said over, for the replay's track and the board's steps (steps.rs).
        if let Some(i) = self.live.line_index(&id) {
            if let Some(at) = self.live.lines[i]["at"].as_u64() {
                let over = held.map_or_else(|| said_over(said.filter(|_| self.live.clock.is_none()), at, sentence.ended.elapsed().as_millis() as u64, sentence.seconds), |h| h.said);
                self.live.lines[i]["said"] = serde_json::json!(over);
            }
        }
        // Names written the saved people's way reach the board as the transcript has them.
        if let Some(written) = self.line_text_now(&id) {
            sentence.text = written;
        }
        self.live.mark_also(&also);
        self.keep_heard_text();
        // Back in its place, it asks nothing of the pages: it was said before what came since.
        let placed = held.filter(|h| h.live == self.live.id()).and_then(|h| Some((h, self.live.into_held(&h.id, h.page)?)));
        match placed {
            Some((h, i)) => {
                id = h.id.clone();
                self.line_arrived_at(i, true);
                // Something was said after it meanwhile: written as said then, heard by the model in its place, and no
                // new turn for the board, which a decision since may have overtaken. Said so as information, never
                // joined to the notice (an earlier failure, a save error, undo's warning), which stays as it is.
                if self.live.written_late(i) {
                    self.sync_history();
                    say_info(&mut self.info, t("lasso-written-late"));
                    cx.notify();
                    return;
                }
            }
            None => {
                self.line_arrived(true);
                if self.follow_pages(&sentence.text, cx) {
                    return;
                }
            }
        }
        let renames = self.session().renames_seen();
        let line = Utterance { speaker, text: sentence.text, pointing: self.take_pointing() };
        let _ = self.pipeline.said.send(Said { id: Some(id), line, ended: sentence.ended, asr_ms: Some(sentence.asr_ms), meeting, renames, span: Some((sentence.start, sentence.start + sentence.seconds)) });
    }

    /// On the desktop, what is circled goes with the next line, spoken or typed, and the circles go away. On the iPad
    /// the circle is its card's alone: a line of the meeting, heard or typed beside the transcript, points at
    /// nothing and leaves the circle, and a request being typed over it, as they were. What is said or typed as the
    /// circle's own command goes by its own way (`lasso_heard`, `send_circle_edit`).
    fn take_pointing(&mut self) -> Vec<String> {
        if !ipad_circle_edit::line_takes_circle(crate::platform::ipad_layout()) {
            return vec![];
        }
        let mut ink = self.ink.borrow_mut();
        let pointed = std::mem::take(&mut ink.pointed);
        ink.clear_circles();
        pointed
    }

    /// A speaker stands out while the pointer is on them, and on a touch screen, with no pointer, while
    /// they are chosen in the speakers panel.
    fn traced_speaker(&self) -> Option<&String> {
        self.speaker_hovered.as_ref().or(self.speaker_chosen.as_ref().filter(|_| self.panel == Panel::Speakers))
    }

    fn hover_speaker(&mut self, name: &str, hovered: bool, cx: &mut Context<Self>) {
        if hovered {
            self.speaker_hovered = Some(name.to_string());
        } else if self.speaker_hovered.as_deref() == Some(name) {
            self.speaker_hovered = None;
        }
        cx.notify();
    }

    /// Go to the line that put this node on the board.
    fn jump_to_source(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(node) = self.live.graph.nodes.iter().find(|n| n.id == id) else { return };
        let Some(who) = by_of_node(node) else { return };
        let mut names = vec![node.label.as_str()];
        names.extend(node.aliases.iter().map(String::as_str));
        let found = said_at(&self.live.lines, who, &names, self.live.page(), first_seen(&self.live.steps, id));
        let Some(line) = found else {
            self.notice = Some(t("the-line-behind-this-isn").into());
            cx.notify();
            return;
        };
        self.panel = Panel::Transcript;
        self.transcript_open = true;
        self.jumped_line = Some((line, Instant::now()));
        cx.notify();
    }

    /// A voice says who it is; see [`people_ui::name_speaker`]. With speakers not told apart, every line is whoever
    /// is speaking now.
    fn who_spoke(&mut self, voiceprint: Option<&[f32]>, seconds: f64, slot: Option<usize>) -> Option<String> {
        if !self.form.saved.diarize {
            return self.speaker.clone();
        }
        let voices_before = self.live.speakers().len();
        let slot_name = slot.and_then(|slot| self.slots.get(&slot)).cloned();
        let recognised = self.live.recognised();
        let named = people_ui::name_speaker(&mut self.live, &self.people.all.people, self.form.saved.recognise_people, &mut self.slots, self.speaker.clone(), voiceprint, seconds, slot);
        if let Some((from, to)) = &named.renamed {
            self.session().rename_speaker(from, to);
        }
        if let Some(person) = named.person.as_ref().filter(|p| !recognised.contains(p)) {
            self.person_recognised(person);
        }
        let cap = self.live.participants().unwrap_or(MOST_SPEAKERS);
        let voices = self.live.speakers().len();
        alcyo_diag::event("speech.speaker", serde_json::json!({
            "how": named.how, "name": named.name, "slot": slot, "slot_name": slot_name, "renamed": named.renamed,
            "seconds": seconds, "voiceprint": voiceprint.is_some(), "voices": voices, "new_voice": voices > voices_before, "cap": cap, "at_cap": voices >= cap,
        }));
        self.speaker = named.name;
        self.speaker.clone()
    }

    /// The names of the slots heard under a line, by the name each last had; an empty name for one never
    /// named. The line's own speaker is not among them, and nobody is when speakers are not told apart.
    fn also_speaking(&self, slots: &[usize], speaker: Option<&str>) -> Vec<String> {
        if !self.form.saved.diarize {
            return vec![];
        }
        let mut names: Vec<String> = vec![];
        for slot in slots {
            let name = self.slots.get(slot).cloned().unwrap_or_default();
            if Some(name.as_str()) != speaker && !names.contains(&name) {
                names.push(name);
            }
        }
        names
    }

    fn choose_speaker(&mut self, name: String, window: &mut Window, cx: &mut Context<Self>) {
        self.speaker_name.update(cx, |state, cx| state.set_value(name.clone(), window, cx));
        self.speaker_chosen = Some(name);
        self.panel = Panel::Speakers;
        cx.notify();
    }

    /// Give one line to someone else, leaving the rest of its speaker's lines alone.
    fn move_line(&mut self, index: usize, to: String, window: &mut Window, cx: &mut Context<Self>) {
        if !self.editable() {
            return;
        }
        self.live.move_line(index, &to);
        self.speaker_hovered = None;
        self.choose_speaker(to, window, cx);
    }

    fn rename_speaker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let to = self.speaker_name.read(cx).value().to_string();
        let Some(from) = self.speaker_chosen.clone() else { return };
        self.rename_speaker_to(&from, &to, window, cx);
    }

    fn speakers_panel(&self, editable: bool, cx: &mut Context<Self>) -> gpui_kit::Stateful<gpui_kit::Div> {
        // On the iPad, one list with a menu on each row (round 6, C).
        if crate::platform::ipad_layout() {
            return self.ipad_speakers_panel(editable, cx);
        }
        let names = self.live.speakers();
        let line_counts = self.live.speaker_line_counts();
        let rows = names.iter().enumerate().map(|(i, name)| {
            let chosen = self.speaker_chosen.as_deref() == Some(name.as_str());
            let lines = line_counts.get(name.as_str()).copied().unwrap_or(0);
            let (picked, hovered) = (name.clone(), name.clone());
            // Recognised by a saved voice, saved a moment ago, or a voice not saved with the way to save it (round 8).
            let recognised = self.recognised_here(name);
            let saved = self.people.all.by_name(name).is_some();
            let sub: Option<gpui_kit::AnyElement> = if self.saved_just_now(name) {
                Some(div().flex().items_center().gap_1().text_size(px(12.)).text_color(rgb(people_ui::good())).child(icon("ipad/check").size(px(12.))).child(t("ppl-saved-just-now")).into_any_element())
            } else if recognised {
                Some(div().flex().items_center().gap_1().text_size(px(12.)).text_color(rgb(people_ui::good())).child(icon("ipad/waveform").size(px(13.))).child(t("ppl-recognised-by-voice")).into_any_element())
            } else if !saved && editable {
                let save = name.clone();
                Some(div().id(("speaker-save", i)).text_size(px(12.)).font_weight(gpui_kit::FontWeight::MEDIUM).text_color(rgb(pal().accent)).cursor_pointer().child(t("ppl-save-as-person")).on_click(cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.ask_save_as(&save, window, cx);
                })).into_any_element())
            } else if !saved {
                Some(div().text_size(px(12.)).text_color(rgb(pal().muted)).child(t("ppl-not-saved")).into_any_element())
            } else {
                None
            };
            people_ui::desk_row(i)
                .id(("speaker-row", i))
                .on_hover(cx.listener(move |this, over: &bool, _, cx| this.hover_speaker(&hovered, *over, cx)))
                .cursor_pointer()
                .when(chosen, |d| d.bg(rgb(pal().selected)))
                .child(speaker_badge(&names, name))
                .child(div().flex_1().min_w_0().flex().flex_col().gap(px(2.)).child(div().text_size(px(13.5)).child(if name.chars().count() == 1 { ta!("speaker-letter", name = name.clone()) } else { name.clone() })).when_some(sub, |d, s| d.child(s)))
                .when(self.speaker.as_deref() == Some(name.as_str()), |d| d.child(div().text_small().text_color(rgb(pal().accent)).child(t("next"))))
                .child(div().font_family(theme::MONO).text_size(px(11.)).text_color(rgb(pal().faint)).child(lines.to_string()))
                .on_click(cx.listener(move |this, _, window, cx| this.choose_speaker(picked.clone(), window, cx)))
                .into_any_element()
        }).collect::<Vec<_>>();
        // Ticked for this meeting but not heard yet (round 8).
        let expected: Vec<gpui_kit::AnyElement> = self
            .expected_not_heard()
            .iter()
            .enumerate()
            .map(|(i, person)| {
                people_ui::desk_row(i)
                    .child(people_ui::avatar(&person.name, 20.).opacity(0.6))
                    .child(div().flex_1().min_w_0().flex().flex_col().gap(px(2.)).child(div().text_size(px(13.5)).child(person.name.clone())).child(div().text_size(px(12.)).text_color(rgb(pal().muted)).child(if person.voice.is_some() { t("ppl-has-voiceprint") } else { t("ppl-no-voiceprint-short") })))
                    .child(div().font_family(theme::MONO).text_size(px(11.)).text_color(rgb(pal().faint)).child("—"))
                    .into_any_element()
            })
            .collect();
        // A line picked in the transcript can go to someone else on its own, when it is still this speaker's.
        let one_line = self.speaker_line.filter(|_| editable).and_then(|i| {
            let line = self.live.lines.get(i)?;
            let from = line["speaker"].as_str().filter(|s| Some(*s) == self.speaker_chosen.as_deref())?.to_string();
            let said = line["text"].as_str().unwrap_or_default();
            let text: String = if said.chars().count() > 40 { said.chars().take(40).chain(['…']).collect() } else { said.to_string() };
            let someone_new = alcyo_board::speakers::next_name(names.iter().map(String::as_str));
            let others: Vec<(String, bool)> = names.iter().filter(|n| **n != from).map(|n| (n.clone(), false)).chain([(someone_new, true)]).collect();
            Some(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .p_2()
                    .rounded_md()
                    .border_1()
                    .border_color(rgb(pal().line))
                    .child(div().text_small().text_color(rgb(pal().muted)).child(t("only-this-line-was-someone")))
                    .child(div().text_ui().child(format!("“{text}”")))
                    .child(div().flex().flex_wrap().gap_1().children(others.into_iter().enumerate().map(|(k, (name, new))| {
                        let to = name.clone();
                        div()
                            .id(("move-line", k))
                            .flex()
                            .items_center()
                            .gap_1()
                            .px_2()
                            .py_1()
                            .rounded_sm()
                            .cursor_pointer()
                            .text_small()
                            .border_1()
                            .border_color(rgb(pal().line))
                            .child(speaker_badge(&names, &name))
                            .child(if new { ta!("someone-new-name", name = name.to_string()) } else { name.clone() })
                            .on_click(cx.listener(move |this, _, window, cx| this.move_line(i, to.clone(), window, cx)))
                    })))
                    .child(div().text_small().text_color(rgb(pal().faint)).child(t("its-voice-moves-too-so"))),
            )
        });
        let editing = self.speaker_chosen.clone().filter(|name| editable && names.contains(name)).map(|from| {
            let to = self.speaker_name.read(cx).value().trim().to_string();
            let merging = to != from && names.contains(&to);
            let (lines, items, boards) = self.live.speaker_impact(&from);
            let affects = ta!("affects-lines-transcript-lines-and", lines = lines, items = items, boards = boards);
            let notice = (to != from && !to.is_empty()).then(|| {
                let id = if merging { "to-already-exists-so-from" } else { "from-becomes-to-including-lines" };
                ta!(id, from = from.to_string(), to = to.to_string())
            });
            let next = from.clone();
            // On the iPad: a rounded field and pill buttons (#341).
            if crate::platform::ipad_layout() {
                let rename = ipad_dialogs::pill("rename-speaker", if merging { t("merge-speakers") } else { t("rename") }, ipad_dialogs::Look::Main, None);
                let rename = if to.is_empty() || to == from { rename.opacity(0.4).into_any_element() } else { rename.on_click(cx.listener(|this, _, window, cx| this.rename_speaker(window, cx))).into_any_element() };
                return div()
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .pt(px(6.))
                    .child(div().px(px(4.)).text_size(px(13.)).text_color(rgb(pal().muted)).child(t("new-name")))
                    .child(div().h(px(44.)).flex().items_center().px(px(14.)).rounded(px(14.)).bg(ipad_dialogs::well()).child(div().flex_1().min_w_0().child(crate::scribble::field(&self.speaker_name, Input::new(&self.speaker_name).appearance(false)))))
                    .child(div().px(px(4.)).text_size(px(12.5)).text_color(rgb(pal().muted)).child(affects))
                    .when_some(notice, |d, text| d.child(div().px(px(4.)).text_size(px(12.5)).text_color(rgb(if merging { pal().warning } else { pal().muted })).child(text)))
                    .child(
                        div().flex().flex_wrap().gap(px(8.)).pt(px(2.)).child(rename).child(ipad_dialogs::pill("use-speaker", t("use-for-next-line"), ipad_dialogs::Look::Plain, None).on_click(cx.listener(move |this, _, _, cx| {
                            this.speaker = Some(next.clone());
                            cx.notify();
                        }))),
                    );
            }
            div()
                .flex()
                .flex_col()
                .gap_2()
                .child(div().text_small().text_color(rgb(pal().muted)).child(t("new-name")))
                .child(crate::scribble::field(&self.speaker_name, Input::new(&self.speaker_name)))
                .child(div().text_small().text_color(rgb(pal().muted)).child(affects))
                .when_some(notice, |d, text| d.child(div().text_small().text_color(rgb(if merging { pal().warning } else { pal().muted })).child(text)))
                .child(
                    div()
                        .flex()
                        .gap_1()
                        .child(
                            button("rename-speaker", if merging { t("merge-speakers") } else { t("rename") })
                                .disabled(to.is_empty() || to == from)
                                .on_click(cx.listener(|this, _, window, cx| this.rename_speaker(window, cx))),
                        )
                        .child(button("use-speaker", t("use-for-next-line")).on_click(cx.listener(move |this, _, _, cx| {
                            this.speaker = Some(next.clone());
                            cx.notify();
                        }))),
                )
        });
        div()
            .id("speakers-panel")
            .flex_1()
            .overflow_y_scroll()
            .p_3()
            .flex()
            .flex_col()
            .gap_2()
            .when(names.is_empty(), |d| d.child(div().text_ui().text_color(rgb(pal().faint)).child(t("nobody-has-spoken-yet"))))
            .when(!rows.is_empty(), |d| d.child(div().flex().flex_col().child(people_ui::desk_caption(t("ppl-in-this-meeting"), None)).child(people_ui::desk_card(rows))))
            .when(!expected.is_empty(), |d| d.child(div().pt(px(6.)).flex().flex_col().child(people_ui::desk_caption(t("ppl-expected"), None)).child(people_ui::desk_card(expected))))
            .when_some(self.ticked_line(), |d, line| d.child(div().px(px(2.)).text_size(px(12.)).line_height(gpui_kit::relative(1.5)).text_color(rgb(pal().faint)).child(line)))
            .when_some(one_line, |d, one_line| d.child(one_line))
            .when_some(editing, |d, editing| d.child(editing))
    }

    /// The Enter at the end of the line being typed, clicked: as pressing it (`submit`, which sends nothing empty
    /// and nothing where the meeting cannot be written to), except while a word is still being composed (IME), whose
    /// Enter finishes the word and does not send it. The field keeps the keyboard, to type the next line.
    fn submit_clicked(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        use gpui_kit::EntityInputHandler as _;
        let composing = self.input.update(cx, |state, cx| state.marked_text_range(window, cx).is_some());
        if !composing {
            self.submit(window, cx);
        }
        self.input.update(cx, |state, cx| state.focus(window, cx));
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.input.read(cx).value().trim().to_string();
        if text.is_empty() || !self.editable() {
            return;
        }
        self.input.update(cx, |state, cx| state.set_value("", window, cx));
        let speaker = self.speaker.clone();
        let id = self.live.add_line(speaker.as_deref(), &text, None);
        self.line_arrived(false);
        if self.follow_pages(&text, cx) {
            cx.notify();
            return;
        }
        self.asked.ask(self.live.id(), &id);
        let meeting = self.session().meeting();
        let renames = self.session().renames_seen();
        let pointing = self.take_pointing();
        let _ = self.pipeline.said.send(Said { id: Some(id), line: Utterance { speaker, text, pointing }, ended: Instant::now(), asr_ms: None, meeting, renames, span: None });
        cx.notify();
    }

    /// On closing: save, and if that fails keep the window open once so the user can see why.
    fn closing(&mut self, cx: &mut Context<Self>) -> bool {
        // A key typed in Settings, its pause not yet over, is kept before the app goes.
        self.keep_typed_key(cx);
        // Listening stops before the meeting is saved, and its last sentences, still being heard, come to it first:
        // the window stays, and the app quits by itself once they have (tail_wait.rs). So too after a save that
        // failed was said: listening may have gone on since.
        if self.pipeline.listening() {
            self.toggle_mic();
        }
        if self.tail_holds(Some(tail_wait::Next::Quit)) {
            cx.notify();
            return false;
        }
        self.count_listening();
        match closing_saved(self.flush(), self.close_refused) {
            Closing::Go => true,
            Closing::Stay(error) => {
                self.close_refused = true;
                self.notice = Some(crate::ta!("not-saved-so-the-window", error = format!("{error}")));
                cx.notify();
                false
            }
        }
    }
}


/// A summary as it reads on screen. To-dos can be ticked when `tick` is given, with a target big
/// enough for a finger.
/// A point's owner, when it ends in "(owner: …)" or "（负责人：…）": the point without it, and who, unless
/// the owner given is nobody, when it is just left off.
fn owner_of(text: &str) -> (String, Option<String>) {
    let trimmed = text.trim_end();
    let Some(close) = trimmed.chars().last().filter(|c| *c == ')' || *c == '）') else { return (text.to_string(), None) };
    let body = &trimmed[..trimmed.len() - close.len_utf8()];
    let Some(open) = body.rfind(['(', '（']) else { return (text.to_string(), None) };
    let inner = body[open..].trim_start_matches(['(', '（']).trim();
    let Some(name) = ["负责人", "負責人", "owner", "Owner"].iter().find_map(|k| inner.strip_prefix(k)).map(|r| r.trim_start_matches([':', '：', ' ']).trim()) else {
        return (text.to_string(), None);
    };
    let nobody = name.is_empty() || ["无", "無", "未定", "待定", "未知"].contains(&name) || ["none", "n/a", "tbd", "unknown"].contains(&name.to_lowercase().as_str());
    (body[..open].trim_end().to_string(), (!nobody).then(|| name.to_string()))
}

fn summary_blocks(blocks: &[Block], group: &'static str, tick: Option<&Context<Workbench>>) -> Vec<gpui_kit::AnyElement> {
    // A section with to-dos says how many are done beside its name.
    let progress = |from: usize| {
        let (done, total) = blocks[from + 1..]
            .iter()
            .take_while(|b| !matches!(b, Block::Heading(_)))
            .filter_map(|b| if let Block::Todo { done, .. } = b { Some(*done) } else { None })
            .fold((0, 0), |(done, total), ticked| (done + usize::from(ticked), total + 1));
        (total > 0).then(|| format!("{done}/{total}"))
    };
    blocks
        .iter()
        .enumerate()
        .map(|(i, block)| match block {
            Block::Heading(text) => div()
                .flex()
                .items_baseline()
                .justify_between()
                // Sections are told apart by space and weight; a rule under each made the panel a form.
                .when(i > 0, |d| d.mt_5())
                .mb_1()
                .child(div().text_ui().font_weight(gpui_kit::FontWeight::SEMIBOLD).child(text.clone()))
                .when_some(progress(i), |d, done| d.child(div().font_family(theme::MONO).text_small().text_color(rgb(pal().faint)).child(done)))
                .into_any_element(),
            Block::Paragraph(text) => div().py(px(theme::space::XS)).text_body().line_height(gpui_kit::relative(1.5)).text_color(rgb(pal().muted)).child(text.clone()).into_any_element(),
            Block::Bullet(text) => div()
                .flex()
                .items_start()
                .gap_2()
                .py(px(theme::space::XS))
                .text_body()
                .line_height(gpui_kit::relative(1.5))
                // A small square, as the board's own marks are drawn from blocks.
                .child(div().flex_shrink_0().mt(px(9.)).size(px(4.)).bg(rgb(pal().faint)))
                .map(|d| {
                    // Who is to do it stands apart on the right, rather than in brackets in the sentence.
                    let (text, owner) = owner_of(text);
                    d.child(div().flex_1().min_w_0().child(text)).when_some(owner, |d, owner| d.child(div().flex_none().mt(px(3.)).font_family(theme::MONO).text_meta().text_color(rgb(pal().faint)).child(owner)))
                })
                .into_any_element(),
            Block::Todo { done, text, line } => {
                let (done, line) = (*done, *line);
                let tick_box = div()
                    .flex_shrink_0()
                    .mt(px(3.))
                    .size(px(14.))
                    .border_1()
                    .border_color(rgb(pal().muted))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_meta()
                    .text_color(rgb(pal().on_strong))
                    .when(done, |d| d.bg(rgb(pal().strong)).border_color(rgb(pal().strong)).child("✓"));
                let row = div()
                    .id((group, i))
                    .flex()
                    .items_start()
                    .gap_2()
                    .py(px(theme::space::XS))
                    .text_body()
                    .child(tick_box)
                    .map(|d| {
                        let (text, owner) = owner_of(text);
                        d.child(div().flex_1().min_w_0().when(done, |d| d.text_color(rgb(pal().faint)).line_through()).child(text))
                            .when_some(owner, |d, owner| d.child(div().flex_none().mt(px(3.)).font_family(theme::MONO).text_meta().text_color(rgb(pal().faint)).child(owner)))
                    });
                match tick {
                    Some(cx) => row.cursor_pointer().on_click(cx.listener(move |this, _, _, cx| this.tick_todo(line, cx))).into_any_element(),
                    None => row.into_any_element(),
                }
            }
        })
        .collect()
}

impl Workbench {
    fn replay_bar(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> Option<gpui_kit::Div> {
        let replay = self.replay.as_ref()?;
        let player = replay.player.clone();
        let steps = &replay.steps;
        let sound = replay.sound.as_ref();
        let hearing = replay.hearing;
        let peaks = sound.map(|s| s.peaks.clone());
        // Each line's stretch with its speaker's place among the speakers, for the bars' colours: worked out
        // again only once the meeting has changed (a line renamed, merged or deleted).
        let voices = sound.map(|s| {
            let mut track = s.voices.borrow_mut();
            if track.changes != Some(self.live.changes) {
                let speakers = self.live.speakers();
                let spans = line_sound_spans(&self.live.lines, &s.pieces, |l| !alcyo_meetings::is_gone(l));
                track.voices = self.live.lines
                    .iter()
                    .zip(spans)
                    .filter_map(|(l, span)| {
                        let (from, to) = span?;
                        let who = l["speaker"].as_str().filter(|n| !n.is_empty())?;
                        Some((from, to, speakers.iter().position(|n| n == who)?))
                    })
                    .collect();
                track.changes = Some(self.live.changes);
                track.bars = None;
            }
            s.voices.clone()
        });
        let seconds = sound.map_or(0.0, |s| s.player.seconds());
        let playing = sound.map_or(player.playing, |s| s.player.playing());
        let (now, whole) = match sound {
            Some(s) => (clock(s.player.at() * 1000.0), clock(s.player.seconds() * 1000.0)),
            None => (clock(player.elapsed_ms(steps)), clock(Player::duration_ms(steps))),
        };
        let can_fork = player.at > 0 && self.live.read_only.is_none();
        let done = match sound {
            Some(s) => (s.player.at() / s.player.seconds().max(1e-3)) as f32,
            None if player.total == 0 => 0.0,
            None => player.at as f32 / player.total as f32,
        };
        let area = replay.track.clone();
        // Go to the point under the pointer on the track: a moment of the sound, or a step without it.
        let go_to = |this: &mut Self, x: Pixels, cx: &mut Context<Self>| {
            let Some(replay) = this.replay.as_ref() else { return };
            let b = replay.track.get();
            let k = (f32::from(x - b.origin.x - px(6.)) / f32::from(b.size.width - px(12.)).max(1.0)).clamp(0.0, 1.0);
            match &replay.sound {
                Some(sound) => {
                    let seconds = f64::from(k) * sound.player.seconds();
                    this.seek_sound(seconds, cx);
                }
                None if replay.hearing => {}
                None => {
                    let at = (k * replay.player.total as f32).round() as usize;
                    this.seek_replay(at, cx);
                }
            }
        };
        // A thin line, the part played in ink and the rest faint, and a small round knob at where it is.
        let track = div()
            .id("replay-track")
            .flex_1()
            .min_w_0()
            .h(px(28.))
            .cursor_pointer()
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds: Bounds<Pixels>, (), window: &mut Window, _: &mut App| {
                        area.set(bounds);
                        let middle = bounds.origin.y + bounds.size.height / 2.0;
                        let (left, width) = (bounds.origin.x + px(6.), bounds.size.width - px(12.));
                        let line = |from: f32, to: f32, color: u32, alpha: f32| {
                            let mut c: Hsla = rgb(color).into();
                            c.a = alpha;
                            gpui_kit::fill(Bounds::new(point(left + width * from, middle - px(1.5)), size(width * (to - from), px(3.))), c).corner_radii(px(1.5))
                        };
                        if let Some(peaks) = &peaks {
                            // The sound's loudness as thin bars, those heard in ink and the rest faint, with a
                            // line where it is instead of a knob. A bar someone spoke over takes their colour, as
                            // their badge in the transcript has it: solid once heard, a pale tint of it ahead.
                            let (bar, gap) = (2.0f32, 1.0f32);
                            let count = (f32::from(width) / (bar + gap)).floor().max(1.0) as usize;
                            let tall = f32::from(bounds.size.height) - 6.0;
                            let who = voices.as_ref().map_or_else(|| Rc::new(vec![None; count]), |v| v.borrow_mut().bars(count, seconds));
                            for i in 0..count {
                                let (a, b) = (i * peaks.len() / count, ((i + 1) * peaks.len() / count).max(i * peaks.len() / count + 1));
                                let loud = peaks[a.min(peaks.len() - 1)..b.min(peaks.len())].iter().copied().fold(0.0f32, f32::max);
                                let h = (loud * tall).max(2.0);
                                let x = left + px(i as f32 * (bar + gap));
                                let heard = (i as f32 + 0.5) / count as f32 <= done;
                                let mut c: Hsla = match who[i] {
                                    Some(n) => rgb(speaker_wave(n)).into(),
                                    None => rgb(if heard { pal().text } else { pal().faint }).into(),
                                };
                                c.a = match (who[i], heard) {
                                    (Some(_), true) => 1.0,
                                    (Some(_), false) => if theme::is_dark() { 0.4 } else { 0.3 },
                                    (None, true) => 0.9,
                                    (None, false) => 0.45,
                                };
                                window.paint_quad(gpui_kit::fill(Bounds::new(point(x, middle - px(h / 2.0)), size(px(bar), px(h))), c).corner_radii(px(1.)));
                            }
                            let head = Bounds::new(point(left + width * done - px(1.), bounds.origin.y), size(px(2.), bounds.size.height));
                            window.paint_quad(gpui_kit::fill(head, rgb(pal().text)).corner_radii(px(1.)));
                            return;
                        }
                        // Reading the sound: the line waits, faint.
                        window.paint_quad(line(0.0, 1.0, pal().line, if hearing { 0.5 } else { 1.0 }));
                        window.paint_quad(line(0.0, done, pal().text, 1.0));
                        let knob = Bounds::new(point(left + width * done - px(6.), middle - px(6.)), size(px(12.), px(12.)));
                        window.paint_quad(gpui_kit::fill(knob, rgb(pal().surface)).corner_radii(px(6.)).border_widths(px(2.)).border_color(rgb(pal().text)));
                    },
                )
                .size_full(),
            )
            .on_mouse_down(MouseButton::Left, cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                if let Some(replay) = &mut this.replay {
                    replay.held = true;
                }
                go_to(this, e.position.x, cx);
            }))
            .on_mouse_move(cx.listener(move |this, e: &MouseMoveEvent, _, cx| {
                let held = this.replay.as_ref().is_some_and(|r| r.held);
                if !held {
                    return;
                }
                if e.pressed_button != Some(MouseButton::Left) {
                    if let Some(replay) = &mut this.replay {
                        replay.held = false;
                    }
                    return;
                }
                go_to(this, e.position.x, cx);
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, _| {
                if let Some(replay) = &mut this.replay {
                    replay.held = false;
                }
            }));
        Some(
            div()
                .flex()
                .items_center()
                .gap_2()
                .pl(px(4.))
                .pr(px(4.))
                .w_full()
                .h_full()
                // Play and pause: a round button, the one solid thing on the bar; on the iPad a plain round icon button.
                .map(|d| {
                    if crate::platform::ipad_layout() {
                        let button = ipad_dialogs::round_icon("replay-toggle", if playing { "pause" } else { "play" });
                        return d.child(if hearing { button.opacity(0.4).into_any_element() } else { button.on_click(cx.listener(|this, _, _, cx| this.toggle_replay(cx))).into_any_element() });
                    }
                    d.child(
                        Quiet::new("replay-toggle")
                            .solid()
                            .square(px(30.))
                            .icon(if playing { "pause" } else { "play" }, 12.)
                            .disabled(hearing)
                            .tooltip(if playing { t("pause-space") } else { t("play-space") })
                            .on_click(cx.listener(|this, _, _, cx| this.toggle_replay(cx))),
                    )
                })
                .child(div().w(px(2.)))
                .child(div().font_family(theme::MONO).text_meta().whitespace_nowrap().text_color(rgb(pal().text)).child(now))
                .child(track)
                .child(div().font_family(theme::MONO).text_meta().whitespace_nowrap().text_color(rgb(pal().faint)).child(whole))
                .child(Separator::vertical().h(px(18.)).mx_1())
                // Heard or silent, kept for the next replay; only when the replay has sound.
                .when(sound.is_some() || hearing, |d| d.child(self.mute_button("replay-mute", cx)))
                // How fast: the sound and the board's writing together, kept for the next replay.
                .map(|d| {
                    let speed = self.replay_speed;
                    if crate::platform::ipad_layout() {
                        let rows = alcyo_board::steps::SPEEDS.iter().map(|&each| ipad_dialogs::MenuRow::new(speed_label(each), move |w, _, cx| w.set_replay_speed(each, cx)).checked(each == speed)).collect();
                        let trigger = div().id("replay-speed").h(px(44.)).min_w(px(52.)).px(px(12.)).flex().items_center().justify_center().rounded_full().cursor_pointer().text_size(px(15.)).font_weight(gpui_kit::FontWeight::MEDIUM).hover(|d| d.bg(ipad_dialogs::well())).child(speed_label(speed));
                        return d.child(self.ipad_menu("replay-speed", trigger, rows, true, cx));
                    }
                    d.child(Quiet::new("replay-speed").label(speed_label(speed)).tooltip(t("speed")).on_click(cx.listener(move |this, _, _, cx| {
                        let speeds = alcyo_board::steps::SPEEDS;
                        let next = speeds[(speeds.iter().position(|s| *s == speed).unwrap_or(0) + 1) % speeds.len()];
                        this.set_replay_speed(next, cx);
                    })))
                })
                .when(self.live.read_only.is_none(), |d| {
                    d.child(icon_button("replay-fork", "fork", t("fork-a-board-start-a")).disabled(!can_fork).on_click(cx.listener(|this, _, _, cx| this.fork_replay(cx))))
                })
                .child(icon_button("replay-exit", "x", t("exit-replay-esc")).on_click(cx.listener(|this, _, _, cx| this.exit_replay(cx)))),
        )
    }

    /// The app around the meeting: its name, a new meeting, the way to the others, and Settings.
    fn sidebar(&self, listening: bool, packs_row: Option<gpui_kit::AnyElement>, cx: &mut Context<Self>) -> gpui_kit::Stateful<gpui_kit::Div> {
        // One place to go, raised like a sheet while there, with a figure or a key at its far end. Under the
        // pointer its fill fades in rather than snapping.
        let sheet_nav = self.side_sheet.clone();
        // Import: a recording, or a document or image (round 8).
        let import_item = {
            let trigger = div()
                .id("side-import")
                .flex()
                .flex_none()
                .items_center()
                .gap(px(10.))
                .h(px(SIDE_ROW_H))
                .px(px(10.))
                .rounded(px(2.))
                .cursor_pointer()
                .text_ui()
                .hover(|d| d.bg(rgb(pal().hover)))
                .child(icon("import").size(px(14.)).text_color(rgb(pal().muted)))
                .child(div().flex_1().min_w_0().child(t("import")));
            self.ipad_menu("side-import-menu", trigger, self.import_menu_rows(), false, cx)
        };
        let nav = |id: &'static str, icon_name: &'static str, label: &'static str, on: bool, aside: Option<String>| {
            div()
                .id(id)
                .flex()
                .flex_none()
                .items_center()
                .gap(px(10.))
                .h(px(SIDE_ROW_H))
                .px(px(10.))
                .rounded(px(2.))
                .border_1()
                .border_color(gpui_kit::transparent_black())
                .cursor_pointer()
                .text_ui()
                .active(|d| d.bg(rgb(pal().press)))
                // Raised by the one sheet that glides through the sidebar; the row only notes where it is.
                .when(on, |d| d.relative().font_weight(gpui_kit::FontWeight::MEDIUM).child(measure(&sheet_nav, true)))
                .on_hover(cx.listener(move |this, over: &bool, _, cx| this.hover(gpui_kit::ElementId::Name(id.into()), *over, cx)))
                .child(icon(icon_name).size(px(14.)).text_color(rgb(pal().muted)))
                .child(div().flex_1().min_w_0().child(label))
                .when_some(aside, |d, aside| d.child(div().font_family(theme::MONO).text_meta().text_color(rgb(pal().faint)).child(aside)))
        };
        let fade = |el: gpui_kit::Stateful<gpui_kit::Div>, id: &'static str, on: bool| {
            let hovered = self.hovered == Some(gpui_kit::ElementId::Name(id.into()));
            el.with_spring((id, 1usize), SpringAnimation::new(motion::SNAP).to(hovered && !on), |d, t| if t.0 > 0.001 { d.bg(motion::hover_fill(t.0)) } else { d })
        };
        // A group of meetings opens and folds from its name, with a chevron that shows it can: down while it
        // is open, right when folded, when it also says how many it holds. The meeting that is open stays in
        // sight either way.
        let folded = |group: &str| self.form.saved.folded_groups.iter().any(|g| g == group);
        let group_label = |group: &'static str, text: &'static str, count: usize| {
            let shut = self.form.saved.folded_groups.iter().any(|g| g == group);
            div()
                .id(("side-group", ["pinned", "today", "yesterday", "earlier"].iter().position(|g| *g == group).unwrap_or(0)))
                .flex()
                .flex_none()
                .items_center()
                .gap(px(theme::space::XS))
                .px(px(10.))
                .pt_5()
                .pb(px(6.))
                .cursor_pointer()
                .font_family(theme::MONO)
                .text_label()
                .text_color(rgb(pal().faint))
                .hover(|d| d.text_color(rgb(pal().text)))
                .child(text.to_uppercase())
                .when(shut, |d| d.child(format!("· {count}")))
                .child(icon(if shut { "chevron-right" } else { "chevron-down" }).size(px(7.)))
                .tooltip(move |window, cx| Tooltip::new(if shut { t("show-these-meetings") } else { t("fold-these-meetings-away") }).build(window, cx))
                .on_click(cx.listener(move |this, _, _, cx| this.toggle_group(group, cx)))
                .into_any_element()
        };
        let current = self.live.id().to_string();
        let today = chrono::Local::now().date_naive();
        // How long ago a meeting was last touched: today, yesterday, or before.
        let age = |m: &Info| {
            use chrono::TimeZone;
            chrono::Local.timestamp_millis_opt(m.updated_at as i64).single().map_or(2, |t| (today - t.date_naive()).num_days().clamp(0, 2))
        };
        let pin_rank = |id: &str| self.pinned.iter().position(|p| p == id);
        let readable = || self.library.iter().enumerate().filter(|(_, m)| m.read_error.is_none());
        let mut pinned: Vec<(usize, &Info)> = readable().filter(|(_, m)| pin_rank(&m.id).is_some()).collect();
        pinned.sort_by_key(|(_, m)| pin_rank(&m.id));
        let recent: Vec<(usize, &Info)> = readable().filter(|(_, m)| pin_rank(&m.id).is_none()).take(SIDEBAR_MEETINGS).collect();
        let more = readable().count() - pinned.len() - recent.len();
        // A meeting that has nothing in it yet is not on disk, and still has to be somewhere in the list.
        let unsaved = self.store.is_some() && !self.library.iter().any(|m| m.id == current);
        let mut rows: Vec<gpui_kit::AnyElement> = vec![];
        // Whether the meeting on the board has a row in the list at all; an old one may not.
        let rows_lit = unsaved || pinned.iter().chain(recent.iter()).any(|(_, m)| m.id == current);
        // The meeting on the board is raised like a sheet, unless a page such as Meetings or Settings covers the
        // board, when the page's own row is the one lit. While it is heard it keeps a pulsing red dot.
        let page_open = matches!(self.panel, Panel::Library | Panel::Settings | Panel::Import);
        let sheet = self.side_sheet.clone();
        let row = |index: usize, id: String, title: String, when: Option<f64>| {
            let open = id == current;
            let lit = open && !page_open;
            let key = gpui_kit::ElementId::NamedInteger("side-meeting".into(), index as u64);
            let hovered = self.hovered.as_ref() == Some(&key);
            let live = open && listening;
            // A recording being imported: a ring for how far it is heard, and the share (round 8).
            let importing = self.import_progress(&id).map(|(share, failed)| (share, failed));
            div()
                .id(key.clone())
                .flex()
                .flex_none()
                .items_center()
                .gap_2()
                .h(px(SIDE_ROW_H))
                .px(px(10.))
                .rounded(px(2.))
                .border_1()
                .border_color(gpui_kit::transparent_black())
                .cursor_pointer()
                .text_ui()
                .active(|d| d.bg(rgb(pal().press)))
                // The selected row is raised by the sheet behind the list, which glides from row to row; the row
                // only notes where it was laid out.
                .map(|d| if lit { d.relative().font_weight(gpui_kit::FontWeight::MEDIUM).child(measure(&sheet, true)) } else { d.text_color(rgb(if open { pal().text } else { pal().muted })) })
                .on_hover(cx.listener({
                    let key = key.clone();
                    move |this, over: &bool, _, cx| this.hover(key.clone(), *over, cx)
                }))
                .when(live, |d| {
                    d.child(
                        div().size(px(6.)).flex_none().flex().items_center().justify_center().child(
                            div().size_full().rounded_full().bg(rgb(pal().recording)).with_animation("side-live", motion::pulse(), |d, t| d.opacity(t)),
                        )
                        .with_animation("side-live-in", motion::ease(motion::BASE), |d, t| d.size(px(6. * t))),
                    )
                })
                .when_some(importing, |d, (share, _)| d.child(import_ui::spin_ring(share, 15., 2.5, false)))
                .child(div().flex_1().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().child(shown_title(&title)))
                .map(|d| match (live, when) {
                    (true, _) => d.child(div().flex_none().font_family(theme::MONO).text_meta().text_color(rgb(pal().danger)).child(t("live"))),
                    _ if importing.is_some() => d.child(div().flex_none().font_family(theme::MONO).text_meta().text_color(rgb(if importing.is_some_and(|(_, failed)| failed) { people_ui::orange() } else { pal().faint })).child(match importing {
                        Some((_, true)) => "!".to_string(),
                        Some((share, false)) => format!("{}%", (share * 100.0) as u32),
                        None => String::new(),
                    })),
                    (false, Some(ms)) => d.child(div().flex_none().font_family(theme::MONO).text_meta().text_color(rgb(pal().faint)).child(short_time(ms, today))),
                    _ => d,
                })
                .on_click(cx.listener(move |this, _, _, cx| this.open_meeting(&id, cx)))
                .with_spring(("side-meeting-hover", index), SpringAnimation::new(motion::SNAP).to(hovered && !lit), |d, t| if t.0 > 0.001 { d.bg(motion::hover_fill(t.0)) } else { d })
                .into_any_element()
        };
        if !pinned.is_empty() {
            rows.push(group_label("pinned", t("pinned"), pinned.len()));
            for (i, m) in pinned.iter().filter(|(_, m)| !folded("pinned") || m.id == current) {
                rows.push(row(*i, m.id.clone(), if m.id == current { self.live.title().to_string() } else { m.title.clone() }, Some(m.updated_at)));
            }
        }
        let names = [("today", t("today")), ("yesterday", t("yesterday")), ("earlier", t("earlier"))];
        for (days, (key, name)) in names.into_iter().enumerate() {
            let group: Vec<&(usize, &Info)> = recent.iter().filter(|(_, m)| age(m) == days as i64).collect();
            let first = days == 0 && unsaved;
            if group.is_empty() && !first {
                continue;
            }
            rows.push(group_label(key, name, group.len() + usize::from(first)));
            if first {
                rows.push(row(usize::MAX, current.clone(), self.live.title().to_string(), None));
            }
            for (i, m) in group.into_iter().filter(|(_, m)| !folded(key) || m.id == current) {
                rows.push(row(*i, m.id.clone(), if m.id == current { self.live.title().to_string() } else { m.title.clone() }, Some(m.updated_at)));
            }
        }
        let building = self.search.as_ref().and_then(|s| s.building.map(|total| (s.indexing.unwrap_or((0, total)), s.held)));
        // The sheet shows once the selected row has been laid out somewhere in the list.
        // One sheet raises whatever is selected, a page's row or the meeting on the board, and glides between
        // them. A meeting scrolled out of the list's view takes it out of sight rather than over the edge.
        let in_list = !page_open && rows_lit;
        let lit_shown = page_open || in_list;
        let (top, row) = self.side_sheet.get();
        let visible = |row: f32| !in_list || self.side_list.get().is_some_and(|(from, to)| row >= from - 0.5 && row + SIDE_ROW_H <= to + 0.5);
        let selected_at = match (top, row) {
            (Some(top), Some(row)) if lit_shown && visible(row) => Some(row - top),
            _ => None,
        };
        if !lit_shown {
            self.side_sheet.set((top, None));
        }
        let list_edges = self.side_list.clone();
        div()
            .id("sidebar")
            .relative()
            .child(measure(&self.side_sheet, false))
            .when_some(selected_at, |d, top| {
                d.child(
                    div()
                        .absolute()
                        .left(px(8.))
                        .right(px(8.))
                        .h(px(SIDE_ROW_H))
                        .rounded(px(2.))
                        .border_1()
                        .border_color(rgb(pal().raised_line))
                        .bg(rgb(pal().raised))
                        .with_spring("side-sheet", SpringAnimation::new(motion::GLIDE).to(top), |d, y| d.top(px(y))),
                )
            })
            .w(px(SIDEBAR_W))
            .flex_none()
            .h_full()
            .flex()
            .flex_col()
            .bg(rgb(pal().chrome))
            .border_r_1()
            .border_color(rgb(pal().line))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .px_2()
                    .pt_3()
                    .flex_none()
                    // A row like the others, in a heavier weight: it is done about once a meeting, so it does
                    // not need the one solid fill, which belongs to listening.
                    .child(match self.store {
                        Some(_) => fade(
                            nav("side-new", "plus", t("new-meeting"), false, self.keys.label(Action::NewMeeting))
                                .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                .tooltip({
                                    let tip = self.keys.tip(Action::NewMeeting, t("new-meeting"));
                                    move |window, cx| Tooltip::new(tip.clone()).build(window, cx)
                                })
                                .on_click(cx.listener(|this, _, _, cx| this.ask_who(cx))),
                            "side-new",
                            false,
                        )
                        .into_any_element(),
                        // A sample has nowhere to keep a meeting, so the row says why instead of doing nothing.
                        None => nav("side-new", "plus", t("new-meeting"), false, None)
                            .cursor_default()
                            .text_color(rgb(pal().faint))
                            .tooltip(|window, cx| Tooltip::new(t("a-sample-is-not-saved")).build(window, cx))
                            .into_any_element(),
                    })
                    .child(fade(nav("side-search", "search", t("search"), false, self.keys.label(Action::Search)).on_click(cx.listener(|this, _, window, cx| this.search_meetings(window, cx))), "side-search", false))
                    .child(fade(nav("side-all", "folder-open", t("all-meetings"), self.panel == Panel::Library, (!self.library.is_empty()).then(|| self.library.len().to_string())).on_click(cx.listener(|this, _, _, cx| this.toggle_panel(Panel::Library, cx))), "side-all", self.panel == Panel::Library))
                    .child(import_item)
                    .child(div().mt_2().mx(px(10.)).h(px(1.)).bg(rgb(pal().line))),
            )
            .child(
                div().flex_1().min_h_0().relative().flex().flex_col().child(
                    gpui_kit::canvas(
                        move |bounds, window, _| {
                            let edges = Some((f32::from(bounds.origin.y), f32::from(bounds.origin.y + bounds.size.height)));
                            if list_edges.get() != edges {
                                list_edges.set(edges);
                                window.refresh();
                            }
                        },
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .size_full(),
                ).child(
                div()
                    .id("sidebar-meetings")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px_2()
                    .pb_3()
                    .flex()
                    .flex_col()
                    .gap(px(theme::space::HAIR))
                    .when(self.store.is_none(), |d| d.child(div().px_2().pt_4().text_small().text_color(rgb(pal().muted)).child(t("this-is-a-sample-it"))))
                    .children(rows)
                    .when(more > 0, |d| {
                        d.child(
                            div()
                                .id("side-more")
                                .mt_1()
                                .px(px(10.))
                                .h(px(SIDE_ROW_H))
                                .flex()
                                .flex_none()
                                .items_center()
                                .cursor_pointer()
                                .text_small()
                                .text_color(rgb(pal().faint))
                                .hover(|d| d.text_color(rgb(pal().text)))
                                .child(ta!("more-in-all-meetings-count", n = more))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    if this.panel != Panel::Library {
                                        this.toggle_panel(Panel::Library, cx);
                                    }
                                })),
                        )
                    }),
                ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .px_2()
                    .py_2()
                    .flex_none()
                    .border_t_1()
                    .border_color(rgb(pal().line))
                    // Building every meeting's search index takes a while, and it is said here, out of the board's way.
                    .when_some(building, |d, ((done, total), held)| {
                        // How far along it is, as a hairline filling under the words.
                        let share = if total == 0 { 0. } else { (done as f32 / total as f32).clamp(0., 1.) };
                        d.child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(theme::space::S))
                                .px_2()
                                .pt(px(4.))
                                .pb(px(8.))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_2()
                                        .text_small()
                                        .text_color(rgb(pal().muted))
                                        .child(div().flex_1().min_w_0().overflow_hidden().whitespace_nowrap().child(if held { t("search-index-paused") } else { t("indexing-for-search") }))
                                        .child(div().font_family(theme::MONO).text_meta().text_color(rgb(pal().faint)).child(format!("{done} / {total}"))),
                                )
                                .child(div().h(px(2.)).w_full().bg(rgb(pal().line)).child(div().h_full().w(gpui_kit::relative(share)).bg(rgb(if held { pal().faint } else { pal().text })))),
                        )
                    })
                    // The voice packs downloading, said where the search index is.
                    .children(packs_row)
                    .child(fade(nav("side-settings", "settings", t("settings"), self.panel == Panel::Settings, Some(format!("v{}", alcyo_update::VERSION))).on_click(cx.listener(|this, _, _, cx| this.toggle_panel(Panel::Settings, cx))), "side-settings", self.panel == Panel::Settings)),
            )
    }

    fn import_panel(&self, cx: &mut Context<Self>) -> gpui_kit::Stateful<gpui_kit::Div> {
        if crate::platform::ipad_layout() {
            return self.ipad_import_body(cx);
        }
        let hint = |text: &'static str| div().text_small().text_color(rgb(pal().muted)).child(text);
        let panel = div().id("import-panel").flex_1().overflow_y_scroll().flex().flex_col().gap_2();
        let can_add_here = self.live.read_only.is_none();
        match &self.import {
            ImportState::NeedsVision { add_on, path } => {
                let (fetch, retry) = (add_on.clone(), path.clone());
                let downloading = self.download.as_ref().filter(|d| d.id == add_on.id);
                let progress = downloading.map(|d| match &d.progress {
                    Some(p) if p.verifying => t("checking-what-was-already-downloaded").to_string(),
                    Some(p) if p.testing => t("finding-the-fastest-source").to_string(),
                    Some(p) => format!("{} / {}", gigabytes(p.done), gigabytes(p.total)),
                    None => t("starting").to_string(),
                });
                let ready = alcyo_models::installed(add_on, &self.models);
                panel
                    .child(div().text_ui().child(t("to-read-the-text-in")))
                    .child(hint(if downloading.is_some() { add_on.label } else { t("one-download-and-then-images") }))
                    .when_some(progress, |d, text| d.child(div().text_small().child(text)))
                    .when(ready, |d| d.child(button("read-image", t("read-the-image")).on_click(cx.listener(move |this, _, _, cx| this.import_image_file(retry.clone(), cx)))))
                    .when(!ready && downloading.is_none() && self.download.is_none(), |d| {
                        d.child(button("get-vision", format!("{} · {}", t("download"), gigabytes(add_on.size))).on_click(cx.listener(move |this, _, _, cx| this.start_download(fetch.clone(), cx))))
                    })
                    .child(button("import-cancel", t("cancel")).on_click(cx.listener(|this, _, _, cx| this.stop_import(cx))))
            }
            ImportState::Reading { progress, .. } => panel
                .child(div().text_ui().child(progress.clone()))
                .child(hint(t("you-can-carry-on-with")))
                .child(button("stop-import", t("stop")).on_click(cx.listener(|this, _, _, cx| this.stop_import(cx)))),
            ImportState::Ready(preview) => panel
                .child(div().text_ui().font_weight(gpui_kit::FontWeight::SEMIBOLD).child(format!("{} · {}", preview.name, ta!("board-count", n = preview.pages.len()))))
                .child(div().text_small().text_color(rgb(pal().muted)).child(preview.ready.clone()))
                .children(preview.details.iter().map(|d| div().text_small().text_color(rgb(pal().warning)).child(d.clone())))
                .when(preview.pages.len() > 1, |d| {
                    d.child(div().mt_1().text_small().text_color(rgb(pal().muted)).child(t("pages-to-import"))).child(crate::scribble::field(&self.import_pages, Input::new(&self.import_pages).small()))
                })
                .child(button("import-new", t("new-meeting")).on_click(cx.listener(|this, _, window, cx| this.place_import(true, window, cx))))
                .when(can_add_here, |d| d.child(button("import-here", t("add-to-this-meeting")).on_click(cx.listener(|this, _, window, cx| this.place_import(false, window, cx)))))
                .child(button("import-cancel", t("cancel")).on_click(cx.listener(|this, _, window, cx| {
                    this.import_pages.update(cx, |state, cx| state.set_value("", window, cx));
                    this.stop_import(cx);
                }))),
            state => panel
                .when_some(if let ImportState::Failed(error) = state { Some(error.clone()) } else { None }, |d, error| d.child(div().text_ui().text_color(rgb(pal().danger)).child(error)))
                .child(hint(t("a-pdf-page-or-an")))
                // Where a file goes: the button, or a drop anywhere in the window.
                .child(
                    div()
                        .mt_2()
                        .py_6()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap_2()
                        .border_1()
                        .border_dashed()
                        .border_color(rgb(pal().faint))
                        .rounded(px(3.))
                        .child(Quiet::new("pick-import").solid().label(t("choose-a-file")).on_click(cx.listener(|this, _, _, cx| this.pick_import_file(cx))))
                        .child(hint(t("or-drop-a-pdf-or"))),
                )
                .child(div().mt_3().text_small().text_color(rgb(pal().muted)).child(t("an-arxiv-paper-by-link")))
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .child(div().flex_1().child(crate::scribble::field(&self.arxiv_input, Input::new(&self.arxiv_input).small())))
                        .child(button("import-arxiv", t("download-and-read")).on_click(cx.listener(|this, _, window, cx| this.import_arxiv(window, cx)))),
                ),
        }
    }

    fn export_panel(&self, cx: &mut Context<Self>) -> gpui_kit::Stateful<gpui_kit::Div> {
        if crate::platform::ipad_layout() {
            return self.ipad_export_body(cx);
        }
        let drawn = !self.live.graph.nodes.is_empty() || self.live.graph.underlay().is_some();
        let content = self.live.has_content();
        let heard = !self.live.audio().is_empty();
        let mut formats = vec![
            (ExportKind::Markdown, "Markdown", t("key-points-a-mermaid-flow"), content),
            (ExportKind::Png, t("png-image"), t("this-board-as-it-looks"), drawn),
            (ExportKind::Svg, t("svg-vector"), t("this-board-stays-sharp-at"), drawn),
            (ExportKind::Gif, "GIF", t("gif-follows-replay"), drawn),
            (
                ExportKind::ReplayPage,
                t("replay-page"),
                if heard { t("one-html-file-for-someone-2") } else { t("one-html-file-for-someone") },
                content,
            ),
            (ExportKind::Pdf, t("whole-meeting-pdf"), t("a-page-per-board-then"), content),
            // The recording alone, board or none; why not, when it cannot be had.
            (ExportKind::Wav, t("recording-wav"), self.wav_blocked().unwrap_or(t("recording-wav-hint")), self.wav_blocked().is_none()),
        ];
        // The whole meeting in real time, with what was said, once there is a recording: as MP4 for chats where the
        // system encodes it (Apple's platforms, Windows), and as WebM for the web everywhere. A Windows without Media
        // Foundation (an N edition) shows the MP4 greyed, saying why.
        if heard {
            // A video shows the boards: with none drawn on, as a meeting only heard and written down, it cannot be made.
            let video = self.live.drawn_on_any_board();
            let at = formats.iter().position(|f| f.0 == ExportKind::Gif).map_or(formats.len(), |i| i + 1);
            formats.insert(at, (ExportKind::LiveVideo, t("video-webm-sound"), t("video-webm-sound-hint"), video));
            if ExportKind::Mp4.available() {
                formats.insert(at, (ExportKind::Mp4, t("video-mp4-sound"), t("video-mp4-sound-hint"), video));
            } else if alcyo_export::mp4_missing() {
                formats.insert(at, (ExportKind::Mp4, t("video-mp4-sound"), t("video-mp4-no-media-foundation"), false));
            }
        }
        let busy = self.exporting;
        let rows = formats.into_iter().enumerate().map(|(i, (kind, name, hint, available))| {
            let enabled = available && busy.is_none();
            // A row of the manual's table, as on the website: the format, what it holds, and its file.
            div()
                .id(("export", i))
                .flex()
                .items_start()
                .justify_between()
                .gap_3()
                .py_2()
                .border_b_1()
                .border_color(rgb(pal().line))
                .when(!enabled, |d| d.opacity(0.4))
                .when(enabled, |d| d.cursor_pointer().hover(|d| d.bg(rgb(pal().selected))).on_click(cx.listener(move |this, _, _, cx| this.start_export(kind, cx))))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(div().text_ui().child(if busy == Some(kind) { format!("{name} · {}", t("exporting")) } else { name.to_string() }))
                        .child(div().text_small().text_color(rgb(pal().muted)).child(hint)),
                )
                .child(div().pt(px(2.)).font_family(theme::MONO).text_small().text_color(rgb(pal().faint)).whitespace_nowrap().child(format!(".{} ↓", kind.extension())))
        });
        let result = self.exported.as_ref().map(|result| match result {
            // The iPad wrote the file aside and handed it to the share sheet: where it was written means nothing
            // there, and no folder can be shown. The sheet can be had again.
            Exported::Saved { path, text_left_out } if crate::platform::ipad_layout() => {
                let shared = path.clone();
                let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .pt_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(div().text_small().font_weight(gpui_kit::FontWeight::MEDIUM).child(t("ipad-export-ready")))
                            .child(div().text_small().text_color(rgb(pal().faint)).overflow_hidden().whitespace_nowrap().text_ellipsis().child(name))
                            .when(*text_left_out, |d| d.child(div().text_small().text_color(rgb(pal().warning)).child(t("no-usable-font-was-found")))),
                    )
                    .child(
                        div()
                            .id("share-export")
                            .flex_none()
                            .h(px(38.))
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .px(px(16.))
                            .rounded_full()
                            .bg(rgb(pal().button))
                            .text_color(rgb(pal().on_button))
                            .text_small()
                            .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                            .cursor_pointer()
                            .active(|d| d.opacity(0.8))
                            .child(icon("ipad/export").size(px(15.)))
                            .child(t("ipad-share-again"))
                            .on_click(move |_, _, _| crate::platform::share_file(&shared)),
                    )
            }
            Exported::Saved { path, text_left_out } => {
                let shown = path.clone();
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(div().text_small().child(ta!("saved-to-path", path = path.display().to_string())))
                    .when(*text_left_out, |d| {
                        d.child(div().text_small().text_color(rgb(pal().warning)).child(t("no-usable-font-was-found")))
                    })
                    .child(button("reveal-export", t("show-in-folder")).on_click(cx.listener(move |_, _, _, cx| cx.reveal_path(&shown))))
            }
            Exported::Failed(error) => div().text_small().text_color(rgb(pal().danger)).child(crate::ta!("could-not-export", error = format!("{error}"))),
        });
        div()
            .id("export-panel")
            .flex_1()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap_2()
            // Sound kept with a command said over a circle marked in it: before any format, as an older version may have
            // left the command in it.
            .when(self.live.sound_may_hold_commands(), |d| {
                d.child(div().id("export-circle-voice").px_3().py_2().rounded(px(4.)).border_1().border_color(rgb(pal().warning)).text_small().font_weight(gpui_kit::FontWeight::MEDIUM).text_color(rgb(pal().warning)).child(t("export-circle-voice-warning")))
            })
            .when(self.live.read_only == Some(ViewOnly::ImportedContent), |d| {
                d.child(div().text_small().text_color(rgb(pal().warning)).child(t("free-edit-content-is-not")))
            })
            .children(rows)
            .when_some(result, |d, result| d.child(result))
            // For testing: what a developer needs to see what happened in this meeting (#360).
            .child(
                div()
                    .id("export-diagnostics")
                    .flex()
                    .items_start()
                    .justify_between()
                    .gap_3()
                    .py_2()
                    .cursor_pointer()
                    .hover(|d| d.bg(rgb(pal().selected)))
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_panel(Panel::Diagnostics, cx)))
                    .child(div().flex_1().min_w_0().child(div().text_ui().child(t("diag-title"))).child(div().text_small().text_color(rgb(pal().muted)).child(t("diag-row-hint"))))
                    .child(div().pt(px(2.)).font_family(theme::MONO).text_small().text_color(rgb(pal().faint)).whitespace_nowrap().child(".zip →")),
            )
    }

    fn summary_panel(&mut self, editable: bool, cx: &mut Context<Self>) -> gpui_kit::Stateful<gpui_kit::Div> {
        // Reading the whole meeting is only worth doing once per change.
        let (id, changes) = (self.live.id().to_string(), self.live.changes);
        if !self.summary.current.as_ref().is_some_and(|(i, c, _)| *i == id && *c == changes) {
            self.summary.current = Some((id, changes, fingerprint_of(&self.live)));
        }
        let current = self.summary.current.as_ref().map_or("", |(_, _, value)| value.as_str());
        let text = self.live.summary();
        // A view-only meeting cannot change, and its board may not have been read in full.
        let stale = editable && !text.is_empty() && self.live.summary_source().is_some_and(|source| source != current);
        let draft_stale = self.summary.draft.as_ref().is_some_and(|(_, source)| source != current);
        let busy = self.summary.job.as_ref().map(|job| match job.step {
            Some((done, total)) if total > 1 && done + 1 < total => ta!("writing-part-of", part = done + 1, parts = total - 1),
            Some((_, total)) if total > 1 => t("putting-it-together").to_string(),
            _ => t("writing").to_string(),
        });
        let can_make = editable && self.summary.draft.is_none() && (self.live.has_content() || !text.is_empty());
        let destination = match self.session().provider() {
            Ok(Provider::Remote { base_url, model, .. }) => {
                let host = alcyo_agent::remote::provider_name(&base_url);
                Some(ta!("uses-cloud-model-sent-to", model = model.to_string(), host = host.to_string()))
            }
            _ => None,
        };
        let has_text = !text.is_empty();
        let editing = self.summary.editing;
        // One line at the top on where the summary stands, with what can be done to it beside.
        let (state, state_color): (Option<String>, u32) = match &busy {
            Some(status) => (Some(status.clone()), pal().recording),
            None if stale => (Some(t("the-meeting-has-moved-on").to_string()), pal().warning),
            None => (self.summary.note.clone(), pal().muted),
        };
        let ipad = crate::platform::ipad_layout();
        // On the iPad (round 6, B): a toolbar along the foot of the card, as Mail has one. Tinted icons for what can
        // be done, and between them one short line on where the summary stands, never more: what it is writing,
        // that the meeting has moved on, a note such as "Copied", or when it was written. Editing turns the bar
        // into Delete, "Editing" and Done, as Notes does. A long note (a failure) is said in the card instead.
        let note_short = self.summary.note.clone().filter(|note| note.chars().count() <= SUMMARY_NOTE_FITS);
        let ipad_note = self.summary.note.clone().filter(|_| ipad && note_short.is_none());
        let written = self.live.summary_written().map(summary_written_label);
        let step = self.summary.job.as_ref().and_then(|job| job.step).filter(|(_, total)| *total > 1).map(|(done, total)| ((done as f32 + 0.5) / total as f32).clamp(0.05, 1.0));
        let ipad_foot = (ipad && (has_text || busy.is_some() || note_short.is_some())).then(|| {
            let p = pal();
            let tinted = |id: &'static str, glyph: &'static str, enabled: bool| {
                div()
                    .id(id)
                    .flex_none()
                    .size(px(40.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .text_color(rgb(p.accent))
                    .when(enabled, |d| d.cursor_pointer().hover(|d| d.bg(ipad_dialogs::well())).active(|d| d.opacity(0.6)))
                    .when(!enabled, |d| d.opacity(0.35))
                    .child(icon(glyph).size(px(21.)))
            };
            let foot = div().flex_none().flex().items_center().gap(px(4.)).px(px(10.)).border_t_1().border_color(rgb(p.line));
            if editing {
                let word = |id: &'static str, text: &'static str, color: u32, bold: bool| {
                    div().id(id).flex_none().h(px(44.)).px(px(8.)).flex().items_center().text_size(px(16.)).text_color(rgb(color)).when(bold, |d| d.font_weight(gpui_kit::FontWeight::SEMIBOLD)).cursor_pointer().active(|d| d.opacity(0.6)).child(text)
                };
                return foot
                    .h(px(56.))
                    .child(word("clear-summary", t("delete"), p.danger, false).on_click(cx.listener(|this, _, window, cx| this.clear_summary(window, cx))))
                    .child(div().flex_1().min_w_0().text_center().text_size(px(13.)).font_weight(gpui_kit::FontWeight::MEDIUM).text_color(rgb(p.text)).whitespace_nowrap().child(t("summary-editing")))
                    .child(word("edit-summary", t("done"), p.accent, true).on_click(cx.listener(|this, _, window, cx| this.edit_summary(window, cx))));
            }
            // Where the summary stands, after the button on the left, left-aligned and up to two lines; never under the
            // icons on the right (TestFlight 0.36.1, item 2). A summary the meeting has moved past says so in a warning
            // pill that is itself the way to write it again.
            let shown = ipad_panels::foot_status(busy.is_some(), note_short.is_some(), stale, written.is_some());
            let regenerate = shown == ipad_panels::FootStatus::Stale && editable && can_make;
            let left: Option<gpui_kit::AnyElement> = match () {
                _ if regenerate => None,
                _ if editable && busy.is_some() => Some(tinted("stop-summary", "ipad/stop", true).on_click(cx.listener(|this, _, _, cx| this.stop_summary(cx))).into_any_element()),
                _ if editable && has_text => {
                    let again = tinted("make-summary", "ipad/rewrite", can_make);
                    Some(if can_make { again.on_click(cx.listener(|this, _, _, cx| this.make_summary(cx))).into_any_element() } else { again.into_any_element() })
                }
                _ => None,
            };
            let (status, color, dot): (Option<String>, u32, bool) = match shown {
                ipad_panels::FootStatus::Busy => (busy.clone(), p.text, true),
                ipad_panels::FootStatus::Note => (note_short.clone(), p.muted, false),
                ipad_panels::FootStatus::Stale => (Some(t("the-meeting-has-moved-on").to_string()), p.warning, false),
                ipad_panels::FootStatus::Written => (written.clone(), p.muted, false),
                ipad_panels::FootStatus::Nothing => (None, p.muted, false),
            };
            let words = |text: String| div().min_w_0().line_clamp(2).text_ellipsis().line_height(gpui_kit::relative(1.25)).child(text);
            let middle = div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .items_start()
                .justify_center()
                .gap(px(5.))
                .when(left.is_some(), |d| d.pl(px(2.)))
                .map(|d| match status {
                    Some(text) if regenerate => d.child(
                        div()
                            .id("summary-regenerate")
                            .max_w_full()
                            .min_w_0()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .pl(px(10.))
                            .pr(px(12.))
                            .py(px(6.))
                            .min_h(px(34.))
                            .rounded(px(17.))
                            .bg(motion::mix(p.paper, p.warning, if theme::is_dark() { 0.22 } else { 0.14 }))
                            .text_size(px(12.5))
                            .font_weight(gpui_kit::FontWeight::MEDIUM)
                            .text_color(rgb(p.warning))
                            .cursor_pointer()
                            .active(|d| d.opacity(0.6))
                            .child(icon("ipad/rewrite").flex_none().size(px(16.)))
                            .child(words(text))
                            .on_click(cx.listener(|this, _, _, cx| this.make_summary(cx))),
                    ),
                    status => d.child(
                        div()
                            .max_w_full()
                            .min_w_0()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .text_size(px(12.5))
                            .font_weight(gpui_kit::FontWeight::MEDIUM)
                            .text_color(rgb(color))
                            .when(dot, |d| d.child(div().flex_none().size(px(6.)).rounded_full().bg(rgb(p.accent)).with_animation("summary-busy", motion::pulse(), |d, t| d.opacity(t))))
                            .when_some(status, |d, status| d.child(words(status))),
                    ),
                })
                .when(busy.is_some(), |d| {
                    d.child(div().w(px(96.)).h(px(3.)).rounded(px(2.)).bg(ipad_dialogs::well()).overflow_hidden().child(match step {
                        Some(share) => div().h_full().rounded(px(2.)).bg(rgb(p.accent)).with_spring("summary-progress", SpringAnimation::new(motion::GLIDE).to(share), |d, v| d.w(gpui_kit::relative(v.clamp(0., 1.)))).into_any_element(),
                        None => div().h_full().w(gpui_kit::relative(0.3)).rounded(px(2.)).bg(rgb(p.accent)).with_animation("summary-drift", gpui_kit::Animation::new(Duration::from_millis(1400)).repeat(), |d, t| d.ml(gpui_kit::relative(-0.3 + 1.3 * t))).into_any_element(),
                    }))
                });
            let mut right: Vec<gpui_kit::AnyElement> = vec![];
            if has_text {
                let rows = vec![
                    ipad_dialogs::MenuRow::new(t("copy-as-plain-text"), move |this, _, cx| this.copy_summary(false, cx)).glyph("ipad/copy"),
                    ipad_dialogs::MenuRow::new(t("copy-the-markdown-source"), move |this, _, cx| this.copy_summary(true, cx)).glyph("ipad/export"),
                ];
                right.push(self.ipad_menu("copy-summary", tinted("copy-summary", "ipad/copy", true), rows, true, cx).into_any_element());
            }
            if editable && has_text {
                right.push(tinted("edit-summary", "ipad/compose", true).on_click(cx.listener(|this, _, window, cx| this.edit_summary(window, cx))).into_any_element());
            }
            foot.min_h(px(56.))
                .py(px(6.))
                .gap(px(6.))
                .when_some(left, |d, left| d.child(left))
                .child(middle)
                .child(div().flex_none().flex().items_center().gap(px(4.)).children(right))
        });
        let bar = div()
            .flex()
            .items_center()
            .justify_between()
            .gap_2()
            .px_3()
            .h(px(40.))
            .flex_none()
            .border_b_1()
            .border_color(rgb(pal().line))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .min_w_0()
                    .text_small()
                    .text_color(rgb(state_color))
                    // What can be done to the summary first, then where it stands.
                    .when(editable && busy.is_some(), |d| d.child(button("stop-summary", t("stop")).on_click(cx.listener(|this, _, _, cx| this.stop_summary(cx)))))
                    .when(editable && busy.is_none() && has_text && !editing, |d| {
                        d.child(
                            Quiet::new("make-summary")
                                .outline()
                                .label(t("write-again"))
                                .disabled(!can_make)
                                .when(can_make, |b| b.on_click(cx.listener(|this, _, _, cx| this.make_summary(cx)))),
                        )
                    })
                    .when_some(state, |d, state| {
                        d.when(busy.is_some() || stale, |d| d.child(div().size(px(6.)).flex_none().rounded_full().bg(rgb(state_color)))).child(div().overflow_hidden().whitespace_nowrap().child(state))
                    }),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .flex_none()
                    .when(has_text && !editing, |d| {
                        // One copy button, which asks how: the two ways were an icon and the letters "MD" side by side.
                        let workbench = cx.entity().downgrade();
                        d.child(Button::new("copy-summary").small().ghost().icon(icon("copy")).tooltip(t("copy-as-plain-text")).dropdown_menu_with_anchor(gpui_kit::Anchor::TopRight, move |menu, _, _| {
                            let (a, b) = (workbench.clone(), workbench.clone());
                            menu.min_w(px(220.))
                                .item(PopupMenuItem::new(t("copy-as-plain-text")).on_click(move |_, _, cx| {
                                    let _ = a.update(cx, |this, cx| this.copy_summary(false, cx));
                                }))
                                .item(PopupMenuItem::new(t("copy-the-markdown-source")).on_click(move |_, _, cx| {
                                    let _ = b.update(cx, |this, cx| this.copy_summary(true, cx));
                                }))
                        }))
                    })
                    .when(editable && has_text && !editing, |d| {
                        d.child(icon_button("edit-summary", "pencil", t("edit")).on_click(cx.listener(|this, _, window, cx| this.edit_summary(window, cx))))
                            .child(icon_button("clear-summary", "trash", t("delete")).on_click(cx.listener(|this, _, window, cx| this.clear_summary(window, cx))))
                    })
                    .when(editing, |d| d.child(Quiet::new("edit-summary").solid().label(t("done")).on_click(cx.listener(|this, _, window, cx| this.edit_summary(window, cx))))),
            );
        let tick = editable.then_some(&*cx);
        let reading = if editing {
            Vec::new()
        } else {
            self.summary.reading.update(text);
            summary_blocks(&self.summary.reading.blocks, "todo", tick)
        };
        self.summary.proposed.update(self.summary.draft.as_ref().map_or("", |(draft, _)| draft.as_str()));
        let proposed = self.summary.draft.as_ref().map(|_| summary_blocks(&self.summary.proposed.blocks, "draft-todo", None));
        let empty = !has_text && !editing && busy.is_none() && self.summary.draft.is_none() && self.summary.cleared.is_none();
        let body = div()
            .id("summary-body")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p_4()
            .flex()
            .flex_col()
            .when(self.summary.cleared.is_some(), |d| {
                if ipad {
                    return d.child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .mb_3()
                            .pl(px(16.))
                            .pr(px(4.))
                            .py(px(4.))
                            .rounded(px(16.))
                            .bg(rgb(pal().selected))
                            .child(div().text_size(px(14.)).child(t("summary-deleted")))
                            .child(ipad_dialogs::pill("undo-clear", t("undo"), ipad_dialogs::Look::Plain, Some("ipad/undo")).on_click(cx.listener(|this, _, _, cx| this.undo_clear(cx)))),
                    );
                }
                d.child(div().flex().items_center().justify_between().gap_2().mb_3().px_3().py_2().bg(rgb(pal().selected)).child(div().text_small().child(t("summary-deleted"))).child(button("undo-clear", t("undo")).on_click(cx.listener(|this, _, _, cx| this.undo_clear(cx)))))
            })
            .when(!ipad && busy.is_some() && has_text, |d| d.child(div().mb_3().text_small().text_color(rgb(pal().muted)).child(t("your-current-text-stays-here"))))
            .when_some(ipad_note, |d, note| d.child(div().mb_3().text_size(px(13.)).line_height(gpui_kit::relative(1.4)).text_color(rgb(pal().danger)).child(note)))
            // Nothing yet: what it will hold, and the one thing to do.
            .when(empty, |d| {
                d.child(
                    div()
                        .pt_10()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap_3()
                        .child(icon("sparkles").size_6().text_color(rgb(pal().faint)))
                        .child(div().text_ui().font_weight(gpui_kit::FontWeight::SEMIBOLD).child(t("no-summary-yet")))
                        .child(div().max_w(px(240.)).text_small().text_center().text_color(rgb(pal().muted)).child(t("a-draft-from-what-was")))
                        .when(editable, |d| {
                            if ipad {
                                let write = ipad_dialogs::pill("make-summary", t("write-summary"), ipad_dialogs::Look::Main, Some("ipad/sparkle"));
                                return d.child(if can_make { write.on_click(cx.listener(|this, _, _, cx| this.make_summary(cx))).into_any_element() } else { write.opacity(0.4).into_any_element() });
                            }
                            d.child(
                                Quiet::new("make-summary")
                                    .solid()
                                    .label(t("write-summary"))
                                    .disabled(!can_make)
                                    .when(can_make, |b| b.on_click(cx.listener(|this, _, _, cx| this.make_summary(cx)))),
                            )
                        })
                        .when_some(destination.clone().filter(|_| editable), |d, text| d.child(div().max_w(px(260.)).text_small().text_center().text_color(rgb(pal().faint)).child(text))),
                )
            })
            .when(editing, |d| d.child(div().flex_1().min_h(px(320.)).border_1().border_color(rgb(pal().line)).p_2().when(ipad, |d| d.rounded(px(14.)).p_3()).text_ui().child(crate::scribble::area(&self.summary.editor, Textarea::new(&self.summary.editor)))))
            .children(reading)
            .when_some(proposed, |d, proposed| {
                d.child(
                    div()
                        .mt_5()
                        .border_1()
                        .border_color(rgb(pal().strong))
                        .when(ipad, |d| d.rounded(px(16.)).overflow_hidden())
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap_2()
                                .px_3()
                                .py_2()
                                .bg(rgb(pal().strong))
                                .text_color(rgb(pal().on_strong))
                                .child(div().text_small().font_weight(gpui_kit::FontWeight::SEMIBOLD).child(t("new-draft")))
                                .when(draft_stale, |d| d.child(div().text_small().opacity(0.7).child(t("the-meeting-has-moved-on-2")))),
                        )
                        .child(div().p_3().flex().flex_col().children(proposed))
                        .child(
                            div()
                                .flex()
                                .gap_2()
                                .px_3()
                                .pb_3()
                                .map(|d| {
                                    let keep = |this: &mut Self, cx: &mut Context<Self>| {
                                        this.summary.draft = None;
                                        cx.notify();
                                    };
                                    if ipad {
                                        d.child(ipad_dialogs::pill("use-draft", t("replace-current"), ipad_dialogs::Look::Main, None).on_click(cx.listener(|this, _, _, cx| this.use_draft(cx))))
                                            .child(ipad_dialogs::pill("keep-current", t("keep-current"), ipad_dialogs::Look::Plain, None).on_click(cx.listener(move |this, _, _, cx| keep(this, cx))))
                                    } else {
                                        d.child(Quiet::new("use-draft").solid().label(t("replace-current")).on_click(cx.listener(|this, _, _, cx| this.use_draft(cx))))
                                            .child(button("keep-current", t("keep-current")).on_click(cx.listener(move |this, _, _, cx| keep(this, cx))))
                                    }
                                }),
                        ),
                )
            });
        div().id("summary-panel").flex_1().min_h_0().flex().flex_col().when(!ipad, |d| d.child(bar)).child(body).when_some(ipad_foot, |d, foot| d.child(foot))
    }
}

/// How long a note may be to stand in the iPad summary's toolbar, whole.
const SUMMARY_NOTE_FITS: usize = 28;

/// "Written 19:24" for a summary written today, with its date for one written before.
fn summary_written_label(at_ms: i64) -> String {
    let Some(at) = chrono::DateTime::from_timestamp_millis(at_ms) else { return String::new() };
    let at: chrono::DateTime<chrono::Local> = at.into();
    let when = if at.date_naive() == chrono::Local::now().date_naive() { at.format("%H:%M").to_string() } else { at.format("%Y-%m-%d").to_string() };
    ta!("summary-written", when = when)
}

/// A speaker's letter in their color, which follows the order people first spoke in.
fn speaker_badge(speakers: &[String], name: &str) -> Tag {
    let (background, ink) = speaker_colors(speakers, name);
    Tag::custom(rgb(background).into(), rgb(ink).into(), rgb(background).into()).xsmall().rounded(px(10.)).child(initial(name))
}

/// Each speaker's fill and ink, in the order people first spoke in.
const SPEAKER_COLORS: [(u32, u32); 6] = [(0xfc_d7_ea, 0xa6_1e_4d), (0xd6_e6_ff, 0x1c_4f_9c), (0xd4_f5_e7, 0x1f_7a_45), (0xfd_e8_c8, 0x9f_4f_0b), (0xe5_dc_ff, 0x5b_3c_c4), (0xe2_e8_f0, 0x47_55_69)];

/// A speaker's colours, a fill and an ink, which follow the order people first spoke in.
fn speaker_colors(speakers: &[String], name: &str) -> (u32, u32) {
    SPEAKER_COLORS[speakers.iter().position(|s| s == name).unwrap_or(0) % SPEAKER_COLORS.len()]
}

/// The `n`th speaker's colour on the replay's track, in their badge's hue: its ink on a light window, and on a
/// dark one, where the ink would sink into the ground and the pale fill would read as white, their highlighter.
fn speaker_wave(n: usize) -> u32 {
    if theme::is_dark() { SPEAKER_MARKERS[n % SPEAKER_MARKERS.len()] } else { SPEAKER_COLORS[n % SPEAKER_COLORS.len()].1 }
}

/// Who is speaking at each of `count` bars along a sound `seconds` long, given each line's stretch and its
/// speaker's place: the speaker of the earliest-begun line said over the bar's middle, as the web demo's timeline
/// has it (its first line there, lines being in the order they were said); `None` where nobody is. One sweep along
/// the stretches in order of their start, as a long meeting has thousands of them.
fn bar_speakers(voices: &[(f64, f64, usize)], count: usize, seconds: f64) -> Vec<Option<usize>> {
    let mut sorted: Vec<&(f64, f64, usize)> = voices.iter().collect();
    sorted.sort_by(|a, b| a.0.total_cmp(&b.0));
    // Stretches before `begun` began by the bar's middle; those before `alive` have ended for good, as the
    // bars only go forward.
    let (mut begun, mut alive) = (0, 0);
    (0..count)
        .map(|i| {
            let at = (i as f64 + 0.5) / count.max(1) as f64 * seconds;
            while begun < sorted.len() && sorted[begun].0 <= at {
                begun += 1;
            }
            while alive < begun && sorted[alive].1 < at {
                alive += 1;
            }
            // The earliest begun stretch still going, if any: one ended among the later ones does not matter.
            (alive < begun).then(|| sorted[alive].2)
        })
        .collect()
}

/// A speaker's badge on a transcript line: in outline while the line waits for the board, filled once it is on it.
fn line_badge(speakers: &[String], name: &str, drawn: bool) -> Tag {
    if drawn {
        return speaker_badge(speakers, name);
    }
    const INKS: [u32; 6] = [0xa6_1e_4d, 0x1c_4f_9c, 0x1f_7a_45, 0x9f_4f_0b, 0x5b_3c_c4, 0x47_55_69];
    let ink = INKS[speakers.iter().position(|s| s == name).unwrap_or(0) % INKS.len()];
    Tag::custom(gpui_kit::transparent_black(), rgb(ink).into(), rgb(ink).into()).xsmall().rounded(px(10.)).child(initial(name))
}

/// The highlighter that goes with a speaker's badge: the same hue, strong enough to show under ink.
fn speaker_marker(speakers: &[String], name: &str) -> u32 {
    SPEAKER_MARKERS[speakers.iter().position(|s| s == name).unwrap_or(0) % SPEAKER_MARKERS.len()]
}

/// Each speaker's highlighter, in the order people first spoke in.
const SPEAKER_MARKERS: [u32; 6] = [0xf7_83_ac, 0x74_c0_fc, 0x69_db_7c, 0xff_a9_4d, 0xb1_97_fc, 0xad_b5_bd];

/// The window's own bar, as it looks from the first frame: a little taller than the toolkit's where the system
/// leaves its height to us. A Mac puts its window buttons in it, placed for the toolkit's height.
#[cfg(not(target_os = "ios"))]
fn title_bar() -> TitleBar {
    TitleBar::new().bg(rgb(pal().surface)).border_color(rgb(pal().line)).when(cfg!(not(target_os = "macos")), |bar| bar.h(px(BAR_H)))
}

/// On the iPad there is no window to move, shrink or close, so the same bar without the toolkit's window
/// buttons, which it draws on every system but the Mac's.
#[cfg(target_os = "ios")]
fn title_bar() -> gpui_kit::Div {
    div().flex_shrink_0().flex().flex_row().items_center().justify_between().h(px(BAR_H)).px(px(12.)).border_b_1().border_color(rgb(pal().line)).bg(rgb(pal().surface))
}

/// A point that notes, as it is laid out, how far down the window it is: where a list starts (`row` false), or
/// where its selected row is (`row` true). When either moves, the frame is drawn again so what is placed by
/// them follows at once.
fn measure(cell: &Rc<Cell<(Option<f32>, Option<f32>)>>, row: bool) -> impl IntoElement {
    let cell = cell.clone();
    gpui_kit::canvas(
        move |bounds, window, _| {
            let y = Some(f32::from(bounds.origin.y));
            let (top, at) = cell.get();
            let next = if row { (top, y) } else { (y, at) };
            if next != (top, at) {
                cell.set(next);
                window.refresh();
            }
        },
        |_, _, _, _| {},
    )
    .absolute()
    .top_0()
    .left_0()
    .size(px(0.))
}

/// The halftone ground, filling what it is put in.
fn ground_layer(ground: &crate::ground::Shared) -> impl IntoElement {
    let ground = ground.clone();
    gpui_kit::canvas(|_, _, _| (), move |bounds, _, window, _| crate::ground::paint(&ground, bounds, 1., window)).size_full()
}

/// A command with a name, in a hairline: its fill fades in under the pointer like the quiet ones.
fn button(id: impl Into<gpui_kit::ElementId>, label: impl Into<gpui_kit::SharedString>) -> Quiet {
    Quiet::new(id).outline().label(label)
}

/// An icon that does something, named in a tooltip.
/// A replay speed as the bar says it: "0.5×", "1×", "1.5×".
fn speed_label(speed: f64) -> String {
    format!("{speed}×")
}

/// When a meeting began, as its card says it: "Today 19:08", "Yesterday 09:30", "12-03 14:00".
fn meeting_when(ms: i64) -> Option<String> {
    use chrono::TimeZone;
    let at = chrono::Local.timestamp_millis_opt(ms).single()?;
    let days = (chrono::Local::now().date_naive() - at.date_naive()).num_days();
    let day = match days {
        0 => t("today-2").to_string(),
        1 => t("yesterday-2").to_string(),
        _ => at.format("%m-%d").to_string(),
    };
    Some(format!("{day} {}", at.format("%H:%M")))
}

/// Whether the field labels and formulas are written in is left over from an edit that was closed under it: it has the
/// keys with no edit open.
fn stale_label(editing: bool, field_focused: bool) -> bool {
    field_focused && !editing
}

/// Each board's kept layout for a replay, read once as it begins: the board on screen (`page`) as it is laid out now
/// (`now`), each other as the meeting keeps it (`layouts`, in the order of its boards' steps).
fn replay_layouts(layouts: &[&serde_json::Value], page: usize, now: &serde_json::Value) -> Vec<StableLayout> {
    layouts
        .iter()
        .enumerate()
        .map(|(i, layout)| {
            let mut kept = StableLayout::default();
            kept.restore(if i == page { now } else { layout });
            kept
        })
        .collect()
}

/// What a formula can be added under by hand: a topic, an item or a box.
fn takes_formula(n: &alcyo_board::graph::Node) -> bool {
    matches!(n.kind, Kind::Topic | Kind::Item | Kind::Node)
}

/// The one change that puts a typed formula under what it was asked for (`formula_under`): none for nothing typed,
/// another meeting or board, or a node no longer there or not one that takes it. The words go as typed; how they
/// are shown is the board's (alcyo_board::formula), and what it does not read is shown as typed.
fn formula_to_add((meeting, page, target): &(String, usize, String), meeting_now: &str, page_now: usize, g: &Graph, typed: &str) -> Option<Op> {
    let typed = typed.trim();
    let here = meeting == meeting_now && *page == page_now && g.nodes.iter().any(|n| &n.id == target && takes_formula(n));
    (here && !typed.is_empty()).then(|| Op::Attached(Kind::Formula, Some(Ref::Id(target.clone())), typed.to_string()))
}

/// Said when a note typed is words already on the board.
const NOTE_TAKEN: &str = "note-already-on-board";

/// The one change that puts a typed note under what it was asked for (`note_under`): the first thing circled, by
/// [`Op::K`], the words as typed. None for nothing typed, another meeting or board, or that thing gone or no longer
/// circled; for words already on the board, which a note of them would not add and which are not to be changed for
/// it, that they are there (`note-already-on-board`): the draft stays to be said another way.
fn note_to_add((meeting, page, target): &(String, usize, String), meeting_now: &str, page_now: usize, g: &Graph, pointed: &[String], typed: &str) -> Option<Result<Op, &'static str>> {
    use alcyo_board::graph::norm;
    let typed = typed.trim();
    let here = meeting == meeting_now && *page == page_now && pointed.first() == Some(target) && g.nodes.iter().any(|n| &n.id == target);
    if !here || typed.is_empty() {
        return None;
    }
    let taken = g.nodes.iter().any(|n| norm(&n.label) == norm(typed) || n.aliases.iter().any(|a| norm(a) == norm(typed)));
    Some(if taken { Err(NOTE_TAKEN) } else { Ok(Op::K(Ref::Id(target.clone()), typed.to_string())) })
}

fn icon_button(id: &'static str, name: &'static str, tooltip: impl Into<gpui_kit::SharedString>) -> Quiet {
    Quiet::new(id).icon(name, 14.).square(px(28.)).tooltip(tooltip)
}

/// The timings of batches still being written (`writing`), the others dropped without a report.
fn still_writing(timings: &mut Vec<Timing>, writing: impl Fn(u64) -> bool) {
    timings.retain(|t| writing(t.id));
}

/// Whether the meeting shown (`shown`, as [`Pipeline::meeting_heard`] counts them) is a script's (`script`): never
/// with no script, nor once another meeting is shown, nor that one shown again, which counts as another.
fn script_meeting_shown(script: Option<u64>, shown: u64) -> bool {
    script == Some(shown)
}

fn case_or_measurement(turns: &[Utterance], wav: &Option<PathBuf>, demo: &Option<String>, synthetic: Option<usize>) -> bool {
    !turns.is_empty() || wav.is_some() || demo.is_some() || synthetic.is_some()
}

/// When a meeting was last touched, as short as the sidebar has room for: the time if it was today or
/// yesterday, which the group it is in already says, and the month and day before that.
fn short_time(ms: f64, today: chrono::NaiveDate) -> String {
    use chrono::TimeZone;
    chrono::Local.timestamp_millis_opt(ms as i64).single().map_or(String::new(), |t| {
        if (today - t.date_naive()).num_days() <= 1 { t.format("%H:%M").to_string() } else { t.format("%m-%d").to_string() }
    })
}

fn local_time(ms: f64) -> String {
    use chrono::TimeZone;
    chrono::Local.timestamp_millis_opt(ms as i64).single().map_or(String::new(), |t| t.format("%Y-%m-%d %H:%M").to_string())
}

/// A template as a card: its name and how many topics, over a small sketch of the board it starts, each topic
/// a column with its heading underlined and two items under it. The caller makes it do something.
fn template_card(id: impl Into<gpui_kit::ElementId>, name: String, topics: &[String], w: f32) -> gpui_kit::Stateful<gpui_kit::Div> {
    let shown = topics.iter().take(3);
    let more = topics.len().saturating_sub(3);
    div()
        .id(id)
        .w(px(w))
        .p_3()
        .flex()
        .flex_col()
        .gap(px(theme::space::M))
        .text_left()
        .rounded(px(3.))
        .border_1()
        .border_color(rgb(pal().line))
        .bg(rgb(pal().raised))
        .cursor_pointer()
        .hover(|d| d.border_color(rgb(pal().faint)))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap_2()
                .child(div().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().text_ui().font_weight(gpui_kit::FontWeight::MEDIUM).child(name))
                .child(div().flex_none().font_family(theme::MONO).text_meta().text_color(rgb(pal().faint)).child(topics.len().to_string())),
        )
        .child(
            div()
                .flex()
                .gap(px(theme::space::M))
                .children(shown.map(|topic| {
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(4.))
                        .child(div().overflow_hidden().whitespace_nowrap().text_ellipsis().text_meta().text_color(rgb(pal().muted)).child(topic.clone()))
                        .child(div().w(gpui_kit::relative(0.7)).h(px(1.)).bg(rgb(pal().faint)))
                        .child(div().mt(px(2.)).w(gpui_kit::relative(0.85)).h(px(3.)).rounded_full().bg(rgb(pal().line)))
                        .child(div().w(gpui_kit::relative(0.55)).h(px(3.)).rounded_full().bg(rgb(pal().line)))
                }))
                .when(more > 0, |d| d.child(div().flex_none().self_start().font_family(theme::MONO).text_meta().text_color(rgb(pal().faint)).child(format!("+{more}")))),
        )
}

/// Meetings that keep to a shape, with the topics they start from.
fn templates() -> Vec<(&'static str, Vec<String>)> {
    let topics = |ids: &[&str]| ids.iter().map(|id| t(&format!("topic-{id}")).to_string()).collect::<Vec<_>>();
    vec![
        (t("weekly-meeting"), topics(&["last-week", "this-week", "risks"])),
        (t("retrospective"), topics(&["went-well", "to-improve", "actions"])),
        (t("stand-up"), topics(&["yesterday", "today", "blocked"])),
        (t("design-review"), topics(&["background", "options", "risks", "decision"])),
    ]
}

/// The Meetings page's column for the width the page is given: as wide as fits between its padding, at most
/// [`LIBRARY_PAGE_W`].
fn library_column(page_w: f32) -> f32 {
    (page_w - 2.0 * LIBRARY_PAD).clamp(0.0, LIBRARY_PAGE_W)
}

/// How many template cards a row of the column holds: as many as fit at [`TEMPLATE_CARD_MIN`], one to four, and one
/// fewer when that would leave a card alone on the last row (five in fours), so the rows look even.
fn template_columns(column: f32, cards: usize) -> usize {
    let gap = theme::space::M;
    let fit = (((column + gap) / (TEMPLATE_CARD_MIN + gap)).floor() as usize).clamp(1, 4);
    if cards > fit && fit > 2 && cards % fit == 1 { fit - 1 } else { fit }
}

/// A meeting's row in the library is compact, without who was there, in a column narrower than this.
fn library_compact(column: f32) -> bool {
    column < LIBRARY_COMPACT_W
}

/// When a meeting in the library was last touched, as its group lets it be said: the time today and yesterday (groups
/// 1 and 2), the date otherwise. `full` is [`local_time`]'s "YYYY-MM-DD HH:MM".
fn library_when(full: &str, group: usize) -> String {
    let mut parts = full.split(' ');
    let (date, time) = (parts.next().unwrap_or_default(), parts.next().unwrap_or_default());
    if group == 1 || group == 2 { time.to_string() } else { date.to_string() }
}

/// The topics a template card lists, at most `max`, and how many more it has.
fn template_lines(topics: &[String], max: usize) -> (&[String], usize) {
    let shown = topics.len().min(max);
    (&topics[..shown], topics.len() - shown)
}

/// A template on the Meetings page: its name underlined as a topic is on the board, and the topics it starts with,
/// numbered, each on a line of its own; no sketch of lines that say nothing. The caller makes it do something.
fn library_template_card(id: impl Into<gpui_kit::ElementId>, name: String, topics: &[String]) -> gpui_kit::Stateful<gpui_kit::Div> {
    let (shown, more) = template_lines(topics, 4);
    let p = pal();
    div()
        .id(id)
        .w_full()
        .h_full()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(theme::space::M))
        .p_4()
        .rounded(px(2.))
        .border_1()
        .border_color(rgb(p.line))
        .bg(rgb(p.raised))
        .cursor_pointer()
        .hover(|d| d.border_color(rgb(pal().text)))
        .active(|d| d.bg(rgb(pal().press)))
        .child(
            div()
                .flex()
                .items_start()
                .justify_between()
                .gap_2()
                .child(
                    div()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(3.))
                        .child(div().overflow_hidden().whitespace_nowrap().text_ellipsis().text_ui().font_weight(gpui_kit::FontWeight::SEMIBOLD).child(name))
                        .child(div().h(px(1.5)).w_full().bg(rgb(p.text))),
                )
                .child(div().flex_none().font_family(theme::MONO).text_meta().text_color(rgb(p.faint)).child(topics.len().to_string())),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(theme::space::XS))
                .children(shown.iter().enumerate().map(|(k, topic)| {
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .text_small()
                        .child(div().w(px(14.)).flex_none().font_family(theme::MONO).text_meta().text_color(rgb(p.faint)).child(format!("{}.", k + 1)))
                        .child(div().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().text_color(rgb(p.muted)).child(topic.clone()))
                }))
                .when(more > 0, |d| d.child(div().pl(px(22.)).font_family(theme::MONO).text_meta().text_color(rgb(p.faint)).child(format!("+{more}")))),
        )
}

/// A recorded sample replayed from its stored model output, with no model involved.
fn demo_board(root: &std::path::Path, name: &str) -> Result<Graph> {
    #[derive(Deserialize)]
    struct Demo {
        lines: Vec<DemoLine>,
    }
    #[derive(Deserialize)]
    struct DemoLine {
        ops: Option<String>,
    }
    let demo: Demo = serde_json::from_slice(&std::fs::read(root.join(format!("assets/demos/{name}.json")))?)?;
    let mut g = Graph::default();
    for line in demo.lines {
        if let Some(ops) = line.ops {
            g.apply(&parse_ops(&ops));
        }
    }
    Ok(g)
}

/// A big board from plain operations, for measuring size rather than the model.
fn synthetic_board(chars: usize) -> Graph {
    const NAMES: [&str; 8] = ["灰度发布", "回滚演练", "负载测试", "Release notes", "支付回调", "消息队列", "无障碍审计", "数据库缓存"];
    let mut ops = String::new();
    let mut written = 0;
    let mut i = 0;
    while written < chars {
        let topic = format!("话题{i}");
        ops += &format!("T 「{topic}」\n");
        written += topic.chars().count();
        for j in 0..6 {
            let item = format!("{}{i}-{j}", NAMES[(i + j) % NAMES.len()]);
            written += item.chars().count();
            ops += &format!("L 「{topic}」 「{item}」\n");
            match (i + j) % 7 {
                0 => ops += &format!("M 「{item}」 划掉\n"),
                1 => ops += &format!("M 「{item}」 圈出\n"),
                2 => ops += &format!("M 「{item}」 下划线\n"),
                3 => ops += &format!("M 「{item}」 星标\n"),
                4 => ops += &format!("M 「{item}」 高亮\n"),
                _ => {}
            }
        }
        if i % 4 == 0 && i < 40 {
            ops += &format!("E 「服务{i}」 -> 「服务{}」 : 「调用」\n", i + 4);
            ops += &format!("E 「服务{i}」 -> 「存储{i}」\n");
            written += 8;
        }
        // Long links between points far apart, as a long meeting's board grows: each crosses most of it.
        if i % 10 == 9 {
            ops += &format!("E 「{}0-0」 -> 「{}{i}-5」 : 「后来」\n", NAMES[0], NAMES[(i + 5) % NAMES.len()]);
        }
        i += 1;
    }
    let mut g = Graph::default();
    g.apply(&parse_ops(&ops));
    g
}

/// Whether a scripted run, once done, is summed up (--summarize): not from part of a recording, one that could not be
/// read or was not heard to its end, nor when nothing was said (`said`: a line in the transcript), which would leave
/// the model nothing to sum up but to make up; that run still ends with --exit-when-done.
fn sums_up_script(summarize: bool, heard_to_end: bool, said: bool) -> bool {
    summarize && heard_to_end && said
}

/// How a scripted run that leaves by itself (--exit-when-done) exits, for a caller that reads only that: 0 when the
/// meeting was saved and its recording, if it had one, was heard to its end, whatever the board or a summary did;
/// else 1, as its `exit_save_ok` and done lines say.
fn script_exit_code(saved: bool, heard_to_end: bool) -> i32 {
    if saved && heard_to_end {
        0
    } else {
        1
    }
}

fn rss_mb() -> u64 {
    std::fs::read_to_string("/proc/self/statm")
        .ok()
        .and_then(|s| s.split_whitespace().nth(1)?.parse::<u64>().ok())
        .map_or(0, |pages| pages * 4096 / 1_048_576)
}

impl Render for Workbench {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if std::mem::take(&mut self.clear_import_pages) {
            self.import_pages.update(cx, |state, cx| state.set_value("", window, cx));
        }
        self.drop_stale_label(window, cx);
        self.sync_search_hint(window, cx);
        self.pump_imports(window, cx);
        self.sync_people_fields(window, cx);
        // Pencil handwriting in the text fields, on the iPad.
        crate::scribble::install(window, cx);
        // A spoken "merge": asked now, over what is still circled.
        if let Some(ids) = self.join_asked.take().filter(|ids| *ids == self.ink.borrow().pointed) {
            self.open_join(ids, None, window, cx);
        }
        let main = self.render_main(window, cx);
        // People and imports lay their dialogs, sheets and toasts over everything (round 8).
        let mut over = self.people_overlays(window, cx);
        over.extend(self.import_form(cx));
        over.extend(self.permission_dialog(cx));
        let toast = if self.panel == Panel::Library { self.import_toast(cx) } else { None };
        if over.is_empty() && toast.is_none() {
            return main;
        }
        div()
            .relative()
            .size_full()
            .child(main)
            .when_some(toast, |d, toast| d.child(div().absolute().bottom(px(36.)).left_0().right_0().flex().justify_center().child(toast)))
            .children(over)
            .into_any_element()
    }
}

impl Workbench {
    fn library_list_intro(&self, query_empty: bool, columns: usize, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        div().w_full().flex().flex_col()
            .when(self.store.is_none(), |d| {
                d.child(div().py_2().text_ui().text_color(rgb(pal().faint)).child(t("this-is-a-sample-which")))
            })
            .when(self.store.is_some() && query_empty, |d| {
                let own: Vec<(String, Vec<String>, Option<usize>)> = templates()
                    .into_iter()
                    .map(|(n, t)| (n.to_string(), t, None))
                    .chain(self.form.saved.templates.iter().enumerate().map(|(i, (n, t))| (n.clone(), t.clone(), Some(i))))
                    .collect();
                let has_topics = self.live.graph.nodes.iter().any(|n| n.kind == Kind::Topic);
                // The section's name, and keeping this board's topics as a template said beside it as a plain action:
                // not a card among the templates, which it is not.
                let heading = div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_4()
                    .pt_4()
                    .pb_3()
                    .child(div().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().text_small().font_weight(gpui_kit::FontWeight::SEMIBOLD).text_color(rgb(pal().muted)).child(t("start-from-a-template")))
                    .when(has_topics, |d| {
                        d.child(
                            div()
                                .id("save-template")
                                .flex()
                                .min_w_0()
                                .items_center()
                                .gap(px(6.))
                                .h(px(24.))
                                .px_2()
                                .rounded(px(2.))
                                .cursor_pointer()
                                .text_small()
                                .text_color(rgb(pal().muted))
                                .hover(|d| d.bg(rgb(pal().hover)).text_color(rgb(pal().text)))
                                .active(|d| d.bg(rgb(pal().press)))
                                .on_click(cx.listener(|this, _, _, cx| this.save_template(cx)))
                                .child(icon("plus").size(px(10.)).flex_none())
                                .tooltip(|window, cx| Tooltip::new(t("keep-this-board-s-topics")).build(window, cx))
                                .child(div().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().child(t("keep-this-board-s-topics"))),
                        )
                    });
                d.child(heading).child(
                    // Cards of one width in even rows (`template_columns`), filling the column edge to edge.
                    div()
                        .w_full()
                        .grid()
                        .grid_cols(columns.max(1) as u16)
                        .gap_3()
                        .pb_8()
                        .children(own.into_iter().enumerate().map(|(i, (name, topics, saved))| {
                            let tip = topics.join(" · ");
                            let started = topics.clone();
                            div()
                                .relative()
                                .min_w_0()
                                .group("template")
                                .child(
                                    library_template_card(("template", i), name, &topics)
                                        .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
                                        .on_click(cx.listener(move |this, _, _, cx| this.new_meeting_from(started.clone(), cx))),
                                )
                                // A template the user kept can be let go of, from its corner.
                                .when_some(saved, |d, index| {
                                    d.child(
                                        div()
                                            .id(("forget-template", index))
                                            .absolute()
                                            .top(px(8.))
                                            .right(px(8.))
                                            .size(px(18.))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .rounded(px(2.))
                                            .bg(rgb(pal().raised))
                                            .opacity(0.)
                                            .group_hover("template", |s| s.opacity(1.))
                                            .cursor_pointer()
                                            .hover(|d| d.bg(rgb(pal().hover)))
                                            .child(icon("x").size(px(9.)).text_color(rgb(pal().muted)))
                                            .tooltip(|window, cx| Tooltip::new(t("forget-this-template")).build(window, cx))
                                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                cx.stop_propagation();
                                                this.forget_template(index, cx)
                                            })),
                                    )
                                })
                        })),
                )
            })
            .when(self.store.is_some() && self.library.is_empty(), |d| {
                // Nothing yet: said once, in the column, where the meetings will be.
                d.child(
                    div()
                        .py_6()
                        .border_t_1()
                        .border_color(rgb(pal().line))
                        .text_ui()
                        .text_color(rgb(pal().muted))
                        .child(t("no-meetings-yet-a-meeting")),
                )
            })
            .into_any_element()
    }

    /// The Meetings page's head: its name and how many there are, then what can be done, the one solid button last
    /// and most of all: open a new meeting (with its keys), import, and the folder they are kept in. It wraps under
    /// the name in a narrow window rather than squeezing either.
    fn library_header(&self, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let p = pal();
        let count = (!self.library.is_empty()).then(|| self.library.len().to_string());
        let actions = self.store.as_ref().map(|store| {
            let folder = store.folder();
            let new_tip = self.keys.tip(Action::NewMeeting, t("new-meeting"));
            let new_keys = self.keys.label(Action::NewMeeting);
            let import_trigger = div()
                .id("library-import")
                .flex()
                .flex_none()
                .items_center()
                .gap_2()
                .h(px(32.))
                .px(px(12.))
                .rounded(px(2.))
                .border_1()
                .border_color(rgb(p.line))
                .bg(rgb(p.raised))
                .cursor_pointer()
                .text_ui()
                .hover(|d| d.bg(rgb(pal().hover)))
                .active(|d| d.bg(rgb(pal().press)))
                .child(icon("import").size(px(13.)).text_color(rgb(p.muted)))
                .child(t("import"));
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap_2()
                .child(
                    Quiet::new("library-folder")
                        .h(px(32.))
                        .icon("folder", 13.)
                        .label(t("open-folder"))
                        .tooltip(t("where-every-meeting-is-kept"))
                        .on_click(cx.listener(move |_, _, _, cx| cx.open_with_system(&folder))),
                )
                .child(self.ipad_menu("library-import-menu", import_trigger, self.import_menu_rows(), false, cx))
                .child(
                    Quiet::new("library-page-new")
                        .solid()
                        .h(px(32.))
                        .icon("plus", 12.)
                        .label(t("new-meeting"))
                        .when_some(new_keys, |b, keys| b.child(div().pl_1().font_family(theme::MONO).text_meta().opacity(0.6).child(keys)))
                        .tooltip(new_tip)
                        .on_click(cx.listener(|this, _, _, cx| this.ask_who(cx))),
                )
        });
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap_3()
            .pb_5()
            .child(
                div()
                    .flex()
                    .items_baseline()
                    .gap_3()
                    .min_w_0()
                    .child(div().text_page().font_weight(gpui_kit::FontWeight::SEMIBOLD).whitespace_nowrap().child(t("meetings")))
                    .when_some(count, |d, n| d.child(div().font_family(theme::MONO).text_ui().text_color(rgb(p.faint)).child(n))),
            )
            .children(actions)
            .into_any_element()
    }

    fn library_search_hit_row(&self, i: usize, heading: Option<&'static str>, found: &alcyo_search::service::Found, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let place = match &found.source {
            alcyo_search::Source::Transcript { .. } => t("transcript"),
            alcyo_search::Source::Board { .. } => t("board-2"),
            alcyo_search::Source::Summary { .. } => t("summary"),
        };
        let open = found.clone();
        // The words these results were found for, not what may be typed by the time this is tapped.
        let query = self.search.as_ref().map(|s| s.asked.clone()).unwrap_or_default();
        let snippet = found_excerpt(&found.text.split('\n').map(|l| l.trim()).collect::<Vec<_>>().join("  "), &query, 180);
        div()
            .w_full()
            .flex()
            .flex_col()
            .when_some(heading, |d, name| {
                d.child(div().pt_5().pb_2().text_small().font_weight(gpui_kit::FontWeight::SEMIBOLD).text_color(rgb(pal().muted)).border_b_1().border_color(rgb(pal().line)).child(name))
            })
            .child(
                div()
                    .id(("found", i))
                    .flex()
                    .flex_col()
                    .gap_1()
                    .px_3()
                    .py_3()
                    .border_b_1()
                    .border_color(rgb(pal().line))
                    .cursor_pointer()
                    .hover(|d| d.bg(rgb(pal().selected)))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(div().text_ui().overflow_hidden().whitespace_nowrap().child(found.title.clone()))
                            .child(div().font_family(theme::MONO).text_small().text_color(rgb(pal().faint)).child(place)),
                    )
                    .child(div().text_small().text_color(rgb(pal().muted)).child(snippet))
                    .on_click(cx.listener(move |this, _, window, cx| this.open_found(&open, &query, window, cx))),
            )
            .into_any_element()
    }

    fn library_status_row(&self, query_empty: bool, empty: bool, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        div()
            .w_full()
            .flex()
            .flex_col()
            .when(self.search.as_ref().is_some_and(|s| s.asking) && !query_empty, |d| {
                d.child(div().p_2().text_ui().text_color(rgb(pal().faint)).child(t("searching-what-was-said")))
            })
            .when(!self.library.is_empty() && empty && self.search.as_ref().is_none_or(|s| s.hits.is_empty() && !s.asking), |d| {
                d.child(div().p_2().text_ui().text_color(rgb(pal().faint)).child(if self.search.is_some() { t("nothing-in-the-meetings-names") } else { t("no-meeting-has-that-in") }))
            })
            .when_some(self.deleted_meeting.clone(), |d, (_, title)| {
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .my_2()
                        .px_3()
                        .py_2()
                        .bg(rgb(pal().selected))
                        .text_small()
                        .child(ta!("deleted-title", title = title.to_string()))
                        .child(button("restore-meeting", t("undo")).on_click(cx.listener(|this, _, _, cx| this.restore_meeting(cx)))),
                )
            })
            .into_any_element()
    }

    fn library_meeting_row(&self, i: usize, m: &Info, group: usize, pinned: bool, compact: bool, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let id = m.id.clone();
        let current = id == self.live.id();
        let confirming = self.confirm_delete.as_deref() == Some(id.as_str());
        let (pin_id, delete_id, sure_id, folder_id) = (id.clone(), id.clone(), id.clone(), id.clone());
        // When, as the group says it, in a column of its own: the time today and yesterday, the date before.
        let when = library_when(&local_time(m.updated_at), group);
        // Unreadable first; then an import that failed as a whole, said first so a long reason or name never hides it;
        // a stretch missing from one that came in is not that.
        let failed = m.read_error.is_some() || m.import_failed.is_some();
        let detail = match (&m.read_error, &m.import_failed) {
            (Some(error), _) => crate::ta!("could-not-be-read-and", error = format!("{error}")),
            (None, Some(why)) if why.is_empty() => crate::i18n::t("lib-import-failed").to_string(),
            (None, Some(why)) => ta!("lib-import-failed-why", error = import_ui::import_error_shown(why)),
            (None, None) if m.pages > 1 => format!("{} · {}", ta!("line-count", n = m.lines), ta!("board-count", n = m.pages)),
            (None, None) => ta!("line-count", n = m.lines),
        };
        // A row of the list, the column's whole width: the name over what is in it, who was there, when, and its
        // actions, each in a column of its own so they line up from row to row. A long name is cut, never the row.
        let row = div()
            .id(("meeting", i))
            .group("meeting-row")
            .relative()
            .w_full()
            .flex()
            .items_center()
            .gap_4()
            .pl_4()
            .pr_2()
            .py(px(10.))
            // Rows ruled off from each other; the meeting on the board marked by a stroke of ink at its edge.
            .border_b_1()
            .border_color(rgb(pal().line))
            .when(m.read_error.is_none(), |d| d.cursor_pointer().hover(|d| d.bg(rgb(pal().hover))).active(|d| d.bg(rgb(pal().press))))
            .when(current, |d| d.child(div().absolute().left_0().top(px(10.)).bottom(px(10.)).w(px(2.)).bg(rgb(pal().text))))
            .child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .gap(px(3.))
                    .min_w_0()
                    .child(
                        div()
                            .text_body()
                            .font_weight(if current { gpui_kit::FontWeight::SEMIBOLD } else { gpui_kit::FontWeight::MEDIUM })
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .when(m.read_error.is_some(), |d| d.text_color(rgb(pal().muted)))
                            .child(m.title.clone()),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .min_w_0()
                            .text_small()
                            .text_color(rgb(if failed { pal().danger } else { pal().faint }))
                            // A failure is marked as well as coloured, so it reads without colour too.
                            .when(failed, |d| d.child(div().flex_none().size(px(6.)).rounded_full().bg(rgb(pal().danger))))
                            .child(div().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().child(detail)),
                    ),
            )
            // A pinned meeting asks first, in its own row.
            .when(confirming, |d| {
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .flex_none()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child(div().text_small().text_color(rgb(pal().muted)).child(t("delete-this-pinned-meeting")))
                        .child(Quiet::new(("confirm-delete", i)).danger().label(t("delete")).on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.delete_meeting(&sure_id, cx);
                        })))
                        .child(Quiet::new(("cancel-delete", i)).label(t("cancel")).on_click(cx.listener(|this, _, _, cx| {
                            cx.stop_propagation();
                            this.confirm_delete = None;
                            cx.notify();
                        }))),
                )
            })
            // Who was there: the first few speakers' badges, overlapping a little, in a slot of their own; left out of a
            // compact row, which keeps its room for the name.
            .when(!confirming && !compact, |d| {
                d.child(div().w(px(84.)).flex_none().flex().items_center().justify_end().children(m.speakers.iter().enumerate().map(|(k, s)| {
                    div().when(k > 0, |d| d.ml(px(-4.))).rounded_full().border_2().border_color(rgb(pal().paper)).child(speaker_badge(&m.speakers, s))
                })))
            })
            // When, right-aligned in figures of one width.
            .when(!confirming, |d| d.child(div().w(px(if compact { 76. } else { 84. })).flex_none().text_right().whitespace_nowrap().font_family(theme::MONO).text_meta().text_color(rgb(pal().faint)).child(when.clone())))
            .when(!confirming, |d| d.child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .flex_none()
                    // Shown on hover, and the pin stays once a meeting is pinned, in ink: red is for recording and
                    // for what is marked on the board.
                    .when(self.store.is_some(), |d| {
                        d.child(
                            div()
                                .id(("pin-meeting", i))
                                .p_1()
                                .cursor_pointer()
                                .when(!pinned, |d| d.opacity(0.).group_hover("meeting-row", |s| s.opacity(1.)))
                                .child(icon("pin").size_3().text_color(rgb(if pinned { pal().text } else { pal().faint })))
                                .tooltip(move |window, cx| Tooltip::new(if pinned { t("unpin") } else { t("pin-to-the-top") }).build(window, cx))
                                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.pin_meeting(&pin_id, cx);
                                })),
                        )
                    })
                                    // Its folder, with its pictures and its audio; a meeting with neither shows its file instead.
                    .when(self.store.is_some(), |d| {
                        let id = folder_id.clone();
                        d.child(
                            div()
                                .id(("meeting-folder", i))
                                .p_1()
                                .cursor_pointer()
                                .opacity(0.)
                                .group_hover("meeting-row", |s| s.opacity(1.))
                                .child(icon("folder").size_3().text_color(rgb(pal().faint)))
                                .tooltip(|window, cx| Tooltip::new(t("open-its-folder-the-meeting")).build(window, cx))
                                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.open_meeting_folder(&id, cx);
                                })),
                        )
                    })
                    // The open meeting cannot be deleted from here; its gap keeps the row's actions in line.
                    .when(self.store.is_some() && current, |d| d.child(div().flex_none().size(px(20.))))
                    .when(self.store.is_some() && !current, |d| {
                        d.child(
                            div()
                                .id(("delete-meeting", i))
                                .p_1()
                                .cursor_pointer()
                                .opacity(0.)
                                .group_hover("meeting-row", |s| s.opacity(1.))
                                .child(icon("trash").size_3().text_color(rgb(pal().faint)))
                                .tooltip(|window, cx| Tooltip::new(t("delete")).build(window, cx))
                                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    if pinned {
                                        this.confirm_delete = Some(delete_id.clone());
                                        cx.notify();
                                    } else {
                                        this.delete_meeting(&delete_id, cx);
                                    }
                                })),
                        )
                    }),
            ))
            .when(m.read_error.is_none(), |d| d.on_click(cx.listener(move |this, _, _, cx| this.open_meeting(&id, cx))));
        row.into_any_element()
    }

    fn render_main(&mut self, window: &mut Window, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        // The desktop's first run asks for the voice packs before anything else.
        if !crate::platform::ipad_layout() {
            if let Some(page) = self.packs_first_page(cx) {
                return page;
            }
        }
        self.storage.next_frame();
        self.load_clip_images();
        self.ink.borrow_mut().inbox_ready = self.inbox.is_some() && self.editable();
        // A hand at work in a replay is drawn on every frame, not only at the pump's pace.
        let hand_moving = self.hand_moving();
        if hand_moving {
            self.play_hand();
        }
        // Only animate while there is ink to write, the view is moving or a line is being typed; an idle board
        // costs no frames.
        {
            let ink = self.ink.borrow();
            if hand_moving || !ink.queue.is_empty() || !ink.sliding.is_empty() || ink.zoom_test.is_some() || ink.gliding() || self.typing.iter().any(|t| t.animate) {
                window.request_animation_frame();
            }
        }
        let (away, zoom) = {
            let ink = self.ink.borrow();
            (ink.away_from_latest() || ink.long_shown_whole(), ink.shown().k)
        };
        let ink = self.ink.clone();
        let (touch_ink, touch_this) = (self.ink.clone(), cx.entity().downgrade());
        let wheel = self.ink.clone();
        let press = self.ink.clone();
        let moved = self.ink.clone();
        let release = self.ink.clone();
        let listening = self.pipeline.listening();
        let on_ipad = crate::platform::ipad_layout();
        let pencil_only = on_ipad && self.ipad_pencil_only();
        // On the iPad, the rail's tool decides with the setting what one touch does (ipad_rail::one_touch).
        let in_hand = if on_ipad { self.ipad.pens.tool } else { ipad_rail::Tool::Pen };
        let draws = move || ipad_rail::one_touch(in_hand, crate::platform::touch_is_pencil(), pencil_only) == ipad_rail::Touch::Tool;
        let pinch = self.ink.clone();
        let mut board = div()
            .id("board")
            .absolute()
            .size_full()
            .overflow_hidden()
            // The board's own paper, white for white paper and black ink whatever the theme.
            .bg(rgb(theme::board().paper))
            .on_drop(cx.listener(|this, card: &TrayCard, window, cx| this.bring(&card.id, window.mouse_position(), cx)))
            .on_scroll(cx.listener(move |_, e: &ScrollEvent, window, cx| {
                // On the iPad a finger pans the board; two pinch it.
                if on_ipad && e.source == gpui_kit::ScrollSource::Touch {
                    let d = e.delta.pixel_delta(window.line_height());
                    let mut b = wheel.borrow_mut();
                    let v = b.shown();
                    b.view = Some(View { x: v.x - f32::from(d.x) / v.k, y: v.y - f32::from(d.y) / v.k, k: v.k });
                    b.reading = true;
                    b.glide = None;
                    b.touched = Instant::now();
                    cx.notify();
                    return;
                }
                let dy = f32::from(e.delta.pixel_delta(window.line_height()).y);
                // Same response as the current app's wheel: exponential in the scrolled distance.
                wheel.borrow_mut().zoom_at(e.position, (dy * 0.0015).exp());
                cx.notify();
            }))
            .when(on_ipad, |d| {
                // Two fingers pan and pinch at once, as in Freeform: the board follows their centroid as it moves,
                // and zooms about it as they spread. The iPad sends a pan's steps as pinches that do not zoom.
                d.on_pinch(cx.listener(move |_, e: &gpui_kit::PinchEvent, _, cx| {
                    let mut b = pinch.borrow_mut();
                    b.pinched = Some(Instant::now());
                    // The Pencil drawing while fingers land: the board holds still under its stroke. A finger's own
                    // stroke was cancelled, and dropped, before the pinch began.
                    if b.stroking() && matches!(e.phase, gpui_kit::TouchPhase::Started | gpui_kit::TouchPhase::Moved) {
                        b.fingers.end();
                        return;
                    }
                    b.fling = None;
                    match e.phase {
                        gpui_kit::TouchPhase::Started => b.fingers.start(e.position),
                        gpui_kit::TouchPhase::Moved => {
                            if let Some(d) = b.fingers.step(e.position) {
                                let v = b.shown();
                                b.view = Some(View { x: v.x - f32::from(d.x) / v.k, y: v.y - f32::from(d.y) / v.k, k: v.k });
                                b.reading = true;
                                b.glide = None;
                                b.touched = Instant::now();
                            }
                        }
                        gpui_kit::TouchPhase::Ended | gpui_kit::TouchPhase::Cancelled => b.fingers.end(),
                    }
                    if e.delta != 0.0 {
                        // About the fingers' centroid as last followed.
                        let about = b.fingers.at().unwrap_or(e.position);
                        b.zoom_at(about, (1.0 + e.delta).max(0.2));
                    }
                    cx.notify();
                }))
            })
            .on_mouse_down(MouseButton::Left, cx.listener(move |this, e: &MouseDownEvent, window, cx| {
                window.focus(&this.focus, cx);
                let mut b = press.borrow_mut();
                b.fling = None;
                // On the iPad only the Pencil draws with the tool in hand, unless fingers may mark too; with the
                // Hand, neither does.
                if draws() && b.tool_down(e.position) {
                    return;
                }
                // A press on a clip card takes hold of the card rather than the board.
                let at = b.on_board(e.position);
                let card = b.clips.iter().find(|(r, _)| f64::from(at[0]) >= r.x && f64::from(at[0]) <= r.x + r.w && f64::from(at[1]) >= r.y && f64::from(at[1]) <= r.y + r.h).map(|(r, _)| r.id.clone());
                // On the iPad a double tap with a finger on the board fits it, or, fitted, shows it at actual
                // size around the tap.
                if on_ipad && e.click_count >= 2 && card.is_none() {
                    let (k, fit) = (b.shown().k, b.fit().k);
                    if (k - fit).abs() / fit < 0.05 && fit < 0.95 {
                        b.zoom_at(e.position, 1.0 / k);
                        drop(b);
                        cx.notify();
                    } else {
                        drop(b);
                        this.fit_board(cx);
                    }
                    return;
                }
                // A double click on a document's card opens it.
                if e.click_count >= 2 {
                    let doc = card.as_ref().and_then(|id| b.graph.as_ref()?.nodes.iter().find(|n| &n.id == id)?.opens().map(str::to_string));
                    if let Some(doc) = doc {
                        drop(b);
                        this.open_document(&doc, cx);
                        return;
                    }
                }
                if let Some(id) = card.filter(|_| this.editable()) {
                    b.card_drag = Some((id, at, at));
                    return;
                }
                let view = b.shown();
                b.drag = Some((e.position, view));
            }))
            .on_mouse_move(cx.listener(move |this, e: &MouseMoveEvent, _, cx| {
                let mut b = moved.borrow_mut();
                // A release outside the window never arrives: the card is let go where it was.
                if b.card_drag.is_some() && e.pressed_button != Some(MouseButton::Left) {
                    b.card_drag = None;
                    cx.notify();
                }
                if b.card_drag.is_some() && e.pressed_button == Some(MouseButton::Left) {
                    let at = b.on_board(e.position);
                    if let Some((_, _, to)) = b.card_drag.as_mut() {
                        *to = at;
                    }
                    cx.notify();
                    return;
                }
                if e.pressed_button == Some(MouseButton::Left) && b.tool_drag(e.position) {
                    drop(b);
                    // The eraser rubs out as it goes.
                    this.rub_live(false, cx);
                    cx.notify();
                    return;
                }
                if let Some((from, view)) = b.drag.filter(|_| e.pressed_button == Some(MouseButton::Left)) {
                    let d = e.position - from;
                    b.view = Some(View { x: view.x - f32::from(d.x) / view.k, y: view.y - f32::from(d.y) / view.k, k: view.k });
                    b.reading = true;
                    b.glide = None;
                    b.zoomed_at = Instant::now();
                    b.touched = Instant::now();
                    cx.notify();
                }
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(move |this, e: &MouseUpEvent, _, cx| {
                let held = release.borrow_mut().card_drag.take();
                if let Some((id, from, to)) = held {
                    let (k, left) = {
                        let b = release.borrow();
                        (b.shown().k, f32::from(b.canvas.origin.x))
                    };
                    // Let go at the left edge, the card goes into the inbox: a copy, or itself with Alt held.
                    if this.inbox.is_some() && f32::from(e.position.x) - left < TRAY_ZONE {
                        this.tuck(&id, e.modifiers.alt, cx);
                        return;
                    }
                    if (to[0] - from[0]).hypot(to[1] - from[1]) * k < CLICK_SLOP {
                        release.borrow_mut().click(e.position);
                        cx.notify();
                    } else {
                        this.move_card(&id, [to[0] - from[0], to[1] - from[1]], cx);
                    }
                    return;
                }
                if this.tool_up(cx) {
                    return;
                }
                let mut b = release.borrow_mut();
                if let Some((from, _)) = b.drag.take() {
                    let d = e.position - from;
                    if f32::from(d.x).hypot(f32::from(d.y)) < CLICK_SLOP {
                        b.click(e.position);
                        cx.notify();
                    }
                }
            }))
            .child(
                canvas(
                    |bounds: Bounds<Pixels>, window: &mut Window, _: &mut App| window.insert_hitbox(bounds, gpui_kit::HitboxBehavior::Normal),
                    move |bounds: Bounds<Pixels>, hitbox: gpui_kit::Hitbox, window: &mut Window, _: &mut App| {
                        // All of it is drawn on the board's paper, in the board's colours.
                        let pal = theme::board;
                        // A finger dragging the board moves it, unless a tool is in hand: then, claimed as it
                        // starts, the drag draws the tool's stroke, as the mouse does. Only the iPad sends these.
                        window.on_mouse_event(move |e: &gpui_kit::TouchDragEvent, phase, window, cx| {
                            if phase != gpui_kit::DispatchPhase::Bubble {
                                return;
                            }
                            match e.phase {
                                gpui_kit::TouchPhase::Started => {
                                    let mut b = touch_ink.borrow_mut();
                                    b.fling = None;
                                    // Only a drag that starts on the board itself, not on what floats over it.
                                    if !(bounds.contains(&e.start_position) && hitbox.is_hovered_at(e.start_position, window)) {
                                        return;
                                    }
                                    // The Pencil starting on a text field, or just by it, writes there with Scribble,
                                    // which takes the touch: nothing is drawn on the board for it.
                                    if crate::platform::touch_is_pencil() && crate::scribble::claims(e.start_position, window) {
                                        return;
                                    }
                                    // A finger pans unless fingers may mark; the Pencil draws the tool in hand, and
                                    // with the Hand both move the board.
                                    if draws() && b.tool_down(e.start_position) {
                                        b.tool_drag(e.position);
                                        window.prevent_default();
                                        window.refresh();
                                        return;
                                    }
                                    // Nothing to draw with: the touch moves the board, in any direction, rather than
                                    // being left to GPUI's pan, which keeps to one axis. A touch that never goes
                                    // further than a tap is handed back as a tap when it lifts.
                                    let view = b.shown();
                                    b.touch_pan = Some(TouchPan { from: e.start_position, view, trail: VecDeque::from([(Instant::now(), e.position)]), moved: false });
                                    window.prevent_default();
                                }
                                gpui_kit::TouchPhase::Moved => {
                                    let mut b = touch_ink.borrow_mut();
                                    if let Some(pan) = b.touch_pan.as_mut() {
                                        let d = e.position - pan.from;
                                        pan.moved |= f32::from(d.x).hypot(f32::from(d.y)) > TAP_SLOP;
                                        pan.trail.push_back((Instant::now(), e.position));
                                        while pan.trail.len() > 2 && pan.trail.front().is_some_and(|(t, _)| t.elapsed() > Duration::from_millis(100)) {
                                            pan.trail.pop_front();
                                        }
                                        let (moved, from) = (pan.moved, pan.view);
                                        if moved {
                                            b.pan_from(from, d);
                                            window.refresh();
                                        }
                                        return;
                                    }
                                    if b.tool_drag(e.position) {
                                        drop(b);
                                        // The eraser rubs out as it goes, under the finger or the Pencil.
                                        let _ = touch_this.update(cx, |this, cx| this.rub_live(false, cx));
                                        window.refresh();
                                    }
                                }
                                gpui_kit::TouchPhase::Ended => {
                                    let pan = touch_ink.borrow_mut().touch_pan.take();
                                    match pan {
                                        Some(pan) if pan.moved => {
                                            // Let go moving: the board is thrown on, unless the touch had stopped first.
                                            let (first, last) = (pan.trail.front().copied(), pan.trail.back().copied());
                                            if let (Some((t0, p0)), Some((t1, p1))) = (first, last) {
                                                let dt = (t1 - t0).as_secs_f32();
                                                if dt > 0.005 && t1.elapsed() < Duration::from_millis(60) {
                                                    let v = [f32::from(p1.x - p0.x) / dt, f32::from(p1.y - p0.y) / dt];
                                                    let speed = v[0].hypot(v[1]).min(6000.0);
                                                    if speed > 150.0 {
                                                        let k = speed / v[0].hypot(v[1]);
                                                        touch_ink.borrow_mut().fling = Some(([v[0] * k, v[1] * k], Instant::now()));
                                                    }
                                                }
                                            }
                                            window.refresh();
                                        }
                                        Some(_) => {
                                            // A tap: handed to the board as the press and release GPUI would have made
                                            // of it, once this event is through, counting a second tap close by.
                                            let at = e.position;
                                            let count = {
                                                let mut b = touch_ink.borrow_mut();
                                                let count = match b.last_tap {
                                                    Some((when, where_, n)) if when.elapsed() < Duration::from_millis(400) && f32::from((at - where_).x).hypot(f32::from((at - where_).y)) < 16.0 => n + 1,
                                                    _ => 1,
                                                };
                                                b.last_tap = Some((Instant::now(), at, count));
                                                count
                                            };
                                            window.defer(cx, move |window, cx| {
                                                let modifiers = gpui_kit::Modifiers::default();
                                                window.dispatch_event(gpui_kit::PlatformInput::MouseDown(MouseDownEvent { button: MouseButton::Left, position: at, modifiers, click_count: count, first_mouse: false }), cx);
                                                window.dispatch_event(gpui_kit::PlatformInput::MouseUp(MouseUpEvent { button: MouseButton::Left, position: at, modifiers, click_count: count }), cx);
                                            });
                                        }
                                        None => {
                                            let _ = touch_this.update(cx, |this, cx| this.tool_up(cx));
                                        }
                                    }
                                }
                                // Taken over, as by a second finger that pans and pinches: what the first had begun
                                // to draw goes, rather than a stray mark staying behind.
                                gpui_kit::TouchPhase::Cancelled => {
                                    let mut b = touch_ink.borrow_mut();
                                    b.touch_pan = None;
                                    let line = b.scribble.clone().filter(|_| b.mark_tool == ERASER);
                                    b.drop_stroke();
                                    drop(b);
                                    // What the eraser took before it was taken over stays taken, as one change.
                                    if let Some(line) = line {
                                        let _ = touch_this.update(cx, |this, cx| this.rub_cancelled(&line, cx));
                                    }
                                    window.refresh();
                                }
                            }
                        });
                        let mut b = ink.borrow_mut();
                        if b.coast() {
                            window.request_animation_frame();
                        }
                        // What floats over the board is sized by it: a new size is drawn once more to fit it.
                        if b.canvas.size != bounds.size {
                            window.request_animation_frame();
                        }
                        b.canvas = bounds;
                        b.dpr = window.scale_factor();
                        b.land_found();
                        b.read_opened();
                        let started = Instant::now();
                        let uploads_before = b.base.uploads() + b.detail.as_ref().map_or(0, |(t, _)| t.uploads());
                        // Before the first stroke: a big board must not start at full resolution.
                        if b.finished.is_empty() {
                            let level = raster_level(b.fit().k, b.dpr);
                            if b.base.level != level {
                                b.base = Tier::new(level);
                            }
                        }
                        b.sweep();
                        b.advance();
                        let v = b.shown();
                        let view = b.visible();
                        let origin = bounds.origin + point(px(-v.x * v.k), px(-v.y * v.k));
                        for image in std::mem::take(&mut b.retired) {
                            let _ = window.drop_image(image);
                        }
                        window.with_content_mask(Some(gpui_kit::ContentMask { bounds }), |window| {
                            let state = &mut *b;
                            let trace = state.trace.clone().map(|(who, marker)| {
                                let (shown, marked) = state.traced_areas(&who);
                                (marker, shown, marked)
                            });
                            // The detail tier replaces the base rather than overlaying it, or
                            // the two copies of each stroke would thicken and blur together.
                            let tier = match &mut state.detail {
                                Some((tier, cover)) if inside(view, *cover) => tier,
                                _ => &mut state.base,
                            };
                            // Faint dots under all the ink: enough to read as a sheet, too little to compete with it.
                            // White paper is plain, as on the presenter: no dots under it.
                            let dot: Hsla = rgb(pal().line).into();
                            let mut gy = bounds.origin.y + px(GRID);
                            while gy < bounds.origin.y + bounds.size.height && !theme::mono() {
                                let mut gx = bounds.origin.x + px(GRID);
                                while gx < bounds.origin.x + bounds.size.width {
                                    window.paint_quad(gpui_kit::fill(Bounds::new(point(gx - px(1.), gy - px(1.)), size(px(2.), px(2.))), dot));
                                    gx += px(GRID);
                                }
                                gy += px(GRID);
                            }
                            // Under everything, from the moment a replay reaches the page.
                            if let Some((image, w, h)) = state.page.clone().filter(|_| state.graph.as_ref().is_some_and(|g| g.underlay().is_some())) {
                                let area = Bounds::new(origin, size(px(w * v.k), px(h * v.k)));
                                // A page lies on the board like paper on a desk.
                                window.paint_drop_shadows(area, gpui_kit::Corners::default(), &theme::shadow(theme::Lift::Sheet));
                                let _ = window.paint_image(area, area, gpui_kit::Corners::default(), image, 0, false);
                            }
                            // Each clip shows its part of the page: the whole picture placed so that part fills the card,
                            // and the rest masked away.
                            for (card, clip) in &state.clips {
                                let src = if clip.src.is_empty() { state.page_src.as_ref() } else { Some(&clip.src) };
                                let Some(Some(image)) = src.and_then(|src| state.clip_images.get(src).cloned()) else { continue };
                                let at = |x: f64, y: f64| origin + point(px(x as f32 * v.k), px(y as f32 * v.k));
                                let card_area = Bounds::new(at(card.x, card.y), size(px(card.w as f32 * v.k), px(card.h as f32 * v.k)));
                                let k = card.w / clip.w;
                                let whole = Bounds::new(at(card.x - clip.x * k, card.y - clip.y * k), size(px((clip.pw * k) as f32 * v.k), px((clip.ph * k) as f32 * v.k)));
                                let mask = card_area.intersect(&bounds);
                                window.with_content_mask(Some(gpui_kit::ContentMask { bounds: mask }), |window| {
                                    let _ = window.paint_image(whole, whole, gpui_kit::Corners::default(), image, 0, false);
                                });
                            }
                            tier.under.paint(window, origin, v.k, Some(bounds));
                            tier.layer.paint(window, origin, v.k, Some(bounds));
                            // A card on its way somewhere: where it was is veiled, so one card is seen moving, and its
                            // picture is where it would land, edged in the accent.
                            if let Some(card) = state.card_drag.as_ref().filter(|(_, from, to)| from != to).and_then(|(id, _, _)| state.clips.iter().find(|(r, _)| &r.id == id)).map(|(r, _)| r.clone()) {
                                let room = 8.0;
                                let at = origin + point(px((card.x - room) as f32 * v.k), px((card.y - room) as f32 * v.k));
                                let mut veil: Hsla = rgb(pal().paper).into();
                                veil.a = 0.8;
                                window.paint_quad(gpui_kit::fill(Bounds::new(at, size(px((card.w + 2.0 * room) as f32 * v.k), px((card.h + 2.0 * room) as f32 * v.k))), veil));
                            }
                            // Near the left edge, the strip that takes the card into the inbox lights up.
                            if let Some((_, _, to)) = state.card_drag.as_ref().filter(|_| state.inbox_ready) {
                                let x = f32::from(origin.x) + to[0] * v.k;
                                let near = x - f32::from(bounds.origin.x) < TRAY_ZONE;
                                let mut tint: Hsla = rgb(pal().accent).into();
                                tint.a = if near { 0.12 } else { 0.04 };
                                window.paint_quad(gpui_kit::fill(Bounds::new(bounds.origin, size(px(TRAY_ZONE), bounds.size.height)), tint));
                                if near {
                                    let mut edge: Hsla = rgb(pal().accent).into();
                                    edge.a = 0.7;
                                    window.paint_quad(gpui_kit::fill(Bounds::new(bounds.origin + point(px(TRAY_ZONE - 2.0), px(0.)), size(px(2.), bounds.size.height)), edge));
                                }
                            }
                            if let Some((card, clip, dx, dy)) = state.card_drag.as_ref().and_then(|(id, from, to)| state.clips.iter().find(|(r, _)| &r.id == id).map(|(r, c)| (r, c, f64::from(to[0] - from[0]), f64::from(to[1] - from[1])))) {
                                let at = |x: f64, y: f64| origin + point(px(x as f32 * v.k), px(y as f32 * v.k));
                                let area = Bounds::new(at(card.x + dx, card.y + dy), size(px(card.w as f32 * v.k), px(card.h as f32 * v.k)));
                                let src = if clip.src.is_empty() { state.page_src.as_ref() } else { Some(&clip.src) };
                                if let Some(Some(image)) = src.and_then(|src| state.clip_images.get(src).cloned()) {
                                    let k = card.w / clip.w;
                                    let whole = Bounds::new(at(card.x + dx - clip.x * k, card.y + dy - clip.y * k), size(px((clip.pw * k) as f32 * v.k), px((clip.ph * k) as f32 * v.k)));
                                    window.with_content_mask(Some(gpui_kit::ContentMask { bounds: area.intersect(&bounds) }), |window| {
                                        let _ = window.paint_image(whole, whole, gpui_kit::Corners::default(), image, 0, false);
                                    });
                                }
                                let mut edge: Hsla = rgb(pal().accent).into();
                                edge.a = 0.9;
                                window.paint_quad(gpui_kit::outline(area, edge, gpui_kit::BorderStyle::Solid));
                            }
                            // Ink is already on textures, so tracing someone veils the board and paints
                            // their parts again on top, which costs next to nothing to turn on and off.
                            if let Some((tone, shown, marked)) = trace {
                                let on_screen = |area: &[f32; 4]| Bounds::new(origin + point(px(area[0] * v.k), px(area[1] * v.k)), size(px(area[2] * v.k), px(area[3] * v.k)));
                                let mut veil: Hsla = rgb(pal().paper).into();
                                veil.a = TRACE_VEIL;
                                window.paint_quad(gpui_kit::fill(bounds, veil));
                                let mut mark: Hsla = rgb(tone).into();
                                mark.a = TRACE_MARK;
                                for area in &marked {
                                    // The same highlighter the board's own marks use.
                                    let middle = area[1] + area[3] / 2.0;
                                    let band = marker(&[[area[0], middle], [area[0] + area[2], middle]], area[3], 0.0, &mut Rng::new("trace"));
                                    let shape = outline(&band, 1.0);
                                    let mut pb = fill_builder();
                                    let at = |p: &Pt| origin + point(px(p[0] * v.k), px(p[1] * v.k));
                                    if let Some(first) = shape.first() {
                                        pb.move_to(at(first));
                                        shape[1..].iter().for_each(|p| pb.line_to(at(p)));
                                        pb.close();
                                    }
                                    if let Ok(path) = pb.build() {
                                        window.paint_path(path, Background::from(mark));
                                    }
                                }
                                for area in &shown {
                                    let patch = on_screen(area);
                                    window.with_content_mask(Some(gpui_kit::ContentMask { bounds: patch }), |window| {
                                        tier.under.paint(window, origin, v.k, Some(patch));
                                        tier.layer.paint(window, origin, v.k, Some(patch));
                                    });
                                }
                            }
                            // What an edit of the transcript touches: a soft band of the accent under each, breathing while the
                            // model redraws it.
                            if let Some((ids, pulse)) = &state.glow {
                                let mut mark: Hsla = rgb(pal().accent).into();
                                mark.a = if *pulse {
                                    window.request_animation_frame();
                                    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs_f32();
                                    0.16 + 0.14 * (t * std::f32::consts::TAU / 1.4).sin().abs()
                                } else {
                                    0.2
                                };
                                for area in state.node_areas(ids) {
                                    let middle = area[1] + area[3] / 2.0;
                                    let band = marker(&[[area[0], middle], [area[0] + area[2], middle]], area[3], 0.0, &mut Rng::new("edit"));
                                    let shape = outline(&band, 1.0);
                                    let mut pb = fill_builder();
                                    let at = |p: &Pt| origin + point(px(p[0] * v.k), px(p[1] * v.k));
                                    if let Some(first) = shape.first() {
                                        pb.move_to(at(first));
                                        shape[1..].iter().for_each(|p| pb.line_to(at(p)));
                                        pb.close();
                                    }
                                    if let Ok(path) = pb.build() {
                                        window.paint_path(path, Background::from(mark));
                                    }
                                }
                            }
                            // On the iPad: what the circles caught, tinted in the accent one after another, and the circles
                            // themselves dashed, the last closing with a short settle.
                            if on_ipad {
                                ipad::paint_circles(&b, origin, v.k, window);
                            }
                            // The circles, in the accent's ink: an aid for pointing, never part of the board.
                            for shape in b.loops.iter().chain(b.drawing.iter()).filter(|_| !on_ipad) {
                                let mut pb = PathBuilder::stroke(px(2.5));
                                let at = |p: &[f32; 2]| origin + point(px(p[0] * v.k), px(p[1] * v.k));
                                if let Some(first) = shape.first() {
                                    pb.move_to(at(first));
                                    shape[1..].iter().for_each(|p| pb.line_to(at(p)));
                                    if b.drawing.as_ref() != Some(shape) {
                                        pb.close();
                                    }
                                }
                                if let Ok(path) = pb.build() {
                                    let mut ink: Hsla = rgb(pal().accent).into();
                                    ink.a = 0.8;
                                    window.paint_path(path, Background::from(ink));
                                }
                            }
                            // The box being cut, and where the selected clip was cut from when its page is under the board.
                            let source = b.selected.as_ref().and_then(|id| b.clips.iter().find(|(r, _)| &r.id == id)).map(|(_, c)| c).filter(|c| c.src.is_empty() || b.page_src.as_ref() == Some(&c.src)).map(|c| ([c.x as f32, c.y as f32], [(c.x + c.w) as f32, (c.y + c.h) as f32]));
                            for (from, to) in b.crop.iter().chain(source.iter()) {
                                let (x0, y0) = (from[0].min(to[0]), from[1].min(to[1]));
                                let (x1, y1) = (from[0].max(to[0]), from[1].max(to[1]));
                                let area = Bounds::new(origin + point(px(x0 * v.k), px(y0 * v.k)), size(px((x1 - x0) * v.k), px((y1 - y0) * v.k)));
                                let mut tint: Hsla = rgb(pal().accent).into();
                                tint.a = 0.12;
                                let mut edge: Hsla = rgb(pal().accent).into();
                                edge.a = 0.9;
                                window.paint_quad(gpui_kit::fill(area, tint).border_widths(px(2.)).border_color(edge));
                            }
                            // The line being drawn, in its tool's colour, until it joins the board: the very shape it
                            // will have there (pen::hand), so lifting the pen changes nothing.
                            if let Some(line) = b.scribble.as_ref().filter(|l| l.len() > 1) {
                                let at = |p: &[f32; 2]| origin + point(px(p[0] * v.k), px(p[1] * v.k));
                                let (pb, color, alpha) = if b.mark_tool == ERASER {
                                    // Only the eraser's tip, where it rubs now: what it passed over is already gone,
                                    // so no grey trail is left to wait for the pen to lift.
                                    (eraser_band(&line[line.len() - 2..], b.erase_part.unwrap_or(ERASER_W), |p| at(p)), 0x8a_8a_8a, 0.3)
                                } else {
                                    let (color, alpha, width) = b.mark_look.map_or_else(|| annotation_look(b.mark_tool), |l| (l.color, l.alpha, l.width));
                                    let shape = outline(&alcyo_board::pen::hand(line, width, !alcyo_board::graph::is_pen(b.mark_tool)), 1.0);
                                    let mut pb = fill_builder();
                                    if let Some(first) = shape.first() {
                                        pb.move_to(at(first));
                                        shape[1..].iter().for_each(|p| pb.line_to(at(p)));
                                        pb.close();
                                    }
                                    (pb, color, alpha)
                                };
                                if let Ok(path) = pb.build() {
                                    let mut ink: Hsla = rgb(pal().ink(color)).into();
                                    ink.a = alpha;
                                    window.paint_path(path, Background::from(ink));
                                }
                            }
                            // A replay's hand at work: the strokes as far as they have got, or what is left of those
                            // the eraser is taking, and over them the eraser's pass, as grey as it was under the hand.
                            for (shape, tone, alpha) in &b.hand_ink {
                                let mut pb = fill_builder();
                                let at = |p: &Pt| origin + point(px(p[0] * v.k), px(p[1] * v.k));
                                if let Some(first) = shape.first() {
                                    pb.move_to(at(first));
                                    shape[1..].iter().for_each(|p| pb.line_to(at(p)));
                                    pb.close();
                                }
                                if let Ok(path) = pb.build() {
                                    let mut ink: Hsla = rgb(pal().ink(*tone)).into();
                                    ink.a = *alpha;
                                    window.paint_path(path, Background::from(ink));
                                }
                            }
                            if let Some((line, left)) = b.hand_rub.as_ref().filter(|(l, _)| !l.is_empty()) {
                                let at = |p: &[f32; 2]| origin + point(px(p[0] * v.k), px(p[1] * v.k));
                                if let Ok(path) = eraser_band(line, ERASER_W, |p| at(p)).build() {
                                    let mut ink: Hsla = rgb(pal().ink(0x8a_8a_8a)).into();
                                    ink.a = 0.3 * left;
                                    window.paint_path(path, Background::from(ink));
                                }
                            }
                            // Ink making room for a new line, on its way to where it now belongs.
                            if let Some(left) = b.slide_left() {
                                for (stroke, from) in &b.sliding {
                                    let (dx, dy) = (from[0] * left, from[1] * left);
                                    let mut pb = fill_builder();
                                    let at = |p: &Pt| origin + point(px((p[0] + dx) * v.k), px((p[1] + dy) * v.k));
                                    if let Some(first) = stroke.shape.first() {
                                        pb.move_to(at(first));
                                        stroke.shape[1..].iter().for_each(|p| pb.line_to(at(p)));
                                        pb.close();
                                    }
                                    if let Ok(path) = pb.build() {
                                        window.paint_path(path, Background::from(color(stroke.style)));
                                    }
                                }
                            }
                            if let Some(front) = b.queue.front().filter(|_| b.live > 0.0) {
                                let shape = outline(&front.inked, b.live);
                                let mut pb = fill_builder();
                                if let Some(first) = shape.first() {
                                    let at = |p: &Pt| origin + point(px(p[0] * v.k), px(p[1] * v.k));
                                    pb.move_to(at(first));
                                    for p in &shape[1..] {
                                        pb.line_to(at(p));
                                    }
                                    pb.close();
                                }
                                if let Ok(path) = pb.build() {
                                    window.paint_path(path, Background::from(color(front.style)));
                                }
                            }
                        });
                        b.note_frame(started.elapsed(), uploads_before);
                    },
                )
                .size_full(),
            );
        let speakers = self.live.speakers();
        self.ink.borrow_mut().trace = self.traced_speaker().map(|who| (who.clone(), speaker_marker(&speakers, who)));
        // What a line's menu, its editing or the lines picked drew, and what is being redrawn, glows on the board, on the
        // desktop as on the iPad; folded away, the row that opens its list does (Ink::node_areas). None with nothing
        // open, so the board is not searched then.
        // With the transcript put away on the desktop, nothing glows for it.
        // Else what search found on the board, a moment.
        let edited = if crate::platform::ipad_layout() || self.transcript_shown() { self.edit_glow() } else { None };
        {
            let mut ink = self.ink.borrow_mut();
            let found = ink.found_glow();
            ink.glow = edited.or(found);
        }
        let below = self.board_covered_from(window);
        let toolbar = {
            let ink = self.ink.borrow();
            ink.toolbar_at(below).zip(ink.selected.clone())
        };
        let mut label_card = None;
        if let Some(((x, y), id)) = toolbar.filter(|_| self.editable()) {
            let has_text = self.live.graph.nodes.iter().find(|n| n.id == id).is_some_and(|n| !n.rows().is_empty());
            let fixed = self.live.graph.nodes.iter().find(|n| n.id == id).is_some_and(|n| n.kind == Kind::Region);
            let editing = self.ink.borrow().editing;
            let raised = self.live.graph.nodes.iter().find(|n| n.id == id).and_then(|n| by_of_node(n)).map(str::to_string);
            let opens = self.live.graph.nodes.iter().find(|n| n.id == id).and_then(|n| n.opens()).map(str::to_string);
            let takes = self.live.graph.nodes.iter().find(|n| n.id == id).is_some_and(takes_formula);
            // On a narrow board the actions take a second row, under the marks ([`bar_rows`]).
            let (bar_w, rows) = self.ink.borrow().bar_shape(&id);
            let unit_now = self.ink.borrow().mark_unit;
            let active: Vec<String> = self
                .ink
                .borrow()
                .graph
                .as_ref()
                .and_then(|g| g.nodes.iter().find(|n| n.id == id))
                .map_or(vec![], |n| n.marks.clone());
            let marks = div()
                    .id("marks")
                    .absolute()
                    .left(px(x))
                    .top(px(y))
                    .when(rows == 1 || editing, |d| d.h(px(TOOLBAR_H)))
                    .when(rows > 1 && !editing, |d| d.w(px(bar_w)).flex_wrap().py_1())
                    .flex()
                    .items_center()
                    .gap_1()
                    .px_1()
                    .rounded(px(3.))
                    .border_1()
                    .border_color(rgb(pal().raised_line))
                    .bg(rgb(pal().raised))
                    .shadow(theme::shadow(theme::Lift::Float))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_mouse_up(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .when(editing && !crate::platform::ipad_layout(), |d| d.child(div().w(px(TOOLBAR_W_EDITING - 16.0)).child(crate::scribble::field(&self.label_input, Input::new(&self.label_input).small()))))
                    // On the iPad the words being written are a card of their own, as the circle's card is: a roomy
                    // field and a check that puts them on the board, as the keyboard's return does.
                    .when(editing && crate::platform::ipad_layout(), |d| {
                        let (left, right) = bar_span(f32::from(self.ink.borrow().canvas.size.width), self.ink.borrow().insets, true);
                        let (card, field) = ipad_edit_card(right - left + 16.0);
                        d.h(px(IPAD_EDIT_H))
                            .w(px(card))
                            .gap(px(IPAD_EDIT_GAP))
                            .pl(px(IPAD_EDIT_PAD_L))
                            .pr(px(IPAD_EDIT_PAD_R))
                            .rounded(px(18.))
                            .border_color(rgb(pal().line))
                            .bg(rgb(pal().surface))
                            .shadow(theme::shadow(theme::Lift::Sheet))
                            .child(div().w(px(field)).flex_none().overflow_hidden().text_size(px(16.)).child(crate::scribble::field(&self.label_input, Input::new(&self.label_input).appearance(false))))
                            .child(
                                div()
                                    .id("ipad-label-done")
                                    .flex_none()
                                    .size(px(IPAD_EDIT_CHECK))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .rounded_full()
                                    .bg(rgb(pal().accent))
                                    .text_color(rgb(0xff_ff_ff))
                                    .cursor_pointer()
                                    .active(|d| d.opacity(0.8))
                                    .child(icon("ipad/check").size(px(18.)))
                                    .on_click(cx.listener(|this, _, window, cx| this.finish_label(true, window, cx))),
                            )
                    })
                    // A document's card opens its pages, as a double click on it does.
                    .when_some(opens.filter(|_| !editing), |d, doc| {
                        d.child(
                            Quiet::new("open-document")
                                .label(t("open"))
                                .tooltip(t("open-the-document-s-pages"))
                                .on_click(cx.listener(move |this, _, _, cx| this.open_document(&doc, cx))),
                        )
                    })
                    .when_some(raised.clone().filter(|_| !editing), |d, who| {
                        let (speakers, source) = (self.live.speakers(), id.clone());
                        d.child(
                            div()
                                .id("raised-by")
                                .flex()
                                .items_center()
                                .gap_1()
                                .px_1()
                                .rounded_sm()
                                .cursor_pointer()
                                .text_small()
                                .child(speaker_badge(&speakers, &who))
                                .child(div().max_w(px(70.)).overflow_hidden().whitespace_nowrap().child(who))
                                .on_click(cx.listener(move |this, _, _, cx| this.jump_to_source(&source, cx))),
                        )
                    })
                    .when(has_text && !editing, |d| {
                        let units = [(MarkUnit::Word, "unit-word", t("word")), (MarkUnit::Sentence, "unit-sentence", t("sentence")), (MarkUnit::Block, "unit-block", t("block"))];
                        d.children(units.into_iter().map(|(unit, name, label)| {
                            let chooser = self.ink.clone();
                            div()
                                .id(name)
                                .px_2()
                                .py_1()
                                .rounded_sm()
                                .cursor_pointer()
                                .text_small()
                                .border_1()
                                .border_color(rgb(pal().line))
                                .when(unit_now == unit, |d| d.bg(rgb(pal().selected)))
                                .child(label)
                                .on_click(cx.listener(move |_, _, _, cx| {
                                    chooser.borrow_mut().mark_unit = unit;
                                    cx.notify();
                                }))
                        }))
                    })
                    .children(MARKS.iter().filter(|_| !editing).map(|(mark, english)| {
                        let on = active.iter().any(|m| m == mark);
                        let id = id.clone();
                        let label = if crate::i18n::chinese() { *mark } else { *english };
                        div()
                            .id(*mark)
                            .px_2()
                            .py_1()
                            .rounded_sm()
                            .cursor_pointer()
                            .text_ui()
                            .when(on, |d| d.bg(rgb(pal().strong)).text_color(rgb(pal().on_strong)))
                            .child(label)
                            .on_click(cx.listener(move |this, _, _, cx| this.mark(&id, mark, cx)))
                    }))
                    // Imported text stays as it was printed, so only what was written can change.
                    .when(!fixed && !editing, |d| {
                        let (rewrite, removed, under) = (id.clone(), id.clone(), id.clone());
                        // Together, kept on one row: the formula named, apart from Remove; on a second row of their own
                        // where the board is narrow, with no separator before them.
                        d.child(
                            div()
                                .flex()
                                .flex_none()
                                .items_center()
                                .gap_1()
                                .when(rows == 1, |d| d.child(Separator::vertical().h(px(18.))))
                                .when(takes, |d| {
                                    d.child(Quiet::new("add-formula").label(t("formula")).h(px(32.)).min_w(px(64.)).tooltip(t("add-a-formula")).on_click(cx.listener(move |this, _, window, cx| this.start_formula(&under, window, cx))))
                                        .child(Separator::vertical().h(px(18.)))
                                })
                                .child(icon_button("rewrite", "pencil", t("change-the-words")).on_click(cx.listener(move |this, _, window, cx| this.start_label(&rewrite, window, cx))))
                                .child(icon_button("remove", "trash", t("remove-with-what-hangs-under")).on_click(cx.listener(move |this, _, _, cx| this.remove(&removed, cx)))),
                        )
                    });
            // On the iPad the bar, and the card being written in, go over the transcript's sheet and the newest line,
            // which they keep above where there is room ([`Ink::toolbar_at`]): never hidden by them, as the circle's
            // card is not.
            if crate::platform::ipad_layout() {
                let origin = self.ink.borrow().canvas.origin;
                label_card = Some(div().absolute().left(origin.x).top(origin.y).child(marks.occlude()).into_any_element());
            } else {
                board = board.child(marks);
            }
        }
        let editable = self.editable();
        let (page, pages) = (self.live.page(), self.live.pages());
        let save_label: String = match &self.save {
            _ if self.store.is_none() => t("sample-not-saved").into(),
            // The replay controls say so already.
            _ if self.replay.is_some() => String::new(),
            _ if !editable => t("view-only").into(),
            // Saving is the normal case and takes a moment, so only a failure is worth a word.
            SaveState::Idle | SaveState::Dirty | SaveState::Saving | SaveState::Saved => String::new(),
            SaveState::Failed(_) => t("not-saved").into(),
        };
        // Pages and dialogs cover the board; the side keeps the transcript, the summary and the speakers beside it.
        let side_panel = if self.panel.beside_board() { self.panel } else { Panel::Transcript };
        let side_shown = self.side_shown();
        let sidebar_shown = self.sidebar_shown(window);
        // The tool bar floats over the lower edge and the offers over the upper corner: the board is fitted between them.
        // On the iPad the board fills the screen, and what floats over it is set out in ipad.rs.
        let ipad = crate::platform::ipad_layout();
        let insets = if ipad { self.ipad_insets(window) } else { [BOARD_MARGIN, BOARD_MARGIN + 16.0, BOARD_MARGIN, BOARD_MARGIN + TOOLS_H + TOOLS_GAP] };
        self.ink.borrow_mut().set_insets(insets);
        let recording = self.pipeline.listening();
        let recorded = self.recorded();
        // Whether what was said has reached the board: the question to answer at a glance.
        let spoken_lines = || self.live.lines.iter().enumerate().filter(|(_, l)| !l["manual"].as_bool().unwrap_or(false));
        let waiting = spoken_lines().filter(|(_, l)| l["ms"].is_null() && !l["failed"].as_bool().unwrap_or(false)).count();
        // More waiting shows at once; fewer, or none, once it has lasted: a line drawn as the next arrives would
        // otherwise make the status come and go, and "· 1 queued" blink, many times a second.
        let waiting = self.waiting_shown.update(waiting, Instant::now(), |shown, now| now > shown);
        let not_drawn = not_drawn_lines(&self.live.lines);
        let mono = |text: String| div().font_family(theme::MONO).text_small().whitespace_nowrap().child(text);
        // What floats over the board: a surface with an edge and a little shadow under it.
        // On the iPad, the same glass as the rest of what floats there.
        let float = || {
            if ipad {
                ipad::glass(div().occlude().flex().items_center().rounded(px(16.)), false)
            } else {
                div().occlude().flex().items_center().bg(rgb(pal().raised)).border_1().border_color(rgb(pal().raised_line)).rounded(px(3.)).shadow(theme::shadow(theme::Lift::Float))
            }
        };
        // A word on how things stand, with a dot in the colour of how much it matters.
        // While something is under way (the model starting, the board being drawn) its dot pulses.
        let chip = |text: String, tone: u32, busy: bool| {
            div()
                .flex()
                .items_center()
                .gap(px(theme::space::S))
                .h(px(22.))
                .px(px(theme::space::S))
                .rounded(px(2.))
                .text_small()
                .whitespace_nowrap()
                .child(div().size(px(6.)).flex_none().rounded_full().bg(rgb(tone)).map(|d| if busy { d.with_animation("status-busy", motion::pulse(), |d, t| d.opacity(t)).into_any_element() } else { d.into_any_element() }))
                .child(div().text_color(rgb(if tone == pal().faint { pal().muted } else { tone })).child(text))
        };
        let (state_text, state_color, state_line) = match () {
            // The replay controls and the label beside it say these.
            _ if self.replay.is_some() || !editable => (String::new(), pal().faint, None),
            // An import says how it stands in its own chip, in the tint: not "Drawing" in red, which reads as listening.
            _ if self.open_import().is_some() => (String::new(), pal().faint, None),
            // With no board model, choosing one comes before the lines it could not draw: they wait for it.
            _ if self.needs_model => (t("choose-a-board-model").to_string(), pal().warning, None),
            // A start that failed is what the lines wait on, so it is said first, and opens the model's settings.
            _ if self.status == ModelStatus::Failed => (t("board-model-did-not-start").to_string(), pal().danger, None),
            _ if !not_drawn.is_empty() => (ta!("not-drawn-count-show", n = not_drawn.len()), pal().danger, not_drawn.last().copied()),
            _ if waiting > 0 && self.preparing.is_some() => (ta!("count-waiting-for-the-model", n = waiting), pal().warning, None),
            _ if waiting > 1 => (ta!("drawing-count-waiting", n = waiting - 1), pal().recording, None),
            _ if waiting == 1 => (t("drawing-2").to_string(), pal().recording, None),
            // Listening shows in the red clock beside it, and a ready board needs no word.
            _ => (self.status.text().unwrap_or_default().to_string(), pal().faint, None),
        };
        let started = self.live.created_at().map(local_time).filter(|t| !t.is_empty()).map(|t| t.rsplit(' ').next().unwrap_or_default().to_string());
        // The title bar: the meeting on the left, with how it stands, and what is done with the whole of it on the right.
        // A page that covers the board, Meetings or Settings, is named in the bar instead of the meeting under it,
        // and the commands for that meeting step aside until the board is back.
        let on_page = self.live.graph.underlay().is_some();
        let has_clips = self.live.graph.nodes.iter().any(|n| n.kind == Kind::Clip);
        // How much of the dock fits under this board: the tools, the zoom and the boards, each giving way in turn.
        let tool_count = 1 + usize::from(on_page) + usize::from(on_page || has_clips);
        let dock = dock_plan(f32::from(self.ink.borrow().canvas.size.width), tool_count, editable);
        // While it listens the clock is on the listen button, when the button has room for it.
        let clock_on_button = editable && dock.mic != Mic::Dot;
        let page_open = match self.panel {
            Panel::Library => Some(t("meetings")),
            Panel::Settings => Some(t("settings")),
            _ => None,
        };
        let scene_tag = if page_open.is_none() { self.scene_tag() } else { None };
        let meeting_side = div()
            .flex()
            .items_center()
            .gap_3()
            .min_w_0()
            .child(
                div().on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()).child(
                    icon_button("sidebar-toggle", if sidebar_shown { "panel-left-close" } else { "panel-left-open" }, self.keys.tip(Action::Sidebar, t("meetings-and-settings")))
                        .on_click(cx.listener(|this, _, window, cx| this.toggle_sidebar(window, cx))),
                ),
            )
            .map(|d| {
                if let Some(page) = page_open {
                    d.child(div().text_title().font_weight(gpui_kit::FontWeight::MEDIUM).child(page))
                } else if self.editing_title {
                    d.child(div().w(px(280.)).on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()).child(crate::scribble::field(&self.title_input, Input::new(&self.title_input).small())))
                } else {
                    d.child(
                        div()
                            .id("meeting-title")
                            .max_w(px(320.))
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .text_title()
                            .when(editable, |d| d.cursor_pointer().hover(|d| d.text_color(rgb(pal().muted))))
                            .child(shown_title(self.live.title()))
                            .when_some(
                                match (&started, editable) {
                                    (Some(started), true) => Some(format!("{} · {}", ta!("started-at-time", time = started.to_string()), t("click-to-rename"))),
                                    (Some(started), false) => Some(ta!("started-at-time", time = started.to_string())),
                                    (None, true) => Some(t("click-to-rename-2").to_string()),
                                    (None, false) => None,
                                },
                                |d, tip| d.tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx)),
                            )
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(cx.listener(|this, _, window, cx| this.edit_title(window, cx))),
                    )
                }
            })
            // A recording being imported: how far, beside the title (round 8, desktop).
            .when_some(self.open_import().filter(|j| !j.parts.is_empty() || j.mode == crate::import_audio::Mode::DrawWhileImporting).filter(|_| page_open.is_none()).map(|j| (j.percent(), j.heard_all && j.parts.is_empty())), |d, (pct, drawing)| {
                let mut edge: gpui_kit::Hsla = rgb(pal().accent).into();
                edge.a = 0.4;
                d.child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap(px(7.))
                        .h(px(26.))
                        .px(px(9.))
                        .border_1()
                        .border_color(edge)
                        .rounded(px(2.))
                        .text_size(px(12.))
                        .text_color(rgb(pal().accent))
                        .whitespace_nowrap()
                        .child(import_ui::spin_ring(pct as f32 / 100.0, 14., 2.5, true))
                        .child(if drawing { t("imp-drawing-board").to_string() } else { ta!("imp-importing-pct", pct = pct) }),
                )
            })
            // On a document's page: where it was opened from, the document, and which page of it.
            .when_some(self.live.document_of(self.live.page()).filter(|_| page_open.is_none()), |d, (doc, name)| {
                let pages = self.live.document_pages(&doc);
                let at = pages.iter().position(|&p| p == self.live.page()).map_or(1, |i| i + 1);
                let from = self.trail.as_ref().filter(|(_, opened)| *opened == doc).map(|(from, _)| *from);
                let crumb = |d: gpui_kit::Div| d.child(icon("chevron-right").size(px(10.)).text_color(rgb(pal().faint)));
                d.gap_2()
                    .when_some(from, |d, from| {
                        crumb(d).child(
                            div()
                                .id("crumb-back")
                                .text_ui()
                                .text_color(rgb(pal().muted))
                                .cursor_pointer()
                                .hover(|d| d.text_color(rgb(pal().text)))
                                .child(ta!("board-number", n = from + 1))
                                .tooltip(|window, cx| Tooltip::new(t("back-to-the-board-it")).build(window, cx))
                                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                .on_click(cx.listener(|this, _, _, cx| this.leave_document(cx))),
                        )
                    })
                    .map(crumb)
                    .child(div().max_w(px(220.)).overflow_hidden().whitespace_nowrap().text_ellipsis().text_ui().child(name))
                    .child(div().font_family(theme::MONO).text_meta().text_color(rgb(pal().faint)).child(format!("{at}/{}", pages.len())))
            })
            .when(((recording && !(clock_on_button && page_open.is_none())) || (!recording && !recorded.is_zero() && page_open.is_none())) && self.open_import().is_none(), |d| {
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .text_color(rgb(if recording { pal().recording } else { pal().faint }))
                        // A red dot while it listens; a grey square for the time already recorded.
                        .child(div().size(px(8.)).flex_none().map(|d| if recording { d.rounded_full().bg(rgb(pal().recording)) } else { d.bg(rgb(pal().faint)) }))
                        .child(mono(clock(recorded.as_secs_f64() * 1000.0))),
                )
            })
            // The meeting's scene, quiet beside the clock: chosen when the meeting was made, and not changed in it.
            .when_some(scene_tag, |d, tag| d.child(tag))
            .when(!state_text.is_empty(), |d| d.child(
                // Each new word fades in over the last, keyed by what it says.
                chip(state_text.clone(), state_color, waiting > 0 || matches!(self.status, ModelStatus::Starting | ModelStatus::Loading))
                    .id("board-state")
                    .when(state_line.is_some() || self.needs_model || self.status == ModelStatus::Failed, |d| d.cursor_pointer().hover(|d| d.bg(rgb(pal().hover))))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(line) = state_line {
                            this.panel = Panel::Transcript;
                            this.transcript_open = true;
                            this.jumped_line = Some((line, Instant::now()));
                        } else if this.needs_model || this.status == ModelStatus::Failed {
                            this.panel = Panel::Settings;
                            this.settings_tab = SettingsTab::Model;
                        }
                        cx.notify();
                    }))
                    .with_animation(gpui_kit::ElementId::Name(format!("board-state-{state_text}").into()), motion::ease(motion::BASE), |d, t| d.opacity(t)),
            ))
            .when_some(self.tidying_text(), |d, text| {
                d.child(chip(text, pal().accent, true)).child(
                    div().on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()).child(
                        Button::new("tidy-cancel").small().ghost().label(t("cancel")).on_click(cx.listener(|this, _, _, cx| this.cancel_tidy(cx))),
                    ),
                )
            })
            // A tidy done by rule alone: said briefly, with the rest behind Details (under the title bar, as
            // information), and put away with x. As the iPad's status pill says it (TestFlight 0.36.1, item 1).
            .when_some(self.tidied_by_rule.filter(|_| self.tidying.is_none()), |d, open| {
                d.child(chip(format!("\u{2713} {}", self.tidy_said.text()), pal().muted, false)).child(
                    div()
                        .flex()
                        .items_center()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child(Quiet::new("tidied-details").icon(if open { "chevron-up" } else { "chevron-down" }, 12.).label(t("tidy-details")).on_click(cx.listener(|this, _, _, cx| {
                            this.tidied_by_rule = this.tidied_by_rule.map(|open| !open);
                            cx.notify();
                        })))
                        .child(icon_button("tidied-dismiss", "x", t("dismiss")).on_click(cx.listener(|this, _, _, cx| {
                            this.tidied_by_rule = None;
                            cx.notify();
                        }))),
                )
            })
            .when(!save_label.is_empty(), |d| {
                // A meeting that is not on disk is the one state here that must not go unseen.
                let failed = matches!(self.save, SaveState::Failed(_));
                d.child(chip(save_label, if failed { pal().danger } else { pal().faint }, false))
            });
        // A command in the title bar, by name: there are few enough of them to say what they are.
        let bar_button = |id: &'static str, icon_name: &'static str, label: &'static str| {
            Quiet::new(id).icon(icon_name, 14.).label(label)
        };
        let open_side = div()
            .flex()
            .items_center()
            .gap_1()
            .pr_2()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            // The update, from its offer to the restart, in one place: a narrow window cuts its words short rather
            // than the buttons beside it.
            .when_some(update_chip(&self.update, self.update_install_failed), |d, (label, action)| {
                // Under way: words, not a button greyed out, plain enough to read and nothing to press.
                if action == ChipAction::Wait {
                    return d.child(div().flex_shrink(1.).min_w_0().max_w(px(200.)).overflow_hidden().whitespace_nowrap().text_ellipsis().px_2().text_small().text_color(rgb(pal().muted)).child(label));
                }
                let chip = Quiet::new("update-chip").outline().label(label);
                let chip = match action {
                    ChipAction::Wait => chip,
                    ChipAction::Details => chip.tooltip(t("update-failed-tip").to_string()).on_click(cx.listener(|this, _, _, cx| {
                        this.panel = Panel::Settings;
                        this.settings_tab = SettingsTab::About;
                        cx.notify();
                    })),
                    // Each acts only from the state it was offered in, so a late click cannot start or restart twice.
                    ChipAction::Install => chip.on_click(cx.listener(|this, _, _, cx| this.install_update(cx))),
                    ChipAction::Restart => chip.on_click(cx.listener(|this, _, _, cx| {
                        if matches!(this.update, UpdateState::ReadyToRestart(_)) {
                            this.restart(cx);
                        }
                    })),
                };
                d.child(div().flex_shrink(1.).min_w_0().max_w(px(200.)).overflow_hidden().whitespace_nowrap().child(chip))
            })
            .when(page_open.is_none(), |d| {
                d.child(
                    bar_button("replay", "rotate-ccw", if self.replay.is_some() { t("exit-replay") } else { t("replay") })
                        .tooltip(if self.replay.is_some() { t("exit-replay-esc").to_string() } else { self.keys.tip(Action::Replay, t("watch-the-board-grow-again")) })
                        .selected(self.replay.is_some())
                        .disabled(!self.live.can_replay() && self.replay.is_none())
                        .on_click(cx.listener(|this, _, window, cx| {
                            if this.replay.is_some() {
                                this.exit_replay(cx);
                            } else {
                                this.start_replay(window, cx);
                            }
                        })),
                )
                .child(
                    bar_button("share", "broadcast", t("share"))
                        .tooltip(if self.sharing.is_some() { t("share-on") } else { t("share-tip") })
                        .selected(self.panel == Panel::Share || self.sharing.is_some())
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_panel(Panel::Share, cx))),
                )
                .child(bar_button("export", "download", t("export")).selected(self.panel == Panel::Export).on_click(cx.listener(|this, _, _, cx| this.toggle_panel(Panel::Export, cx))))
                // The floating window, over other apps while the meeting runs (float.rs).
                .child(
                    icon_button("float-toggle", "float", self.keys.tip(Action::Float, t("float-show")))
                        .selected(self.float.window.is_some())
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_float(cx))),
                )
                .child(Separator::vertical().h(px(18.)).mx_1())
                .child(
                    icon_button("side-toggle", if side_shown { "panel-right-close" } else { "panel-right-open" }, t("transcript-summary-and-speakers"))
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_side(cx))),
                )
            });
        let window_bar = title_bar().child(meeting_side).child(open_side);

        // The tools that work on the board float over its lower edge: listening first, then pointing and putting right.
        let (circling, circled, cropping, marking, mark_tool) = {
            let ink = self.ink.borrow();
            (ink.circling, ink.pointed.len(), ink.cropping, ink.marking, ink.mark_tool)
        };
        let named = dock.named;
        let tool_h = px(TOOLS_H - 12.0);
        let tool_icon = |id: &'static str, name: &'static str, tooltip: String| Quiet::new(id).icon(name, 16.).square(tool_h).tooltip(tooltip);
        // A key as it is printed on the keyboard.
        let keycap = |text: String| div().flex().items_center().h(px(18.)).px(px(5.)).border_1().rounded(px(2.)).font_family(theme::MONO).text_meta().child(text);
        // The colours of the marker, in a small bar of their own just above the tools while marking.
        let swatches = (editable && marking).then(|| {
            float().id("mark-colours").h(px(32.)).px(px(theme::space::S)).gap(px(4.)).children(["yellow", "green", "pink", "pen"].iter().map(|&tool| {
                let (color, alpha, _) = annotation_look(tool);
                // As it marks the paper, not as the dark theme turns colours for its bar; a dark ink there gets an edge.
                let mut fill: Hsla = rgb(theme::board().ink(color)).into();
                fill.a = if tool == "pen" { 1.0 } else { (alpha * 1.6).min(1.0) };
                let edge = (tool == "pen" && ipad_rail::needs_edge(theme::board().ink(color), pal().paper)).then(|| rgb(pal().muted));
                let on = tool == mark_tool;
                div()
                    .id(gpui_kit::ElementId::Name(format!("mark-{tool}").into()))
                    .size(px(22.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .cursor_pointer()
                    .when(on, |d| d.border_2().border_color(rgb(pal().text)))
                    .child(div().size(px(if tool == "pen" { 8. } else { 14. })).rounded_full().bg(fill).when_some(edge, |d, edge| d.border_1().border_color(edge)))
                    .tooltip(move |window, cx| Tooltip::new(mark_tool_name(tool)).build(window, cx))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let mut ink = this.ink.borrow_mut();
                        ink.mark_tool = tool;
                        ink.mark_look = None;
                        cx.notify();
                    }))
                        }))
            .child(div().w(px(1.)).h(px(18.)).mx(px(2.)).bg(rgb(pal().line)))
            // The eraser takes away whatever hand marks it is dragged across.
            .child(
                div()
                    .id("mark-eraser")
                    .size(px(22.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .cursor_pointer()
                    .when(mark_tool == ERASER, |d| d.border_2().border_color(rgb(pal().text)))
                    .child(icon("eraser").size(px(13.)))
                    .tooltip(|window, cx| Tooltip::new(t("eraser-drag-across-hand-marks")).build(window, cx))
                    .on_click(cx.listener(|this, _, _, cx| {
                        let mut ink = this.ink.borrow_mut();
                        ink.mark_tool = ERASER;
                        ink.erase_part = None;
                        cx.notify();
                    })),
            )
        });
        // How red the listen button is: it glides from ink as listening starts and back as it stops.
        if self.listen_flip.0 != listening {
            self.listen_flip = (listening, Some(Instant::now()));
        }
        let red = {
            let done = self.listen_flip.1.map_or(1., |at| at.elapsed().as_secs_f32() / 0.24).min(1.);
            let done = if cx.reduce_motion() { 1. } else { done };
            if done < 1. {
                window.request_animation_frame();
            }
            let eased = 1. - (1. - done).powi(5);
            if listening { eased } else { 1. - eased }
        };
        // The button's words rise into place as they change, a little faster than its colour.
        let face = if cx.reduce_motion() { 1. } else { self.listen_flip.1.map_or(1., |at| (at.elapsed().as_secs_f32() / 0.18).min(1.)) };
        let face = 1. - (1. - face).powi(5);
        let (fill_rgb, ink_rgb) = (motion::mix_rgb(pal().button, pal().recording, red), motion::mix_rgb(pal().on_button, pal().on_strong, red));
        let (fill, ink): (Hsla, Hsla) = (rgb(fill_rgb).into(), rgb(ink_rgb).into());
        let mut rule = ink;
        rule.a = 0.22;
        let tool_bar = editable.then(|| {
            float()
                .id("tools")
                .h(px(TOOLS_H))
                // As far in from its sides as its buttons are from its top and bottom.
                .px((px(TOOLS_H) - tool_h) / 2.)
                .gap(px(theme::space::HAIR))
                // Black until it listens, then red with the level beside it: the one thing here that is always wanted.
                // With where the sound comes from it makes one split button, two halves of one fill.
                .child(
                    Quiet::new("mic")
                        .fill(fill_rgb, ink_rgb)
                        .h(tool_h)
                        .pad(px(12.))
                        .square_right()
                        .tooltip(self.keys.tip(Action::Listen, if self.paused { t("widget-resume") } else if listening { t("stop-listening") } else { t("start-listening") }))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.press_listen();
                            cx.notify();
                        }))
                        .child(
                            div()
                                .relative()
                                .top(px(6. * (1. - face)))
                                .opacity(0.25 + 0.75 * face)
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(div().size(px(10.)).flex_none().map(|d| if listening { d.bg(ink) } else { d.rounded_full().bg(rgb(pal().recording)) }))
                                // Saying what it is doing while it listens; stopping is in the tooltip and the square.
                                .when(dock.mic != Mic::Dot, |d| {
                                    d.child(div().text_ui().whitespace_nowrap().child(if self.paused {
                                        t("widget-paused").to_string()
                                    } else if listening {
                                        t("listening").to_string()
                                    } else if self.packs.armed {
                                        format!("{} · {}%", t("vp-starts-when-ready"), self.packs.percent())
                                    } else {
                                        t("start-listening").to_string()
                                    }))
                                })
                                .when_some(self.keys.label(Action::Listen).filter(|_| !listening && dock.mic == Mic::Full), |d, keys| d.child(keycap(keys).h(px(18.)).border_color(rule).text_color(motion::mix(pal().button, pal().on_button, 0.7))))
                                .when(listening && dock.mic != Mic::Dot, |d| {
                                    let level = self.level;
                                    d.child(div().flex().items_end().gap(px(2.)).h(px(18.)).children((0..7).map(|i| {
                                        let h = 3.0 + level * 15.0 * (0.55 + 0.45 * ((i as f32) * 1.7).sin().abs());
                                        div().w(px(3.)).h(px(h)).bg(ink)
                                    })))
                                })
                                // How long it has listened, on the button rather than up in the title bar.
                                .when(listening && clock_on_button, |d| d.child(div().font_family(theme::MONO).text_small().whitespace_nowrap().child(clock(recorded.as_secs_f64() * 1000.0)))),
                        ),
                )
                // Where the sound comes from, beside the button that starts hearing it; the devices are in Settings.
                .child({
                    let listen = Listen::from_setting(&self.form.saved.listen);
                    let workbench = cx.entity().downgrade();
                    Button::new("listen-to")
                        .map(|b| if listening { b.danger() } else { b.primary() })
                        .h(tool_h)
                        .w(px(SOURCE_W))
                        .bg(fill)
                        .text_color(ink)
                        .rounded_tl(px(0.))
                        .rounded_bl(px(0.))
                        .border_l_1()
                        .border_color(rule)
                        // A child, not the button's icon, which the kit would draw at its own size.
                        .child(icon("chevron-down").size(px(8.)).text_color(ink))
                        .tooltip(ta!("listening-to", what = listen_name(listen)))
                        .dropdown_menu_with_anchor(gpui_kit::Anchor::BottomLeft, move |menu, _, _| {
                            let menu = Listen::available().iter().copied().fold(menu.min_w(px(200.)), |menu, choice_of| {
                                let workbench = workbench.clone();
                                menu.item(PopupMenuItem::new(listen_name(choice_of)).checked(listen == choice_of).on_click(move |_, _, cx| {
                                    let _ = workbench.update(cx, |this, cx| this.choose_listening(move |s| s.listen = choice_of.setting().into(), cx));
                                }))
                            });
                            let workbench = workbench.clone();
                            menu.separator().item(PopupMenuItem::new(t("choose-devices")).on_click(move |_, _, cx| {
                                let _ = workbench.update(cx, |this, cx| {
                                    this.settings_tab = SettingsTab::Speech;
                                    if this.panel != Panel::Settings {
                                        this.toggle_panel(Panel::Settings, cx);
                                    }
                                    cx.notify();
                                });
                            }))
                        })
                })
                .child(Separator::vertical().h(px(20.)).mx_1())
                .child(
                    // While circling, the button counts what is circled; what to do is in its tooltip.
                    Quiet::new("circle")
                        .h(tool_h)
                        .pad(px(12.))
                        .selected(circling)
                        .tooltip(match (circling, circled) {
                            (false, _) => t("circle-things-on-the-board"),
                            (true, 0) => t("draw-around-things-on-the"),
                            _ => t("now-say-what-to-do"),
                        })
                        .on_click(cx.listener(|this, _, _, cx| {
                            let mut ink = this.ink.borrow_mut();
                            if ink.circling {
                                ink.clear_circles();
                            } else {
                                ink.put_tools_down();
                                ink.circling = true;
                            }
                            cx.notify();
                        }))
                        .child(div().flex().items_center().gap_2().child(icon("lasso").size(px(16.))).map(|d| match circled {
                            n if circling && n > 0 && named => d.child(div().text_ui().child(format!("{} · {n}", t("circle")))),
                            n if circling && n > 0 => d.child(div().text_ui().child(n.to_string())),
                            _ if named => d.child(div().text_ui().child(t("circle"))),
                            _ => d,
                        })),
                )
                .when(on_page, |d| {
                    d.child(
                        Quiet::new("crop")
                            .h(tool_h)
                            .pad(px(12.))
                            .selected(cropping)
                            .tooltip(if cropping { t("drag-a-box-over-the") } else { t("cut-a-part-of-the") })
                            .on_click(cx.listener(|this, _, _, cx| {
                                let mut ink = this.ink.borrow_mut();
                                if ink.cropping {
                                    ink.stop_cropping();
                                } else {
                                    ink.put_tools_down();
                                    ink.cropping = true;
                                }
                                cx.notify();
                            }))
                            .child(div().flex().items_center().gap_2().child(icon("crop").size(px(16.))).when(named, |d| d.child(div().text_ui().child(t("crop"))))),
                    )
                })
                .when(on_page || has_clips, |d| {
                    d.child(
                        Quiet::new("mark-tool")
                            .h(tool_h)
                            .pad(px(12.))
                            .selected(marking)
                            .tooltip(if marking {
                                t("draw-over-the-page-or")
                            } else {
                                t("highlight-or-draw-by-hand")
                            })
                            .on_click(cx.listener(|this, _, _, cx| {
                                let mut ink = this.ink.borrow_mut();
                                if ink.marking {
                                    ink.stop_marking();
                                } else {
                                    ink.put_tools_down();
                                    ink.marking = true;
                                    ink.mark_look = None;
                                    ink.erase_part = None;
                                }
                                cx.notify();
                            }))
                            .child(div().flex().items_center().gap_2().child(icon("highlighter").size(px(16.))).when(named, |d| d.child(div().text_ui().child(t("mark"))))),
                    )
                })
                .when(dock.edit, |d| {
                    d.child(Separator::vertical().h(px(20.)).mx_1())
                        .child(tool_icon("undo", "undo-2", self.keys.tip(Action::Undo, t("undo"))).disabled(!self.live.can_undo()).on_click(cx.listener(|this, _, _, cx| this.step(false, cx))))
                        .child(tool_icon("redo", "redo-2", self.keys.tip(Action::Redo, t("redo"))).disabled(!self.live.can_redo()).on_click(cx.listener(|this, _, _, cx| this.step(true, cx))))
                        .child(tool_icon("tidy", "wand-sparkles", self.keys.tip(Action::Tidy, t("tidy-the-layout"))).on_click(cx.listener(|this, _, _, cx| this.tidy(cx))))
                })
        });
        let map_on = !self.form.saved.minimap_hidden;
        // How far the board is zoomed, at its lower corner; the figure itself fits the board again.
        let zoom_tools = float()
            .id("zoom-tools")
            .h(px(32.))
            .px(px(theme::space::XS))
            .child(icon_button("zoom-out", "minus", self.keys.tip(Action::ZoomOut, t("zoom-out"))).on_click(cx.listener(|this, _, _, cx| this.zoom_by(1.0 / ZOOM_STEP, cx))))
            .child(
                div()
                    .id("zoom")
                    .w(px(44.))
                    .flex()
                    .justify_center()
                    .cursor_pointer()
                    .font_family(theme::MONO)
                    .text_meta()
                    .text_color(rgb(pal().muted))
                    .hover(|d| d.text_color(rgb(pal().text)))
                    .tooltip({
                        let tip = self.keys.tip(Action::Fit, t("fit-the-board"));
                        move |window, cx| Tooltip::new(tip.clone()).build(window, cx)
                    })
                    .on_click(cx.listener(|this, _, _, cx| this.fit_board(cx)))
                    .child(format!("{:.0}%", zoom * 100.0)),
            )
            .child(icon_button("zoom-in", "plus", self.keys.tip(Action::ZoomIn, t("zoom-in"))).on_click(cx.listener(|this, _, _, cx| this.zoom_by(ZOOM_STEP, cx))))
            .child(Separator::vertical().h(px(16.)).mx(px(theme::space::XS)))
            .child(icon_button("map-toggle", "map", self.keys.tip(Action::Map, if map_on { t("close-the-map-of-the") } else { t("map-of-the-board") })).selected(map_on).on_click(cx.listener(|this, _, _, cx| this.toggle_map(cx))));
        // A meeting with several boards turns between them at the other corner.
        // Always there: which board this is, the way to the others, and a new one.
        let page_tools = Some(
            float()
                .id("page-tools")
                .h(px(32.))
                .px(px(theme::space::XS))
                .when(!dock.page_compact, |d| d.child(icon_button("previous", "chevron-left", t("previous-board")).disabled(page == 0).on_click(cx.listener(move |this, _, _, cx| this.go_to_page(page.saturating_sub(1), cx)))))
                .child(div().px_1().text_color(rgb(pal().muted)).whitespace_nowrap().child(mono(format!("{} / {pages}", page + 1))))
                .when(!dock.page_compact, |d| d.child(icon_button("next", "chevron-right", t("next-board")).disabled(page + 1 >= pages).on_click(cx.listener(move |this, _, _, cx| this.go_to_page(page + 1, cx)))))
                .when(self.editable(), |d| {
                    d.child(Separator::vertical().h(px(16.)).mx(px(2.)))
                        .child(icon_button("new-board", "plus", self.keys.tip(Action::NewBoard, t("new-board"))).on_click(cx.listener(|this, _, _, cx| this.new_board(cx))))
                }),
        );
        // What the board offers, at its upper corner: the way back to the newest ink, and a board the talk has moved to.
        let offer = |id: &'static str, tone: u32| float().id(id).h(px(28.)).px_2().cursor_pointer().text_small().whitespace_nowrap().text_color(rgb(tone)).hover(|d| d.border_color(rgb(pal().text)));
        // Following the talk is the usual state and goes unsaid; looking elsewhere offers the way back.
        let offers_latest = away && self.replay.is_none();
        let page_offer = self.page_hint.clone().filter(|_| self.replay.is_none());
        let topic_offer = self.topic_hint.clone().filter(|_| self.replay.is_none() && self.editable());
        let offering = offers_latest || page_offer.is_some() || topic_offer.is_some();
        let offers = div()
            .id("offers")
            .occlude()
            .flex()
            .items_center()
            .gap_2()
            .when(offers_latest, |d| {
                let back = self.ink.clone();
                d.child(offer("latest", pal().text).child(t("back-to-latest")).on_click(cx.listener(move |_, _, _, cx| {
                    back.borrow_mut().back_to_latest();
                    cx.notify();
                })))
            })
            .when_some(page_offer, |d, (board, number, title)| {
                d.child(
                    offer("page-hint", pal().accent)
                        .border_color(rgb(pal().accent))
                        .tooltip(|window, cx| Tooltip::new(t("this-seems-to-be-about")).build(window, cx))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.page_quiet = QUIET_AFTER_TURNING;
                            this.go_to_page(board, cx);
                        }))
                        .child(ta!("page-n-title", n = number, title = title.to_string())),
                )
            })
            .when_some(topic_offer, |d, (_, label)| {
                d.child(
                    offer("topic-hint", pal().accent)
                        .border_color(rgb(pal().accent))
                        .tooltip(|window, cx| Tooltip::new(t("the-talk-moved-on-to")).build(window, cx))
                        .on_click(cx.listener(|this, _, _, cx| this.split_topic(cx)))
                        .child(ta!("new-topic-t-new-board", t = label.to_string())),
                )
            });
        // While listening with the transcript out of sight, the latest line still shows that the room is being heard.
        let transcript_shown = side_shown && side_panel == Panel::Transcript;
        let caption = self.live.lines.iter().rev().find(|l| !l["manual"].as_bool().unwrap_or(false) && !alcyo_meetings::is_gone(l)).and_then(|l| l["text"].as_str()).map(str::to_string).filter(|_| listening && !transcript_shown && self.replay.is_none());
        let banner = self.notice.clone().or_else(|| match &self.save {
            SaveState::Failed(error) => Some(crate::ta!("your-meeting-is-still-open", error = format!("{error}"))),
            _ => None,
        });
        let view_only = self.live.read_only.map(|reason| match reason {
            ViewOnly::Unreadable => t("this-meeting-s-board-could"),
            ViewOnly::NewerFormat => t("this-meeting-was-saved-by"),
            ViewOnly::ImportedContent => t("this-meeting-has-free-edit"),
        });
        // During a replay the transcript has only reached that moment.
        // With sound, a line shows once it has been heard, even if it drew nothing.
        let shown_lines = self.replay.as_ref().map_or(self.live.lines.len(), |r| {
            let heard = r.sound.as_ref().map_or(0, |s| lines_heard(&s.lines, s.player.at()));
            // At its end every line shows, said after the last step or not; with sound, once the sound has played out.
            let at_end = r.player.at >= r.player.total && r.sound.as_ref().is_none_or(|s| s.player.at() >= s.player.seconds() - 0.05);
            alcyo_board::steps::lines_shown(r.player.lines_said(&r.steps), heard, self.live.lines.len(), at_end)
        });
        // For lines kept before they carried their own time: when each was said, as the clock read when the
        // board first changed for it. Such a line that changed nothing on the board has no time.
        // Only the newest line still waiting for the model says so: one "Drawing…", not one under every line.
        let last_waiting = self.live.lines[..shown_lines].iter().rposition(|l| l["ms"].is_null() && !l["failed"].as_bool().unwrap_or(false) && !l["manual"].as_bool().unwrap_or(false) && !alcyo_meetings::is_gone(l));
        let said_times: Vec<Option<f64>> = {
            let mut times = vec![None; self.live.lines.len()];
            for step in &self.live.steps {
                if let (Some(n), Some(t)) = (step["line"].as_u64(), step["t"].as_f64()) {
                    if let Some(slot) = (n as usize).checked_sub(1).and_then(|i| times.get_mut(i)) {
                        slot.get_or_insert(t);
                    }
                }
            }
            times
        };
        let replay_bar = self.replay_bar(window, cx);
        // The final item holds live draft text and lasso commands. Keeping it at a fixed
        // index relative to the end lets the list follow it even while its height changes.
        let follow = self.near_transcript_tail();
        let item_count = shown_lines + 1;
        let old_count = self.transcript_scroll.item_count();
        // Lines, or someone speaking, at the end while the reader is elsewhere: noted, so the way back is offered.
        // Following again, by scrolling there or by the offer, there is nothing unseen.
        if follow {
            self.transcript_unseen = false;
        } else if self.replay.is_none() && ((item_count > old_count && old_count > 0) || self.draft.is_some()) {
            self.transcript_unseen = true;
        }
        let offers_latest = transcript_offers_latest(follow, self.transcript_unseen, self.edit.editing.is_some(), self.replay.is_some());
        if old_count != item_count {
            let first_changed = old_count.min(item_count).saturating_sub(1);
            self.transcript_scroll.splice(first_changed..old_count, item_count - first_changed);
            if follow && self.typing.is_empty() {
                self.transcript_scroll.scroll_to_end();
            }
        } else if let Some(gap) = self.transcript_tail_gap().filter(|gap| follow && self.typing.is_empty() && self.draft.is_none() && *gap > px(1.)) {
            // Following, and a line grew below the fold (its drawing note, its timing) or the panel came back: to the end,
            // once for each gap, not every frame for one that stays (bounds measured before the line grew).
            if self.transcript_end_gap.is_none_or(|before| (gap - before).abs() > px(0.5)) {
                self.transcript_end_gap = Some(gap);
                self.transcript_scroll.scroll_to_end();
            }
        }
        let focus_row = self.edit.editing.as_ref().filter(|(i, _)| editable && *i < shown_lines);
        let focused_index = focus_row.map(|(i, _)| *i);
        if self.transcript_focus_row != focused_index {
            if let Some(i) = self.transcript_focus_row.filter(|&i| i < shown_lines) {
                self.transcript_scroll.splice(i..i + 1, 1);
            }
            if let Some((i, field)) = focus_row {
                let focus = gpui_kit::Focusable::focus_handle(field.read(cx), cx);
                self.transcript_scroll.splice_focusable(*i..*i + 1, [Some(focus)]);
            }
            self.transcript_focus_row = focused_index;
        }
        let imported_from = if self.live.import_info().is_null() { None } else { self.live.audio().first().map(|(_, start, _)| *start) };
        let workbench = cx.entity().downgrade();
        let transcript_speakers = speakers.clone();
        let rows = gpui_kit::list(self.transcript_scroll.clone(), move |i, _, cx| {
            workbench.update(cx, |this, cx| {
                if i == shown_lines {
                    let lasso = this.lasso_row(cx);
                    let draft = this.draft.as_ref().filter(|_| this.replay.is_none());
                    return div()
                        .flex()
                        .flex_col()
                        .gap_4()
                        .when(shown_lines > 0 && (lasso.is_some() || draft.is_some()), |d| d.pt_4())
                        .when_some(lasso, |d, row| d.child(row))
                        .when_some(draft, |d, draft| {
                            d.child(div().id("draft-line").pl(px(if ipad { 32. } else { 28. })).text_body().when(ipad, |d| d.text_size(px(15.))).line_height(gpui_kit::relative(1.5)).text_color(rgb(pal().faint)).child(format!("{}▍", draft.text)))
                        })
                        .into_any_element();
                }
                // Keep the original indices for jump-to-source and transcript editing.
                let l = &this.live.lines[i];
                if alcyo_meetings::is_gone(l) {
                    return div().into_any_element();
                }
                // Kept with the line since lines carried their time; before that, read off the board's steps.
                let said_at = l["at"].as_f64().or_else(|| said_times.get(i).copied().flatten());
                let manual = l["manual"].as_bool().unwrap_or(false);
                // The badge is drawn in outline until the model has put the line on the board.
                let drawn = !l["ms"].is_null() && !l["failed"].as_bool().unwrap_or(false);
                // A note about a change made by hand is shown in the language shown now.
                let text = crate::i18n::line_text(l);
                let typing = this.typing.iter().find(|t| t.line == i && t.animate).map(Typing::chars).filter(|&n| n < text.chars().count());
                let writing = typing.is_some();
                let text = match typing {
                    Some(n) => format!("{}▍", text.chars().take(n).collect::<String>()),
                    None => text,
                };
                let note = if l["failed"].as_bool().unwrap_or(false) || last_waiting == Some(i) {
                    line_note(l, this.preparing.is_some())
                } else {
                    // Asked for by hand and drawn as nothing: said, so the board staying as it was is not taken for
                    // nothing having happened.
                    l["id"].as_str().filter(|_| !l["ms"].is_null()).and_then(|id| this.asked.note(this.live.id(), id)).map_or(String::new(), |d| d.text().to_string())
                };
                // Every line's words keep to one column, under the speaker's name: a line without a speaker too,
                // and a note such as an imported recording's part or a stretch missing from it.
                let column = px(if ipad { 32. } else { 28. });
                let jumped = this.jumped_line.is_some_and(|(line, _)| line == i);
                // Lines in a row from one speaker share the first one's header, as a paragraph does.
                let speaker = l["speaker"].as_str().filter(|s| !s.is_empty());
                let before = this.live.lines[..i].iter().rposition(|p| !alcyo_meetings::is_gone(p));
                let same_as_before = speaker.is_some() && before.is_some_and(|b| this.live.lines[b]["speaker"].as_str() == speaker) && !l["manual"].as_bool().unwrap_or(false);
                // Editing the transcript on the iPad (transcript_edit.rs): held for a menu, edited in place, picked.
                // Editing the transcript, as on the iPad (#362), on the desktop too (v0.38): a line's menu by its right button.
                let edits = editable;
                let picked = edits && this.edit.picked.contains(&i);
                // The desktop's menu button for this line (below): only where it can be corrected and nothing else is open.
                let more = !ipad && edits && !manual && !this.edit.selecting && this.edit.menu.is_none() && this.edit.editing.is_none() && this.line_editable(i);
                let field = if edits { this.line_field(i) } else { None };
                let row = div()
                    .flex()
                    .flex_col()
                    .relative()
                    .when(edits && this.edit.selecting, |d| d.ml(px(30.)))
                    .when(picked, |d| {
                        let mut tint: Hsla = rgb(pal().accent).into();
                        tint.a = 0.08;
                        d.rounded(px(10.)).bg(tint)
                    })
                    .when_some(edits.then(|| this.pick_circle(i)).flatten(), |d, circle| d.child(circle))
                    .when(jumped, |d| d.rounded(px(2.)).bg(rgb(pal().jumped)))
                    .when_some(speaker.filter(|_| !same_as_before).map(str::to_string), |d, name| {
                        let (picked, hovered) = (name.clone(), name.clone());
                        d.child(
                            div()
                                .id(("line-speaker", i))
                                .on_hover(cx.listener(move |this, over: &bool, _, cx| this.hover_speaker(&hovered, *over, cx)))
                                .flex()
                                .items_center()
                                .gap_2()
                                .mb_1()
                                .cursor_pointer()
                                .child(if ipad { ipad::who(&transcript_speakers, &name, 24., drawn).into_any_element() } else { line_badge(&transcript_speakers, &name, drawn).into_any_element() })
                                // A speaker known only by a letter is named as one, rather than the letter twice.
                                .child(div().text_ui().font_weight(if ipad { gpui_kit::FontWeight::SEMIBOLD } else { gpui_kit::FontWeight::MEDIUM }).child(if name.chars().count() == 1 { ta!("speaker-letter", name = name.clone()) } else { name.clone() }))
                                // Named by a saved voice (round 8).
                                .when(this.recognised_here(&name), |d| d.child(div().text_color(rgb(pal().faint)).child(icon("ipad/waveform").size(px(12.)))))
                                .map(|d| match (writing, said_at) {
                                    (true, _) => d.child(div().font_family(theme::MONO).text_meta().text_color(rgb(pal().danger)).child(t("now"))),
                                    // An imported recording's lines say where in it they were said (round 8).
                                    (false, Some(ms)) if imported_from.is_some() => d.child(div().font_family(theme::MONO).text_meta().text_color(rgb(pal().faint)).child(crate::import_audio::clock((ms - imported_from.unwrap_or(0.0)) / 1000.0))),
                                    (false, Some(ms)) => d.child(div().font_family(theme::MONO).text_meta().text_color(rgb(pal().faint)).child(local_time(ms).rsplit(' ').next().unwrap_or_default().to_string())),
                                    _ => d,
                                })
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.choose_speaker(picked.clone(), window, cx);
                                    this.speaker_line = Some(i);
                                })),
                        )
                    })
                    // Grey while it is being written out, then settling to ink once it is all there.
                    .child({
                        let line = div().id(("line-text", i)).text_body().when(ipad, |d| d.text_size(px(15.))).line_height(gpui_kit::relative(1.5)).when(speaker.is_some() || imported_from.is_some() || !manual, |d| d.pl(column)).when(manual, |d| d.text_color(rgb(pal().faint))).child(Self::names_marked(l, text)).when_some(line_timing(l), |d, tip| d.tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx)));
                        // On the desktop, a way in that shows: a small menu button in the empty column left of the words, seen
                        // while the pointer is over the line; laid over that column, so no word is covered or moved and the
                        // list keeps its heights. Its tip says right-click works too.
                        let line = line.when(more, |d| {
                            d.relative().child(
                                div()
                                    .id(("line-more", i))
                                    .absolute()
                                    .left(px(3.))
                                    .top(px(1.))
                                    .size(px(20.))
                                    .rounded(px(6.))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .opacity(0.)
                                    .group_hover("line-row", |s| s.opacity(1.))
                                    .hover(|s| s.bg(rgb(pal().selected)))
                                    .child(icon("ipad/more").size(px(14.)).text_color(rgb(pal().muted)))
                                    .tooltip(|window, cx| Tooltip::new(t("line-menu-hint")).build(window, cx))
                                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                    .on_click(cx.listener(move |this, _, _, cx| this.open_line_menu(i, cx))),
                            )
                        });
                        // A press held opens the menu on the iPad; with a mouse the right button does, and a click picks a
                        // line only while picking, so it never takes a click meant for anything else.
                        let selecting = this.edit.selecting;
                        let line = line.when(edits && !manual, |d| {
                            d.when(ipad, |d| {
                                d.on_mouse_down(MouseButton::Left, cx.listener(move |this, event: &MouseDownEvent, _, _| this.line_pressed(i, event.position)))
                                    .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, _| this.line_moved(event.position)))
                                    .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, _| this.line_released()))
                                    .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _, _, _| this.line_released()))
                            })
                            .on_mouse_down(MouseButton::Right, cx.listener(move |this, _, _, cx| this.open_line_menu(i, cx)))
                            .when(ipad || selecting, |d| d.on_click(cx.listener(move |this, _, _, cx| this.line_tapped(i, cx))))
                        });
                        if let Some(field) = field {
                            field
                        } else if writing {
                            line.text_color(rgb(pal().faint)).into_any_element()
                        } else if !manual && this.typed.contains(&i) {
                            line.with_animation(("line-settle", i), motion::ease(motion::BASE), |d, t| d.text_color(motion::mix(pal().faint, pal().text, t))).into_any_element()
                        } else {
                            line.into_any_element()
                        }
                    })
                    // A name written the saved way says how it was heard; a missing stretch can be tried again (round 8).
                    .map(|d| {
                        // The note on a name put right, and the Edited tag of a line changed by hand, share one line.
                        let tag = editable.then(|| this.edited_tag(i, cx)).flatten();
                        match (this.names_note(l), tag) {
                            (None, None) => d,
                            (note, tag) => d.child(div().pl(px(if ipad { 32. } else { 28. })).pt(px(3.)).flex().flex_wrap().items_center().gap(px(10.)).when_some(note, |d, n| d.child(n)).when_some(tag, |d, t| d.child(t))),
                        }
                    })
                    .when_some(this.missing_retry(i, l, cx), |d, retry| d.child(div().pl(px(if ipad { 32. } else { 28. })).child(retry)))
                    .when_some(editable.then(|| this.heard_note(i, cx)).flatten(), |d, note| d.child(note))
                    .when_some(edits.then(|| this.line_status(i, cx)).flatten(), |d, status| d.child(status))
                    .when_some(edits.then(|| this.line_menu(i, cx)).flatten(), |d, menu| d.child(menu))
                    .when(more, |d| d.group("line-row"))
                    // Someone heard under this line: their words are lost, but not that they spoke (#295).
                    .when_some(also_note(l).filter(|_| !manual), |d, also| d.child(div().pl(px(28.)).text_small().text_color(rgb(pal().faint)).child(also)))
                    .when(!note.is_empty() && !manual, |d| {
                        d.child(div().pl(column).text_small().text_color(rgb(if l["failed"].as_bool().unwrap_or(false) { pal().danger } else { pal().faint })).child(note))
                    })
                    // With no board model, trying again would fail the same way: the button chooses one instead
                    // (`retry_line`).
                    .when(l["failed"].as_bool().unwrap_or(false) && editable, |d| {
                        let (label, glyph) = if this.needs_model { (t("choose-a-board-model"), None) } else { (t("draw-it-again"), Some("ipad/redo")) };
                        if crate::platform::ipad_layout() {
                            return d.child(div().mt_1().flex().child(ipad_dialogs::pill(("retry-line", i), label, ipad_dialogs::Look::Plain, glyph).h(px(36.)).px(px(14.)).text_size(px(13.5)).on_click(cx.listener(move |this, _, _, cx| this.retry_line(i, cx)))));
                        }
                        d.child(div().mt_1().child(button(("retry-line", i), label).on_click(cx.listener(move |this, _, _, cx| this.retry_line(i, cx)))))
                    });
                let row = if i + 1 == shown_lines && this.typing.iter().any(|typing| typing.line == i) {
                    row.with_animation(("line-in", i), motion::ease(motion::BASE), |d, t| d.relative().top(px(6. * (1. - t))).opacity(t)).into_any_element()
                } else {
                    row.into_any_element()
                };
                div().pt(px(if same_as_before { 6. } else if before.is_some() { 16. } else { 0. })).child(row).into_any_element()
            }).unwrap_or_else(|_| div().into_any_element())
        })
        .min_h_0()
        .flex_1()
        .map(|d| if ipad { d.px(px(18.)).pt(px(6.)).pb(px(12.)) } else { d.p_4() });
        // On the desktop, what the iPad's card bar and select bar show while a line is edited or lines are picked.
        let edit_header = if ipad { None } else { self.ipad_edit_header(cx) };
        let select_bar = if ipad { None } else { self.ipad_select_bar(cx) };
        // The way back to the newest line, in a row of its own under the list: over no line and no field.
        let latest = offers_latest.then(|| {
            div().flex_none().flex().justify_center().pt_1().pb_2().child(
                div()
                    .id("transcript-latest")
                    .h(px(if ipad { 32. } else { 28. }))
                    .px_3()
                    .flex()
                    .items_center()
                    .rounded_full()
                    .border_1()
                    .border_color(rgb(pal().line))
                    .bg(rgb(pal().surface))
                    .cursor_pointer()
                    .text_small()
                    .whitespace_nowrap()
                    .text_color(rgb(pal().accent))
                    .hover(|d| d.border_color(rgb(pal().accent)))
                    .child(t("back-to-latest"))
                    .on_click(cx.listener(|this, _, _, cx| this.transcript_to_latest(cx))),
            )
        });
        let transcript = div().id("transcript").relative().flex().flex_col().flex_1().min_h_0().when_some(edit_header, |d, header| d.child(header)).child(rows).when_some(latest, |d, latest| d.child(latest)).when_some(select_bar, |d, bar| d.child(div().flex_none().flex().justify_center().p_2().child(bar)))
            .when(shown_lines == 0 && self.draft.is_none(), |d| {
                d.child(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .gap_1()
                        .text_center()
                        .child(div().text_ui().child(t("nothing-said-yet")))
                        .child(div().max_w(px(220.)).text_small().text_color(rgb(pal().muted)).child(t("what-is-heard-or-typed"))),
                )
            });
        // Building every meeting's search index takes a while, so the board and the library say so until it is done.
        let building = self.search.as_ref().and_then(|s| s.building.map(|total| (s.indexing.unwrap_or((0, total)), s.held)));
        let typed = self.library_query.read(cx).value().to_string();
        self.search_typed(&typed);
        let query = typed.trim().to_lowercase();
        let mut found: Vec<(usize, &Info)> = self.library.iter().enumerate().filter(|(_, m)| query.is_empty() || m.title.to_lowercase().contains(&query)).collect();
        // Pinned meetings first, in the order they were pinned; the rest stay newest first.
        let pin_rank = |id: &str| self.pinned.iter().position(|p| p == id).unwrap_or(usize::MAX);
        found.sort_by_key(|(_, m)| pin_rank(&m.id));
        let today = chrono::Local::now().date_naive();
        let mut last_group = None;
        let rows: Vec<_> = found.into_iter().map(|(i, m)| {
            use chrono::TimeZone;
            let pinned = pin_rank(&m.id) != usize::MAX;
            let group = if pinned { 0 } else {
                1 + chrono::Local.timestamp_millis_opt(m.updated_at as i64).single()
                    .map_or(2, |t| (today - t.date_naive()).num_days().clamp(0, 2)) as usize
            };
            let heading = last_group != Some(group);
            last_group = Some(group);
            (i, group, heading, pinned)
        }).collect();
        enum LibraryRow {
            Intro,
            SearchHit { index: usize, heading: Option<&'static str>, found: alcyo_search::service::Found },
            Status,
            Meeting { index: usize, group: usize, heading: bool, pinned: bool },
            Bottom,
        }
        let query_empty = query.is_empty();
        let meetings_empty = rows.is_empty();
        let has_topics = self.live.graph.nodes.iter().any(|n| n.kind == Kind::Topic);
        // The Meetings page's column, from the width it has beside the sidebar and the side panel: how many template
        // cards a row holds, and whether a meeting's row is compact.
        let library_page_w = f32::from(window.viewport_size().width) - if sidebar_shown { SIDEBAR_W } else { 0. } - if self.side_shown() { SIDE_W } else { 0. };
        let library_col = library_column(library_page_w);
        let template_cols = template_columns(library_col, templates().len() + self.form.saved.templates.len());
        let compact_rows = library_compact(library_col);
        let show_asking = self.search.as_ref().is_some_and(|s| s.asking) && !query_empty;
        let show_empty = !self.library.is_empty() && meetings_empty && self.search.as_ref().is_none_or(|s| s.hits.is_empty() && !s.asking);
        let mut items = Vec::with_capacity(rows.len() + 3);
        items.push(LibraryRow::Intro);
        if !query_empty {
            if let Some(hits) = self.search.as_ref().filter(|s| !s.hits.is_empty()).map(|s| &s.hits) {
                let (stands, said): (Vec<_>, Vec<_>) = hits.iter().enumerate().partition(|(_, f)| f.stands());
                for (pos, (index, found)) in stands.into_iter().enumerate() {
                    items.push(LibraryRow::SearchHit { index, heading: (pos == 0).then_some(t("where-things-stand")), found: found.clone() });
                }
                for (pos, (index, found)) in said.into_iter().enumerate() {
                    items.push(LibraryRow::SearchHit { index, heading: (pos == 0).then_some(t("what-was-said")), found: found.clone() });
                }
            }
        }
        if show_asking || show_empty || self.deleted_meeting.is_some() {
            items.push(LibraryRow::Status);
        }
        items.extend(rows.into_iter().map(|(index, group, heading, pinned)| LibraryRow::Meeting { index, group, heading, pinned }));
        items.push(LibraryRow::Bottom);
        let library_keys: Vec<u64> = items.iter().map(|item| match item {
            LibraryRow::Intro => row_key(&(0u8, self.store.is_some(), query_empty, self.library.is_empty(), self.form.saved.templates.len(), has_topics, template_cols)),
            LibraryRow::SearchHit { index, heading, found } => row_key(&(1u8, *index, *heading, &found.meeting, &found.title, &found.text)),
            LibraryRow::Status => row_key(&(2u8, show_asking, show_empty, self.search.is_some(), self.deleted_meeting.as_ref().map(|(id, _)| id.as_str()))),
            LibraryRow::Meeting { index, group, heading, pinned } => {
                let m = &self.library[*index];
                row_key(&(3u8, &m.id, &m.title, m.updated_at.to_bits(), *group, *heading, *pinned, compact_rows))
            }
            LibraryRow::Bottom => row_key(&4u8),
        }).collect();
        self.library_scroll.sync(library_keys);
        let workbench = cx.entity().downgrade();
        let library = div()
            .id("library")
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .when(self.store.is_some(), |d| d.child(div().pb_2().child(crate::scribble::field(&self.library_query, Input::new(&self.library_query).prefix(icon("search").size(px(14.)).text_color(rgb(pal().faint))).cleanable(true)))))
            .when_some(building, |d, ((done, total), held)| {
                let text = if held {
                    t("the-search-index-waits-while")
                } else {
                    t("building-the-search-index-until")
                };
                d.child(
                    div()
                        .pb_3()
                        .flex()
                        .items_center()
                        .gap_2()
                        .text_small()
                        .text_color(rgb(pal().muted))
                        .when(!held, |d| d.child(Spinner::new().xsmall().color(rgb(pal().muted).into())))
                        .child(format!("{text} {done} / {total}")),
                )
            })
            .child(gpui_kit::list(self.library_scroll.state.clone(), move |index, _, cx| {
                workbench.update(cx, |this, cx| match &items[index] {
                    LibraryRow::Intro => this.library_list_intro(query_empty, template_cols, cx),
                    LibraryRow::SearchHit { index, heading, found } => this.library_search_hit_row(*index, *heading, found, cx),
                    LibraryRow::Status => this.library_status_row(query_empty, meetings_empty, cx),
                    LibraryRow::Meeting { index, group, heading, pinned } => {
                        let Some(m) = this.library.get(*index) else {
                            return div().into_any_element();
                        };
                        // A group's name over its rows, ruled off from them, in the column's whole width.
                        div().w_full().flex().flex_col().when(*heading, |d| {
                            let name = [t("pinned-2"), t("today-2"), t("yesterday-2"), t("earlier-2")][*group];
                            d.child(
                                div()
                                    .pt_6()
                                    .pb_2()
                                    .pl_4()
                                    .border_b_1()
                                    .border_color(rgb(pal().line))
                                    .font_family(theme::MONO)
                                    .text_label()
                                    .text_color(rgb(pal().faint))
                                    .child(name.to_uppercase()),
                            )
                        }).child(this.library_meeting_row(*index, m, *group, *pinned, compact_rows, cx)).into_any_element()
                    }
                    LibraryRow::Bottom => div().h(px(32.)).into_any_element(),
                }).unwrap_or_else(|_| div().into_any_element())
            }).flex_1().min_h_0());
        let field = |label: &'static str, input: &Entity<InputState>| div().flex().flex_col().gap_1().child(div().text_small().text_color(rgb(pal().muted)).child(label)).child(crate::scribble::field(input, Input::new(input)));
        let local_only = self.live.local_only();
        let current_model = alcyo_models::current(&self.models);
        let recommended = alcyo_models::recommended();
        let using_remote = self.form.saved.enabled && self.form.saved.is_complete();
        let progress_row = self.download.as_ref().map(|d| {
            let text = match &d.progress {
                Some(p) if p.verifying => ta!("name-checking-what-was-downloaded", name = d.label.to_string()),
                Some(p) if p.testing => format!("{} · {}", d.label, t("finding-the-fastest-source")),
                Some(p) => format!(
                    "{} {} / {}{}",
                    d.label,
                    gigabytes(p.done),
                    gigabytes(p.total),
                    if p.speed > 0 { format!(" · {:.1} MB/s", p.speed as f64 / 1e6) } else { String::new() },
                ),
                None => ta!("name-starting", name = d.label.to_string()),
            };
            let fraction = d.progress.as_ref().map_or(0.0, |p| p.done as f32 / p.total.max(1) as f32);
            (text, fraction)
        });
        let local_models = alcyo_models::catalog().into_iter().enumerate().map(|(i, model)| {
            let installed = alcyo_models::installed(&model, &self.models);
            let active = !using_remote && current_model.as_ref().is_some_and(|p| p.ends_with(&model.file));
            let start_failed = self.status == ModelStatus::Failed;
            // Starting or loading is said as such: In use only once it came up.
            let starting = matches!(self.status, ModelStatus::Starting | ModelStatus::Loading);
            let busy = self.download.is_some();
            let name = model.label.to_string();
            let size = gigabytes(model.size);
            let recommended = model.id == recommended;
            let (action, fetch) = (model.clone(), model.clone());
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap_2()
                .px_4()
                .py_3()
                // The name gives way, so a long one can never push its button out of reach.
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(div().text_ui().child(name))
                                .child(div().font_family(theme::MONO).text_small().text_color(rgb(pal().faint)).child(size))
                                .when(recommended, |d| d.child(div().px(px(theme::space::S)).rounded(px(3.)).bg(rgb(pal().selected)).text_small().text_color(rgb(pal().accent)).child(t("recommended-2")))),
                        )
                        .when_some(model.note, |d, (en, zh)| d.child(div().text_small().text_color(rgb(pal().muted)).child(if crate::i18n::chinese() { zh } else { en })))
                        .when(active && start_failed, |d| d.child(div().text_small().text_color(rgb(pal().muted)).child(t("model-did-not-start-hint")))),
                )
                // In use only once it came up: one that did not start says so, with Retry and the way to its file.
                .when(active && starting, |d| d.child(div().text_small().text_color(rgb(pal().muted)).child(t("starting"))))
                .when(active && !start_failed && !starting, |d| d.child(div().flex().items_center().gap(px(theme::space::S)).text_small().text_color(rgb(pal().muted)).child(div().size(px(7.)).rounded_full().bg(rgb(pal().accent))).child(t("in-use"))))
                .when(active && start_failed, |d| {
                    d.child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(theme::space::S))
                            .child(div().text_small().text_color(rgb(pal().danger)).child(t("model-did-not-start-short")))
                            .child(button(("retry-model", i), t("vp-retry")).on_click(cx.listener(|this, _, _, cx| this.start_model_again(cx))))
                            .child(button(("model-storage", i), t("storage")).on_click(cx.listener(|this, _, _, cx| {
                                this.settings_tab = SettingsTab::Storage;
                                cx.notify();
                            }))),
                    )
                })
                // Out of room: the way to what can be cleared, beside Retry.
                .when(!installed && !busy && self.download_failed.as_deref() == Some(model.id) && self.download_why == Some("model-download-no-space"), |d| {
                    d.child(button(("model-storage-room", i), t("storage")).on_click(cx.listener(|this, _, _, cx| {
                        this.settings_tab = SettingsTab::Storage;
                        cx.notify();
                    })))
                })
                .when(installed && !active, |d| {
                    d.child(button(("use-model", i), t("use")).on_click(cx.listener(move |this, _, _, cx| this.use_model(&action, cx))))
                })
                .when(!installed && !busy, |d| {
                    let label = if self.download_failed.as_deref() == Some(model.id) { t("vp-retry") } else { t("download") };
                    d.child(button(("get-model", i), label).on_click(cx.listener(move |this, _, _, cx| this.start_download(fetch.clone(), cx))))
                })
        }).collect::<Vec<_>>();
        let forced = self.forced_backend;
        let key_hint = self.form.saved.key_hint();
        let tab = self.settings_tab;
        // One setting a row: its name and a line on what it does on the left, the control on the right.
        let row = |title: &'static str, hint: Option<&'static str>| {
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap_6()
                .px_4()
                .py_3()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(div().text_ui().child(title))
                        .when_some(hint, |d, hint| d.child(div().text_small().text_color(rgb(pal().muted)).child(hint))),
                )
        };
        // Settings that go together: a small caption, then one card with a line between its rows.
        let section = |caption: Option<&'static str>, rows: Vec<gpui_kit::AnyElement>| {
            div()
                .flex()
                .flex_col()
                .gap(px(theme::space::S))
                .pt_6()
                .when_some(caption, |d, caption| d.child(div().px_1().font_family(theme::MONO).text_label().text_color(rgb(pal().faint)).child(caption.to_uppercase())))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .border_1()
                        .border_color(rgb(pal().line))
                        .rounded(px(3.))
                        .bg(rgb(pal().raised))
                        .overflow_hidden()
                        .children(rows.into_iter().enumerate().map(|(i, r)| div().when(i > 0, |d| d.border_t_1().border_color(rgb(pal().line))).child(r))),
                )
        };
        // A line under a card, for what is worth knowing but is not a setting.
        let footnote = |text: gpui_kit::SharedString, color: u32| div().px_1().pt_2().text_small().text_color(rgb(color)).child(text);
        // A few choices side by side, the chosen one filled.
        let segmented = |buttons: Vec<Quiet>| div().flex().flex_none().p(px(2.)).gap(px(2.)).border_1().border_color(rgb(pal().line)).rounded(px(3.)).bg(rgb(pal().chrome)).children(buttons);
        // The chosen one is raised like the sidebar's selection; the one solid button stays listening's.
        let choice = |id: gpui_kit::ElementId, label: &'static str, on: bool| Quiet::new(id).label(label).choice(on);
        // What a page is for, in a line above its first card.
        let intro = |text: &'static str| div().pt_5().text_ui().text_color(rgb(pal().muted)).child(text);
        let save_setting = |this: &mut Self, cx: &mut Context<Self>| {
            if let Err(e) = this.form.saved.save() {
                this.form.note = Some(format!("{e:#}"));
            }
            cx.notify();
        };
        let page: gpui_kit::AnyElement = match tab {
            SettingsTab::Model => {
                let place = row(t("runs"), Some(t("on-this-computer-nothing-leaves"))).child(segmented(vec![
                    choice("use-local".into(), t("on-this-computer"), !self.form.remote).on_click(cx.listener(|this, _, _, cx| {
                        this.form.remote = false;
                        cx.notify();
                    })),
                    choice("use-remote".into(), t("remote"), self.form.remote).on_click(cx.listener(|this, _, _, cx| {
                        this.form.remote = true;
                        cx.notify();
                    })),
                ]));
                let mut models: Vec<gpui_kit::AnyElement> = local_models.into_iter().map(IntoElement::into_any_element).collect();
                if let Some((text, fraction)) = progress_row {
                    models.push(
                        div()
                            .flex()
                            .items_center()
                            .gap_3()
                            .px_4()
                            .py_3()
                            .child(div().flex_1().flex().flex_col().gap_1().child(div().text_small().child(text)).child(div().h(px(4.)).w_full().rounded(px(2.)).bg(rgb(pal().track)).child(div().h_full().rounded(px(2.)).w(gpui_kit::relative(fraction)).bg(rgb(pal().strong)))))
                            .child(button("stop-download", t("pause")).on_click(cx.listener(|this, _, _, cx| {
                                if let Some(download) = &this.download {
                                    download.cancel.store(true, Ordering::Relaxed);
                                }
                                cx.notify();
                            })))
                            .into_any_element(),
                    );
                }
                // The model as typed, or picked from what the service lists.
                let model_field = {
                    let workbench = cx.entity().downgrade();
                    let offered = self.form.models.models.clone();
                    let chosen = self.form.model.read(cx).value().trim().to_string();
                    let empty_note = self.form.models.empty_note();
                    let menu = Button::new("model-list").small().outline().label(t("pick-model")).dropdown_caret(true).dropdown_menu(move |menu, _, cx| {
                        let opened = workbench.clone();
                        cx.defer(move |cx| {
                            let _ = opened.update(cx, |this, cx| this.models_menu_opened(cx));
                        });
                        let menu = menu.min_w(px(220.)).max_h(px(420.)).scrollable(true);
                        if offered.is_empty() {
                            return menu.item(PopupMenuItem::new(empty_note).disabled(true));
                        }
                        offered.iter().fold(menu, |menu, id| {
                            let (workbench, id) = (workbench.clone(), id.clone());
                            menu.item(PopupMenuItem::new(id.clone()).checked(chosen == id).on_click(move |_, window, cx| {
                                let id = id.clone();
                                let _ = workbench.update(cx, |this, cx| {
                                    this.form.model.update(cx, |s, cx| s.set_value(id, window, cx));
                                    cx.notify();
                                });
                            }))
                        })
                    });
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(div().text_small().text_color(rgb(pal().muted)).child(t("model")))
                        .child(div().flex().items_center().gap_2().child(div().flex_1().min_w_0().child(crate::scribble::field(&self.form.model, Input::new(&self.form.model)))).child(menu))
                        .when_some(self.model_list_hint(), |d, hint| d.child(div().text_small().text_color(rgb(pal().faint)).child(hint)))
                };
                let remote = div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .p_4()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .flex_wrap()
                            .child(div().text_small().text_color(rgb(pal().muted)).child(t("fill-in")))
                            .children(REMOTE_PRESETS.iter().enumerate().map(|(i, preset)| {
                                button(("remote-preset", i), preset.name).on_click(cx.listener(move |this, _, window, cx| this.choose_remote_preset(Some(preset), window, cx)))
                            }))
                            .child(button("remote-preset-custom", t("custom-provider")).on_click(cx.listener(|this, _, window, cx| this.choose_remote_preset(None, window, cx)))),
                    )
                    .child(field(t("api-address"), &self.form.base_url))
                    .child(model_field)
                    .child(field(t("api-key"), &self.form.key))
                    .child(div().text_small().text_color(rgb(pal().faint)).child(match key_hint {
                        // Said only where it is so: with no keychain, the key went to an encrypted file.
                        Some(hint) if alcyo_agent::settings::Settings::secrets_in_file() => format!("{} {}", ta!("saved-key-leave-empty", hint = hint.to_string()), t("key-in-file")),
                        Some(hint) => ta!("saved-key-leave-empty", hint = hint.to_string()),
                        None => t("no-key-saved-it-is").to_string(),
                    }))
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .child(Quiet::new("save-settings").solid().label(t("save")).on_click(cx.listener(|this, _, window, cx| this.save_settings(window, cx))))
                            .child(button("test-settings", t("test")).on_click(cx.listener(|this, _, _, cx| this.test_settings(cx)))),
                    );
                // Where no board model can run on the device (the iPad), the remote one is the only choice.
                let local = crate::platform::local_models();
                let remote_shown = self.form.remote || !local;
                if remote_shown {
                    self.watch_models(cx);
                }
                let facts = (!remote_shown).then(|| self.model_facts("model-facts-board", model_facts::board_facts(), cx));
                div()
                    .flex()
                    .flex_col()
                    .child(intro(if !local && self.needs_model {
                        t("to-draw-the-board-remote")
                    } else if self.needs_model {
                        t("to-draw-the-board-download")
                    } else {
                        t("the-model-turns-what-is")
                    }))
                    .when(local, |d| d.child(section(None, vec![place.into_any_element()])))
                    .when(!remote_shown, |d| d.child(section(Some(t("models")), models)))
                    .when_some(facts, |d, facts| d.child(div().px_1().pt_2().child(facts)))
                    .when(remote_shown, |d| d.child(section(Some(t("remote-model")), vec![remote.into_any_element()])))
                    // Leaving the remote model takes effect on saving, like choosing it does.
                    .when(!self.form.remote && self.form.saved.enabled, |d| {
                        d.child(div().flex().pt_3().child(Quiet::new("save-local").solid().label(t("save")).on_click(cx.listener(|this, _, window, cx| this.save_settings(window, cx)))))
                    })
                    .when_some(self.form.note.clone(), |d, note| d.child(footnote(note.into(), pal().text)))
                    .when(forced, |d| d.child(footnote(t("the-command-line-chose-the").into(), pal().warning)))
                    .when(local_only, |d| d.child(footnote(t("this-meeting-is-local-only").into(), pal().warning)))
                    .into_any_element()
            }
            SettingsTab::Speech => {
                let (packs_aside, packs_rows, packs_foot) = self.packs_settings_section(cx);
                let speakers_here = self.packs.usable(alcyo_models::voice::Pack::Spk);
                let spk_under_way = self.packs.state(alcyo_models::voice::Pack::Spk).under_way();
                let spk_coming = if speakers_here { None } else { self.pack_progress(alcyo_models::voice::Pack::Spk, "diarize-spk", cx) };
                let listen = Listen::from_setting(&self.form.saved.listen);
                // The devices of one kind as radios: the system's default first, then each connected one, then
                // the chosen one if it is not connected now. A long list scrolls in its card.
                let devices = |key: &'static str, connected: &[alcyo_audio::Input], chosen: String, default: &'static str, missing: &'static str, set: fn(&mut Settings, String)| {
                    let entries = std::iter::once((String::new(), default.to_string()))
                        .chain(connected.iter().map(|i| (i.id.clone(), i.name.clone())))
                        .chain((!chosen.is_empty() && !connected.iter().any(|i| i.id == chosen)).then(|| (chosen.clone(), missing.to_string())));
                    div().id(key).flex().flex_col().max_h(px(236.)).overflow_y_scroll().children(entries.enumerate().map(|(i, (id, name))| {
                        let on = id == chosen;
                        div()
                            .id((key, i))
                            .flex()
                            .items_center()
                            .gap_3()
                            .px_4()
                            .py(px(theme::space::S))
                            .when(i > 0, |d| d.border_t_1().border_color(rgb(pal().line)))
                            .cursor_pointer()
                            .text_ui()
                            .hover(|d| d.bg(rgb(pal().selected)))
                            // A radio: a ring, filled when chosen.
                            .child(
                                div()
                                    .size(px(14.))
                                    .flex_none()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .rounded_full()
                                    .border_1()
                                    .border_color(rgb(if on { pal().text } else { pal().faint }))
                                    .when(on, |d| d.child(div().size(px(6.)).rounded_full().bg(rgb(pal().text)))),
                            )
                            .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().child(name))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let id = id.clone();
                                this.choose_listening(move |s| set(s, id), cx);
                            }))
                    }))
                };
                let listen_row = row(t("sound-from"), Some(listen_hint(listen))).child(segmented(
                    Listen::available()
                        .iter()
                        .copied()
                        .map(|choice_of| {
                            choice(gpui_kit::ElementId::Name(format!("listen-{}", choice_of.setting()).into()), listen_name(choice_of), listen == choice_of)
                                .on_click(cx.listener(move |this, _, _, cx| this.choose_listening(move |s| s.listen = choice_of.setting().into(), cx)))
                        })
                        .collect(),
                ));
                let microphones = devices("inputs", &self.inputs, self.form.saved.input.clone(), t("the-system-s-default-input"), t("the-chosen-input-not-connected"), |s, id| s.input = id);
                let outputs = devices("outputs", &self.outputs, self.form.saved.computer.clone(), t("the-system-s-default-output"), t("the-chosen-output-not-connected"), |s, id| s.computer = id);
                let system = self.speech_helper.is_some() && self.form.saved.system_speech;
                let language = self.form.saved.speech_language.clone();
                // Telling the language sentence by sentence is still an experiment; Apple's Automatic only
                // follows the Mac's language.
                let auto = if system { t("automatic") } else { t("automatic-experimental") };
                let languages = [("auto", auto), ("zh-CN", "中文"), ("en-US", "English"), ("ja-JP", "日本語")];
                let hint = if system {
                    t("apple-hears-one-language-at")
                } else {
                    t("automatic-tells-each-sentence-s")
                };
                let mut recognition: Vec<gpui_kit::AnyElement> = vec![];
                if self.speech_helper.is_some() {
                    let system = self.form.saved.system_speech;
                    recognition.push(
                        row(t("recognize-speech-with"), None)
                            .child(segmented(vec![
                                choice("speech-models".into(), t("speech-models"), !system).on_click(cx.listener(|this, _, _, cx| this.choose_speech(false, None, cx))),
                                choice("speech-apple".into(), "Apple", system).on_click(cx.listener(|this, _, _, cx| this.choose_speech(true, None, cx))),
                            ]))
                            .into_any_element(),
                    );
                }
                // The language's choices sit under its explanation, which is too long to share a line with them.
                recognition.push(
                    div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .px_4()
                        .py_3()
                        .child(div().text_ui().child(t("language-heard")))
                        .child(div().text_small().text_color(rgb(pal().muted)).child(hint))
                        .child(div().flex().pt_1().child(segmented(
                            languages
                                .into_iter()
                                .map(|(id, label)| {
                                    // A language without its voice pack shows that it would download one.
                                    let missing = !system && voice_packs::pack_for_language(id).is_some_and(|pack| !self.packs.usable(pack));
                                    choice(gpui_kit::ElementId::Name(format!("speech-language-{id}").into()), label, language == id)
                                        .when(missing, |q| q.child(icon("download").size(px(11.))))
                                        .on_click(cx.listener(move |this, _, _, cx| this.choose_speech(this.form.saved.system_speech, Some(id), cx)))
                                })
                                .collect(),
                        )))
                        .into_any_element(),
                );
                // The language chosen has no pack: offered here.
                if let Some(pack) = voice_packs::pack_for_language(&language).filter(|pack| !system && !self.packs.usable(*pack)) {
                    let name = languages.iter().find(|(id, _)| *id == language).map_or("", |(_, label)| *label);
                    recognition.push(
                        row(t("vp-packs"), None)
                            .child(div().flex_1().text_small().text_color(rgb(pal().muted)).child(ta!("vp-needs-pack", language = name.to_string(), size = voice_packs::mb(pack.size()))))
                            .child(Quiet::new("speech-language-get").outline().icon("download", 13.).label(t("vp-download")).on_click(cx.listener(move |this, _, _, cx| this.packs_download(&[pack], cx))))
                            .into_any_element(),
                    );
                }
                let glossary = self.glossary_card(cx);
                div()
                    .flex()
                    .flex_col()
                    .child(intro(t("what-is-heard-and-how")))
                    .child(section(Some(t("listen-to-2")), vec![listen_row.into_any_element()]))
                    // The iPad has one input, which the system routes (a headset, AirPods), so there is nothing to choose.
                    .when(listen.microphone() && !cfg!(target_os = "ios"), |d| d.child(section(Some(t("microphone")), vec![microphones.into_any_element()])))
                    .when(listen.computer(), |d| d.child(section(Some(t("device-sound-2")), vec![outputs.into_any_element()])))
                    .when(listen.computer() && cfg!(target_os = "macos"), |d| d.child(footnote(t("on-a-mac-hearing-the").into(), pal().muted)))
                    .child(section(Some(t("recognition")), recognition))
                    // The voice packs, each to download or delete, with how far a download is.
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(theme::space::S))
                            .pt_6()
                            .child(div().flex().justify_between().px_1().font_family(theme::MONO).text_label().text_color(rgb(pal().faint)).child(t("vp-packs").to_uppercase()).child(packs_aside))
                            .child(div().flex().flex_col().border_1().border_color(rgb(pal().line)).rounded(px(3.)).bg(rgb(pal().raised)).overflow_hidden().children(packs_rows.into_iter().enumerate().map(|(i, r)| div().when(i > 0, |d| d.border_t_1().border_color(rgb(pal().line))).child(r))))
                            .child(packs_foot),
                    )
                    .child(section(Some(t("glossary-2")), glossary))
                    .when_some(self.form.glossary_note.clone(), |d, note| d.child(footnote(note.into(), pal().muted)))
                    .child(section(
                        Some(t("during-the-meeting")),
                        vec![
                            row(t("tell-speakers-apart-by-voice"), Some(if speakers_here { t("new-voices-are-named-a") } else { t("vp-needs-spk") }))
                                // Without its pack the switch is grey, with the pack offered beside it.
                                .when_some(spk_coming, |d, coming| d.child(coming))
                                .when(!speakers_here && !spk_under_way, |d| {
                                    d.child(Quiet::new("diarize-get").outline().icon("download", 13.).label(ta!("vp-download-size", size = voice_packs::mb(alcyo_models::voice::Pack::Spk.size()))).on_click(cx.listener(|this, _, _, cx| this.packs_download(&[alcyo_models::voice::Pack::Spk], cx))))
                                })
                                .child(Switch::new("diarize").checked(self.form.saved.diarize && speakers_here).map(|s| gpui_kit::component::Disableable::disabled(s, !speakers_here)).accessibility_label(t("tell-speakers-apart-by-voice")).on_click(cx.listener(move |this, checked: &bool, _, cx| {
                                    this.form.saved.diarize = *checked;
                                    save_setting(this, cx);
                                })))
                                .into_any_element(),
                            row(t("turn-to-the-page-being"), Some(t("otherwise-the-board-s-corner")))
                                .child(Switch::new("turn-pages").checked(self.form.saved.turn_pages).accessibility_label(t("turn-to-the-page-being")).on_click(cx.listener(move |this, checked: &bool, _, cx| {
                                    this.form.saved.turn_pages = *checked;
                                    save_setting(this, cx);
                                })))
                                .into_any_element(),
                        ],
                    ))
                    .when_some(self.hearing.clone(), |d, with| d.child(footnote(ta!("hearing-with-models", models = with.to_string()).into(), pal().faint)))
                    .into_any_element()
            }
            SettingsTab::General => {
                let (sample_strokes, sample_w, sample_h, sample_started) = self.hand_sample();
                let proxy = self.form.saved.proxy.clone();
                let language = self.form.saved.interface_language.clone();
                // The interface's language: each named in itself, so it can be found whatever is shown now,
                // or the system's. Earlier versions kept Simplified Chinese as "zh".
                let chosen = if language == "zh" { "zh-Hans" } else { language.as_str() };
                let shown = crate::i18n::LANGUAGES.iter().find(|(code, _)| *code == chosen).map_or(t("system"), |(_, name)| *name);
                let workbench = cx.entity().downgrade();
                let chosen = chosen.to_string();
                let language_menu = Button::new("interface-language")
                    .small()
                    .outline()
                    .min_w(px(150.))
                    .label(shown)
                    .dropdown_caret(true)
                    .dropdown_menu(move |menu, _, _| {
                        let choices = std::iter::once(("auto", t("system"))).chain(crate::i18n::LANGUAGES.iter().copied());
                        choices.enumerate().fold(menu.min_w(px(180.)).max_h(px(420.)).scrollable(true), |menu, (i, (code, name))| {
                            let workbench = workbench.clone();
                            let menu = menu.item(PopupMenuItem::new(name).checked(chosen == code).on_click(move |_, window, cx| {
                                let _ = workbench.update(cx, |this, cx| this.choose_language(code, window, cx));
                            }));
                            // The system's choice stands apart from the languages.
                            if i == 0 { menu.separator() } else { menu }
                        })
                    });
                let look = self.form.saved.appearance.clone();
                let search = row(
                    t("search-meetings-by-meaning"),
                    Some(t("finds-what-was-said-in")),
                )
                .child(Switch::new("meeting-search").checked(self.form.saved.meeting_search).accessibility_label(t("search-meetings-by-meaning")).on_click(cx.listener(|this, on: &bool, _, cx| this.set_meeting_search(*on, cx))));
                // How the search's model is doing belongs to its row.
                let search = div().child(search).when_some(self.search_status(), |d, (text, failed)| {
                    d.child(div().px_4().pb_3().mt(px(-4.)).text_small().text_color(rgb(if failed { pal().danger } else { pal().accent })).child(text))
                });
                let proxy_row = div()
                    .child(
                        row(t("network-proxy"), Some(t("for-downloading-models-and-for"))).child(segmented(
                            [("system", t("system")), ("custom", t("custom")), ("off", t("none-2"))]
                                .into_iter()
                                .map(|(id, label)| choice(gpui_kit::ElementId::Name(format!("proxy-{id}").into()), label, proxy == id).on_click(cx.listener(move |this, _, _, cx| this.choose_proxy(id, cx))))
                                .collect(),
                        )),
                    )
                    .when(proxy == "custom", |d| {
                        d.child(
                            div()
                                .flex()
                                .flex_col()
                                .gap_1()
                                .px_4()
                                .pb_4()
                                .child(crate::scribble::field(&self.form.proxy_url, Input::new(&self.form.proxy_url)))
                                .child(div().text_small().text_color(rgb(pal().muted)).child(t("http-host-port-or-socks5")))
                                .child(div().flex().gap_2().pt_1().child(div().flex_1().child(crate::scribble::field(&self.form.proxy_user, Input::new(&self.form.proxy_user)))).child(div().flex_1().child(crate::scribble::field(&self.form.proxy_password, Input::new(&self.form.proxy_password).mask_toggle()))))
                                .child(div().text_small().text_color(rgb(pal().muted)).child(t("only-if-the-proxy-asks")))
                                .when_some(self.form.proxy_note.clone(), |d, note| d.child(div().text_small().text_color(rgb(pal().danger)).child(note))),
                        )
                    });
                div()
                    .flex()
                    .flex_col()
                    .child(section(
                        Some(t("look")),
                        vec![
                            row(t("language"), Some(t("the-board-and-summary-follow"))).child(language_menu).into_any_element(),
                            row(t("appearance"), None)
                                .child(segmented(
                                    [("auto", t("system")), ("light", t("light")), ("dark", t("dark"))]
                                        .into_iter()
                                        .map(|(id, label)| choice(gpui_kit::ElementId::Name(format!("appearance-{id}").into()), label, look == id).on_click(cx.listener(move |this, _, _, cx| this.choose_appearance(id, cx))))
                                        .collect(),
                                ))
                                .into_any_element(),
                            row(t("reduce-motion"), Some(t("reduce-motion-hint")))
                                .child(Switch::new("reduce-motion").checked(self.form.saved.reduce_motion).accessibility_label(t("reduce-motion")).on_click(cx.listener(|this, on: &bool, _, cx| this.set_reduce_motion(*on, cx))))
                                .into_any_element(),
                            row(
                                t("handwriting"),
                                Some(t("a-messier-hand-leans-and")),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_none()
                                    .items_center()
                                    .gap_2()
                                    .w(px(240.))
                                    .child(div().text_small().text_color(rgb(pal().muted)).child(t("neat")))
                                    .child(Slider::new(&self.form.messy).accessibility_label(t("how-messy-the-handwriting-is")).flex_1().min_w_0())
                                    .child(div().text_small().text_color(rgb(pal().muted)).child(t("messy"))),
                            )
                            .into_any_element(),
                            row(t("board-look"), Some(t("board-look-hint")))
                                .child(segmented(
                                    [(true, "board-look-mono", t("board-look-mono")), (false, "board-look-colour", t("board-look-colour"))]
                                        .into_iter()
                                        .map(|(on, id, label)| choice(gpui_kit::ElementId::Name(id.into()), label, self.form.saved.board_mono == on).on_click(cx.listener(move |this, _, _, cx| this.choose_mono(on, cx))))
                                        .collect(),
                                ))
                                .into_any_element(),
                            row(t("chinese-handwriting"), Some(t("chinese-handwriting-hint")))
                                .child(segmented(
                                    [(false, "chinese-hand-standard", t("chinese-hand-standard")), (true, "chinese-hand-shouji", t("chinese-hand-shouji"))]
                                        .into_iter()
                                        .map(|(on, id, label)| choice(gpui_kit::ElementId::Name(id.into()), label, self.form.saved.shouji == on).on_click(cx.listener(move |this, _, _, cx| this.choose_shouji(on, cx))))
                                        .collect(),
                                ))
                                .into_any_element(),
                            // The hand itself, on a strip of the board's paper, written out again as it changes.
                            div()
                                .px_4()
                                .py_3()
                                .bg(rgb(theme::board().paper))
                                .child(crate::splash::written(sample_strokes, sample_w, sample_h, sample_started, HAND_SAMPLE_WRITING, window))
                                .into_any_element(),
                            div().px_4().child(self.shouji_license_view("shouji-license", cx)).into_any_element(),
                        ],
                    ))
                    .child(section(
                        Some(t("meetings-2")),
                        vec![
                            search.into_any_element(),
                            row(
                                t("keep-the-meeting-s-audio"),
                                Some(t("saves-what-is-heard-beside")),
                            )
                            .child(Switch::new("keep-audio").checked(self.form.saved.keep_audio).accessibility_label(t("keep-the-meeting-s-audio")).on_click(cx.listener(|this, on: &bool, _, cx| this.set_keep_audio(*on, cx))))
                            .into_any_element(),
                            row(t("float-when-away"), Some(t("float-when-away-hint")))
                                .child(Switch::new("float-when-away").checked(self.float.prefs.when_away).accessibility_label(t("float-when-away")).on_click(cx.listener(|this, on: &bool, _, cx| this.set_float_when_away(*on, cx))))
                                .into_any_element(),
                        ],
                    ))
                    .child(section(Some(t("network")), vec![proxy_row.into_any_element()]))
                    .into_any_element()
            }
            SettingsTab::Shortcuts => {
                let mut list = div().flex().flex_col().child(intro(t("click-a-shortcut-then-press")));
                for group in [Group::Meeting, Group::Board, Group::App] {
                    let mut rows: Vec<gpui_kit::AnyElement> = vec![];
                    for (i, (action, ..)) in ACTIONS.iter().enumerate().filter(|(_, a)| a.2 == group) {
                        let action = *action;
                        let waiting = self.recording_keys == Some(action);
                        let shown = if waiting { t("press-keys").to_string() } else { self.keys.label(action).unwrap_or_else(|| t("none-2").to_string()) };
                        let note = self.keys_note.clone().filter(|_| waiting);
                        rows.push(
                            div()
                                .child(
                                    row(action.name(), None).py(px(theme::space::S)).child(
                                        div()
                                            .flex()
                                            .flex_none()
                                            .items_center()
                                            .gap_2()
                                            .when(self.keys.changed(action) && !waiting, |d| {
                                                d.child(Quiet::new(("shortcut-reset", i)).label(t("reset")).on_click(cx.listener(move |this, _, _, cx| {
                                                    this.keys.reset(action);
                                                    this.save_shortcuts();
                                                    cx.notify();
                                                })))
                                            })
                                            .child(
                                                Quiet::new(("shortcut", i))
                                                    .map(|b| if waiting { b.solid() } else { b.outline() })
                                                    .min_w(px(120.))
                                                    .label(shown)
                                                    .on_click(cx.listener(move |this, _, window, cx| {
                                                        this.recording_keys = Some(action);
                                                        this.keys_note = None;
                                                        // The keys go to the board's handler, which takes them while a shortcut waits.
                                                        window.focus(&this.focus, cx);
                                                        cx.notify();
                                                    })),
                                            ),
                                    ),
                                )
                                .when_some(note, |d, note| d.child(div().px_4().pb_3().text_small().text_color(rgb(pal().danger)).child(note)))
                                .into_any_element(),
                        );
                    }
                    list = list.child(section(Some(group.name()), rows));
                }
                let fixed: Vec<String> = FIXED.iter().map(|(k, id)| format!("{} · {}", Keys::parse(k).map(|k| k.label()).unwrap_or_default(), t(id))).collect();
                list.child(footnote(ta!("always-the-same-keys", keys = fixed.join(t("list-separator"))).into(), pal().muted).pt_3())
                    .when(!self.keys.custom().is_empty(), |d| {
                        d.child(div().pt_4().child(button("shortcuts-reset-all", t("reset-all-shortcuts")).on_click(cx.listener(|this, _, _, cx| {
                            this.keys.reset_all();
                            this.recording_keys = None;
                            this.keys_note = None;
                            this.save_shortcuts();
                            cx.notify();
                        }))))
                    })
                    .into_any_element()
            }
            SettingsTab::Storage => self.desktop_storage(cx),
            SettingsTab::People if crate::platform::ipad_layout() => div().into_any_element(),
            SettingsTab::People => self.desktop_people(cx),
            SettingsTab::Scenes => self.desktop_scenes(cx),
            SettingsTab::About => {
                let update: gpui_kit::AnyElement = match &self.update {
                    _ if self.prefix.is_none() => div().text_small().text_color(rgb(pal().muted)).child(t("installed-copies-update")).into_any_element(),
                    UpdateState::Idle => button("check-update", t("check-for-updates")).on_click(cx.listener(|this, _, _, cx| { this.check_for_update(); cx.notify(); })).into_any_element(),
                    UpdateState::Checking => div().text_ui().text_color(rgb(pal().muted)).child(t("checking")).into_any_element(),
                    UpdateState::UpToDate => div().flex().items_center().gap_2().child(div().text_ui().text_color(rgb(pal().muted)).child(t("up-to-date"))).child(button("check-update", t("check-again")).on_click(cx.listener(|this, _, _, cx| { this.check_for_update(); cx.notify(); }))).into_any_element(),
                    UpdateState::Available(release) => Quiet::new("install-update").solid().label(format!("{} {} · {}", t("install"), release.version, crate::storage::human(release.size))).on_click(cx.listener(|this, _, _, cx| this.install_update(cx))).into_any_element(),
                    UpdateState::Installing { release, progress } => {
                        let text = match progress {
                            Some(p) if p.total == 0 => t("starting").to_string(),
                            Some(p) if p.done >= p.total => t("verifying-and-installing").to_string(),
                            Some(p) => format!("{} / {}", crate::storage::human(p.done), crate::storage::human(p.total)),
                            None => t("starting").to_string(),
                        };
                        let fraction = progress.as_ref().filter(|p| p.total > 0).map_or(0.0, |p| (p.done as f32 / p.total as f32).clamp(0.0, 1.0));
                        div().w(px(200.)).flex().flex_col().gap_1()
                            .child(div().text_small().child(format!("{} {text}", release.version)))
                            .child(div().h(px(4.)).w_full().rounded(px(2.)).bg(rgb(pal().track)).child(div().h_full().rounded(px(2.)).w(gpui_kit::relative(fraction)).bg(rgb(pal().strong))))
                            .into_any_element()
                    }
                    UpdateState::ReadyToRestart(_) => Quiet::new("restart-update").solid().label(t("save-and-restart")).on_click(cx.listener(|this, _, _, cx| this.restart(cx))).into_any_element(),
                    UpdateState::Failed(_) => button("check-update", t("try-again")).on_click(cx.listener(|this, _, _, cx| { this.check_for_update(); cx.notify(); })).into_any_element(),
                };
                let update_hint: Option<String> = match &self.update {
                    UpdateState::Available(release) if !release.notes.is_empty() => Some(release.notes.clone()),
                    UpdateState::ReadyToRestart(release) => Some(ta!("version-installed-restart", version = release.version.to_string())),
                    UpdateState::Failed(error) => Some(error.clone()),
                    _ => None,
                };
                let failed = matches!(self.update, UpdateState::Failed(_));
                // The app itself: its mark, its name and version, and its update.
                let app = div()
                    .flex()
                    .items_center()
                    .gap_4()
                    .px_4()
                    .py_4()
                    .child(div().size(px(44.)).flex_none().flex().items_center().justify_center().rounded(px(10.)).bg(rgb(pal().strong)).child(icon("pencil").size(px(20.)).text_color(rgb(pal().on_strong))))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(div().text_title().font_weight(gpui_kit::FontWeight::SEMIBOLD).child("Alcyo"))
                            .child(div().font_family(theme::MONO).text_small().text_color(rgb(pal().muted)).child(ta!("version-number", version = alcyo_update::VERSION)))
                            .when_some(update_hint, |d, hint| d.child(div().pt_1().text_small().text_color(rgb(if failed { pal().danger } else { pal().muted })).child(hint))),
                    )
                    .child(update);
                let folder = self.store.as_ref().map(|store| store.folder());
                let mut storage: Vec<gpui_kit::AnyElement> = vec![];
                if let Some(folder) = folder {
                    let shown = folder.display().to_string();
                    storage.push(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_6()
                            .px_4()
                            .py_3()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .gap(px(2.))
                                    .child(div().text_ui().child(t("meetings")))
                                    .child(div().font_family(theme::MONO).text_small().text_color(rgb(pal().muted)).overflow_hidden().text_ellipsis().whitespace_nowrap().child(shown)),
                            )
                            .child(button("open-data", t("open-folder")).on_click(cx.listener(move |_, _, _, cx| {
                                let _ = std::fs::create_dir_all(&folder);
                                cx.open_with_system(&folder);
                            })))
                            .into_any_element(),
                    );
                }
                div()
                    .flex()
                    .flex_col()
                    .child(section(None, vec![app.into_any_element()]))
                    .when(!storage.is_empty(), |d| d.child(section(Some(t("on-this-computer-2")), storage)))
                    .into_any_element()
            }
        };
        // Every tab, with or without a board model: speech works without one, and can be set up first.
        let tabs: Vec<(SettingsTab, &'static str, &'static str)> = vec![
            (SettingsTab::General, "settings", t("general")),
            (SettingsTab::Scenes, "scene", t("scene-tab")),
            (SettingsTab::People, "people", t("ppl-people")),
            (SettingsTab::Model, "chip", t("board-model")),
            (SettingsTab::Speech, "mic", t("speech")),
            (SettingsTab::Storage, "folder", t("storage")),
            (SettingsTab::Shortcuts, "keyboard", t("shortcuts")),
            (SettingsTab::About, "info", t("about")),
        ];
        // The title, the tabs and the page share one column, so their edges line up.
        let settings = div()
            .id("settings-page")
            .occlude()
            .absolute()
            .size_full()
            .bg(rgb(pal().paper))
            .flex()
            .justify_center()
            // The same ground in the margins, and the same column, as the Meetings page.
            .child(div().absolute().size_full().child(ground_layer(&self.ground)))
            .child(
                div()
                    .w_full()
                    .max_w(px(LIBRARY_W + 80.))
                    .h_full()
                    .flex()
                    .flex_col()
                    .pt_8()
                    .child(div().px_10().pb_3().text_page().font_weight(gpui_kit::FontWeight::MEDIUM).child(t("settings")))
                    // The tabs wrap onto another row where the window is too narrow for them, so each can be reached.
                    .child(div().mx_10().flex().flex_wrap().items_center().gap_x_1().flex_none().border_b_1().border_color(rgb(pal().line)).children(tabs.into_iter().map(|(t, glyph, label)| {
                        let on = t == tab;
                        div()
                            .id(label)
                            .h(px(40.))
                            .flex_none()
                            .whitespace_nowrap()
                            .flex()
                            .items_center()
                            .gap(px(theme::space::S))
                            .px_3()
                            .border_b_2()
                            .border_color(rgb(if on { pal().text } else { pal().paper }))
                            .cursor_pointer()
                            .text_ui()
                            .child(icon(glyph).size(px(13.)).text_color(rgb(if on { pal().text } else { pal().faint })))
                            .map(|d| if on { d.font_weight(gpui_kit::FontWeight::MEDIUM) } else { d.text_color(rgb(pal().muted)).hover(|d| d.text_color(rgb(pal().text))) })
                            .child(label)
                            // Scenes are new (#389), and say so as the demo does.
                            .when(t == SettingsTab::Scenes, |d| {
                                let mut soft: gpui_kit::Hsla = rgb(pal().accent).into();
                                soft.a = if theme::is_dark() { 0.22 } else { 0.1 };
                                d.child(div().px(px(5.)).py(px(1.)).rounded(px(2.)).bg(soft).text_color(rgb(pal().accent)).map(|d| if crate::i18n::chinese() { d.text_size(px(10.5)) } else { d.font_family(theme::MONO).text_size(px(9.5)) }).child(crate::i18n::t("ppl-new-badge")))
                            })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.settings_tab = t;
                                this.scenes.open = None;
                                cx.notify();
                            }))
                    })))
                    .child(div().id(gpui_kit::ElementId::Name(settings_page_id(self.settings_tab, self.scenes.open).into())).flex_1().min_h_0().overflow_y_scroll().child(div().px_10().pb_12().child(page))),
            );
        let summary_panel = (self.panel == Panel::Summary).then(|| self.summary_panel(editable, cx));
        let export_panel = (self.panel == Panel::Export).then(|| self.export_panel(cx));
        let share_panel = (self.panel == Panel::Share).then(|| self.share_panel(cx));
        let diag_panel = (self.panel == Panel::Diagnostics && !ipad).then(|| self.diag_panel(cx));
        let import_panel = (self.panel == Panel::Import).then(|| self.import_panel(cx));
        let speakers_panel = (self.panel == Panel::Speakers).then(|| self.speakers_panel(editable, cx));
        // A dialog for what is done in one go, over a dimmed window; clicking outside closes it.
        let dialog = |title: &'static str, body: gpui_kit::Stateful<gpui_kit::Div>, cx: &mut Context<Self>| {
            // On the iPad a floating card over the whole screen, wherever the transcript card or anything else is.
            if ipad {
                return self.ipad_dialog(title, body, cx);
            }
            let mut veil: Hsla = rgb(pal().strong).into();
            veil.a = 0.18;
            div()
                .id("dialog-veil")
                .occlude()
                .absolute()
                // Pinned to the corner: left to its static place it starts below whatever is in the flow before it.
                .top_0()
                .left_0()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .bg(veil)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.panel = Panel::Transcript;
                    cx.notify();
                }))
                .child(
                    div()
                        .id("dialog")
                        .occlude()
                        .w(px(520.))
                        .max_h(gpui_kit::relative(0.82))
                        .flex()
                        .flex_col()
                        .bg(rgb(pal().raised))
                        .border_1()
                        .border_color(rgb(pal().raised_line))
                        .rounded(px(3.))
                        .shadow(theme::shadow(theme::Lift::Sheet))
                        .on_click(|_, _, cx| cx.stop_propagation())
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .pl_5()
                                .pr_2()
                                .pt_3()
                                .pb_1()
                                .child(div().text_heading().font_weight(gpui_kit::FontWeight::SEMIBOLD).child(title))
                                .child(icon_button("close-dialog", "x", t("close-esc")).on_click(cx.listener(|this, _, _, cx| {
                                    this.panel = Panel::Transcript;
                                    cx.notify();
                                }))),
                        )
                        .child(body.px_5().pb_5().pt_2()),
                )
        };
        let in_dialog = matches!(self.panel, Panel::Export | Panel::Import | Panel::Share | Panel::Diagnostics);
        let mut overlay: Option<gpui_kit::AnyElement> = match self.panel {
            Panel::Export if ipad => export_panel.map(|body| self.ipad_dialog_with(t("export"), Some(self.export_meta()), body, cx).into_any_element()),
            Panel::Export => export_panel.map(|body| dialog(t("export"), body, cx).into_any_element()),
            Panel::Share => share_panel.map(|body| dialog(t("share"), body, cx).into_any_element()),
            // On the iPad a popover from the export button (round 6, C); a desktop keeps its dialog.
            Panel::Diagnostics if ipad => Some(self.ipad_diag_popover(window, cx)),
            Panel::Diagnostics => diag_panel.map(|body| dialog(t("diag-title"), body, cx).into_any_element()),
            Panel::Import => import_panel.map(|body| dialog(t("import"), body, cx).into_any_element()),
            Panel::Library => Some(
                div()
                    .id("library-page")
                    .occlude()
                    .absolute()
                    .size_full()
                    // Plain paper: no dots behind a page of names and times.
                    .bg(rgb(pal().paper))
                    .flex()
                    .justify_center()
                    .child(
                        div()
                            .w_full()
                            .max_w(px(LIBRARY_PAGE_W + 2. * LIBRARY_PAD))
                            .h_full()
                            .flex()
                            .flex_col()
                            .px(px(LIBRARY_PAD))
                            .pt_8()
                            .child(self.library_header(cx))
                            .child(library),
                    )
                    .into_any_element(),
            ),
            _ => None,
        };
        // Never over a meeting with something in it, even in the frame before `pump` has seen it (`Preparing::covers`).
        let preparing_page = self.preparing.as_ref().filter(|p| p.covers(|| shows_something(&self.live))).map(|p| {
            let fraction = p.fraction();
            let (title, detail) = if p.first_time {
                (
                    t("getting-ready-for-the-first"),
                    if cfg!(target_os = "ios") { t("ipad-model-compiling") } else { t("the-model-is-compiling-for") },
                )
            } else {
                (t("getting-the-model-ready"), t("this-is-taking-longer-than"))
            };
            let stage = if p.done > 0 {
                t("almost-done")
            } else if p.total > 0 && p.first_time {
                t("compiling-shaders")
            } else if p.total > 0 {
                t("preparing")
            } else {
                t("loading-the-model")
            };
            div().id("preparing").occlude().absolute().size_full().flex().items_center().justify_center().bg(rgb(pal().paper)).child(
                div()
                    .w(px(420.))
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(div().text_page().font_weight(gpui_kit::FontWeight::SEMIBOLD).child(title))
                    .child(div().text_ui().text_color(rgb(pal().muted)).child(detail))
                    .child(ProgressBar::new("preparing-progress").value(fraction * 100.0))
                    .child(div().flex().justify_between().text_small().text_color(rgb(pal().faint)).child(stage).child(ta!("about-percent", percent = (fraction * 100.0).round())))
                    .child(div().text_small().text_color(rgb(pal().faint)).child(t("you-can-carry-on-meanwhile")))
                    // A plain link under the text, centred: a boxed button looked out of place on this quiet page.
                    .child(
                        div().flex().justify_center().pt_1().child(
                            div()
                                .id("preparing-dismiss")
                                .text_ui()
                                .text_color(rgb(pal().muted))
                                .underline()
                                .cursor_pointer()
                                .hover(|d| d.text_color(rgb(pal().text)))
                                .active(|d| d.opacity(0.6))
                                .child(t("carry-on"))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    if let Some(preparing) = &mut this.preparing {
                                        preparing.dismissed = true;
                                    }
                                    cx.notify();
                                })),
                        ),
                    ),
            )
        });
        // Over the board, where a message can't be missed, and never on top of the controls.
        let dismissable = self.notice.is_some();
        let fix_model = dismissable && self.status == ModelStatus::Failed && !self.needs_model;
        let info = self.info.clone();
        // On the desktop the tidy's details open under the title bar, as information (the iPad's under its pill).
        let tidied_more = (!crate::platform::ipad_layout() && self.tidying.is_none() && self.tidied_by_rule == Some(true)).then(|| self.tidy_said.details());
        let mut away_notices = self.away_notices(&float, cx);
        away_notices.extend(self.tail_notice(&float, cx));
        let notices = (view_only.is_some() || banner.is_some() || info.is_some() || tidied_more.is_some() || !away_notices.is_empty()).then(|| {
            div()
                .absolute()
                .top(px(if offering { 48. } else { 12. }))
                .left_0()
                .right_0()
                .flex()
                .flex_col()
                .items_center()
                .gap_1()
                .when_some(view_only, |d, text| d.child(float().max_w(px(560.)).px_3().py(px(theme::space::S)).text_ui().child(text)))
                .when_some(banner, |d, text| {
                    // In a row as wide as the board, so on a narrow board it wraps rather than running off both
                    // edges (submit.png, 1200 x 760).
                    d.child(div().w_full().px_3().flex().justify_center().child(
                        float()
                            .max_w(px(560.))
                            .min_w_0()
                            .pl_3()
                            .pr_1()
                            .py(px(4.))
                            .gap_2()
                            .text_ui()
                            .text_color(rgb(pal().danger))
                            .bg(rgb(pal().danger_soft))
                            .child(div().flex_1().min_w_0().py(px(2.)).child(text))
                            // A start that failed is fixed in the model's settings: the way there, beside why.
                            .when(fix_model, |d| {
                                d.child(div().flex_none().child(button("notice-model-settings", t("open-board-model-settings")).on_click(cx.listener(|this, _, _, cx| {
                                    this.notice = None;
                                    this.open_model_settings(cx);
                                }))))
                            })
                            // What went wrong once can be put away; a meeting still unsaved stays said.
                            .when(dismissable, |d| {
                                d.child(icon_button("dismiss-notice", "x", t("dismiss")).on_click(cx.listener(|this, _, _, cx| {
                                    this.notice = None;
                                    cx.notify();
                                })))
                            })
                            .when(!dismissable, |d| d.pr_3()),
                    ))
                })
                .children(away_notices)
                .when_some(tidied_more, |d, text| {
                    d.child(
                        float()
                            .id("tidied-more")
                            .max_w(px(560.))
                            .pl_3()
                            .pr_1()
                            .py(px(4.))
                            .gap_2()
                            .text_ui()
                            .child(div().flex_1().min_w_0().py(px(2.)).child(text))
                            .child(icon_button("dismiss-tidied", "x", t("dismiss")).on_click(cx.listener(|this, _, _, cx| {
                                this.tidied_by_rule = None;
                                cx.notify();
                            }))),
                    )
                })
                .when_some(info, |d, text| {
                    d.child(
                        float()
                            .id("info-notice")
                            .max_w(px(560.))
                            .pl_3()
                            .pr_1()
                            .py(px(4.))
                            .gap_2()
                            .text_ui()
                            .child(div().flex_1().min_w_0().py(px(2.)).child(text))
                            .child(icon_button("dismiss-info", "x", t("dismiss")).on_click(cx.listener(|this, _, _, cx| {
                                this.info = None;
                                cx.notify();
                            }))),
                    )
                })
        });
        // An empty board says what to do with it, and offers the shapes a meeting can start from. Marks drawn by
        // hand are on it too, so the first stroke puts the welcome away: as soon as the pen comes down, not when it
        // lifts. The eraser leaves nothing behind, so it does not.
        let stroking = self.ink.borrow().scribble.is_some() && self.ink.borrow().mark_tool != ERASER;
        let blank = editable && pages <= 1 && !stroking && self.live.lines.is_empty() && self.live.graph.nodes.is_empty() && self.live.graph.underlay().is_none() && !self.live.graph.has_annotations();
        // An empty board says what it is for: its headline written by the board's own pen, the keys to begin
        // with, the templates to start from, and that a file can be dropped on it.
        let headline = t("talk-and-the-board-draws");
        if blank && self.welcome_line.as_ref().is_none_or(|(text, ..)| text != headline) {
            let (strokes, w, h) = crate::splash::written_line(&mut self.ink.borrow_mut().glyphs, headline, WELCOME_SIZE);
            self.welcome_line = Some((headline.to_string(), strokes, w, h, Instant::now()));
        }
        let written = self.welcome_line.clone().filter(|_| blank).map(|(_, strokes, w, h, started)| crate::splash::written(strokes, w, h, started, WELCOME_WRITING, window));
        // The scene this meeting is in, chosen above the templates, which are then the scene's own (#389).
        // Only before the meeting starts: once listening, its scene is kept (TestFlight 0.36.0, item 5).
        let scene_row = (blank && self.open_import().is_none() && self.store.is_some() && !self.pipeline.listening()).then(|| self.scene_welcome(cx));
        let scene = self.meeting_scene();
        // Said before the listen button is pressed rather than after, when listening would only be refused.
        let needs_pack = self.packs_missing();
        // The board's own width, the window less the panes beside it: on a board too narrow for the welcome's words
        // (720 x 480 with both panes, tinyfix37-meeting-720.png) the line saying why is left out, its link kept.
        let board_w = f32::from(window.viewport_size().width) - if sidebar_shown { SIDEBAR_W } else { 0. } - if side_shown { SIDE_W } else { 0. };
        let pack_words = ipad || (board_w * 0.92).min(WELCOME_W) >= 220.;
        // On the iPad, what fits the band it is laid in (ipad.rs): short, the shortcuts go first, then the drop line.
        let (keys_row, drop_row) = if ipad {
            let [_, top, _, bottom] = self.ipad_insets(window);
            let band = ipad::welcome_band(f32::from(window.viewport_size().height), top, bottom, None);
            (band.keys, band.drop)
        } else {
            (true, true)
        };
        let welcome = (blank && self.open_import().is_none()).then(|| {
            // Written on the board, so in the board's colours.
            let pal = theme::board;
            let starts: Vec<(String, Vec<String>)> = if scene == alcyo_agent::scene::Scene::General {
                templates().into_iter().map(|(name, topics)| (name.to_string(), topics)).chain(self.form.saved.templates.iter().cloned()).take(6).collect()
            } else {
                scenes_ui::templates(scene).into_iter().chain(self.form.saved.templates.iter().cloned()).take(6).collect()
            };
            let hint_key = |text: String| keycap(text).h(px(20.)).px(px(6.)).border_color(rgb(pal().line)).bg(rgb(pal().surface)).text_color(rgb(pal().text));
            let hint = |keys: Option<String>, label: &'static str| {
                keys.map(|keys| div().flex().items_center().gap(px(theme::space::S)).child(hint_key(keys)).child(div().text_small().text_color(rgb(pal().muted)).child(label)))
            };
            let dot = || div().size(px(3.)).rounded_full().bg(rgb(pal().line));
            // Rows of three, or two when that leaves no card alone on its row.
            let per_row = if starts.len() % 3 != 1 || starts.len() < 3 { 3.0 } else { 2.0 };
            let card_w = (WELCOME_W - (per_row - 1.0) * 8.0) / per_row;
            let rule = || div().flex_1().h(px(1.)).bg(rgb(pal().line));
            // On the desktop it keeps above the tools along the bottom: on a short board (1024 x 700, small.png) the
            // templates ran under them and the headline off the top. It is centred while it fits (the auto margins)
            // and scrolls from its top when it does not. The iPad lays it between its bars and its dock already, and
            // centres and scrolls it the same way.
            div()
                .id("welcome-area")
                .absolute()
                .top_0()
                .left_0()
                .right_0()
                .flex()
                .flex_col()
                .items_center()
                .map(|d| if ipad { d.bottom_0() } else { d.bottom(px(TOOLS_H + TOOLS_GAP)) })
                .overflow_y_scroll()
                .child(
                // Its words are written over the board, and a stroke may start on them; only its buttons, tapped with
                // the Pencil too, keep the touch from the board under them.
                div()
                    .id("welcome")
                    .flex_none()
                    .my_auto()
                    .py(px(theme::space::L))
                    .w(px(WELCOME_W))
                    .max_w(gpui_kit::relative(0.92))
                    .flex()
                    .flex_col()
                    .items_center()
                    .text_center()
                    .map(|d| match written {
                        Some(line) => d.child(line),
                        None => d.child(div().text_page().child(headline)),
                    })
                    .child(div().mt(px(theme::space::M)).max_w(px(400.)).text_ui().line_height(px(21.)).text_color(rgb(pal().muted)).child(t("flows-notes-decisions-and-to")))
                    .when(keys_row, |d| d.child(
                        div()
                            .mt(px(theme::space::XL))
                            .flex()
                            .flex_wrap()
                            .justify_center()
                            .items_center()
                            .gap(px(12.))
                            .when_some(hint(self.keys.label(Action::Listen), t("listen")), |d, h| d.child(h))
                            .child(dot())
                            .when_some(hint(self.keys.label(Action::TypeLine), t("type-a-line")), |d, h| d.child(h))
                            .child(dot())
                            .when_some(hint(self.keys.label(Action::Shortcuts), t("all-shortcuts")), |d, h| d.child(h)),
                    ))
                    .when(needs_pack, |d| {
                        // As wide as the welcome and no wider, one above the other: as a row its width was its words' on
                        // one line, which the centring cut at both ends on a narrow board (1024 x 700 down to 720 x 480
                        // with both panes, tinyfix37-meeting1024.png), whatever its words' own bounds.
                        d.child(
                            div()
                                .id("welcome-needs-pack")
                                .mt(px(theme::space::M))
                                .w_full()
                                .flex()
                                .flex_col()
                                .items_center()
                                .gap(px(theme::space::S))
                                .text_small()
                                .text_color(rgb(pal().muted))
                                .child(icon("download").size(px(12.)))
                                .when(pack_words, |d| d.child(div().w_full().text_center().child(t("vp-listen-needs-pack"))))
                                .child(
                                    div()
                                        .id("welcome-choose-packs")
                                        .occlude()
                                        .max_w_full()
                                        .text_center()
                                        .cursor_pointer()
                                        .text_color(rgb(pal().accent))
                                        .hover(|d| d.underline())
                                        .child(t("vp-choose"))
                                        .on_click(cx.listener(|this, _, _, cx| this.packs_open_settings(cx))),
                                ),
                        )
                    })
                    .when_some(scene_row, |d, row| d.child(row))
                    .when(self.store.is_some() && !starts.is_empty(), |d| {
                        d.child(
                            div()
                                .mt(px(theme::space::XL))
                                .w_full()
                                .flex()
                                .items_center()
                                .gap_3()
                                .child(rule())
                                .child(div().font_family(theme::MONO).text_meta().text_color(rgb(pal().faint)).child(t("or-start-from-a-template")))
                                .child(rule()),
                        )
                        .child(
                            div().mt(px(theme::space::L)).w_full().flex().flex_wrap().justify_center().gap(px(8.)).children(starts.into_iter().enumerate().map(|(i, (name, topics))| {
                                let tip = topics.join(" · ");
                                template_card(("start-from", i), name, &topics, card_w)
                                    .occlude()
                                    .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
                                    .on_click(cx.listener(move |this, _, _, cx| this.new_meeting_from(topics.clone(), cx)))
                            })),
                        )
                    })
                    .when(drop_row, |d| d.child(
                        div()
                            .mt(px(theme::space::XXL))
                            .flex()
                            .items_center()
                            .gap(px(theme::space::S))
                            .text_small()
                            .text_color(rgb(pal().faint))
                            .child(icon("import").size(px(12.)))
                            .child(t("drop-a-pdf-or-an")),
                    )),
            )
        });
        // The board fills its column; what works on it floats over its edges.
        let canvas_width = f32::from(self.ink.borrow().canvas.size.width);
        // The whole board in miniature, with the part in view lit on it: a click or a drag on it looks elsewhere,
        // and the grip along its top moves the map itself.
        let (has_ink, canvas_height, canvas_origin) = {
            let ink = self.ink.borrow();
            (ink.has_ink(), f32::from(ink.canvas.size.height), ink.canvas.origin)
        };
        let desktop_position = if !ipad && map_on && has_ink && !blank && canvas_width >= ZOOM_TOOLS_FROM {
            let ink = self.ink.borrow();
            desktop_map_position([canvas_width, canvas_height], ink.shown(), &ink.targets, self.form.saved.minimap_at)
        } else {
            None
        };
        // On the iPad the map is out whenever the board has ink, or only while zoomed in when it is set to wait.
        let zoomed_in = { let ink = self.ink.borrow(); ink.shown().k > ink.fit().k * 1.08 };
        let map_wanted = if ipad {
            map_on && (zoomed_in || !self.ipad_map_auto_hide())
        } else {
            desktop_position.is_some()
        };
        if ipad {
            self.ink.borrow_mut().set_map(map_wanted);
        }
        // What an import says at the top of the board; the desktop's map steps aside for it, as they would overlap.
        let import_notice = self.import_notice(cx);
        let minimap = (map_wanted && has_ink && !blank && canvas_width >= ZOOM_TOOLS_FROM && (ipad || import_notice.is_none())).then(|| {
            let (shown, press, moved, lift, lift_out) = (self.ink.clone(), self.ink.clone(), self.ink.clone(), self.ink.clone(), self.ink.clone());
            let painter = canvas(
                |_, _, _| (),
                move |bounds: Bounds<Pixels>, (), window: &mut Window, _: &mut App| {
                    // The board in small, on its paper.
                    let pal = theme::board;
                    let mut b = shown.borrow_mut();
                    b.keep_mini();
                    // The map shows everything on the board. The view is marked where it lies over that, and
                    // along the map's edge where it reaches further.
                    let (world, view) = (b.content(), b.visible());
                    let (left, top) = (f32::from(bounds.origin.x), f32::from(bounds.origin.y));
                    let (w, h) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
                    let (world_w, world_h) = ((world[2] - world[0]).max(1.0), (world[3] - world[1]).max(1.0));
                    let k = (w / world_w).min(h / world_h);
                    // The board's origin on screen, with what the map shows in the middle of its room.
                    let (ox, oy) = (left + (w - world_w * k) / 2.0 - world[0] * k, top + (h - world_h * k) / 2.0 - world[1] * k);
                    b.map = Some(([ox, oy], k));
                    let origin = point(px(ox), px(oy));
                    let state = &mut *b;
                    window.with_content_mask(Some(gpui_kit::ContentMask { bounds }), |window| {
                        // Its own paper, the board's: the iPad frames the map in the toolbar's glass, dark in the dark
                        // theme, and black ink on white paper would be lost on it.
                        let paper: Hsla = rgb(pal().paper).into();
                        window.paint_quad(gpui_kit::fill(bounds, paper));
                        state.paint_backdrop(window, origin, k, bounds);
                        if let Some(mini) = &mut state.mini {
                            mini.under.paint(window, origin, k, Some(bounds));
                            mini.layer.paint(window, origin, k, Some(bounds));
                        }
                        // The part in view stays as it is, and the rest of the board fades back around it.
                        let l = (ox + view[0] * k).clamp(left, left + w);
                        let r = (ox + view[2] * k).clamp(left, left + w);
                        let t = (oy + view[1] * k).clamp(top, top + h);
                        let u = (oy + view[3] * k).clamp(top, top + h);
                        let rect = |x0: f32, y0: f32, x1: f32, y1: f32| Bounds::new(point(px(x0), px(y0)), size(px((x1 - x0).max(0.0)), px((y1 - y0).max(0.0))));
                        let mut veil: Hsla = rgb(pal().paper).into();
                        veil.a = MAP_VEIL;
                        for around in [rect(left, top, left + w, t), rect(left, u, left + w, top + h), rect(left, t, l, u), rect(r, t, left + w, u)] {
                            window.paint_quad(gpui_kit::fill(around, veil));
                        }
                        window.paint_quad(gpui_kit::outline(rect(l, t, r, u), rgb(if theme::is_dark() && !theme::mono() { pal().muted } else { pal().text }), gpui_kit::BorderStyle::default()));
                    });
                },
            )
            .size_full();
            // On the iPad the layout frames it, places it and takes its touches (round 9b): only the map itself here.
            if ipad {
                return div().size_full().child(painter);
            }
            let (right, bottom, x, y) = desktop_position.expect("a visible desktop map has a position");
            let corner = canvas_origin + point(px(if right { canvas_width - x - MAP_PANEL_W } else { x }), px(if bottom { canvas_height - y - MAP_PANEL_H } else { y }));
            let grip = div()
                .id("map-grip")
                .group("map-grip")
                .relative()
                .w_full()
                .h(px(MAP_GRIP))
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .cursor_grab()
                // Taken hold of where it was pressed, not where the pointer had got to when the drag was noticed.
                .on_mouse_down(MouseButton::Left, cx.listener(move |this, e: &MouseDownEvent, _, _| this.map_grab = e.position - corner))
                .on_drag(MapGrab, |held: &MapGrab, _, _, cx| {
                    cx.stop_propagation();
                    cx.new(|_| held.clone())
                })
                .tooltip(|window, cx| Tooltip::new(t("drag-to-move-the-map")).build(window, cx))
                // The handle shows only once the pointer is over the map, so at rest the map is just the board.
                // On the iPad there is no pointer to hover, so the handle always shows: it is how the map is moved.
                .child(div().w(px(28.)).h(px(3.)).rounded_full().when(ipad, |s| s.w(px(36.)).h(px(4.)).bg(rgb(pal().faint))).group_hover("minimap", |s| s.bg(rgb(pal().line))).group_hover("map-grip", |s| s.bg(rgb(pal().faint))))
                // Closing it is offered on the map itself, once the pointer is over it.
                .child(
                    div()
                        .id("close-map")
                        .absolute()
                        .top_0()
                        .right(px(2.))
                        .size(px(MAP_GRIP))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .text_color(rgb(pal().faint))
                        .hover(|s| s.text_color(rgb(pal().text)))
                        .opacity(0.)
                        .group_hover("minimap", |s| s.opacity(1.))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .tooltip({
                            let tip = self.keys.tip(Action::Map, t("close-the-map"));
                            move |window, cx| Tooltip::new(tip.clone()).build(window, cx)
                        })
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_map(cx)))
                        .child(icon("x").size(px(8.))),
                );
            let body = div()
                .id("map-body")
                .w_full()
                .flex_1()
                .min_h_0()
                .px(px(MAP_PAD))
                .pb(px(MAP_PAD))
                .cursor_pointer()
                .on_mouse_down(MouseButton::Left, cx.listener(move |_, e: &MouseDownEvent, _, cx| {
                    let mut b = press.borrow_mut();
                    b.map_drag = true;
                    b.look_from_map(e.position);
                    cx.notify();
                }))
                .on_mouse_move(cx.listener(move |_, e: &MouseMoveEvent, _, cx| {
                    let mut b = moved.borrow_mut();
                    // Only a press that began on the map: a pan of the board may pass over it.
                    if b.map_drag && e.pressed_button == Some(MouseButton::Left) {
                        b.look_from_map(e.position);
                        cx.notify();
                    }
                }))
                .on_mouse_up(MouseButton::Left, cx.listener(move |_, _: &MouseUpEvent, _, cx| {
                    lift.borrow_mut().map_drag = false;
                    cx.notify();
                }))
                .on_mouse_up_out(MouseButton::Left, cx.listener(move |_, _: &MouseUpEvent, _, _| {
                    lift_out.borrow_mut().map_drag = false;
                }))
                .child(painter);
            let map = float().id("minimap").group("minimap").flex_col().w(px(MAP_PANEL_W)).h(px(MAP_PANEL_H)).bg(rgb(theme::board().paper)).overflow_hidden().child(grip).child(body);
            div().absolute().map(|d| if right { d.right(px(x)) } else { d.left(px(x)) }).map(|d| if bottom { d.bottom(px(y)) } else { d.top(px(y)) }).child(map)
        });
        let replaying = replay_bar.is_some();
        // The inbox along the left edge: each card peeks out, and they all come out while the pointer is over
        // them. A card is dragged out onto a board, or let go of with its cross.
        let tray = (!self.tray.is_empty() && !replaying).then(|| {
            let cards = div()
                .id("tray")
                .group("tray")
                .absolute()
                .top(px(64.))
                .left_0()
                .max_h(px((canvas_height - 140.0).max(120.0)))
                .flex()
                .flex_col()
                .gap(px(theme::space::S))
                .occlude()
                .children(self.tray.iter().map(|(card, picture)| {
                    let (w, h) = (TRAY_CARD_W, TRAY_CARD_H);
                    let held = TrayCard { id: card.id.clone(), picture: picture.clone(), w: card.w as f32, h: card.h as f32 };
                    let gone = card.id.clone();
                    let tip = if card.from.is_empty() { card.label.clone() } else { format!("{} · {}", card.label, card.from) };
                    div()
                        .id(gpui_kit::ElementId::Name(format!("tray-{}", card.id).into()))
                        .group("tray-card")
                        .relative()
                        .flex_none()
                        .w(px(w))
                        .h(px(h))
                        .ml(px(TRAY_PEEK - w))
                        .group_hover("tray", |s| s.ml(px(12.)))
                        .bg(rgb(pal().raised))
                        .rounded(px(3.))
                        .border_1()
                        .border_color(rgb(pal().raised_line))
                        .shadow(theme::shadow(theme::Lift::Float))
                        .overflow_hidden()
                        .cursor_grab()
                        .when_some(picture.clone(), |d, picture| d.child(gpui_kit::img(picture).size_full().object_fit(gpui_kit::ObjectFit::Cover)))
                        .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
                        .on_drag(held, |held: &TrayCard, _, _, cx| {
                            cx.stop_propagation();
                            cx.new(|_| held.clone())
                        })
                        .child(
                            div()
                                .id(gpui_kit::ElementId::Name(format!("tray-x-{}", card.id).into()))
                                .absolute()
                                .top(px(2.))
                                .right(px(2.))
                                .size(px(18.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .rounded_full()
                                .bg(rgb(pal().surface))
                                .invisible()
                                .group_hover("tray-card", |s| s.visible())
                                .cursor_pointer()
                                .child(icon("x").size(px(9.)))
                                .tooltip(|window, cx| Tooltip::new(t("take-out-of-the-inbox")).build(window, cx))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.discard(&gone, cx);
                                })),
                        )
                }));
            // Kept to the board: the part of each card tucked past its edge is not drawn over the sidebar.
            div().absolute().top_0().bottom_0().left_0().w(px(TRAY_CARD_W + 24.0)).overflow_hidden().child(cards)
        });
        // The halftone ground shows where there is nothing to read yet: an empty board, with its middle kept
        // clear for the welcome, and the Settings page. The Meetings page is plain paper, a list to read.
        // White paper is plain: an empty board on it has no dots.
        if (blank && !theme::mono()) || self.panel == Panel::Settings {
            // On a page the ground keeps to the margins, so no row of text lies on dots.
            crate::ground::want(&self.ground, Some(if self.panel == Panel::Settings { (0.34, 4.) } else { (0.3, 0.3) }), cx);
        }
        // The iPad lays the same parts out its own way: the board over the whole screen, the rest floating on it.
        if ipad {
            // Settings is a sheet over the meeting there (sheet.rs), not a page in its place.
            let page = match self.panel {
                Panel::Library => overlay.take(),
                _ => None,
            };
            let alert_frame = ipad::Frame::of(window);
            let parts = ipad::Parts {
                board: board.into_any_element(),
                label_card,
                ground: div().size_full().child(ground_layer(&self.ground)).with_spring("ground-board", SpringAnimation::new(motion::SETTLE).to(blank && !theme::mono()), |d, v| d.opacity(v.0.clamp(0., 1.))).into_any_element(),
                welcome: welcome.map(IntoElement::into_any_element),
                tray: tray.map(IntoElement::into_any_element),
                offers: offers.into_any_element(),
                notices: notices.map(IntoElement::into_any_element),
                page,
                // The wait for a meeting's last sentences first: it must be seen and answered (tail_wait.rs).
                dialog: self.ipad_tail_alert(&alert_frame, cx).or_else(|| overlay.take_if(|_| in_dialog)).or_else(|| self.ipad_speaker_alert(&alert_frame, cx)).or_else(|| self.ipad_join_alert(&alert_frame, cx)).or_else(|| self.ipad_circle_edit_alert(&alert_frame, cx)).or_else(|| self.ipad_edit_dialog(&alert_frame, cx)),
                preparing: preparing_page.map(IntoElement::into_any_element),
                replay_bar: replay_bar.map(IntoElement::into_any_element),
                shortcuts: self.shortcuts_shown.then(|| self.shortcuts_window(cx)),
                transcript: transcript.into_any_element(),
                minimap: minimap.map(IntoElement::into_any_element),
                zoomed_in,
                summary: summary_panel.map(IntoElement::into_any_element),
                speakers: speakers_panel.map(IntoElement::into_any_element),
                waiting,
                not_drawn,
            };
            if self.presenter.on {
                return self.presenter_screen(parts, window, cx);
            }
            return self.ipad_layers(parts, window, cx);
        }
        let packs_note = self.packs_dock_note(cx);
        let lower = replay_bar.map(|bar| float().id("replay-tools").w(px(620.)).max_w(gpui_kit::relative(0.94)).h(px(TOOLS_H)).child(bar)).or(tool_bar);
        let canvas_area = div()
            .relative()
            .flex_1()
            .min_h_0()
            // Nothing over the board reaches past it onto the sidebars.
            .overflow_hidden()
            // The map follows the pointer wherever it goes while it is held, not only over the map.
            .on_drag_move(cx.listener(|this, event: &DragMoveEvent<MapGrab>, _, cx| this.move_map(event, cx)))
            .child(board)
            // Fading out as the first ink lands, rather than vanishing under it.
            .child(div().absolute().size_full().child(ground_layer(&self.ground)).with_spring("ground-board", SpringAnimation::new(motion::SETTLE).to(blank && !theme::mono()), |d, v| d.opacity(v.0.clamp(0., 1.))))
            // While it listens a red line runs along the top of the board, drawn from the left as listening
            // starts and faded away when it stops.
            .child(
                div().absolute().top_0().left_0().h(px(2.)).bg(rgb(pal().recording)).with_spring("listen-line", SpringAnimation::new(motion::SETTLE).to(listening), move |d, v| {
                    if listening { d.w(gpui_kit::relative(v.0.clamp(0., 1.))) } else { d.w_full().opacity(v.0.clamp(0., 1.)) }
                }),
            )
            .when_some(welcome, |d, welcome| d.child(welcome))
            .when_some(tray, |d, tray| d.child(tray))
            .when_some(minimap, |d, map| d.child(map))
            // Centred over the board, as the notices under them are.
            .child(div().absolute().top(px(12.)).left_0().right_0().flex().justify_center().child(offers))
            .when_some(caption, |d, text| {
                d.child(
                    div().absolute().bottom(px(if lower.is_some() { TOOLS_GAP + TOOLS_H + 12.0 } else { TOOLS_GAP })).left_0().right_0().flex().justify_center().child(
                        div().occlude().max_w(px(560.)).px_3().py_1().rounded(px(2.)).bg(rgb(pal().strong)).text_color(rgb(pal().on_strong)).text_ui().overflow_hidden().whitespace_nowrap().text_ellipsis().child(text),
                    ),
                )
            })
            .when_some(notices, |d, notices| d.child(notices))
            // After an edit of the transcript: what the board did, with Undo, over the tools; and a question asked first.
            .when_some(self.ipad_edit_toast(TOOLS_GAP + TOOLS_H + 12.0, (0.0, 0.0), cx), |d, toast| d.child(toast))
            // Sized to the board it shows over, not the whole window: no keyboard or safe area to keep out of here.
            .when_some(
                {
                    let board = self.ink.borrow().canvas.size;
                    self.ipad_edit_dialog(&ipad::Frame::of(window).within(f32::from(board.width), f32::from(board.height)), cx)
                },
                |d, card| d.child(div().absolute().size_full().occlude().flex().items_center().justify_center().bg(gpui_kit::hsla(0., 0., 0., 0.18)).child(card)))
            // A recording being imported: its card, its pill, and its replay bar in place of the tools (round 8).
            // The import's progress shows beside the title (round 8, desktop); what it says goes at the top.
            .when_some(self.import_card(cx), |d, card| d.child(div().absolute().top(px(150.)).left_0().right_0().flex().justify_center().child(card)))
            .when_some(import_notice, |d, notice| d.child(div().absolute().top(px(20.)).left_0().right_0().flex().justify_center().child(notice)))
            .when_some(self.import_bar(false, cx), |d, bar| d.child(div().absolute().bottom(px(16.)).left_0().right_0().flex().justify_center().child(bar)))
            .when_some(packs_note, |d, note| d.child(div().absolute().bottom(px(TOOLS_GAP + TOOLS_H + 12.0)).left_0().right_0().px(px(12.)).flex().justify_center().child(note)))
            .when_some(swatches.filter(|_| !replaying), |d, bar| d.child(div().absolute().bottom(px(TOOLS_GAP + TOOLS_H + 8.0)).left_0().right_0().flex().justify_center().child(bar)))
            // One row along the lower edge: the zoom, the tools and the boards, never over each other. The tools
            // stay in the middle while both sides have room for what they hold; otherwise the three share the
            // row from edge to edge. A replay takes the row for its own bar.
            .map(|d| {
                if replaying {
                    return d.when_some(lower, |d, bar| d.child(div().absolute().bottom(px(TOOLS_GAP)).left_0().right_0().flex().justify_center().child(bar)));
                }
                if self.open_import().is_some_and(|j| j.mode == crate::import_audio::Mode::DrawWhileImporting) {
                    return d;
                }
                let zoom = dock.zoom.then_some(zoom_tools);
                let side = |end: bool| div().flex().items_center().when(dock.centered, |d| d.flex_1().min_w_0()).when(end, |d| d.justify_end());
                d.child(
                    div()
                        .absolute()
                        .bottom(px(TOOLS_GAP))
                        .left(px(DOCK_EDGE))
                        .right(px(DOCK_EDGE))
                        .h(px(TOOLS_H))
                        .flex()
                        .items_center()
                        .gap(px(DOCK_GAP))
                        .when(!dock.centered, |d| d.justify_between())
                        .child(side(false).when_some(zoom, |d, zoom| d.child(zoom)))
                        .when_some(lower, |d, bar| d.child(div().flex_none().child(bar)))
                        .child(side(true).when_some(page_tools.filter(|_| dock.pages), |d, tools| d.child(tools))),
                )
            });
        let side_tabs = [
            (Panel::Transcript, "tab-transcript", t("transcript-2"), 0),
            (Panel::Summary, "tab-summary", t("summary-2"), 0),
            (Panel::Speakers, "tab-speakers", t("speakers"), speakers.len()),
        ];
        let tab_width = 1. / side_tabs.len() as f32;
        let active_tab = side_tabs.iter().position(|(panel, ..)| *panel == side_panel).unwrap_or(0);
        let side = div()
            .id("side")
            .occlude()
            .w(px(SIDE_W))
            .flex_none()
            .h_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .bg(rgb(pal().surface))
            .border_l_1()
            .border_color(rgb(pal().line))
            // What is kept beside the board, a tab each.
            .child(
                div()
                    .relative()
                    .flex()
                    .items_center()
                    .h(px(40.))
                    .flex_none()
                    .border_b_1()
                    .border_color(rgb(pal().line))
                    // Named in words: three icons side by side said less than three short names.
                    .children(side_tabs.map(|(panel, id, label, count)| {
                        let on = side_panel == panel;
                        div()
                            .id(id)
                            .h_full()
                            .w(gpui_kit::relative(tab_width))
                            .flex()
                            .items_center()
                            .justify_center()
                            .gap(px(theme::space::S))
                            .cursor_pointer()
                            .text_ui()
                            .px_1()
                            .map(|d| if on { d.text_color(rgb(pal().text)).font_weight(gpui_kit::FontWeight::MEDIUM) } else { d.text_color(rgb(pal().muted)).hover(|d| d.text_color(rgb(pal().text))) })
                            .child(label)
                            .when(count > 0, |d| d.child(div().font_family(theme::MONO).text_meta().text_color(rgb(pal().faint)).child(count.to_string())))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.panel = panel;
                                this.transcript_open = true;
                                cx.notify();
                            }))
                    }))
                    .child(
                        div()
                            .absolute()
                            .bottom_0()
                            .w(gpui_kit::relative(tab_width))
                            .h(px(2.))
                            .bg(rgb(pal().text))
                            .with_spring("side-tab-underline", SpringAnimation::new(motion::GLIDE).to(active_tab as f32 * tab_width), |d, x| {
                                d.left(gpui_kit::relative(x))
                            }),
                    ),
            )
            .when(side_panel == Panel::Transcript, |d| {
                d.child(transcript).when(editable, |d| {
                    d.child(
                        div()
                            .p_3()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .flex_none()
                            .border_t_1()
                            .border_color(rgb(pal().line))
                            .when_some(self.draw_all_bar(cx), |d, bar| d.child(bar))
                            .when_some(self.speaker.clone(), |d, name| {
                                let picked = name.clone();
                                d.child(
                                    div()
                                        .id("next-speaker")
                                        .flex()
                                        .items_center()
                                        .gap_1()
                                        .cursor_pointer()
                                        .text_small()
                                        .text_color(rgb(pal().muted))
                                        .child(speaker_badge(&speakers, &name))
                                        .child(ta!("typing-as", name = format!("{name}")))
                                        .on_click(cx.listener(move |this, _, window, cx| this.choose_speaker(picked.clone(), window, cx))),
                                )
                            })
                            // Enter is shown as the key it is, beside the hint, rather than spelled out in it.
                            .child(crate::scribble::field(
                                &self.input,
                                Input::new(&self.input).suffix(
                                    div()
                                        .id("send-line")
                                        .cursor_pointer()
                                        .flex()
                                        .items_center()
                                        .h(px(18.))
                                        .px(px(5.))
                                        .border_1()
                                        .border_color(rgb(pal().line))
                                        .rounded(px(2.))
                                        .font_family(theme::MONO)
                                        .text_meta()
                                        .text_color(rgb(pal().faint))
                                        .child("Enter")
                                        // Clicked, it is pressed: the field does not take the click to move its caret.
                                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                        .on_click(cx.listener(|this, _, window, cx| this.submit_clicked(window, cx))),
                                ),
                            )),
                    )
                })
            })
            .when_some(summary_panel, |d, panel| d.child(panel))
            .when_some(speakers_panel, |d, panel| d.child(panel));
        let main = div().relative().flex_1().min_w_0().h_full().flex().flex_col().child(canvas_area);
        // The meeting: the board and the panel beside it, under whatever page is open over them.
        let meeting = div()
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .child(main)
            // The panels slide open and shut rather than appearing: each is drawn at its full width inside a
            // frame whose width moves, so its contents do not reflow on the way, and the board follows the room.
            .child(div().flex_none().h_full().overflow_hidden().flex().justify_end().child(side).with_spring("side-slide", SpringAnimation::new(motion::GLIDE).to(if side_shown { SIDE_W } else { 0. }), |d, w| d.w(px(w.max(0.))).opacity((w / SIDE_W).clamp(0., 1.))))
            .when(self.panel == Panel::Settings, |d| d.child(settings))
            .when_some(overlay.take_if(|_| !in_dialog), |d, page| d.child(page))
            .when_some(preparing_page, |d, page| d.child(page));
        let packs_row = self.packs_side_row(cx);
        let sidebar = div().flex_none().h_full().overflow_hidden().child(self.sidebar(listening, packs_row, cx)).with_spring("sidebar-slide", SpringAnimation::new(motion::GLIDE).to(if sidebar_shown { SIDEBAR_W } else { 0. }), |d, w| d.w(px(w.max(0.))).opacity((w / SIDEBAR_W).clamp(0., 1.)));
        let shortcuts_window = self.shortcuts_shown.then(|| self.shortcuts_window(cx));
        let content = div()
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .child(sidebar)
            .child(meeting)
            .when_some(overlay, |d, dialog| d.child(dialog))
            .when_some(shortcuts_window, |d, window| d.child(window));
        div()
            .id("workbench")
            .track_focus(&self.focus)
            .font(theme::interface_font())
            .on_key_down(cx.listener(Self::on_key))
            .on_drop(cx.listener(|this, paths: &gpui_kit::ExternalPaths, _, cx| this.import_paths(paths.paths(), cx)))
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(pal().paper))
            .text_color(rgb(pal().text))
            .child(window_bar)
            .child(content)
            .into_any_element()
    }
}

#[derive(Deserialize)]
struct Case {
    id: String,
    turns: Vec<Turn>,
}

#[derive(Deserialize)]
struct Turn {
    speaker: Option<String>,
    text: String,
}

/// What the slow part of starting up has to say.
enum Startup {
    Word(Vec<Inked>),
    Ready(Box<Result<Prepared>>),
}

struct Prepared {
    state: Ink,
    live: Live,
    /// The palette the board was drawn in, which the system's appearance may yet change.
    dark: bool,
    /// The meetings there are, for the sidebar, and which of them are pinned.
    library: Vec<Info>,
    pinned: Vec<String>,
}

/// The window from the moment it opens: the name being written, then the app.
struct Shell {
    workbench: Option<Entity<Workbench>>,
    word: Vec<Inked>,
    started: Instant,
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        // Clear of what the system draws over the window: the iPad's status bar, its home indicator, the
        // corners of a rounded screen. Nothing on a desktop window.
        // Laid out for the iPad, the board runs under them and what floats over it keeps clear (ipad.rs).
        let ipad = crate::platform::ipad_layout();
        let safe = if ipad { gpui_kit::Edges::default() } else { window.insets().safe_area };
        div().size_full().font(theme::interface_font()).bg(rgb(pal().paper)).pt(safe.top).pb(safe.bottom).pl(safe.left).pr(safe.right).map(|d| match &self.workbench {
            // The app comes up through the written name rather than cutting to it.
            Some(workbench) => d.child(div().size_full().child(workbench.clone()).with_animation("hand-off", motion::ease(Duration::from_millis(360)), |d, t| d.opacity(t))).into_any_element(),
            // On the iPad the name is written on one sheet of paper from edge to edge, under the status bar too, as
            // the system's launch screen before it (packaging/ios): a bar of its own there was a white band with a
            // line under it.
            None if ipad => d.child(crate::splash::splash(&self.word, self.started, window)).into_any_element(),
            // The bar is there from the start, so the window can be moved while the app gets ready.
            None => d.flex().flex_col().child(title_bar()).child(div().flex_1().min_h_0().child(crate::splash::splash(&self.word, self.started, window))).into_any_element(),
        })
    }
}

gpui_kit::actions!(alcyo, [Quit, ToggleFloat]);

/// A Mac app quits from its menu and with Cmd+Q, and either way saves first, as closing the window does.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn app_menu(cx: &mut App) {
    cx.bind_keys([gpui_kit::KeyBinding::new("cmd-q", Quit, None)]);
    cx.set_menus(vec![gpui_kit::Menu {
        name: "Alcyo".into(),
        items: vec![gpui_kit::MenuItem::action(t("float-show"), ToggleFloat), gpui_kit::MenuItem::separator(), gpui_kit::MenuItem::action(t("quit-alcyo"), Quit)],
        disabled: false,
    }]);
}

pub fn run(mut args: impl Iterator<Item = String>) -> Result<()> {
    // Before any text is made, so even the first words are in the chosen language.
    let chosen = Settings::load();
    crate::i18n::choose(&chosen.interface_language);
    theme::choose(&chosen.appearance);
    theme::set_mono(chosen.board_mono);
    let mut root: Option<PathBuf> = None;
    let mut case = None;
    let mut wav = None;
    let mut llm = None;
    let mut exit_when_done = false;
    let mut synthetic: Option<usize> = None;
    let mut zoom_test = false;
    let mut demo: Option<String> = None;
    // For looking at a side panel without clicking to it.
    let mut start_panel = Panel::Transcript;
    let mut zoom: Option<f32> = None;
    let mut skill = false;
    let mut deepseek = false;
    let mut open: Option<String> = None;
    let mut summarize_when_done = false;
    // For looking at a replay without clicking to it.
    let mut start_replaying = false;
    let mut start_floating = false;
    // A scene pack's screen to open at once, for comparing with its design (#389): see scenes_ui::show_state.
    let mut scene_state: Option<String> = None;
    // A file to import at once, as if dropped on the window.
    let mut start_import: Vec<PathBuf> = vec![];
    while let Some(flag) = args.next() {
        match flag.as_str() {
            "--case" => case = args.next(),
            "--wav" => wav = args.next().map(PathBuf::from),
            "--llm" => llm = args.next(),
            "--exit-when-done" => exit_when_done = true,
            "--synthetic" => synthetic = args.next().map(|n| n.parse()).transpose()?,
            "--zoom-test" => zoom_test = true,
            "--demo" => demo = args.next(),
            "--panel" => {
                start_panel = match args.next().as_deref() {
                    Some("library") => Panel::Library,
                    Some("summary") => Panel::Summary,
                    Some("export") => Panel::Export,
                    Some("import") => Panel::Import,
                    Some("speakers") => Panel::Speakers,
                    Some("settings") => Panel::Settings,
                    Some("share") => Panel::Share,
                    Some("diagnostics") => Panel::Diagnostics,
                    _ => Panel::Transcript,
                }
            }
            "--zoom" => zoom = args.next().map(|v| v.parse()).transpose()?,
            "--skill" => skill = true,
            "--deepseek" => deepseek = true,
            "--open" => open = args.next(),
            "--summarize" => summarize_when_done = true,
            "--replay" => start_replaying = true,
            // The floating window open from the start, as for a screenshot of it.
            "--float" => start_floating = true,
            "--scene-state" => scene_state = args.next(),
            // Given again, several files at once, as several recordings.
            "--import" => start_import.extend(args.next().map(PathBuf::from)),
            "--root" => root = args.next().map(PathBuf::from),
            other => anyhow::bail!("unknown flag {other}"),
        }
    }
    // On the iPad a cold start lands on the meetings rather than the last one, unless something was asked for.
    if crate::platform::ipad_layout() && start_panel == Panel::Transcript && open.is_none() && demo.is_none() && wav.is_none() && case.is_none() && synthetic.is_none() && start_import.is_empty() && !start_replaying {
        start_panel = Panel::Library;
    }
    let mut turns = vec![];
    if let Some(id) = case {
        let root = root.as_ref().context("--case needs --root <checkout>")?;
        let cases: Vec<Case> = serde_json::from_slice(&std::fs::read(root.join("eval/cases.json"))?)?;
        let found = cases.into_iter().find(|c| c.id == id).with_context(|| format!("no case {id}"))?;
        turns = found.turns.into_iter().map(|t| Utterance { speaker: t.speaker, text: t.text, pointing: vec![] }).collect();
    }
    let data = default_dir()?;
    let models = data.join("models");
    let resources = resources::locate(&data);
    let update_data = data.clone();
    let prefix = alcyo_update::installed_prefix();
    let scripted = case_or_measurement(&turns, &wav, &demo, synthetic);
    // What the pipeline plays itself (pipeline.rs): only such a run's meeting says what happens on standard output.
    let script_source = !turns.is_empty() || wav.is_some();
    // Looking for updates waits a moment, so it never competes with starting up.
    let check_at = (prefix.is_some() && !scripted).then(|| Instant::now() + Duration::from_secs(8));
    let binaries = resources.binaries.clone();
    let settings = Settings::load();
    let proxy_address = alcyo_models::net::with_login(&settings.proxy_url, &settings.proxy_user, &settings.proxy_password).unwrap_or_else(|_| settings.proxy_url.clone());
    alcyo_models::net::set(match alcyo_models::net::Proxy::from_setting(&settings.proxy, &proxy_address) {
        alcyo_models::net::Proxy::Custom(a) if alcyo_models::net::Proxy::check(&a).is_err() => alcyo_models::net::Proxy::System,
        chosen => chosen,
    });
    let forced_backend = deepseek || llm.is_some();
    let backend = if deepseek {
        Backend::Ready(Provider::deepseek_from_env()?)
    } else if let Some(base) = llm {
        Backend::Ready(Provider::Local { base })
    } else {
        backend_from(&settings, false, &binaries, &models)
    };
    let guidance = skill.then_some(Guidance { rules: true, hint: true, ..Default::default() });
    // How the board is written (Shouji's hand, white paper and black ink) goes with the strokes' source.
    let writing = Writing { shouji: settings.shouji, mono: settings.board_mono };
    let hanzi = resources.hanzi.clone().with_writing(writing);
    let pdfium = resources.pdfium.clone();
    let search_dir = resources.search.clone();
    let voice_dir = resources.voice.clone();
    let start_board = match &demo {
        Some(name) => Some(demo_board(root.as_ref().context("--demo needs --root <checkout>")?, name)?),
        None => synthetic.map(synthetic_board),
    };
    // A sample or measurement never reads or writes real meetings, and a script starts a new one.
    let store = start_board.is_none().then(|| Store::new(data.clone()));
    let inbox = store.as_ref().filter(|_| INBOX_ON).map(|_| Inbox::new(data.clone()));
    let reopen = if turns.is_empty() && wav.is_none() { open.or_else(|| store.as_ref().and_then(Store::last_opened)) } else { None };
    let reads_meetings = store.is_some();
    // The app log and the events behind a diagnostic bundle (#360): for real use, not a sample or measurement.
    if store.is_some() {
        alcyo_diag::init(&data);
        alcyo_diag::capture_stderr();
        alcyo_diag::set_memory_probe(alcyo_llama::available_memory);
        // Files shared to the app from elsewhere (the iPad's share sheet, "Open in…") come in at once, before iOS
        // can take them back, and wait for the window; so do those picked, as they are (crate::incoming).
        crate::incoming::start(data.join("incoming"));
    }
    let speech = Speech { helper: Speech::helper_path(), system: settings.system_speech, language: settings.speech_language.clone() };
    let packs_places = alcyo_models::voice::Places { packs: data.join("models/voice"), bundled: resources.voice.clone() };
    let packs = {
        // Someone who used an earlier version: a meeting kept, a board model downloaded, or the iPad's first run done.
        let any = |dir: PathBuf, wanted: &dyn Fn(&std::path::Path) -> bool| std::fs::read_dir(dir).is_ok_and(|mut e| e.any(|e| e.is_ok_and(|e| wanted(&e.path()))));
        let used_before = any(data.join("meetings"), &|_| true) || any(models.clone(), &|p| p.extension().is_some_and(|e| e == "gguf")) || data.join("first-run-done").is_file();
        // An installer that wrote over the old package may have left its note of which models it carried.
        let variant = resources.voice.parent().and_then(|lib| std::fs::read_to_string(lib.join("variant")).ok()).map(|v| v.trim().to_string());
        let locale = sys_locale::get_locale().unwrap_or_default();
        voice_packs::Packs::new(packs_places.clone(), used_before && reads_meetings, speech.helper.is_some() && settings.system_speech, variant, &settings.speech_language, &locale)
    };
    let pipeline = Pipeline::start(backend, guidance, alcyo_audio::Models::new(packs_places.dirs()), speech, Script { turns, wav });
    pipeline.session().set_glossary(Glossary::parse(&settings.glossary));
    std::thread::spawn(alcyo_agent::sound::warm);
    // Everything slow happens away from the window, which has to appear straight away.
    let (startup, starting) = channel::<Startup>();
    let messy = settings.messy;
    let hanzi_source = resources.hanzi.with_writing(writing);
    std::thread::spawn(move || {
        let prepared = (|| -> Result<Prepared> {
            let dark = theme::is_dark();
            let mut glyphs = Glyphs::load(hanzi_source)?;
            glyphs.set_messy(messy);
            let _ = startup.send(Startup::Word(crate::splash::word_strokes(&mut glyphs)));
            let meetings = reads_meetings.then(|| Store::new(data));
            let start_meeting = match (&meetings, reopen) {
                (Some(store), Some(id)) => store.load(&id).ok().flatten().map(Live::from_loaded),
                _ => None,
            };
            // The sidebar lists the meetings from the first frame, and reading them all takes a moment.
            let (library, pinned) = meetings.as_ref().map_or((vec![], vec![]), |store| (store.list().unwrap_or_default(), store.pinned()));
            let mut state = Ink {
                glyphs,
                board: StableLayout::default(),
                laid: None,
                defect_left: false,
                base: Tier::new(1.0),
                detail: None,
                mini: None,
                float: None,
                float_retired: vec![],
                map: None,
                map_drag: false,
                retired: vec![],
                queue: VecDeque::new(),
                live: 0.0,
                finished: vec![],
                sliding: vec![],
                slide_started: Instant::now(),
                drawn: HashSet::new(),
                last: None,
                timings: vec![],
                tells: false,
                graph: None,
                next_tidy_batch: 0,
                targets: vec![],
                ink_boxes: vec![],
                insets: [0.0; 4],
                trace: None,
                glow: None,
                selected: None,
                selected_at: None,
                mark_unit: MarkUnit::Block,
                page: None,
                page_small: None,
                hints: None,
                extent: BoardBounds::default(),
                view: None,
                reading: false,
                glide: None,
                canvas: Bounds::new(point(px(0.), px(0.)), size(px(960.), px(756.))),
                editing: false,
                dpr: 1.0,
                zoomed_at: Instant::now(),
                touched: Instant::now(),
                generation: 0,
                rebuilding: None,
                drag: None,
                fingers: fingers::TwoFingers::default(),
                pinched: None,
                touch_pan: None,
                fling: None,
                last_tap: None,
                circling: false,
                loops: vec![],
                drawing: None,
                pointed: vec![],
                cropping: false,
                crop: None,
                card_drag: None,
                inbox_ready: false,
                jump: false,
                marking: false,
                mark_tool: "yellow",
                mark_look: None,
                erase_part: None,
                snap_hold: false,
                hold: None,
                snapped: false,
                scribble: None,
                scribble_clock: (Instant::now(), 0.0),
                scribble_times: vec![],
                hand_ink: vec![],
                hand_rub: None,
                by_hand: false,
                circle_round: 0,
                adding: false,
                overview: false,
                opened: false,
                sought: None,
                replaying: false,
                changed: None,
                newest: std::cell::OnceCell::new(),
                clips: vec![],
                clip_images: HashMap::new(),
                page_src: None,
                zoom_test: zoom_test.then_some(ZoomTest { started: None, frames: vec![], last: None, base: 0.0, rebuilds: vec![], peak_rss: 0 }),
                closed_at: None,
                instant: start_board.is_some(),
                pace: 1.0,
            };
            let mut live = start_meeting.unwrap_or_default();
            if start_board.is_none() {
                                state.open(&live.graph, &live.memory);
                live.adopt_summary_source(&fingerprint_of(&live));
            }
            if let Some(graph) = &start_board {
                let started = Instant::now();
                let strokes = state.update(graph, 0);
                println!("{{\"synthetic_nodes\":{},\"strokes\":{strokes},\"layout_and_compose_ms\":{}}}", graph.nodes.len(), started.elapsed().as_millis());
                                live.change_board(graph.clone(), state.board.snapshot());
            }
            if let Some(k) = zoom {
                let e = &state.extent;
                state.view = Some(View { k, x: e.x0 as f32 - 20.0 / k, y: e.y0 as f32 - 20.0 / k });
                state.reading = true;
            }
            Ok(Prepared { state, live, dark, library, pinned })
        })();
        let _ = startup.send(Startup::Ready(Box::new(prepared)));
    });
    let reduce_motion = chosen.reduce_motion;
    let application = crate::platform::application().with_assets(theme::Assets);
    application.on_open_urls(crate::incoming::receive);
    // The Home Screen's quick actions, heard from launch on (TestFlight 0.36.1, item 3).
    crate::quick_actions::install();
    // The Dock icon clicked while the main window is in the tray brings it back.
    application.on_reopen(tray::reopen);
    application.run(move |cx: &mut App| {
        gpui_kit::init(cx);
        cx.set_reduce_motion(reduce_motion);
        // The system may ask for less motion too; asking it takes a moment, so it is done off to the side.
        cx.spawn(async move |cx| {
            let system = cx.background_executor().spawn(async { motion::system_reduces() }).await;
            motion::set_system(system);
            cx.update(|cx| cx.set_reduce_motion(motion::reduced(reduce_motion)));
        })
        .detach();
        theme::load_fonts(cx);
        theme::apply(cx);
        // The usual size where the screen has room for it; on a smaller one (a 1280 × 800 laptop, its taskbar over the
        // window's foot), what the screen leaves clear of the taskbar or the Dock: maximized on Windows, as its own
        // maximize does, the size it is restored to fitting there too.
        let visible = cx.primary_display().map(|display| {
            let b = display.visible_bounds();
            [f32::from(b.origin.x), f32::from(b.origin.y), f32::from(b.size.width), f32::from(b.size.height)]
        });
        let ([x, y, w, h], maximized) = if cfg!(target_os = "ios") { main_window_place(None, false) } else { main_window_place(visible, cfg!(target_os = "windows")) };
        let main_bounds = Bounds::new(point(px(x), px(y)), size(px(w), px(h)));
        let options = WindowOptions {
            window_bounds: Some(if maximized { WindowBounds::Maximized(main_bounds) } else { WindowBounds::Windowed(main_bounds) }),
            // Under this, the board and the transcript beside it have no room left to be read.
            window_min_size: Some(size(px(MAIN_MIN.0), px(MAIN_MIN.1))),
            app_id: Some("app.alcyo.board".into()),
            // On a Mac and on Windows the system bar goes, and ours takes its place with the window buttons in it:
            // the toolkit draws Windows' buttons itself, so keeping the system bar there showed both. Linux keeps
            // what the compositor draws, and the toolkit adds buttons only when the compositor leaves it to us.
            ..if cfg!(any(target_os = "macos", target_os = "windows")) {
                let base = TitleBar::window_options();
                WindowOptions { titlebar: base.titlebar.map(|t| gpui_kit::TitlebarOptions { title: Some("Alcyo".into()), ..t }), ..base }
            } else {
                WindowOptions { titlebar: Some(gpui_kit::TitlebarOptions { title: Some("Alcyo".into()), ..Default::default() }), ..Default::default() }
            }
        };
        // Closing the last window ends the app, which also stops the local model.
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        let build = move |prepared: Prepared, window: &mut Window, cx: &mut App| -> Entity<Workbench> {
            let Prepared { mut state, live, library, pinned, .. } = prepared;
            state.set_map(!settings.minimap_hidden);
            let history: Vec<Utterance> = live.history.iter().filter_map(|h| serde_json::from_value(h.clone()).ok()).collect();
            alcyo_diag::set_meeting(Some(live.id()));
            pipeline.session().open(live.graph.clone(), history);
            pipeline.start_script();
            let script_meeting = script_source.then(|| pipeline.meeting_heard());
            state.tells = script_meeting_shown(script_meeting, pipeline.meeting_heard());
            let ink = Rc::new(RefCell::new(state));
            // A hint in the interface's language is set again when the language changes: see `choose_language`.
            let input = cx.new(|cx| InputState::new(window, cx).placeholder(t("type-a-line-for-the-board")));
            let base_url = cx.new(|cx| InputState::new(window, cx).placeholder("https://api.deepseek.com").default_value(settings.base_url.clone()));
            let messy = cx.new(|_| SliderState::new().min(0.0).max(1.0).step(0.1).default_value(settings.messy));
            let glossary_text = Glossary::parse(&settings.glossary).to_text();
            let glossary = cx.new(|cx| TextareaState::new(window, cx).placeholder("鉴权\nOpenAI\nAPI = A P I, エーピーアイ").default_value(glossary_text));
            let glossary_name = cx.new(|cx| InputState::new(window, cx).placeholder(t("written-as")));
            let glossary_heard = cx.new(|cx| InputState::new(window, cx).placeholder(t("also-heard-as-apart-by")));
            let model = cx.new(|cx| InputState::new(window, cx).placeholder("deepseek-flash").default_value(settings.model.clone()));
            let proxy_url = cx.new(|cx| InputState::new(window, cx).placeholder("http://127.0.0.1:7890").default_value(settings.proxy_url.clone()));
            let proxy_user = cx.new(|cx| InputState::new(window, cx).placeholder(t("username-optional")).default_value(settings.proxy_user.clone()));
            let proxy_password = cx.new(|cx| InputState::new(window, cx).placeholder(t("password-optional")).masked(true).default_value(settings.proxy_password.clone()));
            let key = cx.new(|cx| InputState::new(window, cx).placeholder("sk-…").masked(true));
            let editor = cx.new(|cx| TextareaState::new(window, cx));
            let arxiv_input = cx.new(|cx| InputState::new(window, cx).placeholder("arxiv.org/abs/2401.12345"));
            let import_pages = cx.new(|cx| InputState::new(window, cx).placeholder(t("all-pages-or-e-g")));
            let speaker_name = cx.new(|cx| InputState::new(window, cx));
            let join_title = cx.new(|cx| InputState::new(window, cx).placeholder(t("join-placeholder")));
            let circle_request = cx.new(|cx| InputState::new(window, cx).placeholder(t("circle-edit-placeholder")));
            let people = people_ui::PeopleUi::new(store.as_ref().map(|s| s.root().to_path_buf()), window, cx);
            let scenes = scenes_ui::ScenesUi::new(window, cx);
            let people_alias = people.alias.clone();
            let people_typed = [people.name.clone(), people.note.clone(), people.search.clone(), people.alias.clone(), people.latin.clone()];
            let title_input = cx.new(|cx| InputState::new(window, cx).placeholder(t("meeting-name")));
            let label_input = cx.new(|cx| InputState::new(window, cx));
            let library_query = cx.new(|cx| InputState::new(window, cx).placeholder(t("search-what-was-said")));
            let view = cx.new(|cx| {
                cx.subscribe_in(&input, window, |this: &mut Workbench, _, event, window, cx| {
                    if matches!(event, InputEvent::PressEnter { .. }) {
                        this.submit(window, cx);
                    }
                })
                .detach();
                cx.subscribe_in(&glossary, window, |this: &mut Workbench, field, event, _, cx| {
                    // Typed into the text view; the list follows it. A change made from the list is already kept.
                    let text = field.read(cx).value().to_string();
                    if matches!(event, InputEvent::Change) && Glossary::parse(&text) != Glossary::parse(&this.form.saved.glossary) {
                        this.form.saved.glossary = text;
                        this.form.glossary_editing = None;
                        this.refresh_people();
                        if let Err(e) = this.form.saved.save() {
                            this.form.note = Some(format!("{e:#}"));
                        }
                        cx.notify();
                    }
                })
                .detach();
                // The API key is kept as it is typed, not only when Settings is saved or put away.
                cx.subscribe_in(&key, window, |this: &mut Workbench, _, event, _, cx| {
                    if matches!(event, InputEvent::Change) {
                        this.key_typed(cx);
                    }
                })
                .detach();
                for field in [&glossary_name, &glossary_heard] {
                    cx.subscribe_in(field, window, |this: &mut Workbench, _, event, window, cx| {
                        if matches!(event, InputEvent::PressEnter { .. }) {
                            this.submit_glossary_term(window, cx);
                        }
                    })
                    .detach();
                }
                cx.subscribe_in(&proxy_url, window, |this: &mut Workbench, field, event, _, cx| {
                    if matches!(event, InputEvent::Change) {
                        this.form.saved.proxy_url = field.read(cx).value().trim().to_string();
                        this.proxy_changed(cx);
                        cx.notify();
                    }
                })
                .detach();
                cx.subscribe_in(&proxy_user, window, |this: &mut Workbench, field, event, _, cx| {
                    if matches!(event, InputEvent::Change) {
                        this.form.saved.proxy_user = field.read(cx).value().trim().to_string();
                        this.proxy_changed(cx);
                        cx.notify();
                    }
                })
                .detach();
                cx.subscribe_in(&proxy_password, window, |this: &mut Workbench, field, event, _, cx| {
                    if matches!(event, InputEvent::Change) {
                        // A password is kept exactly as typed: spaces can be part of it.
                        this.form.saved.proxy_password = field.read(cx).value().to_string();
                        this.proxy_changed(cx);
                        cx.notify();
                    }
                })
                .detach();
                cx.subscribe_in(&people_alias, window, |this: &mut Workbench, _, event, window, cx| {
                    if matches!(event, InputEvent::PressEnter { .. }) {
                        this.submit_alias(window, cx);
                    }
                })
                .detach();
                // The people's fields redraw as they are typed in: the new person's avatar, its Add, the search.
                for field in &people_typed {
                    cx.subscribe_in(field, window, |this: &mut Workbench, _, event, _, cx| {
                        if matches!(event, InputEvent::Change) {
                            this.people_field_typed(cx);
                            cx.notify();
                        }
                    })
                    .detach();
                }
                cx.subscribe_in(&join_title, window, |this: &mut Workbench, _, event, window, cx| match event {
                    InputEvent::PressEnter { .. } => {
                        this.apply_join(cx);
                        this.ipad_card_closed(window, cx);
                    }
                    // The outline below the field follows what is typed.
                    InputEvent::Change => cx.notify(),
                    _ => {}
                })
                .detach();
                cx.subscribe_in(&circle_request, window, |this: &mut Workbench, _, event, window, cx| match event {
                    InputEvent::PressEnter { .. } => this.send_circle_edit(ipad_circle_edit::Press::Key, window, cx),
                    // A preview is of what was sent: typing again asks again.
                    InputEvent::Change => this.circle_request_changed(cx),
                    _ => {}
                })
                .detach();
                cx.subscribe_in(&speaker_name, window, |this: &mut Workbench, _, event, window, cx| {
                    if matches!(event, InputEvent::PressEnter { .. }) {
                        // On the iPad the field is the Rename alert's: Return is its own rename, never the speaker
                        // chosen on the panel, never a merge. The desktop's panel as ever.
                        if crate::platform::ipad_layout() {
                            this.speaker_alert_return(window, cx);
                        } else {
                            this.rename_speaker(window, cx);
                        }
                    }
                })
                .detach();
                cx.subscribe(&messy, |this: &mut Workbench, _, event: &SliderEvent, cx| {
                    if let SliderEvent::Change(value) = event {
                        this.choose_messy(value.end(), cx);
                    }
                })
                .detach();
                cx.subscribe_in(&title_input, window, |this: &mut Workbench, _, event, window, cx| {
                    if matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                        this.finish_title(window, cx);
                    }
                })
                .detach();
                cx.subscribe_in(&label_input, window, |this: &mut Workbench, input, event, window, cx| {
                    use gpui_kit::EntityInputHandler as _;
                    // A formula is put on the board by Return or the check, and not while a word is still being
                    // composed; leaving the field drops it.
                    let formula = this.formula_under.is_some() || this.note_under.is_some();
                    match event {
                        InputEvent::PressEnter { .. } if formula && input.update(cx, |state, cx| state.marked_text_range(window, cx).is_some()) => {}
                        InputEvent::PressEnter { .. } => this.finish_label(true, window, cx),
                        InputEvent::Blur => this.finish_label(!formula, window, cx),
                        _ => {}
                    }
                })
                .detach();
                cx.subscribe_in(&library_query, window, |_: &mut Workbench, _, event, _, cx| {
                    if matches!(event, InputEvent::Change) {
                        cx.notify();
                    }
                })
                .detach();
                // Back in front, perhaps from the system's settings with the microphone turned on (permission_ui.rs).
                cx.observe_window_activation(window, |this: &mut Workbench, window, cx| {
                    if window.is_window_active() {
                        this.permission_returned(cx);
                    }
                })
                .detach();
                // Following the system, the window turns light or dark with it.
                cx.observe_window_appearance(window, |this: &mut Workbench, _, cx| {
                    if theme::follows_system() {
                        this.restyle(theme::is_dark(), cx);
                    }
                })
                .detach();
                cx.subscribe_in(&editor, window, |this: &mut Workbench, _, event, _, cx| {
                    if matches!(event, InputEvent::Change) {
                        this.summary_typed(cx);
                    }
                })
                .detach();
                cx.spawn(async move |this, cx| loop {
                    cx.background_executor().timer(Duration::from_millis(33)).await;
                    if this.update(cx, Workbench::pump).is_err() {
                        break;
                    }
                })
                .detach();
                let focus = cx.focus_handle();
                window.focus(&focus, cx);
                let saved_changes = live.changes;
                let remote = settings.enabled;
                if let Some(store) = &store {
                    let _ = store.remember_opened(live.id());
                }
                let transcript_scrolled = Rc::new(Cell::new(false));
                let mut workbench = Workbench {
                    people,
                    scenes,
                    adding_draft: None,
                    imports: import_ui::ImportUi::default(),
                    ink,
                    pipeline,
                    input,
                    focus,
                    live,
                    store,
                    tray: inbox.as_ref().map(|i| tray_of(i, i.cards())).unwrap_or_default(),
                    trail: None,
                    keeping: None,
                    welcome_line: None,
                    hand_sample: None,
                    formula_under: None,
                    note_under: None,
                    sharing: None,
                    watching: 0,
                    share_address: 0,
                    share_note: None,
                    share_copied: None,
                    replay_speed: 1.0,
                    inbox,
                    save: SaveState::Idle,
                    saving: None,
                    saved_changes,
                    seen_changes: saved_changes,
                    last_change: Instant::now(),
                    last_attempt: None,
                    panel: start_panel,
                    settings_tab: SettingsTab::General,
                    library,
                    pinned,
                    deleted_meeting: None,
                    confirm_delete: None,
                    keys: Shortcuts::new(&settings.shortcuts),
                    shortcuts_shown: false,
                    model_facts_open: None,
                    recording_keys: None,
                    keys_note: None,
                    inputs: vec![],
                    outputs: vec![],
                    library_query,
                    label_input,
                    form: SettingsForm { glossary, glossary_name: glossary_name.clone(), glossary_heard: glossary_heard.clone(), glossary_editing: None, glossary_scroll: VirtualList::new(), glossary_as_text: false, glossary_note: None, shouji_license: false, base_url, model, key, api: settings.api.clone(), models: ModelList::default(), remote, messy: messy.clone(), proxy_url, proxy_user, proxy_password, proxy_note: None, saved: settings, note: None, probing: None },
                    summary: SummaryPanel { editor, reading: ParsedSummary::default(), proposed: ParsedSummary::default(), editing: false, job: None, draft: None, draft_written: None, cleared: None, edits: 0, note: None, current: None },
                    replay: None,
                    import: ImportState::Idle,
                    arxiv_input,
                    import_pages,
                    speaker: None,
                    slots: HashMap::new(),
                    draft: None,
                    tail_wait: None,
                    tail_switch_now: false,
                    clear_import_pages: false,
                    lasso: None,
                    lasso_seq: 0,
                    circle_tail: None,
                    draft_follow: false,
                    draft_at: Instant::now(),
                    speaker_chosen: None,
                    speaker_line: None,
                    speaker_alert: None,
                    join: None,
                    join_title,
                    circle_edit: None,
                    circle_request,
                    circle_voice: None,
                    voice_take: Default::default(),
                    join_asked: None,
                    speaker_name,
                    edit: Default::default(),
                    title_input,
                    editing_title: false,
                    hearing: None,
                    speech_helper: Speech::helper_path(),
                    listening_since: None,
                    kept_early: None,
                    left_sound: Vec::new(),
                    paused: false,
                    float: float::Float { prefs: float::Prefs::load(), ..Default::default() },
                    system_tray: tray::Tray::default(),
                    paused_since: None,
                    span_ms: 0.0,
                    live_activity: Default::default(),
                    background_draw: Default::default(),
                    away: Default::default(),
                    clock_second: 0,
                    waiting_shown: motion::Held::new(0),
                    preparing: None,
                    transcript_open: true,
                    hovered: None,
                    side_sheet: Default::default(),
                    side_list: Default::default(),
                    listen_flip: (false, None),
                    ground: Default::default(),
                    sidebar_narrow: false,
                    map_grab: Point::default(),
                    map_moved: false,
                    speaker_hovered: None,
                    library_scroll: VirtualList::new(),
                    transcript_scroll: transcript_list(&transcript_scrolled),
                    transcript_scrolled,
                    transcript_easing: Cell::new(None),
                    transcript_end_gap: None,
                    transcript_focus_row: None,
                    transcript_follow: true,
                    transcript_unseen: false,
                    jumped_line: None,
                    tidying: None,
                    tidied_by_rule: None,
                    tidy_said: TidySaid::ByRule,
                    quick_recent: None,
                    search: None,
                    search_tried: false,
                    typing: vec![],
                    typed: vec![],
                    asked: AskedByHand::default(),
                    pdfium,
                    hanzi,
                    exporting: None,
                    export_more: false,
                    exported: None,
                    export_dir: None,
                    summarize_when_done,
                    forced_backend,
                    models,
                    search_dir,
                    voice_dir,
                    storage: Default::default(),
                    diag: Default::default(),
                    binaries,
                    download: None,
                    proxy_generation: 0,
                    key_generation: 0,
                    update: UpdateState::Idle,
                    silent_check: false,
                    update_install_failed: false,
                    update_events: None,
                    prefix,
                    check_at,
                    data: update_data,
                    needs_model: false,
                    download_failed: None,
                    download_why: None,
                    notice: None,
                    ipad_float: ipad_float::Float::default(),
                    info: None,
                    status: ModelStatus::Starting,
                    heard: None,
                    page_hint: None,
                    page_quiet: 0,
                    topic_hint: None,
                    topics_offered: Default::default(),
                    topic_hint_age: 0,
                    level: 0.0,
                    next_batch: 0,
                    rubbing: None,
                    exit_when_done,
                    script_heard_to_end: true,
                    script_waiting_for_board: None,
                    script_summary_for: None,
                    script_meeting,
                    close_refused: false,
                    ipad: ipad::Chrome::new(),
                    home: home::Home::new(),
                    presenter: presenter::Presenter::new(),
                    sheet: sheet::Sheet::new(),
                    intro: onboarding::Intro::new(),
                    packs,
                    switch: ModelSwitch::default(),
                    permission: Default::default(),
                };
                workbench.show_page_image();
                // On the iPad: two fingers tapped undo and three redo, as in Notes; the Pencil's double tap and
                // squeeze do what Settings says.
                if crate::platform::ipad_layout() {
                    let (taps, pencil) = (cx.entity().downgrade(), cx.entity().downgrade());
                    crate::platform::on_multi_finger_tap(cx, move |fingers, cx| {
                        let _ = taps.update(cx, |this, cx| {
                            // A quick pinch ends as a tap too: it must not undo (fingers.rs).
                            let (since_pinch, stroking) = {
                                let ink = this.ink.borrow();
                                (ink.pinched.map(|t| t.elapsed()), ink.stroking())
                            };
                            if let Some(forward) = fingers::tap_step(fingers, since_pinch, stroking) {
                                this.step(forward, cx);
                            }
                        });
                    });
                    crate::platform::on_pencil_action(cx, move |action, cx| {
                        let _ = pencil.update(cx, |this, cx| this.ipad_pencil_action(action, cx));
                    });
                }
                // On the iPad the local model runs inside the app: it stops in the background, where iPadOS allows
                // no work on the graphics unless a continued processing task with the GPU runs (background_draw.rs),
                // and starts again when a line next needs it; on a memory warning it stops if idle. The desktop's
                // model is a program of its own and is left alone.
                if cfg!(target_os = "ios") {
                    let lifecycle = cx.entity().downgrade();
                    cx.on_app_lifecycle(move |phase, cx| {
                        let name = match &phase {
                            AppLifecyclePhase::Background => "background",
                            AppLifecyclePhase::Disconnected => "disconnected",
                            AppLifecyclePhase::Foreground => "foreground",
                            AppLifecyclePhase::Active => "active",
                            AppLifecyclePhase::Inactive => "inactive",
                        };
                        alcyo_diag::event("app.lifecycle", serde_json::json!({ "phase": name }));
                        let _ = lifecycle.update(cx, |this, cx| match phase {
                            // Leaving, perhaps to be swiped away from the app switcher: a key typed and not yet kept is
                            // kept now.
                            AppLifecyclePhase::Inactive => this.keep_typed_key(cx),
                            AppLifecyclePhase::Background | AppLifecyclePhase::Disconnected => {
                                this.keep_typed_key(cx);
                                // Listening goes on (UIBackgroundModes: audio), and is said on return (ipad_away.rs).
                                this.went_away();
                                this.float_went_away();
                                // The local model stops, unless iPadOS lets it draw on there (background_draw.rs).
                                this.gate_local_model();
                            }
                            // Back: a key the keychain would not give at launch (the iPad was locked) is asked for again.
                            AppLifecyclePhase::Foreground | AppLifecyclePhase::Active => {
                                this.reload_secrets(cx);
                                this.came_back();
                                // The floating board is for while the app is away: back in it, it closes (ipad_float.rs).
                                this.float_came_back();
                                // The lines that queued for the local model are drawn, in order.
                                this.gate_local_model();
                                // Back from Settings, perhaps with the microphone turned on (permission_ui.rs).
                                this.permission_returned(cx);
                                cx.notify();
                            }
                        });
                    })
                    .detach();
                    let memory = cx.entity().downgrade();
                    cx.on_memory_warning(move |cx| {
                        let _ = memory.update(cx, |this, _| this.memory_warning());
                    })
                    .detach();
                    // A Live Activity a killed run left behind goes; the control learns the app is not listening.
                    #[cfg(target_os = "ios")]
                    crate::live_activity::launched();
                    #[cfg(target_os = "ios")]
                    cx.on_app_quit(|_, _| {
                        alcyo_diag::event("app.quit", serde_json::json!({}));
                        crate::live_activity::quitting();
                        alcyo_diag::flush(Duration::from_millis(300));
                        alcyo_llama::quitting();
                        async {}
                    })
                    .detach();
                }
                // A key the keychain would not give at launch, said now that the event log is there to take it.
                if let Some(problem) = Settings::secrets_problem() {
                    alcyo_diag::event("secrets.keychain", serde_json::json!({ "op": "read at launch", "error": problem }));
                }
                // The floating window brings this window back, and may come out while it is in the background.
                workbench.float.main = Some(window.window_handle());
                // The tray, the menu bar item and the taskbar button; not for a scripted run, which ends by itself.
                if !cfg!(target_os = "ios") && !workbench.exit_when_done {
                    workbench.system_tray = tray::Tray::start();
                    workbench.system_tray.attach(window);
                }
                if !cfg!(target_os = "ios") {
                    cx.observe_window_activation(window, |this: &mut Workbench, window, cx| this.main_activation(window.is_window_active(), cx)).detach();
                }
                // The meeting on screen as `show` gives it: a new, empty one in the scene last chosen (scenes_ui.rs).
                workbench.launched(scripted);
                if workbench.panel == Panel::Diagnostics {
                    workbench.diag_opened(cx);
                }
                if start_floating {
                    workbench.open_float(cx);
                }
                if start_replaying {
                    workbench.start_replay(window, cx);
                }
                if let Some(state) = scene_state.take() {
                    workbench.show_scene_state(&state, window, cx);
                }
                if !start_import.is_empty() {
                    workbench.import_paths(&std::mem::take(&mut start_import), cx);
                }
                workbench
            });
            let closing = view.clone();
            window.on_window_should_close(cx, move |_, cx| closing.update(cx, |this, cx| this.main_closing(cx)));
            let floating = view.clone();
            cx.on_action(move |_: &ToggleFloat, cx: &mut App| floating.update(cx, |this, cx| this.toggle_float(cx)));
            let quitting = view.clone();
            cx.on_action(move |_: &Quit, cx: &mut App| quitting.update(cx, |this, cx| this.quit_app(cx)));
            tray::listen_for_dock(&view, cx);
            #[cfg(target_os = "macos")]
            app_menu(cx);
            view
        };
        gpui_kit::open_window(options, cx, move |window, cx| {
            cx.new(|cx| {
                cx.spawn_in(window, async move |this, cx| {
                    let mut build = Some(build);
                    let mut ready: Option<Prepared> = None;
                    loop {
                        cx.background_executor().timer(Duration::from_millis(16)).await;
                        while let Ok(update) = starting.try_recv() {
                            match update {
                                Startup::Word(strokes) => {
                                    let _ = this.update(cx, |shell: &mut Shell, cx| {
                                        shell.word = strokes;
                                        shell.started = Instant::now();
                                        cx.notify();
                                    });
                                }
                                Startup::Ready(prepared) => match *prepared {
                                    Ok(prepared) => ready = Some(prepared),
                                    Err(e) => {
                                        eprintln!("could not start: {e:#}");
                                        std::process::exit(1);
                                    }
                                },
                            }
                        }
                        let written = this.update(cx, |shell: &mut Shell, _| shell.started.elapsed() >= crate::splash::WRITING + crate::splash::HOLD).unwrap_or(true);
                        if ready.is_some() && (written || scripted) {
                            break;
                        }
                    }
                    let mut prepared = ready.take().expect("checked above");
                    // The board was drawn before the window knew the system's appearance.
                    if prepared.dark != theme::is_dark() {
                        prepared.state.redraw();
                    }
                    let build = build.take().expect("runs once");
                    let _ = this.update_in(cx, |shell: &mut Shell, window, cx| {
                        let workbench = build(prepared, window, cx);
                        // The written name hands over to the iPad's meetings page, which takes it into its title.
                        workbench.update(cx, |workbench, _| workbench.home_intro(shell.word.clone()));
                        shell.workbench = Some(workbench);
                        cx.notify();
                    });
                })
                .detach();
                Shell { workbench: None, word: vec![], started: Instant::now() }
            })
        })
        .expect("open window");
    });
    Ok(())
}

/// The numbered references a meeting's imported paper listed, kept on its first page.
fn references_of(boards: &[Graph]) -> Vec<(u32, String)> {
    boards.iter().find_map(|g| g.extra.get("references")).and_then(|r| serde_json::from_value(r.clone()).ok()).unwrap_or_default()
}

/// The pages "1-5, 8" asks for, as ranges; empty for all, `None` when it cannot be read.
fn page_ranges(spec: &str) -> Option<Vec<(u32, u32)>> {
    let mut out = vec![];
    for part in spec.split([',', '，', '、', ';', ' ']).map(str::trim).filter(|p| !p.is_empty()) {
        let (a, b) = match part.split_once(['-', '–', '~', '～']) {
            Some((a, b)) => (a.trim().parse().ok()?, b.trim().parse().ok()?),
            None => {
                let n: u32 = part.parse().ok()?;
                (n, n)
            }
        };
        out.push((a.min(b), a.max(b)));
    }
    Some(out)
}

/// The number a page had in its document, or 1 for a lone image.
fn page_number(graph: &Graph) -> u32 {
    graph.extra.get("underlay").and_then(|u| u.get("no")).and_then(serde_json::Value::as_u64).map_or(1, |n| n as u32)
}

#[cfg(test)]
mod switch_tests {
    use super::*;

    /// The iPad's model menu asks a failed list again as it opens, once: never at each frame it stays open, which
    /// made it flicker between "Listing models…" and the failure, asking the service again and again.
    #[test]
    fn a_failed_model_list_is_asked_again_once_per_opening() {
        let mut list = ModelList { asked: "a".into(), failed: true, ..ModelList::default() };
        assert!(!list.retry_on_open(false), "closed");
        assert!(list.retry_on_open(true), "opened after a failure");
        // Asked: pending until it answers, and the menu stays out over many frames.
        list.pending = Some("a".into());
        assert!(!list.retry_on_open(true));
        list.pending = None;
        list.failed = true;
        for _ in 0..10 {
            assert!(!list.retry_on_open(true), "failed again while open: no loop");
        }
        assert!(!list.retry_on_open(false));
        assert!(list.retry_on_open(true), "opened again");
        // Listed fine: nothing to ask again.
        let mut ok = ModelList { asked: "a".into(), models: vec!["m".into()], ..ModelList::default() };
        assert!(!ok.retry_on_open(true));
    }

    #[test]
    fn a_model_menu_with_nothing_listed_says_why() {
        let pending = ModelList { pending: Some("a".into()), ..ModelList::default() };
        assert_eq!(pending.empty_note(), t("listing-models"));
        let failed = ModelList { failed: true, ..ModelList::default() };
        assert_eq!(failed.empty_note(), t("could-not-list-models"));
        assert_eq!(ModelList::default().empty_note(), t("no-models-listed"));
    }

    /// A tidy that changes nothing says so, with only the reasons that hold (TestFlight 0.36.2, item 5).
    #[test]
    fn a_tidy_that_changes_nothing_says_so_with_only_the_true_reasons() {
        use TidyWhy::*;
        // Anything changed, by the rules or by the model: nothing to say of the kind.
        for model in [TidyModel::NoModel, TidyModel::NotOutline, TidyModel::HeldForListening, TidyModel::NoChange { local: true }, TidyModel::Unavailable, TidyModel::Changed] {
            assert_eq!(tidy_did_nothing(true, model), None, "{model:?}");
        }
        assert_eq!(tidy_did_nothing(false, TidyModel::Changed), None);
        // Nothing changed.
        assert_eq!(tidy_did_nothing(false, TidyModel::NoChange { local: false }), Some(vec![AlreadyTidy]), "a remote model found nothing to consolidate");
        assert_eq!(tidy_did_nothing(false, TidyModel::NoChange { local: true }), Some(vec![AlreadyTidy, AddRemote]), "the local model only arranges");
        assert_eq!(tidy_did_nothing(false, TidyModel::NoModel), Some(vec![AlreadyTidy, AddRemote]));
        assert_eq!(tidy_did_nothing(false, TidyModel::NotOutline), Some(vec![AlreadyTidy]), "no model consolidates a page");
        assert_eq!(tidy_did_nothing(false, TidyModel::HeldForListening), Some(vec![LocalAfterListening]), "not said to be tidy: the model was not asked");
        assert_eq!(tidy_did_nothing(false, TidyModel::Unavailable), Some(vec![ModelUnavailable]));
        // Said as the pill says it, neutrally, with the reasons behind Details.
        let said = TidySaid::NothingMore(vec![AlreadyTidy, AddRemote]);
        assert_eq!(said.text(), t("tidy-nothing-more"));
        assert_eq!(said.details(), format!("{} {}", t("tidy-why-already-tidy"), t("tidy-why-add-remote")));
        assert_eq!(TidySaid::ByRule.text(), t("tidied-by-rule"));
    }

    /// Draw all again is offered from three lines not drawn, and tries them in the order they were said; typed
    /// lines and notes are not among them, as the status chip does not count them.
    #[test]
    fn draw_all_again_is_offered_from_three_lines_not_drawn() {
        use serde_json::json;
        assert!(!offers_draw_all(0));
        assert!(!offers_draw_all(2));
        assert!(offers_draw_all(3));
        assert!(offers_draw_all(5));
        let lines = vec![
            json!({ "text": "a", "failed": true }),
            json!({ "text": "b", "ms": 10 }),
            json!({ "text": "c", "failed": true, "manual": true }),
            json!({ "text": "d", "failed": true }),
            json!({ "text": "e" }),
            json!({ "text": "f", "failed": true }),
        ];
        assert_eq!(not_drawn_lines(&lines), vec![0, 3, 5]);
        assert!(offers_draw_all(not_drawn_lines(&lines).len()));
        assert!(!offers_draw_all(not_drawn_lines(&lines[..4]).len()));
    }

    #[test]
    fn only_a_switch_between_two_models_waits_for_a_restart() {
        let local = |f: &str| Engine::Local(PathBuf::from(f));
        assert!(needs_swap(&local("a"), &local("b")), "local to local");
        assert!(needs_swap(&local("a"), &Engine::Remote), "local to remote");
        assert!(needs_swap(&Engine::Remote, &local("a")), "remote to local");
        assert!(!needs_swap(&Engine::Remote, &Engine::Remote), "a remote model's settings apply at once");
        assert!(!needs_swap(&local("a"), &local("a")));
        assert!(!needs_swap(&Engine::None, &local("a")), "the first model is used at once");
        assert!(!needs_swap(&local("a"), &Engine::None));
    }

    /// The side panel starts out, on the transcript, at a launch and with every meeting put on screen, whatever it was
    /// left as for the last one (put away, on the summary or the speakers); a page covering the board stays.
    #[test]
    fn the_side_panel_starts_out_on_the_transcript_at_every_meeting() {
        use super::{side_at_start, Panel};
        let start = (Panel::Transcript, true);
        // A launch: the desktop opens on the board, the iPad on the meetings page, with the side out behind it.
        assert_eq!(side_at_start(Panel::Transcript), start);
        assert_eq!(side_at_start(Panel::Library), (Panel::Library, true));
        // A new meeting, a saved one opened, one imported or switched to: left on the summary or the speakers, or put
        // away, the last meeting's choice does not carry over (`show` then puts the transcript up).
        for left_on in [Panel::Transcript, Panel::Summary, Panel::Speakers] {
            assert_eq!(side_at_start(left_on), start, "{left_on:?}");
        }
        // From the meetings page, Settings or the import dialog, the side behind is out on the transcript.
        for page in [Panel::Library, Panel::Settings, Panel::Import] {
            assert_eq!(side_at_start(page), (page, true));
        }
    }

    /// Search by meaning runs where it can, and says why not where it cannot: then the search box finds words.
    #[test]
    fn search_by_meaning_falls_back_to_words() {
        let mb = |n: u64| n << 20;
        assert_eq!(by_meaning(false, true, true, Some(mb(320)), Some(mb(4000))), ByMeaning::Off);
        assert_eq!(by_meaning(true, true, true, None, Some(mb(4000))), ByMeaning::NoModel);
        assert_eq!(by_meaning(true, true, false, Some(mb(320)), Some(mb(4000))), ByMeaning::NoModel, "no llama.cpp in the app");
        assert_eq!(by_meaning(true, true, true, Some(mb(320)), Some(mb(300))), ByMeaning::NoMemory, "the board model holds the rest");
        assert_eq!(by_meaning(true, true, true, Some(mb(320)), Some(mb(4000))), ByMeaning::On);
        assert_eq!(by_meaning(true, true, true, Some(mb(320)), None), ByMeaning::On, "unknown off the iPad");
        assert_eq!(by_meaning(true, false, false, Some(mb(320)), Some(mb(1))), ByMeaning::On, "a desktop's server is a program of its own");
    }

    /// A transcript hit opens at the line saying what was searched for, not the passage's first: its words as they
    /// read now first, else as they were heard; never a deleted or merged line; any case of ASCII letters; the first
    /// line there when found by meaning alone; and no line, never a panic, for places the meeting no longer has.
    #[test]
    fn a_transcript_hit_opens_at_the_line_that_says_it() {
        use super::said_line;
        let lines: Vec<serde_json::Value> = [
            serde_json::json!({ "text": "沿途提醒" }),
            serde_json::json!({ "text": "带好水和雨衣" }),
            serde_json::json!({ "text": "充电宝不用带", "deleted": true }),
            serde_json::json!({ "text": "充电宝放车上", "mergedInto": "l9" }),
            serde_json::json!({ "text": "别忘了 Power bank", "heard": { "text": "别忘了充电宝" } }),
            serde_json::json!({ "text": "充电宝要充满" }),
        ]
        .into();
        assert_eq!(said_line(&lines, 0, 5, "充电宝"), Some(5), "as it reads now, before as it was heard");
        assert_eq!(said_line(&lines, 0, 4, " 充电宝 "), Some(4), "as it was heard; not the deleted or merged lines");
        assert_eq!(said_line(&lines, 0, 5, "POWER BANK"), Some(4));
        assert_eq!(said_line(&lines, 1, 5, "出门 power"), Some(4), "any word of it");
        assert_eq!(said_line(&lines, 1, 5, "出发前的准备"), Some(1), "by meaning alone: the first line there");
        assert_eq!(said_line(&lines, 0, 5, ""), Some(0));
        assert_eq!(said_line(&lines, 2, 3, "充电宝"), None, "only gone lines");
        assert_eq!(said_line(&lines, 4, 99, "充电宝"), Some(5), "a range past the end");
        assert_eq!(said_line(&lines, 40, 60, "充电宝"), None);
        assert_eq!(said_line(&lines, 5, 1, "充电宝"), None);
        assert_eq!(said_line(&[], 0, 0, "充电宝"), None);
        // All of it before a word of it: "API" on the first line does not win over "API 预案" on the fifth.
        let lines: Vec<serde_json::Value> = ["API 已接入", "预案再议", "下周上线", "先测", "api 预案"].iter().map(|t| serde_json::json!({ "text": t })).collect();
        assert_eq!(said_line(&lines, 0, 4, "API 预案"), Some(4));
        let heard = vec![serde_json::json!({ "text": "API 已接入" }), serde_json::json!({ "text": "应急方案", "heard": { "text": "API 预案" } })];
        assert_eq!(said_line(&heard, 0, 1, "API 预案"), Some(1), "all of it as heard before a word of it as it reads now");
        assert_eq!(said_line(&lines, 0, 4, "API 方案"), Some(0), "no line with all of it: the first with a word of it");
        // A passage of 第 046 项 to 第 051 项: 第048项 opens 第 048 项, not the first; as it was heard too; all of it
        // with no space before a word of it on an earlier line; and a deleted or merged one not.
        let rows: Vec<serde_json::Value> = (46..=51).map(|i| serde_json::json!({ "text": format!("第 {i:03} 项") })).collect();
        assert_eq!(said_line(&rows, 0, 5, "第048项"), Some(2));
        assert_eq!(said_line(&rows, 0, 5, "第 048 项"), Some(2));
        assert_eq!(said_line(&rows, 0, 5, "第046项"), Some(0));
        let mut gone = rows.clone();
        gone[2]["deleted"] = true.into();
        assert_eq!(said_line(&gone, 0, 5, "第048项"), Some(0), "deleted: by meaning, the first");
        gone[2] = serde_json::json!({ "text": "第 048 项", "mergedInto": "l9" });
        assert_eq!(said_line(&gone, 0, 5, "第048项"), Some(0), "merged: the same");
        let heard = vec![serde_json::json!({ "text": "048 号先放" }), serde_json::json!({ "text": "第四十八项", "heard": { "text": "第 048 项" } })];
        assert_eq!(said_line(&heard, 0, 1, "第048项"), Some(1), "as heard, before a word of it as it reads now");
        let word_first = vec![serde_json::json!({ "text": "第048 先放" }), serde_json::json!({ "text": "第 048 项" })];
        assert_eq!(said_line(&word_first, 0, 1, "第048 项"), Some(1), "all of it with no space before a word of it");
    }

    /// New words in the search box drop what was found for the old and any answer still to come for them at once:
    /// an answer to the old words arriving while typing pauses, or after the box is cleared or holds one character,
    /// is not taken for the new; the same words again change nothing and ask nothing more.
    #[test]
    fn an_answer_to_old_words_is_not_taken_for_new_ones() {
        use super::query_changed;
        let (mut asked, mut hits, mut ticket) = (String::new(), vec![], 0u64);
        assert!(query_changed(&mut asked, &mut hits, &mut ticket, "API"));
        ticket += 1;
        let sent = ticket;
        hits.push(alcyo_search::service::Found { meeting: "m1".into(), title: "例会".into(), source: alcyo_search::Source::Transcript { first: 0, last: 1 }, text: "API 已接入".into(), score: 1.0 });
        for text in ["API 预案", "", "A"] {
            assert!(query_changed(&mut asked, &mut hits, &mut ticket, text));
            assert!(hits.is_empty() && ticket != sent, "{text:?}: the answer for \"API\" is no longer taken");
        }
        let now = ticket;
        assert!(!query_changed(&mut asked, &mut hits, &mut ticket, "A"));
        assert_eq!(ticket, now, "the same words: nothing more");
    }

    /// The search box says what it finds: on the desktop, what was said, written or decided only while search by
    /// meaning runs, else meeting names, which is all it then finds; on the iPad, what was said either way.
    #[test]
    fn the_search_box_says_what_it_finds() {
        use super::search_hint;
        assert_eq!(search_hint(false, true), "search-what-was-said");
        assert_eq!(search_hint(false, false), "meeting-name");
        assert_eq!((search_hint(true, true), search_hint(true, false)), ("home-search", "home-search"));
        for key in ["search-what-was-said", "meeting-name", "home-search"] {
            assert_ne!(crate::i18n::t(key), key, "{key}");
        }
    }
}

#[cfg(test)]
mod tests {
    /// The Meetings page fits the width it is given: its column never wider than the page allows, template cards in
    /// even rows of one to four (never five as four and one), rows compact in a narrow column, a row's time as its
    /// group says it, and a template's topics cut at four with how many more.
    #[test]
    fn the_meetings_page_fits_its_width() {
        use super::{library_column, library_compact, library_when, template_columns, template_lines, LIBRARY_PAGE_W};
        assert_eq!(library_column(1440.0 - 236.0), LIBRARY_PAGE_W, "a wide window: the column at its widest");
        assert_eq!(library_column(744.0), 664.0, "980 wide less the sidebar");
        assert_eq!(library_column(40.0), 0.0, "never below nothing");
        assert_eq!(template_columns(LIBRARY_PAGE_W, 4), 4);
        assert_eq!(template_columns(LIBRARY_PAGE_W, 5), 3, "five as three and two, not four and one");
        assert_eq!(template_columns(LIBRARY_PAGE_W, 6), 4, "four and two");
        assert_eq!(template_columns(664.0, 3), 3, "a 980 window holds three");
        assert_eq!(template_columns(664.0, 4), 2, "four there as two and two, not three and one");
        assert_eq!(template_columns(400.0, 4), 2);
        assert_eq!(template_columns(120.0, 4), 1, "one at least, however narrow");
        assert!(library_compact(560.0) && !library_compact(664.0));
        assert_eq!(library_when("2026-12-19 12:59", 1), "12:59", "today: the time");
        assert_eq!(library_when("2026-12-19 12:59", 2), "12:59", "yesterday: the time");
        assert_eq!(library_when("2026-12-18 09:00", 3), "2026-12-18", "earlier: the date");
        assert_eq!(library_when("2026-12-18 09:00", 0), "2026-12-18", "pinned: the date");
        assert_eq!(library_when("", 1), "", "an unreadable time says nothing");
        let topics: Vec<String> = ["a", "b", "c", "d", "e", "f"].iter().map(|s| s.to_string()).collect();
        assert_eq!(template_lines(&topics, 4), (&topics[..4], 2));
        assert_eq!(template_lines(&topics[..3], 4), (&topics[..3], 0));
        assert_eq!(template_lines(&[], 4), (&[][..], 0));
    }

    /// A meeting already on disk that turns empty is written, so its file says what happened to it; one never saved
    /// and still empty is not. As met: an import saved with no line yet, failed after (no voice pack, a damaged file).
    #[test]
    fn a_meeting_on_disk_is_written_when_it_turns_empty_and_a_new_empty_one_is_not() {
        use super::worth_writing;
        use alcyo_meetings::{Live, Origin, Store};
        assert!(!worth_writing(false, &Origin::New));
        assert!(worth_writing(true, &Origin::New));
        assert!(worth_writing(false, &Origin::Current));
        assert!(worth_writing(false, &Origin::Legacy { source_hash: "h".into() }));
        let dir = std::env::temp_dir().join(format!("alcyo-written-empty-{}", std::process::id()));
        let store = Store::new(dir.clone());
        let mut live = Live::new();
        live.set_import_info(serde_json::json!({ "file": "a.wav", "state": "importing", "mode": "draw", "seconds": 32.0 }));
        let id = live.id().to_string();
        let origin = live.origin.clone();
        store.save(&id, live.snapshot(), &origin, live.revision).unwrap();
        let mut opened = Live::from_loaded(store.load(&id).unwrap().unwrap());
        assert!(!opened.has_content() && worth_writing(opened.has_content(), &opened.origin));
        let mut info = opened.import_info();
        info["state"] = serde_json::json!("failed");
        opened.set_import_info(info);
        let origin = opened.origin.clone();
        store.save(&id, opened.snapshot(), &origin, opened.revision).unwrap();
        assert_eq!(Live::from_loaded(store.load(&id).unwrap().unwrap()).import_info()["state"], "failed");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A new meeting that only listened, nothing heard as words and nothing drawn, is saved once its file is finished
    /// with sound in it, listed, and opens again with its recording and still nothing else in it. Blank, with sound kept
    /// off (listening counted, no file), with its file entered but not finished, or finished with no samples, it is not.
    #[test]
    fn a_new_meeting_that_only_kept_sound_is_saved_and_found_again() {
        use super::worth_writing_live;
        use alcyo_meetings::{Live, Store};
        let dir = std::env::temp_dir().join(format!("alcyo-sound-only-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let store = Store::new(dir.clone());
        let mut live = Live::new();
        assert!(!worth_writing_live(&live), "blank");
        live.add_recorded(32_000.0);
        assert!(!worth_writing_live(&live), "listened with sound kept off");
        live.add_audio("audio-1797516000000.opus", 1_797_516_000_000.0, 32_000.0);
        assert!(!worth_writing_live(&live), "its file not finished yet");
        let mut silent = Live::new();
        silent.add_audio("audio-1797516100000.opus", 1_797_516_100_000.0, 2_000.0);
        assert!(silent.audio_kept("audio-1797516100000.opus", 0.0, 0.0) && !worth_writing_live(&silent), "no samples");
        assert!(live.audio_kept("audio-1797516000000.opus", 511_999.0 / 16.0, 0.0));
        assert!(worth_writing_live(&live) && !live.has_content(), "sound kept, and still nothing said or drawn");
        let (id, origin) = (live.id().to_string(), live.origin.clone());
        store.save(&id, live.snapshot(), &origin, live.revision).unwrap();
        assert_eq!(store.list().unwrap().iter().map(|m| m.id.clone()).collect::<Vec<_>>(), [id.clone()]);
        let opened = Live::from_loaded(store.load(&id).unwrap().unwrap());
        assert!(opened.kept_sound() && opened.has_recording() && !opened.has_content() && opened.audio().len() == 1);
        assert!(worth_writing_live(&opened), "on disk now: written when it changes");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A meeting with sound noted the old way (0.36.3, or an import: its file, start and length, never told finished) is
    /// something to look at, so no model page covers it, though a new one so noted is still not written; an empty one,
    /// or one whose sound lasted nothing, is neither.
    #[test]
    fn sound_noted_the_old_way_is_not_covered_and_is_not_written_new() {
        use super::{shows_something, worth_writing_live};
        use alcyo_meetings::Live;
        let empty = Live::new();
        assert!(!shows_something(&empty) && !worth_writing_live(&empty));
        let mut old = Live::new();
        old.add_audio("audio-1797516000000.opus", 1_797_516_000_000.0, 32_000.0);
        assert!(!old.kept_sound() && !old.has_content());
        assert!(shows_something(&old), "its sound is there to export and replay");
        assert!(!worth_writing_live(&old), "a new meeting is written only once its sound is told finished");
        let mut nothing = Live::new();
        nothing.add_audio("audio-1797516100000.opus", 1_797_516_100_000.0, 0.0);
        assert!(!shows_something(&nothing));
    }

    /// A file finished after its new meeting was left goes to that meeting alone, which is then saved: not to another
    /// left meanwhile, nor when the file is of no meeting left; one finished with no samples saves nothing, and a
    /// meeting with another file still to come waits for it.
    #[test]
    fn a_file_finished_after_its_meeting_was_left_goes_to_that_meeting_alone() {
        use super::{left_sound_kept, LeftSound};
        use alcyo_meetings::{Live, Store};
        let held = |live: &mut Live| LeftSound { files: live.sound_to_come(), raw: live.snapshot(), revision: live.revision };
        let (mut a, mut b, mut c) = (Live::new(), Live::new(), Live::new());
        a.add_audio("audio-1.opus", 1.0, 32_000.0);
        b.add_audio("audio-2.opus", 2.0, 32_000.0);
        c.add_audio("audio-3.opus", 3.0, 1_000.0);
        c.add_audio("audio-4.opus", 4.0, 1_000.0);
        let mut left = vec![held(&mut a), held(&mut b), held(&mut c)];
        assert!(left_sound_kept(&mut left, "audio-9.opus", 32_000.0, 0.0).is_none() && left.len() == 3, "no meeting's");
        assert!(left_sound_kept(&mut left, "audio-2.opus", 0.0, 0.0).is_none() && left.len() == 2, "no samples: let go");
        assert!(left_sound_kept(&mut left, "audio-3.opus", 0.0, 0.0).is_none());
        assert_eq!(left.iter().map(|l| l.files.clone()).collect::<Vec<_>>(), [vec!["audio-1.opus".to_string()], vec!["audio-4.opus".to_string()]], "another file to come");
        let mut found = left_sound_kept(&mut left, "audio-1.opus", 31_999.94, 0.0).expect("its own meeting");
        assert_eq!(found.id(), a.id());
        assert!(found.kept_sound() && !found.has_content() && left.len() == 1);
        let dir = std::env::temp_dir().join(format!("alcyo-sound-left-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let store = Store::new(dir.clone());
        let (id, origin) = (found.id().to_string(), found.origin.clone());
        store.save(&id, found.snapshot(), &origin, found.revision).unwrap();
        assert_eq!(store.list().unwrap().len(), 1);
        assert!(store.load(b.id()).unwrap().is_none() && store.load(c.id()).unwrap().is_none());
        assert!(Live::from_loaded(store.load(&id).unwrap().unwrap()).kept_sound());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A saved meeting reopened while the model warms up on the CPU stayed under "Getting the model ready" for minutes.
    /// The page covers only a meeting with nothing in it; a meeting with something in it is as if Carry on were chosen,
    /// until this start of the model ends, even if it is emptied or another is opened meanwhile. An empty one still gets
    /// the page as before: on the desktop past five seconds or at the first compile, on the iPad at the first compile
    /// only. Whether the meeting has something in it is asked only when the page would show, and not again once it
    /// stepped aside.
    #[test]
    fn the_model_getting_ready_never_covers_a_meeting_with_something_in_it() {
        use std::cell::Cell;
        use std::time::{Duration, Instant};
        let wait = |first_time: bool, slow: bool| super::Preparing {
            started: if slow { Instant::now() - super::PREPARING_PAGE_AFTER - Duration::from_secs(1) } else { Instant::now() },
            first_time,
            done: 0,
            total: 0,
            dismissed: false,
        };
        // (iPad, first compile, past five seconds) → whether an empty meeting gets the page.
        for (ipad, first_time, slow, page) in [
            (false, false, false, false),
            (false, false, true, true),
            (false, true, false, true),
            (true, false, false, false),
            (true, false, true, false),
            (true, true, false, true),
            (true, true, true, true),
        ] {
            let p = wait(first_time, slow);
            assert_eq!(p.covers_on(ipad, || false), page, "ipad {ipad}, first {first_time}, slow {slow}");
            assert!(!p.covers_on(ipad, || true), "never over something: ipad {ipad}, first {first_time}, slow {slow}");
        }
        // Asked only when the page would show.
        let asked = Cell::new(0);
        assert!(!wait(false, false).covers_on(false, || {
            asked.set(asked.get() + 1);
            false
        }));
        assert_eq!(asked.get(), 0);
        // Something in it once: not again, on either, until this start ends; and not asked again.
        for ipad in [false, true] {
            let mut p = wait(true, true);
            p.step_aside_for(|| false);
            assert!(p.covers_on(ipad, || false), "nothing in it: as before");
            p.step_aside_for(|| true);
            assert!(!p.covers_on(ipad, || false), "stepped aside, even emptied");
            p.step_aside_for(|| panic!("not asked again"));
            // A new start of the model is a new wait.
            assert!(wait(true, true).covers_on(ipad, || false));
        }
        // Carry on, as before.
        let mut chosen = wait(true, true);
        chosen.dismissed = true;
        assert!(!chosen.covers_on(false, || false) && !chosen.covers_on(true, || false));
        chosen.step_aside_for(|| panic!("not asked after Carry on"));
    }

    /// Each tab of the settings page, and a scene's own page, scrolls by itself: none shares another's place.
    #[test]
    fn each_settings_tab_scrolls_by_itself() {
        use super::{settings_page_id, SettingsTab};
        use alcyo_agent::scene::Scene;
        let tabs = [SettingsTab::Model, SettingsTab::Speech, SettingsTab::General, SettingsTab::Storage, SettingsTab::Shortcuts, SettingsTab::About, SettingsTab::People, SettingsTab::Scenes];
        let ids: std::collections::HashSet<String> = tabs.iter().map(|t| settings_page_id(*t, None)).collect();
        assert_eq!(ids.len(), tabs.len());
        assert_eq!(settings_page_id(SettingsTab::Speech, None), settings_page_id(SettingsTab::Speech, None));
        let pack = Scene::ALL.iter().copied().find(|s| *s != Scene::General).expect("a scene with its own page");
        assert_ne!(settings_page_id(SettingsTab::Scenes, Some(pack)), settings_page_id(SettingsTab::Scenes, None));
        // A scene left open does not change another tab's.
        assert_eq!(settings_page_id(SettingsTab::Speech, Some(pack)), settings_page_id(SettingsTab::Speech, None));
    }

    /// A failed update says, in the interface's language, what happened and what to do, never the error's words
    /// (addresses, paths, the system's); going on from where it stopped, or discarded, only where the error says so.
    #[test]
    fn a_failed_update_says_what_happened_in_its_own_words() {
        use super::{update_trouble, UpdateStage};
        let url = "https://example.invalid/alcyo-0.37.2.tar.gz";
        let said = [
            update_trouble(UpdateStage::Check, &format!("could not reach the update server: {url}: timed out"), 0),
            update_trouble(UpdateStage::Download, "Not enough disk space for Alcyo: it needs 0.0 GB and 0.0 GB is free.", 10 * 1024 * 1024),
            update_trouble(UpdateStage::Download, "Alcyo failed verification and was discarded. Please try again.", 1),
            update_trouble(UpdateStage::Download, &format!("Alcyo stopped at 5 of 10 bytes; the next attempt continues from there: GitHub: {url}"), 1),
            update_trouble(UpdateStage::Download, &format!("all download sources failed: {url}"), 1),
            update_trouble(UpdateStage::Install, "this update is not signed by Alcyo, so it was not installed", 1),
            update_trouble(UpdateStage::Install, "/opt/alcyo cannot be written to. Install the update the way this copy was installed.", 1),
            update_trouble(UpdateStage::Install, "the new version failed its self-check, so it was not installed", 1),
            update_trouble(UpdateStage::Start, "No such file or directory (os error 2)", 0),
        ];
        let keys = ["update-check-failed", "update-no-space", "update-discarded", "update-download-stopped", "update-download-failed", "update-not-signed", "update-not-writable", "update-install-failed", "update-start-failed"];
        for (text, key) in said.iter().zip(keys) {
            assert!(!text.contains("http") && !text.contains("/opt") && !text.contains("os error") && !text.contains("GitHub"), "{key}: {text}");
            if key != "update-no-space" {
                assert_eq!(text, super::t(key), "{key}");
            }
        }
        assert!(said[1].contains("10 MB"), "the size as Settings says sizes: {}", said[1]);
        // A server's 503 before any byte came: nothing kept to go on from.
        let none = update_trouble(UpdateStage::Download, &format!("Alcyo stopped at 0 of 10485760 bytes; the next attempt continues from there: GitHub: {url}: status code 503"), 1);
        assert_eq!(none, super::t("update-download-failed"));
        // Only a download that says so goes on from where it stopped, or was discarded.
        assert_ne!(said[4], said[3]);
        assert_ne!(said[4], said[2]);
    }

    /// The title bar's update chip stays from the offer to the restart, with the download's percent, never
    /// clickable while it works; a failed install or restart leads to the details, a failed check shows nothing.
    #[test]
    fn the_update_chip_stays_through_the_update() {
        use super::{update_chip, ChipAction, UpdateState};
        let release = alcyo_update::Release { version: "0.37.2".into(), notes: String::new(), url: String::new(), size: 1000, sha256: String::new(), signature: String::new() };
        let progress = |done, total| Some(alcyo_models::Progress { done, total, speed: 0, source: None, verifying: false, testing: false });
        let action = |s: UpdateState, failed| update_chip(&s, failed).map(|(_, a)| a);
        assert_eq!(action(UpdateState::Available(release.clone()), false), Some(ChipAction::Install));
        for p in [None, progress(0, 0), progress(5, 100), progress(100, 100)] {
            assert_eq!(action(UpdateState::Installing { release: release.clone(), progress: p }, false), Some(ChipAction::Wait));
        }
        let at = |done| update_chip(&UpdateState::Installing { release: release.clone(), progress: progress(done, 1000) }, false).unwrap().0;
        assert!(at(425).contains("42") && at(999).contains("99") && !at(999).contains("100"), "{} {}", at(425), at(999));
        assert_eq!(action(UpdateState::ReadyToRestart(release.clone()), false), Some(ChipAction::Restart));
        assert_eq!(action(UpdateState::Failed("disk full".into()), true), Some(ChipAction::Details));
        assert!(!update_chip(&UpdateState::Failed("disk full".into()), true).unwrap().0.contains("disk full"), "never the raw error");
        for quiet in [UpdateState::Failed("offline".into()), UpdateState::Idle, UpdateState::Checking, UpdateState::UpToDate] {
            assert_eq!(action(quiet, false), None);
        }
    }

    /// The iPad's card for words being written fits the board with 8 clear on either side, at 320 and 378 points
    /// as on a full iPad, its field and check side by side within it; on a board too narrow for even the smallest
    /// field the field stays usable.
    #[test]
    fn the_ipad_s_writing_card_fits_the_board() {
        use super::{ipad_edit_card, IPAD_EDIT_CHROME, IPAD_EDIT_FIELD, IPAD_EDIT_FIELD_MIN};
        for canvas in [320.0, 378.0, 1024.0] {
            let (card, field) = ipad_edit_card(canvas);
            assert!(card + 16.0 <= canvas, "{canvas}: {card} wide");
            assert_eq!(card, field + IPAD_EDIT_CHROME, "{canvas}: what it holds is what it is");
            assert!((IPAD_EDIT_FIELD_MIN..=IPAD_EDIT_FIELD).contains(&field));
        }
        assert_eq!(ipad_edit_card(320.0), (304.0, 304.0 - IPAD_EDIT_CHROME));
        assert_eq!(ipad_edit_card(1024.0).1, IPAD_EDIT_FIELD, "as wide as before where there is room");
        assert_eq!(ipad_edit_card(100.0).1, IPAD_EDIT_FIELD_MIN);
    }

    /// On the iPad, 1133 points wide with the rail at the left and the transcript open from 867, the bar of an item
    /// (「镇上吃面」 at 585, or one in the column nearest the transcript, or at the left edge) is placed with its last
    /// action, remove, clear of both, and the writing card fits between them; with less room the bar wraps within it.
    /// At 320 points and on the desktop, as before; too narrow between them for a card, the whole board.
    #[test]
    fn the_ipad_s_bar_keeps_clear_of_the_transcript() {
        use super::{bar_rows, bar_span, ipad_edit_card, BOARD_MARGIN, TOOLBAR_W, TOOLBAR_W_EDIT, TOOLBAR_W_FORMULA};
        let beside = |w: f32, rail: f32, panel: f32| [rail + BOARD_MARGIN, 120.0, w - panel + BOARD_MARGIN, 100.0];
        let (left, right) = bar_span(1133.0, beside(1133.0, 66.0, 867.0), true);
        assert_eq!((left, right), (66.0, 867.0));
        let actions = TOOLBAR_W_EDIT + TOOLBAR_W_FORMULA;
        let (width, rows) = bar_rows(TOOLBAR_W, actions, right - left);
        assert_eq!(rows, 1);
        for node in [585.0_f32, 820.0, 20.0] {
            let x = node.clamp(left, (right - width).max(left));
            assert!(x >= left && x + width <= right, "{node}: from {x}, {width} wide");
        }
        assert!(ipad_edit_card(right - left + 16.0).0 <= right - left);
        let (left, right) = bar_span(700.0, beside(700.0, 66.0, 420.0), true);
        assert_eq!((left, right), (66.0, 420.0));
        let (width, rows) = bar_rows(TOOLBAR_W, actions, right - left);
        assert!(rows == 2 && width <= right - left, "{width} in {rows} rows");
        assert_eq!(bar_span(320.0, [16.0, 76.0, 16.0, 200.0], true), (8.0, 312.0));
        assert_eq!(bar_span(1133.0, beside(1133.0, 66.0, 867.0), false), (8.0, 1125.0));
        assert_eq!(bar_span(400.0, beside(400.0, 66.0, 200.0), true), (8.0, 392.0));
    }

    /// The selection's bar keeps one row where the board has room, as on the desktop; at 320 and 378 points wide
    /// (304 and 362 of room) a topic's marks keep their row, and formula, change and remove go on a second, both
    /// rows within the room.
    #[test]
    fn a_narrow_board_puts_the_bar_s_actions_on_a_second_row() {
        use super::{bar_rows, TOOLBAR_W, TOOLBAR_W_EDIT, TOOLBAR_W_FORMULA};
        let actions = TOOLBAR_W_EDIT + TOOLBAR_W_FORMULA;
        assert_eq!(bar_rows(TOOLBAR_W, actions, 1000.0), (TOOLBAR_W + actions, 1));
        for room in [304.0, 362.0] {
            let (width, rows) = bar_rows(TOOLBAR_W, actions, room);
            assert_eq!((width, rows), (room, 2), "{room}: the marks' row as wide as the room");
            assert!(TOOLBAR_W <= room && actions <= room, "{room}: each row within it");
        }
        assert_eq!(bar_rows(TOOLBAR_W, 0.0, 304.0), (TOOLBAR_W, 1), "imported text: no actions, one row");
        // Wider than the room, it wraps within it, a row more for what it offers first.
        assert_eq!(bar_rows(TOOLBAR_W + super::TOOLBAR_W_SPEAKER, actions, 304.0), (304.0, 3), "a speaker's node");
        assert_eq!(bar_rows(super::TOOLBAR_W_WITH_UNITS, actions, 304.0), (304.0, 3), "an imported line");
        assert_eq!(bar_rows(super::TOOLBAR_W_WITH_UNITS, 0.0, 304.0), (304.0, 2), "an imported block");
    }

    /// The bar goes under the node where it fits above what the board keeps clear at the bottom (a keyboard
    /// included), else over it, and never past the top or the bottom: two rows (72) and the iPad's card (52) alike.
    #[test]
    fn the_bar_goes_under_or_over_the_node_within_the_room() {
        use super::bar_y;
        let (top, floor) = (80.0, 400.0);
        assert_eq!(bar_y((100.0, 130.0), 72.0, top, floor), 138.0, "under");
        assert_eq!(bar_y((300.0, 330.0), 72.0, top, floor), 220.0, "over: under would go past the floor");
        assert_eq!(bar_y((300.0, 330.0), 52.0, top, floor), 338.0, "the card fits under");
        let squeezed = bar_y((90.0, 360.0), 72.0, top, floor);
        assert!(squeezed >= top && squeezed + 72.0 <= floor, "neither side: within the room, {squeezed}");
        // The node scrolled off the board, above or below: the bar stays in the room.
        assert_eq!(bar_y((-500.0, -470.0), 72.0, top, floor), top, "off the top");
        assert_eq!(bar_y((900.0, 930.0), 72.0, top, floor), floor - 72.0, "off the bottom");
        assert_eq!(bar_y((20.0, 50.0), 52.0, top, floor), 80.0, "under it would start over the top bar");
        // A room shorter than the bar (a short window, the keyboard up): at its top, not over the top bar.
        assert_eq!(bar_y((100.0, 130.0), 72.0, top, 120.0), top);
    }

    /// The card a title, a formula or a note is written in keeps above what lies over a narrow window's foot (the
    /// transcript's sheet, its keyboard in it, or the newest line) where it fits, as at 738 × 516 or 600 × 360 with
    /// the newest line; where it cannot (600 × 360 with the sheet out), at the top, over as little of it as can be.
    #[test]
    fn the_card_written_in_keeps_above_the_sheet_or_the_newest_line() {
        use super::ipad_card::compact_cover;
        use super::{bar_y, IPAD_EDIT_H};
        let (top, bar) = (76.0, 68.0);
        let place = |h: f32, covered: f32, node: (f32, f32)| {
            let cover_top = h - covered;
            (bar_y(node, IPAD_EDIT_H, top, cover_top - 8.0), cover_top)
        };
        for (h, sheet, last, node) in [(516.0, Some(236.0), false, (160.0, 180.0)), (360.0, None, true, (150.0, 170.0)), (474.0, Some(200.0), false, (150.0, 172.0))] {
            let (y, cover_top) = place(h, compact_cover(bar, sheet, last), node);
            assert!(y >= top && y + IPAD_EDIT_H <= cover_top, "{h}: {y}..{} under {cover_top}", y + IPAD_EDIT_H);
        }
        // No room above the sheet: at the top, the sheet's grabber all it covers.
        let (y, cover_top) = place(360.0, compact_cover(bar, Some(167.0), false), (150.0, 170.0));
        assert_eq!(y, top);
        assert!(y + IPAD_EDIT_H - cover_top < 8.0, "{y} over {cover_top}");
        // The sheet out counts, not the newest line it puts away; nothing over the bar, only the bar.
        assert_eq!(compact_cover(bar, Some(167.0), true), bar + 167.0);
        assert_eq!(compact_cover(bar, None, false), bar);
    }

    /// The field is cleared and gives the board its keys back only when an edit was closed under it (another meeting
    /// or board) and it still has them: not while an edit is open, a new one included, nor when the keys are elsewhere.
    #[test]
    fn only_a_field_left_with_the_keys_and_no_edit_is_cleared() {
        use super::stale_label;
        assert!(stale_label(false, true), "the meeting changed while composing");
        assert!(!stale_label(true, true), "writing, or a new edit opened");
        assert!(!stale_label(false, false), "the keys are elsewhere");
        assert!(!stale_label(true, false));
    }

    /// A formula typed in the selection's bar is one change under what it was asked for, as typed, in that meeting
    /// and on that board, and only for a topic, an item or a box still there; nothing typed, or anything else, adds
    /// nothing, and nothing else on the board changes.
    /// A note asked for on the circle card is the words typed, as they are, under the first thing circled, as one
    /// change: nothing typed, another meeting or board, or that thing gone or no longer circled adds nothing, and
    /// words already on the board change nothing there.
    #[test]
    fn a_note_typed_from_the_circle_goes_under_the_first_thing_circled_as_typed() {
        use alcyo_board::graph::{parse_ops, Graph, Kind, Op, Ref};
        let mut g = Graph::default();
        g.apply(&parse_ops("T 「经费」\nT 「数据采集」\nL n1 「预算」"));
        let under = ("m1".to_string(), 0, "n1".to_string());
        let pointed = vec!["n1".to_string(), "n2".to_string()];
        for typed in ["预算明天下午定", "删除", "合为一个主题「出门准备」", "(D n2)", "备注"] {
            let op = super::note_to_add(&under, "m1", 0, &g, &pointed, &format!(" {typed}  "));
            assert_eq!(op, Some(Ok(Op::K(Ref::Id("n1".into()), typed.into()))), "{typed}: as typed, under the first");
            let mut after = g.clone();
            after.apply(&[op.unwrap().unwrap()]);
            assert_eq!(after.nodes.len(), g.nodes.len() + 1, "{typed}: one thing added");
            let note = after.nodes.last().unwrap();
            assert_eq!((note.kind, note.label.as_str(), note.parent.as_deref()), (Kind::Note, typed, Some("n1")));
            let shape = |n: &alcyo_board::graph::Node| (n.id.clone(), n.label.clone(), n.parent.clone(), n.kind);
            assert!(g.nodes.iter().zip(&after.nodes).all(|(a, b)| shape(a) == shape(b)), "{typed}: the rest as it was");
        }
        for (meeting, page, typed) in [("m1", 0, " \n "), ("m2", 0, "周五"), ("m1", 1, "周五")] {
            assert_eq!(super::note_to_add(&under, meeting, page, &g, &pointed, typed), None, "{meeting} {page} {typed:?}");
        }
        assert_eq!(super::note_to_add(&("m1".into(), 0, "n9".into()), "m1", 0, &g, &["n9".into()], "周五"), None, "gone");
        assert_eq!(super::note_to_add(&under, "m1", 0, &g, &["n2".into()], "周五"), None, "no longer the first circled");
        assert_eq!(super::note_to_add(&under, "m1", 0, &g, &[], "周五"), None, "no longer circled");
        // A name on the board already: said as that, not the circle's "nothing would change", and nothing changed, the
        // one of that name included; the draft is kept to be said another way.
        assert_eq!(super::note_to_add(&under, "m1", 0, &g, &pointed, " 预算 "), Some(Err(super::NOTE_TAKEN)));
        assert_eq!(super::note_to_add(&under, "m1", 0, &g, &pointed, "数据采集"), Some(Err(super::NOTE_TAKEN)));
        let said = crate::i18n::t(super::NOTE_TAKEN);
        assert!(!said.is_empty() && said != super::NOTE_TAKEN && said != crate::i18n::t("circle-edit-nothing"), "{said}");
    }

    /// A replay's kept layouts, by board: the one on screen as laid out when the replay began, each other as the
    /// meeting keeps it, never one board's for another; nothing kept, nothing put back.
    #[test]
    fn a_replay_keeps_each_board_s_own_layout() {
        let at = |x: f64| serde_json::json!({ "regionAt": [["n1", { "x": x, "y": 0.0 }]] });
        let (first, second, now) = (at(10.0), at(20.0), at(30.0));
        let kept = super::replay_layouts(&[&first, &second, &serde_json::Value::Null], 1, &now);
        let x = |k: &alcyo_board::board_layout::StableLayout| k.snapshot()["regionAt"][0][1]["x"].as_f64();
        assert_eq!(kept.iter().map(x).collect::<Vec<_>>(), vec![Some(10.0), Some(30.0), None]);
    }

    #[test]
    fn a_formula_is_added_under_what_it_was_asked_for_and_nowhere_else() {
        use alcyo_board::graph::{parse_ops, Graph, Kind, Op, Ref};
        let mut g = Graph::default();
        g.apply(&parse_ops("T 「预算」\nL n1 「反光带」\nK n1 「备注」\nE 「签到」 -> 「领水」"));
        let id = |label: &str| g.nodes.iter().find(|n| n.label == label).map(|n| n.id.clone()).unwrap();
        let under = |label: &str| ("m1".to_string(), 0, id(label));
        let typed = r"合计 $\boxed{160}$ 元";
        for label in ["预算", "反光带", "签到"] {
            let op = super::formula_to_add(&under(label), "m1", 0, &g, &format!("  {typed} "));
            assert_eq!(op, Some(Op::Attached(Kind::Formula, Some(Ref::Id(id(label))), typed.into())), "{label}");
        }
        let item = under("反光带");
        for (meeting, page, typed) in [("m1", 0, "   "), ("m2", 0, typed), ("m1", 1, typed)] {
            assert_eq!(super::formula_to_add(&item, meeting, page, &g, typed), None, "{meeting} {page} {typed:?}");
        }
        assert_eq!(super::formula_to_add(&under("备注"), "m1", 0, &g, typed), None, "not under a note");
        assert_eq!(super::formula_to_add(&("m1".into(), 0, "n99".into()), "m1", 0, &g, typed), None, "not under what is gone");
        // Put there, it is one formula under the item, as typed, and the rest is as it was.
        let before = g.nodes.len();
        let mut after = g.clone();
        after.apply(&[super::formula_to_add(&item, "m1", 0, &g, typed).unwrap()]);
        let added: Vec<_> = after.nodes.iter().skip(before).collect();
        assert_eq!(added.len(), 1);
        assert_eq!((added[0].kind, added[0].label.as_str(), added[0].parent.as_deref()), (Kind::Formula, typed, Some(item.2.as_str())));
        assert_eq!(&after.nodes[..before], &g.nodes[..]);
    }

    /// Settings' sample of the hand has Chinese in its first point in either Chinese hand, and the same words in
    /// both, so choosing between them shows the difference in any interface language (seen in English with 1be77a5).
    #[test]
    fn the_hand_sample_shows_chinese_in_either_hand() {
        use alcyo_board::glyphs::{Glyphs, HanziSource, Writing};
        let words = |shouji: bool| {
            let mut glyphs = Glyphs::load(HanziSource::Directory(std::env::temp_dir().join("alcyo-no-glyphs")).with_writing(Writing { shouji, mono: false })).unwrap();
            super::sample_words(&mut glyphs)
        };
        let (standard, shouji) = (words(false), words(true));
        assert_eq!(standard, shouji);
        assert!(standard[1].chars().any(|c| ('\u{3400}'..='\u{9fff}').contains(&c)), "{standard:?}");
    }

    /// A scripted run whose recording could not be read or was not heard to its end is not summed up from part of it,
    /// nor one in which nobody said anything.
    #[test]
    fn a_run_not_heard_to_its_end_is_not_summed_up() {
        assert!(super::sums_up_script(true, true, true));
        assert!(!super::sums_up_script(true, false, true), "not heard to its end, or unreadable: no summary");
        assert!(!super::sums_up_script(true, true, false), "nothing said: nothing sent to the model");
        assert!(!super::sums_up_script(false, true, true));
    }

    /// Seen with 216eb06: a folder it could not write to said exit_save_ok:false, and a WAV it could not read
    /// heard_to_end:false, both leaving with 0, taken for saved by anything reading the code alone.
    #[test]
    fn a_scripted_run_leaves_with_0_only_when_saved_and_heard_to_its_end() {
        use super::script_exit_code;
        assert_eq!(script_exit_code(true, true), 0, "saved: a case, a WAV heard through (silent or empty too), no model");
        assert_eq!(script_exit_code(false, true), 1, "not saved");
        assert_eq!(script_exit_code(true, false), 1, "the recording unreadable or not heard to its end");
        assert_eq!(script_exit_code(false, false), 1);
    }

    /// Only a --case or --wav script's own meeting, while it is shown, is said on standard output: not a user's
    /// meeting (no script), not another shown since, not the script's shown again (counted as another).
    #[test]
    fn only_the_script_s_meeting_is_said_on_standard_output() {
        assert!(!super::script_meeting_shown(None, 1), "a meeting of the user's own");
        assert!(super::script_meeting_shown(Some(1), 1), "the script's meeting");
        assert!(!super::script_meeting_shown(Some(1), 2), "another meeting, or the script's opened again");
    }

    /// A batch whose strokes were all taken away before being written loses its timing, unreported; one still
    /// being written keeps it.
    #[test]
    fn a_batch_redrawn_away_is_not_timed() {
        let at = std::time::Instant::now();
        let timing = |id| super::Timing { id, text: String::new(), asr_ms: None, llm_ms: 0, batch: 1, ended: at, arrived: at, first_ink: Some(at), strokes: 3 };
        let mut timings = vec![timing(1), timing(2), timing(3)];
        super::still_writing(&mut timings, |batch| batch == 2);
        assert_eq!(timings.iter().map(|t| t.id).collect::<Vec<_>>(), [2]);
        super::still_writing(&mut timings, |_| false);
        assert!(timings.is_empty());
    }

    /// A sentence written late is said as information: on its own, said once however often, and never in place of
    /// something else being said; the notice, where failures and undo's warning are, is another field and untouched.
    #[test]
    fn a_sentence_written_late_is_said_as_information_on_its_own() {
        let late = "Added to the transcript at the time it was said. The board is unchanged.";
        let mut info = None;
        super::say_info(&mut info, late);
        super::say_info(&mut info, late);
        assert_eq!(info.as_deref(), Some(late));
        let mut info = Some("Sharing stopped.".to_string());
        super::say_info(&mut info, late);
        assert_eq!(info.as_deref(), Some("Sharing stopped."));
    }

    /// A's WAV, done after B was shown, is not said or shared on B, nor on A shown again; on A still shown it is,
    /// and its "share again" with it.
    #[test]
    fn an_export_lands_only_on_the_meeting_it_was_made_from() {
        use super::{landed, Exported};
        let saved = || Some(Exported::Saved { path: std::path::PathBuf::from("onlya.wav"), text_left_out: false });
        assert_eq!(landed(4, 4, saved()), saved(), "the same meeting still shown");
        assert_eq!(landed(4, 5, saved()), None, "another meeting shown since");
        assert_eq!(landed(4, 6, saved()), None, "out to another and back to it");
        assert_eq!(landed(4, 5, Some(Exported::Failed("disk full".into()))), None, "nor its error");
        assert_eq!(landed(4, 4, None), None, "the save panel put away");
    }

    /// The recording is offered whatever the board: on a blank one too, and held back only while it is being kept or
    /// when there is none, saying which.
    #[test]
    fn the_recording_is_offered_on_a_blank_board_and_waits_while_kept() {
        use super::wav_blocked_by;
        assert_eq!(wav_blocked_by(false, true), None);
        assert_eq!(wav_blocked_by(true, true), Some("recording-wav-wait"), "listening, or its file still being finished");
        assert_eq!(wav_blocked_by(true, false), Some("recording-wav-wait"), "the first recording, still being kept");
        assert_eq!(wav_blocked_by(false, false), Some("recording-wav-none"));
        for key in ["recording-wav", "recording-wav-wait", "recording-wav-none", "ipad-recording-wav-none", "recording-wav-hint", "exp-wav-short"] {
            assert_ne!(crate::i18n::t(key), key, "{key} is said");
        }
    }

    #[test]
    fn a_save_that_failed_once_is_tried_again_and_never_keeps_the_app_open_twice() {
        use super::{closing_saved, Closing};
        assert_eq!(closing_saved::<&str>(Ok(()), false), Closing::Go);
        assert_eq!(closing_saved(Err("disk full"), false), Closing::Stay("disk full"), "said once");
        assert_eq!(closing_saved::<&str>(Ok(()), true), Closing::Go, "saved this time");
        assert_eq!(closing_saved(Err("disk full"), true), Closing::Go, "failing again, it still goes");
    }

    #[test]
    fn the_main_window_fits_the_room_the_taskbar_leaves() {
        use super::{main_window_place, MAIN_MIN, WINDOWS_FRAME};
        let [left, top, right, bottom] = WINDOWS_FRAME;
        // Windows, 1280 × 800 with its taskbar below (760 clear): maximized, restored to what the room holds with the
        // border in it too, counted from the room's corner: the whole window, border and all, is the room.
        let (b, maximized) = main_window_place(Some([0.0, 0.0, 1280.0, 760.0]), true);
        assert!(maximized);
        assert_eq!(b, [8.0, 4.0, 1264.0, 748.0]);
        assert_eq!([b[0] - left, b[1] - top, b[0] + b[2] + right, b[1] + b[3] + bottom], [0.0, 0.0, 1280.0, 760.0]);
        // The taskbar at the left of that screen: the same, counted from the room's corner, which the system puts
        // right of the taskbar; the room narrower.
        let (b, maximized) = main_window_place(Some([62.0, 0.0, 1218.0, 800.0]), true);
        assert!(maximized);
        assert_eq!(b, [8.0, 4.0, 1202.0, 788.0]);
        assert_eq!([b[0] - left, b[1] - top, b[0] + b[2] + right, b[1] + b[3] + bottom], [0.0, 0.0, 1218.0, 800.0]);
        // At the top.
        assert_eq!(main_window_place(Some([0.0, 48.0, 1280.0, 752.0]), true), ([8.0, 4.0, 1264.0, 740.0], true));
        // A big screen, the taskbar anywhere: the usual size at the room's corner, as it always was.
        assert_eq!(main_window_place(Some([0.0, 0.0, 2560.0, 1400.0]), true), ([0.0, 0.0, 1360.0, 860.0], false));
        assert_eq!(main_window_place(Some([62.0, 0.0, 2498.0, 1440.0]), true), ([0.0, 0.0, 1360.0, 860.0], false));
        // Just room: the border right of and below it inside, as the corner leaves it; one pixel less is not room.
        assert_eq!(main_window_place(Some([0.0, 0.0, 1368.0, 868.0]), true).1, false);
        assert!(main_window_place(Some([0.0, 0.0, 1367.0, 868.0]), true).1);
        // A Mac as it always was, its menu bar left to the system.
        assert_eq!(main_window_place(Some([0.0, 25.0, 1512.0, 920.0]), false), ([0.0, 0.0, 1360.0, 860.0], false));
        // A Mac or Linux screen too small: windowed, on the screen, in the middle of the room, nothing maximized.
        assert_eq!(main_window_place(Some([0.0, 25.0, 1280.0, 775.0]), false), ([0.0, 25.0, 1280.0, 775.0], false));
        assert_eq!(main_window_place(Some([100.0, 25.0, 1300.0, 800.0]), false), ([100.0, 25.0, 1300.0, 800.0], false));
        // Never under the least the window may be.
        let (b, _) = main_window_place(Some([0.0, 0.0, 640.0, 400.0]), true);
        assert_eq!((b[2], b[3]), MAIN_MIN);
        // Not known: as it always was.
        assert_eq!(main_window_place(None, true), ([0.0, 0.0, 1360.0, 860.0], false));
        assert_eq!(main_window_place(Some([0.0, 0.0, 0.0, 0.0]), true), ([0.0, 0.0, 1360.0, 860.0], false));
    }

    /// Seen: pages 2 and 4 of four chosen, the note said four boards; and after a wait cancelled, the preview had only
    /// those two and the field was empty, so 1, 3 were "not in it". The preview stays whole until the pages are kept.
    #[test]
    fn the_pages_chosen_of_an_import_come_in_order_once_and_the_rest_stay_to_choose_again() {
        use super::{chosen_pages, note_with_boards, picked_pages, take_pages, NewPage};
        let numbered = [1, 2, 3, 4];
        assert_eq!(chosen_pages(&numbered, &[(2, 2), (4, 4)]), [1, 3]);
        assert_eq!(chosen_pages(&numbered, &[(4, 4), (2, 2), (2, 4)]), [1, 2, 3], "in the document's order, each once");
        assert_eq!(chosen_pages(&numbered, &[]), [0, 1, 2, 3], "none named: all");
        assert!(chosen_pages(&numbered, &[(7, 9)]).is_empty());
        // After a wait, chosen again from the whole preview, by number.
        assert_eq!(picked_pages(numbered.into_iter(), &[1, 3]), [0, 2]);
        let page = |n: u32| {
            let mut graph = alcyo_board::graph::Graph::default();
            graph.extra.insert("underlay".into(), serde_json::json!({ "no": n }));
            if n == 1 {
                graph.extra.insert("references".into(), serde_json::json!(["[1] A paper"]));
            }
            NewPage { graph, jpeg: vec![n as u8; 4] }
        };
        let taken = take_pages(numbered.iter().map(|&n| page(n)).collect(), &[1, 3]);
        assert_eq!(taken.iter().map(|p| p.jpeg[0]).collect::<Vec<_>>(), [2, 4]);
        assert_eq!(taken[0].graph.extra["references"], serde_json::json!(["[1] A paper"]), "the references go with the first page now");
        assert!(!taken[1].graph.extra.contains_key("references"));
        let read = crate::note!("note-imported-pdf", name = "a.pdf", pages = 4, boards = 4);
        let note = note_with_boards(&read, 2);
        assert_eq!(note.message["args"]["pages"], 4, "the document's own page count");
        assert_eq!(note.message["args"]["boards"], 2, "the boards that came in");
        assert_eq!(note.text, crate::note!("note-imported-pdf", name = "a.pdf", pages = 4, boards = 2).text, "the line's text says so too");
        assert_ne!(note.text, read.text);
    }

    /// Seen: importing as a new meeting while listening waited for the last sentence, which came and was still being
    /// drawn, and then the import stopped on that, the panel gone and nothing made.
    #[test]
    fn an_import_as_a_new_meeting_does_not_wait_for_this_ones_drawing() {
        use super::import_waits_for_drawing;
        let drawing = [serde_json::json!({ "text": "末句", "ms": null })];
        let drawn = [serde_json::json!({ "text": "末句", "ms": 1200 }), serde_json::json!({ "text": "typed", "ms": null, "manual": true })];
        assert!(!import_waits_for_drawing(true, &drawing), "a new meeting: this one's last line is kept as it is");
        assert!(import_waits_for_drawing(false, &drawing), "into this meeting: its board is still being drawn");
        assert!(!import_waits_for_drawing(false, &drawn));
    }

    /// Seen: the first sentence at 0.52 to 4.93 s into its listening was kept as 9.83 to 14.24 s, after the ear had
    /// loaded, over the silence that followed it; the rest 1 to 2 s late. Where it lies in the samples is kept.
    #[test]
    fn a_line_is_said_when_its_samples_were_not_when_the_ear_got_to_it() {
        use super::said_over;
        let began = 1_800_000_000_000_u64;
        let said = Some([began + 520, began + 4_928]);
        assert_eq!(said_over(said, began + 14_300, 60, 4.408), [began + 520, began + 4_928]);
        // Not known (an old way in, a meeting on its own clock): as before.
        assert_eq!(said_over(None, 20_000, 1_000, 2.0), [17_000, 19_000]);
    }

    #[test]
    fn a_late_sentence_of_another_meeting_leaves_the_draft_be() {
        use super::ends_draft;
        assert!(ends_draft(Some(3), 3, true), "its own sentence ends it");
        assert!(ends_draft(Some(3), 4, true));
        assert!(!ends_draft(Some(3), 2, true), "an earlier stretch's");
        assert!(!ends_draft(Some(3), 5, false), "the meeting left, its last sentence coming late");
        assert!(!ends_draft(None, 5, true));
    }

    /// Undoing or redoing a stroke, or a rub, changes only the hand's ink: the view is kept for it. A change to what
    /// is written is not one, and the board follows as ever.
    #[test]
    fn a_stroke_undone_is_only_the_hands_ink() {
        use super::{board_difference as diff, Difference::*};
        use alcyo_board::graph::{parse_ops, Annotation, Graph};
        let mut before = Graph::default();
        before.apply(&parse_ops("T 「发布」\nL 「发布」 「登录页」"));
        let mut drawn = before.clone();
        drawn.annotate(Annotation { tool: "pen-black".into(), points: vec![[10.0, 10.0], [40.0, 30.0]], ..Default::default() });
        assert_eq!(diff(&drawn, &before), HandInk, "the stroke undone");
        assert_eq!(diff(&before, &drawn), HandInk, "and done again");
        assert_eq!(diff(&before, &before.clone()), Nothing);
        let mut written = drawn.clone();
        written.apply(&parse_ops("L 「发布」 「注册页」"));
        assert_eq!(diff(&drawn, &written), More, "a line added is not the hand's");
        let mut renamed = before.clone();
        renamed.apply(&parse_ops("R n2 「登录」"));
        assert_eq!(diff(&before, &renamed), More);
        // Something else kept beside the board, unknown here: by its name and value, in whatever order it was kept.
        let mut kept = drawn.clone();
        kept.extra.insert("theme".into(), serde_json::json!({ "a": 1, "b": 2 }));
        kept.extra.insert("pageSrc".into(), serde_json::json!("p1"));
        let mut reordered = before.clone();
        reordered.extra.insert("pageSrc".into(), serde_json::json!("p1"));
        reordered.extra.insert("theme".into(), serde_json::json!({ "b": 2, "a": 1 }));
        assert_eq!(diff(&kept, &reordered), HandInk, "the same keys, kept in another order");
        reordered.extra.insert("theme".into(), serde_json::json!({ "a": 1, "b": 3 }));
        assert_eq!(diff(&kept, &reordered), More, "a value changed");
        reordered.extra.remove("theme");
        assert_eq!(diff(&kept, &reordered), More, "a key gone");
    }

    use super::{bar_speakers, dock_plan, encloses, erased, owner_of, page_ranges, zoomed, Mic, View, MAX_ZOOM};

    /// The eraser at 250 % (2026-12-18, the iPad): what it rubs out comes off the sharp rendering there, which keeps
    /// its sharpness, instead of the board going blurred. Each layer is then pixel for pixel one made without the
    /// stroke: the highlight still under the ink, the strokes over each other in their order, nothing left of it.
    #[test]
    fn rubbing_out_keeps_the_sharp_rendering_with_nothing_of_it_left() {
        use super::{area_of, Stroke, Tier};
        use alcyo_board::compose::Style;
        use std::sync::Arc;
        let stroke = |x: f32, y: f32, s: f32, rgb: u32, alpha: f32, under: bool| {
            let shape = vec![[x, y], [x + s, y], [x + s, y + s], [x, y + s]];
            Arc::new(Stroke { key: format!("{x},{y}"), area: area_of(&shape), shape, style: Style { rgb, alpha, under } })
        };
        let highlight = stroke(0.0, 30.0, 200.0, 0xff_e0_66, 0.5, true);
        let (rubbed, over, beside) = (stroke(20.0, 20.0, 80.0, 0x1e_1e_1e, 1.0, false), stroke(60.0, 60.0, 80.0, 0x19_71_c2, 0.6, false), stroke(130.0, 20.0, 30.0, 0xe0_31_31, 1.0, false));
        let all = [highlight.clone(), rubbed.clone(), over.clone(), beside.clone()];
        let mut sharp = Tier::new(2.5);
        for s in &all {
            sharp.fill(s);
        }
        let left = [highlight, over, beside];
        sharp.repaint(&[rubbed.area], &left);
        let mut fresh = Tier::new(2.5);
        for s in &left {
            fresh.fill(s);
        }
        assert_eq!(sharp.level, 2.5, "still sharp");
        assert!(sharp.layer.pixels() == fresh.layer.pixels() && sharp.under.pixels() == fresh.under.pixels());
        assert_eq!((sharp.layer.tile_count(), sharp.under.tile_count()), (fresh.layer.tile_count(), fresh.under.tile_count()));
    }

    /// A highlight that comes out from under the ink, where the ink layer had nothing, is painted on it there and
    /// gone from under: each layer as one made with it so.
    #[test]
    fn a_stroke_moving_from_under_the_ink_is_painted_on_its_new_layer() {
        use super::{area_of, Stroke, Tier};
        use alcyo_board::compose::Style;
        use std::sync::Arc;
        let shape = vec![[300.0, 300.0], [400.0, 300.0], [400.0, 330.0], [300.0, 330.0]];
        let under = Arc::new(Stroke { key: "h".into(), area: area_of(&shape), shape: shape.clone(), style: Style { rgb: 0xff_e0_66, alpha: 0.5, under: true } });
        let over = Arc::new(Stroke { key: "h".into(), area: area_of(&shape), shape, style: Style { rgb: 0xff_e0_66, alpha: 0.5, under: false } });
        let mut sharp = Tier::new(2.5);
        sharp.fill(&under);
        assert_eq!(sharp.layer.tile_count(), 0);
        sharp.repaint(&[under.area], &[over.clone()]);
        let mut fresh = Tier::new(2.5);
        fresh.fill(&over);
        assert!(sharp.layer.pixels() == fresh.layer.pixels() && sharp.layer.tile_count() > 0);
        assert_eq!(sharp.under.tile_count(), 0, "nothing left under");
    }

    /// A long meeting heard from a file stopped following at L73 while the file went on to L196, nobody touching it
    /// (2026-12-18): lines typed in and coming fast made the gap to the end grow, which was taken for the reader
    /// scrolling back. Only the reader's own scrolling decides now.
    /// The way back to the newest line is offered only when the transcript stopped following and something came at
    /// its end; not while a line is edited or a replay plays, which move the list themselves.
    #[test]
    fn the_way_back_to_the_latest_line_is_offered_only_when_needed() {
        use super::transcript_offers_latest as offers;
        assert!(offers(false, true, false, false));
        assert!(!offers(true, true, false, false), "following");
        assert!(!offers(false, false, false, false), "nothing new at the end");
        assert!(!offers(false, true, true, false), "a line being edited");
        assert!(!offers(false, true, false, true), "a replay");
        assert_ne!(crate::i18n::t("back-to-latest"), "back-to-latest");
    }

    #[test]
    fn only_the_reader_scrolling_stops_the_transcript_following() {
        use super::transcript_follows;
        use gpui_kit::px;
        // Lines arriving fast, typed in, the list not yet laid out or far behind: it keeps following.
        let mut follow = true;
        for gap in [None, Some(px(300.)), Some(px(2000.)), Some(px(0.))] {
            let (now, decided) = transcript_follows(follow, 120, false, gap);
            assert!(now && !decided, "{gap:?}");
            follow = now;
        }
        // The reader scrolls up: it stops, and stays put however much comes after.
        let (follow, decided) = transcript_follows(follow, 120, true, Some(px(800.)));
        assert!(!follow && decided);
        for gap in [Some(px(900.)), None, Some(px(10.))] {
            assert_eq!(transcript_follows(follow, 140, false, gap), (false, false), "{gap:?}");
        }
        // Their scroll counts once the list is laid out (a hidden panel has no gap yet).
        assert_eq!(transcript_follows(false, 140, true, None), (false, false));
        // Scrolled back to the end themselves: it follows again.
        assert_eq!(transcript_follows(false, 140, true, Some(px(12.))), (true, true));
        // A new or reopened meeting, with a line or none: it follows.
        assert_eq!(transcript_follows(false, 1, false, None), (true, false));
    }

    /// Following to the end stops whatever the gap does: one that never closes, one that grows, one not laid out.
    #[test]
    fn following_to_the_end_never_wants_frames_for_ever() {
        use super::{follow_step, FollowStep, FOLLOW_FRAMES};
        use gpui_kit::px;
        let frames = |gaps: &mut dyn Iterator<Item = Option<gpui_kit::Pixels>>, reduce: bool| {
            let mut last = None;
            let mut wanted = 0;
            for gap in gaps.take(10_000) {
                let (step, next) = follow_step(gap, last, reduce);
                last = next;
                wanted += usize::from(matches!(step, FollowStep::Ease(_) | FollowStep::Snap { frame: true }));
            }
            wanted
        };
        // A gap that stays (bounds measured before the line grew): one ease, one jump, then nothing.
        assert_eq!(frames(&mut std::iter::repeat(Some(px(40.))), false), 2);
        // One that grows, one that bounces: bounded too.
        assert!(frames(&mut (0..).map(|i| Some(px(40. + i as f32))), false) <= 2);
        assert!(frames(&mut (0..).map(|i| Some(px(if i % 2 == 0 { 40. } else { 60. }))), false) <= usize::from(FOLLOW_FRAMES) + 1);
        // Not laid out, or not shown: queued for the next layout, no frame wanted.
        assert_eq!(frames(&mut std::iter::repeat(None), false), 0);
        // Reduced motion: one jump.
        assert_eq!(frames(&mut std::iter::repeat(Some(px(40.))), true), 1);
        // A gap that closes as it should eases all the way, then is still.
        let mut gap = 400.0_f32;
        let mut last = None;
        let mut steps = 0;
        loop {
            let (step, next) = follow_step(Some(px(gap)), last, false);
            last = next;
            match step {
                FollowStep::Ease(by) => gap -= f32::from(by),
                FollowStep::Still => break,
                FollowStep::Snap { .. } => gap = 0.,
            }
            steps += 1;
            assert!(steps <= usize::from(FOLLOW_FRAMES) + 1);
        }
    }

    /// A long meeting's board read live (2026-12-18: 38 nodes at 300 s fit at 48% on 1360×860, 29% at 11 minutes):
    /// the view goes to what was just written, at a reading scale, rather than shrinking the whole board out of reading.
    /// A reply that leaves the board as it was is not laid out again: a "-", or a mark said twice (#436: the second
    /// is no change, and no step), as the meeting heard live on 2026-12-18 had it. Anything that changes the board,
    /// the room it is laid out in, or the reading, or a defect left for a tidy, lays it out as before.
    #[test]
    fn the_same_board_again_is_not_laid_out_again() {
        use super::{board_unchanged, LaidFor};
        use alcyo_board::graph::{parse_ops, Graph};
        let mut shown = Graph::default();
        shown.apply(&parse_ops("T 「发布」\nL n1 「灰度」\nM n2 星标"));
        let mut again = shown.clone();
        again.apply(&parse_ops("M n2 星标"));
        assert_eq!(again, shown, "a mark said twice is one mark");
        assert!(alcyo_board::steps::diff(&shown, &again).is_none(), "and no step");
        let now = LaidFor { size: (1200.0, 800.0), insets: [0.0, 48.0, 0.0, 72.0], reading: false, by_hand: false };
        assert!(board_unchanged(Some(&shown), Some(now), now, false, &again));
        let mut changed = shown.clone();
        changed.apply(&parse_ops("M n2 圈出"));
        assert!(!board_unchanged(Some(&shown), Some(now), now, false, &changed), "another mark");
        assert!(!board_unchanged(None, Some(now), now, false, &again), "nothing shown yet");
        assert!(!board_unchanged(Some(&shown), None, now, false, &again), "never laid out");
        for moved in [LaidFor { size: (900.0, 800.0), ..now }, LaidFor { insets: [0.0, 48.0, 320.0, 72.0], ..now }, LaidFor { reading: true, ..now }, LaidFor { by_hand: true, ..now }] {
            assert!(!board_unchanged(Some(&shown), Some(now), moved, false, &again), "{moved:?}");
        }
        assert!(!board_unchanged(Some(&shown), Some(now), now, true, &again), "a defect waits for a tidy");
    }

    #[test]
    fn a_long_board_is_read_where_it_was_just_written() {
        use super::{auto_view, changed_area, reading_view, shows, Changed, Rect, READABLE_ZOOM, READING_ZOOM};
        use alcyo_board::graph::{parse_ops, Graph};
        let mut before = Graph::default();
        before.apply(&parse_ops("T 「Hygiene」\nL 「Hygiene」 「Corners missed」\nT 「Security」"));
        let mut after = before.clone();
        after.apply(&parse_ops("L 「Security」 「Badges not checked」\nR 「Corners missed」 「Some corners missed」"));
        let id = |label: &str| after.nodes.iter().find(|n| n.label == label).unwrap().id.clone();
        let rect = |label: &str, y: f64| Rect { id: id(label), x: 0.0, y, w: 200.0, h: 24.0 };
        let targets = [rect("Hygiene", 0.0), rect("Some corners missed", 40.0), rect("Security", 2000.0), rect("Badges not checked", 2040.0)];
        let both = changed_area(Some(&before), &after, &targets).unwrap();
        assert_eq!(both, Changed { added: Some([0.0, 2040.0, 200.0, 2064.0]), reworded: Some([0.0, 40.0, 200.0, 64.0]) });
        assert_eq!(changed_area(Some(&after), &after, &targets), None, "nothing new");
        assert_eq!(changed_area(None, &after, &targets), None, "a board just opened is shown whole");

        let free = [0.0, 0.0, 780.0, 760.0];
        let whole = View { k: 0.29, x: -300.0, y: -100.0 };
        // An old node reworded far up and a new one at the end: the new one is shown, not only the old.
        let v = auto_view(whole, false, 0.29, Some(&both), free).unwrap();
        assert_eq!(v.k, READING_ZOOM);
        assert!(shows(v, free, both.added.unwrap()), "{v:?}");
        // Only a middle node reworded, the board's bounds not grown (all of it was in view): still read, not left at 29%.
        let middle = Changed { added: None, reworded: Some([0.0, 1000.0, 200.0, 1024.0]) };
        let v = auto_view(whole, true, 0.29, Some(&middle), free).unwrap();
        assert!(v.k >= READABLE_ZOOM && shows(v, free, middle.reworded.unwrap()), "{v:?}");
        // Shown already, readably: the view stays.
        assert_eq!(auto_view(v, true, 0.29, Some(&middle), free), Some(v));
        // Nothing written: a readable view stays, the whole board stays whole, and one out of view is fitted.
        assert_eq!(auto_view(v, false, 0.29, None, free), Some(v));
        assert_eq!(auto_view(whole, true, 0.29, None, free), Some(whole));
        assert_eq!(auto_view(whole, false, 0.29, None, free), None);
        // A board readable whole is fitted as before.
        assert_eq!(auto_view(whole, false, 0.8, Some(&both), free), None);

        // Centred when it fits; when taller than the room, from its start, or its end for what was added.
        let tall = [0.0, 0.0, 200.0, 3000.0];
        let start = reading_view(tall, free, READING_ZOOM, false);
        assert!(start.y < 0.0 && start.y > -50.0, "{start:?}");
        let end = reading_view(tall, free, READING_ZOOM, true);
        assert!((end.y + 760.0 / READING_ZOOM - 3000.0) > 0.0 && (end.y + 760.0 / READING_ZOOM - 3000.0) < 50.0, "{end:?}");
    }

    /// A long meeting opened from its file is read where it was last written: the newest nodes by number, wherever
    /// they were laid out; a board with nothing numbered has no such place.
    #[test]
    fn an_opened_board_is_read_where_it_was_last_written() {
        use super::{latest_view, newest_area, shows, Rect, READING_ZOOM};
        use alcyo_board::graph::{parse_ops, Graph};
        let mut g = Graph::default();
        g.apply(&parse_ops("T 「A」\nT 「B」\nL n1 「a1」\nL n2 「b1」\nL n1 「a2」"));
        // Laid out with the first topic's rows far down: the newest (n5, n4, n3) are where they are, not at the end.
        let rect = |id: &str, y: f64| Rect { id: id.into(), x: 0.0, y, w: 200.0, h: 24.0 };
        let targets = [rect("n1", 0.0), rect("n3", 3000.0), rect("n5", 3040.0), rect("n2", 400.0), rect("n4", 440.0)];
        let newest = newest_area(&g, &targets).unwrap();
        assert_eq!(newest.added, Some([0.0, 440.0, 200.0, 3064.0]));
        let free = [0.0, 0.0, 780.0, 760.0];
        let v = latest_view(true, 0.07, Some(&newest), free).unwrap();
        assert_eq!(v.k, READING_ZOOM);
        assert!(shows(v, free, [0.0, 3040.0, 200.0, 3064.0]), "the newest of all, from the end: {v:?}");
        assert_eq!(latest_view(true, 0.8, Some(&newest), free), None, "readable whole: shown whole");
        assert_eq!(newest_area(&Graph::default(), &[]), None);
    }

    /// Back to the latest from a zoomed-in view on a long board: what was last written, readably, at once, not the whole
    /// board at 12% until the next line (2026-12-18). The whole board on a short one, on Fit, in a replay or on the iPad.
    #[test]
    fn back_to_the_latest_reads_what_was_last_written() {
        use super::{latest_view, shows, Changed, READING_ZOOM};
        let free = [0.0, 0.0, 780.0, 760.0];
        let last = Changed { added: Some([0.0, 5000.0, 200.0, 5024.0]), reworded: None };
        let v = latest_view(true, 0.12, Some(&last), free).unwrap();
        assert_eq!(v.k, READING_ZOOM);
        assert!(shows(v, free, last.added.unwrap()));
        assert_eq!(latest_view(true, 0.8, Some(&last), free), None, "readable whole");
        assert_eq!(latest_view(false, 0.12, Some(&last), free), None, "following by itself, after Fit or on the iPad; a replay; an imported page");
        assert_eq!(latest_view(true, 0.12, None, free), None, "nothing written yet, or just tidied");
    }

    /// A board block found by search (2026-12-19: 216 nodes, a topic found for 直播带货 while the view stayed at the
    /// board's end) is shown by the item in it holding all that was searched for, an item's item too, before the topic;
    /// only then by one holding a word of it, never by a near miss; found by meaning alone, by the block. Gone from the
    /// board: nothing. A block not a topic is itself.
    #[test]
    fn a_found_board_block_is_shown_by_the_item_holding_what_was_searched_for() {
        use super::found_item;
        use alcyo_board::graph::{parse_ops, Graph};
        let mut g = Graph::default();
        g.apply(&parse_ops("T 「渠道」\nL n1 「线下门店」\nL n1 「电商」\nL n3 「直播带货 转化高」\nT 「直播带货复盘」\nL n5 「直播 时长」\nN 「直播带货 结论」"));
        let ids: Vec<&str> = g.nodes.iter().map(|n| n.id.as_str()).collect();
        assert_eq!(ids, ["n1", "n2", "n3", "n4", "n5", "n6", "n7"], "{:?}", g.nodes.iter().map(|n| (&n.id, &n.label, &n.parent)).collect::<Vec<_>>());
        let found = |node: &str, query: &str| found_item(&g, node, query);
        assert_eq!(found("n1", "直播带货").as_deref(), Some("n4"), "an item's item holding all of it");
        assert_eq!(found("n5", "直播带货").as_deref(), Some("n5"), "the topic holding all of it, no item does");
        assert_eq!(found("n5", " 直播 ").as_deref(), Some("n6"), "an item before the topic");
        assert_eq!(found("n1", "门店 渠道").as_deref(), Some("n2"), "a word of it, an item first");
        assert_eq!(found("n1", "直播卖货").as_deref(), Some("n1"), "a near miss is not taken: the block");
        assert_eq!(found("n1", "怎么卖得更多").as_deref(), Some("n1"), "by meaning alone: the block");
        assert_eq!(found("n1", "").as_deref(), Some("n1"));
        assert_eq!(found("n7", "转化高").as_deref(), Some("n7"), "not a topic: itself, its neighbours not looked in");
        assert_eq!(found("n9", "直播带货"), None, "no longer on the board");
        assert_eq!(found("n1", "直播带货转化高").as_deref(), Some("n4"), "all of it with no space, before a word of it");
        assert_eq!(found("n5", "直播 带货").as_deref(), Some("n5"), "all of it with no space: the topic, not the item with 直播");
    }

    /// A found passage's card shows what was found: from its start when that is within it, else a little before it
    /// on, cut with "…" (200 rows: 第048项 showed only the first 14); found by meaning alone, from its start as before.
    #[test]
    fn a_found_card_shows_the_words_found_with_a_little_around_them() {
        use super::found_excerpt;
        let rows: String = (1..=200).map(|i| format!("第 {i:03} 项")).collect::<Vec<_>>().join("  ");
        let start: String = rows.chars().take(60).collect();
        for query in ["第048项", "第 048 项", " 第 048 项 "] {
            let shown = found_excerpt(&rows, query, 60);
            assert!(shown.starts_with('…') && shown.ends_with('…'), "{shown}");
            assert!(shown.contains("第 048 项"), "{query}: {shown}");
            assert_eq!(shown.chars().count(), 61, "{shown}");
        }
        assert_eq!(found_excerpt(&rows, "第002项", 60), start, "within the start: as before");
        assert_eq!(found_excerpt(&rows, "清单里排第几", 60), start, "by meaning alone: as before");
        assert_eq!(found_excerpt(&rows, "", 60), start);
        let end = found_excerpt(&rows, "第200项", 60);
        assert!(end.starts_with('…') && !end.ends_with('…') && end.ends_with("第 200 项"), "{end}");
        assert!(found_excerpt(&rows, "048 不在", 60).contains("048"), "a word of it, when not all of it");
        assert_eq!(found_excerpt("短", "短", 60), "短");
        // Just past where the start is cut, and a long one: all of it shown, if it fits, else from its start.
        let near = format!("{}第 048 项的结论", "前".repeat(58));
        let shown = found_excerpt(&near, "第048项", 60);
        assert!(shown.contains("第 048 项"), "{shown}");
        let long = format!("{}{}", "前".repeat(100), "长".repeat(55));
        let shown = found_excerpt(&long, &"长".repeat(55), 60);
        assert!(shown.contains(&"长".repeat(55)), "{shown}");
        let longer = format!("{}{}", "前".repeat(100), "长".repeat(80));
        assert_eq!(found_excerpt(&longer, &"长".repeat(80), 60), format!("…{}…", "长".repeat(59)));
    }

    /// All that was searched for, as typed, else with no space in either, where it is: a long board of 200 rows
    /// written 第 001 项 to 第 200 项 is found row by row either way, never by a row holding a part of it.
    #[test]
    fn what_was_searched_for_is_found_as_typed_or_without_its_spaces() {
        use super::{found_at, found_item};
        use alcyo_board::graph::{parse_ops, Graph};
        assert_eq!(found_at("第 048 项", "第048项"), Some(0..11));
        assert_eq!(found_at("说 第 048 项。", " 第 048 项 "), Some(4..15));
        assert_eq!(found_at("Plan API 预案", "api预案"), Some(5..15));
        assert_eq!(found_at("第 048 项", "第049项"), None);
        assert_eq!(found_at("第 048 项", "  "), None);
        let mut g = Graph::default();
        let rows: String = (1..=200).map(|i| format!("L n1 「第 {i:03} 项」\n")).collect();
        g.apply(&parse_ops(&format!("T 「长清单」\n{rows}")));
        let id = |label: &str| g.nodes.iter().find(|n| n.label == label).map(|n| n.id.clone());
        for i in 1..=200 {
            let label = format!("第 {i:03} 项");
            assert!(id(&label).is_some(), "{label} on the board");
            assert_eq!(found_item(&g, "n1", &label), id(&label), "{label} as written");
            assert_eq!(found_item(&g, "n1", &format!("第{i:03}项")), id(&label), "{label} with no space");
        }
    }

    /// What search found is shown readably wherever it is, from a long board's end too, in a narrow window as in a
    /// wide one, without zooming in past reading on a small item; a view already showing it readably stays, as on a
    /// short board shown whole. A view moved by hand since it was asked for is left as it is; an item not laid out
    /// falls back on its block, and with neither, nothing is shown.
    #[test]
    fn what_search_found_on_the_board_is_shown_readably_unless_moved_by_hand() {
        use super::{found_area, found_view, shows, Rect, View, READABLE_ZOOM, READING_ZOOM};
        use std::time::{Duration, Instant};
        let rect = |id: &str, y: f64| Rect { id: id.into(), x: 40.0, y, w: 220.0, h: 24.0 };
        let targets = [rect("n1", 120.0), rect("n4", 180.0), rect("n188", 9000.0)];
        let ids = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let asked = Instant::now();
        let later = asked + Duration::from_millis(5);
        let (id, area) = found_area(&ids(&["n4", "n1"]), &targets, asked, asked).unwrap();
        assert_eq!((id.as_str(), area), ("n4", [40.0, 180.0, 260.0, 204.0]));
        assert_eq!(found_area(&ids(&["n9", "n1"]), &targets, asked, asked).map(|f| f.0).as_deref(), Some("n1"), "its block");
        assert_eq!(found_area(&ids(&["n9"]), &targets, asked, asked), None, "neither laid out");
        assert_eq!(found_area(&ids(&["n4"]), &[], asked, asked), None, "nothing laid out");
        assert_eq!(found_area(&ids(&["n4", "n1"]), &targets, asked, later), None, "moved by hand since");
        // From the board's end on a long board, at 12%, wide and narrow.
        for free in [[0.0, 48.0, 1200.0, 680.0], [0.0, 48.0, 360.0, 560.0]] {
            let end = View { k: 0.12, x: 0.0, y: 8800.0 };
            let v = found_view(end, area, free).unwrap();
            assert_eq!(v.k, READING_ZOOM, "{free:?}");
            assert!(shows(v, free, area), "{free:?} {v:?}");
            // Readable already but elsewhere: there at the same scale.
            let elsewhere = View { k: 0.8, x: 0.0, y: 8800.0 };
            let v = found_view(elsewhere, area, free).unwrap();
            assert_eq!(v.k, 0.8);
            assert!(shows(v, free, area));
            // Zoomed in far elsewhere: back to reading, no further.
            let v = found_view(View { k: 3.0, x: 0.0, y: 8800.0 }, area, free).unwrap();
            assert_eq!(v.k, READING_ZOOM);
        }
        let free = [0.0, 48.0, 1200.0, 680.0];
        let here = View { k: 1.0, x: 0.0, y: 0.0 };
        assert!(here.k >= READABLE_ZOOM && shows(here, free, area));
        assert_eq!(found_view(here, area, free), None, "already showing it readably, as a short board whole");
        let whole_small = View { k: 0.3, x: 0.0, y: 0.0 };
        assert_eq!(found_view(whole_small, area, free).map(|v| v.k), Some(READING_ZOOM), "shown but too small to read");
        // Whatever can fit readably, with its margin, in [READABLE_ZOOM, READING_ZOOM], is shown whole there, from the
        // board's end or zoomed in far elsewhere, in narrow and wide windows; only what cannot is read from its start.
        let mut tried = 0;
        for fw in (200..=1400).step_by(40) {
            for fh in (160..=900).step_by(40) {
                let free = [12.0, 48.0, fw as f32, fh as f32];
                for aw in (40..=1600).step_by(60) {
                    for ah in [24.0, 80.0, 300.0, 700.0] {
                        let area = [100.0, 6000.0, 100.0 + aw as f32, 6000.0 + ah];
                        let fits_readably = (aw as f32) * READABLE_ZOOM + 48.0 <= fw as f32 && ah * READABLE_ZOOM + 48.0 <= fh as f32;
                        for cur in [View { k: 0.12, x: 0.0, y: 0.0 }, View { k: 3.0, x: 0.0, y: 0.0 }, View { k: 0.8, x: 0.0, y: 0.0 }] {
                            let v = found_view(cur, area, free).unwrap();
                            assert!((READABLE_ZOOM..=READING_ZOOM).contains(&v.k), "{free:?} {area:?} {v:?}");
                            if fits_readably {
                                tried += 1;
                                assert!(shows(v, free, area), "cut off though it fits readably: {free:?} {area:?} {cur:?} {v:?}");
                            }
                        }
                    }
                }
            }
        }
        assert!(tried > 10_000, "{tried}");
    }

    /// A long board shown whole (0.37: 683 lines at 19% after Fit; the iPad's whole board) offers the way back, which
    /// reads what was last written there, by hand, on the desktop and the iPad alike; or, after a reply that changed
    /// nothing or a tidy, the newest nodes. A board readable whole, one with only hand ink or notes (nowhere to read),
    /// a replay or an imported page offers nothing while shown whole, the nodes not even looked for; a view moved off
    /// the ink always does.
    #[test]
    fn a_long_board_shown_whole_offers_the_way_back_to_reading() {
        use super::{latest_view, newest_area, offers_back, shows, Rect, READING_ZOOM};
        use alcyo_board::graph::{parse_ops, Graph};
        let never = || -> bool { unreachable!("not looked for") };
        assert!(offers_back(false, true, 0.19, true, || true), "long, whole, by hand");
        assert!(!offers_back(false, true, 0.8, true, never), "readable whole: no jump for nothing");
        assert!(!offers_back(false, false, 0.19, true, never), "already read where it was written");
        assert!(!offers_back(false, true, 0.19, false, never), "a replay or an imported page stays whole");
        assert!(!offers_back(false, true, 0.19, true, || false), "only hand ink or notes: nothing to read there");
        assert!(offers_back(true, false, 0.8, false, never), "moved off the ink, as before");
        // A long page of only hand ink or notes: no node, so nowhere to go, and the way back is not offered for it.
        assert_eq!(newest_area(&Graph::default(), &[]), None);
        assert_eq!(latest_view(true, 0.19, None, [0.0, 0.0, 780.0, 760.0]), None);
        let mut g = Graph::default();
        g.apply(&parse_ops("T 「A」\nL n1 「a1」\nL n1 「a2」"));
        let rect = |id: &str, y: f64| Rect { id: id.into(), x: 0.0, y, w: 200.0, h: 24.0 };
        let targets = [rect("n1", 0.0), rect("n2", 4000.0), rect("n3", 4040.0)];
        // No `changed` (a reply that changed nothing, a tidy): the newest nodes are read.
        let free = [0.0, 0.0, 780.0, 760.0];
        let v = latest_view(true, 0.19, newest_area(&g, &targets).as_ref(), free).unwrap();
        assert_eq!(v.k, READING_ZOOM);
        assert!(shows(v, free, [0.0, 4040.0, 200.0, 4064.0]), "{v:?}");
    }

    /// The tester's 12-minute meeting (79 nodes): opened whole, then a middle node reworded and, separately, the first
    /// reworded with one added at the end, on a 1360×860 window's board. A copy of the snapshot, named by
    ///   ALCYO_LONG_MEETING=<meetings/v2/….json> cargo test -p alcyo-ui -- --ignored a_real_long_board
    #[test]
    #[ignore = "needs a long meeting's file"]
    fn a_real_long_board_is_read_where_it_was_just_written() {
        use super::{auto_view, changed_area, shows, READABLE_ZOOM};
        use alcyo_board::board_layout::StableLayout;
        use alcyo_board::graph::{parse_ops, Graph};
        use alcyo_board::sugiyama::first_diagram;
        let file: serde_json::Value = serde_json::from_slice(&std::fs::read(std::env::var("ALCYO_LONG_MEETING").unwrap()).unwrap()).unwrap();
        let graph: Graph = serde_json::from_value(file["graph"].clone()).unwrap();
        let mut board = StableLayout::default();
        board.restore(&file["layout"]);
        let layout = board.layout(&graph, &mut first_diagram);
        let b = &layout.bounds;
        // The board's part of a 1360×860 window: the sidebar and the side panel out, the toolbar below.
        let free = [0.0, 0.0, 785.0, 760.0];
        let fit_k = (free[2] / ((b.x1 - b.x0) as f32 + 120.0)).min(free[3] / ((b.y1 - b.y0) as f32 + 120.0)).min(1.0);
        assert!(fit_k < READABLE_ZOOM, "fits whole at {fit_k}");
        let whole = View { k: fit_k, x: b.x0 as f32 - 60.0, y: b.y0 as f32 - 60.0 };
        let labelled: Vec<&alcyo_board::graph::Node> = graph.nodes.iter().filter(|n| !n.label.is_empty()).collect();
        let (first, middle) = (labelled[1], labelled[labelled.len() / 2]);

        let mut reworded = graph.clone();
        reworded.apply(&parse_ops(&format!("R {} 「{}（更正）」", middle.id, middle.label)));
        let targets = board.layout(&reworded, &mut first_diagram).targets();
        let changed = changed_area(Some(&graph), &reworded, &targets).unwrap();
        let v = auto_view(whole, true, fit_k, Some(&changed), free).unwrap();
        assert!(v.k >= READABLE_ZOOM && shows(v, free, changed.reworded.unwrap()), "{v:?} {changed:?}");

        let mut both = graph.clone();
        let topic = graph.nodes.iter().rev().find(|n| n.parent.is_none() && !n.label.is_empty()).unwrap();
        both.apply(&parse_ops(&format!("R {} 「{}（更正）」\nL {} 「末尾新增一条」", first.id, first.label, topic.id)));
        let targets = board.layout(&both, &mut first_diagram).targets();
        let changed = changed_area(Some(&graph), &both, &targets).unwrap();
        let v = auto_view(whole, false, fit_k, Some(&changed), free).unwrap();
        eprintln!("fit {fit_k:.2}; reading at {:.2}; changed {changed:?}", v.k);
        assert!(v.k >= READABLE_ZOOM && shows(v, free, changed.added.unwrap()), "{v:?} {changed:?}");
    }

    #[test]
    fn desktop_map_avoids_writing_in_the_zoomed_view() {
        use super::{desktop_map_position, Rect, MAP_START};

        let view = View { x: 100.0, y: 50.0, k: 2.0 };
        let targets = [Rect { x: 370.0, y: 60.0, w: 60.0, h: 25.0, ..Rect::default() }];
        assert_eq!(desktop_map_position([720.0, 700.0], view, &[], None), Some(MAP_START));
        assert_eq!(desktop_map_position([720.0, 700.0], view, &targets, None), Some((false, false, 12.0, 12.0)));
        assert_eq!(desktop_map_position([720.0, 700.0], view, &targets, Some(MAP_START)), Some(MAP_START));
        let covers_canvas = [Rect { x: 100.0, y: 50.0, w: 360.0, h: 350.0, ..Rect::default() }];
        assert_eq!(desktop_map_position([720.0, 700.0], view, &covers_canvas, None), None);
    }

    #[test]
    fn each_bar_takes_the_colour_of_who_spoke_over_it() {
        // Eight bars over 20 s, 2.5 s each, their middles at 1.25 s, 3.75 s, 6.25 s… (not at 0.5 s, 1.5 s…).
        let voices = [(3.0, 7.0, 0), (6.0, 9.0, 1), (12.0, 14.0, 2)];
        let who = bar_speakers(&voices, 8, 20.0);
        // Each bar by its middle; where two lines overlap, the one said first; nobody in the pauses.
        assert_eq!(who, [None, Some(0), Some(0), Some(1), None, Some(2), None, None]);
        assert_eq!(bar_speakers(&[], 3, 10.0), [None, None, None], "a meeting without speakers stays grey");
        assert_eq!(bar_speakers(&voices, 0, 10.0), [], "no room, no bars");
    }

    #[test]
    fn the_sweep_finds_the_same_speakers_as_looking_at_every_line() {
        // What the track did before: every line for every bar, the first said over its middle.
        let each = |voices: &[(f64, f64, usize)], count: usize, seconds: f64| -> Vec<Option<usize>> {
            (0..count)
                .map(|i| {
                    let at = (i as f64 + 0.5) / count as f64 * seconds;
                    voices.iter().find(|(from, to, _)| at >= *from && at <= *to).map(|v| v.2)
                })
                .collect()
        };
        // Lines in the order they were said, some overlapping, some long, some with pauses between.
        let mut seed = 7u64;
        let mut next = move || {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 33) as f64 / f64::from(1u32 << 31)
        };
        let mut voices = vec![];
        let mut t = 0.0;
        for _ in 0..400 {
            t += next() * 6.0;
            let long = if next() < 0.1 { 40.0 } else { 8.0 };
            voices.push((t, t + next() * long, (next() * 6.0) as usize));
        }
        for count in [1, 7, 100, 333, 1200] {
            assert_eq!(bar_speakers(&voices, count, t + 10.0), each(&voices, count, t + 10.0), "{count} bars");
        }
    }

    #[test]
    fn zooming_keeps_the_point_under_the_pointer() {
        let v = View { x: -300.0, y: 120.0, k: 0.8 };
        let at = [640.0, 410.0];
        let under = |v: View| [v.x + at[0] / v.k, v.y + at[1] / v.k];
        for factor in [1.25, 0.6, 3.0] {
            let z = zoomed(v, at, factor);
            let (a, b) = (under(v), under(z));
            assert!((a[0] - b[0]).abs() < 1e-3 && (a[1] - b[1]).abs() < 1e-3, "{factor}: {a:?} moved to {b:?}");
        }
        assert_eq!(zoomed(v, at, 100.0).k, MAX_ZOOM, "held at its limit");
    }

    #[test]
    fn the_dock_gives_way_in_turn_as_the_board_narrows() {
        let wide = dock_plan(1200.0, 3, true);
        assert!(wide.named && wide.zoom && wide.edit && !wide.page_compact && wide.centered && wide.mic == Mic::Full, "{wide:?}");
        let middling = dock_plan(810.0, 3, true);
        assert!(!middling.named && middling.zoom && middling.mic == Mic::Full, "{middling:?}");
        let narrow = dock_plan(380.0, 1, true);
        assert!(!narrow.zoom && narrow.mic == Mic::Named && narrow.pages, "{narrow:?}");
        let tiny = dock_plan(150.0, 1, true);
        assert!(tiny.mic == Mic::Dot && !tiny.edit, "{tiny:?}");
        // Each narrower board shows no more than a wider one.
        let mut before = dock_plan(2000.0, 3, true);
        for w in (100..2000).rev().step_by(10) {
            let now = dock_plan(w as f32, 3, true);
            assert!(!(now.named && !before.named) && !(now.zoom && !before.zoom) && !(now.edit && !before.edit), "{w}: {now:?} after {before:?}");
            before = now;
        }
        assert!(dock_plan(300.0, 3, false).zoom || dock_plan(300.0, 3, false).mic == Mic::Full, "without tools the sides have the room");
    }

    #[test]
    fn an_owner_in_brackets_stands_apart_and_nobody_is_left_off() {
        assert_eq!(owner_of("Finish load testing (owner: Noah)"), ("Finish load testing".into(), Some("Noah".into())));
        assert_eq!(owner_of("同账号合并后的计量单位（负责人：无）"), ("同账号合并后的计量单位".into(), None));
        assert_eq!(owner_of("A point (with an aside)"), ("A point (with an aside)".into(), None));
        assert_eq!(owner_of("No brackets"), ("No brackets".into(), None));
    }

    #[test]
    fn the_eraser_takes_what_it_touches_and_leaves_what_it_misses() {
        let mark = [[0.0, 100.0], [200.0, 100.0]];
        assert!(erased(&mark, &[[100.0, 50.0], [100.0, 150.0]], 18.0), "dragged across the middle");
        assert!(erased(&mark, &[[205.0, 108.0]], 18.0), "a dab at its end");
        assert!(!erased(&mark, &[[100.0, 130.0], [180.0, 130.0]], 18.0), "alongside, out of reach");
        assert!(!erased(&mark, &[], 18.0));
    }

    /// The eraser rubs as it moves, a piece of its line at a time: each piece starts where the last ended, so
    /// together they are the whole line, and a mark crossed between two reports is still taken.
    #[test]
    fn the_eraser_rubs_each_new_piece_of_its_line_as_it_goes() {
        use crate::app::rub_span;
        assert_eq!(rub_span(0, 1), None, "one point is not a pass yet");
        assert_eq!(rub_span(0, 2), Some(0..2));
        assert_eq!(rub_span(2, 5), Some(1..5), "from the last point rubbed with");
        assert_eq!(rub_span(5, 5), None, "nothing new");
        // A line reported in pieces covers every one of its segments.
        let line: Vec<[f32; 2]> = (0..9).map(|i| [i as f32 * 10.0, 0.0]).collect();
        let mut done = 0;
        let mut covered = vec![false; line.len() - 1];
        for len in [2, 3, 6, 9] {
            if let Some(span) = rub_span(done, len) {
                for i in span.start..span.end - 1 {
                    covered[i] = true;
                }
                done = len;
            }
        }
        assert!(covered.iter().all(|c| *c), "{covered:?}");
        // A stroke crossed only by the segment between two reports is taken by the second piece.
        let mark = [[35.0, -20.0], [35.0, 20.0]];
        assert!(!erased(&mark, &line[0..3], 4.0));
        assert!(erased(&mark, &line[rub_span(3, 6).unwrap()], 4.0));
    }

    #[test]
    fn pages_to_import_are_read_from_numbers_and_ranges() {
        assert_eq!(page_ranges(""), Some(vec![]));
        assert_eq!(page_ranges("1-5, 8"), Some(vec![(1, 5), (8, 8)]));
        assert_eq!(page_ranges("3，7～9、12"), Some(vec![(3, 3), (7, 9), (12, 12)]));
        assert_eq!(page_ranges("9-7"), Some(vec![(7, 9)]));
        assert_eq!(page_ranges("one to five"), None);
    }

    #[test]
    fn a_circle_holds_what_is_inside_it() {
        let square = [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]];
        assert!(encloses(&square, [5.0, 5.0]));
        assert!(!encloses(&square, [15.0, 5.0]));
        // A loose hand-drawn loop that is not closed still counts as closed.
        let loop_ = [[0.0, 0.0], [20.0, 2.0], [22.0, 20.0], [1.0, 18.0]];
        assert!(encloses(&loop_, [10.0, 10.0]));
    }

    #[test]
    fn a_line_failed_for_want_of_a_model_is_told_from_one_the_model_failed() {
        use super::{line_failure, LineFailure};
        // As the agent says it when nothing is chosen, and inside the context a batch adds.
        let none = "No board model is set up. Download one or add a remote model in Settings.";
        assert_eq!(line_failure(none), LineFailure::NoModel);
        assert_eq!(line_failure(&format!("drawing the board: {none}")), LineFailure::NoModel);
        assert_eq!(line_failure("model request failed: Connection refused (os error 111)"), LineFailure::Unavailable);
        assert_eq!(line_failure("llama-server exited during startup (exit status: 1)"), LineFailure::DidNotStart);
        assert_eq!(line_failure("timed out waiting for http://127.0.0.1:52811/health"), LineFailure::DidNotStart);
    }

    /// A board model's download that stopped says why in words a person can act on, as the voice packs do; what
    /// cannot be told is said plainly. The error itself is for the log only, with no user or password in it.
    #[test]
    fn a_stopped_download_says_why_plainly() {
        use super::{download_why, line_failure, without_credentials, LineFailure};
        use crate::i18n::t;
        let offline = "Qwen3 4B stopped at 0 of 2497281952 bytes; the next attempt continues from there: Alcyo: https://example.com/q.gguf: Dns Failed: resolve dns name 'example.com:443': failed to lookup address information";
        assert_eq!(download_why(offline), "model-download-offline");
        assert_eq!(download_why("all download sources failed"), "model-download-offline");
        assert_eq!(download_why("Not enough disk space for Qwen3 4B: it needs 2.6 GB and 0.4 GB is free."), "model-download-no-space");
        assert_eq!(download_why("writing /Users/x/models/q.gguf.part: No space left on device (os error 28)"), "model-download-no-space");
        assert_eq!(download_why("Qwen3 4B failed verification and was discarded. Please try again."), "model-download-check-failed");
        assert_eq!(download_why("something new"), "model-download-failed");
        for key in ["model-download-offline", "model-download-no-space", "model-download-check-failed", "model-download-failed"] {
            assert!(!t(key).contains("://") && !t(key).contains("os error"), "{key}");
        }
        assert_eq!(without_credentials("via http://user:secret@proxy.example:8080/ to https://a.example/x"), "via http://proxy.example:8080/ to https://a.example/x");
        assert_eq!(without_credentials("no address"), "no address");
        assert_eq!(line_failure("offline"), LineFailure::Other);
    }

    #[test]
    fn a_start_that_failed_stops_saying_the_model_is_loading() {
        use super::ModelStatus::{self, *};
        use alcyo_agent::Update;
        let failed = |message: &str| Update::Failed { meeting: 1, message: message.into(), lines: vec![], ids: vec![] };
        let walk = |from: ModelStatus, updates: &[Update]| updates.iter().fold(from, |status, u| status.after(u));
        // The first start fails, at launch (the session says why as Broken) or for a line (the line fails).
        assert_eq!(walk(Starting, &[Update::Loading, Update::StartFailed("exited".into()), Update::Broken("exited".into())]), Failed);
        // Retry: starting, not in use, until the agent says it came up, or did not again.
        assert_eq!(Failed.retried(), Starting);
        assert_eq!(walk(Failed.retried(), &[Update::Loading, Update::StartFailed("exited".into())]), Failed);
        assert_eq!(walk(Failed.retried(), &[Update::Loading, Update::Ready]), Quiet);
        assert_eq!(Quiet.retried(), Quiet);
        assert_eq!(walk(Quiet, &[Update::Loading, Update::StartFailed("exited".into()), failed("exited")]), Failed);
        assert_eq!(Failed.text(), Some(super::t("board-model-did-not-start")));
        // Tried again: loading, then up.
        assert_eq!(walk(Failed, &[Update::Loading]), Loading);
        assert_eq!(walk(Failed, &[Update::Loading, Update::Ready]), Quiet);
        // A line that fails once the model is up, or a model let go for memory, is not a failed start.
        assert_eq!(walk(Quiet, &[failed("offline")]), Quiet);
        assert_eq!(walk(Quiet, &[Update::Broken("low on memory".into())]), Quiet);
        // With no model at all, choosing one is the way on.
        assert_eq!(walk(Loading, &[failed("No board model is set up. Download one or add a remote model in Settings.")]), NoModel);
        assert_eq!(walk(Starting, &[Update::NoModel]), NoModel);
    }

    #[test]
    fn a_line_asked_for_by_hand_that_drew_nothing_says_so() {
        use super::{AskedByHand, DrewNothing};
        assert_eq!(DrewNothing::of("", true), Some(DrewNothing::NothingNew), "the model gave nothing, or only what was there");
        assert_eq!(DrewNothing::of("  \n", false), Some(DrewNothing::NothingNew));
        assert_eq!(DrewNothing::of("-", false), Some(DrewNothing::NothingNew), "a \"-\" answer drew nothing: not \"already there\"");
        assert_eq!(DrewNothing::of(" - \n", false), Some(DrewNothing::NothingNew));
        assert_eq!(DrewNothing::of("T 「Beta」", false), Some(DrewNothing::Unchanged), "answered, the board the same");
        assert_eq!(DrewNothing::NothingNew.text(), crate::i18n::t("line-board-unchanged-said"));
        assert_eq!(DrewNothing::Unchanged.text(), crate::i18n::t("line-board-unchanged"));
        assert_eq!(super::line_timing(&serde_json::json!({ "ms": 675 })), Some(crate::ta!("board-model-in-ms", ms = 675)));
        assert_eq!(DrewNothing::of("T 「Beta」", true), None, "drawn: nothing to say");
        let mut asked = AskedByHand::default();
        let some = |id: &str| Some(id.to_string());
        asked.ask("m1", "L1");
        asked.ask("m1", "L2");
        // Heard while listening, not asked for: no note however it went.
        asked.answered("m1", &[some("L9")], Some(DrewNothing::NothingNew));
        assert_eq!(asked.note("m1", "L9"), None);
        // A batch answered together: each line asked for by hand takes the answer.
        asked.answered("m1", &[some("L1"), None], Some(DrewNothing::NothingNew));
        assert_eq!(asked.note("m1", "L1"), Some(DrewNothing::NothingNew));
        assert_eq!(asked.note("m2", "L1"), None, "line ids are the meeting's own");
        // Asked once: a later answer for the same id is someone else's line.
        asked.answered("m1", &[some("L1")], Some(DrewNothing::Unchanged));
        assert_eq!(asked.note("m1", "L1"), Some(DrewNothing::NothingNew));
        // A failure is said on the line instead; asked again, the old note goes until the new answer.
        asked.failed("m1", &[some("L2")]);
        assert_eq!(asked.note("m1", "L2"), None);
        asked.ask("m1", "L1");
        assert_eq!(asked.note("m1", "L1"), None);
        asked.answered("m1", &[some("L1")], None);
        assert_eq!(asked.note("m1", "L1"), None, "drawn this time");
        for i in 0..100 {
            asked.ask("m1", &format!("L{i}"));
        }
        assert!(asked.waiting.len() <= AskedByHand::KEPT);
    }

    #[test]
    fn an_untitled_meeting_is_shown_in_the_interface_s_language_and_kept_as_it_was() {
        use super::{renamed_to, shown_title};
        use alcyo_meetings::UNTITLED;
        assert_eq!(shown_title(UNTITLED), super::t("quick-action-untitled"));
        assert_eq!(shown_title("  "), super::t("quick-action-untitled"));
        assert_eq!(shown_title("Pricing review"), "Pricing review");
        // Renaming starts from the name shown: left as it was, nothing is kept, so the meeting still names itself
        // from its board, in whichever language it is shown.
        assert_eq!(renamed_to(UNTITLED, "未命名会议", "未命名会议"), None);
        assert_eq!(renamed_to(UNTITLED, " Untitled meeting ", "未命名会议"), None);
        assert_eq!(renamed_to(UNTITLED, "", "未命名会议"), None);
        assert_eq!(renamed_to(UNTITLED, "周会", "未命名会议"), Some("周会".into()));
        // A meeting named so on purpose keeps the name.
        assert_eq!(renamed_to("Budget", "未命名会议", "未命名会议"), Some("未命名会议".into()));
        assert_eq!(renamed_to("Budget", "Budget ", "未命名会议"), None);
    }
}
