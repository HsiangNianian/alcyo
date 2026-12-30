//! The iPad's first run (#341): four screens from install to a live board. Why the microphone is needed,
//! said before the system asks; which languages the meetings use, whose voice packs download in the background
//! (voice_packs.rs; Apple's recognizer listens meanwhile, or instead); where the board model runs; and where to put
//! the iPad and what Pencil does, then start. A picture beside each, which slides along more slowly than the
//! words as the steps go by.
//!
//! Shown on the iPad until it is finished in this install: a file in the app's own data folder notes it, which goes
//! when the app is deleted, so a fresh install shows it again whatever else was kept (the keychain keeps the API key
//! across a reinstall; `onboarded` in the settings is still written, but not trusted for this). A desktop build laid out as
//! the iPad shows it when started with `ALCYO_ONBOARDING=1` (or 2 or 3, to start at that step), so it can be
//! worked on and pictured; with `ALCYO_ONBOARDING_END=1` too, each step opens scrolled to its foot, to picture what a
//! small window has below the fold. A child of `app`, laid over the screen by sheet.rs.

use super::*;
use gpui_kit::{AnyElement, ElementId, FontWeight, Image, ImageFormat, ObjectFit};

const STEPS: usize = 4;
/// The step that asks for the voice packs, which has no picture of its own: its words are drawn instead.
const PACKS_STEP: usize = 1;
/// The pictures beside the steps, cut from the design at twice its size (promo/mockup/ipad/Onboarding.html).
const ART: [&[u8]; 3] = [include_bytes!("../art/onboarding-1.jpg"), include_bytes!("../art/onboarding-2.jpg"), include_bytes!("../art/onboarding-3.jpg")];
const ART_DARK_3: &[u8] = include_bytes!("../art/onboarding-3-dark.jpg");
/// Their size in points, and where in each what it shows sits, as shares of it.
const ART_W: f32 = 520.0;
const ART_H: f32 = 834.0;
const ART_FOCUS: [(f32, f32); 3] = [(0.5, 0.44), (0.5, 0.37), (0.5, 0.45)];
/// The board model the iPad downloads when the board is drawn on it.
const LOCAL_MODEL: &str = "qwen3-4b-2507";

/// Where the first run is.
pub(super) struct Intro {
    /// Whether it is shown, once decided at the first frame.
    shown: Option<bool>,
    step: usize,
    /// Which way the steps went last: 1 forward, -1 back.
    went: f32,
    /// Remote chosen for the board, rather than this iPad.
    remote: bool,
    /// The API key pasted or typed, made at the first frame that shows it.
    key: Option<Entity<InputState>>,
    /// The system's answer about the microphone, once it is asked.
    asking: Option<Receiver<bool>>,
    /// The words have little width, as on an iPad mini or in Split View: cards go one under another.
    pub(super) narrow: bool,
    /// Where the words are scrolled to, put back at the top for each step.
    scroll: gpui_kit::ScrollHandle,
    /// The step and window size last shown scrolled to the foot, for `ALCYO_ONBOARDING_END`.
    ended: Option<(usize, i32, i32)>,
}

impl Intro {
    pub(super) fn new() -> Self {
        Self { shown: None, step: 0, went: 1.0, remote: true, key: None, asking: None, narrow: false, scroll: gpui_kit::ScrollHandle::new(), ended: None }
    }
}

/// How the first run is laid out in a window `w` by `h` points: the picture's pane (its width and height; none
/// when there is no room for it), whether it is a band above the words, and the words' side and top margins.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Layout {
    pub pane: Option<(f32, f32)>,
    pub upright: bool,
    pub side: f32,
    pub top: f32,
    /// The width the words have between their margins.
    pub words_w: f32,
}

/// The least width the words need beside the picture; below it the picture goes.
const WORDS_MIN: f32 = 600.0;
/// The least height the words need under the picture's band; below it the band narrows, then goes.
const WORDS_MIN_H: f32 = 760.0;

