//! Layout -> pen strokes, ported from src/ink/compose.ts and src/board/labels.ts.
//! The pointing highlight is left out of the spike.

use crate::board_layout::{Layout, Rect, Row, FONT, TITLE};
use crate::glyphs::{Glyphs, Pt, Stroke};
use crate::graph::{Annotation, Graph, Kind, Node};
use crate::icons;
use crate::pen::{
    around, arrow, circle_mark, filled, hand, hand_pressured, ink, line, marker, place, place_whole, rough_box, star, strike, Inked, Rng,
};
use crate::spans::{rotate_point, SpanBox};

const WEIGHT: f32 = 0.65;
const ENGLISH_WEIGHT: f32 = 1.0;
/// The fine line a quick hand leaves between the end of one stroke and the start of the next.
const THREAD_WEIGHT: f32 = WEIGHT * 0.45;
/// Joined-up letters are small and looped; a full English pen fills their loops in.
const CURSIVE_WEIGHT: f32 = ENGLISH_WEIGHT * 0.7;
/// From this messiness on, small English letters are written joined up.
pub const CURSIVE_AT: f32 = 0.7;
const LABEL_PAD: f32 = 3.0;

#[derive(Clone, Copy, PartialEq)]
pub struct Style {
    pub rgb: u32,
    pub alpha: f32,
    pub under: bool,
}

const INK: u32 = 0x1e_1e_1e;
const RED: u32 = 0xe0_31_31;
const BLUE: u32 = 0x19_71_c2;
const HIGHLIGHT: u32 = 0xff_e0_66;
const MARKER_ALPHA: f32 = 0.5;
/// The ink of white paper and black ink: true black, where the board's usual black is a marker's soft one.
pub const MONO_INK: u32 = 0x00_00_00;
/// The soft grey band under a saved person's name on the board.
const NAME_TINT: u32 = 0x8c_8c_9a;
const NAME_ALPHA: f32 = 0.28;
/// The pencil grey of an option's dashed box, quieter than the ink.
const OPTION: u32 = 0x8a_8f_96;

/// Saved people's names, marked with a soft band wherever the board writes them.
static MARKED_NAMES: std::sync::RwLock<Vec<String>> = std::sync::RwLock::new(Vec::new());

/// Mark these names on the board from now on (the people saved on this device).
pub fn set_marked_names(names: &[String]) {
    let mut names: Vec<String> = names.iter().filter(|n| !n.trim().is_empty()).cloned().collect();
    // The longest first, so "Maya Chen" is marked rather than "Maya" inside it.
    names.sort_by_key(|n| std::cmp::Reverse(n.chars().count()));
    if let Ok(mut marked) = MARKED_NAMES.write() {
        *marked = names;
    }
}

/// Where the marked names are in a line of text: byte ranges, not overlapping.
fn named_spans(text: &str) -> Vec<(usize, usize)> {
    let Ok(names) = MARKED_NAMES.read() else { return vec![] };
    let mut spans: Vec<(usize, usize)> = vec![];
    for name in names.iter() {
        for (at, _) in text.match_indices(name.as_str()) {
            let end = at + name.len();
            if spans.iter().all(|&(a, b)| end <= a || at >= b) {
                spans.push((at, end));
            }
        }
    }
    spans.sort_unstable();
    spans
}
pub const PAPER: u32 = 0xfb_fb_f9;

pub struct Line {
    pub points: Vec<Pt>,
    pub width: f32,
    pub wobble: f32,
    pub style: Style,
    /// Drawn with a highlighter rather than a pen.
    pub flat: bool,
    /// Drawn by a hand on the board rather than written by the app's pen: kept exactly as it was drawn
    /// (`crate::pen::hand`), and put down at once rather than written out again.
    pub hand: bool,
    /// A font's character (crate::hands): `points` is its outline, closed, filled as it is (`crate::pen::filled`).
    pub filled: bool,
    /// Per-point pressure weights (same length as `points`) for Apple Pencil pressure & nib taper.
    pub pressures: Vec<f32>,
}

/// What the writer puts down: a line for the pen at a weight (times the pen's width), or a font's character, its
/// outline filled.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Nib {
    Pen(f32),
    Fill,
}

impl Line {
    pub fn inked(&self, r: &mut Rng) -> Inked {
        if self.filled {
            filled(&self.points, self.width)
        } else if self.hand {
            if !self.flat && !self.pressures.is_empty() && self.pressures.len() == self.points.len() {
                hand_pressured(&self.points, &self.pressures, self.width, false)
            } else {
                hand(&self.points, self.width, self.flat)
            }
        } else if self.flat {
            marker(&self.points, self.width, self.wobble, r)
        } else {
            ink(&self.points, self.width, self.wobble, r)
        }
    }
}

/// One drawable thing. A key that survives a new layout keeps its ink on the board.
pub struct Piece {
    pub key: String,
    pub seed: String,
    pub lines: Vec<Line>,
}

fn dist(a: Pt, b: Pt) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn length(s: &Stroke) -> f32 {
    s.windows(2).map(|w| dist(w[0], w[1])).sum()
}

/// A line of text written as the board writes a label of this size, in its ink: for a sample sheet.
pub fn handwriting(glyphs: &mut Glyphs, text: &str, x: f32, y: f32, size: f32, seed: &str) -> Vec<Line> {
    let mut canvas = Canvas { glyphs, pieces: vec![] };
    let shapes = canvas.write(text, x, y, size, seed);
    canvas.add_written(seed.to_string(), INK, 1.0, false, shapes, pen_for(size));
    canvas.pieces.pop().map(|p| p.lines).unwrap_or_default()
}

fn pen_for(size: f32) -> f32 {
    (size * 0.1).max(1.8)
}

fn color_of(n: Option<&Node>, fallback: u32) -> u32 {
    match n.map(|n| n.kind) {
        Some(Kind::Question) => RED,
        Some(Kind::Note) => BLUE,
        _ => fallback,
    }
}

fn alpha(n: Option<&Node>) -> f32 {
    if n.is_some_and(|n| n.marks.iter().any(|m| m == "划掉")) {
        0.55
    } else {
        1.0
    }
}

