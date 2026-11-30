//! Importing a PDF: one board per page, rendered as a JPEG underlay with its text layer
//! pinned in board coordinates using pure-Rust `zpdf`.

use crate::paper::{analyze_page, BlockKind, PaperArea, PaperState, TextPiece};
use crate::regions::{page_graph, utf16_len, Area};
use anyhow::{anyhow, bail, Context, Result};
use alcyo_board::graph::{parse_ops, Graph};
use alcyo_board::spans::rotate_point;
use image::codecs::jpeg::JpegEncoder;
use regex::Regex;
use std::ops::Range;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock};
use zpdf::RenderBackend;

/// A page's width on the board. The picture has twice that, to stay clear when zoomed.
const WIDTH: f64 = 900.0;
const PICTURE_WIDTH: i32 = 1800;
const JPEG_QUALITY: u8 = 82;
const HYPHEN_AT_LINE_END: char = '\u{2}';
const SOFT_HYPHEN: char = '\u{00AD}';
/// The most boards made from one file, as each keeps a picture.
pub const MAX_PAGES: usize = 40;

static ONLY_REFERENCES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^(References|Bibliography|参考文献)").expect("valid"));
static NOT_SECTIONS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^(Abstract|摘要|References|Bibliography|参考文献)").expect("valid"));
static FIRST_SECTION: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^§1(?-u:\b)").expect("valid"));
static NUMBERED_NAME: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^§(\S+)\s+(.*)$").expect("valid"));

static FONT_PROVIDER: LazyLock<Arc<zpdf::FontProvider>> = LazyLock::new(|| {
    let provider = zpdf::FontProvider::new(true, zpdf::FontProviderLimits::default());
    let _ = provider.register_with_aliases(
        Arc::<[u8]>::from(alcyo_fonts::CJK_REGULAR.bytes),
        0,
        &[
            "Noto Sans CJK SC",
            "NotoSansCJKsc-Regular",
            "SimSun",
            "Songti SC",
            "STSong",
            "STSong-Light",
            "PingFang SC",
            "Heiti SC",
            "Microsoft YaHei",
            "MS Gothic",
            "Hiragino Kaku Gothic ProN",
            "Apple SD Gothic Neo",
        ],
    );
    let _ = provider.register_with_aliases(
        Arc::<[u8]>::from(alcyo_fonts::CJK_BOLD.bytes),
        0,
        &[
            "Noto Sans CJK SC Bold",
            "NotoSansCJKsc-Bold",
            "SimHei",
            "PingFang SC Semibold",
            "Heiti SC Medium",
            "Microsoft YaHei Bold",
        ],
    );
    let _ = provider.register_with_aliases(Arc::<[u8]>::from(alcyo_fonts::DM_SANS.bytes), 0, &["DM Sans"]);
    let _ = provider.register_with_aliases(Arc::<[u8]>::from(alcyo_fonts::JETBRAINS_MONO.bytes), 0, &["JetBrains Mono"]);
    Arc::new(provider)
});

pub struct NewPage {
    pub graph: Graph,
    pub jpeg: Vec<u8>,
}

pub struct PdfImport {
    pub pages: Vec<NewPage>,
    /// How many pages the file has.
    pub total: usize,
    /// Pages left over once the limit on boards was reached.
    pub unread: usize,
    /// Pages with no text layer.
    pub scanned: usize,
    /// Which of `pages` those are, so their pictures can be read for text by another means.
    pub scanned_pages: Vec<usize>,
    /// It looks like a paper, so the first board has an outline of its sections.
    pub paper: bool,
    /// Pages of nothing but references, which get no board.
    pub refs_skipped: usize,
    /// The numbered references, kept though their pages get no board, so "[12]" can be looked up.
    pub references: Vec<(u32, String)>,
    pub title: Option<String>,
}

/// A page's text as pieces in board coordinates.
pub struct PageText {
    pub w: f64,
    pub h: f64,
    pub pieces: Vec<TextPiece>,
}

/// A run of characters is one piece while it keeps going in one direction at one size.
struct Run {
    text: String,
    angle: f64,
    size: f64,
    /// Along the text's own direction.
    start: f64,
    end: f64,
    baseline: f64,
}

impl Run {
    fn finish(self, out: &mut Vec<TextPiece>) {
        if self.text.trim().is_empty() {
            return;
        }
        let angle = (self.angle != 0.0).then_some(self.angle);
        out.push(TextPiece {
            text: self.text,
            x: self.start,
            y: self.baseline - self.size,
            w: (self.end - self.start).max(0.1),
            h: self.size,
            angle,
        });
    }
}

fn is_cjk_char(c: char) -> bool {
    matches!(
        c as u32,
        0x2E80..=0x2FFF
            | 0x3040..=0x30FF
            | 0x31F0..=0x31FF
            | 0x3400..=0x4DBF
            | 0x4E00..=0x9FFF
            | 0xAC00..=0xD7AF
            | 0xF900..=0xFAFF
            | 0x20000..=0x2A6DF
    )
}

fn direction_angle(dx: f64, dy: f64) -> f64 {
    if !dx.is_finite() || !dy.is_finite() || (dx == 0.0 && dy == 0.0) {
        return 0.0;
    }
    // PDF user space is y-up, board space is y-down.
    let mut angle = (-dy).atan2(dx);
    if (angle + std::f64::consts::PI).abs() < 1e-5 {
        angle = std::f64::consts::PI;
    }
    let rounded = (angle * 1e6).round() / 1e6;
    if rounded.abs() < 1e-6 {
        0.0
    } else {
        rounded
    }
}

fn clean_pdf_text(raw: &str) -> String {
    raw.chars()
        .map(|c| if c == HYPHEN_AT_LINE_END || c == SOFT_HYPHEN { '-' } else { c })
        .collect()
}

fn push_segment(
    run: &mut Option<Run>,
    pieces: &mut Vec<TextPiece>,
    segment: &str,
    angle: f64,
    size: f64,
    local: [f64; 2],
    far: f64,
) {
    if segment.is_empty() {
        return;
    }
    if run.is_none() && segment.trim().is_empty() {
        return;
    }
    let carries = run.as_ref().is_some_and(|r| {
        r.angle == angle
            && (r.size - size).abs() < r.size * 0.05
            && (r.baseline - local[1]).abs() < size * 0.2
            && local[0] - r.end < size * 0.95
            && local[0] > r.start - size * 0.5
    });
    if !carries {
        if let Some(done) = run.take() {
            done.finish(pieces);
        }
        if segment.trim().is_empty() {
            return;
        }
    }
    match run {
        Some(r) => {
            let prev_char = r.text.chars().next_back();
            let next_char = segment.chars().next();
            if let (Some(prev), Some(next)) = (prev_char, next_char) {
                if !prev.is_whitespace() && !next.is_whitespace() {
                    let gap = local[0] - r.end;
                    let threshold = if is_cjk_char(prev) && is_cjk_char(next) {
                        size * 0.45
                    } else {
                        size * 0.18
                    };
                    if gap > threshold {
                        r.text.push(' ');
                    }
                }
            }
            r.text.push_str(segment);
            r.end = r.end.max(far);
        }
        None => {
            *run = Some(Run {
                text: segment.to_string(),
                angle,
                size,
                start: local[0],
                end: far.max(local[0]),
                baseline: local[1],
            });
        }
    }
}

fn push_text_with_controls(
    run: &mut Option<Run>,
    pieces: &mut Vec<TextPiece>,
    text: &str,
    angle: f64,
    size: f64,
    local: [f64; 2],
    far: f64,
) {
    let cleaned = clean_pdf_text(text);
    if !cleaned.chars().any(char::is_control) {
        push_segment(run, pieces, &cleaned, angle, size, local, far);
        return;
    }
    let mut start = None;
    for (idx, ch) in cleaned.char_indices() {
        if ch.is_control() {
            if let Some(s) = start.take() {
                push_segment(run, pieces, &cleaned[s..idx], angle, size, local, far);
            }
            if let Some(done) = run.take() {
                done.finish(pieces);
            }
        } else if start.is_none() {
            start = Some(idx);
        }
    }
    if let Some(s) = start {
        push_segment(run, pieces, &cleaned[s..], angle, size, local, far);
    }
}