pub(super) fn layout(w: f32, h: f32) -> Layout {
    let upright = h > w;
    let big = w.max(h) >= 1300.0;
    // Little width, as in Split View or Slide Over: the words alone, with smaller margins.
    let compact = w < 700.0;
    let side = if compact { 28.0 } else if upright { 56.0 } else { 62.0 };
    let top = if compact { 64.0 } else if upright { 56.0 } else if big { 110.0 } else { 84.0 };
    let pane = if compact {
        None
    } else if upright {
        // A band over the words, as tall as leaves them room: 36% of a 13-inch iPad, less on a mini.
        let band = (h * 0.36).min(h - WORDS_MIN_H).round();
        (band >= 180.0).then_some((w, band))
    } else {
        let pane_w = (w * 0.4355).round();
        (w - pane_w >= WORDS_MIN).then_some((pane_w, h))
    };
    let words_w = (if upright || pane.is_none() { w } else { w - pane.map_or(0.0, |p| p.0) }) - 2.0 * side;
    Layout { pane, upright: upright && pane.is_some(), side, top, words_w }
}

/// Which of the pictures a step shows: the packs' step draws its own.
fn art_of(step: usize) -> usize {
    if step > PACKS_STEP { step - 1 } else { step }
}

/// The packs' step's picture: hello in the languages it hears, over a level meter, on the
/// dark the other first pictures fade into.
fn packs_art(w: f32, h: f32) -> AnyElement {
    let (s, meter) = packs_fit(w, h);
    let words = PACKS_WORDS.iter().map(move |&(text, size, color)| div().text_size(px(size * s)).line_height(gpui_kit::relative(LINE)).text_color(rgb(color)).child(text));
    let bars = [10., 22., 34., 18., 44., 28., 52., 30., 20., 38., 14., 26., 10.];
    div()
        .w(px(w))
        .h(px(h))
        .relative()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(METER_GAP * s))
        .bg(rgb(0x0d_0d_0e))
        .child(div().flex().flex_col().items_center().gap(px(WORD_GAP * s)).font_family(theme::SANS).font_weight(FontWeight::MEDIUM).children(words))
        .when(meter, |d| d.child(div().flex().items_center().gap(px(5. * s)).h(px(METER_H * s)).children(bars.into_iter().map(move |h| div().w(px(4. * s)).h(px(h * s)).rounded(px(2. * s)).bg(rgb(0xec_ec_e6))))))
        .into_any_element()
}

/// The greeting on the packs' step: each word, its size at full scale, and its colour.
const PACKS_WORDS: [(&str, f32, u32); 6] = [("Hello", 58., 0xec_ec_e6), ("你好", 64., 0xff_5a_36), ("こんにちは", 40., 0x9f_b4_ff), ("大家好，开始吧", 30., 0xec_ec_e6), ("Let’s start", 34., 0xec_ec_e6), ("よろしく", 30., 0x9f_b4_ff)];
const LINE: f32 = 1.15;
const WORD_GAP: f32 = 2.0;
const METER_GAP: f32 = 28.0;
const METER_H: f32 = 56.0;
/// Room kept clear above and below the greeting, and beside it.
const PACKS_MARGIN: f32 = 28.0;
/// The widest line at full scale, "大家好，开始吧", with a little to spare.
const PACKS_W: f32 = 230.0;

/// How the greeting fits a pane `w` by `h`: the scale of its words (never above 1), and whether the level meter
/// still fits under them. Small, the meter goes first, so the words can stay larger; nothing is ever cut.
fn packs_fit(w: f32, h: f32) -> (f32, bool) {
    let words: f32 = PACKS_WORDS.iter().map(|(_, size, _)| size * LINE).sum::<f32>() + WORD_GAP * (PACKS_WORDS.len() - 1) as f32;
    let room = (h - 2.0 * PACKS_MARGIN).max(0.0);
    let across = ((w - 2.0 * PACKS_MARGIN) / PACKS_W).max(0.0);
    let with_meter = (room / (words + METER_GAP + METER_H)).min(across).min(1.0);
    if with_meter >= 0.7 {
        return (with_meter, true);
    }
    ((room / words).min(across).min(1.0), false)
}

/// A step's picture, kept once decoded.
fn art(step: usize) -> Arc<Image> {
    let step = art_of(step);
    thread_local! {
        static ART_IMAGES: RefCell<HashMap<(usize, bool), Arc<Image>>> = RefCell::new(HashMap::new());
    }
    // The last picture is the board itself, so it follows light and dark; the first two are dark either way.
    let dark = step == 2 && theme::is_dark();
    ART_IMAGES.with(|images| {
        images
            .borrow_mut()
            .entry((step, dark))
            .or_insert_with(|| Arc::new(Image::from_bytes(ImageFormat::Jpeg, if dark { ART_DARK_3 } else { ART[step] }.to_vec())))
            .clone()
    })
}

