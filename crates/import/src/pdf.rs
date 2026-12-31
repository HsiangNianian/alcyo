//! Importing a PDF: one board per page, rendered as a JPEG underlay with its text layer
//! pinned in board coordinates using pure-Rust `zpdf`.

use crate::paper::{analyze_page, BlockKind, PaperArea, PaperState, TextPiece};
use crate::regions::{page_graph, utf16_len, Area};
use anyhow::{anyhow, bail, Result};
use alcyo_board::graph::{parse_ops, Graph};
use alcyo_board::spans::rotate_point;
use image::codecs::jpeg::JpegEncoder;
use regex::Regex;
use std::ops::Range;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock};
use zpdf::RenderBackend;

/// A page's width on the board. The picture is rendered high-resolution so zoomed-in PDFs stay sharp.
const WIDTH: f64 = 900.0;
#[cfg(target_os = "ios")]
const PICTURE_WIDTH: i32 = 2800;
#[cfg(not(target_os = "ios"))]
const PICTURE_WIDTH: i32 = 3600;
const JPEG_QUALITY: u8 = 88;
#[cfg(target_os = "ios")]
const MAX_WORKERS: usize = 2;
#[cfg(not(target_os = "ios"))]
const MAX_WORKERS: usize = 4;
const SOFT_HYPHEN: char = '\u{00AD}';
/// The most boards made from one file, as each keeps a picture.
pub const MAX_PAGES: usize = 40;

fn import_parse_limits() -> zpdf::ParseLimits {
    let mut limits = zpdf::ParseLimits::default();
    #[cfg(target_os = "ios")]
    {
        limits.max_page_pixels = 24_000_000;
        limits.max_image_cache_bytes = 256 * 1024 * 1024;
        limits.max_softmask_cache_bytes = 128 * 1024 * 1024;
        limits.max_object_cache_bytes = 128 * 1024 * 1024;
        limits.max_objstm_cache_bytes = 64 * 1024 * 1024;
        limits.max_font_cache_bytes = 96 * 1024 * 1024;
    }
    #[cfg(not(target_os = "ios"))]
    {
        limits.max_page_pixels = 36_000_000;
    }
    limits
}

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

struct Cluster {
    text: String,
    angle: f64,
    size: f64,
    pen_start: f64,
    pen_end: f64,
    box_start: f64,
    box_end: f64,
    min_y: f64,
    max_y: f64,
    baseline: f64,
    order: usize,
    break_before: bool,
    is_space: bool,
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
    if (angle.abs() - std::f64::consts::PI).abs() < 1e-5 {
        angle = std::f64::consts::PI;
    }
    let rounded = (angle * 1e6).round() / 1e6;
    if rounded.abs() < 1e-6 {
        0.0
    } else {
        rounded
    }
}

