//! A meeting as Markdown, ported from src/board/markdown.ts: topics and items become headings and
//! numbered lists, the flow chart becomes Mermaid, and the transcript follows. Draft ink is left out.

use crate::Doc;
use alcyo_board::board_layout::{is_diagram, is_head};
use alcyo_board::graph::{shown_label, Graph, Kind, Node};
use serde_json::Value;
use std::collections::HashSet;

struct Words {
    summary: &'static str,
    transcript: &'static str,
    board: &'static str,
    flow: &'static str,
    annotations: &'static str,
    open: &'static str,
    links: &'static str,
    note: &'static str,
    question: &'static str,
    colon: &'static str,
    omitted: &'static str,
    /// Before when the meeting began and when the file was made, where both are said.
    began: &'static str,
    exported: &'static str,
}

const ZH: Words = Words {
    summary: "摘要",
    transcript: "会议记录",
    board: "第 {} 张板",
    flow: "流程",
    annotations: "原文标注",
    open: "待定",
    links: "关联",
    note: "备注：",
    question: "？",
    colon: "：",
    began: "会议",
    exported: "导出",
    omitted: "\n\n> 此 Markdown 不包含自由图形、笔迹、图片和自定义视觉样式；请同时导出 SVG、PDF 或 Excalidraw 保留完整视觉内容。\n",
};

const EN: Words = Words {
    summary: "Summary",
    transcript: "Transcript",
    board: "Board {}",
    flow: "Flow",
    annotations: "Annotated source",
    open: "Open items",
    links: "Links",
    note: "Note: ",
    question: "? ",
    colon: ": ",
    began: "Meeting",
    exported: "Exported",
    omitted: "\n\n> This Markdown omits free drawings, strokes, images and custom visual styling. Export SVG, PDF or Excalidraw alongside it to preserve the complete visual board.\n",
};

fn mark_name(mark: &str, english: bool) -> &str {
    if !english {
        return mark;
    }
    match mark {
        "划掉" => "Strike",
        "圈出" => "Circle",
        "下划线" => "Underline",
        "星标" => "Star",
        "高亮" => "Highlight",
        other => other,
    }
}

fn one_line_breaks(s: &str) -> String {
    s.replace("\r\n", "\n").replace('\r', "\n")
}

/// Speech and labels are plain text: nothing in them may become Markdown, and a line break must not
/// escape the heading or list item it is in.
fn text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        // `$` too: a formula keeps its TeX in `$…$`, and money ("$5 至 $10") must not read as one.
        if "\\`*_{}[]()#!<>|~&:@$".contains(c) {
            out.push('\\');
        }
        out.push(c);
    }
    let lead = out.len() - out.trim_start_matches([' ', '\t']).len();
    if out[lead..].starts_with(['-', '+']) {
        out.insert(lead, '\\');
    }
    let digits = out[lead..].len() - out[lead..].trim_start_matches(|c: char| c.is_ascii_digit()).len();
    if digits > 0 {
        let dot = lead + digits;
        let after = out[dot..].strip_prefix('.');
        if after.is_some_and(|a| a.is_empty() || a.starts_with([' ', '\t'])) {
            out.insert(dot, '\\');
        }
    }
    one_line_breaks(&out).replace('\n', "<br />")
}

/// A formula, line by line in code spans long enough not to be closed by its own backticks.
fn code(s: &str) -> String {
    let lines = one_line_breaks(s);
    let rows: Vec<String> = lines
        .split('\n')
        .map(|line| {
            if line.is_empty() {
                return String::new();
            }
            let longest = line.split(|c| c != '`').map(str::len).max().unwrap_or(0);
            let fence = "`".repeat(longest + 1);
            let edge = |c: Option<char>| matches!(c, Some('`' | ' '));
            let pad = if (edge(line.chars().next()) || edge(line.chars().last())) && !line.chars().all(|c| c == ' ') { " " } else { "" };
            format!("{fence}{pad}{line}{pad}{fence}")
        })
        .collect();
    rows.join("<br />")
}

fn extra_text(n: &Node) -> Option<&str> {
    n.extra.get("text").and_then(Value::as_str)
}