/// Ask the system for the microphone, which shows its prompt once; the answer comes back on `answered`.
#[cfg(target_os = "ios")]
fn ask_for_microphone(answered: std::sync::mpsc::Sender<bool>) {
    use objc2::msg_send;
    use objc2::runtime::{AnyClass, AnyObject, Bool};
    let Some(class) = AnyClass::get(c"AVAudioSession") else {
        let _ = answered.send(false);
        return;
    };
    let reply = block2::RcBlock::new(move |granted: Bool| {
        let _ = answered.send(granted.as_bool());
    });
    // SAFETY: AVAudioSession's shared instance, and its requestRecordPermission:, which calls the block once
    // with the answer, on a thread of its own.
    unsafe {
        let session: *mut AnyObject = msg_send![class, sharedInstance];
        if !session.is_null() {
            let _: () = msg_send![session, requestRecordPermission: &*reply];
        }
    }
}

/// Elsewhere the microphone is asked for when listening first starts, if the system asks at all.
#[cfg(not(target_os = "ios"))]
fn ask_for_microphone(answered: std::sync::mpsc::Sender<bool>) {
    let _ = answered.send(true);
}

/// The note that the first run was finished, in the app's data folder beside its models: inside the app's own
/// container on the iPad, which is deleted with the app.
fn intro_marker(models: &std::path::Path) -> PathBuf {
    models.parent().unwrap_or(models).join("first-run-done")
}

fn intro_finished(models: &std::path::Path) -> bool {
    intro_marker(models).is_file()
}

fn note_intro_finished(models: &std::path::Path) {
    let marker = intro_marker(models);
    let written = marker.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|_| std::fs::write(&marker, alcyo_update::VERSION));
    if let Err(e) = written {
        eprintln!("could not note the first run as done in {}: {e}", marker.display());
    }
}

