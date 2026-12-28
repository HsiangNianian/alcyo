//! Sizes, sources and terms of the models (#446), where they are downloaded or chosen: one line, closed until
//! tapped, that opens in place to each model's size, the places it is downloaded from, the terms its weights are
//! stated to be under and its page, and the conversion it comes as, if any, with what that conversion states said as
//! its own. Links open only when tapped. All of it is the catalogues' (`alcyo_models::about`); nothing is fetched.

use super::*;
use alcyo_models::about::{facts_of_model, facts_of_voice, Facts, Terms};
use gpui_kit::{AnyElement, ElementId};

/// A third-party open-source component, font, or dataset credited on the Licenses page.
#[derive(Clone, Copy)]
pub(super) struct ThirdPartyItem {
    pub name: &'static str,
    pub license: &'static str,
    pub url: &'static str,
}

pub(super) const ACKNOWLEDGMENTS: &[&str] = &["Zhifu Gao", "Ruyang Jiang", "Zaining Li"];
pub(super) const SENSE_VOICE_URL: &str = "https://modelscope.cn/models/iic/SenseVoiceSmall";
pub(super) const SENSE_VOICE_LICENSE_URL: &str = "https://github.com/QwenAudio/SenseVoice/blob/main/MODEL_LICENSE.md";

pub(super) const OPEN_SOURCE_SOFTWARE: &[ThirdPartyItem] = &[
    ThirdPartyItem { name: "llama.cpp", license: "MIT", url: "https://github.com/ggml-org/llama.cpp" },
    ThirdPartyItem { name: "sherpa-onnx", license: "Apache-2.0", url: "https://github.com/k2-fsa/sherpa-onnx" },
    ThirdPartyItem { name: "ONNX Runtime", license: "MIT", url: "https://github.com/microsoft/onnxruntime" },
    ThirdPartyItem { name: "PDFium", license: "Apache-2.0 / BSD-3-Clause", url: "https://pdfium.googlesource.com/pdfium/" },
    ThirdPartyItem { name: "GPUI", license: "Apache-2.0", url: "https://github.com/zed-industries/zed" },
    ThirdPartyItem { name: "Phosphor Icons", license: "MIT", url: "https://phosphoricons.com" },
];

pub(super) const FONTS_AND_DATA: &[ThirdPartyItem] = &[
    ThirdPartyItem { name: "Excalifont", license: "SIL OFL 1.1", url: "https://plus.excalidraw.com/excalifont" },
    ThirdPartyItem { name: "LXGW WenKai", license: "SIL OFL 1.1", url: "https://github.com/lxgw/LxgwWenKai" },
    ThirdPartyItem { name: "LXGW Marker Gothic", license: "SIL OFL 1.1", url: "https://github.com/lxgw/LxgwMarkerGothic" },
    ThirdPartyItem { name: "Xiaolai", license: "SIL OFL 1.1", url: "https://github.com/lxgw/kose-font" },
    ThirdPartyItem { name: "Shouji", license: "SIL OFL 1.1", url: "https://github.com/lxgw/LxgwWenKai" },
    ThirdPartyItem { name: "Patrick Hand", license: "SIL OFL 1.1", url: "https://github.com/google/fonts/tree/main/ofl/patrickhand" },
    ThirdPartyItem { name: "Kalam", license: "SIL OFL 1.1", url: "https://github.com/google/fonts/tree/main/ofl/kalam" },
    ThirdPartyItem { name: "Yozai", license: "SIL OFL 1.1", url: "https://github.com/lxgw/yozai-font" },
    ThirdPartyItem { name: "Zhi Mang Xing", license: "SIL OFL 1.1", url: "https://github.com/google/fonts/tree/main/ofl/zhimangxing" },
    ThirdPartyItem { name: "Cascadia Code", license: "SIL OFL 1.1", url: "https://github.com/microsoft/cascadia-code" },
    ThirdPartyItem { name: "Hershey Text", license: "MIT", url: "https://github.com/evil-mad/AxiDraw-Internal" },
    ThirdPartyItem { name: "CMUdict", license: "BSD-2-Clause", url: "https://github.com/cmusphinx/cmudict" },
    ThirdPartyItem { name: "KanjiVG", license: "CC BY-SA 3.0", url: "https://kanjivg.tagaini.net" },
    ThirdPartyItem { name: "KANJIDIC2", license: "CC BY-SA 4.0", url: "https://www.edrdg.org/wiki/KANJIDIC_Project.html" },
];

/// Every speech model, the voice detector among them, and meeting search, which come up where speech is set up.
pub(super) fn speech_facts() -> Vec<Facts> {
    let mut facts = facts_of_voice(&alcyo_models::voice::files());
    facts.extend(facts_of_model(&alcyo_models::embedding()));
    facts
}