#[derive(Clone, Copy)]
struct Area {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

fn area(b: &Rect) -> Area {
    Area {
        x: b.x as f32,
        y: b.y as f32,
        w: b.w as f32,
        h: b.h as f32,
    }
}

fn hits_segment(r: Area, a: Pt, b: Pt) -> bool {
    let n = ((b[0] - a[0]).hypot(b[1] - a[1]) / 4.0).ceil().max(1.0) as usize;
    (0..=n).any(|i| {
        let t = i as f32 / n as f32;
        let (x, y) = (a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t);
        x > r.x - LABEL_PAD
            && x < r.x + r.w + LABEL_PAD
            && y > r.y - LABEL_PAD
            && y < r.y + r.h + LABEL_PAD
    })
}

fn hits_line(r: Area, points: &[Pt]) -> bool {
    points.windows(2).any(|s| hits_segment(r, s[0], s[1]))
}

fn hits_rect(r: Area, o: Area) -> bool {
    r.x < o.x + o.w && o.x < r.x + r.w && r.y < o.y + o.h && o.y < r.y + r.h
}

/// Room left between a label and what it keeps clear of.
const LABEL_ROOM: f32 = 4.0;
/// The space between the lines of a label that had to be broken.
const LABEL_LEADING: f32 = 5.0;
/// A label with no clear spot is tried again this much smaller, kept this close to what it keeps clear of, and no
/// smaller than this.
const SMALL_LABEL: f32 = 0.82;
const SMALL_ROOM: f32 = 2.0;
const SMALLEST_LABEL: f32 = 11.0;

/// The size a label with no clear spot is tried again at: 13 for 16.
fn smaller(size: f32) -> f32 {
    (size * SMALL_LABEL).round().max(SMALLEST_LABEL.min(size))
}

/// Where a label goes, and its lines: on one line if there is a clear spot for it, otherwise broken into
/// two or three shorter lines, which fit where one long line would run into something. With no clear spot, the
/// first of one or two lines that is at least off other writing, else the first. A `small` label (tried again
/// smaller) is kept closer: 2 from writing and boxes, from 4 off its line first, and in two lines when that is
/// half of it and a character more, so a closing bracket kept with its word does not make a third.
fn place_label(
    points: &[Pt],
    label: &str,
    size: f32,
    blocks: &[Area],
    lines: &[Vec<Pt>],
    prefer: &[Pt],
    small: bool,
) -> (Area, Vec<String>, bool) {
    let total = crate::board_layout::text_width(label, f64::from(size));
    let (room, gaps): (f32, &[f32]) = if small { (SMALL_ROOM, &[4.0, 8.0, 20.0, 34.0]) } else { (LABEL_ROOM, &[8.0, 20.0, 34.0]) };
    let mut first = None;
    let mut off_writing = None;
    for count in 1..=3 {
        let broken = if count == 1 {
            vec![label.to_string()]
        } else {
            let wide = match (small, count) {
                (true, 2) => (total / 2.0).max(f64::from(size)) + f64::from(size),
                _ => (total / count as f64).max(f64::from(size) * 2.0) * 1.05,
            };
            crate::board_layout::wrap(label, f64::from(size), wide)
        };
        if count > 1 && broken.len() < 2 {
            break;
        }
        let w = broken
            .iter()
            .map(|l| crate::board_layout::text_width(l, f64::from(size)) as f32)
            .fold(0.0, f32::max);
        let h = broken.len() as f32 * (size + LABEL_LEADING) - LABEL_LEADING;
        let (spot, clear, off) = label_spot(points, w, h, blocks, lines, prefer, room, gaps);
        if clear {
            return (spot, broken, true);
        }
        if off && broken.len() <= 2 && off_writing.is_none() {
            off_writing = Some((spot, broken.clone()));
        }
        first.get_or_insert((spot, broken));
    }
    let (spot, broken) = off_writing.or(first).expect("one attempt at least");
    (spot, broken, false)
}

/// Along the longest segments first, `gaps` off it, the first place clear of text, boxes and every line, kept `room`
/// from text and boxes. With none, the first clear of text and boxes at least, then the first: whether it is clear, and off text.
fn label_spot(
    points: &[Pt],
    w: f32,
    h: f32,
    blocks: &[Area],
    lines: &[Vec<Pt>],
    prefer: &[Pt],
    room: f32,
    gaps: &[f32],
) -> (Area, bool, bool) {
    let mut cands: Vec<Pt> = prefer.to_vec();
    let mut segs: Vec<(Pt, Pt)> = points.windows(2).map(|s| (s[0], s[1])).collect();
    segs.sort_by(|s, t| {
        (t.1[0] - t.0[0])
            .hypot(t.1[1] - t.0[1])
            .total_cmp(&(s.1[0] - s.0[0]).hypot(s.1[1] - s.0[1]))
    });
    // Close to the line first, then further out, as someone writing would look for room.
    for &gap in gaps {
        for (a, b) in &segs {
            let flat = (b[1] - a[1]).abs() <= (b[0] - a[0]).abs();
            for t in [0.5, 0.3, 0.7, 0.15, 0.85] {
                let (mx, my) = (a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t);
                let (above, below) = ([mx - w / 2.0, my - h - gap], [mx - w / 2.0, my + gap]);
                let (right, left) = ([mx + gap, my - h / 2.0], [mx - w - gap, my - h / 2.0]);
                // A slanting line has room off to either side as well.
                cands.extend(if flat {
                    [above, below, right, left]
                } else {
                    [right, left, above, below]
                });
            }
        }
    }
    let off = |p: &&Pt| {
        let roomy = Area {
            x: p[0] - room,
            y: p[1] - room,
            w: w + 2.0 * room,
            h: h + 2.0 * room,
        };
        !blocks.iter().any(|b| hits_rect(roomy, *b))
    };
    let free = |p: &&Pt| off(p) && !lines.iter().any(|l| hits_line(Area { x: p[0], y: p[1], w, h }, l));
    let hit = cands.iter().find(free).copied();
    let aside = hit.or_else(|| cands.iter().find(off).copied());
    let at = aside.or_else(|| cands.first().copied()).unwrap_or(points[0]);
    (
        Area {
            x: at[0],
            y: at[1],
            w,
            h,
        },
        hit.is_some(),
        aside.is_some(),
    )
}

/// Everything on the board that a connection shouldn't run over, with what it belongs to.
fn text_areas(l: &Layout) -> Vec<(String, Area)> {
    let mut out: Vec<(String, Area)> = l
        .targets()
        .iter()
        .map(|t| (t.id.clone(), area(t)))
        .collect();
    out.extend(l.regions.iter().filter_map(|r| {
        let (id, title) = (r.head.as_ref()?, r.title.as_ref()?);
        Some((
            id.clone(),
            Area {
                x: (r.rect.x + title.x) as f32,
                y: r.rect.y as f32,
                w: title.w as f32,
                h: TITLE as f32 + 14.0,
            },
        ))
    }));
    out
}

/// A curved connection, with what its label is placed from.
struct Bow {
    curve: Vec<Pt>,
    mid: Pt,
    p0: Pt,
    p1: Pt,
}

fn bow(p0: Pt, p1: Pt, bend: f32) -> Bow {
    let len = (p1[0] - p0[0]).hypot(p1[1] - p0[1]).max(1.0);
    let amount = bend.signum() * (len * bend.abs()).min(50.0 / 0.15 * bend.abs());
    let mid = [
        (p0[0] + p1[0]) / 2.0 - (p1[1] - p0[1]) / len * amount,
        (p0[1] + p1[1]) / 2.0 + (p1[0] - p0[0]) / len * amount,
    ];
    let curve = (0..=16)
        .map(|i| {
            let t = i as f32 / 16.0;
            let u = 1.0 - t;
            [
                u * u * p0[0] + 2.0 * u * t * mid[0] + t * t * p1[0],
                u * u * p0[1] + 2.0 * u * t * mid[1] + t * t * p1[1],
            ]
        })
        .collect();
    Bow { curve, mid, p0, p1 }
}

/// What a route costs: how much text it runs over, then how much of other lines it lies along.
fn route_cost(
    curve: &[Pt],
    from: &str,
    to: &str,
    text: &[(String, Area)],
    lines: &[Vec<Pt>],
) -> (usize, usize) {
    let over_text = curve
        .windows(2)
        .filter(|s| {
            text.iter()
                .any(|(id, a)| id != from && id != to && hits_segment(*a, s[0], s[1]))
        })
        .count();
    let along = curve
        .iter()
        .filter(|p| {
            lines
                .iter()
                .flatten()
                .any(|q| (p[0] - q[0]).hypot(p[1] - q[1]) < 8.0)
        })
        .count();
    (over_text, along)
}

/// How far each of two opposite connections keeps to its own side, and how little it curves. Bowed
/// from the same two points they would close into a sliver with their arrowheads on top of each other.
const TWO_WAY_SIDE: f32 = 13.0;
const TWO_WAY_BEND: f32 = 0.03;

/// The straight way between two things, moved to its own side: its right as it travels, so that the
/// opposite connection, travelling the other way, takes the other side by itself.
fn to_one_side(p0: Pt, p1: Pt) -> (Pt, Pt) {
    let len = (p1[0] - p0[0]).hypot(p1[1] - p0[1]).max(1.0);
    let (nx, ny) = (
        -(p1[1] - p0[1]) / len * TWO_WAY_SIDE,
        (p1[0] - p0[0]) / len * TWO_WAY_SIDE,
    );
    ([p0[0] + nx, p0[1] + ny], [p1[0] + nx, p1[1] + ny])
}

/// A hand draws a connection around what is written: the plain bow if that is clear, which also keeps
/// a board from rearranging itself, or otherwise the clearest of other sides and curves.
fn clear_bow(
    a: &Rect,
    b: &Rect,
    from: &str,
    to: &str,
    two_way: bool,
    text: &[(String, Area)],
    lines: &[Vec<Pt>],
) -> Bow {
    const BENDS: [f32; 6] = [0.15, -0.15, 0.3, -0.3, 0.5, -0.5];
    let (a, b) = (area(a), area(b));
    let (ca, cb) = (
        [a.x + a.w / 2.0, a.y + a.h / 2.0],
        [b.x + b.w / 2.0, b.y + b.h / 2.0],
    );
    let (start, end) = (edge_point(a, ca, cb), edge_point(b, cb, ca));
    let plain = if two_way {
        let (p0, p1) = to_one_side(start, end);
        bow(p0, p1, TWO_WAY_BEND)
    } else {
        bow(start, end, BENDS[0])
    };
    let mut best_cost = route_cost(&plain.curve, from, to, text, lines);
    if best_cost == (0, 0) {
        return plain;
    }
    let sides = |r: Area, c: Pt, toward: Pt| {
        let (dx, dy) = (r.w / 2.0 + 12.0, r.h / 2.0 + 12.0);
        [
            edge_point(r, c, toward),
            [c[0] + dx, c[1]],
            [c[0] - dx, c[1]],
            [c[0], c[1] - dy],
            [c[0], c[1] + dy],
        ]
    };
    let mut best = plain;
    for p0 in sides(a, ca, cb) {
        for p1 in sides(b, cb, ca) {
            for bend in BENDS {
                let candidate = bow(p0, p1, bend);
                let cost = route_cost(&candidate.curve, from, to, text, lines);
                if cost < best_cost {
                    (best, best_cost) = (candidate, cost);
                }
            }
        }
    }
    best
}

fn edge_point(b: Area, c: Pt, p: Pt) -> Pt {
    let (hw, hh) = (b.w / 2.0 + 12.0, b.h / 2.0 + 12.0);
    let (dx, dy) = (p[0] - c[0], p[1] - c[1]);
    if dx == 0.0 && dy == 0.0 {
        return c;
    }
    let tx = if dx == 0.0 {
        f32::INFINITY
    } else {
        hw / dx.abs()
    };
    let ty = if dy == 0.0 {
        f32::INFINITY
    } else {
        hh / dy.abs()
    };
    let t = tx.min(ty).min(1.0);
    [c[0] + dx * t, c[1] + dy * t]
}

struct Canvas<'a> {
    glyphs: &'a mut Glyphs,
    pieces: Vec<Piece>,
}

