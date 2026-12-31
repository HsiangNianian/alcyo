//! Scene packs (#389), as the design demo in promo/mockup/scene-packs shows them: the row of scenes on the empty
//! board (A1), Settings › Scenes (A2) with a page for each pack (B), the quiet tag by the title that switches a
//! meeting's scene (C), and their iPad forms. A child of `app` beside people_ui.rs; the packs themselves, their terms
//! and what the board model is told live in `alcyo_agent::scene`.

use super::*;
use alcyo_agent::scene::{Choices, PackTerm, Scene, MOST_PEOPLE};
use gpui_kit::{AnyElement, ElementId, FontWeight};

fn name_id(prefix: &str, part: impl std::fmt::Display) -> ElementId {
    ElementId::Name(format!("{prefix}-{part}").into())
}

fn soft(color: u32, a: f32) -> Hsla {
    let mut c: Hsla = rgb(color).into();
    c.a = a;
    c
}

/// A scene's short name, as its chip says it.
pub(super) fn short(scene: Scene) -> &'static str {
    t(&format!("scene-{}", scene.id()))
}

/// A scene's full name, as its pack is called.
pub(super) fn full(scene: Scene) -> &'static str {
    t(&format!("scene-{}-name", scene.id()))
}

/// What a pack is for, in a sentence.
pub(super) fn hint(scene: Scene) -> &'static str {
    t(&format!("scene-{}-hint", scene.id()))
}

/// What the board leans to in this kind of meeting, as a phrase inside a line.
pub(super) fn draws(scene: Scene) -> &'static str {
    t(&format!("scene-{}-draws", scene.id()))
}

/// The templates a scene starts from, each a name and its topics.
pub(super) fn templates(scene: Scene) -> Vec<(String, Vec<String>)> {
    (1..=3)
        .map(|n| {
            let key = format!("scene-{}-tpl-{n}", scene.id());
            (t(&key).to_string(), t(&format!("{key}-topics")).split(" / ").map(|s| s.trim().to_string()).collect())
        })
        .collect()
}

/// The kinds of thing a pack's board draws more of, each with its glyph's name: the legend under its example.
pub(super) fn kinds(scene: Scene) -> &'static [(&'static str, &'static str)] {
    match scene {
        Scene::Education => &[("concept", "scene-kind-concept"), ("formula", "scene-kind-examples"), ("q", "scene-kind-asked"), ("todo", "scene-kind-homework"), ("star", "scene-kind-follow-up")],
        Scene::Engineering => &[("flow", "scene-kind-flow"), ("group", "scene-kind-options"), ("circle", "scene-kind-chosen"), ("strike", "scene-kind-dropped"), ("q", "scene-kind-open"), ("formula", "scene-kind-complexity"), ("todo", "scene-kind-todo")],
        Scene::Team => &[("person", "scene-kind-people"), ("date", "scene-kind-owners"), ("arrow", "scene-kind-dependencies"), ("hlq", "scene-kind-blockers"), ("star", "scene-kind-decisions")],
        Scene::Research => &[("flow", "scene-kind-method"), ("formula", "scene-kind-formula"), ("group", "scene-kind-compare"), ("q", "scene-kind-limits"), ("star", "scene-kind-finding"), ("todo", "scene-kind-next")],
        Scene::Product => &[("flow", "scene-kind-journey"), ("group", "scene-kind-options"), ("star", "scene-kind-p0"), ("strike", "scene-kind-dropped"), ("q", "scene-kind-open"), ("todo", "scene-kind-launch")],
        Scene::General => &[],
    }
}

/// Where a pack's page is and how it is shown: what Settings › Scenes has open, the term list's view, and the
/// pictures of the example boards.
pub(super) struct ScenesUi {
    /// The pack whose page is open in Settings › Scenes; the list of scenes when None.
    pub open: Option<Scene>,
    /// Every term shown, rather than the first few.
    pub long: bool,
    /// The terms as text, one a line, as the glossary writes them.
    pub as_text: bool,
    term_scroll: super::VirtualList,
    text_scroll: super::VirtualList,
    /// The iPad's start card has its menu of scenes open.
    pub ipad_menu: bool,
    /// The iPad's Settings sheet has a pack pushed over Scenes.
    pub ipad_pack: Option<Scene>,
    pub name: Entity<InputState>,
    pub heard: Entity<InputState>,
    /// Each example board's picture, for its scene, language and palette; None while it is drawn.
    examples: HashMap<(Scene, bool, bool, alcyo_board::glyphs::Writing), Option<Arc<RenderImage>>>,
}

impl ScenesUi {
    pub(super) fn new(window: &mut Window, cx: &mut App) -> Self {
        Self {
            open: None,
            long: false,
            as_text: false,
            term_scroll: super::VirtualList::new(),
            text_scroll: super::VirtualList::new(),
            ipad_menu: false,
            ipad_pack: None,
            name: cx.new(|cx| InputState::new(window, cx).placeholder(t("scene-term-name"))),
            heard: cx.new(|cx| InputState::new(window, cx).placeholder(t("scene-term-heard"))),
            examples: HashMap::new(),
        }
    }
}

/// What choosing a scene for a meeting does, apart from the screen: the meeting keeps it, the choice becomes the
/// default for new meetings, and a meeting that has not said how many take part takes the pack's count, a ceiling
/// for telling voices apart. The board is left as it is: a change applies to what is drawn next.
pub(super) fn choose(live: &mut Live, choices: &mut Choices, scene: Scene) {
    live.set_scene(Some(scene.id()));
    choices.default = scene;
    if live.participants().is_none() || live.lines.is_empty() {
        live.set_participants(choices.people(scene));
    }
}

/// A meeting a scene may be started in: new, never saved, with nothing in it. Never one read from disk (one saved before
/// scenes stays General), nor one with lines, a board, drawing or a summary.
pub(super) fn starts_afresh(live: &Live) -> bool {
    live.origin == alcyo_meetings::Origin::New && !live.has_content()
}

/// The meeting on screen at launch takes the scene as a new one does (`show`), unless a case, a recording, a demo
/// board or a measurement is played: those start in General whatever this computer's settings say, as before.
pub(super) fn launch_starts_in_scene(scripted: bool, live: &Live) -> bool {
    !scripted && starts_afresh(live)
}