fn cluster_direction(cluster: &[&zpdf::TextGlyph]) -> (f64, f64) {
    for g in cluster {
        let qx = g.quad[1].x - g.quad[0].x;
        let qy = g.quad[1].y - g.quad[0].y;
        if qx * qx + qy * qy > 1e-9 {
            return (qx, qy);
        }
        if g.advance.x * g.advance.x + g.advance.y * g.advance.y > 1e-9 {
            return (g.advance.x, g.advance.y);
        }
        let ux = g.quad[3].x - g.quad[0].x;
        let uy = g.quad[3].y - g.quad[0].y;
        if ux * ux + uy * uy > 1e-9 {
            return (uy, -ux);
        }
    }
    (1.0, 0.0)
}

fn spans_to_pieces(spans: &[zpdf::TextSpan], page_rect: zpdf::Rect, scale: f64) -> Vec<TextPiece> {
    let to_board = |p: zpdf::Point| -> [f64; 2] { [(p.x - page_rect.x0) * scale, (page_rect.y1 - p.y) * scale] };
    let mut pieces = vec![];
    let mut run: Option<Run> = None;

    for span in spans {
        if span.text.is_empty() || !span.size.is_finite() || span.size <= 0.0 {
            continue;
        }
        let size = f64::from(span.size) * scale;
        if !size.is_finite() || size <= 0.0 {
            continue;
        }
        if span.glyphs.is_empty() {
            let angle = if span.advance < 0.0 { direction_angle(-1.0, 0.0) } else { 0.0 };
            let origin = to_board(zpdf::Point::new(span.x, span.y));
            let end = to_board(zpdf::Point::new(span.x + span.advance, span.y));
            let local = rotate_point(origin, -angle);
            let far = rotate_point(end, -angle)[0].max(local[0]);
            push_text_with_controls(&mut run, &mut pieces, &span.text, angle, size, local, far);
            continue;
        }

        let mut i = 0;
        let mut last_range: Option<Range<usize>> = None;
        while i < span.glyphs.len() {
            let range = span.glyphs[i].text_range.clone();
            let mut j = i + 1;
            while j < span.glyphs.len() && span.glyphs[j].text_range == range {
                j += 1;
            }
            let cluster: Vec<&zpdf::TextGlyph> = span.glyphs[i..j].iter().collect();
            i = j;

            if range.is_empty() || last_range.as_ref() == Some(&range) {
                continue;
            }
            let Some(cluster_text) = span.text.get(range.clone()) else {
                continue;
            };
            last_range = Some(range);
            if cluster_text.is_empty() {
                continue;
            }
            let (dx, dy) = cluster_direction(&cluster);
            let angle = direction_angle(dx, dy);
            let local = rotate_point(to_board(cluster[0].origin), -angle);
            let mut far = local[0];
            for g in &cluster {
                let adv_end = zpdf::Point::new(g.origin.x + g.advance.x, g.origin.y + g.advance.y);
                far = far.max(rotate_point(to_board(adv_end), -angle)[0]);
                for corner in g.quad {
                    far = far.max(rotate_point(to_board(corner), -angle)[0]);
                }
            }
            push_text_with_controls(&mut run, &mut pieces, cluster_text, angle, size, local, far);
        }
    }

    if let Some(done) = run.take() {
        done.finish(&mut pieces);
    }
    pieces
}

fn open_zpdf(bytes: Arc<[u8]>, english: bool) -> Result<zpdf::PdfDocument> {
    let doc = zpdf::PdfDocument::open(bytes).map_err(|e| match e {
        zpdf::Error::PasswordRequired | zpdf::Error::WrongPassword => {
            anyhow!(if english {
                "This PDF is password-protected; remove the password and import it again"
            } else {
                "这个 PDF 有密码，先去掉密码再导入"
            })
        }
        zpdf::Error::UnsupportedEncryption => {
            anyhow!(if english {
                "This PDF uses an unsupported encryption method; remove the password and import it again"
            } else {
                "这个 PDF 使用了不支持的加密方式，先去掉密码再导入"
            })
        }
        zpdf::Error::NotAPdf
        | zpdf::Error::UnsupportedVersion(_, _)
        | zpdf::Error::InvalidXref(_)
        | zpdf::Error::UnexpectedEof(_)
        | zpdf::Error::InvalidObject(_, _)
        | zpdf::Error::MissingKey(_)
        | zpdf::Error::TypeMismatch { .. }
        | zpdf::Error::ObjectNotFound(_) => {
            anyhow!(if english {
                "Can't open the PDF: the file is damaged or is not really a PDF"
            } else {
                "PDF 打不开：文件损坏了，或者其实不是 PDF"
            })
        }
        other => anyhow!("{}{other}", if english { "Can't open the PDF: " } else { "PDF 打不开：" }),
    })?;
    Ok(doc.with_font_provider(Arc::clone(&FONT_PROVIDER)))
}

fn page_render_geometry(page: &zpdf::PdfPage, renderer: &zpdf::cpu::CpuRenderer<'_>) -> Option<(zpdf::Rect, f32, Option<f32>)> {
    let box_rect = page.effective_box();
    let unit = if page.user_unit.is_finite() && page.user_unit > 0.0 && page.user_unit <= 75_000.0 {
        page.user_unit
    } else {
        1.0
    };
    let rotate = page.rotate.rem_euclid(360);
    let (bw, bh) = (box_rect.width() * unit, box_rect.height() * unit);
    let (shown_w, shown_h) = if rotate == 90 || rotate == 270 { (bh, bw) } else { (bw, bh) };
    if !shown_w.is_finite() || !shown_h.is_finite() || shown_w <= 0.0 || shown_h <= 0.0 {
        return None;
    }
    let mut render_scale = (f64::from(PICTURE_WIDTH) / shown_w) as f32;
    if !render_scale.is_finite() || render_scale <= 0.0 {
        return None;
    }
    // CpuRenderer::begin_page rounds width up with ceil(); nudge down by ULPs if exact division overshoots by 1 px.
    while (shown_w * f64::from(render_scale)).ceil() as u64 > PICTURE_WIDTH as u64 && render_scale.to_bits() > 1 {
        render_scale = f32::from_bits(render_scale.to_bits() - 1);
    }
    let projected = zpdf::Rect::new(0.0, 0.0, shown_w, shown_h);
    let raster_scale = renderer.raster_scale(projected, render_scale);
    Some((box_rect, render_scale, raster_scale))
}

fn interpret_page_for_import(
    doc: &zpdf::PdfDocument,
    page: &zpdf::PdfPage,
    index: usize,
    colors: &mut zpdf::IccCache,
    raster_scale: Option<f32>,
    text_only: bool,
) -> Result<(zpdf::DisplayList, zpdf::FontCache, zpdf::ImageCache, Vec<zpdf::TextSpan>)> {
    let (content, mut diagnostics) = doc.page_content_with_diagnostics(page)?;
    let mut fonts = doc.load_page_fonts(page);
    let mut images = zpdf::ImageCache::new();
    let annotations = if text_only {
        Vec::new()
    } else {
        let annots = doc.page_annotations(page);
        diagnostics.malformed_content = diagnostics
            .malformed_content
            .saturating_add(page.annots.len().saturating_sub(annots.len()).min(u32::MAX as usize) as u32);
        annots
    };
    let layers = doc.oc_config();
    let output_intent = zpdf::output_intent_cmyk_profile(doc.file(), doc.page_output_intents(page), &doc.output_intents(), colors);
    let mut spans = Vec::new();
    let mut interpreter = zpdf::ContentInterpreter::new(page.effective_box())
        .with_page_rotation(page.rotate)
        .with_page_user_unit(page.user_unit)
        .with_document(doc.file(), &page.resources)
        .with_fonts(&mut fonts)
        .with_shared_fonts(doc)
        .with_images(&mut images)
        .with_colors(colors)
        .with_annotations(&annotations)
        .with_text_sink(&mut spans)
        .with_text_geometry(true);
    if let Some(layers) = &layers {
        interpreter = interpreter.with_optional_content(layers);
    }
    if let Some(profile) = output_intent {
        interpreter = interpreter.with_output_intent_cmyk(profile);
    }
    if text_only {
        interpreter = interpreter.with_skip_images(true).with_skip_type3_painting(true);
    } else if let Some(scale) = raster_scale {
        interpreter = interpreter.with_image_downscale(scale).with_clip_elision_scale(scale);
    }
    let (display_list, mut stats) = interpreter.interpret_with_stats(&content);
    stats.diagnostics.merge(diagnostics);
    stats.diagnostics.set_page(index);
    if text_only {
        stats.diagnostics.ensure_text_complete()?;
    } else {
        stats.diagnostics.ensure_complete()?;
    }
    Ok((display_list, fonts, images, spans))
}

