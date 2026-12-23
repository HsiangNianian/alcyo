//! The live board in the opening: a six-sentence meeting whose board writes itself in stroke order, with its
//! transcript beside it, looping while it is on screen. It plays on the app's iPad screen and, on a wide page,
//! on its desktop screen too: every board, transcript and clock the page marks shows the same moment. The same player draws the small "circle, then say
//! it" figure once when it comes into view. The letters are the app's own Excalifont centerlines (pen.rs), and
//! its hanzi. The Chinese home page asks for its own meeting with `data-script="zh"`: a lesson-planning
//! discussion, said and drawn in Chinese.

use crate::pen::text_strokes;
use crate::sketch::{arrow_head, box_side, box_sides, length, loop_round, smooth, wobbly, Pt, Rand};
use crate::util::{frozen, observer, q, qa, reduced, set_style, set_text, svg_el};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::Element;

#[derive(Clone, Copy)]
enum Ink {
    Black,
    Red,
    Blue,
}

#[derive(Clone, Copy)]
enum Mark {
    /// Text at its baseline, centred on x when `mid`.
    Text { x: f64, y: f64, size: f64, mid: bool, s: &'static str },
    Line { x1: f64, y1: f64, x2: f64, y2: f64 },
    Rect { x: f64, y: f64, w: f64, h: f64 },
    Arrow { x1: f64, y1: f64, x2: f64, y2: f64 },
    Ellipse { cx: f64, cy: f64, rx: f64, ry: f64 },
}

struct At {
    t: f64,
    ink: Ink,
    width: Option<f64>,
    mark: Mark,
}

const fn at(t: f64, ink: Ink, mark: Mark) -> At {
    At { t, ink, width: None, mark }
}

use Ink::*;
use Mark::*;

struct Said {
    t: f64,
    d: f64,
    who: usize,
    s: &'static str,
}

/// One meeting the live board plays: what is said, by whom, and what the board draws.
struct Script {
    lines: &'static [Said],
    marks: &'static [At],
    /// Each speaker's initial, for the avatar, and name, as the app's transcript shows them.
    who: [(&'static str, &'static str); 3],
    listening: &'static str,
    circle: &'static [At],
}

const EN: Script = Script { lines: &LINES, marks: &MEETING, who: [("A", "Ana"), ("B", "Ben"), ("L", "Lin")], listening: "Listening…", circle: &CIRCLE };
const ZH: Script = Script { lines: &LINES_ZH, marks: &MEETING_ZH, who: [("王", "王梅"), ("孙", "孙磊"), ("陈", "陈静")], listening: "正在收音…", circle: &CIRCLE_ZH };

/// The meeting a page asks for on its element: `data-script="zh"` for Chinese, else English.
fn script_of(el: &Element) -> &'static Script {
    if el.get_attribute("data-script").as_deref() == Some("zh") {
        &ZH
    } else {
        &EN
    }
}

const LENGTH: f64 = 36.0;

const LINES: [Said; 6] = [
    Said { t: 0.4, d: 2.2, who: 0, s: "Okay, let’s plan the launch." },
    Said { t: 4.6, d: 2.4, who: 1, s: "Beta goes out on November 20." },
    Said { t: 8.6, d: 3.6, who: 1, s: "Two weeks of feedback, then we launch on December 12." },
    Said { t: 15.6, d: 2.4, who: 0, s: "Lin, can you take the pricing page?" },
    Said { t: 19.6, d: 3.0, who: 2, s: "Sure. And someone has to fix the export bug." },
    Said { t: 24.2, d: 3.0, who: 0, s: "Circle the launch. That date is the one that matters." },
];

