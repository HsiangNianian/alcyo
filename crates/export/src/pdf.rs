//! A whole meeting as a PDF: one page per board in vector ink, then the summary and transcript as
//! real text, in the app's own Chinese, Japanese and Korean font (alcyo-fonts) so it reads the same
//! from every computer; a character it lacks is looked for in the system's fonts. Fonts are embedded, cut down
//! to the characters used.

use crate::ink::Drawn;
use crate::{Doc, Output};
use anyhow::{anyhow, ensure, Context, Result};
use alcyo_board::compose::PAPER;
use alcyo_meetings::PageImage;
use fontdb::{Database, Family, Query, Source, Weight};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, LazyLock};
use zpdf_font::system::SubstituteHints;
use zpdf_font::{FontCharacter, FontProvider};
use zpdf_writer::{BlendMode, DocumentBuilder, ImageData, ImageHandle, PageHandle, PathPaintOptions, PathSegment, PathStyle, ShapedTextOptions, TextDirection};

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

/// Shared static buffers for built-in CJK fonts so exports never copy ~32 MiB per call.
static BUILT_IN_FONTS: LazyLock<(Arc<[u8]>, Arc<[u8]>)> = LazyLock::new(|| {
    (Arc::from(alcyo_fonts::CJK_REGULAR.bytes), Arc::from(alcyo_fonts::CJK_BOLD.bytes))
});

/// OpenType `head` table flag bit 14 marks a Last Resort fallback font whose cmap maps broad ranges to
/// generic placeholder glyphs and must never be registered as real character coverage.
fn is_last_resort_face(data: &[u8], index: u32) -> bool {
    let Ok(face) = ttf_parser::Face::parse(data, index) else { return true };
    let raw = face.raw_face();
    let Some(head) = raw.table(ttf_parser::Tag::from_bytes(b"head")) else { return false };
    let Some(flags_bytes) = head.get(16..18) else { return false };
    let flags = u16::from_be_bytes([flags_bytes[0], flags_bytes[1]]);
    (flags & (1 << 14)) != 0
}

fn glyph_advance_em(data: &[u8], index: u32, gid: u16) -> Option<f32> {
    let face = ttf_parser::Face::parse(data, index).ok()?;
    let upem = f32::from(face.units_per_em());
    if !upem.is_finite() || upem <= 0.0 {
        return None;
    }
    let adv = face.glyph_hor_advance(ttf_parser::GlyphId(gid))?;
    Some(f32::from(adv) / upem)
}

fn is_variation_selector(c: char) -> bool {
    matches!(c as u32, 0xFE00..=0xFE0F | 0xE0100..=0xE01EF)
}

fn is_bidi_or_joiner(c: char) -> bool {
    matches!(c as u32, 0x061C | 0x200C | 0x200D | 0x200E | 0x200F | 0x202A..=0x202E | 0x2066..=0x2069)
}

/// Characters that do not carry standalone visible glyph advance and must not trigger system font scans.
fn is_zero_width_format(c: char) -> bool {
    is_variation_selector(c) || is_bidi_or_joiner(c) || c == '\u{00AD}'
}