/// A formula: one of the few the board writes by hand (alcyo_board::formula) keeps its TeX where Markdown can
/// show it (`$30 \times 2$`, `$\boxed{160}$`); a revision, or one with other words in it, reads as written, the
/// old words struck out and the box in brackets, escaped. Any other formula is code, as typed.
fn formula(label: &str) -> String {
    if alcyo_board::formula::parse(label).is_none() {
        return code(label);
    }
    let pieces: Vec<&str> = label.split('$').collect();
    let mut out = String::new();
    for (i, piece) in pieces.iter().enumerate() {
        if i % 2 == 0 && pieces.len() > 1 {
            out.push_str(&text(piece));
            continue;
        }
        let tex = piece.chars().all(|c| c.is_ascii_alphanumeric() || " =+-.,\\{}()".contains(c)) && !piece.contains("\\revise");
        if tex {
            let lead = &piece[..piece.len() - piece.trim_start().len()];
            out.push_str(&format!("{lead}${}${}", piece.trim(), &piece[piece.trim_end().len()..]));
            continue;
        }
        let Some(m) = alcyo_board::formula::parse(piece) else { return code(label) };
        let mut from = 0;
        for (a, b, deco) in &m.spans {
            out.push_str(&text(&m.text[from..*a]));
            let part = text(m.text[*a..*b].trim());
            out.push_str(&match deco {
                alcyo_board::formula::Deco::Boxed => format!("［{part}］"),
                alcyo_board::formula::Deco::Struck => format!("~~{part}~~"),
            });
            from = *b;
        }
        out.push_str(&text(&m.text[from..]));
    }
    out
}

fn marked(n: &Node) -> String {
    let mut t = if n.kind == Kind::Formula {
        formula(&n.label)
    } else if n.kind == Kind::Region {
        text(extra_text(n).unwrap_or(&n.label))
    } else {
        text(&shown_label(n))
    };
    let has = |mark: &str| n.marks.iter().any(|m| m == mark);
    if has("划掉") {
        t = format!("~~{t}~~");
    }
    if has("圈出") {
        t = format!("**{t}**");
    }
    if has("下划线") {
        t = format!("<u>{t}</u>");
    }
    if has("星标") {
        t = format!("{t} ★");
    }
    if has("高亮") {
        t = format!("<mark>{t}</mark>");
    }
    // What the speaker said of a mark, after it.
    let captions: Vec<String> = n.marks.iter().filter_map(|m| n.caption(m)).map(text).collect();
    if !captions.is_empty() {
        t = format!("{t} ({})", captions.join(", "));
    }
    t
}

/// An item's own words, without the + or − it starts with when that is its bullet.
fn item_text(n: &Node) -> String {
    let mut shown = n.clone();
    if let Some((_, rest)) = alcyo_board::board_layout::own_bullet(&n.label) {
        shown.label = rest.to_string();
    }
    marked(&shown)
}

fn is_attach(n: &Node) -> bool {
    matches!(n.kind, Kind::Question | Kind::Formula | Kind::Note)
}

fn attach_line(n: &Node, w: &Words) -> String {
    match n.kind {
        Kind::Question => format!("{}{}", w.question, marked(n)),
        Kind::Formula => marked(n),
        _ => format!("{}{}", w.note, marked(n)),
    }
}

/// Mermaid takes these as entities, and a line break must not close the code block around it.
fn mermaid(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let lines = one_line_breaks(s);
    for c in lines.chars() {
        match c {
            '\n' => out.push_str("<br />"),
            '&' | '#' | '"' | '`' | '<' | '>' => out.push_str(&format!("#{};", c as u32)),
            c => out.push(c),
        }
    }
    out
}

/// A flow node as Mermaid draws it: a database as a cylinder, anything else as a box.
fn shape(n: &Node) -> String {
    if n.icon.as_deref() == Some("数据库") {
        format!("  {}[(\"{}\")]", n.id, mermaid(&n.label))
    } else {
        format!("  {}[\"{}\"]", n.id, mermaid(&n.label))
    }
}

fn live(n: &Node) -> bool {
    n.ink != "draft"
}

/// How far what is under a list item is indented: as far as the item's words start (CommonMark), and at least the three
/// spaces this always used, so a list numbered past 9 ("10. ") keeps its children under it rather than beside it.
fn under(pad: &str, marker: &str) -> String {
    format!("{pad}{}", " ".repeat((marker.chars().count() + 1).max(3)))
}

