//! The board's state and the model's operations, ported from src/engine/{graph,ops,prompt,lang}.ts.
//! Pencil drafts are left out, as free editing is gone. Tests hold this to the TypeScript engine's output on real recorded model replies; frozen in fixtures/goldens.json.

use crate::spans::{locate, RegionRow, Span, Unit};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::collections::HashSet;
use std::ops::{Deref, DerefMut};

const MARKS: [&str; 5] = ["划掉", "圈出", "下划线", "星标", "高亮"];
/// The most of an imported block's text the model is shown.
const REGION_TEXT: usize = 3000;
use crate::icons::ICONS;
/// The most of a caption a mark keeps: a few words in the mark's ink beside it.
const CAPTION_MAX: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Node,
    Topic,
    Item,
    Question,
    Formula,
    Note,
    /// A block of an imported page, fixed in place. The page image shows it, so only marks are drawn.
    Region,
    /// Part of an imported page cut out by hand: a card showing that part of the picture, with the text in it.
    Clip,
}

impl Kind {
    fn tag(self, english: bool) -> &'static str {
        match (self, english) {
            (Self::Node | Self::Item, _) => "",
            (Self::Topic, false) => "[话题] ",
            (Self::Question, false) => "[问题] ",
            (Self::Formula, false) => "[公式] ",
            (Self::Note, false) => "[备注] ",
            (Self::Region, false) => "[原文] ",
            (Self::Clip, false) => "[摘录] ",
            (Self::Topic, true) => "[topic] ",
            (Self::Question, true) => "[question] ",
            (Self::Formula, true) => "[formula] ",
            (Self::Note, true) => "[note] ",
            (Self::Region, true) => "[source] ",
            (Self::Clip, true) => "[clip] ",
        }
    }
}

/// What an outline point is apart from its words, as a rewrite writes it in front of them ("备选：园区",
/// "Option: Business park"). It is kept apart from the label, in `extra["status"]`, so the point is still the
/// same point, matched by its words, when a rewrite adds, changes or drops its status.
pub const STATUSES: [&str; 15] = [
    "建议", "备选", "异议", "倾向", "结论", "事实", "待办",
    "Proposal", "Option", "Objection", "Preference", "Decided", "Decision", "Fact", "Action",
];
/// Statuses that only say a point is a plain fact or action, which every point is unless marked otherwise: kept,
/// but not shown.
const PLAIN_STATUSES: [&str; 4] = ["事实", "待办", "Fact", "Action"];
/// Statuses that are one person's view, shown with who holds it.
pub const OPINIONS: [&str; 8] = ["建议", "备选", "异议", "倾向", "Proposal", "Option", "Objection", "Preference"];

/// A label's status, if it opens with one, and the words after it: `("备选", "园区")` for "备选：园区".
pub fn split_status(label: &str) -> (Option<&'static str>, &str) {
    let text = label.trim_start();
    for status in STATUSES {
        let Some(rest) = text.strip_prefix(status) else { continue };
        if let Some(rest) = rest.strip_prefix(['：', ':']) {
            let rest = rest.trim_start();
            if !rest.is_empty() {
                return (Some(status), rest);
            }
        }
    }
    (None, label)
}

/// The status kept on a node, or one still written in front of its label, as a line-by-line turn writes it.
pub fn status_of_node(node: &NodeData) -> Option<&str> {
    node.extra.get("status").and_then(Value::as_str).or_else(|| split_status(&node.label).0)
}

/// A node's label as the board shows it: with its status in front, unless the status only says it is a fact or
/// an action.
pub fn shown_label(node: &NodeData) -> std::borrow::Cow<'_, str> {
    match node.extra.get("status").and_then(Value::as_str) {
        Some(status) if !PLAIN_STATUSES.contains(&status) => {
            let gap = if status.is_ascii() { ": " } else { "：" };
            std::borrow::Cow::Owned(format!("{status}{gap}{}", node.label))
        }
        _ => std::borrow::Cow::Borrowed(node.label.as_str()),
    }
}

fn ink() -> String {
    "ink".into()
}

fn one() -> u32 {
    1
}

// Meeting files are shared with the older app. `extra` carries every field this code does not
// model (speaker attribution, imported text, future additions), so a save never loses them.
/// A value that remembers the order of its JSON fields. The older app compares nodes by their exact
/// text, so a node written back with its fields rearranged would look edited and break its replay.
#[derive(Clone, Debug)]
pub struct Ordered<T> {
    value: T,
    order: Vec<String>,
}

impl<T> Ordered<T> {
    pub fn new(value: T) -> Self {
        Self { value, order: vec![] }
    }
}

impl<T> Deref for Ordered<T> {
    type Target = T;

    fn deref(&self) -> &T {
        &self.value
    }
}

impl<T> DerefMut for Ordered<T> {
    fn deref_mut(&mut self) -> &mut T {
        &mut self.value
    }
}

/// Field order is how the value is written, not what it is.
impl<T: PartialEq> PartialEq for Ordered<T> {
    fn eq(&self, other: &Self) -> bool {
        self.value == other.value
    }
}

impl<T: Serialize> Serialize for Ordered<T> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let Value::Object(mut fields) = serde_json::to_value(&self.value).map_err(serde::ser::Error::custom)? else {
            return Err(serde::ser::Error::custom("expected an object"));
        };
        let mut out = Map::new();
        for key in &self.order {
            if let Some(v) = fields.shift_remove(key) {
                out.insert(key.clone(), v);
            }
        }
        // Fields that are new to this value go last.
        out.extend(fields);
        out.serialize(serializer)
    }
}

impl<'de, T: DeserializeOwned> Deserialize<'de> for Ordered<T> {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let fields = Map::<String, Value>::deserialize(deserializer)?;
        let order = fields.keys().cloned().collect();
        let value = serde_json::from_value(Value::Object(fields)).map_err(serde::de::Error::custom)?;
        Ok(Self { value, order })
    }
}

pub type Node = Ordered<NodeData>;
pub type Edge = Ordered<EdgeData>;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NodeData {
    pub id: String,
    pub label: String,
    #[serde(default)]
    pub aliases: Vec<String>,
    pub kind: Kind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    #[serde(default)]
    pub marks: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(default = "ink")]
    pub ink: String,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EdgeData {
    pub from: String,
    pub to: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default = "ink")]
    pub ink: String,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Group {
    pub id: String,
    pub label: String,
}

/// One thing a change did to the board, for a preview to say before it is made ([`Graph::changes_from`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    Renamed { from: String, to: String },
    Added { kind: Kind, label: String, under: Option<String> },
    Removed { label: String },
    Marked { label: String, mark: String },
    Unmarked { label: String, mark: String },
    Grouped { label: String, group: String },
    Icon { label: String, icon: String },
    Alias { label: String, alias: String },
    Moved { label: String, under: Option<String> },
}