struct Fonts {
    db: Database,
    /// Shared file-backed font buffers keyed by path so multiple TTC faces share one allocation.
    file_cache: HashMap<PathBuf, Arc<[u8]>>,
    /// Character and weight -> `(provider_font_index, advance_em)` from the single source of truth `provider`.
    known: HashMap<(char, bool), Option<(usize, f32)>>,
    known_generation: u64,
    /// Memory-only zpdf font provider populated strictly in priority order.
    provider: FontProvider,
    /// Preferred system font families not yet queried from `db`, loaded lazily on demand.
    pending_system: bool,
    /// Avoid repeating full-database scans for characters already known to be absent.
    all_system_scanned: bool,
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
            file_cache: HashMap::new(),
            known: HashMap::new(),
            known_generation: 0,
            provider: FontProvider::memory_only(),
            pending_system: false,
            all_system_scanned: false,
        };
        let (regular, bold) = &*BUILT_IN_FONTS;
        let _ = fonts.register_face(Arc::clone(regular), 0);
        let _ = fonts.register_face(Arc::clone(bold), 0);
        fonts
    }

    #[cfg(test)]
    fn empty() -> Self {
        Self {
            db: Database::new(),
            file_cache: HashMap::new(),
            known: HashMap::new(),
            known_generation: 0,
            provider: FontProvider::memory_only(),
            pending_system: false,
            all_system_scanned: false,
        }
    }

    fn ensure_system_loaded(&mut self) {
        if !self.pending_system {
            return;
        }
        self.pending_system = false;
        self.db.load_system_fonts();
        let names: Vec<Family> = FAMILIES.iter().map(|n| Family::Name(n)).chain([Family::SansSerif]).collect();
        for family in names {
            for weight in [Weight::NORMAL, Weight::BOLD] {
                if let Some(id) = self.db.query(&Query { families: &[family], weight, ..Query::default() }) {
                    let _ = self.load(id);
                }
            }
        }
    }

    fn register_face(&mut self, data: Arc<[u8]>, index: u32) -> Option<usize> {
        if is_last_resort_face(&data, index) {
            return None;
        }
        let id = self.provider.register(data, index).ok()?;
        let gen = self.provider.generation();
        if gen != self.known_generation {
            self.known.clear();
            self.known_generation = gen;
        }
        Some(id.0 as usize)
    }

    fn load(&mut self, id: fontdb::ID) -> Option<usize> {
        let face_info = self.db.face(id)?;
        let index = face_info.index;
        if face_info.post_script_name.contains("Color") || face_info.post_script_name.contains("LastResort") {
            return None;
        }
        let data = match &face_info.source {
            Source::File(path) => {
                if let Some(cached) = self.file_cache.get(path) {
                    Arc::clone(cached)
                } else {
                    let bytes: Arc<[u8]> = Arc::from(std::fs::read(path).ok()?);
                    self.file_cache.insert(path.clone(), Arc::clone(&bytes));
                    bytes
                }
            }
            _ => self.db.with_face_data(id, |bytes, _| Arc::<[u8]>::from(bytes))?,
        };
        self.register_face(data, index)
    }

    fn is_empty(&self) -> bool {
        self.provider.is_empty()
    }

    fn resolve_in_provider(&self, c: char, bold: bool) -> Option<(usize, f32)> {
        let hints = SubstituteHints { bold, ..SubstituteHints::default() };
        let glyph = self.provider.resolve_character(FontCharacter { character: c, variation_selector: None }, hints)?;
        let adv = glyph_advance_em(&glyph.font.data, glyph.font.face_index, glyph.glyph_id)?;
        Some((glyph.font_id.0 as usize, adv))
    }

    /// Resolve a character through the exact same `FontProvider` used during drawing so layout measurement
    /// and glyph rendering can never diverge.
    fn pick(&mut self, c: char, bold: bool) -> Option<(usize, f32)> {
        if is_zero_width_format(c) {
            return None;
        }
        let gen = self.provider.generation();
        if gen != self.known_generation {
            self.known.clear();
            self.known_generation = gen;
        }
        if let Some(known) = self.known.get(&(c, bold)) {
            return *known;
        }
        let mut found = self.resolve_in_provider(c, bold);
        if found.is_none() && !c.is_whitespace() {
            let had_pending = self.pending_system;
            self.ensure_system_loaded();
            if had_pending {
                found = self.resolve_in_provider(c, bold);
            }
            if found.is_none() && !self.all_system_scanned {
                found = self.search_everything(c, bold);
            }
        }
        self.known.insert((c, bold), found);
        found
    }

    /// The slow way, once per unusual character. Colour emoji and Last Resort fonts are skipped.
    fn search_everything(&mut self, c: char, bold: bool) -> Option<(usize, f32)> {
        let ids: Vec<fontdb::ID> = self
            .db
            .faces()
            .filter(|f| !f.post_script_name.contains("Color") && !f.post_script_name.contains("LastResort"))
            .map(|f| f.id)
            .collect();
        if ids.is_empty() {
            self.all_system_scanned = true;
            return None;
        }
        for id in ids {
            let has = self.db.with_face_data(id, |data, index| {
                !is_last_resort_face(data, index)
                    && ttf_parser::Face::parse(data, index).ok().and_then(|f| f.glyph_index(c)).is_some_and(|g| g.0 != 0)
            });
            if has == Some(true) && self.load(id).is_some() {
                if let Some(resolved) = self.resolve_in_provider(c, bold) {
                    return Some(resolved);
                }
            }
        }
        None
    }

    /// Consistent advance for one character (in ems), matching what `draw()` actually emits:
    /// zero-width format characters advance 0; uncovered Unicode whitespace falls back to ASCII space.
    fn char_advance(&mut self, c: char, bold: bool) -> f32 {
        if is_zero_width_format(c) {
            return 0.0;
        }
        if let Some((_, adv)) = self.pick(c, bold) {
            return adv;
        }
        if c.is_whitespace() {
            return self.pick(' ', bold).map_or(0.25, |(_, adv)| adv);
        }
        0.5
    }

    fn width(&mut self, text: &str, size: f32, bold: bool) -> f32 {
        text.chars().map(|c| self.char_advance(c, bold) * size).sum()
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

/// Split a string into base-plus-trailing-format clusters so `wrap()` and `header()` never tear a
/// variation selector or joiner away from its base character.
fn clusters(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut iter = text.char_indices().peekable();
    while let Some((start, _)) = iter.next() {
        let mut end = iter.peek().map_or(text.len(), |&(i, _)| i);
        while let Some(&(_, next_c)) = iter.peek() {
            if is_variation_selector(next_c) || next_c == '\u{200C}' || next_c == '\u{200D}' {
                iter.next();
                end = iter.peek().map_or(text.len(), |&(i, _)| i);
            } else {
                break;
            }
        }
        out.push(&text[start..end]);
    }
    out
}

/// Draw a line of text using OpenType shaping and Unicode BiDi layout (`zpdf-writer`).
/// Characters that no loaded font covers are skipped with a fallback advance, while uncovered
/// Unicode spaces (e.g. Thin Space U+2009) normalize to `' '` so width and BiDi order stay intact.
#[allow(clippy::too_many_arguments)]
fn draw(document: &mut DocumentBuilder, page: PageHandle, fonts: &mut Fonts, text: &str, x: f32, y: f32, size: f32, bold: bool, color: u32) -> Result<()> {
    if text.is_empty() || fonts.is_empty() {
        return Ok(());
    }
    let hints = SubstituteHints { bold, ..SubstituteHints::default() };
    let options = ShapedTextOptions { direction: TextDirection::Auto };
    let rgb = rgb_f64(color);
    let baseline = pdf_y(f64::from(y));
    let mut at = f64::from(x);
    let mut chunk = String::new();
    let mut has_base = false;

    let flush = |document: &mut DocumentBuilder, provider: &FontProvider, chunk: &mut String, at: &mut f64| -> Result<()> {
        if chunk.is_empty() {
            return Ok(());
        }
        match document.add_shaped_text_with_fonts(page, chunk, *at, baseline, provider, hints, f64::from(size), rgb, options) {
            Ok(adv) => *at += adv,
            Err(err) if err.to_string().contains("unpaired variation selector") => {
                // A BiDi boundary can separate a variation selector from its logical base; retry without VS
                // rather than dropping the entire line.
                let stripped: String = chunk.chars().filter(|&c| !is_variation_selector(c)).collect();
                if !stripped.is_empty() {
                    let adv = document
                        .add_shaped_text_with_fonts(page, &stripped, *at, baseline, provider, hints, f64::from(size), rgb, options)
                        .with_context(|| format!("shaping PDF text chunk {stripped:?}"))?;
                    *at += adv;
                }
            }
            Err(err) => return Err(err).with_context(|| format!("shaping PDF text chunk {chunk:?}")),
        }
        chunk.clear();
        Ok(())
    };

    for c in text.chars() {
        if is_bidi_or_joiner(c) {
            chunk.push(c);
            has_base = false;
            continue;
        }
        if c == '\u{00AD}' {
            // Soft hyphen is non-printing inside a single line and must not become a variation-selector base.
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
        if fonts.pick(c, bold).is_some() {
            chunk.push(c);
            has_base = !c.is_whitespace();
        } else if c.is_whitespace() && fonts.pick(' ', bold).is_some() {
            // Uncovered Unicode space (e.g. U+2009 Thin Space): emit normal space so BiDi runs stay whole
            // and width matches `char_advance()`.
            chunk.push(' ');
            has_base = false;
        } else {
            flush(document, &fonts.provider, &mut chunk, &mut at)?;
            has_base = false;
            at += f64::from(fonts.char_advance(c, bold) * size);
        }
    }
    flush(document, &fonts.provider, &mut chunk, &mut at)?;
    Ok(())
}

/// Fit text into a width, breaking Latin at spaces and anything else on cluster boundaries.
fn wrap(fonts: &mut Fonts, text: &str, max: f32, size: f32, bold: bool) -> Vec<String> {
    let mut rows = vec![];
    let mut row = String::new();
    let mut width = 0.0;
    for cluster in clusters(text) {
        let first = cluster.chars().next().unwrap_or(' ');
        let advance = fonts.width(cluster, size, bold);
        if !row.is_empty() && width + advance > max {
            // Take a whole word down with it, unless it is the only thing here.
            let word_start = if first.is_ascii_alphanumeric() { row.rfind(' ').map(|i| i + 1).filter(|i| row[*i..].chars().all(|c| c.is_ascii_graphic())) } else { None };
            let carried = word_start.map_or(String::new(), |i| row.split_off(i));
            rows.push(row.trim_end().to_string());
            width = fonts.width(&carried, size, bold);
            row = carried;
            if cluster == " " {
                continue;
            }
        }
        row.push_str(cluster);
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

fn header(document: &mut DocumentBuilder, page: PageHandle, fonts: &mut Fonts, title: &str, right: &str) -> Result<()> {
    if fonts.is_empty() {
        return Ok(());
    }
    let right_width = fonts.width(right, HEADER_SIZE, false);
    let room = WIDTH - 2.0 * MARGIN - 140.0;
    let ellipsis_w = fonts.width("…", HEADER_SIZE, false);
    let cleaned = clean(title);
    let mut shown = String::new();
    let mut width = 0.0;
    let total_w = fonts.width(&cleaned, HEADER_SIZE, false);
    if total_w <= room {
        shown = cleaned;
    } else {
        let budget = (room - ellipsis_w).max(0.0);
        for cluster in clusters(&cleaned) {
            let cw = fonts.width(cluster, HEADER_SIZE, false);
            if width + cw > budget {
                shown.push('…');
                break;
            }
            shown.push_str(cluster);
            width += cw;
        }
    }
    draw(document, page, fonts, &shown, MARGIN, HEADER_Y, HEADER_SIZE, false, MUTED)?;
    draw(document, page, fonts, right, WIDTH - MARGIN - right_width, HEADER_Y, HEADER_SIZE, false, MUTED)?;
    Ok(())
}

/// The pages' paper: the boards' own, white for white paper and black ink, or the usual one with no board.
fn sheet(boards: &[Drawn]) -> u32 {
    boards.first().map_or(PAPER, |b| b.paper)
}

fn paper(document: &mut DocumentBuilder, page: PageHandle, rgb: u32) -> Result<()> {
    document
        .add_path(page, vec![PathSegment::Rect { x: 0.0, y: 0.0, width: f64::from(WIDTH), height: f64::from(HEIGHT) }], fill_style(rgb))
        .context("drawing PDF page paper")
}

/// Inspect raw JPEG SOF markers to obtain `(width, height, raw_components)` directly from the bitstream.
/// Unlike `image::codecs::jpeg::JpegDecoder::color_type()` (which reports decoded output `Rgb8` even for
/// 4-component CMYK/YCCK JPEGs), this reflects the actual coded component count for safe `/DCTDecode` passthrough.
fn jpeg_sof_info(bytes: &[u8]) -> Option<(u32, u32, u8)> {
    if bytes.len() < 4 || bytes[0] != 0xFF || bytes[1] != 0xD8 {
        return None;
    }
    let mut i = 2usize;
    while i + 1 < bytes.len() {
        while i < bytes.len() && bytes[i] != 0xFF {
            i += 1;
        }
        while i < bytes.len() && bytes[i] == 0xFF {
            i += 1;
        }
        if i >= bytes.len() {
            return None;
        }
        let marker = bytes[i];
        i += 1;
        if marker == 0xD9 || marker == 0xDA {
            // EOI or SOS before SOF.
            return None;
        }
        if matches!(marker, 0x01 | 0xD0..=0xD7) {
            continue;
        }
        if i + 2 > bytes.len() {
            return None;
        }
        let seg_len = u16::from_be_bytes([bytes[i], bytes[i + 1]]) as usize;
        if seg_len < 2 || i + seg_len > bytes.len() {
            return None;
        }
        let is_sof = matches!(marker, 0xC0..=0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF);
        if is_sof {
            if seg_len < 8 {
                return None;
            }
            let height = u16::from_be_bytes([bytes[i + 3], bytes[i + 4]]) as u32;
            let width = u16::from_be_bytes([bytes[i + 5], bytes[i + 6]]) as u32;
            let components = bytes[i + 7];
            return (width > 0 && height > 0).then_some((width, height, components));
        }
        i += seg_len;
    }
    None
}

/// Pass verified 1- or 3-component JPEGs straight through as `/DCTDecode`; decode 4-component CMYK/YCCK JPEGs
/// and PNG/WebP/GIF images into Flate-compressed RGB8 or RGBA8 (with `/SMask` for alpha).
fn image_data_of(image: &PageImage) -> Option<ImageData> {
    if image.mime == "image/jpeg" {
        if let Some((width, height, components @ (1 | 3))) = jpeg_sof_info(&image.bytes) {
            return Some(ImageData::Jpeg { data: image.bytes.clone(), width, height, components });
        }
    }
    let picture = image::load_from_memory(&image.bytes).ok()?;
    if picture.color().has_alpha() {
        let rgba = picture.into_rgba8();
        Some(ImageData::Rgba8 { width: rgba.width(), height: rgba.height(), pixels: rgba.into_raw() })
    } else {
        let rgb = picture.into_rgb8();
        Some(ImageData::Rgb8 { width: rgb.width(), height: rgb.height(), pixels: rgb.into_raw() })
    }
}

/// Borrow the original encoded payloads instead of keeping an additional copy of decoded pixels.
type ImageCache<'a> = HashMap<(&'a str, &'a [u8]), ImageHandle>;

/// Draw a board image placed at top-left `(x_page, top_page)` in top-down page points.
fn draw_image<'a>(
    document: &mut DocumentBuilder,
    images: &mut ImageCache<'a>,
    page_handle: PageHandle,
    image: &'a PageImage,
    x_page: f64,
    top_page: f64,
    width: f64,
    height: f64,
) -> Result<()> {
    let y = pdf_y(top_page + height);
    if ![x_page, y, width, height].into_iter().all(f64::is_finite) || width <= 0.0 || height <= 0.0 {
        return Ok(());
    }
    // zpdf 0.26 deduplicates embedded images by decoded content; reuse the handle
    // before decoding too when the same source image appears on multiple boards.
    let key = (image.mime.as_str(), image.bytes.as_slice());
    let handle = if let Some(&handle) = images.get(&key) {
        handle
    } else {
        // A page that cannot be read costs the file its picture, not the marks on it.
        let Some(data) = image_data_of(image) else { return Ok(()) };
        let handle = document.embed_image(data).context("embedding PDF image")?;
        images.insert(key, handle);
        handle
    };
    document.add_image_handle(page_handle, handle, x_page, y, width, height).context("adding PDF image")
}

/// The board, as large as fits under the header and centred.
fn draw_board<'a>(document: &mut DocumentBuilder, images: &mut ImageCache<'a>, page_handle: PageHandle, board: &'a Drawn) -> Result<()> {
    let (x, y, w, h) = board.frame(BOARD_PADDING);
    if ![x, y, w, h].into_iter().all(f64::is_finite) || w <= 0.0 || h <= 0.0 {
        return Ok(());
    }
    let (w_room, h_room) = (f64::from(WIDTH - 2.0 * BOARD_SIDE), f64::from(HEIGHT - BOARD_TOP - BOARD_BOTTOM));
    let k = (w_room / w).min(h_room / h);
    if !k.is_finite() || k <= 0.0 {
        return Ok(());
    }
    let left = (f64::from(WIDTH) - w * k) / 2.0;
    let top = f64::from(BOARD_TOP) + (h_room - h * k) / 2.0;
    let tx = left - x * k;
    let ty = top - y * k;

    if let Some(page) = &board.page {
        draw_image(document, images, page_handle, &page.image, tx, ty, page.w * k, page.h * k)?;
    }
    for p in &board.pictures {
        draw_image(document, images, page_handle, &p.image, tx + p.x * k, ty + p.y * k, p.w * k, p.h * k)?;
    }

    let mut paint = |under: bool, blend: BlendMode| -> Result<()> {
        for stroke in board.strokes.iter().filter(|s| s.style.under == under) {
            let Some((first, rest)) = stroke.outline.split_first() else { continue };
            let map = |pt: [f32; 2]| -> Option<(f64, f64)> {
                let px = tx + f64::from(pt[0]) * k;
                let py = pdf_y(ty + f64::from(pt[1]) * k);
                (px.is_finite() && py.is_finite()).then_some((px, py))
            };
            let Some((fx, fy)) = map(*first) else { continue };
            let mut segments = Vec::with_capacity(stroke.outline.len() + 1);
            segments.push(PathSegment::MoveTo { x: fx, y: fy });
            let mut valid = true;
            for pt in rest {
                let Some((px, py)) = map(*pt) else {
                    valid = false;
                    break;
                };
                segments.push(PathSegment::LineTo { x: px, y: py });
            }
            if !valid {
                continue;
            }
            segments.push(PathSegment::Close);
            let alpha = if stroke.style.alpha.is_finite() { f64::from(stroke.style.alpha.clamp(0.0, 1.0)) } else { 1.0 };
            let options = PathPaintOptions::new().with_fill_opacity(alpha).with_blend_mode(blend);
            document
                .add_path_with_options(page_handle, segments, fill_style(stroke.style.rgb), options)
                .context("drawing PDF board stroke")?;
        }
        Ok(())
    };
    paint(true, BlendMode::Multiply)?;
    paint(false, BlendMode::Normal)?;
    Ok(())
}

fn draw_lead(document: &mut DocumentBuilder, page: PageHandle, fonts: &mut Fonts, lead: Lead, x: f32, baseline: f32, size: f32) -> Result<()> {
    match lead {
        Lead::Nothing => Ok(()),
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
                document.add_path(page, outer, fill_style(MUTED)).context("drawing PDF open checkbox")
            } else {
                document.add_path(page, outer, fill_style(0x28_61_43)).context("drawing PDF done checkbox")?;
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
                document.add_path(page, tick, fill_style(0xff_ff_ff)).context("drawing PDF checkbox tick")
            }
        }
    }
}

