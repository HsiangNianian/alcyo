//! A whole meeting as a PDF: one page per board in vector ink, then the summary and transcript as
//! real text, in the app's own Chinese, Japanese and Korean font (alcyo-fonts) so it reads the same
//! from every computer; a character it lacks is looked for in the system's fonts. Fonts are embedded, cut down
//! to the characters used.

use crate::ink::{Drawn, Page};
use crate::{Doc, Output};
use anyhow::{anyhow, Result};
use alcyo_board::compose::PAPER;
use fontdb::{Database, Family, Query, Weight};
use image::{ColorType, ImageDecoder};
use std::collections::HashMap;
use std::sync::Arc;
use zpdf_font::system::SubstituteHints;
use zpdf_font::FontProvider;
use zpdf_writer::{BlendMode, DocumentBuilder, ImageData, PageHandle, PathPaintOptions, PathSegment, PathStyle, ShapedTextOptions, TextDirection};

/// A4 landscape, in points.
const WIDTH: f32 = 841.89;
const HEIGHT: f32 = 595.28;
const MARGIN: f32 = 38.6;
const BOARD_TOP: f32 = 38.6;
const BOARD_BOTTOM: f32 = 17.5;
const BOARD_SIDE: f32 = 19.3;
const BOARD_PADDING: f64 = 40.0;
const TEXT_TOP: f32 = 45.6;
const HEADER_SIZE: f32 = 9.8;
const HEADER_Y: f32 = 28.0;
const BODY: f32 = 9.8;
const LINE_HEIGHT: f32 = 1.55;
const INK: u32 = 0x1e_1e_1e;
const MUTED: u32 = 0x6b_6b_6b;

/// System fonts tried after the built-in one, in order; a character none of them has is looked for in every
/// other installed font.
const FAMILIES: [&str; 8] = ["PingFang SC", "Noto Sans CJK SC", "Source Han Sans SC", "Microsoft YaHei", "Noto Sans SC", "Source Han Sans CN", "WenQuanYi Micro Hei", "Hiragino Sans GB"];

struct Face {
    data: Arc<[u8]>,
    index: u32,
}

impl Face {
    /// How wide a character is for one unit of size, if the font has it.
    fn advance(&self, c: char) -> Option<f32> {
        let face = ttf_parser::Face::parse(&self.data, self.index).ok()?;
        let glyph = face.glyph_index(c).filter(|g| g.0 != 0)?;
        Some(f32::from(face.glyph_hor_advance(glyph)?) / f32::from(face.units_per_em()))
    }
}

struct Fonts {
    db: Database,
    faces: Vec<Face>,
    regular: Vec<usize>,
    bold: Vec<usize>,
    /// Character and weight, to which face has it and its width.
    known: HashMap<(char, bool), Option<(usize, f32)>>,
    /// Memory-only zpdf font provider populated strictly from `faces` in priority order.
    provider: FontProvider,
    /// Preferred system font families not yet queried from `db`, loaded lazily on demand.
    pending_system: bool,
}

impl Fonts {
    /// The built-in fonts first, then the system's (loaded lazily when a character is missing from built-ins).
    fn system() -> Self {
        let mut fonts = Self::built_in();
        fonts.pending_system = true;
        fonts
    }

    /// Only the fonts built into the program: what a computer without any Chinese, Japanese or Korean font
    /// still has, and so what the summary and transcript are always written in.
    fn built_in() -> Self {
        let mut fonts = Self {
            db: Database::new(),
            faces: vec![],
            regular: vec![],
            bold: vec![],
            known: HashMap::new(),
            provider: FontProvider::memory_only(),
            pending_system: false,
        };
        for built in [&alcyo_fonts::CJK_REGULAR, &alcyo_fonts::CJK_BOLD] {
            let data: Arc<[u8]> = Arc::from(built.bytes);
            if fonts.register_face(data, 0).is_some() {
                let index = fonts.faces.len() - 1;
                if built.bold { fonts.bold.push(index) } else { fonts.regular.push(index) }
            }
        }
        fonts
    }

    fn ensure_system_loaded(&mut self) {
        if !self.pending_system {
            return;
        }
        self.pending_system = false;
        self.db.load_system_fonts();
        let names: Vec<Family> = FAMILIES.iter().map(|n| Family::Name(n)).chain([Family::SansSerif]).collect();
        for family in names {
            for (weight, bold) in [(Weight::NORMAL, false), (Weight::BOLD, true)] {
                let found = self.db.query(&Query { families: &[family], weight, ..Query::default() });
                if let Some(index) = found.and_then(|id| self.load(id)) {
                    let list = if bold { &mut self.bold } else { &mut self.regular };
                    if !list.contains(&index) {
                        list.push(index);
                    }
                }
            }
        }
    }

