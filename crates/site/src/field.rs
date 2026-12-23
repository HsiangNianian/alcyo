//! The stroke field: short words in the languages Alcyo hears, written in stroke order behind the opening and in
//! the closing frame. Rows of cells at three depths drift at their own pace and thin away from a focus; each cell
//! writes a word, holds it, fades it out whole and takes another. No word shows twice at once, a cell doesn't take
//! back a word it had lately, and a word never runs into the next cell of its row, nor into a word of any layer
//! that shows while it does (two words over each other read as one smudge, even with one of them blurred): a
//! cell whose word would stays empty for that life, and the nearer layers pick first. Words near the pointer
//! lean away and turn red. The field draws only while it is on screen.
//!
//! In the opening the field is kept sparse and given depth: the far layers draw on a canvas behind that the page
//! blurs once in CSS (and that is redrawn at half the rate), the near layer stays sharp in front, and no word
//! comes near the lines of text. When the page opens the cells fill one by one as each starts a new life.

use crate::util::{observer, on_passive, still, win, Pt};
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::rc::Rc;
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::JsFuture;
use web_sys::{CanvasRenderingContext2d, HtmlCanvasElement, PointerEvent};

/// A word laid out in em units, y down, with its language: 0 Latin script, 1 Japanese, 2 Korean, 3 Chinese.
pub struct Word {
    lang: u8,
    width: f64,
    strokes: Vec<Vec<Pt>>,
    /// Each stroke's length, and all of them together, so the pen writes at an even pace.
    lengths: Vec<f64>,
    total: f64,
}

/// The words, from scripts/site-field-words.py: the app's own handwriting (Excalifont with its accents, KanjiVG,
/// Xiaolai Hangul, hanzi-writer-data), each glyph stored once. The page fetches them after it has painted.
pub fn parse(b: &[u8]) -> Vec<Word> {
    let at = Cell::new(0usize);
    let byte = || {
        at.set(at.get() + 1);
        b[at.get() - 1]
    };
    let u16_ = || u16::from_le_bytes([byte(), byte()]);
    let num = || f64::from(byte()) / 255.0 * 1.6 - 0.2;
    let glyphs: Vec<(f64, Vec<Vec<Pt>>)> = (0..u16_())
        .map(|_| {
            let advance = f64::from(u16_()) / 1000.0;
            let strokes = (0..byte()).map(|_| (0..byte()).map(|_| (num(), num())).collect()).collect();
            (advance, strokes)
        })
        .collect();
    (0..u16_())
        .map(|_| {
            let lang = byte();
            let mut x = 0.0;
            let mut strokes: Vec<Vec<Pt>> = vec![];
            for _ in 0..byte() {
                let (advance, s) = &glyphs[usize::from(u16_())];
                strokes.extend(s.iter().map(|st| st.iter().map(|&(px, py)| (x + px, py)).collect::<Vec<Pt>>()));
                x += advance;
            }
            let lengths: Vec<f64> = strokes.iter().map(|s| s.windows(2).map(|w| (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1)).sum::<f64>().max(0.04)).collect();
            let total = lengths.iter().sum();
            Word { lang, width: x, strokes, lengths, total }
        })
        .collect()
}

/// How often each language is picked, out of 100: Latin-script languages, Japanese, Korean and Chinese.
const MIX: [u32; 4] = [45, 20, 20, 15];

struct Layer {
    /// The spacing of cells and rows, in pixels on a wide screen, and the em as a share of it.
    step: f64,
    size: f64,
    alpha: f64,
    width: f64,
    /// Pixels a second the rows drift left.
    drift: f64,
}

const LAYERS: [Layer; 3] = [
    Layer { step: 40.0, size: 0.5, alpha: 0.22, width: 0.9, drift: 5.0 },
    Layer { step: 58.0, size: 0.62, alpha: 0.75, width: 1.15, drift: 9.0 },
    Layer { step: 92.0, size: 0.66, alpha: 1.0, width: 1.5, drift: 14.0 },
];