fn normalize_soft_hyphens(s: &str) -> String {
    if !s.contains(SOFT_HYPHEN) {
        return s.to_string();
    }
    let trimmed = s.trim_end();
    let trailing_soft = trimmed.ends_with(SOFT_HYPHEN);
    let mut out = String::with_capacity(trimmed.len());
    for ch in trimmed.chars() {
        if ch != SOFT_HYPHEN {
            out.push(ch);
        }
    }
    if trailing_soft {
        out.push('-');
    }
    out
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

#[allow(clippy::too_many_arguments)]
fn push_clusters_with_controls(
    out: &mut Vec<Cluster>,
    text: &str,
    angle: f64,
    size: f64,
    pen_start: f64,
    pen_end: f64,
    box_start: f64,
    box_end: f64,
    min_y: f64,
    max_y: f64,
    baseline: f64,
    next_break: &mut bool,
) {
    let mut seg_start = None;
    for (idx, ch) in text.char_indices() {
        if ch.is_control() {
            if let Some(s) = seg_start.take() {
                let seg = &text[s..idx];
                let order = out.len();
                out.push(Cluster {
                    is_space: seg.trim().is_empty(),
                    text: seg.to_string(),
                    angle,
                    size,
                    pen_start,
                    pen_end,
                    box_start,
                    box_end,
                    min_y,
                    max_y,
                    baseline,
                    order,
                    break_before: std::mem::take(next_break),
                });
            }
            *next_break = true;
        } else if seg_start.is_none() {
            seg_start = Some(idx);
        }
    }
    if let Some(s) = seg_start {
        let seg = &text[s..];
        let order = out.len();
        out.push(Cluster {
            is_space: seg.trim().is_empty(),
            text: seg.to_string(),
            angle,
            size,
            pen_start,
            pen_end,
            box_start,
            box_end,
            min_y,
            max_y,
            baseline,
            order,
            break_before: std::mem::take(next_break),
        });
    }
}

fn is_ref_bracket_run(run: &[Cluster]) -> bool {
    let mut buf = String::new();
    for c in run {
        buf.push_str(&c.text);
    }
    let trimmed = buf.trim();
    if trimmed.len() < 3 || trimmed.len() > 5 || !trimmed.starts_with('[') || !trimmed.ends_with(']') {
        return false;
    }
    trimmed[1..trimmed.len() - 1].bytes().all(|b| b.is_ascii_digit())
}

fn median_f64(values: &mut [f64]) -> Option<f64> {
    if values.is_empty() {
        return None;
    }
    values.sort_by(f64::total_cmp);
    Some(values[values.len() / 2])
}

fn finish_cluster_run(run: &[Cluster], angle: f64, size: f64, pieces: &mut Vec<TextPiece>) {
    let start_idx = run.iter().position(|c| !c.is_space);
    let end_idx = run.iter().rposition(|c| !c.is_space);
    let (Some(lo), Some(hi)) = (start_idx, end_idx) else {
        return;
    };
    let slice = &run[lo..=hi];

    // Estimate average horizontal glyph width to handle Tz compression/expansion cleanly.
    let mut char_widths: Vec<f64> = slice
        .iter()
        .filter(|c| !c.is_space)
        .filter_map(|c| {
            let count = c.text.chars().count().max(1) as f64;
            let w = (c.pen_end - c.pen_start) / count;
            (w.is_finite() && w > size * 0.05).then_some(w)
        })
        .collect();
    let avg_char_width = median_f64(&mut char_widths)
        .unwrap_or(size * 0.5)
        .clamp(size * 0.12, size * 1.3);

    // Estimate steady character tracking (Tc) shared across adjacent non-space glyphs in this run.
    let mut inter_gaps: Vec<f64> = Vec::new();
    for pair in slice.windows(2) {
        let (a, b) = (&pair[0], &pair[1]);
        if !a.is_space
            && !b.is_space
            && !a.text.ends_with(char::is_whitespace)
            && !b.text.starts_with(char::is_whitespace)
        {
            inter_gaps.push((b.pen_start - a.pen_end).max(0.0));
        }
    }
    let tracking = if inter_gaps.len() >= 3 {
        inter_gaps.sort_by(f64::total_cmp);
        let base = inter_gaps[inter_gaps.len() * 3 / 10];
        if base > size * 0.05 && base <= avg_char_width * 0.75 {
            let tol = (base * 0.25).max(size * 0.04);
            let clustered = inter_gaps.iter().filter(|&&g| (g - base).abs() <= tol).count();
            if clustered * 10 >= inter_gaps.len() * 6 {
                base
            } else {
                0.0
            }
        } else {
            0.0
        }
    } else {
        0.0
    };

    let mut text = String::new();
    let mut box_start = f64::INFINITY;
    let mut box_end = f64::NEG_INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    let mut prev_pen_end = slice[0].pen_start;
    let mut prev_was_space = false;

    for (idx, c) in slice.iter().enumerate() {
        if c.is_space {
            if !text.ends_with(' ') {
                text.push(' ');
            }
            prev_pen_end = prev_pen_end.max(c.pen_end);
            prev_was_space = true;
            continue;
        }
        if idx > 0 && !prev_was_space {
            let prev_char = text.chars().next_back();
            let next_char = c.text.chars().next();
            if let (Some(prev), Some(next)) = (prev_char, next_char) {
                if !prev.is_whitespace() && !next.is_whitespace() {
                    let effective_gap = (c.pen_start - prev_pen_end) - tracking;
                    let threshold = if is_cjk_char(prev) && is_cjk_char(next) {
                        (avg_char_width.min(size) * 0.45).max(size * 0.18)
                    } else {
                        (avg_char_width * 0.32).clamp(size * 0.07, size * 0.145)
                    };
                    if effective_gap > threshold {
                        text.push(' ');
                    }
                }
            }
        }
        text.push_str(&c.text);
        prev_pen_end = prev_pen_end.max(c.pen_end);
        box_start = box_start.min(c.box_start);
        box_end = box_end.max(c.box_end);
        min_y = min_y.min(c.min_y);
        max_y = max_y.max(c.max_y);
        prev_was_space = false;
    }

    let text = normalize_soft_hyphens(&text);
    if text.trim().is_empty() || !box_start.is_finite() || !box_end.is_finite() || !min_y.is_finite() || !max_y.is_finite() {
        return;
    }
    let angle = (angle != 0.0).then_some(angle);
    pieces.push(TextPiece {
        text,
        x: box_start,
        y: min_y,
        w: (box_end - box_start).max(0.1),
        h: (max_y - min_y).max(0.1),
        angle,
    });
}

fn spans_to_pieces(spans: &[zpdf::TextSpan], page_rect: zpdf::Rect, scale: f64) -> Vec<TextPiece> {
    let to_board = |p: zpdf::Point| -> [f64; 2] { [(p.x - page_rect.x0) * scale, (page_rect.y1 - p.y) * scale] };
    let mut clusters: Vec<Cluster> = Vec::new();
    let mut next_break = false;

    for span in spans {
        if span.text.is_empty() || !span.size.is_finite() || span.size <= 0.0 {
            continue;
        }
        let span_size = f64::from(span.size) * scale;
        if !span_size.is_finite() || span_size <= 0.0 {
            continue;
        }
        if span.glyphs.is_empty() {
            if !span.x.is_finite() || !span.y.is_finite() || !span.advance.is_finite() || span.advance.abs() <= 1e-6 {
                continue;
            }
            let angle = if span.advance < 0.0 { direction_angle(-1.0, 0.0) } else { 0.0 };
            let origin = to_board(zpdf::Point::new(span.x, span.y));
            let end = to_board(zpdf::Point::new(span.x + span.advance, span.y));
            let local = rotate_point(origin, -angle);
            let far = rotate_point(end, -angle)[0];
            if !local[0].is_finite() || !local[1].is_finite() || !far.is_finite() || (far - local[0]) <= 1e-4 {
                continue;
            }
            push_clusters_with_controls(
                &mut clusters,
                &span.text,
                angle,
                span_size,
                local[0],
                far,
                local[0],
                far,
                local[1] - span_size,
                local[1],
                local[1],
                &mut next_break,
            );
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
            let origin_local = rotate_point(to_board(cluster[0].origin), -angle);
            if !origin_local[0].is_finite() || !origin_local[1].is_finite() {
                continue;
            }
            let mut adv_max_x = origin_local[0];
            let mut q_min_x = f64::INFINITY;
            let mut q_max_x = f64::NEG_INFINITY;
            let mut q_min_y = f64::INFINITY;
            let mut q_max_y = f64::NEG_INFINITY;
            for g in &cluster {
                let adv_end = zpdf::Point::new(g.origin.x + g.advance.x, g.origin.y + g.advance.y);
                let adv_local = rotate_point(to_board(adv_end), -angle);
                if adv_local[0].is_finite() {
                    adv_max_x = adv_max_x.max(adv_local[0]);
                }
                for corner in g.quad {
                    let c = rotate_point(to_board(corner), -angle);
                    if c[0].is_finite() && c[1].is_finite() {
                        q_min_x = q_min_x.min(c[0]);
                        q_max_x = q_max_x.max(c[0]);
                        q_min_y = q_min_y.min(c[1]);
                        q_max_y = q_max_y.max(c[1]);
                    }
                }
            }
            let (min_y, max_y, eff_size) = if q_min_y.is_finite() && q_max_y.is_finite() && (q_max_y - q_min_y) > 0.1 {
                (q_min_y, q_max_y, q_max_y - q_min_y)
            } else {
                (origin_local[1] - span_size, origin_local[1], span_size)
            };
            let box_start = if q_min_x.is_finite() { q_min_x.min(origin_local[0]) } else { origin_local[0] };
            let box_end = if q_max_x.is_finite() { q_max_x.max(adv_max_x) } else { adv_max_x };
            push_clusters_with_controls(
                &mut clusters,
                cluster_text,
                angle,
                eff_size,
                origin_local[0],
                adv_max_x,
                box_start,
                box_end,
                min_y,
                max_y,
                origin_local[1],
                &mut next_break,
            );
        }
    }

    // Group clusters by (angle, size, baseline, vertical side) so out-of-order glyphs and
    // overprinted faux-bold runs are normalized into reading order before piece assembly.
    struct LineGroup {
        angle: f64,
        size: f64,
        baseline: f64,
        min_y: f64,
        clusters: Vec<Cluster>,
    }

    let mut groups: Vec<LineGroup> = Vec::new();
    for c in clusters {
        let found = groups.iter_mut().rev().find(|g| {
            g.angle == c.angle
                && (g.size - c.size).abs() < g.size * 0.05
                && (g.baseline - c.baseline).abs() < c.size * 0.2
                && (g.min_y - c.min_y).abs() < c.size * 0.35
        });
        if let Some(g) = found {
            g.clusters.push(c);
        } else {
            groups.push(LineGroup {
                angle: c.angle,
                size: c.size,
                baseline: c.baseline,
                min_y: c.min_y,
                clusters: vec![c],
            });
        }
    }

    let mut pieces = Vec::new();
    for mut g in groups {
        g.clusters.sort_by(|a, b| a.pen_start.total_cmp(&b.pen_start).then(a.order.cmp(&b.order)));

        // Deduplicate overprinted faux-bold glyphs (same text, same baseline, strong horizontal overlap).
        let mut deduped: Vec<Cluster> = Vec::with_capacity(g.clusters.len());
        for c in g.clusters {
            if let Some(prev) = deduped.last_mut() {
                if !c.is_space
                    && prev.text == c.text
                    && (c.size - prev.size).abs() <= prev.size * 0.1
                    && (c.baseline - prev.baseline).abs() <= prev.size * 0.25
                {
                    let prev_w = (prev.pen_end - prev.pen_start).max(0.0);
                    let curr_w = (c.pen_end - c.pen_start).max(0.0);
                    let min_w = prev_w.min(curr_w);
                    let overlap = prev.pen_end.min(c.pen_end) - prev.pen_start.max(c.pen_start);
                    let is_overprint = (min_w > 0.0 && overlap >= min_w * 0.5)
                        || (min_w <= 1e-4 && (c.pen_start - prev.pen_start).abs() <= c.size * 0.15);
                    if is_overprint {
                        prev.box_start = prev.box_start.min(c.box_start);
                        prev.box_end = prev.box_end.max(c.box_end);
                        prev.min_y = prev.min_y.min(c.min_y);
                        prev.max_y = prev.max_y.max(c.max_y);
                        continue;
                    }
                }
            }
            deduped.push(c);
        }

        // Partition into contiguous runs; allow a slightly wider gap right after "[1]" reference numbers
        // so hanging-indent labels keep a space before the author name.
        let mut current: Vec<Cluster> = Vec::new();
        let mut run_pen_end = 0.0_f64;
        for c in deduped {
            let split = if current.is_empty() {
                false
            } else if c.break_before {
                true
            } else {
                let gap = c.pen_start - run_pen_end;
                let limit = if is_ref_bracket_run(&current) { g.size * 1.5 } else { g.size * 0.95 };
                gap >= limit
            };
            if split {
                finish_cluster_run(&current, g.angle, g.size, &mut pieces);
                current.clear();
            }
            run_pen_end = if current.is_empty() { c.pen_end } else { run_pen_end.max(c.pen_end) };
            current.push(c);
        }
        if !current.is_empty() {
            finish_cluster_run(&current, g.angle, g.size, &mut pieces);
        }
    }
    pieces
}

fn open_zpdf(bytes: Arc<[u8]>, english: bool) -> Result<zpdf::PdfDocument> {
    let doc = zpdf::PdfDocument::open_with_limits(bytes, import_parse_limits()).map_err(|e| match e {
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
        zpdf::Error::RecursionLimit(_) | zpdf::Error::StreamSizeLimit(_) | zpdf::Error::StringLengthLimit(_) => {
            anyhow!(if english {
                "Can't open the PDF: the file exceeds safety limits"
            } else {
                "PDF 打不开：文件超出了安全限制"
            })
        }
        zpdf::Error::StreamDecode(_) | zpdf::Error::UnsupportedFilter(_) => {
            anyhow!(if english {
                "Can't open the PDF: its compressed data is damaged or unsupported"
            } else {
                "PDF 打不开：文件的压缩数据已损坏或不受支持"
            })
        }
        _ => anyhow!(if english {
            "Can't open the PDF"
        } else {
            "PDF 打不开"
        }),
    })?;
    let tree = doc.page_tree_diagnostics();
    // /Count is advisory: tolerate a wrong count when the actual traversal is intact.
    // Skipped nodes or a fallback scan can lose/reorder pages and silently shift bookmarks.
    if tree.skipped_page_nodes > 0 || tree.used_fallback_scan || tree.truncated_at_limit {
        bail!(if english {
            "Can't import the PDF: its page tree is damaged or exceeds safety limits; repair the file and import it again"
        } else {
            "PDF 无法导入：页面树已损坏或超出安全限制，请修复文件后重新导入"
        });
    }
    Ok(doc.with_font_provider(Arc::clone(&FONT_PROVIDER)))
}

fn check_page_diagnostics(diag: &zpdf::ProcessingDiagnostics, page_number: usize, text_only: bool, english: bool) -> Result<()> {
    if diag.time_limit_reached {
        bail!(page_timeout_message(page_number, english));
    }
    if diag.resource_limit_reached {
        bail!(if english {
            format!("Page {page_number} exceeded PDF processing limits")
        } else {
            format!("第 {page_number} 页超出了 PDF 处理限制")
        });
    }
    if diag.decode_failures > 0 {
        bail!(if english {
            format!("Page {page_number} has damaged or unreadable content")
        } else {
            format!("第 {page_number} 页的内容已损坏或无法读取")
        });
    }
    if !text_only && diag.missing_glyph_outlines > 0 {
        bail!(if english {
            format!("Page {page_number} uses a font whose glyphs could not be rendered")
        } else {
            format!("第 {page_number} 页包含无法渲染字形的字体")
        });
    }
    Ok(())
}

fn page_timeout_message(page_number: usize, english: bool) -> String {
    if english {
        format!("Page {page_number} took too long to render")
    } else {
        format!("第 {page_number} 页渲染超时")
    }
}

fn page_unusable_message(page_number: usize, english: bool) -> String {
    if english {
        format!("Page {page_number} could not produce a valid image. Crop the page or adjust its dimensions, then import the PDF again.")
    } else {
        format!("第 {page_number} 页无法生成有效的图片。请裁剪页面或调整页面尺寸后重新导入。")
    }
}

fn fit_render_scale(rect: zpdf::Rect, renderer: &zpdf::cpu::CpuRenderer<'_>) -> Option<(f32, Option<f32>)> {
    let (shown_w, shown_h) = (rect.width(), rect.height());
    if !shown_w.is_finite() || !shown_h.is_finite() || shown_w <= 0.0 || shown_h <= 0.0 {
        return None;
    }
    let max_side = f64::from(u16::MAX);
    let mut render_scale = (f64::from(PICTURE_WIDTH) / shown_w).min(max_side / shown_h).min(max_side / shown_w) as f32;
    if !render_scale.is_finite() || render_scale <= 0.0 {
        return None;
    }
    // CpuRenderer::begin_page rounds dimensions up with ceil(); nudge down by ULPs so width never exceeds
    // PICTURE_WIDTH and neither side exceeds JPEG's u16::MAX limit.
    while ((shown_w * f64::from(render_scale)).ceil() as u64 > PICTURE_WIDTH as u64
        || (shown_h * f64::from(render_scale)).ceil() as u64 > u64::from(u16::MAX))
        && render_scale.to_bits() > 1
    {
        render_scale = f32::from_bits(render_scale.to_bits() - 1);
    }
    let projected = zpdf::Rect::new(0.0, 0.0, shown_w, shown_h);
    let raster_scale = renderer.raster_scale(projected, render_scale);
    Some((render_scale, raster_scale))
}

fn page_projected_rect(page: &zpdf::PdfPage) -> Option<zpdf::Rect> {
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
    Some(zpdf::Rect::new(0.0, 0.0, shown_w, shown_h))
}

fn interpret_page_for_import(
    doc: &zpdf::PdfDocument,
    page: &zpdf::PdfPage,
    index: usize,
    colors: &mut zpdf::IccCache,
    raster_scale: Option<f32>,
    text_only: bool,
    english: bool,
) -> Result<(zpdf::DisplayList, zpdf::FontCache, zpdf::ImageCache, Vec<zpdf::TextSpan>)> {
    let number = index + 1;
    let (content, diagnostics) = doc.page_content_with_diagnostics(page).map_err(|_| {
        anyhow!(if english {
            format!("Page {number} has damaged or unreadable content")
        } else {
            format!("第 {number} 页的内容已损坏或无法读取")
        })
    })?;
    let mut fonts = doc.load_page_fonts(page);
    let mut images = zpdf::ImageCache::new();
    // Keep annotation appearance text out of body-text extraction so stamps/notes do not mask scanned pages.
    let annotations = if text_only { Vec::new() } else { doc.page_annotations(page) };
    let layers = doc.oc_config();
    let output_intent = zpdf::output_intent_cmyk_profile(doc.file(), doc.page_output_intents(page), &doc.output_intents(), colors);
    let mut spans = Vec::new();
    let limits = import_parse_limits();
    let mut interpreter = zpdf::ContentInterpreter::new(page.effective_box())
        .with_limits(&limits)
        .with_page_rotation(page.rotate)
        .with_page_user_unit(page.user_unit)
        .with_document(doc.file(), &page.resources)
        .with_fonts(&mut fonts)
        .with_shared_fonts(doc)
        .with_images(&mut images)
        .with_colors(colors)
        .with_annotations(&annotations);
    if text_only {
        interpreter = interpreter
            .with_text_sink(&mut spans)
            .with_text_geometry(true)
            .with_skip_images(true)
            .with_skip_type3_painting(true);
    } else if let Some(scale) = raster_scale {
        interpreter = interpreter
            .with_image_downscale(scale)
            .with_clip_elision_scale(scale)
            .with_shading_scale(scale)
            .with_mask_upsample_scale(scale);
    }
    if let Some(layers) = &layers {
        interpreter = interpreter.with_optional_content(layers);
    }
    if let Some(profile) = output_intent {
        interpreter = interpreter.with_output_intent_cmyk(profile);
    }
    let (display_list, mut stats) = interpreter.interpret_with_stats(&content);
    stats.diagnostics.merge(diagnostics);
    stats.diagnostics.set_page(index);
    check_page_diagnostics(&stats.diagnostics, number, text_only, english)?;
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
        let (display_list, _, _, spans) = interpret_page_for_import(&document, &page, i, &mut colors, None, true, true)?;
        let rect = display_list.page_rect;
        if !rect.width().is_finite() || !rect.height().is_finite() || rect.width() <= 0.0 || rect.height() <= 0.0 {
            bail!("Page {} has invalid dimensions", i + 1);
        }
        let scale = WIDTH / rect.width();
        let pieces = spans_to_pieces(&spans, rect, scale);
        out.push(PageText { w: WIDTH, h: rect.height() * scale, pieces });
    }
    Ok(out)
}