/// Why things could not be put under one topic ([`Graph::join_topic`]); the id is the one that stood in the way.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum JoinRefused {
    /// The topic needs a name.
    NoTitle,
    /// Fewer than two things of their own were chosen (one inside another goes with it).
    TooFew,
    /// What was chosen changed since it was chosen.
    Changed,
    /// It is no longer on the board.
    Gone(String),
    /// A box of a diagram: its place is in the diagram.
    Diagram(String),
    /// A page's block, a clip, a question, a note or a formula: not something a topic holds as a point.
    Unsupported(String),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Graph {
    #[serde(default)]
    pub nodes: Vec<Node>,
    #[serde(default)]
    pub edges: Vec<Edge>,
    #[serde(default)]
    pub groups: Vec<Group>,
    #[serde(rename = "nextNode", default = "one")]
    pub next_node: u32,
    #[serde(rename = "nextGroup", default = "one")]
    pub next_group: u32,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Default for Graph {
    fn default() -> Self {
        Self { nodes: vec![], edges: vec![], groups: vec![], next_node: 1, next_group: 1, extra: Map::new() }
    }
}

/// Names compare without case, spaces or common punctuation.
pub fn norm(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .filter(|c| !c.is_whitespace() && !"·・,，。.、\"“”'‘’「」『』()（）?？!！".contains(*c))
        .collect()
}

impl Graph {
    fn find(&self, name: &str) -> Option<usize> {
        let key = norm(name);
        if key.is_empty() {
            return None;
        }
        // What a node is called now before what another was once called: a name corrected by hand keeps the old one as
        // an alias, and that old name may since be another's own («方案二：买 SaaS» once starred the one renamed away).
        // Each in board order, as before.
        self.nodes.iter().position(|n| norm(&n.label) == key).or_else(|| self.nodes.iter().position(|n| n.aliases.iter().any(|a| norm(a) == key)))
    }

    fn index(&self, id: &str) -> Option<usize> {
        self.nodes.iter().position(|n| n.id == id)
    }

    /// The imported text printed inside a clip's box: each word of the imported text whose middle is inside, line by line.
    pub fn text_in(&self, clip: &Clip) -> String {
        let inside = |x: f64, y: f64| x >= clip.x && x <= clip.x + clip.w && y >= clip.y && y <= clip.y + clip.h;
        let english = is_english(self.nodes.iter().map(|n| n.label.as_str()));
        let mut lines: Vec<(f64, f64, String)> = vec![];
        for n in self.nodes.iter().filter(|n| n.kind == Kind::Region) {
            let rows = n.rows();
            // A block imported before text kept its lines comes whole, if its middle is inside.
            if rows.is_empty() {
                if let Some([x, y, _, h]) = n.at().filter(|[x, y, w, h]| inside(x + w / 2.0, y + h / 2.0)) {
                    let text = n.extra.get("text").and_then(Value::as_str).unwrap_or(&n.label);
                    lines.push((y + h / 2.0, x, text.to_string()));
                }
                continue;
            }
            for row in rows.iter().filter(|r| r.angle.is_none()) {
                let words: Vec<&str> = row.segs.iter().filter(|s| inside(s.x + s.w / 2.0, row.y + row.h / 2.0)).map(|s| s.t.as_str()).collect();
                if !words.is_empty() {
                    let x = row.segs.iter().find(|s| inside(s.x + s.w / 2.0, row.y + row.h / 2.0)).map_or(0.0, |s| s.x);
                    lines.push((row.y, x, words.join(if english { " " } else { "" })));
                }
            }
        }
        lines.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
        lines.into_iter().map(|(_, _, l)| l).collect::<Vec<_>>().join("\n").trim().to_string()
    }

    /// What has been drawn by hand on an imported block or a clip, in the words the model is shown: someone's
    /// yellow highlighter, someone's red pen. A page's marks count for the block they touch.
    fn hand_marks_on(&self, n: &Node, english: bool) -> Vec<String> {
        let touches = |a: &Annotation| match (&a.on, n.kind) {
            (Some(on), Kind::Clip) => on == &n.id,
            (None, Kind::Region) => n.at().is_some_and(|[x, y, w, h]| a.points.iter().any(|p| p[0] >= x - 4.0 && p[0] <= x + w + 4.0 && p[1] >= y - 4.0 && p[1] <= y + h + 4.0)),
            _ => false,
        };
        let mut out: Vec<String> = vec![];
        for a in self.annotations().iter().filter(|a| touches(a)) {
            let said = match (a.tool.as_str(), english) {
                ("pen", false) => "手写红笔",
                ("pen-black", false) => "手写黑笔",
                ("pen-blue", false) => "手写蓝笔",
                ("green", false) => "手动绿色高亮",
                ("pink", false) => "手动粉色高亮",
                (_, false) => "手动黄色高亮",
                ("pen", true) => "red pen by hand",
                ("pen-black", true) => "black pen by hand",
                ("pen-blue", true) => "blue pen by hand",
                ("green", true) => "green highlighter by hand",
                ("pink", true) => "pink highlighter by hand",
                (_, true) => "yellow highlighter by hand",
            };
            if !out.iter().any(|o| o == said) {
                out.push(said.to_string());
            }
        }
        out
    }

    /// What has been drawn by hand on the board, oldest first.
    pub fn annotations(&self) -> Vec<Annotation> {
        self.extra.get("annotations").and_then(|a| serde_json::from_value(a.clone()).ok()).unwrap_or_default()
    }

    /// Whether anything has been drawn by hand on the board, without reading it all.
    pub fn has_annotations(&self) -> bool {
        self.extra.get("annotations").is_some_and(|a| a.as_array().is_some_and(|a| !a.is_empty()))
    }

    /// Draw by hand on the board. Annotations on a clip go when the clip does.
    pub fn annotate(&mut self, annotation: Annotation) {
        let mut all = self.annotations();
        all.push(annotation);
        self.keep_annotations(all);
    }

    fn keep_annotations(&mut self, all: Vec<Annotation>) {
        let all: Vec<Annotation> = all.into_iter().filter(|a| a.on.as_ref().is_none_or(|id| self.nodes.iter().any(|n| &n.id == id))).collect();
        if all.is_empty() {
            self.extra.remove("annotations");
        } else {
            self.extra.insert("annotations".into(), serde_json::to_value(all).expect("annotations serialize"));
        }
    }

    /// Put back exactly this list of hand annotations, as a replay's step has it.
    pub(crate) fn set_annotations(&mut self, all: Vec<Annotation>) {
        if all.is_empty() {
            self.extra.remove("annotations");
        } else {
            self.extra.insert("annotations".into(), serde_json::to_value(all).expect("annotations serialize"));
        }
    }

    /// Put any non-region board element where it was dragged to; the layout keeps it there and places everything else around it.
    pub fn place(&mut self, id: &str, x: f64, y: f64) {
        if let Some(i) = self.index(id).filter(|&i| self.nodes[i].kind != Kind::Region) {
            self.nodes[i].extra.insert("placed".into(), json!({ "x": x.round(), "y": y.round() }));
        }
    }

    /// Cut an imported block out as a clip: the whole block, or just the lines that hold `quote`. The picture is
    /// the page under this board, which the clip names with an empty `src` until whoever shows it fills it in.
    /// A block already cut out the same way is not cut again.
    fn crop_region(&mut self, id: &str, quote: Option<&str>) {
        let Some((pw, ph)) = self.underlay() else { return };
        let Some(n) = self.nodes.iter().find(|n| n.id == id && n.kind == Kind::Region) else { return };
        let Some([x, y, w, h]) = n.at() else { return };
        let (mut top, mut bottom) = (y, y + h);
        // A block imported without its lines can only be cut whole.
        let rows = n.rows();
        if let Some(quote) = quote.filter(|_| !rows.is_empty()) {
            let Some(span) = locate(&rows, quote, "", Unit::Word) else { return };
            top = span.boxes.iter().map(|b| b.y as f64).fold(f64::MAX, f64::min);
            bottom = span.boxes.iter().map(|b| (b.y + b.h) as f64).fold(f64::MIN, f64::max);
        }
        let pad = 4.0;
        let (x0, y0) = ((x - pad).max(0.0), (top - pad).max(0.0));
        let (x1, y1) = ((x + w + pad).min(pw), (bottom + pad).min(ph));
        let clip = Clip { src: String::new(), pw, ph, x: x0, y: y0, w: x1 - x0, h: y1 - y0 };
        let near = |a: f64, b: f64| (a - b).abs() < 1.0;
        if self.nodes.iter().filter_map(|n| n.clip()).any(|c| near(c.x, clip.x) && near(c.y, clip.y) && near(c.w, clip.w) && near(c.h, clip.h)) {
            return;
        }
        let label = match quote {
            Some(q) => q.to_string(),
            None => n.label.clone(),
        };
        let text = self.text_in(&clip);
        self.add_clip(&label, &text, &clip);
    }

    /// Put a card for an imported document on the board: its first page in small, opening the document's boards.
    pub fn add_document_card(&mut self, name: &str, first_page: &Clip, doc: &str) -> String {
        let id = self.add_clip(name, "", first_page);
        let i = self.index(&id).expect("just added");
        self.nodes[i].extra.insert("opens".into(), Value::String(doc.to_string()));
        id
    }

    /// Put a card brought from elsewhere (the inbox) on the board where it was dropped, with its marks and
    /// what was drawn on it, and give back its id.
    pub fn add_card(&mut self, label: &str, text: &str, clip: &Clip, marks: &[String], drawn: &[Annotation], at: [f64; 2]) -> String {
        let id = self.add_clip(label, text, clip);
        let i = self.index(&id).expect("just added");
        self.nodes[i].marks = marks.to_vec();
        self.place(&id, at[0], at[1]);
        let mut all = self.annotations();
        // Drawn at another moment, in another meeting: the pace it was drawn at goes with it, its moment does not.
        all.extend(drawn.iter().map(|a| Annotation { on: Some(id.clone()), anchor: None, at: None, ..a.clone() }));
        self.keep_annotations(all);
        id
    }

    /// Cut the hand annotations at these places in [`Graph::annotations`] down to these runs of their points, as
    /// an eraser that takes only what it passes over does: each run left stays a stroke of its own, as it was
    /// drawn, and one with no run left goes. Runs of fewer than two points are no stroke.
    pub fn cut_strokes(&mut self, cuts: &[(usize, Vec<std::ops::Range<usize>>)]) {
        let mut out = vec![];
        for (i, a) in self.annotations().into_iter().enumerate() {
            let Some((_, runs)) = cuts.iter().find(|(at, _)| *at == i) else {
                out.push(a);
                continue;
            };
            for (n, run) in runs.iter().filter(|r| r.end <= a.points.len() && r.len() >= 2).enumerate() {
                let dt = if a.dt.len() + 1 == a.points.len() { a.dt[run.start..run.end - 1].to_vec() } else { vec![] };
                let pressures = if a.pressures.len() == a.points.len() { a.pressures[run.clone()].to_vec() } else { vec![] };
                // Only the first piece keeps the stroke's moment: a replay draws the others as they were left.
                let at = if n == 0 && run.start == 0 { a.at } else { None };
                out.push(Annotation { points: a.points[run.clone()].to_vec(), dt, pressures, at, ..a.clone() });
            }
        }
        self.keep_annotations(out);
    }

    /// Cut hand annotations using pre-resampled points/dt so long straight or fast sparse strokes split cleanly
    /// right where the eraser crosses them.
    pub fn cut_strokes_resampled(&mut self, cuts: &[(usize, Vec<[f64; 2]>, Vec<u32>, Vec<std::ops::Range<usize>>)]) {
        let mut out = vec![];
        for (i, a) in self.annotations().into_iter().enumerate() {
            let Some((_, points, dt, runs)) = cuts.iter().find(|(at, ..)| *at == i) else {
                out.push(a);
                continue;
            };
            for (n, run) in runs.iter().filter(|r| r.end <= points.len() && r.len() >= 2).enumerate() {
                let piece_dt = if dt.len() + 1 == points.len() { dt[run.start..run.end - 1].to_vec() } else { vec![] };
                let at = if n == 0 && run.start == 0 { a.at } else { None };
                out.push(Annotation { points: points[run.clone()].to_vec(), dt: piece_dt, pressures: vec![], at, ..a.clone() });
            }
        }
        self.keep_annotations(out);
    }

    /// Cut hand annotations using pre-resampled points/dt/pressures so partial erasing preserves pressure curves.
    pub fn cut_strokes_resampled_pressured(&mut self, cuts: &[(usize, Vec<[f64; 2]>, Vec<u32>, Vec<f32>, Vec<std::ops::Range<usize>>)]) {
        let mut out = vec![];
        for (i, a) in self.annotations().into_iter().enumerate() {
            let Some((_, points, dt, pressures, runs)) = cuts.iter().find(|(at, ..)| *at == i) else {
                out.push(a);
                continue;
            };
            let has_p = pressures.len() == points.len();
            for (n, run) in runs.iter().filter(|r| r.end <= points.len() && r.len() >= 2).enumerate() {
                let piece_dt = if dt.len() + 1 == points.len() { dt[run.start..run.end - 1].to_vec() } else { vec![] };
                let piece_p = if has_p { pressures[run.clone()].to_vec() } else { vec![] };
                let at = if n == 0 && run.start == 0 { a.at } else { None };
                out.push(Annotation { points: points[run.clone()].to_vec(), dt: piece_dt, pressures: piece_p, at, ..a.clone() });
            }
        }
        self.keep_annotations(out);
    }

    /// Take away the hand annotations at these places in [`Graph::annotations`], as an eraser does.
    pub fn erase(&mut self, which: &[usize]) {
        let kept: Vec<Annotation> = self.annotations().into_iter().enumerate().filter(|(i, _)| !which.contains(i)).map(|(_, a)| a).collect();
        self.keep_annotations(kept);
    }

    /// Let go of the nodes strokes were anchored to that are no longer on the board, leaving each stroke where it
    /// was last drawn: `before` is where things stood on the board shown before this change, as
    /// [`crate::board_layout::Layout::targets`] gave them. Says whether any stroke changed.
    pub fn settle_anchors(&mut self, before: &[crate::board_layout::Rect]) -> bool {
        let mut all = self.annotations();
        let mut changed = false;
        for a in &mut all {
            let Some(anchor) = &a.anchor else { continue };
            if self.nodes.iter().any(|n| n.id == anchor.id) {
                continue;
            }
            if let Some(r) = before.iter().find(|r| r.id == anchor.id) {
                let (dx, dy) = (r.x - anchor.at[0], r.y - anchor.at[1]);
                for p in &mut a.points {
                    (p[0], p[1]) = (p[0] + dx, p[1] + dy);
                }
            }
            a.anchor = None;
            changed = true;
        }
        if changed {
            self.keep_annotations(all);
        }
        changed
    }

    /// Whether a stroke is anchored to a node no longer on the board, so [`Graph::settle_anchors`] has work.
    pub fn has_loose_anchors(&self) -> bool {
        self.has_annotations() && self.annotations().iter().any(|a| a.anchor.as_ref().is_some_and(|an| !self.nodes.iter().any(|n| n.id == an.id)))
    }

    /// What was drawn by hand on one clip, as it would go with the card elsewhere.
    pub fn drawn_on(&self, id: &str) -> Vec<Annotation> {
        self.annotations().into_iter().filter(|a| a.on.as_deref() == Some(id)).collect()
    }

    /// Put a clip of an imported page on the board, as a card of its own, and give back its id.
    /// `text` is what the clip's part of the page says, which the model is shown in place of the label.
    pub fn add_clip(&mut self, label: &str, text: &str, clip: &Clip) -> String {
        let id = self.add(label, Kind::Clip, None);
        let i = self.index(&id).expect("just added");
        self.nodes[i].extra.insert("clip".into(), serde_json::to_value(clip).expect("a clip serializes"));
        if !text.is_empty() {
            self.nodes[i].extra.insert("text".into(), Value::String(text.to_string()));
        }
        id
    }

    fn add(&mut self, label: &str, kind: Kind, parent: Option<String>) -> String {
        let id = format!("n{}", self.next_node);
        self.next_node += 1;
        self.nodes.push(Ordered::new(NodeData {
            id: id.clone(),
            label: label.to_string(),
            aliases: vec![],
            kind,
            parent,
            group: None,
            marks: vec![],
            icon: None,
            ink: ink(),
            extra: Map::new(),
        }));
        id
    }

    /// Reference -> node id. `create` is the kind a new name becomes.
    fn resolve(&mut self, r: &Ref, create: Option<Kind>) -> Option<String> {
        let name = match r {
            Ref::Id(id) => {
                if self.index(id).is_some() {
                    return Some(id.clone());
                }
                // Looks like an id but does not exist: never create a node called "n12".
                if looks_like_id(id) {
                    return None;
                }
                id
            }
            Ref::Name(name) => name,
        };
        if let Some(i) = self.find(name) {
            return Some(self.nodes[i].id.clone());
        }
        let kind = create?;
        if norm(name).is_empty() {
            return None;
        }
        Some(self.add(name, kind, None))
    }

    /// What a reference names on the board now, without making anything.
    pub(crate) fn peek(&self, r: &Ref) -> Option<String> {
        match r {
            Ref::Id(id) if self.index(id).is_some() => Some(id.clone()),
            Ref::Id(id) if looks_like_id(id) => None,
            Ref::Id(name) | Ref::Name(name) => self.find(name).map(|i| self.nodes[i].id.clone()),
        }
    }

    /// The operations of a partial redraw that stay within what it may change (#362): `editable` items may be
    /// changed or deleted, `anchors` (their parents) only hung under or linked to, and anything the reply makes new is
    /// its own. An operation that touches anything else is dropped.
    pub fn keep_within(&self, ops: Vec<Op>, editable: &HashSet<String>, anchors: &HashSet<String>) -> Vec<Op> {
        let ours = |r: &Ref| self.peek(r).is_none_or(|id| editable.contains(&id));
        let hang = |r: &Ref| self.peek(r).is_none_or(|id| editable.contains(&id) || anchors.contains(&id));
        let named = |n: &String| ours(&Ref::Name(n.clone()));
        ops.into_iter()
            .filter(|op| match op {
                Op::N(n) | Op::T(n) => named(n),
                Op::L(parent, n) => hang(parent) && named(n),
                Op::Attached(_, parent, text) => parent.as_ref().is_none_or(&hang) && named(text),
                Op::K(target, _) => hang(target),
                Op::M(target, _, _) | Op::Said(target, _, _) | Op::H(target) | Op::I(target, _) | Op::R(target, _) | Op::Spelled(target, _) | Op::A(target, _) | Op::D(target) | Op::C(target, _) => ours(target),
                Op::E(a, b, _) | Op::X(a, b) => hang(a) && hang(b) && (ours(a) || ours(b)),
                Op::G(_, members) => members.iter().all(&ours),
            })
            .collect()
    }

    /// Of the things `ids` names, those that stand on their own, in the board's order: one circled with what it is
    /// under goes with that one and is not counted. What is no longer on the board, or cannot go under a topic, says
    /// why instead.
    pub fn own_roots(&self, ids: &[String]) -> Result<Vec<String>, JoinRefused> {
        let mut roots: Vec<usize> = vec![];
        for id in ids {
            let i = self.index(id).ok_or_else(|| JoinRefused::Gone(id.clone()))?;
            let n = &self.nodes[i];
            if self.in_diagram(n) {
                return Err(JoinRefused::Diagram(id.clone()));
            }
            if matches!(n.kind, Kind::Region | Kind::Clip) {
                return Err(JoinRefused::Unsupported(id.clone()));
            }
            // Under another of them: it goes with that one.
            let mut up = n.parent.clone();
            let mut seen = HashSet::new();
            let mut inside = false;
            while let Some(p) = up.filter(|p| seen.insert(p.clone())) {
                if ids.contains(&p) && self.index(&p).is_some() {
                    inside = true;
                    break;
                }
                up = self.index(&p).and_then(|j| self.nodes[j].parent.clone());
            }
            if !inside && !roots.contains(&i) {
                roots.push(i);
            }
        }
        roots.sort_unstable();
        Ok(roots.into_iter().map(|i| self.nodes[i].id.clone()).collect())
    }

    /// A box of a flow diagram, or what is written in one: a node on its own linked to another node, as the diagram
    /// is laid out. A node on its own with no link is only words on the board, and is not one.
    fn in_diagram(&self, n: &Node) -> bool {
        let boxed = |n: &Node| {
            n.kind == Kind::Node
                && n.parent.as_deref().is_none_or(|p| self.index(p).is_none())
                && self.edges.iter().any(|e| (e.from == n.id || e.to == n.id) && e.from != e.to && [&e.from, &e.to].iter().all(|id| self.index(id).is_some_and(|j| self.nodes[j].kind == Kind::Node)))
        };
        boxed(n) || n.parent.as_deref().and_then(|p| self.index(p)).is_some_and(|j| boxed(&self.nodes[j]))
    }

    /// An id no node has: the count kept with the board, past any an older file already used.
    fn fresh_id(&mut self) -> String {
        loop {
            let id = format!("n{}", self.next_node);
            self.next_node += 1;
            if self.index(&id).is_none() {
                return id;
            }
        }
    }

    /// Put the things `ids` names under a new topic called `title`, and give its id: each keeps its id, its kind
    /// (a note stays a note, a question a question; a topic or a plain node becomes a point), its words, what is
    /// under it, its marks and its links, and only these move. Everything is by id, never by name, so a topic of the
    /// same name, or an alias of one, is never taken for the new one. One circled with what it is under goes with it
    /// ([`Graph::own_roots`]); there must be two or more on their own. A box of a flow diagram, a page's block or a
    /// clip cannot go. Under one same thing they go under a new point there; else the new topic stands on its own,
    /// in the place of the first of them.
    pub fn join_topic(&mut self, title: &str, ids: &[String]) -> Result<String, JoinRefused> {
        let title = title.trim();
        if title.is_empty() {
            return Err(JoinRefused::NoTitle);
        }
        let roots: Vec<usize> = self.own_roots(ids)?.iter().filter_map(|id| self.index(id)).collect();
        if roots.len() < 2 {
            return Err(JoinRefused::TooFew);
        }
        let parent_of = |i: usize| self.nodes[i].parent.clone().filter(|p| self.index(p).is_some());
        let parents: HashSet<Option<String>> = roots.iter().map(|&i| parent_of(i)).collect();
        let shared = if parents.len() == 1 { parents.into_iter().next().flatten() } else { None };
        let id = self.fresh_id();
        let kind = if shared.is_some() { Kind::Item } else { Kind::Topic };
        let made = Ordered::new(NodeData { id: id.clone(), label: title.to_string(), aliases: vec![], kind, parent: shared, group: None, marks: vec![], icon: None, ink: ink(), extra: Map::new() });
        self.nodes.insert(roots[0], made);
        for &i in &roots {
            let n = &mut self.nodes[i + 1];
            n.parent = Some(id.clone());
            if matches!(n.kind, Kind::Node | Kind::Topic) {
                n.kind = Kind::Item;
            }
        }
        Ok(id)
    }

    /// Whether each of `ids` and everything under it is here, and just as it is in `other`: what was circled has not
    /// changed in a way that matters since `other` was taken.
    pub fn same_for(&self, other: &Graph, ids: &[String]) -> bool {
        let under = |g: &Graph| -> Option<(Vec<Node>, Vec<(String, String)>)> {
            let mut all: HashSet<String> = HashSet::new();
            for id in ids {
                g.index(id)?;
                all.extend(g.subtree(id));
            }
            // Links of theirs too: whether one is a diagram's box turns on them.
            let links: Vec<_> = g.edges.iter().filter(|e| all.contains(&e.from) || all.contains(&e.to)).map(|e| (e.from.clone(), e.to.clone())).collect();
            Some((g.nodes.iter().filter(|n| all.contains(&n.id)).cloned().collect::<Vec<Node>>(), links))
        };
        under(self).is_some_and(|mine| under(other) == Some(mine))
    }

    /// What [`Graph::join_topic`] would make, as an outline: the new topic and everything under it, each with how deep
    /// it is. The board itself is not changed.
    pub fn join_preview(&self, title: &str, ids: &[String]) -> Result<Vec<(usize, String)>, JoinRefused> {
        let mut after = self.clone();
        let id = after.join_topic(title, ids)?;
        Ok(after.outline(&id))
    }

    /// What is different here from `before`, thing by thing, by id, in the board's order: what a preview says a change
    /// will do. Empty when nothing is.
    pub fn changes_from(&self, before: &Graph) -> Vec<Change> {
        let label = |g: &Graph, id: &Option<String>| id.as_deref().and_then(|p| g.index(p)).map(|i| g.nodes[i].label.clone());
        let mut out = vec![];
        for n in &self.nodes {
            let Some(was) = before.index(&n.id).map(|i| &before.nodes[i]) else {
                out.push(Change::Added { kind: n.kind, label: n.label.clone(), under: label(self, &n.parent) });
                continue;
            };
            if was.label != n.label {
                out.push(Change::Renamed { from: was.label.clone(), to: n.label.clone() });
            }
            for m in n.marks.iter().filter(|m| !was.marks.contains(m)) {
                out.push(Change::Marked { label: n.label.clone(), mark: m.clone() });
            }
            for m in was.marks.iter().filter(|m| !n.marks.contains(m)) {
                out.push(Change::Unmarked { label: n.label.clone(), mark: m.clone() });
            }
            if n.group != was.group {
                if let Some(group) = n.group.as_deref().and_then(|g| self.groups.iter().find(|x| x.id == g)) {
                    out.push(Change::Grouped { label: n.label.clone(), group: group.label.clone() });
                }
            }
            if let Some(icon) = n.icon.as_ref().filter(|i| was.icon.as_ref() != Some(*i)) {
                out.push(Change::Icon { label: n.label.clone(), icon: icon.clone() });
            }
            for a in n.aliases.iter().filter(|a| !was.aliases.contains(a) && **a != was.label) {
                out.push(Change::Alias { label: n.label.clone(), alias: a.clone() });
            }
            if n.parent != was.parent {
                out.push(Change::Moved { label: n.label.clone(), under: label(self, &n.parent) });
            }
        }
        for gone in before.nodes.iter().filter(|b| self.index(&b.id).is_none()) {
            out.push(Change::Removed { label: gone.label.clone() });
        }
        out
    }

    /// `id` and everything under it, each with how deep it is, in the board's order.
    pub fn outline(&self, id: &str) -> Vec<(usize, String)> {
        let mut out = vec![];
        let mut seen = HashSet::new();
        fn walk(g: &Graph, id: &str, depth: usize, out: &mut Vec<(usize, String)>, seen: &mut HashSet<String>) {
            if !seen.insert(id.to_string()) {
                return;
            }
            if let Some(i) = g.index(id) {
                out.push((depth, g.nodes[i].label.clone()));
                for c in g.children(id).map(|c| c.id.clone()).collect::<Vec<_>>() {
                    walk(g, &c, depth + 1, out, seen);
                }
            }
        }
        walk(self, id, 0, &mut out, &mut seen);
        out
    }

    /// A hand-made mark from the board's toolbar: on if absent, off if present.
    pub fn toggle_mark(&mut self, id: &str, mark: &str) {
        let Some(i) = self.index(id) else { return };
        let marks = &mut self.nodes[i].marks;
        if let Some(at) = marks.iter().position(|m| m == mark) {
            marks.remove(at);
            // A mark taken off takes what was said of it along.
            if let Some(Value::Object(captions)) = self.nodes[i].extra.get_mut("captions") {
                captions.remove(mark);
                if captions.is_empty() {
                    self.nodes[i].extra.remove("captions");
                }
            }
        } else if MARKS.contains(&mark) {
            marks.push(mark.to_string());
        }
    }

    /// The node and all its descendants.
    pub fn subtree(&self, id: &str) -> HashSet<String> {
        let mut out = HashSet::from([id.to_string()]);
        loop {
            let before = out.len();
            for n in &self.nodes {
                if n.parent.as_ref().is_some_and(|p| out.contains(p)) {
                    out.insert(n.id.clone());
                }
            }
            if out.len() == before {
                return out;
            }
        }
    }

    /// The size of the imported page under this board, if there is one.
    pub fn underlay(&self) -> Option<(f64, f64)> {
        let u = self.extra.get("underlay")?;
        Some((u["w"].as_f64()?, u["h"].as_f64()?))
    }

    /// Mark a word or sentence by hand, or take the mark off if it is already there.
    pub fn toggle_span(&mut self, id: &str, span: Span) {
        let Some(i) = self.index(id) else { return };
        let node = &mut self.nodes[i];
        let spans = node.spans();
        if spans.iter().any(|s| s.same(&span)) {
            let left: Vec<Span> = spans.into_iter().filter(|s| !s.same(&span)).collect();
            if left.is_empty() {
                node.extra.remove("spans");
            } else {
                node.extra.insert("spans".into(), json!(left));
            }
        } else {
            node.add_span(span);
        }
    }

    /// Mark a quote on the block it is in, wherever the model pointed: it may pick the wrong block.
    fn mark_quote(&mut self, target: usize, quote: &str, sentence: bool, mark: &str) -> bool {
        let unit = if sentence { Unit::Sentence } else { Unit::Word };
        let others = (0..self.nodes.len()).filter(|i| *i != target && self.nodes[*i].kind == Kind::Region);
        let hosts: Vec<usize> = std::iter::once(target).chain(others).collect();
        for host in hosts {
            let rows = self.nodes[host].rows();
            if rows.is_empty() {
                continue;
            }
            if let Some(span) = locate(&rows, quote, mark, unit) {
                self.nodes[host].add_span(span);
                self.nodes[host].ink = "ink".to_string();
                return true;
            }
        }
        false
    }

    /// Put imported text back as it was, keeping any marks made on it.
    fn restore_pinned(&mut self, pinned: Vec<Node>) {
        let ids: Vec<String> = pinned.iter().map(|n| n.id.clone()).collect();
        for was in pinned {
            match self.index(&was.id) {
                None => self.nodes.push(was),
                Some(i) => {
                    let n = &mut self.nodes[i];
                    n.label.clone_from(&was.label);
                    n.aliases.clone_from(&was.aliases);
                    n.kind = Kind::Region;
                    n.parent = None;
                    n.group = None;
                    match was.extra.get("at") {
                        Some(at) => {
                            n.extra.insert("at".into(), at.clone());
                        }
                        None => {
                            n.extra.remove("at");
                        }
                    }
                }
            }
        }
        // Only notes and the like can hang on imported text.
        for n in &mut self.nodes {
            if n.kind == Kind::Item && n.parent.as_ref().is_some_and(|p| ids.contains(p)) {
                n.kind = Kind::Note;
            }
        }
    }

    pub fn children<'a>(&'a self, id: &'a str) -> impl Iterator<Item = &'a Node> {
        self.nodes.iter().filter(move |n| n.parent.as_deref() == Some(id))
    }

    pub fn describe(&self) -> String {
        self.describe_in(false)
    }

    /// [`Self::describe`] in the meeting's language: an English meeting's board is described in English, so a
    /// small model is not shown Chinese to copy into an English board.
    pub fn describe_in(&self, english: bool) -> String {
        if self.nodes.is_empty() && self.groups.is_empty() {
            return if english { "(empty)" } else { "（空）" }.into();
        }
        let group = if english { "[group]" } else { "[组]" };
        let mut lines: Vec<String> = self.groups.iter().map(|x| format!("{} {group} {}", x.id, x.label)).collect();
        for n in &self.nodes {
            let attached = n.parent.as_deref().is_some_and(|p| self.index(p).is_some());
            if !attached {
                self.describe_node(n, 0, &mut lines, english);
            }
        }
        let name = |id: &str| self.index(id).map_or("", |i| self.nodes[i].label.as_str());
        for e in &self.edges {
            let label = e.label.as_ref().filter(|l| !l.is_empty()).map_or(String::new(), |l| format!(" {l}"));
            lines.push(format!("{}({}) -> {}({}){label}", e.from, name(&e.from), e.to, name(&e.to)));
        }
        lines.join("\n")
    }

    /// The board as [`Self::describe`] gives it, within `budget` characters. A board that fits is described
    /// whole, word for word. A larger one, as a long meeting's grows, is described around what `said` and
    /// `pointing` are about: every topic is listed by its title, and as many as fit are given in full, first
    /// those pointed at, then those whose words the line uses, then those added to most recently. A local
    /// model's context holds about 1,500 tokens beside its instructions, so after a hundred or so nodes every
    /// line failed (#314); this keeps the prompt the same size however long the meeting runs.
    pub fn describe_within(&self, budget: usize, said: &str, pointing: &[String]) -> String {
        self.describe_within_in(budget, said, pointing, false)
    }

    /// [`Self::describe_within`] in the meeting's language, as [`Self::describe_in`].
    pub fn describe_within_in(&self, budget: usize, said: &str, pointing: &[String], english: bool) -> String {
        self.describe_within_ranked(budget, said, pointing, english, None)
    }

    /// [`Self::describe_within_in`], with topics after those pointed at ranked by `relevance` when given: each
    /// node's closeness in meaning to the line (a cosine, by id), the best in a topic counting for it, plus
    /// `word_weight` times the share of the line's letter pairs the topic has. Without it, by letter pairs alone.
    pub fn describe_within_ranked(&self, budget: usize, said: &str, pointing: &[String], english: bool, relevance: Option<&Relevance>) -> String {
        let whole = self.describe_in(english);
        if whole.chars().count() <= budget {
            return whole;
        }
        let len = |lines: &[String]| lines.iter().map(|l| l.chars().count() + 1).sum::<usize>();
        let number = |id: &str| id.trim_start_matches(|c: char| !c.is_ascii_digit()).parse::<u64>().unwrap_or(0);
        // Two-letter pieces of what was said, to find the topics it is about however it is worded.
        let letters: Vec<char> = said.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect();
        let pairs: HashSet<(char, char)> = letters.windows(2).map(|w| (w[0], w[1])).collect();
        struct Part<'a> {
            root: &'a Node,
            lines: Vec<String>,
            ids: HashSet<String>,
            pointed: bool,
            hits: usize,
            newest: u64,
        }
        let mut parts: Vec<Part> = vec![];
        for n in &self.nodes {
            if n.parent.as_deref().is_some_and(|p| self.index(p).is_some()) {
                continue;
            }
            let mut lines = vec![];
            self.describe_node(n, 0, &mut lines, english);
            let mut ids = HashSet::new();
            let mut stack = vec![n.id.clone()];
            while let Some(id) = stack.pop() {
                stack.extend(self.children(&id).map(|c| c.id.clone()));
                ids.insert(id);
            }
            let words: Vec<char> = ids
                .iter()
                .filter_map(|id| self.index(id))
                .flat_map(|i| std::iter::once(&self.nodes[i].label).chain(&self.nodes[i].aliases))
                .flat_map(|l| l.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).chain(['\n']))
                .collect();
            let found: HashSet<(char, char)> = words.windows(2).map(|w| (w[0], w[1])).filter(|p| pairs.contains(p)).collect();
            parts.push(Part {
                root: n,
                pointed: pointing.iter().any(|p| ids.contains(p)),
                hits: found.len(),
                newest: ids.iter().map(|id| number(id)).max().unwrap_or(0),
                lines,
                ids,
            });
        }
        let mut order: Vec<usize> = (0..parts.len()).collect();
        match relevance {
            None => order.sort_by_key(|&i| (std::cmp::Reverse(parts[i].pointed), std::cmp::Reverse(parts[i].hits), std::cmp::Reverse(parts[i].newest))),
            Some(r) => {
                let score = |p: &Part| {
                    let cosine = p.ids.iter().filter_map(|id| r.cosine.get(id)).copied().fold(f32::NEG_INFINITY, f32::max);
                    let cosine = if cosine.is_finite() { cosine } else { 0.0 };
                    cosine + r.word_weight * p.hits as f32 / pairs.len().max(1) as f32
                };
                let scores: Vec<f32> = parts.iter().map(score).collect();
                order.sort_by(|&a, &b| parts[b].pointed.cmp(&parts[a].pointed).then(scores[b].total_cmp(&scores[a])).then(parts[b].newest.cmp(&parts[a].newest)));
            }
        }
        let note = if english {
            "(The board is large: only the parts about this line are shown in full; other topics are listed by title, with how many entries are under them in brackets)"
        } else {
            "（白板很大，只展开了和这句相关的部分；其余话题只列标题，括号里是下面有几项）"
        }
        .to_string();
        let title = |p: &Part| {
            if english {
                format!("{} {}{} ({} entries not shown)", p.root.id, p.root.kind.tag(true), p.root.label, p.ids.len() - 1)
            } else {
                format!("{} {}{}（{} 项未展开）", p.root.id, p.root.kind.tag(false), p.root.label, p.ids.len() - 1)
            }
        };
        // Titles first, so every topic can be found; at most a third of the budget, the most relevant first.
        let mut listed: HashSet<usize> = HashSet::new();
        let mut used = note.chars().count() + 1;
        for &i in &order {
            let cost = title(&parts[i]).chars().count() + 1;
            if used + cost > budget / 3 {
                break;
            }
            listed.insert(i);
            used += cost;
        }
        let mut expanded: HashSet<usize> = HashSet::new();
        for &i in &order {
            // Given in full, a topic's lines take the place of its title.
            let title_cost = if listed.contains(&i) { title(&parts[i]).chars().count() + 1 } else { 0 };
            let after = used - title_cost + len(&parts[i].lines);
            if after <= budget || expanded.is_empty() {
                expanded.insert(i);
                listed.insert(i);
                used = after;
            }
        }
        let name = |id: &str| self.index(id).map_or("", |i| self.nodes[i].label.as_str());
        let build = |expanded: &HashSet<usize>| -> Vec<String> {
            let shown: HashSet<&str> = expanded.iter().flat_map(|&i| parts[i].ids.iter().map(String::as_str)).collect();
            let mut lines = vec![note.clone()];
            for (i, part) in parts.iter().enumerate() {
                if expanded.contains(&i) {
                    lines.extend(part.lines.iter().cloned());
                } else if listed.contains(&i) {
                    lines.push(title(part));
                }
            }
            let left = parts.len() - listed.len();
            if left > 0 {
                lines.push(if english { format!("({left} more topics not listed)") } else { format!("（另有 {left} 个话题没有列出）") });
            }
            for e in self.edges.iter().filter(|e| shown.contains(e.from.as_str()) && shown.contains(e.to.as_str())) {
                let label = e.label.as_ref().filter(|l| !l.is_empty()).map_or(String::new(), |l| format!(" {l}"));
                lines.push(format!("{}({}) -> {}({}){label}", e.from, name(&e.from), e.to, name(&e.to)));
            }
            lines
        };
        // Links and the count of unlisted topics were not reckoned above: give back the least relevant topics
        // in full until it fits.
        let mut lines = build(&expanded);
        while len(&lines) > budget + 1 && expanded.len() > 1 {
            let last = *order.iter().rev().find(|i| expanded.contains(i)).expect("more than one is expanded");
            expanded.remove(&last);
            lines = build(&expanded);
        }
        // One topic larger than the whole budget keeps its title and its newest lines.
        if len(&lines) > budget + 1 {
            let head: Vec<String> = lines.iter().take_while(|l| !l.starts_with("  ")).cloned().collect();
            let mut tail: Vec<String> = vec![];
            let mut size = len(&head);
            for line in lines[head.len()..].iter().rev() {
                if size + line.chars().count() + 1 > budget {
                    break;
                }
                size += line.chars().count() + 1;
                tail.push(line.clone());
            }
            tail.reverse();
            lines = head.into_iter().chain(tail).collect();
        }
        lines.join("\n")
    }

    fn describe_node(&self, n: &Node, depth: usize, lines: &mut Vec<String>, english: bool) {
        let mut extra = vec![];
        if !n.aliases.is_empty() {
            extra.push(format!("{} {}", if english { "also called" } else { "又称" }, n.aliases.join("/")));
        }
        if let Some(g) = &n.group {
            extra.push(format!("{} {g}", if english { "in" } else { "在" }));
        }
        let mark = |m: &str| if english { mark_in_english(m).to_string() } else { m.to_string() };
        if !n.marks.is_empty() {
            extra.push(n.marks.iter().map(|m| n.caption(m).map_or_else(|| mark(m), |c| format!("{}「{c}」", mark(m)))).collect::<Vec<_>>().join(if english { ", " } else { "、" }));
        }
        // Apart from the label, so a turn naming the point by its words still finds it.
        if let Some(status) = n.extra.get("status").and_then(Value::as_str) {
            extra.push(status.to_string());
        }
        for s in n.spans() {
            extra.push(format!("{}「{}」", mark(&s.mark), utf16_prefix(&s.text, 20)));
        }
        extra.extend(self.hand_marks_on(n, english));
        if let Some(icon) = &n.icon {
            extra.push(if english { format!("icon {}", icon_in_english(icon)) } else { format!("图标 {icon}") });
        }
        let extra = match (extra.is_empty(), english) {
            (true, _) => String::new(),
            (false, true) => format!(" ({})", extra.join(", ")),
            (false, false) => format!("（{}）", extra.join("，")),
        };
        let shown = match n.extra.get("text").and_then(Value::as_str).filter(|t| !t.is_empty()) {
            Some(text) if text.encode_utf16().count() > REGION_TEXT => format!("{}…", utf16_prefix(text, REGION_TEXT)),
            Some(text) => text.to_string(),
            None => n.label.clone(),
        };
        lines.push(format!("{}{} {}{shown}{extra}", "  ".repeat(depth), n.id, n.kind.tag(english)));
        for c in self.children(&n.id) {
            self.describe_node(c, depth + 1, lines, english);
        }
    }

    /// Apply operations in order. Unresolvable ones are skipped, as a bad line must not cost a batch.
    pub fn apply(&mut self, ops: &[Op]) {
        // Imported text stays put: the model can mark it, link it and note on it, but not change it.
        let pinned: Vec<Node> = self.nodes.iter().filter(|n| n.kind == Kind::Region).cloned().collect();
        for o in ops {
            match o {
                Op::N(name) => {
                    self.resolve(&Ref::Name(name.clone()), Some(Kind::Node));
                }
                Op::T(name) => {
                    if let Some(id) = self.resolve(&Ref::Name(name.clone()), Some(Kind::Topic)) {
                        let i = self.index(&id).expect("resolved");
                        if self.nodes[i].kind == Kind::Node {
                            self.nodes[i].kind = Kind::Topic;
                        }
                    }
                }
                Op::L(parent, name) => {
                    let Some(parent) = self.resolve(parent, Some(Kind::Topic)) else { continue };
                    match self.find(name) {
                        Some(i) if self.nodes[i].id == parent => {}
                        Some(i) => {
                            let id = self.nodes[i].id.clone();
                            // Already on the board: moving it under the new parent is the request.
                            if !self.subtree(&id).contains(&parent) {
                                let n = &mut self.nodes[i];
                                n.parent = Some(parent);
                                if matches!(n.kind, Kind::Node | Kind::Topic) {
                                    n.kind = Kind::Item;
                                }
                            }
                        }
                        None => {
                            self.add(name, Kind::Item, Some(parent));
                        }
                    }
                }
                Op::Attached(kind, parent, text) => {
                    let parent = parent.as_ref().and_then(|p| self.resolve(p, None));
                    if self.find(text).is_none() {
                        self.add(text, *kind, parent);
                    }
                }
                Op::K(target, text) => {
                    if let Some(target) = self.resolve(target, None) {
                        if self.find(text).is_none() {
                            self.add(text, Kind::Note, Some(target));
                        }
                    }
                }
                Op::M(target, mark, quote) => {
                    if let Some(i) = self.resolve(target, None).and_then(|id| self.index(&id)) {
                        if let Some((text, sentence)) = quote.as_ref().filter(|_| self.nodes[i].kind == Kind::Region) {
                            if self.mark_quote(i, text, *sentence, mark) {
                                continue;
                            }
                        }
                        if !self.nodes[i].marks.contains(mark) {
                            self.nodes[i].marks.push(mark.clone());
                        }
                    }
                }
                Op::Said(target, mark, text) => {
                    // What the speaker said of the mark, written in its red beside it: 「就它」 by a circle, 「不兼了」
                    // after a strike.
                    if let Some(i) = self.resolve(target, None).and_then(|id| self.index(&id)) {
                        if !self.nodes[i].marks.contains(mark) {
                            self.nodes[i].marks.push(mark.clone());
                        }
                        if self.nodes[i].kind != Kind::Region {
                            self.nodes[i].set_caption(mark, text);
                        }
                    }
                }
                Op::H(_) => {}
                Op::I(target, icon) => {
                    if let Some(i) = self.resolve(target, None).and_then(|id| self.index(&id)) {
                        self.nodes[i].icon = Some(icon.clone());
                    }
                }
                Op::E(from, to, label) => {
                    let from = self.resolve(from, Some(Kind::Node));
                    let to = self.resolve(to, Some(Kind::Node));
                    let (Some(from), Some(to)) = (from, to) else { continue };
                    if from == to {
                        continue;
                    }
                    if let Some(old) = self.edges.iter_mut().find(|e| e.from == from && e.to == to) {
                        if label.is_some() {
                            old.label.clone_from(label);
                        }
                    } else {
                        self.edges.push(Ordered::new(EdgeData { from, to, label: label.clone(), ink: ink(), extra: Map::new() }));
                    }
                }
                Op::X(from, to) => {
                    let from = self.resolve(from, None);
                    let to = self.resolve(to, None);
                    self.edges.retain(|e| !(from.as_ref() == Some(&e.from) && to.as_ref() == Some(&e.to)));
                }
                Op::R(target, name) | Op::Spelled(target, name) => {
                    let typed = matches!(o, Op::Spelled(..));
                    if typed && name.trim().is_empty() {
                        continue;
                    }
                    let Some(i) = self.resolve(target, None).and_then(|id| self.index(&id)) else { continue };
                    let n = &mut self.nodes[i];
                    // The same name however written: as it was, unless typed so by hand (no alias for the old way).
                    if norm(&n.label) == norm(name) {
                        if typed {
                            n.label.clone_from(name);
                        }
                        continue;
                    }
                    if !n.aliases.iter().any(|a| norm(a) == norm(&n.label)) {
                        let old = n.label.clone();
                        n.aliases.push(old);
                    }
                    n.label.clone_from(name);
                    n.aliases.retain(|a| norm(a) != norm(name));
                }
                Op::A(target, alias) => {
                    let Some(i) = self.resolve(target, None).and_then(|id| self.index(&id)) else { continue };
                    if self.find(alias).is_none() {
                        self.nodes[i].aliases.push(alias.clone());
                    }
                }
                Op::G(group, members) => {
                    let existing = self.groups.iter().find(|x| norm(&x.label) == norm(group)).map(|x| x.id.clone());
                    let id = existing.unwrap_or_else(|| {
                        let id = format!("g{}", self.next_group);
                        self.next_group += 1;
                        self.groups.push(Group { id: id.clone(), label: group.clone() });
                        id
                    });
                    for m in members {
                        if let Some(i) = self.resolve(m, Some(Kind::Node)).and_then(|n| self.index(&n)) {
                            self.nodes[i].group = Some(id.clone());
                        }
                    }
                }
                Op::C(target, quote) => {
                    let Some(id) = self.resolve(target, None) else { continue };
                    self.crop_region(&id, quote.as_deref());
                }
                Op::D(target) => {
                    let Some(id) = self.resolve(target, None) else { continue };
                    let gone = self.subtree(&id);
                    self.nodes.retain(|n| !gone.contains(&n.id));
                    self.edges.retain(|e| !gone.contains(&e.from) && !gone.contains(&e.to));
                }
            }
        }
        self.restore_pinned(pinned);
        if self.extra.contains_key("annotations") {
            self.keep_annotations(self.annotations());
        }
        let used: HashSet<String> = self.nodes.iter().filter_map(|n| n.group.clone()).collect();
        self.groups.retain(|x| used.contains(&x.id));
    }
}

