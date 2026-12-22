//! The board's hands in Settings, on the computer and the iPad alike: the hands for Chinese, Japanese and Korean and
//! the Latin fonts offered, what a choice saves, how it is written, and bringing in a font from the device's own files.

use super::*;
use alcyo_board::glyphs::Hand;
use alcyo_board::hands::{Face, Here, NotBroughtIn};

/// A hand as Settings offers it.
pub(super) struct HandChoice {
    /// What Settings saves for it.
    pub(super) slug: &'static str,
    /// Its name.
    pub(super) title: String,
    /// What kind of hand it is, in a few words; for a font from the device that cannot be used, why, and how to.
    pub(super) about: String,
    /// Whether it can be written in on this device now; looked at, not read.
    pub(super) here: bool,
    /// One of the fonts that can only come from the device, offered apart from the rest.
    pub(super) local: bool,
    /// One of those not brought in: not offered as a hand, only named where a font is brought in.
    pub(super) tucked: bool,
}

/// Whether the hands for Chinese, Japanese and Korean come before the Latin ones: in those languages; in the others,
/// letters and numbers first.
pub(super) fn east_asian_first() -> bool {
    east_asian_first_in(crate::i18n::code())
}

fn east_asian_first_in(code: &str) -> bool {
    matches!(code, "zh-Hans" | "zh-Hant" | "ja" | "ko")
}

/// A font's name as Settings shows it: a font built in by the name its makers give it in the interface's script, in
/// Chinese, else in Latin letters, which everyone can read; any other by its own.
pub(super) fn face_title(face: Face) -> &'static str {
    face_title_in(face, crate::i18n::code())
}

fn face_title_in(face: Face, code: &str) -> &'static str {
    match (face, code) {
        (Face::ZhiMang | Face::Yozai | Face::WenKai | Face::MarkerGothic, "zh-Hans") => face.name(),
        (Face::ZhiMang, "zh-Hant") => "志莽行書",
        (Face::Yozai, "zh-Hant") => "悠哉手寫體",
        (Face::WenKai, "zh-Hant") => "霞鶩文楷",
        (Face::MarkerGothic, "zh-Hant") => "霞鶩漫黑",
        (Face::ZhiMang, _) => "Zhi Mang Xing",
        (Face::Yozai, _) => "Yozai",
        (Face::WenKai, _) => "LXGW WenKai",
        (Face::MarkerGothic, _) => "LXGW Marker Gothic",
        _ => face.name(),
    }
}

/// The hands for Chinese, Japanese and Korean, in the order offered: the fonts built in (the default first), Shouji's
/// and the standard strokes, then the fonts that can only be brought in.
pub(super) fn chinese_choices() -> Vec<HandChoice> {
    let font = |face: Face, about: &str| {
        let here = face.here();
        HandChoice {
            slug: face.slug(),
            title: if face == Face::ZhiMang { ta!("hand-default", name = face_title(face)) } else { face_title(face).to_string() },
            about: match here {
                Here::Yes => about,
                Here::NotBroughtIn => t("hand-not-here"),
                Here::Damaged => t("hand-damaged"),
            }
            .to_string(),
            here: here == Here::Yes,
            local: face.local().is_some(),
            tucked: face.local().is_some() && here == Here::NotBroughtIn,
        }
    };
    let mut out = vec![
        font(Face::ZhiMang, t("hand-about-zhimang")),
        font(Face::Yozai, t("hand-about-yozai")),
        font(Face::WenKai, t("hand-about-wenkai")),
        font(Face::MarkerGothic, t("hand-about-marker")),
        HandChoice { slug: "shouji", title: t("chinese-hand-shouji").to_string(), about: t("hand-about-shouji").to_string(), here: true, local: false, tucked: false },
        HandChoice { slug: "standard", title: t("chinese-hand-standard").to_string(), about: t("hand-about-standard").to_string(), here: true, local: false, tucked: false },
    ];
    out.extend(Face::chinese().filter(|f| f.local().is_some()).map(|f| font(f, t("hand-about-local"))));
    out
}

/// The Latin hands: the board's own letters, as until one is chosen, then the fonts.
pub(super) fn latin_choices() -> Vec<HandChoice> {
    let font = |face: Face| HandChoice { slug: face.slug(), title: face.name().to_string(), about: String::new(), here: true, local: false, tucked: false };
    vec![
        HandChoice { slug: "strokes", title: t("latin-hand-strokes").to_string(), about: String::new(), here: true, local: false, tucked: false },
        font(Face::Kalam),
        font(Face::PatrickHand),
    ]
}