    fn register_face(&mut self, data: Arc<[u8]>, index: u32) -> Option<usize> {
        if let Some(known) = self.faces.iter().position(|f| f.index == index && (Arc::ptr_eq(&f.data, &data) || f.data.as_ref() == data.as_ref())) {
            return Some(known);
        }
        // Validate that ttf_parser and zpdf's FontProvider both accept this face before recording it.
        ttf_parser::Face::parse(&data, index).ok()?;
        self.provider.register(Arc::clone(&data), index).ok()?;
        self.faces.push(Face { data, index });
        Some(self.faces.len() - 1)
    }

    fn load(&mut self, id: fontdb::ID) -> Option<usize> {
        let (data, index) = self.db.with_face_data(id, |data, index| (Arc::<[u8]>::from(data), index))?;
        self.register_face(data, index)
    }

    fn is_empty(&self) -> bool {
        self.faces.is_empty()
    }

    fn find_loaded(&self, c: char, bold: bool) -> Option<(usize, f32)> {
        let (first, second) = if bold { (&self.bold, &self.regular) } else { (&self.regular, &self.bold) };
        first.iter().chain(second).copied().find_map(|i| self.faces[i].advance(c).map(|a| (i, a)))
    }

    fn pick(&mut self, c: char, bold: bool) -> Option<(usize, f32)> {
        if let Some(known) = self.known.get(&(c, bold)) {
            return *known;
        }
        let mut found = self.find_loaded(c, bold);
        if found.is_none() && !c.is_whitespace() {
            self.ensure_system_loaded();
            found = self.find_loaded(c, bold);
            if found.is_none() {
                found = self.search_everything(c);
            }
        }
        self.known.insert((c, bold), found);
        found
    }

    /// The slow way, once per unusual character. Colour emoji fonts are skipped, as they have no outlines.
    fn search_everything(&mut self, c: char) -> Option<(usize, f32)> {
        let ids: Vec<fontdb::ID> = self.db.faces().filter(|f| !f.post_script_name.contains("Color")).map(|f| f.id).collect();
        for id in ids {
            let has = self.db.with_face_data(id, |data, index| ttf_parser::Face::parse(data, index).ok().and_then(|f| f.glyph_index(c)).is_some_and(|g| g.0 != 0));
            if has == Some(true) {
                if let Some(index) = self.load(id) {
                    if let Some(adv) = self.faces[index].advance(c) {
                        return Some((index, adv));
                    }
                }
            }
        }
        None
    }

    fn width(&mut self, text: &str, size: f32, bold: bool) -> f32 {
        text.chars().map(|c| self.pick(c, bold).map_or(0.5, |(_, a)| a) * size).sum()
    }
}

/// Convert top-down page coordinate to standard PDF bottom-up coordinate.
fn pdf_y(y_down: f64) -> f64 {
    f64::from(HEIGHT) - y_down
}

fn rgb_f64(rgb_value: u32) -> (f64, f64, f64) {
    let [_, r, g, b] = rgb_value.to_be_bytes();
    (f64::from(r) / 255.0, f64::from(g) / 255.0, f64::from(b) / 255.0)
}

fn fill_style(rgb_value: u32) -> PathStyle {
    PathStyle { stroke: None, fill: Some(rgb_f64(rgb_value)), line_width: 0.0 }
}

fn is_variation_selector(c: char) -> bool {
    matches!(c as u32, 0xFE00..=0xFE0F | 0xE0100..=0xE01EF)
}

fn is_bidi_or_joiner(c: char) -> bool {
    matches!(c as u32, 0x061C | 0x200C | 0x200D | 0x200E | 0x200F | 0x202A..=0x202E | 0x2066..=0x2069)
}