/// Extract the PDF's native bookmark tree into `(title, 1-based page number, nesting level)` tuples.
/// Guarded by depth and total-count caps so malformed or cyclic PDFs cannot loop.
fn extract_bookmarks(document: &zpdf::PdfDocument) -> Vec<(String, u32, u8)> {
    const MAX_BOOKMARKS: usize = 200;
    const MAX_DEPTH: u8 = 5;
    fn walk(items: &[zpdf::OutlineItem], depth: u8, out: &mut Vec<(String, u32, u8)>) {
        if depth > MAX_DEPTH {
            return;
        }
        for item in items.iter().take(MAX_BOOKMARKS) {
            if out.len() >= MAX_BOOKMARKS {
                break;
            }
            let title = item.title.trim();
            if let (false, Some(page_idx)) = (title.is_empty(), item.dest.as_ref().and_then(|d| d.page)) {
                if let Ok(page_idx) = u32::try_from(page_idx) {
                    out.push((utf16_prefix(title, 80), page_idx + 1, depth));
                }
            }
            if out.len() < MAX_BOOKMARKS {
                walk(&item.children, depth + 1, out);
            }
        }
    }
    let mut out = Vec::new();
    walk(&document.outline(), 0, &mut out);
    out
}

struct KeptPagePlan {
    index: usize,
    height: f64,
    areas: Vec<PaperArea>,
    is_scanned: bool,
}