fn utf16_prefix(text: &str, units: usize) -> String {
    let kept: Vec<u16> = text.encode_utf16().take(units).collect();
    String::from_utf16_lossy(&kept)
}

impl NodeData {
    /// Where an imported block sits on its page, as left, top, width and height.
    pub fn at(&self) -> Option<[f64; 4]> {
        let at = self.extra.get("at")?;
        Some([at["x"].as_f64()?, at["y"].as_f64()?, at["w"].as_f64()?, at["h"].as_f64()?])
    }

    /// The imported document a card opens, if it is a document's card.
    pub fn opens(&self) -> Option<&str> {
        self.extra.get("opens").and_then(Value::as_str)
    }

    /// Where an element was put by hand, its top left corner on the board, if it was.
    pub fn placed(&self) -> Option<[f64; 2]> {
        let at = self.extra.get("placed")?;
        Some([at["x"].as_f64()?, at["y"].as_f64()?])
    }

    /// Where a clip was cut from, if this is one.
    pub fn clip(&self) -> Option<Clip> {
        self.extra.get("clip").and_then(|c| serde_json::from_value(c.clone()).ok())
    }

    /// The text layer of an imported block.
    pub fn rows(&self) -> Vec<RegionRow> {
        self.extra.get("rows").and_then(|r| serde_json::from_value(r.clone()).ok()).unwrap_or_default()
    }

    pub fn spans(&self) -> Vec<Span> {
        self.extra.get("spans").and_then(|s| serde_json::from_value(s.clone()).ok()).unwrap_or_default()
    }

    /// What the speaker said of a mark on this, written beside the mark ([`Op::M`] with a quote).
    pub fn caption(&self, mark: &str) -> Option<&str> {
        self.extra.get("captions").and_then(|c| c.get(mark)).and_then(Value::as_str).filter(|c| !c.is_empty())
    }

    fn set_caption(&mut self, mark: &str, text: &str) {
        let text: String = text.trim().chars().take(CAPTION_MAX).collect();
        if text.is_empty() {
            return;
        }
        let mut captions = self.extra.get("captions").and_then(Value::as_object).cloned().unwrap_or_default();
        captions.insert(mark.to_string(), json!(text));
        self.extra.insert("captions".into(), Value::Object(captions));
    }

    fn add_span(&mut self, span: Span) {
        let mut spans = self.spans();
        if !spans.iter().any(|s| s.same(&span)) {
            spans.push(span);
            self.extra.insert("spans".into(), json!(spans));
        }
    }
}

fn looks_like_id(s: &str) -> bool {
    let mut chars = s.chars();
    matches!(chars.next(), Some('n' | 'g')) && !s[1..].is_empty() && chars.all(|c| c.is_ascii_digit())
}

/// Where a clip was cut from: the page picture (as the meeting stores it), the page's size on its board, and
/// the box cut out of it, in the same units.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Clip {
    pub src: String,
    pub pw: f64,
    pub ph: f64,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Clip {
    /// The size the card is drawn at: the box scaled to fit within a card, never enlarged past twice its size.
    pub fn card_size(&self) -> (f64, f64) {
        let k = (CLIP_MAX_W / self.w).min(CLIP_MAX_H / self.h).min(2.0);
        (self.w * k, self.h * k)
    }
}

/// A highlighter pass or a pen line drawn by hand over a page or a clip.
///
/// Its timing came later than the rest and is optional, so older meetings still read and an older app opens
/// newer ones (it drops what it does not know when it writes the board again).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Annotation {
    /// One of [`ANNOTATION_TOOLS`]: a highlighter's colour, or the pen.
    pub tool: String,
    /// On a clip, the clip's id, and the points are shares of its card's width and height, so they stay on it
    /// wherever the card is laid out. Otherwise the points are board positions, as the page never moves.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on: Option<String>,
    pub points: Vec<[f64; 2]>,
    /// A stroke on the board itself may hold on to what it was drawn over, so it moves with it when the board
    /// is laid out again. The points stay board positions, true while the node stood where `at` says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchor: Option<Anchor>,
    /// When the stroke began, in ms since the epoch, so a replay draws it at its moment.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<f64>,
    /// How long the hand took from each point to the next, in ms: one fewer than the points, so a replay draws
    /// the stroke at the pace it was drawn. Empty for a stroke drawn before strokes were timed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dt: Vec<u32>,
    /// The iPad's pens keep a colour, a width and an opacity of their own (round 9): each, when set, is drawn
    /// in place of what [`ANNOTATION_TOOLS`]' tool gives. The tool stays one an older app knows, so it still
    /// draws the stroke, in that tool's own look.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alpha: Option<f32>,
    /// Drawn with the pencil rather than the pen.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pencil: bool,
    /// Per-point pressure weights (same length as `points`) when drawn with pressure sensitivity & nib taper.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pressures: Vec<f32>,
}

