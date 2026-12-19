//! A one-off check on the iOS simulator only, never in an app anyone installs (qa/ipad-paper-rc2, never merged): with
//! `ALCYO_QA_PAPER` set (the ipados-oldest workflow's paper run), white paper and black ink as the iPad shows it.
//!
//! `ALCYO_QA_PAPER=old`: the app started on a settings file from before the choice (no `boardLook`), as the
//! workflow writes it: it says what it loaded and that the board stays in colour; nothing else is done.
//!
//! `ALCYO_QA_PAPER=1`: the app started with no settings file at all, as a new install: the board must be white paper.
//! A made-up meeting is made as New meeting makes one (a title, a few items, an edge, a question, a highlight and an
//! underline as the model writes them, and a red pen, a blue pen and a yellow highlighter as a hand draws them),
//! then Settings › General is opened and the choices made as their rows make them (`choose_shouji`, `choose_mono`,
//! `choose_appearance`): Shouji, the dark theme with the board still white, colours and the standard hand, then
//! back again. After each, what is saved in the settings file is read back, the board as composed is checked (the
//! board's own ink true black on white paper, the hand's colours as drawn), and a screenshot named; the next step
//! waits for the workflow to have saved it (`shot-<name>` in the data folder), as the WAV check does. Last, the board
//! is written as SVG and PNG by the export's own functions, into the data folder, and read back. No model is turned
//! on, nothing is downloaded, no permission is asked for and no real meeting is read.

use super::*;
use std::sync::Mutex;

struct Check {
    started: Instant,
    step: u8,
    last: Instant,
    shot: Option<&'static str>,
    /// The hand's strokes as made, to compare after every switch.
    hand: String,
    results: Vec<(String, bool)>,
}

const SETTLE: Duration = Duration::from_secs(3);
const SHOT_WAIT: Duration = Duration::from_secs(210);
const SHOTS: usize = 8;
const CHECKS: usize = 20;
const DONE_STEP: u8 = 18;
const TITLE: &str = "白纸黑字验收 · 合成会议";
const OPS: &str = "T 「周末读书会」\nL 「周末读书会」 「选书：三本候选」\nL 「周末读书会」 「场地：社区图书馆」\nL n2 「投票截止周五」\nE n2 -> n3 : 「然后」\nM n2 高亮\nM n3 下划线\nQ n1 「是否收报名费？」";
const RED: u32 = 0xe0_31_31;
const BLUE: u32 = 0x19_71_c2;
const YELLOW: u32 = 0xff_e0_66;

static CHECK: Mutex<Option<Check>> = Mutex::new(None);

fn mode() -> Option<String> {
    std::env::var("ALCYO_QA_PAPER").ok().filter(|v| v == "1" || v == "old")
}

fn data_dir() -> Option<PathBuf> {
    std::env::var_os("ALCYO_DATA").map(PathBuf::from)
}

fn shot_taken(shot: &str) -> Option<bool> {
    Some(data_dir()?.join(format!("shot-{shot}")).exists())
}

/// The settings file as saved now, or Null when there is none.
fn saved_file() -> serde_json::Value {
    alcyo_agent::settings::config_dir()
        .ok()
        .and_then(|dir| std::fs::read_to_string(dir.join("remote.json")).ok())
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or(serde_json::Value::Null)
}

fn hex(rgb: u32) -> String {
    format!("#{rgb:06x}")
}

impl Workbench {
    /// The made-up meeting, made as New meeting makes one, with the hand's three strokes; saved.
    fn qa_paper_meeting(&mut self, cx: &mut Context<Self>) -> Result<(), String> {
        let mut live = Live::new();
        let mut graph = Graph::default();
        graph.apply(&parse_ops(OPS));
        let stroke = |tool: &str, color: Option<u32>, points: Vec<[f64; 2]>| alcyo_board::graph::Annotation { tool: tool.into(), color, points, ..Default::default() };
        graph.annotate(stroke("pen", Some(RED), vec![[40.0, 30.0], [160.0, 60.0], [260.0, 40.0]]));
        graph.annotate(stroke("pen-blue", Some(BLUE), vec![[40.0, 140.0], [120.0, 180.0], [220.0, 150.0]]));
        graph.annotate(stroke("yellow", None, vec![[60.0, 100.0], [300.0, 100.0]]));
        live.change_board(graph, serde_json::Value::Null);
        self.show(live);
        self.live.set_title(TITLE);
        for (i, text) in ["这是一条虚构的示例发言。", "读书会定在周末，投票截止周五。"].iter().enumerate() {
            self.live.add_line(Some(["示例发言人甲", "示例发言人乙"][i % 2]), text, None);
        }
        self.panel = Panel::Transcript;
        cx.notify();
        self.flush()
    }

