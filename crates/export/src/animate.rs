//! The animated board, as the app replays it: each step of the meeting laid out as it stood then, new
//! ink written stroke by stroke, and what moved or went away redrawn where it now is.
//!
//! Kept for later, wired to no export: the GIF and the videos show the meeting as the replay does, each step whole at
//! its moment (crates/export/src/live.rs). It stays compiled and tested so the stroke-by-stroke drawing can be taken
//! up again.

use crate::ink::{Page, Picture};
use crate::replay_page;
use alcyo_board::board_layout::StableLayout;
use alcyo_board::compose::{compose, Style};
use alcyo_board::glyphs::Glyphs;
use alcyo_board::graph::Graph;
use alcyo_board::pen::{outline, Inked, Rng};
use alcyo_board::steps::{apply_step, ink_only};
use alcyo_board::sugiyama::first_diagram;
use crate::live::View;
use std::collections::{HashMap, HashSet};

/// The same pen speed as on the board, in pixels per millisecond, with a shortest stroke and a pause between strokes.
const SPEED: f64 = 0.9;
const MIN_STROKE: f64 = 45.0;
const GAP: f64 = 35.0;
/// A little longer between the model's turns, so the rhythm shows.
const PAUSE: f64 = 300.0;
/// However long the meeting was, the board is written in this long at most.
pub const TOTAL: f64 = 12000.0;
const PADDING: f64 = 48.0;

/// A stroke of the replay: its ink, when the pen starts on it and how long it takes, and when it goes
/// away again because its piece moved or was taken off.
pub struct Played {
    pub inked: Inked,
    pub style: Style,
    pub delay: f64,
    pub duration: f64,
    pub until: Option<f64>,
}

/// A clip's picture in a replay: shown from when its card's frame is begun until the frame moves or goes.
pub struct Shown {
    pub picture: Picture,
    pub from: f64,
    pub until: Option<f64>,
}

/// A whole replay of one board: its strokes, the area it ever covers, the page under it, and how long it runs.
pub struct Replay {
    pub strokes: Vec<Played>,
    pub frame: (f64, f64, f64, f64),
    pub page: Option<Page>,
    pub pictures: Vec<Shown>,
    pub end: f64,
    /// The paper, as the hand it was written in has it.
    pub paper: u32,
}

impl Replay {
    pub fn is_empty(&self) -> bool {
        self.strokes.is_empty() && self.page.is_none()
    }
}

/// Lay the board out step by step, as the app's replay does, and time each new piece of ink.
pub fn replay(page: &replay_page::Page, glyphs: &mut Glyphs) -> Replay {
    timed(page, glyphs, None)
}

