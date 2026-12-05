//! The board as the iPad's floating window (Picture in Picture) shows it: drawn on the CPU, as the system takes
//! video frames for it and an app in the background may not use the GPU. The live board scaled into the frame,
//! whether it is listening and for how long burnt into the top left, and the last line heard along the bottom
//! when there is one. The frames go to the system as BGRA pixel buffers (crates/ui/src/ipad_pip.rs).

use crate::ink::{draw_picture, fill_stroke, page_pixmap, Drawn};
use alcyo_board::compose::PAPER;
use std::time::{Duration, Instant};
use tiny_skia::{BlendMode, Color, FillRule, FilterQuality, Paint, PathBuilder, Pixmap, PixmapPaint, Rect, Transform};

/// A frame's size in pixels: 16:9, twice the 320 × 180 pt window the system first shows, which a pinch makes
/// about twice as big again.
pub const WIDTH: u32 = 640;
pub const HEIGHT: u32 = 360;

/// Room around the board, and the band the last line takes along the bottom.
const MARGIN: f32 = 18.0;
const CAPTION_H: f32 = 52.0;
/// The status in the top left: its height, and its text's size.
const STATUS_H: f32 = 34.0;
const STATUS_TEXT: f32 = 17.0;
const CAPTION_TEXT: f32 = 19.0;
/// A small board is not blown up past this, so its handwriting keeps the size it has on the iPad, give or take.
const MAX_SCALE: f32 = 1.6;

/// The red of listening (`recording` in crates/ui/src/theme.rs), the grey of a pause, and the ink of text.
const RED: [u8; 3] = [0xe8, 0x43, 0x2a];
const GREY: [u8; 3] = [0x9a, 0x9a, 0x96];
const INK: [u8; 3] = [0x1c, 0x1c, 0x1a];
const MUTED: [u8; 3] = [0x6b, 0x6b, 0x66];

/// What a frame says besides the board, in the interface's language.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Look {
    pub listening: bool,
    /// "Listening" or "Paused".
    pub status: String,
    /// How long it has listened, as the app shows it: "32:10".
    pub clock: String,
    /// The last line heard: who said it, if known, and what.
    pub line: Option<(Option<String>, String)>,
}

/// The fonts text is set in: the interface's, then the one that draws Chinese, Japanese, Korean and Cyrillic.
pub struct Fonts {
    faces: Vec<ttf_parser::Face<'static>>,
    mono: Option<ttf_parser::Face<'static>>,
}

impl Default for Fonts {
    fn default() -> Self {
        let parse = |font: &alcyo_fonts::Embedded| ttf_parser::Face::parse(font.bytes, 0).ok();
        Self { faces: [&alcyo_fonts::DM_SANS, &alcyo_fonts::CJK_REGULAR].into_iter().filter_map(parse).collect(), mono: parse(&alcyo_fonts::JETBRAINS_MONO) }
    }
}

/// Draws an outline of a glyph into a path, flipping it the right way up and scaling it.
struct Outline<'a> {
    path: &'a mut PathBuilder,
    x: f32,
    y: f32,
    k: f32,
}

impl ttf_parser::OutlineBuilder for Outline<'_> {
    fn move_to(&mut self, x: f32, y: f32) {
        self.path.move_to(self.x + x * self.k, self.y - y * self.k);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.path.line_to(self.x + x * self.k, self.y - y * self.k);
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        self.path.quad_to(self.x + x1 * self.k, self.y - y1 * self.k, self.x + x * self.k, self.y - y * self.k);
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        self.path.cubic_to(self.x + x1 * self.k, self.y - y1 * self.k, self.x + x2 * self.k, self.y - y2 * self.k, self.x + x * self.k, self.y - y * self.k);
    }
    fn close(&mut self) {
        self.path.close();
    }
}

impl Fonts {
    /// The face that draws `c`, and its glyph: the first that has it, or the first face's missing glyph.
    fn glyph(&self, c: char, mono: bool) -> Option<(&ttf_parser::Face<'static>, ttf_parser::GlyphId)> {
        let mono = self.mono.as_ref().filter(|_| mono).into_iter();
        let mut faces = mono.chain(self.faces.iter());
        let first = self.faces.first()?;
        faces.find_map(|face| face.glyph_index(c).filter(|g| g.0 != 0).map(|g| (face, g))).or(Some((first, ttf_parser::GlyphId(0))))
    }