/// How a field is thinned and shaded, per layer: the gap between cells and between rows (as multiples of the
/// layer's step), how strongly it shows, and how often a word is red. Layers below `back` draw on the canvas
/// behind, which the page blurs.
pub struct Look {
    gap: [f64; 3],
    row: [f64; 3],
    alpha: [f64; 3],
    hot: [f64; 3],
    back: usize,
}

/// The closing frame: every layer at full density on one canvas.
pub const FULL: Look = Look { gap: [1.0; 3], row: [1.5; 3], alpha: [1.0; 3], hot: [0.07; 3], back: 0 };
/// The opening: the two far layers sparse, soft and blurred behind; the near one sharp and sparser still.
pub const DEPTH: Look = Look { gap: [1.7, 1.7, 2.0], row: [1.6, 1.7, 2.1], alpha: [0.62, 0.52, 0.50], hot: [0.0, 0.0, 0.06], back: 2 };

/// How long a word lives, in seconds: written over the first 45 %, faded over the last 14 %.
const CYCLE: f64 = 1.0 / 0.14;

/// How far, in pixels, a word fades out as it comes near the opening's text, on a wide screen and on a phone,
/// where there is less room around it.
const MARGIN: [f64; 2] = [70.0, 24.0];

/// Whether two boxes, as (left, top, right, bottom), come within `pad` of each other.
fn overlap(a: (f64, f64, f64, f64), b: (f64, f64, f64, f64), pad: f64) -> bool {
    a.0 < b.2 + pad && b.0 < a.2 + pad && a.1 < b.3 + pad && b.1 < a.3 + pad
}

struct Slot {
    x: f64,
    y: f64,
    /// How far this cell's row runs, so the drift wraps it around.
    span: f64,
    layer: usize,
    em: f64,
    /// The widest word that fits before the next cell of the row, in ems.
    room: f64,
    seed: f64,
    hot: bool,
    word: usize,
    /// The word's life it is in, whether it showed on the last frame, and whether it holds a word in this life
    /// (it doesn't when its word would have run into another).
    life: i64,
    shown: bool,
    held: bool,
    recent: VecDeque<usize>,
}

/// A canvas and its context.
struct Surface {
    canvas: HtmlCanvasElement,
    ctx: CanvasRenderingContext2d,
}

impl Surface {
    fn new(e: web_sys::Element) -> Option<Self> {
        let canvas = e.dyn_into::<HtmlCanvasElement>().ok()?;
        let ctx = canvas.get_context("2d").ok().flatten()?.dyn_into::<CanvasRenderingContext2d>().ok()?;
        Some(Surface { canvas, ctx })
    }

    fn size(&self, w: f64, h: f64, scale: f64) {
        self.canvas.set_width((w * scale) as u32);
        self.canvas.set_height((h * scale) as u32);
        let _ = self.ctx.set_transform(scale, 0.0, 0.0, scale, 0.0, 0.0);
    }
}

struct Field {
    front: Surface,
    /// The canvas behind, for the far layers, when the look has one.
    back: Option<Surface>,
    look: &'static Look,
    words: Rc<Vec<Word>>,
    by_lang: [Vec<usize>; 4],
    slots: Vec<Slot>,
    /// How many shown cells hold each word.
    showing: Vec<u8>,
    /// Where the focus sits, as a share of the width and height, on a wide screen and on a phone.
    at: [(f64, f64); 2],
    focus: (f64, f64),
    /// Whether the page's navigation floats over this field, and how far down the band kept clear for it runs.
    under_nav: bool,
    clear: f64,
    /// The opening's lines of text and its buttons, padded, which no word comes near.
    keep: Vec<(f64, f64, f64, f64)>,
    /// When the field started: until a cell starts its next life, it stays empty, so the words write themselves
    /// on one by one instead of all appearing at once.
    born: f64,
    w: f64,
    h: f64,
    pointer: (f64, f64),
    rng: u32,
}