/// Every page's text, for checking the reading of a real file.
pub fn read_text(bytes: &[u8]) -> Result<Vec<PageText>> {
    let document = open_zpdf(Arc::<[u8]>::from(bytes), true)?;
    let total = document.page_count();
    let mut colors = zpdf::IccCache::new();
    let mut out = Vec::with_capacity(total);
    for i in 0..total {
        let page = document.page(i)?;
        let (display_list, _, _, spans) = interpret_page_for_import(&document, &page, i, &mut colors, None, true)?;
        let rect = display_list.page_rect;
        let scale = WIDTH / rect.width();
        let pieces = spans_to_pieces(&spans, rect, scale);
        out.push(PageText { w: WIDTH, h: rect.height() * scale, pieces });
    }
    Ok(out)
}

struct RenderedPageWork {
    index: usize,
    height: f64,
    pieces: Vec<TextPiece>,
    jpeg: Vec<u8>,
    pw: usize,
    ink: Option<[f64; 4]>,
}

fn compact_rgba_to_rgb_in_place(rgba: &mut Vec<u8>, pixels: usize) {
    for i in 0..pixels {
        let s = i * 4;
        let d = i * 3;
        rgba[d] = rgba[s];
        rgba[d + 1] = rgba[s + 1];
        rgba[d + 2] = rgba[s + 2];
    }
    rgba.truncate(pixels * 3);
}

fn multiply_command_alpha(cmd: &mut zpdf::display_list::RenderCommand, factor: f32) {
    use zpdf::display_list::RenderCommand;
    match cmd {
        RenderCommand::FillPath { alpha, .. } | RenderCommand::StrokePath { alpha, .. } => {
            *alpha *= factor;
        }
        RenderCommand::DrawGlyphRun(run) => {
            run.alpha *= factor;
        }
        RenderCommand::DrawImage(draw) => {
            draw.alpha *= factor;
        }
        RenderCommand::DrawInlineImage(draw) => {
            draw.alpha *= factor;
        }
        _ => {}
    }
}

/// Remove mathematically equivalent `PushBlendGroup`/`PopBlendGroup` pairs before rasterizing.
/// Many PDFs wrap every vector element in an isolated `/Group << /S /Transparency /I true >>`
/// Form XObject; without elision, `CpuRenderer` allocates and clears full-page offscreen surfaces
/// for each group even though `SourceOver` with `Normal` blend and no soft mask is associative.
fn elide_redundant_blend_groups(dl: &mut zpdf::DisplayList) -> usize {
    use zpdf::display_list::{BlendMode, RenderCommand};

    struct BlendFrame {
        start: usize,
        blend_mode: BlendMode,
        isolated: bool,
        knockout: bool,
        alpha: f32,
        has_mask: bool,
        has_backdrop_dep: bool,
        has_nested_group: bool,
        draw_count: usize,
        single_draw_idx: Option<usize>,
    }

    let n = dl.commands.len();
    let mut stack: Vec<BlendFrame> = Vec::new();
    let mut remove = vec![false; n];
    let mut alpha_folds: Vec<(usize, f32)> = Vec::new();
    let mut elided = 0usize;

    for (idx, cmd) in dl.commands.iter().enumerate() {
        match cmd {
            RenderCommand::PushBlendGroup {
                blend_mode,
                isolated,
                knockout,
                alpha,
                mask,
                ..
            } => {
                stack.push(BlendFrame {
                    start: idx,
                    blend_mode: *blend_mode,
                    isolated: *isolated,
                    knockout: *knockout,
                    alpha: *alpha,
                    has_mask: mask.is_some(),
                    has_backdrop_dep: false,
                    has_nested_group: false,
                    draw_count: 0,
                    single_draw_idx: None,
                });
            }
            RenderCommand::FillPath { overprint, .. } | RenderCommand::StrokePath { overprint, .. } => {
                if let Some(top) = stack.last_mut() {
                    if overprint.is_some() {
                        top.has_backdrop_dep = true;
                    }
                    top.draw_count += 1;
                    if top.draw_count == 1 && overprint.is_none() {
                        top.single_draw_idx = Some(idx);
                    } else {
                        top.single_draw_idx = None;
                    }
                }
            }
            RenderCommand::DrawGlyphRun(run) => {
                if let Some(top) = stack.last_mut() {
                    if run.overprint.is_some() {
                        top.has_backdrop_dep = true;
                    }
                    top.draw_count += 1;
                    if top.draw_count == 1 && run.overprint.is_none() && run.glyphs.len() <= 1 {
                        top.single_draw_idx = Some(idx);
                    } else {
                        top.single_draw_idx = None;
                    }
                }
            }
            RenderCommand::DrawImage(_) | RenderCommand::DrawInlineImage(_) => {
                if let Some(top) = stack.last_mut() {
                    top.draw_count += 1;
                    if top.draw_count == 1 {
                        top.single_draw_idx = Some(idx);
                    } else {
                        top.single_draw_idx = None;
                    }
                }
            }
            RenderCommand::PopBlendGroup => {
                let Some(f) = stack.pop() else { continue };
                let empty = f.draw_count == 0 && !f.has_nested_group;
                let passthrough_normal = !f.has_mask
                    && !f.knockout
                    && f.blend_mode == BlendMode::Normal
                    && f.alpha >= 1.0
                    && !f.has_backdrop_dep;
                let single_translucent = !f.has_mask
                    && !f.knockout
                    && f.blend_mode == BlendMode::Normal
                    && f.alpha.is_finite()
                    && (0.0..1.0).contains(&f.alpha)
                    && !f.has_backdrop_dep
                    && !f.has_nested_group
                    && f.draw_count == 1
                    && f.single_draw_idx.is_some();

                if empty || passthrough_normal || single_translucent {
                    if single_translucent {
                        if let Some(draw_idx) = f.single_draw_idx {
                            alpha_folds.push((draw_idx, f.alpha));
                        }
                    }
                    remove[f.start] = true;
                    remove[idx] = true;
                    elided += 1;
                    if let Some(parent) = stack.last_mut() {
                        parent.has_backdrop_dep |= f.has_backdrop_dep;
                        parent.has_nested_group |= f.has_nested_group;
                        parent.draw_count += f.draw_count;
                        if parent.draw_count == 1 && f.draw_count == 1 && !f.has_nested_group {
                            parent.single_draw_idx = f.single_draw_idx;
                        } else if f.draw_count > 0 {
                            parent.single_draw_idx = None;
                        }
                    }
                } else if let Some(parent) = stack.last_mut() {
                    parent.has_nested_group = true;
                    parent.single_draw_idx = None;
                    if f.blend_mode != BlendMode::Normal || f.knockout || !f.isolated || f.has_backdrop_dep {
                        parent.has_backdrop_dep = true;
                    }
                }
            }
            _ => {}
        }
    }

    if elided == 0 {
        return 0;
    }
    for (draw_idx, factor) in alpha_folds {
        multiply_command_alpha(&mut dl.commands[draw_idx], factor);
    }
    dl.clear_command_ranges();
    let mut keep = remove.into_iter();
    dl.commands.retain(|_| !keep.next().unwrap_or(false));
    elided
}

