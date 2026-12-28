//! Board -> coordinates, ported from src/board/layout.ts without imported pages. Deterministic, and
//! incremental: once placed, regions and flow nodes stay put as a meeting grows.
//! Only the first flow layout differs, as ELK is replaced by the injected `first` function.

use crate::graph::{shown_label, status_of_node, Graph, Kind, Node, CLIP_MAX_H, CLIP_MAX_W, OPINIONS};
use serde_json::{json, Value};
use std::collections::HashMap;

pub const FONT: f64 = 20.0;
pub const TITLE: f64 = 28.0;
const SMALL: f64 = 17.0;
/// The size notes and questions are written at, and the captions of marks.
pub const NOTE: f64 = SMALL;
const PAGE_MARGIN: f64 = 320.0;
const PAGE: &str = "__page";
const MARGIN_REGION: &str = "__margin";
pub const NODE_H: f64 = 64.0;
const GAP: f64 = 90.0;
const NODE_GAP: f64 = 40.0;
const DIAGRAM: &str = "__diagram";
const LOOSE: &str = "__loose";

pub type P = [f64; 2];

#[derive(Clone, Debug, Default)]
pub struct Rect {
    pub id: String,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

#[derive(Clone, Debug)]
pub struct Route {
    pub from: String,
    pub to: String,
    pub points: Vec<P>,
    pub label_box: Option<Rect>,
}

#[derive(Clone, Debug)]
pub struct Row {
    pub id: String,
    pub prefix: String,
    pub text: String,
    /// The text as written: one line, or several when it is too long for one.
    pub lines: Vec<String>,
    pub x: f64,
    pub y: f64,
    /// The widest line.
    pub w: f64,
    pub size: f64,
    /// An icon drawn where the number would be: a to-do's box, or a person beside a name.
    pub icon: Option<String>,
}

/// The widest a list item is written before it goes on to another line: about eighteen Chinese
/// characters, or thirty letters.
pub const ROW_MAX: f64 = 18.0 * FONT;
/// The step from one line of a broken item to the next.
pub const ROW_LEADING: f64 = 8.0;

impl Row {
    /// An item written at its place, broken into lines if it is long. A formula keeps to one line.
    fn new(id: &str, prefix: String, text: String, x: f64, y: f64, size: f64, formula: bool) -> Self {
        // A formula is measured as it is written (crate::formula: "30 × 2", a box, a revision).
        let text = if formula { crate::formula::shown(&text).into_owned() } else { text };
        let lines = if formula { vec![text.clone()] } else { wrap(&text, size, ROW_MAX) };
        let w = lines.iter().map(|l| text_width(l, size)).fold(0.0, f64::max);
        Self { id: id.to_string(), prefix, text, lines, x, y, w, size, icon: None }
    }

    /// How much taller than one line the item is.
    pub fn extra(&self) -> f64 {
        (self.lines.len().max(1) - 1) as f64 * (self.size + ROW_LEADING)
    }
}

#[derive(Clone, Debug)]
pub struct Title {
    pub text: String,
    pub x: f64,
    pub w: f64,
}

#[derive(Clone, Debug)]
pub struct Region {
    pub rect: Rect,
    pub head: Option<String>,
    pub title: Option<Title>,
    pub rows: Vec<Row>,
    pub links: Vec<Route>,
}

#[derive(Clone, Debug, Default)]
pub struct Diagram {
    pub x0: f64,
    pub y0: f64,
    pub w: f64,
    pub h: f64,
    pub nodes: Vec<Rect>,
    pub groups: Vec<(Rect, String)>,
    pub edges: Vec<Route>,
}

#[derive(Clone, Debug, Default)]
pub struct Bounds {
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
}

#[derive(Clone, Debug, Default)]
pub struct Layout {
    pub regions: Vec<Region>,
    pub diagram: Option<(Rect, Diagram)>,
    /// Edges outside the flow diagram; without points they are drawn as a curve between anchors.
    pub links: Vec<(String, String, Option<Route>)>,
    pub anchors: HashMap<String, Rect>,
    pub bounds: Bounds,
    /// Imported blocks, fixed where the page prints them.
    pub pins: Vec<Rect>,
    /// Clips cut from pages, each a card placed like a region.
    pub clips: Vec<Rect>,
}

impl Layout {
    /// What can be clicked: flow boxes, list rows and topic titles, but not a topic's whole column.
    pub fn targets(&self) -> Vec<Rect> {
        let mut out: Vec<Rect> = vec![];
        if let Some((_, d)) = &self.diagram {
            out.extend(d.nodes.iter().cloned());
        }
        for r in &self.regions {
            if let (Some(head), Some(t)) = (&r.head, &r.title) {
                out.push(Rect { id: head.clone(), x: r.rect.x + t.x, y: r.rect.y, w: t.w, h: TITLE + 10.0 });
            }
            for row in &r.rows {
                let pre = if row.prefix.is_empty() { 0.0 } else { 30.0 };
                out.push(Rect { id: row.id.clone(), x: r.rect.x + row.x, y: r.rect.y + row.y, w: row.w + pre, h: row.size + 8.0 + row.extra() });
            }
        }
        out.extend(self.clips.iter().cloned());
        // Last, as something written over a page should be what a click finds.
        out.extend(self.pins.iter().cloned());
        out
    }
}

/// The target under a board position, if any.
pub fn target_at(targets: &[Rect], x: f64, y: f64) -> Option<&Rect> {
    targets.iter().find(|b| x >= b.x && x <= b.x + b.w && y >= b.y && y <= b.y + b.h)
}

/// Chinese and Japanese characters, which a line may break between.
fn wide(c: char) -> bool {
    matches!(c as u32, 0x2E80..=0x9FFF | 0xFF00..=0xFFEF)
}

/// Rough width: Chinese, Japanese and Korean characters take a full em, others a bit over half.
pub fn text_width(s: &str, size: f64) -> f64 {
    s.chars().map(|c| if wide(c) || matches!(c as u32, 0xAC00..=0xD7A3) { size } else { size * 0.62 }).sum()
}

/// Punctuation that never starts a line, and so stays with the text before it.
const NO_LINE_START: &str = "，。、；：？！）」』】》〉”’…,.;:?!)]}%";

/// Text broken into lines no wider than `max` where it can be: Chinese and Japanese between any two
/// characters, other scripts between words (Korean too, which writes spaces), and closing punctuation
/// kept on the line it closes.
pub fn wrap(s: &str, size: f64, max: f64) -> Vec<String> {
    if text_width(s, size) <= max {
        return vec![s.to_string()];
    }
    // The pieces a line may break between: one wide character, or a word with the spaces after it.
    let mut pieces: Vec<String> = vec![];
    for c in s.chars() {
        let joins = pieces.last().is_some_and(|p| {
            let last = p.chars().last().expect("pieces are never empty");
            // Spaces end a word; letters run on in a word; a closing mark stays with what it closes.
            c == ' ' || NO_LINE_START.contains(c) || (last != ' ' && !wide(last) && !wide(c))
        });
        match pieces.last_mut() {
            Some(p) if joins => p.push(c),
            _ => pieces.push(c.to_string()),
        }
    }
    let mut lines: Vec<String> = vec![];
    let mut line = String::new();
    for p in pieces {
        if !line.is_empty() && text_width(line.trim_end(), size) + text_width(p.trim_end(), size) > max {
            lines.push(line.trim_end().to_string());
            line.clear();
        }
        line.push_str(&p);
    }
    if !line.trim().is_empty() {
        lines.push(line.trim_end().to_string());
    }
    lines
}

/// A stable offset, so the same id never jitters between layouts.
fn jitter(id: &str, amp: f64) -> f64 {
    let mut h: u32 = 2_166_136_261;
    for c in id.chars() {
        let unit = c.encode_utf16(&mut [0; 2])[0];
        h = (h ^ u32::from(unit)).wrapping_mul(16_777_619);
    }
    (f64::from(h) / f64::from(u32::MAX) - 0.5) * 2.0 * amp
}

fn is_attach(n: &Node) -> bool {
    matches!(n.kind, Kind::Question | Kind::Formula | Kind::Note)
}

fn has_parent(g: &Graph, n: &Node) -> bool {
    n.parent.as_deref().is_some_and(|p| g.nodes.iter().any(|o| o.id == p))
}

pub fn is_head(g: &Graph, n: &Node) -> bool {
    if has_parent(g, n) {
        return false;
    }
    n.kind == Kind::Topic || (n.kind == Kind::Node && g.children(&n.id).any(|c| c.kind == Kind::Item))
}

/// Whether being put in a group shows on the board for `id`: as compose.rs draws groups, a dashed box round a topic
/// (its head) or a box in a diagram. A line of text under a topic, a note or a question shows nothing of it.
pub fn group_shows(g: &Graph, id: &str) -> bool {
    g.nodes.iter().find(|n| n.id == id).is_some_and(|n| is_head(g, n) || is_diagram(g, n))
}

pub fn is_diagram(g: &Graph, n: &Node) -> bool {
    n.kind == Kind::Node && !is_head(g, n) && !has_parent(g, n)
}

/// The bullets an item may start with that stand in for its number: an option's pros and cons. A plain hyphen is
/// not one, as an item written "- …" was always kept as written.
const BULLETS: [char; 5] = ['+', '＋', '−', '–', '－'];

/// An item that starts with + or − is a pro or a con: that is its bullet, and its words are the rest.
pub fn own_bullet(label: &str) -> Option<(char, &str)> {
    let first = label.chars().next()?;
    let rest = label[first.len_utf8()..].trim_start();
    (BULLETS.contains(&first) && !rest.is_empty() && !rest.starts_with(|c: char| c.is_ascii_digit())).then_some((if matches!(first, '+' | '＋') { '+' } else { '−' }, rest))
}

/// Whether a formula is written inside the box of the flow node it belongs to, under its name: the first formula on
/// a node of the flow chart.
pub fn formula_in_box(g: &Graph, n: &Node) -> bool {
    n.kind == Kind::Formula
        && n.parent.as_deref().and_then(|p| g.nodes.iter().find(|o| o.id == p)).is_some_and(|host| is_diagram(g, host) && boxed_formula(g, host).is_some_and(|f| f.id == n.id))
}

/// The formula written in a flow node's box, if it has one.
pub fn boxed_formula<'a>(g: &'a Graph, host: &Node) -> Option<&'a Node> {
    let id = host.id.as_str();
    g.nodes.iter().find(|c| c.kind == Kind::Formula && c.parent.as_deref() == Some(id))
}