impl Field {
    fn random(&mut self) -> f64 {
        // xorshift32 from a fixed seed: the same field each time the page opens, which screenshots rely on.
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 17;
        self.rng ^= self.rng << 5;
        f64::from(self.rng) / f64::from(u32::MAX)
    }

    fn lang(&mut self) -> usize {
        let mut pick = (self.random() * 100.0) as u32;
        MIX.iter().position(|&m| if pick < m { true } else { pick -= m; false }).unwrap_or(0)
    }

    /// The opening's text and its numbers, as the boxes of their lines, in the canvas's coordinates.
    fn measure(&mut self) {
        self.keep.clear();
        if !self.under_nav {
            return;
        }
        let r = self.front.canvas.get_bounding_client_rect();
        let (px, py) = if self.phone() { (8.0, 4.0) } else { (24.0, 14.0) };
        let mut boxes: Vec<web_sys::DomRect> = vec![];
        // The lines of text themselves, not the blocks they sit in, so a word may sit beside a short line. The
        // live board's window covers the words that pass behind it, so only the text beside it counts.
        let walker = crate::util::doc().create_tree_walker_with_what_to_show(&crate::util::q(".hero-copy"), 4);
        let range = crate::util::doc().create_range().ok();
        while let (Some(range), Ok(Some(node))) = (&range, walker.as_ref().map(|w| w.next_node()).unwrap_or(Ok(None))) {
            if node.text_content().is_some_and(|t| t.trim().is_empty()) || range.select_node_contents(&node).is_err() {
                continue;
            }
            if let Some(rects) = range.get_client_rects() {
                boxes.extend((0..rects.length()).filter_map(|i| rects.get(i)));
            }
        }
        // The buttons, whole, and the line under the window.
        boxes.extend(crate::util::qa(".hero-in .btn, .hero-in .live-note").iter().map(|e| e.get_bounding_client_rect()));
        for b in boxes {
            if b.width() >= 1.0 && b.height() >= 1.0 {
                self.keep.push((b.left() - r.left() - px, b.top() - r.top() - py, b.right() - r.left() + px, b.bottom() - r.top() + py));
            }
        }
    }

    fn phone(&self) -> bool {
        self.w < 700.0
    }

    fn setup(&mut self) {
        let r = self.front.canvas.get_bounding_client_rect();
        let dpr = win().device_pixel_ratio().min(2.0);
        (self.w, self.h) = (r.width(), r.height());
        self.front.size(self.w, self.h, dpr);
        // The canvas behind is blurred anyway: one pixel to the CSS pixel is plenty.
        if let Some(b) = &self.back {
            b.size(self.w, self.h, dpr.min(1.0));
        }
        let phone = self.phone();
        let (fx, fy) = self.at[usize::from(phone)];
        self.focus = (self.w * fx, self.h * fy);
        // No word draws behind the navigation, which is see-through at the top of the page.
        self.clear = if self.under_nav { crate::util::q("header.nav").get_bounding_client_rect().bottom() - r.top() - win().scroll_y().unwrap_or(0.0) + 10.0 } else { f64::NEG_INFINITY };
        self.measure();
        self.rng = 0x9e37_79b9;
        self.slots.clear();
        self.showing = vec![0; self.words.len()];
        let mut n: u32 = 0;
        for (layer, l) in LAYERS.iter().enumerate() {
            let step = l.step * if phone { 0.8 } else { 1.0 };
            let em = step * l.size;
            let (gap_k, row_k, hot_k) = (self.look.gap[layer], self.look.row[layer], self.look.hot[layer]);
            let mut y = step * 0.5;
            while y < self.h + step {
                let first = self.slots.len();
                // Each row starts somewhere new, so the words don't line up in columns.
                let mut x = -step * (1.0 + f64::from((n * 29) % 7) / 7.0);
                while x < self.w + step {
                    // The cell is as wide as a word picked the way the field picks them, so the room varies as
                    // the words do.
                    let lang = self.lang();
                    let r = self.random();
                    let list = &self.by_lang[lang];
                    let sample = list[(r * list.len() as f64) as usize % list.len()];
                    let room = self.words[sample].width;
                    let gap = step * (1.5 + self.random() * 1.1) * gap_k;
                    let jy = self.random() - 0.5;
                    let (seed, hot) = (self.random(), self.random() < hot_k);
                    self.slots.push(Slot { x, y: y + jy * step * 0.4, span: 0.0, layer, em, room: room + gap * 0.5 / em, seed, hot, word: usize::MAX, life: i64::MIN, shown: false, held: false, recent: VecDeque::new() });
                    x += room * em + gap;
                    n += 1;
                }
                let span = x + step;
                for c in &mut self.slots[first..] {
                    c.span = span;
                }
                y += step * row_k;
            }
        }
    }

