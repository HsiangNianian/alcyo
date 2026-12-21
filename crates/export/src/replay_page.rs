//! A replay as one HTML file to send to someone who missed the meeting: nothing to install and nothing
//! fetched. Every step's ink is worked out here, so the file holds its own strokes and a small player.

use crate::Doc;
use alcyo_board::board_layout::StableLayout;
use alcyo_board::compose::{compose, PAPER};
use alcyo_board::glyphs::{Glyphs, Pt};
use alcyo_board::graph::Graph;
use alcyo_board::pen::{outline, Rng};
use alcyo_board::steps::{apply_step, ink_only};
use alcyo_board::sugiyama::first_diagram;
use alcyo_meetings::PageImage;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fmt::Write;

const TEMPLATE: &str = include_str!("replay_page.html");
const PADDING: f64 = 48.0;

/// One board, as a meeting keeps it.
pub struct Page {
    pub graph: Graph,
    pub memory: Value,
    pub steps: Vec<Value>,
    pub image: Option<PageImage>,
    /// What its clips are cut from.
    pub sources: crate::ink::Sources,
}

/// A number of tenths as the shortest SVG number: `-.3`, `12`, `4.5`.
fn tenths(d: &mut String, n: i64) {
    let (sign, n) = if n < 0 { ("-", -n) } else { ("", n) };
    match (n / 10, n % 10) {
        (whole, 0) => write!(d, "{sign}{whole}"),
        (0, part) => write!(d, "{sign}.{part}"),
        (whole, part) => write!(d, "{sign}{whole}.{part}"),
    }
    .expect("writing to a string");
}

/// Points as an SVG path to a tenth of a pixel: the first where it is, each after it by how far it is from the
/// one before (`l`), worked out from the rounded points, so the path lands on the same tenths as written out
/// in full and is about half as long.
fn path(points: &[Pt], close: bool) -> String {
    let mut d = String::new();
    let mut last = [0i64, 0i64];
    for (i, p) in points.iter().enumerate() {
        let at = [(f64::from(p[0]) * 10.0).round() as i64, (f64::from(p[1]) * 10.0).round() as i64];
        let by = if i == 0 { at } else { [at[0] - last[0], at[1] - last[1]] };
        d.push_str(match i {
            0 => "M",
            1 => "l",
            _ => "",
        });
        for (k, n) in by.into_iter().enumerate() {
            // Numbers are kept apart by a space, or by the minus sign that begins the next.
            if (i > 1 || k > 0) && n >= 0 {
                d.push(' ');
            }
            tenths(&mut d, n);
        }
        last = at;
    }
    if close {
        d.push('Z');
    }
    d
}

/// How far apart two drawings may be, point for point, in board pixels, and still be kept as one: well under
/// the tenth of a pixel the page writes, so only the same ink in another place is ever taken for the same.
const SAME: f32 = 0.05;

/// A stroke as the page draws it: its outline, its centre line (along which it is written out), its length and
/// its width. Points are relative to where its piece is put.
struct Stroke {
    outline: Vec<Pt>,
    centre: Vec<Pt>,
    length: f32,
    width: f32,
}

/// Each drawing a board shows, kept once in its own coordinates however often, and wherever, it is put down.
/// A piece of ink is laid out again in each step, and anything that moved, or only changed its colour, is the
/// very same drawing in another place: the page stores it once and puts it where each piece has it.
///
/// Nothing is taken for the same unless every stroke matches to within `SAME`: the same seed written with a
/// different glyph, a different wrap, a different size or a different pen stays apart.
#[derive(Default)]
struct Shapes {
    kept: Vec<Vec<Stroke>>,
    /// Each drawing as the page writes it.
    written: Vec<Value>,
    /// Drawings by their number of strokes and the points in each, the only ones worth comparing.
    by_count: HashMap<Vec<(usize, usize)>, Vec<usize>>,
}

impl Shapes {
    /// Where a drawing goes: the start of its first stroke, to a hundredth of a pixel.
    fn origin(strokes: &[Stroke]) -> [f64; 2] {
        let first = strokes.iter().find_map(|s| s.centre.first().or(s.outline.first())).copied().unwrap_or([0.0, 0.0]);
        first.map(|v| (f64::from(v) * 100.0).round() / 100.0)
    }

    /// The drawing these strokes make, in board coordinates, as an index into the kept drawings and the place
    /// to put it.
    fn place(&mut self, mut strokes: Vec<Stroke>) -> (usize, [f64; 2]) {
        let at = Self::origin(&strokes);
        for s in &mut strokes {
            for p in s.outline.iter_mut().chain(s.centre.iter_mut()) {
                *p = [(f64::from(p[0]) - at[0]) as f32, (f64::from(p[1]) - at[1]) as f32];
            }
        }
        let count: Vec<(usize, usize)> = strokes.iter().map(|s| (s.outline.len(), s.centre.len())).collect();
        let same = |a: &[Stroke], b: &[Stroke]| {
            let near = |p: &[Pt], q: &[Pt]| p.iter().zip(q).all(|(p, q)| (p[0] - q[0]).abs() <= SAME && (p[1] - q[1]).abs() <= SAME);
            a.iter().zip(b).all(|(a, b)| (a.width - b.width).abs() <= 1e-3 && (a.length - b.length).abs() <= SAME && near(&a.centre, &b.centre) && near(&a.outline, &b.outline))
        };
        let candidates = self.by_count.entry(count).or_default();
        if let Some(&found) = candidates.iter().find(|&&i| same(&self.kept[i], &strokes)) {
            return (found, at);
        }
        let index = self.kept.len();
        candidates.push(index);
        self.written.push(json!(strokes.iter().map(|s| json!([path(&s.outline, true), path(&s.centre, false), (s.length * 10.0).round() / 10.0, s.width])).collect::<Vec<_>>()));
        self.kept.push(strokes);
        (index, at)
    }
}

/// A clip's picture is kept once for the board, however many pieces show it.
#[derive(Default)]
struct Images {
    list: Vec<String>,
    known: HashMap<String, usize>,
}

impl Images {
    fn index(&mut self, href: String) -> usize {
        if let Some(&i) = self.known.get(&href) {
            return i;
        }
        self.list.push(href.clone());
        self.known.insert(href, self.list.len() - 1);
        self.list.len() - 1
    }
}