/// The size a formula is written at inside a box.
pub const BOX_FORMULA: f64 = 14.0;

fn prefix_for(n: &Node, depth: usize, index: usize) -> String {
    if n.icon.as_deref().is_some_and(crate::icons::is_check) && !is_attach(n) {
        return "□".into();
    }
    if let (Some((bullet, _)), false) = (own_bullet(&n.label), is_attach(n)) {
        return bullet.to_string();
    }
    match n.kind {
        Kind::Question => "？".into(),
        Kind::Note => "↳".into(),
        Kind::Formula => String::new(),
        _ if depth == 1 => format!("{}.", index + 1),
        _ if depth == 2 => format!("{}.", char::from(b'a' + (index % 26) as u8)),
        _ => "·".into(),
    }
}

fn topic_region(g: &Graph, head: &Node) -> Region {
    let mut rows = vec![];
    let mut y = TITLE + 26.0;
    fn walk(g: &Graph, parent: &str, depth: usize, y: &mut f64, rows: &mut Vec<Row>) {
        let mut index = 0;
        // Items first, then attachments.
        let mut kids: Vec<&Node> = g.children(parent).collect();
        kids.sort_by_key(|n| is_attach(n));
        for c in kids {
            let d = if is_attach(c) { depth.max(1) } else { depth };
            let size = if is_attach(c) { SMALL } else { FONT };
            let prefix = prefix_for(c, d, index);
            let bulleted = !is_attach(c) && own_bullet(&c.label).is_some();
            if !is_attach(c) && !bulleted && c.icon.as_deref().is_none_or(|i| !crate::icons::is_check(i)) {
                index += 1;
            }
            let x = 8.0 + (d as f64 - 1.0) * 30.0;
            // The status is shown in front of the words, as a rewrite keeps it apart from them; one person's view
            // also says whose it is. A +/− bullet of its own is drawn as the row's mark, so it leaves the words.
            let opinion = status_of_node(c).is_some_and(|status| OPINIONS.contains(&status));
            let words = own_bullet(&c.label).filter(|_| bulleted).map_or(c.label.as_str(), |(_, rest)| rest);
            let full = shown_label(c);
            let shown = format!("{}{words}", &full[..full.len() - c.label.len()]);
            // Who holds it by their name as it is now, a speaker without one as "说话人 B" (crate::names).
            let text = if let Some(by) = crate::names::owner(&c.extra, c.label.chars().any(crate::graph::is_han)).filter(|_| c.kind == Kind::Item && opinion) {
                format!("{by} · {shown}")
            } else {
                shown
            };
            let mut row = Row::new(&c.id, prefix, text, x, *y, size, c.kind == Kind::Formula);
            row.icon = c.icon.clone().filter(|_| !is_attach(c));
            *y += row.extra() + if c.kind == Kind::Formula { size + 30.0 } else { size + 16.0 };
            rows.push(row);
            walk(g, &c.id, depth + 1, y, rows);
        }
    }
    walk(g, &head.id, 1, &mut y, &mut rows);
    let title_w = text_width(&head.label, TITLE) + if head.icon.is_some() { 46.0 } else { 0.0 };
    let row_w = |r: &Row| r.x + if r.prefix.is_empty() { 0.0 } else { 30.0 } + r.w + 24.0;
    let mut w = rows.iter().map(row_w).fold(title_w, f64::max) + 16.0;
    let mut boxes: HashMap<&str, Rect> = HashMap::new();
    boxes.insert(&head.id, Rect { id: head.id.clone(), x: 0.0, y: 0.0, w: title_w, h: TITLE });
    for r in &rows {
        let pre = if r.prefix.is_empty() { 0.0 } else { 30.0 };
        boxes.insert(&r.id, Rect { id: r.id.clone(), x: r.x, y: r.y, w: r.w + pre, h: r.size + 8.0 + r.extra() });
    }
    // A topic's region contains its children, so explicit edges take a lane outside the text.
    let mut links = vec![];
    for e in g.edges.iter().filter(|e| e.from != e.to) {
        let (Some(a), Some(b)) = (boxes.get(e.from.as_str()), boxes.get(e.to.as_str())) else { continue };
        let label_w = e.label.as_deref().map_or(0.0, |l| text_width(l, FONT - 4.0));
        let lane = w + 24.0 + label_w / 2.0;
        let (ay, by) = (a.y + a.h / 2.0, b.y + b.h / 2.0);
        let label_box = e.label.as_ref().filter(|l| !l.is_empty()).map(|_| Rect {
            id: format!("{}>{}:label", e.from, e.to),
            x: lane - label_w / 2.0,
            y: (ay + by) / 2.0 - (FONT - 4.0) / 2.0,
            w: label_w,
            h: FONT - 4.0,
        });
        links.push(Route {
            from: e.from.clone(),
            to: e.to.clone(),
            points: vec![[a.x + a.w + 14.0, ay], [lane, ay], [lane, by], [b.x + b.w + 14.0, by]],
            label_box,
        });
        w = lane + label_w / 2.0 + 24.0;
    }
    let title = Title { text: head.label.clone(), x: if head.icon.is_some() { 46.0 } else { 0.0 }, w: text_width(&head.label, TITLE) };
    Region { rect: Rect { id: head.id.clone(), x: 0.0, y: 0.0, w, h: y + 8.0 }, head: Some(head.id.clone()), title: Some(title), rows, links }
}

fn loose_region(g: &Graph, loose: &[&Node]) -> Region {
    let en = crate::graph::is_english(g.nodes.iter().map(|n| n.label.as_str()));
    let questions = loose.iter().any(|n| n.kind == Kind::Question);
    let notes = loose.iter().any(|n| n.kind != Kind::Question);
    let names = if en { ["Notes & questions", "Open", "Notes"] } else { ["补充与问题", "待定", "补充"] };
    let heading = names[if questions { usize::from(!notes) } else { 2 }];
    let mut rows = vec![];
    let mut seen = vec![];
    let mut y = TITLE + 26.0;
    fn walk(g: &Graph, n: &Node, depth: usize, en: bool, y: &mut f64, rows: &mut Vec<Row>, seen: &mut Vec<String>) {
        if seen.contains(&n.id) {
            return;
        }
        seen.push(n.id.clone());
        let host = if depth == 0 { n.parent.as_deref().and_then(|p| g.nodes.iter().find(|o| o.id == p)) } else { None };
        let text = host.map_or_else(|| n.label.clone(), |h| format!("{}{}{}", h.label, if en { ": " } else { "：" }, n.label));
        let row = Row::new(&n.id, prefix_for(n, depth + 1, 0), text, 8.0 + depth as f64 * 30.0, *y, FONT, n.kind == Kind::Formula);
        *y += row.extra() + if n.kind == Kind::Formula { FONT + 30.0 } else { FONT + 16.0 };
        rows.push(row);
        for c in g.children(&n.id) {
            walk(g, c, depth + 1, en, y, rows, seen);
        }
    }
    for n in loose {
        walk(g, n, 0, en, &mut y, &mut rows, &mut seen);
    }
    let title_w = text_width(heading, TITLE);
    let w = rows.iter().map(|r| r.x + 30.0 + r.w + 24.0).fold(title_w, f64::max) + 16.0;
    Region {
        rect: Rect { id: LOOSE.into(), x: 0.0, y: 0.0, w, h: y + 8.0 },
        head: None,
        title: Some(Title { text: heading.into(), x: 0.0, w: title_w }),
        rows,
        links: vec![],
    }
}

pub fn node_w(n: &Node) -> f64 {
    (text_width(&n.label, FONT) + 44.0 + if n.icon.is_some() { 40.0 } else { 0.0 }).max(110.0)
}

/// A flow node's width on its board: [`node_w`], or wider for the formula written under its name.
pub fn node_width(g: &Graph, n: &Node) -> f64 {
    let formula = boxed_formula(g, n).map_or(0.0, |f| text_width(&crate::formula::shown(&f.label), BOX_FORMULA) + 36.0 + if n.icon.is_some() { 40.0 } else { 0.0 });
    node_w(n).max(formula)
}

pub fn overlaps(a: &Rect, b: &Rect, m: f64) -> bool {
    a.x < b.x + b.w + m && b.x < a.x + a.w + m && a.y < b.y + b.h + m && b.y < a.y + a.h + m
}

/// Whether a horizontal or vertical run of the polyline passes through another node.
pub fn crosses(points: &[P], boxes: &[Rect]) -> bool {
    points.windows(2).any(|s| {
        let seg = Rect { id: String::new(), x: s[0][0].min(s[1][0]), y: s[0][1].min(s[1][1]), w: (s[1][0] - s[0][0]).abs(), h: (s[1][1] - s[0][1]).abs() };
        boxes.iter().any(|b| overlaps(&seg, &Rect { id: String::new(), x: b.x + 4.0, y: b.y + 4.0, w: b.w - 8.0, h: b.h - 8.0 }, 0.0))
    })
}