const MEETING: [At; 19] = [
    at(2.8, Black, Text { x: 64.0, y: 78.0, size: 46.0, mid: false, s: "Launch plan" }),
    At { t: 4.3, ink: Red, width: Some(3.2), mark: Line { x1: 58.0, y1: 94.0, x2: 312.0, y2: 96.0 } },
    at(7.2, Black, Rect { x: 56.0, y: 140.0, w: 176.0, h: 104.0 }),
    at(7.9, Black, Text { x: 144.0, y: 190.0, size: 32.0, mid: true, s: "Beta" }),
    at(8.5, Blue, Text { x: 144.0, y: 226.0, size: 20.0, mid: true, s: "Nov 20" }),
    at(12.2, Black, Arrow { x1: 240.0, y1: 192.0, x2: 302.0, y2: 192.0 }),
    at(12.6, Black, Rect { x: 312.0, y: 140.0, w: 190.0, h: 104.0 }),
    at(13.3, Black, Text { x: 407.0, y: 190.0, size: 32.0, mid: true, s: "Feedback" }),
    at(13.9, Blue, Text { x: 407.0, y: 226.0, size: 20.0, mid: true, s: "2 weeks" }),
    at(14.3, Black, Arrow { x1: 510.0, y1: 192.0, x2: 572.0, y2: 192.0 }),
    at(14.7, Black, Rect { x: 582.0, y: 140.0, w: 170.0, h: 104.0 }),
    at(15.3, Black, Text { x: 667.0, y: 190.0, size: 32.0, mid: true, s: "Launch" }),
    at(15.8, Blue, Text { x: 667.0, y: 226.0, size: 20.0, mid: true, s: "Dec 12" }),
    at(18.4, Black, Rect { x: 64.0, y: 312.0, w: 24.0, h: 24.0 }),
    at(18.8, Black, Text { x: 104.0, y: 334.0, size: 28.0, mid: false, s: "Pricing page - Lin" }),
    at(22.8, Black, Rect { x: 64.0, y: 368.0, w: 24.0, h: 24.0 }),
    at(23.2, Black, Text { x: 104.0, y: 390.0, size: 28.0, mid: false, s: "Fix the export bug" }),
    At { t: 27.4, ink: Red, width: Some(3.2), mark: Ellipse { cx: 667.0, cy: 192.0, rx: 112.0, ry: 76.0 } },
    at(28.4, Red, Text { x: 600.0, y: 316.0, size: 26.0, mid: false, s: "matters most!" }),
];

const LINES_ZH: [Said; 6] = [
    Said { t: 0.4, d: 2.2, who: 0, s: "我们来排一下分数这个单元。" },
    Said { t: 4.6, d: 3.0, who: 1, s: "先热身五分钟，然后切披萨讲十五分钟。" },
    Said { t: 9.4, d: 2.4, who: 2, s: "最后留二十分钟做练习吧。" },
    Said { t: 14.6, d: 3.2, who: 1, s: "每年都有学生把二分之一加三分之一算成五分之二。" },
    Said { t: 19.6, d: 2.6, who: 0, s: "这个圈出来，是最常见的错误。" },
    Said { t: 24.2, d: 2.4, who: 0, s: "练习单我周四之前写好。" },
];

const MEETING_ZH: [At; 19] = [
    at(2.8, Black, Text { x: 64.0, y: 80.0, size: 42.0, mid: false, s: "分数 第三周" }),
    At { t: 4.3, ink: Red, width: Some(3.2), mark: Line { x1: 58.0, y1: 96.0, x2: 290.0, y2: 98.0 } },
    at(6.4, Black, Rect { x: 56.0, y: 132.0, w: 176.0, h: 100.0 }),
    at(7.0, Black, Text { x: 144.0, y: 182.0, size: 34.0, mid: true, s: "热身" }),
    at(7.6, Blue, Text { x: 144.0, y: 216.0, size: 26.0, mid: true, s: "5 分钟" }),
    at(8.2, Black, Arrow { x1: 240.0, y1: 182.0, x2: 302.0, y2: 182.0 }),
    at(8.6, Black, Rect { x: 312.0, y: 132.0, w: 190.0, h: 100.0 }),
    at(9.2, Black, Text { x: 407.0, y: 182.0, size: 34.0, mid: true, s: "切披萨" }),
    at(10.0, Blue, Text { x: 407.0, y: 216.0, size: 26.0, mid: true, s: "15 分钟" }),
    at(11.4, Black, Arrow { x1: 510.0, y1: 182.0, x2: 572.0, y2: 182.0 }),
    at(11.8, Black, Rect { x: 582.0, y: 132.0, w: 170.0, h: 100.0 }),
    at(12.4, Black, Text { x: 667.0, y: 182.0, size: 34.0, mid: true, s: "练习" }),
    at(13.0, Blue, Text { x: 667.0, y: 216.0, size: 26.0, mid: true, s: "20 分钟" }),
    at(17.6, Black, Text { x: 82.0, y: 306.0, size: 34.0, mid: false, s: "1/2 + 1/3 = 2/5" }),
    At { t: 22.0, ink: Red, width: Some(3.2), mark: Ellipse { cx: 210.0, cy: 294.0, rx: 168.0, ry: 40.0 } },
    at(22.8, Red, Text { x: 410.0, y: 306.0, size: 28.0, mid: false, s: "常见错误!" }),
    at(26.4, Black, Rect { x: 64.0, y: 358.0, w: 24.0, h: 24.0 }),
    at(26.8, Black, Text { x: 104.0, y: 381.0, size: 28.0, mid: false, s: "练习单 - 王梅" }),
    at(28.0, Blue, Text { x: 316.0, y: 381.0, size: 26.0, mid: false, s: "周四" }),
];