/// As `replay`, but in real time: each step's ink begins no sooner than `starts` says, in ms, one for each
/// step and one more for the board as kept, and nothing is sped up.
pub fn timed(page: &replay_page::Page, glyphs: &mut Glyphs, starts: Option<&[f64]>) -> Replay {
    let mut graphs = vec![];
    let mut g = Graph::default();
    for step in &page.steps {
        g = apply_step(&g, step);
        graphs.push(ink_only(&g));
    }
    // The record can end short of the board as kept, which is what the replay finishes on.
    graphs.push(ink_only(&page.graph));
    let stroke_time = |length: f64| (length / SPEED).max(MIN_STROKE);
    // Each part starts where it finally ended up, so the board ends as it is kept and its parts do not
    // wander about; rows still go in where they were said, pushing what is under them down.
    let mut kept = StableLayout::default();
    kept.restore(&page.memory);
    let mut layout = StableLayout::default();
    let mut strokes: Vec<Played> = vec![];
    // What is on the board now: each piece by its key, with its seed, its look and its strokes in `strokes`.
    let mut shown: HashMap<String, (String, Style, Vec<usize>)> = HashMap::new();
    let mut area: Option<[f64; 4]> = None;
    let mut at = 0.0;
    let mut cuts = HashMap::new();
    let mut pictures: Vec<Shown> = vec![];
    // Which picture each clip frame on the board shows, by the frame's key.
    let mut framed: HashMap<String, usize> = HashMap::new();
    for (i, g) in graphs.iter().enumerate() {
        if let Some(start) = starts.and_then(|s| s.get(i)) {
            at = f64::max(at, *start);
        }
        layout.return_to(&kept);
        let laid = layout.layout(g, &mut first_diagram);
        let (pieces, _) = compose(g, &laid, glyphs);
        let mut cut: HashMap<String, Picture> = crate::ink::pictures(g, &laid, &page.sources, &mut cuts).into_iter().map(|(id, p)| (format!("{id}|box"), p)).collect();
        if !g.nodes.is_empty() || g.underlay().is_some() {
            let b = &laid.bounds;
            area = Some(area.map_or([b.x0, b.y0, b.x1, b.y1], |a| [a[0].min(b.x0), a[1].min(b.y0), a[2].max(b.x1), a[3].max(b.y1)]));
        }
        let wanted: HashMap<&str, Style> = pieces.iter().filter_map(|p| p.lines.first().map(|l| (p.key.as_str(), l.style))).collect();
        // What was already written, by its seed, which stays the same when a piece only moves.
        let written: HashSet<String> = shown.values().map(|(seed, _, _)| seed.clone()).collect();
        // Whatever moved, changed its look or went away leaves the board as this step begins.
        shown.retain(|key, (_, style, ids)| {
            let keep = wanted.get(key.as_str()) == Some(style);
            if !keep {
                for &i in ids.iter() {
                    strokes[i].until = Some(at);
                }
                if let Some(p) = framed.remove(key.as_str()) {
                    pictures[p].until = Some(at);
                }
            }
            keep
        });
        let mut pen = at;
        let mut wrote = false;
        for piece in &pieces {
            let Some(style) = piece.lines.first().map(|l| l.style) else { continue };
            if shown.contains_key(&piece.key) {
                continue;
            }
            // Ink already written that only moved or took a new look (crossed-out words fading) shows in its
            // new place at once, as a highlight does; only what is new is written out.
            let at_once = style.under || written.contains(&piece.seed);
            let mut r = Rng::new(&piece.seed);
            let mut ids = vec![];
            for line in &piece.lines {
                let inked = line.inked(&mut r);
                let (delay, duration) = if at_once {
                    (at, 0.0)
                } else {
                    let d = stroke_time(f64::from(inked.length));
                    let start = pen;
                    pen += d + GAP;
                    wrote = true;
                    (start, d)
                };
                ids.push(strokes.len());
                strokes.push(Played { inked, style: line.style, delay, duration, until: None });
            }
            if let (Some(picture), Some(&first)) = (cut.remove(&piece.seed), ids.first()) {
                framed.insert(piece.key.clone(), pictures.len());
                pictures.push(Shown { picture, from: strokes[first].delay, until: None });
            }
            shown.insert(piece.key.clone(), (piece.seed.clone(), style, ids));
        }
        at = if wrote { pen } else { at } + PAUSE;
    }
    // However long the meeting was, the board is written in `TOTAL` at most.
    let k = if at > TOTAL && starts.is_none() { TOTAL / at } else { 1.0 };
    for s in &mut strokes {
        s.delay = (s.delay * k).round();
        s.duration = (s.duration * k).round();
        s.until = s.until.map(|u| (u * k).round());
    }
    for p in &mut pictures {
        p.from = (p.from * k).round();
        p.until = p.until.map(|u| (u * k).round());
    }
    let a = area.unwrap_or([0.0, 0.0, 800.0, 500.0]);
    let image = page.image.clone().zip(page.graph.underlay()).map(|(image, (w, h))| Page { image, w, h });
    Replay { strokes, frame: (a[0] - PADDING, a[1] - PADDING, a[2] - a[0] + 2.0 * PADDING, a[3] - a[1] + 2.0 * PADDING), page: image, pictures, end: (at * k).round(), paper: glyphs.paper() }
}

/// GIF and video frames a second, the GIF's longest side in pixels, and how long its finished board holds
/// before it loops.
const GIF_FPS: f64 = 10.0;
const GIF_SIDE: f64 = 960.0;
const GIF_HOLD_MS: u16 = 2500;

/// The replay drawn as pixels at any moment: the paper and any page under the board, drawn once, and the
/// strokes as far as the pen has got.
struct Frames<'a> {
    replay: &'a Replay,
    base: tiny_skia::Pixmap,
    at: tiny_skia::Transform,
    width: u32,
    height: u32,
    /// Each clip's picture, read once.
    pictures: Vec<Option<tiny_skia::Pixmap>>,
    /// The page under the board, read once.
    #[cfg_attr(not(test), allow(dead_code))] // Used by `Written`, kept for later.
    page: Option<tiny_skia::Pixmap>,
    /// Each stroke's extent: left, top, right, bottom.
    #[cfg_attr(not(test), allow(dead_code))] // Used by `Written`, kept for later.
    bounds: Vec<[f64; 4]>,
    /// Each stroke's whole outline, worked out once, as most frames show most strokes finished.
    whole: Vec<Vec<alcyo_board::glyphs::Pt>>,
}