/// A polyline for an incrementally placed edge, detouring around nodes in the way.
pub fn route(a: &Rect, b: &Rect, others: &[Rect]) -> Vec<P> {
    let (ay, by) = (a.y + a.h / 2.0, b.y + b.h / 2.0);
    let (ax, bx) = (a.x + a.w / 2.0, b.x + b.w / 2.0);
    let mut cands: Vec<Vec<P>> = vec![];
    if b.x >= a.x + a.w + 20.0 {
        let sx = a.x + a.w;
        let mx = (sx + b.x) / 2.0;
        cands.push(if (ay - by).abs() < 2.0 { vec![[sx, ay], [b.x, by]] } else { vec![[sx, ay], [mx, ay], [mx, by], [b.x, by]] });
    } else if b.y >= a.y + a.h + 20.0 || a.y >= b.y + b.h + 20.0 {
        let (top, bottom) = if b.y >= a.y { (a.y + a.h, b.y) } else { (a.y, b.y + b.h) };
        let mid = (top + bottom) / 2.0;
        cands.push(vec![[ax, top], [ax, mid], [bx, mid], [bx, bottom]]);
    }
    let x0 = a.x.min(b.x);
    let x1 = (a.x + a.w).max(b.x + b.w);
    let between: Vec<&Rect> = others.iter().filter(|o| o.x < x1 && o.x + o.w > x0).collect();
    let low = between.iter().map(|o| o.y + o.h).fold((a.y + a.h).max(b.y + b.h), f64::max) + 28.0;
    let high = between.iter().map(|o| o.y).fold(a.y.min(b.y), f64::min) - 28.0;
    cands.push(vec![[ax, a.y + a.h], [ax, low], [bx, low], [bx, b.y + b.h]]);
    cands.push(vec![[ax, a.y], [ax, high], [bx, high], [bx, b.y]]);
    let fallback = cands.len() - 2;
    cands.iter().position(|c| !crosses(c, others)).map_or_else(|| cands[fallback].clone(), |i| cands[i].clone())
}

fn signature(from: &str, to: &str, at: &[Rect]) -> String {
    let find = |id: &str| at.iter().find(|b| b.id == id).expect("edge end placed");
    let (a, b) = (find(from), find(to));
    [a.x, a.y, a.w, b.x, b.y, b.w].map(|v| format!("{v:.1}")).join(",")
}

/// The layout for one board, remembering positions from one call to the next.
#[derive(Default)]
pub struct StableLayout {
    region_at: HashMap<String, (f64, f64)>,
    node_at: Vec<Rect>,
    route_at: HashMap<String, (String, Vec<P>)>,
    box_at: HashMap<String, Rect>,
}

struct Slot {
    key: String,
    at: usize,
    region: Option<Region>,
    x0: f64,
    y0: f64,
    w: f64,
    h: f64,
}

impl StableLayout {
    /// Pack an outline into vertical columns if its current overview shrinks the handwriting.
    pub fn compact_outline(graph: &Graph, layout: &Layout, width: f64, height: f64) -> Option<Self> {
        const COLUMN_GAP: f64 = 56.0;
        let zoom = |w: f64, h: f64| (width / (w + 120.0)).min(height / (h + 120.0)).min(1.0);
        let mut best = zoom(layout.bounds.x1 - layout.bounds.x0, layout.bounds.y1 - layout.bounds.y0);
        if best >= 0.62 || layout.regions.len() < 3 || graph.has_annotations() || graph.underlay().is_some()
            || !graph.edges.is_empty() || !graph.nodes.iter().all(|node| matches!(node.kind, Kind::Topic | Kind::Item | Kind::Note | Kind::Question))
        {
            return None;
        }
        let mut result = None;
        for count in 1..=3 {
            let mut heights = vec![0.0_f64; count];
            let mut widths = vec![0.0_f64; count];
            let mut rows = Vec::with_capacity(layout.regions.len());
            for region in &layout.regions {
                let rect = &region.rect;
                let col = (0..count).min_by(|&a, &b| heights[a].total_cmp(&heights[b])).expect("at least one column");
                rows.push((rect.id.clone(), col, heights[col]));
                heights[col] += rect.h + COLUMN_GAP;
                widths[col] = widths[col].max(rect.w);
            }
            let fitted = zoom(widths.iter().sum::<f64>() + COLUMN_GAP * (count - 1) as f64,
                heights.into_iter().fold(0.0, f64::max) - COLUMN_GAP);
            if fitted > best + 0.04 {
                best = fitted;
                let region_at = rows.into_iter().map(|(id, col, y)| {
                    let x = widths[..col].iter().sum::<f64>() + col as f64 * COLUMN_GAP;
                    (id, (x, y))
                }).collect();
                result = Some(Self { region_at, ..Self::default() });
            }
        }
        result
    }

    /// The remembered positions, in the shape meeting files store them.
    pub fn snapshot(&self) -> Value {
        let rect = |b: &Rect| json!({ "id": b.id, "x": b.x, "y": b.y, "w": b.w, "h": b.h });
        json!({
            "regionAt": self.region_at.iter().map(|(k, (x, y))| json!([k, { "x": x, "y": y }])).collect::<Vec<_>>(),
            "nodeAt": self.node_at.iter().map(|b| json!([b.id, rect(b)])).collect::<Vec<_>>(),
            "routeAt": self.route_at.iter().map(|(k, (sig, points))| json!([k, { "sig": sig, "points": points }])).collect::<Vec<_>>(),
            "boxAt": self.box_at.iter().map(|(k, b)| json!([k, rect(b)])).collect::<Vec<_>>(),
        })
    }

    /// Take back what `other` remembers about things this one has forgotten or not met yet. Laying out
    /// forgets whatever is not on the board, so a replay that knows where things end up puts that back
    /// before each step, and each part appears where it will stay.
    pub fn recall(&mut self, other: &StableLayout) {
        self.take_from(other, false);
    }

    /// Put each region back where `kept` keeps it, over wherever this one last put it, and recall the rest as
    /// [`Self::recall`] does. A replay laying the board out step by step does this before each step: laying out keeps
    /// where a region was pushed down to by one grown over it, so after that one shrank (a long formula taken off) it
    /// stayed down, a gap above it, though the board as kept has it back in its place. Put back each step, it is where
    /// the board keeps it whenever nothing is in the way, and pushed down as before while something is.
    pub fn return_to(&mut self, kept: &StableLayout) {
        self.take_from(kept, true);
    }

    /// What `other` remembers, taken where this one has nothing; its regions' places over this one's too when
    /// `regions` is set.
    fn take_from(&mut self, other: &StableLayout, regions: bool) {
        for (k, v) in &other.region_at {
            if regions {
                self.region_at.insert(k.clone(), *v);
            } else {
                self.region_at.entry(k.clone()).or_insert(*v);
            }
        }
        for (k, v) in &other.box_at {
            self.box_at.entry(k.clone()).or_insert_with(|| v.clone());
        }
        for (k, v) in &other.route_at {
            self.route_at.entry(k.clone()).or_insert_with(|| v.clone());
        }
        // Nodes of a diagram are kept together: one placed afresh would not fit among remembered ones.
        if self.node_at.is_empty() {
            self.node_at.clone_from(&other.node_at);
        }
    }