struct RenderedImageWork {
    jpeg: Vec<u8>,
    pw: usize,
    ph: usize,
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

fn render_zpdf_page(
    document: &zpdf::PdfDocument,
    i: usize,
    need_ink: bool,
    english: bool,
    cancel: &AtomicBool,
    colors: &mut zpdf::IccCache,
    probe_renderer: &zpdf::cpu::CpuRenderer<'_>,
) -> Result<RenderedImageWork> {
    if cancel.load(Ordering::Relaxed) {
        bail!("cancelled");
    }
    let number = i + 1;
    let page = document.page(i).map_err(|_| anyhow!(page_unusable_message(number, english)))?;
    let projected = page_projected_rect(&page).ok_or_else(|| anyhow!(page_unusable_message(number, english)))?;
    let (_, raster_scale) = fit_render_scale(projected, probe_renderer).ok_or_else(|| anyhow!(page_unusable_message(number, english)))?;
    if cancel.load(Ordering::Relaxed) {
        bail!("cancelled");
    }
    let (display_list, fonts, images, _) = interpret_page_for_import(document, &page, i, colors, raster_scale, false, english)?;
    let (render_scale, _) =
        fit_render_scale(display_list.page_rect, probe_renderer).ok_or_else(|| anyhow!(page_unusable_message(number, english)))?;
    if cancel.load(Ordering::Relaxed) {
        bail!("cancelled");
    }
    let limits = import_parse_limits();
    let mut renderer = zpdf::cpu::CpuRenderer::new()
        .with_limits(&limits)
        .with_fonts(&fonts)
        .with_images(&images);
    let mut rendered = renderer
        .render_display_list(&display_list, render_scale)
        .map_err(|_| anyhow!(page_unusable_message(number, english)))?;
    if renderer.is_over_budget() {
        bail!(page_timeout_message(number, english));
    }
    let (pw, ph) = (rendered.width as usize, rendered.height as usize);
    if pw == 0 || ph == 0 || pw > usize::from(u16::MAX) || ph > usize::from(u16::MAX) || rendered.data.len() < pw * ph * 4 {
        bail!(page_unusable_message(number, english));
    }
    if cancel.load(Ordering::Relaxed) {
        bail!("cancelled");
    }
    let ink = if need_ink { ink_box(&rendered.data, pw, ph) } else { None };
    compact_rgba_to_rgb_in_place(&mut rendered.data, pw * ph);
    let mut jpeg = Vec::with_capacity((pw * ph / 32).min(512 * 1024));
    JpegEncoder::new_with_quality(&mut jpeg, JPEG_QUALITY)
        .encode(&rendered.data, pw as u32, ph as u32, image::ExtendedColorType::Rgb8)
        .map_err(|_| {
            anyhow!(if english {
                format!("Page {number} could not be encoded as JPEG")
            } else {
                format!("第 {number} 页无法编码为 JPEG 图片")
            })
        })?;
    jpeg.shrink_to_fit();
    Ok(RenderedImageWork { jpeg, pw, ph, ink })
}

fn assemble_kept_page(plan: KeptPagePlan, rendered: RenderedImageWork, english: bool) -> NewPage {
    let number = plan.index + 1;
    let mut areas = plan.areas;
    if plan.is_scanned {
        if let Some(b) = rendered.ink {
            let sx = WIDTH / rendered.pw as f64;
            let sy = plan.height / rendered.ph as f64;
            let name = if english { format!("Figure on page {number}") } else { format!("第 {number} 页的图") };
            areas.push(PaperArea {
                kind: BlockKind::Figure,
                area: Area { name: Some(name), x: b[0] * sx, y: b[1] * sy, w: b[2] * sx, h: b[3] * sy, ..Area::default() },
            });
        }
    }
    let plain: Vec<Area> = areas
        .into_iter()
        .map(|mut a| {
            if matches!(a.kind, BlockKind::Figure | BlockKind::Table | BlockKind::Equation | BlockKind::Heading) {
                a.area.role = Some(a.kind.name().to_string());
            }
            a.area
        })
        .collect();
    NewPage { graph: page_graph(WIDTH, plan.height, Some(number as u32), &plain), jpeg: rendered.jpeg }
}

/// Panic-safe bounded parallel runner with sliding-window backpressure and deterministic
/// earliest-slot error reporting.
fn run_parallel_slots<W, T, Init, Work>(
    slot_count: usize,
    workers: usize,
    cancel: &AtomicBool,
    mut on_ready: impl FnMut(usize, T) -> Result<()>,
    init_worker: Init,
    work_fn: Work,
) -> Result<()>
where
    T: Send,
    Init: Fn() -> Result<W> + Sync,
    Work: Fn(&mut W, usize) -> Result<T> + Sync,
{
    struct PanicGuard<'a, T> {
        slot: Option<usize>,
        completed: bool,
        abort: &'a AtomicBool,
        res_tx: &'a std::sync::mpsc::Sender<(Option<usize>, Result<T>)>,
    }
    impl<T> Drop for PanicGuard<'_, T> {
        fn drop(&mut self) {
            if !self.completed {
                self.abort.store(true, Ordering::Relaxed);
                let msg = match self.slot {
                    Some(slot) => format!("PDF worker panicked on page {}", slot + 1),
                    None => "PDF worker panicked during startup".to_string(),
                };
                let _ = self.res_tx.send((self.slot, Err(anyhow!(msg))));
            }
        }
    }

    let mut next_submit = 0usize;
    let mut next_commit = 0usize;
    let mut in_flight = 0usize;
    let mut buffered: std::collections::BTreeMap<usize, T> = std::collections::BTreeMap::new();
    let mut earliest_err: Option<(usize, anyhow::Error)> = None;
    let mut cancelled = false;
    let abort = AtomicBool::new(false);
    let max_window = (workers * 2).max(2);

    std::thread::scope(|scope| {
        let (job_tx, job_rx) = std::sync::mpsc::channel::<usize>();
        let job_rx = Arc::new(std::sync::Mutex::new(job_rx));
        let (res_tx, res_rx) = std::sync::mpsc::channel::<(Option<usize>, Result<T>)>();

        for _ in 0..workers {
            let job_rx = Arc::clone(&job_rx);
            let res_tx = res_tx.clone();
            let abort = &abort;
            let init_worker = &init_worker;
            let work_fn = &work_fn;
            scope.spawn(move || {
                let mut init_guard = PanicGuard { slot: None, completed: false, abort, res_tx: &res_tx };
                let mut state = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(init_worker)) {
                    Ok(Ok(s)) => {
                        init_guard.completed = true;
                        s
                    }
                    Ok(Err(e)) => {
                        abort.store(true, Ordering::Relaxed);
                        let _ = res_tx.send((None, Err(e)));
                        init_guard.completed = true;
                        return;
                    }
                    Err(_) => {
                        return;
                    }
                };
                loop {
                    if abort.load(Ordering::Relaxed) || cancel.load(Ordering::Relaxed) {
                        break;
                    }
                    let slot = {
                        let Ok(guard) = job_rx.lock() else { break };
                        guard.recv().ok()
                    };
                    let Some(slot) = slot else { break };
                    let mut guard = PanicGuard { slot: Some(slot), completed: false, abort, res_tx: &res_tx };
                    let res = if cancel.load(Ordering::Relaxed) {
                        Err(anyhow!("cancelled"))
                    } else if abort.load(Ordering::Relaxed) {
                        Err(anyhow!("aborted"))
                    } else {
                        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work_fn(&mut state, slot))) {
                            Ok(r) => r,
                            Err(_) => Err(anyhow!("PDF worker panicked on page {}", slot + 1)),
                        }
                    };
                    let send_ok = res_tx.send((Some(slot), res)).is_ok();
                    guard.completed = true;
                    if !send_ok {
                        break;
                    }
                }
            });
        }
        drop(res_tx);

        while next_commit < slot_count {
            if cancel.load(Ordering::Relaxed) {
                cancelled = true;
                abort.store(true, Ordering::Relaxed);
                break;
            }
            if let Some((err_slot, _)) = earliest_err {
                if next_commit >= err_slot {
                    abort.store(true, Ordering::Relaxed);
                    break;
                }
            }
            let submit_limit = earliest_err.as_ref().map_or(slot_count, |(err_slot, _)| *err_slot);
            while in_flight < workers && (in_flight + buffered.len()) < max_window && next_submit < submit_limit {
                if job_tx.send(next_submit).is_err() {
                    break;
                }
                next_submit += 1;
                in_flight += 1;
            }
            if in_flight == 0 {
                while let Ok((slot, res)) = res_rx.try_recv() {
                    if let Err(e) = res {
                        let key = slot.unwrap_or(0);
                        if earliest_err.as_ref().is_none_or(|(prev, _)| key < *prev) {
                            earliest_err = Some((key, e));
                        }
                    }
                }
                break;
            }
            match res_rx.recv() {
                Ok((Some(slot), Ok(item))) => {
                    in_flight -= 1;
                    buffered.insert(slot, item);
                    while next_commit < slot_count {
                        if let Some((err_slot, _)) = earliest_err {
                            if next_commit >= err_slot {
                                break;
                            }
                        }
                        let Some(item) = buffered.remove(&next_commit) else {
                            break;
                        };
                        if cancel.load(Ordering::Relaxed) {
                            cancelled = true;
                            abort.store(true, Ordering::Relaxed);
                            break;
                        }
                        if let Err(e) = on_ready(next_commit, item) {
                            earliest_err = Some((next_commit, e));
                            abort.store(true, Ordering::Relaxed);
                            break;
                        }
                        next_commit += 1;
                    }
                    if cancelled {
                        break;
                    }
                }
                Ok((slot, Err(e))) => {
                    if slot.is_some() {
                        in_flight = in_flight.saturating_sub(1);
                    }
                    if cancel.load(Ordering::Relaxed) {
                        cancelled = true;
                        abort.store(true, Ordering::Relaxed);
                        break;
                    }
                    let key = slot.unwrap_or(0);
                    if earliest_err.as_ref().is_none_or(|(prev, _)| key < *prev) {
                        earliest_err = Some((key, e));
                    }
                    if let Some((err_slot, _)) = earliest_err {
                        if next_commit >= err_slot {
                            abort.store(true, Ordering::Relaxed);
                            break;
                        }
                    }
                }
                Ok((None, Ok(_))) => {}
                Err(_) => break,
            }
        }
        abort.store(true, Ordering::Relaxed);
        drop(job_tx);
    });

    if cancelled || cancel.load(Ordering::Relaxed) {
        bail!("cancelled");
    }
    if let Some((_, err)) = earliest_err {
        return Err(err);
    }
    Ok(())
}

