//! A board as filled shapes: the same layout and pen as on screen, written out as SVG or PNG.

use anyhow::{Context, Result};
use alcyo_board::board_layout::{Bounds, StableLayout};
use alcyo_board::compose::{compose, Piece, Style};
use alcyo_board::glyphs::{Glyphs, Pt};
use alcyo_board::board_layout::Layout;
use alcyo_board::graph::{Clip, Graph};
use alcyo_board::pen::{outline, Rng};
use alcyo_board::sugiyama::first_diagram;
use alcyo_meetings::PageImage;
use serde_json::Value;
use std::collections::HashMap;
use std::fmt::Write;
use tiny_skia::{BlendMode, Color, FillRule, FilterQuality, IntSize, Paint, PathBuilder, Pixmap, PixmapPaint, Transform};

/// Room around the ink in a picture.
const PADDING: f64 = 48.0;
const PNG_SCALE: f64 = 2.0;
const PNG_MAX_SIDE: f64 = 8000.0;

/// A board laid out, not yet drawn. Drawing a big board takes a while, so it can happen elsewhere.
pub struct Composed {
    pub(crate) pieces: Vec<Piece>,
    pub(crate) bounds: Bounds,
    /// Where the newest things on the board are: the last few nodes added, as laid out.
    pub(crate) latest: Option<Bounds>,
    pub(crate) page: Option<Page>,
    pub(crate) pictures: Vec<Picture>,
    /// The paper it is drawn on, as the hand it was written in has it: white for white paper and black ink.
    pub(crate) paper: u32,
}