    /// How far the box from (x0, y0) to (x1, y1) is from the opening's text; far away when there is none.
    fn distance(&self, x0: f64, y0: f64, x1: f64, y1: f64) -> f64 {
        self.keep.iter().fold(f64::INFINITY, |d, &(a, b, c, e)| d.min((a - x1).max(x0 - c).max(0.0).hypot((b - y1).max(y0 - e).max(0.0))))
    }

    /// Where cell `c`'s word starts, at its baseline, at time `t`.
    fn position(c: &Slot, t: f64) -> (f64, f64) {
        let l = &LAYERS[c.layer];
        let x = ((c.x + 2.0 * l.step - t * l.drift) % c.span + c.span) % c.span - 2.0 * l.step;
        let y = c.y + (t * 0.3 + c.seed * 6.0).sin() * 3.0 * (c.layer as f64 + 1.0);
        (x, y)
    }

    /// The box cell `c`'s word takes at time `t`.
    fn word_box(&self, c: &Slot, t: f64) -> (f64, f64, f64, f64) {
        let (x, y) = Self::position(c, t);
        (x, y - 0.7 * c.em, x + self.words[c.word].width * c.em, y + 0.6 * c.em)
    }

    /// Whether cell `i`'s new word would run into a word another near cell holds, at any of a few moments
    /// over the rest of its life (the layers drift at their own pace, so a gap can close).
    fn clashes(&self, i: usize, t: f64, life: f64) -> bool {
        let c = &self.slots[i];
        let left = (1.0 - (life - life.floor())) * CYCLE;
        (0..4).any(|k| {
            let at = t + left * f64::from(k) / 3.0;
            let mine = self.word_box(c, at);
            self.slots.iter().enumerate().any(|(j, o)| j != i && o.held && overlap(mine, self.word_box(o, at), 0.12 * c.em.min(o.em)))
        })
    }

    /// Where cell `c` is at time `t`, how strongly it shows (0 is not at all), and how far into its life it is.
    fn place(&self, c: &Slot, t: f64) -> (f64, f64, f64, f64) {
        let (x, y) = Self::position(c, t);
        let dist = ((x - self.focus.0) / self.w).hypot((y - self.focus.1) / self.h);
        let life = t / CYCLE + c.seed * 0.35 - dist * 1.4;
        // The word's top, with room for the lean near the pointer, stays below the clear band; a cell waits for
        // its first new life after the field starts.
        if y - 0.7 * c.em - 14.0 < self.clear || (life - (t - self.born) / CYCLE).floor() == life.floor() {
            return (x, y, 0.0, life);
        }
        let mut fall = (1.0 - dist * 1.55).max(0.0);
        if !self.keep.is_empty() && fall > 0.0 {
            // Words fade as they drift towards the text, and never cross it.
            let room = self.words.get(c.word).map_or(c.room, |w| w.width);
            let near = self.distance(x, y - 0.7 * c.em, x + room * c.em, y + 0.6 * c.em);
            fall *= (near / MARGIN[usize::from(self.phone())]).min(1.0);
        }
        (x, y, if fall <= 0.015 { 0.0 } else { fall }, life)
    }