    /// How wide `text` is at `size`.
    pub fn measure(&self, text: &str, size: f32, mono: bool) -> f32 {
        text.chars().filter_map(|c| self.glyph(c, mono)).map(|(face, g)| f32::from(face.glyph_hor_advance(g).unwrap_or(0)) * size / f32::from(face.units_per_em())).sum()
    }

    /// `text`, cut short with an ellipsis where it would be wider than `width`.
    pub fn fit(&self, text: &str, size: f32, width: f32) -> String {
        if self.measure(text, size, false) <= width {
            return text.to_string();
        }
        let room = width - self.measure("…", size, false);
        let mut out = String::new();
        let mut used = 0.0;
        for c in text.chars() {
            let w = self.measure(&c.to_string(), size, false);
            if used + w > room {
                break;
            }
            used += w;
            out.push(c);
        }
        format!("{}…", out.trim_end())
    }

    /// Draw `text` with its baseline at `y`, from `x`; gives back where it ended.
    fn draw(&self, canvas: &mut Pixmap, text: &str, x: f32, y: f32, size: f32, rgb: [u8; 3], mono: bool) -> f32 {
        let mut path = PathBuilder::new();
        let mut at = x;
        for c in text.chars() {
            let Some((face, g)) = self.glyph(c, mono) else { continue };
            let k = size / f32::from(face.units_per_em());
            face.outline_glyph(g, &mut Outline { path: &mut path, x: at, y, k });
            at += f32::from(face.glyph_hor_advance(g).unwrap_or(0)) * k;
        }
        if let Some(path) = path.finish() {
            canvas.fill_path(&path, &paint(rgb, 255), FillRule::Winding, Transform::identity(), None);
        }
        at
    }
}

fn paint(rgb: [u8; 3], alpha: u8) -> Paint<'static> {
    let mut paint = Paint::default();
    paint.set_color_rgba8(rgb[0], rgb[1], rgb[2], alpha);
    paint.anti_alias = true;
    paint
}