/// The board at each step. Ink is kept once however many steps show it, and things start where they
/// finally ended up, as the older player does, so the board does not shuffle as it plays.
/// With `heard`, each step's place in the meeting's sound, in seconds.
fn board_data(page: &Page, glyphs: &mut Glyphs, heard: Option<&[f64]>) -> Value {
    let final_graph = ink_only(&page.graph);
    let mut graphs = vec![];
    if !page.steps.is_empty() {
        let mut g = Graph::default();
        graphs.push(g.clone());
        for step in &page.steps[..page.steps.len() - 1] {
            g = apply_step(&g, step);
            graphs.push(g.clone());
        }
    }
    graphs.push(final_graph);

    // Each step starts from where things are kept: laying out forgets what is not on the board yet, and keeps where a
    // column was pushed to by one grown beside it, so both are put back first (`StableLayout::return_to`) and the
    // last frame is the board as kept.
    let mut kept = StableLayout::default();
    kept.restore(&page.memory);
    let mut layout = StableLayout::default();
    let mut known: HashMap<String, usize> = HashMap::new();
    let mut pieces: Vec<Value> = vec![];
    let mut shapes = Shapes::default();
    let mut images = Images::default();
    let mut frames = vec![];
    let mut area: Option<[f64; 4]> = None;
    let mut cuts = HashMap::new();
    for (i, g) in graphs.iter().enumerate() {
        layout.return_to(&kept);
        let laid = layout.layout(g, &mut first_diagram);
        let (composed, _) = compose(g, &laid, glyphs);
        // A clip's picture goes with its frame, so it shows when the frame is drawn and goes when it does.
        let pictures: HashMap<String, crate::ink::Picture> = crate::ink::pictures(g, &laid, &page.sources, &mut cuts).into_iter().map(|(id, p)| (format!("{id}|box"), p)).collect();
        if !g.nodes.is_empty() || g.underlay().is_some() {
            let b = &laid.bounds;
            area = Some(area.map_or([b.x0, b.y0, b.x1, b.y1], |a| [a[0].min(b.x0), a[1].min(b.y0), a[2].max(b.x1), a[3].max(b.y1)]));
        }
        let mut shown = vec![];
        for piece in composed {
            let Some(style) = piece.lines.first().map(|l| l.style) else { continue };
            let id = format!("{}#{:06x}#{}", piece.key, style.rgb, style.alpha);
            let index = *known.entry(id).or_insert_with(|| {
                let mut r = Rng::new(&piece.seed);
                let strokes: Vec<Stroke> = piece
                    .lines
                    .iter()
                    .map(|line| {
                        let inked = line.inked(&mut r);
                        Stroke { outline: outline(&inked, 1.0), length: inked.length, width: inked.width, centre: inked.along().to_vec() }
                    })
                    .collect();
                let (shape, at) = shapes.place(strokes);
                let mut placed = json!([format!("#{:06x}", style.rgb), style.alpha, style.under, shape, at[0], at[1]]);
                if let Some(p) = pictures.get(&piece.seed) {
                    let image = images.index(p.image.data_url());
                    placed.as_array_mut().expect("made as an array").push(json!({ "i": image, "x": p.x, "y": p.y, "w": p.w, "h": p.h }));
                }
                pieces.push(placed);
                pieces.len() - 1
            });
            shown.push(index);
        }
        // Frame 0 is the empty board, and frame n is what step n had reached.
        let step = i.checked_sub(1).and_then(|s| page.steps.get(s));
        let mut frame = json!({ "p": shown, "t": step.map_or(0.0, |s| s["t"].as_f64().unwrap_or(0.0)), "l": step.map_or(0, |s| s["line"].as_u64().unwrap_or(0)) });
        if let Some(heard) = heard {
            frame["s"] = json!(i.checked_sub(1).and_then(|s| heard.get(s)).map_or(0.0, |s| (s * 1000.0).round() / 1000.0));
        }
        frames.push(frame);
    }
    let a = area.unwrap_or([0.0, 0.0, 800.0, 500.0]);
    let bounds = [a[0] - PADDING, a[1] - PADDING, a[2] - a[0] + 2.0 * PADDING, a[3] - a[1] + 2.0 * PADDING];
    let image = page.image.as_ref().zip(page.graph.underlay()).map(|(image, (w, h))| json!({ "href": image.data_url(), "w": w, "h": h }));
    json!({ "box": bounds, "shapes": shapes.written, "pieces": pieces, "images": images.list, "frames": frames, "page": image })
}

/// JSON inside a script: `</script>` must not end it early, nor these two line separators break it.
fn script_safe(value: &Value) -> String {
    value.to_string().replace('<', "\\u003c").replace('\u{2028}', "\\u2028").replace('\u{2029}', "\\u2029")
}

fn html_text(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// The page's own words, in the meeting's interface language.
fn words(english: bool) -> Value {
    if english {
        json!({ "play": "Play", "pause": "Pause", "end": "Skip to end", "replay": "Alcyo replay", "summary": "Summary", "transcript": "Transcript", "count": "{} lines", "board": "Board", "boardN": "Board {}", "live": "Live", "lost": "Reconnecting…", "ended": "Sharing has stopped", "position": "Replay position", "steps": "Step {at} of {n}", "timeOf": "{now} of {all}", "speed": "Speed {}×", "look": "Follow this step", "whole": "Whole board" })
    } else {
        json!({ "play": "播放", "pause": "暂停", "end": "跳到结尾", "replay": "Alcyo 回放", "summary": "摘要", "transcript": "会议记录", "count": "{} 句", "board": "板书", "boardN": "第 {} 张板", "live": "直播中", "lost": "正在重新连接…", "ended": "已停止共享", "position": "回放进度", "steps": "第 {at} / {n} 步", "timeOf": "{now}，共 {all}", "speed": "速度 {}×", "look": "看这一步", "whole": "全览" })
    }
}

/// The meeting's words for the page: everything but its boards.
fn meeting_data(doc: &Doc) -> Value {
    let note = doc.omits_visuals.then(|| if doc.english { "Imported pages and free-edit content are not included." } else { "导入页和自由编辑内容没有包含在内。" });
    let lines: Vec<Value> = doc.lines.iter().map(|l| json!({ "s": l.speaker, "t": format!("{}{}", l.text, l.also_note(doc.english)), "m": l.manual })).collect();
    json!({ "title": doc.title, "began": doc.began, "summary": doc.summary.trim(), "words": words(doc.english), "note": note, "lines": lines })
}

/// With `sound`, the page carries the meeting's sound and plays the board in real time beside it.
pub fn replay_page(doc: &Doc, pages: &[Page], glyphs: &mut Glyphs, sound: Option<&crate::Sound>) -> String {
    let boards: Vec<Value> = pages
        .iter()
        .map(|page| {
            let heard: Option<Vec<f64>> = sound.map(|s| s.times_ms(&page.steps).into_iter().map(|ms| ms / 1000.0).collect());
            board_data(page, glyphs, heard.as_deref())
        })
        .collect();
    let mut data = meeting_data(doc);
    data["boards"] = json!(boards);
    data["paper"] = json!(format!("#{:06x}", glyphs.paper()));
    if let Some(sound) = sound {
        use base64::Engine;
        data["sound"] = json!(format!("data:audio/webm;base64,{}", base64::engine::general_purpose::STANDARD.encode(sound.webm())));
    }
    page_html(doc, &data)
}

/// A meeting shown live on the network, as it goes on. Each board is laid out again only when it changed,
/// so a long meeting costs little on each step.
#[derive(Default)]
pub struct Live {
    /// Each board's data without its page image, and what it was made from.
    boards: Vec<Option<(u64, Value)>>,
}

impl Live {
    /// The meeting now, for the stream: its words and its boards, the board it is on, and each board's page
    /// image apart as a data URL, since an image is sent to each viewer only once.
    pub fn data(&mut self, doc: &Doc, pages: &[Page], current: usize, glyphs: &mut Glyphs) -> (Value, Vec<Option<String>>) {
        self.boards.resize(pages.len(), None);
        self.boards.truncate(pages.len());
        let mut images = vec![];
        let mut boards = vec![];
        for (page, kept) in pages.iter().zip(&mut self.boards) {
            let made_from = fingerprint(page);
            if kept.as_ref().is_none_or(|(from, _)| *from != made_from) {
                let mut board = board_data(page, glyphs, None);
                if let Some(page) = board.get_mut("page").filter(|p| p.is_object()) {
                    page.as_object_mut().expect("checked").remove("href");
                }
                *kept = Some((made_from, board));
            }
            boards.push(kept.as_ref().expect("made above").1.clone());
            images.push(page.image.as_ref().filter(|_| page.graph.underlay().is_some()).map(PageImage::data_url));
        }
        let mut data = meeting_data(doc);
        data["boards"] = json!(boards);
        data["current"] = json!(current.min(pages.len().saturating_sub(1)));
        data["live"] = json!(true);
        data["paper"] = json!(format!("#{:06x}", glyphs.paper()));
        (data, images)
    }
}

/// What a board's data is made from, so it is made again only when that changes.
fn fingerprint(page: &Page) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    page.steps.len().hash(&mut h);
    serde_json::to_string(&page.graph).unwrap_or_default().hash(&mut h);
    page.memory.to_string().hash(&mut h);
    page.image.as_ref().map(|i| i.bytes.len()).hash(&mut h);
    let mut sources: Vec<_> = page.sources.keys().collect();
    sources.sort();
    sources.hash(&mut h);
    h.finish()
}