    /// Give cell `i` a word that fits it, that no shown cell holds and that it hasn't had lately.
    fn choose(&mut self, i: usize) {
        let lang = self.lang();
        let room = self.slots[i].room;
        let fits = |f: &Self, w: usize| f.words[w].width <= room && f.showing[w] == 0 && !f.slots[i].recent.contains(&w);
        let mut free: Vec<usize> = self.by_lang[lang].iter().copied().filter(|&w| fits(self, w)).collect();
        if free.is_empty() {
            free = (0..self.words.len()).filter(|&w| fits(self, w)).collect();
        }
        if free.is_empty() {
            free = (0..self.words.len()).filter(|&w| self.showing[w] == 0).collect();
        }
        let word = free[(self.random() * free.len() as f64) as usize % free.len()];
        let s = &mut self.slots[i];
        s.word = word;
        s.recent.push_back(word);
        if s.recent.len() > 8 {
            s.recent.pop_front();
        }
    }

    /// Advance every cell to time `t`: a cell that comes into view, or starts a new life, takes a new word, unless
    /// it would run into a word already showing; then it stays empty until its next life. The cells are taken
    /// nearest layer first, so a big sharp word is not the one kept out by a faint one behind it.
    fn step(&mut self, t: f64) {
        for i in (0..self.slots.len()).rev() {
            let (_, _, fall, life_at) = self.place(&self.slots[i], t);
            let (shown, life) = (fall > 0.0, life_at.floor() as i64);
            let s = &self.slots[i];
            let fresh = shown && (!s.shown || life != s.life);
            if s.held && (!shown || life != s.life) {
                self.showing[s.word] -= 1;
                self.slots[i].held = false;
            }
            if fresh {
                self.choose(i);
                if !self.clashes(i, t, life_at) {
                    self.showing[self.slots[i].word] += 1;
                    self.slots[i].held = true;
                }
            }
            let s = &mut self.slots[i];
            (s.shown, s.life) = (shown, life);
        }
    }

    /// Draw the front layers, and the ones behind when `behind` is set (they change more slowly, so they are
    /// redrawn less often).
    fn draw(&self, t: f64, still: bool, behind: bool) {
        let split = if self.back.is_some() { self.look.back } else { 0 };
        let surfaces = [Some(&self.front), if behind { self.back.as_ref() } else { None }];
        for s in surfaces.iter().flatten() {
            s.ctx.clear_rect(0.0, 0.0, self.w, self.h);
            s.ctx.set_line_cap("round");
            s.ctx.set_line_join("round");
        }
        for c in &self.slots {
            if !c.held {
                continue;
            }
            let ctx = if c.layer < split {
                match surfaces[1] {
                    Some(b) => &b.ctx,
                    None => continue,
                }
            } else {
                &self.front.ctx
            };
            self.draw_cell(ctx, c, t, still);
        }
        for s in surfaces.iter().flatten() {
            s.ctx.set_global_alpha(1.0);
        }
    }