/// How a stroke is drawn: its colour (as the light theme has it), opacity, width in board units, and whether it
/// runs under the ink as a highlighter does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub rgb: u32,
    pub alpha: f32,
    pub width: f32,
    pub under: bool,
}

impl Annotation {
    /// How this stroke is drawn: its tool's look, with its own colour, width and opacity where it has them.
    pub fn look(&self) -> Look {
        let (rgb, alpha, width) = crate::compose::annotation_look(&self.tool);
        Look {
            rgb: self.color.unwrap_or(rgb),
            alpha: self.alpha.filter(|a| a.is_finite()).map_or(alpha, |a| a.clamp(0.05, 1.0)),
            width: self.width.filter(|w| w.is_finite() && *w > 0.0).map_or(width, |w| w.min(60.0)),
            under: !is_pen(&self.tool),
        }
    }
}

/// The node a stroke on the board was drawn over, and where that node's box stood (its top left, in board
/// units) when the stroke's points were right.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Anchor {
    pub id: String,
    pub at: [f64; 2],
}

/// How far a box is grown before a stroke is measured against it, so a circle drawn around a line counts.
const ANCHOR_REACH: f64 = 12.0;

/// The node a stroke drawn at these board positions belongs to: the one among `targets` (as
/// [`crate::board_layout::Layout::targets`] gives them) its bounds overlap most, more points inside breaking a
/// tie. None when it is drawn on empty board.
pub fn anchor_for(points: &[[f64; 2]], targets: &[crate::board_layout::Rect]) -> Option<Anchor> {
    let first = points.first()?;
    let (mut x0, mut y0, mut x1, mut y1) = (first[0], first[1], first[0], first[1]);
    for p in points {
        (x0, y0, x1, y1) = (x0.min(p[0]), y0.min(p[1]), x1.max(p[0]), y1.max(p[1]));
    }
    let (cx, cy) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
    let mut best: Option<(&crate::board_layout::Rect, f64, usize, f64)> = None;
    for t in targets {
        let (tx0, ty0, tx1, ty1) = (t.x - ANCHOR_REACH, t.y - ANCHOR_REACH, t.x + t.w + ANCHOR_REACH, t.y + t.h + ANCHOR_REACH);
        let (w, h) = (x1.min(tx1) - x0.max(tx0), y1.min(ty1) - y0.max(ty0));
        if w < 0.0 || h < 0.0 {
            continue;
        }
        // A straight underline has no height; its length still says how much it covers.
        let area = w.max(1.0) * h.max(1.0);
        let inside = points.iter().filter(|p| p[0] >= tx0 && p[0] <= tx1 && p[1] >= ty0 && p[1] <= ty1).count();
        // Still even, as an underline between two rows is: the row it is nearer.
        let far = (t.x - cx).max(cx - t.x - t.w).max(0.0).hypot((t.y - cy).max(cy - t.y - t.h).max(0.0));
        if best.is_none_or(|(_, a, n, d)| area > a || (area == a && (inside > n || (inside == n && far < d)))) {
            best = Some((t, area, inside, far));
        }
    }
    best.map(|(t, _, _, _)| Anchor { id: t.id.clone(), at: [t.x, t.y] })
}

/// Subdivide any stroke segment longer than `max_step` linearly (splitting `dt` proportionally) so partial
/// erasing across straightened 2-point lines or fast sparse strokes cuts cleanly at the crossing point.
pub fn resample_stroke(points: &[[f64; 2]], dt: &[u32], max_step: f64) -> (Vec<[f64; 2]>, Vec<u32>) {
    let (pts, dts, _) = resample_stroke_with_pressures(points, dt, &[], max_step);
    (pts, dts)
}

/// Like [`resample_stroke`], linearly interpolating per-point `pressures` when `pressures.len() == points.len()`.
pub fn resample_stroke_with_pressures(points: &[[f64; 2]], dt: &[u32], pressures: &[f32], max_step: f64) -> (Vec<[f64; 2]>, Vec<u32>, Vec<f32>) {
    if points.len() < 2 || max_step <= 0.0 {
        return (points.to_vec(), dt.to_vec(), pressures.to_vec());
    }
    let has_dt = dt.len() + 1 == points.len();
    let has_p = pressures.len() == points.len();
    let mut out_pts = Vec::with_capacity(points.len());
    let mut out_dt = if has_dt { Vec::with_capacity(dt.len()) } else { vec![] };
    let mut out_p = if has_p { Vec::with_capacity(pressures.len()) } else { vec![] };
    out_pts.push(points[0]);
    if has_p {
        out_p.push(pressures[0]);
    }
    for i in 0..points.len() - 1 {
        let (a, b) = (points[i], points[i + 1]);
        let len = (b[0] - a[0]).hypot(b[1] - a[1]);
        let steps = (len / max_step).ceil().max(1.0) as usize;
        let seg_dt = if has_dt { dt[i] } else { 0 };
        let (pa, pb) = if has_p { (pressures[i], pressures[i + 1]) } else { (1.0, 1.0) };
        let mut used_dt = 0u32;
        for s in 1..=steps {
            let t = s as f64 / steps as f64;
            out_pts.push([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]);
            if has_p {
                out_p.push(pa + (pb - pa) * t as f32);
            }
            if has_dt {
                let d = if s == steps {
                    seg_dt.saturating_sub(used_dt)
                } else {
                    let part = (seg_dt as f64 / steps as f64).round() as u32;
                    used_dt = used_dt.saturating_add(part);
                    part
                };
                out_dt.push(d);
            }
        }
    }
    (out_pts, out_dt, out_p)
}

/// The runs of points an eraser left, `gone` saying for each point whether it took it.
pub fn kept_runs(gone: &[bool]) -> Vec<std::ops::Range<usize>> {
    let mut runs = vec![];
    let mut start = None;
    for (i, g) in gone.iter().enumerate() {
        match (g, start) {
            (false, None) => start = Some(i),
            (true, Some(s)) => {
                runs.push(s..i);
                start = None;
            }
            _ => {}
        }
    }
    if let Some(s) = start {
        runs.push(s..gone.len());
    }
    runs
}

/// The highlighters and the pens a hand annotation is drawn with. "pen" is the red pen, named before there
/// were others, so meetings drawn then still read; black and blue came later.
pub const ANNOTATION_TOOLS: [&str; 6] = ["yellow", "green", "pink", "pen", "pen-black", "pen-blue"];

/// The pens, in the order a palette shows them: black, red, blue.
pub const PENS: [&str; 3] = ["pen-black", "pen", "pen-blue"];

/// Whether a hand annotation tool is a pen, drawn over the ink, rather than a highlighter under it.
pub fn is_pen(tool: &str) -> bool {
    tool == "pen" || tool.starts_with("pen-")
}

pub const CLIP_MAX_W: f64 = 360.0;
pub const CLIP_MAX_H: f64 = 300.0;

/// How close in meaning each node is to a line, for choosing which topics a large board shows in full
/// ([`Graph::describe_within_ranked`]).
#[derive(Clone, Debug, Default)]
pub struct Relevance {
    /// A cosine by node id; a node without one counts as 0.
    pub cosine: std::collections::HashMap<String, f32>,
    /// What a topic holding every letter pair of the line adds to its best cosine.
    pub word_weight: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Ref {
    Id(String),
    Name(String),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Op {
    N(String),
    T(String),
    L(Ref, String),
    /// Question or formula, optionally beside something.
    Attached(Kind, Option<Ref>, String),
    K(Ref, String),
    /// A mark, optionally on a quoted word or, if the flag is set, the sentence around it.
    M(Ref, String, Option<(String, bool)>),
    /// A mark with what the speaker said of it, written in the mark's red beside it: `M n3 圈出 注 「就它」`.
    Said(Ref, String, String),
    H(Ref),
    I(Ref, String),
    E(Ref, Ref, Option<String>),
    X(Ref, Ref),
    R(Ref, String),
    /// A name typed by hand, written as typed: unlike `R`, a change of case, punctuation or spacing alone is made
    /// too. Never read from an answer (`parse_ops` has no word for it), so a model's rename cannot undo how someone
    /// wrote a name; empty words change nothing.
    Spelled(Ref, String),
    A(Ref, String),
    G(String, Vec<Ref>),
    D(Ref),
    /// Cut an imported block out of its page as a clip card: the whole block, or the lines holding a quote.
    C(Ref, Option<String>),
}

struct Tok {
    quoted: bool,
    text: String,
}

fn tokens(line: &str) -> Vec<Tok> {
    let mut out = vec![];
    let mut rest = line.trim_start();
    while !rest.is_empty() {
        if let Some(body) = rest.strip_prefix('「') {
            if let Some(end) = body.find('」') {
                out.push(Tok { quoted: true, text: body[..end].trim().to_string() });
                rest = body[end + '」'.len_utf8()..].trim_start();
                continue;
            }
        }
        let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
        let (word, tail) = rest.split_at(end);
        // Arrows and colons only exist to guide the model.
        if word != "->" && word != ":" {
            out.push(Tok { quoted: false, text: word.to_string() });
        }
        rest = tail.trim_start();
    }
    out
}

fn reference(t: Option<&Tok>) -> Option<Ref> {
    let t = t.filter(|t| !t.text.is_empty())?;
    Some(if t.quoted { Ref::Name(t.text.clone()) } else { Ref::Id(t.text.clone()) })
}

/// Parse model output. Bad lines are skipped so one error does not ruin the batch.
pub fn parse_ops(text: &str) -> Vec<Op> {
    let mut ops = vec![];
    for raw in text.split('\n') {
        let line = raw.trim();
        if line.is_empty() || line == "-" || line == "END" {
            continue;
        }
        let toks = tokens(line);
        let Some((head, rest)) = toks.split_first() else { continue };
        if head.quoted {
            continue;
        }
        let a = reference(rest.first());
        let b = reference(rest.get(1));
        let first = rest.first().map(|t| t.text.clone()).filter(|t| !t.is_empty());
        let second = rest.get(1).map(|t| t.text.clone()).filter(|t| !t.is_empty());
        let op = match head.text.as_str() {
            "N" => first.map(Op::N),
            "T" => first.map(Op::T),
            "H" => a.map(Op::H),
            "D" => a.map(Op::D),
            "C" => a.map(|a| Op::C(a, rest.get(1).filter(|t| t.quoted && !t.text.is_empty()).map(|t| t.text.clone()))),
            "E" => a.zip(b).map(|(a, b)| Op::E(a, b, rest.get(2).map(|t| t.text.clone()).filter(|t| !t.is_empty()))),
            "X" => a.zip(b).map(|(a, b)| Op::X(a, b)),
            "R" => a.zip(second).map(|(a, s)| Op::R(a, s)),
            "A" => a.zip(second).map(|(a, s)| Op::A(a, s)),
            "L" => a.zip(second).map(|(a, s)| Op::L(a, s)),
            "K" => a.zip(second).map(|(a, s)| Op::K(a, s)),
            "Q" | "F" => {
                let kind = if head.text == "Q" { Kind::Question } else { Kind::Formula };
                if rest.len() >= 2 && second.is_some() {
                    second.map(|s| Op::Attached(kind, a, s))
                } else {
                    first.map(|s| Op::Attached(kind, None, s))
                }
            }
            "M" => a.zip(second.filter(|s| MARKS.contains(&s.as_str()))).map(|(a, s)| {
                let sentence = rest.get(2).is_some_and(|t| t.text == "句" && !t.quoted);
                let said = rest.get(2).is_some_and(|t| t.text == "注" && !t.quoted);
                let quote = rest.get(if sentence || said { 3 } else { 2 }).filter(|t| t.quoted && !t.text.is_empty());
                match quote {
                    Some(q) if said => Op::Said(a, s, q.text.clone()),
                    _ => Op::M(a, s, quote.map(|t| (t.text.clone(), sentence))),
                }
            }),
            "I" => a.zip(second.filter(|s| ICONS.contains(&s.as_str()))).map(|(a, s)| Op::I(a, s)),
            "G" if rest.len() > 1 => {
                first.map(|g| Op::G(g, rest[1..].iter().filter_map(|t| reference(Some(t))).collect()))
            }
            _ => None,
        };
        ops.extend(op);
    }
    ops
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Utterance {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speaker: Option<String>,
    pub text: String,
    /// What was circled on the board while this was said, as node ids, first circled first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pointing: Vec<String>,
}

impl Utterance {
    fn line(&self, english: bool) -> String {
        let colon = if english { ": " } else { "：" };
        self.speaker.as_ref().map_or_else(|| self.text.clone(), |s| format!("{s}{colon}{}", self.text))
    }
}

pub fn is_han(c: char) -> bool {
    matches!(c as u32,
        0x2E80..=0x2E99 | 0x2E9B..=0x2EF3 | 0x2F00..=0x2FD5 | 0x3005 | 0x3007 | 0x3021..=0x3029
        | 0x3038..=0x303B | 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFA6D | 0xFA70..=0xFAD9
        | 0x20000..=0x323AF)
}

/// Han characters weigh 6:1 against Latin letters, so a Chinese meeting full of English terms stays Chinese.
pub fn is_english<'a>(texts: impl Iterator<Item = &'a str>) -> bool {
    let (mut han, mut latin) = (0_usize, 0_usize);
    for t in texts {
        han += t.chars().filter(|c| is_han(*c)).count();
        latin += t.chars().filter(char::is_ascii_alphabetic).count();
    }
    latin > 0 && han * 6 < latin
}

pub fn board_is_english(recent: &[Utterance], next: &Utterance) -> bool {
    is_english(recent.iter().chain([next]).map(|u| u.text.as_str()))
}

/// Said first to the model in an English meeting, in English: a Chinese reminder to write English was itself
/// the Chinese that a 4B model copied into the board (an English import drew "return in下午").
const ENGLISH_BOARD: &str = "This meeting is in English: write every name, item, question and note on the board in English, in the speakers' own words, and never translate anything into Chinese. Names 1 to 4 words, items at most 8 words.";

/// The words a mark is shown by on an English board; the command words stay what the model writes.
fn mark_in_english(mark: &str) -> &str {
    match mark {
        "划掉" => "struck out",
        "圈出" => "circled",
        "下划线" => "underlined",
        "星标" => "starred",
        "高亮" => "highlighted",
        other => other,
    }
}

fn icon_in_english(icon: &str) -> &str {
    match icon {
        "数据库" => "database",
        "表格" => "table",
        "手机" => "phone",
        "人" => "person",
        "服务器" => "server",
        "文档" => "document",
        "云" => "cloud",
        "图表" => "chart",
        "消息" => "message",
        "待办" => "to-do",
        "完成" => "done",
        other => other,
    }
}

/// A letter of a script other than the meeting's own: Chinese characters, kana or Hangul in an English
/// meeting; kana or Hangul in a Chinese one (Chinese characters are its own).
pub fn is_foreign_letter(c: char, english: bool) -> bool {
    let kana_or_hangul = matches!(c as u32,
        0x1100..=0x11FF | 0x3040..=0x30FF | 0x3130..=0x318F | 0x31F0..=0x31FF | 0xA960..=0xA97F | 0xAC00..=0xD7AF
        | 0xD7B0..=0xD7FF | 0xFF66..=0xFF9F);
    kana_or_hangul || (english && is_han(c))
}

/// The runs of [`is_foreign_letter`] letters in `text`, in order: "return in下午" gives ["下午"].
pub fn foreign_runs(text: &str, english: bool) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    let mut run = String::new();
    for c in text.chars().chain(['\n']) {
        if is_foreign_letter(c, english) {
            run.push(c);
        } else if !run.is_empty() {
            out.push(std::mem::take(&mut run));
        }
    }
    out
}

/// The most a line can point at; past that, the latest circled count.
pub const MAX_POINTED: usize = 8;

/// 「当前手指着：n4（库存服务）、n5（Redis）」, for what is still on the board, as the older app said it.
fn pointing_line(g: &Graph, ids: &[String], english: bool) -> Option<String> {
    let live: Vec<&Node> = ids.iter().filter_map(|id| g.nodes.iter().find(|n| &n.id == id)).collect();
    let shown: Vec<String> = live[live.len().saturating_sub(MAX_POINTED)..]
        .iter()
        .map(|n| {
            let name: String = n.label.chars().take(16).collect();
            let more = if n.label.chars().count() > 16 { "…" } else { "" };
            if english { format!("{} ({name}{more})", n.id) } else { format!("{}（{name}{more}）", n.id) }
        })
        .collect();
    (!shown.is_empty()).then(|| if english { format!("Pointing at now: {}", shown.join(", ")) } else { format!("当前手指着：{}", shown.join("、")) })
}

/// [`user_message`] within `budget` characters: the earlier lines keep at most a quarter of it, the oldest
/// going first, and the board gets the rest, described around the new line ([`Graph::describe_within`]). What
/// fits is word for word what [`user_message`] writes.
pub fn user_message_within(g: &Graph, recent: &[Utterance], next: &Utterance, budget: usize) -> String {
    user_message_ranked(g, recent, next, budget, None)
}

/// [`user_message_within`], the board's topics ranked by `relevance` when it is given ([`Graph::describe_within_ranked`]).
pub fn user_message_ranked(g: &Graph, recent: &[Utterance], next: &Utterance, budget: usize, relevance: Option<&Relevance>) -> String {
    let (recent, board) = within(recent, next, budget);
    let english = board_is_english(recent, next);
    message_with(g, recent, next, &g.describe_within_ranked(board, &next.text, &next.pointing, english, relevance))
}

/// How many characters of `budget` [`user_message_within`] leaves the board.
pub fn board_room(recent: &[Utterance], next: &Utterance, budget: usize) -> usize {
    within(recent, next, budget).1
}

/// The earlier lines kept, at most a quarter of `budget`, and the room left for the board.
fn within<'a>(recent: &'a [Utterance], next: &Utterance, budget: usize) -> (&'a [Utterance], usize) {
    let english = board_is_english(recent, next);
    let mut from = 0;
    while from < recent.len() && recent[from..].iter().map(|u| u.line(english).chars().count() + 1).sum::<usize>() > budget / 4 {
        from += 1;
    }
    let recent = &recent[from..];
    let english = board_is_english(recent, next);
    let spoken: usize = recent.iter().chain([next]).map(|u| u.line(english).chars().count() + 1).sum();
    (recent, budget.saturating_sub(spoken).max(budget / 3))
}

pub fn user_message(g: &Graph, recent: &[Utterance], next: &Utterance) -> String {
    message_with(g, recent, next, &g.describe_in(board_is_english(recent, next)))
}

/// The line to draw, the board and the lines before it, as the model is asked; all in English for an English
/// meeting, so nothing in a turn's own words is Chinese.
fn message_with(g: &Graph, recent: &[Utterance], next: &Utterance, board: &str) -> String {
    let english = board_is_english(recent, next);
    let mut parts = vec![];
    if english {
        parts.push(ENGLISH_BOARD.to_string());
    }
    parts.push(if english { format!("Board:\n{board}") } else { format!("白板：\n{board}") });
    if !recent.is_empty() {
        let lines: Vec<String> = recent.iter().map(|u| pointing_line(g, &u.pointing, english).map_or_else(|| u.line(english), |p| format!("{p}\n{}", u.line(english)))).collect();
        let head = if english { "Earlier (already drawn):" } else { "前文（已经画过了）：" };
        parts.push(format!("{head}\n{}", lines.join("\n")));
    }
    // Only when something is circled, so the prompt is otherwise exactly what the evaluation measured.
    if let Some(pointed) = pointing_line(g, &next.pointing, english) {
        parts.push(pointed);
    }
    parts.push(if english { format!("New line: {}", next.line(english)) } else { format!("新的一句：{}", next.line(english)) });
    parts.join("\n")
}