impl Workbench {
    /// The first run over the whole screen, while it is shown.
    pub(super) fn onboarding(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let shown = *self.intro.shown.get_or_insert_with(|| {
            let asked = std::env::var("ALCYO_ONBOARDING").ok().and_then(|v| v.parse::<usize>().ok()).filter(|n| (1..=STEPS).contains(n));
            if let Some(step) = asked {
                self.intro.step = step - 1;
            }
            crate::platform::ipad_layout() && (asked.is_some() || cfg!(target_os = "ios") && !intro_finished(&self.models))
        });
        if !shown {
            return None;
        }
        if self.intro.key.is_none() {
            self.intro.key = Some(cx.new(|cx| InputState::new(window, cx).placeholder("sk-…").masked(true)));
        }
        let size = window.viewport_size();
        let (w, h) = (f32::from(size.width), f32::from(size.height));
        let shape = layout(w, h);
        let upright = shape.upright;
        let step = self.intro.step;
        let went = self.intro.went;
        let dark_art = art_of(step) < 2;
        // Only the board on the halftone fades into the dark at its edges; the mark's dotted paper is even all over.
        let fades = art_of(step) == 1;
        self.intro.narrow = shape.words_w < WORDS_MIN;

        // The picture covers its pane, kept on what it shows (the mark, the board) however the pane is cut:
        // narrow beside the words, or a band over them when the iPad is upright. In a narrow window it is left out.
        let (pane_w, pane_h) = shape.pane.unwrap_or((0.0, 0.0));
        // Upright, the board on the halftone is shown at about its size on the dark it fades into; the others, on
        // even dotted paper, have no such edge and cover the band.
        let scale = if upright && fades { pane_h / (ART_H * 0.5) } else { (pane_w / ART_W).max(pane_h / ART_H) };
        let (art_w, art_h) = (ART_W * scale, ART_H * scale);
        let (focus_x, focus_y) = ART_FOCUS[art_of(step)];
        // Centred on what it shows, without leaving an edge of the pane bare where it is big enough to cover it.
        let place = |pane: f32, art: f32, focus: f32| if art <= pane { (pane - art) / 2.0 } else { (pane / 2.0 - focus * art).clamp(pane - art, 0.0) };
        let (art_left, art_top) = (place(pane_w, art_w, focus_x), place(pane_h, art_h, focus_y));
        // The packs' greeting is drawn to fit its pane exactly, never cut by it.
        let (art_w, art_h, art_left, art_top) = if step == PACKS_STEP { (pane_w, pane_h, 0.0, 0.0) } else { (art_w, art_h, art_left, art_top) };
        // It slides in a little behind the words: the same way, but less far.
        let picture = div()
            .absolute()
            .top(px(art_top))
            .w(px(art_w))
            .h(px(art_h))
            .map(|d| {
                if step == PACKS_STEP {
                    return d.child(packs_art(art_w, art_h));
                }
                d.child(gpui_kit::img(art(step)).size_full().object_fit(ObjectFit::Fill))
            })
            .with_spring(ElementId::Name(format!("ob-art-{step}").into()), SpringAnimation::new(motion::SETTLE).to(true).from(false), move |d, v| {
                let v = v.0.clamp(0., 1.);
                d.opacity(v).left(px(art_left + went * 36. * (1. - v)))
            });
        let art_pane = div()
            .relative()
            .flex_none()
            .overflow_hidden()
            .bg(rgb(if step == 0 { 0x07_07_07 } else if dark_art { 0x0d_0d_0e } else { pal().paper }))
            .w(px(pane_w))
            .h(px(pane_h))
            .child(picture);

        // Where the steps are: "1 / 3" and a bar a step, filling in as they go.
        let steps = div()
            .absolute()
            .right(px(shape.side.min(40.)))
            .top(px(if upright || shape.pane.is_none() { 28. } else { 44. }))
            .flex()
            .items_center()
            .gap(px(8.))
            .font_family(theme::MONO)
            .text_size(px(11.))
            .text_color(rgb(pal().faint))
            .child(ta!("ob-step", n = step + 1, of = STEPS))
            .children((0..STEPS).map(|i| {
                div().w(px(22.)).h(px(4.)).rounded(px(2.)).bg(rgb(pal().track)).child(div().h_full().rounded(px(2.)).bg(rgb(pal().text)).with_spring(ElementId::Name(format!("ob-bar-{i}").into()), SpringAnimation::new(motion::SETTLE).to(i <= step), |d, v| d.w(px(22. * v.0.clamp(0., 1.)))))
            }));

        let content = match step {
            0 => self.intro_microphone(cx),
            PACKS_STEP => self.ipad_packs_step(cx),
            2 => self.intro_model(cx),
            _ => self.intro_start(cx),
        };
        // The words scroll when they are taller than their pane, as on an iPad mini; when they fit, they fill it, so
        // the button sits at its foot.
        let words_h = if upright { h - pane_h } else { h };
        let bottom = if upright { 40. } else { 44. };
        let here = (step, w as i32, h as i32);
        if self.intro.ended != Some(here) && std::env::var_os("ALCYO_ONBOARDING_END").is_some() {
            self.intro.ended = Some(here);
            self.intro.scroll.scroll_to_bottom();
        }
        let words = div()
            .id(ElementId::Name(format!("ob-scroll-{step}").into()))
            .relative()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.intro.scroll)
            .child(
                div()
                    .relative()
                    .min_h(px(words_h))
                    .flex()
                    .flex_col()
                    .pt(px(shape.top))
                    .px(px(shape.side))
                    .pb(px(bottom))
                    .child(content.with_spring(ElementId::Name(format!("ob-words-{step}").into()), SpringAnimation::new(motion::SETTLE).to(true).from(false), move |d, v| {
                        let v = v.0.clamp(0., 1.);
                        d.opacity(v).ml(px(went * 90. * (1. - v)))
                    }))
                    .child(steps),
            );

