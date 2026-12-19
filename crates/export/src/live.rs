//! The whole meeting as a video with its sound, in real time: the board as it stood at each moment of the
//! meeting, as the app's replay shows it. The steps are taken in the replay's order (every board's steps on one
//! timeline, `alcyo_board::steps::timeline`), each where it falls in the sound (`sound_times`), and each board is
//! shown after as many of its own steps as the replay would have (`board_at`, `replay_to`), laid out from one step
//! to the next as on screen. What a step adds appears at once, in its place: nothing is written out stroke by
//! stroke. The view follows what is on the board, gliding as it grows, and jumps when the meeting turns to another
//! board.
//!
//! Both videos are made from the same plan: a WebM (AV1 and Opus) on every platform, and an MP4 (H.264 and AAC) where
//! the system encodes it: Apple's platforms (crates/export/src/apple.rs) and Windows (crates/export/src/media_foundation.rs).
//! The GIF shows the same meeting the same way, without sound and sped up (`gif`).

use crate::ink::{fill_stroke, page_pixmap, Picture, Sources};
use crate::replay_page;
use alcyo_board::board_layout::StableLayout;
use alcyo_board::compose::{compose, Style};
use alcyo_board::glyphs::{Glyphs, Pt};
use alcyo_board::graph::Graph;
use alcyo_board::pen::{outline, Rng};
use alcyo_board::sugiyama::first_diagram;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Arc;
use tiny_skia::{Color, FilterQuality, Pixmap, PixmapPaint, Transform};

/// The video's size: 720p, which keeps the writing legible on a phone and a projector.
pub(crate) const LIVE_SIZE: (u32, u32) = (1280, 720);
/// Frames a second while anything moves.
const FPS: f64 = 10.0;
/// However still the board is, a frame at least this often, so players show the time going by.
const LIVE_EVERY_MS: f64 = 2000.0;
/// The video never looks at less of the board than this wide, so a first word is not huge.
const LIVE_MIN_WIDTH: f64 = 900.0;
/// How far the view moves towards what it should show in each tenth of a second.
const LIVE_EASE: f64 = 0.15;
/// Room around what is on the board.
const PADDING: f64 = 48.0;
/// The board as finished stays this long after its last change when the sound ends sooner.
const HOLD: f64 = 300.0;

/// An area of a board: left, top, width, height.
pub(crate) type View = (f64, f64, f64, f64);

/// What a video is made of: at any moment, which board is in view, what on it has anything, whether the picture
/// changed, and the picture itself.
pub(crate) trait Scene: Sync {
    /// The board in view at `t` ms.
    fn board(&self, t: f64) -> usize;
    /// The area of the board in view that has anything on it at `t`, if anything has.
    fn filled(&self, t: f64) -> Option<View>;
    /// Whether the picture changes after `from` up to and including `to`.
    fn changes(&self, from: f64, to: f64) -> bool;
    /// The board at `t` with `view` filling the picture, as RGBA at `LIVE_SIZE`.
    fn picture(&self, t: f64, view: View) -> anyhow::Result<Vec<u8>>;
    /// When the last change happens, in ms.
    fn last_change(&self) -> f64;
}

/// The frames to store, each `(when, what it looks at)`, and how long the video runs, in ms.
pub(crate) struct Plan {
    pub(crate) frames: Vec<(f64, View)>,
    pub(crate) end: f64,
}

/// What the video looks at: `filled` with a margin, never so small that the writing is huge, in the picture's
/// proportions.
fn framing(filled: View, (width, height): (u32, u32)) -> View {
    let aspect = f64::from(width) / f64::from(height);
    let (x, y, w, h) = (filled.0 - PADDING, filled.1 - PADDING, filled.2 + 2.0 * PADDING, filled.3 + 2.0 * PADDING);
    let w = w.max(h * aspect).max(LIVE_MIN_WIDTH);
    let h = w / aspect;
    let (cx, cy) = (x + (filled.2 + 2.0 * PADDING) / 2.0, y + (filled.3 + 2.0 * PADDING) / 2.0);
    (cx - w / 2.0, cy - h / 2.0, w, h)
}

/// Which frames to store and what each looks at, which is quick; the drawing and encoding come after. A frame is
/// only stored when the picture changes, the view moves, or every two seconds.
pub(crate) fn plan(scene: &dyn Scene, sound_ms: f64) -> Plan {
    let end = sound_ms.max(scene.last_change() + HOLD);
    let step = 1000.0 / FPS;
    let mut frames: Vec<(f64, View)> = vec![];
    let mut view: Option<View> = None;
    let mut board = None;
    let mut f = 0;
    loop {
        let t = f as f64 * step;
        if t > end {
            break;
        }
        f += 1;
        let now = scene.board(t);
        let turned = board != Some(now);
        board = Some(now);
        let want = framing(scene.filled(t).unwrap_or((0.0, 0.0, LIVE_MIN_WIDTH, LIVE_MIN_WIDTH * 9.0 / 16.0)), LIVE_SIZE);
        let moved = match view {
            // A new board is looked at straight away; on the same one the view glides.
            Some(v) if !turned => {
                let next = (v.0 + (want.0 - v.0) * LIVE_EASE, v.1 + (want.1 - v.1) * LIVE_EASE, v.2 + (want.2 - v.2) * LIVE_EASE, v.3 + (want.3 - v.3) * LIVE_EASE);
                // Less than half a pixel's difference is no move.
                let pixel = v.2 / f64::from(LIVE_SIZE.0);
                let far = [next.0 - v.0, next.1 - v.1, next.2 - v.2, next.3 - v.3].iter().any(|d| d.abs() > pixel * 0.5);
                if far {
                    view = Some(next);
                }
                far
            }
            _ => {
                view = Some(want);
                true
            }
        };
        let changed = moved || scene.changes(t - step, t);
        if turned || changed || frames.last().is_some_and(|(at, _)| t - at >= LIVE_EVERY_MS) {
            frames.push((t, view.expect("set above")));
        }
    }
    Plan { frames, end }
}