/// Everything under `parent` that is not a draft, each once, in a list indented by `pad`: items numbered at the first
/// depth and lettered at the second, then what is attached to it (notes, questions, formulas), and under each what is
/// under that in turn, an answer under a question too. `seen` keeps a node listed once, however its parents run.
fn walk<'a>(g: &'a Graph, parent: &'a Node, depth: usize, pad: &str, w: &Words, seen: &mut HashSet<&'a str>, out: &mut Vec<String>) {
    let mut kids: Vec<&Node> = g.children(&parent.id).filter(|n| live(n) && n.id != parent.id).collect();
    kids.sort_by_key(|n| is_attach(n));
    let mut index = 0;
    for c in kids {
        if !seen.insert(c.id.as_str()) {
            continue;
        }
        if is_attach(c) {
            out.push(format!("{pad}- {}", attach_line(c, w)));
            walk(g, c, depth + 1, &under(pad, "-"), w, seen, out);
        } else {
            let check = c.icon.as_deref().filter(|i| alcyo_board::icons::is_check(i));
            let bullet = alcyo_board::board_layout::own_bullet(&c.label).map(|(b, _)| b);
            let prefix = match (check, bullet, depth) {
                (Some(done), _, _) => format!("- [{}]", if done == "完成" { "x" } else { " " }),
                (None, Some(b), _) => format!("- {}", if b == '+' { "\\+" } else { "−" }),
                (None, None, 1) => format!("{}.", index + 1),
                (None, None, 2) => format!("- {}.", char::from(b'a' + (index % 26) as u8)),
                _ => "-".to_string(),
            };
            out.push(format!("{pad}{prefix} {}", item_text(c)));
            if check.is_none() && bullet.is_none() {
                index += 1;
            }
            walk(g, c, depth + 1, &under(pad, prefix.split(' ').next().unwrap_or("-")), w, seen, out);
        }
    }
}

fn board(g: &Graph, h: &str, w: &Words, english: bool, out: &mut Vec<String>) {
    // What has been listed, so nothing is twice, wherever the walks below start.
    let mut seen: HashSet<&str> = HashSet::new();
    for n in g.nodes.iter().filter(|n| live(n) && is_head(g, n)) {
        out.push(format!("{h} {}", marked(n)));
        out.push(String::new());
        let before = out.len();
        seen.insert(n.id.as_str());
        walk(g, n, 1, "", w, &mut seen, out);
        if out.len() > before {
            out.push(String::new());
        }
    }

    let label_of = |id: &str| g.nodes.iter().find(|n| n.id == id).map(|n| n.label.as_str());
    // The flow: its boxes, and a box with things under it (a heading) that an arrow joins to another box or such
    // heading, where the flow starts, ends or runs through it; drawn there as well as under its heading. An arrow
    // between a heading and a topic stays a link.
    let boxes: HashSet<&str> = g.nodes.iter().filter(|n| live(n) && is_diagram(g, n)).map(|n| n.id.as_str()).collect();
    let headings: HashSet<&str> = g.nodes.iter().filter(|n| live(n) && n.kind == Kind::Node && is_head(g, n)).map(|n| n.id.as_str()).collect();
    let mut joined: HashSet<&str> = HashSet::new();
    for e in g.edges.iter().filter(|e| e.ink != "draft" && e.from != e.to) {
        let (a, b) = (e.from.as_str(), e.to.as_str());
        let flat = |id: &str| boxes.contains(id) || headings.contains(id);
        if headings.contains(a) && flat(b) {
            joined.insert(a);
        }
        if headings.contains(b) && flat(a) {
            joined.insert(b);
        }
    }
    let dia: Vec<&Node> = g.nodes.iter().filter(|n| boxes.contains(n.id.as_str()) || joined.contains(n.id.as_str())).collect();
    let ids: HashSet<&str> = dia.iter().map(|n| n.id.as_str()).collect();
    if !dia.is_empty() {
        out.extend([format!("{h} {}", w.flow), String::new(), "```mermaid".into(), "flowchart LR".into()]);
        let mut grouped = HashSet::new();
        for group in &g.groups {
            let members: Vec<&&Node> = dia.iter().filter(|n| n.group.as_deref() == Some(&group.id)).collect();
            if members.is_empty() {
                continue;
            }
            out.push(format!("  subgraph {}[\"{}\"]", group.id, mermaid(&group.label)));
            for n in members {
                out.push(format!("  {}", shape(n)));
                grouped.insert(n.id.as_str());
            }
            out.push("  end".into());
        }
        for n in dia.iter().filter(|n| !grouped.contains(n.id.as_str())) {
            out.push(shape(n));
        }
        for e in g.edges.iter().filter(|e| e.ink != "draft" && ids.contains(e.from.as_str()) && ids.contains(e.to.as_str())) {
            out.push(match e.label.as_deref().filter(|l| !l.is_empty()) {
                Some(label) => format!("  {} -->|\"{}\"| {}", e.from, mermaid(label), e.to),
                None => format!("  {} --> {}", e.from, e.to),
            });
        }
        out.extend(["```".into(), String::new()]);
        // A heading in the flow has its marks and notes under it already.
        for n in dia.iter().filter(|n| !n.marks.is_empty() && boxes.contains(n.id.as_str())) {
            let marks: Vec<&str> = n.marks.iter().map(|m| mark_name(m, english)).collect();
            out.push(format!("- {}{}{}", text(&n.label), w.colon, marks.join(" · ")));
        }
        let notes: Vec<&Node> = g.nodes.iter().filter(|n| live(n) && is_attach(n) && n.parent.as_deref().is_some_and(|p| !p.is_empty() && boxes.contains(p))).collect();
        for n in &notes {
            let parent = n.parent.as_deref().and_then(label_of).unwrap_or_default();
            out.push(format!("- {}{}{}", text(parent), w.colon, attach_line(n, w)));
            // And what hangs under the note in turn: an answer to a question on a box.
            seen.insert(n.id.as_str());
            walk(g, *n, 2, &under("", "-"), w, &mut seen, out);
        }
        if !notes.is_empty() {
            out.push(String::new());
        }
    }

    let spans = |n: &Node| n.extra.get("spans").and_then(Value::as_array).cloned().unwrap_or_default();
    let pins: Vec<&Node> = g.nodes.iter().filter(|n| live(n) && n.kind == Kind::Region && (!n.marks.is_empty() || !spans(n).is_empty() || g.children(&n.id).any(live))).collect();
    if !pins.is_empty() {
        out.extend([format!("{h} {}", w.annotations), String::new()]);
        for n in pins {
            out.push(format!("- {}", marked(n)));
            for s in spans(n) {
                out.push(format!("   - {}{}{}", mark_name(s["mark"].as_str().unwrap_or_default(), english), w.colon, text(s["text"].as_str().unwrap_or_default())));
            }
            for c in g.children(&n.id).filter(|c| live(c) && c.id != n.id) {
                out.push(format!("   - {}", attach_line(c, w)));
                seen.insert(c.id.as_str());
                walk(g, c, 3, &under("   ", "-"), w, &mut seen, out);
            }
        }
        out.push(String::new());
    }

    // A card on the board has no margin of its own: a note, a question or a formula on one goes with the loose ones,
    // named by the card's name as the board shows it (board_layout), and nothing else of the card.
    let card_of = |n: &Node| n.parent.as_deref().and_then(|p| g.nodes.iter().find(|c| c.id == p && c.kind == Kind::Clip && live(c)));
    let loose: Vec<&Node> = g
        .nodes
        .iter()
        .filter(|n| live(n) && is_attach(n) && (n.parent.as_deref().filter(|p| !p.is_empty()).is_none_or(|p| label_of(p).is_none()) || card_of(n).is_some()))
        .collect();
    if !loose.is_empty() {
        out.extend([format!("{h} {}", w.open), String::new()]);
        for n in &loose {
            out.push(match card_of(n).filter(|card| !card.label.trim().is_empty()) {
                Some(card) => format!("- {}{}{}", text(&card.label), w.colon, attach_line(n, w)),
                None => format!("- {}", attach_line(n, w)),
            });
            // An open question's answers and notes under it, or a card's note's, as under any other.
            seen.insert(n.id.as_str());
            walk(g, *n, 2, &under("", "-"), w, &mut seen, out);
        }
        out.push(String::new());
    }

    let is_dia = |id: &str| dia.iter().any(|n| n.id == id);
    let cross: Vec<_> = g.edges.iter().filter(|e| e.ink != "draft" && !(is_dia(&e.from) && is_dia(&e.to))).collect();
    if !cross.is_empty() {
        out.extend([format!("{h} {}", w.links), String::new()]);
        for e in cross {
            let name = |id: &str| text(label_of(id).unwrap_or(id));
            let label = e.label.as_deref().filter(|l| !l.is_empty()).map_or(String::new(), |l| format!("{}{}", w.colon, text(l)));
            out.push(format!("- {} → {}{label}", name(&e.from), name(&e.to)));
        }
        out.push(String::new());
    }
}