/// The board models and their add-ons, as offered for this device.
pub(super) fn board_facts() -> Vec<Facts> {
    let catalog = alcyo_models::catalog();
    let add_ons = catalog.iter().filter_map(|m| alcyo_models::vision_for(&m.file));
    catalog.iter().cloned().chain(add_ons).filter_map(|m| facts_of_model(&m)).collect()
}

/// One model's board model facts, as the iPad's first run offers it.
pub(super) fn one_model_facts(model: &alcyo_models::Model) -> Vec<Facts> {
    facts_of_model(model).into_iter().collect()
}

/// A source's name as said: Alcyo's own mirror by the words the download pages use for it.
fn source_said(name: &str) -> String {
    if name == "Alcyo" {
        t("vp-official").to_string()
    } else {
        name.to_string()
    }
}

impl Workbench {
    /// The line that opens to `facts`, `id` naming it (one open at a time).
    pub(super) fn model_facts(&self, id: &'static str, facts: Vec<Facts>, cx: &mut Context<Self>) -> AnyElement {
        let p = pal();
        let open = self.model_facts_open == Some(id);
        // Fingers on the iPad: rows and links tall enough to tap (44 pt), each link a row of its own, so none covers
        // another.
        let touch = crate::platform::ipad_layout();
        let size = if touch { 13.5 } else { 12.5 };
        let toggle = div()
            .id(id)
            .flex()
            .items_center()
            .gap(px(6.))
            .min_h(px(if touch { 44. } else { 26. }))
            .cursor_pointer()
            .text_size(px(size))
            .text_color(rgb(p.accent))
            .hover(|d| d.opacity(0.75))
            .child(icon(if open { "chevron-down" } else { "chevron-right" }).size(px(13.)))
            .child(t("model-facts"))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.model_facts_open = if open { None } else { Some(id) };
                cx.notify();
            }));
        let link = |key: String, label: String, url: &'static str, cx: &mut Context<Self>| {
            div()
                .id(ElementId::Name(key.into()))
                .flex()
                .items_center()
                .min_h(px(if touch { 44. } else { 20. }))
                .cursor_pointer()
                .text_color(rgb(p.accent))
                .hover(|d| d.opacity(0.72))
                .child(format!("{label} ↗"))
                .on_click(cx.listener(move |_, _, _, cx| cx.open_url(url)))
        };
        let rows: Vec<AnyElement> = if open {
            facts
                .into_iter()
                .enumerate()
                .map(|(i, f)| {
                    let about = f.about;
                    let from = f.sources.iter().map(|s| source_said(s)).collect::<Vec<_>>().join(" · ");
                    let terms = match about.terms {
                        Terms::Stated { name, url } => link(format!("{id}-{i}-terms"), ta!("model-facts-terms", terms = name), url, cx).into_any_element(),
                        Terms::NotStated => div().child(t("model-facts-terms-none")).into_any_element(),
                    };
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .text_size(px(size))
                        .text_color(rgb(p.muted))
                        .child(div().flex().flex_wrap().gap_x(px(8.)).child(div().text_color(rgb(p.text)).child(about.name)).child(div().font_family(theme::MONO).text_color(rgb(p.faint)).child(voice_packs::mb(f.size))))
                        .child(div().child(ta!("vp-from", source = from)))
                        .child(terms)
                        .child(link(format!("{id}-{i}-page"), t("model-facts-page").to_string(), about.page, cx))
                        .when_some(about.conversion, |d, c| {
                            d.child(link(format!("{id}-{i}-conversion"), t("model-facts-converted").to_string(), c.url, cx))
                                .when_some(c.terms, |d, (name, url)| d.child(link(format!("{id}-{i}-conversion-terms"), ta!("model-facts-converted-terms", terms = name), url, cx)))
                        })
                        .into_any_element()
                })
                .collect()
        } else {
            vec![]
        };
        div().flex().flex_col().child(toggle).when(open, |d| d.child(div().flex().flex_col().gap(px(12.)).pl(px(19.)).pb(px(6.)).children(rows))).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    /// What the speech pages list is every speech model and meeting search, each once; the board page, every board
    /// model and its add-on.
    #[test]
    fn the_lists_are_every_model_once() {
        let speech: Vec<&str> = super::speech_facts().iter().map(|f| f.about.name).collect();
        assert_eq!(speech.len(), 8, "{speech:?}");
        assert!(speech.contains(&alcyo_models::about::EMBEDDING_GEMMA.name));
        let mut once = speech.clone();
        once.sort_unstable();
        once.dedup();
        assert_eq!(once.len(), speech.len());
        let board: Vec<&str> = super::board_facts().iter().map(|f| f.about.name).collect();
        assert_eq!(board, [alcyo_models::about::QWEN3_4B.name, alcyo_models::about::QWEN35_4B.name, alcyo_models::about::QWEN35_4B_VISION.name]);
    }
}