const CIRCLE_ZH: [At; 7] = [
    at(0.0, Black, Rect { x: 30.0, y: 70.0, w: 130.0, h: 86.0 }),
    at(0.5, Black, Text { x: 95.0, y: 124.0, size: 30.0, mid: true, s: "内测" }),
    at(1.0, Black, Arrow { x1: 170.0, y1: 113.0, x2: 226.0, y2: 113.0 }),
    at(1.3, Black, Rect { x: 236.0, y: 70.0, w: 134.0, h: 86.0 }),
    at(1.8, Black, Text { x: 303.0, y: 124.0, size: 30.0, mid: true, s: "发布" }),
    At { t: 2.5, ink: Red, width: Some(2.8), mark: Ellipse { cx: 303.0, cy: 113.0, rx: 84.0, ry: 58.0 } },
    at(3.3, Red, Text { x: 303.0, y: 218.0, size: 20.0, mid: true, s: "圈起来, 再说" }),
];

const CIRCLE: [At; 7] = [
    at(0.0, Black, Rect { x: 30.0, y: 70.0, w: 130.0, h: 86.0 }),
    at(0.5, Black, Text { x: 95.0, y: 122.0, size: 30.0, mid: true, s: "Beta" }),
    at(1.0, Black, Arrow { x1: 170.0, y1: 113.0, x2: 226.0, y2: 113.0 }),
    at(1.3, Black, Rect { x: 236.0, y: 70.0, w: 134.0, h: 86.0 }),
    at(1.8, Black, Text { x: 303.0, y: 122.0, size: 30.0, mid: true, s: "Launch" }),
    At { t: 2.5, ink: Red, width: Some(2.8), mark: Ellipse { cx: 303.0, cy: 113.0, rx: 84.0, ry: 58.0 } },
    at(3.3, Red, Text { x: 288.0, y: 218.0, size: 19.0, mid: true, s: "circle, then say it" }),
];

struct Stroke {
    el: Element,
    start: f64,
    dur: f64,
    shown: Cell<f64>,
}

/// One mark as timed strokes: points, how long the pen takes, and its width.
fn strokes_of(m: &At, seed: u32) -> Vec<(Vec<Pt>, f64, f64)> {
    let mut r = Rand::new(seed);
    let w = m.width.unwrap_or(2.4);
    match m.mark {
        Text { x, y, size, mid, s } => {
            let x0 = if mid { x - text_strokes(s, 0.0, 0.0, size).width / 2.0 } else { x };
            text_strokes(s, x0, y, size)
                .strokes
                .into_iter()
                .map(|p| {
                    let dur = 0.035 + length(&p) / (size * 11.0);
                    (p, dur, (size * 0.075).max(1.6))
                })
                .collect()
        }
        Line { x1, y1, x2, y2 } => {
            let p = wobbly((x1, y1), (x2, y2), &mut r, 0.012);
            let dur = 0.12 + length(&p) / 900.0;
            vec![(p, dur, w)]
        }
        Rect { x, y, w: bw, h } => {
            let small = bw < 40.0;
            box_sides(x, y, bw, h, &mut r)
                .into_iter()
                .map(|side| {
                    let p = box_side(side, seed);
                    let dur = 0.06 + length(&p) / 1300.0;
                    (p, dur, if small { 2.0 } else { 2.4 })
                })
                .collect()
        }
        Arrow { x1, y1, x2, y2 } => {
            let p = wobbly((x1, y1), (x2, y2), &mut r, 0.03);
            let dur = 0.1 + length(&p) / 900.0;
            let mut out = vec![(p, dur, w)];
            out.extend(arrow_head(x1, y1, x2, y2, 14.0).into_iter().map(|head| (head, 0.08, w)));
            out
        }
        Ellipse { cx, cy, rx, ry } => {
            let p = loop_round(cx, cy, rx, ry, &mut r);
            let dur = 0.55 + length(&p) / 2600.0;
            vec![(p, dur, w)]
        }
    }
}