/// A board as it stood after a step: its ink, the page under it and its clips' pictures, all ready to paint.
struct Still {
    /// When it is reached, in ms into the sound.
    at: f64,
    board: usize,
    /// Highlights first, so ink stays on top. Ink that stays from one step to the next is shared, not copied.
    strokes: Vec<(Arc<Vec<Pt>>, Style)>,
    page: Option<(Arc<Pixmap>, f64, f64)>,
    pictures: Vec<(Arc<Pixmap>, Picture)>,
    filled: Option<View>,
    /// The paper, as the hand it was written in has it.
    paper: u32,
}

/// The meeting as it happened, step by step, as the replay shows it.
pub(crate) struct Meeting {
    stills: Vec<Still>,
}

impl Meeting {
    /// `pages` are every board with its record; `times` gives where each of a timeline's steps falls in the sound,
    /// in ms; `current` is the board shown when the meeting has no record of its steps at all.
    pub(crate) fn new(pages: &[replay_page::Page], times: &dyn Fn(&[Value]) -> Vec<f64>, current: usize, glyphs: &mut Glyphs) -> anyhow::Result<Self> {
        // A board drawn on by hand before strokes were kept in its steps has them drawn at the end, as in the replay.
        let board_steps: Vec<Vec<Value>> = pages.iter().map(|p| alcyo_board::hand::with_untimed_strokes(&p.steps, &p.graph)).collect();
        let timeline = alcyo_board::steps::timeline(&board_steps);
        let steps: Vec<Value> = timeline.iter().map(|(_, s)| s.clone()).collect();
        let starts = times(&steps);
        let mut painter = Painter::default();
        let mut stills = vec![];
        if timeline.is_empty() {
            // No step to grow it from: the board stays as it is kept, as the replay shows it.
            let Some(page) = pages.get(current).or(pages.first()) else { return Ok(Self { stills }) };
            let mut layout = StableLayout::default();
            layout.restore(&page.memory);
            stills.push(painter.still(0.0, current.min(pages.len() - 1), &page.graph, &mut layout, page, glyphs)?);
            return Ok(Self { stills });
        }
        let own: Vec<Vec<Value>> = (0..pages.len()).map(|b| timeline.iter().filter(|(on, _)| *on == b).map(|(_, s)| s.clone()).collect()).collect();
        // Where each board keeps its things, read once. Every step starts from there (`StableLayout::return_to`), as
        // the replay page's do: laying out forgets what is not on the board yet, and keeps where a column was pushed
        // down to by one grown beside it, which left it down after that one shrank. A board with nothing kept (an
        // older file) is laid out from one step to the next as before.
        let kept: Vec<StableLayout> = pages
            .iter()
            .map(|page| {
                let mut kept = StableLayout::default();
                kept.restore(&page.memory);
                kept
            })
            .collect();
        // Before the first step: the first board, empty but for any page under it.
        let first = timeline[0].0;
        let mut layout = StableLayout::default();
        stills.push(painter.still(0.0, first, &Graph::default(), &mut layout, &pages[first], glyphs)?);
        let mut shown = first;
        for i in 1..=timeline.len() {
            let (board, count) = alcyo_board::steps::board_at(&timeline, i);
            let graph = alcyo_board::steps::replay_to(&own[board], count);
            // Another board is laid out afresh, from where it keeps its things, as it was when the meeting turned to
            // it; on the same board things keep their places from one step to the next.
            if board != shown {
                layout = StableLayout::default();
                shown = board;
            }
            layout.return_to(&kept[board]);
            let at = starts.get(i - 1).copied().unwrap_or(0.0);
            // Steps at the same moment are seen together: only the last of them is painted, though each is laid out.
            let same_moment = starts.get(i).is_some_and(|next| *next <= at) && alcyo_board::steps::board_at(&timeline, i + 1).0 == board;
            if same_moment {
                layout.layout(&graph, &mut first_diagram);
                continue;
            }
            stills.push(painter.still(at, board, &graph, &mut layout, &pages[board], glyphs)?);
        }
        Ok(Self { stills })
    }

    /// Nothing is ever on any board.
    pub(crate) fn is_empty(&self) -> bool {
        self.stills.iter().all(|s| s.strokes.is_empty() && s.page.is_none() && s.pictures.is_empty())
    }

    /// Which still shows at `t`.
    fn index(&self, t: f64) -> usize {
        self.stills.partition_point(|s| s.at <= t).saturating_sub(1)
    }

    fn at(&self, t: f64) -> &Still {
        &self.stills[self.index(t)]
    }