/// GBNF built from the current board, so the model cannot name a node that does not exist.
pub fn grammar(g: &Graph, max_ops: usize, english: bool) -> String {
    grammar_with_name_limit(g, max_ops, if english { 48 } else { 20 })
}

/// Leave room for an action's owner, deadline and numerical condition in one Chinese label.
pub fn grammar_for_local_board(g: &Graph, max_ops: usize, english: bool) -> String {
    grammar_for_local_board_keeping(g, max_ops, english, &[])
}

/// The most words in another script an English turn's grammar lists by name (see below).
const KEPT_WORDS: usize = 64;

/// The ids as one GBNF expression, a prefix trie of their characters (`"n" ("1" ("2" | "3")? | "2")`)
/// rather than a flat list, so the model keeps only a few grammar stacks alive on long boards.
pub fn id_tree(ids: &[&str]) -> String {
    let mut firsts: Vec<char> = vec![];
    for c in ids.iter().filter_map(|id| id.chars().next()) {
        if !firsts.contains(&c) {
            firsts.push(c);
        }
    }
    let literal = |c: char| match c {
        '"' => "\"\\\"\"".to_string(),
        '\\' => "\"\\\\\"".to_string(),
        c => format!("\"{c}\""),
    };
    firsts
        .into_iter()
        .map(|c| {
            let rests: Vec<&str> = ids.iter().filter_map(|id| id.strip_prefix(c)).collect();
            let ends = rests.contains(&"");
            let longer: Vec<&str> = rests.into_iter().filter(|rest| !rest.is_empty()).collect();
            if longer.is_empty() {
                literal(c)
            } else {
                format!("{} ({}){}", literal(c), id_tree(&longer), if ends { "?" } else { "" })
            }
        })
        .collect::<Vec<_>>()
        .join(" | ")
}

/// [`grammar_for_local_board`], and in an English meeting the board's words may not be written in Chinese
/// characters, kana or Hangul: a 4B model wrote "return in下午" and "room on右" on an English board.
/// Only the words in those scripts that the meeting itself has are allowed, whole: those in `keep` (what was
/// said, the glossary, the people) and those already on the board, so a person written in Chinese characters
/// can still be written.
pub fn grammar_for_local_board_keeping(g: &Graph, max_ops: usize, english: bool, keep: &[String]) -> String {
    let mut grammar = grammar_local_with_name_limit(g, max_ops, if english { 48 } else { 30 });
    if english {
        let mut words: Vec<String> = vec![];
        let on_board = g.nodes.iter().flat_map(|n| std::iter::once(&n.label).chain(&n.aliases)).chain(g.edges.iter().filter_map(|e| e.label.as_ref())).chain(g.groups.iter().map(|x| &x.label));
        for word in keep.iter().chain(on_board).flat_map(|t| foreign_runs(t, true)) {
            if !words.contains(&word) && words.len() < KEPT_WORDS {
                words.push(word);
            }
        }
        // Longest first, so a longer kept word is not cut short by one that begins it.
        words.sort_by_key(|w| std::cmp::Reverse(w.chars().count()));
        let letter = format!("[^「」\\n{}]", FOREIGN_RANGES);
        let char_rule = if words.is_empty() {
            format!("ch ::= {letter}")
        } else {
            format!("ch ::= {letter} | {}", words.iter().map(|w| format!("\"{w}\"")).collect::<Vec<_>>().join(" | "))
        };
        grammar = grammar.replace("[^「」\\n]", "ch");
        grammar.push('\n');
        grammar.push_str(&char_rule);
    }
    grammar
}

/// [`is_foreign_letter`] for an English meeting, as GBNF character ranges.
const FOREIGN_RANGES: &str = "\\u1100-\\u11FF\\u2E80-\\u2FDF\\u3005-\\u3007\\u3021-\\u3029\\u3038-\\u303B\\u3040-\\u30FF\\u3130-\\u318F\\u31F0-\\u31FF\\u3400-\\u4DBF\\u4E00-\\u9FFF\\uA960-\\uA97F\\uAC00-\\uD7FF\\uF900-\\uFAFF\\uFF66-\\uFF9F\\U00020000-\\U000323AF";

fn grammar_local_with_name_limit(g: &Graph, max_ops: usize, name_max: usize) -> String {
    let ids: Vec<&str> = g.nodes.iter().map(|n| n.id.as_str()).collect();
    let non_note_ids: Vec<&str> = g.nodes.iter().filter(|n| n.kind != Kind::Note).map(|n| n.id.as_str()).collect();
    let has_nodes = !ids.is_empty();
    let has_edges = !g.edges.is_empty();
    let existing_tree = has_nodes.then(|| id_tree(&ids));
    let reference = match &existing_tree {
        Some(tree) => format!("ref ::= name | {tree}"),
        None => "ref ::= name".to_string(),
    };
    let restrict_parents = non_note_ids.len() < ids.len();
    let parent_ref_name = if restrict_parents { "parent-ref" } else { "ref" };
    let alt = |xs: &[&str]| xs.iter().map(|x| format!("\"{x}\"")).collect::<Vec<_>>().join(" | ");
    let has_source = g.nodes.iter().any(|n| matches!(n.kind, Kind::Region | Kind::Clip));
    let crop = g.nodes.iter().any(|n| n.kind == Kind::Region);
    let mut ops = if has_edges {
        "op ::= e | x | gr | t | l | q | f | k | m | i".to_string()
    } else {
        "op ::= e | gr | t | l | q | f | k | m | i".to_string()
    };
    if has_source {
        ops.push_str(" | h");
    }
    if has_nodes {
        ops.push_str(" | r | a | d");
    }
    if crop {
        ops.push_str(" | c");
    }
    let m_rule = if has_source {
        format!("m ::= \"M \" ref \" \" ({}) (\" \" (\"句 \" | \"注 \")? quote)?", alt(&MARKS))
    } else {
        format!("m ::= \"M \" ref \" \" ({}) (\" 注 \" quote)?", alt(&MARKS))
    };
    let mut rules = vec![
        format!("root ::= \"-\" | op (\"\\n\" op){{0,{}}}", max_ops - 1),
        ops,
        "e ::= \"E \" ref \" -> \" ref (\" : \" name)?".into(),
    ];
    if has_edges {
        rules.push("x ::= \"X \" existing \" -> \" existing".into());
    }
    rules.extend([
        "gr ::= \"G \" name (\" \" ref){1,6}".into(),
        "t ::= \"T \" name".into(),
        format!("l ::= \"L \" {parent_ref_name} \" \" name"),
        "q ::= \"Q \" (ref \" \")? name".into(),
        "f ::= \"F \" (ref \" \")? name".into(),
        format!("k ::= \"K \" {parent_ref_name} \" \" name"),
        m_rule,
        "quote ::= \"「\" [^「」\\n]{1,40} \"」\"".into(),
        format!("i ::= \"I \" ref \" \" ({})", alt(&ICONS)),
    ]);
    if has_source {
        rules.push("h ::= \"H \" ref".into());
    }
    if has_nodes {
        rules.push("r ::= \"R \" existing \" \" name".into());
        rules.push("a ::= \"A \" existing \" \" name".into());
        rules.push("d ::= \"D \" existing".into());
        if let Some(tree) = existing_tree {
            rules.push(format!("existing ::= {tree}"));
        }
    }
    rules.push(reference);
    if restrict_parents {
        let parent_ref = if non_note_ids.is_empty() {
            "parent-ref ::= name".to_string()
        } else {
            format!("parent-ref ::= name | {}", id_tree(&non_note_ids))
        };
        rules.push(parent_ref);
    }
    rules.push(format!("name ::= \"「\" [^「」\\n]{{1,{name_max}}} \"」\""));
    if crop {
        rules.push("c ::= \"C \" ref (\" \" quote)?".into());
    }
    rules.join("\n")
}

fn grammar_with_name_limit(g: &Graph, max_ops: usize, name_max: usize) -> String {
    let mut ids: Vec<String> = g.nodes.iter().map(|n| format!("\"{}\"", n.id)).collect();
    // Longest first, so n1 cannot take the prefix of n12.
    ids.sort_by_key(|id| std::cmp::Reverse(id.len()));
    let reference = if ids.is_empty() { "ref ::= name".to_string() } else { format!("ref ::= name | {}", ids.join(" | ")) };
    let alt = |xs: &[&str]| xs.iter().map(|x| format!("\"{x}\"")).collect::<Vec<_>>().join(" | ");
    // Cutting a clip is offered only where there is imported text to cut it from.
    let crop = g.nodes.iter().any(|n| n.kind == Kind::Region);
    let mut rules = vec![
        format!("root ::= \"-\" | op (\"\\n\" op){{0,{}}}", max_ops - 1),
        format!("op ::= e | x | gr | t | l | q | f | k | m | i | h | r | a | d{}", if crop { " | c" } else { "" }),
        "e ::= \"E \" ref \" -> \" ref (\" : \" name)?".into(),
        "x ::= \"X \" ref \" -> \" ref".into(),
        "gr ::= \"G \" name (\" \" ref){1,6}".into(),
        "t ::= \"T \" name".into(),
        "l ::= \"L \" ref \" \" name".into(),
        "q ::= \"Q \" (ref \" \")? name".into(),
        "f ::= \"F \" (ref \" \")? name".into(),
        "k ::= \"K \" ref \" \" name".into(),
        format!("m ::= \"M \" ref \" \" ({}) (\" \" (\"句 \" | \"注 \")? quote)?", alt(&MARKS)),
        "quote ::= \"「\" [^「」\\n]{1,40} \"」\"".into(),
        format!("i ::= \"I \" ref \" \" ({})", alt(&ICONS)),
        "h ::= \"H \" ref".into(),
        "r ::= \"R \" ref \" \" name".into(),
        "a ::= \"A \" ref \" \" name".into(),
        "d ::= \"D \" ref".into(),
        reference,
        format!("name ::= \"「\" [^「」\\n]{{1,{name_max}}} \"」\""),
    ];
    if crop {
        rules.push("c ::= \"C \" ref (\" \" quote)?".into());
    }
    rules.join("\n")
}

#[cfg(test)]
mod pen_tests {
    use super::*;

    #[test]
    fn an_eraser_taking_part_of_a_stroke_leaves_the_rest_as_strokes_of_their_own() {
        assert_eq!(kept_runs(&[false, false, true, false, true, true, false]), [0..2, 3..4, 6..7]);
        assert_eq!(kept_runs(&[true, true]), []);
        let mut g = Graph::default();
        let line = |n: usize| (0..n).map(|i| [i as f64, 0.0]).collect::<Vec<_>>();
        g.annotate(Annotation { tool: "pen-black".into(), points: line(6), at: Some(100.0), dt: vec![10, 20, 30, 40, 50], color: Some(0xff), ..Default::default() });
        g.annotate(Annotation { tool: "yellow".into(), points: line(3), ..Default::default() });
        g.cut_strokes(&[(0, vec![0..2, 3..6]), (1, vec![0..1])]);
        let all = g.annotations();
        assert_eq!(all.len(), 2, "the highlighter had no piece of two points left");
        assert_eq!((all[0].points.len(), all[0].dt.as_slice(), all[0].at), (2, &[10][..], Some(100.0)));
        assert_eq!((all[1].points[0], all[1].dt.as_slice(), all[1].at), ([3.0, 0.0], &[40, 50][..], None));
        assert!(all.iter().all(|a| a.color == Some(0xff)), "each piece keeps the stroke's look");
    }

    #[test]
    fn resampled_straight_line_splits_cleanly_in_the_middle() {
        let mut g = Graph::default();
        g.annotate(Annotation { tool: "pen-black".into(), points: vec![[0.0, 0.0], [100.0, 0.0]], at: Some(50.0), dt: vec![200], ..Default::default() });
        let (pts, dt) = resample_stroke(&g.annotations()[0].points, &g.annotations()[0].dt, 5.0);
        assert_eq!(pts.len(), 21);
        assert_eq!(dt.iter().sum::<u32>(), 200);
        let gone: Vec<bool> = pts.iter().map(|p| p[0] >= 45.0 && p[0] <= 55.0).collect();
        let runs = kept_runs(&gone);
        g.cut_strokes_resampled(&[(0, pts, dt, runs)]);
        let after = g.annotations();
        assert_eq!(after.len(), 2, "erasing across a 2-point straight line must split it into two");
        assert!(after[0].points.last().unwrap()[0] < 45.0);
        assert!(after[1].points.first().unwrap()[0] > 55.0);
    }

    #[test]
    fn partial_erase_on_clip_and_moved_anchor_preserves_local_coordinates() {
        // Clip stroke is stored in 0..1 local card coordinates; erasing via board coordinates must keep 0..1 range.
        let mut g = Graph::default();
        let cid = g.add_clip("card", "", &Clip { src: String::new(), pw: 900.0, ph: 1200.0, x: 0.0, y: 0.0, w: 100.0, h: 50.0 });
        let card = crate::board_layout::Rect { id: cid.clone(), x: 300.0, y: 200.0, w: 100.0, h: 50.0, ..Default::default() };
        g.annotate(Annotation { tool: "pen-black".into(), on: Some(cid), points: vec![[0.0, 0.5], [1.0, 0.5]], dt: vec![100], ..Default::default() });
        let a = g.annotations()[0].clone();
        let step = 5.0 / card.w.max(card.h);
        let (local_pts, local_dt) = resample_stroke(&a.points, &a.dt, step);
        let temp = Annotation { points: local_pts.clone(), dt: local_dt.clone(), ..a.clone() };
        let board_pts = crate::compose::annotation_points(&temp, &[card.clone()], &[]).unwrap();
        let gone: Vec<bool> = board_pts.iter().map(|p| p[0] >= 345.0 && p[0] <= 355.0).collect();
        let runs = kept_runs(&gone);
        g.cut_strokes_resampled(&[(0, local_pts, local_dt, runs)]);
        let pieces = g.annotations();
        assert_eq!(pieces.len(), 2);
        assert!(pieces.iter().all(|p| p.points.iter().all(|pt| (0.0..=1.0).contains(&pt[0]) && (0.0..=1.0).contains(&pt[1]))), "clip points stay normalized in 0..1");

        // Anchored stroke whose target moved by (200, 100): stored points must remain in original anchor space.
        let moved = crate::board_layout::Rect { id: "n1".into(), x: 300.0, y: 200.0, w: 40.0, h: 20.0, ..Default::default() };
        let mut g2 = Graph::default();
        g2.annotate(Annotation { tool: "pen-black".into(), anchor: Some(Anchor { id: "n1".into(), at: [100.0, 100.0] }), points: vec![[100.0, 100.0], [140.0, 100.0]], ..Default::default() });
        let a2 = g2.annotations()[0].clone();
        let (local_pts2, local_dt2) = resample_stroke(&a2.points, &a2.dt, 5.0);
        let temp2 = Annotation { points: local_pts2.clone(), dt: local_dt2.clone(), ..a2.clone() };
        let board_pts2 = crate::compose::annotation_points(&temp2, &[], &[moved]).unwrap();
        let gone2: Vec<bool> = board_pts2.iter().map(|p| p[0] >= 315.0 && p[0] <= 325.0).collect();
        let runs2 = kept_runs(&gone2);
        g2.cut_strokes_resampled(&[(0, local_pts2, local_dt2, runs2)]);
        let pieces2 = g2.annotations();
        assert_eq!(pieces2.len(), 2);
        assert!(pieces2.iter().all(|p| p.points.iter().all(|pt| (100.0..=140.0).contains(&pt[0]))), "anchored points stay in anchor space");
    }

    #[test]
    fn partial_erase_preserves_interpolated_pressures() {
        let mut g = Graph::default();
        g.annotate(Annotation {
            tool: "pen-black".into(),
            points: vec![[0.0, 0.0], [100.0, 0.0]],
            dt: vec![200],
            pressures: vec![0.4, 1.4],
            ..Default::default()
        });
        let a = g.annotations()[0].clone();
        let (pts, dt, pr) = resample_stroke_with_pressures(&a.points, &a.dt, &a.pressures, 10.0);
        assert_eq!(pts.len(), 11);
        assert_eq!(pr.len(), 11);
        assert!((pr[0] - 0.4).abs() < 1e-4 && (pr[5] - 0.9).abs() < 1e-4 && (pr[10] - 1.4).abs() < 1e-4);
        let gone: Vec<bool> = pts.iter().map(|p| (45.0..=55.0).contains(&p[0])).collect();
        g.cut_strokes_resampled_pressured(&[(0, pts, dt, pr, kept_runs(&gone))]);
        let after = g.annotations();
        assert_eq!(after.len(), 2);
        assert_eq!(after[0].pressures.len(), after[0].points.len());
        assert_eq!(after[1].pressures.len(), after[1].points.len());
        assert!(after[0].pressures.last().copied().unwrap() < 0.85);
        assert!(after[1].pressures.first().copied().unwrap() > 0.95);
    }

    #[test]
    fn a_stroke_with_its_own_look_round_trips_and_older_strokes_keep_their_tools_look() {
        // Saved before strokes had a look of their own: no new fields, and none written back.
        let old: Annotation = serde_json::from_value(serde_json::json!({ "tool": "pen-blue", "points": [[1.0, 2.0], [3.0, 4.0]] })).unwrap();
        assert_eq!((old.color, old.width, old.alpha, old.pencil), (None, None, None, false));
        let (rgb, alpha, width) = crate::compose::annotation_look("pen-blue");
        assert_eq!(old.look(), Look { rgb, alpha, width, under: false });
        let written = serde_json::to_value(&old).unwrap();
        assert!(["color", "width", "alpha", "pencil"].iter().all(|k| written.get(k).is_none()), "{written}");
        // The iPad's pencil in a colour of its own: read back as written, and drawn in it.
        let pencil = Annotation { tool: "pen-black".into(), points: vec![[0.0, 0.0], [9.0, 9.0]], color: Some(0x12_34_56), width: Some(4.0), alpha: Some(0.9), pencil: true, ..Default::default() };
        let back: Annotation = serde_json::from_value(serde_json::to_value(&pencil).unwrap()).unwrap();
        assert_eq!(back, pencil);
        assert_eq!(back.look(), Look { rgb: 0x12_34_56, alpha: 0.9, width: 4.0, under: false });
        // A highlighter stays under the ink whatever its colour; an opacity or width out of reason is held in it.
        let marker = Annotation { tool: "yellow".into(), color: Some(0xff_00_00), alpha: Some(7.0), width: Some(-1.0), ..Default::default() };
        let look = marker.look();
        assert!(look.under && look.rgb == 0xff_00_00 && look.alpha == 1.0 && look.width == crate::compose::annotation_look("yellow").2);
        // An older app reads the new stroke as its tool, as it knows nothing of the rest.
        let graph: Graph = serde_json::from_value(serde_json::json!({ "nodes": [], "edges": [], "groups": [], "nextNode": 1, "nextGroup": 1, "annotations": [serde_json::to_value(&pencil).unwrap()] })).unwrap();
        assert_eq!(graph.annotations(), [pencil]);
    }

    #[test]
    fn black_and_blue_pens_round_trip_beside_the_old_red_pen_and_highlighters() {
        // A board saved before there were black and blue pens: its red pen and highlighter read as they were.
        let old: Graph = serde_json::from_value(serde_json::json!({
            "nodes": [], "edges": [], "groups": [], "nextNode": 1, "nextGroup": 1,
            "annotations": [{ "tool": "pen", "points": [[1.0, 2.0], [3.0, 4.0]] }, { "tool": "yellow", "points": [[0.1, 0.5], [0.9, 0.5]] }]
        }))
        .unwrap();
        let tools = |g: &Graph| g.annotations().iter().map(|a| a.tool.clone()).collect::<Vec<_>>();
        assert_eq!(tools(&old), ["pen", "yellow"]);
        let mut g = old.clone();
        for pen in ["pen-black", "pen-blue"] {
            g.annotate(Annotation { tool: pen.into(), on: None, points: vec![[10.0, 10.0], [40.0, 12.0]], anchor: None, ..Default::default() });
        }
        let again: Graph = serde_json::from_value(serde_json::to_value(&g).unwrap()).unwrap();
        assert_eq!(tools(&again), ["pen", "yellow", "pen-black", "pen-blue"]);
        assert_eq!(again.annotations()[0], old.annotations()[0], "the old red line is untouched");
        assert!(ANNOTATION_TOOLS.iter().all(|t| PENS.contains(t) || ["yellow", "green", "pink"].contains(t)));
    }