impl<'a> Frames<'a> {
    /// At most `side` pixels on the longer side.
    fn new(replay: &'a Replay, side: f64) -> anyhow::Result<Self> {
        let (_, _, w, h) = replay.frame;
        let scale = (side / w.max(h)).min(2.0);
        let round = |v: f64| v.round().max(1.0) as u32;
        Self::fitted(replay, round(w * scale), round(h * scale))
    }

    /// Exactly `width` by `height`, the board as large as fits, in the middle.
    fn fitted(replay: &'a Replay, width: u32, height: u32) -> anyhow::Result<Self> {
        use tiny_skia::{Color, FilterQuality, Pixmap, PixmapPaint, Transform};
        let (x, y, w, h) = replay.frame;
        let scale = (f64::from(width) / w).min(f64::from(height) / h).min(2.0);
        let (dx, dy) = ((f64::from(width) - w * scale) / 2.0, (f64::from(height) - h * scale) / 2.0);
        let at = Transform::from_translate(-x as f32, -y as f32).post_scale(scale as f32, scale as f32).post_translate(dx as f32, dy as f32);
        let mut base = Pixmap::new(width, height).ok_or_else(|| anyhow::anyhow!("the animation is too big to make"))?;
        let [_, r, g, bl] = replay.paper.to_be_bytes();
        base.fill(Color::from_rgba8(r, g, bl, 255));
        let mut page = None;
        if let Some(under) = &replay.page {
            let picture = crate::ink::page_pixmap(&under.image)?;
            let fit = Transform::from_scale((under.w / f64::from(picture.width())) as f32, (under.h / f64::from(picture.height())) as f32).post_concat(at);
            base.draw_pixmap(0, 0, picture.as_ref(), &PixmapPaint { quality: FilterQuality::Bilinear, ..PixmapPaint::default() }, fit, None);
            page = Some(picture);
        }
        let pictures = replay.pictures.iter().map(|p| crate::ink::page_pixmap(&p.picture.image).ok()).collect();
        let bounds = replay
            .strokes
            .iter()
            .map(|s| {
                let pad = f64::from(s.inked.width);
                s.inked.center.iter().fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |b, p| [b[0].min(f64::from(p[0]) - pad), b[1].min(f64::from(p[1]) - pad), b[2].max(f64::from(p[0]) + pad), b[3].max(f64::from(p[1]) + pad)])
            })
            .collect();
        let whole = replay.strokes.iter().map(|s| outline(&s.inked, 1.0)).collect();
        Ok(Self { replay, base, at, width, height, pictures, page, bounds, whole })
    }

    /// The board at `t` milliseconds, as RGBA.
    fn at(&self, t: f64) -> Vec<u8> {
        let mut canvas = self.base.clone();
        self.ink(&mut canvas, t, self.at);
        canvas.take()
    }

    /// The board at `t` with `view`, an area of the board, filling the picture, as RGBA.
    #[cfg_attr(not(test), allow(dead_code))] // Used by `Written`, kept for later.
    fn seen(&self, t: f64, view: View) -> anyhow::Result<Vec<u8>> {
        use tiny_skia::{Color, FilterQuality, Pixmap, PixmapPaint, Transform};
        let scale = (f64::from(self.width) / view.2).min(f64::from(self.height) / view.3);
        let (dx, dy) = ((f64::from(self.width) - view.2 * scale) / 2.0, (f64::from(self.height) - view.3 * scale) / 2.0);
        let at = Transform::from_translate(-view.0 as f32, -view.1 as f32).post_scale(scale as f32, scale as f32).post_translate(dx as f32, dy as f32);
        let mut canvas = Pixmap::new(self.width, self.height).ok_or_else(|| anyhow::anyhow!("the video is too big to make"))?;
        let [_, r, g, b] = self.replay.paper.to_be_bytes();
        canvas.fill(Color::from_rgba8(r, g, b, 255));
        if let (Some(page), Some(picture)) = (&self.replay.page, &self.page) {
            let fit = Transform::from_scale((page.w / f64::from(picture.width())) as f32, (page.h / f64::from(picture.height())) as f32).post_concat(at);
            canvas.draw_pixmap(0, 0, picture.as_ref(), &PixmapPaint { quality: FilterQuality::Bilinear, ..PixmapPaint::default() }, fit, None);
        }
        self.ink(&mut canvas, t, at);
        Ok(canvas.take())
    }

    /// The pictures and strokes shown at `t`, as far as the pen has got.
    fn ink(&self, canvas: &mut tiny_skia::Pixmap, t: f64, at: tiny_skia::Transform) {
        for (shown, pixels) in self.replay.pictures.iter().zip(&self.pictures) {
            let Some(pixels) = pixels.as_ref().filter(|_| t >= shown.from && shown.until.is_none_or(|u| t < u)) else { continue };
            let p = &shown.picture;
            let fit = tiny_skia::Transform::from_scale((p.w / f64::from(pixels.width())) as f32, (p.h / f64::from(pixels.height())) as f32).post_translate(p.x as f32, p.y as f32).post_concat(at);
            canvas.draw_pixmap(0, 0, pixels.as_ref(), &tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Bilinear, ..tiny_skia::PixmapPaint::default() }, fit, None);
        }
        for under in [true, false] {
            for (s, whole) in self.replay.strokes.iter().zip(&self.whole).filter(|(s, _)| s.style.under == under && s.until.is_none_or(|u| t < u)) {
                let k = if s.duration <= 0.0 { if t >= s.delay { 1.0 } else { 0.0 } } else { ((t - s.delay) / s.duration).clamp(0.0, 1.0) };
                if k >= 1.0 {
                    crate::ink::fill_stroke(canvas, whole, s.style, at);
                } else if k > 0.0 {
                    crate::ink::fill_stroke(canvas, &outline(&s.inked, k as f32), s.style, at);
                }
            }
        }
    }

    /// The area of the board that has anything on it at `t`, if anything has.
    #[cfg_attr(not(test), allow(dead_code))] // Used by `Written`, kept for later.
    fn filled(&self, t: f64) -> Option<View> {
        let mut area: Option<[f64; 4]> = None;
        let mut add = |x0: f64, y0: f64, x1: f64, y1: f64| {
            area = Some(area.map_or([x0, y0, x1, y1], |a| [a[0].min(x0), a[1].min(y0), a[2].max(x1), a[3].max(y1)]));
        };
        if let Some(page) = &self.replay.page {
            add(0.0, 0.0, page.w, page.h);
        }
        for (s, b) in self.replay.strokes.iter().zip(&self.bounds) {
            if t >= s.delay && s.until.is_none_or(|u| t < u) {
                add(b[0], b[1], b[2], b[3]);
            }
        }
        for p in self.replay.pictures.iter().filter(|p| t >= p.from && p.until.is_none_or(|u| t < u)) {
            add(p.picture.x, p.picture.y, p.picture.x + p.picture.w, p.picture.y + p.picture.h);
        }
        area.map(|a| (a[0], a[1], a[2] - a[0], a[3] - a[1]))
    }
}

