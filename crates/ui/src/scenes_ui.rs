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
    /// The tag by the title is open, to switch.
    pub pop: bool,
    /// The iPad's start card has its menu of scenes open.
    pub ipad_menu: bool,
    /// The iPad's Settings sheet has a pack pushed over Scenes.
    pub ipad_pack: Option<Scene>,
    pub name: Entity<InputState>,
    pub heard: Entity<InputState>,
    /// Each example board's picture, for its scene, language and palette; None while it is drawn.
    examples: HashMap<(Scene, bool, bool), Option<Arc<RenderImage>>>,
}

impl ScenesUi {
    pub(super) fn new(window: &mut Window, cx: &mut App) -> Self {
        Self {
            open: None,
            long: false,
            as_text: false,
            pop: false,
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

/// A new meeting starts in the scene last chosen.
pub(super) fn start(live: &mut Live, choices: &Choices) {
    if choices.default != Scene::General && live.scene().is_none() {
        live.set_scene(Some(choices.default.id()));
        if live.participants().is_none() {
            live.set_participants(choices.people(choices.default));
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
        let mut choices = self.scene_choices();
        if self.editable() {
            choose(&mut self.live, &mut choices, scene);
        } else {
            choices.default = scene;
        }
        self.scenes.pop = false;
        self.scenes.ipad_menu = false;
        self.keep_choices(choices, cx);
    }

    /// A fresh meeting takes the scene last chosen.
    pub(super) fn start_in_scene(&mut self) {
        if self.live.origin == alcyo_meetings::Origin::New && !self.live.has_content() {
            let (changes, choices) = (self.live.changes, self.scene_choices());
            start(&mut self.live, &choices);
            // Not a change worth saving an empty meeting for.
            self.saved_changes += self.live.changes - changes;
            self.seen_changes = self.saved_changes;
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
        self.scenes.pop = false;
        self.scenes.long = false;
        self.scenes.as_text = false;
        cx.notify();
    }

    /// A pack's example board as a picture: drawn by the board's own renderer, read-only, off the main thread.
    pub(super) fn example(&mut self, scene: Scene, cx: &mut Context<Self>) -> Option<Arc<RenderImage>> {
        let english = !crate::i18n::chinese();
        let key = (scene, english, theme::is_dark());
        if let Some(have) = self.scenes.examples.get(&key) {
            return have.clone();
        }
        self.scenes.examples.insert(key, None);
        let pack = scene.pack()?;
        let graph = pack.example(english);
        let (glyphs, hanzi) = (self.home.glyphs.clone(), self.hanzi.clone());
        let inks = [0x1e_1e_1e, 0xe0_31_31, 0x19_71_c2].map(|c| (c, pal().ink(c)));
        cx.spawn(async move |this, cx| {
            let picture = cx
                .background_executor()
                .spawn(async move {
                    let mut held = glyphs.lock().ok()?;
                    if held.is_none() {
                        *held = Some(Glyphs::load(hanzi).ok()?);
                    }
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

    /// The row of scenes on the empty board, over its templates (A1), and the line saying what the chosen one
    /// brings.
    pub(super) fn scene_welcome(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let p = pal();
        let chosen = self.meeting_scene();
        let choices = self.scene_choices();
        let rule = || div().flex_1().h(px(1.)).bg(rgb(p.line));
        let line = match chosen.pack() {
            None => t("scene-general-line").to_string(),
            Some(_) => ta!("scene-line", n = choices.counts(chosen).0, draws = draws(chosen), people = choices.people(chosen).unwrap_or(0)),
        };
        div()
            .w_full()
            .flex()
            .flex_col()
            .items_center()
            .child(div().mt(px(theme::space::XXL)).w_full().flex().items_center().gap_3().child(rule()).child(div().font_family(theme::MONO).text_meta().text_color(rgb(p.faint)).child(t("scene-this-meeting-is"))).child(rule()))
            .child(div().mt(px(theme::space::M)).flex().flex_wrap().justify_center().gap(px(6.)).children(Scene::ALL.into_iter().map(|s| {
                let on = s == chosen;
                div()
                    .id(name_id("scene-chip", s.id()))
                    .occlude()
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
            .child(
                div()
                    .mt(px(theme::space::S))
                    .flex()
                    .flex_wrap()
                    .justify_center()
                    .gap(px(6.))
                    .text_small()
                    .text_color(rgb(p.muted))
                    .child(line)
                    .when(chosen != Scene::General, |d| {
                        d.child(
                            div()
                                .id("scene-see-pack")
                                .occlude()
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

    /// The scene tag after the title and the clock (C): as quiet as the board's state, and it opens a switcher.
    pub(super) fn scene_tag(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let scene = self.meeting_scene();
        // On the empty board the scene is chosen in the welcome itself.
        if scene == Scene::General || !self.live.has_content() {
            return None;
        }
        let p = pal();
        let open = self.scenes.pop;
        let tag = div()
            .id("scene-tag")
            .flex()
            .flex_none()
            .items_center()
            .gap(px(5.))
            .h(px(24.))
            .px(px(8.))
            .rounded(px(2.))
            .border_1()
            .border_color(rgb(if open { p.faint } else { p.line }))
            .when(open, |d| d.bg(rgb(p.hover)))
            .text_size(px(12.))
            .text_color(rgb(p.muted))
            .cursor_pointer()
            .hover(|d| d.bg(rgb(p.hover)).text_color(rgb(p.text)))
            .child(icon("scene").size(px(12.)))
            .child(short(scene))
            .child(icon("chevron-down").size(px(9.)))
            .tooltip(|window, cx| Tooltip::new(t("scene-switch")).build(window, cx))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(|this, _, _, cx| {
                this.scenes.pop = !this.scenes.pop;
                cx.notify();
            }));
        let pop = open.then(|| self.scene_pop(scene, cx));
        Some(div().relative().child(tag).when_some(pop, |d, pop| d.child(div().absolute().top_full().left_0().child(gpui_kit::deferred(gpui_kit::anchored().anchor(gpui_kit::Anchor::TopLeft).snap_to_window_with_margin(px(12.)).child(pop)).with_priority(2)))).into_any_element())
    }

    pub(super) fn scene_pop(&self, scene: Scene, cx: &mut Context<Self>) -> AnyElement {
        let p = pal();
        let choices = self.scene_choices();
        div()
            .id("scene-pop")
            .occlude()
            .mt(px(6.))
            .w(px(340.))
            .flex()
            .flex_col()
            .bg(rgb(p.raised))
            .border_1()
            .border_color(rgb(p.raised_line))
            .rounded(px(3.))
            .shadow(theme::shadow(theme::Lift::Sheet))
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                this.scenes.pop = false;
                cx.notify();
            }))
            .child(
                div()
                    .px_4()
                    .pt_3()
                    .pb_2()
                    .flex()
                    .flex_col()
                    .gap(px(3.))
                    .border_b_1()
                    .border_color(rgb(p.line))
                    .child(div().text_ui().font_weight(FontWeight::MEDIUM).child(ta!("scene-pop-title", name = full(scene))))
                    .child(div().text_small().text_color(rgb(p.muted)).child(ta!("scene-pop-line", n = choices.counts(scene).0, draws = draws(scene), people = choices.people(scene).unwrap_or(0)))),
            )
            .children(Scene::ALL.into_iter().map(|s| {
                let on = s == scene;
                div()
                    .id(name_id("scene-opt", s.id()))
                    .flex()
                    .items_start()
                    .gap(px(10.))
                    .px_4()
                    .py(px(8.))
                    .cursor_pointer()
                    .hover(|d| d.bg(rgb(p.hover)))
                    .child(div().w(px(14.)).pt(px(3.)).flex_none().when(on, |d| d.child(icon("check").size(px(12.)))))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(1.))
                            .child(div().text_ui().when(on, |d| d.font_weight(FontWeight::MEDIUM)).child(full(s)))
                            .child(div().text_small().text_color(rgb(p.muted)).child(if s == Scene::General { t("scene-general-small") } else { hint(s) })),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| this.pick_scene(s, cx)))
            }))
            .child(
                div()
                    .px_4()
                    .py(px(8.))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .border_t_1()
                    .border_color(rgb(p.line))
                    .text_small()
                    .child(div().text_color(rgb(p.faint)).child(t("scene-next-only")))
                    .child(div().id("scene-pop-packs").text_color(rgb(p.accent)).cursor_pointer().hover(|d| d.underline()).child(t("scene-packs-link")).on_click(cx.listener(move |this, _, _, cx| this.open_pack(scene, cx)))),
            )
            .into_any_element()
    }

    /// The scene on the second line of the iPad's title chip (C): it opens the scene menu. While the menu is out
    /// the tag takes the menu's pressed fill in place of its underline.
    pub(super) fn ipad_scene_part(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let scene = self.meeting_scene();
        if scene == Scene::General {
            return None;
        }
        let p = pal();
        let open = self.scenes.pop;
        let part = div()
            .id("ipad-scene-part")
            .flex()
            .items_center()
            .gap(px(3.))
            .pl(px(4.))
            .pr(px(6.))
            .my(px(-1.))
            .ml(px(-4.))
            .mr(px(-6.))
            .py(px(1.))
            .rounded(px(7.))
            .text_color(rgb(if open { p.text } else { p.muted }))
            .when(open, |d| d.bg(super::ipad_dialogs::well()))
            .cursor_pointer()
            .child(icon("ipad/scene").size(px(11.)))
            .child(div().when(!open, |d| d.underline()).child(short(scene)))
            .child(icon("ipad/chevron-down").size(px(11.)))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.scenes.pop = !this.scenes.pop;
                cx.notify();
            }));
        let menu = open.then(|| self.ipad_scene_menu(scene, cx));
        Some(div().relative().child(part).when_some(menu, |d, menu| d.child(div().absolute().top_full().left(px(-12.)).child(gpui_kit::deferred(gpui_kit::anchored().anchor(gpui_kit::Anchor::TopLeft).snap_to_window_with_margin(px(12.)).child(menu)).with_priority(2)))).into_any_element())
    }

    /// The meeting's scene menu on the iPad (feedback 1204, item 6), drawn as the iPad's other menus are
    /// (`ipad_menu`): 304 pt, 14 pt corners, no arrow. Its title, then No scene on its own, the three packs, and
    /// Scene packs… as an ordinary item, each group parted by a band as UIMenu does; the explanation is the footer.
    fn ipad_scene_menu(&self, scene: Scene, cx: &mut Context<Self>) -> AnyElement {
        let p = pal();
        let dark = theme::is_dark();
        let band = || div().h(px(8.)).bg(if dark { soft(0x00_00_00, 0.32) } else { soft(0x76_76_80, 0.12) });
        // A hairline between rows of one group, from the label's edge as iOS draws it.
        let hairline = || div().absolute().top_0().left(px(44.)).right_0().h(px(0.5)).bg(rgb(p.line));
        let row = |s: Scene, first: bool, cx: &mut Context<Self>| {
            let on = s == scene;
            let sub = match s {
                Scene::General => t("scene-general-small"),
                Scene::Education => t("scene-edu-short"),
                other => hint(other).trim_end_matches(['.', '。']),
            };
            div()
                .id(name_id("ipad-scene-opt", s.id()))
                .relative()
                .min_h(px(56.))
                .flex()
                .items_center()
                .gap(px(12.))
                .pl(px(12.))
                .pr(px(16.))
                .py(px(8.))
                .cursor_pointer()
                .active(|d| d.bg(super::ipad_dialogs::well()))
                .when(!first, |d| d.child(hairline()))
                .child(div().w(px(20.)).flex_none().flex().justify_center().text_color(rgb(p.accent)).when(on, |d| d.child(icon("ipad/check").size(px(17.)))))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(div().text_size(px(15.)).line_height(gpui_kit::relative(1.25)).text_color(rgb(p.text)).when(on, |d| d.font_weight(FontWeight::SEMIBOLD)).child(full(s)))
                        .child(div().mt(px(2.)).text_size(px(12.5)).text_color(rgb(p.muted)).overflow_hidden().whitespace_nowrap().text_ellipsis().child(sub)),
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.pick_scene(s, cx);
                }))
        };
        let packs: Vec<_> = Scene::PACKS.into_iter().enumerate().map(|(i, s)| row(s, i == 0, cx)).collect();
        div()
            .id("ipad-scene-menu")
            .occlude()
            .mt(px(8.))
            .w(px(304.))
            .flex()
            .flex_col()
            .overflow_hidden()
            .rounded(px(14.))
            .bg(rgb(if dark { 0x2c_2c_2e } else { p.surface }))
            .shadow(super::ipad_dialogs::menu_shadow())
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                this.scenes.pop = false;
                cx.notify();
            }))
            .child(div().px(px(16.)).pt(px(11.)).pb(px(7.)).text_size(px(12.5)).text_color(rgb(p.faint)).child(t("scene-this-meeting-is")))
            .child(row(Scene::General, true, cx))
            .child(band())
            .children(packs)
            .child(band())
            .child(
                div()
                    .id("ipad-scene-packs-link")
                    .min_h(px(44.))
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .pl(px(12.))
                    .pr(px(16.))
                    .text_size(px(15.))
                    .text_color(rgb(p.text))
                    .cursor_pointer()
                    .active(|d| d.bg(super::ipad_dialogs::well()))
                    .child(div().w(px(20.)).flex_none())
                    .child(div().flex_1().child(t("scene-packs-link")))
                    .child(icon("ipad/scene").size(px(19.)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.scenes.pop = false;
                        this.settings_tab = SettingsTab::Scenes;
                        this.scenes.ipad_pack = Some(scene).filter(|s| *s != Scene::General);
                        if this.panel != Panel::Settings {
                            this.toggle_panel(Panel::Settings, cx);
                        }
                        cx.notify();
                    })),
            )
            .child(band())
            .child(div().px(px(16.)).pt(px(9.)).pb(px(12.)).text_size(px(12.)).line_height(gpui_kit::relative(1.4)).text_color(rgb(p.faint)).child(t("scene-next-only")))
            .with_animation("ipad-scene-menu-in", gpui_kit::Animation::new(Duration::from_millis(180)).with_easing(|t: f32| 1. - (1. - t).powi(3)), |d, t| d.opacity(t))
            .into_any_element()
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
            term_rows.push(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .px_4()
                    .pb_3()
                    .child(div().id("scene-terms-as-text").max_h(px(260.)).overflow_y_scroll().p_3().border_1().border_color(rgb(p.line)).rounded(px(3.)).bg(rgb(p.paper)).font_family(theme::MONO).text_small().children(choices.as_text(scene).lines().map(|l| div().child(l.to_string())).collect::<Vec<_>>()))
                    .child(div().text_small().text_color(rgb(p.muted)).child(t("scene-text-foot")))
                    .into_any_element(),
            );
        } else {
            let shown = shown_terms(&terms, self.scenes.long);
            term_rows.push(div().id("scene-terms").flex().flex_col().when(self.scenes.long, |d| d.max_h(px(420.)).overflow_y_scroll()).children(shown.into_iter().map(|term| self.term_row(scene, term, cx))).into_any_element());
            if !self.scenes.long {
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

    fn term_row(&mut self, scene: Scene, term: PackTerm, cx: &mut Context<Self>) -> AnyElement {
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
    /// pack, `c:<scene>[:pop]` a meeting in it drawn with its example board.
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
                self.scenes.pop = more == "pop";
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