/// A new meeting starts in the scene last chosen.
pub(super) fn start(live: &mut Live, choices: &Choices) {
    if choices.default != Scene::General && live.scene().is_none() {
        live.set_scene(Some(choices.default.id()));
        if live.participants().is_none() {
            live.set_participants(choices.people(choices.default));
        }
    }
}

/// A new meeting from a template takes the scene the template was offered in, `Some` on the welcome (General there being
/// no scene), with that scene's people unless a count was said; offered where no scene is (`None`, the meetings page),
/// the scene new meetings start in ([`start`]). Set before the template's topics are put on the board, which a scene
/// is never started on afterwards (it has something in it), so that the model hears the scene from the first line.
pub(super) fn start_from(live: &mut Live, choices: &Choices, offered_in: Option<Scene>) {
    match offered_in {
        None => start(live, choices),
        Some(Scene::General) => {}
        Some(scene) => {
            live.set_scene(Some(scene.id()));
            if live.participants().is_none() {
                live.set_participants(choices.people(scene));
            }
        }
    }
}

impl Workbench {
    pub(super) fn scene_choices(&self) -> Choices {
        Choices::read(&self.form.saved.scenes)
    }

    /// The meeting's scene: General for one saved before scenes.
    pub(super) fn meeting_scene(&self) -> Scene {
        self.live.scene().map_or(Scene::General, Scene::from_id)
    }

    /// The scene pack's hints for the board model, beside the user's glossary.
    pub(super) fn scene_hints(&self) -> Option<alcyo_agent::scene::Hints> {
        self.scene_choices().hints(self.meeting_scene())
    }

    pub(super) fn keep_choices(&mut self, choices: Choices, cx: &mut Context<Self>) {
        self.form.saved.scenes = choices.to_value();
        if let Err(e) = self.form.saved.save() {
            self.form.note = Some(format!("{e:#}"));
        }
        // The model hears the pack's terms as they now are.
        self.refresh_people();
        cx.notify();
    }

    /// This meeting is in `scene` from now on, and new meetings start in it.
    pub(super) fn pick_scene(&mut self, scene: Scene, cx: &mut Context<Self>) {
        if !self.require_feature(alcyo_agent::entitlement::Feature::ScenePack(scene.id().to_string()), cx) {
            self.scenes.ipad_menu = false;
            return;
        }
        let mut choices = self.scene_choices();
        if self.editable() {
            choose(&mut self.live, &mut choices, scene);
        } else {
            choices.default = scene;
        }
        self.scenes.ipad_menu = false;
        self.keep_choices(choices, cx);
    }

    /// A fresh meeting takes the scene last chosen.
    pub(super) fn start_in_scene(&mut self) {
        if starts_afresh(&self.live) {
            let (changes, choices) = (self.live.changes, self.scene_choices());
            start(&mut self.live, &choices);
            // Not a change worth saving an empty meeting for.
            self.saved_changes += self.live.changes - changes;
            self.seen_changes = self.saved_changes;
        }
    }

    /// The meeting on screen at launch: a new, empty one (none open last, or it could not be read) starts in the scene
    /// last chosen with its count, as one from New meeting does, not dirtied by it; and the model hears the meeting's
    /// pack from the first line, for a meeting reopened too.
    pub(super) fn launched(&mut self, scripted: bool) {
        if launch_starts_in_scene(scripted, &self.live) {
            self.start_in_scene();
        }
        if !scripted {
            self.refresh_people();
        }
    }

    /// The scene new meetings start in, without touching the meeting open now: the iPad's meetings page.
    pub(super) fn pick_default_scene(&mut self, scene: Scene, cx: &mut Context<Self>) {
        let mut choices = self.scene_choices();
        choices.default = scene;
        self.scenes.ipad_menu = false;
        self.keep_choices(choices, cx);
    }