    /// The board at `t` with `view` filling a picture of `width` by `height`, as RGBA.
    fn draw(&self, t: f64, view: View, (width, height): (u32, u32)) -> anyhow::Result<Vec<u8>> {
        let still = self.at(t);
        let scale = (f64::from(width) / view.2).min(f64::from(height) / view.3);
        let (dx, dy) = ((f64::from(width) - view.2 * scale) / 2.0, (f64::from(height) - view.3 * scale) / 2.0);
        let at = Transform::from_translate(-view.0 as f32, -view.1 as f32).post_scale(scale as f32, scale as f32).post_translate(dx as f32, dy as f32);
        let mut canvas = Pixmap::new(width, height).ok_or_else(|| anyhow::anyhow!("the video is too big to make"))?;
        let [_, r, g, b] = still.paper.to_be_bytes();
        canvas.fill(Color::from_rgba8(r, g, b, 255));
        let paint = PixmapPaint { quality: FilterQuality::Bilinear, ..PixmapPaint::default() };
        if let Some((picture, w, h)) = &still.page {
            let fit = Transform::from_scale((w / f64::from(picture.width())) as f32, (h / f64::from(picture.height())) as f32).post_concat(at);
            canvas.draw_pixmap(0, 0, picture.as_ref().as_ref(), &paint, fit, None);
        }
        for (pixels, p) in &still.pictures {
            let fit = Transform::from_scale((p.w / f64::from(pixels.width())) as f32, (p.h / f64::from(pixels.height())) as f32).post_translate(p.x as f32, p.y as f32).post_concat(at);
            canvas.draw_pixmap(0, 0, pixels.as_ref().as_ref(), &paint, fit, None);
        }
        for (shape, style) in &still.strokes {
            fill_stroke(&mut canvas, shape, *style, at);
        }
        Ok(canvas.take())
    }
}

impl Scene for Meeting {
    fn board(&self, t: f64) -> usize {
        self.at(t).board
    }

    fn filled(&self, t: f64) -> Option<View> {
        self.at(t).filled
    }

    fn changes(&self, from: f64, to: f64) -> bool {
        let i = self.stills.partition_point(|s| s.at <= from);
        self.stills.get(i).is_some_and(|s| s.at <= to)
    }

    fn picture(&self, t: f64, view: View) -> anyhow::Result<Vec<u8>> {
        self.draw(t, view, LIVE_SIZE)
    }

    fn last_change(&self) -> f64 {
        self.stills.last().map_or(0.0, |s| s.at)
    }
}

/// Paints each step, keeping what it has worked out once: each piece's outlines by its key (a piece that stays put
/// keeps its key), each board's page, each clip's picture.
#[derive(Default)]
struct Painter {
    outlines: HashMap<String, Arc<Vec<Arc<Vec<Pt>>>>>,
    pages: HashMap<usize, Option<Arc<Pixmap>>>,
    pictures: HashMap<(String, usize), Option<Arc<Pixmap>>>,
    cuts: HashMap<String, Option<alcyo_meetings::PageImage>>,
}

impl Painter {
    fn still(&mut self, at: f64, board: usize, graph: &Graph, layout: &mut StableLayout, page: &replay_page::Page, glyphs: &mut Glyphs) -> anyhow::Result<Still> {
        let laid = layout.layout(graph, &mut first_diagram);
        let (pieces, _) = compose(graph, &laid, glyphs);
        let mut strokes = vec![];
        for piece in &pieces {
            let shapes = self
                .outlines
                .entry(piece.key.clone())
                .or_insert_with(|| {
                    // The same seed in the same order gives the same wobble as on screen.
                    let mut r = Rng::new(&piece.seed);
                    Arc::new(piece.lines.iter().map(|line| Arc::new(outline(&line.inked(&mut r), 1.0))).collect())
                })
                .clone();
            if shapes.len() != piece.lines.len() {
                // Not the piece that was kept under this key: worked out afresh.
                let mut r = Rng::new(&piece.seed);
                let fresh: Vec<Arc<Vec<Pt>>> = piece.lines.iter().map(|line| Arc::new(outline(&line.inked(&mut r), 1.0))).collect();
                strokes.extend(fresh.iter().cloned().zip(piece.lines.iter().map(|l| l.style)));
                self.outlines.insert(piece.key.clone(), Arc::new(fresh));
                continue;
            }
            strokes.extend(shapes.iter().cloned().zip(piece.lines.iter().map(|l| l.style)));
        }
        strokes.sort_by_key(|(_, style)| !style.under);
        // The page under the board is shown from the start, as the replay shows the board's page when it turns to it.
        let under = page.image.as_ref().zip(page.graph.underlay().or(graph.underlay()));
        let page_pixels = match under {
            Some((image, (w, h))) => self.pages.entry(board).or_insert_with(|| page_pixmap(image).ok().map(Arc::new)).clone().map(|p| (p, w, h)),
            None => None,
        };
        let sources: &Sources = &page.sources;
        let mut pictures = vec![];
        for (id, picture) in crate::ink::pictures(graph, &laid, sources, &mut self.cuts) {
            let pixels = self.pictures.entry((id, picture.image.bytes.len())).or_insert_with(|| page_pixmap(&picture.image).ok().map(Arc::new)).clone();
            if let Some(pixels) = pixels {
                pictures.push((pixels, picture));
            }
        }
        let mut area: Option<[f64; 4]> = None;
        let mut add = |x0: f64, y0: f64, x1: f64, y1: f64| {
            area = Some(area.map_or([x0, y0, x1, y1], |a| [a[0].min(x0), a[1].min(y0), a[2].max(x1), a[3].max(y1)]));
        };
        if let Some((_, w, h)) = &page_pixels {
            add(0.0, 0.0, *w, *h);
        }
        if !pieces.is_empty() || !pictures.is_empty() {
            let b = &laid.bounds;
            add(b.x0, b.y0, b.x1, b.y1);
        }
        let filled = area.map(|a| (a[0], a[1], a[2] - a[0], a[3] - a[1]));
        Ok(Still { at, board, strokes, page: page_pixels, pictures, filled, paper: glyphs.paper() })
    }
}