/// How the board is written, as `saved` has it. A hand not known (from a later version) writes as the default; a
/// Latin font not known, as the board's own letters.
pub(super) fn writing_of(saved: &Settings) -> Writing {
    let chinese = match saved.chinese_hand.as_str() {
        "standard" => Hand::Standard,
        "shouji" => Hand::Shouji,
        slug => Hand::Font(Face::from_slug(slug).filter(|f| !f.latin()).unwrap_or(Face::ZhiMang)),
    };
    let latin = Face::from_slug(&saved.latin_hand).filter(|f| f.latin());
    Writing { chinese, latin, mono: saved.board_mono }
}

/// `writing` as it can be written on this device: a font from the device that cannot be read here (not brought in,
/// or its copy damaged) writes in the default, 志莽行书, its choice kept as saved. Asked only at startup and when a
/// choice is applied (`write_again`), never as the window draws: the font is read once then, and what is drawn from
/// `hanzi` (the Settings sample, sharing, the presenter, the meetings' pictures, the scenes) knows it by this, so a
/// font brought in again is written everywhere.
pub(super) fn effective(writing: Writing) -> Writing {
    match writing.chinese {
        Hand::Font(face) if face.local().is_some() && alcyo_board::hands::font(face).is_none() => Writing { chinese: Hand::Font(Face::ZhiMang), ..writing },
        _ => writing,
    }
}

/// The license of the hand saved as `slug`, with the font's name, for those that come with the app: none for the
/// standard strokes, which need none shown, nor for a font from the device, whose license is its own.
pub(super) fn hand_license(slug: &str) -> Option<(&'static str, &'static str)> {
    let text = match Face::from_slug(slug) {
        Some(Face::ZhiMang) => include_str!("../../../assets/licenses/hand-zhimangxing-OFL.txt"),
        Some(Face::Yozai) => include_str!("../../../assets/licenses/hand-yozai-OFL.txt"),
        Some(Face::WenKai) => include_str!("../../../assets/licenses/hand-lxgw-wenkai-OFL.txt"),
        Some(Face::MarkerGothic) => include_str!("../../../assets/licenses/hand-lxgw-marker-gothic-OFL.txt"),
        Some(Face::Kalam) => include_str!("../../../assets/licenses/hand-kalam-OFL.txt"),
        Some(Face::PatrickHand) => include_str!("../../../assets/licenses/hand-patrick-hand-OFL.txt"),
        Some(_) => return None,
        None if slug == "shouji" => return Some((t("chinese-hand-shouji"), SHOUJI_LICENSE)),
        None => return None,
    };
    Some((Face::from_slug(slug).map_or("", face_title), text))
}

impl Workbench {
    /// Write Chinese in this hand from now on (`slug` as [`chinese_choices`] has it). A font from the device not
    /// brought in yet, or whose copy is damaged, is not chosen: the picker opens to bring it in, and it is chosen once
    /// it is. What is on the
    /// board is written again at once; the meetings' pictures, exports and sharing take their strokes from `hanzi`,
    /// so they follow. No meeting's file changes.
    pub(super) fn choose_hand(&mut self, slug: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        if Face::from_slug(slug).is_some_and(|f| f.local().is_some() && !f.available()) {
            self.import_hand(window, cx);
            return;
        }
        if self.form.saved.chinese_hand != slug {
            self.form.saved.chinese_hand = slug.to_string();
            self.form.hand_license = false;
            // What the last import said is about another hand now.
            self.form.hand_note = None;
            self.write_again(cx);
        }
    }

    /// Write English and other Latin letters in this font from now on, or the board's own ("strokes").
    pub(super) fn choose_latin(&mut self, slug: &'static str, cx: &mut Context<Self>) {
        if self.form.saved.latin_hand != slug {
            self.form.saved.latin_hand = slug.to_string();
            self.write_again(cx);
        }
    }