fn build(svg: &Element, marks: &[At]) -> Vec<Stroke> {
    svg.set_inner_html("");
    let g = svg_el("g", &[], Some(svg));
    let mut out = vec![];
    for (i, m) in marks.iter().enumerate() {
        let mut t = m.t;
        let class = match m.ink {
            Black => "stroke c-ink",
            Red => "stroke c-red",
            Blue => "stroke c-blue",
        };
        for (pts, dur, width) in strokes_of(m, i as u32 * 7919 + 13) {
            let el = svg_el("path", &[("d", smooth(&pts)), ("pathLength", "1".into()), ("class", class.into())], Some(&g));
            set_style(&el, "stroke-width", &width.to_string());
            out.push(Stroke { el, start: t, dur, shown: Cell::new(-1.0) });
            t += dur + if matches!(m.mark, Text { .. }) { 0.025 } else { 0.02 };
        }
    }
    out
}

fn render(strokes: &[Stroke], t: f64) {
    for s in strokes {
        let p = ((t - s.start) / s.dur).clamp(0.0, 1.0);
        if (p - s.shown.get()).abs() > 1e-4 {
            s.shown.set(p);
            set_style(&s.el, "visibility", if p > 0.0 { "visible" } else { "hidden" });
            set_style(&s.el, "stroke-dashoffset", &(1.0 - p).to_string());
        }
    }
}

/// A line in the pieces it is said in: words, or characters where it is written without spaces.
fn pieces(s: &str) -> Vec<&str> {
    if s.contains(' ') {
        s.split_inclusive(' ').collect()
    } else {
        s.char_indices().map(|(i, c)| &s[i..i + c.len_utf8()]).collect()
    }
}