/// A clip's picture where its card is on the board: its part of the page, cut out as an image of its own.
#[derive(Clone)]
pub struct Picture {
    pub image: PageImage,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// The page pictures a board's clips are cut from, by the name the meeting keeps them under; the board's own
/// page is under the empty name, as a clip the model cut names it.
pub type Sources = HashMap<String, PageImage>;

/// A clip's part of its page as a PNG, or None if the picture cannot be read.
pub(crate) fn cut(image: &PageImage, clip: &Clip) -> Option<PageImage> {
    let page = image::load_from_memory(&image.bytes).ok()?;
    let (sx, sy) = (f64::from(page.width()) / clip.pw, f64::from(page.height()) / clip.ph);
    let x = (clip.x * sx).floor().max(0.0) as u32;
    let y = (clip.y * sy).floor().max(0.0) as u32;
    let w = ((clip.w * sx).ceil() as u32).clamp(1, page.width().saturating_sub(x).max(1));
    let h = ((clip.h * sy).ceil() as u32).clamp(1, page.height().saturating_sub(y).max(1));
    let mut png = std::io::Cursor::new(vec![]);
    page.crop_imm(x, y, w, h).write_to(&mut png, image::ImageFormat::Png).ok()?;
    Some(PageImage { mime: "image/png".into(), bytes: png.into_inner() })
}

/// Each clip card's picture on a laid-out board, by the clip's id. `cuts` keeps pictures already cut, as a
/// replay meets the same clip at every step.
pub(crate) fn pictures(graph: &Graph, laid: &Layout, sources: &Sources, cuts: &mut HashMap<String, Option<PageImage>>) -> Vec<(String, Picture)> {
    let mut out = vec![];
    for card in &laid.clips {
        let Some(clip) = graph.nodes.iter().find(|n| n.id == card.id).and_then(|n| n.clip()) else { continue };
        let key = format!("{}|{}|{}|{}|{}", clip.src, clip.x, clip.y, clip.w, clip.h);
        let image = cuts.entry(key).or_insert_with(|| sources.get(&clip.src).and_then(|page| cut(page, &clip))).clone();
        if let Some(image) = image {
            out.push((card.id.clone(), Picture { image, x: card.x, y: card.y, w: card.w, h: card.h }));
        }
    }
    out
}

/// An imported page under a board, with its size on the board.
#[derive(Clone)]
pub struct Page {
    pub image: PageImage,
    pub w: f64,
    pub h: f64,
}

pub struct Shape {
    pub outline: Vec<Pt>,
    pub style: Style,
}

pub struct Drawn {
    /// In the order they are painted: highlights first, so ink stays on top.
    pub strokes: Vec<Shape>,
    pub bounds: Bounds,
    pub page: Option<Page>,
    pub pictures: Vec<Picture>,
    /// The paper under it all.
    pub paper: u32,
}

/// Lay a board out from where its things already are, leaving the live layout alone.
pub fn compose_board(graph: &Graph, memory: &Value, image: Option<&PageImage>, sources: &Sources, glyphs: &mut Glyphs) -> Composed {
    let mut layout = StableLayout::default();
    layout.restore(memory);
    let laid = layout.layout(graph, &mut first_diagram);
    let (pieces, _) = compose(graph, &laid, glyphs);
    let page = image.zip(graph.underlay()).map(|(image, (w, h))| Page { image: image.clone(), w, h });
    let pictures = pictures(graph, &laid, sources, &mut HashMap::new()).into_iter().map(|(_, p)| p).collect();
    let latest = latest_area(graph, &laid);
    Composed { pieces, bounds: laid.bounds, latest, page, pictures, paper: glyphs.paper() }
}

/// How many of the newest nodes the floating board keeps in view when it cannot show all of the board legibly.
const LATEST_NODES: usize = 3;

/// The area the newest nodes take on the board: the last [`LATEST_NODES`] the graph holds (it keeps them in the
/// order they were added) that were laid out.
fn latest_area(graph: &Graph, laid: &Layout) -> Option<Bounds> {
    let rects: Vec<&alcyo_board::board_layout::Rect> = graph.nodes.iter().rev().filter_map(|n| laid.anchors.get(&n.id)).take(LATEST_NODES).collect();
    let first = rects.first()?;
    let mut b = Bounds { x0: first.x, y0: first.y, x1: first.x + first.w, y1: first.y + first.h };
    for r in &rects[1..] {
        b.x0 = b.x0.min(r.x);
        b.y0 = b.y0.min(r.y);
        b.x1 = b.x1.max(r.x + r.w);
        b.y1 = b.y1.max(r.y + r.h);
    }
    Some(b)
}

impl Composed {
    /// Where the newest things on the board are, if anything is laid out.
    pub fn latest(&self) -> Option<Bounds> {
        self.latest.clone()
    }
}

impl Composed {
    pub fn draw(self) -> Drawn {
        let mut strokes = vec![];
        for piece in &self.pieces {
            // The same seed in the same order gives the same wobble as on screen.
            let mut r = Rng::new(&piece.seed);
            for line in &piece.lines {
                let inked = line.inked(&mut r);
                strokes.push(Shape { outline: outline(&inked, 1.0), style: line.style });
            }
        }
        strokes.sort_by_key(|s| !s.style.under);
        Drawn { strokes, bounds: self.bounds, page: self.page, pictures: self.pictures, paper: self.paper }
    }
}

impl Drawn {
    /// The area a picture shows, as left, top, width and height.
    pub fn frame(&self, padding: f64) -> (f64, f64, f64, f64) {
        let b = &self.bounds;
        (b.x0 - padding, b.y0 - padding, b.x1 - b.x0 + 2.0 * padding, b.y1 - b.y0 + 2.0 * padding)
    }
}

/// XML cannot hold control characters, which a saved title might.
pub(crate) fn xml_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '\t' | '\n' | '\r' => out.push(c),
            c if (c as u32) < 0x20 || c == '\u{fffe}' || c == '\u{ffff}' => out.push('\u{fffd}'),
            c => out.push(c),
        }
    }
    out
}

fn same_paint(a: Style, b: Style) -> bool {
    a.rgb == b.rgb && a.alpha == b.alpha && a.under == b.under
}