fn process_zpdf_page(
    document: &zpdf::PdfDocument,
    i: usize,
    english: bool,
    colors: &mut zpdf::IccCache,
    probe_renderer: &zpdf::cpu::CpuRenderer<'_>,
) -> Result<RenderedPageWork> {
    let number = i + 1;
    let unusable = || {
        if english {
            format!("Page {number} could not produce a valid image. Crop the page or adjust its dimensions, then import the PDF again.")
        } else {
            format!("第 {number} 页无法生成有效的图片。请裁剪页面或调整页面尺寸后重新导入。")
        }
    };
    let page = document.page(i).map_err(|_| anyhow!(unusable()))?;
    let (_, render_scale, raster_scale) = page_render_geometry(&page, probe_renderer).ok_or_else(|| anyhow!(unusable()))?;
    let (mut display_list, fonts, images, spans) = interpret_page_for_import(document, &page, i, colors, raster_scale, false)
        .with_context(|| if english { format!("reading page {number}") } else { format!("读取第 {number} 页") })?;
    let rect = display_list.page_rect;
    if !rect.width().is_finite() || !rect.height().is_finite() || rect.width() <= 0.0 || rect.height() <= 0.0 {
        bail!(unusable());
    }
    elide_redundant_blend_groups(&mut display_list);
    let scale = WIDTH / rect.width();
    let height = rect.height() * scale;
    let pieces = spans_to_pieces(&spans, rect, scale);
    let mut renderer = zpdf::cpu::CpuRenderer::new().with_fonts(&fonts).with_images(&images);
    let mut rendered = renderer.render_display_list(&display_list, render_scale).map_err(|_| anyhow!(unusable()))?;
    let (pw, ph) = (rendered.width as usize, rendered.height as usize);
    if pw == 0 || ph == 0 || rendered.data.len() < pw * ph * 4 {
        bail!(unusable());
    }
    let ink = ink_box(&rendered.data, pw, ph);
    compact_rgba_to_rgb_in_place(&mut rendered.data, pw * ph);
    let mut jpeg = Vec::with_capacity(pw * ph / 8);
    JpegEncoder::new_with_quality(&mut jpeg, JPEG_QUALITY)
        .encode(&rendered.data, pw as u32, ph as u32, image::ExtendedColorType::Rgb8)
        .context("encoding the page")?;
    Ok(RenderedPageWork { index: i, height, pieces, jpeg, pw, ink })
}

pub fn import_pdf(bytes: &[u8], english: bool, cancel: &AtomicBool, progress: &mut dyn FnMut(usize, usize)) -> Result<PdfImport> {
    let shared_bytes = Arc::<[u8]>::from(bytes);
    let document = open_zpdf(Arc::clone(&shared_bytes), english)?;
    let total = document.page_count();
    let mut title = document
        .info()
        .and_then(|info| info.title)
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty());
    let mut pages: Vec<NewPage> = vec![];
    let (mut scanned, mut refs_skipped, mut captions, mut read) = (0, 0, 0, 0);
    let mut scanned_pages = vec![];
    let mut state = PaperState::default();
    let mut headings: Vec<String> = vec![];
    let mut reference_text: Vec<String> = vec![];

    let mut commit_work = |work: RenderedPageWork, title: &mut Option<String>, pages: &mut Vec<NewPage>| {
        let number = work.index + 1;
        if work.index == 0 && title.is_none() {
            *title = title_from_page(&work.pieces);
        }
        let was_in_refs = state.in_refs;
        let analysis = analyze_page(&work.pieces, WIDTH, work.height, &mut state);
        let mut areas: Vec<PaperArea> = analysis.areas;
        headings.extend(analysis.headings.into_iter().filter(|h| !NOT_SECTIONS.is_match(h)));
        captions += areas.iter().filter(|a| matches!(a.kind, BlockKind::Figure | BlockKind::Table)).count();
        reference_text.extend(areas.iter().filter(|a| a.kind == BlockKind::Reference).map(|a| a.area.text.clone()));
        // A page of nothing but references gets no board: nobody needs to turn past them.
        let refs_only = !areas.is_empty()
            && areas
                .iter()
                .all(|a| a.kind == BlockKind::Reference || (a.kind == BlockKind::Heading && ONLY_REFERENCES.is_match(&a.area.text)));
        if refs_only && (was_in_refs || state.in_refs) && !pages.is_empty() {
            refs_skipped += 1;
            return;
        }
        // No text layer: where anything is drawn counts as one block, so it can still be pointed at.
        if areas.is_empty() {
            scanned += 1;
            scanned_pages.push(pages.len());
            if let Some(b) = work.ink {
                let k = WIDTH / work.pw as f64;
                let name = if english { format!("Figure on page {number}") } else { format!("第 {number} 页的图") };
                areas.push(PaperArea {
                    kind: BlockKind::Figure,
                    area: Area { name: Some(name), x: b[0] * k, y: b[1] * k, w: b[2] * k, h: b[3] * k, ..Area::default() },
                });
            }
        }
        let plain: Vec<Area> = areas.into_iter().map(|a| a.area).collect();
        pages.push(NewPage { graph: page_graph(WIDTH, work.height, Some(number as u32), &plain), jpeg: work.jpeg });
    };

    let workers = std::thread::available_parallelism().map_or(1, usize::from).clamp(1, 4);
    if total <= 1 || workers == 1 {
        let mut colors = zpdf::IccCache::new();
        let probe_renderer = zpdf::cpu::CpuRenderer::new();
        for i in 0..total {
            if pages.len() >= MAX_PAGES {
                break;
            }
            if cancel.load(Ordering::Relaxed) {
                bail!("cancelled");
            }
            progress(i, total);
            read = i + 1;
            let work = process_zpdf_page(&document, i, english, &mut colors, &probe_renderer)?;
            commit_work(work, &mut title, &mut pages);
        }
    } else {
        // Bounded sliding-window worker pool: preserves exact page ordering, MAX_PAGES/unread counts, and cancel.
        drop(document);
        let mut next_submit = 0usize;
        let mut next_commit = 0usize;
        let mut in_flight = 0usize;
        let mut buffered: std::collections::BTreeMap<usize, RenderedPageWork> = std::collections::BTreeMap::new();
        let mut first_err: Option<anyhow::Error> = None;
        let abort = AtomicBool::new(false);

        std::thread::scope(|scope| {
            let (job_tx, job_rx) = std::sync::mpsc::channel::<usize>();
            let job_rx = Arc::new(std::sync::Mutex::new(job_rx));
            let (res_tx, res_rx) = std::sync::mpsc::channel::<Result<RenderedPageWork>>();

            for _ in 0..workers {
                let job_rx = Arc::clone(&job_rx);
                let res_tx = res_tx.clone();
                let bytes_ref = Arc::clone(&shared_bytes);
                let abort = &abort;
                scope.spawn(move || {
                    let worker_doc = match open_zpdf(bytes_ref, english) {
                        Ok(doc) => doc,
                        Err(e) => {
                            abort.store(true, Ordering::Relaxed);
                            let _ = res_tx.send(Err(e));
                            return;
                        }
                    };
                    let mut colors = zpdf::IccCache::new();
                    let probe = zpdf::cpu::CpuRenderer::new();
                    loop {
                        if abort.load(Ordering::Relaxed) {
                            break;
                        }
                        let page_idx = {
                            let Ok(guard) = job_rx.lock() else { break };
                            guard.recv().ok()
                        };
                        let Some(page_idx) = page_idx else { break };
                        if abort.load(Ordering::Relaxed) {
                            break;
                        }
                        if cancel.load(Ordering::Relaxed) {
                            abort.store(true, Ordering::Relaxed);
                            let _ = res_tx.send(Err(anyhow!("cancelled")));
                            break;
                        }
                        let res = process_zpdf_page(&worker_doc, page_idx, english, &mut colors, &probe);
                        let failed = res.is_err();
                        if failed {
                            abort.store(true, Ordering::Relaxed);
                        }
                        if res_tx.send(res).is_err() || failed {
                            break;
                        }
                    }
                });
            }
            drop(res_tx);

            while next_commit < total && pages.len() < MAX_PAGES {
                if cancel.load(Ordering::Relaxed) {
                    abort.store(true, Ordering::Relaxed);
                    first_err = Some(anyhow!("cancelled"));
                    break;
                }
                let budget = MAX_PAGES - pages.len();
                while in_flight < workers && (in_flight + buffered.len()) < budget && next_submit < total {
                    if job_tx.send(next_submit).is_err() {
                        break;
                    }
                    next_submit += 1;
                    in_flight += 1;
                }
                if in_flight == 0 {
                    break;
                }
                match res_rx.recv() {
                    Ok(Ok(work)) => {
                        in_flight -= 1;
                        buffered.insert(work.index, work);
                        while pages.len() < MAX_PAGES {
                            let Some(work) = buffered.remove(&next_commit) else {
                                break;
                            };
                            if cancel.load(Ordering::Relaxed) {
                                abort.store(true, Ordering::Relaxed);
                                first_err = Some(anyhow!("cancelled"));
                                break;
                            }
                            progress(next_commit, total);
                            read = next_commit + 1;
                            commit_work(work, &mut title, &mut pages);
                            next_commit += 1;
                        }
                        if first_err.is_some() {
                            break;
                        }
                    }
                    Ok(Err(e)) => {
                        abort.store(true, Ordering::Relaxed);
                        first_err = Some(e);
                        break;
                    }
                    Err(_) => break,
                }
            }
            abort.store(true, Ordering::Relaxed);
            drop(job_tx);
        });

        if let Some(err) = first_err {
            return Err(err);
        }
    }

    if cancel.load(Ordering::Relaxed) {
        bail!("cancelled");
    }
    progress(total, total);
    finish_pdf_import(pages, total, read, scanned, scanned_pages, headings, captions, refs_skipped, &reference_text, title, english)
}