fn default_worker_count() -> usize {
    std::thread::available_parallelism().map_or(1, usize::from).clamp(1, MAX_WORKERS)
}

fn effective_worker_count(kept_plans: &[KeptPagePlan], max_workers: usize) -> usize {
    let base = max_workers.clamp(1, MAX_WORKERS).min(kept_plans.len().max(1));
    let max_aspect = kept_plans.iter().map(|p| p.height / WIDTH).fold(0.0_f64, f64::max);
    #[cfg(target_os = "ios")]
    {
        if max_aspect > 2.5 {
            1
        } else {
            base
        }
    }
    #[cfg(not(target_os = "ios"))]
    {
        if max_aspect > 5.0 {
            1
        } else if max_aspect > 3.0 {
            base.min(2)
        } else {
            base
        }
    }
}

pub fn import_pdf(bytes: &[u8], english: bool, cancel: &AtomicBool, progress: &mut dyn FnMut(usize, usize)) -> Result<PdfImport> {
    import_pdf_with_workers(bytes, english, cancel, progress, default_worker_count())
}

fn import_pdf_with_workers(
    bytes: &[u8],
    english: bool,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(usize, usize),
    max_workers: usize,
) -> Result<PdfImport> {
    if cancel.load(Ordering::Relaxed) {
        bail!("cancelled");
    }
    let shared_bytes = Arc::<[u8]>::from(bytes);
    let document = open_zpdf(Arc::clone(&shared_bytes), english)?;
    let total = document.page_count();
    if total == 0 {
        bail!(if english {
            "This PDF has no pages"
        } else {
            "这个 PDF 没有页面"
        });
    }
    let mut title = document
        .info()
        .and_then(|info| info.title)
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty());
    let bookmarks = extract_bookmarks(&document);

    // Stage 1: fast sequential text-only analysis (no annotations, no image decode/render).
    // Skips references-only pages before any visual work and keeps annotation text out of OCR detection.
    let mut kept_plans: Vec<KeptPagePlan> = Vec::new();
    let (mut scanned, mut refs_skipped, mut captions, mut read) = (0, 0, 0, 0);
    let mut scanned_pages = vec![];
    let mut state = PaperState::default();
    let mut headings: Vec<String> = vec![];
    let mut reference_text: Vec<String> = vec![];
    {
        let mut colors = zpdf::IccCache::new();
        for i in 0..total {
            if kept_plans.len() >= MAX_PAGES {
                break;
            }
            if cancel.load(Ordering::Relaxed) {
                bail!("cancelled");
            }
            let number = i + 1;
            let page = document.page(i).map_err(|_| anyhow!(page_unusable_message(number, english)))?;
            let (display_list, _, _, spans) = interpret_page_for_import(&document, &page, i, &mut colors, None, true, english)?;
            let rect = display_list.page_rect;
            if !rect.width().is_finite() || !rect.height().is_finite() || rect.width() <= 0.0 || rect.height() <= 0.0 {
                bail!(page_unusable_message(number, english));
            }
            let scale = WIDTH / rect.width();
            let height = rect.height() * scale;
            let pieces = spans_to_pieces(&spans, rect, scale);
            read = i + 1;
            if i == 0 && title.is_none() {
                title = title_from_page(&pieces);
            }
            let was_in_refs = state.in_refs;
            let analysis = analyze_page(&pieces, WIDTH, height, &mut state);
            let areas: Vec<PaperArea> = analysis.areas;
            headings.extend(analysis.headings.into_iter().filter(|h| !NOT_SECTIONS.is_match(h)));
            captions += areas.iter().filter(|a| matches!(a.kind, BlockKind::Figure | BlockKind::Table)).count();
            reference_text.extend(areas.iter().filter(|a| a.kind == BlockKind::Reference).map(|a| a.area.text.clone()));
            let refs_only = !areas.is_empty()
                && areas
                    .iter()
                    .all(|a| a.kind == BlockKind::Reference || (a.kind == BlockKind::Heading && ONLY_REFERENCES.is_match(&a.area.text)));
            if refs_only && (was_in_refs || state.in_refs) && !kept_plans.is_empty() {
                refs_skipped += 1;
                continue;
            }
            let is_scanned = areas.is_empty();
            if is_scanned {
                scanned += 1;
                scanned_pages.push(kept_plans.len());
            }
            kept_plans.push(KeptPagePlan { index: i, height, areas, is_scanned });
        }
    }

    // Stage 2: bounded parallel visual render over kept pages only.
    let workers = effective_worker_count(&kept_plans, max_workers);
    let mut pages: Vec<NewPage> = Vec::with_capacity(kept_plans.len());
    if kept_plans.len() <= 1 || workers == 1 {
        let mut colors = zpdf::IccCache::new();
        let limits = import_parse_limits();
        let probe_renderer = zpdf::cpu::CpuRenderer::new().with_limits(&limits);
        for plan in kept_plans {
            if cancel.load(Ordering::Relaxed) {
                bail!("cancelled");
            }
            progress(plan.index, total);
            if cancel.load(Ordering::Relaxed) {
                bail!("cancelled");
            }
            let rendered = render_zpdf_page(&document, plan.index, plan.is_scanned, english, cancel, &mut colors, &probe_renderer)?;
            pages.push(assemble_kept_page(plan, rendered, english));
        }
    } else {
        drop(document);
        let plan_meta: Vec<(usize, bool)> = kept_plans.iter().map(|p| (p.index, p.is_scanned)).collect();
        let mut plan_slots: Vec<Option<KeptPagePlan>> = kept_plans.into_iter().map(Some).collect();
        let bytes_for_workers = Arc::clone(&shared_bytes);
        let plan_meta_ref = &plan_meta;
        let pages_out = &mut pages;
        run_parallel_slots(
            plan_slots.len(),
            workers,
            cancel,
            |slot, rendered| {
                let plan = plan_slots[slot].take().expect("slot committed once");
                progress(plan.index, total);
                if cancel.load(Ordering::Relaxed) {
                    bail!("cancelled");
                }
                pages_out.push(assemble_kept_page(plan, rendered, english));
                Ok(())
            },
            || {
                let doc = open_zpdf(Arc::clone(&bytes_for_workers), english)?;
                let colors = zpdf::IccCache::new();
                Ok((doc, colors))
            },
            |(worker_doc, colors), slot| {
                let (page_idx, need_ink) = plan_meta_ref[slot];
                let limits = import_parse_limits();
                let probe = zpdf::cpu::CpuRenderer::new().with_limits(&limits);
                render_zpdf_page(worker_doc, page_idx, need_ink, english, cancel, colors, &probe)
            },
        )?;
    }

    if cancel.load(Ordering::Relaxed) {
        bail!("cancelled");
    }
    progress(total, total);
    finish_pdf_import(pages, total, read, scanned, scanned_pages, headings, captions, refs_skipped, &reference_text, bookmarks, title, english)
}