    /// The board as composed now: its paper, the colours of its strokes, and whether they are white paper's (the
    /// board's own ink only true black, the hand's three colours there as drawn) or a board in colour's (its
    /// own ink the marker's soft black, the hand's colours as drawn).
    fn qa_paper_board(&mut self) -> (alcyo_export::ink::Drawn, serde_json::Value, bool, bool) {
        let drawn = alcyo_export::ink::compose_board(&self.live.graph, &self.live.memory, None, &Default::default(), &mut self.ink.borrow_mut().glyphs).draw();
        let colours: std::collections::BTreeSet<u32> = drawn.strokes.iter().map(|s| s.style.rgb).collect();
        let hand = [RED, BLUE, YELLOW].iter().all(|c| colours.contains(c));
        let white = drawn.paper == 0xff_ff_ff && hand && colours.iter().all(|c| [0x00_00_00, RED, BLUE, YELLOW].contains(c)) && colours.contains(&0x00_00_00);
        let colour = drawn.paper != 0xff_ff_ff && hand && colours.contains(&0x1e_1e_1e) && !colours.contains(&0x00_00_00);
        let found = serde_json::json!({ "paper": hex(drawn.paper), "colours": colours.iter().map(|c| hex(*c)).collect::<Vec<_>>(), "screen_board_paper": hex(theme::board().paper), "screen_chrome_paper": hex(pal().paper) });
        (drawn, found, white, colour)
    }

    /// What the rows have chosen now, as the window holds it.
    fn qa_paper_chosen(&self) -> serde_json::Value {
        serde_json::json!({ "board_mono": self.form.saved.board_mono, "shouji": self.form.saved.shouji, "appearance": self.form.saved.appearance })
    }