    /// The scene chip under the iPad's start card, and the menu card it opens.
    pub(super) fn scene_chip(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = pal();
        let choices = self.scene_choices();
        let chosen = choices.default;
        let chip = div()
            .id("ipad-scene-chip")
            .flex()
            .items_center()
            .gap(px(5.))
            .h(px(22.))
            .px(px(8.))
            .rounded_full()
            .bg(soft(p.accent, if theme::is_dark() { 0.22 } else { 0.1 }))
            .text_size(px(12.5))
            .font_weight(FontWeight::MEDIUM)
            .text_color(rgb(p.accent))
            .cursor_pointer()
            .child(icon("ipad/scene").size(px(13.)))
            .child(short(chosen))
            .child(icon("ipad/chevron-down").size(px(12.)))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.scenes.ipad_menu = !this.scenes.ipad_menu;
                cx.notify();
            }));
        let menu = self.scenes.ipad_menu.then(|| {
            let dark = theme::is_dark();
            div()
                .id("ipad-scene-menu")
                .occlude()
                .mt(px(8.))
                .w(px(300.))
                .flex()
                .flex_col()
                .py(px(4.))
                .rounded(px(14.))
                .bg(rgb(if dark { 0x2c_2c_2e } else { p.surface }))
                .shadow(theme::shadow(theme::Lift::Sheet))
                .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                    this.scenes.ipad_menu = false;
                    cx.notify();
                }))
                .children(Scene::ALL.into_iter().enumerate().map(|(i, s)| {
                    let small = if s == Scene::General { t("scene-general-small").to_string() } else { ta!("scene-row-meta", n = choices.counts(s).0, people = choices.people(s).unwrap_or(0)) };
                    div()
                        .id(name_id("ipad-scene-pick", s.id()))
                        .min_h(px(52.))
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .px(px(14.))
                        .when(i > 0, |d| d.border_t_1().border_color(rgb(p.line)))
                        .cursor_pointer()
                        .active(|d| d.bg(rgb(p.hover)))
                        .child(div().w(px(18.)).flex_none().text_color(rgb(p.accent)).when(s == chosen, |d| d.child(icon("ipad/check").size(px(16.)))))
                        .child(div().flex().flex_col().gap(px(1.)).child(div().text_size(px(15.)).when(s == chosen, |d| d.font_weight(FontWeight::SEMIBOLD)).child(short(s))).child(div().text_size(px(12.)).text_color(rgb(p.faint)).child(small)))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.pick_default_scene(s, cx);
                        }))
                }))
                .child(
                    div()
                        .id("ipad-scene-packs")
                        .min_h(px(44.))
                        .flex()
                        .items_center()
                        .px(px(14.))
                        .border_t_1()
                        .border_color(rgb(p.line))
                        .text_size(px(15.))
                        .text_color(rgb(p.accent))
                        .cursor_pointer()
                        .child(t("scene-packs-link"))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.scenes.ipad_menu = false;
                            this.settings_tab = SettingsTab::Scenes;
                            this.scenes.ipad_pack = Some(chosen).filter(|s| *s != Scene::General);
                            if this.panel != Panel::Settings {
                                this.toggle_panel(Panel::Settings, cx);
                            }
                        })),
                )
        });
        div().relative().child(chip).when_some(menu, |d, menu| d.child(div().absolute().top_full().left_0().child(gpui_kit::deferred(gpui_kit::anchored().anchor(gpui_kit::Anchor::TopLeft).snap_to_window_with_margin(px(12.)).child(menu)).with_priority(2)))).into_any_element()
    }

    /// Open a pack's page in Settings.
    pub(super) fn open_pack(&mut self, scene: Scene, cx: &mut Context<Self>) {
        self.panel = Panel::Settings;
        self.settings_tab = SettingsTab::Scenes;
        self.scenes.open = Some(scene).filter(|s| *s != Scene::General);
        self.scenes.long = false;
        self.scenes.as_text = false;
        cx.notify();
    }

    /// A pack's example board as a picture: drawn by the board's own renderer, read-only, off the main thread.
    pub(super) fn example(&mut self, scene: Scene, cx: &mut Context<Self>) -> Option<Arc<RenderImage>> {
        let english = !crate::i18n::chinese();
        let key = (scene, english, theme::is_dark(), self.hanzi.writing());
        if let Some(have) = self.scenes.examples.get(&key) {
            return have.clone();
        }
        self.scenes.examples.insert(key, None);
        let pack = scene.pack()?;
        let graph = pack.example(english);
        let (glyphs, hanzi) = (self.home.glyphs.clone(), self.hanzi.clone());
        let inks = [0x1e_1e_1e, 0xe0_31_31, 0x19_71_c2, alcyo_board::compose::MONO_INK].map(|c| (c, theme::board().ink(c)));
        cx.spawn(async move |this, cx| {
            let picture = cx
                .background_executor()
                .spawn(async move {
                    let mut held = glyphs.lock().ok()?;
                    if held.is_none() {
                        *held = Some(Glyphs::load(hanzi.clone()).ok()?);
                    }
                    held.as_mut()?.set_writing(hanzi.writing());
                    let drawn = alcyo_export::ink::compose_board(&graph, &serde_json::Value::Null, None, &Default::default(), held.as_mut()?).draw();
                    home::picture_of(&drawn, (1520., 1100.), 28.0, inks)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.scenes.examples.insert(key, picture);
                cx.notify();
            });
        })
        .detach();
        None
    }

    /// The line under the scenes on the empty board, saying what the `chosen` one brings.
    fn scene_line(&self, chosen: Scene) -> String {
        let choices = self.scene_choices();
        match chosen.pack() {
            None => t("scene-general-line").to_string(),
            Some(_) => ta!("scene-line", n = choices.counts(chosen).0, draws = draws(chosen), people = choices.people(chosen).unwrap_or(0)),
        }
    }

    /// The row of scenes as [`Self::scene_welcome`] writes it, for the welcome's height to be worked out from: how wide
    /// its chips are side by side, and the line under them with See the pack after it where that is shown.
    pub(super) fn scene_words(&self) -> (f32, String) {
        let chosen = self.meeting_scene();
        let chips: f32 = Scene::ALL.into_iter().map(|s| super::ipad_panels::label_w(short(s), theme::size::UI) + 24.0).sum();
        let chips = chips + 6.0 * Scene::ALL.len().saturating_sub(1) as f32;
        let line = self.scene_line(chosen);
        let line = if chosen == Scene::General { line } else { format!("{line} {} ›", t("scene-see-pack")) };
        (chips, line)
    }

    /// The row of scenes on the empty board, over its templates (A1), and the line saying what the chosen one
    /// brings.
    pub(super) fn scene_welcome(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let p = pal();
        let chosen = self.meeting_scene();
        let rule = || div().flex_1().h(px(1.)).bg(rgb(p.line));
        let line = self.scene_line(chosen);
        div()
            .w_full()
            .flex()
            .flex_col()
            .items_center()
            .child(div().mt(px(theme::space::XXL)).w_full().flex().items_center().gap_3().child(rule()).child(div().min_w_0().text_center().font_family(theme::MONO).text_meta().text_color(rgb(p.faint)).child(t("scene-this-meeting-is"))).child(rule()))
            .child(div().mt(px(theme::space::M)).flex().flex_wrap().justify_center().gap(px(6.)).children(Scene::ALL.into_iter().map(|s| {
                let on = s == chosen;
                div()
                    .id(name_id("scene-chip", s.id()))
                    .map(super::welcome_button)
                    .h(px(30.))
                    .px(px(12.))
                    .flex()
                    .items_center()
                    .rounded(px(3.))
                    .border_1()
                    .border_color(rgb(if on { p.text } else { p.line }))
                    .when(on, |d| d.border_2().px(px(11.)))
                    .bg(rgb(p.raised))
                    .cursor_pointer()
                    .text_ui()
                    .text_color(rgb(if on { p.text } else { p.muted }))
                    .when(on, |d| d.font_weight(FontWeight::MEDIUM))
                    .hover(|d| d.text_color(rgb(p.text)).border_color(rgb(p.faint)))
                    .child(short(s))
                    .on_click(cx.listener(move |this, _, _, cx| this.pick_scene(s, cx)))
            })))
            // As wide as the welcome, its line wrapping in it: as wide as its one line, the centring cut it at both
            // ends on a narrow board (720 x 480 with the sidebar).
            .child(
                div()
                    .mt(px(theme::space::S))
                    .w_full()
                    .flex()
                    .flex_wrap()
                    .justify_center()
                    .gap(px(6.))
                    .text_small()
                    .text_color(rgb(p.muted))
                    .child(div().min_w_0().max_w_full().text_center().child(line))
                    .when(chosen != Scene::General, |d| {
                        d.child(
                            div()
                                .id("scene-see-pack")
                                .map(super::welcome_button)
                                .text_color(rgb(p.accent))
                                .cursor_pointer()
                                .hover(|d| d.underline())
                                .child(format!("{} ›", t("scene-see-pack")))
                                .on_click(cx.listener(move |this, _, _, cx| this.open_pack(chosen, cx))),
                        )
                    }),
            )
            .into_any_element()
    }

    /// The scene tag after the title and the clock (C), as quiet as the board's state: plain, as a meeting's scene is
    /// chosen before it starts (the empty board's welcome) and kept from then on (TestFlight 0.36.0, item 5).
    pub(super) fn scene_tag(&mut self) -> Option<AnyElement> {
        let scene = self.meeting_scene();
        // On the empty board the scene is chosen in the welcome itself.
        if scene == Scene::General || !self.live.has_content() {
            return None;
        }
        let p = pal();
        Some(
            div()
                .id("scene-tag")
                .flex()
                .flex_none()
                .items_center()
                .gap(px(5.))
                .h(px(24.))
                .px(px(8.))
                .rounded(px(2.))
                .border_1()
                .border_color(rgb(p.line))
                .text_size(px(12.))
                .text_color(rgb(p.muted))
                .child(icon("scene").size(px(12.)))
                .child(short(scene))
                .into_any_element(),
        )
    }

    /// The scene on the second line of the iPad's title chip (C), as plain text after the clock: its icon and its
    /// name. A meeting's scene is chosen before it starts (the chip under the start card) and cannot be changed
    /// afterwards, so there is no menu here (TestFlight 0.36.0, item 5).
    pub(super) fn ipad_scene_part(&self) -> Option<AnyElement> {
        let scene = self.meeting_scene();
        if scene == Scene::General {
            return None;
        }
        Some(div().id("ipad-scene-part").flex().items_center().gap(px(3.)).child(icon("ipad/scene").size(px(11.))).child(short(scene)).into_any_element())
    }

    /// Settings › Scenes: the scene new meetings start in (A2), or a pack's own page (B).
    pub(super) fn desktop_scenes(&mut self, cx: &mut Context<Self>) -> AnyElement {
        match self.scenes.open {
            Some(scene) => self.desktop_pack(scene, cx),
            None => self.desktop_scene_list(cx),
        }
    }

    fn desktop_scene_list(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let p = pal();
        let choices = self.scene_choices();
        let rows = Scene::ALL.into_iter().map(|s| {
            let general = s == Scene::General;
            let on = s == choices.default;
            let meta = (!general).then(|| ta!("scene-row-meta", n = choices.counts(s).0, people = choices.people(s).unwrap_or(0)));
            div()
                .id(name_id("scene-row", s.id()))
                .flex()
                .items_center()
                .gap_3()
                .px_4()
                .py(px(12.))
                .when(s != Scene::General, |d| d.border_t_1().border_color(rgb(p.line)))
                .when(!general, |d| d.cursor_pointer().hover(|d| d.bg(rgb(p.selected))).on_click(cx.listener(move |this, _, _, cx| this.open_pack(s, cx))))
                .child(
                    // A radio: the default, set here without opening the pack.
                    div()
                        .id(name_id("scene-default", s.id()))
                        .size(px(14.))
                        .flex_none()
                        .rounded_full()
                        .border_1()
                        .border_color(rgb(if on { p.text } else { p.faint }))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .when(on, |d| d.child(div().size(px(6.)).rounded_full().bg(rgb(p.text))))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            let mut c = this.scene_choices();
                            c.default = s;
                            this.keep_choices(c, cx);
                        })),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(div().flex().items_baseline().gap_2().child(div().text_ui().font_weight(FontWeight::MEDIUM).child(full(s))).when_some(meta, |d, m| d.child(div().text_small().text_color(rgb(p.faint)).child(m))))
                        .child(div().text_small().text_color(rgb(p.muted)).child(if general { t("scene-general-line").to_string() } else { joined(hint(s), t(&format!("scene-{}-draws-more", s.id()))) })),
                )
                .when(!general, |d| d.child(icon("chevron-right").size(px(12.)).text_color(rgb(p.faint))))
        });
        div()
            .flex()
            .flex_col()
            .child(div().pt_5().text_ui().text_color(rgb(p.muted)).child(t("scene-intro")))
            .child(div().pt_6().px_1().pb_2().font_family(theme::MONO).text_label().text_color(rgb(p.faint)).child(t("scene-new-meetings-use").to_uppercase()))
            .child(div().flex().flex_col().border_1().border_color(rgb(p.line)).rounded(px(3.)).bg(rgb(p.raised)).overflow_hidden().children(rows))
            .child(div().px_1().pt_2().text_small().text_color(rgb(p.muted)).child(t("scene-default-foot")))
            .child(later(p))
            .into_any_element()
    }

    fn desktop_pack(&mut self, scene: Scene, cx: &mut Context<Self>) -> AnyElement {
        let p = pal();
        let choices = self.scene_choices();
        let (on, all) = choices.counts(scene);
        let people = choices.people(scene).unwrap_or(1);
        let style = t(&format!("scene-{}-style", scene.id()));
        let picture = self.example(scene, cx);
        let caption = |left: String, right: Option<String>| {
            div().pt_6().pb_2().px_1().flex().items_center().justify_between().font_family(theme::MONO).text_label().text_color(rgb(p.faint)).child(left.to_uppercase()).when_some(right, |d, r| d.child(r))
        };
        let card = || div().flex().flex_col().border_1().border_color(rgb(p.line)).rounded(px(3.)).bg(rgb(p.raised)).overflow_hidden();
        let tag = |text: String| div().h(px(22.)).px(px(8.)).flex().items_center().gap(px(6.)).border_1().border_color(rgb(p.line)).rounded(px(2.)).text_small().text_color(rgb(p.muted)).child(text);
        let is_default = choices.default == scene;
        let head = div()
            .pt_4()
            .flex()
            .items_start()
            .justify_between()
            .gap_4()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(div().flex().items_baseline().gap_2().child(div().text_size(px(20.)).font_weight(FontWeight::MEDIUM).child(full(scene))).child(div().text_small().text_color(rgb(p.faint)).child(t("scene-pack"))))
                    .child(div().text_ui().text_color(rgb(p.muted)).child(format!("{}{}", hint(scene), t(&format!("scene-{}-leans", scene.id())))))
                    .child(
                        div()
                            .flex()
                            .gap(px(6.))
                            .child(tag(t("scene-terms").to_string()).child(div().font_family(theme::MONO).text_meta().child(format!("{on}/{all}"))))
                            .child(tag(ta!("scene-board-style", style = style)))
                            .child(tag(ta!("scene-about-people", n = people))),
                    ),
            )
            .child(if is_default {
                div().flex_none().h(px(22.)).px(px(8.)).flex().items_center().border_1().border_color(rgb(p.line)).rounded(px(2.)).text_meta().text_color(rgb(p.faint)).child(t("scene-is-default")).into_any_element()
            } else {
                Quiet::new("scene-make-default")
                    .outline()
                    .label(t("scene-make-default"))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let mut c = this.scene_choices();
                        c.default = scene;
                        this.keep_choices(c, cx);
                    }))
                    .into_any_element()
            });
        // The example board, drawn by the board itself, and the kinds it draws more of.
        // As tall as the board is for the card's width, so the board fills it, as the design's does.
        let tall = picture.as_ref().map_or(440., |image| {
            let size = image.size(0);
            (PREVIEW_W * size.height.0 as f32 / size.width.0.max(1) as f32).clamp(300., 760.)
        });
        let board = div()
            .relative()
            .h(px(tall))
            .bg(rgb(p.paper))
            .child(home::dots(18., 0.9, soft(p.line, 1.0), |_, _| 1.0).absolute().size_full())
            .when_some(picture, |d, image| d.child(div().absolute().size_full().child(home::picture(image, [4., 4., 4., 4.]).size_full())))
            .child(div().absolute().top(px(8.)).right(px(10.)).text_meta().text_color(rgb(p.faint)).child(t("scene-example")));
        let legend = div().flex().flex_wrap().gap_x_5().gap_y_2().px_4().py_3().border_t_1().border_color(rgb(p.line)).children(kinds(scene).iter().map(|(glyph, key)| {
            div().flex().items_center().gap(px(7.)).text_small().child(kind_glyph(glyph)).child(t(key))
        }));
        // The terms: a list with a switch each, the user's own marked, and a text view in the glossary's form.
        let terms = choices.terms(scene);
        let mut term_rows: Vec<AnyElement> = vec![];
        term_rows.push(
            div()
                .flex()
                .items_start()
                .gap_4()
                .px_4()
                .py(px(10.))
                .child(div().flex_1().min_w_0().text_small().text_color(rgb(p.muted)).child(t("scene-terms-note")))
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .p(px(2.))
                        .gap(px(2.))
                        .border_1()
                        .border_color(rgb(p.line))
                        .rounded(px(3.))
                        .bg(rgb(p.chrome))
                        .child(Quiet::new("scene-terms-list").label(t("list")).choice(!self.scenes.as_text).on_click(cx.listener(|this, _, _, cx| {
                            this.scenes.as_text = false;
                            cx.notify();
                        })))
                        .child(Quiet::new("scene-terms-text").label(t("text")).choice(self.scenes.as_text).on_click(cx.listener(|this, _, _, cx| {
                            this.scenes.as_text = true;
                            cx.notify();
                        }))),
                )
                .into_any_element(),
        );
        if self.scenes.as_text {
            let lines: Vec<_> = choices.as_text(scene).lines().map(str::to_owned).collect();
            let keys: Vec<u64> = lines.iter().map(super::row_key).collect();
            self.scenes.text_scroll.sync(keys);
            let text = gpui_kit::list(self.scenes.text_scroll.state.clone(), move |i, _, _| {
                div().font_family(theme::MONO).text_small().child(lines[i].clone()).into_any_element()
            })
            .with_sizing_behavior(gpui_kit::ListSizingBehavior::Infer)
            .w_full()
            .max_h(px(234.));
            let text = div().p_3().border_1().border_color(rgb(p.line)).rounded(px(3.)).bg(rgb(p.paper)).child(text);
            term_rows.push(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .px_4()
                    .pb_3()
                    .child(text)
                    .child(div().text_small().text_color(rgb(p.muted)).child(t("scene-text-foot")))
                    .into_any_element(),
            );
        } else {
            if self.scenes.long {
                let keys: Vec<u64> = terms.iter().map(|t| super::row_key(&(scene, &t.term.text, &t.term.heard, t.on, t.own))).collect();
                self.scenes.term_scroll.sync(keys);
                let workbench = cx.entity().downgrade();
                let list = gpui_kit::list(self.scenes.term_scroll.state.clone(), move |i, _, cx| {
                    workbench.update(cx, |this, cx| this.term_row(scene, &terms[i], cx))
                        .unwrap_or_else(|_| div().into_any_element())
                })
                .with_sizing_behavior(gpui_kit::ListSizingBehavior::Infer)
                .w_full()
                .max_h(px(420.));
                term_rows.push(list.into_any_element());
            } else {
                let shown = shown_terms(&terms, false);
                term_rows.push(div().flex().flex_col().children(shown.iter().map(|term| self.term_row(scene, term, cx))).into_any_element());
                term_rows.push(
                    div()
                        .id("scene-terms-all")
                        .px_4()
                        .py(px(8.))
                        .border_t_1()
                        .border_color(rgb(p.line))
                        .text_small()
                        .text_color(rgb(p.accent))
                        .cursor_pointer()
                        .hover(|d| d.underline())
                        .child(format!("{} ›", ta!("scene-all-terms", n = all)))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.scenes.long = true;
                            cx.notify();
                        }))
                        .into_any_element(),
                );
            }
            term_rows.push(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_4()
                    .py_3()
                    .border_t_1()
                    .border_color(rgb(p.line))
                    .bg(rgb(p.paper))
                    .child(div().w(px(170.)).flex_none().child(crate::scribble::field(&self.scenes.name, Input::new(&self.scenes.name).small())))
                    .child(div().flex_1().min_w_0().child(crate::scribble::field(&self.scenes.heard, Input::new(&self.scenes.heard).small())))
                    .child(Quiet::new("scene-term-add").solid().icon("plus", 11.).label(t("add")).on_click(cx.listener(move |this, _, window, cx| this.add_scene_term(scene, window, cx))))
                    .into_any_element(),
            );
        }
        let stepper = div()
            .flex()
            .flex_none()
            .items_center()
            .border_1()
            .border_color(rgb(p.line))
            .rounded(px(3.))
            .child(Quiet::new("scene-people-less").icon("minus", 11.).square(px(30.)).disabled(people <= 1).on_click(cx.listener(move |this, _, _, cx| this.step_people(scene, -1, cx))))
            .child(div().px_3().h(px(30.)).flex().items_center().border_l_1().border_r_1().border_color(rgb(p.line)).text_ui().child(ta!("scene-about-people", n = people)))
            .child(Quiet::new("scene-people-more").icon("plus", 11.).square(px(30.)).disabled(people >= MOST_PEOPLE).on_click(cx.listener(move |this, _, _, cx| this.step_people(scene, 1, cx))));
        div()
            .flex()
            .flex_col()
            .child(
                div().pt_5().child(
                    div()
                        .id("scene-back")
                        .flex()
                        .items_center()
                        .gap(px(4.))
                        .text_ui()
                        .text_color(rgb(p.accent))
                        .cursor_pointer()
                        .child(icon("chevron-left").size(px(10.)))
                        .child(t("scene-tab"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.scenes.open = None;
                            cx.notify();
                        })),
                ),
            )
            .child(head)
            .child(caption(t("scene-board").to_string(), Some(t("scene-board-as").to_string())))
            .child(card().child(board).child(legend))
            .child(caption(t("scene-terms").to_string(), Some(ta!("scene-terms-on", on = on, all = all))))
            .child(card().children(term_rows))
            .child(div().px_1().pt_2().text_small().text_color(rgb(p.muted)).child(t("scene-people-in-people")))
            .child(caption(t("scene-speakers").to_string(), None))
            .child(
                card().child(
                    div()
                        .flex()
                        .items_center()
                        .gap_4()
                        .px_4()
                        .py_3()
                        .child(div().flex_1().flex().flex_col().gap(px(2.)).child(div().text_ui().child(t("scene-how-many"))).child(div().text_small().text_color(rgb(p.muted)).child(ta!("scene-how-many-hint", who = t(&format!("scene-{}-people", scene.id()))))))
                        .child(stepper),
                ),
            )
            .child(later(p))
            .into_any_element()
    }

    fn term_row(&mut self, scene: Scene, term: &PackTerm, cx: &mut Context<Self>) -> AnyElement {
        let p = pal();
        let text = term.term.text.clone();
        let (toggle, remove) = (text.clone(), text.clone());
        div()
            .id(name_id("scene-term", &text))
            .flex()
            .items_center()
            .gap_3()
            .px_4()
            .py(px(7.))
            .border_t_1()
            .border_color(rgb(p.line))
            .child(toggle_switch(name_id("scene-term-on", &text), term.on).on_click(cx.listener(move |this, _, _, cx| {
                let mut c = this.scene_choices();
                c.toggle(scene, &toggle);
                this.keep_choices(c, cx);
            })))
            .child(div().w(px(180.)).flex_none().truncate().text_ui().when(!term.on, |d| d.text_color(rgb(p.faint))).child(text.clone()))
            .child(div().flex_1().min_w_0().flex().flex_wrap().gap_1().children(term.term.heard.iter().map(|h| {
                div().px(px(theme::space::S)).py(px(1.)).rounded(px(4.)).border_1().border_color(rgb(p.line)).bg(rgb(p.paper)).font_family(theme::MONO).text_meta().text_color(rgb(p.muted)).child(h.clone())
            })))
            .when(term.own, |d| {
                d.child(div().text_meta().text_color(rgb(p.accent)).child(t("scene-yours"))).child(Quiet::new(name_id("scene-term-x", &text)).icon("x", 10.).square(px(20.)).tooltip(t("delete")).on_click(cx.listener(move |this, _, _, cx| {
                    let mut c = this.scene_choices();
                    c.remove(scene, &remove);
                    this.keep_choices(c, cx);
                })))
            })
            .into_any_element()
    }

    pub(super) fn add_scene_term(&mut self, scene: Scene, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.scenes.name.read(cx).value().trim().to_string();
        if name.is_empty() {
            return;
        }
        let heard = self.scenes.heard.read(cx).value().trim().to_string();
        let line = if heard.is_empty() { name } else { format!("{name} = {}", heard.replace(['，', '、'], ",")) };
        let mut c = self.scene_choices();
        c.add(scene, &line);
        self.scenes.name.update(cx, |s, cx| s.set_value("", window, cx));
        self.scenes.heard.update(cx, |s, cx| s.set_value("", window, cx));
        self.keep_choices(c, cx);
    }

    pub(super) fn step_people(&mut self, scene: Scene, by: i32, cx: &mut Context<Self>) {
        let mut c = self.scene_choices();
        let now = c.people(scene).unwrap_or(1) as i32;
        c.set_people(scene, (now + by).clamp(1, MOST_PEOPLE as i32) as usize);
        self.keep_choices(c, cx);
    }
}