    /// Bring in one of the fonts that can only come from the device's own files: the file chosen is known by its
    /// length and digest, copied into the app's own folder, and the font it is chosen. Asked again while one is being
    /// brought in, nothing more happens.
    pub(super) fn import_hand(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if self.form.hand_importing {
            return;
        }
        self.form.hand_importing = true;
        self.form.hand_note = None;
        let answer = cx.prompt_for_paths(gpui_kit::PathPromptOptions { files: true, directories: false, multiple: false, prompt: None });
        cx.spawn(async move |this, cx| {
            let picked = match answer.await {
                Ok(Ok(Some(paths))) => paths.into_iter().next(),
                _ => None,
            };
            let Some(picked) = picked else {
                let _ = this.update(cx, |this, cx| {
                    this.form.hand_importing = false;
                    cx.notify();
                });
                return;
            };
            // On the iPad the picker's copy is brought into the app first, then let go of once read.
            let Ok(Some(path)) = this.update(cx, |this, _| this.take_in(&[picked]).into_iter().next()) else {
                let _ = this.update(cx, |this, cx| {
                    this.form.hand_importing = false;
                    cx.notify();
                });
                return;
            };
            let kept = path.clone();
            let brought = cx.background_executor().spawn(async move { alcyo_board::hands::bring_in(&kept) }).await;
            crate::incoming::release(&path);
            let _ = this.update(cx, |this, cx| {
                this.form.hand_importing = false;
                match brought {
                    Ok(face) => {
                        this.form.hand_note = Some(ta!("hand-imported", name = face.name()));
                        this.form.saved.chinese_hand = face.slug().to_string();
                        this.form.hand_license = false;
                        this.write_again(cx);
                    }
                    Err(NotBroughtIn::Unknown) => this.form.hand_note = Some(t("hand-import-unknown").to_string()),
                    Err(NotBroughtIn::Failed(error)) => this.form.hand_note = Some(ta!("hand-import-failed", error = error)),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// A line to open the chosen hand's license, and the license under it while it is open, in Settings on the
    /// computer and the iPad, each its own `id`; nothing for a hand that has none to show.
    pub(super) fn hand_license_view(&self, id: &'static str, cx: &mut Context<Self>) -> Option<gpui_kit::Div> {
        let (name, text) = hand_license(&self.form.saved.chinese_hand)?;
        let open = self.form.hand_license;
        Some(
            div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .child(
                    div()
                        .id(id)
                        .min_h(px(44.))
                        .flex()
                        .items_center()
                        .cursor_pointer()
                        .text_size(px(12.5))
                        .text_color(rgb(pal().muted))
                        .hover(|d| d.underline())
                        .child(if open { t("hand-license-hide").to_string() } else { ta!("hand-license-show", name = name) })
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.form.hand_license = !this.form.hand_license;
                            cx.notify();
                        })),
                )
                .when(open, |d| d.child(div().text_size(px(11.5)).line_height(gpui_kit::relative(1.4)).text_color(rgb(pal().muted)).child(text))),
        )
    }

    /// Bringing in a font from the device: the line that does it, what it is for, and how the last one went.
    pub(super) fn hand_import_view(&self, id: &'static str, cx: &mut Context<Self>) -> gpui_kit::Div {
        div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(
                div()
                    .id(id)
                    .min_h(px(44.))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .cursor_pointer()
                    .text_size(px(13.))
                    .text_color(rgb(pal().accent))
                    .hover(|d| d.underline())
                    .child(icon("import").size(px(13.)))
                    .child(if self.form.hand_importing { t("hand-importing") } else { t("hand-import") }.to_string())
                    .on_click(cx.listener(|this, _, window, cx| this.import_hand(window, cx))),
            )
            .child(div().text_size(px(12.)).line_height(gpui_kit::relative(1.4)).text_color(rgb(pal().faint)).child(t("hand-import-hint")))
            .when_some(self.form.hand_note.clone(), |d, note| d.child(div().text_size(px(12.)).text_color(rgb(pal().muted)).child(note)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn saved(chinese: &str, latin: &str) -> Settings {
        Settings { chinese_hand: chinese.into(), latin_hand: latin.into(), ..Settings::default() }
    }

    /// A font from the device that is not here writes in the default, the rest of the writing as chosen, while the
    /// choice itself stays saved; every other hand is written as chosen.
    #[test]
    fn a_device_font_not_here_writes_in_the_default_and_stays_chosen() {
        let chosen = saved("liguofu", "kalam");
        let asked = writing_of(&chosen);
        assert_eq!(asked.chinese, Hand::Font(Face::LiGuofu));
        assert_eq!(effective(asked), Writing { chinese: Hand::Font(Face::ZhiMang), ..asked });
        assert_eq!((chosen.chinese_hand.as_str(), effective(asked).latin), ("liguofu", Some(Face::Kalam)));
        for slug in ["zhimang", "yozai", "shouji", "standard"] {
            let w = writing_of(&saved(slug, "strokes"));
            assert_eq!(effective(w), w, "{slug}");
        }
    }

    /// Each choice offered writes as it says, a hand chosen before fonts (Standard, Shouji) is kept, and one this
    /// version does not know writes in the default rather than failing; English stays the board's own unless a Latin
    /// font is chosen, and a Chinese font never writes English.
    #[test]
    fn a_saved_hand_writes_as_chosen_and_an_unknown_one_as_the_default() {
        let choices = chinese_choices();
        assert_eq!(choices.iter().filter(|c| c.local).count(), 5);
        assert!(choices.iter().take(6).all(|c| !c.local && c.here), "the six that are always here come first, the sample under them");
        assert_eq!(writing_of(&Settings::default()).chinese, Hand::Font(Face::ZhiMang));
        assert_eq!(writing_of(&Settings::default()).latin, None);
        assert_eq!(writing_of(&saved("standard", "strokes")).chinese, Hand::Standard);
        assert_eq!(writing_of(&saved("shouji", "strokes")).chinese, Hand::Shouji);
        assert_eq!(writing_of(&saved("from-a-later-version", "strokes")).chinese, Hand::Font(Face::ZhiMang));
        assert_eq!(writing_of(&saved("kalam", "strokes")).chinese, Hand::Font(Face::ZhiMang));
        assert_eq!(writing_of(&saved("zhimang", "patrick")).latin, Some(Face::PatrickHand));
        assert_eq!(writing_of(&saved("zhimang", "wenkai")).latin, None);
        for choice in chinese_choices() {
            let w = writing_of(&saved(choice.slug, "strokes"));
            match choice.slug {
                "standard" => assert_eq!(w.chinese, Hand::Standard),
                "shouji" => assert_eq!(w.chinese, Hand::Shouji),
                slug => assert_eq!(w.chinese, Hand::Font(Face::from_slug(slug).unwrap())),
            }
            assert!(!choice.title.is_empty() && !choice.about.is_empty(), "{}", choice.slug);
        }
        for choice in latin_choices() {
            assert_eq!(writing_of(&saved("zhimang", choice.slug)).latin, Face::from_slug(choice.slug));
        }
    }

    /// A font built in is named in Chinese in Chinese, and in Latin letters in every other language; the saved choice
    /// is the same slug whatever it is called. Chinese, Japanese and Korean put their scripts first, the rest letters
    /// and numbers. A font from the device not brought in is tucked away, with its name kept for where it is
    /// brought in.
    #[test]
    fn the_hands_are_named_and_ordered_for_the_interface_language() {
        let built_in = |code: &str| [Face::ZhiMang, Face::Yozai, Face::WenKai, Face::MarkerGothic].map(|f| face_title_in(f, code));
        assert_eq!(built_in("zh-Hans"), ["志莽行书", "悠哉手写体", "霞鹜文楷", "霞鹜漫黑"]);
        assert_eq!(built_in("zh-Hant"), ["志莽行書", "悠哉手寫體", "霞鶩文楷", "霞鶩漫黑"]);
        for &(code, _) in crate::i18n::LANGUAGES.iter().filter(|(c, _)| !c.starts_with("zh")) {
            assert_eq!(built_in(code), ["Zhi Mang Xing", "Yozai", "LXGW WenKai", "LXGW Marker Gothic"], "{code}");
            assert_eq!(east_asian_first_in(code), code == "ja" || code == "ko", "{code}");
        }
        assert!(east_asian_first_in("zh-Hans") && east_asian_first_in("zh-Hant"));
        for code in ["zh-Hans", "en", "ja"] {
            assert_eq!(face_title_in(Face::LiGuofu, code), "李国夫手写体", "a font from the device by its own name");
            assert_eq!(face_title_in(Face::Kalam, code), "Kalam");
        }
        for c in chinese_choices() {
            let face = Face::from_slug(c.slug);
            assert_eq!(c.tucked, face.is_some_and(|f| f.local().is_some() && f.here() == Here::NotBroughtIn), "{}", c.slug);
            assert!(!c.tucked || (c.local && !c.here), "{}", c.slug);
        }
    }

    /// Every hand built in shows its license; the standard strokes and a font from the device show none.
    #[test]
    fn a_hand_that_comes_with_the_app_shows_its_license() {
        for slug in ["zhimang", "yozai", "wenkai", "marker", "shouji"] {
            let (_, text) = hand_license(slug).unwrap_or_else(|| panic!("{slug}"));
            assert!(text.contains("SIL Open Font License"), "{slug}");
        }
        for slug in ["standard", "liguofu", "yunyan"] {
            assert!(hand_license(slug).is_none(), "{slug}");
        }
    }
}