impl Canvas<'_> {
    /// `size` is the pen size; each shape has its weight, a share of it.
    fn add(
        &mut self,
        key: String,
        rgb: u32,
        opacity: f32,
        under: bool,
        shapes: Vec<(Vec<Pt>, f32)>,
        size: f32,
    ) {
        self.add_written(key, rgb, opacity, under, shapes.into_iter().map(|(points, weight)| (points, Nib::Pen(weight))).collect(), size);
    }

    /// [`add`](Self::add) for what the writer put down, a font's characters among it.
    fn add_written(&mut self, key: String, rgb: u32, opacity: f32, under: bool, shapes: Vec<(Vec<Pt>, Nib)>, size: f32) {
        // White paper and black ink: whatever the board writes by itself is black. Its shapes (rings,
        // underlines, strikes, stars, arrows, boxes) say what the colours said; struck words stay faded.
        let (rgb, opacity) = if self.glyphs.mono() { (MONO_INK, if opacity < 0.6 { opacity } else { 1.0 }) } else { (rgb, opacity) };
        let style = Style {
            rgb,
            alpha: opacity,
            under,
        };
        let messy = self.glyphs.messy();
        let lines: Vec<Line> = shapes
            .into_iter()
            .map(|(points, nib)| match nib {
                Nib::Pen(weight) => Line { points, width: size * weight, wobble: size * (0.12 + 0.5 * messy), style, flat: false, hand: false, filled: false, pressures: vec![] },
                Nib::Fill => Line { points, width: size * WEIGHT, wobble: 0.0, style, flat: false, hand: false, filled: true, pressures: vec![] },
            })
            .collect();
        // The position is in the key: ink that has to move is redrawn in its new place.
        let at = lines
            .first()
            .and_then(|l| l.points.first())
            .copied()
            .unwrap_or([0.0, 0.0]);
        let full = format!("{key}@{:.0},{:.0}", at[0], at[1]);
        self.pieces.push(Piece {
            key: full,
            seed: key,
            lines,
        });
    }

    /// [`add`](Self::add) for a shape laid out from a box or a route (a flow box, a group's box, an arrow): its key
    /// also holds a digest of all its points, so a box drawn wider, taller or narrower again from the same corner, or
    /// an arrow whose route bends elsewhere between the same ends, is new ink rather than the old kept under the old
    /// key. These have a few dozen points; writing is keyed as before. The seed is the same as from `add`.
    fn add_shaped(&mut self, key: String, rgb: u32, opacity: f32, under: bool, shapes: Vec<(Vec<Pt>, f32)>, size: f32) {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        for (points, _) in &shapes {
            points.len().hash(&mut h);
            for p in points {
                ((p[0] * 2.0).round() as i32, (p[1] * 2.0).round() as i32).hash(&mut h);
            }
        }
        self.add(key, rgb, opacity, under, shapes, size);
        if let Some(piece) = self.pieces.last_mut() {
            piece.key.push_str(&format!("#{:016x}", h.finish()));
        }
    }

    /// One pass of a highlighter along a line of text, as tall as the letters and running a little past them.
    fn marker(&mut self, key: String, x0: f32, x1: f32, y: f32, height: f32, opacity: f32) {
        self.band(key, x0, x1, y, height, HIGHLIGHT, MARKER_ALPHA * opacity);
    }

    /// A flat band of colour under a stretch of text, as a highlighter draws it.
    #[allow(clippy::too_many_arguments)]
    fn band(&mut self, key: String, x0: f32, x1: f32, y: f32, height: f32, rgb: u32, alpha: f32) {
        let mut r = Rng::new(&key);
        let (start, end) = (x0 - 2.0 - r.next() * 3.0, x1 + 2.0 + r.next() * 4.0);
        let drift = (r.next() - 0.5) * height * 0.12;
        if self.glyphs.mono() {
            // No colour under the words on white paper: a black line just under them says the same, firm for a
            // highlight and fine for a name, so nothing covers the writing.
            let width = if rgb == NAME_TINT { (height * 0.035).max(1.0) } else { (height * 0.08).max(2.0) };
            let under = y + height + 3.0;
            let points = line([start, under - drift * 0.2], [end, under + drift * 0.2], &mut r, 0.004);
            let at = points[0];
            let style = Style { rgb: MONO_INK, alpha: 1.0, under: false };
            self.pieces.push(Piece {
                key: format!("{key}@{:.0},{:.0}", at[0], at[1]),
                seed: key,
                lines: vec![Line { points, width, wobble: width * 0.25, style, flat: false, hand: false, filled: false, pressures: vec![] }],
            });
            return;
        }
        let points = line(
            [start, y + height * 0.55 - drift],
            [end, y + height * 0.55 + drift],
            &mut r,
            0.002,
        );
        let style = Style {
            rgb,
            alpha,
            under: true,
        };
        let at = points[0];
        let lines = vec![Line {
            points,
            width: height * 0.95,
            wobble: height * 0.012,
            style,
            flat: true,
            hand: false,
            filled: false,
            pressures: vec![],
        }];
        self.pieces.push(Piece {
            key: format!("{key}@{:.0},{:.0}", at[0], at[1]),
            seed: key,
            lines,
        });
    }

    /// A line of text in the hand's strokes, each with its weight, or a font's characters to fill.
    fn write(&mut self, text: &str, x: f32, y: f32, size: f32, seed: &str) -> Vec<(Vec<Pt>, Nib)> {
        self.write_noting(text, x, y, size, seed, None)
    }

    /// As `write`, and when asked, noting where the pen is before each character and after the last, as it really
    /// went (a character it has no strokes for still moves it on), so what is drawn over a stretch is there.
    fn write_noting(&mut self, text: &str, x: f32, y: f32, size: f32, seed: &str, mut at: Option<&mut Vec<f32>>) -> Vec<(Vec<Pt>, Nib)> {
        let messy = self.glyphs.messy();
        let mut r = Rng::new(seed);
        let mut out = vec![];
        let mut cx = x;
        // Where the last joined-up letter of a word left off, for the next to join.
        let mut joins: Option<Pt> = None;
        for ch in text.chars() {
            if let Some(at) = at.as_deref_mut() {
                at.push(cx);
            }
            // A hurried hand joins small letters up; capitals stay printed, as in most hands, and are read
            // more easily on a board. Not in a font chosen for them: it is written as it is.
            let script = messy >= CURSIVE_AT && ch.is_ascii_lowercase() && self.glyphs.latin_face().is_none();
            let glyph = if script { self.glyphs.cursive(ch) } else { self.glyphs.get(ch) };
            let Some(g) = glyph else {
                cx += size * 0.6;
                joins = None;
                continue;
            };
            // The printed English letters are already uneven; more on top pulls apart where strokes meet.
            // Joined-up letters are hurried already, and small: half as much again keeps them legible.
            // Korean is a few plain strokes to a letter, and which way each leans is what tells ㄴ from ㅅ:
            // shaken as hard as a Chinese character, 니 stops being read.
            let korean = matches!(ch as u32, 0x3131..=0x318E | 0xAC00..=0xD7A3);
            let shaken = if script || korean { messy * 0.5 } else if g.latin { messy * 0.2 } else { messy };
            // A font's character is placed whole, and is nothing a thread or a joined-up letter runs to or from.
            if g.filled {
                out.extend(place_whole(&g.strokes, cx, y, size, &mut r, shaken).into_iter().map(|outline| (outline, Nib::Fill)));
                joins = None;
                if g.latin {
                    cx += g.advance * size * (0.94 - 0.06 * messy + r.next() * (0.04 + 0.10 * messy));
                } else {
                    cx += g.advance * size * (0.96 - 0.1 * messy + r.next() * (0.06 + 0.20 * messy)) + size * 0.03;
                }
                continue;
            }
            let placed = place(&g.strokes, cx, y, size, &mut r, shaken);
            if let (Some(end), Some(start)) = (joins, placed.first().and_then(|s| s.first())) {
                if dist(end, *start) < size * 0.7 {
                    out.push((vec![end, *start], Nib::Pen(CURSIVE_WEIGHT)));
                }
            }
            let han = matches!(ch as u32, 0x3400..=0x9FFF);
            for (i, s) in placed.iter().enumerate() {
                out.push((s.clone(), Nib::Pen(if script { CURSIVE_WEIGHT } else if g.latin { ENGLISH_WEIGHT } else { WEIGHT })));
                // A quick hand carries the pen from one stroke's end to the next stroke's start with a
                // fine thread, more often the messier it is.
                let Some(next) = placed.get(i + 1) else { continue };
                if han && messy > 0.5 && r.next() < (messy - 0.5) * 1.4 {
                    let (a, b) = (s[s.len() - 1], next[0]);
                    if dist(a, b) < size * 0.4 {
                        let mid = [(a[0] + b[0]) / 2.0 + (r.next() - 0.5) * size * 0.1, (a[1] + b[1]) / 2.0];
                        out.push((vec![a, mid, b], Nib::Pen(THREAD_WEIGHT)));
                    }
                }
            }
            // A dot is not where the hand goes on from.
            joins = if script { placed.iter().rev().find(|s| length(s) > size * 0.15).and_then(|s| s.last()).copied() } else { None };
            // A messier hand writes closer, and less evenly.
            cx += g.advance * size * (0.96 - 0.1 * messy + r.next() * (0.08 + 0.22 * messy)) + size * 0.04;
        }
        if let Some(at) = at {
            at.push(cx);
        }
        out
    }

    #[allow(clippy::too_many_arguments)]
    fn text(
        &mut self,
        n: Option<&Node>,
        id: &str,
        s: &str,
        x: f32,
        y: f32,
        size: f32,
        rgb: u32,
        w: f32,
        opacity: Option<f32>,
    ) {
        let key = format!("{id}|{s}");
        let opacity = opacity.unwrap_or_else(|| alpha(n));
        if n.is_some_and(|n| n.marks.iter().any(|m| m == "高亮")) {
            self.marker(format!("{key}|h"), x, x + w, y, size, 1.0);
        }
        for (a, b) in named_spans(s) {
            let x0 = x + crate::board_layout::text_width(&s[..a], f64::from(size)) as f32;
            let x1 = x + crate::board_layout::text_width(&s[..b], f64::from(size)) as f32;
            self.band(format!("{key}|name{a}"), x0, x1, y, size, NAME_TINT, NAME_ALPHA * opacity);
        }
        // A formula's box and revision (crate::formula), drawn over the words where they are written: only then is
        // where the pen went noted.
        let drawn_over = n.filter(|n| n.kind == Kind::Formula).and_then(|n| crate::formula::parse(&n.label)).filter(|m| !m.spans.is_empty());
        let mut pen_at = drawn_over.as_ref().map(|_| Vec::with_capacity(s.chars().count() + 1));
        let shapes = self.write_noting(s, x, y, size, &key, pen_at.as_mut());
        self.add_written(key.clone(), rgb, opacity, false, shapes, pen_for(size));
        let Some(n) = n else { return };
        if let (Some(m), Some(pen_at)) = (drawn_over, pen_at) {
            let at = s.find(&m.text).unwrap_or(s.len());
            let mut r = Rng::new(&format!("{key}f"));
            // Where the pen really was at each end of the stretch, not where a measure puts it.
            let pen_x = |byte: usize| pen_at.get(s[..byte].chars().count()).copied().unwrap_or(x);
            for (a, b, deco) in m.spans.iter().filter(|_| at < s.len()) {
                let (x0, x1) = (pen_x(at + a), pen_x(at + b));
                let shapes: Vec<Stroke> = match deco {
                    crate::formula::Deco::Struck => strike(x0, y + size * 0.6, x1 - x0, &mut r),
                    crate::formula::Deco::Boxed => {
                        let (top, bottom) = (y - 3.0, y + size + 4.0);
                        vec![
                            line([x0, top], [x1, top], &mut r, 0.02),
                            line([x1, top], [x1, bottom], &mut r, 0.02),
                            line([x1, bottom], [x0, bottom], &mut r, 0.02),
                            line([x0, bottom], [x0, top], &mut r, 0.02),
                        ]
                    }
                };
                self.add(format!("{key}|f{a}"), rgb, opacity, false, shapes.into_iter().map(|s| (s, WEIGHT)).collect(), pen_for(size));
            }
        }
        let mut r = Rng::new(&format!("{key}m"));
        let plain = |v: Vec<Vec<Pt>>| v.into_iter().map(|s| (s, WEIGHT)).collect::<Vec<_>>();
        for mark in &n.marks {
            match mark.as_str() {
                "划掉" => {
                    let shapes = plain(strike(x, y + size * 0.6, w, &mut r));
                    self.add(
                        format!("{key}|x"),
                        INK,
                        1.0,
                        false,
                        shapes,
                        pen_for(size) * 1.1,
                    );
                }
                "下划线" => {
                    let shapes = plain(vec![line(
                        [x - 2.0, y + size + 7.0],
                        [x + w + 6.0, y + size + 5.0],
                        &mut r,
                        0.02,
                    )]);
                    self.add(format!("{key}|u"), RED, 1.0, false, shapes, pen_for(size));
                }
                "圈出" => {
                    let shapes = plain(vec![circle_mark(
                        x + w / 2.0,
                        y + size / 2.0,
                        w / 2.0 + 18.0,
                        size / 2.0 + 14.0,
                        &mut r,
                    )]);
                    self.add(format!("{key}|o"), RED, 1.0, false, shapes, pen_for(size));
                }
                "星标" => {
                    // A drawn star just after the words, a little taller than them,
                    // outside the ring when they are circled too.
                    let ring = if n.marks.iter().any(|m| m == "圈出") { 18.0 } else { 0.0 };
                    let shapes = plain(vec![star(
                        x + w + ring + size * 0.95,
                        y + size * 0.48,
                        size * 0.62,
                        &mut r,
                    )]);
                    self.add(format!("{key}|s"), RED, 1.0, false, shapes, pen_for(size));
                }
                _ => {}
            }
        }
        self.captions(n, &key, x, y, size, w);
    }

    /// What the speaker said of each mark, in the mark's red beside it: above a ring, after a
    /// strike, a star or an underline.
    fn captions(&mut self, n: &Node, key: &str, x: f32, y: f32, size: f32, w: f32) {
        // As large as a note, so it reads beside what it is about.
        let small = (size * 0.85).max(crate::board_layout::NOTE as f32);
        let ring = if n.marks.iter().any(|m| m == "圈出") { 18.0 } else { 0.0 };
        for mark in &n.marks {
            let Some(caption) = n.caption(mark) else { continue };
            let (cx, cy) = match mark.as_str() {
                // Above the ring, over the middle of what it goes round.
                "圈出" => (x + (w - crate::board_layout::text_width(caption, f64::from(small)) as f32) / 2.0, y - small - 20.0),
                "星标" => (x + w + ring + size * 1.8, y + (size - small) / 2.0),
                _ => (x + w + ring + 12.0, y + (size - small) / 2.0),
            };
            self.text(None, &format!("{key}|cap{mark}"), caption, cx, cy, small, RED, 0.0, Some(1.0));
        }
    }

    fn highlight(&mut self, key: String, boxes: &[[f32; 4]], opacity: f32) {
        for (i, b) in boxes.iter().enumerate() {
            self.marker(
                format!("{key}|h{i}"),
                b[0],
                b[0] + b[2],
                b[1],
                b[3],
                opacity,
            );
        }
    }

    /// Imported text is on the page already, so only what was marked on it is drawn.
    fn page_marks(&mut self, g: &Graph, l: &Layout) {
        let plain = |v: Vec<Vec<Pt>>| v.into_iter().map(|s| (s, WEIGHT)).collect::<Vec<_>>();
        let font = FONT as f32;
        // A clip is marked as the block it was cut from would be, around its card.
        for n in g.nodes.iter().filter(|n| matches!(n.kind, Kind::Region | Kind::Clip)) {
            let at = match n.kind {
                Kind::Clip => l.clips.iter().find(|c| c.id == n.id).map(|c| [c.x, c.y, c.w, c.h]),
                _ => n.at(),
            };
            let Some([x, y, w, h]) = at.map(|a| a.map(|v| v as f32)) else {
                continue;
            };
            let mut r = Rng::new(&format!("{}|pin", n.id));
            let o = alpha(Some(n));
            let has = |mark: &str| n.marks.iter().any(|m| m == mark);
            if has("高亮") {
                self.highlight(n.id.clone(), &[[x, y, w, h]], o);
            }
            if has("圈出") {
                let shape = circle_mark(
                    x + w / 2.0,
                    y + h / 2.0,
                    w / 2.0 + 14.0,
                    h / 2.0 + 12.0,
                    &mut r,
                );
                self.add(
                    format!("{}|o", n.id),
                    RED,
                    o,
                    false,
                    plain(vec![shape]),
                    pen_for(font),
                );
            }
            if has("下划线") {
                let shape = line(
                    [x - 2.0, y + h + 6.0],
                    [x + w + 4.0, y + h + 4.0],
                    &mut r,
                    0.01,
                );
                self.add(
                    format!("{}|u", n.id),
                    RED,
                    o,
                    false,
                    plain(vec![shape]),
                    pen_for(font),
                );
            }
            if has("划掉") {
                let shapes = if n.rows().len() > 1 || h > 40.0 {
                    vec![
                        line([x, y], [x + w, y + h], &mut r, 0.02),
                        line([x + w, y], [x, y + h], &mut r, 0.02),
                    ]
                } else {
                    strike(x, y + h / 2.0, w, &mut r)
                };
                self.add(
                    format!("{}|x", n.id),
                    RED,
                    o,
                    false,
                    plain(shapes),
                    pen_for(font),
                );
            }
            if has("星标") {
                let ring = if has("圈出") { 14.0 } else { 0.0 };
                let shapes = plain(vec![star(
                    x - font * 0.5 - 10.0 - ring,
                    y + h / 2.0,
                    font * 0.5,
                    &mut r,
                )]);
                self.add(format!("{}|s", n.id), RED, o, false, shapes, pen_for(font));
            }
            for s in n.spans() {
                let places: Vec<String> =
                    s.boxes.iter().map(|b| format!("{},{}", b.x, b.y)).collect();
                let key = format!("{}|{}|{}", n.id, s.mark, places.join(";"));
                let mut r = Rng::new(&key);
                let thin = pen_for(font) * 0.8;
                let turned = |points: Vec<Pt>, angle: Option<f64>| -> Vec<Pt> {
                    points
                        .into_iter()
                        .map(|p| {
                            let q = rotate_point(
                                [f64::from(p[0]), f64::from(p[1])],
                                angle.unwrap_or(0.0),
                            );
                            [q[0] as f32, q[1] as f32]
                        })
                        .collect()
                };
                let area = |b: &SpanBox| [b.x as f32, b.y as f32, b.w as f32, b.h as f32];
                match s.mark.as_str() {
                    "高亮" => {
                        let boxes: Vec<[f32; 4]> = s.boxes.iter().map(area).collect();
                        self.highlight(key, &boxes, o);
                    }
                    "圈出" => {
                        // A new column starts a new loop, so it does not cross text that was not chosen.
                        let mut groups: Vec<Vec<&SpanBox>> = vec![];
                        for b in &s.boxes {
                            match groups.last_mut() {
                                Some(group)
                                    if group.last().is_some_and(|last| {
                                        b.y > last.y && b.angle == last.angle
                                    }) =>
                                {
                                    group.push(b)
                                }
                                _ => groups.push(vec![b]),
                            }
                        }
                        let shapes = groups
                            .iter()
                            .map(|boxes| {
                                let b = area(boxes[0]);
                                let shape = if boxes.len() == 1 {
                                    circle_mark(
                                        b[0] + b[2] / 2.0,
                                        b[1] + b[3] / 2.0,
                                        b[2] / 2.0 + 6.0,
                                        b[3] / 2.0 + 4.0,
                                        &mut r,
                                    )
                                } else {
                                    around(
                                        &boxes.iter().map(|x| area(x)).collect::<Vec<_>>(),
                                        4.0,
                                        &mut r,
                                    )
                                };
                                turned(shape, boxes[0].angle)
                            })
                            .collect();
                        self.add(key, RED, o, false, plain(shapes), thin);
                    }
                    "下划线" => {
                        let shapes = s
                            .boxes
                            .iter()
                            .map(|b| {
                                let a = area(b);
                                turned(
                                    line(
                                        [a[0], a[1] + a[3] + 2.0],
                                        [a[0] + a[2], a[1] + a[3] + 2.0],
                                        &mut r,
                                        0.004,
                                    ),
                                    b.angle,
                                )
                            })
                            .collect();
                        self.add(key, RED, o, false, plain(shapes), thin);
                    }
                    "划掉" => {
                        let shapes = s
                            .boxes
                            .iter()
                            .flat_map(|b| {
                                let a = area(b);
                                strike(a[0], a[1] + a[3] / 2.0, a[2], &mut r)
                                    .into_iter()
                                    .map(|shape| turned(shape, b.angle))
                                    .collect::<Vec<_>>()
                            })
                            .collect();
                        self.add(key, RED, o, false, plain(shapes), thin);
                    }
                    "星标" => {
                        let Some(first) = s.boxes.first() else {
                            continue;
                        };
                        let shape = star(first.x as f32 - 8.0, first.y as f32 + 6.0, 6.0, &mut r);
                        self.add(
                            key,
                            RED,
                            o,
                            false,
                            plain(vec![turned(shape, first.angle)]),
                            thin,
                        );
                    }
                    _ => {}
                }
            }
        }
        // A thin line ties each note in the margin back to the text it is about.
        for row in l
            .regions
            .iter()
            .filter(|r| r.rect.id == "__margin")
            .flat_map(|r| &r.rows)
        {
            let host = g
                .nodes
                .iter()
                .find(|n| n.id == row.id)
                .and_then(|n| n.parent.as_ref())
                .and_then(|p| g.nodes.iter().find(|x| &x.id == p))
                .and_then(|p| p.at());
            let Some([x, y, w, h]) = host.map(|a| a.map(|v| v as f32)) else {
                continue;
            };
            let key = format!("{}|tether", row.id);
            let mut r = Rng::new(&key);
            let shape = line(
                [x + w + 6.0, y + h.min(30.0) / 2.0],
                [row.x as f32 - 8.0, row.y as f32 + row.size as f32 / 2.0],
                &mut r,
                0.02,
            );
            self.add(
                key,
                BLUE,
                0.6,
                false,
                plain(vec![shape]),
                pen_for(font) * 0.6,
            );
        }
    }

    fn row(&mut self, g: &Graph, row: &Row, ox: f32, oy: f32) {
        let n = g.nodes.iter().find(|n| n.id == row.id);
        let (x, y, size, w) = (
            ox + row.x as f32,
            oy + row.y as f32,
            row.size as f32,
            row.w as f32,
        );
        let rgb = color_of(n, INK);
        let pre = if row.prefix.is_empty() { 0.0 } else { 30.0 };
        if let Some(icon) = row.icon.as_deref().filter(|i| icons::ICONS.contains(i)) {
            // In place of the number: a to-do's box, or a person beside a name.
            let s = size * 1.05;
            self.icon(format!("{}|icon|{icon}", row.id), icon, x - 2.0, y + (size - s) / 2.0 + 1.0, s, rgb, alpha(n));
        } else if !row.prefix.is_empty() {
            let shapes = self.write(&row.prefix, x, y, size, &format!("{}pre", row.id));
            self.add_written(
                format!("{}|pre|{}", row.id, row.prefix),
                rgb,
                alpha(n),
                false,
                shapes,
                pen_for(size),
            );
        }
        // A formula is written plainly, as on a board: a ring round it read as a circle mark, which means the
        // speaker stressed it.
        if row.lines.len() <= 1 {
            self.text(n, &row.id, &row.text, x + pre, y, size, rgb, w, None);
            return;
        }
        // A long item, written over several lines: a strike or highlight runs along each one, a circle
        // goes round them all, and an underline and a star come after the last.
        let step = size + crate::board_layout::ROW_LEADING as f32;
        let last = row.lines.len() - 1;
        for (i, line) in row.lines.iter().enumerate() {
            let lw = crate::board_layout::text_width(line, f64::from(size)) as f32;
            let keep: Vec<String> = n.map_or(vec![], |n| {
                n.marks
                    .iter()
                    .filter(|m| {
                        matches!(m.as_str(), "划掉" | "高亮")
                            || (i == last && matches!(m.as_str(), "下划线" | "星标"))
                    })
                    .cloned()
                    .collect()
            });
            let shown = n.map(|n| {
                let mut shown = n.clone();
                shown.marks = keep;
                shown
            });
            self.text(
                shown.as_ref(),
                &row.id,
                line,
                x + pre,
                y + i as f32 * step,
                size,
                rgb,
                lw,
                alpha(n).into(),
            );
        }
        if n.is_some_and(|n| n.marks.iter().any(|m| m == "圈出")) {
            let h = size + last as f32 * step;
            let mut r = Rng::new(&format!("{}|{}m", row.id, row.text));
            let ring = circle_mark(
                x + pre + w / 2.0,
                y + h / 2.0,
                w / 2.0 + 18.0,
                h / 2.0 + 14.0,
                &mut r,
            );
            self.add(
                format!("{}|{}|o", row.id, row.text),
                RED,
                1.0,
                false,
                vec![(ring, WEIGHT)],
                pen_for(size),
            );
            if let Some(caption) = n.and_then(|n| n.caption("圈出")) {
                let small = (size * 0.85).max(crate::board_layout::NOTE as f32);
                self.text(None, &format!("{}|{}|cap", row.id, row.text), caption, x + pre + w + 12.0, y - small - 10.0, small, RED, 0.0, Some(1.0));
            }
        }
    }

    /// An icon's strokes in a square of side `s` at `x`, `y`, in the ink of what it is on.
    #[allow(clippy::too_many_arguments)]
    fn icon(&mut self, key: String, icon: &str, x: f32, y: f32, s: f32, rgb: u32, opacity: f32) {
        let mut r = Rng::new(&key);
        let shapes = icons::strokes(icon, x, y, s, &mut r).into_iter().map(|l| (l, WEIGHT)).collect();
        self.add(key, rgb, opacity, false, shapes, pen_for(s * 0.75));
    }
}