    fn draw_cell(&self, ctx: &CanvasRenderingContext2d, c: &Slot, t: f64, still: bool) {
        let (mx, my) = self.pointer;
        let (mut x, mut y, fall, life) = self.place(c, t);
        if fall <= 0.0 {
            return;
        }
        let word = &self.words[c.word];
        let layer = &LAYERS[c.layer];
        let local = life - life.floor();
        let written = if still { 1.0 } else { (local / 0.45).min(1.0) };
        let fade = if still || local <= 0.86 { 1.0 } else { 1.0 - (local - 0.86) / 0.14 };
        let (dx, dy) = (x + word.width * c.em / 2.0 - mx, y - my);
        let d = dx.hypot(dy).max(1.0);
        let near = (1.0 - d / 150.0).max(0.0);
        x += dx / d * near * 14.0;
        y += dy / d * near * 14.0;
        ctx.set_global_alpha(((0.1 + 0.85 * fall) * fade * layer.alpha * self.look.alpha[c.layer] + near * 0.6 * fade).min(1.0));
        let ink = if c.hot || near > 0.45 { "#dc4420" } else { "#37302a" };
        ctx.set_stroke_style_str(ink);
        ctx.set_fill_style_str(ink);
        let lw = layer.width + near * 0.6;
        ctx.set_line_width(lw);
        // The pen moves at an even pace through the strokes, in order; near the pointer the word is whole.
        let mut left = if near > 0.2 { 1.0 } else { written } * word.total;
        let top = y - c.em / 2.0;
        for (st, &len) in word.strokes.iter().zip(&word.lengths) {
            if left <= 0.0 {
                break;
            }
            let part = (left / len).min(1.0);
            left -= len;
            let pts: Vec<Pt> = st.iter().map(|&(px, py)| (x + px * c.em, top + py * c.em)).collect();
            // A dot, as an umlaut's, is too short to show as a line at a small size: it is filled.
            if len * c.em < 2.5 {
                ctx.begin_path();
                let _ = ctx.arc(pts[0].0, pts[0].1, lw * 0.8, 0.0, std::f64::consts::TAU);
                ctx.fill();
                continue;
            }
            let n = ((pts.len() as f64 * part).ceil() as usize).clamp(2, pts.len());
            ctx.begin_path();
            ctx.move_to(pts[0].0, pts[0].1);
            for p in &pts[1..n] {
                ctx.line_to(p.0, p.1);
            }
            ctx.stroke();
        }
    }
}

/// Fetch the words from `url`, after the page's first paint.
pub async fn load(url: &str) -> Option<Rc<Vec<Word>>> {
    crate::util::frame().await;
    let response: web_sys::Response = JsFuture::from(win().fetch_with_str(url)).await.ok()?.dyn_into().ok()?;
    if !response.ok() {
        return None;
    }
    let buffer = JsFuture::from(response.array_buffer().ok()?).await.ok()?;
    Some(Rc::new(parse(&js_sys::Uint8Array::new(&buffer).to_vec())))
}