pub fn svg(board: &Drawn, title: &str) -> String {
    let (x, y, w, h) = board.frame(PADDING);
    let mut out = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="{x} {y} {w} {h}" width="{}" height="{}"><title>{}</title><rect x="{x}" y="{y}" width="{w}" height="{h}" fill="#{:06x}"/>"##,
        w.round(),
        h.round(),
        xml_text(title),
        board.paper,
    );
    if let Some(page) = &board.page {
        let _ = write!(out, r#"<image href="{}" x="0" y="0" width="{}" height="{}" preserveAspectRatio="none"/>"#, page.image.data_url(), page.w, page.h);
    }
    for p in &board.pictures {
        let _ = write!(out, r#"<image href="{}" x="{}" y="{}" width="{}" height="{}" preserveAspectRatio="none"/>"#, p.image.data_url(), p.x, p.y, p.w, p.h);
    }
    let mut open: Option<Style> = None;
    for stroke in &board.strokes {
        if !open.is_some_and(|style| same_paint(style, stroke.style)) {
            if open.is_some() {
                out.push_str("</g>");
            }
            let style = stroke.style;
            let blend = if style.under { r#" style="mix-blend-mode:multiply""# } else { "" };
            let _ = write!(out, r##"<g fill="#{:06x}" opacity="{}"{blend}>"##, style.rgb, style.alpha);
            open = Some(style);
        }
        let Some((first, rest)) = stroke.outline.split_first() else { continue };
        let _ = write!(out, r#"<path d="M{:.2} {:.2}"#, first[0], first[1]);
        for p in rest {
            let _ = write!(out, "L{:.2} {:.2}", p[0], p[1]);
        }
        out.push_str(r#"Z"/>"#);
    }
    if open.is_some() {
        out.push_str("</g>");
    }
    out.push_str("</svg>");
    out
}

pub(crate) fn page_pixmap(image: &PageImage) -> Result<Pixmap> {
    let decoded = image::load_from_memory(&image.bytes).context("reading the page image")?.to_rgba8();
    let (w, h) = decoded.dimensions();
    let mut data = decoded.into_raw();
    // tiny-skia keeps its colours multiplied by their alpha.
    for p in data.chunks_exact_mut(4) {
        let a = u16::from(p[3]);
        for c in &mut p[..3] {
            *c = (u16::from(*c) * a / 255) as u8;
        }
    }
    Pixmap::from_vec(data, IntSize::from_wh(w, h).context("the page image has no size")?).context("the page image is too big")
}

pub fn png(board: &Drawn) -> Result<Vec<u8>> {
    let (x, y, w, h) = board.frame(PADDING);
    let scale = PNG_SCALE.min(PNG_MAX_SIDE / w.max(h));
    let mut canvas = Pixmap::new((w * scale).round().max(1.0) as u32, (h * scale).round().max(1.0) as u32).context("the picture is too big to make")?;
    let [_, r, g, b] = board.paper.to_be_bytes();
    canvas.fill(Color::from_rgba8(r, g, b, 255));
    let at = Transform::from_translate(-x as f32, -y as f32).post_scale(scale as f32, scale as f32);
    if let Some(page) = &board.page {
        let picture = page_pixmap(&page.image)?;
        let fit = Transform::from_scale((page.w / f64::from(picture.width())) as f32, (page.h / f64::from(picture.height())) as f32).post_concat(at);
        canvas.draw_pixmap(0, 0, picture.as_ref(), &PixmapPaint { opacity: 1.0, blend_mode: BlendMode::SourceOver, quality: FilterQuality::Bilinear }, fit, None);
    }
    for p in &board.pictures {
        draw_picture(&mut canvas, p, at)?;
    }
    for stroke in &board.strokes {
        fill_stroke(&mut canvas, &stroke.outline, stroke.style, at);
    }
    canvas.encode_png().context("encoding the picture")
}

/// A clip's picture on a canvas, stretched over its card.
pub(crate) fn draw_picture(canvas: &mut Pixmap, p: &Picture, at: Transform) -> Result<()> {
    let picture = page_pixmap(&p.image)?;
    let fit = Transform::from_scale((p.w / f64::from(picture.width())) as f32, (p.h / f64::from(picture.height())) as f32).post_translate(p.x as f32, p.y as f32).post_concat(at);
    canvas.draw_pixmap(0, 0, picture.as_ref(), &PixmapPaint { opacity: 1.0, blend_mode: BlendMode::SourceOver, quality: FilterQuality::Bilinear }, fit, None);
    Ok(())
}

/// One stroke's outline, filled in its color; a highlight multiplies, as a marker does over ink.
pub(crate) fn fill_stroke(canvas: &mut Pixmap, outline: &[Pt], style: Style, at: Transform) {
    let Some((first, rest)) = outline.split_first() else { return };
    let mut path = PathBuilder::new();
    path.move_to(first[0], first[1]);
    for p in rest {
        path.line_to(p[0], p[1]);
    }
    path.close();
    let Some(path) = path.finish() else { return };
    let [_, r, g, b] = style.rgb.to_be_bytes();
    let mut paint = Paint::default();
    paint.set_color_rgba8(r, g, b, (style.alpha * 255.0) as u8);
    paint.anti_alias = true;
    if style.under {
        paint.blend_mode = BlendMode::Multiply;
    }
    canvas.fill_path(&path, &paint, FillRule::Winding, at, None);
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use alcyo_board::graph::parse_ops;

    pub(crate) fn board(ops: &str) -> Drawn {
        let mut g = Graph::default();
        g.apply(&parse_ops(ops));
        let mut glyphs = Glyphs::from_checkout(std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))).unwrap();
        compose_board(&g, &Value::Null, None, &Sources::new(), &mut glyphs).draw()
    }

    /// White paper and black ink reaches the files: the paper of a PNG and an SVG is white, what the board wrote
    /// is black, and a stroke drawn by hand in green stays green.
    #[test]
    fn white_paper_and_black_ink_reaches_the_pictures_and_a_hand_keeps_its_colour() {
        use alcyo_board::glyphs::{HanziSource, Writing};
        let mut g = Graph::default();
        g.apply(&parse_ops("T 「Plan」\nL 「Plan」 「why now」"));
        g.annotate(alcyo_board::graph::Annotation { tool: "pen".into(), color: Some(0x2f_9e_44), points: vec![[0.0, 0.0], [40.0, 10.0]], ..Default::default() });
        let source = HanziSource::Directory(std::env::temp_dir().join("alcyo-no-glyphs"));
        let mut glyphs = Glyphs::load(source.clone()).unwrap();
        assert_eq!(compose_board(&g, &Value::Null, None, &Sources::new(), &mut glyphs).draw().paper, alcyo_board::compose::PAPER, "as before unless chosen");
        let mut glyphs = Glyphs::load(source.with_writing(Writing { mono: true, ..Writing::default() })).unwrap();
        let drawn = compose_board(&g, &Value::Null, None, &Sources::new(), &mut glyphs).draw();
        assert_eq!(drawn.paper, 0xff_ff_ff);
        assert!(svg(&drawn, "t").contains(r##"fill="#ffffff""##));
        let picture = image::load_from_memory(&png(&drawn).unwrap()).unwrap().to_rgb8();
        assert_eq!(picture.get_pixel(0, 0).0, [255, 255, 255]);
        let colours: std::collections::HashSet<u32> = drawn.strokes.iter().map(|s| s.style.rgb).collect();
        assert_eq!(colours, [0x00_00_00, 0x2f_9e_44].into_iter().collect(), "true black, and the hand's green: {colours:x?}");
        let file = svg(&drawn, "t");
        assert!(file.contains(r##"<g fill="#000000""##) && file.contains(r##"<g fill="#2f9e44""##) && !file.contains("#1e1e1e"));
        // In colour the board's black is the marker's soft one, as before.
        let mut glyphs = Glyphs::load(HanziSource::Directory(std::env::temp_dir().join("alcyo-no-glyphs"))).unwrap();
        let before = compose_board(&g, &Value::Null, None, &Sources::new(), &mut glyphs).draw();
        assert!(before.strokes.iter().any(|s| s.style.rgb == 0x1e_1e_1e) && before.strokes.iter().all(|s| s.style.rgb != 0x00_00_00));
    }

    #[test]
    fn drawing_the_same_board_twice_gives_the_same_ink() {
        let (a, b) = (board("E 「用户」 -> 「网关」"), board("E 「用户」 -> 「网关」"));
        assert!(!a.strokes.is_empty());
        assert_eq!(a.strokes.len(), b.strokes.len());
        assert_eq!(a.strokes[0].outline, b.strokes[0].outline);
    }

    #[test]
    fn highlights_are_painted_before_the_ink() {
        let drawn = board("T 「话题」\nL 「话题」 「条目」\nM 「条目」 高亮");
        let first_ink = drawn.strokes.iter().position(|s| !s.style.under).unwrap();
        assert!(drawn.strokes[first_ink..].iter().all(|s| !s.style.under));
    }

    #[test]
    fn an_svg_has_its_title_escaped_and_every_group_closed() {
        let out = svg(&board("E 「用户」 -> 「网关」"), "a<b>&c\u{1}");
        assert!(out.contains("<title>a&lt;b&gt;&amp;c\u{fffd}</title>"));
        assert_eq!(out.matches("<g ").count(), out.matches("</g>").count());
        assert!(out.ends_with("</svg>"));
    }

    #[test]
    fn a_png_has_room_around_the_board_and_a_size_limit() {
        let drawn = board("E 「用户」 -> 「网关」");
        let bytes = png(&drawn).unwrap();
        assert_eq!(&bytes[1..4], b"PNG");
        let width = u32::from_be_bytes(bytes[16..20].try_into().unwrap());
        let (_, _, w, _) = drawn.frame(PADDING);
        assert_eq!(width, (w * 2.0).round() as u32);
        let huge = Drawn { strokes: vec![], bounds: Bounds { x0: 0.0, y0: 0.0, x1: 20000.0, y1: 10.0 }, page: None, pictures: vec![], paper: 0xff_ff_ff };
        let bytes = png(&huge).unwrap();
        assert_eq!(u32::from_be_bytes(bytes[16..20].try_into().unwrap()), 8000);
    }

    #[test]
    fn a_clip_shows_its_part_of_the_page_in_svg_and_png() {
        // A page red on its left half and blue on its right, and a clip of the blue half.
        let mut picture = image::RgbaImage::new(200, 100);
        for (x, _, p) in picture.enumerate_pixels_mut() {
            *p = if x < 100 { image::Rgba([220, 30, 30, 255]) } else { image::Rgba([30, 30, 220, 255]) };
        }
        let mut bytes = std::io::Cursor::new(vec![]);
        picture.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
        let page = PageImage { mime: "image/png".into(), bytes: bytes.into_inner() };
        let mut g = Graph::default();
        g.extra.insert("underlay".into(), serde_json::json!({ "w": 400.0, "h": 200.0 }));
        let id = g.add_clip("blue", "", &Clip { src: String::new(), pw: 400.0, ph: 200.0, x: 210.0, y: 10.0, w: 180.0, h: 180.0 });
        g.place(&id, 0.0, 400.0);
        let mut sources = Sources::new();
        sources.insert(String::new(), page.clone());
        let mut glyphs = Glyphs::from_checkout(std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))).unwrap();
        let drawn = compose_board(&g, &Value::Null, Some(&page), &sources, &mut glyphs).draw();
        assert_eq!(drawn.pictures.len(), 1);
        let cut = image::load_from_memory(&drawn.pictures[0].image.bytes).unwrap().to_rgba8();
        assert!(cut.pixels().all(|p| p.0[2] > 200 && p.0[0] < 60), "only the blue half was cut");
        assert_eq!(svg(&drawn, "t").matches("<image ").count(), 2, "the page and the clip");
        // The card, in the PNG: blue where it sits, below the page.
        let png_bytes = png(&drawn).unwrap();
        let shown = image::load_from_memory(&png_bytes).unwrap().to_rgba8();
        let (x, y, _, _) = drawn.frame(PADDING);
        let scale = f64::from(shown.width()) / drawn.frame(PADDING).2;
        let p = drawn.pictures[0].clone();
        let at = |bx: f64, by: f64| shown.get_pixel(((bx - x) * scale) as u32, ((by - y) * scale) as u32).0;
        let middle = at(p.x + p.w / 2.0, p.y + p.h / 2.0);
        assert!(middle[2] > 180 && middle[0] < 90, "{middle:?}");
        // Without its picture the clip still has its frame, and nothing breaks.
        let bare = compose_board(&g, &Value::Null, Some(&page), &Sources::new(), &mut glyphs).draw();
        assert!(bare.pictures.is_empty() && !bare.strokes.is_empty());
    }
}