fn rounded(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<tiny_skia::Path> {
    let r = r.min(w / 2.0).min(h / 2.0);
    let mut p = PathBuilder::new();
    p.move_to(x + r, y);
    p.line_to(x + w - r, y);
    p.quad_to(x + w, y, x + w, y + r);
    p.line_to(x + w, y + h - r);
    p.quad_to(x + w, y + h, x + w - r, y + h);
    p.line_to(x + r, y + h);
    p.quad_to(x, y + h, x, y + h - r);
    p.line_to(x, y + r);
    p.quad_to(x, y, x + r, y);
    p.close();
    p.finish()
}

/// Where the board goes in a frame, and at what scale: all of it, as big as fits between the status and the
/// caption, never bigger than [`MAX_SCALE`]. Gives the transform from board units to frame pixels.
pub fn placement(board: &Drawn, captioned: bool) -> Transform {
    let top = MARGIN + STATUS_H + 6.0;
    let bottom = HEIGHT as f32 - if captioned { CAPTION_H + 6.0 } else { MARGIN };
    let (room_w, room_h) = (WIDTH as f32 - 2.0 * MARGIN, (bottom - top).max(1.0));
    let (x, y, w, h) = board.frame(0.0);
    let (w, h) = (w.max(1.0) as f32, h.max(1.0) as f32);
    let k = (room_w / w).min(room_h / h).min(MAX_SCALE);
    let (left, up) = (MARGIN + (room_w - w * k) / 2.0, top + (room_h - h * k) / 2.0);
    Transform::from_translate(-x as f32, -y as f32).post_scale(k, k).post_translate(left, up)
}

/// One frame: the board (none before anything is drawn), the status and the last line.
pub fn frame(board: Option<&Drawn>, look: &Look, fonts: &Fonts) -> Pixmap {
    let mut canvas = Pixmap::new(WIDTH, HEIGHT).expect("a frame has a size");
    let [_, r, g, b] = PAPER.to_be_bytes();
    canvas.fill(Color::from_rgba8(r, g, b, 255));
    if let Some(board) = board {
        let at = placement(board, look.line.is_some());
        if let Some(page) = &board.page {
            if let Ok(picture) = page_pixmap(&page.image) {
                let fit = Transform::from_scale((page.w / f64::from(picture.width())) as f32, (page.h / f64::from(picture.height())) as f32).post_concat(at);
                canvas.draw_pixmap(0, 0, picture.as_ref(), &PixmapPaint { opacity: 1.0, blend_mode: BlendMode::SourceOver, quality: FilterQuality::Bilinear }, fit, None);
            }
        }
        for p in &board.pictures {
            let _ = draw_picture(&mut canvas, p, at);
        }
        for stroke in &board.strokes {
            fill_stroke(&mut canvas, &stroke.outline, stroke.style, at);
        }
    }
    status(&mut canvas, look, fonts);
    if let Some((who, text)) = &look.line {
        caption(&mut canvas, who.as_deref(), text, fonts);
    }
    canvas
}

/// The dot, the word and the time, on a pale pill so they read over ink.
fn status(canvas: &mut Pixmap, look: &Look, fonts: &Fonts) {
    let (x, y) = (MARGIN, MARGIN);
    let words = fonts.measure(&look.status, STATUS_TEXT, false);
    let time = fonts.measure(&look.clock, STATUS_TEXT, true);
    let w = 14.0 + 10.0 + 8.0 + words + if look.clock.is_empty() { 0.0 } else { 10.0 + time } + 14.0;
    if let Some(pill) = rounded(x, y, w, STATUS_H, STATUS_H / 2.0) {
        canvas.fill_path(&pill, &paint([0xff, 0xff, 0xff], 235), FillRule::Winding, Transform::identity(), None);
    }
    if let Some(dot) = PathBuilder::from_circle(x + 14.0 + 5.0, y + STATUS_H / 2.0, 5.0) {
        canvas.fill_path(&dot, &paint(if look.listening { RED } else { GREY }, 255), FillRule::Winding, Transform::identity(), None);
    }
    let baseline = y + STATUS_H / 2.0 + STATUS_TEXT * 0.36;
    let end = fonts.draw(canvas, &look.status, x + 14.0 + 10.0 + 8.0, baseline, STATUS_TEXT, INK, false);
    if !look.clock.is_empty() {
        fonts.draw(canvas, &look.clock, end + 10.0, baseline, STATUS_TEXT, MUTED, true);
    }
}

/// The last line along the bottom, on white: who said it, then what, cut short to fit.
fn caption(canvas: &mut Pixmap, who: Option<&str>, text: &str, fonts: &Fonts) {
    let top = HEIGHT as f32 - CAPTION_H;
    if let Some(band) = Rect::from_xywh(0.0, top, WIDTH as f32, CAPTION_H) {
        canvas.fill_rect(band, &paint([0xff, 0xff, 0xff], 255), Transform::identity(), None);
    }
    if let Some(rule) = Rect::from_xywh(0.0, top, WIDTH as f32, 1.0) {
        canvas.fill_rect(rule, &paint([0xe4, 0xe4, 0xe0], 255), Transform::identity(), None);
    }
    let baseline = top + CAPTION_H / 2.0 + CAPTION_TEXT * 0.36;
    let mut x = MARGIN;
    if let Some(who) = who.filter(|w| !w.is_empty()) {
        let name = format!("{who} · ");
        x = fonts.draw(canvas, &name, x, baseline, CAPTION_TEXT, MUTED, false);
    }
    let shown = fonts.fit(text, CAPTION_TEXT, WIDTH as f32 - MARGIN - x);
    fonts.draw(canvas, &shown, x, baseline, CAPTION_TEXT, INK, false);
}

/// A frame's pixels as BGRA rows of `stride` bytes, as a Core Video pixel buffer holds them. A frame is opaque,
/// so tiny-skia's premultiplied colours are the colours.
pub fn write_bgra(frame: &Pixmap, out: &mut [u8], stride: usize) {
    let row = frame.width() as usize * 4;
    for (y, src) in frame.data().chunks_exact(row).enumerate() {
        let Some(dst) = out.get_mut(y * stride..y * stride + row) else { break };
        for (d, s) in dst.chunks_exact_mut(4).zip(src.chunks_exact(4)) {
            d.copy_from_slice(&[s[2], s[1], s[0], s[3]]);
        }
    }
}

/// What a frame shows, to tell whether the last one is still right: the board's change count, the last line's
/// place, whether listening, and the second the clock shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Key {
    pub board: u64,
    pub line: usize,
    pub listening: bool,
    pub second: u64,
}