/// When, under the title: the meeting's time, as the PDF and the replay say it, and the file's, where they differ (a
/// meeting reopened another day); one time alone as it is, the file's first.
fn when(doc: &Doc, w: &Words) -> String {
    let (began, exported) = (doc.began.trim(), doc.exported.trim());
    if !began.is_empty() && !exported.is_empty() && began != exported {
        format!("{} {began} · {} {exported}", w.began, w.exported)
    } else if exported.is_empty() && !began.is_empty() {
        began.to_string()
    } else {
        doc.exported.clone()
    }
}

pub fn markdown(doc: &Doc, current: usize) -> String {
    let w = if doc.english { &EN } else { &ZH };
    let board_name = |n: u64| w.board.replace("{}", &n.to_string());
    let mut out = vec![format!("# {}", text(&doc.title)), String::new(), format!("> {} · Alcyo", when(doc, w)), String::new()];
    if !doc.summary.trim().is_empty() {
        out.extend([format!("## {}", w.summary), String::new(), doc.summary.trim().to_string(), String::new()]);
    }
    let many = doc.boards.len() > 1;
    if many {
        for (i, g) in doc.boards.iter().enumerate() {
            out.extend([format!("## {}", board_name(i as u64 + 1)), String::new()]);
            board(g, "###", w, doc.english, &mut out);
        }
    } else if let Some(g) = doc.boards.get(current).or(doc.boards.first()) {
        board(g, "##", w, doc.english, &mut out);
    }
    if !doc.lines.is_empty() {
        out.extend([format!("## {}", w.transcript), String::new()]);
        let mut page = None;
        for l in &doc.lines {
            if many && page != Some(l.page) {
                if page.is_some() {
                    out.push(String::new());
                }
                page = Some(l.page);
                out.extend([format!("### {}", board_name(l.page + 1)), String::new()]);
            }
            out.push(match &l.speaker {
                Some(speaker) => format!("- **{}**{}{}{}", text(speaker), w.colon, text(&l.text), text(&l.also_note(doc.english))),
                None => format!("- {}{}", text(&l.text), text(&l.also_note(doc.english))),
            });
        }
        out.push(String::new());
    }
    let mut result = out.join("\n");
    if doc.omits_visuals {
        result.push_str(w.omitted);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Said;

    /// The Markdown of every meeting the TypeScript engine exported (the frozen crates/board/fixtures/goldens.json),
    /// word for word, but for six that differ from it on purpose. In rename and steps, Chinese and English, the flow
    /// starts at or runs through a box with an item under it, which the engine left out of the diagram and listed its
    /// arrows as links; it is drawn in the flow now (`board`). In bs-division, Chinese and English, a question has its
    /// answer under it, a question too, which the engine never listed: under a note, a question or a formula it went
    /// no further ([`walk`]); that answer, and nothing else, is added. Their whole Markdown, reviewed, is in
    /// fixtures/markdown, and each must still differ from the frozen one.
    #[test]
    fn every_meeting_matches_the_typescript_engine_but_six_reviewed() {
        let goldens: Value = serde_json::from_str(include_str!("../../board/fixtures/goldens.json")).unwrap();
        let cases = goldens["markdown"].as_array().unwrap();
        assert!(cases.len() >= 30);
        let reviewed = [
            ("rename.json zh", include_str!("../fixtures/markdown/rename-zh.md")),
            ("rename.json en", include_str!("../fixtures/markdown/rename-en.md")),
            ("steps.json zh", include_str!("../fixtures/markdown/steps-zh.md")),
            ("steps.json en", include_str!("../fixtures/markdown/steps-en.md")),
            ("bs-division.json zh", include_str!("../fixtures/markdown/bs-division-zh.md")),
            ("bs-division.json en", include_str!("../fixtures/markdown/bs-division-en.md")),
        ];
        // What the reviewed bs-division adds to the frozen one: the answer under its question, one line.
        let answers = [("bs-division.json zh", "   - ？下周再说"), ("bs-division.json en", "   - ? 下周再说")];
        let mut found = 0;
        for case in cases {
            let frozen = case["output"].as_str().unwrap();
            let expected = match reviewed.iter().find(|(name, _)| case["name"] == *name) {
                Some((name, md)) => {
                    assert_ne!(*md, frozen, "{name} differs from the engine on purpose");
                    if let Some((_, answer)) = answers.iter().find(|(n, _)| n == name) {
                        let kept: Vec<&str> = md.split('\n').filter(|l| l != answer).collect();
                        assert_eq!(kept.join("\n"), frozen, "{name}: only the answer is added");
                        assert_eq!(md.matches(answer).count(), 1, "{name}");
                    }
                    found += 1;
                    *md
                }
                None => frozen,
            };
            let doc = Doc {
                title: case["title"].as_str().unwrap().into(),
                exported: "2026-01-02 03:04".into(),
                began: String::new(),
                summary: case["summary"].as_str().unwrap_or_default().into(),
                boards: serde_json::from_value(case["boards"].clone()).unwrap(),
                lines: Said::from_stored(case["lines"].as_array().unwrap(), &crate::kept_text),
                english: case["lang"] == "en",
                omits_visuals: false,
            };
            assert_eq!(markdown(&doc, 0), expected, "{}", case["name"]);
        }
        assert_eq!(found, reviewed.len(), "every reviewed case is still in the frozen file");
    }

    /// A meeting exported another day says when it was and when the file was made, the meeting first, in the
    /// headings' language; the same minute, or one time alone, is the one line as before, with no word for what is not
    /// there.
    #[test]
    fn a_meeting_exported_another_day_says_both_times() {
        let doc = |english: bool, began: &str, exported: &str| Doc {
            title: "t".into(),
            exported: exported.into(),
            began: began.into(),
            summary: String::new(),
            boards: vec![],
            lines: vec![],
            english,
            omits_visuals: false,
        };
        let head = |d: &Doc| markdown(d, 0).lines().nth(2).unwrap().to_string();
        assert_eq!(head(&doc(false, "2026-12-19 12:55", "2026-12-20 02:59")), "> 会议 2026-12-19 12:55 · 导出 2026-12-20 02:59 · Alcyo");
        assert_eq!(head(&doc(true, "2026-12-19 12:57", "2026-12-20 02:59")), "> Meeting 2026-12-19 12:57 · Exported 2026-12-20 02:59 · Alcyo");
        assert_eq!(head(&doc(false, "2026-12-20 02:59", "2026-12-20 02:59")), "> 2026-12-20 02:59 · Alcyo");
        assert_eq!(head(&doc(true, "", "2026-12-20 02:59")), "> 2026-12-20 02:59 · Alcyo");
        assert_eq!(head(&doc(true, "2026-12-19 12:57", "")), "> 2026-12-19 12:57 · Alcyo");
        // The rest as it was.
        let mut later = doc(true, "2026-12-19 12:57", "2026-12-20 02:59");
        later.lines = Said::from_stored(&[serde_json::json!({ "speaker": "A", "text": "Hello" })], &crate::kept_text);
        let same = Doc { began: String::new(), ..later.clone() };
        let (a, b) = (markdown(&later, 0), markdown(&same, 0));
        assert_eq!(a.lines().skip(3).collect::<Vec<_>>(), b.lines().skip(3).collect::<Vec<_>>());
    }

    /// A heading the flow runs through is drawn in it, escaped as any box, and its items, note and mark stay under
    /// its heading, once each; a heading joined only to a topic, and the arrow to the topic, stay links; a draft
    /// arrow is in neither.
    #[test]
    fn a_heading_the_flow_runs_through_is_drawn_in_it() {
        let mut g = Graph::default();
        let ops = "T 「备忘」\nE 「客户」 -> 「网关」\nE 「网关」 -> 「订单」\nL 「订单」 「通知」\nK 「订单」 「状态改为已付」\nM 「订单」 星标\nE 「订单」 -> 「库存」\nE 「订单」 -> 「备忘」\nE 「库存」 -> 「客户」\nE 「周报」 -> 「备忘」\nL 「周报」 「汇总」\nE 「订单」 -> 「结算」\nL 「结算」 「对账」\nE 「月报」 -> 「库存」\nL 「月报」 「月度回顾」\nG 「后端」 「订单」 「库存」";
        g.apply(&alcyo_board::graph::parse_ops(ops));
        let id = |label: &str| g.nodes.iter().find(|n| n.label == label).map(|n| n.id.clone()).unwrap();
        let (client, gate, order, stock, settle, month) = (id("客户"), id("网关"), id("订单"), id("库存"), id("结算"), id("月报"));
        g.edges.iter_mut().filter(|e| (e.from == stock && e.to == client) || e.from == month).for_each(|e| e.ink = "draft".into());
        g.nodes.iter_mut().filter(|n| n.id == order).for_each(|n| n.label = "订单 <A&B>".into());
        let doc = Doc { title: "t".into(), exported: String::new(), began: String::new(), summary: String::new(), boards: vec![g], lines: vec![], english: false, omits_visuals: false };
        let md = markdown(&doc, 0);
        // One heading after another is a flow too; in a group, a heading is drawn there, once.
        for line in [format!("{order}[\"订单 #60;A#38;B#62;\"]"), format!("{gate} --> {order}"), format!("{order} --> {stock}"), format!("{order} --> {settle}"), format!("{settle}[\"结算\"]")] {
            assert!(md.lines().any(|l| l.trim_start() == line), "{line}\n{md}");
        }
        assert_eq!(md.matches(&format!("{order}[\"")).count(), 1, "{md}");
        assert!(md.contains("subgraph ") && md.lines().any(|l| l.starts_with("    ") && l.trim_start().starts_with(&format!("{order}["))), "{md}");
        // A heading joined to the flow only by a draft arrow stays out of it, and the draft arrow is not a link.
        assert!(!md.contains("[\"月报\"]") && !md.contains("月报 → "), "{md}");
        assert!(md.lines().any(|l| l.starts_with("- 订单") && l.ends_with("→ 备忘")) && md.lines().any(|l| l == "- 周报 → 备忘"), "{md}");
        assert!(!md.contains("[\"周报\"]") && !md.contains(" → 库存") && !md.contains("网关 → "), "{md}");
        assert!(!md.contains(&format!("{stock} --> {client}")) && !md.contains("库存 → 客户"), "{md}");
        assert!(!md.lines().any(|l| l.starts_with("- 订单") && !l.contains('→')), "its mark and note are under its heading only\n{md}");
        assert_eq!(["通知", "状态改为已付", "汇总"].map(|w| md.matches(w).count()), [1, 1, 1], "{md}");
    }

    /// Nothing under a note, a question or a formula is left out, wherever it hangs: under an item, under a question on
    /// no topic (an open question), under a box of the flow, under a pinned region; each once, under what it hangs from,
    /// as far down as it goes, and a draft and all under it not at all. A list numbered past 9 keeps its children under
    /// the item's words, as CommonMark nests them.
    #[test]
    fn everything_under_a_note_question_or_formula_is_listed_once_under_it() {
        let node = |id: &str, kind: &str, parent: Option<&str>, label: &str| {
            serde_json::json!({"id": id, "label": label, "aliases": [], "kind": kind, "parent": parent, "marks": [], "ink": "ink"})
        };
        let mut nodes = vec![node("t", "topic", None, "议题")];
        for k in 1..=10 {
            nodes.push(node(&format!("i{k}"), "item", Some("t"), &format!("事项{k}")));
        }
        nodes.extend([
            node("n1", "note", Some("i1"), "备注甲"),
            node("q1", "question", Some("n1"), "追问乙"),
            node("a1", "item", Some("q1"), "回答丙"),
            node("f1", "formula", Some("a1"), "y = 2"),
            node("c10", "item", Some("i10"), "第十项之下"),
            node("q10", "question", Some("c10"), "第十项追问"),
            node("open", "question", None, "根问题丁"),
            node("oa", "question", Some("open"), "根问题回答戊"),
            node("ob", "item", Some("oa"), "根问题细节己"),
            node("box", "node", None, "图框"),
            node("bn", "note", Some("box"), "图框备注庚"),
            node("bq", "question", Some("bn"), "图框追问辛"),
            node("r", "region", None, "圈注"),
            node("rn", "note", Some("r"), "圈注备注壬"),
            node("rq", "question", Some("rn"), "圈注追问癸"),
            node("d", "note", Some("i2"), "草稿备注"),
            node("dk", "question", Some("d"), "草稿之下"),
        ]);
        nodes.iter_mut().filter(|n| n["id"] == "d").for_each(|n| n["ink"] = "draft".into());
        let g: Graph = serde_json::from_value(serde_json::json!({"nodes": nodes, "edges": [], "groups": []})).unwrap();
        let doc = Doc { title: "t".into(), exported: String::new(), began: String::new(), summary: String::new(), boards: vec![g], lines: vec![], english: false, omits_visuals: false };
        let md = markdown(&doc, 0);
        for label in ["备注甲", "追问乙", "回答丙", "y = 2", "第十项之下", "第十项追问", "根问题丁", "根问题回答戊", "根问题细节己", "图框备注庚", "图框追问辛", "圈注备注壬", "圈注追问癸"] {
            assert_eq!(md.matches(label).count(), 1, "{label}\n{md}");
        }
        assert!(!md.contains("草稿"), "a draft, and what is under it, is not listed\n{md}");
        let lines: Vec<&str> = md.lines().collect();
        let at = |label: &str| lines.iter().copied().find(|l| l.contains(label)).unwrap();
        let indent = |label: &str| at(label).len() - at(label).trim_start().len();
        // Each under the one above it, by its words' column.
        assert_eq!([indent("备注甲"), indent("追问乙"), indent("回答丙"), indent("y = 2")], [3, 6, 9, 12], "{md}");
        assert!(at("10. 事项10").starts_with("10. "), "{md}");
        assert_eq!([indent("第十项之下"), indent("第十项追问")], [4, 7], "under \"10. \" by four, not three\n{md}");
        assert_eq!([indent("根问题丁"), indent("根问题回答戊"), indent("根问题细节己")], [0, 3, 6], "{md}");
        assert_eq!([indent("图框备注庚"), indent("图框追问辛")], [0, 3], "{md}");
        assert_eq!([indent("圈注备注壬"), indent("圈注追问癸")], [3, 6], "{md}");
        // Under what it hangs from: each right after it.
        let pos = |label: &str| lines.iter().position(|l| l.contains(label)).unwrap();
        for (above, below) in [("事项1", "备注甲"), ("备注甲", "追问乙"), ("根问题丁", "根问题回答戊"), ("图框备注庚", "图框追问辛"), ("圈注备注壬", "圈注追问癸")] {
            assert!(pos(above) < pos(below), "{above} before {below}\n{md}");
        }
    }

    /// A note on a card (a clip) is with the loose ones, named by the card's name as the board writes it, and what is
    /// under it under it; nothing else of the card (where its picture is, its id), no draft and nothing on a draft card.
    /// A card with no note on it adds nothing, as before.
    #[test]
    fn a_note_on_a_card_is_listed_by_the_cards_name_and_nothing_else_of_it() {
        let node = |id: &str, kind: &str, parent: Option<&str>, label: &str| {
            serde_json::json!({"id": id, "label": label, "aliases": [], "kind": kind, "parent": parent, "marks": [], "ink": "ink"})
        };
        let card = |id: &str, label: &str| {
            let mut c = node(id, "clip", None, label);
            c["src"] = "asset:p.png".into();
            c["clip"] = serde_json::json!({"src": "asset:p.png", "pw": 800.0, "ph": 600.0, "x": 1.0, "y": 1.0, "w": 100.0, "h": 100.0});
            c
        };
        let plain = vec![node("t", "topic", None, "Plan"), node("i", "item", Some("t"), "Ship it")];
        let mut with_cards = plain.clone();
        with_cards.extend([card("c1", "Prices for May"), card("c2", "Hidden card"), card("c3", " ")]);
        let mut noted = with_cards.clone();
        noted.extend([
            node("n2", "note", Some("c1"), "Follow up on prices"),
            node("n3", "question", Some("n2"), "By Friday?"),
            node("n4", "note", Some("c1"), "draft thought"),
            node("n6", "note", Some("c2"), "under a draft card"),
            node("n8", "note", Some("c3"), "nameless"),
        ]);
        for n in noted.iter_mut().chain(with_cards.iter_mut()) {
            if n["id"] == "n4" || n["id"] == "c2" {
                n["ink"] = "draft".into();
            }
        }
        let md = |nodes: &[Value]| {
            let g: Graph = serde_json::from_value(serde_json::json!({"nodes": nodes, "edges": [], "groups": []})).unwrap();
            markdown(&Doc { title: "t".into(), exported: String::new(), began: String::new(), summary: String::new(), boards: vec![g], lines: vec![], english: true, omits_visuals: false }, 0)
        };
        assert_eq!(md(&with_cards), md(&plain), "cards with nothing on them add nothing");
        assert!(!md(&plain).contains("Open items"));
        let out = md(&noted);
        let lines: Vec<&str> = out.lines().collect();
        let at = lines.iter().position(|l| *l == "- Prices for May: Note: Follow up on prices").unwrap_or_else(|| panic!("{out}"));
        assert_eq!(lines[at + 1], "   - ? By Friday?", "{out}");
        assert!(lines.contains(&"- Note: nameless"), "a card without a name: the note alone\n{out}");
        assert!(lines[..at].contains(&"## Open items"), "{out}");
        for hidden in ["asset:", "p.png", "c1", "n2", "draft thought", "Hidden card", "under a draft card"] {
            assert!(!out.contains(hidden), "{hidden}\n{out}");
        }
    }

    /// A formula the board writes by hand keeps its TeX where Markdown shows it, a revision or other words read as
    /// written and escaped, with nothing hidden added; any other formula is code, as before.
    #[test]
    fn a_handwritten_formula_keeps_its_tex_or_reads_as_written_and_others_stay_code() {
        assert_eq!(formula(r"$30 \times 2 \times 2 = 120$"), r"$30 \times 2 \times 2 = 120$");
        assert_eq!(formula(r"30 \times 2"), r"$30 \times 2$", "without $ too");
        assert_eq!(formula(r"合计 $\boxed{160}$ 元"), r"合计 $\boxed{160}$ 元");
        assert_eq!(formula(r"$10 \times 4 = 40$ 元 合计 $\boxed{160}$ 元"), r"$10 \times 4 = 40$ 元 合计 $\boxed{160}$ 元");
        assert_eq!(formula(r"合计 \boxed{160} 元"), "合计 ［160］ 元", "a whole label with other words reads as written");
        assert_eq!(formula(r"$\revise{图书馆南门}{东门}$"), "~~图书馆南门~~ 东门");
        assert_eq!(formula(r"\revise{a*b}{c_d}"), r"~~a\*b~~ c\_d");
        assert_eq!(formula(r"$\boxed{a*b}$"), r"［a\*b］", "TeX only of plain words");
        assert_eq!(text("$5 至 $10"), r"\$5 至 \$10", "money in plain words is not TeX");
        for typed in [r"\frac{1}{2}", "E = mc^2", r"\boxed{\revise{a}{b}}", r"$5 至 $10，合计 \boxed{15}", "\\boxed{上\n下}"] {
            assert_eq!(formula(typed), code(typed), "{typed:?}");
            assert!(!formula(typed).contains("<!--"));
        }
    }

    #[test]
    fn a_meeting_with_imported_pages_says_what_is_missing() {
        let doc = Doc { title: "t".into(), exported: String::new(), began: String::new(), summary: String::new(), boards: vec![Graph::default()], lines: vec![], english: true, omits_visuals: true };
        assert!(markdown(&doc, 0).contains("This Markdown omits"));
    }
}