    #[test]
    fn a_board_drawn_on_by_hand_has_annotations() {
        let mut g = Graph::default();
        assert!(!g.has_annotations(), "an empty board has none");
        g.annotate(Annotation { tool: "pen-black".into(), on: None, points: vec![[1.0, 1.0], [5.0, 5.0]], anchor: None, ..Default::default() });
        assert!(g.has_annotations(), "a pen stroke on the board itself counts");
    }

    fn rect(id: &str, x: f64, y: f64, w: f64, h: f64) -> crate::board_layout::Rect {
        crate::board_layout::Rect { id: id.into(), x, y, w, h }
    }

    #[test]
    fn a_stroke_holds_on_to_what_it_was_drawn_over() {
        let targets = [rect("n1", 100.0, 100.0, 200.0, 30.0), rect("n2", 100.0, 140.0, 200.0, 30.0)];
        // An underline between the rows, nearer the first: both reach it, the nearer has it.
        let under = anchor_for(&[[110.0, 133.0], [290.0, 133.0]], &targets).unwrap();
        assert_eq!(under, Anchor { id: "n1".into(), at: [100.0, 100.0] });
        // A circle around the second row.
        let circle = [[95.0, 138.0], [305.0, 138.0], [305.0, 172.0], [95.0, 172.0], [95.0, 138.0]];
        assert_eq!(anchor_for(&circle, &targets).unwrap().id, "n2");
        assert_eq!(anchor_for(&[[600.0, 600.0], [650.0, 640.0]], &targets), None, "empty board: no anchor");
        assert_eq!(anchor_for(&[], &targets), None);
    }

    #[test]
    fn an_anchor_is_saved_only_when_there_is_one() {
        let mut g = Graph::default();
        g.annotate(Annotation { tool: "pen".into(), on: None, points: vec![[1.0, 1.0], [5.0, 5.0]], anchor: None, ..Default::default() });
        g.annotate(Annotation { tool: "pen".into(), on: None, points: vec![[1.0, 1.0], [5.0, 5.0]], anchor: Some(Anchor { id: "n1".into(), at: [0.0, 2.0] }), ..Default::default() });
        let saved = serde_json::to_value(&g).unwrap();
        assert!(saved["annotations"][0].get("anchor").is_none());
        assert_eq!(saved["annotations"][1]["anchor"], serde_json::json!({ "id": "n1", "at": [0.0, 2.0] }));
        let back: Graph = serde_json::from_value(saved).unwrap();
        assert_eq!(back.annotations(), g.annotations());
    }

    #[test]
    fn local_grammar_uses_id_trie_and_omits_source_only_rules_when_absent() {
        let mut g = Graph::default();
        let ops: String = (1..=105).map(|i| format!("T 「Topic {i}」\n")).collect();
        g.apply(&parse_ops(&ops));
        let local = grammar_for_local_board_keeping(&g, 8, false, &[]);
        assert!(local.contains("ref ::= name | \"n\" ("), "expected prefix trie: {local}");
        assert!(!local.contains(" | \"n105\" | \"n104\""), "flat list should be compressed");
        assert!(!local.contains("h ::= "), "non-source board omits H rule");
        assert!(!local.contains("\"句 \""), "non-source board omits sentence range marker");
        assert!(local.contains("\" 注 \""), "spoken mark note stays allowed");
        assert!(!local.contains("c ::= "), "non-source board omits crop rule");

        g.nodes.push(Ordered::new(NodeData {
            id: "n200".into(),
            label: "Abstract".into(),
            aliases: vec![],
            kind: Kind::Region,
            parent: None,
            group: None,
            marks: vec![],
            icon: None,
            ink: "ink".into(),
            extra: Default::default(),
        }));
        let with_source = grammar_for_local_board_keeping(&g, 8, false, &[]);
        assert!(with_source.contains("h ::= \"H \" ref"), "source board restores H rule");
        assert!(with_source.contains("\"句 \""), "source board restores sentence range marker");
        assert!(with_source.contains("c ::= \"C \" ref"), "region board restores crop rule");
    }

    #[test]
    fn local_grammar_gates_mutation_ops_by_board_state() {
        let empty = grammar_for_local_board_keeping(&Graph::default(), 8, false, &[]);
        for absent in ["\nx ::= ", "\nr ::= ", "\na ::= ", "\nd ::= ", "\nh ::= ", "\nc ::= ", "\nexisting ::= "] {
            assert!(!empty.contains(absent), "empty board must omit {absent}: {empty}");
        }
        assert!(empty.contains("ref ::= name"), "empty board allows creating new names");

        let mut nodes_only = Graph::default();
        nodes_only.apply(&parse_ops("T 「API」\nL 「API」 「Cache」"));
        let g_nodes = grammar_for_local_board_keeping(&nodes_only, 8, false, &[]);
        assert!(!g_nodes.contains("x ::= "), "no edges => omit X rule");
        assert!(g_nodes.contains("existing ::= "), "nodes => define existing id trie");
        assert!(g_nodes.contains("r ::= \"R \" existing \" \" name"));
        assert!(g_nodes.contains("a ::= \"A \" existing \" \" name"));
        assert!(g_nodes.contains("d ::= \"D \" existing"));

        nodes_only.apply(&parse_ops("E n1 -> n2"));
        let g_edges = grammar_for_local_board_keeping(&nodes_only, 8, false, &[]);
        assert!(g_edges.contains("x ::= \"X \" existing \" -> \" existing"), "generic existing-node X rule expected: {g_edges}");
        assert!(g_edges.contains("op ::= e | x | "));
        assert!(!g_edges.contains("parent-ref"), "no notes => keep shared ref rule");

        // Adding a Note restricts K/L parents to non-Note IDs while existing keeps Note IDs for R/D/M.
        nodes_only.apply(&parse_ops("K n2 「retry once」"));
        let g_notes = grammar_for_local_board_keeping(&nodes_only, 8, false, &[]);
        assert!(g_notes.contains("l ::= \"L \" parent-ref \" \" name"), "L must use parent-ref: {g_notes}");
        assert!(g_notes.contains("k ::= \"K \" parent-ref \" \" name"), "K must use parent-ref: {g_notes}");
        assert!(g_notes.contains("parent-ref ::= name | \"n\" (\"1\" | \"2\")"), "parent-ref must exclude n3 note: {g_notes}");
        assert!(g_notes.contains("existing ::= \"n\" (\"1\" | \"2\" | \"3\")"), "existing must keep n3 note for R/D/M: {g_notes}");
        // GBNF rule names in llama.cpp allow only ASCII letters, digits, and hyphens (no underscores).
        for line in g_notes.lines() {
            if let Some((rule, _)) = line.split_once(" ::= ") {
                assert!(rule.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'), "invalid GBNF rule name: {rule}");
            }
        }
    }

    #[test]
    fn a_stroke_whose_node_is_gone_stays_where_it_was_last_drawn() {
        let mut g = Graph::default();
        g.apply(&parse_ops("T 「议题」\nL 「议题」 「一」\nL 「议题」 「二」"));
        let one = g.nodes.iter().find(|n| n.label == "一").unwrap().id.clone();
        let two = g.nodes.iter().find(|n| n.label == "二").unwrap().id.clone();
        g.annotate(Annotation { tool: "pen".into(), on: None, points: vec![[10.0, 20.0], [50.0, 20.0]], anchor: Some(Anchor { id: one.clone(), at: [0.0, 10.0] }), ..Default::default() });
        g.annotate(Annotation { tool: "pen".into(), on: None, points: vec![[10.0, 60.0], [50.0, 60.0]], anchor: Some(Anchor { id: two.clone(), at: [0.0, 50.0] }), ..Default::default() });
        g.annotate(Annotation { tool: "pen".into(), on: None, points: vec![[0.0, 0.0], [5.0, 5.0]], anchor: Some(Anchor { id: "n99".into(), at: [0.0, 0.0] }), ..Default::default() });
        assert!(g.has_loose_anchors(), "n99 was never there");
        // Where the board shown last had them: the first row had moved down by 30.
        let before = [rect(&one, 0.0, 40.0, 100.0, 20.0), rect(&two, 0.0, 80.0, 100.0, 20.0)];
        g.apply(&parse_ops(&format!("D {one}")));
        assert!(g.settle_anchors(&before));
        let a = g.annotations();
        assert_eq!(a[0].points, vec![[10.0, 50.0], [50.0, 50.0]], "baked in where it was last seen");
        assert_eq!(a[0].anchor, None);
        assert_eq!(a[1].anchor.as_ref().map(|an| an.id.as_str()), Some(two.as_str()), "its node is still there");
        assert_eq!(a[1].points, vec![[10.0, 60.0], [50.0, 60.0]]);
        assert_eq!((a[2].points.clone(), a[2].anchor.clone()), (vec![[0.0, 0.0], [5.0, 5.0]], None), "never shown: let go as it is");
        assert!(!g.has_loose_anchors());
        assert!(!g.settle_anchors(&before), "nothing left to settle");
    }
}

#[cfg(test)]
mod tests {
    /// A name is found first as what a node is called now, and only then as what one was once called: after 「方案二：买 SaaS」
    /// was renamed to 「方案一：自建」 and another renamed to 「方案二：买 SaaS」, the name is the second's. An old name no
    /// one has now still finds its node; ids are ids; the aliases are kept.
    #[test]
    fn a_name_finds_the_node_called_so_now_before_one_once_called_so() {
        use super::*;
        let mut g = Graph::default();
        g.apply(&parse_ops("T 「客服系统」\nL n1 「方案二：买 SaaS」\nL n1 「备选」"));
        g.apply(&parse_ops("R n2 「方案一：自建」\nR n3 「方案二：买 SaaS」"));
        let node = |g: &Graph, id: &str| g.nodes.iter().find(|n| n.id == id).map(|n| (n.label.clone(), n.aliases.clone(), n.marks.clone())).unwrap();
        assert_eq!(node(&g, "n2"), ("方案一：自建".to_string(), vec!["方案二：买 SaaS".to_string()], vec![]));
        assert_eq!(node(&g, "n3"), ("方案二：买 SaaS".to_string(), vec!["备选".to_string()], vec![]));
        let name = |text: &str| Ref::Name(text.to_string());
        assert_eq!(g.peek(&name("方案二：买 SaaS")).as_deref(), Some("n3"));
        assert_eq!(g.peek(&name("方案二：买saas")).as_deref(), Some("n3"), "written another way, as before");
        assert_eq!(g.peek(&name("备选")).as_deref(), Some("n3"), "an old name no one has now");
        assert_eq!(g.peek(&name("方案一：自建")).as_deref(), Some("n2"));
        assert_eq!(g.peek(&Ref::Id("n2".into())).as_deref(), Some("n2"));
        assert_eq!(g.peek(&Ref::Id("n9".into())), None);
        assert_eq!(g.peek(&name("")), None);
        g.apply(&parse_ops("M 「方案二：买 SaaS」 星标"));
        assert_eq!(node(&g, "n3").2, ["星标"]);
        assert_eq!(node(&g, "n2"), ("方案一：自建".to_string(), vec!["方案二：买 SaaS".to_string()], vec![]), "not marked, its alias kept");
    }