    /// Put remembered positions back, so a reopened board keeps its arrangement. Malformed entries are
    /// skipped: at worst those things are placed again.
    pub fn restore(&mut self, memory: &Value) {
        fn rows<'a>(memory: &'a Value, key: &str) -> impl Iterator<Item = (&'a str, &'a Value)> {
            memory[key].as_array().into_iter().flatten().filter_map(|row| Some((row.get(0)?.as_str()?, row.get(1)?)))
        }
        fn rect(id: &str, v: &Value) -> Option<Rect> {
            Some(Rect { id: id.to_string(), x: v["x"].as_f64()?, y: v["y"].as_f64()?, w: v["w"].as_f64()?, h: v["h"].as_f64()? })
        }
        *self = Self::default();
        self.region_at = rows(memory, "regionAt").filter_map(|(k, v)| Some((k.to_string(), (v["x"].as_f64()?, v["y"].as_f64()?)))).collect();
        self.node_at = rows(memory, "nodeAt").filter_map(|(k, v)| rect(k, v)).collect();
        self.box_at = rows(memory, "boxAt").filter_map(|(k, v)| Some((k.to_string(), rect(k, v)?))).collect();
        self.route_at = rows(memory, "routeAt")
            .filter_map(|(k, v)| {
                let points = v["points"].as_array()?.iter().map(|p| Some([p.get(0)?.as_f64()?, p.get(1)?.as_f64()?])).collect::<Option<Vec<P>>>()?;
                Some((k.to_string(), (v["sig"].as_str()?.to_string(), points)))
            })
            .collect();
    }

    fn diagram(&mut self, g: &Graph, ids: &[String], first: &mut dyn FnMut(&Graph, &[String]) -> Diagram) -> Diagram {
        self.node_at.retain(|b| ids.contains(&b.id));
        let inner: Vec<_> = g.edges.iter().filter(|e| ids.contains(&e.from) && ids.contains(&e.to)).collect();
        if self.node_at.is_empty() {
            let d = first(g, ids);
            self.node_at.clone_from(&d.nodes);
            self.route_at.clear();
            for e in &d.edges {
                self.route_at.insert(format!("{}>{}", e.from, e.to), (signature(&e.from, &e.to, &self.node_at), e.points.clone()));
            }
            return d;
        }

        // Old nodes stay; a new one goes next to what it connects to, avoiding other regions.
        let (ox, oy) = self.region_at.get(DIAGRAM).copied().unwrap_or((0.0, 0.0));
        let others: Vec<Rect> = self
            .box_at
            .iter()
            .filter(|(k, _)| k.as_str() != DIAGRAM)
            .map(|(_, b)| Rect { id: String::new(), x: b.x - ox - GAP / 2.0, y: b.y - oy - GAP / 2.0, w: b.w + GAP, h: b.h + GAP })
            .collect();
        let mut placed: Vec<Rect> = vec![];
        for n in &g.nodes {
            if let Some(old) = self.node_at.iter().find(|b| b.id == n.id).filter(|_| ids.contains(&n.id)) {
                placed.push(Rect { w: node_width(g, n), ..old.clone() });
            }
        }
        for n in &g.nodes {
            if !ids.contains(&n.id) || placed.iter().any(|b| b.id == n.id) {
                continue;
            }
            let w = node_width(g, n);
            let find = |id: &str, placed: &[Rect]| placed.iter().find(|b| b.id == id).cloned();
            let from = inner.iter().find(|e| e.to == n.id && find(&e.from, &placed).is_some());
            let to = inner.iter().find(|e| e.from == n.id && find(&e.to, &placed).is_some());
            let mate = n.group.as_ref().and_then(|grp| g.nodes.iter().find(|m| m.group.as_ref() == Some(grp) && find(&m.id, &placed).is_some()));
            let mut bx = Rect { id: n.id.clone(), x: 0.0, y: 0.0, w, h: NODE_H };
            if let Some(e) = from {
                let p = find(&e.from, &placed).expect("found");
                (bx.x, bx.y) = (p.x + p.w + 80.0, p.y);
            } else if let Some(e) = to {
                let q = find(&e.to, &placed).expect("found");
                (bx.x, bx.y) = (q.x - w - 80.0, q.y);
            } else if let Some(m) = mate {
                let m = find(&m.id, &placed).expect("found");
                (bx.x, bx.y) = (m.x, m.y + m.h + NODE_GAP);
            } else if !placed.is_empty() {
                bx.x = placed.iter().map(|b| b.x).fold(f64::MAX, f64::min);
                bx.y = placed.iter().map(|b| b.y + b.h).fold(f64::MIN, f64::max) + NODE_GAP;
            }
            // Search alternately up and down, keeping the hull clear of other regions if possible.
            let step = NODE_H + NODE_GAP;
            let free = |b: &Rect, strict: bool| {
                if placed.iter().any(|p| overlaps(b, p, 24.0)) {
                    return false;
                }
                if !strict || placed.is_empty() {
                    return true;
                }
                let x = placed.iter().map(|p| p.x).fold(b.x, f64::min);
                let y = placed.iter().map(|p| p.y).fold(b.y, f64::min);
                let right = placed.iter().map(|p| p.x + p.w).fold(b.x + b.w, f64::max);
                let bottom = placed.iter().map(|p| p.y + p.h).fold(b.y + b.h, f64::max);
                let hull = Rect { id: String::new(), x, y, w: right - x, h: bottom - y };
                !others.iter().any(|r| overlaps(&hull, r, 0.0))
            };
            let mut tries = vec![0_i32];
            for i in 1..=30 {
                tries.push(-i);
                tries.push(i);
            }
            let y0 = bx.y;
            let at = |k: i32| Rect { y: y0 + f64::from(k) * step, ..bx.clone() };
            let hit = tries.iter().find(|k| free(&at(**k), true)).or_else(|| tries.iter().find(|k| free(&at(**k), false)));
            bx.y = y0 + f64::from(hit.copied().unwrap_or(0)) * step;
            placed.push(bx);
        }
        self.node_at.clone_from(&placed);

        let mut groups = vec![];
        for grp in &g.groups {
            let members: Vec<&Rect> = placed.iter().filter(|b| g.nodes.iter().any(|n| n.id == b.id && n.group.as_ref() == Some(&grp.id))).collect();
            if members.is_empty() {
                continue;
            }
            let x = members.iter().map(|b| b.x).fold(f64::MAX, f64::min) - 24.0;
            let y = members.iter().map(|b| b.y).fold(f64::MAX, f64::min) - 44.0;
            let x1 = members.iter().map(|b| b.x + b.w).fold(f64::MIN, f64::max) + 24.0;
            let y1 = members.iter().map(|b| b.y + b.h).fold(f64::MIN, f64::max) + 24.0;
            groups.push((Rect { id: grp.id.clone(), x, y, w: x1 - x, h: y1 - y }, grp.label.clone()));
        }

        let mut edges = vec![];
        for e in &inner {
            let key = format!("{}>{}", e.from, e.to);
            let sig = signature(&e.from, &e.to, &placed);
            let rest: Vec<Rect> = placed.iter().filter(|b| b.id != e.from && b.id != e.to).cloned().collect();
            let keep = self.route_at.get(&key).filter(|(s, points)| *s == sig && !crosses(points, &rest)).map(|(_, p)| p.clone());
            let points = keep.unwrap_or_else(|| {
                let find = |id: &str| placed.iter().find(|b| b.id == id).expect("edge end placed");
                route(find(&e.from), find(&e.to), &rest)
            });
            self.route_at.insert(key, (sig, points.clone()));
            edges.push(Route { from: e.from.clone(), to: e.to.clone(), points, label_box: None });
        }

        let boxes = placed.iter().chain(groups.iter().map(|(b, _)| b));
        let pts = edges.iter().flat_map(|e| e.points.iter());
        let mut x0 = f64::MAX;
        let mut y0 = f64::MAX;
        let mut x1 = f64::MIN;
        let mut y1 = f64::MIN;
        for b in boxes {
            x0 = x0.min(b.x);
            y0 = y0.min(b.y);
            x1 = x1.max(b.x + b.w);
            y1 = y1.max(b.y + b.h);
        }
        for p in pts {
            x0 = x0.min(p[0]);
            y0 = y0.min(p[1]);
            x1 = x1.max(p[0]);
            y1 = y1.max(p[1]);
        }
        Diagram { x0, y0, w: x1 - x0, h: y1 - y0, nodes: placed, groups, edges }
    }

    /// A new region goes beside or below an existing one, keeping the board close to 16:10.
    fn free_spot(key: &str, w: f64, h: f64, placed: &[Rect]) -> Rect {
        let jx = jitter(key, 14.0);
        let jy = jitter(&format!("{key}y"), 10.0);
        let rect = |x, y| Rect { id: key.to_string(), x, y, w, h };
        if placed.is_empty() {
            return rect(jx, jy);
        }
        let x0 = placed.iter().map(|b| b.x).fold(f64::MAX, f64::min);
        let y0 = placed.iter().map(|b| b.y).fold(f64::MAX, f64::min);
        let x1 = placed.iter().map(|b| b.x + b.w).fold(f64::MIN, f64::max);
        let y1 = placed.iter().map(|b| b.y + b.h).fold(f64::MIN, f64::max);
        let mut best = None;
        let mut best_cost = f64::INFINITY;
        for p in placed {
            for c in [rect(p.x + p.w + GAP + jx, p.y + jy), rect(p.x + jx, p.y + p.h + GAP + jy)] {
                if placed.iter().any(|b| overlaps(&c, b, GAP / 2.0 - 1.0)) {
                    continue;
                }
                let bw = x1.max(c.x + c.w) - x0.min(c.x);
                let bh = y1.max(c.y + c.h) - y0.min(c.y);
                let cost = (bw / 1.6).max(bh) + c.y * 0.01 + c.x * 0.001;
                if cost < best_cost {
                    best_cost = cost;
                    best = Some(c);
                }
            }
        }
        best.unwrap_or_else(|| rect(x0 + jx, y1 + GAP + jy))
    }

    pub fn layout(&mut self, g: &Graph, first: &mut dyn FnMut(&Graph, &[String]) -> Diagram) -> Layout {
        let order = |id: &str| g.nodes.iter().position(|n| n.id == id).expect("node exists");
        let ids: Vec<String> = g.nodes.iter().filter(|n| is_diagram(g, n)).map(|n| n.id.clone()).collect();
        let all_loose: Vec<&Node> = g
            .nodes
            .iter()
            // A note on a clip goes with the loose notes, naming the clip, as a card has no margin of its own.
            .filter(|n| is_attach(n) && !formula_in_box(g, n) && (!has_parent(g, n) || n.parent.as_ref().is_some_and(|p| ids.contains(p) || g.nodes.iter().any(|o| &o.id == p && o.kind == Kind::Clip))))
            .collect();
        let (placed_loose, loose): (Vec<&Node>, Vec<&Node>) = all_loose.into_iter().partition(|n| n.placed().is_some());
        // An imported page holds the top left, its text stays where it is printed, and notes on that
        // text go in a margin to its right.
        let page = g.underlay().map(|(w, h)| Rect { id: PAGE.into(), x: 0.0, y: 0.0, w: w + PAGE_MARGIN, h });
        let pins: Vec<&Node> = g.nodes.iter().filter(|n| n.kind == Kind::Region && n.at().is_some()).collect();
        let all_on_pins: Vec<&Node> = g.nodes.iter().filter(|n| is_attach(n) && n.parent.as_ref().is_some_and(|p| pins.iter().any(|x| &x.id == p))).collect();
        let (placed_on_pins, on_pins): (Vec<&Node>, Vec<&Node>) = all_on_pins.into_iter().partition(|n| n.placed().is_some());
        let mut slots = vec![];
        let mut held_regions: Vec<Region> = vec![];
        for n in &g.nodes {
            if is_head(g, n) {
                let mut r = topic_region(g, n);
                if let Some([x, y]) = n.placed() {
                    r.rect.x = x;
                    r.rect.y = y;
                    held_regions.push(r);
                } else {
                    slots.push(Slot { key: r.rect.id.clone(), at: order(&n.id), x0: 0.0, y0: 0.0, w: r.rect.w, h: r.rect.h, region: Some(r) });
                }
            }
        }
        // Any loose or pin-attached note dragged by hand breaks out into its own placed region.
        for n in placed_loose.into_iter().chain(placed_on_pins.into_iter()) {
            let Some([x, y]) = n.placed() else { continue };
            let row = Row::new(&n.id, prefix_for(n, 1, 0), n.label.clone(), 0.0, 0.0, SMALL, n.kind == Kind::Formula);
            let pre = if row.prefix.is_empty() { 0.0 } else { 30.0 };
            let rect = Rect { id: n.id.clone(), x, y, w: row.w + pre, h: row.size + 8.0 + row.extra() };
            held_regions.push(Region { rect, head: None, title: None, rows: vec![row], links: vec![] });
        }
        // A card dragged somewhere stays there, as the page does; the others are placed like regions.
        let mut held: Vec<Rect> = vec![];
        for n in g.nodes.iter().filter(|n| n.kind == Kind::Clip) {
            let (w, h) = n.clip().map_or((CLIP_MAX_W, CLIP_MAX_H), |c| c.card_size());
            match n.placed() {
                Some([x, y]) => held.push(Rect { id: n.id.clone(), x, y, w, h }),
                None => slots.push(Slot { key: n.id.clone(), at: order(&n.id), x0: 0.0, y0: 0.0, w, h, region: None }),
            }
        }
        let mut dia = None;
        if ids.is_empty() {
            self.node_at.clear();
        } else {
            let d = self.diagram(g, &ids, first);
            let at = ids.iter().map(|id| order(id)).min().expect("not empty");
            slots.push(Slot { key: DIAGRAM.into(), at, region: None, x0: d.x0, y0: d.y0, w: d.w, h: d.h });
            dia = Some(d);
        }
        if !loose.is_empty() {
            let r = loose_region(g, &loose);
            let at = loose.iter().map(|n| order(&n.id)).min().expect("not empty");
            slots.push(Slot { key: LOOSE.into(), at, x0: 0.0, y0: 0.0, w: r.rect.w, h: r.rect.h, region: Some(r) });
        }
        slots.sort_by_key(|s| s.at);
        self.region_at.retain(|k, _| slots.iter().any(|s| &s.key == k));
        self.box_at.retain(|k, _| slots.iter().any(|s| &s.key == k));

        // Remembered regions return to their place, pushed down if an earlier one has grown over them.
        let mut placed: Vec<Rect> = page.iter().cloned().chain(held.iter().cloned()).chain(held_regions.iter().map(|r| r.rect.clone())).collect();
        let mut origin: HashMap<String, (f64, f64)> = HashMap::new();
        for s in &slots {
            let mut bx = if let Some(&(x, y)) = self.region_at.get(&s.key) {
                let mut b = Rect { id: s.key.clone(), x: x + s.x0, y: y + s.y0, w: s.w, h: s.h };
                for _ in 0..60 {
                    let hit: Vec<&Rect> = placed.iter().filter(|o| overlaps(&b, o, GAP / 2.0 - 1.0)).collect();
                    if hit.is_empty() {
                        break;
                    }
                    b.y = hit.iter().map(|o| o.y + o.h).fold(f64::MIN, f64::max) + GAP;
                }
                b
            } else {
                Self::free_spot(&s.key, s.w, s.h, &placed)
            };
            bx.id.clone_from(&s.key);
            placed.push(bx.clone());
            self.box_at.insert(s.key.clone(), bx.clone());
            let at = (bx.x - s.x0, bx.y - s.y0);
            self.region_at.insert(s.key.clone(), at);
            origin.insert(s.key.clone(), at);
        }

        let mut out = Layout::default();
        for card in held {
            out.anchors.insert(card.id.clone(), card.clone());
            out.clips.push(card);
        }
        for r in held_regions {
            let (px, py) = (r.rect.x, r.rect.y);
            let anchor = match (&r.title, r.links.is_empty()) {
                (Some(t), false) => Rect { id: r.rect.id.clone(), x: px, y: py, w: t.w + t.x, h: TITLE },
                _ => r.rect.clone(),
            };
            out.anchors.insert(r.rect.id.clone(), anchor);
            for row in &r.rows {
                let pre = if row.prefix.is_empty() { 0.0 } else { 30.0 };
                out.anchors.insert(row.id.clone(), Rect { id: row.id.clone(), x: px + row.x, y: py + row.y, w: row.w + pre, h: row.size + 8.0 + row.extra() });
            }
            out.regions.push(r);
        }
        for s in slots {
            let (px, py) = origin[&s.key];
            if let Some(mut r) = s.region {
                r.rect.x = px;
                r.rect.y = py;
                let anchor = match (&r.title, r.links.is_empty()) {
                    (Some(t), false) => Rect { id: r.rect.id.clone(), x: px, y: py, w: t.w + t.x, h: TITLE },
                    _ => r.rect.clone(),
                };
                out.anchors.insert(r.rect.id.clone(), anchor);
                for row in &r.rows {
                    let pre = if row.prefix.is_empty() { 0.0 } else { 30.0 };
                    out.anchors.insert(row.id.clone(), Rect { id: row.id.clone(), x: px + row.x, y: py + row.y, w: row.w + pre, h: row.size + 8.0 });
                }
                out.regions.push(r);
            } else if s.key != DIAGRAM {
                let card = Rect { id: s.key.clone(), x: px, y: py, w: s.w, h: s.h };
                out.anchors.insert(s.key.clone(), card.clone());
                out.clips.push(card);
            } else if let Some(mut d) = dia.take() {
                let mut pinned = std::collections::HashSet::new();
                for b in &mut d.nodes {
                    b.x += px;
                    b.y += py;
                    if let Some([x, y]) = g.nodes.iter().find(|n| n.id == b.id).and_then(|n| n.placed()) {
                        b.x = x;
                        b.y = y;
                        pinned.insert(b.id.clone());
                    }
                }
                let frame = if pinned.is_empty() {
                    for (b, _) in &mut d.groups {
                        b.x += px;
                        b.y += py;
                    }
                    for e in &mut d.edges {
                        for p in &mut e.points {
                            p[0] += px;
                            p[1] += py;
                        }
                    }
                    Rect { id: DIAGRAM.into(), x: px + d.x0, y: py + d.y0, w: d.w, h: d.h }
                } else {
                    for (b, _) in &mut d.groups {
                        let members: Vec<&Rect> = d.nodes.iter().filter(|n| g.nodes.iter().any(|gn| gn.id == n.id && gn.group.as_ref() == Some(&b.id))).collect();
                        if let (Some(first), false) = (members.first(), members.is_empty()) {
                            let gx0 = members.iter().map(|m| m.x).fold(first.x, f64::min) - 24.0;
                            let gy0 = members.iter().map(|m| m.y).fold(first.y, f64::min) - 44.0;
                            let gx1 = members.iter().map(|m| m.x + m.w).fold(first.x + first.w, f64::max) + 24.0;
                            let gy1 = members.iter().map(|m| m.y + m.h).fold(first.y + first.h, f64::max) + 24.0;
                            b.x = gx0;
                            b.y = gy0;
                            b.w = gx1 - gx0;
                            b.h = gy1 - gy0;
                        } else {
                            b.x += px;
                            b.y += py;
                        }
                    }
                    for e in &mut d.edges {
                        if pinned.contains(&e.from) || pinned.contains(&e.to) {
                            let rest: Vec<Rect> = d.nodes.iter().filter(|b| b.id != e.from && b.id != e.to).cloned().collect();
                            if let (Some(a), Some(b)) = (d.nodes.iter().find(|n| n.id == e.from), d.nodes.iter().find(|n| n.id == e.to)) {
                                e.points = route(a, b, &rest);
                            }
                        } else {
                            for p in &mut e.points {
                                p[0] += px;
                                p[1] += py;
                            }
                        }
                    }
                    let (mut fx0, mut fy0, mut fx1, mut fy1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
                    for b in d.nodes.iter().chain(d.groups.iter().map(|(b, _)| b)) {
                        fx0 = fx0.min(b.x);
                        fy0 = fy0.min(b.y);
                        fx1 = fx1.max(b.x + b.w);
                        fy1 = fy1.max(b.y + b.h);
                    }
                    for p in d.edges.iter().flat_map(|e| e.points.iter()) {
                        fx0 = fx0.min(p[0]);
                        fy0 = fy0.min(p[1]);
                        fx1 = fx1.max(p[0]);
                        fy1 = fy1.max(p[1]);
                    }
                    Rect { id: DIAGRAM.into(), x: fx0, y: fy0, w: fx1 - fx0, h: fy1 - fy0 }
                };
                for b in &d.nodes {
                    out.anchors.insert(b.id.clone(), b.clone());
                }
                out.diagram = Some((frame, d));
            }
        }

        if let (Some(page), Some((page_w, _))) = (&page, g.underlay()) {
            for n in &pins {
                let [x, y, w, h] = n.at().expect("filtered above");
                out.anchors.insert(n.id.clone(), Rect { id: n.id.clone(), x, y, w, h });
                out.pins.push(Rect { id: n.id.clone(), x, y, w, h });
            }
            let host_y = |n: &Node| g.nodes.iter().find(|p| Some(&p.id) == n.parent.as_ref()).and_then(|p| p.at()).map_or(0.0, |a| a[1]);
            let mut notes = on_pins.clone();
            notes.sort_by(|a, b| host_y(a).total_cmp(&host_y(b)));
            let mut rows = vec![];
            let mut next = f64::NEG_INFINITY;
            for n in notes {
                let y = host_y(n).max(next);
                let row = Row::new(&n.id, prefix_for(n, 1, 0), n.label.clone(), page_w + 28.0, y, SMALL, n.kind == Kind::Formula);
                next = y + SMALL + 14.0 + row.extra();
                rows.push(row);
            }
            if !rows.is_empty() {
                for row in &rows {
                    out.anchors.insert(row.id.clone(), Rect { id: row.id.clone(), x: row.x, y: row.y, w: row.w + 30.0, h: row.size + 8.0 + row.extra() });
                }
                out.regions.push(Region { rect: Rect { id: MARGIN_REGION.into(), x: 0.0, y: 0.0, w: page.w, h: page.h }, head: None, title: None, rows, links: vec![] });
            }
        }

        let mut topic_routes: HashMap<String, Route> = HashMap::new();
        for r in &out.regions {
            for link in &r.links {
                let mut link = link.clone();
                for p in &mut link.points {
                    p[0] += r.rect.x;
                    p[1] += r.rect.y;
                }
                if let Some(b) = &mut link.label_box {
                    b.x += r.rect.x;
                    b.y += r.rect.y;
                }
                topic_routes.insert(format!("{}>{}", link.from, link.to), link);
            }
        }
        for e in &g.edges {
            let in_diagram = ids.contains(&e.from) && ids.contains(&e.to);
            if !in_diagram && out.anchors.contains_key(&e.from) && out.anchors.contains_key(&e.to) {
                out.links.push((e.from.clone(), e.to.clone(), topic_routes.get(&format!("{}>{}", e.from, e.to)).cloned()));
            }
        }

        let mut all: Vec<&Rect> = out.anchors.values().chain(out.regions.iter().map(|r| &r.rect)).collect();
        if let Some((frame, _)) = &out.diagram {
            all.push(frame);
        }
        if let Some(page) = &page {
            all.push(page);
        }
        // What was drawn by hand counts too, where it lies now: a board with only strokes on it is fitted, zoomed
        // and mapped around them, not around an empty corner.
        let mut boxes: Vec<Rect> = all.into_iter().cloned().collect();
        let drawn = g.annotations();
        if !drawn.is_empty() {
            let targets = if drawn.iter().any(|a| a.anchor.is_some()) { out.targets() } else { vec![] };
            for a in &drawn {
                let Some(points) = crate::compose::annotation_points(a, &out.clips, &targets) else { continue };
                let Some(first) = points.first() else { continue };
                let half = f64::from(a.look().width) / 2.0;
                let (mut x0, mut y0, mut x1, mut y1) = (first[0], first[1], first[0], first[1]);
                for p in &points {
                    (x0, y0, x1, y1) = (x0.min(p[0]), y0.min(p[1]), x1.max(p[0]), y1.max(p[1]));
                }
                boxes.push(Rect { id: String::new(), x: x0 - half, y: y0 - half, w: x1 - x0 + 2.0 * half, h: y1 - y0 + 2.0 * half });
            }
        }
        out.bounds = if boxes.is_empty() {
            Bounds { x0: 0.0, y0: 0.0, x1: 1.0, y1: 1.0 }
        } else {
            Bounds {
                x0: boxes.iter().map(|b| b.x).fold(f64::MAX, f64::min),
                y0: boxes.iter().map(|b| b.y).fold(f64::MAX, f64::min),
                x1: boxes.iter().map(|b| b.x + b.w).fold(f64::MIN, f64::max),
                y1: boxes.iter().map(|b| b.y + b.h).fold(f64::MIN, f64::max),
            }
        };
        out
    }
}