/// Draw a line of text using OpenType shaping and Unicode BiDi layout (`zpdf-writer`).
/// Characters that no loaded font covers are skipped with a fallback advance, matching the
/// previous exporter's resilience on exotic symbols.
#[allow(clippy::too_many_arguments)]
fn draw(document: &mut DocumentBuilder, page: PageHandle, fonts: &mut Fonts, text: &str, x: f32, y: f32, size: f32, bold: bool, color: u32) {
    if text.is_empty() || fonts.is_empty() {
        return;
    }
    let hints = SubstituteHints { bold, ..SubstituteHints::default() };
    let options = ShapedTextOptions { direction: TextDirection::Auto };
    let rgb = rgb_f64(color);
    let baseline = pdf_y(f64::from(y));
    let mut at = f64::from(x);
    let mut chunk = String::new();
    let mut has_base = false;

    let flush = |document: &mut DocumentBuilder, provider: &FontProvider, chunk: &mut String, at: &mut f64| {
        if chunk.is_empty() {
            return;
        }
        if let Ok(adv) = document.add_shaped_text_with_fonts(page, chunk, *at, baseline, provider, hints, f64::from(size), rgb, options) {
            *at += adv;
        }
        chunk.clear();
    };

    for c in text.chars() {
        if is_bidi_or_joiner(c) {
            chunk.push(c);
            has_base = false;
            continue;
        }
        if is_variation_selector(c) {
            if has_base {
                chunk.push(c);
                has_base = false;
            }
            continue;
        }
        let covered = fonts.pick(c, bold).is_some()
            && fonts
                .provider
                .resolve_character(zpdf_font::FontCharacter { character: c, variation_selector: None }, hints)
                .is_some();
        if covered {
            chunk.push(c);
            has_base = true;
        } else {
            flush(document, &fonts.provider, &mut chunk, &mut at);
            has_base = false;
            at += 0.5 * f64::from(size);
        }
    }
    flush(document, &fonts.provider, &mut chunk, &mut at);
}

/// Fit text into a width, breaking Latin at spaces and anything else anywhere.
fn wrap(fonts: &mut Fonts, text: &str, max: f32, size: f32, bold: bool) -> Vec<String> {
    let mut rows = vec![];
    let mut row = String::new();
    let mut width = 0.0;
    for c in text.chars() {
        let advance = fonts.pick(c, bold).map_or(0.5, |(_, a)| a) * size;
        if !row.is_empty() && width + advance > max {
            // Take a whole word down with it, unless it is the only thing here.
            let word_start = if c.is_ascii_alphanumeric() { row.rfind(' ').map(|i| i + 1).filter(|i| row[*i..].chars().all(|c| c.is_ascii_graphic())) } else { None };
            let carried = word_start.map_or(String::new(), |i| row.split_off(i));
            rows.push(row.trim_end().to_string());
            width = fonts.width(&carried, size, bold);
            row = carried;
            if c == ' ' {
                continue;
            }
        }
        row.push(c);
        width += advance;
    }
    if !row.is_empty() || rows.is_empty() {
        rows.push(row);
    }
    rows
}

#[derive(Clone, Copy, PartialEq)]
enum Lead {
    Nothing,
    Bullet,
    Open,
    Done,
}

struct Row {
    text: String,
    size: f32,
    bold: bool,
    color: u32,
    gap: f32,
    indent: f32,
    lead: Lead,
}

impl Row {
    fn new(text: impl Into<String>, size: f32) -> Self {
        Self { text: text.into(), size, bold: false, color: INK, gap: 0.0, indent: 0.0, lead: Lead::Nothing }
    }
}

fn clean(text: &str) -> String {
    text.chars().map(|c| if c.is_control() { ' ' } else { c }).collect()
}