/// The transcript as the app shows it, with the words said so far of the line being said.
fn transcript(script: &Script, t: f64) -> String {
    let mut out = String::new();
    let said: Vec<&Said> = script.lines.iter().filter(|l| t >= l.t).collect();
    for (i, l) in said.iter().enumerate() {
        let words = pieces(l.s);
        let p = ((t - l.t) / l.d).min(1.0);
        let n = (words.len() as f64 * p).ceil() as usize;
        let live = i + 1 == said.len() && p < 1.0;
        out += &format!(
            r#"<div class="tl{}"><div class="tl-h"><span class="who p{}">{}</span><b>{}</b><span class="tl-t">0:{:02}</span></div><p>{}{}</p></div>"#,
            if live { " live" } else { "" },
            l.who,
            script.who[l.who].0,
            script.who[l.who].1,
            l.t as u32,
            words[..n].concat(),
            if live { r#"<i class="caret"></i>"# } else { "" }
        );
    }
    out
}

fn live_caption(script: &Script, t: f64) -> String {
    if t >= LENGTH - 1.5 {
        return script.listening.into();
    }
    script
        .lines
        .iter()
        .rev()
        .find(|l| t >= l.t)
        .map_or_else(|| script.listening.into(), |l| {
            if t < l.t + l.d {
                let words = pieces(l.s);
                let n = (words.len() as f64 * ((t - l.t) / l.d)).ceil() as usize;
                words[..n.min(words.len())].concat()
            } else {
                l.s.into()
            }
        })
}

/// The meeting on the app's screens, looping while it shows: `#board` and every `svg[data-board-copy]` (the
/// desktop's board, the iPad's map) draw it, every `[data-tx]` lists what is said and every `[data-clock]`
/// counts, so the two devices keep the same moment.
pub fn live() {
    let first = q("#board");
    let script = script_of(&first);
    let boards: Vec<Element> = std::iter::once(first).chain(qa("svg[data-board-copy]")).collect();
    let strokes = Rc::new(boards.iter().map(|svg| build(svg, script.marks)).collect::<Vec<_>>());
    let (txs, clocks, cap) = (qa("[data-tx]"), qa("[data-clock]"), q("#live-cap"));
    let last_text = RefCell::new(String::new());
    let show = move |t: f64| {
        let fade = ((LENGTH - t) / 1.2).clamp(0.0, 1.0).to_string();
        for (svg, strokes) in boards.iter().zip(strokes.iter()) {
            render(strokes, t);
            set_style(svg, "opacity", &fade);
        }
        let text = transcript(script, t);
        if *last_text.borrow() != text {
            txs.iter().for_each(|tx| tx.set_inner_html(&text));
            *last_text.borrow_mut() = text;
        }
        for tx in &txs {
            set_style(tx, "opacity", &fade);
        }
        clocks.iter().for_each(|c| set_text(c, &format!("0:{:02}", t as u32)));
        set_text(&cap, &live_caption(script, t));
    };
    if let Some(t) = frozen() {
        show(t.min(LENGTH - 2.2));
        return;
    }
    if reduced() {
        show(LENGTH - 2.0);
        return;
    }
    const START_OFFSET: f64 = 8.2;
    run_while_visible(q("#live"), move |elapsed| show((elapsed + START_OFFSET) % LENGTH));
}

/// The small figure in the features: drawn once, the first time it comes into view.
pub fn once(svg: Element) {
    let strokes = Rc::new(build(&svg, script_of(&svg).circle));
    let end = strokes.iter().map(|s| s.start + s.dur).fold(0.0, f64::max) + 0.05;
    if frozen().is_some() || reduced() {
        render(&strokes, end);
        return;
    }
    render(&strokes, 0.0);
    let started = Rc::new(Cell::new(false));
    let io = observer(None, Some(0.4), move |entry, io| {
        if !entry.is_intersecting() || started.get() {
            return;
        }
        started.set(true);
        io.disconnect();
        let strokes = strokes.clone();
        let t0 = crate::util::now();
        crate::util::every_frame(move |now| {
            let t = (now - t0) / 1000.0;
            render(&strokes, t.min(end));
            t < end
        });
    });
    io.observe(&svg);
}

/// Call `f` with the seconds it has been running, every frame while `el` is on screen; it picks up from
/// where it stopped when it comes back.
fn run_while_visible(el: Element, f: impl Fn(f64) + 'static) {
    let visible = Rc::new(Cell::new(false));
    let running = Rc::new(Cell::new(false));
    let clock = Rc::new(Cell::new(0.0));
    let tick: Rc<RefCell<Option<Closure<dyn FnMut(f64)>>>> = Rc::new(RefCell::new(None));
    let prev = Rc::new(Cell::new(f64::NAN));
    {
        let (tick2, visible, running, prev, clock) = (tick.clone(), visible.clone(), running.clone(), prev.clone(), clock.clone());
        *tick.borrow_mut() = Some(Closure::new(move |now: f64| {
            if !prev.get().is_nan() {
                clock.set(clock.get() + ((now - prev.get()) / 1000.0).min(0.1));
            }
            prev.set(now);
            f(clock.get());
            if visible.get() {
                let _ = crate::util::win().request_animation_frame(tick2.borrow().as_ref().unwrap().as_ref().unchecked_ref());
            } else {
                running.set(false);
                prev.set(f64::NAN);
            }
        }));
    }
    let io = observer(Some("100px"), None, move |entry, _| {
        visible.set(entry.is_intersecting());
        if entry.is_intersecting() && !running.get() {
            running.set(true);
            let _ = crate::util::win().request_animation_frame(tick.borrow().as_ref().unwrap().as_ref().unchecked_ref());
        }
    });
    io.observe(&el);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_transcript_grows_word_by_word() {
        assert_eq!(transcript(&EN, 0.0), "");
        assert!(transcript(&EN, 1.5).contains("Okay, let’s") && transcript(&EN, 1.5).contains("caret"));
        assert!(!transcript(&EN, 30.0).contains("caret"));
        assert_eq!(transcript(&EN, 30.0).matches("class=\"who").count(), 6);
        assert_eq!(live_caption(&EN, 0.0), "Listening…");
        assert_eq!(live_caption(&EN, 3.0), "Okay, let’s plan the launch.");
        assert_eq!(live_caption(&EN, 35.0), "Listening…");
        // Chinese is said character by character.
        assert!(transcript(&ZH, 1.0).contains("<p>我们来") && transcript(&ZH, 30.0).matches("class=\"who").count() == 6);
        assert_eq!(live_caption(&ZH, 0.0), "正在收音…");
        assert_eq!(live_caption(&ZH, 3.0), "我们来排一下分数这个单元。");
        // Each line says who, by initial and by name, as the app's transcript does.
        assert!(transcript(&EN, 30.0).contains(r#"<span class="who p2">L</span><b>Lin</b>"#));
        assert!(transcript(&ZH, 30.0).contains(r#"<span class="who p0">王</span><b>王梅</b>"#));
    }

    #[test]
    fn every_mark_has_strokes() {
        for (i, m) in MEETING.iter().chain(&CIRCLE).chain(&MEETING_ZH).chain(&CIRCLE_ZH).enumerate() {
            let s = strokes_of(m, i as u32);
            assert!(!s.is_empty() && s.iter().all(|(p, d, w)| p.len() >= 2 && *d > 0.0 && *w > 0.0));
            // Every hanzi a mark writes has its strokes (scripts/site-hanzi.py), rather than the pen's blank.
            if let Text { s, .. } = m.mark {
                assert!(s.chars().all(|c| c.is_ascii() || crate::pen::hanzi().contains_key(&c)), "no strokes for a letter of {s}");
            }
        }
    }
}