/// Start a field on `canvas`, its focus at `wide` (or `phone` on a narrow screen) as shares of its size. With a
/// `back` canvas and a look that uses one, the far layers draw there.
pub fn start(canvas: web_sys::Element, back: Option<web_sys::Element>, look: &'static Look, words: Rc<Vec<Word>>, wide: (f64, f64), phone: (f64, f64), under_nav: bool) {
    let Some(front) = Surface::new(canvas) else { return };
    let back = back.filter(|_| look.back > 0).and_then(Surface::new);
    let mut by_lang: [Vec<usize>; 4] = Default::default();
    for (i, w) in words.iter().enumerate() {
        by_lang[usize::from(w.lang.min(3))].push(i);
    }
    let canvas = front.canvas.clone();
    let field = Rc::new(RefCell::new(Field { front, back, look, words, by_lang, slots: vec![], showing: vec![], at: [wide, phone], focus: (0.0, 0.0), under_nav, clear: f64::NEG_INFINITY, keep: vec![], born: f64::NEG_INFINITY, w: 0.0, h: 0.0, pointer: (-1e4, -1e4), rng: 1 }));
    field.borrow_mut().setup();
    if still() {
        // Every cell in view shows a whole word.
        let settle = {
            let f = field.clone();
            move || {
                let mut f = f.borrow_mut();
                f.setup();
                f.step(20.0);
                f.draw(20.0, true, true);
            }
        };
        settle();
        on_passive(&win(), "resize", move |_| settle());
        return;
    }
    field.borrow_mut().born = 20.0;
    {
        let f = field.clone();
        on_passive(&win(), "resize", move |_| f.borrow_mut().setup());
    }
    if let Some(host) = canvas.parent_element() {
        let f = field.clone();
        on_passive(&host, "pointermove", move |e| {
            let e: PointerEvent = e.unchecked_into();
            let r = f.borrow().front.canvas.get_bounding_client_rect();
            f.borrow_mut().pointer = (f64::from(e.client_x()) - r.left(), f64::from(e.client_y()) - r.top());
        });
        let f = field.clone();
        on_passive(&host, "pointerleave", move |_| f.borrow_mut().pointer = (-1e4, -1e4));
    }
    // A loop that runs only while the canvas shows, at about thirty frames a second (the canvas behind at
    // fifteen); its clock stops meanwhile.
    let visible = Rc::new(Cell::new(false));
    let running = Rc::new(Cell::new(false));
    let tick: Rc<RefCell<Option<Closure<dyn FnMut(f64)>>>> = Rc::new(RefCell::new(None));
    let (clock, last, frames, measured) = (Cell::new(0.0), Cell::new(f64::NAN), Cell::new(0u32), Cell::new(0.0));
    {
        let (tick2, visible, running, field) = (tick.clone(), visible.clone(), running.clone(), field.clone());
        *tick.borrow_mut() = Some(Closure::new(move |now: f64| {
            if last.get().is_nan() || now - last.get() > 30.0 {
                if !last.get().is_nan() {
                    clock.set(clock.get() + ((now - last.get()) / 1000.0).min(0.1));
                }
                last.set(now);
                let mut f = field.borrow_mut();
                // The headline rises into place and the fonts swap in over the first seconds: the text is
                // measured again meanwhile.
                if clock.get() < 4.0 && clock.get() - measured.get() > 0.4 {
                    measured.set(clock.get());
                    f.measure();
                }
                f.step(clock.get() + 20.0);
                f.draw(clock.get() + 20.0, false, frames.get() % 2 == 0);
                frames.set(frames.get() + 1);
            }
            if visible.get() {
                let _ = win().request_animation_frame(tick2.borrow().as_ref().unwrap().as_ref().unchecked_ref());
            } else {
                running.set(false);
                last.set(f64::NAN);
            }
        }));
    }
    let io = observer(None, None, move |entry, _| {
        visible.set(entry.is_intersecting());
        if entry.is_intersecting() && !running.get() {
            running.set(true);
            let _ = win().request_animation_frame(tick.borrow().as_ref().unwrap().as_ref().unchecked_ref());
        }
    });
    io.observe(&canvas);
}

#[cfg(test)]
mod tests {
    #[test]
    fn boxes_overlap_only_when_they_come_near() {
        let a = (0.0, 0.0, 100.0, 40.0);
        assert!(super::overlap(a, (90.0, 30.0, 150.0, 70.0), 0.0));
        assert!(!super::overlap(a, (110.0, 0.0, 150.0, 40.0), 6.0));
        assert!(super::overlap(a, (104.0, 0.0, 150.0, 40.0), 6.0));
        assert!(!super::overlap(a, (0.0, 50.0, 100.0, 90.0), 6.0));
    }

    #[test]
    fn the_vocabulary_spans_the_languages() {
        let words = super::parse(include_bytes!("../../../landing/field-words.bin"));
        assert!(words.len() >= 450);
        let per = |l: u8| words.iter().filter(|w| w.lang == l).count();
        assert!(per(0) >= 200 && per(1) >= 90 && per(2) >= 90 && per(3) >= 65);
        assert!(words.iter().all(|w| w.width > 0.3 && !w.strokes.is_empty() && w.total > 0.0));
        assert!(words.iter().flat_map(|w| w.strokes.iter().flatten()).all(|p| p.0 > -0.2 && p.1 > -0.2 && p.1 < 1.4));
    }
}