/// The video as a WebM file (AV1 and Opus).
pub(crate) fn webm(scene: &dyn Scene, plan: &Plan, sound: &crate::Sound) -> anyhow::Result<Vec<u8>> {
    // Pieces encoded side by side, each from a key frame, then joined: one encoder keeps only a few cores busy.
    let pieces = std::thread::available_parallelism().map_or(4, |n| n.get()).clamp(1, 12);
    let size = plan.frames.len().div_ceil(pieces).max(LIVE_PIECE_MIN);
    let encoded: Vec<anyhow::Result<(Vec<crate::webm::Frame>, Vec<u8>)>> = std::thread::scope(|scope| {
        let jobs: Vec<_> = plan.frames.chunks(size).map(|part| scope.spawn(move || encode_av1(scene, part))).collect();
        jobs.into_iter().map(|j| j.join().unwrap_or_else(|_| Err(anyhow::anyhow!("the video encoder stopped")))).collect()
    });
    let mut frames = vec![];
    let mut header = vec![];
    for piece in encoded {
        let (piece, h) = piece?;
        if header.is_empty() {
            header = h;
        }
        frames.extend(piece);
    }
    let (w, h) = LIVE_SIZE;
    let video = crate::webm::Video { width: w, height: h, fps: None, av1c: &header, frames: &frames };
    let audio = crate::webm::Audio { head: &sound.head, pre_skip_ns: sound.pre_skip_ns(), packet_ms: sound.packet_ms, packets: &sound.packets };
    Ok(crate::webm::write(Some(video), Some(audio), plan.end))
}

/// The video as an MP4 file (H.264 and AAC), which chat apps and phones play. The system's encoders make it: here on
/// Apple's platforms, laid out by crates/export/src/mp4.rs.
#[cfg(target_vendor = "apple")]
pub(crate) fn mp4(scene: &dyn Scene, plan: &Plan, sound: &crate::Sound) -> anyhow::Result<Vec<u8>> {
    let (w, h) = LIVE_SIZE;
    let (avcc, samples) = crate::apple::h264(w, h, plan.frames.iter().map(|&(t, view)| scene.picture(t, view).map(|rgba| (t, rgba))))?;
    let aac = crate::apple::aac(&sound.samples, crate::SOUND_RATE)?;
    let video = crate::mp4::Video { width: w, height: h, avcc: &avcc, samples: &samples };
    let audio = (!aac.packets.is_empty()).then_some(crate::mp4::Audio { rate: aac.rate, priming: aac.priming, packets: &aac.packets });
    Ok(crate::mp4::write(Some(video), audio, plan.end.round() as u64))
}

/// The video as an MP4 file on Windows, from Media Foundation's encoders and sink writer.
#[cfg(windows)]
pub(crate) fn mp4(scene: &dyn Scene, plan: &Plan, sound: &crate::Sound) -> anyhow::Result<Vec<u8>> {
    let (w, h) = LIVE_SIZE;
    crate::media_foundation::mp4(w, h, plan.frames.iter().map(|&(t, view)| scene.picture(t, view).map(|rgba| (t, rgba))), plan.end, &sound.samples, crate::SOUND_RATE)
}

#[cfg(not(any(target_vendor = "apple", windows)))]
pub(crate) fn mp4(_scene: &dyn Scene, _plan: &Plan, _sound: &crate::Sound) -> anyhow::Result<Vec<u8>> {
    anyhow::bail!("MP4 video is made on Apple devices and Windows only.")
}

/// The GIF: the meeting as the videos show it, each step whole at its moment, without sound. A GIF has no sound to
/// keep time with and a meeting can run for hours, so it is kept to a size a chat or a document takes:
///
/// - quiet stretches between steps are cut to `GIF_MAX_GAP_MS`, and the first step comes after `GIF_LEAD_MS`;
/// - if that still runs past `GIF_MAX_MS`, every moment is brought forward evenly to fit;
/// - the picture is looked at `GIF_TICK_MS` apart (ten times a second), and a frame is stored only when what shows has
///   changed, as just the rectangle that changed, the frame before lasting until then: at most
///   `GIF_MAX_MS / GIF_TICK_MS` frames, usually far fewer;
/// - the view does not glide as the videos' does, since a moving view changes every pixel of every frame: it stays
///   put while what is on the board fits, and steps back to `GIF_ROOM` times what is there when it no longer does;
/// - it is `GIF_SIZE` (960 by 540), and holds the finished board `GIF_HOLD_MS` before it starts again.
const GIF_SIZE: (u32, u32) = (960, 540);
const GIF_TICK_MS: f64 = 100.0;
const GIF_LEAD_MS: f64 = 500.0;
const GIF_MAX_GAP_MS: f64 = 1500.0;
const GIF_MAX_MS: f64 = 60_000.0;
const GIF_ROOM: f64 = 1.25;
const GIF_HOLD_MS: f64 = 3000.0;