#[cfg(test)]
mod wrap_tests {
    use super::*;

    #[test]
    fn text_breaks_where_its_script_allows() {
        assert_eq!(wrap("短信验证", 16.0, 200.0), ["短信验证"]);
        assert_eq!(wrap("用户输入抖音账号", 16.0, 70.0), ["用户输入", "抖音账号"]);
        assert_eq!(wrap("用户输入，抖音账号", 16.0, 80.0), ["用户输入，", "抖音账号"]);
        // A closing mark never starts a line: it goes down with the character before it.
        assert_eq!(wrap("用户输入，抖音账号", 16.0, 70.0), ["用户输", "入，抖音", "账号"]);
        assert_eq!(wrap("forwards every request", 16.0, 90.0), ["forwards", "every", "request"]);
        assert_eq!(wrap("ログインして確認", 16.0, 70.0), ["ログイン", "して確認"]);
        // Korean is as wide as Chinese, and breaks at its spaces.
        assert_eq!(text_width("회의", 16.0), 32.0);
        assert_eq!(wrap("회의를 시작하겠습니다", 16.0, 100.0), ["회의를", "시작하겠습니다"]);
        assert_eq!(wrap("план выпуска версии", 16.0, 90.0), ["план", "выпуска", "версии"]);
    }

    #[test]
    fn a_long_item_takes_more_lines_and_the_next_one_moves_down() {
        let mut g = Graph::default();
        g.apply(&crate::graph::parse_ops("T 「登录流程」\nL 「登录流程」 「用户输入抖音账号并完成短信验证后跳转到首页继续浏览推荐内容」\nL 「登录流程」 「短信验证」"));
        let l = StableLayout::default().layout(&g, &mut crate::sugiyama::first_diagram);
        let rows = &l.regions[0].rows;
        assert!(rows[0].lines.len() >= 2 && rows[0].w <= ROW_MAX, "{:?}", rows[0].lines);
        assert_eq!(rows[0].lines.concat(), rows[0].text);
        assert!(rows[1].y >= rows[0].y + rows[0].size + rows[0].extra(), "the next item clears the long one");
        let targets = l.targets();
        let long = targets.iter().find(|t| t.id == rows[0].id).unwrap();
        assert!(long.h > rows[0].size + 8.0, "a click anywhere on it finds it");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::parse_ops;

    /// Two columns side by side, as kept; a long formula under the left one, for a while, pushes the right one down,
    /// clear of it. Replayed with the kept places put back before each step, the right one goes back up once the
    /// formula is gone, and the last step is laid out as the board as kept is.
    #[test]
    fn a_column_pushed_down_returns_to_its_kept_place() {
        let mut kept = StableLayout::default();
        kept.restore(&json!({ "regionAt": [["n1", { "x": 0.0, "y": 0.0 }], ["n4", { "x": 400.0, "y": 0.0 }]] }));
        let mut g = Graph::default();
        g.apply(&parse_ops("T 「Reminders」\nL n1 「Check tyres」\nL n1 「Fill bottles」\nT 「Lunch」\nL n4 「Noodles in town」"));
        let mut long = g.clone();
        long.apply(&parse_ops("F n1 「1 + 2 + 3 + 4 + 5 + 6 + 7 + 8 + 9 + 10 + 11 + 12 + 13 + 14 + 15 = \\boxed{120}」"));
        let mut last = g.clone();
        last.apply(&parse_ops("F n5 「2 \\times 20 = \\boxed{40}」"));
        let place = |l: &Layout, id: &str| l.regions.iter().find(|r| r.rect.id == id).map(|r| r.rect.clone()).expect("a column");
        let at = |r: &Rect| (r.x, r.y, r.w, r.h);
        let mut as_kept = StableLayout::default();
        as_kept.restore(&kept.snapshot());
        let want = as_kept.layout(&last, &mut crate::sugiyama::first_diagram);
        let mut replay = StableLayout::default();
        let laid: Vec<Layout> = [&g, &long, &g, &last]
            .into_iter()
            .map(|g| {
                replay.return_to(&kept);
                replay.layout(g, &mut crate::sugiyama::first_diagram)
            })
            .collect();
        let (left, right) = (place(&laid[1], "n1"), place(&laid[1], "n4"));
        assert!(!overlaps(&left, &right, 0.0) && right.y > place(&want, "n4").y, "the formula's step: {left:?} {right:?}");
        assert_eq!(at(&place(&laid[0], "n4")), at(&place(&laid[2], "n4")), "back up once the formula is gone");
        for id in ["n1", "n4"] {
            assert_eq!(at(&place(&laid[3], id)), at(&place(&want, id)), "{id}: as the board as kept");
        }
    }

    /// A group shows round a topic and in a diagram, and on nothing else: five lines of plain text grouped show no
    /// change, so the circle card offers One topic for them instead.
    #[test]
    fn a_group_shows_only_round_a_topic_or_in_a_diagram() {
        let mut g = Graph::default();
        g.apply(&parse_ops("T 「沿途提醒」\nL n1 「出门检查胎压」\nL n1 「水壶装满」\nE 「前端」 -> 「后端」\nQ 「几点出发？」\nK n2 「带上充电宝」"));
        let id = |label: &str| g.nodes.iter().find(|n| n.label == label).map(|n| n.id.clone()).unwrap_or_default();
        let shows = |label: &str| group_shows(&g, &id(label));
        assert!(shows("沿途提醒"), "a topic");
        assert!(!shows("出门检查胎压") && !shows("水壶装满"), "lines of text under it");
        assert!(shows("前端") && shows("后端"), "boxes of a diagram");
        assert!(!shows("几点出发？"), "a question");
        assert!(!shows("带上充电宝"), "a note");
        assert!(!group_shows(&g, "n99"), "gone");
    }

    /// A formula the board writes by hand (crate::formula) is measured as written; its label stays as typed, and
    /// one it does not read is measured as typed, as before.
    #[test]
    fn a_handwritten_formula_is_measured_as_it_is_written() {
        let mut g = Graph::default();
        g.apply(&parse_ops("T 「账」\nF n1 「$30 \\times 2 = 60$」\nF n1 「\\frac{1}{2}」"));
        let region = topic_region(&g, &g.nodes[0]);
        let rows: Vec<(&str, f64, f64)> = region.rows.iter().map(|r| (r.text.as_str(), r.w, text_width(&r.text, r.size))).collect();
        assert_eq!(rows.iter().map(|r| r.0).collect::<Vec<_>>(), ["30 × 2 = 60", "\\frac{1}{2}"]);
        assert!(rows.iter().all(|r| r.1 == r.2), "{rows:?}");
        assert!(g.nodes.iter().any(|n| n.label == "$30 \\times 2 = 60$"), "the label as typed");
    }

    #[test]
    fn a_status_is_shown_in_front_of_the_words_and_an_opinion_with_its_owner() {
        let mut g = Graph::default();
        g.apply(&parse_ops("T 「渠道」\nL n1 「线下展会」\nL n1 「小宁周五发公告」\nL n1 「备选：电商」"));
        let set = |g: &mut Graph, i: usize, key: &str, value: &str| {
            g.nodes[i].extra.insert(key.into(), json!(value));
        };
        set(&mut g, 1, "status", "备选");
        set(&mut g, 1, "by", "C");
        set(&mut g, 2, "status", "待办");
        set(&mut g, 3, "by", "B");
        let region = topic_region(&g, &g.nodes[0]);
        let texts: Vec<&str> = region.rows.iter().map(|row| row.text.as_str()).collect();
        assert_eq!(texts, ["说话人 C · 备选：线下展会", "小宁周五发公告", "说话人 B · 备选：电商"], "a plain action shows no status; one still in the label shows as it is; a speaker without a name reads as one");
    }

    #[test]
    fn a_narrow_overview_packs_the_topics_without_losing_any_rows() {
        let mut g = Graph::default();
        for i in 0..4 {
            let topic = format!("议题{i}");
            let text = format!("{topic}需要独立查看并完整保留这些内容");
            g.apply(&parse_ops(&format!("T 「{topic}」\nL 「{topic}」 「{text}」")));
        }
        let mut original = StableLayout::default();
        let layout = original.layout(&g, &mut crate::sugiyama::first_diagram);
        let mut packed = StableLayout::compact_outline(&g, &layout, 460.0, 800.0).expect("an outline can fit more legibly");
        let fitted = packed.layout(&g, &mut crate::sugiyama::first_diagram);
        assert_eq!(fitted.anchors.len(), layout.anchors.len());
        assert!(fitted.bounds.x1 - fitted.bounds.x0 < layout.bounds.x1 - layout.bounds.x0);
        for (i, region) in fitted.regions.iter().enumerate() {
            assert!(fitted.regions[..i].iter().all(|other| !overlaps(&region.rect, &other.rect, 0.0)));
        }
    }

    #[test]
    fn clicks_find_titles_rows_and_boxes_but_not_empty_column_space() {
        let mut g = Graph::default();
        g.apply(&parse_ops("T 「待办」\nL 「待办」 「压测」\nE 「甲」 -> 「乙」"));
        let l = StableLayout::default().layout(&g, &mut crate::sugiyama::first_diagram);
        let targets = l.targets();
        let id = |label: &str| g.nodes.iter().find(|n| n.label == label).unwrap().id.clone();
        for label in ["待办", "压测", "甲", "乙"] {
            let want = id(label);
            let b = targets.iter().find(|t| t.id == want).unwrap_or_else(|| panic!("{label} has no target"));
            let hit = target_at(&targets, b.x + b.w / 2.0, b.y + b.h / 2.0).unwrap();
            assert_eq!(hit.id, want, "{label}");
        }
        let column = l.regions.iter().find(|r| r.head.is_some()).unwrap();
        assert!(target_at(&targets, column.rect.x + column.rect.w - 1.0, column.rect.y + column.rect.h - 1.0).is_none());
    }
}

#[cfg(test)]
mod clip_tests {
    use super::*;
    use crate::graph::Clip;