struct Label {
    key: String,
    text: String,
    route: Vec<Pt>,
    prefer: Vec<Pt>,
    fixed: Option<Area>,
}

/// The strokes for a board, and the edge labels that found no clear spot.
#[derive(Clone, Debug, PartialEq)]
pub enum Owner {
    Node(String),
    Edge(String, String),
}

/// A patch of the board some ink lies in, and what that ink belongs to.
#[derive(Clone, Debug, PartialEq)]
pub struct InkBox {
    pub owner: Owner,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    /// The words on a connection, rather than the line.
    pub label: bool,
}

fn node_id(text: &str) -> Option<&str> {
    let digits = text
        .strip_prefix('n')?
        .chars()
        .take_while(char::is_ascii_digit)
        .count();
    (digits > 0).then(|| &text[..=digits])
}

/// Read what a piece of ink belongs to from its key, like `n1|box`, `n1>n2` or `n1~n2l`.
fn owner_of(seed: &str) -> Option<(Owner, bool)> {
    let from = node_id(seed)?;
    let rest = &seed[from.len()..];
    let Some(after) = rest.strip_prefix('>').or_else(|| rest.strip_prefix('~')) else {
        return Some((Owner::Node(from.to_string()), false));
    };
    let to = node_id(after)?;
    Some((
        Owner::Edge(from.to_string(), to.to_string()),
        after[to.len()..].starts_with('l'),
    ))
}