fn finish_pdf_import(
    mut pages: Vec<NewPage>,
    total: usize,
    read: usize,
    scanned: usize,
    scanned_pages: Vec<usize>,
    headings: Vec<String>,
    captions: usize,
    refs_skipped: usize,
    reference_text: &[String],
    title: Option<String>,
    english: bool,
) -> Result<PdfImport> {
    // A paper gets an outline of its sections on the first board, to hang notes and questions on.
    let paper = headings.len() >= 2 && (captions > 0 || headings.iter().any(|h| FIRST_SECTION.is_match(h)));
    if paper {
        if let Some(first) = pages.first_mut() {
            let outline = if english { "Paper outline" } else { "论文结构" };
            let mut ops = vec![format!("T 「{outline}」")];
            ops.extend(headings.iter().take(30).map(|h| format!("L 「{outline}」 「{}」", outline_item(h))));
            first.graph.apply(&parse_ops(&ops.join("\n")));
        }
    }
    let references = numbered_references(reference_text);
    if let Some(first) = pages.first_mut().filter(|_| !references.is_empty()) {
        first.graph.extra.insert("references".into(), serde_json::json!(references));
    }
    Ok(PdfImport {
        pages,
        total,
        unread: total - read,
        scanned,
        scanned_pages,
        paper,
        refs_skipped,
        references,
        title: title.map(|t| utf16_prefix(&t, 80)),
    })
}

/// The part of a page holding anything, in pixels. Looking at every few pixels is enough.
fn ink_box(rgba: &[u8], width: usize, height: usize) -> Option<[f64; 4]> {
    const STEP: usize = 4;
    let (mut x0, mut y0, mut x1, mut y1) = (width, height, None, None::<usize>);
    for y in (0..height).step_by(STEP) {
        for x in (0..width).step_by(STEP) {
            let p = &rgba[(y * width + x) * 4..][..4];
            if p[3] > 40 && p[0].min(p[1]).min(p[2]) < 230 {
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(Some(x));
                y1 = y1.max(Some(y));
            }
        }
    }
    Some([x0 as f64, y0 as f64, (x1? - x0 + STEP) as f64, (y1? - y0 + STEP) as f64])
}

fn utf16_prefix(s: &str, units: usize) -> String {
    let kept: Vec<u16> = s.encode_utf16().take(units).collect();
    String::from_utf16_lossy(&kept)
}

/// A heading as an item on the outline: the number goes last, as the board numbers its own items.
fn outline_item(heading: &str) -> String {
    let clean: String = heading.chars().filter(|c| !matches!(c, '「' | '」' | '\n')).collect();
    match NUMBERED_NAME.captures(&clean) {
        Some(m) => format!("{}（§{}）", utf16_prefix(&m[2], 28), &m[1]),
        None => utf16_prefix(&clean, 30),
    }
}

/// With no title in the file, the largest line on the first page, within reason.
fn title_from_page(pieces: &[TextPiece]) -> Option<String> {
    let flat: Vec<&TextPiece> = pieces.iter().filter(|p| p.angle.is_none()).collect();
    let big = flat.iter().map(|p| p.h).fold(f64::NEG_INFINITY, f64::max);
    let mut line: Vec<&&TextPiece> = flat.iter().filter(|p| p.h >= big * 0.95).collect();
    line.sort_by(|a, b| a.y.total_cmp(&b.y).then(a.x.total_cmp(&b.x)));
    let words: Vec<&str> = line.iter().map(|p| p.text.as_str()).collect();
    let text = words.join(" ").split_whitespace().collect::<Vec<_>>().join(" ");
    (4..=120).contains(&utf16_len(&text)).then_some(text)
}

static ENTRY: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?:^|\s)(?:\[(\d{1,3})\]|(\d{1,3})\.)\s+").expect("valid"));