impl Workbench {
    /// Open one of the scene packs' screens at once, as `--scene-state` asks, to set beside the design
    /// (promo/mockup/scene-packs): `a1:<scene>` the empty board, `a2` Settings › Scenes, `b:<scene>[:text|:all]` a
    /// pack, `c:<scene>` a meeting in it drawn with its example board.
    pub(super) fn show_scene_state(&mut self, state: &str, window: &mut Window, cx: &mut Context<Self>) {
        let mut parts = state.split(':');
        let (what, scene, more) = (parts.next().unwrap_or_default(), Scene::from_id(parts.next().unwrap_or("edu")), parts.next().unwrap_or_default());
        // The design shows one term of the user's own in each pack.
        let mut c = self.scene_choices();
        for (s, own) in [(Scene::Education, "韦达定理"), (Scene::Engineering, "Yjs = Y js, 歪 JS"), (Scene::Team, "新首页")] {
            c.add(s, own);
        }
        c.default = if scene == Scene::General { Scene::Education } else { scene };
        self.keep_choices(c, cx);
        match what {
            "a1" => {
                self.new_meeting(cx);
                let mut c = self.scene_choices();
                choose(&mut self.live, &mut c, scene);
                self.keep_choices(c, cx);
            }
            "a2" => {
                self.panel = Panel::Settings;
                self.settings_tab = SettingsTab::Scenes;
                self.scenes.open = None;
            }
            "b" => {
                self.open_pack(scene, cx);
                self.scenes.as_text = more == "text";
                self.scenes.long = more == "all";
            }
            "c" => {
                if self.leave() {
                    let english = !crate::i18n::chinese();
                    let mut live = Live::new();
                    live.set_title(t(&format!("scene-{}-meeting", scene.id())));
                    live.set_scene(Some(scene.id()));
                    if let Some(pack) = scene.pack() {
                        live.change_board(pack.example(english), serde_json::Value::Null);
                    }
                    self.show(live);
                    self.panel = Panel::Transcript;
                }
            }
            // The iPad's meetings page with the scenes' menu out, and its Settings sheet on Scenes or a pack.
            "home" => {
                self.panel = Panel::Library;
                self.scenes.ipad_menu = more == "menu";
            }
            "sheet" => {
                self.panel = Panel::Settings;
                self.settings_tab = SettingsTab::Scenes;
                self.scenes.ipad_pack = (scene != Scene::General && more == "pack").then_some(scene);
            }
            _ => {}
        }
        let _ = window;
        cx.notify();
    }
}