/// Each step's moment in the GIF, in ms, from its moment in the meeting (`times`, in ms, in order), as `gif` says.
pub(crate) fn gif_times(times: &[f64]) -> Vec<f64> {
    let mut out: Vec<f64> = Vec::with_capacity(times.len());
    for (i, t) in times.iter().enumerate() {
        out.push(match i {
            0 => t.clamp(0.0, GIF_LEAD_MS),
            _ => out[i - 1] + (t - times[i - 1]).clamp(0.0, GIF_MAX_GAP_MS),
        });
    }
    let last = out.last().copied().unwrap_or(0.0);
    if last > GIF_MAX_MS {
        let k = GIF_MAX_MS / last;
        out.iter_mut().for_each(|t| *t *= k);
    }
    out
}

/// Whether `inner` lies within `outer`.
fn holds(outer: View, inner: View) -> bool {
    outer.0 <= inner.0 && outer.1 <= inner.1 && inner.0 + inner.2 <= outer.0 + outer.2 && inner.1 + inner.3 <= outer.1 + outer.3
}

/// The meeting as a GIF, on the moments `Meeting::new` was given (from `gif_times`).
pub(crate) fn gif(scene: &Meeting) -> anyhow::Result<Vec<u8>> {
    let (w, h) = GIF_SIZE;
    let end = scene.last_change();
    let mut bytes = vec![];
    {
        let mut encoder = gif::Encoder::new(&mut bytes, w as u16, h as u16, &[])?;
        encoder.set_repeat(gif::Repeat::Infinite)?;
        // Each frame is only what changed, laid over the frames before, and lasts until the next.
        let write = |encoder: &mut gif::Encoder<&mut Vec<u8>>, mut rgba: Vec<u8>, (left, top, cw, ch): (u32, u32, u32, u32), ms: f64| -> anyhow::Result<()> {
            let mut frame = gif::Frame::from_rgba_speed(cw as u16, ch as u16, &mut rgba, 10);
            (frame.left, frame.top) = (left as u16, top as u16);
            frame.delay = (ms / 10.0).round().clamp(1.0, f64::from(u16::MAX)) as u16;
            frame.dispose = gif::DisposalMethod::Keep;
            encoder.write_frame(&frame)?;
            Ok(())
        };
        let mut shown: Option<usize> = None;
        let mut board: Option<usize> = None;
        let mut view: Option<View> = None;
        let mut previous: Option<Vec<u8>> = None;
        // The changed rectangle of the last frame, and when it began.
        let mut pending: Option<(Vec<u8>, (u32, u32, u32, u32), f64)> = None;
        let ticks = (end / GIF_TICK_MS).ceil() as usize;
        for k in 0..=ticks {
            let t = (k as f64 * GIF_TICK_MS).min(end);
            let i = scene.index(t);
            if shown == Some(i) {
                continue;
            }
            shown = Some(i);
            let still = &scene.stills[i];
            let filled = still.filled.unwrap_or((0.0, 0.0, LIVE_MIN_WIDTH, LIVE_MIN_WIDTH * 9.0 / 16.0));
            let margin = PADDING / 2.0;
            let fits = view.is_some_and(|v| holds(v, (filled.0 - margin, filled.1 - margin, filled.2 + 2.0 * margin, filled.3 + 2.0 * margin)));
            if board != Some(still.board) || !fits {
                // Room to the right and below, where a board grows.
                let want = framing(filled, GIF_SIZE);
                view = Some((want.0, want.1, want.2 * GIF_ROOM, want.3 * GIF_ROOM));
                board = Some(still.board);
            }
            let pixels = scene.draw(t, view.expect("set above"), GIF_SIZE)?;
            let changed = match &previous {
                None => Some((0, 0, w, h)),
                Some(before) => crate::animate::changed_area(before, &pixels, w, h),
            };
            if let Some(area) = changed {
                if let Some((rgba, at, from)) = pending.take() {
                    write(&mut encoder, rgba, at, t - from)?;
                }
                let (left, top, cw, ch) = area;
                let mut part = Vec::with_capacity((cw * ch * 4) as usize);
                for y in top..top + ch {
                    let row = ((y * w + left) * 4) as usize;
                    part.extend_from_slice(&pixels[row..row + (cw * 4) as usize]);
                }
                pending = Some((part, area, t));
            }
            previous = Some(pixels);
        }
        if let Some((rgba, at, _)) = pending.take() {
            write(&mut encoder, rgba, at, GIF_HOLD_MS)?;
        }
    }
    Ok(bytes)
}

/// Encoding a piece costs a key frame, so a piece is never shorter than this many frames.
const LIVE_PIECE_MIN: usize = 120;