    #[test]
    fn a_clip_is_a_card_of_its_own_beside_the_page_and_the_model_reads_its_text() {
        let mut g = Graph::default();
        g.extra.insert("underlay".into(), json!({ "w": 800.0, "h": 1000.0, "no": 3 }));
        let clip = Clip { src: "p3.jpg".into(), pw: 800.0, ph: 1000.0, x: 100.0, y: 200.0, w: 400.0, h: 100.0 };
        let id = g.add_clip("Table 1", "Table 1 Beak length 13.67", &clip);
        g.apply(&crate::graph::parse_ops(&format!("T 「喙的大小」\nE {id} 「喙的大小」")));
        let l = StableLayout::default().layout(&g, &mut crate::sugiyama::first_diagram);
        let card = l.clips.iter().find(|c| c.id == id).expect("the clip is laid out");
        assert_eq!((card.w, card.h), clip.card_size());
        assert!((card.w - 360.0).abs() < 1e-9 && (card.h - 90.0).abs() < 1e-9, "scaled to the card's width, keeping its shape");
        let page = Rect { id: String::new(), x: 0.0, y: 0.0, w: 800.0 + PAGE_MARGIN, h: 1000.0 };
        assert!(!overlaps(card, &page, 0.0), "the card stays off the page: {card:?}");
        assert!(l.targets().iter().any(|t| t.id == id), "a click finds it");
        assert!(l.links.iter().any(|(a, b, _)| a == &id || b == &id), "a line can reach it");
        let told = g.describe();
        assert!(told.contains(&format!("{id} [摘录] Table 1 Beak length 13.67")), "{told}");
    }