/// The summary and transcript as rows of text.
fn rows_of(doc: &Doc) -> Vec<Row> {
    let (summary, transcript, note_prefix, colon) = if doc.english { ("Summary", "Transcript", "Edited: ", ": ") } else { ("摘要", "会议记录", "手动修改：", "：") };
    let board_name = |n: u64| if doc.english { format!("Board {n}") } else { format!("第 {n} 张板") };
    let mut out = vec![Row { bold: true, ..Row::new(clean(&doc.title), 18.2) }, Row { color: MUTED, gap: 2.8, ..Row::new(format!("{} · Alcyo", doc.began), 9.1) }];
    if !doc.summary.trim().is_empty() {
        out.push(Row { bold: true, gap: 17.5, ..Row::new(summary, 13.3) });
        for raw in doc.summary.lines() {
            let line = raw.trim().replace("**", "");
            if line.is_empty() {
                continue;
            }
            if line.starts_with('#') {
                out.push(Row { bold: true, color: MUTED, gap: 7.7, ..Row::new(clean(line.trim_start_matches('#').trim()), 10.5) });
                continue;
            }
            let (lead, rest) = match line.get(..2) {
                Some("- " | "* " | "+ ") => {
                    let item = line[2..].trim_start();
                    match item.get(..3) {
                        Some("[ ]") => (Lead::Open, item[3..].trim_start()),
                        Some("[x]" | "[X]") => (Lead::Done, item[3..].trim_start()),
                        _ => (Lead::Bullet, item),
                    }
                }
                _ => (Lead::Nothing, line.as_str()),
            };
            out.push(Row { indent: 7.0, lead, ..Row::new(clean(rest), BODY) });
        }
    }
    if !doc.lines.is_empty() {
        out.push(Row { bold: true, gap: 17.5, ..Row::new(transcript, 13.3) });
        let many = doc.boards.len() > 1;
        let mut page = None;
        for l in &doc.lines {
            if many && page != Some(l.page) {
                page = Some(l.page);
                out.push(Row { color: MUTED, gap: 6.3, ..Row::new(board_name(l.page + 1), 9.1) });
            }
            if l.manual {
                out.push(Row { color: MUTED, indent: 7.0, ..Row::new(clean(&format!("{note_prefix}{}", l.text)), 9.1) });
            } else {
                let said = match &l.speaker {
                    Some(speaker) => format!("{speaker}{colon}{}{}", l.text, l.also_note(doc.english)),
                    None => format!("{}{}", l.text, l.also_note(doc.english)),
                };
                out.push(Row { indent: 7.0, ..Row::new(clean(&said), BODY) });
            }
        }
    }
    out
}

fn header(document: &mut DocumentBuilder, page: PageHandle, fonts: &mut Fonts, title: &str, right: &str) {
    if fonts.is_empty() {
        return;
    }
    let right_width = fonts.width(right, HEADER_SIZE, false);
    let room = WIDTH - 2.0 * MARGIN - 140.0;
    let mut shown = String::new();
    let mut width = 0.0;
    for c in clean(title).chars() {
        width += fonts.pick(c, false).map_or(0.5, |(_, a)| a) * HEADER_SIZE;
        if width > room {
            shown.push('…');
            break;
        }
        shown.push(c);
    }
    draw(document, page, fonts, &shown, MARGIN, HEADER_Y, HEADER_SIZE, false, MUTED);
    draw(document, page, fonts, right, WIDTH - MARGIN - right_width, HEADER_Y, HEADER_SIZE, false, MUTED);
}

/// The pages' paper: the boards' own, white for white paper and black ink, or the usual one with no board.
fn sheet(boards: &[Drawn]) -> u32 {
    boards.first().map_or(PAPER, |b| b.paper)
}

fn paper(document: &mut DocumentBuilder, page: PageHandle, rgb: u32) {
    let _ = document.add_path(
        page,
        vec![PathSegment::Rect { x: 0.0, y: 0.0, width: f64::from(WIDTH), height: f64::from(HEIGHT) }],
        fill_style(rgb),
    );
}

/// Pass 1- or 3-component JPEGs straight through as DCTDecode; decode PNG/WebP/GIF or CMYK JPEGs into
/// Flate-compressed RGB8 or RGBA8 (with `/SMask` for alpha).
fn image_data_of(page: &Page) -> Option<ImageData> {
    if page.image.mime == "image/jpeg" {
        if let Ok(decoder) = image::codecs::jpeg::JpegDecoder::new(std::io::Cursor::new(&page.image.bytes)) {
            let (width, height) = decoder.dimensions();
            let components = match decoder.color_type() {
                ColorType::L8 => Some(1),
                ColorType::Rgb8 => Some(3),
                _ => None,
            };
            if let (Some(components), true) = (components, width > 0 && height > 0) {
                return Some(ImageData::Jpeg { data: page.image.bytes.clone(), width, height, components });
            }
        }
    }
    let picture = image::load_from_memory(&page.image.bytes).ok()?;
    if picture.color().has_alpha() {
        let rgba = picture.to_rgba8();
        Some(ImageData::Rgba8 { width: rgba.width(), height: rgba.height(), pixels: rgba.into_raw() })
    } else {
        let rgb = picture.to_rgb8();
        Some(ImageData::Rgb8 { width: rgb.width(), height: rgb.height(), pixels: rgb.into_raw() })
    }
}