/// Draw and encode some of the video's frames, each `(when, what it looks at)`; the first is a key frame, so pieces
/// join. Gives the frames and the encoder's codec record.
fn encode_av1(scene: &dyn Scene, part: &[(f64, View)]) -> anyhow::Result<(Vec<crate::webm::Frame>, Vec<u8>)> {
    use rav1e::prelude::*;
    let (w, h) = (LIVE_SIZE.0 as usize, LIVE_SIZE.1 as usize);
    let config = EncoderConfig {
        width: w,
        height: h,
        time_base: Rational::new(1, FPS as u64),
        bit_depth: 8,
        chroma_sampling: ChromaSampling::Cs420,
        pixel_range: PixelRange::Limited,
        color_description: Some(ColorDescription { color_primaries: ColorPrimaries::BT709, transfer_characteristics: TransferCharacteristics::BT709, matrix_coefficients: MatrixCoefficients::BT709 }),
        // Handwriting is thin lines on flat paper: a lower quantizer than the default keeps its edges.
        quantizer: 70,
        speed_settings: SpeedSettings::from_preset(10),
        // In stored frames: a place to start from at least every minute.
        max_key_frame_interval: 30,
        low_latency: true,
        tiles: 4,
        ..Default::default()
    };
    let mut encoder: Context<u8> = Config::new().with_encoder_config(config).with_threads(2).new_context().map_err(|e| anyhow::anyhow!("the video encoder would not start: {e:?}"))?;
    let mut out: Vec<crate::webm::Frame> = vec![];
    let take = |encoder: &mut Context<u8>, out: &mut Vec<crate::webm::Frame>| -> anyhow::Result<bool> {
        loop {
            match encoder.receive_packet() {
                Ok(p) => out.push(crate::webm::Frame { ms: part[p.input_frameno as usize].0 as u64, key: p.frame_type == FrameType::KEY, data: p.data }),
                Err(EncoderStatus::Encoded) => {}
                Err(EncoderStatus::NeedMoreData) => return Ok(false),
                Err(EncoderStatus::LimitReached) => return Ok(true),
                Err(e) => anyhow::bail!("the video encoder failed: {e:?}"),
            }
        }
    };
    for &(t, view) in part {
        let rgba = scene.picture(t, view)?;
        let mut frame = encoder.new_frame();
        let (y, u, v) = yuv420(&rgba, w, h);
        frame.planes[0].copy_from_raw_u8(&y, w, 1);
        frame.planes[1].copy_from_raw_u8(&u, w / 2, 1);
        frame.planes[2].copy_from_raw_u8(&v, w / 2, 1);
        encoder.send_frame(frame).map_err(|e| anyhow::anyhow!("the video encoder failed: {e:?}"))?;
        take(&mut encoder, &mut out)?;
    }
    encoder.flush();
    while !take(&mut encoder, &mut out)? {}
    Ok((out, encoder.container_sequence_header()))
}