/// Reference entries by their number: "[12] A. Author. Title." or "12. A. Author. Title.", split where
/// a block holds several. Author–year lists have no numbers and are left out.
fn numbered_references(blocks: &[String]) -> Vec<(u32, String)> {
    let text = blocks.join("\n");
    let starts: Vec<(usize, usize, u32)> = ENTRY
        .captures_iter(&text)
        .filter_map(|c| {
            let n = c.get(1).or(c.get(2))?;
            Some((c.get(0)?.start(), c.get(0)?.end(), n.as_str().parse().ok()?))
        })
        .collect();
    let mut out: Vec<(u32, String)> = vec![];
    let mut expected = 1;
    for (i, &(_, end, n)) in starts.iter().enumerate() {
        // Entries count up from one; a number out of step is a page number or a year's tail, not an entry.
        if n != expected {
            continue;
        }
        let stop = starts.iter().skip(i + 1).find(|s| s.2 == n + 1).map_or(text.len(), |s| s.0);
        let entry: String = text[end..stop].split_whitespace().collect::<Vec<_>>().join(" ");
        if !entry.is_empty() {
            out.push((n, entry.chars().take(240).collect()));
            expected += 1;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::GenericImageView;

    #[test]
    fn numbered_references_are_kept_by_number() {
        let blocks = vec![
            "[1] A. Vaswani et al. Attention is all you need. NeurIPS 2017.".to_string(),
            "[2] J. Devlin et al. BERT: pre-training of deep bidirectional transformers. 2019. [3] T. Brown et al. Language models are few-shot learners.".to_string(),
            "12 Page footer".to_string(),
        ];
        let refs = super::numbered_references(&blocks);
        assert_eq!(refs.iter().map(|r| r.0).collect::<Vec<_>>(), [1, 2, 3]);
        assert!(refs[1].1.starts_with("J. Devlin et al. BERT"));
        assert!(!refs[1].1.contains("Brown"), "an entry ends where the next begins");
        let dotted = super::numbered_references(&["1. Smith, A. Title one. 2. Jones, B. Title two.".to_string()]);
        assert_eq!(dotted.len(), 2);
        assert!(super::numbered_references(&["Smith, A. (2020). Title. Jones, B. (2021).".to_string()]).is_empty(), "author-year has no numbers");
    }

    /// A small PDF of text lines, each given as x, y from the bottom, and the text.
    fn pdf(width: u32, height: u32, rotate: u32, title: Option<&str>, pages: &[Vec<(u32, u32, &str)>]) -> Vec<u8> {
        pdf_with_crop(width, height, None, rotate, title, pages)
    }

    fn pdf_with_crop(
        width: u32,
        height: u32,
        crop: Option<[u32; 4]>,
        rotate: u32,
        title: Option<&str>,
        pages: &[Vec<(u32, u32, &str)>],
    ) -> Vec<u8> {
        let mut objects: Vec<String> = vec![];
        let kids: Vec<String> = (0..pages.len()).map(|i| format!("{} 0 R", 4 + i * 2)).collect();
        objects.push("<< /Type /Catalog /Pages 2 0 R >>".to_string());
        objects.push(format!("<< /Type /Pages /Count {} /Kids [{}] >>", pages.len(), kids.join(" ")));
        objects.push("<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_string());
        let crop_entry = crop.map_or(String::new(), |[x0, y0, x1, y1]| format!(" /CropBox [{x0} {y0} {x1} {y1}]"));
        for (i, lines) in pages.iter().enumerate() {
            let content: String = lines.iter().map(|(x, y, text)| format!("BT /F1 12 Tf {x} {y} Td ({text}) Tj ET\n")).collect();
            objects.push(format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {width} {height}]{crop_entry} /Rotate {rotate} /Resources << /Font << /F1 3 0 R >> >> /Contents {} 0 R >>",
                5 + i * 2
            ));
            objects.push(format!("<< /Length {} >>\nstream\n{content}endstream", content.len()));
        }
        let mut info = None;
        if let Some(title) = title {
            objects.push(format!("<< /Title ({title}) >>"));
            info = Some(objects.len());
        }
        let mut out = String::from("%PDF-1.4\n");
        let mut offsets = vec![];
        for (i, object) in objects.iter().enumerate() {
            offsets.push(out.len());
            out += &format!("{} 0 obj\n{object}\nendobj\n", i + 1);
        }
        let xref = out.len();
        out += &format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1);
        for offset in offsets {
            out += &format!("{offset:010} 00000 n \n");
        }
        let info = info.map_or(String::new(), |n| format!(" /Info {n} 0 R"));
        out += &format!("trailer\n<< /Size {} /Root 1 0 R{info} >>\nstartxref\n{xref}\n%%EOF\n", objects.len() + 1);
        out.into_bytes()
    }

    fn raw_pdf(objects: &[&str]) -> Vec<u8> {
        let mut out = Vec::from(&b"%PDF-1.4\n"[..]);
        let mut offsets = vec![];
        for (i, object) in objects.iter().enumerate() {
            offsets.push(out.len());
            out.extend_from_slice(format!("{} 0 obj\n{object}\nendobj\n", i + 1).as_bytes());
        }
        let xref = out.len();
        out.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).as_bytes());
        for offset in offsets {
            out.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
        }
        out.extend_from_slice(format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", objects.len() + 1).as_bytes());
        out
    }

    fn run(bytes: &[u8]) -> Result<PdfImport> {
        import_pdf(bytes, true, &AtomicBool::new(false), &mut |_, _| {})
    }

    fn dark_inside(picture: &image::DynamicImage, area: [f64; 4]) -> u32 {
        // The picture has twice the board's pixels.
        let [x, y, w, h] = area.map(|v| (v * 2.0).max(0.0) as u32);
        let mut dark = 0;
        for py in y..(y + h).min(picture.height()) {
            for px in x..(x + w).min(picture.width()) {
                if picture.get_pixel(px, py).0[0] < 128 {
                    dark += 1;
                }
            }
        }
        dark
    }

    #[test]
    fn text_sits_exactly_on_the_picture_at_every_rotation() {
        for rotate in [0, 90, 180, 270] {
            let lines = vec![(100, 700, "Hello there, this line is near the top of the page.")];
            let imported = run(&pdf(612, 792, rotate, None, &[lines])).unwrap();
            let page = &imported.pages[0];
            let block = page.graph.nodes.iter().find(|n| n.kind == alcyo_board::graph::Kind::Region).expect("a block of text");
            assert!(block.label.starts_with("Hello"), "{}", block.label);
            let picture = image::load_from_memory(&page.jpeg).unwrap();
            let at = block.at().unwrap();
            let rows = block.rows();
            // Rotated text has its rows in its own direction, and the block is the box around them.
            let inside = dark_inside(&picture, at);
            let total = dark_inside(&picture, [0.0, 0.0, 900.0, 2000.0]);
            assert!(total > 500, "the page drew something, {rotate}");
            assert!(f64::from(inside) > f64::from(total) * 0.85, "rotation {rotate}: {inside} of {total} dark pixels are inside {at:?}, rows {rows:?}");
        }
    }

    #[test]
    fn a_marked_word_lands_on_that_word() {
        let imported = run(&pdf(612, 792, 0, None, &[vec![(100, 700, "alpha beta gamma delta epsilon zeta eta theta")]])).unwrap();
        let block = &imported.pages[0].graph.nodes[0];
        let span = alcyo_board::spans::locate(&block.rows(), "gamma", "圈出", alcyo_board::spans::Unit::Word).unwrap();
        let picture = image::load_from_memory(&imported.pages[0].jpeg).unwrap();
        let b = &span.boxes[0];
        assert!(dark_inside(&picture, [b.x as f64, b.y as f64, b.w as f64, b.h as f64]) > 50);
        // The gap before the word is left of its box, within the estimate's accuracy.
        assert!(b.x > 100 && b.w > 20 && b.w < 90, "{b:?}");
    }

    #[test]
    fn a_word_broken_across_lines_is_whole_again() {
        let lines = vec![(72, 700, "This paragraph talks about the automa-"), (72, 686, "tion of many things that are done by hand.")];
        let imported = run(&pdf(612, 792, 0, None, &[lines])).unwrap();
        let block = &imported.pages[0].graph.nodes[0];
        assert!(block.extra["text"].as_str().unwrap().contains("automation of"), "{}", block.extra["text"]);
        assert!(alcyo_board::spans::locate(&block.rows(), "automation", "圈出", alcyo_board::spans::Unit::Word).is_some());
    }

    #[test]
    fn a_page_of_a_document_becomes_a_board_with_its_size() {
        let imported = run(&pdf(600, 800, 0, Some("Stored Title"), &[vec![(72, 700, "First page of the document")], vec![(72, 700, "Second page of the document")]])).unwrap();
        assert_eq!((imported.total, imported.pages.len(), imported.unread, imported.scanned), (2, 2, 0, 0));
        assert_eq!(imported.title.as_deref(), Some("Stored Title"));
        assert_eq!(imported.pages[1].graph.underlay(), Some((900.0, 1200.0)));
        assert!(!imported.paper);
        assert_eq!(&imported.pages[0].jpeg[..2], &[0xff, 0xd8]);
        assert_eq!(image::load_from_memory(&imported.pages[0].jpeg).unwrap().width(), 1800);
    }

    #[test]
    fn without_a_stored_title_the_largest_line_is_used() {
        let imported = run(&pdf(600, 800, 0, None, &[vec![(72, 700, "All one size here")]])).unwrap();
        assert_eq!(imported.title.as_deref(), Some("All one size here"));
    }

    #[test]
    fn a_blank_page_is_a_board_with_nothing_to_point_at() {
        let imported = run(&pdf(600, 800, 0, None, &[vec![]])).unwrap();
        assert_eq!((imported.pages.len(), imported.scanned, imported.scanned_pages.clone()), (1, 1, vec![0]));
        assert!(imported.pages[0].graph.nodes.is_empty());
    }

    #[test]
    fn too_many_pages_stop_at_the_limit_and_say_so() {
        let pages: Vec<Vec<(u32, u32, &str)>> = (0..MAX_PAGES + 3).map(|_| vec![(72, 700, "A page of text")]).collect();
        let imported = run(&pdf(100, 100, 0, None, &pages)).unwrap();
        assert_eq!((imported.total, imported.pages.len(), imported.unread), (MAX_PAGES + 3, MAX_PAGES, 3));
    }

    #[test]
    fn a_paper_gets_an_outline_on_its_first_board() {
        let lines = vec![(72, 700, "1. Introduction"), (72, 650, "2. Proposed Method"), (72, 600, "Figure 1. A picture of things.")];
        let imported = run(&pdf(612, 792, 0, None, &[lines])).unwrap();
        assert!(imported.paper);
        let graph = &imported.pages[0].graph;
        assert!(graph.nodes.iter().any(|n| n.label == "Paper outline"));
        assert!(graph.nodes.iter().any(|n| n.label == "Introduction（§1）"), "{}", graph.describe());
    }

    #[test]
    fn a_damaged_file_or_a_stop_says_so() {
        let Err(error) = run(b"%PDF-1.4 this is not really one") else { panic!("should fail") };
        assert_eq!(format!("{error}"), "Can't open the PDF: the file is damaged or is not really a PDF");
        let stop = AtomicBool::new(true);
        let result = import_pdf(&pdf(100, 100, 0, None, &[vec![]]), true, &stop, &mut |_, _| {});
        assert!(result.is_err());
    }

    #[test]
    fn non_default_cropbox_aligns_text_and_image_at_every_rotation() {
        for rotate in [0, 90, 180, 270] {
            let lines = vec![(100, 650, "Cropped region text stays aligned with the rendered picture.")];
            let imported = run(&pdf_with_crop(612, 792, Some([60, 80, 560, 740]), rotate, None, &[lines])).unwrap();
            let page = &imported.pages[0];
            let block = page.graph.nodes.iter().find(|n| n.kind == alcyo_board::graph::Kind::Region).expect("cropped text region");
            let picture = image::load_from_memory(&page.jpeg).unwrap();
            let at = block.at().unwrap();
            let inside = dark_inside(&picture, at);
            let total = dark_inside(&picture, [0.0, 0.0, 900.0, 2000.0]);
            assert!(total > 400, "crop rotation {rotate} drew dark pixels");
            assert!(f64::from(inside) > f64::from(total) * 0.85, "crop rotation {rotate}: {inside} of {total} dark pixels inside {at:?}");
            let (expected_w, expected_h) = if rotate == 90 || rotate == 270 {
                (900.0_f64, (500.0_f64 / 660.0 * 900.0).round())
            } else {
                (900.0_f64, (660.0_f64 / 500.0 * 900.0).round())
            };
            let (uw, uh) = page.graph.underlay().unwrap();
            assert!((uw - expected_w).abs() < 1.5 && (uh - expected_h).abs() < 1.5, "crop rotation {rotate}: underlay {uw}x{uh} vs {expected_w}x{expected_h}");
        }
    }

    #[test]
    fn cjk_embedded_and_fallback_fonts_render_and_extract() {
        // Embedded CJK composite font via zpdf-writer + alcyo-fonts.
        let mut builder = zpdf_writer::DocumentBuilder::new();
        let page = builder.add_page(612.0, 792.0);
        let font = builder.embed_composite_font(alcyo_fonts::CJK_REGULAR.bytes.to_vec()).unwrap();
        builder
            .add_text_embedded(page, "1. 引言：中文排版与日本語・한국어混合测试", 72.0, 700.0, font, 16.0, (0.0, 0.0, 0.0))
            .unwrap();
        builder
            .add_text_embedded(page, "这里圈出关键指标与实验结果。", 72.0, 660.0, font, 12.0, (0.0, 0.0, 0.0))
            .unwrap();
        let pdf_bytes = builder.build().unwrap();
        let imported = run(&pdf_bytes).unwrap();
        let p0 = &imported.pages[0];
        let picture = image::load_from_memory(&p0.jpeg).unwrap();
        assert!(dark_inside(&picture, [0.0, 0.0, 900.0, 1200.0]) > 400, "embedded CJK should render ink");
        let desc = p0.graph.describe();
        assert!(desc.contains("引言") && desc.contains("关键指标"), "extracted CJK text missing: {desc}");
        let target_node = p0.graph.nodes.iter().find(|n| n.label.contains("关键指标")).expect("CJK body node");
        let span = alcyo_board::spans::locate(&target_node.rows(), "关键指标", "圈出", alcyo_board::spans::Unit::Word).expect("locate CJK word");
        let b = &span.boxes[0];
        assert!(dark_inside(&picture, [b.x as f64, b.y as f64, b.w as f64, b.h as f64]) > 40, "CJK word box misaligned: {b:?}");

        // Non-embedded CJK font relying on FontProvider fallback.
        let stream = "BT /F1 16 Tf 72 700 Td <4E2D658756DE9000> Tj ET\n";
        let non_embedded = raw_pdf(&[
            "<< /Type /Catalog /Pages 2 0 R >>",
            "<< /Type /Pages /Count 1 /Kids [3 0 R] >>",
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 4 0 R >> >> /Contents 5 0 R >>",
            "<< /Type /Font /Subtype /Type0 /BaseFont /STSong-Light /Encoding /UniGB-UCS2-H /DescendantFonts [6 0 R] >>",
            &format!("<< /Length {} >>\nstream\n{stream}endstream", stream.len()),
            "<< /Type /Font /Subtype /CIDFontType0 /BaseFont /STSong-Light /CIDSystemInfo << /Registry (Adobe) /Ordering (GB1) /Supplement 4 >> /DW 1000 >>",
        ]);
        let fallback_imported = run(&non_embedded).unwrap();
        let fb_pic = image::load_from_memory(&fallback_imported.pages[0].jpeg).unwrap();
        assert!(dark_inside(&fb_pic, [0.0, 0.0, 900.0, 1200.0]) > 200, "non-embedded CJK should draw via alcyo-fonts fallback");
    }

    #[test]
    fn two_column_paper_with_tj_kerning_formulas_and_references() {
        // Simulate a two-column paper with TJ word spacing, equations, formulas (Ts rise), and a trailing references page.
        let mut page1 = String::new();
        page1.push_str("BT /F1 18 Tf 120 740 Td [(A) -260 (Study) -260 (of) -260 (Unified) -260 (PDF) -260 (Import)] TJ ET\n");
        // Left column
        page1.push_str("BT /F1 12 Tf 54 680 Td (1. Introduction) Tj ET\n");
        for line_idx in 0..14 {
            let y = 655 - line_idx * 16;
            page1.push_str(&format!("BT /F1 10 Tf 54 {y} Td [(Left) -250 (column) -250 (line) -250 ({line_idx}) -250 (explains) -250 (details.)] TJ ET\n"));
        }
        page1.push_str("BT /F1 11 Tf 70 410 Td (E = m c) Tj 5 Ts /F1 7 Tf (2) Tj 0 Ts /F1 11 Tf 130 0 Td ((1)) Tj ET\n");
        // Right column
        page1.push_str("BT /F1 12 Tf 324 680 Td (2. Method) Tj ET\n");
        for line_idx in 0..14 {
            let y = 655 - line_idx * 16;
            page1.push_str(&format!("BT /F1 10 Tf 324 {y} Td [(Right) -250 (column) -250 (line) -250 ({line_idx}) -250 (shows) -250 (results.)] TJ ET\n"));
        }
        page1.push_str("BT /F1 10 Tf 324 410 Td (Figure 1. Architecture overview.) Tj ET\n");

        let mut page2 = String::new();
        page2.push_str("BT /F1 12 Tf 54 720 Td (References) Tj ET\n");
        page2.push_str("BT /F1 10 Tf 54 695 Td ([1] A. Vaswani et al. Attention is all you need. 2017.) Tj ET\n");
        page2.push_str("BT /F1 10 Tf 54 675 Td ([2] J. Devlin et al. BERT pretraining. 2019.) Tj ET\n");

        let bytes = raw_pdf(&[
            "<< /Type /Catalog /Pages 2 0 R >>",
            "<< /Type /Pages /Count 2 /Kids [3 0 R 5 0 R] >>",
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 7 0 R >> >> /Contents 4 0 R >>",
            &format!("<< /Length {} >>\nstream\n{page1}endstream", page1.len()),
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 7 0 R >> >> /Contents 6 0 R >>",
            &format!("<< /Length {} >>\nstream\n{page2}endstream", page2.len()),
            "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>",
        ]);
        let imported = run(&bytes).unwrap();
        assert!(imported.paper, "expected paper detection");
        assert_eq!(imported.pages.len(), 1, "references-only page 2 should be skipped");
        assert_eq!(imported.refs_skipped, 1);
        assert_eq!(imported.references.len(), 2);
        assert!(imported.pages[0].graph.nodes.iter().any(|n| n.label.contains("Introduction")));
        assert!(imported.pages[0].graph.nodes.iter().any(|n| n.label.contains("Method")));
        assert!(imported.pages[0].graph.describe().contains("Left column line 0 explains details."));
    }

    #[test]
    fn transparent_image_and_scanned_page_are_handled() {
        // Transparent RGBA image + translucent Multiply vector path.
        let mut builder = zpdf_writer::DocumentBuilder::new();
        let page = builder.add_page(400.0, 400.0);
        let mut rgba = Vec::with_capacity(40 * 40 * 4);
        for y in 0..40 {
            for x in 0..40 {
                if (10..30).contains(&x) && (10..30).contains(&y) {
                    rgba.extend_from_slice(&[20, 40, 200, 180]);
                } else {
                    rgba.extend_from_slice(&[0, 0, 0, 0]);
                }
            }
        }
        builder
            .add_image(page, zpdf_writer::ImageData::Rgba8 { width: 40, height: 40, pixels: rgba }, 100.0, 150.0, 120.0, 120.0)
            .unwrap();
        builder
            .add_path_with_options(
                page,
                vec![zpdf_writer::PathSegment::Rect { x: 140.0, y: 180.0, width: 100.0, height: 60.0 }],
                zpdf_writer::PathStyle { fill: Some((1.0, 0.9, 0.1)), stroke: None, line_width: 1.0 },
                zpdf_writer::PathPaintOptions::new().with_fill_opacity(0.5).with_blend_mode(zpdf_writer::BlendMode::Multiply),
            )
            .unwrap();
        let bytes = builder.build().unwrap();
        let imported = run(&bytes).unwrap();
        assert_eq!((imported.scanned, imported.scanned_pages.clone()), (1, vec![0]));
        assert_eq!(imported.pages[0].graph.nodes.len(), 1, "scanned ink box should create one Figure region");
        let pic = image::load_from_memory(&imported.pages[0].jpeg).unwrap();
        assert!(dark_inside(&pic, [0.0, 0.0, 900.0, 900.0]) > 500);
    }

    #[test]
    fn encrypted_and_corrupted_stream_files_fail_clearly() {
        let plain = pdf(300, 300, 0, None, &[vec![(40, 200, "Secret")]]);
        let doc = zpdf::PdfDocument::open(plain).unwrap();
        let enc_buf = zpdf_writer::rewrite_pdf(
            &doc.file(),
            &zpdf_writer::RewriteOptions {
                encrypt: Some(zpdf_writer::encrypt::EncryptionConfig::aes256("open", "owner")),
                ..Default::default()
            },
        )
        .unwrap();
        let err_en = import_pdf(&enc_buf, true, &AtomicBool::new(false), &mut |_, _| {}).err().unwrap();
        assert!(format!("{err_en}").contains("password-protected"), "{err_en}");
        let err_zh = import_pdf(&enc_buf, false, &AtomicBool::new(false), &mut |_, _| {}).err().unwrap();
        assert!(format!("{err_zh}").contains("有密码"), "{err_zh}");

        // Corrupted FlateDecode stream must not silently import as an empty blank page.
        let bad_stream = raw_pdf(&[
            "<< /Type /Catalog /Pages 2 0 R >>",
            "<< /Type /Pages /Count 1 /Kids [3 0 R] >>",
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R >>",
            "<< /Filter /FlateDecode /Length 12 >>\nstream\nnotvalidzlib\nendstream",
        ]);
        assert!(run(&bad_stream).is_err(), "corrupted page content stream must fail explicitly");
    }

    #[test]
    fn progress_sequence_is_reported() {
        let bytes = pdf(300, 400, 0, None, &[vec![(40, 300, "One")], vec![(40, 300, "Two")]]);
        let mut seen = vec![];
        let imported = import_pdf(&bytes, true, &AtomicBool::new(false), &mut |done, total| seen.push((done, total))).unwrap();
        assert_eq!(imported.pages.len(), 2);
        assert_eq!(seen, vec![(0, 2), (1, 2), (2, 2)]);
    }

    #[test]
    fn blend_group_elision_preserves_pixels_and_keeps_non_associative_groups() {
        use zpdf::display_list::{BlendMode, Color, FillRule, Paint, Path, RenderCommand, SoftMask, SoftMaskKind};
        let rect = zpdf::Rect::new(0.0, 0.0, 120.0, 120.0);
        let box_path = |x: f64, y: f64, w: f64, h: f64| {
            let mut p = Path::new();
            p.rect(zpdf::Rect::new(x, y, x + w, y + h));
            p
        };

        // 1. Isolated Normal full-alpha + single-element translucent Normal groups MUST elide identically.
        let mut dl = zpdf::DisplayList::new(rect);
        dl.push(RenderCommand::PushBlendGroup {
            blend_mode: BlendMode::Normal,
            isolated: true,
            knockout: false,
            bounds: rect,
            alpha: 1.0,
            mask: None,
        });
        dl.push(RenderCommand::FillPath {
            path: box_path(10.0, 10.0, 60.0, 60.0),
            rule: FillRule::NonZero,
            paint: Paint::Solid(Color::rgb(0.2, 0.4, 0.9)),
            alpha: 0.7,
            overprint: None,
        });
        dl.push(RenderCommand::PushBlendGroup {
            blend_mode: BlendMode::Normal,
            isolated: true,
            knockout: false,
            bounds: rect,
            alpha: 0.5,
            mask: None,
        });
        dl.push(RenderCommand::FillPath {
            path: box_path(40.0, 40.0, 60.0, 60.0),
            rule: FillRule::NonZero,
            paint: Paint::Solid(Color::rgb(0.9, 0.2, 0.2)),
            alpha: 0.8,
            overprint: None,
        });
        dl.push(RenderCommand::PopBlendGroup);
        dl.push(RenderCommand::PopBlendGroup);

        let before = zpdf::cpu::CpuRenderer::new().render_display_list(&dl, 1.0).unwrap();
        let removed = elide_redundant_blend_groups(&mut dl);
        assert_eq!(removed, 2, "both isolated Normal groups should elide");
        assert!(!dl.commands.iter().any(|c| matches!(c, RenderCommand::PushBlendGroup { .. } | RenderCommand::PopBlendGroup)));
        let after = zpdf::cpu::CpuRenderer::new().render_display_list(&dl, 1.0).unwrap();
        let max_diff = before.data.iter().zip(&after.data).map(|(a, b)| a.abs_diff(*b)).max().unwrap_or(0);
        assert!(max_diff <= 1, "elided render differed by {max_diff}/255");

        // 2. Non-associative groups (Multiply, knockout, SoftMask, multi-element translucent) MUST be kept.
        let mut keep_dl = zpdf::DisplayList::new(rect);
        // Multiply
        keep_dl.push(RenderCommand::PushBlendGroup {
            blend_mode: BlendMode::Multiply,
            isolated: false,
            knockout: false,
            bounds: rect,
            alpha: 1.0,
            mask: None,
        });
        keep_dl.push(RenderCommand::FillPath { path: box_path(5.0, 5.0, 30.0, 30.0), rule: FillRule::NonZero, paint: Paint::Solid(Color::rgb(1.0, 1.0, 0.0)), alpha: 0.5, overprint: None });
        keep_dl.push(RenderCommand::PopBlendGroup);
        // Knockout
        keep_dl.push(RenderCommand::PushBlendGroup {
            blend_mode: BlendMode::Normal,
            isolated: true,
            knockout: true,
            bounds: rect,
            alpha: 1.0,
            mask: None,
        });
        keep_dl.push(RenderCommand::FillPath { path: box_path(5.0, 5.0, 30.0, 30.0), rule: FillRule::NonZero, paint: Paint::Solid(Color::rgb(0.0, 1.0, 0.0)), alpha: 1.0, overprint: None });
        keep_dl.push(RenderCommand::PopBlendGroup);
        // SoftMask
        keep_dl.push(RenderCommand::PushBlendGroup {
            blend_mode: BlendMode::Normal,
            isolated: true,
            knockout: false,
            bounds: rect,
            alpha: 1.0,
            mask: Some(SoftMask {
                kind: SoftMaskKind::Alpha,
                commands: Arc::new(zpdf::DisplayList::new(rect)),
                offset: (0.0, 0.0),
                backdrop_luma: 0.0,
                transfer: None,
            }),
        });
        keep_dl.push(RenderCommand::FillPath { path: box_path(5.0, 5.0, 30.0, 30.0), rule: FillRule::NonZero, paint: Paint::Solid(Color::rgb(0.0, 0.0, 1.0)), alpha: 1.0, overprint: None });
        keep_dl.push(RenderCommand::PopBlendGroup);
        // Multi-element translucent group
        keep_dl.push(RenderCommand::PushBlendGroup {
            blend_mode: BlendMode::Normal,
            isolated: true,
            knockout: false,
            bounds: rect,
            alpha: 0.5,
            mask: None,
        });
        keep_dl.push(RenderCommand::FillPath { path: box_path(10.0, 10.0, 40.0, 40.0), rule: FillRule::NonZero, paint: Paint::Solid(Color::rgb(1.0, 0.0, 0.0)), alpha: 1.0, overprint: None });
        keep_dl.push(RenderCommand::FillPath { path: box_path(20.0, 20.0, 40.0, 40.0), rule: FillRule::NonZero, paint: Paint::Solid(Color::rgb(0.0, 0.0, 1.0)), alpha: 1.0, overprint: None });
        keep_dl.push(RenderCommand::PopBlendGroup);

        assert_eq!(elide_redundant_blend_groups(&mut keep_dl), 0, "all four non-associative groups must be preserved");
    }
}