    #[test]
    fn a_clip_takes_the_words_printed_inside_its_box() {
        let g: Graph = serde_json::from_value(json!({ "nodes": [
            { "id": "n1", "label": "Beak length …", "kind": "region", "at": { "x": 0, "y": 0, "w": 400, "h": 40 }, "rows": [
                { "y": 0, "h": 16, "segs": [{ "t": "Beak", "x": 0, "w": 40 }, { "t": "length", "x": 50, "w": 60 }, { "t": "13.67", "x": 300, "w": 50 }] },
                { "y": 20, "h": 16, "segs": [{ "t": "Beak", "x": 0, "w": 40 }, { "t": "depth", "x": 50, "w": 50 }] }
            ] },
            { "id": "n2", "label": "Table entries are means", "kind": "region", "at": { "x": 0, "y": 100, "w": 300, "h": 16 } },
            { "id": "n3", "label": "Elsewhere", "kind": "region", "at": { "x": 0, "y": 500, "w": 300, "h": 16 } }
        ] })).unwrap();
        let clip = |x, y, w, h| Clip { src: String::new(), pw: 800.0, ph: 1000.0, x, y, w, h };
        assert_eq!(g.text_in(&clip(0.0, 0.0, 120.0, 40.0)), "Beak length\nBeak depth", "only the words inside, line by line");
        assert_eq!(g.text_in(&clip(0.0, 10.0, 400.0, 120.0)), "Beak depth\nTable entries are means", "a block without lines comes whole");
        assert_eq!(g.text_in(&clip(600.0, 600.0, 50.0, 50.0)), "");
    }