/// The live page, with the meeting as it is now inside it; a viewer's browser follows it from there.
pub fn live_page(doc: &Doc, data: &Value) -> String {
    page_html(doc, data)
}

fn page_html(doc: &Doc, data: &Value) -> String {
    let licenses = format!(
        "Japanese stroke data: KanjiVG, Copyright (C) 2009/2010/2011 Ulrich Apel. https://kanjivg.tagaini.net/ adapted centerlines, CC BY-SA 3.0 https://creativecommons.org/licenses/by-sa/3.0/\nKorean stroke data: centerlines derived from Xiaolai SC, Copyright 2020-2024 LXGW https://github.com/lxgw/kose-font and Copyright 2014 Nozomi Seto, under the SIL Open Font License 1.1, copied below.\nChinese stroke data, when Shouji's hand is chosen: centerlines adapted from Yozai, Copyright 2020, 2024 LXGW https://github.com/lxgw/yozai-font and Copyright (c) 2021-03-07, Y.Oz (Y.OzVox), under the same license.\nHandwriting in a font, when one is chosen: only the outlines of the characters written, from Zhi Mang Xing (Copyright 2018 The Zhi Mang Xing Project Authors), Yozai (Copyright 2020, 2024 LXGW and 2021 Y.Oz), LXGW WenKai or LXGW Marker Gothic (Copyright 2021-2026 LXGW), Kalam (Copyright (c) 2014, Indian Type Foundry) or Patrick Hand (Copyright (c) 2010-2012 Patrick Wagesreiter), each under the SIL Open Font License 1.1; or from a font on the device it was written on, which is not part of this page.\n{}\n{}",
        include_str!("../../../assets/licenses/handwritten-OFL.txt"),
        include_str!("../../../assets/licenses/handwritten-cascadia.txt"),
    );
    let suffix = if doc.english { "Replay" } else { "回放" };
    // The meeting's own words go in last and apart, so they can never be taken for a marker.
    let (head, tail) = TEMPLATE.split_once("__DATA__").expect("the template has a place for the data");
    // A live page reaches back to where it came from for the meeting as it changes, and nowhere else.
    let head = if data["live"] == json!(true) { head.replacen("default-src 'none';", "default-src 'none'; connect-src 'self';", 1) } else { head.to_string() };
    let head = head
        .replacen("__LANG__", if doc.english { "en" } else { "zh-CN" }, 1)
        // The boards' paper, as they were written: white for white paper and black ink.
        .replacen("__PAPER__", data["paper"].as_str().filter(|p| p.len() == 7 && p.starts_with('#') && p[1..].chars().all(|c| c.is_ascii_hexdigit())).unwrap_or(&format!("#{PAPER:06x}")), 1)
        .replacen("__LICENSES__", &licenses.replace("-->", "- ->"), 1)
        .replacen("__TITLE__", &html_text(&format!("{} · {suffix}", doc.title)), 1);
    format!("{head}{}{tail}", script_safe(data))
}

#[cfg(test)]
mod tests {
    /// The page shows every line only at the meeting's true end (the board it ends on, its last step, the sound played
    /// out), not at the end of any board or when the last step is heard with sound still to come.
    /// The replay's bar, which the page's own script fills: without sound its slider goes by step and says which of
    /// how many, never the steps' times (a word changed the next day made a 14-second meeting 27:24:12 long); with
    /// sound, the sound's time. The slider and the speed are named in both languages, and on a narrow screen the
    /// slider takes a row of its own, as wide as the bar, the buttons wrapping under it rather than cut off.
    #[test]
    fn the_bar_counts_steps_without_sound_and_is_named_and_usable_narrow() {
        let bar = &TEMPLATE[TEMPLATE.find("function showBar").unwrap()..];
        let bar = &bar[..bar.find("\n  }\n").unwrap()];
        let silent = &bar[bar.find("const n = total()").unwrap()..];
        assert!(!silent.contains("clock(") && !silent.contains(".t "), "no time from the steps: {silent}");
        assert!(silent.contains("W.steps") && silent.contains("aria-valuetext"));
        assert!(bar.contains("clock(sound.currentTime * 1000)") && bar.contains("W.timeOf"), "with sound, its time");
        assert!(TEMPLATE.contains("seekBar.setAttribute('aria-label', W.position)"));
        for english in [true, false] {
            let w = words(english);
            for key in ["position", "steps", "timeOf", "speed"] {
                assert!(w[key].as_str().is_some_and(|t| !t.is_empty()), "{key}");
            }
            assert!(["{at}", "{n}"].iter().all(|k| w["steps"].as_str().unwrap().contains(k)));
            assert!(["{now}", "{all}"].iter().all(|k| w["timeOf"].as_str().unwrap().contains(k)));
        }
        assert_eq!(words(true)["steps"], "Step {at} of {n}");
        assert_eq!(words(false)["steps"], "第 {at} / {n} 步");
        assert!(TEMPLATE.contains("@media (max-width:600px){#bar{flex-wrap:wrap;row-gap:4px}#seek{order:-1;flex:1 0 100%}"));
        assert!(TEMPLATE.contains("@media (pointer:coarse){#bar button{min-height:44px;min-width:44px}#seek{height:44px}}"));
    }

    #[test]
    fn the_page_shows_every_line_only_at_the_meeting_s_end() {
        let show = &super::TEMPLATE[super::TEMPLATE.find("function showLines").unwrap()..];
        assert!(show.contains("const atEnd = meetingEnded()"), "showLines decides by the meeting's end");
        let ended = &super::TEMPLATE[super::TEMPLATE.find("function meetingEnded").unwrap()..];
        let ended = &ended[..ended.find("\n  }").unwrap()];
        for part in ["at >= total()", "page === lastBoard()", "sound.ended"] {
            assert!(ended.contains(part), "{part}");
        }
        assert!(super::TEMPLATE.contains("follow(); showLines(true)"), "the sound ending shows the last lines");
    }

    use super::*;
    use crate::Said;
    use alcyo_board::graph::parse_ops;
    use alcyo_board::steps::diff;
    use std::path::Path;