    fn node<'a>(g: &'a Graph, id: &str) -> &'a Node {
        g.nodes.iter().find(|n| n.id == id).unwrap()
    }

    /// Two topics made one: a new topic over both, each keeping its id, its points, its marks and its links, the
    /// rest of the board where it was. A topic already called so is not the new one, nor is one with it as an alias.
    #[test]
    fn two_topics_go_under_a_new_one_by_their_ids() {
        let mut g = Graph::default();
        g.apply(&parse_ops("T 「前端」\nL 「前端」 「登录页」\nL 「登录页」 「验证码」\nT 「后端」\nL 「后端」 「鉴权」\nT 「发布」\nM n2 星标\nE 「登录页」 -> 「鉴权」\nT 「上线」\nA 「上线」 「发布计划」"));
        let before = g.clone();
        let preview = g.join_preview("发布计划", &["n1".into(), "n4".into()]).unwrap();
        assert_eq!(g, before, "a preview changes nothing");
        assert_eq!(preview, vec![(0, "发布计划".into()), (1, "前端".into()), (2, "登录页".into()), (3, "验证码".into()), (1, "后端".into()), (2, "鉴权".into())]);
        let id = g.join_topic("  发布计划 ", &["n4".into(), "n1".into()]).unwrap();
        let made = node(&g, &id);
        assert_eq!((made.label.as_str(), made.kind, made.parent.as_deref()), ("发布计划", Kind::Topic, None));
        assert!(!["n1", "n2", "n3", "n4", "n5", "n6", "n7"].contains(&id.as_str()), "a new id");
        assert_eq!((node(&g, "n1").parent.as_deref(), node(&g, "n4").parent.as_deref()), (Some(id.as_str()), Some(id.as_str())));
        assert_eq!((node(&g, "n1").kind, node(&g, "n4").kind), (Kind::Item, Kind::Item));
        assert_eq!((node(&g, "n2").parent.as_deref(), node(&g, "n3").parent.as_deref()), (Some("n1"), Some("n2")), "what is under them stays");
        assert_eq!(node(&g, "n2").marks, before.nodes.iter().find(|n| n.id == "n2").unwrap().marks);
        assert_eq!(g.edges, before.edges);
        for other in g.nodes.iter().filter(|n| !["n1", "n4", id.as_str()].contains(&n.id.as_str())) {
            assert_eq!(Some(other), before.nodes.iter().find(|b| b.id == other.id), "{} not moved", other.id);
        }
        let order: Vec<&str> = g.children(&id).map(|n| n.id.as_str()).collect();
        assert_eq!(order, ["n1", "n4"], "in the board's order");
        assert_eq!(g.nodes.iter().position(|n| n.id == id), Some(0), "where the first of them was");
        // Saved and read back, as the meeting keeps it, and a step of its own for the replay.
        let kept: Graph = serde_json::from_value(serde_json::to_value(&g).unwrap()).unwrap();
        assert_eq!(kept, g);
        assert!(crate::steps::diff(&before, &g).is_some());
    }

    /// Points under one topic make a point there; one circled with what it is under goes with it; and what cannot be
    /// made into one topic says why, changing nothing.
    #[test]
    fn what_cannot_be_one_topic_says_why() {
        let mut g = Graph::default();
        g.apply(&parse_ops("T 「议题」\nL 「议题」 「一」\nL 「一」 「一的细节」\nL 「议题」 「二」\nQ 「议题」 「谁负责？」\nE 「网关」 -> 「鉴权」"));
        let before = g.clone();
        let ids = |list: &[&str]| list.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let id = g.clone().join_topic("小结", &ids(&["n2", "n4"])).unwrap();
        let mut under = g.clone();
        under.join_topic("小结", &ids(&["n2", "n4"])).unwrap();
        let made = node(&under, &id);
        assert_eq!((made.kind, made.parent.as_deref()), (Kind::Item, Some("n1")), "a point of the same topic");
        assert_eq!(g.join_topic("   ", &ids(&["n2", "n4"])), Err(JoinRefused::NoTitle));
        assert_eq!(g.join_topic("x", &ids(&["n2"])), Err(JoinRefused::TooFew));
        assert_eq!(g.join_topic("x", &ids(&["n2", "n3"])), Err(JoinRefused::TooFew), "the detail goes with its point");
        assert_eq!(g.join_topic("x", &ids(&["n2", "n99"])), Err(JoinRefused::Gone("n99".into())));
        let gateway = g.nodes.iter().find(|n| n.label == "网关").unwrap().id.clone();
        assert_eq!(g.join_topic("x", &[gateway.clone(), "n2".into()]), Err(JoinRefused::Diagram(gateway)));
        assert_eq!(g, before, "refused, nothing changed");
        // A topic circled with one of its points: the point goes with it, and with another topic they make two.
        g.apply(&parse_ops("T 「另一个」"));
        let other = g.nodes.iter().find(|n| n.label == "另一个").unwrap().id.clone();
        let id = g.join_topic("合并", &[other.clone(), "n1".into(), "n2".into()]).unwrap();
        assert_eq!((node(&g, "n1").parent.as_deref(), node(&g, "n2").parent.as_deref()), (Some(id.as_str()), Some("n1")));
    }

    fn kinds_and_words(g: &Graph) -> Vec<(String, Kind, String)> {
        let mut all: Vec<_> = g.nodes.iter().map(|n| (n.id.clone(), n.kind, n.label.clone())).collect();
        all.sort_by(|a, b| a.0.cmp(&b.0));
        all
    }

    /// Five blue notes, as written under points (↳), circled and made one topic: each stays a note with its words,
    /// none lost or twice, the rest where it was; and laid out, each shows once, under the new topic.
    #[test]
    fn notes_circled_become_one_topic_and_stay_notes() {
        let mut g = Graph::default();
        let mut ops = String::from("T 「复盘」\n");
        for i in 1..=5 {
            ops += &format!("L 「复盘」 「第{i}点」\nK 「第{i}点」 「备注{i}：要跟进」\n");
        }
        g.apply(&parse_ops(&ops));
        let notes: Vec<String> = g.nodes.iter().filter(|n| n.kind == Kind::Note).map(|n| n.id.clone()).collect();
        assert_eq!(notes.len(), 5);
        let before = g.clone();
        let id = g.join_topic("待跟进", &notes).unwrap();
        assert_eq!(node(&g, &id).kind, Kind::Topic, "under different points: a topic of its own");
        for n in &notes {
            let after = node(&g, n);
            let was = before.nodes.iter().find(|b| &b.id == n).unwrap();
            assert_eq!((after.kind, after.label.as_str(), after.parent.as_deref()), (Kind::Note, was.label.as_str(), Some(id.as_str())));
        }
        assert_eq!(g.nodes.len(), before.nodes.len() + 1);
        let mut ids: Vec<&str> = g.nodes.iter().map(|n| n.id.as_str()).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), g.nodes.len(), "no id twice");
        let layout = crate::board_layout::StableLayout::default().layout(&g, &mut crate::sugiyama::first_diagram);
        let targets = layout.targets();
        for n in notes.iter().chain([&id]) {
            assert_eq!(targets.iter().filter(|t| &t.id == n).count(), 1, "{n} shown once");
        }
        let region = layout.regions.iter().find(|r| r.head.as_deref() == Some(id.as_str())).expect("the new topic is laid out");
        assert_eq!(region.rows.iter().filter(|r| notes.contains(&r.id)).count(), 5, "its notes under it");
    }

    /// Two titles and a note of each, mixed: a title circled with its own note is one thing on its own, the note going
    /// with it; with the other title that makes two. Two points of one topic make a point there. A title with all its
    /// points is one: it is to be renamed, not made one. A plain node with no link is words on the board, not a
    /// diagram; a page's block and a clip are not taken; and a count kept from an older file never gives an id twice.
    #[test]
    fn titles_notes_and_words_mixed_are_made_one_by_their_own_roots() {
        let mut g = Graph::default();
        g.apply(&parse_ops("T 「前端」\nL 「前端」 「登录页」\nK 「登录页」 「前端备注」\nT 「后端」\nL 「后端」 「鉴权」\nK 「鉴权」 「后端备注」\nQ 「鉴权」 「谁来做？」\nN 「随手记」"));
        let id_of = |g: &Graph, label: &str| g.nodes.iter().find(|n| n.label == label).unwrap().id.clone();
        let (front, back, note_f, note_b, ask, loose) = (id_of(&g, "前端"), id_of(&g, "后端"), id_of(&g, "前端备注"), id_of(&g, "后端备注"), id_of(&g, "谁来做？"), id_of(&g, "随手记"));
        assert_eq!(g.own_roots(&[front.clone(), note_f.clone(), back.clone()]).unwrap(), vec![front.clone(), back.clone()]);
        let before = g.clone();
        let mut mixed = g.clone();
        let id = mixed.join_topic("全栈", &[note_f.clone(), front.clone(), back.clone(), note_b.clone()]).unwrap();
        assert_eq!((node(&mixed, &front).parent.as_deref(), node(&mixed, &back).parent.as_deref()), (Some(id.as_str()), Some(id.as_str())));
        assert_eq!((node(&mixed, &note_f).parent.clone(), node(&mixed, &note_b).parent.clone()), (before.nodes.iter().find(|n| n.id == note_f).unwrap().parent.clone(), before.nodes.iter().find(|n| n.id == note_b).unwrap().parent.clone()), "under their own still");
        assert_eq!(mixed.nodes.len(), before.nodes.len() + 1);
        // A note and a question of the same point make a point under it, keeping their kinds.
        let mut same = g.clone();
        let auth = id_of(&g, "鉴权");
        let point = same.join_topic("待定", &[note_b.clone(), ask.clone()]).unwrap();
        assert_eq!((node(&same, &point).kind, node(&same, &point).parent.as_deref()), (Kind::Item, Some(auth.as_str())));
        assert_eq!((node(&same, &note_b).kind, node(&same, &ask).kind), (Kind::Note, Kind::Question));
        // A title with all under it is one thing: renamed, not made one.
        let points: Vec<String> = g.nodes.iter().filter(|n| n.parent.as_deref() == Some(front.as_str())).map(|n| n.id.clone()).collect();
        let mut circled = vec![front.clone()];
        circled.extend(points);
        circled.push(note_f.clone());
        assert_eq!(g.own_roots(&circled).unwrap(), vec![front.clone()]);
        assert_eq!(g.join_topic("x", &circled), Err(JoinRefused::TooFew));
        // Words on their own go; a diagram's box does not.
        let mut words = g.clone();
        assert!(words.join_topic("杂项", &[loose.clone(), front.clone()]).is_ok());
        assert_eq!(node(&words, &loose).kind, Kind::Item);
        let mut flow = g.clone();
        flow.apply(&parse_ops("E 「网关」 -> 「服务」"));
        let gateway = id_of(&flow, "网关");
        assert_eq!(flow.join_topic("x", &[gateway.clone(), front.clone()]), Err(JoinRefused::Diagram(gateway)));
        // A page's block or a clip is not taken.
        let mut paged: Graph = serde_json::from_value(serde_json::json!({ "nodes": [{ "id": "n1", "label": "页块", "kind": "region" }, { "id": "n2", "label": "卡", "kind": "clip" }, { "id": "n3", "label": "字", "kind": "node" }] })).unwrap();
        assert_eq!(paged.join_topic("x", &["n1".into(), "n3".into()]), Err(JoinRefused::Unsupported("n1".into())));
        assert_eq!(paged.join_topic("x", &["n2".into(), "n3".into()]), Err(JoinRefused::Unsupported("n2".into())));
        // An older file whose count was behind its ids: the new topic still gets one no node has.
        paged.nodes.push(Ordered::new(NodeData { id: "n4".into(), label: "另一字".into(), aliases: vec![], kind: Kind::Node, parent: None, group: None, marks: vec![], icon: None, ink: ink(), extra: Map::new() }));
        paged.next_node = 3;
        let made = paged.join_topic("新", &["n3".into(), "n4".into()]).unwrap();
        assert!(!["n1", "n2", "n3", "n4"].contains(&made.as_str()), "{made}");
        assert_eq!(kinds_and_words(&g), kinds_and_words(&before), "nothing changed by what was only tried");
    }

    /// What a preview says: each thing done, by id, and nothing for what stayed as it was.
    #[test]
    fn a_change_is_said_thing_by_thing() {
        let mut g = Graph::default();
        g.apply(&parse_ops("T 「发布」\nL 「发布」 「登录页」\nL 「发布」 「旧接口」"));
        let before = g.clone();
        assert!(g.changes_from(&before).is_empty());
        g.apply(&parse_ops("R n2 「登录与注册」\nM n2 高亮\nK n2 「周五前完成」\nD n3"));
        assert_eq!(
            g.changes_from(&before),
            vec![
                Change::Renamed { from: "登录页".into(), to: "登录与注册".into() },
                Change::Marked { label: "登录与注册".into(), mark: "高亮".into() },
                Change::Added { kind: Kind::Note, label: "周五前完成".into(), under: Some("登录与注册".into()) },
                Change::Removed { label: "旧接口".into() },
            ]
        );
    }

    #[test]
    fn a_partial_redraw_keeps_only_operations_on_its_items() {
        let mut g = Graph::default();
        g.apply(&parse_ops("T 「两个选项」\nL 「两个选项」 「删掉选项一」\nL 「两个选项」 「选项二」\nT 「待定」"));
        let editable: HashSet<String> = HashSet::from(["n2".to_string()]);
        let anchors: HashSet<String> = HashSet::from(["n1".to_string()]);
        let reply = "R n2 「先留着选项一」\nR n3 「改别的」\nD n4\nM n2 星标\nL n1 「新的一点」\nL n4 「挂错地方」\nE n2 -> n3\nE 「新的一点」 -> n2\nR n1 「改主题」\nN 「选项二」";
        let kept = g.keep_within(parse_ops(reply), &editable, &anchors);
        let shown: Vec<String> = kept.iter().map(|op| format!("{op:?}")).collect();
        assert_eq!(kept.len(), 4, "{shown:#?}");
        let mut after = g.clone();
        after.apply(&kept);
        assert_eq!(after.nodes.iter().find(|n| n.id == "n2").unwrap().label, "先留着选项一");
        assert_eq!(after.nodes.iter().find(|n| n.id == "n3").unwrap().label, "选项二", "not ours");
        assert!(after.nodes.iter().any(|n| n.id == "n4"), "not ours to delete");
        assert_eq!(after.nodes.iter().find(|n| n.id == "n1").unwrap().label, "两个选项", "its parent is only a place to hang things");
        assert!(after.nodes.iter().any(|n| n.label == "新的一点" && n.parent.as_deref() == Some("n1")));
    }

    fn long_meeting() -> Graph {
        let mut ops = String::new();
        for t in 0..60 {
            ops += &format!("T 「议题{t}」\n");
            for i in 0..8 {
                ops += &format!("L 「议题{t}」 「议题{t}的第{i}条要点，说得比较长」\n");
            }
        }
        // The topic about the new line is old; the newest is the last one added.
        ops += "T 「无人机巡检」\nL 「无人机巡检」 「夜间用红外摄像头」\n";
        for t in 0..20 {
            ops += &format!("T 「后来的议题{t}」\nL 「后来的议题{t}」 「一条」\n");
        }
        ops += "T 「最新的议题」\nL 「最新的议题」 「刚加的一条」\n";
        let mut g = Graph::default();
        g.apply(&parse_ops(&ops));
        g
    }

    #[test]
    fn a_board_that_fits_is_described_whole() {
        let mut g = Graph::default();
        g.apply(&parse_ops("T 「注册」\nL 「注册」 「手机号」\nE 「网关」 -> 「鉴权」"));
        assert_eq!(g.describe_within(2000, "随便说一句", &[]), g.describe());
        let next = Utterance { speaker: Some("A".into()), text: "加个短信验证".into(), pointing: vec![] };
        let recent = [Utterance { speaker: Some("B".into()), text: "先说注册".into(), pointing: vec![] }];
        assert_eq!(user_message_within(&g, &recent, &next, 2000), user_message(&g, &recent, &next));
    }

    #[test]
    fn a_long_meeting_is_described_around_the_new_line_within_budget() {
        let g = long_meeting();
        assert!(g.nodes.len() > 500 && g.describe().chars().count() > 10_000);
        let text = g.describe_within(1500, "夜间巡检的红外摄像头还要再看看", &[]);
        assert!(text.chars().count() <= 1500, "{} characters", text.chars().count());
        assert!(text.contains("夜间用红外摄像头"), "the topic the line is about is given in full:\n{text}");
        assert!(text.contains("刚加的一条"), "and the newest one:\n{text}");
        assert!(text.contains("项未展开"), "others by their titles:\n{text}");
        assert!(text.starts_with("（白板很大"), "{text}");
        // What a point at a node asks for comes first.
        let pointed = g.nodes.iter().find(|n| n.label == "议题3的第5条要点，说得比较长").unwrap().id.clone();
        assert!(g.describe_within(1500, "这个", &[pointed]).contains("议题3的第5条要点"));
        // Long earlier lines give way to the board, oldest first.
        let long = |t: &str| Utterance { speaker: Some("A".into()), text: t.repeat(100), pointing: vec![] };
        let next = Utterance { speaker: Some("B".into()), text: "夜间巡检怎么排班".into(), pointing: vec![] };
        let message = user_message_within(&g, &[long("很早的话"), long("刚才的话")], &next, 2000);
        assert!(message.chars().count() <= 2200, "{} characters", message.chars().count());
        assert!(!message.contains("很早的话") && message.contains("夜间用红外摄像头"), "{message}");
    }
    mod pointing {
        use super::super::*;

        #[test]
        fn what_is_circled_is_named_only_while_it_is_on_the_board() {
            let mut g = Graph::default();
            g.apply(&parse_ops("N 库存服务\nN Redis"));
            let ids: Vec<String> = g.nodes.iter().map(|n| n.id.clone()).collect();
            let next = Utterance { speaker: None, text: "连起来".into(), pointing: vec![ids[0].clone(), ids[1].clone(), "n99".into()] };
            let message = user_message(&g, &[], &next);
            assert!(message.contains(&format!("当前手指着：{}（库存服务）、{}（Redis）\n新的一句：连起来", ids[0], ids[1])), "{message}");
            let plain = Utterance { speaker: None, text: "连起来".into(), pointing: vec![] };
            assert!(!user_message(&g, &[], &plain).contains("手指着"));
        }
    }

    mod imported_pages {
        use super::super::*;
        use crate::board_layout::StableLayout;
        use crate::steps::{diff, patch};
        use crate::sugiyama::first_diagram;
        use serde_json::Value;

        #[test]
        fn pages_match_the_typescript_engine() {
            let goldens: Value = serde_json::from_str(include_str!("../fixtures/goldens.json")).unwrap();
            let cases = goldens["pages"].as_array().unwrap();
            assert!(cases.len() >= 12);
            for case in cases {
                let name = case["name"].as_str().unwrap();
                let before: Graph = serde_json::from_value(case["before"].clone()).unwrap();
                let mut g = before.clone();
                g.apply(&parse_ops(case["ops"].as_str().unwrap()));
                assert_eq!(serde_json::to_value(&g).unwrap(), case["graph"], "graph, {name}");
                assert_eq!(g.describe(), case["described"], "description, {name}");
                match diff(&before, &g) {
                    Some(d) => assert_eq!(patch(&before, &d).nodes, g.nodes, "step, {name}"),
                    None => assert!(case["step"].is_null(), "step, {name}"),
                }
                // The flow chart has its own layout here, unlike the older app's ELK.
                if name.contains("->") {
                    continue;
                }
                let mut memory = StableLayout::default();
                let l = memory.layout(&g, &mut first_diagram);
                let near = |a: f64, b: &Value, what: &str| assert!((a - b.as_f64().unwrap()).abs() < 0.01, "{what}: {a} vs {b}, {name}");
                let b = &case["bounds"];
                near(l.bounds.x0, &b["x0"], "x0");
                near(l.bounds.y0, &b["y0"], "y0");
                near(l.bounds.x1, &b["x1"], "x1");
                near(l.bounds.y1, &b["y1"], "y1");
                let anchors = case["anchors"].as_object().unwrap();
                assert_eq!(l.anchors.len(), anchors.len(), "anchors, {name}");
                for (id, a) in anchors {
                    let r = &l.anchors[id];
                    for (v, e) in [r.x, r.y, r.w, r.h].iter().zip(a.as_array().unwrap()) {
                        near(*v, e, id);
                    }
                }
                let regions = case["regions"].as_array().unwrap();
                assert_eq!(l.regions.len(), regions.len(), "regions, {name}");
                for (a, e) in l.regions.iter().zip(regions) {
                    assert_eq!(a.rect.id, e["id"], "{name}");
                    near(a.rect.x, &e["x"], "region x");
                    near(a.rect.y, &e["y"], "region y");
                    let rows = e["rows"].as_array().unwrap();
                    assert_eq!(a.rows.len(), rows.len(), "{name}");
                    for (row, er) in a.rows.iter().zip(rows) {
                        assert_eq!(row.id, er[0], "{name}");
                        assert_eq!(row.prefix, er[1], "{name}");
                        assert_eq!(row.text, er[2], "{name}");
                        near(row.x, &er[3], "row x");
                        near(row.y, &er[4], "row y");
                    }
                }
            }
        }
    }

    use super::*;

    #[derive(Deserialize)]
    struct Shape {
        nodes: Vec<Node>,
        edges: Vec<Edge>,
        groups: Vec<Group>,
    }

    #[derive(Deserialize, Clone)]
    struct GRect {
        id: String,
        x: f64,
        y: f64,
        w: f64,
        h: f64,
    }

    #[derive(Deserialize)]
    struct GTitle {
        text: String,
        x: f64,
        w: f64,
    }

    #[derive(Deserialize)]
    struct GRow {
        id: String,
        prefix: String,
        text: String,
        x: f64,
        y: f64,
        w: f64,
        size: f64,
    }

    #[derive(Deserialize)]
    struct GRoute {
        from: String,
        to: String,
        points: Option<Vec<[f64; 2]>>,
    }

    #[derive(Deserialize)]
    struct GRegion {
        id: String,
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        title: Option<GTitle>,
        rows: Vec<GRow>,
    }

    #[derive(Deserialize)]
    struct GGroup {
        id: String,
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        label: String,
    }

    #[derive(Deserialize)]
    struct GDiagram {
        #[serde(rename = "box")]
        frame: GRect,
        nodes: Vec<GRect>,
        groups: Vec<GGroup>,
        edges: Vec<GRoute>,
    }

    #[derive(Deserialize)]
    struct GBounds {
        x0: f64,
        y0: f64,
        x1: f64,
        y1: f64,
    }

    #[derive(Deserialize)]
    struct GLayout {
        regions: Vec<GRegion>,
        diagram: Option<GDiagram>,
        links: Vec<GRoute>,
        bounds: GBounds,
    }

    #[derive(Deserialize)]
    struct Step {
        memory: Value,
        diff: Value,
        layout: GLayout,
        file: String,
        text: String,
        speaker: Option<String>,
        ops: String,
        describe: String,
        user: String,
        lang: String,
        grammar: String,
        after: Shape,
    }

    #[derive(Deserialize)]
    struct Stress {
        seed: u32,
        ops: String,
        layout: GLayout,
    }

    #[derive(Deserialize)]
    struct Goldens {
        steps: Vec<Step>,
        stress: Vec<Stress>,
    }

    /// Replays real model output and requires each step to match the TypeScript engine exactly.
    #[test]
    fn matches_the_typescript_engine_on_recorded_meetings() {
        let goldens: Goldens = serde_json::from_str(include_str!("../fixtures/goldens.json")).unwrap();
        assert!(goldens.steps.len() > 100);
        let mut g = Graph::default();
        let mut recent: Vec<Utterance> = vec![];
        let mut file = String::new();
        for (i, s) in goldens.steps.iter().enumerate() {
            if s.file != file {
                file.clone_from(&s.file);
                g = Graph::default();
                recent.clear();
            }
            let at = format!("step {i} of {}: {}", s.file, s.text);
            let next = Utterance { speaker: s.speaker.clone(), text: s.text.clone(), pointing: vec![] };
            let context = &recent[recent.len().saturating_sub(2)..];
            assert_eq!(g.describe(), s.describe, "describe, {at}");
            assert_eq!(user_message(&g, context, &next), s.user, "user message, {at}");
            let english = board_is_english(context, &next);
            assert_eq!(english, s.lang == "en", "language, {at}");
            assert_eq!(grammar(&g, 8, english), s.grammar, "grammar, {at}");
            g.apply(&parse_ops(&s.ops));
            assert_eq!(g.nodes, s.after.nodes, "nodes, {at}");
            assert_eq!(g.edges, s.after.edges, "edges, {at}");
            assert_eq!(g.groups, s.after.groups, "groups, {at}");
            recent.push(next);
        }
    }

    fn close(a: f64, b: f64, what: &str) {
        assert!((a - b).abs() < 0.01, "{what}: {a} vs {b}");
    }

    fn elk_diagram(d: &GDiagram) -> crate::board_layout::Diagram {
        use crate::board_layout::{Diagram, Rect, Route};
        let (ox, oy) = (d.frame.x, d.frame.y);
        let rect = |id: &str, x: f64, y: f64, w: f64, h: f64| Rect { id: id.to_string(), x: x - ox, y: y - oy, w, h };
        Diagram {
            x0: 0.0,
            y0: 0.0,
            w: d.frame.w,
            h: d.frame.h,
            nodes: d.nodes.iter().map(|b| rect(&b.id, b.x, b.y, b.w, b.h)).collect(),
            groups: d.groups.iter().map(|b| (rect(&b.id, b.x, b.y, b.w, b.h), b.label.clone())).collect(),
            edges: d
                .edges
                .iter()
                .map(|e| Route {
                    from: e.from.clone(),
                    to: e.to.clone(),
                    points: e.points.as_ref().map_or(vec![], |p| p.iter().map(|q| [q[0] - ox, q[1] - oy]).collect()),
                    label_box: None,
                })
                .collect(),
        }
    }

    /// With ELK's own first placement injected, everything else (topic regions, free spots,
    /// incremental nodes, routes, links, bounds) must equal the TypeScript layout at every step.
    #[test]
    fn layout_matches_typescript_given_the_same_first_diagram() {
        use crate::board_layout::StableLayout;
        let goldens: Goldens = serde_json::from_str(include_str!("../fixtures/goldens.json")).unwrap();
        let mut g = Graph::default();
        let mut board = StableLayout::default();
        let mut file = String::new();
        let mut compared = 0;
        let mut previous_board = Graph::default();
        // Numbers differ only in float noise, so rows compare at the precision the layout cares about.
        fn rounded(v: &Value) -> String {
            match v {
                Value::Number(n) => format!("{:.2}", n.as_f64().unwrap()),
                Value::Array(a) => format!("[{}]", a.iter().map(rounded).collect::<Vec<_>>().join(",")),
                Value::Object(o) => {
                    let mut rows: Vec<String> = o.iter().map(|(k, v)| format!("{k}:{}", rounded(v))).collect();
                    rows.sort();
                    format!("{{{}}}", rows.join(","))
                }
                other => other.to_string(),
            }
        }
        for (i, s) in goldens.steps.iter().enumerate() {
            if s.file != file {
                file.clone_from(&s.file);
                g = Graph::default();
                board = StableLayout::default();
                previous_board = Graph::default();
            }
            let at = format!("step {i} of {}: {}", s.file, s.text);
            g.apply(&parse_ops(&s.ops));
            // The positions the TypeScript layout remembered must work here too.
            if let Some(previous) = i.checked_sub(1).map(|p| &goldens.steps[p]).filter(|p| p.file == s.file) {
                board = StableLayout::default();
                board.restore(&previous.memory);
            }
            let l = board.layout(&g, &mut |_, _| elk_diagram(s.layout.diagram.as_ref().expect("first diagram")));
            let (mine, theirs) = (board.snapshot(), &s.memory);
            for key in ["regionAt", "nodeAt", "routeAt", "boxAt"] {
                let sorted = |v: &Value| {
                    let mut rows: Vec<String> = v[key].as_array().unwrap().iter().map(rounded).collect();
                    rows.sort();
                    rows
                };
                assert_eq!(sorted(&mine), sorted(theirs), "memory {key}, {at}");
            }
            assert!(g.nodes.iter().all(|n| n.ink == "ink"), "{at}");
            assert_eq!(serde_json::to_value(crate::steps::diff(&previous_board, &g)).unwrap(), s.diff, "step, {at}");
            previous_board = g.clone();
            assert_eq!(l.regions.len(), s.layout.regions.len(), "regions, {at}");
            for (a, b) in l.regions.iter().zip(&s.layout.regions) {
                assert_eq!(a.rect.id, b.id, "region id, {at}");
                for (x, y, what) in [(a.rect.x, b.x, "x"), (a.rect.y, b.y, "y"), (a.rect.w, b.w, "w"), (a.rect.h, b.h, "h")] {
                    close(x, y, &format!("region {} {what}, {at}", b.id));
                }
                assert_eq!(a.title.as_ref().map(|t| t.text.as_str()), b.title.as_ref().map(|t| t.text.as_str()), "title, {at}");
                if let (Some(p), Some(q)) = (&a.title, &b.title) {
                    close(p.x, q.x, "title x");
                    close(p.w, q.w, "title w");
                }
                assert_eq!(a.rows.len(), b.rows.len(), "rows, {at}");
                for (p, q) in a.rows.iter().zip(&b.rows) {
                    assert_eq!((&p.id, &p.prefix, &p.text), (&q.id, &q.prefix, &q.text), "row, {at}");
                    for (x, y) in [(p.x, q.x), (p.y, q.y), (p.w, q.w), (p.size, q.size)] {
                        close(x, y, &format!("row {}, {at}", q.id));
                    }
                }
            }
            assert_eq!(l.diagram.is_some(), s.layout.diagram.is_some(), "diagram, {at}");
            if let (Some((frame, d)), Some(e)) = (&l.diagram, &s.layout.diagram) {
                for (x, y) in [(frame.x, e.frame.x), (frame.y, e.frame.y), (frame.w, e.frame.w), (frame.h, e.frame.h)] {
                    close(x, y, &format!("frame, {at}"));
                }
                assert_eq!(d.nodes.len(), e.nodes.len(), "nodes, {at}");
                for b in &e.nodes {
                    let a = d.nodes.iter().find(|n| n.id == b.id).unwrap_or_else(|| panic!("node {}, {at}", b.id));
                    for (x, y) in [(a.x, b.x), (a.y, b.y), (a.w, b.w), (a.h, b.h)] {
                        close(x, y, &format!("node {}, {at}", b.id));
                    }
                }
                assert_eq!(d.groups.len(), e.groups.len(), "groups, {at}");
                for (b, (a, label)) in e.groups.iter().zip(&d.groups) {
                    assert_eq!((&a.id, label), (&b.id, &b.label), "group, {at}");
                    for (x, y) in [(a.x, b.x), (a.y, b.y), (a.w, b.w), (a.h, b.h)] {
                        close(x, y, &format!("group {}, {at}", b.id));
                    }
                }
                assert_eq!(d.edges.len(), e.edges.len(), "edges, {at}");
                for (a, b) in d.edges.iter().zip(&e.edges) {
                    let pts = b.points.as_ref().unwrap();
                    assert_eq!(a.points.len(), pts.len(), "route {}>{}, {at}", b.from, b.to);
                    for (p, q) in a.points.iter().zip(pts) {
                        close(p[0], q[0], &format!("route, {at}"));
                        close(p[1], q[1], &format!("route, {at}"));
                    }
                }
            }
            assert_eq!(l.links.len(), s.layout.links.len(), "links, {at}");
            for ((from, to, route), b) in l.links.iter().zip(&s.layout.links) {
                assert_eq!((from, to), (&b.from, &b.to), "link, {at}");
                assert_eq!(route.is_some(), b.points.is_some(), "link route, {at}");
            }
            for (x, y) in [(l.bounds.x0, s.layout.bounds.x0), (l.bounds.y0, s.layout.bounds.y0), (l.bounds.x1, s.layout.bounds.x1), (l.bounds.y1, s.layout.bounds.y1)] {
                close(x, y, &format!("bounds, {at}"));
            }
            compared += 1;
        }
        assert!(compared > 100);
    }

    /// The objective defects of a finished board, comparable between two layouts.
    #[derive(Default, Debug, Clone, Copy)]
    struct Defects {
        node_overlaps: usize,
        edges_through_nodes: usize,
        crossings: usize,
        bends: usize,
        length: f64,
    }

    fn measure(nodes: &[crate::board_layout::Rect], edges: &[(String, String, Vec<[f64; 2]>)]) -> Defects {
        use crate::board_layout::overlaps;
        let mut d = Defects::default();
        for (i, a) in nodes.iter().enumerate() {
            d.node_overlaps += nodes[i + 1..].iter().filter(|b| overlaps(a, b, 0.0)).count();
        }
        for (from, to, pts) in edges {
            d.bends += pts.len().saturating_sub(2);
            d.length += pts.windows(2).map(|s| (s[1][0] - s[0][0]).hypot(s[1][1] - s[0][1])).sum::<f64>();
            for b in nodes.iter().filter(|b| &b.id != from && &b.id != to) {
                let hit = pts.windows(2).any(|s| {
                    (0..=40).any(|k| {
                        let t = f64::from(k) / 40.0;
                        let (x, y) = (s[0][0] + (s[1][0] - s[0][0]) * t, s[0][1] + (s[1][1] - s[0][1]) * t);
                        x > b.x + 4.0 && x < b.x + b.w - 4.0 && y > b.y + 4.0 && y < b.y + b.h - 4.0
                    })
                });
                d.edges_through_nodes += usize::from(hit);
            }
        }
        let segs: Vec<(usize, [f64; 2], [f64; 2])> = edges.iter().enumerate().flat_map(|(i, e)| e.2.windows(2).map(move |s| (i, s[0], s[1]))).collect();
        for (i, a) in segs.iter().enumerate() {
            for b in &segs[i + 1..] {
                if a.0 == b.0 || edges[a.0].0 == edges[b.0].0 || edges[a.0].1 == edges[b.0].1 || edges[a.0].1 == edges[b.0].0 || edges[a.0].0 == edges[b.0].1 {
                    continue;
                }
                let cross = |o: [f64; 2], p: [f64; 2], q: [f64; 2]| (p[0] - o[0]) * (q[1] - o[1]) - (p[1] - o[1]) * (q[0] - o[0]);
                if cross(a.1, a.2, b.1) * cross(a.1, a.2, b.2) < 0.0 && cross(b.1, b.2, a.1) * cross(b.1, b.2, a.2) < 0.0 {
                    d.crossings += 1;
                }
            }
        }
        d
    }

    /// The stand-in for ELK must never overlap nodes or run an edge through one, on any real
    /// recorded board. Crossings and length are reported against ELK's for comparison.
    #[test]
    fn first_diagram_is_comparable_to_elk() {
        use crate::board_layout::{Rect, StableLayout};
        let goldens: Goldens = serde_json::from_str(include_str!("../fixtures/goldens.json")).unwrap();
        let mut by_file: Vec<(&str, Vec<&Step>)> = vec![];
        for s in &goldens.steps {
            match by_file.last_mut() {
                Some((f, v)) if *f == s.file => v.push(s),
                _ => by_file.push((&s.file, vec![s])),
            }
        }
        let (mut ours_all, mut elk_all) = (Defects::default(), Defects::default());
        let mut boards = 0;
        for (file, steps) in by_file {
            let mut g = Graph::default();
            let mut board = StableLayout::default();
            let mut layout = None;
            let mut elk = None;
            for s in steps {
                g.apply(&parse_ops(&s.ops));
                layout = Some(board.layout(&g, &mut crate::sugiyama::first_diagram));
                elk = s.layout.diagram.as_ref();
            }
            let (Some(layout), Some(elk)) = (layout, elk) else { continue };
            let (_, d) = layout.diagram.as_ref().expect("both have a flow");
            let ours = measure(&d.nodes, &d.edges.iter().map(|e| (e.from.clone(), e.to.clone(), e.points.clone())).collect::<Vec<_>>());
            let theirs_nodes: Vec<Rect> = elk.nodes.iter().map(|b| Rect { id: b.id.clone(), x: b.x, y: b.y, w: b.w, h: b.h }).collect();
            let theirs = measure(&theirs_nodes, &elk.edges.iter().map(|e| (e.from.clone(), e.to.clone(), e.points.clone().unwrap())).collect::<Vec<_>>());
            println!("{file}: ours {ours:?} elk {theirs:?} size ours {:.0}x{:.0} elk {:.0}x{:.0}", d.w, d.h, elk.frame.w, elk.frame.h);
            for (t, v) in [(&mut ours_all, ours), (&mut elk_all, theirs)] {
                t.node_overlaps += v.node_overlaps;
                t.edges_through_nodes += v.edges_through_nodes;
                t.crossings += v.crossings;
                t.bends += v.bends;
                t.length += v.length;
            }
            boards += 1;
        }
        println!("TOTAL over {boards} boards: ours {ours_all:?} elk {elk_all:?}");
        assert!(boards >= 10);
        assert_eq!(ours_all.node_overlaps, 0, "nodes overlap");
        assert!(ours_all.edges_through_nodes <= elk_all.edges_through_nodes, "edges through nodes: ours {} elk {}", ours_all.edges_through_nodes, elk_all.edges_through_nodes);
    }

    /// Dense random graphs with cycles and groups, each placed whole by ELK and by the stand-in.
    #[test]
    fn dense_graphs_hold_up_against_elk() {
        use crate::board_layout::{overlaps, Rect, StableLayout};
        let goldens: Goldens = serde_json::from_str(include_str!("../fixtures/goldens.json")).unwrap();
        let (mut ours_all, mut elk_all) = (Defects::default(), Defects::default());
        let (mut ours_area, mut elk_area) = (0.0, 0.0);
        let (mut ours_frames, mut elk_frames) = (0_usize, 0_usize);
        let (mut worse, mut better) = (0, 0);
        let frames_hit = |groups: &[Rect], nodes: &[(Rect, bool)]| nodes.iter().filter(|(n, member)| !member && groups.iter().any(|f| overlaps(n, f, 0.0))).count();
        for s in &goldens.stress {
            let mut g = Graph::default();
            g.apply(&parse_ops(&s.ops));
            let l = StableLayout::default().layout(&g, &mut crate::sugiyama::first_diagram);
            let (_, d) = l.diagram.as_ref().expect("flow");
            let elk = s.layout.diagram.as_ref().expect("flow");
            let ours = measure(&d.nodes, &d.edges.iter().map(|e| (e.from.clone(), e.to.clone(), e.points.clone())).collect::<Vec<_>>());
            let rects: Vec<Rect> = elk.nodes.iter().map(|b| Rect { id: b.id.clone(), x: b.x, y: b.y, w: b.w, h: b.h }).collect();
            let theirs = measure(&rects, &elk.edges.iter().map(|e| (e.from.clone(), e.to.clone(), e.points.clone().unwrap())).collect::<Vec<_>>());
            let member = |id: &str| g.nodes.iter().any(|n| n.id == id && n.group.is_some());
            ours_frames += frames_hit(&d.groups.iter().map(|(b, _)| b.clone()).collect::<Vec<_>>(), &d.nodes.iter().map(|n| (n.clone(), member(&n.id))).collect::<Vec<_>>());
            elk_frames += frames_hit(&elk.groups.iter().map(|b| Rect { id: b.id.clone(), x: b.x, y: b.y, w: b.w, h: b.h }).collect::<Vec<_>>(), &rects.iter().map(|n| (n.clone(), member(&n.id))).collect::<Vec<_>>());
            let score = |x: &Defects| x.node_overlaps * 100 + x.edges_through_nodes * 10 + x.crossings;
            match score(&ours).cmp(&score(&theirs)) {
                std::cmp::Ordering::Greater => worse += 1,
                std::cmp::Ordering::Less => better += 1,
                std::cmp::Ordering::Equal => {}
            }
            println!("seed {} nodes {}: ours {ours:?} {:.0}x{:.0} | elk {theirs:?} {:.0}x{:.0}", s.seed, d.nodes.len(), d.w, d.h, elk.frame.w, elk.frame.h);
            ours_area += d.w * d.h;
            elk_area += elk.frame.w * elk.frame.h;
            for (t, v) in [(&mut ours_all, ours), (&mut elk_all, theirs)] {
                t.node_overlaps += v.node_overlaps;
                t.edges_through_nodes += v.edges_through_nodes;
                t.crossings += v.crossings;
                t.bends += v.bends;
                t.length += v.length;
            }
        }
        println!("STRESS over {} graphs: ours {ours_all:?} elk {elk_all:?}", goldens.stress.len());
        println!("STRESS area ratio {:.2}, strangers inside frames ours {ours_frames} elk {elk_frames}, worse on {worse} better on {better}", ours_area / elk_area);
        assert_eq!(ours_all.node_overlaps, 0);
        assert_eq!(ours_all.edges_through_nodes, 0, "edges through nodes");
        assert_eq!(ours_frames, 0, "strangers inside group frames");
    }

    #[test]
    fn nodes_keep_their_field_order_and_new_fields_go_last() {
        let text = r#"{"label":"甲","id":"n1","marks":[],"by":"A","kind":"node","aliases":[],"ink":"ink"}"#;
        let mut node: Node = serde_json::from_str(text).unwrap();
        assert_eq!(serde_json::to_string(&node).unwrap(), text);
        node.parent = Some("n9".into());
        node.marks.push("星标".into());
        assert_eq!(serde_json::to_string(&node).unwrap(), r#"{"label":"甲","id":"n1","marks":["星标"],"by":"A","kind":"node","aliases":[],"ink":"ink","parent":"n9"}"#);
    }

    #[test]
    fn unknown_fields_survive_a_round_trip() {
        let raw = serde_json::json!({
            "nodes": [{ "id": "n1", "label": "甲", "aliases": [], "kind": "region", "marks": [], "ink": "draft", "by": "A", "at": { "x": 1 }, "rows": [] }],
            "edges": [{ "from": "n1", "to": "n1", "ink": "ink", "by": "B" }],
            "groups": [],
            "nextNode": 2,
            "nextGroup": 1,
            "underlay": { "w": 10, "h": 20 },
        });
        let g: Graph = serde_json::from_value(raw.clone()).unwrap();
        assert!(g.underlay().is_some());
        assert_eq!(serde_json::to_value(&g).unwrap(), raw);
    }

    #[test]
    fn toggling_a_mark_adds_then_removes_it_and_ignores_unknowns() {
        let mut g = Graph::default();
        g.apply(&parse_ops("T 「待办」"));
        let id = g.nodes[0].id.clone();
        g.toggle_mark(&id, "星标");
        assert_eq!(g.nodes[0].marks, ["星标"]);
        g.toggle_mark(&id, "划掉");
        g.toggle_mark(&id, "星标");
        assert_eq!(g.nodes[0].marks, ["划掉"]);
        g.toggle_mark(&id, "不存在的标记");
        g.toggle_mark("n99", "星标");
        assert_eq!(g.nodes[0].marks, ["划掉"]);
    }

    #[test]
    fn bad_lines_and_unknown_ids_change_nothing() {
        let mut g = Graph::default();
        g.apply(&parse_ops("E n99 -> n98\nM n7 划掉\nZ 「怪」\n「只有名字」\nM 「无」 不存在的标记"));
        assert!(g.nodes.is_empty() && g.edges.is_empty());
    }

    #[test]
    fn place_supports_all_non_region_kinds() {
        let mut g = Graph::default();
        g.apply(&parse_ops("T 「Topic」\nQ 「Question」\nF 「a + b = c」\nB 「Box」"));
        let item: Node = serde_json::from_value(json!({ "id": "item1", "kind": "item", "label": "Item" })).unwrap();
        let note: Node = serde_json::from_value(json!({ "id": "note1", "kind": "note", "label": "Note" })).unwrap();
        g.nodes.push(item);
        g.nodes.push(note);
        let clip = Clip { src: "p.jpg".into(), pw: 600.0, ph: 800.0, x: 10.0, y: 10.0, w: 100.0, h: 50.0 };
        let clip_id = g.add_clip("Clip", "hi", &clip);
        let region_id = "r1".to_string();
        let region: Node = serde_json::from_value(json!({ "id": region_id, "kind": "region", "label": "Box" })).unwrap();
        g.nodes.push(region);
        let non_regions: Vec<String> = g.nodes.iter().filter(|n| n.kind != Kind::Region).map(|n| n.id.clone()).collect();
        assert!(non_regions.contains(&clip_id) && non_regions.len() == 6, "got {:?}", non_regions);
        for (idx, id) in non_regions.iter().enumerate() {
            let (x, y) = (120.0 + idx as f64 * 40.0, 200.0 + idx as f64 * 25.0);
            g.place(id, x, y);
            assert_eq!(g.nodes.iter().find(|n| &n.id == id).unwrap().placed(), Some([x, y]), "id {id}");
        }
        g.place(&region_id, 999.0, 999.0);
        assert_eq!(g.nodes.iter().find(|n| n.id == region_id).unwrap().placed(), None, "Region ignores place()");
    }
}