#[allow(clippy::too_many_arguments)]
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
    bookmarks: Vec<(String, u32, u8)>,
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
    if let Some(first) = pages.first_mut().filter(|_| !bookmarks.is_empty()) {
        first.graph.extra.insert("bookmarks".into(), serde_json::json!(bookmarks));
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

static ENTRY: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?:^|\s)(?:\[(\d{1,3})\]\s*|(\d{1,3})\.\s+)").expect("valid"));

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
        // Picture pixels scale from board coordinates (WIDTH) to PICTURE_WIDTH.
        let scale = picture.width() as f64 / WIDTH;
        let [x, y, w, h] = area.map(|v| (v * scale).max(0.0) as u32);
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
        assert_eq!(image::load_from_memory(&imported.pages[0].jpeg).unwrap().width(), PICTURE_WIDTH as u32);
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
        assert!(
            graph.nodes.iter().any(|n| n.extra.get("role").and_then(|v| v.as_str()) == Some("heading")),
            "heading region should carry structural role"
        );
        assert!(
            graph.nodes.iter().any(|n| n.extra.get("role").and_then(|v| v.as_str()) == Some("figure")),
            "figure region should carry structural role"
        );
    }

    #[test]
    fn native_pdf_bookmarks_are_extracted_with_nesting() {
        let stream1 = "BT /F1 12 Tf 72 700 Td (Page one content) Tj ET\n";
        let stream2 = "BT /F1 12 Tf 72 700 Td (Page two content) Tj ET\n";
        let bytes = raw_pdf(&[
            "<< /Type /Catalog /Pages 2 0 R /Outlines 8 0 R >>",
            "<< /Type /Pages /Count 2 /Kids [3 0 R 5 0 R] >>",
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 7 0 R >> >> /Contents 4 0 R >>",
            &format!("<< /Length {} >>\nstream\n{stream1}endstream", stream1.len()),
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 7 0 R >> >> /Contents 6 0 R >>",
            &format!("<< /Length {} >>\nstream\n{stream2}endstream", stream2.len()),
            "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>",
            "<< /Type /Outlines /First 9 0 R /Last 11 0 R /Count 3 >>",
            "<< /Title (1. Introduction) /Parent 8 0 R /Next 11 0 R /First 10 0 R /Last 10 0 R /Count 1 /Dest [3 0 R /Fit] >>",
            "<< /Title (1.1 Background) /Parent 9 0 R /Dest [3 0 R /Fit] >>",
            "<< /Title (2. Experiments) /Parent 8 0 R /Prev 9 0 R /Dest [5 0 R /Fit] >>",
        ]);
        let imported = run(&bytes).unwrap();
        let bookmarks = imported.pages[0]
            .graph
            .extra
            .get("bookmarks")
            .expect("bookmarks should be stored on the first page");
        assert_eq!(
            bookmarks,
            &serde_json::json!([
                ["1. Introduction", 1, 0],
                ["1.1 Background", 1, 1],
                ["2. Experiments", 2, 0]
            ])
        );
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
    fn worker_panic_and_earliest_error_are_handled_deterministically() {
        let cancel = AtomicBool::new(false);
        let panic_res = run_parallel_slots(
            6,
            4,
            &cancel,
            |_, _: usize| Ok(()),
            || Ok(()),
            |_, slot| {
                if slot == 2 {
                    panic!("simulated worker crash");
                }
                Ok(slot)
            },
        );
        let err = panic_res.expect_err("panicking worker must return an error instead of deadlocking");
        assert!(format!("{err}").contains("panicked"), "{err}");

        let order_res = run_parallel_slots(
            4,
            4,
            &cancel,
            |_, _: usize| Ok(()),
            || Ok(()),
            |_, slot| match slot {
                1 => {
                    std::thread::sleep(std::time::Duration::from_millis(30));
                    Err(anyhow!("page 2 failed"))
                }
                3 => Err(anyhow!("page 4 failed")),
                _ => Ok(slot),
            },
        );
        let err = order_res.expect_err("failing slots must return an error");
        assert_eq!(format!("{err}"), "page 2 failed");

        let bytes = pdf(
            300,
            400,
            0,
            None,
            &[vec![(40, 300, "One")], vec![(40, 300, "Two")], vec![(40, 300, "Three")]],
        );
        let single = import_pdf_with_workers(&bytes, true, &cancel, &mut |_, _| {}, 1).unwrap();
        let multi = import_pdf_with_workers(&bytes, true, &cancel, &mut |_, _| {}, 4).unwrap();
        assert_eq!(single.pages.len(), multi.pages.len());
        for (a, b) in single.pages.iter().zip(multi.pages.iter()) {
            assert_eq!(a.graph.describe(), b.graph.describe());
            assert_eq!(a.graph.underlay(), b.graph.underlay());
        }
    }

    #[test]
    fn missing_page_tree_node_fails_instead_of_silently_renumbering_pages() {
        let leaf = "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 100 100] /Resources << >> >>";
        let damaged = raw_pdf(&[
            "<< /Type /Catalog /Pages 2 0 R >>",
            "<< /Type /Pages /Count 3 /Kids [3 0 R 99 0 R 4 0 R] >>",
            leaf,
            leaf,
        ]);
        // The library can recover two pages, but the import must not silently change numbering.
        let parsed = zpdf::PdfDocument::open(damaged.clone()).unwrap();
        assert_eq!(parsed.page_count(), 2);
        assert_eq!(parsed.page_tree_diagnostics().skipped_page_nodes, 1);
        let mut progress_calls = 0;
        let en = import_pdf(&damaged, true, &AtomicBool::new(false), &mut |_, _| progress_calls += 1).err().unwrap();
        assert!(en.to_string().contains("page tree"), "{en}");
        assert_eq!(progress_calls, 0);
        let zh = import_pdf(&damaged, false, &AtomicBool::new(false), &mut |_, _| {}).err().unwrap();
        assert!(zh.to_string().contains("页面树"), "{zh}");
        assert!(read_text(&damaged).is_err());

        // An advisory count mismatch alone is not evidence of missing content.
        let inaccurate_count = raw_pdf(&[
            "<< /Type /Catalog /Pages 2 0 R >>",
            "<< /Type /Pages /Count 3 /Kids [3 0 R 4 0 R] >>",
            leaf,
            leaf,
        ]);
        assert_eq!(read_text(&inaccurate_count).unwrap().len(), 2);
    }

    #[test]
    fn zero_page_pdf_fails_clearly() {
        let empty = raw_pdf(&[
            "<< /Type /Catalog /Pages 2 0 R >>",
            "<< /Type /Pages /Count 0 /Kids [] >>",
        ]);
        let en = import_pdf(&empty, true, &AtomicBool::new(false), &mut |_, _| {}).err().unwrap();
        assert!(format!("{en}").contains("no pages"), "{en}");
        let zh = import_pdf(&empty, false, &AtomicBool::new(false), &mut |_, _| {}).err().unwrap();
        assert!(format!("{zh}").contains("没有页面"), "{zh}");
    }

    #[test]
    fn hidden_annotation_and_nonfatal_diagnostics_do_not_reject_valid_pdf() {
        let stream = "q /NoSuchExtGState gs Q\nBT /F1 12 Tf 72 700 Td (Clean body text survives minor PDF quirks.) Tj ET\n";
        let bytes = raw_pdf(&[
            "<< /Type /Catalog /Pages 2 0 R >>",
            "<< /Type /Pages /Count 1 /Kids [3 0 R] >>",
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Annots [6 0 R] /Resources << /Font << /F1 5 0 R >> >> /Contents 4 0 R >>",
            &format!("<< /Length {} >>\nstream\n{stream}endstream", stream.len()),
            "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>",
            // Hidden link annotation lacking /Rect.
            "<< /Type /Annot /Subtype /Link /F 2 >>",
        ]);
        let imported = run(&bytes).unwrap();
        assert_eq!(imported.pages.len(), 1);
        assert!(imported.pages[0].graph.describe().contains("Clean body text survives"));
    }

    #[test]
    fn annotation_text_does_not_mask_scanned_page_detection() {
        // Scanned page with a drawn rectangle (no body text) and a Stamp annotation whose appearance draws "Approved".
        let page_stream = "0 0 0 rg 100 500 180 120 re f\n";
        let ap_stream = "BT /F1 14 Tf 4 8 Td (Approved) Tj ET\n";
        let bytes = raw_pdf(&[
            "<< /Type /Catalog /Pages 2 0 R >>",
            "<< /Type /Pages /Count 1 /Kids [3 0 R] >>",
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Annots [6 0 R] /Contents 4 0 R >>",
            &format!("<< /Length {} >>\nstream\n{page_stream}endstream", page_stream.len()),
            "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>",
            "<< /Type /Annot /Subtype /Stamp /Rect [100 660 220 700] /AP << /N 7 0 R >> >>",
            &format!(
                "<< /Type /XObject /Subtype /Form /BBox [0 0 120 40] /Resources << /Font << /F1 5 0 R >> >> /Length {} >>\nstream\n{ap_stream}endstream",
                ap_stream.len()
            ),
        ]);
        let imported = run(&bytes).unwrap();
        assert_eq!((imported.scanned, imported.scanned_pages.clone()), (1, vec![0]));
        assert_ne!(imported.title.as_deref(), Some("Approved"));
        let pic = image::load_from_memory(&imported.pages[0].jpeg).unwrap();
        assert!(dark_inside(&pic, [0.0, 0.0, 900.0, 1200.0]) > 500);
    }

    #[test]
    fn refs_only_page_with_damaged_image_is_skipped_before_rendering() {
        let p1 = "BT /F1 12 Tf 72 720 Td (1. Introduction) Tj ET\n\
                  BT /F1 10 Tf 72 690 Td (Body paragraph describing the paper.) Tj ET\n\
                  BT /F1 12 Tf 72 650 Td (2. Method) Tj ET\n\
                  BT /F1 10 Tf 72 620 Td (Figure 1. Architecture overview.) Tj ET\n";
        // Page 2 is references-only AND invokes a broken FlateDecode image XObject.
        let p2 = "q 100 0 0 100 72 500 cm /ImBad Do Q\n\
                  BT /F1 12 Tf 72 720 Td (References) Tj ET\n\
                  BT /F1 10 Tf 72 690 Td ([1] A. Author. Reference title. 2025.) Tj ET\n";
        let bytes = raw_pdf(&[
            "<< /Type /Catalog /Pages 2 0 R >>",
            "<< /Type /Pages /Count 2 /Kids [3 0 R 5 0 R] >>",
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 7 0 R >> >> /Contents 4 0 R >>",
            &format!("<< /Length {} >>\nstream\n{p1}endstream", p1.len()),
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 7 0 R >> /XObject << /ImBad 8 0 R >> >> /Contents 6 0 R >>",
            &format!("<< /Length {} >>\nstream\n{p2}endstream", p2.len()),
            "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>",
            "<< /Type /XObject /Subtype /Image /Width 10 /Height 10 /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /FlateDecode /Length 10 >>\nstream\nbadzlibdat\nendstream",
        ]);
        let imported = run(&bytes).unwrap();
        assert_eq!(imported.pages.len(), 1);
        assert_eq!(imported.refs_skipped, 1);
        assert_eq!(imported.references.len(), 1);
        assert_eq!(imported.references[0].0, 1);
    }

    #[test]
    fn tracking_tz_and_wide_reference_indents_are_preserved() {
        let p1 = "BT /F1 12 Tf 2.5 Tc 72 720 Td (1. Introduction) Tj ET\n\
                  BT /F1 10 Tf 0 Tc 72 690 Td [(left) -155 (right)] TJ ET\n\
                  BT /F1 10 Tf 50 Tz 72 660 Td [(left) -250 (right)] TJ ET\n\
                  BT /F1 12 Tf 100 Tz 2.5 Tc 72 620 Td (2. Method) Tj ET\n\
                  BT /F1 10 Tf 0 Tc 72 590 Td (Figure 1. Overview.) Tj ET\n";
        let p2 = "BT /F1 12 Tf 2.5 Tc 72 720 Td (References) Tj ET\n\
                  BT /F1 12 Tf 0 Tc 72 690 Td [([1]) -1100 (Smith et al. Paper title.)] TJ ET\n";
        let bytes = raw_pdf(&[
            "<< /Type /Catalog /Pages 2 0 R >>",
            "<< /Type /Pages /Count 2 /Kids [3 0 R 5 0 R] >>",
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 7 0 R >> >> /Contents 4 0 R >>",
            &format!("<< /Length {} >>\nstream\n{p1}endstream", p1.len()),
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 7 0 R >> >> /Contents 6 0 R >>",
            &format!("<< /Length {} >>\nstream\n{p2}endstream", p2.len()),
            "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>",
        ]);
        let texts = read_text(&bytes).unwrap();
        let p1_joined: String = texts[0].pieces.iter().map(|p| p.text.as_str()).collect::<Vec<_>>().join(" | ");
        assert!(p1_joined.contains("1. Introduction"), "{p1_joined}");
        assert!(p1_joined.matches("left right").count() >= 2, "both -155 TJ and 50 Tz -250 TJ should keep a space: {p1_joined}");
        let p2_joined: String = texts[1].pieces.iter().map(|p| p.text.as_str()).collect::<Vec<_>>().join(" | ");
        assert!(p2_joined.contains("References"), "tracking must not split References: {p2_joined}");

        let imported = run(&bytes).unwrap();
        assert!(imported.paper);
        assert_eq!(imported.refs_skipped, 1);
        assert_eq!(imported.references, vec![(1, "Smith et al. Paper title.".to_string())]);
    }

    #[test]
    fn faux_bold_overprint_and_out_of_order_glyphs_are_normalized() {
        let stream = "BT /F1 12 Tf 72 700 Td (Hello References) Tj 0.2 0 Td (Hello References) Tj ET\n\
                      BT /F1 12 Tf 72 660 Td (A) Tj 16 0 Td (C) Tj -8 0 Td (B) Tj ET\n";
        let bytes = raw_pdf(&[
            "<< /Type /Catalog /Pages 2 0 R >>",
            "<< /Type /Pages /Count 1 /Kids [3 0 R] >>",
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 5 0 R >> >> /Contents 4 0 R >>",
            &format!("<< /Length {} >>\nstream\n{stream}endstream", stream.len()),
            "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>",
        ]);
        let texts = read_text(&bytes).unwrap();
        let all: Vec<&str> = texts[0].pieces.iter().map(|p| p.text.as_str()).collect();
        assert!(all.contains(&"Hello References"), "faux-bold must deduplicate while keeping double-l: {all:?}");
        assert!(all.iter().any(|t| *t == "ABC" || *t == "A B C"), "out-of-order glyphs must sort left-to-right: {all:?}");
    }

    #[test]
    fn mirrored_and_stretched_text_aligns_with_ink_and_helpers_are_symmetric() {
        assert_eq!(direction_angle(-1.0, 1e-8), direction_angle(-1.0, -1e-8));
        assert_eq!(normalize_soft_hyphens("auto\u{00AD}mation"), "automation");
        assert_eq!(normalize_soft_hyphens("automa\u{00AD}"), "automa-");

        let stream = "BT /F1 12 Tf 1 0 0 -1 100 500 Tm (Mirrored line) Tj ET\n";
        let bytes = raw_pdf(&[
            "<< /Type /Catalog /Pages 2 0 R >>",
            "<< /Type /Pages /Count 1 /Kids [3 0 R] >>",
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 5 0 R >> >> /Contents 4 0 R >>",
            &format!("<< /Length {} >>\nstream\n{stream}endstream", stream.len()),
            "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>",
        ]);
        let imported = run(&bytes).unwrap();
        let page = &imported.pages[0];
        let block = page.graph.nodes.iter().find(|n| n.kind == alcyo_board::graph::Kind::Region).expect("mirrored text region");
        let pic = image::load_from_memory(&page.jpeg).unwrap();
        let inside = dark_inside(&pic, block.at().unwrap());
        let total = dark_inside(&pic, [0.0, 0.0, 900.0, 1200.0]);
        assert!(total > 200);
        assert!(f64::from(inside) > f64::from(total) * 0.75, "mirrored box {at:?} missed ink ({inside}/{total})", at = block.at());
    }

    #[test]
    fn tall_page_fits_jpeg_bounds_and_aligns_scanned_ink_box() {
        // 100x10000 pt tall scanned page with a dark block near the bottom (y = 500..900 in PDF user space).
        let stream = "0 0 0 rg 20 500 60 400 re f\n";
        let bytes = raw_pdf(&[
            "<< /Type /Catalog /Pages 2 0 R >>",
            "<< /Type /Pages /Count 1 /Kids [3 0 R] >>",
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 100 10000] /Contents 4 0 R >>",
            &format!("<< /Length {} >>\nstream\n{stream}endstream", stream.len()),
        ]);
        let imported = run(&bytes).unwrap();
        assert_eq!((imported.pages.len(), imported.scanned), (1, 1));
        let pic = image::load_from_memory(&imported.pages[0].jpeg).unwrap();
        assert!(pic.width() >= 1 && pic.width() <= u32::from(u16::MAX));
        assert!(pic.height() >= 1 && pic.height() <= u32::from(u16::MAX));
        let at = imported.pages[0].graph.nodes[0].at().expect("scanned ink box");
        // PDF y=500..900 on a 10000pt tall page is board y = (10000 - 900) * 9 .. (10000 - 500) * 9 = 81900..85500.
        assert!((at[1] - 81_900.0).abs() < 1500.0, "tall page scanned ink box y drifted: {at:?}");
    }
}