/// When to draw the next frame: only while the floating window is on screen, as soon as what it shows has
/// changed, but no more often than [`Pacer::EVERY`]. The clock changes once a second while listening, so a quiet
/// meeting costs a frame a second, and a paused one none.
#[derive(Default)]
pub struct Pacer {
    shown: Option<(Instant, Key)>,
}

impl Pacer {
    /// At most four frames a second.
    pub const EVERY: Duration = Duration::from_millis(250);

    /// Whether to draw a frame showing `key` now. A frame said to be due is taken as drawn.
    pub fn due(&mut self, now: Instant, visible: bool, key: Key) -> bool {
        if !visible {
            // Shown again, the window gets a fresh frame at once.
            self.shown = None;
            return false;
        }
        match self.shown {
            Some((_, shown)) if shown == key => false,
            Some((at, _)) if now.duration_since(at) < Self::EVERY => false,
            _ => {
                self.shown = Some((now, key));
                true
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ink::tests::board;

    fn look(listening: bool, line: Option<&str>) -> Look {
        Look {
            listening,
            status: if listening { "Listening" } else { "Paused" }.into(),
            clock: "32:10".into(),
            line: line.map(|l| (Some("Chen".to_string()), l.to_string())),
        }
    }

    fn pixel(frame: &Pixmap, x: f32, y: f32) -> [u8; 4] {
        let p = frame.pixel(x as u32, y as u32).unwrap();
        [p.red(), p.green(), p.blue(), p.alpha()]
    }

    fn paper() -> [u8; 4] {
        let [_, r, g, b] = PAPER.to_be_bytes();
        [r, g, b, 255]
    }

    /// Pixels in a band of rows that are not paper or white: ink or text.
    fn inked(frame: &Pixmap, rows: std::ops::Range<u32>) -> usize {
        rows.flat_map(|y| (0..frame.width()).map(move |x| (x, y))).filter(|&(x, y)| {
            let p = pixel(frame, x as f32, y as f32);
            p != paper() && p != [255, 255, 255, 255] && p[0].max(p[1]).max(p[2]) < 200
        }).count()
    }

    #[test]
    fn the_dot_is_red_while_listening_and_grey_when_paused() {
        let fonts = Fonts::default();
        let (x, y) = (MARGIN + 19.0, MARGIN + STATUS_H / 2.0);
        assert_eq!(&pixel(&frame(None, &look(true, None), &fonts), x, y)[..3], &RED);
        assert_eq!(&pixel(&frame(None, &look(false, None), &fonts), x, y)[..3], &GREY);
    }

    #[test]
    fn the_board_is_drawn_between_the_status_and_the_caption() {
        let fonts = Fonts::default();
        let drawn = board("E 「用户」 -> 「网关」");
        let shown = frame(Some(&drawn), &look(true, Some("Education pricing is still open.")), &fonts);
        let middle = (MARGIN + STATUS_H + 6.0) as u32..(HEIGHT as f32 - CAPTION_H - 6.0) as u32;
        assert!(inked(&shown, middle.clone()) > 200, "the board's ink is in the frame");
        // Without a board the same band is bare paper.
        let bare = frame(None, &look(true, Some("Education pricing is still open.")), &fonts);
        assert_eq!(inked(&bare, middle), 0);
        // The board keeps inside the frame's margins.
        let at = placement(&drawn, true);
        let (x, y, w, h) = drawn.frame(0.0);
        let mut corners = [tiny_skia::Point::from_xy(x as f32, y as f32), tiny_skia::Point::from_xy((x + w) as f32, (y + h) as f32)];
        at.map_points(&mut corners);
        assert!(corners[0].x >= MARGIN - 0.01 && corners[1].x <= WIDTH as f32 - MARGIN + 0.01);
        assert!(corners[0].y >= MARGIN + STATUS_H && corners[1].y <= HEIGHT as f32 - CAPTION_H);
    }

    #[test]
    fn the_last_line_is_written_along_the_bottom_only_when_there_is_one() {
        let fonts = Fonts::default();
        let band = (HEIGHT as f32 - CAPTION_H) as u32 + 2..HEIGHT;
        assert!(inked(&frame(None, &look(true, Some("教育版定价还没定。我去问财务。")), &fonts), band.clone()) > 100);
        assert_eq!(inked(&frame(None, &look(true, None), &fonts), band), 0);
    }

    #[test]
    fn a_long_line_is_cut_short_to_fit() {
        let fonts = Fonts::default();
        let long = "Education pricing is still open, and I'll ask finance about it before the next meeting on Friday.".repeat(3);
        let shown = fonts.fit(&long, CAPTION_TEXT, 300.0);
        assert!(shown.ends_with('…'));
        assert!(fonts.measure(&shown, CAPTION_TEXT, false) <= 300.0);
        assert_eq!(fonts.fit("Short.", CAPTION_TEXT, 300.0), "Short.");
        // Chinese is measured with the font that draws it.
        assert!(fonts.measure("定价", CAPTION_TEXT, false) > CAPTION_TEXT);
    }

    #[test]
    fn a_small_board_is_not_blown_up() {
        let drawn = board("T 「话题」");
        let at = placement(&drawn, false);
        assert!(at.sx <= MAX_SCALE + 1e-4);
    }

    #[test]
    fn pixels_go_out_as_bgra_rows_of_the_buffer_s_stride() {
        let mut frame = Pixmap::new(2, 2).unwrap();
        frame.fill(Color::from_rgba8(10, 20, 30, 255));
        let stride = 2 * 4 + 8;
        let mut out = vec![0u8; stride * 2];
        write_bgra(&frame, &mut out, stride);
        assert_eq!(&out[..8], &[30, 20, 10, 255, 30, 20, 10, 255]);
        assert_eq!(&out[8..stride], &[0; 8], "the padding is left alone");
        assert_eq!(&out[stride..stride + 4], &[30, 20, 10, 255]);
        // A buffer too small takes what fits, without panicking.
        let mut short = vec![0u8; 8];
        write_bgra(&frame, &mut short, 8);
        assert_eq!(short, [30, 20, 10, 255, 30, 20, 10, 255]);
    }

    #[test]
    fn frames_are_drawn_when_something_changed_and_only_while_shown() {
        let mut pacer = Pacer::default();
        let t0 = Instant::now();
        let key = Key { board: 1, line: 3, listening: true, second: 10 };
        assert!(!pacer.due(t0, false, key), "nothing while the window is not shown");
        assert!(pacer.due(t0, true, key), "the first frame at once");
        assert!(!pacer.due(t0 + Duration::from_secs(5), true, key), "nothing new, no frame");
        // The clock ticking over is a change, but not sooner than the limit.
        let next = Key { second: 11, ..key };
        assert!(!pacer.due(t0 + Duration::from_millis(100), true, next));
        assert!(pacer.due(t0 + Duration::from_millis(300), true, next));
        let drawn = Key { board: 2, ..next };
        assert!(!pacer.due(t0 + Duration::from_millis(400), true, drawn));
        assert!(pacer.due(t0 + Duration::from_millis(600), true, drawn));
        // Hidden and shown again: a frame at once, even with nothing changed.
        assert!(!pacer.due(t0 + Duration::from_millis(700), false, drawn));
        assert!(pacer.due(t0 + Duration::from_millis(710), true, drawn));
        // Paused, the clock stands still and so do the frames.
        let paused = Key { listening: false, ..drawn };
        assert!(pacer.due(t0 + Duration::from_secs(2), true, paused));
        assert!(!pacer.due(t0 + Duration::from_secs(9), true, paused));
    }
}