pub fn pdf(doc: &Doc, boards: &[Drawn]) -> Result<Output> {
    pdf_with(doc, boards, Fonts::system())
}

fn pdf_with(doc: &Doc, boards: &[Drawn], mut fonts: Fonts) -> Result<Output> {
    ensure!(WIDTH > 0.0 && HEIGHT > 0.0, "bad page size");
    let mut document = DocumentBuilder::new();
    if !doc.title.is_empty() {
        document.set_title(doc.title.clone());
    }
    document.set_creator("Alcyo");
    let shown: Vec<(usize, &Drawn)> = boards
        .iter()
        .enumerate()
        .filter(|(_, b)| !b.strokes.is_empty() || b.page.is_some() || !b.pictures.is_empty())
        .collect();
    // Every page on the boards' paper, so white paper and black ink is white throughout.
    let sheet = sheet(boards);
    let mut pages_added = 0usize;
    let mut images = ImageCache::new();
    for (index, board) in &shown {
        let page = document.add_page(f64::from(WIDTH), f64::from(HEIGHT));
        pages_added += 1;
        paper(&mut document, page, sheet)?;
        let label = match (boards.len() > 1, doc.english) {
            (true, true) => format!("Board {}", index + 1),
            (true, false) => format!("第 {} 张板", index + 1),
            (false, true) => "Board".to_string(),
            (false, false) => "板书".to_string(),
        };
        header(&mut document, page, &mut fonts, &doc.title, &label)?;
        draw_board(&mut document, &mut images, page, board)?;
    }

    let has_text = !doc.summary.trim().is_empty() || !doc.lines.is_empty();
    let text_left_out = has_text && fonts.is_empty();
    if has_text && !fonts.is_empty() {
        let rows = rows_of(doc);
        let continued = |n: u32| if doc.english { format!("Transcript {n}") } else { format!("会议记录 {n}") };
        let mut number = 1;
        let mut page = document.add_page(f64::from(WIDTH), f64::from(HEIGHT));
        pages_added += 1;
        paper(&mut document, page, sheet)?;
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
                    paper(&mut document, page, sheet)?;
                    header(&mut document, page, &mut fonts, &doc.title, &continued(number))?;
                    y = TEXT_TOP;
                }
                let baseline = y + row.size * 1.15;
                let left = MARGIN + row.indent;
                if i == 0 {
                    draw_lead(&mut document, page, &mut fonts, row.lead, left, baseline, row.size)?;
                }
                let text_x = left + if row.lead == Lead::Nothing { 0.0 } else { row.size * 1.2 };
                draw(&mut document, page, &mut fonts, text, text_x, baseline, row.size, row.bold, row.color)?;
                y += height;
            }
        }
    }
    // Many PDF viewers (including Apple PDFKit / Preview) refuse 0-page documents; emit one blank sheet when empty.
    if pages_added == 0 {
        let page = document.add_page(f64::from(WIDTH), f64::from(HEIGHT));
        paper(&mut document, page, sheet)?;
    }
    let bytes = document.build().map_err(|e| anyhow!("could not write the PDF: {e}"))?;
    Ok(Output { bytes, text_left_out })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ink::tests::board;
    use crate::ink::{Page, Picture, Shape};
    use crate::Said;
    use alcyo_board::compose::Style;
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

    fn extract_page_text(bytes: &[u8], page_idx: usize) -> String {
        let parsed = zpdf_document::PdfDocument::open(bytes.to_vec()).unwrap();
        let page = parsed.page(page_idx).unwrap();
        let content = parsed.page_content_bytes(&page).unwrap();
        let mut fonts = parsed.load_page_fonts(&page);
        let mut spans = Vec::new();
        let _ = zpdf_content::interpreter::ContentInterpreter::new(page.effective_box())
            .with_document(parsed.file(), &page.resources)
            .with_fonts(&mut fonts)
            .with_text_sink(&mut spans)
            .interpret(&content);
        zpdf_content::text::spans_to_text(spans, 2.0)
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
        let parsed = zpdf_document::PdfDocument::open(out.bytes).unwrap();
        assert_eq!(parsed.page_count(), 1);
        let page = parsed.file().resolve(parsed.page_id(0).unwrap()).unwrap();
        assert!(page.as_dict().unwrap().get("Resources").unwrap().as_dict().unwrap().0.is_empty());
    }

    #[test]
    fn repeated_board_images_share_xobjects_without_collapsing_distinct_images() {
        let picture = |rgb: u8| {
            let rgba = image::RgbaImage::from_pixel(24, 24, image::Rgba([rgb, 90, 220, 150]));
            let mut png = std::io::Cursor::new(Vec::new());
            image::DynamicImage::ImageRgba8(rgba).write_to(&mut png, image::ImageFormat::Png).unwrap();
            Picture { image: PageImage { mime: "image/png".into(), bytes: png.into_inner() }, x: 0.0, y: 0.0, w: 60.0, h: 60.0 }
        };
        let repeated = picture(30);
        let distinct = picture(60);
        let boards: Vec<_> = (0..8).map(|i| Drawn {
            strokes: vec![],
            bounds: alcyo_board::board_layout::Bounds { x0: 0.0, y0: 0.0, x1: 100.0, y1: 100.0 },
            page: None,
            pictures: vec![if i == 7 { distinct.clone() } else { repeated.clone() }],
            paper: 0xff_ff_ff,
        }).collect();
        let mut meeting = doc(0);
        meeting.summary.clear();
        let out = pdf_with(&meeting, &boards, Fonts::built_in()).unwrap();
        let parsed = zpdf_document::PdfDocument::open(out.bytes.clone()).unwrap();
        assert_eq!(parsed.page_count(), 8);
        let objects: Vec<_> = (0..8).map(|i| {
            let page = parsed.page(i).unwrap();
            assert_eq!(page.resources.xobjects.len(), 1);
            let (name, id) = page.resources.xobjects.iter().next().unwrap();
            let content = parsed.page_content_bytes(&page).unwrap();
            assert!(String::from_utf8_lossy(&content).contains(&format!("/{name} Do")));
            *id
        }).collect();
        assert!(objects[..7].iter().all(|id| *id == objects[0]));
        assert_ne!(objects[0], objects[7]);
        let raw = String::from_utf8_lossy(&out.bytes);
        assert_eq!(raw.matches("/Subtype /Image").count(), 4, "two color images and two alpha masks");
        assert_eq!(raw.matches("/SMask ").count(), 2);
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
                assert_eq!(face == 1, bold, "{c} in the {} weight", if bold { "bold" } else { "regular" });
            }
        }
        let mut written = doc(2);
        written.summary = "### 结论\n- 主打年轻化，日本語・한국어・Русский".into();
        let out = pdf_with(&written, &[], Fonts::built_in()).unwrap();
        assert!(out.bytes.starts_with(b"%PDF"));
        assert!(!out.text_left_out);
        // Text is written in the font, its outlines embedded, rather than left out as with no font at all.
        let bare = pdf_with(&written, &[], Fonts::empty()).unwrap();
        assert!(bare.text_left_out);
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

        // Variation selector clusters stay glued to their base character across wrap boundaries.
        let mut built_in = Fonts::built_in();
        let vs_line = format!("{}礼\u{fe00}tail", "中".repeat(76));
        let wrapped = wrap(&mut built_in, &vs_line, WIDTH - 2.0 * MARGIN - 7.0, BODY, false);
        assert!(wrapped.iter().any(|r| r.contains("礼\u{fe00}")), "variation selector split across lines: {wrapped:?}");
        assert!(!wrapped.iter().any(|r| r.starts_with('\u{fe00}')), "orphaned variation selector: {wrapped:?}");
    }

    #[test]
    fn jpeg_sof_parser_distinguishes_rgb_gray_and_cmyk() {
        // Minimal synthetic SOF0 headers for 1, 3, and 4 components.
        let make_sof = |comps: u8| -> Vec<u8> {
            vec![0xFF, 0xD8, 0xFF, 0xC0, 0x00, 0x0B, 0x08, 0x00, 0x10, 0x00, 0x20, comps, 1, 1, 0]
        };
        assert_eq!(jpeg_sof_info(&make_sof(1)), Some((32, 16, 1)));
        assert_eq!(jpeg_sof_info(&make_sof(3)), Some((32, 16, 3)));
        assert_eq!(jpeg_sof_info(&make_sof(4)), Some((32, 16, 4)));
        // 4-component CMYK header MUST NOT pass through as DCTDecode DeviceRGB.
        assert!(image_data_of(&PageImage { mime: "image/jpeg".into(), bytes: make_sof(4) }).is_none());
    }

    #[test]
    fn exported_pdf_preserves_metadata_text_pagination_multiply_and_transparent_images() {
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
        let png_bytes = png.into_inner();
        drawn.pictures.push(Picture { image: PageImage { mime: "image/png".into(), bytes: png_bytes.clone() }, x: 40.0, y: 30.0, w: 80.0, h: 80.0 });

        // Highlighter stroke with Multiply blend
        drawn.strokes.push(Shape {
            outline: vec![[10.0, 20.0], [160.0, 20.0], [160.0, 50.0], [10.0, 50.0]],
            style: Style { rgb: 0xff_eb_3b, alpha: 0.45, under: true },
        });
        // Non-finite alpha must fall back safely to opaque rather than dropping or failing.
        drawn.strokes.push(Shape {
            outline: vec![[20.0, 60.0], [80.0, 60.0], [80.0, 75.0], [20.0, 75.0]],
            style: Style { rgb: 0x11_22_33, alpha: f32::NAN, under: false },
        });
        // Non-finite picture coordinate must not emit `NaN` into the PDF content stream.
        drawn.pictures.push(Picture { image: PageImage { mime: "image/png".into(), bytes: png_bytes.clone() }, x: f64::NAN, y: 10.0, w: 20.0, h: 20.0 });

        // 45 lines to force multi-page pagination plus multilingual + uncovered emoji + BiDi/VS edge cases.
        let mut meeting = doc(45);
        meeting.title = "架构评审 · Review".into();
        meeting.summary = "### 待办\n- [ ] 写接口 A😄B\n- [x] 定方案\n- 日本語・한국어・Русский\n- prefix A\u{202e}\u{00ad}\u{fe0f}\u{202c} suffix".into();
        let out = pdf_with(&meeting, &[drawn], Fonts::built_in()).unwrap();
        assert!(!out.text_left_out);

        let parsed = zpdf_document::PdfDocument::open(out.bytes.clone()).unwrap();
        assert!(parsed.page_count() >= 3, "expected board + >=2 paginated text pages, got {}", parsed.page_count());
        let info = parsed.info().expect("PDF /Info dictionary");
        assert_eq!(info.title.as_deref(), Some("架构评审 · Review"));
        assert_eq!(info.creator.as_deref(), Some("Alcyo"));

        // Verify page 1 content stream has no NaN tokens and carries Multiply/SMask/DCTDecode objects.
        let p1 = parsed.page(0).unwrap();
        let p1_content = String::from_utf8_lossy(&parsed.page_content_bytes(&p1).unwrap()).into_owned();
        assert!(!p1_content.contains("NaN"), "NaN leaked into PDF content stream: {p1_content}");
        let raw = String::from_utf8_lossy(&out.bytes);
        assert!(raw.contains("/Multiply"), "highlighter Multiply blend mode missing");
        assert!(raw.contains("/SMask"), "transparent PNG SMask missing");
        assert!(raw.contains("/DCTDecode"), "JPEG passthrough DCTDecode missing");

        let p2 = extract_page_text(&out.bytes, 1);
        assert!(
            p2.contains("架构评审") && p2.contains("写接口") && p2.contains("日本語") && p2.contains("한국어") && p2.contains("Русский"),
            "page 2 text: {p2}"
        );
        // Uncovered emoji skipped gracefully without losing A/B, and BiDi+VS line never silently dropped.
        assert!(p2.contains("prefix") && p2.contains("suffix"), "BiDi/VS line lost: {p2}");
        let p3 = extract_page_text(&out.bytes, 2);
        assert!(p3.contains("会议记录 2") && p3.contains("第 44 句"), "page 3 text: {p3}");

        // Pictures-only board must not be filtered out, and damaged images must not break export.
        let pic_only = Drawn {
            strokes: vec![],
            bounds: alcyo_board::board_layout::Bounds { x0: 0.0, y0: 0.0, x1: 100.0, y1: 100.0 },
            page: None,
            pictures: vec![
                Picture { image: PageImage { mime: "image/png".into(), bytes: png_bytes }, x: 0.0, y: 0.0, w: 60.0, h: 60.0 },
                Picture { image: PageImage { mime: "image/png".into(), bytes: b"not-a-png".to_vec() }, x: 60.0, y: 0.0, w: 30.0, h: 30.0 },
            ],
            paper: 0xff_ff_ff,
        };
        let mut no_text = doc(0);
        no_text.summary.clear();
        let pic_out = pdf_with(&no_text, &[pic_only], Fonts::built_in()).unwrap();
        assert!(String::from_utf8_lossy(&pic_out.bytes).contains("/SMask"), "pictures-only board was skipped");
    }

    #[test]
    fn thin_space_and_unicode_spaces_stay_within_page_bounds() {
        let mut meeting = doc(0);
        meeting.summary = format!("### Spaces\n- {}", "1\u{2009}000 ".repeat(40));
        let out = pdf(&meeting, &[]).unwrap();
        let parsed = zpdf_document::PdfDocument::open(out.bytes).unwrap();
        let page = parsed.page(0).unwrap();
        let content = parsed.page_content_bytes(&page).unwrap();
        let mut fonts = parsed.load_page_fonts(&page);
        let mut spans = Vec::new();
        let _ = zpdf_content::interpreter::ContentInterpreter::new(page.effective_box())
            .with_document(parsed.file(), &page.resources)
            .with_fonts(&mut fonts)
            .with_text_sink(&mut spans)
            .with_text_geometry(true)
            .interpret(&content);
        let max_x = spans.iter().map(|s| s.x + s.advance).fold(0.0_f64, f64::max);
        assert!(max_x <= f64::from(WIDTH - MARGIN) + 5.0, "text overflowed right margin: max_x={max_x:.2} vs page WIDTH={WIDTH}");
    }

    #[test]
    fn last_resort_never_hijacks_fallback_and_rtl_thin_space_preserves_order() {
        let mut meeting = doc(0);
        meeting.summary = "### Scripts\n- ♥️क ख नमस्ते ไทย ⚙\n- אבג\u{2009}דהו".into();
        let out = pdf(&meeting, &[]).unwrap();
        let raw = String::from_utf8_lossy(&out.bytes);
        assert!(!raw.contains("LastResort"), "LastResort fallback font must never be embedded");
        let text = extract_page_text(&out.bytes, 0);
        // Thin Space U+2009 must normalize cleanly without reversing the two Hebrew words.
        assert!(text.contains("אבג") && text.contains("דהו"), "Hebrew text missing: {text}");
        if let (Some(a), Some(b)) = (text.find("אבג"), text.find("דהו")) {
            assert!(a < b, "RTL word order inverted around thin space: {text:?}");
        }
    }
}