        Some(
            div()
                .id("onboarding")
                .occlude()
                .absolute()
                .top_0()
                .left_0()
                .w(px(w))
                .h(px(h))
                .flex()
                .when(upright, |d| d.flex_col())
                .bg(rgb(pal().paper))
                .text_color(rgb(pal().text))
                .font(theme::interface_font())
                .when(shape.pane.is_some(), |d| d.child(art_pane))
                .child(words)
                .into_any_element(),
        )
    }

    pub(super) fn intro_go(&mut self, step: usize, cx: &mut Context<Self>) {
        self.intro.went = if step >= self.intro.step { 1.0 } else { -1.0 };
        self.intro.step = step.min(STEPS - 1);
        // Each step starts at its top, however far down the last one was scrolled.
        self.intro.scroll.set_offset(gpui_kit::point(px(0.), px(0.)));
        cx.notify();
    }

    /// The first run is over: it is not shown again.
    fn intro_done(&mut self, cx: &mut Context<Self>) {
        self.intro.shown = Some(false);
        note_intro_finished(&self.models);
        self.form.saved.onboarded = true;
        if let Err(e) = self.form.saved.save() {
            self.form.note = Some(format!("{e:#}"));
        }
        cx.notify();
    }

    /// A step's headline and the line under it.
    pub(super) fn intro_heading(narrow: bool, title: &str, text: Option<&str>) -> gpui_kit::Div {
        div()
            .flex()
            .flex_col()
            .gap(px(20.))
            .child(div().text_size(px(if narrow { 34. } else { 44. })).line_height(gpui_kit::relative(1.05)).font_weight(FontWeight::BOLD).child(title.to_string()))
            .when_some(text, |d, text| d.child(div().max_w(px(520.)).text_size(px(17.)).line_height(gpui_kit::relative(1.5)).text_color(rgb(pal().muted)).child(text.to_string())))
    }

    /// A tip: its picture in a tile, what to do, and why.
    fn intro_tip(glyph: &str, title: &str, text: &str) -> gpui_kit::Div {
        div()
            .flex()
            .items_start()
            .gap(px(16.))
            .child(
                div()
                    .flex_none()
                    .size(px(44.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(13.))
                    .bg(rgb(pal().chrome))
                    .border_1()
                    .border_color(rgb(pal().line))
                    .child(icon(&format!("ipad/{glyph}")).size(px(22.))),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(div().text_size(px(16.)).font_weight(FontWeight::SEMIBOLD).child(title.to_string()))
                    .child(div().text_size(px(14.5)).line_height(gpui_kit::relative(1.45)).text_color(rgb(pal().muted)).child(text.to_string())),
            )
    }

    /// The strong button that moves the first run on, a little smaller while pressed.
    pub(super) fn intro_button(id: &'static str, text: &str, listening: bool) -> gpui_kit::Stateful<gpui_kit::Div> {
        let (h, radius) = if listening { (60., 18.) } else { (50., 14.) };
        let face = div()
            .id(ElementId::Name(format!("{id}-face").into()))
            .absolute()
            .top_0()
            .bottom_0()
            .left_0()
            .right_0()
            .flex()
            .items_center()
            .justify_center()
            .gap(px(12.))
            .rounded(px(radius))
            .text_size(px(if listening { 18. } else { 16. }))
            .font_weight(FontWeight::SEMIBOLD)
            .whitespace_nowrap()
            .map(|d| if listening { d.bg(rgb(pal().recording)).text_color(rgb(0xff_ff_ff)) } else { d.bg(rgb(pal().text)).text_color(rgb(pal().paper)) })
            .when(listening, |d| d.child(div().size(px(22.)).flex().items_center().justify_center().rounded_full().bg(gpui_kit::hsla(0., 0., 1., 0.25)).child(div().size(px(12.)).rounded_full().bg(rgb(0xff_ff_ff)))))
            .child(text.to_string());
        div()
            .id(id)
            .group(id)
            .relative()
            .flex_none()
            .h(px(h))
            .min_w(px(220.))
            .px(px(28.))
            .cursor_pointer()
            // Its size, held by text that is never seen, so the face can shrink inside it when pressed.
            .child(div().invisible().h_full().flex().items_center().gap(px(12.)).text_size(px(if listening { 18. } else { 16. })).font_weight(FontWeight::SEMIBOLD).whitespace_nowrap().when(listening, |d| d.child(div().size(px(22.)))).child(text.to_string()))
            .child(face.group_active(id, |s| s.top(px(1.5)).bottom(px(1.5)).left(px(4.)).right(px(4.)).opacity(0.92)))
    }

    pub(super) fn intro_link(id: &'static str, text: &str) -> gpui_kit::Stateful<gpui_kit::Div> {
        div().id(id).text_size(px(15.)).font_weight(FontWeight::MEDIUM).text_color(rgb(pal().accent)).cursor_pointer().active(|d| d.opacity(0.6)).child(text.to_string())
    }

    /// 1: what Alcyo does, and why it needs the microphone, before the system asks for it.
    fn intro_microphone(&mut self, cx: &mut Context<Self>) -> gpui_kit::Div {
        div()
            .flex_1()
            .flex()
            .flex_col()
            .gap(px(20.))
            .child(Self::intro_heading(self.intro.narrow, t("ob-1-title"), Some(t("ob-1-text"))))
            .child(div().mt(px(6.)).child(Self::intro_tip("mic", t("ob-1-tip"), t("ob-1-tip-hint"))))
            .child(div().flex_1())
            .child(div().flex().flex_wrap().items_center().gap(px(14.)).child(Self::intro_button("ob-allow-microphone", t("ob-1-allow"), false).on_click(cx.listener(|this, _, _, cx| {
                let (tx, rx) = channel();
                ask_for_microphone(tx);
                this.intro.asking = Some(rx);
                // The answer comes from the system in its own time; the first run moves on once it has.
                cx.spawn(async move |this, cx| loop {
                    cx.background_executor().timer(Duration::from_millis(120)).await;
                    let done = this
                        .update(cx, |this, cx| match this.intro.asking.as_ref().map(|rx| rx.try_recv()) {
                            Some(Err(TryRecvError::Empty)) => false,
                            Some(_) => {
                                this.intro.asking = None;
                                this.intro_go(1, cx);
                                true
                            }
                            None => true,
                        })
                        .unwrap_or(true);
                    if done {
                        break;
                    }
                })
                .detach();
            }))))
    }

    /// 2: who draws the board, remote with a key or this iPad with a download.
    fn intro_model(&mut self, cx: &mut Context<Self>) -> gpui_kit::Div {
        let p = pal();
        // The local model runs inside the app on an iPad with memory enough for it (platform::local_models); on one
        // without, the choice is shown but cannot be made, and nothing is downloaded for it.
        let local_possible = crate::platform::local_models();
        let remote = self.intro.remote || !local_possible;
        let local = alcyo_models::catalog().into_iter().find(|m| m.id == LOCAL_MODEL);
        let card = |id: &'static str, glyph: &str, title: String, text: String, on: bool| {
            div()
                .id(id)
                .relative()
                .flex()
                .flex_col()
                .gap(px(10.))
                .p(px(20.))
                .rounded(px(20.))
                .cursor_pointer()
                .map(|d| if on { d.bg(rgb(if theme::is_dark() { 0x16_1c_33 } else { 0xee_f1_fd })).border_2().border_color(rgb(p.accent)).p(px(19.)) } else { d.border_1().border_color(rgb(p.line)) })
                .child(
                    div()
                        .absolute()
                        .top(px(if on { 17. } else { 18. }))
                        .right(px(if on { 17. } else { 18. }))
                        .size(px(24.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_full()
                        .map(|d| if on { d.bg(rgb(p.accent)).text_color(rgb(if theme::is_dark() { 0x0b_10_20 } else { 0xff_ff_ff })).child(icon("ipad/check").size(px(14.))) } else { d.border(px(1.5)).border_color(rgb(if theme::is_dark() { 0x48_48_4a } else { 0xc7_c7_cc })) }),
                )
                .child(div().flex().items_center().gap(px(10.)).pr(px(30.)).text_size(px(18.)).font_weight(FontWeight::SEMIBOLD).child(icon(&format!("ipad/{glyph}")).size(px(22.))).child(title))
                .child(div().text_size(px(14.)).line_height(gpui_kit::relative(1.45)).text_color(rgb(p.muted)).child(text))
        };
        let key = self.intro.key.clone().expect("made before the steps");
        let field = div()
            .h(px(48.))
            .flex()
            .items_center()
            .gap(px(8.))
            .pl(px(14.))
            .pr(px(6.))
            .rounded(px(13.))
            .bg(rgb(p.surface))
            .border_1()
            .border_color(rgb(p.line))
            .font_family(theme::MONO)
            .text_size(px(13.5))
            .child(div().flex_1().min_w_0().h_full().child(crate::scribble::field_fill(&key, Input::new(&key).appearance(false))))
            .child(
                div()
                    .id("ob-paste")
                    .flex_none()
                    .h(px(36.))
                    .flex()
                    .items_center()
                    .px(px(14.))
                    .rounded(px(10.))
                    .bg(gpui_kit::hsla(240. / 360., 0.04, 0.48, if theme::is_dark() { 0.24 } else { 0.12 }))
                    .font_family(theme::SANS)
                    .text_size(px(13.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .cursor_pointer()
                    .active(|d| d.opacity(0.7))
                    .child(t("ob-paste"))
                    .on_click(cx.listener(|this, _, window, cx| {
                        let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) else { return };
                        if let Some(key) = &this.intro.key {
                            key.update(cx, |state, cx| state.set_value(text.trim().to_string(), window, cx));
                        }
                        this.intro.remote = true;
                        cx.notify();
                    })),
            );
        let remote_card = card("ob-remote", "cloud", t("ob-2-remote").to_string(), t("ob-2-remote-hint").to_string(), remote)
            .when(remote, |d| d.child(field))
            .on_click(cx.listener(|this, _, _, cx| {
                this.intro.remote = true;
                cx.notify();
            }));
        // Its size, sources and terms, closed until tapped, only where it can be chosen.
        let facts = local.as_ref().filter(|_| local_possible).map(|model| self.model_facts("model-facts-ob-local", super::model_facts::one_model_facts(model), cx));
        let local_card = local.map(|model| {
            if local_possible {
                card("ob-local", "chip", ta!("ob-2-local", model = model.label), ta!("ob-2-local-hint", size = gigabytes(model.size)), !remote).on_click(cx.listener(|this, _, _, cx| {
                    this.intro.remote = false;
                    cx.notify();
                }))
            } else {
                card("ob-local", "chip", ta!("ob-2-local", model = model.label), ta!("ob-2-local-hint", size = gigabytes(model.size)), false).cursor_default().opacity(0.55)
            }
        });
        div()
            .flex_1()
            .flex()
            .flex_col()
            .gap(px(16.))
            .child(Self::intro_heading(self.intro.narrow, t("ob-2-title"), Some(t("ob-2-text"))))
            .child(remote_card)
            .when_some(local_card, |d, card| d.child(card))
            .when_some(facts, |d, facts| d.child(facts))
            .child(div().flex_1())
            .child(
                div()
                    .flex()
                    .items_center()
                    .flex_wrap().gap(px(14.))
                    .child(Self::intro_button("ob-continue", t("ob-continue"), false).on_click(cx.listener(|this, _, window, cx| this.intro_choose(window, cx))))
                    .child(Self::intro_link("ob-later", t("ob-later")).on_click(cx.listener(|this, _, _, cx| this.intro_go(3, cx)))),
            )
    }

    /// Keep what was chosen for the board: the remote model with its key, or this iPad's, downloading.
    fn intro_choose(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.intro.remote || !crate::platform::local_models() {
            let key = self.intro.key.as_ref().map(|k| k.read(cx).value().trim().to_string()).unwrap_or_default();
            if !key.is_empty() {
                // DeepSeek, filled in as Settings' own choice of it is.
                let first = &REMOTE_PRESETS[0];
                if self.form.base_url.read(cx).value().trim().is_empty() {
                    self.form.base_url.update(cx, |s, cx| s.set_value(first.base_url, window, cx));
                    self.form.api = first.api.setting().to_string();
                }
                if self.form.model.read(cx).value().trim().is_empty() {
                    self.form.model.update(cx, |s, cx| s.set_value(first.model, window, cx));
                }
                self.form.key.update(cx, |s, cx| s.set_value(key, window, cx));
                self.form.remote = true;
                self.save_settings(window, cx);
            }
        } else if let Some(model) = alcyo_models::catalog().into_iter().find(|m| m.id == LOCAL_MODEL) {
            self.form.remote = false;
            // It keeps downloading while the meeting starts; Settings shows how far it is.
            if !alcyo_models::installed(&model, &self.models) {
                self.start_download(model, cx);
            }
        }
        self.intro_go(3, cx);
    }

    /// 3: where to put the iPad and what Pencil does, then start.
    fn intro_start(&mut self, cx: &mut Context<Self>) -> gpui_kit::Div {
        div()
            .flex_1()
            .flex()
            .flex_col()
            .gap(px(20.))
            .child(Self::intro_heading(self.intro.narrow, t("ob-3-title"), None))
            .child(
                div()
                    .mt(px(6.))
                    .flex()
                    .flex_col()
                    .gap(px(18.))
                    .child(Self::intro_tip("mic", t("ob-3-tip-1"), t("ob-3-tip-1-hint")))
                    .child(Self::intro_tip("lasso", t("ob-3-tip-2"), t("ob-3-tip-2-hint")))
                    .child(Self::intro_tip("airplay", t("ob-3-tip-3"), t("ob-3-tip-3-hint"))),
            )
            .child(div().flex_1())
            .child(
                div()
                    .flex()
                    .items_center()
                    .flex_wrap().gap(px(14.))
                    .child(Self::intro_button("ob-start-listening", t("start-listening"), true).on_click(cx.listener(|this, _, _, cx| {
                        this.intro_done(cx);
                        // A new meeting, unless the one open has nothing in it yet.
                        if !this.live.lines.is_empty() || !this.live.graph.nodes.is_empty() {
                            this.new_meeting(cx);
                        }
                        if this.editable() && !this.pipeline.listening() {
                            this.toggle_mic();
                        }
                        cx.notify();
                    })))
                    .child(Self::intro_link("ob-past", t("ob-3-past")).on_click(cx.listener(|this, _, _, cx| {
                        this.intro_done(cx);
                        if this.panel != Panel::Library {
                            this.toggle_panel(Panel::Library, cx);
                        }
                    }))),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_greeting_always_fits_its_band() {
        let words: f32 = PACKS_WORDS.iter().map(|(_, size, _)| size * LINE).sum::<f32>() + WORD_GAP * 5.0;
        for (w, h) in [(744., 373.), (834., 430.), (1032., 495.), (1133., 180.), (493., 744.), (599., 1032.), (744., 250.)] {
            let (s, meter) = packs_fit(w, h);
            let tall = s * (words + if meter { METER_GAP + METER_H } else { 0.0 });
            assert!(tall <= h - 2.0 * PACKS_MARGIN + 0.01, "{w}x{h}: {tall}");
            assert!(s * PACKS_W <= w - 2.0 * PACKS_MARGIN + 0.01, "{w}x{h}");
            assert!(s <= 1.0);
        }
        assert_eq!(packs_fit(1032., 495.), (1.0, true), "a 13-inch band shows it at full size");
        assert!(packs_fit(744., 373.).1, "a mini's band keeps the meter, a little smaller");
        assert!(!packs_fit(1133., 180.).1, "the smallest band drops the meter rather than shrink the words further");
    }

    #[test]
    fn the_first_run_fits_every_ipad_and_split_view() {
        // A 13-inch iPad on its side: the picture beside, cards side by side.
        let l = layout(1376., 1032.);
        assert_eq!(l.pane, Some((599., 1032.)));
        assert!(l.words_w >= WORDS_MIN);
        // An 11-inch and a mini on their side: the picture stays; the cards go one under another.
        for (w, h) in [(1194., 834.), (1133., 744.)] {
            let l = layout(w, h);
            assert!(l.pane.is_some() && !l.upright, "{w}x{h}");
            assert!(l.words_w < WORDS_MIN, "{w}x{h}: {}", l.words_w);
        }
        // Upright, a band over the words that leaves them room: a third of a 13-inch, less on a mini.
        assert_eq!(layout(1032., 1376.).pane, Some((1032., 495.)));
        let mini = layout(744., 1133.);
        assert_eq!(mini.pane, Some((744., 373.)));
        assert!(mini.upright);
        // Split View: two thirds of a mini's width has no room for the picture; a half has the words alone, with
        // smaller margins; so has an upright iPad too short for a band.
        for (w, h) in [(755., 744.), (566., 744.), (375., 744.), (820., 900.)] {
            let l = layout(w, h);
            assert_eq!(l.pane, None, "{w}x{h}");
            assert!(!l.upright);
        }
        assert_eq!(layout(566., 744.).side, 28.);
        assert!(layout(755., 744.).words_w >= WORDS_MIN, "two thirds keeps the cards side by side");
    }

    /// The first run counts as done only by the note in the app's own folder, which a reinstall starts without.
    #[test]
    fn the_first_run_is_noted_in_the_apps_own_folder() {
        let data = std::env::temp_dir().join(format!("alcyo-first-run-{}", std::process::id()));
        let models = data.join("models");
        let _ = std::fs::remove_dir_all(&data);
        assert!(!intro_finished(&models), "a fresh install shows it");
        note_intro_finished(&models);
        assert!(intro_finished(&models));
        assert!(data.join("first-run-done").is_file());
        let _ = std::fs::remove_dir_all(&data);
        assert!(!intro_finished(&models), "the app's folder gone, as with a reinstall: shown again");
    }
}