    fn glyphs() -> Glyphs {
        Glyphs::from_checkout(Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))).unwrap()
    }

    /// Whether this checkout has the Chinese stroke data (assets/hanzi). CI does not fetch it, and without it Chinese
    /// is written with no ink, so a check on it would pass on nothing; the English letters come with the crate.
    fn hanzi_here(glyphs: &mut Glyphs) -> bool {
        glyphs.get('迁').is_some_and(|g| !g.strokes.is_empty())
    }

    impl Page {
        fn clone_page(&self) -> Page {
            Page { graph: self.graph.clone(), memory: self.memory.clone(), steps: self.steps.clone(), image: self.image.clone(), sources: self.sources.clone() }
        }
    }

    fn page(rounds: &[&str]) -> Page {
        let (mut g, mut steps) = (Graph::default(), vec![]);
        for (i, ops) in rounds.iter().enumerate() {
            let before = g.clone();
            g.apply(&parse_ops(ops));
            steps.push(json!({ "t": 1000 + i * 1000, "line": i + 1, "d": diff(&before, &g).unwrap() }));
        }
        Page { graph: g, memory: Value::Null, steps, image: None, sources: Default::default() }
    }

    fn doc(title: &str, text: &str) -> Doc {
        Doc {
            title: title.into(),
            exported: String::new(),
            began: "2026-01-02 03:04".into(),
            summary: "### 结论\n- 好".into(),
            boards: vec![],
            lines: vec![Said { speaker: Some("A".into()), text: text.into(), page: 0, manual: false, also: vec![] }],
            english: false,
            omits_visuals: false,
        }
    }

    fn embedded(html: &str) -> Value {
        let start = html.find("let DATA=").unwrap() + "let DATA=".len();
        let end = start + html[start..].find(";</script>").unwrap();
        serde_json::from_str(&html[start..end]).unwrap()
    }

    #[test]
    fn a_live_meeting_keeps_its_images_apart_and_lays_out_only_what_changed() {
        let mut glyphs = glyphs();
        let mut live = Live::default();
        let mut first = page(&["T 「甲」"]);
        first.image = None;
        let pages = vec![first, page(&["T 「乙」", "L 「乙」 「丙」"])];
        let (data, images) = live.data(&doc("t", "x"), &pages, 1, &mut glyphs);
        assert_eq!(data["current"], 1);
        assert_eq!(data["live"], true);
        assert_eq!(images, [None, None]);
        assert_eq!(data["boards"].as_array().unwrap().len(), 2);
        let made = live.boards.iter().map(|b| b.as_ref().unwrap().0).collect::<Vec<_>>();
        // A step on the second board leaves the first as it was made.
        let pages = vec![pages[0].clone_page(), page(&["T 「乙」", "L 「乙」 「丙」", "L 「乙」 「丁」"])];
        let (data, _) = live.data(&doc("t", "x"), &pages, 1, &mut glyphs);
        assert_eq!(live.boards[0].as_ref().unwrap().0, made[0]);
        assert_ne!(live.boards[1].as_ref().unwrap().0, made[1]);
        assert_eq!(data["boards"][1]["frames"].as_array().unwrap().len(), 4);
        let html = live_page(&doc("t", "x"), &data);
        assert!(html.contains("connect-src 'self'"), "a live page may reach its own stream");
        assert!(!replay_page(&doc("t", "x"), &pages, &mut glyphs, None).contains("connect-src"), "a saved page reaches nowhere");
    }

    /// The player lets go of what it writes with (compact40: at 4×, steps 56 to 59 left 4,977 masks animating over
    /// the whole board, and five turns of the wheel took 36 s; without them, 0.23 s): each written step's masks go
    /// once it is written; a step with less than a frame for each stroke (a whole board laid out again), one dragged
    /// to, and any with motion kept down are put down at once with none; and drawing a board afresh leaves no timer
    /// of the last behind. Every stroke is still put down whole, with its own path, and a step after another still
    /// writes itself as before.
    #[test]
    fn written_ink_lets_go_of_its_masks() {
        let player = TEMPLATE;
        assert!(player.contains("if (clip) { shape.removeAttribute('mask'); clip.remove() }"), "masks go once written");
        // A font's character (no centre line) is put down whole at its turn: no mask is made for it, and once written
        // nothing of its wait is left on it; with motion kept down it is there at once.
        let (_, filled) = player.split_once("if (when && !piece[2] && !stroke[1]) {").expect("a font's character is written apart");
        let (filled, _) = filled.split_once("} else if (when && !piece[2]) {").expect("before a stroke's mask");
        assert!(!filled.contains("el('mask'") && !filled.contains("setAttribute('mask'") && !filled.contains("stroke[1]"), "no mask for it: {filled}");
        assert!(filled.contains("shape.classList.add('f')") && filled.contains("masked.push([shape, null])"), "{filled}");
        assert!(player.contains("else { shape.classList.remove('f'); shape.style.removeProperty('animation-delay') }"), "its wait goes once written");
        assert!(player.contains(".f{animation:f 1ms step-end both}") && player.contains("@keyframes f{from{opacity:0}to{opacity:1}}"), "hidden until its turn, then whole");
        assert!(player.contains(".f{animation:none}"), "at once with motion kept down");
        assert!(player.contains("settling.delete(done); release(masked)"), "strokes and characters let go of together, once written");
        assert!(player.contains("const FRAME = 16") && player.contains("(natural * k) / lengths.length < FRAME"), "no mask for less than a frame");
        assert!(player.contains("pace(strokes.map((s) => s[2]), room, still.matches)"), "nor with motion kept down");
        assert!(player.contains("settleAll()\n      inkLayer.replaceChildren()"), "no timer left over");
        assert!(player.contains("seek(Number(seekBar.value), true, true)") && player.contains("hear(Number(seekBar.value) / 10)"), "dragged to: drawn at once");
        assert!(player.contains("const step = !jumped && reached === at + 1") && player.contains("const step = !jumped && next === at + 1"));
        assert!(player.contains("timer = setTimeout(() => seek(at + 1, true), waitBefore(at))"), "played: written as before");
        assert_eq!(player.matches("const shape = el('path', { d: stroke[0] })").count(), 1, "every stroke whole");
        assert!(player.contains("viewing = requestAnimationFrame("), "the view once a frame");
    }

    #[test]
    fn every_step_has_a_frame_and_the_last_shows_the_whole_board() {
        let html = replay_page(&doc("评审", "说"), &[page(&["T 「甲」", "L 「甲」 「乙」", "E 「丙」 -> 「丁」"])], &mut glyphs(), None);
        let data = embedded(&html);
        let board = &data["boards"][0];
        let frames = board["frames"].as_array().unwrap();
        assert_eq!(frames.len(), 4, "the empty board and three steps");
        assert!(frames[0]["p"].as_array().unwrap().is_empty());
        let sizes: Vec<usize> = frames.iter().map(|f| f["p"].as_array().unwrap().len()).collect();
        assert!(sizes.windows(2).all(|w| w[0] < w[1]), "{sizes:?}");
        assert_eq!(frames[3]["l"], 3);
        assert_eq!(frames[3]["t"].as_f64(), Some(3000.0));
    }

    #[test]
    fn ink_shown_in_many_steps_is_stored_once() {
        let html = replay_page(&doc("t", "x"), &[page(&["T 「甲」", "T 「乙」"])], &mut glyphs(), None);
        let data = embedded(&html);
        let board = &data["boards"][0];
        let frames = board["frames"].as_array().unwrap();
        let last = frames[2]["p"].as_array().unwrap();
        assert_eq!(board["pieces"].as_array().unwrap().len(), last.len(), "nothing moved, so nothing is stored twice");
        for shown in frames[1]["p"].as_array().unwrap() {
            assert!(last.contains(shown));
        }
    }

    /// A path as the page wrote it before: every point in full.
    fn path_before(points: &[Pt], close: bool) -> String {
        let mut d = String::new();
        for (i, p) in points.iter().enumerate() {
            let _ = write!(d, "{}{:.1} {:.1}", if i == 0 { 'M' } else { 'L' }, p[0], p[1]);
        }
        if close {
            d.push('Z');
        }
        d
    }

    /// A path the page draws, back as its points, as a browser reads it: `M`, `L` and `l`, numbers apart by a
    /// space or a minus sign, a command going on for as many pairs as follow it.
    fn points(d: &str) -> Vec<[f64; 2]> {
        let (mut out, mut numbers, mut command, mut at) = (vec![], vec![], 'M', [0.0, 0.0]);
        let mut flush = |command: char, numbers: &mut Vec<f64>, out: &mut Vec<[f64; 2]>| {
            for (i, pair) in numbers.chunks(2).enumerate() {
                at = if command == 'l' && !(out.is_empty() && i == 0) { [at[0] + pair[0], at[1] + pair[1]] } else { [pair[0], pair[1]] };
                out.push(at);
            }
            numbers.clear();
        };
        let mut number = String::new();
        for c in d.chars().chain([' ']) {
            if c.is_ascii_digit() || c == '.' || (c == '-' && number.is_empty()) {
                number.push(c);
                continue;
            }
            if !number.is_empty() {
                numbers.push(number.parse::<f64>().unwrap_or_else(|_| panic!("{number} in {d}")));
                number.clear();
            }
            if c == '-' {
                number.push(c);
            } else if c.is_ascii_alphabetic() {
                flush(command, &mut numbers, &mut out);
                command = c;
            }
        }
        flush(command, &mut numbers, &mut out);
        out
    }

    #[test]
    fn a_path_is_written_by_the_step_to_the_same_tenths() {
        let pts: Vec<Pt> = vec![[10.04, -3.0], [10.36, -3.25], [9.0, 0.0], [-0.04, 0.06], [1234.5, 6.7]];
        let d = path(&pts, true);
        assert_eq!(d, "M10-3l.4-.3-1.4 3.3-9 .1 1234.5 6.6Z");
        for (p, q) in points(&d).iter().zip(&pts) {
            assert!((p[0] - f64::from(q[0])).abs() < 0.051 && (p[1] - f64::from(q[1])).abs() < 0.051, "{p:?} {q:?}");
        }
        assert_eq!(points(&path_before(&pts, true)).len(), pts.len());
        assert_eq!(path(&[[1.0, 2.0]], false), "M1 2");
        assert_eq!(path(&[], false), "");
    }

    /// Each piece as the page draws it: colour, opacity, under, each stroke's outline and centre line in board
    /// coordinates with its length and width, and the clip's picture.
    type Drawn = (Value, Value, Value, Vec<(Vec<[f64; 2]>, Vec<[f64; 2]>, f64, f64)>, Option<Value>);

    fn drawn(board: &Value) -> Vec<Drawn> {
        board["pieces"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| {
                let (x, y) = (p[4].as_f64().unwrap(), p[5].as_f64().unwrap());
                let moved = |d: &Value| points(d.as_str().unwrap()).into_iter().map(|q| [q[0] + x, q[1] + y]).collect();
                let strokes = board["shapes"][p[3].as_u64().unwrap() as usize].as_array().unwrap().iter().map(|s| (moved(&s[0]), moved(&s[1]), s[2].as_f64().unwrap(), s[3].as_f64().unwrap())).collect();
                let picture = p.get(6).map(|c| {
                    let mut c = c.clone();
                    let href = board["images"][c["i"].as_u64().unwrap() as usize].clone();
                    c.as_object_mut().unwrap().remove("i");
                    c["href"] = href;
                    c
                });
                (p[0].clone(), p[1].clone(), p[2].clone(), strokes, picture)
            })
            .collect()
    }

    /// The board's data as the page made it before drawings were kept apart from where they go: each piece
    /// with its own strokes, in board coordinates.
    fn board_data_before(page: &Page, glyphs: &mut Glyphs) -> Value {
        let final_graph = ink_only(&page.graph);
        let mut graphs = vec![];
        if !page.steps.is_empty() {
            let mut g = Graph::default();
            graphs.push(g.clone());
            for step in &page.steps[..page.steps.len() - 1] {
                g = apply_step(&g, step);
                graphs.push(g.clone());
            }
        }
        graphs.push(final_graph);
        let mut layout = StableLayout::default();
        layout.restore(&page.memory);
        let mut known: HashMap<String, usize> = HashMap::new();
        let mut pieces: Vec<Value> = vec![];
        let mut frames = vec![];
        let mut cuts = HashMap::new();
        for (i, g) in graphs.iter().enumerate() {
            let laid = layout.layout(g, &mut first_diagram);
            let (composed, _) = compose(g, &laid, glyphs);
            let pictures: HashMap<String, crate::ink::Picture> = crate::ink::pictures(g, &laid, &page.sources, &mut cuts).into_iter().map(|(id, p)| (format!("{id}|box"), p)).collect();
            let mut shown = vec![];
            for piece in composed {
                let Some(style) = piece.lines.first().map(|l| l.style) else { continue };
                let id = format!("{}#{:06x}#{}", piece.key, style.rgb, style.alpha);
                let index = *known.entry(id).or_insert_with(|| {
                    let mut r = Rng::new(&piece.seed);
                    let strokes: Vec<Value> = piece
                        .lines
                        .iter()
                        .map(|line| {
                            let inked = line.inked(&mut r);
                            json!([path_before(&outline(&inked, 1.0), true), path_before(inked.along(), false), (inked.length * 10.0).round() / 10.0, inked.width])
                        })
                        .collect();
                    match pictures.get(&piece.seed) {
                        Some(p) => pieces.push(json!([format!("#{:06x}", style.rgb), style.alpha, style.under, strokes, { "href": p.image.data_url(), "x": p.x, "y": p.y, "w": p.w, "h": p.h }])),
                        None => pieces.push(json!([format!("#{:06x}", style.rgb), style.alpha, style.under, strokes])),
                    }
                    pieces.len() - 1
                });
                shown.push(index);
            }
            let step = i.checked_sub(1).and_then(|s| page.steps.get(s));
            frames.push(json!({ "p": shown, "t": step.map_or(0.0, |s| s["t"].as_f64().unwrap_or(0.0)), "l": step.map_or(0, |s| s["line"].as_u64().unwrap_or(0)) }));
        }
        json!({ "pieces": pieces, "frames": frames })
    }

    /// A board whose rows move as others go in above them, with a starred row and a struck-out one.
    fn moving_page() -> Page {
        page(&["T 「Release checklist」", "L n1 「Load testing」", "L n1 「Release notes」", "L n2 「Before launch」\nM n2 星标", "L n1 「回滚预案」"])
    }

    /// Two clip cards of the same part of the page, under a title, the second card put down below the first.
    fn page_with_clips() -> Page {
        use alcyo_board::graph::Clip;
        let mut picture = image::RgbaImage::new(40, 20);
        for (x, _, p) in picture.enumerate_pixels_mut() {
            *p = if x < 20 { image::Rgba([220, 30, 30, 255]) } else { image::Rgba([30, 30, 220, 255]) };
        }
        let mut bytes = std::io::Cursor::new(vec![]);
        picture.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
        let source = PageImage { mime: "image/png".into(), bytes: bytes.into_inner() };
        let clip = Clip { src: String::new(), pw: 400.0, ph: 200.0, x: 210.0, y: 10.0, w: 180.0, h: 180.0 };
        let (mut g, mut steps) = (Graph::default(), vec![]);
        let mut step = |g: &mut Graph, change: &dyn Fn(&mut Graph)| {
            let before = g.clone();
            change(g);
            steps.push(json!({ "t": 1000 + steps.len() * 1000, "line": steps.len() + 1, "d": diff(&before, g).unwrap() }));
        };
        step(&mut g, &|g| g.apply(&parse_ops("T 「Screens」")));
        step(&mut g, &|g| {
            let id = g.add_clip("first", "", &clip);
            g.place(&id, 0.0, 300.0);
        });
        step(&mut g, &|g| {
            let id = g.add_clip("second", "", &clip);
            g.place(&id, 0.0, 600.0);
        });
        let mut sources = crate::ink::Sources::new();
        sources.insert(String::new(), source);
        Page { graph: g, memory: Value::Null, steps, image: None, sources }
    }

    /// The page shows the very strokes it showed before, in the same order, at each step: only how they are
    /// stored has changed.
    #[test]
    fn the_page_replays_the_same_strokes_in_the_same_order_as_before() {
        let mut glyphs = glyphs();
        let mut pages = vec![moving_page(), page(&["T 「Review」", "L n1 「API」", "L n1 「Database migration」", "L n2 「Export report」", "D n3"]), page_with_clips()];
        if hanzi_here(&mut glyphs) {
            pages.push(page(&["T 「评审」", "L n1 「接口」", "L n1 「数据库迁移」", "L n2 「导出报表」", "D n3"]));
        }
        for page in pages {
            let before = board_data_before(&page, &mut glyphs);
            let now = board_data(&page, &mut glyphs, None);
            assert_eq!(now["frames"], before["frames"], "the same pieces at each step, in the same order");
            let old: Vec<Drawn> = before["pieces"]
                .as_array()
                .unwrap()
                .iter()
                .map(|p| {
                    let strokes = p[3].as_array().unwrap().iter().map(|s| (points(s[0].as_str().unwrap()), points(s[1].as_str().unwrap()), s[2].as_f64().unwrap(), s[3].as_f64().unwrap())).collect();
                    (p[0].clone(), p[1].clone(), p[2].clone(), strokes, p.get(4).cloned())
                })
                .collect();
            let new = drawn(&now);
            assert_eq!(new.len(), old.len());
            assert!(old.iter().map(|d| d.3.len()).sum::<usize>() > 0, "the page draws some ink to compare");
            for (i, (a, b)) in old.iter().zip(&new).enumerate() {
                assert_eq!((&a.0, &a.1, &a.2, &a.4), (&b.0, &b.1, &b.2, &b.4), "piece {i}");
                assert_eq!(a.3.len(), b.3.len(), "piece {i}");
                for (s, t) in a.3.iter().zip(&b.3) {
                    assert_eq!((s.0.len(), s.1.len(), s.2, s.3), (t.0.len(), t.1.len(), t.2, t.3), "piece {i}");
                    // Each point within a few hundredths of a pixel of where it was, past the tenth both write.
                    for (p, q) in s.0.iter().chain(&s.1).zip(t.0.iter().chain(&t.1)) {
                        assert!((p[0] - q[0]).abs() <= 0.16 && (p[1] - q[1]).abs() <= 0.16, "piece {i}: {p:?} now {q:?}");
                    }
                }
            }
        }
    }

    /// Two columns side by side, as kept; a long formula under the left one pushed the right one down, was taken
    /// off, and a short one went under the right one. The page's last frame is the board as kept, as a page with
    /// nothing to replay shows it (and the board and its pictures), not the right column still pushed down.
    #[test]
    fn the_last_frame_is_the_board_as_kept_after_a_column_was_pushed_down() {
        let mut glyphs = glyphs();
        let mut history = page(&[
            "T 「Reminders」\nL n1 「Check tyres」\nL n1 「Fill bottles」",
            "T 「Lunch」\nL n4 「Noodles in town」",
            "F n1 「1 + 2 + 3 + 4 + 5 + 6 + 7 + 8 + 9 + 10 + 11 + 12 + 13 + 14 + 15 = \\boxed{120}」",
            "D n6",
            "F n5 「2 \\times 20 = \\boxed{40}」",
        ]);
        history.memory = json!({ "regionAt": [["n1", { "x": 0.0, "y": 0.0 }], ["n4", { "x": 400.0, "y": 0.0 }]] });
        let kept = Page { steps: vec![], ..history.clone_page() };
        let last = |board: &Value| -> Vec<Drawn> {
            let all = drawn(board);
            board["frames"].as_array().unwrap().last().unwrap()["p"].as_array().unwrap().iter().map(|i| all[i.as_u64().unwrap() as usize].clone()).collect()
        };
        let (replayed, still) = (last(&board_data(&history, &mut glyphs, None)), last(&board_data(&kept, &mut glyphs, None)));
        assert_eq!(replayed.len(), still.len());
        assert!(!still.is_empty(), "the board draws some ink to compare");
        for (i, (a, b)) in replayed.iter().zip(&still).enumerate() {
            assert_eq!((&a.0, &a.1, &a.2, a.3.len()), (&b.0, &b.1, &b.2, b.3.len()), "piece {i}");
            for (s, t) in a.3.iter().zip(&b.3) {
                for (p, q) in s.0.iter().chain(&s.1).zip(t.0.iter().chain(&t.1)) {
                    assert!((p[0] - q[0]).abs() <= 0.16 && (p[1] - q[1]).abs() <= 0.16, "piece {i}: {p:?}, kept at {q:?}");
                }
            }
        }
    }

    /// Following a long board's steps (an experiment): a step's new writing is the pieces whose drawing no earlier
    /// frame showed. A row moved down by one put above it is a piece put down elsewhere with a drawing already shown,
    /// so it is never taken for new; the row put in is. Offered only as the page decides, hidden until then, in both
    /// languages, the whole view staying the first.
    #[test]
    fn a_step_s_new_writing_is_what_no_earlier_frame_drew() {
        let board = board_data(&moving_page(), &mut glyphs(), None);
        let (pieces, frames) = (board["pieces"].as_array().unwrap(), board["frames"].as_array().unwrap());
        let shape = |i: &Value| pieces[i.as_u64().unwrap() as usize][3].as_u64().unwrap();
        let mut seen = std::collections::HashSet::new();
        let (mut moved, mut new) = (0, vec![]);
        for (f, frame) in frames.iter().enumerate() {
            let before: Vec<&Value> = f.checked_sub(1).map_or(vec![], |b| frames[b]["p"].as_array().unwrap().iter().collect());
            let mut fresh = 0;
            for i in frame["p"].as_array().unwrap() {
                if seen.insert(shape(i)) {
                    fresh += 1;
                } else if !before.contains(&i) {
                    moved += 1;
                }
            }
            new.push(fresh);
        }
        assert!(moved > 0, "a row moved down is drawn again with the drawing it had");
        assert!(new[1] > 0 && new[0] == 0, "the first step's writing is new, the empty board's nothing: {new:?}");
        let look = &TEMPLATE[TEMPLATE.find("function canFollow").unwrap()..];
        let look = &look[..look.find("\n  }\n").unwrap()];
        assert!(look.contains("LIVE || b.page") && look.contains("READABLE / 2"), "{look}");
        assert!(TEMPLATE.contains("const READABLE = 0.9, LEAST = 0.75, MARGIN = 12"));
        assert!(TEMPLATE.contains(r#"<button id="look" type="button" aria-pressed="false" hidden></button>"#), "hidden until offered");
        assert!(TEMPLATE.contains("let following = false"), "the whole view first");
        for (english, look, whole) in [(true, "Follow this step", "Whole board"), (false, "看这一步", "全览")] {
            assert_eq!((words(english)["look"].as_str(), words(english)["whole"].as_str()), (Some(look), Some(whole)));
        }
    }

    /// The follow button says what it does: moved or zoomed by hand from the whole view, it offers the whole board
    /// again, which is what a press then gives, not Follow; moving by hand stops following; and moving measures
    /// nothing, writing the button only when its words change.
    #[test]
    fn the_follow_button_says_what_a_press_does_after_the_board_is_moved() {
        let part = |from: &str| {
            let rest = &TEMPLATE[TEMPLATE.find(from).unwrap()..];
            &rest[..rest.find("\n  }\n").unwrap()]
        };
        let (say, moved, zoom) = (part("function sayLook"), part("function moved"), part("function zoom"));
        assert!(say.contains("following || view ? W.whole : W.look"), "{say}");
        assert!(say.contains("=== says) return"), "written only when it changes: {say}");
        assert!(TEMPLATE.contains("if (following || view) { following = false; view = null; showView(true) }"), "a press when it says Whole board");
        assert!(moved.contains("following = false") && moved.contains("sayLook()"), "{moved}");
        assert!(!moved.contains("canFollow") && !moved.contains("getBoundingClientRect") && !moved.contains("showLook"), "nothing measured: {moved}");
        assert!(zoom.contains("moved()"), "{zoom}");
        let drag = &TEMPLATE[TEMPLATE.find("svg.addEventListener('pointermove'").unwrap()..];
        let drag = &drag[..drag.find("\n  })\n").unwrap()];
        assert!(drag.contains("moved()") && !drag.contains("showLook"), "{drag}");
        assert!(!TEMPLATE.contains("stopFollowing"));
    }

    /// Any board moved or zoomed by hand can be put back: Whole board shows on it (a short board, one frame, a page
    /// under it, live), not only on a board too big to read whole, as soon as it is moved, with nothing measured;
    /// pressed, the view is the board's own again, and the button goes where following is not offered; turned (a
    /// resize), a board still moved keeps it.
    #[test]
    fn whole_board_puts_back_any_board_moved_by_hand() {
        let part = |from: &str| {
            let rest = &TEMPLATE[TEMPLATE.find(from).unwrap()..];
            &rest[..rest.find("\n  }\n").unwrap()]
        };
        let (show, moved) = (part("function showLook"), part("function moved"));
        assert!(show.contains("$('look').hidden = !offered && !view"), "{show}");
        assert!(moved.contains("if ($('look').hidden) $('look').hidden = false"), "{moved}");
        assert!(!moved.contains("canFollow") && !moved.contains("getBoundingClientRect"), "nothing measured: {moved}");
        let press = &TEMPLATE[TEMPLATE.find("$('look').addEventListener('click'").unwrap()..];
        let press = &press[..press.find("\n  })\n").unwrap()];
        assert!(press.contains("view = null; showView(true)") && press.contains("showLook()"), "{press}");
        assert!(TEMPLATE.contains("(view || board().box).join(' ')"), "put back exactly as the board's own view");
        assert!(TEMPLATE.contains("addEventListener('resize', () => { if (following) lookAtStep(); showLook() })"));
    }

    /// Following frames a step's new writing all together at the reading size with a small margin, smaller as it
    /// needs down to 0.75; past that, the new piece with the most writing for its height (a line of words, never a
    /// long dashed frame round far-apart columns), by the same rule, and only past that again from its top left.
    #[test]
    fn following_frames_the_new_writing_or_its_densest_piece() {
        let part = |from: &str| {
            let rest = &TEMPLATE[TEMPLATE.find(from).unwrap()..];
            &rest[..rest.find("\n  }\n").unwrap()]
        };
        let (pieces, framing, look) = (part("function stepPieces"), part("function framing"), part("function lookAtStep"));
        assert!(pieces.contains("strokesOf(piece).length / Math.max(1, r.height)"), "{pieces}");
        assert!(framing.contains("Math.min(READABLE, (rect.width - 2 * MARGIN) / box[2], (rect.height - 2 * MARGIN) / box[3])") && framing.contains("if (!(k >= LEAST)) return null"), "{framing}");
        assert!(look.contains("p.dense > a.dense"), "{look}");
        let order = ["framing([all[0]", "|| framing(anchor, rect)", "|| [anchor[0] - MARGIN / LEAST"];
        let at: Vec<usize> = order.iter().map(|o| look.find(o).unwrap_or_else(|| panic!("{o}: {look}"))).collect();
        assert!(at.windows(2).all(|w| w[0] < w[1]), "all together, then the densest piece, then its top left");
        assert!(!look.contains("querySelector") && !pieces.contains("querySelector"), "only the new pieces are measured");
    }

    /// On a narrow screen the header leaves the title room beside the boards and the follow button, the boards' row
    /// scrolling within a third of it, every button there 44 px tall; and the bar's second row holds "Step 169 of 169"
    /// with its buttons, so stepping on does not wrap it and move the board. The desktop's rules stay as they were.
    #[test]
    fn the_narrow_header_and_bar_leave_room_and_do_not_jump() {
        let narrow = "@media (max-width:480px){header{padding:0 8px;gap:6px}#pages{max-width:34%}#pages button{min-height:44px}#look{padding:2px 8px}#bar{padding:8px;column-gap:6px}#bar button{padding:2px 6px}}";
        assert!(TEMPLATE.contains(narrow));
        assert!(TEMPLATE.contains("@media (pointer:coarse){#look,#pages button{min-height:44px}}"));
        assert!(TEMPLATE.contains("@media (pointer:coarse){#bar button{min-height:44px;min-width:44px}#seek{height:44px}}"), "44 px on touch, as before");
        assert!(TEMPLATE.contains("@media (max-width:600px){#bar{flex-wrap:wrap;row-gap:4px}"), "a long time still wraps");
        for rule in ["header{grid-column:1/-1;display:flex;align-items:center;gap:12px;padding:0 16px;", "#pages{margin-left:auto;display:flex;gap:4px;overflow-x:auto;flex-shrink:0;max-width:50%}", "#bar{display:flex;align-items:center;gap:8px;padding:8px 12px;"] {
            assert!(TEMPLATE.contains(rule), "the desktop's: {rule}");
        }
    }

    #[test]
    fn a_moved_word_is_stored_once_and_put_down_twice() {
        let board = board_data(&moving_page(), &mut glyphs(), None);
        let pieces = board["pieces"].as_array().unwrap();
        let shapes = board["shapes"].as_array().unwrap();
        assert!(shapes.len() < pieces.len(), "{} drawings for {} pieces", shapes.len(), pieces.len());
        // A drawing put down in two places, as a row is when another goes in above it.
        let mut places: HashMap<u64, Vec<(f64, f64)>> = HashMap::new();
        for p in pieces {
            places.entry(p[3].as_u64().unwrap()).or_default().push((p[4].as_f64().unwrap(), p[5].as_f64().unwrap()));
        }
        assert!(places.values().any(|at| at.iter().any(|a| at.iter().any(|b| a.1 != b.1))), "nothing moved down: {places:?}");
        // Each drawing is stored once: no two are the same.
        let mut seen = std::collections::HashSet::new();
        assert!(shapes.iter().all(|s| seen.insert(s.to_string())));
    }

    #[test]
    fn a_clip_picture_is_stored_once_for_every_card_that_shows_it() {
        let board = board_data(&page_with_clips(), &mut glyphs(), None);
        assert_eq!(board["images"].as_array().unwrap().len(), 1, "both cards cut the same part of the page");
        let cards: Vec<&Value> = board["pieces"].as_array().unwrap().iter().filter_map(|p| p.get(6)).collect();
        assert!(cards.len() >= 2, "{cards:?}");
        assert!(cards.iter().all(|c| c["i"] == 0));
        assert!(board["images"][0].as_str().unwrap().starts_with("data:image/png;base64,"));
    }

    /// The strokes a word makes with the board's pen, in board coordinates.
    fn written(glyphs: &mut Glyphs, text: &str, x: f32, y: f32, size: f32, seed: &str) -> Vec<Stroke> {
        let mut r = Rng::new(seed);
        alcyo_board::compose::handwriting(glyphs, text, x, y, size, seed)
            .iter()
            .map(|line| {
                let inked = line.inked(&mut r);
                Stroke { outline: outline(&inked, 1.0), length: inked.length, width: inked.width, centre: inked.along().to_vec() }
            })
            .collect()
    }

    /// In English always, from the letters that come with the crate; in Chinese too where its stroke data is here.
    #[test]
    fn drawings_that_differ_are_never_taken_for_one() {
        let mut glyphs = glyphs();
        differing_drawings(&mut glyphs, "Database migration", "Database migratiom");
        if hanzi_here(&mut glyphs) {
            differing_drawings(&mut glyphs, "数据库迁移", "数据库迁徙");
        }
    }

    /// `other` is `word` with one glyph changed.
    fn differing_drawings(glyphs: &mut Glyphs, word: &str, other: &str) {
        let mut shapes = Shapes::default();
        let first = written(glyphs, word, 100.0, 200.0, 28.0, "n3");
        assert!(first.len() > 4 && first.iter().any(|s| !s.outline.is_empty()), "{word} is written with ink");
        assert_ne!(written(glyphs, other, 100.0, 200.0, 28.0, "n3").len(), 0, "{other} is written with ink");
        let (word_at, _) = shapes.place(first);
        // The same word moved, by whole pixels or by a part of one, is the same drawing put somewhere else, and
        // put there it lands on this word's own ink.
        for (dx, dy) in [(0.0, 36.0), (0.0, 171.0), (-40.0, 33.0), (12.37, 0.61)] {
            let (x, y) = (100.0 + dx, 200.0 + dy);
            let (again, there) = shapes.place(written(glyphs, word, x, y, 28.0, "n3"));
            assert_eq!(again, word_at, "{word} moved by {dx}, {dy}");
            let own = written(glyphs, word, x, y, 28.0, "n3");
            for (kept, own) in shapes.kept[word_at].iter().zip(&own) {
                for (k, o) in kept.outline.iter().chain(&kept.centre).zip(own.outline.iter().chain(&own.centre)) {
                    let placed = [f64::from(k[0]) + there[0], f64::from(k[1]) + there[1]];
                    assert!((placed[0] - f64::from(o[0])).abs() <= 0.06 && (placed[1] - f64::from(o[1])).abs() <= 0.06, "moved by {dx}, {dy}: {placed:?} for {o:?}");
                }
            }
        }
        let mut differ = |name: &str, strokes: Vec<Stroke>| {
            let (i, _) = shapes.place(strokes);
            assert_ne!(i, word_at, "{word}: {name} was taken for the word");
            i
        };
        // The same seed with another glyph, at another size, or written by another pen.
        differ("another glyph", written(glyphs, other, 100.0, 200.0, 28.0, "n3"));
        differ("another size", written(glyphs, word, 100.0, 200.0, 30.0, "n3"));
        let mut wider = written(glyphs, word, 100.0, 200.0, 28.0, "n3");
        for s in &mut wider {
            s.width *= 1.2;
        }
        differ("a wider pen", wider);
        // Wrapped: the same strokes, the last characters taken down to the next row.
        let mut wrapped = written(glyphs, word, 100.0, 200.0, 28.0, "n3");
        let half = wrapped.len() / 2;
        for s in &mut wrapped[half..] {
            for p in s.outline.iter_mut().chain(s.centre.iter_mut()) {
                *p = [p[0] - 70.0, p[1] + 36.0];
            }
        }
        differ("wrapped", wrapped);
        // A single point a third of a pixel off is a different drawing too.
        let mut nudged = written(glyphs, word, 100.0, 200.0, 28.0, "n3");
        let last = nudged.len() - 1;
        let middle = nudged[last].outline.len() / 2;
        nudged[last].outline[middle][0] += 0.3;
        differ("a nudged point", nudged);
        // And each different drawing is kept once.
        let kept = shapes.kept.len();
        shapes.place(written(glyphs, other, 300.0, 20.0, 28.0, "n3"));
        assert_eq!(shapes.kept.len(), kept);
    }

    /// White paper and black ink in the replay page: white paper, and the board's strokes in true black, where in
    /// colour they are the marker's soft black on the usual paper.
    #[test]
    fn the_replay_is_white_paper_and_true_black_when_chosen() {
        let p = page(&["T 「Plan」", "L 「Plan」 「why now」"]);
        let mut g = glyphs();
        let colour = replay_page(&doc("t", "a"), &[p.clone_page()], &mut g, None);
        assert!(colour.contains("--paper:#fbfbf9") && colour.contains("\"#1e1e1e\"") && !colour.contains("\"#000000\""));
        g.set_writing(alcyo_board::glyphs::Writing { mono: true, ..alcyo_board::glyphs::Writing::default() });
        let mono = replay_page(&doc("t", "a"), &[p], &mut g, None);
        assert!(mono.contains("--paper:#ffffff") && mono.contains("\"#000000\"") && !mono.contains("\"#1e1e1e\""));
        assert!(mono.contains("\"paper\":\"#ffffff\""), "and live viewers are told");
    }

    #[test]
    fn a_meeting_with_no_record_still_shows_its_board() {
        let mut g = Graph::default();
        g.apply(&parse_ops("T 「甲」"));
        let html = replay_page(&doc("t", "x"), &[Page { graph: g, memory: Value::Null, steps: vec![], image: None, sources: Default::default() }], &mut glyphs(), None);
        let frames = embedded(&html)["boards"][0]["frames"].as_array().unwrap().clone();
        assert_eq!(frames.len(), 1);
        assert!(!frames[0]["p"].as_array().unwrap().is_empty());
    }

    #[test]
    fn meeting_text_cannot_escape_the_page() {
        let hostile = "</script><script>alert(1)</script>\u{2028}<!-- __DATA__ __TITLE__";
        let html = replay_page(&doc("</title><img src=x>", hostile), &[page(&["T 「甲」"])], &mut glyphs(), None);
        assert!(html.contains("<title>&lt;/title&gt;&lt;img src=x&gt; · 回放</title>"));
        assert_eq!(html.matches("</script>").count(), 2, "only the page's own scripts close");
        assert!(!html.contains('\u{2028}'));
        let data = embedded(&html);
        assert_eq!(data["lines"][0]["t"], hostile);
        assert_eq!(data["title"], "</title><img src=x>");
    }

    #[test]
    fn a_title_that_looks_like_a_marker_is_only_a_title() {
        let title = "__DATA__ __LICENSES__ __PAPER__";
        let html = replay_page(&doc(title, "x"), &[page(&["T 「甲」"])], &mut glyphs(), None);
        assert!(html.contains(&format!("<title>{title} · 回放</title>")));
        assert_eq!(embedded(&html)["title"], title);
        assert!(html.contains("KanjiVG"));
    }

    #[test]
    fn nothing_is_fetched_and_the_notices_stay_in_their_comment() {
        let html = replay_page(&doc("t", "x"), &[page(&["T 「甲」"])], &mut glyphs(), None);
        assert!(html.contains("default-src 'none'"));
        assert!(html.contains("KanjiVG"));
        let start = html.find("<!--").unwrap();
        let end = start + html[start..].find("-->").unwrap();
        assert!(html[end..].contains("<style>"), "the comment ends before the page goes on");
        assert!(!html.contains("__LICENSES__") && !html.contains("__PAPER__") && !html.contains("__LANG__"));
    }
}