/// Draw a board image placed at top-left `(x_page, top_page)` in top-down page points.
fn draw_image(document: &mut DocumentBuilder, page_handle: PageHandle, page: &Page, x_page: f64, top_page: f64, width: f64, height: f64) {
    if !(width.is_finite() && height.is_finite() && width > 0.0 && height > 0.0) {
        return;
    }
    // A page that cannot be read costs the file its picture, not the marks on it.
    let Some(data) = image_data_of(page) else { return };
    let _ = document.add_image(page_handle, data, x_page, pdf_y(top_page + height), width, height);
}

/// The board, as large as fits under the header and centred.
fn draw_board(document: &mut DocumentBuilder, page_handle: PageHandle, board: &Drawn) {
    let (x, y, w, h) = board.frame(BOARD_PADDING);
    let (w_room, h_room) = (f64::from(WIDTH - 2.0 * BOARD_SIDE), f64::from(HEIGHT - BOARD_TOP - BOARD_BOTTOM));
    let k = (w_room / w).min(h_room / h);
    let left = (f64::from(WIDTH) - w * k) / 2.0;
    let top = f64::from(BOARD_TOP) + (h_room - h * k) / 2.0;
    let tx = left - x * k;
    let ty = top - y * k;

    if let Some(page) = &board.page {
        draw_image(document, page_handle, page, tx, ty, page.w * k, page.h * k);
    }
    for p in &board.pictures {
        draw_image(document, page_handle, &Page { image: p.image.clone(), w: p.w, h: p.h }, tx + p.x * k, ty + p.y * k, p.w * k, p.h * k);
    }

    let mut paint = |under: bool, blend: BlendMode| {
        for stroke in board.strokes.iter().filter(|s| s.style.under == under) {
            let Some((first, rest)) = stroke.outline.split_first() else { continue };
            let mut segments = Vec::with_capacity(stroke.outline.len() + 1);
            segments.push(PathSegment::MoveTo { x: tx + f64::from(first[0]) * k, y: pdf_y(ty + f64::from(first[1]) * k) });
            for pt in rest {
                segments.push(PathSegment::LineTo { x: tx + f64::from(pt[0]) * k, y: pdf_y(ty + f64::from(pt[1]) * k) });
            }
            segments.push(PathSegment::Close);
            let alpha = f64::from(stroke.style.alpha.clamp(0.0, 1.0));
            let options = PathPaintOptions::new().with_fill_opacity(alpha).with_blend_mode(blend);
            let _ = document.add_path_with_options(page_handle, segments, fill_style(stroke.style.rgb), options);
        }
    };
    paint(true, BlendMode::Multiply);
    paint(false, BlendMode::Normal);
}

fn draw_lead(document: &mut DocumentBuilder, page: PageHandle, fonts: &mut Fonts, lead: Lead, x: f32, baseline: f32, size: f32) {
    match lead {
        Lead::Nothing => {}
        Lead::Bullet => draw(document, page, fonts, "•", x, baseline, size, false, INK),
        Lead::Open | Lead::Done => {
            let x = f64::from(x);
            let baseline = f64::from(baseline);
            let size = f64::from(size);
            let side = size * 0.8;
            let top = baseline - side + size * 0.04;
            let pt = |px: f64, py: f64| (px, pdf_y(py));
            let mut outer = vec![
                PathSegment::MoveTo { x: pt(x, top).0, y: pt(x, top).1 },
                PathSegment::LineTo { x: pt(x + side, top).0, y: pt(x + side, top).1 },
                PathSegment::LineTo { x: pt(x + side, top + side).0, y: pt(x + side, top + side).1 },
                PathSegment::LineTo { x: pt(x, top + side).0, y: pt(x, top + side).1 },
                PathSegment::Close,
            ];
            let line = size * 0.09;
            if lead == Lead::Open {
                // A square with a square hole (opposite winding for nonzero fill).
                outer.extend([
                    PathSegment::MoveTo { x: pt(x + line, top + line).0, y: pt(x + line, top + line).1 },
                    PathSegment::LineTo { x: pt(x + line, top + side - line).0, y: pt(x + line, top + side - line).1 },
                    PathSegment::LineTo { x: pt(x + side - line, top + side - line).0, y: pt(x + side - line, top + side - line).1 },
                    PathSegment::LineTo { x: pt(x + side - line, top + line).0, y: pt(x + side - line, top + line).1 },
                    PathSegment::Close,
                ]);
                let _ = document.add_path(page, outer, fill_style(MUTED));
            } else {
                let _ = document.add_path(page, outer, fill_style(0x28_61_43));
                let tick_pts = [
                    pt(x + side * 0.2, top + side * 0.5),
                    pt(x + side * 0.42, top + side * 0.72),
                    pt(x + side * 0.82, top + side * 0.26),
                    pt(x + side * 0.72, top + side * 0.18),
                    pt(x + side * 0.42, top + side * 0.52),
                    pt(x + side * 0.3, top + side * 0.4),
                ];
                let mut tick = Vec::with_capacity(tick_pts.len() + 1);
                tick.push(PathSegment::MoveTo { x: tick_pts[0].0, y: tick_pts[0].1 });
                for &(tx, ty) in &tick_pts[1..] {
                    tick.push(PathSegment::LineTo { x: tx, y: ty });
                }
                tick.push(PathSegment::Close);
                let _ = document.add_path(page, tick, fill_style(0xff_ff_ff));
            }
        }
    }
}