/// The terms a pack's page shows before "All": one of each sort, as the demo does — two plain ones, one heard
/// otherwise, another plain, another heard, one switched off, one more plain — then the user's own.
pub(super) fn shown_terms(terms: &[PackTerm], long: bool) -> Vec<PackTerm> {
    if long {
        return terms.to_vec();
    }
    let pick = |f: &dyn Fn(&PackTerm) -> bool| terms.iter().filter(|t| f(t)).cloned().collect::<Vec<_>>();
    let plain = pick(&|t| t.term.heard.is_empty() && t.on && !t.own);
    let heard = pick(&|t| !t.term.heard.is_empty() && t.on && !t.own);
    let off = pick(&|t| !t.on && !t.own);
    let own = pick(&|t| t.own);
    [plain.first(), plain.get(1), heard.first(), plain.get(2), heard.get(1), off.first(), plain.get(3)].into_iter().flatten().cloned().chain(own).collect()
}

/// How wide a pack's example board is shown: the Settings column's card.
const PREVIEW_W: f32 = 840.;

/// A small switch as the design draws one: a rounded track, dark when on and grey when off, its knob gliding across.
fn toggle_switch(id: ElementId, on: bool) -> gpui_kit::Stateful<gpui_kit::Div> {
    let p = pal();
    let key = id.to_string();
    div()
        .id(id)
        .relative()
        .flex_none()
        .w(px(30.))
        .h(px(18.))
        .rounded_full()
        .cursor_pointer()
        .bg(rgb(if on { p.text } else { p.line }))
        .child(
            div()
                .absolute()
                .top(px(2.))
                .size(px(14.))
                .rounded_full()
                .bg(rgb(0xff_ff_ff))
                .shadow(vec![gpui_kit::BoxShadow { color: soft(0, 0.2), offset: gpui_kit::point(px(0.), px(1.)), blur_radius: px(2.), spread_radius: px(0.), inset: false }])
                .with_spring(ElementId::Name(format!("{key}-knob").into()), SpringAnimation::new(motion::SNAP).to(on), |d, v| d.left(px(2. + 12. * v.0))),
        )
}