#[cfg(test)]
mod spelled_tests {
    use super::*;

    /// A name typed by hand is kept as typed, a change of case, punctuation or spacing alone included ("API 预案" for
    /// "Api 预案", "沿途提醒？" for "沿途提醒"), with no alias for the old way of writing it; a model's rename of the
    /// same name, which only `R` can be, changes nothing, as before; the same words or none change nothing; another
    /// name typed renames as before, the old one kept as an alias, and the node is found by any way of writing it.
    #[test]
    fn a_name_typed_by_hand_is_kept_as_typed_and_a_model_s_as_before() {
        let mut g = Graph::default();
        g.apply(&parse_ops("T 「Api 预案」\nT 「沿途提醒」"));
        let (api, tip) = (g.nodes[0].id.clone(), g.nodes[1].id.clone());
        let before = g.clone();
        g.apply(&parse_ops(&format!("R {api} 「api预案」")));
        assert_eq!(g, before, "a model's rename of the same name");
        g.apply(&[Op::Spelled(Ref::Id(api.clone()), "API 预案".into()), Op::Spelled(Ref::Id(tip.clone()), "沿途提醒？".into())]);
        assert_eq!((g.nodes[0].label.as_str(), g.nodes[1].label.as_str()), ("API 预案", "沿途提醒？"));
        assert!(g.nodes.iter().all(|n| n.aliases.is_empty()), "no alias for the old way of writing it");
        assert_eq!(g.changes_from(&before).len(), 2, "a preview says both");
        let typed = g.clone();
        g.apply(&[Op::Spelled(Ref::Id(api.clone()), "API 预案".into()), Op::Spelled(Ref::Id(api.clone()), "  ".into())]);
        assert_eq!(g, typed, "the same words, or none");
        g.apply(&parse_ops(&format!("R {api} 「api 预案」")));
        assert_eq!(g, typed, "a model's answer does not undo how it was typed");
        g.apply(&[Op::Spelled(Ref::Id(api.clone()), "应急预案".into())]);
        assert_eq!((g.nodes[0].label.as_str(), g.nodes[0].aliases.clone()), ("应急预案", vec!["API 预案".to_string()]));
        assert_eq!(g.find("api预案"), Some(0), "found by its old name however written");
        assert!(matches!(parse_ops(&format!("R {api} 「API 预案」"))[..], [Op::R(..)]));
    }
}