/// Where each thing's ink lies. A line is split along its length, as one box around a long diagonal
/// would take in whatever it passes.
pub fn ink_boxes(pieces: &[Piece]) -> Vec<InkBox> {
    const STEP: f32 = 24.0;
    const PAD: f32 = 5.0;
    let mut out = vec![];
    for piece in pieces {
        let Some((owner, label)) = owner_of(&piece.seed) else {
            continue;
        };
        let mut add = |points: &[Pt]| {
            let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
            for p in points {
                (x0, y0, x1, y1) = (x0.min(p[0]), y0.min(p[1]), x1.max(p[0]), y1.max(p[1]));
            }
            if x0 <= x1 {
                out.push(InkBox {
                    owner: owner.clone(),
                    x: x0 - PAD,
                    y: y0 - PAD,
                    w: x1 - x0 + PAD * 2.0,
                    h: y1 - y0 + PAD * 2.0,
                    label,
                });
            }
        };
        if matches!(owner, Owner::Edge(..)) && !label {
            for line in &piece.lines {
                for pair in line.points.windows(2) {
                    let (a, b) = (pair[0], pair[1]);
                    let parts = ((b[0] - a[0]).hypot(b[1] - a[1]) / STEP).ceil().max(1.0) as usize;
                    let at = |i: usize| {
                        let t = i as f32 / parts as f32;
                        [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
                    };
                    for i in 0..parts {
                        add(&[at(i), at(i + 1)]);
                    }
                }
            }
        } else {
            let points: Vec<Pt> = piece
                .lines
                .iter()
                .flat_map(|line| line.points.iter().copied())
                .collect();
            add(&points);
        }
    }
    out
}

/// How a hand annotation tool draws: colour, opacity and width in board units. Highlighters run under the
/// ink, the pen over it.
pub fn annotation_look(tool: &str) -> (u32, f32, f32) {
    match tool {
        "pen" => (RED, 1.0, 2.6),
        "pen-black" => (INK, 1.0, 2.6),
        "pen-blue" => (BLUE, 1.0, 2.6),
        "green" => (0x8c_e9_9a, MARKER_ALPHA, 16.0),
        "pink" => (0xff_a8_c5, MARKER_ALPHA, 16.0),
        _ => (HIGHLIGHT, MARKER_ALPHA, 16.0),
    }
}

/// Where a hand annotation lies on the board as laid out, `cards` being the clips' cards and `targets` what
/// strokes are anchored to ([`Layout::targets`]): on its clip's card, or moved as far as what it is anchored to has
/// moved since. None when its clip is not on the board.
pub fn annotation_points(a: &Annotation, cards: &[Rect], targets: &[Rect]) -> Option<Vec<[f64; 2]>> {
    let card = match &a.on {
        Some(id) => Some(cards.iter().find(|c| &c.id == id)?),
        None => None,
    };
    let [dx, dy] = a.anchor.as_ref().and_then(|an| targets.iter().find(|t| t.id == an.id).map(|t| [t.x - an.at[0], t.y - an.at[1]])).unwrap_or([0.0, 0.0]);
    Some(
        a.points
            .iter()
            .map(|p| match card {
                Some(c) => [c.x + p[0] * c.w, c.y + p[1] * c.h],
                None => [p[0] + dx, p[1] + dy],
            })
            .collect(),
    )
}

pub fn compose(g: &Graph, l: &Layout, glyphs: &mut Glyphs) -> (Vec<Piece>, Vec<String>) {
    let mut c = Canvas {
        glyphs,
        pieces: vec![],
    };
    let font = FONT as f32;
    let title = TITLE as f32;
    let plain = |v: Vec<Vec<Pt>>| v.into_iter().map(|s| (s, WEIGHT)).collect::<Vec<_>>();

    c.page_marks(g, l);

    for reg in &l.regions {
        let (rx, ry) = (reg.rect.x as f32, reg.rect.y as f32);
        if let Some(t) = &reg.title {
            let head = reg
                .head
                .as_ref()
                .and_then(|id| g.nodes.iter().find(|n| &n.id == id));
            let tx = rx + t.x as f32;
            let rgb = if reg.head.is_some() {
                color_of(head, INK)
            } else {
                BLUE
            };
            let id = reg.head.clone().unwrap_or_else(|| reg.rect.id.clone());
            let tw = t.w as f32;
            // A topic put in a group is one of the options weighed: a dashed box around it, and a ring round the
            // box rather than the title when it is the one chosen.
            let option = head.filter(|h| h.group.as_deref().is_some_and(|grp| g.groups.iter().any(|x| x.id == grp)));
            let shown = head.map(|h| {
                let mut h = h.clone();
                if option.is_some() {
                    h.marks.retain(|m| m != "圈出");
                }
                h
            });
            if let Some(h) = option {
                let (bx, by, bw, bh) = (rx - 14.0, ry - 14.0, reg.rect.w as f32 + 12.0, reg.rect.h as f32 + 14.0);
                let dashes = icons::dashed(&icons::rounded(bx, by, bw, bh, 12.0), 9.0, 7.0);
                c.add(format!("{}|option", h.id), OPTION, 0.9, false, plain(dashes), pen_for(font) * 0.75);
                if h.marks.iter().any(|m| m == "圈出") {
                    let mut r = Rng::new(&format!("{}|option|o", h.id));
                    let ring = circle_mark(bx + bw / 2.0, by + bh / 2.0, bw / 2.0 + 12.0, bh / 2.0 + 12.0, &mut r);
                    c.add(format!("{}|option|o", h.id), RED, 1.0, false, plain(vec![ring]), pen_for(font));
                    if let Some(caption) = h.caption("圈出") {
                        c.text(None, &format!("{}|option|cap", h.id), caption, bx + bw + 4.0, by - 24.0, crate::board_layout::NOTE as f32, RED, 0.0, Some(1.0));
                    }
                }
            }
            if let Some(icon) = head.and_then(|h| h.icon.as_deref()).filter(|i| icons::ICONS.contains(i)) {
                c.icon(format!("{id}|icon|{icon}"), icon, rx - 2.0, ry - 4.0, title + 8.0, rgb, alpha(head));
            }
            c.text(shown.as_ref().or(head), &id, &t.text, tx, ry, title, rgb, tw, None);
            let mut r = Rng::new(&format!("{}ul", reg.rect.id));
            let rule = line(
                [tx - 6.0, ry + title + 10.0],
                [tx + tw + 14.0, ry + title + 13.0],
                &mut r,
                0.03,
            );
            c.add(
                format!("{}|{}|ul", reg.rect.id, t.text),
                rgb,
                alpha(head),
                false,
                vec![(rule, WEIGHT)],
                pen_for(title),
            );
        }
        for row in &reg.rows {
            c.row(g, row, rx, ry);
        }
    }

    // A clip's picture is painted by whoever shows the board; the pen draws the card's edge around it.
    for b in &l.clips {
        let n = g.nodes.iter().find(|n| n.id == b.id);
        let a = area(b);
        let mut r = Rng::new(&b.id);
        c.add(format!("{}|box", b.id), color_of(n, INK), alpha(n), false, plain(rough_box(a.x - 3.0, a.y - 3.0, a.w + 6.0, a.h + 6.0, &mut r)), pen_for(font) * 0.7);
    }

    // What was drawn by hand: highlighters under the ink, the pen over it.
    let drawn = g.annotations();
    // A stroke anchored to a node moves as far as the node has since it was drawn; one whose node is gone
    // stays where it was drawn.
    let targets = if drawn.iter().any(|a| a.anchor.is_some()) { l.targets() } else { vec![] };
    for (i, a) in drawn.iter().enumerate() {
        let Some(points) = annotation_points(a, &l.clips, &targets) else { continue };
        let points: Vec<Pt> = points.iter().map(|p| [p[0] as f32, p[1] as f32]).collect();
        if points.len() < 2 {
            continue;
        }
        let crate::graph::Look { rgb, alpha, width, under: flat } = a.look();
        let key = format!("a{i}|{}", a.tool);
        let (at, end) = (points[0], points[points.len() - 1]);
        c.pieces.push(Piece {
            // Where it starts and ends and how many points it has: a stroke the eraser cut short is not the same
            // piece as before, though it starts where it did.
            key: format!("{key}@{:.0},{:.0}-{:.0},{:.0}#{}", at[0], at[1], end[0], end[1], points.len()),
            seed: key,
            lines: vec![Line { points, width, wobble: 0.0, style: Style { rgb, alpha, under: flat }, flat, hand: true, filled: false, pressures: a.pressures.clone() }],
        });
    }

    let mut lines: Vec<Vec<Pt>> = vec![];
    let mut labels: Vec<Label> = vec![];
    if let Some((_, d)) = &l.diagram {
        for (b, label) in &d.groups {
            let mut r = Rng::new(&b.id);
            let a = area(b);
            c.add_shaped(
                format!("{}|{label}", b.id),
                BLUE,
                0.8,
                false,
                plain(rough_box(a.x, a.y, a.w, a.h, &mut r)),
                pen_for(font) * 0.8,
            );
            c.text(
                None,
                &format!("{}t", b.id),
                label,
                a.x + 14.0,
                a.y + 10.0,
                font - 2.0,
                BLUE,
                0.0,
                Some(1.0),
            );
        }
        for b in &d.nodes {
            let Some(n) = g.nodes.iter().find(|n| n.id == b.id) else {
                continue;
            };
            let a = area(b);
            let mut r = Rng::new(&n.id);
            let icon = n.icon.as_deref().filter(|i| icons::ICONS.contains(i));
            // A database is drawn as its cylinder; anything else as a box, its icon at the left inside.
            let outline = if icon == Some("数据库") {
                icons::cylinder(a.x + 4.0, a.y + 2.0, a.w - 8.0, a.h - 4.0, &mut r)
            } else {
                rough_box(a.x + 4.0, a.y + 4.0, a.w - 8.0, a.h - 8.0, &mut r)
            };
            c.add_shaped(format!("{}|box", n.id), color_of(Some(n), INK), alpha(Some(n)), false, plain(outline), pen_for(font));
            let beside = icon.filter(|i| *i != "数据库");
            if let Some(icon) = beside {
                c.icon(format!("{}|icon|{icon}", n.id), icon, a.x + 12.0, a.y + (a.h - 30.0) / 2.0, 30.0, color_of(Some(n), INK), alpha(Some(n)));
            }
            let (left, room) = if beside.is_some() { (a.x + 40.0, a.w - 40.0) } else { (a.x, a.w) };
            let tw = n
                .label
                .chars()
                .map(|ch| if (ch as u32) < 128 { 0.55 } else { 1.0 })
                .sum::<f32>()
                * font;
            // A formula on the node goes in its box, under its name.
            let formula = crate::board_layout::boxed_formula(g, n);
            let small = crate::board_layout::BOX_FORMULA as f32;
            let top = if formula.is_some() { a.y + (a.h - font - small - 6.0) / 2.0 - 1.0 } else { a.y + (a.h - font) / 2.0 - 2.0 };
            c.text(Some(n), &n.id, &n.label, left + (room - tw) / 2.0, top, font, color_of(Some(n), INK), tw, None);
            if let Some(f) = formula {
                let shown = crate::formula::shown(&f.label);
                let fw = crate::board_layout::text_width(&shown, f64::from(small)) as f32;
                c.text(Some(f), &f.id, &shown, left + (room - fw) / 2.0, top + font + 6.0, small, color_of(Some(n), INK), fw, None);
            }
        }
        for rt in &d.edges {
            let Some(e) = g.edges.iter().find(|e| e.from == rt.from && e.to == rt.to) else {
                continue;
            };
            let points: Vec<Pt> = rt
                .points
                .iter()
                .map(|p| [p[0] as f32, p[1] as f32])
                .collect();
            let key = format!("{}>{}", e.from, e.to);
            let mut r = Rng::new(&key);
            c.add_shaped(
                key.clone(),
                INK,
                1.0,
                false,
                plain(arrow(&points, &mut r)),
                pen_for(font) * 0.9,
            );
            lines.push(points.clone());
            if let Some(t) = &e.label {
                labels.push(Label {
                    key: format!("{key}l"),
                    text: t.clone(),
                    route: points,
                    prefer: vec![],
                    fixed: None,
                });
            }
        }
    }

    let text_areas = text_areas(l);
    for (from, to, route) in &l.links {
        let Some(e) = g.edges.iter().find(|e| &e.from == from && &e.to == to) else {
            continue;
        };
        let (Some(a), Some(b)) = (l.anchors.get(from), l.anchors.get(to)) else {
            continue;
        };
        let key = format!("{from}~{to}");
        let mut r = Rng::new(&key);
        if let Some(rt) = route {
            let points: Vec<Pt> = rt
                .points
                .iter()
                .map(|p| [p[0] as f32, p[1] as f32])
                .collect();
            c.add_shaped(
                key.clone(),
                INK,
                1.0,
                false,
                plain(arrow(&points, &mut r)),
                pen_for(font) * 0.9,
            );
            lines.push(points.clone());
            if let Some(t) = &e.label {
                labels.push(Label {
                    key: format!("{key}l"),
                    text: t.clone(),
                    route: points,
                    prefer: vec![],
                    fixed: rt.label_box.as_ref().map(area),
                });
            }
            continue;
        }
        let two_way = l
            .links
            .iter()
            .any(|(f, t, r)| f == to && t == from && r.is_none());
        let Bow { curve, mid, p0, p1 } = clear_bow(a, b, from, to, two_way, &text_areas, &lines);
        let len = (p1[0] - p0[0]).hypot(p1[1] - p0[1]).max(1.0);
        c.add_shaped(
            key.clone(),
            INK,
            1.0,
            false,
            plain(arrow(&curve, &mut r)),
            pen_for(font) * 0.9,
        );
        lines.push(curve.clone());
        if let Some(t) = &e.label {
            let on = [
                (p0[0] + 2.0 * mid[0] + p1[0]) / 4.0,
                (p0[1] + 2.0 * mid[1] + p1[1]) / 4.0,
            ];
            let (nx, ny) = (-(p1[1] - p0[1]) / len, (p1[0] - p0[0]) / len);
            labels.push(Label {
                key: format!("{key}l"),
                text: t.clone(),
                route: curve,
                prefer: if two_way {
                    vec![]
                } else {
                    vec![[on[0] + nx * 22.0 - 12.0, on[1] + ny * 22.0 - 10.0]]
                },
                fixed: None,
            });
        }
    }

    // Labels last, once every line is known, so they can avoid all of them.
    let mut unclear = vec![];
    let mut blocks: Vec<Area> = l
        .anchors
        .iter()
        .filter(|(id, _)| !l.regions.iter().any(|r| &r.rect.id == *id))
        .map(|(_, b)| area(b))
        .collect();
    // The writing in each region, so a label never lands on an item.
    blocks.extend(l.targets().iter().map(area));
    for r in &l.regions {
        if let Some(t) = &r.title {
            // The underline runs a little past the title on both sides.
            blocks.push(Area {
                x: (r.rect.x + t.x) as f32 - 6.0,
                y: r.rect.y as f32,
                w: t.w as f32 + 20.0,
                h: title + 14.0,
            });
        }
    }
    for lb in labels {
        let size = font - 4.0;
        let (spot, broken, clear, size) = match lb.fixed {
            Some(a) => (a, vec![lb.text.clone()], false, size),
            None => match place_label(&lb.route, &lb.text, size, &blocks, &lines, &lb.prefer, false) {
                (spot, broken, true) => (spot, broken, true, size),
                // No clear spot: a size smaller, a little closer to what it keeps clear of, by the same search; it
                // is measured, placed and written at that size.
                _ => {
                    let small = smaller(size);
                    let (spot, broken, clear) = place_label(&lb.route, &lb.text, small, &blocks, &lines, &lb.prefer, true);
                    (spot, broken, clear, small)
                }
            },
        };
        blocks.push(spot);
        // Nothing goes under the words, as a hand writes straight on the paper. A label with no clean spot
        // crosses its line, and the check hears about it.
        if !clear && lb.fixed.is_none() {
            unclear.push(lb.text.clone());
        }
        for (i, text) in broken.iter().enumerate() {
            c.text(
                None,
                &lb.key,
                text,
                spot.x,
                spot.y + i as f32 * (size + LABEL_LEADING),
                size,
                INK,
                0.0,
                Some(1.0),
            );
        }
    }
    c.pieces.retain(|p| !p.lines.is_empty());
    (c.pieces, unclear)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A label with a clear spot at its size goes where it went. One with none is tried a size smaller (13 for 16),
    /// a little closer to what it keeps clear of, by the same search, and its place is measured at that size; with
    /// still none, it keeps off other writing in one or two lines.
    #[test]
    fn a_label_with_no_clear_spot_is_tried_smaller_and_keeps_off_writing() {
        assert_eq!((smaller(16.0), smaller(12.0), smaller(10.0)), (13.0, 11.0, 10.0), "not too small");
        let route: Vec<Pt> = vec![[0.0, 0.0], [300.0, 0.0]];
        let (clear, _, ok) = place_label(&route, "转发", 16.0, &[], &[route.clone()], &[], false);
        assert!(ok);
        assert_eq!((clear.x, clear.y, clear.h), (150.0 - clear.w / 2.0, -16.0 - 8.0, 16.0), "over its middle, as before");
        // Lines 26 either side of it, and lines everywhere further out: 13 fits between, 16 does not.
        let mut lines = vec![route.clone()];
        for y in [26.0_f32, -26.0].into_iter().chain((0..12).flat_map(|i| [36.0 + i as f32 * 10.0, -36.0 - i as f32 * 10.0])) {
            lines.push(vec![[-300.0, y], [600.0, y]]);
        }
        let label = "释放预占（超时15分钟）";
        assert!(!place_label(&route, label, 16.0, &[], &lines, &[], false).2, "no room at 16");
        let (spot, broken, ok) = place_label(&route, label, smaller(16.0), &[], &lines, &[], true);
        assert!(ok, "room at 13");
        assert_eq!((broken.len(), spot.h, spot.w), (1, 13.0, crate::board_layout::text_width(label, 13.0) as f32), "measured at 13");
        assert!(spot.y > -26.0 && spot.y + spot.h < 26.0, "between the lines: {:?}", (spot.x, spot.y));
        // With no clear spot even so (writing over and under its middle), not over that writing.
        let there = Area { x: spot.x - 20.0, y: -30.0, w: spot.w + 40.0, h: 60.0 };
        let (aside, broken, ok) = place_label(&route, label, 13.0, &[there], &lines, &[], true);
        assert!(!ok && broken.len() <= 2 && !hits_rect(aside, there), "off it: {:?}", (aside.x, aside.y));
        // Smaller, it is tried 4 off its line first, and in two lines where one does not fit: half of it and a
        // character more, not three for the bracket at its end.
        let mut tight = vec![route.clone()];
        for y in (0..14).flat_map(|i| [22.0 + i as f32 * 10.0, -22.0 - i as f32 * 10.0]) {
            tight.push(vec![[-300.0, y], [600.0, y]]);
        }
        let (near, _, ok) = place_label(&route, "转发", 13.0, &[], &tight, &[], true);
        assert!(ok && near.y + near.h == -4.0, "4 off its line: {:?}", (near.y, near.h));
        assert!(!place_label(&route, "转发", 13.0, &[], &tight, &[], false).2, "not at 8, as a label at its size is");
        let sides = [Area { x: -400.0, y: -60.0, w: 500.0, h: 120.0 }, Area { x: 200.0, y: -60.0, w: 500.0, h: 120.0 }];
        let (two, broken, ok) = place_label(&route, label, 13.0, &sides, &[route.clone()], &[], true);
        assert_eq!(broken, ["释放预占（超", "时15分钟）"]);
        assert!(ok && (two.w, two.h) == (78.0, 31.0) && two.y + two.h == -4.0, "{:?}", (two.x, two.y, two.w, two.h));
    }

    #[test]
    fn the_three_pens_draw_in_their_inks_over_the_board_and_the_highlighters_under_it() {
        assert_eq!(annotation_look("pen"), (RED, 1.0, 2.6), "the red pen meetings were drawn with before stays red");
        assert_eq!(annotation_look("pen-black").0, INK);
        assert_eq!(annotation_look("pen-blue").0, BLUE);
        assert_eq!(annotation_look("yellow").0, HIGHLIGHT);
        for pen in crate::graph::PENS {
            assert!(crate::graph::is_pen(pen) && annotation_look(pen).1 == 1.0);
        }
        for marker in ["yellow", "green", "pink"] {
            assert!(!crate::graph::is_pen(marker) && annotation_look(marker).1 < 1.0);
        }
    }

    #[test]
    fn a_saved_name_is_found_once_and_the_longer_name_wins() {
        set_marked_names(&["Qz".into(), "Qz Vexley".into()]);
        let spans = named_spans("Qz Vexley: ask Qz");
        set_marked_names(&[]);
        assert_eq!(spans, vec![(0, 9), (15, 17)]);
    }

    /// White paper and black ink: everything the board writes by itself is black, a highlight is a line under
    /// the words rather than colour over them, and what a hand drew keeps its own colour and highlighter.
    /// A box and a revision are drawn where the shown words are written, by the board's hand; a formula it does not
    /// read is written as typed with nothing over it. (These tests have no Chinese strokes: with the fonts built in,
    /// 合计 and 元 are written in one of them, filled, beside the box; without, they are not written.)
    #[test]
    fn a_handwritten_formula_is_written_with_its_box_and_its_revision() {
        let mut g = Graph::default();
        g.apply(&crate::graph::parse_ops("T 「账」\nF n1 「合计 $\\boxed{160}$ 元」\nF n1 「$\\revise{Gate A}{Gate B}$」\nF n1 「\\frac{1}{2}」"));
        let laid = crate::board_layout::StableLayout::default().layout(&g, &mut crate::sugiyama::first_diagram);
        let mut glyphs = Glyphs::load(crate::glyphs::HanziSource::Directory(Default::default())).unwrap();
        let (pieces, _) = compose(&g, &laid, &mut glyphs);
        let id = |label: &str| g.nodes.iter().find(|n| n.label == label).map(|n| n.id.clone()).unwrap();
        let (sum, moved, typed) = (id("合计 $\\boxed{160}$ 元"), id("$\\revise{Gate A}{Gate B}$"), id("\\frac{1}{2}"));
        // A piece's key ends with where it is ("@x,y", so moved ink is drawn again); its seed is the key as made.
        // Each must have real strokes: the digits and Latin letters these tests can write.
        let piece = |seed: String| pieces.iter().find(|p| p.seed == seed && p.lines.iter().any(|l| l.points.len() >= 2)).unwrap_or_else(|| panic!("{seed}"));
        let span_of = |lines: &mut dyn Iterator<Item = &Line>| lines.flat_map(|l| &l.points).fold((f32::MAX, f32::MIN), |(lo, hi), q| (lo.min(q[0]), hi.max(q[0])));
        let span = |p: &Piece| span_of(&mut p.lines.iter());
        let (words, boxed) = (piece(format!("{sum}|合计  160  元")), piece(format!("{sum}|合计  160  元|f7")));
        assert_eq!(boxed.lines.len(), 4, "the box's four sides");
        // 160 in pen strokes; 合计 and 元, where written, each a filled outline.
        let b = span(boxed);
        #[cfg(not(feature = "hands"))]
        {
            let digits = span_of(&mut words.lines.iter().filter(|l| !l.filled));
            assert!(digits.0 < digits.1, "160 is written, with a width: {digits:?}");
            assert!(b.0 < digits.0 && b.1 > digits.1, "the box round 160: {b:?} round {digits:?}");
            for l in words.lines.iter().filter(|l| l.filled) {
                let c = span_of(&mut std::iter::once(l));
                assert!(c.1 <= b.0 || c.0 >= b.1, "and round nothing else: {c:?} beside {b:?}");
            }
        }
        #[cfg(feature = "hands")]
        {
            // With built-in fonts enabled, 160 (Caveat) and 合计/元 (平方长安体) are all filled outlines:
            // verify glyphs exist both inside the box (160) and outside it (合计 / 元).
            let mut inside = 0;
            let mut outside = 0;
            for l in &words.lines {
                let c = span_of(&mut std::iter::once(l));
                if c.0 >= b.0 && c.1 <= b.1 {
                    inside += 1;
                } else {
                    assert!(c.1 <= b.0 || c.0 >= b.1, "nothing straddles the box: {c:?} vs {b:?}");
                    outside += 1;
                }
            }
            assert!(inside >= 3 && outside >= 3, "box holds 160 ({inside}) and leaves 合计/元 outside ({outside})");
        }
        let (words, struck) = (piece(format!("{moved}|Gate A Gate B")), piece(format!("{moved}|Gate A Gate B|f0")));
        let (w, x) = (span(words), span(struck));
        assert!(x.0 <= w.0 + 4.0 && x.1 < w.0 + (w.1 - w.0) * 0.6, "the old words struck, not the new: {x:?} over {w:?}");
        piece(format!("{typed}|\\frac{{1}}{{2}}"));
        assert!(!pieces.iter().any(|p| p.seed.starts_with(&format!("{typed}|")) && p.seed.contains("|f")), "nothing over what is typed");
    }

    #[test]
    fn white_paper_writes_the_board_black_and_leaves_a_hand_s_strokes_as_drawn() {
        use crate::graph::Annotation;
        let mut g = Graph::default();
        g.apply(&crate::graph::parse_ops("T 「Plan」\nL 「Plan」 「ship it」\nL 「Plan」 「why now」"));
        for n in g.nodes.iter_mut() {
            match n.label.as_str() {
                "ship it" => n.marks = vec!["高亮".into(), "圈出".into(), "下划线".into()],
                "why now" => n.kind = Kind::Question,
                _ => {}
            }
        }
        g.annotate(Annotation { tool: "pen".into(), points: vec![[0.0, 0.0], [50.0, 10.0]], ..Default::default() });
        g.annotate(Annotation { tool: "yellow".into(), points: vec![[0.0, 40.0], [80.0, 40.0]], ..Default::default() });
        g.annotate(Annotation { tool: "pen".into(), color: Some(0x2f_9e_44), points: vec![[0.0, 80.0], [60.0, 90.0]], ..Default::default() });
        let laid = crate::board_layout::StableLayout::default().layout(&g, &mut crate::sugiyama::first_diagram);
        let mut glyphs = Glyphs::load(crate::glyphs::HanziSource::Directory(Default::default())).unwrap();
        let (colour, _) = compose(&g, &laid, &mut glyphs);
        glyphs.set_writing(crate::glyphs::Writing { mono: true, ..crate::glyphs::Writing::default() });
        let (mono, _) = compose(&g, &laid, &mut glyphs);
        let hand = |pieces: &[Piece]| pieces.iter().flat_map(|p| &p.lines).filter(|l| l.hand).map(|l| (l.style.rgb, l.style.alpha, l.style.under, l.flat, l.points.clone())).collect::<Vec<_>>();
        assert_eq!(hand(&mono).len(), 3);
        assert!(hand(&mono) == hand(&colour), "a hand's strokes are as drawn, highlighter and all");
        let board = |pieces: &[Piece]| pieces.iter().flat_map(|p| &p.lines).filter(|l| !l.hand).map(|l| (l.style, l.flat)).collect::<Vec<_>>();
        // In colour, as ever: the marker's soft black, red marks and a yellow highlight.
        let in_colour = board(&colour);
        assert!(in_colour.iter().any(|(s, _)| s.rgb == 0x1e_1e_1e) && in_colour.iter().any(|(s, _)| s.rgb == 0xe0_31_31));
        assert!(in_colour.iter().any(|(s, flat)| s.rgb == 0xff_e0_66 && *flat), "a yellow highlight");
        // On white paper, all of it true black, 0x000000, on the paper and not under it; struck words may be faded.
        let in_mono = board(&mono);
        let off = in_mono.iter().filter(|(s, flat)| s.rgb != 0x00_00_00 || s.under || *flat).count();
        assert!(!in_mono.is_empty() && off == 0, "{off} of the board's lines are not true black on the paper");
        assert!(in_mono.iter().all(|(s, _)| s.alpha == 1.0 || s.alpha < 0.6));
        assert_eq!(hand(&mono).iter().map(|l| l.0).collect::<Vec<_>>(), [0xe0_31_31, 0xff_e0_66, 0x2f_9e_44], "the red pen, the yellow highlighter and a green, as drawn");
        // Nothing is lost: the highlight is still a piece of its own, now a line under the words.
        assert_eq!(mono.len(), colour.len());
    }

    /// A flow box drawn again from the same corner, wider (its step rewritten longer by hand, 224 to 326) or narrower
    /// again (that undone), and an arrow from the same start to another end, or bent elsewhere between the same ends
    /// (around a box beside it), are new pieces with new keys: under the old key the board kept the old ink, too narrow
    /// for the words. The same shape keeps its key, and every one its seed, which gives its wobble and ties it to what
    /// it is drawn for. Writing is keyed as it was: where it starts.
    #[test]
    fn a_shape_from_the_same_start_that_reaches_elsewhere_is_new_ink() {
        let plain = |v: Vec<Vec<Pt>>| v.into_iter().map(|s| (s, WEIGHT)).collect::<Vec<_>>();
        let mut glyphs = Glyphs::load(crate::glyphs::HanziSource::Directory(Default::default())).unwrap();
        let mut c = Canvas { glyphs: &mut glyphs, pieces: vec![] };
        let mut drawn = |seed: &str, shapes: Vec<Vec<Pt>>| {
            c.add_shaped(seed.to_string(), INK, 1.0, false, plain(shapes), 2.0);
            let p = c.pieces.pop().unwrap();
            (p.key, p.seed, p.lines[0].points[0])
        };
        let boxed = |w: f32| rough_box(24.0, 108.0, w - 8.0, 56.0, &mut Rng::new("n12"));
        let (narrow, wide, undone) = (drawn("n12|box", boxed(224.0)), drawn("n12|box", boxed(326.0)), drawn("n12|box", boxed(224.0)));
        assert_eq!(narrow.2, wide.2, "the same corner");
        assert_ne!(narrow.0, wide.0, "wider is new ink");
        assert_eq!(narrow, undone, "back as it was: the key it had");
        assert_eq!((narrow.1.as_str(), wide.1.as_str()), ("n12|box", "n12|box"));
        let taller = drawn("n12|box", rough_box(24.0, 108.0, 216.0, 90.0, &mut Rng::new("n12")));
        assert_ne!(narrow.0, taller.0, "taller is new ink");
        let arrowed = |to: Pt| arrow(&[[20.0, 40.0], [60.0, 40.0], to], &mut Rng::new("n3>n12"));
        let (one, other, again) = (drawn("n3>n12", arrowed([120.0, 40.0])), drawn("n3>n12", arrowed([90.0, 130.0])), drawn("n3>n12", arrowed([120.0, 40.0])));
        assert_eq!(one.2, other.2, "the same start");
        assert_ne!(one.0, other.0, "to another end is new ink");
        assert_eq!(one, again);
        assert_eq!(other.1, "n3>n12");
        // The same two ends, and the same last turn into the end (so the same head), but bent elsewhere between.
        let routed = |mid: Pt| arrow(&[[20.0, 40.0], mid, [200.0, 90.0], [260.0, 90.0]], &mut Rng::new("n3>n12"));
        let (around, below) = (drawn("n3>n12", routed([110.0, -20.0])), drawn("n3>n12", routed([110.0, 160.0])));
        assert_eq!(around.2, below.2, "the same start");
        assert_ne!(around.0, below.0, "a route bent elsewhere is new ink");
        assert_eq!(around, drawn("n3>n12", routed([110.0, -20.0])));
        // What the UI slides by, its seed, is still what comes before the last '@'.
        assert_eq!(wide.0.rsplit_once('@').map(|(seed, _)| seed), Some("n12|box"));
        // Anything else, writing too, keeps the key it had: its seed and where it starts.
        c.add("n12".into(), INK, 1.0, false, plain(vec![vec![[24.4, 108.6], [30.0, 120.0]]]), 2.0);
        assert_eq!(c.pieces.pop().unwrap().key, "n12@24,109");
    }

    fn checkout_glyphs() -> Glyphs {
        Glyphs::from_checkout(std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))).unwrap()
    }

    #[test]
    fn a_hurried_hand_joins_small_letters_and_threads_strokes() {
        let mut glyphs = checkout_glyphs();
        #[cfg(not(feature = "hands"))]
        {
            let neat = handwriting(&mut glyphs, "line", 0.0, 0.0, 40.0, "k");
            glyphs.set_messy(0.8);
            let messy = handwriting(&mut glyphs, "line", 0.0, 0.0, 40.0, "k");
            // Joined up: thinner, the letters' own strokes and the joins between them.
            assert!(messy.iter().all(|l| l.width < neat[0].width));
            assert!(messy.len() > neat.len() - 1);
        }
        // Chinese strokes are threaded together now and then. A character of four strokes, each starting
        // near where the last one ended, stands in for the stroke data, which CI does not fetch.
        glyphs.add_hanzi('之', vec![vec![[0.2, 0.2], [0.5, 0.3]], vec![[0.55, 0.35], [0.3, 0.5]], vec![[0.3, 0.55], [0.7, 0.6]], vec![[0.7, 0.65], [0.4, 0.8]]]);
        let thin = |lines: &[Line]| lines.iter().filter(|l| l.width < pen_for(40.0) * WEIGHT * 0.5).count();
        glyphs.set_messy(0.0);
        assert_eq!(thin(&handwriting(&mut glyphs, "之之之", 0.0, 0.0, 40.0, "z")), 0);
        glyphs.set_messy(1.0);
        assert!(thin(&handwriting(&mut glyphs, "之之之", 0.0, 0.0, 40.0, "z")) > 0);
    }

    /// A font's character is put down as one filled outline, whole: its counter kept (口 is a ring inside a ring), all
    /// of it tilted and moved together however messy the hand, and no thread or joined-up letter run to or from any
    /// point of it; the letters beside it are written as before. Written out, it is there whole once begun.
    #[test]
    fn a_font_s_character_is_one_filled_outline_placed_whole_and_never_threaded() {
        let mut glyphs = checkout_glyphs();
        let kou: Stroke = crate::hands::joined(&[
            vec![[0.1, 0.1], [0.9, 0.1], [0.9, 0.9], [0.1, 0.9]],
            vec![[0.3, 0.3], [0.3, 0.7], [0.7, 0.7], [0.7, 0.3]],
        ]);
        glyphs.add_filled('口', kou.clone());
        let plain = handwriting(&mut glyphs, "ab", 0.0, 0.0, 40.0, "w").len();
        for messy in [0.0, 1.0] {
            glyphs.set_messy(messy);
            let lines = handwriting(&mut glyphs, "口口口", 0.0, 0.0, 40.0, "w");
            assert_eq!(lines.len(), 3, "one outline a character, no threads, at {messy}");
            for l in &lines {
                assert!(l.filled && !l.hand && !l.flat);
                assert_eq!(l.points.len(), kou.len(), "every point of the outline, none added");
                assert_eq!(l.points.first(), l.points.last());
                // Moved, turned, leant and sized as one: the outer ring's sides along x, and the counter's (half as
                // long), are still the same, and still half, wherever in it they are.
                let d = |i: usize, j: usize| [l.points[j][0] - l.points[i][0], l.points[j][1] - l.points[i][1]];
                let near = |a: [f32; 2], b: [f32; 2]| (a[0] - b[0]).abs() < 1e-3 && (a[1] - b[1]).abs() < 1e-3;
                assert!(near(d(0, 1), d(3, 2)), "at {messy}");
                assert!(near(d(6, 7), d(5, 8)), "at {messy}");
                assert!(near(d(0, 1), [d(6, 7)[0] * 2.0, d(6, 7)[1] * 2.0]), "at {messy}");
                let inked = l.inked(&mut Rng::new("x"));
                assert!(inked.filled && inked.along().is_empty());
                assert_eq!(crate::pen::outline(&inked, 1.0), l.points);
                assert_eq!(crate::pen::outline(&inked, 0.2), l.points, "whole once begun");
                assert!(crate::pen::outline(&inked, 0.0).is_empty(), "and nothing before");
            }
            // English beside it is written as before, and joined up only within its own words.
            glyphs.set_messy(if messy > 0.0 { 0.8 } else { 0.0 });
            let mixed = handwriting(&mut glyphs, "ab口ab", 0.0, 0.0, 40.0, "w");
            let expected_filled = if cfg!(feature = "hands") { 5 } else { 1 };
            assert_eq!(mixed.iter().filter(|l| l.filled).count(), expected_filled);
            for l in mixed.iter().filter(|l| !l.filled) {
                for p in &l.points {
                    assert!(!mixed.iter().filter(|f| f.filled).any(|f| f.points.contains(p)), "nothing runs to the outline");
                }
            }
            glyphs.set_messy(0.0);
            assert!(handwriting(&mut glyphs, "ab", 0.0, 0.0, 40.0, "w").len() == plain);
        }
    }

    #[test]
    fn a_label_finds_room_beside_a_slanting_line() {
        let route = [[0.0, 0.0], [300.0, 200.0]];
        let (_, lines, clear) =
            place_label(&route, "publishes first", 16.0, &[], &[route.to_vec()], &[], false);
        assert!(clear);
        assert_eq!(lines, ["publishes first"]);
    }

    #[test]
    fn ink_is_traced_to_what_it_belongs_to() {
        let piece = |seed: &str, points: Vec<Pt>| Piece {
            key: format!("{seed}@1,2"),
            seed: seed.into(),
            lines: vec![Line {
                points,
                width: 1.0,
                wobble: 0.0,
                style: Style {
                    rgb: 0,
                    alpha: 1.0,
                    under: false,
                },
                flat: false,
                hand: false,
                filled: false,
                pressures: vec![],
            }],
        };
        let boxes = ink_boxes(&[
            piece("n12|box", vec![[0.0, 0.0], [10.0, 20.0]]),
            piece("n1>n2", vec![[0.0, 0.0], [100.0, 100.0]]),
            piece("n1~n2l", vec![[0.0, 0.0], [30.0, 10.0]]),
            piece("g1", vec![[0.0, 0.0], [1.0, 1.0]]),
        ]);
        assert_eq!(
            boxes[0],
            InkBox {
                owner: Owner::Node("n12".into()),
                x: -5.0,
                y: -5.0,
                w: 20.0,
                h: 30.0,
                label: false
            }
        );
        // A long diagonal is covered in pieces, so it takes in little besides itself.
        let line: Vec<&InkBox> = boxes
            .iter()
            .filter(|b| b.owner == Owner::Edge("n1".into(), "n2".into()) && !b.label)
            .collect();
        assert!(line.len() >= 5);
        assert!(line.iter().all(|b| b.w < 40.0 && b.h < 40.0));
        let label = boxes.iter().find(|b| b.label).unwrap();
        assert_eq!(label.owner, Owner::Edge("n1".into(), "n2".into()));
        assert!(
            !boxes
                .iter()
                .any(|b| matches!(&b.owner, Owner::Node(id) if id.starts_with('g'))),
            "a group belongs to nobody"
        );
    }

    #[test]
    fn a_label_between_two_topics_stays_off_their_writing() {
        let l = grown(&["T 「登录」\nL 「登录」 「短信验证」\nL 「登录」 「密码登录」\nT 「账号绑定」\nL 「账号绑定」 「抖音」\nL 「账号绑定」 「微信」", "E 「登录」 -> 「账号绑定」 : 「用户输入抖音账号」"]);
        let g = {
            let mut g = Graph::default();
            g.apply(&crate::graph::parse_ops("T 「登录」\nL 「登录」 「短信验证」\nL 「登录」 「密码登录」\nT 「账号绑定」\nL 「账号绑定」 「抖音」\nL 「账号绑定」 「微信」\nE 「登录」 -> 「账号绑定」 : 「用户输入抖音账号」"));
            g
        };
        let mut glyphs =
            crate::glyphs::Glyphs::load(crate::glyphs::HanziSource::Directory(Default::default()))
                .unwrap();
        let (_, unclear) = compose(&g, &l, &mut glyphs);
        assert!(
            unclear.is_empty(),
            "the label found no clear spot: {unclear:?}"
        );
    }

    #[test]
    fn a_stroke_drawn_over_a_row_moves_with_it() {
        use crate::graph::{anchor_for, Annotation};
        let mut g = Graph::default();
        g.apply(&crate::graph::parse_ops("T 「议题」\nL 「议题」 「一」\nL 「议题」 「二」"));
        let two = g.nodes.iter().find(|n| n.label == "二").unwrap().id.clone();
        let mut board = crate::board_layout::StableLayout::default();
        let before = board.layout(&g, &mut crate::sugiyama::first_diagram);
        let was = before.targets().into_iter().find(|t| t.id == two).unwrap();
        // An underline under 「二」, and a line far off on empty board.
        let under = vec![[was.x + 2.0, was.y + was.h + 2.0], [was.x + was.w - 2.0, was.y + was.h + 2.0]];
        let anchor = anchor_for(&under, &before.targets());
        assert_eq!(anchor.as_ref().map(|a| a.id.as_str()), Some(two.as_str()));
        g.annotate(Annotation { tool: "pen".into(), on: None, points: under.clone(), anchor, ..Default::default() });
        let far = vec![[2000.0, 2000.0], [2100.0, 2000.0]];
        assert_eq!(anchor_for(&far, &before.targets()), None);
        g.annotate(Annotation { tool: "pen-blue".into(), on: None, points: far.clone(), anchor: None, ..Default::default() });
        // The row above grows to several lines, which pushes 「二」 down.
        let one = g.nodes.iter().find(|n| n.label == "一").unwrap().id.clone();
        g.apply(&crate::graph::parse_ops(&format!("R {one} 「{}」", "一句很长很长的话，".repeat(12))));
        let after = board.layout(&g, &mut crate::sugiyama::first_diagram);
        let now = after.targets().into_iter().find(|t| t.id == two).unwrap();
        assert!(now.y > was.y + 20.0, "the row moved down: {} -> {}", was.y, now.y);
        let mut glyphs = crate::glyphs::Glyphs::load(crate::glyphs::HanziSource::Directory(Default::default())).unwrap();
        let drawn = |g: &Graph, l: &Layout, glyphs: &mut Glyphs, seed: &str| {
            let (pieces, _) = compose(g, l, glyphs);
            pieces.into_iter().find(|p| p.seed == seed).unwrap().lines[0].points.clone()
        };
        let moved = drawn(&g, &after, &mut glyphs, "a0|pen");
        let (dx, dy) = ((now.x - was.x) as f32, (now.y - was.y) as f32);
        for (p, q) in moved.iter().zip(&under) {
            assert!((p[0] - (q[0] as f32 + dx)).abs() < 0.01 && (p[1] - (q[1] as f32 + dy)).abs() < 0.01, "{p:?} is {q:?} moved by ({dx}, {dy})");
        }
        assert_eq!(drawn(&g, &after, &mut glyphs, "a1|pen-blue"), far.iter().map(|p| [p[0] as f32, p[1] as f32]).collect::<Vec<_>>(), "unanchored: where it was drawn");
        // Its node gone, the stroke stays where it was last seen.
        let shown = after.targets();
        g.apply(&crate::graph::parse_ops(&format!("D {two}")));
        assert!(g.settle_anchors(&shown));
        let last = board.layout(&g, &mut crate::sugiyama::first_diagram);
        let kept = drawn(&g, &last, &mut glyphs, "a0|pen");
        assert!(kept.iter().zip(&moved).all(|(p, q)| (p[0] - q[0]).abs() < 0.01 && (p[1] - q[1]).abs() < 0.01));
    }

    /// A board as it grows, line by line, since that places things differently from laying it out whole.
    fn grown(ops: &[&str]) -> Layout {
        let (mut g, mut board) = (
            Graph::default(),
            crate::board_layout::StableLayout::default(),
        );
        let mut l = board.layout(&g, &mut crate::sugiyama::first_diagram);
        for line in ops {
            g.apply(&crate::graph::parse_ops(line));
            l = board.layout(&g, &mut crate::sugiyama::first_diagram);
        }
        l
    }

    /// How many connections run over text on this board: as drawn plainly, and as chosen now.
    fn over_text(l: &Layout) -> (usize, usize) {
        let text = text_areas(l);
        let (mut plain, mut chosen, mut lines) = (0, 0, vec![]);
        for (from, to, route) in &l.links {
            if route.is_some() {
                continue;
            }
            let (Some(a), Some(b)) = (l.anchors.get(from), l.anchors.get(to)) else {
                continue;
            };
            let (x, y) = (area(a), area(b));
            let (cx, cy) = (
                [x.x + x.w / 2.0, x.y + x.h / 2.0],
                [y.x + y.w / 2.0, y.y + y.h / 2.0],
            );
            let drawn = bow(edge_point(x, cx, cy), edge_point(y, cy, cx), 0.15);
            plain += usize::from(route_cost(&drawn.curve, from, to, &text, &[]).0 > 0);
            let picked = clear_bow(a, b, from, to, false, &text, &lines);
            chosen += usize::from(route_cost(&picked.curve, from, to, &text, &[]).0 > 0);
            lines.push(picked.curve);
        }
        (plain, chosen)
    }

    fn rect(id: &str, x: f64, y: f64, w: f64, h: f64) -> Rect {
        Rect {
            id: id.into(),
            x,
            y,
            w,
            h,
        }
    }

    /// From a report: a topic directly above another, so the plain bow runs through the first one's list.
    #[test]
    fn a_connection_goes_around_its_own_topics_list() {
        let (top, below) = (
            rect("top", 100.0, 100.0, 200.0, 40.0),
            rect("below", 100.0, 300.0, 200.0, 40.0),
        );
        let text: Vec<(String, Area)> = [
            ("top", &top),
            ("below", &below),
            ("row1", &rect("row1", 100.0, 150.0, 200.0, 30.0)),
            ("row2", &rect("row2", 100.0, 190.0, 200.0, 30.0)),
        ]
        .iter()
        .map(|(id, r)| ((*id).to_string(), area(r)))
        .collect();
        let (x, y) = (area(&top), area(&below));
        let (cx, cy) = (
            [x.x + x.w / 2.0, x.y + x.h / 2.0],
            [y.x + y.w / 2.0, y.y + y.h / 2.0],
        );
        let plain = bow(edge_point(x, cx, cy), edge_point(y, cy, cx), 0.15);
        assert!(
            route_cost(&plain.curve, "top", "below", &text, &[]).0 > 0,
            "the case must start out crossing"
        );

        let chosen = clear_bow(&top, &below, "top", "below", false, &text, &[]);
        assert_eq!(route_cost(&chosen.curve, "top", "below", &text, &[]).0, 0);

        // The way back keeps off the first line rather than lying along it.
        let back = clear_bow(
            &below,
            &top,
            "below",
            "top",
            false,
            &text,
            &[chosen.curve.clone()],
        );
        assert_eq!(
            route_cost(&back.curve, "below", "top", &text, &[chosen.curve]),
            (0, 0)
        );
    }

    /// From a report: two opposite arrows between neighbours closed into an unreadable sliver.
    #[test]
    fn opposite_connections_run_apart_all_the_way() {
        let (left, right) = (
            rect("left", 0.0, 0.0, 100.0, 40.0),
            rect("right", 230.0, 0.0, 100.0, 40.0),
        );
        let out = clear_bow(&left, &right, "left", "right", true, &[], &[]);
        let back = clear_bow(
            &right,
            &left,
            "right",
            "left",
            true,
            &[],
            &[out.curve.clone()],
        );
        for p in &out.curve {
            let nearest = back
                .curve
                .iter()
                .map(|q| (p[0] - q[0]).hypot(p[1] - q[1]))
                .fold(f32::MAX, f32::min);
            assert!(nearest >= 20.0, "{nearest} apart at {p:?}");
        }
    }

    #[test]
    fn a_clear_connection_is_left_as_it_was_so_the_board_stays_put() {
        let (left, right) = (
            rect("left", 0.0, 0.0, 100.0, 40.0),
            rect("right", 400.0, 0.0, 100.0, 40.0),
        );
        let (x, y) = (area(&left), area(&right));
        let (cx, cy) = (
            [x.x + x.w / 2.0, x.y + x.h / 2.0],
            [y.x + y.w / 2.0, y.y + y.h / 2.0],
        );
        assert_eq!(
            clear_bow(&left, &right, "left", "right", false, &[], &[]).curve,
            bow(edge_point(x, cx, cy), edge_point(y, cy, cx), 0.15).curve
        );
    }

    #[test]
    fn recorded_boards_have_no_more_lines_over_text_than_before() {
        let goldens: serde_json::Value =
            serde_json::from_str(include_str!("../fixtures/goldens.json")).unwrap();
        let (mut boards, mut plain, mut chosen) = (0, 0, 0);
        let mut count = |ops: &[String]| {
            let l = grown(&ops.iter().map(String::as_str).collect::<Vec<_>>());
            let (p, c) = over_text(&l);
            (plain, chosen, boards) = (plain + p, chosen + c, boards + 1);
        };
        let (mut file, mut ops) = (String::new(), vec![]);
        for step in goldens["steps"].as_array().unwrap() {
            if step["file"].as_str() != Some(file.as_str()) {
                count(&ops);
                ops.clear();
                file = step["file"].as_str().unwrap().to_string();
            }
            ops.push(step["ops"].as_str().unwrap().to_string());
        }
        count(&ops);
        for case in goldens["stress"].as_array().unwrap() {
            count(
                &case["ops"]
                    .as_str()
                    .unwrap()
                    .lines()
                    .map(str::to_string)
                    .collect::<Vec<_>>(),
            );
        }
        println!("{boards} boards: {plain} connections over text before, {chosen} now");
        assert!(chosen <= plain);
    }
}