/// Two sentences, with a space between them unless the first ends as Chinese and Japanese end one.
pub(super) fn joined(a: &str, b: &str) -> String {
    if a.ends_with(['。', '．', '！', '？']) { format!("{a}{b}") } else { format!("{a} {b}") }
}

/// "Speech and board models trained for each field come later."
pub(super) fn later(p: &theme::Palette) -> gpui_kit::Div {
    div().pt_6().px_1().flex().items_center().gap_2().text_small().text_color(rgb(p.faint)).child(div().size(px(6.)).rounded_full().border_1().border_color(rgb(p.faint))).child(t("scene-later"))
}

/// The little drawing beside each kind in a pack's legend, in the board's inks.
pub(super) fn kind_glyph(kind: &str) -> AnyElement {
    let (ink, red, blue) = (pal().ink(0x1e_1e_1e), pal().ink(0xe0_31_31), pal().ink(0x19_71_c2));
    let _ = blue;
    let line = |w: f32| div().w(px(w)).h(px(1.5)).bg(rgb(ink));
    let boxed = || div().size(px(9.)).border_1().border_color(rgb(ink));
    let glyph = match kind {
        "concept" | "flow" => div().flex().items_center().gap(px(1.)).child(boxed()).child(line(5.)).child(if kind == "flow" { div().w(px(8.)).h(px(9.)).border_1().border_color(rgb(ink)).rounded(px(3.)) } else { boxed() }),
        "formula" => div().text_size(px(12.)).text_color(rgb(ink)).child("x²"),
        "q" => div().text_size(px(13.)).text_color(rgb(red)).child("?"),
        "todo" => div().size(px(11.)).border_1().border_color(rgb(ink)),
        "star" => div().text_color(rgb(red)).child(icon("star").size(px(13.))),
        "group" => div().w(px(22.)).h(px(12.)).rounded(px(3.)).border_1().border_dashed().border_color(rgb(0x8a_8f_96)),
        "circle" => div().w(px(20.)).h(px(12.)).rounded_full().border_2().border_color(rgb(red)),
        "strike" => div().relative().text_size(px(11.)).text_color(rgb(ink)).child("abc").child(div().absolute().left_0().right_0().top(px(7.)).h(px(1.6)).bg(rgb(red))),
        "person" => div().text_color(rgb(ink)).child(icon("person").size(px(14.))),
        "date" => div().font_family(theme::MONO).text_size(px(11.)).text_color(rgb(ink)).child("7/12"),
        "arrow" => div().flex().items_center().child(line(16.)).child(icon("chevron-right").size(px(8.)).text_color(rgb(ink))),
        "hlq" => div().px(px(5.)).bg(soft(0xff_e0_66, 0.7)).text_size(px(12.)).text_color(rgb(red)).child("?"),
        _ => div(),
    };
    div().w(px(26.)).h(px(18.)).flex().items_center().justify_center().child(glyph).into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fresh() -> Live {
        Live::new()
    }

    #[test]
    fn choosing_a_scene_keeps_it_with_the_meeting_and_as_the_default() {
        let mut live = fresh();
        let mut c = Choices::default();
        choose(&mut live, &mut c, Scene::Education);
        assert_eq!(live.scene(), Some("edu"));
        assert_eq!(c.default, Scene::Education, "remembered for the next meeting");
        assert_eq!(live.participants(), Some(4), "the pack's speaker count, as a ceiling");
        choose(&mut live, &mut c, Scene::General);
        assert_eq!(live.scene(), None, "General is no scene at all");
        assert_eq!(c.default, Scene::General);
    }

    #[test]
    fn a_switch_in_a_meeting_leaves_the_board_and_the_count_said() {
        let mut live = fresh();
        let mut g = Graph::default();
        g.apply(&parse_ops("T 「作业」\nL 「作业」 「练习册」"));
        live.change_board(g.clone(), serde_json::Value::Null);
        live.add_line(Some("A"), "作业是练习册", None);
        live.set_participants(Some(3));
        let mut c = Choices::default();
        choose(&mut live, &mut c, Scene::Team);
        assert_eq!(live.graph, g, "nothing is drawn again");
        assert_eq!(live.participants(), Some(3), "the count said for this meeting stays");
        assert_eq!(live.scene(), Some("team"));
    }

    #[test]
    fn a_new_meeting_starts_in_the_last_scene_and_an_old_one_stays_general() {
        let mut c = Choices::default();
        let mut live = fresh();
        start(&mut live, &c);
        assert_eq!(live.scene(), None, "General until a scene is chosen");
        c.default = Scene::Engineering;
        c.set_people(Scene::Engineering, 5);
        let mut live = fresh();
        start(&mut live, &c);
        assert_eq!((live.scene(), live.participants()), (Some("eng"), Some(5)));
        // A meeting already in a scene keeps it.
        live.set_scene(Some("team"));
        start(&mut live, &c);
        assert_eq!(live.scene(), Some("team"));
    }

    /// A template chosen on the welcome starts its meeting in the scene it was offered in, with that scene's people, as
    /// one from New meeting does: Education's with its four, whatever new meetings start in; General's in no scene, a
    /// scene chosen before for new meetings notwithstanding. From the meetings page, where no scene offers it, the
    /// scene new meetings start in. Nothing else is changed: the choices are only read.
    #[test]
    fn a_meeting_from_a_template_starts_in_the_scene_it_was_offered_in() {
        let mut c = Choices::default();
        c.default = Scene::Engineering;
        let before = c.clone();
        let mut live = fresh();
        start_from(&mut live, &c, Some(Scene::Education));
        assert_eq!((live.scene(), live.participants()), (Some("edu"), Some(4)));
        let mut live = fresh();
        start_from(&mut live, &c, Some(Scene::General));
        assert_eq!((live.scene(), live.participants()), (None, None), "a General template is in no scene");
        let mut live = fresh();
        start_from(&mut live, &c, None);
        assert_eq!(live.scene(), Some("eng"), "the meetings page: as New meeting");
        assert_eq!(c, before);
        // Its topics on the board after: still in the scene, as the model is told before the first line.
        let mut live = fresh();
        start_from(&mut live, &c, Some(Scene::Education));
        let mut g = Graph::default();
        g.apply(&parse_ops("T 「概念」\nT 「例题」\nT 「作业」"));
        live.change_board(g, serde_json::Value::Null);
        assert_eq!((live.scene(), live.participants()), (Some("edu"), Some(4)));
    }

    /// At launch with no meeting to reopen (an empty one is never saved), the meeting on screen starts as New meeting's
    /// does: in the scene last chosen, with its count unless one was said. A meeting read from disk, even saved before
    /// scenes and empty, one with something in it, no scene chosen, or a scripted run: as they were.
    #[test]
    fn only_a_new_empty_meeting_starts_in_the_scene_chosen_at_launch() {
        let mut c = Choices::default();
        c.default = Scene::Education;
        let mut live = fresh();
        assert!(launch_starts_in_scene(false, &live));
        start(&mut live, &c);
        assert_eq!((live.scene(), live.participants()), (Some("edu"), c.people(Scene::Education)));
        assert!(live.participants().is_some(), "the pack's count");
        // A count said for it stays.
        let mut said = fresh();
        said.set_participants(Some(2));
        assert!(starts_afresh(&said));
        start(&mut said, &c);
        assert_eq!((said.scene(), said.participants()), (Some("edu"), Some(2)));
        // A case, a recording, a demo board or a measurement: not at launch.
        assert!(!launch_starts_in_scene(true, &fresh()));
        // Something in it.
        let mut lines = fresh();
        lines.add_line(Some("A"), "第一句", None);
        assert!(!starts_afresh(&lines) && !launch_starts_in_scene(false, &lines));
        let mut drawn = fresh();
        let mut g = Graph::default();
        g.apply(&parse_ops("T 「作业」"));
        drawn.change_board(g, serde_json::Value::Null);
        assert!(!starts_afresh(&drawn));
        // Read from disk, saved before scenes and empty: never given one, its file as it was.
        let dir = std::env::temp_dir().join(format!("alcyo-scene-launch-{}", std::process::id()));
        let store = alcyo_meetings::Store::new(dir.clone());
        let mut old = fresh();
        let id = old.id().to_string();
        store.save(&id, old.snapshot(), &old.origin, old.revision).unwrap();
        let opened = Live::from_loaded(store.load(&id).unwrap().unwrap());
        assert!(opened.scene().is_none() && !opened.has_content());
        assert!(!starts_afresh(&opened) && !launch_starts_in_scene(false, &opened));
        let _ = std::fs::remove_dir_all(&dir);
        // No scene chosen: General, no count.
        let mut none = fresh();
        start(&mut none, &Choices::default());
        assert_eq!((none.scene(), none.participants()), (None, None));
    }

    #[test]
    fn the_pack_page_shows_one_of_each_sort_of_term_first() {
        let mut c = Choices::default();
        c.add(Scene::Education, "韦达定理");
        let terms = c.terms(Scene::Education);
        let shown = shown_terms(&terms, false);
        let names: Vec<&str> = shown.iter().map(|t| t.term.text.as_str()).collect();
        assert_eq!(names, ["教研", "学情", "PPT", "错题本", "PBL", "勾股定理", "变式训练", "韦达定理"], "as the mockup's first rows");
        assert_eq!(shown_terms(&terms, true).len(), terms.len());
    }

    #[test]
    fn every_scene_has_its_three_templates_and_its_words() {
        for s in Scene::PACKS {
            let tpl = templates(s);
            assert_eq!(tpl.len(), 3);
            assert!(tpl.iter().all(|(name, topics)| !name.starts_with("scene-") && topics.len() == 3), "{tpl:?}");
            for key in ["", "-name", "-hint", "-draws", "-draws-more", "-leans", "-style", "-people"] {
                assert!(!t(&format!("scene-{}{key}", s.id())).starts_with("scene-"), "{key}");
            }
            assert!(!kinds(s).is_empty() && kinds(s).iter().all(|(_, k)| !t(k).starts_with("scene-")));
        }
    }
}