/// RGBA as BT.709 limited-range Y, Cb and Cr, the colour planes halved both ways (each from four pixels).
pub(crate) fn yuv420(rgba: &[u8], w: usize, h: usize) -> (Vec<u8>, Vec<u8>, Vec<u8>) {
    let px = |x: usize, y: usize| {
        let i = (y * w + x) * 4;
        (f64::from(rgba[i]), f64::from(rgba[i + 1]), f64::from(rgba[i + 2]))
    };
    let mut luma = vec![0_u8; w * h];
    for y in 0..h {
        for x in 0..w {
            let (r, g, b) = px(x, y);
            luma[y * w + x] = (16.0 + 219.0 * (0.2126 * r + 0.7152 * g + 0.0722 * b) / 255.0).round() as u8;
        }
    }
    let (cw, ch) = (w / 2, h / 2);
    let (mut cb, mut cr) = (vec![0_u8; cw * ch], vec![0_u8; cw * ch]);
    for y in 0..ch {
        for x in 0..cw {
            let mut sum = (0.0, 0.0, 0.0);
            for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let (r, g, b) = px(2 * x + dx, 2 * y + dy);
                sum = (sum.0 + r / 4.0, sum.1 + g / 4.0, sum.2 + b / 4.0);
            }
            let (r, g, b) = sum;
            cb[y * cw + x] = (128.0 + 224.0 * (-0.1146 * r - 0.3854 * g + 0.5 * b) / 255.0).round().clamp(16.0, 240.0) as u8;
            cr[y * cw + x] = (128.0 + 224.0 * (0.5 * r - 0.4542 * g - 0.0458 * b) / 255.0).round().clamp(16.0, 240.0) as u8;
        }
    }
    (luma, cb, cr)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A board built over three steps a second apart, as a meeting is.
    fn meeting() -> Vec<replay_page::Page> {
        let mut g = Graph::default();
        let mut steps = vec![];
        for (i, ops) in ["T 「Release checklist」", "L n1 「Load testing」", "L n1 「Release notes」"].iter().enumerate() {
            let before = g.clone();
            g.apply(&alcyo_board::graph::parse_ops(ops));
            let d = alcyo_board::steps::diff(&before, &g).unwrap();
            steps.push(serde_json::json!({ "d": d, "t": i as f64 * 1000.0 }));
        }
        vec![replay_page::Page { graph: g, memory: Value::Null, steps, image: None, sources: Default::default() }]
    }

    fn glyphs() -> Glyphs {
        Glyphs::from_checkout(std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))).unwrap()
    }

    fn ink(rgba: &[u8]) -> usize {
        rgba.chunks(4).filter(|p| p[0] < 128).count()
    }

    /// Each step shows whole at its moment in the sound, with nothing written out in between: the picture only changes
    /// when a step is reached.
    #[test]
    fn each_step_appears_whole_when_it_happened() {
        let pages = meeting();
        // The steps fall at 2, 5 and 9 seconds into the sound.
        let at = [2000.0, 5000.0, 9000.0];
        let scene = Meeting::new(&pages, &|steps| at[..steps.len()].to_vec(), 0, &mut glyphs()).unwrap();
        assert!(!scene.is_empty());
        assert_eq!(scene.last_change(), 9000.0);
        assert!(scene.filled(1000.0).is_none(), "nothing before the first step");
        let view = framing(scene.filled(9500.0).unwrap(), LIVE_SIZE);
        let counts: Vec<usize> = [1000.0, 2000.0, 4900.0, 5000.0, 8900.0, 9000.0, 20000.0].iter().map(|t| ink(&scene.picture(*t, view).unwrap())).collect();
        assert_eq!(counts[0], 0);
        assert!(counts[1] > 0 && counts[1] == counts[2], "the first step is whole at once and stays as it is: {counts:?}");
        assert!(counts[3] > counts[2] && counts[3] == counts[4], "{counts:?}");
        assert!(counts[5] > counts[4] && counts[5] == counts[6], "{counts:?}");
        assert!(scene.changes(4950.0, 5000.0) && !scene.changes(5000.0, 8999.0));
    }

    /// Two columns side by side, as kept; a long formula under the left one pushed the right one down, was taken off,
    /// and a short one went under the right one, while another board was turned to and back. The last still is the
    /// board as kept, as a meeting with no steps shows it, not the right column left down: each step apart, and all
    /// at one moment (laid out, only the last painted).
    #[test]
    fn the_last_still_is_the_board_as_kept_after_a_column_was_pushed_down() {
        let (mut g, mut steps) = (Graph::default(), vec![]);
        let rounds = [
            "T 「Reminders」\nL n1 「Check tyres」\nL n1 「Fill bottles」",
            "T 「Lunch」\nL n4 「Noodles in town」",
            "F n1 「1 + 2 + 3 + 4 + 5 + 6 + 7 + 8 + 9 + 10 + 11 + 12 + 13 + 14 + 15 = \\boxed{120}」",
            "D n6",
            "F n5 「2 \\times 20 = \\boxed{40}」",
        ];
        for (i, ops) in rounds.iter().enumerate() {
            let before = g.clone();
            g.apply(&alcyo_board::graph::parse_ops(ops));
            steps.push(serde_json::json!({ "d": alcyo_board::steps::diff(&before, &g).unwrap(), "t": i as f64 * 1000.0 }));
        }
        let memory = serde_json::json!({ "regionAt": [["n1", { "x": 0.0, "y": 0.0 }], ["n4", { "x": 400.0, "y": 0.0 }]] });
        let other = meeting().remove(0);
        let mut aside = other.steps[0].clone();
        aside["t"] = serde_json::json!(2500.0);
        let history = vec![replay_page::Page { graph: g.clone(), memory: memory.clone(), steps, image: None, sources: Default::default() }, replay_page::Page { steps: vec![aside], ..other }];
        let kept = vec![replay_page::Page { graph: g, memory, steps: vec![], image: None, sources: Default::default() }];
        let mut glyphs = glyphs();
        let still = Meeting::new(&kept, &|steps| vec![0.0; steps.len()], 0, &mut glyphs).unwrap();
        let want = &still.stills.last().unwrap().strokes;
        assert!(!want.is_empty(), "the board draws some ink to compare");
        let apart = |steps: &[Value]| -> Vec<f64> { (0..steps.len()).map(|i| i as f64 * 1000.0).collect() };
        let together = |steps: &[Value]| -> Vec<f64> { vec![0.0; steps.len()] };
        let runs: [&dyn Fn(&[Value]) -> Vec<f64>; 2] = [&apart, &together];
        for times in runs {
            let replayed = Meeting::new(&history, times, 0, &mut glyphs).unwrap();
            let last = replayed.stills.last().unwrap();
            assert_eq!((last.board, last.strokes.len()), (0, want.len()));
            for (i, ((s, a), (t, b))) in last.strokes.iter().zip(want).enumerate() {
                assert!(a == b && s.len() == t.len(), "stroke {i}");
                for (p, q) in s.iter().zip(t.iter()) {
                    assert!((p[0] - q[0]).abs() <= 0.16 && (p[1] - q[1]).abs() <= 0.16, "stroke {i}: {p:?}, kept at {q:?}");
                }
            }
        }
    }

    #[test]
    fn the_plan_runs_as_long_as_the_sound_and_stores_frames_only_when_needed() {
        let pages = meeting();
        let scene = Meeting::new(&pages, &|steps| (0..steps.len()).map(|i| 1000.0 + i as f64 * 1000.0).collect(), 0, &mut glyphs()).unwrap();
        let plan = plan(&scene, 30_000.0);
        assert_eq!(plan.end, 30_000.0);
        assert_eq!(plan.frames[0].0, 0.0);
        // Ten frames a second over 30 s would be 300; a still board needs one every two seconds, and the view's glide.
        assert!(plan.frames.len() < 120, "{} frames", plan.frames.len());
        assert!(plan.frames.windows(2).all(|w| w[1].0 - w[0].0 <= LIVE_EVERY_MS), "a frame at least every two seconds");
    }

    #[test]
    fn the_gif_cuts_quiet_stretches_and_fits_a_long_meeting_in_a_minute() {
        // A first step 10 s in, then gaps of 1 s, 2 minutes and 0.2 s.
        assert_eq!(gif_times(&[10_000.0, 11_000.0, 131_000.0, 131_200.0]), vec![GIF_LEAD_MS, GIF_LEAD_MS + 1000.0, GIF_LEAD_MS + 1000.0 + GIF_MAX_GAP_MS, GIF_LEAD_MS + 1200.0 + GIF_MAX_GAP_MS]);
        // An hour's worth of steps a minute apart, all cut short and still too long: brought forward evenly to the cap.
        let long: Vec<f64> = (0..200).map(|i| f64::from(i) * 60_000.0).collect();
        let times = gif_times(&long);
        assert_eq!(*times.last().unwrap(), GIF_MAX_MS);
        assert!(times.windows(2).all(|w| w[1] > w[0] && (w[1] - w[0] - times[1]).abs() < 1e-6), "evenly apart");
    }

    fn decoded(bytes: &[u8]) -> Vec<image::Frame> {
        use image::AnimationDecoder;
        image::codecs::gif::GifDecoder::new(std::io::Cursor::new(bytes)).unwrap().into_frames().collect_frames().unwrap()
    }

    fn dark(frame: &image::Frame) -> usize {
        frame.buffer().pixels().filter(|p| p.0[0] < 128).count()
    }

    /// The GIF shows each step whole, as the videos do: a frame for each step, each with more ink than the one before,
    /// lasting until the next step, and the finished board held before it starts again.
    #[test]
    fn the_gif_shows_each_step_whole_at_its_moment_and_holds_the_board() {
        let pages = meeting();
        let scene = Meeting::new(&pages, &|steps| gif_times(&alcyo_board::steps::paced_ms(steps)), 0, &mut glyphs()).unwrap();
        let bytes = gif(&scene).unwrap();
        let frames = decoded(&bytes);
        // The empty board, then the three steps.
        assert_eq!(frames.len(), 4, "a frame for each step and none in between");
        assert_eq!(dark(&frames[0]), 0, "the empty board first");
        assert!(frames.windows(2).all(|f| f[0].buffer() != f[1].buffer()), "each frame is a step");
        assert!(dark(&frames[3]) > 0);
        let delays: Vec<u32> = frames.iter().map(|f| f.delay().numer_denom_ms().0).collect();
        assert_eq!(*delays.last().unwrap(), GIF_HOLD_MS as u32, "{delays:?}");
        assert_eq!(delays[0], 300, "the replay shows the empty board 0.3 s: {delays:?}");
        assert!(delays[1..3].iter().all(|d| *d == 1000), "steps a second apart show a second each: {delays:?}");
    }

    /// A meeting as one is held: the scene packs' three example boards (crates/agent/scenes), one after another, a
    /// step every 20 seconds over about 40 minutes, with its sound. The GIF stays small and short.
    /// `ALCYO_GIF_SAMPLE=<dir>` keeps it, to look at.
    #[test]
    fn a_long_meetings_gif_stays_small() {
        let root = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
        let mut pages = vec![];
        let mut t = 0.0;
        for pack in ["team", "eng", "edu"] {
            let data: Value = serde_json::from_str(&std::fs::read_to_string(root.join(format!("crates/agent/scenes/{pack}.json"))).unwrap()).unwrap();
            let mut g = Graph::default();
            let mut steps = vec![];
            for line in data["example"]["en"].as_array().unwrap() {
                let before = g.clone();
                g.apply(&alcyo_board::graph::parse_ops(line.as_str().unwrap()));
                if let Some(d) = alcyo_board::steps::diff(&before, &g) {
                    t += 20_000.0;
                    steps.push(serde_json::json!({ "d": d, "t": t }));
                }
            }
            pages.push(replay_page::Page { graph: g, memory: Value::Null, steps, image: None, sources: Default::default() });
        }
        let pieces = [(0.0, t + 60_000.0)];
        let scene = Meeting::new(&pages, &|steps| gif_times(&alcyo_board::steps::sound_times(steps, &pieces).iter().map(|s| s * 1000.0).collect::<Vec<_>>()), 0, &mut glyphs()).unwrap();
        let bytes = gif(&scene).unwrap();
        let frames = decoded(&bytes);
        let steps: usize = pages.iter().map(|p| p.steps.len()).sum();
        let ms: u32 = frames.iter().map(|f| f.delay().numer_denom_ms().0).sum();
        eprintln!("{steps} steps over {:.0} minutes: a GIF of {} KB, {} frames, {:.1} s", t / 60_000.0, bytes.len() / 1024, frames.len(), f64::from(ms) / 1000.0);
        if let Some(dir) = std::env::var_os("ALCYO_GIF_SAMPLE") {
            std::fs::write(std::path::Path::new(&dir).join("meeting.gif"), &bytes).unwrap();
        }
        assert!(frames.len() <= steps + 1, "at most a frame for each step and the empty board: {} frames", frames.len());
        assert!(f64::from(ms) <= GIF_MAX_MS + GIF_HOLD_MS + 1.0, "{ms} ms");
        assert!(bytes.len() < 3_000_000, "{} bytes", bytes.len());
        assert_eq!(frames[0].buffer().dimensions(), GIF_SIZE);
    }

    #[test]
    fn a_meeting_without_steps_shows_its_board_as_kept() {
        let mut pages = meeting();
        pages[0].steps.clear();
        let scene = Meeting::new(&pages, &|steps| vec![0.0; steps.len()], 0, &mut glyphs()).unwrap();
        assert!(scene.filled(0.0).is_some());
    }
}