/// The replay as a GIF: each stroke in its time, written frame by frame,
/// then the whole board held a moment before it starts again. Kept for later: the GIF export is `live::gif`.
pub fn gif(replay: &Replay) -> anyhow::Result<Vec<u8>> {
    let end = replay.end;
    let frames_of = Frames::new(replay, GIF_SIDE)?;
    let (pw, ph) = (frames_of.width, frames_of.height);

    let mut bytes = vec![];
    {
        let mut encoder = gif::Encoder::new(&mut bytes, pw as u16, ph as u16, &[])?;
        encoder.set_repeat(gif::Repeat::Infinite)?;
        // Each frame is only what changed, laid over the frames before.
        let write = |encoder: &mut gif::Encoder<&mut Vec<u8>>, mut rgba: Vec<u8>, (left, top, w, h): (u32, u32, u32, u32), ms: u32| -> anyhow::Result<()> {
            let mut frame = gif::Frame::from_rgba_speed(w as u16, h as u16, &mut rgba, 10);
            (frame.left, frame.top) = (left as u16, top as u16);
            frame.delay = (ms / 10).min(u32::from(u16::MAX)) as u16;
            frame.dispose = gif::DisposalMethod::Keep;
            encoder.write_frame(&frame)?;
            Ok(())
        };
        let step = 1000.0 / GIF_FPS;
        let frames = (end / step).ceil() as usize + 1;
        let mut previous: Option<Vec<u8>> = None;
        let mut pending: Option<(Vec<u8>, (u32, u32, u32, u32), u32)> = None;
        for f in 0..frames {
            let pixels = frames_of.at(f as f64 * step);
            // Only what changed since the frame before is stored, over it; a frame with no change only
            // lengthens the one before.
            let changed = match &previous {
                None => Some((0, 0, pw, ph)),
                Some(before) => changed_area(before, &pixels, pw, ph),
            };
            match changed {
                None => pending.as_mut().expect("a first frame is always stored").2 += step as u32,
                Some(area) => {
                    if let Some((rgba, at, ms)) = pending.take() {
                        write(&mut encoder, rgba, at, ms)?;
                    }
                    let (left, top, cw, ch) = area;
                    let mut part = Vec::with_capacity((cw * ch * 4) as usize);
                    for y in top..top + ch {
                        let row = ((y * pw + left) * 4) as usize;
                        part.extend_from_slice(&pixels[row..row + (cw * 4) as usize]);
                    }
                    pending = Some((part, area, step as u32));
                }
            }
            previous = Some(pixels);
        }
        if let Some((rgba, at, ms)) = pending.take() {
            write(&mut encoder, rgba, at, ms.max(u32::from(GIF_HOLD_MS)))?;
        }
    }
    Ok(bytes)
}