    #[test]
    fn hand_marks_stay_on_their_clip_and_go_with_it() {
        use crate::graph::Annotation;
        let mut g = Graph::default();
        g.extra.insert("underlay".into(), json!({ "w": 800.0, "h": 1000.0 }));
        let clip = Clip { src: "p.jpg".into(), pw: 800.0, ph: 1000.0, x: 0.0, y: 0.0, w: 400.0, h: 200.0 };
        let id = g.add_clip("Fig. 3", "", &clip);
        g.annotate(Annotation { tool: "green".into(), on: Some(id.clone()), points: vec![[0.1, 0.5], [0.9, 0.5]], anchor: None, ..Default::default() });
        g.annotate(Annotation { tool: "pen".into(), on: None, points: vec![[100.0, 100.0], [200.0, 120.0]], anchor: None, ..Default::default() });
        let l = StableLayout::default().layout(&g, &mut crate::sugiyama::first_diagram);
        let card = l.clips[0].clone();
        let mut glyphs = crate::glyphs::Glyphs::from_checkout(std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))).unwrap();
        let (pieces, _) = crate::compose::compose(&g, &l, &mut glyphs);
        let green = pieces.iter().find(|p| p.seed == "a0|green").expect("the highlighter is drawn");
        let first = green.lines[0].points[0];
        assert!((f64::from(first[0]) - (card.x + 0.1 * card.w)).abs() < 0.01 && (f64::from(first[1]) - (card.y + 0.5 * card.h)).abs() < 0.01, "on the card wherever it is: {first:?} {card:?}");
        assert!(green.lines[0].flat && green.lines[0].style.under, "a highlighter, under the ink");
        let pen = pieces.iter().find(|p| p.seed == "a1|pen").expect("the pen is drawn");
        assert!(!pen.lines[0].flat && pen.lines[0].points[0] == [100.0, 100.0], "the pen stays where it was drawn on the page");
        g.apply(&crate::graph::parse_ops(&format!("D {id}")));
        assert_eq!(g.annotations().len(), 1, "the clip's mark went with it, the page's stays");
        assert_eq!(g.annotations()[0].tool, "pen");
    }

    fn paper() -> Graph {
        serde_json::from_value(json!({ "underlay": { "w": 800.0, "h": 1000.0 }, "nextNode": 3, "nodes": [
            { "id": "n1", "label": "Table 2: Ablation", "kind": "region", "at": { "x": 100, "y": 100, "w": 400, "h": 60 }, "rows": [
                { "y": 100, "h": 16, "segs": [{ "t": "Table", "x": 100, "w": 50 }, { "t": "2", "x": 160, "w": 10 }] },
                { "y": 120, "h": 16, "segs": [{ "t": "residual", "x": 100, "w": 80 }, { "t": "76.1", "x": 300, "w": 40 }] },
                { "y": 140, "h": 16, "segs": [{ "t": "plain", "x": 100, "w": 60 }, { "t": "72.0", "x": 300, "w": 40 }] }
            ] },
            { "id": "n2", "label": "Removing the residual path", "kind": "region", "at": { "x": 100, "y": 300, "w": 400, "h": 20 } }
        ] }))
        .unwrap()
    }

    #[test]
    fn the_model_cuts_a_block_or_the_lines_it_quotes() {
        let mut g = paper();
        g.apply(&crate::graph::parse_ops("C n1\nC n1 「residual」\nC n1\nC n2 「anything」"));
        let clips: Vec<(String, Clip)> = g.nodes.iter().filter_map(|n| Some((n.label.clone(), n.clip()?))).collect();
        assert_eq!(clips.len(), 3, "the same cut twice is one clip: {clips:?}");
        let (whole, line, old) = (&clips[0].1, &clips[1].1, &clips[2].1);
        assert!(whole.src.is_empty() && (whole.pw, whole.ph) == (800.0, 1000.0), "the page under the board");
        assert_eq!((whole.x, whole.y, whole.w, whole.h), (96.0, 96.0, 408.0, 68.0), "the block and a little room");
        assert_eq!((line.y, line.h), (116.0, 24.0), "only the quoted line: {line:?}");
        assert_eq!(clips[1].0, "residual");
        assert_eq!(g.nodes.iter().find(|n| n.label == "residual").unwrap().extra["text"], "residual 76.1");
        assert_eq!((old.y, old.h), (296.0, 28.0), "a block without its lines is cut whole");
        let mut flat = paper();
        flat.apply(&crate::graph::parse_ops("T 「Ablation」\nC 「Ablation」"));
        assert!(flat.nodes.iter().all(|n| n.kind != Kind::Clip), "only imported text is cut");
    }

    #[test]
    fn a_local_model_may_cut_only_where_there_is_imported_text() {
        let with = crate::graph::grammar(&paper(), 8, true);
        assert!(with.contains("| d | c\n") && with.contains("c ::= \"C \" ref (\" \" quote)?"), "{with}");
        let without = crate::graph::grammar(&Graph::default(), 8, true);
        assert!(!without.contains("c ::="), "{without}");
    }

    #[test]
    fn the_model_is_told_what_was_drawn_by_hand_and_notes_on_a_clip_are_shown() {
        use crate::graph::Annotation;
        let mut g = paper();
        g.annotate(Annotation { tool: "green".into(), on: None, points: vec![[110.0, 128.0], [200.0, 128.0]], anchor: None, ..Default::default() });
        g.apply(&crate::graph::parse_ops("C n2\nK n3 「worth a rerun」"));
        g.annotate(Annotation { tool: "pen".into(), on: Some("n3".into()), points: vec![[0.1, 0.5], [0.9, 0.5]], anchor: None, ..Default::default() });
        let told = g.describe();
        assert!(told.contains("n1 [原文] Table 2: Ablation（手动绿色高亮）"), "{told}");
        assert!(told.contains("n3 [摘录] Removing the residual path（手写红笔）"), "{told}");
        assert!(!told.contains("n2 [原文] Removing the residual path（"), "the page's mark is not on the other block: {told}");
        let l = StableLayout::default().layout(&g, &mut crate::sugiyama::first_diagram);
        let note = g.nodes.iter().find(|n| n.label == "worth a rerun").unwrap();
        assert!(l.regions.iter().any(|r| r.rows.iter().any(|row| row.id == note.id)), "a note on a clip is written somewhere");
    }

    #[test]
    fn a_dragged_card_stays_where_it_was_put_and_only_it_moves() {
        let mut g = Graph::default();
        g.extra.insert("underlay".into(), json!({ "w": 800.0, "h": 1000.0 }));
        let clip = Clip { src: "p.jpg".into(), pw: 800.0, ph: 1000.0, x: 0.0, y: 0.0, w: 400.0, h: 100.0 };
        let a = g.add_clip("a", "", &clip);
        let b = g.add_clip("b", "", &clip);
        let mut board = StableLayout::default();
        let before = board.layout(&g, &mut crate::sugiyama::first_diagram);
        let b_before = before.clips.iter().find(|c| c.id == b).unwrap().clone();
        g.place(&a, 40.5, 1200.2);
        let after = board.layout(&g, &mut crate::sugiyama::first_diagram);
        let card = after.clips.iter().find(|c| c.id == a).unwrap();
        assert_eq!((card.x, card.y), (41.0, 1200.0), "where it was dropped, rounded");
        let other = after.clips.iter().find(|c| c.id == b).unwrap();
        assert_eq!((other.x, other.y), (b_before.x, b_before.y), "the other card stays put");
        assert_eq!(after.anchors[&a].y, 1200.0, "lines go to where it is now");
        g.apply(&crate::graph::parse_ops("T 「Topic」"));
        let again = board.layout(&g, &mut crate::sugiyama::first_diagram);
        let topic = &again.regions[0].rect;
        assert!(!overlaps(topic, card, 0.0), "new things go around it: {topic:?}");
    }

    #[test]
    fn a_card_brought_from_the_inbox_lands_where_dropped_with_its_marks_and_drawing() {
        use crate::graph::Annotation;
        let mut from = Graph::default();
        let clip = Clip { src: "p.jpg".into(), pw: 800.0, ph: 1000.0, x: 100.0, y: 100.0, w: 400.0, h: 100.0 };
        let id = from.add_clip("Table 4", "Batch-8 41ms", &clip);
        from.apply(&crate::graph::parse_ops(&format!("M {id} 星标")));
        from.annotate(Annotation { tool: "pen".into(), on: Some(id.clone()), points: vec![[0.1, 0.5], [0.9, 0.5]], anchor: None, ..Default::default() });
        from.annotate(Annotation { tool: "yellow".into(), on: None, points: vec![[0.0, 0.0], [10.0, 0.0]], anchor: None, ..Default::default() });
        let drawn = from.drawn_on(&id);
        assert_eq!(drawn.len(), 1, "only what is on the card goes with it");
        let marks = from.nodes.iter().find(|n| n.id == id).unwrap().marks.clone();
        let mut to = Graph::default();
        to.apply(&crate::graph::parse_ops("T 「Plan」"));
        let kept = Clip { src: "asset:card.png".into(), pw: 400.0, ph: 100.0, x: 0.0, y: 0.0, w: 400.0, h: 100.0 };
        let new = to.add_card("Table 4", "Batch-8 41ms", &kept, &marks, &drawn, [500.0, 300.0]);
        let node = to.nodes.iter().find(|n| n.id == new).unwrap();
        assert_eq!((node.marks.clone(), node.placed()), (vec!["星标".to_string()], Some([500.0, 300.0])));
        assert_eq!(to.drawn_on(&new).len(), 1, "the drawing is on the new card");
        let l = StableLayout::default().layout(&to, &mut crate::sugiyama::first_diagram);
        let card = l.clips.iter().find(|c| c.id == new).unwrap();
        assert_eq!((card.x, card.y, card.w, card.h), (500.0, 300.0, 360.0, 90.0));
    }

    #[test]
    fn what_a_hand_drew_counts_in_the_boards_extent() {
        use crate::graph::Annotation;
        let mut g = Graph::default();
        assert_eq!(StableLayout::default().layout(&g, &mut crate::sugiyama::first_diagram).bounds.x1, 1.0, "an empty board");
        // Only strokes, far from the corner: the board is where they are, with half a pen's width around them.
        g.annotate(Annotation { tool: "pen".into(), points: vec![[500.0, 800.0], [700.0, 820.0]], ..Default::default() });
        g.annotate(Annotation { tool: "yellow".into(), points: vec![[600.0, 900.0], [650.0, 900.0]], ..Default::default() });
        let b = StableLayout::default().layout(&g, &mut crate::sugiyama::first_diagram).bounds;
        let near = |a: f64, b: f64| (a - b).abs() < 1e-4;
        assert!(near(b.x0, 498.7) && near(b.y0, 798.7) && near(b.x1, 701.3) && near(b.y1, 908.0), "{b:?}");
        // Beside things laid out, a stroke out past them widens it.
        g.apply(&crate::graph::parse_ops("T 「Plan」"));
        let b = StableLayout::default().layout(&g, &mut crate::sugiyama::first_diagram).bounds;
        assert!(b.x0 < 100.0 && b.y1 == 908.0, "{b:?}");
    }

    #[test]
    fn erasing_takes_only_the_marks_named() {
        use crate::graph::Annotation;
        let mut g = Graph::default();
        for tool in ["yellow", "pen", "green"] {
            g.annotate(Annotation { tool: tool.into(), on: None, points: vec![[0.0, 0.0], [10.0, 0.0]], anchor: None, ..Default::default() });
        }
        g.erase(&[0, 2]);
        assert_eq!(g.annotations().iter().map(|a| a.tool.as_str()).collect::<Vec<_>>(), ["pen"]);
        g.erase(&[0]);
        assert!(g.annotations().is_empty() && !g.extra.contains_key("annotations"), "nothing left, nothing kept");
    }

    #[test]
    fn a_document_card_shows_its_first_page_and_names_what_it_opens() {
        let mut g = Graph::default();
        g.apply(&crate::graph::parse_ops("T 「Plan」"));
        let page = Clip { src: "asset:p1.jpg".into(), pw: 612.0, ph: 792.0, x: 0.0, y: 0.0, w: 612.0, h: 792.0 };
        g.add_document_card("Serving latency", &page, "d1");
        let card = g.nodes.iter().find(|n| n.kind == Kind::Clip).unwrap();
        assert_eq!((card.label.as_str(), card.opens()), ("Serving latency", Some("d1")));
        let l = StableLayout::default().layout(&g, &mut crate::sugiyama::first_diagram);
        let laid = l.clips.iter().find(|c| c.id == card.id).unwrap();
        assert!((laid.h - CLIP_MAX_H).abs() < 1e-9 && laid.w < laid.h, "a whole page, upright, as tall as a card goes: {laid:?}");
    }

    #[test]
    fn a_small_clip_is_enlarged_at_most_twice() {
        let clip = Clip { src: String::new(), pw: 800.0, ph: 1000.0, x: 0.0, y: 0.0, w: 40.0, h: 20.0 };
        assert_eq!(clip.card_size(), (80.0, 40.0));
    }

    #[test]
    fn placed_topic_stays_at_dropped_position() {
        let mut g = Graph::default();
        g.apply(&crate::graph::parse_ops("T 「Alpha」\n- 「One」\nT 「Beta」"));
        let alpha = g.nodes.iter().find(|n| n.label == "Alpha").unwrap().id.clone();
        g.place(&alpha, 640.0, 420.0);
        let l = StableLayout::default().layout(&g, &mut crate::sugiyama::first_diagram);
        let r = l.regions.iter().find(|r| r.rect.id == alpha).expect("alpha region");
        assert_eq!((r.rect.x, r.rect.y), (640.0, 420.0));
        let beta = g.nodes.iter().find(|n| n.label == "Beta").unwrap().id.clone();
        let rb = l.regions.iter().find(|r| r.rect.id == beta).expect("beta region");
        assert!(!overlaps(&r.rect, &rb.rect, 0.0), "other region avoids placed topic");
    }

    #[test]
    fn placed_loose_note_breaks_out_to_dropped_position() {
        let mut g = Graph::default();
        let first_node: Node = serde_json::from_value(serde_json::json!({ "id": "n1", "kind": "note", "label": "First" })).unwrap();
        let moved_node: Node = serde_json::from_value(serde_json::json!({ "id": "n2", "kind": "note", "label": "Moved" })).unwrap();
        g.nodes.push(first_node);
        g.nodes.push(moved_node);
        g.place("n2", 720.0, 510.0);
        let l = StableLayout::default().layout(&g, &mut crate::sugiyama::first_diagram);
        let anchor = l.anchors.get("n2").expect("moved anchor");
        assert_eq!((anchor.x, anchor.y), (720.0, 510.0));
        assert!(l.regions.iter().any(|r| r.rect.id == "n2"), "standalone region for moved note");
        assert!(l.anchors.contains_key("n1"), "other loose note remains laid out");
    }

    #[test]
    fn placed_diagram_node_moves_and_reroutes_edge() {
        let mut g = Graph::default();
        g.apply(&crate::graph::parse_ops("B 「Client」\nB 「Server」\nE Client -> Server"));
        let srv = g.nodes.iter().find(|n| n.label == "Server").unwrap().id.clone();
        let cli = g.nodes.iter().find(|n| n.label == "Client").unwrap().id.clone();
        let before = StableLayout::default().layout(&g, &mut crate::sugiyama::first_diagram);
        let (_, bd) = before.diagram.as_ref().unwrap();
        let before_end = *bd.edges[0].points.last().unwrap();
        g.place(&srv, 900.0, 350.0);
        let after = StableLayout::default().layout(&g, &mut crate::sugiyama::first_diagram);
        let (_, ad) = after.diagram.as_ref().unwrap();
        let moved = ad.nodes.iter().find(|n| n.id == srv).unwrap();
        assert_eq!((moved.x, moved.y), (900.0, 350.0));
        let after_end = *ad.edges[0].points.last().unwrap();
        assert!(after_end != before_end && after_end[0] >= 899.0, "edge rerouted to moved node: {before_end:?} -> {after_end:?}");
        assert!(after.anchors.contains_key(&cli));
    }
}