pub fn pdf(doc: &Doc, boards: &[Drawn]) -> Result<Output> {
    pdf_with(doc, boards, Fonts::system())
}

fn pdf_with(doc: &Doc, boards: &[Drawn], mut fonts: Fonts) -> Result<Output> {
    let mut document = DocumentBuilder::new();
    if !doc.title.is_empty() {
        document.set_title(doc.title.clone());
    }
    document.set_creator("Alcyo");
    let shown: Vec<(usize, &Drawn)> = boards.iter().enumerate().filter(|(_, b)| !b.strokes.is_empty() || b.page.is_some()).collect();
    // Every page on the boards' paper, so white paper and black ink is white throughout.
    let sheet = sheet(boards);
    let mut pages_added = 0usize;
    for (index, board) in &shown {
        let page = document.add_page(f64::from(WIDTH), f64::from(HEIGHT));
        pages_added += 1;
        paper(&mut document, page, sheet);
        let label = match (boards.len() > 1, doc.english) {
            (true, true) => format!("Board {}", index + 1),
            (true, false) => format!("第 {} 张板", index + 1),
            (false, true) => "Board".to_string(),
            (false, false) => "板书".to_string(),
        };
        header(&mut document, page, &mut fonts, &doc.title, &label);
        draw_board(&mut document, page, board);
    }

    let has_text = !doc.summary.trim().is_empty() || !doc.lines.is_empty();
    let text_left_out = has_text && fonts.is_empty();
    if has_text && !fonts.is_empty() {
        let rows = rows_of(doc);
        let continued = |n: u32| if doc.english { format!("Transcript {n}") } else { format!("会议记录 {n}") };
        let mut number = 1;
        let mut page = document.add_page(f64::from(WIDTH), f64::from(HEIGHT));
        pages_added += 1;
        paper(&mut document, page, sheet);
        let mut y = MARGIN;
        for row in rows {
            let room = WIDTH - 2.0 * MARGIN - row.indent - if row.lead == Lead::Nothing { 0.0 } else { row.size * 1.2 };
            let wrapped = wrap(&mut fonts, &row.text, room, row.size, row.bold);
            y += row.gap;
            for (i, text) in wrapped.iter().enumerate() {
                let height = row.size * LINE_HEIGHT;
                if y + height > HEIGHT - MARGIN {
                    number += 1;
                    page = document.add_page(f64::from(WIDTH), f64::from(HEIGHT));
                    pages_added += 1;
                    paper(&mut document, page, sheet);
                    header(&mut document, page, &mut fonts, &doc.title, &continued(number));
                    y = TEXT_TOP;
                }
                let baseline = y + row.size * 1.15;
                let left = MARGIN + row.indent;
                if i == 0 {
                    draw_lead(&mut document, page, &mut fonts, row.lead, left, baseline, row.size);
                }
                let text_x = left + if row.lead == Lead::Nothing { 0.0 } else { row.size * 1.2 };
                draw(&mut document, page, &mut fonts, text, text_x, baseline, row.size, row.bold, row.color);
                y += height;
            }
        }
    }
    // Many PDF viewers (including Apple PDFKit / Preview) refuse 0-page documents; emit one blank sheet when empty.
    if pages_added == 0 {
        let page = document.add_page(f64::from(WIDTH), f64::from(HEIGHT));
        paper(&mut document, page, sheet);
    }
    let bytes = document.build().map_err(|e| anyhow!("could not write the PDF: {e:?}"))?;
    Ok(Output { bytes, text_left_out })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ink::tests::board;
    use crate::Said;
    use alcyo_board::graph::Graph;

    fn doc(lines: usize) -> Doc {
        Doc {
            title: "评审".into(),
            exported: String::new(),
            began: "2026-01-02 03:04".into(),
            summary: "### 待办\n- [ ] 写接口\n- [x] 定方案\n- 普通".into(),
            boards: vec![Graph::default()],
            lines: (0..lines).map(|i| Said { speaker: Some("A".into()), text: format!("第 {i} 句 mixed with English"), page: 0, manual: i == 1, also: vec![] }).collect(),
            english: false,
            omits_visuals: false,
        }
    }

    #[test]
    fn a_meeting_becomes_a_pdf() {
        let out = pdf(&doc(3), &[board("E 「用户」 -> 「网关」")]).unwrap();
        assert!(out.bytes.starts_with(b"%PDF"));
    }

    /// The pages are the boards' paper: white for white paper and black ink, the usual one otherwise. Each stroke is
    /// filled in its own colour, unchanged, so true black prints as true black.
    #[test]
    fn white_paper_and_black_ink_prints_as_it_is_drawn() {
        let mut drawn = board("E 「用户」 -> 「网关」");
        assert_eq!(sheet(std::slice::from_ref(&drawn)), 0xfb_fb_f9);
        assert_eq!(sheet(&[]), 0xfb_fb_f9);
        drawn.paper = 0xff_ff_ff;
        assert_eq!(sheet(std::slice::from_ref(&drawn)), 0xff_ff_ff);
        assert!(pdf(&doc(1), &[drawn]).unwrap().bytes.starts_with(b"%PDF"));
    }

    #[test]
    fn nothing_to_print_is_still_a_valid_file() {
        let mut empty = doc(0);
        empty.summary.clear();
        let out = pdf(&empty, &[]).unwrap();
        assert!(out.bytes.starts_with(b"%PDF"));
        assert!(!out.text_left_out);
    }

    #[test]
    fn the_summary_is_read_as_headings_todos_and_bullets() {
        let rows = rows_of(&doc(0));
        let leads: Vec<Lead> = rows.iter().map(|r| r.lead).collect();
        assert!(leads.ends_with(&[Lead::Nothing, Lead::Open, Lead::Done, Lead::Bullet]));
        assert_eq!(rows[rows.len() - 4].text, "待办");
        assert_eq!(rows[rows.len() - 3].text, "写接口");
    }

    #[test]
    fn the_built_in_font_writes_every_language_without_system_fonts() {
        let mut fonts = Fonts::built_in();
        for bold in [false, true] {
            for c in "简体繁體ひらがなカタカナ한국어РусскийAz09".chars() {
                let (face, advance) = fonts.pick(c, bold).unwrap_or_else(|| panic!("{c} has no font"));
                assert!(advance > 0.0, "{c}");
                assert_eq!(fonts.bold.contains(&face), bold, "{c} in the {} weight", if bold { "bold" } else { "regular" });
            }
        }
        let mut written = doc(2);
        written.summary = "### 结论\n- 主打年轻化，日本語・한국어・Русский".into();
        let out = pdf_with(&written, &[], Fonts::built_in()).unwrap();
        assert!(out.bytes.starts_with(b"%PDF"));
        // Text is written in the font, its outlines embedded, rather than left out as with no font at all.
        let none = Fonts {
            db: Database::new(),
            faces: vec![],
            regular: vec![],
            bold: vec![],
            known: HashMap::new(),
            provider: FontProvider::memory_only(),
            pending_system: false,
        };
        let bare = pdf_with(&written, &[], none).unwrap();
        assert!(out.bytes.len() > bare.bytes.len() + 4_000, "{} against {} bytes without a font", out.bytes.len(), bare.bytes.len());
    }

    #[test]
    fn wrapping_never_loses_a_character_and_keeps_words_whole() {
        let mut fonts = Fonts::system();
        let rows = wrap(&mut fonts, "alpha beta gamma delta", 90.0, 10.0, false);
        assert!(rows.len() > 1, "{rows:?}");
        assert_eq!(rows.join(" "), "alpha beta gamma delta");
        let chinese = "这是一段很长的中文句子需要折行才能放得下";
        let rows = wrap(&mut fonts, chinese, 60.0, 10.0, false);
        assert_eq!(rows.concat(), chinese);
        assert_eq!(wrap(&mut fonts, "", 60.0, 10.0, false), [""]);
    }

    #[test]
    fn exported_pdf_preserves_metadata_text_pagination_multiply_and_transparent_images() {
        use crate::ink::{Picture, Shape};
        use alcyo_board::compose::Style;
        use alcyo_meetings::PageImage;

        let mut drawn = board("E 「用户」 -> 「网关」");
        // JPEG underlay
        let mut rgb = image::RgbImage::new(32, 24);
        for p in rgb.pixels_mut() {
            *p = image::Rgb([220, 230, 245]);
        }
        let mut jpg = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpg, 80)
            .encode(&rgb, 32, 24, image::ExtendedColorType::Rgb8)
            .unwrap();
        drawn.page = Some(Page { image: PageImage { mime: "image/jpeg".into(), bytes: jpg }, w: 200.0, h: 150.0 });

        // Transparent RGBA PNG picture
        let mut rgba = image::RgbaImage::new(24, 24);
        for (x, y, p) in rgba.enumerate_pixels_mut() {
            *p = if (6..18).contains(&x) && (6..18).contains(&y) { image::Rgba([30, 90, 220, 150]) } else { image::Rgba([0, 0, 0, 0]) };
        }
        let mut png = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgba8(rgba).write_to(&mut png, image::ImageFormat::Png).unwrap();
        drawn.pictures.push(Picture { image: PageImage { mime: "image/png".into(), bytes: png.into_inner() }, x: 40.0, y: 30.0, w: 80.0, h: 80.0 });

        // Highlighter stroke with Multiply blend
        drawn.strokes.push(Shape {
            outline: vec![[10.0, 20.0], [160.0, 20.0], [160.0, 50.0], [10.0, 50.0]],
            style: Style { rgb: 0xff_eb_3b, alpha: 0.45, under: true },
        });

        // 45 lines to force multi-page pagination plus multilingual + uncovered symbol resilience.
        let mut meeting = doc(45);
        meeting.title = "架构评审 · Review".into();
        meeting.summary = "### 待办\n- [ ] 写接口\n- [x] 定方案\n- 日本語・한국어・Русский".into();
        let out = pdf_with(&meeting, &[drawn], Fonts::built_in()).unwrap();
        assert!(!out.text_left_out);

        let parsed = zpdf_document::PdfDocument::open(out.bytes.clone()).unwrap();
        assert!(parsed.page_count() >= 3, "expected board + >=2 paginated text pages, got {}", parsed.page_count());
        let info = parsed.info().expect("PDF /Info dictionary");
        assert_eq!(info.title.as_deref(), Some("架构评审 · Review"));
        assert_eq!(info.creator.as_deref(), Some("Alcyo"));

        // Verify Multiply ExtGState and transparent image SMask are emitted in the PDF.
        let raw = String::from_utf8_lossy(&out.bytes);
        assert!(raw.contains("/Multiply"), "highlighter Multiply blend mode missing");
        assert!(raw.contains("/SMask"), "transparent PNG SMask missing");
        assert!(raw.contains("/DCTDecode"), "JPEG passthrough DCTDecode missing");

        // Verify selectable / extractable multilingual text on summary & continued transcript pages.
        let extract = |idx: usize| -> String {
            let page = parsed.page(idx).unwrap();
            let content = parsed.page_content_bytes(&page).unwrap();
            let mut fonts = parsed.load_page_fonts(&page);
            let mut spans = Vec::new();
            let _ = zpdf_content::interpreter::ContentInterpreter::new(page.effective_box())
                .with_document(parsed.file(), &page.resources)
                .with_fonts(&mut fonts)
                .with_text_sink(&mut spans)
                .interpret(&content);
            zpdf_content::text::spans_to_text(spans, 2.0)
        };
        let p2 = extract(1);
        assert!(p2.contains("架构评审") && p2.contains("写接口") && p2.contains("日本語") && p2.contains("한국어") && p2.contains("Русский"), "page 2 text: {p2}");
        let p3 = extract(2);
        assert!(p3.contains("会议记录 2") && p3.contains("第 44 句"), "page 3 text: {p3}");

        // Verify an empty meeting emits a 1-page PDF (openable by Apple Preview / PDFKit).
        let mut empty = doc(0);
        empty.summary.clear();
        let empty_out = pdf(&empty, &[]).unwrap();
        let parsed_empty = zpdf_document::PdfDocument::open(empty_out.bytes).unwrap();
        assert_eq!(parsed_empty.page_count(), 1);
    }
}