/// The times, in ms, at which a replay's picture changes, as merged spans from first to last.
fn busy(replay: &Replay) -> Vec<(f64, f64)> {
    let mut spans: Vec<(f64, f64)> = vec![];
    for s in &replay.strokes {
        spans.push((s.delay, s.delay + s.duration));
        if let Some(u) = s.until {
            spans.push((u, u));
        }
    }
    for p in &replay.pictures {
        spans.push((p.from, p.from));
        if let Some(u) = p.until {
            spans.push((u, u));
        }
    }
    spans.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut merged: Vec<(f64, f64)> = vec![];
    for (a, b) in spans {
        match merged.last_mut() {
            Some(last) if a <= last.1 => last.1 = last.1.max(b),
            _ => merged.push((a, b)),
        }
    }
    merged
}

/// Whether anything changes after `from` up to and including `to`.
#[cfg_attr(not(test), allow(dead_code))] // Used by `Written`, kept for later.
fn changes(busy: &[(f64, f64)], from: f64, to: f64) -> bool {
    // The first span that has not ended by `from`.
    let i = busy.partition_point(|(_, end)| *end <= from);
    busy.get(i).is_some_and(|(start, _)| *start <= to)
}

/// The whole meeting in real time with each step's ink written out stroke by stroke, as the GIF writes a board:
/// `boards` replayed on the sound's clock (`timed` with each step's moment in the sound), the board in view at each
/// moment from `shown` (when the meeting turned to each board, in ms, in order).
///
/// Kept for a future feature: the videos with sound show the meeting as it happened instead (crates/export/src/live.rs),
/// and nothing calls this yet. It stays compiled and tested so it can be taken up again.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) struct Written<'a> {
    boards: &'a [Replay],
    drawn: Vec<Frames<'a>>,
    spans: Vec<Vec<(f64, f64)>>,
    shown: Vec<(f64, usize)>,
}

#[cfg_attr(not(test), allow(dead_code))]
impl<'a> Written<'a> {
    pub(crate) fn new(boards: &'a [Replay], shown: Vec<(f64, usize)>) -> anyhow::Result<Self> {
        let (w, h) = crate::live::LIVE_SIZE;
        let drawn = boards.iter().map(|r| Frames::fitted(r, w, h)).collect::<anyhow::Result<_>>()?;
        Ok(Self { boards, drawn, spans: boards.iter().map(busy).collect(), shown })
    }
}

impl crate::live::Scene for Written<'_> {
    fn board(&self, t: f64) -> usize {
        self.shown.iter().take_while(|(at, _)| *at <= t).last().or(self.shown.first()).map_or(0, |(_, b)| *b).min(self.boards.len().saturating_sub(1))
    }

    fn filled(&self, t: f64) -> Option<View> {
        let board = self.board(t);
        Some(self.drawn[board].filled(t).unwrap_or(self.boards[board].frame))
    }

    fn changes(&self, from: f64, to: f64) -> bool {
        changes(&self.spans[self.board(to)], from, to)
    }

    fn picture(&self, t: f64, view: View) -> anyhow::Result<Vec<u8>> {
        self.drawn[self.board(t)].seen(t, view)
    }

    fn last_change(&self) -> f64 {
        self.boards.iter().flat_map(|r| r.strokes.iter().map(|s| s.delay + s.duration)).fold(0.0, f64::max)
    }
}