    pub(super) fn qa_paper(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(run) = mode() else { return };
        let mut check = CHECK.lock().expect("qa lock");
        let now = Instant::now();
        let check = check.get_or_insert_with(|| Check { started: now, step: 0, last: now, shot: None, hand: String::new(), results: vec![] });
        if check.step > DONE_STEP {
            return;
        }
        window.request_animation_frame();
        if now < check.last + SETTLE || (check.step == 0 && now < check.started + Duration::from_secs(4)) {
            return;
        }
        if let Some(shot) = check.shot {
            match shot_taken(shot) {
                Some(false) if now < check.last + SHOT_WAIT => return,
                Some(taken) => {
                    println!("{}", serde_json::json!({ "qa_paper": "shot ack", "shot": shot, "ack": taken }));
                    check.results.push((format!("screenshot {shot} taken"), taken));
                }
                None => {}
            }
            check.shot = None;
        }
        let size = window.viewport_size();
        let (w, h) = (f32::from(size.width), f32::from(size.height));
        let ok = |check: &mut Check, what: &str, passed: bool| check.results.push((what.to_string(), passed));
        // What is chosen is given by the caller (`self.qa_paper_chosen()`), so this holds no borrow of `self`.
        let look = |check: &mut Check, what: &str, shot: &'static str, chosen: serde_json::Value, found: serde_json::Value| {
            let file = saved_file();
            println!("{}", serde_json::json!({ "qa_paper": what, "shot": shot, "window_w": w, "window_h": h, "language": crate::i18n::code(), "dark": theme::is_dark(), "saved": { "boardLook": file["boardLook"], "chineseHand": file["chineseHand"], "appearance": file["appearance"] }, "chosen": chosen, "found": found }));
            check.shot = Some(shot);
        };
        // Settings as the file holds them: what the rows saved, not only what the window shows.
        let saved = |look: &str, hand: &str, appearance: &str| {
            let file = saved_file();
            file["boardLook"] == look && file["chineseHand"] == hand && (appearance.is_empty() || file["appearance"] == appearance)
        };
        if run == "old" {
            let file = saved_file();
            let had = file.get("boardLook").is_some();
            println!("{}", serde_json::json!({ "qa_paper": "old settings", "file_keys": file.as_object().map(|o| o.keys().cloned().collect::<Vec<_>>()), "has_boardLook": had, "board_mono": self.form.saved.board_mono, "screen_board_paper": hex(theme::board().paper) }));
            let all = !had && file.is_object() && !self.form.saved.board_mono && !theme::mono();
            println!("{}", serde_json::json!({ "qa_paper": "done", "mode": "old", "all": if all { "verified" } else { "NOT VERIFIED" } }));
            check.step = DONE_STEP + 1;
            return;
        }
        match check.step {
            0 => {
                // Before anything is saved: no settings file, and white paper chosen as a new install has it.
                let file = saved_file();
                println!("{}", serde_json::json!({ "qa_paper": "new install", "settings_file": file, "board_mono": self.form.saved.board_mono, "screen_board_paper": hex(theme::board().paper), "remote_model_on": self.form.saved.enabled }));
                ok(check, "no settings file at launch", file.is_null());
                ok(check, "a new install starts on white paper", self.form.saved.board_mono && theme::mono() && theme::board().paper == 0xff_ff_ff);
                ok(check, "no remote model on", !self.form.saved.enabled);
                if self.packs.asking {
                    self.packs.asking = false;
                    println!("{{\"qa_paper\":\"voice packs question put aside (sandbox)\"}}");
                }
                let made = self.qa_paper_meeting(cx);
                check.hand = serde_json::to_string(&self.live.graph.annotations()).unwrap_or_default();
                ok(check, "the made-up meeting is made and saved", made.is_ok() && self.live.title() == TITLE);
            }
            1 => {
                let (_, found, white, _) = self.qa_paper_board();
                look(check, "board, new install", "01-board-white", self.qa_paper_chosen(), found);
                ok(check, "white paper, the board's ink true black, the hand's red, blue and yellow as drawn", white);
            }
            2 => {
                self.settings_tab = SettingsTab::General;
                self.panel = Panel::Settings;
                cx.notify();
            }
            3 => {
                look(check, "Settings › General", "02-settings-general", self.qa_paper_chosen(), serde_json::json!({ "sheet_open": self.panel == Panel::Settings, "sample": self.hand_sample.is_some() }));
                ok(check, "Settings › General shows the choices and the sample", self.panel == Panel::Settings && self.settings_tab == SettingsTab::General && self.hand_sample.is_some());
            }
            4 => self.choose_shouji(true, cx),
            5 => {
                let writing = self.ink.borrow().glyphs.writing();
                look(check, "Shouji chosen", "03-shouji", self.qa_paper_chosen(), serde_json::json!({ "writing": format!("{writing:?}") }));
                ok(check, "Shouji and white paper saved and in use", saved("mono", "shouji", "") && writing.shouji && writing.mono);
            }
            6 => self.choose_appearance("dark", cx),
            7 => {
                let (_, found, white, _) = self.qa_paper_board();
                look(check, "dark theme, white paper", "04-dark-settings", self.qa_paper_chosen(), found);
                ok(check, "dark saved, the theme dark and the board still white paper", saved("mono", "shouji", "dark") && theme::is_dark() && theme::board().paper == 0xff_ff_ff && pal().paper != 0xff_ff_ff);
                ok(check, "the board composed in the dark theme is white paper and black ink, the hand as drawn", white);
            }
            8 => self.close_sheet(window, cx),
            9 => {
                let (_, found, white, _) = self.qa_paper_board();
                look(check, "dark theme, the board", "05-dark-board-white", self.qa_paper_chosen(), found);
                ok(check, "the board is white in the dark theme, the hand's colours as drawn", white && self.panel != Panel::Settings);
            }
            10 => {
                self.settings_tab = SettingsTab::General;
                self.panel = Panel::Settings;
                self.choose_mono(false, cx);
                self.choose_shouji(false, cx);
            }
            11 => {
                let (_, found, _, colour) = self.qa_paper_board();
                look(check, "colours and the standard hand, dark", "06-colour-standard", self.qa_paper_chosen(), found);
                ok(check, "colours and the standard hand saved", saved("colour", "standard", "dark") && !theme::mono());
                ok(check, "the board in colour, the dark sheet, the hand as drawn", colour && theme::board().paper == pal().paper);
            }
            12 => self.close_sheet(window, cx),
            13 => {
                let (_, found, _, colour) = self.qa_paper_board();
                look(check, "dark theme, the board in colour", "07-dark-colour-board", self.qa_paper_chosen(), found);
                ok(check, "the dark board in colour as before", colour);
            }
            14 => {
                self.settings_tab = SettingsTab::General;
                self.panel = Panel::Settings;
                self.choose_mono(true, cx);
                self.choose_shouji(true, cx);
                self.choose_appearance("light", cx);
            }
            15 => {
                let (_, found, white, _) = self.qa_paper_board();
                look(check, "back to white paper, light", "08-back-white", self.qa_paper_chosen(), found);
                ok(check, "white paper, Shouji and light saved again", saved("mono", "shouji", "light") && theme::mono() && !theme::is_dark());
                ok(check, "white paper again, the hand as drawn", white);
            }
            16 => {
                self.close_sheet(window, cx);
                // The board as the export panel's PNG and SVG write it, into the data folder for the artifact.
                let (drawn, _, _, _) = self.qa_paper_board();
                let svg = alcyo_export::ink::svg(&drawn, TITLE);
                let png = alcyo_export::ink::png(&drawn).ok();
                let picture = png.as_deref().and_then(|p| image::load_from_memory(p).ok()).map(|p| p.to_rgb8());
                let corner = picture.as_ref().map(|p| p.get_pixel(0, 0).0);
                let dark = picture.as_ref().map_or(0, |p| p.pixels().filter(|px| px.0.iter().all(|c| *c < 80)).count());
                let coloured = picture.as_ref().map_or(0, |p| p.pixels().filter(|px| px.0[0] > 180 && px.0[1] < 90 && px.0[2] < 90).count());
                if let Some(data) = data_dir() {
                    let _ = std::fs::write(data.join("qa-paper.svg"), &svg);
                    if let Some(png) = &png {
                        let _ = std::fs::write(data.join("qa-paper.png"), png);
                    }
                }
                let found = serde_json::json!({ "svg_bytes": svg.len(), "png_bytes": png.as_ref().map(Vec::len), "png_corner": corner, "png_dark_pixels": dark, "png_red_pixels": coloured });
                println!("{}", serde_json::json!({ "qa_paper": "exported", "found": found }));
                ok(check, "the SVG is white paper with true black and the hand's red and blue, no soft black", svg.contains(r##"fill="#ffffff""##) && svg.contains("#000000") && svg.contains("#e03131") && svg.contains("#1971c2") && !svg.contains("#1e1e1e"));
                ok(check, "the PNG is white paper with black writing and the red pen on it", corner == Some([255, 255, 255]) && dark > 200 && coloured > 20);
            }
            17 => {
                let hand = serde_json::to_string(&self.live.graph.annotations()).unwrap_or_default();
                ok(check, "the hand's strokes are as drawn after every switch", hand == check.hand && !hand.is_empty());
                ok(check, "the meeting is still the made-up one", self.live.title() == TITLE);
                ok(check, "still no remote model on", !self.form.saved.enabled);
            }
            _ => {
                let failed = check.results.iter().filter(|r| !r.1).count();
                let expected = CHECKS + if data_dir().is_some() { SHOTS } else { 0 };
                let steps: serde_json::Map<String, serde_json::Value> = check.results.iter().map(|(what, ok)| (what.clone(), (if *ok { "verified" } else { "NOT VERIFIED" }).into())).collect();
                let all = if w > h && failed == 0 && check.results.len() == expected { "verified" } else { "NOT VERIFIED" };
                println!("{}", serde_json::json!({ "qa_paper": "done", "mode": "new", "window_w": w, "window_h": h, "landscape": w > h, "language": crate::i18n::code(), "steps": steps, "checked": check.results.len(), "expected": expected, "failed": failed, "all": all }));
            }
        }
        check.step += 1;
        check.last = Instant::now();
    }
}