/// The smallest rectangle holding every pixel that differs between two frames, if any does.
pub(crate) fn changed_area(a: &[u8], b: &[u8], w: u32, h: u32) -> Option<(u32, u32, u32, u32)> {
    let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0, 0);
    for y in 0..h {
        let row = (y * w * 4) as usize..((y + 1) * w * 4) as usize;
        if a[row.clone()] == b[row.clone()] {
            continue;
        }
        for x in 0..w {
            let i = ((y * w + x) * 4) as usize;
            if a[i..i + 4] != b[i..i + 4] {
                (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
            }
        }
    }
    (x0 <= x1).then(|| (x0, y0, x1 - x0 + 1, y1 - y0 + 1))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    /// A board built over four steps, the last putting a row under the first item, above the second.
    fn page_with_an_insert() -> replay_page::Page {
        let mut g = Graph::default();
        let mut steps = vec![];
        for (i, ops) in ["T 「Release checklist」", "L n1 「Load testing」", "L n1 「Release notes」", "L n2 「Before launch」\nM n2 星标"].iter().enumerate() {
            let before = g.clone();
            g.apply(&alcyo_board::graph::parse_ops(ops));
            let d = alcyo_board::steps::diff(&before, &g).unwrap();
            steps.push(serde_json::json!({ "d": d, "t": i as f64 * 1000.0 }));
        }
        replay_page::Page { graph: g, memory: Value::Null, steps, image: None, sources: Default::default() }
    }

    #[test]
    fn the_replay_lays_out_each_step_and_moves_what_an_insert_pushes_down() {
        let mut glyphs = Glyphs::from_checkout(std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))).unwrap();
        let page = page_with_an_insert();
        let replay = replay(&page, &mut glyphs);
        // "Release notes" sat right under "Load testing" until a row went in between: it moves down at once,
        // without being written again.
        assert!(replay.strokes.iter().any(|s| s.until.is_some()), "nothing moved");
        let moved: Vec<&Played> = replay.strokes.iter().filter(|s| s.until.is_none() && s.duration == 0.0 && !s.style.under).collect();
        assert!(!moved.is_empty(), "what moved was written again");
        // Everything still on the board at the end is written by then.
        assert!(replay.strokes.iter().filter(|s| s.until.is_none()).all(|s| s.delay + s.duration <= replay.end));
        assert!(replay.end <= TOTAL);
    }

    #[test]
    fn the_gif_writes_the_board_out_and_holds_it() {
        use image::AnimationDecoder;
        let mut glyphs = Glyphs::from_checkout(std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))).unwrap();
        let page = page_with_an_insert();
        let bytes = gif(&replay(&page, &mut glyphs)).unwrap();
        let frames: Vec<image::Frame> = image::codecs::gif::GifDecoder::new(std::io::Cursor::new(&bytes)).unwrap().into_frames().collect_frames().unwrap();
        assert!(frames.len() > 5, "{} frames", frames.len());
        let ink = |f: &image::Frame| f.buffer().pixels().filter(|p| p.0[0] < 128).count();
        assert!(ink(&frames[0]) < ink(frames.last().unwrap()), "the first frame has less ink than the last");
        let (hold, _) = frames.last().unwrap().delay().numer_denom_ms();
        assert_eq!(hold, u32::from(GIF_HOLD_MS));
    }

    /// The stroke-by-stroke real-time video kept for later still writes the board out a little at a time.
    #[test]
    fn the_written_out_video_writes_strokes_gradually() {
        use crate::live::Scene;
        let mut glyphs = Glyphs::from_checkout(std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))).unwrap();
        let page = page_with_an_insert();
        let starts: Vec<f64> = (0..=page.steps.len()).map(|i| 1000.0 + i as f64 * 2000.0).collect();
        let boards = vec![timed(&page, &mut glyphs, Some(&starts))];
        let scene = Written::new(&boards, vec![(0.0, 0)]).unwrap();
        let plan = crate::live::plan(&scene, 0.0);
        assert!(plan.end >= scene.last_change());
        let first = boards[0].strokes.iter().find(|s| s.duration > 0.0).unwrap();
        let view = scene.filled(plan.end).unwrap();
        let ink = |t: f64| scene.picture(t, view).unwrap().chunks(4).filter(|p| p[0] < 128).count();
        assert!(ink(first.delay + first.duration / 2.0) < ink(first.delay + first.duration), "a stroke is written out, not shown at once");
    }
}
