//! Hex-style model picker comparison tables for Board Models and Speech Recognition (#348).
//!
//! Renders structured, provenance-backed tables from `alcyo_models::compare` on both Desktop and iPad
//! (`platform::ipad_layout()`), with 44 pt touch targets on iPad, horizontal scroll on narrow panes,
//! a subtle accent column tint + `Recommended` pill on the recommended choice, bold `best` cells,
//! live footer action buttons wired to existing handlers, and a muted provenance footer.

use super::*;
use alcyo_models::compare::{board_comparison, speech_comparison, CompareColumn, Comparison, MetricCell, MetricValue, Provenance};
use alcyo_models::voice::Pack;
use gpui_kit::{AnyElement, ElementId, FontWeight, Hsla};

/// Subtle accent fill for the recommended column tint and pill badge.
fn col_tint(strength: f32) -> Hsla {
    let mut c: Hsla = rgb(pal().accent).into();
    c.a = if theme::is_dark() { strength * 1.9 } else { strength };
    c
}

/// Format a byte count compactly for table cells and download buttons (`0 MB`, `407 MB`, `2.5 GB`).
pub(super) fn format_bytes(bytes: u64) -> String {
    if bytes == 0 {
        "0 MB".to_string()
    } else if bytes >= 1_000_000_000 {
        format!("{:.1} GB", bytes as f64 / 1e9)
    } else {
        format!("{} MB", ((bytes as f64 / 1e6).round() as u64).max(1))
    }
}

/// Render a [`MetricValue`] using Fluent messages for the current locale.
fn value_text(value: MetricValue) -> String {
    match value {
        MetricValue::Literal(s) => s.to_string(),
        MetricValue::Key(k) => t(k).to_string(),
        MetricValue::KeySize { key, size_bytes } => {
            let size = format_bytes(size_bytes);
            ta!(key, size = size)
        }
        MetricValue::SizeBytes(bytes) => format_bytes(bytes),
        MetricValue::Annotated { value, note_key } => format!("{value} · {}", t(note_key)),
    }
}

fn col_title(col: &CompareColumn) -> String {
    if col.title_is_key { t(col.title).to_string() } else { col.title.to_string() }
}

/// Action button or live status element in a table column's footer cell.
fn action_pill(id: ElementId, label: String, primary: bool, touch: bool, icon_name: Option<&'static str>) -> gpui_kit::Stateful<gpui_kit::Div> {
    let p = pal();
    let h = if touch { 44. } else { 30. };
    let r = if touch { 12. } else { 6. };
    let text_sz = if touch { 13. } else { 12. };
    let (bg, fg, border): (Hsla, u32, Option<u32>) = if primary {
        (rgb(p.accent).into(), 0xff_ff_ff, None)
    } else {
        (rgb(if touch { p.surface } else { p.raised }).into(), p.text, Some(p.line))
    };
    div()
        .id(id)
        .w_full()
        .min_h(px(h))
        .px(px(if touch { 12. } else { 10. }))
        .rounded(px(r))
        .bg(bg)
        .when_some(border, |d, color| d.border_1().border_color(rgb(color)))
        .flex()
        .items_center()
        .justify_center()
        .gap(px(5.))
        .cursor_pointer()
        .text_size(px(text_sz))
        .font_weight(FontWeight::MEDIUM)
        .text_color(rgb(fg))
        .hover(|d| d.opacity(0.84))
        .active(|d| d.opacity(0.70))
        .when_some(icon_name, |d, name| d.child(icon(name).size(px(if touch { 14. } else { 12. }))))
        .child(div().whitespace_nowrap().overflow_hidden().text_ellipsis().child(label))
}

fn in_use_badge(touch: bool) -> AnyElement {
    let p = pal();
    div()
        .w_full()
        .min_h(px(if touch { 44. } else { 30. }))
        .px(px(10.))
        .rounded(px(if touch { 12. } else { 6. }))
        .bg(col_tint(0.11))
        .flex()
        .items_center()
        .justify_center()
        .gap(px(5.))
        .text_size(px(if touch { 13. } else { 12. }))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(p.accent))
        .child(icon("ipad/check").size(px(if touch { 15. } else { 13. })))
        .child(t("in-use"))
        .into_any_element()
}

fn muted_status(text: String, touch: bool) -> AnyElement {
    div()
        .w_full()
        .min_h(px(if touch { 44. } else { 30. }))
        .px(px(8.))
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(if touch { 12.5 } else { 11.5 }))
        .text_color(rgb(pal().faint))
        .child(text)
        .into_any_element()
}

fn progress_cell(fraction: f32, touch: bool) -> AnyElement {
    let p = pal();
    let clamped = fraction.clamp(0.0, 1.0);
    let pct = (clamped * 100.0).round() as u32;
    div()
        .w_full()
        .min_h(px(if touch { 44. } else { 30. }))
        .px(px(6.))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(4.))
        .child(div().font_family(theme::MONO).text_size(px(11.)).font_weight(FontWeight::SEMIBOLD).text_color(rgb(p.accent)).child(format!("{pct}%")))
        .child(
            div()
                .w_full()
                .h(px(4.))
                .rounded(px(2.))
                .bg(rgb(p.track))
                .overflow_hidden()
                .child(div().h_full().rounded(px(2.)).bg(rgb(p.accent)).w(gpui_kit::relative(clamped))),
        )
        .into_any_element()
}

fn provenance_footer(provenance: &[Provenance], touch: bool) -> AnyElement {
    let p = pal();
    let lines = provenance.iter().map(|prov| {
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_x(px(6.))
            .gap_y(px(2.))
            .text_size(px(if touch { 11.5 } else { 11. }))
            .line_height(gpui_kit::relative(1.35))
            .text_color(rgb(p.faint))
            .child(prov.dataset)
            .child("·")
            .child(div().font_family(theme::MONO).child(prov.report_path))
            .child("·")
            .child(div().font_family(theme::MONO).child(prov.measured))
    });
    div()
        .flex()
        .flex_col()
        .gap(px(3.))
        .px(px(4.))
        .pt(px(2.))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.))
                .children(lines),
        )
        .into_any_element()
}

fn render_table(
    scroll_id: &'static str,
    title_key: &'static str,
    comparison: &Comparison,
    footers: Vec<AnyElement>,
    touch: bool,
) -> AnyElement {
    let p = pal();
    let cols = &comparison.columns;
    let label_w = if touch { 150. } else { 148. };
    let col_w = match cols.len() {
        2 => if touch { 176. } else { 172. },
        _ => if touch { 138. } else { 136. },
    };
    let min_w = label_w + col_w * cols.len() as f32;
    let pad_x = if touch { 12. } else { 12. };
    let pad_y = if touch { 11. } else { 9. };
    let surface = rgb(if touch { p.surface } else { p.raised });
    let radius = if touch { 14. } else { 6. };

    // Header row
    let mut header = div()
        .flex()
        .items_stretch()
        .bg(rgb(if touch { p.surface } else { p.chrome }))
        .child(
            div()
                .w(px(label_w))
                .flex_none()
                .px(px(pad_x))
                .py(px(pad_y))
                .flex()
                .items_end()
                .font_family(theme::MONO)
                .text_size(px(10.5))
                .text_color(rgb(p.faint))
                .child(t("cmp-provenance-label").to_uppercase()),
        );
    for col in cols {
        let cell = div()
            .flex_1()
            .min_w(px(col_w))
            .px(px(pad_x))
            .py(px(pad_y))
            .border_l_1()
            .border_color(rgb(p.line))
            .when(col.recommended, |d| d.bg(col_tint(0.065)))
            .flex()
            .flex_col()
            .justify_end()
            .gap(px(4.))
            .when(col.recommended, |d| {
                d.child(
                    div()
                        .flex()
                        .child(
                            div()
                                .px(px(6.))
                                .py(px(2.))
                                .rounded(px(5.))
                                .bg(col_tint(0.14))
                                .text_size(px(10.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(p.accent))
                                .child(t("recommended-2")),
                        ),
                )
            })
            .child(div().text_size(px(if touch { 13.5 } else { 13. })).font_weight(FontWeight::SEMIBOLD).text_color(rgb(p.text)).child(col_title(col)))
            .child(div().text_size(px(11.)).line_height(gpui_kit::relative(1.25)).text_color(rgb(p.muted)).child(t(col.subtitle_key)));
        header = header.child(cell);
    }

    // Metric rows
    let rows = comparison.rows.iter().map(|row| {
        let mut r = div()
            .flex()
            .items_stretch()
            .border_t_1()
            .border_color(rgb(p.line))
            .child(
                div()
                    .w(px(label_w))
                    .flex_none()
                    .px(px(pad_x))
                    .py(px(pad_y))
                    .flex()
                    .flex_col()
                    .justify_center()
                    .gap(px(2.))
                    .child(div().text_size(px(if touch { 12.5 } else { 12. })).font_weight(FontWeight::MEDIUM).text_color(rgb(p.text)).child(t(row.label_key)))
                    .when_some(row.hint_key, |d, hint| {
                        d.child(div().text_size(px(10.5)).line_height(gpui_kit::relative(1.25)).text_color(rgb(p.faint)).child(t(hint)))
                    }),
            );
        for (col, MetricCell { value, best }) in cols.iter().zip(row.cells.iter().copied()) {
            let txt = value_text(value);
            r = r.child(
                div()
                    .flex_1()
                    .min_w(px(col_w))
                    .px(px(pad_x))
                    .py(px(pad_y))
                    .border_l_1()
                    .border_color(rgb(p.line))
                    .when(col.recommended, |d| d.bg(col_tint(0.05)))
                    .flex()
                    .items_center()
                    .text_size(px(if touch { 12.5 } else { 12. }))
                    .line_height(gpui_kit::relative(1.3))
                    .font_weight(if best { FontWeight::BOLD } else { FontWeight::NORMAL })
                    .text_color(rgb(if best { p.text } else { p.muted }))
                    .child(txt),
            );
        }
        r
    });

    // Footer action row
    let mut footer = div()
        .flex()
        .items_stretch()
        .border_t_1()
        .border_color(rgb(p.line))
        .child(div().w(px(label_w)).flex_none().px(px(pad_x)).py(px(pad_y)));
    for (col, action) in cols.iter().zip(footers) {
        footer = footer.child(
            div()
                .flex_1()
                .min_w(px(col_w))
                .px(px(8.))
                .py(px(if touch { 10. } else { 8. }))
                .border_l_1()
                .border_color(rgb(p.line))
                .when(col.recommended, |d| d.bg(col_tint(0.065)))
                .flex()
                .items_center()
                .child(action),
        );
    }

    let inner = div()
        .w_full()
        .min_w(px(min_w))
        .flex()
        .flex_col()
        .child(header)
        .children(rows)
        .child(footer);

    div()
        .flex()
        .flex_col()
        .gap(px(6.))
        .when(!touch, |d| d.pt_5())
        .child(
            div()
                .px(px(4.))
                .font_family(theme::MONO)
                .text_size(px(11.))
                .text_color(rgb(p.faint))
                .child(t(title_key).to_uppercase()),
        )
        .child(
            div()
                .id(scroll_id)
                .w_full()
                .rounded(px(radius))
                .border_1()
                .border_color(rgb(p.line))
                .bg(surface)
                .overflow_x_scroll()
                .child(inner),
        )
        .child(provenance_footer(&comparison.provenance, touch))
        .into_any_element()
}

/// Which voice packs to download for the currently selected speech language setting.
fn packs_for_comparison(lang: &str) -> Vec<Pack> {
    match alcyo_models::compare::normalize_speech_lang(lang) {
        "zh" => vec![Pack::Zh, Pack::Live],
        "en" => vec![Pack::En],
        "ja" => vec![Pack::Ja],
        _ => vec![Pack::Zh],
    }
}

impl Workbench {
    /// Board model comparison table (`Qwen3-4B`, `Qwen3.5-4B`, `Remote`), wired to live download/select/configure handlers.
    pub(super) fn board_compare_table(&self, id_prefix: &'static str, cx: &mut Context<Self>) -> AnyElement {
        let touch = crate::platform::ipad_layout();
        let table = board_comparison();
        let local_possible = crate::platform::local_models();
        let using_remote = self.form.saved.enabled && self.form.saved.is_complete();
        let current = alcyo_models::current(&self.models);
        let catalog = alcyo_models::catalog();
        let busy = self.download.as_ref().map(|d| (d.id, d.progress.as_ref().map_or(0.0, |p| p.done as f32 / p.total.max(1) as f32)));

        let footers: Vec<AnyElement> = table
            .columns
            .iter()
            .map(|col| {
                if col.id == "remote" {
                    if using_remote {
                        return in_use_badge(touch);
                    }
                    let id = ElementId::Name(format!("{id_prefix}-remote").into());
                    return action_pill(id, t("cmp-btn-configure").to_string(), false, touch, None)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.form.remote = true;
                            cx.notify();
                        }))
                        .into_any_element();
                }

                let Some(model) = catalog.iter().find(|m| m.id == col.id).cloned() else {
                    return muted_status("—".to_string(), touch);
                };
                if !local_possible {
                    return muted_status(t("cmp-btn-unavailable").to_string(), touch);
                }
                let installed = alcyo_models::installed(&model, &self.models);
                let active = !using_remote && current.as_ref().is_some_and(|path| path.ends_with(&model.file));
                if let Some((_, frac)) = busy.filter(|(id, _)| *id == model.id) {
                    return progress_cell(frac, touch);
                }
                if active && self.status == ModelStatus::Failed {
                    let id = ElementId::Name(format!("{id_prefix}-retry-{}", col.id).into());
                    return action_pill(id, t("vp-retry").to_string(), true, touch, None)
                        .on_click(cx.listener(|this, _, _, cx| this.start_model_again(cx)))
                        .into_any_element();
                }
                if active {
                    return in_use_badge(touch);
                }
                if installed {
                    let id = ElementId::Name(format!("{id_prefix}-use-{}", col.id).into());
                    let chosen = model.clone();
                    return action_pill(id, t("use").to_string(), col.recommended, touch, None)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.form.remote = false;
                            this.use_model(&chosen, cx);
                        }))
                        .into_any_element();
                }
                if busy.is_some() {
                    return muted_status("—".to_string(), touch);
                }
                let id = ElementId::Name(format!("{id_prefix}-dl-{}", col.id).into());
                let size_str = format_bytes(model.size);
                let label = if self.download_failed.as_deref() == Some(model.id) {
                    t("vp-retry").to_string()
                } else {
                    ta!("cmp-btn-download-size", size = size_str)
                };
                let fetch = model.clone();
                action_pill(id, label, col.recommended, touch, Some("download"))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.form.remote = false;
                        this.start_download(fetch.clone(), cx);
                    }))
                    .into_any_element()
            })
            .collect();

        render_table(id_prefix, "cmp-board-title", &table, footers, touch)
    }

    /// Speech recognition comparison table for the currently selected language, wired to live switch/download handlers.
    pub(super) fn speech_compare_table(&self, id_prefix: &'static str, cx: &mut Context<Self>) -> AnyElement {
        let touch = crate::platform::ipad_layout();
        let lang = self.form.saved.speech_language.clone();
        let table = speech_comparison(&lang);
        let apple_available = self.speech_helper.is_some() || cfg!(target_os = "ios");
        let system = apple_available && self.form.saved.system_speech;
        let needed = packs_for_comparison(&lang);
        let primary = needed[0];
        let usable = self.packs.usable(primary);
        let downloading = self.packs.state(primary).under_way();

        let footers: Vec<AnyElement> = table
            .columns
            .iter()
            .map(|col| {
                if col.id == "apple" {
                    if !apple_available {
                        return muted_status(t("cmp-btn-unavailable").to_string(), touch);
                    }
                    if system {
                        return in_use_badge(touch);
                    }
                    let id = ElementId::Name(format!("{id_prefix}-apple").into());
                    return action_pill(id, t("cmp-btn-use-apple").to_string(), false, touch, None)
                        .on_click(cx.listener(|this, _, _, cx| this.choose_speech(true, None, cx)))
                        .into_any_element();
                }

                // Built-in Voice Pack column
                if !system && usable {
                    return in_use_badge(touch);
                }
                if downloading {
                    return progress_cell(self.packs.percent() as f32 / 100.0, touch);
                }
                if !usable {
                    let id = ElementId::Name(format!("{id_prefix}-dl-pack").into());
                    let fetch = needed.clone();
                    return action_pill(id, t("cmp-btn-download-pack").to_string(), true, touch, Some("download"))
                        .on_click(cx.listener(move |this, _, _, cx| this.packs_download(&fetch, cx)))
                        .into_any_element();
                }
                let id = ElementId::Name(format!("{id_prefix}-use-builtin").into());
                action_pill(id, t("cmp-btn-use-builtin").to_string(), true, touch, None)
                    .on_click(cx.listener(|this, _, _, cx| this.choose_speech(false, None, cx)))
                    .into_any_element()
            })
            .collect();

        render_table(id_prefix, "cmp-speech-title", &table, footers, touch)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    fn collect_keys(table: &Comparison, title: &'static str) -> BTreeSet<&'static str> {
        let mut keys = BTreeSet::new();
        keys.insert(title);
        keys.insert("recommended-2");
        keys.insert("cmp-provenance-label");
        for col in &table.columns {
            if col.title_is_key {
                keys.insert(col.title);
            }
            keys.insert(col.subtitle_key);
        }
        for row in &table.rows {
            keys.insert(row.label_key);
            if let Some(h) = row.hint_key {
                keys.insert(h);
            }
            for cell in &row.cells {
                match cell.value {
                    MetricValue::Key(k) | MetricValue::KeySize { key: k, .. } | MetricValue::Annotated { note_key: k, .. } => {
                        keys.insert(k);
                    }
                    MetricValue::Literal(_) | MetricValue::SizeBytes(_) => {}
                }
            }
        }
        keys
    }

    #[test]
    fn format_bytes_matches_ui_conventions() {
        assert_eq!(format_bytes(0), "0 MB");
        assert_eq!(format_bytes(2_497_281_120), "2.5 GB");
        assert_eq!(format_bytes(2_740_937_888), "2.7 GB");
        assert_eq!(format_bytes(672_423_616), "672 MB");
        assert_eq!(format_bytes(Pack::Zh.size() + Pack::Live.size()), "407 MB");
        assert_eq!(format_bytes(Pack::En.size()), "663 MB");
        assert_eq!(format_bytes(Pack::Ja.size()), "160 MB");
    }

    #[test]
    fn all_compare_keys_exist_without_duplicates_in_all_locales() {
        let mut keys = collect_keys(&board_comparison(), "cmp-board-title");
        for lang in ["zh", "en", "ja", "auto"] {
            keys.extend(collect_keys(&speech_comparison(lang), "cmp-speech-title"));
        }
        keys.extend([
            "cmp-btn-configure",
            "cmp-btn-download-size",
            "cmp-btn-download-pack",
            "cmp-btn-use-builtin",
            "cmp-btn-use-apple",
            "cmp-btn-unavailable",
        ]);
        let files: [(&str, &str); 11] = [
            ("en", include_str!("../i18n/en.ftl")),
            ("zh-Hans", include_str!("../i18n/zh-Hans.ftl")),
            ("zh-Hant", include_str!("../i18n/zh-Hant.ftl")),
            ("ja", include_str!("../i18n/ja.ftl")),
            ("ko", include_str!("../i18n/ko.ftl")),
            ("es", include_str!("../i18n/es.ftl")),
            ("fr", include_str!("../i18n/fr.ftl")),
            ("de", include_str!("../i18n/de.ftl")),
            ("pt", include_str!("../i18n/pt.ftl")),
            ("ru", include_str!("../i18n/ru.ftl")),
            ("it", include_str!("../i18n/it.ftl")),
        ];
        for (code, src) in files {
            let mut seen = BTreeSet::new();
            for line in src.lines() {
                if let Some((k, v)) = line.split_once(" = ") {
                    let k = k.trim();
                    if k.starts_with("cmp-") {
                        assert!(seen.insert(k), "{code}.ftl has duplicate key {k}");
                        assert!(!v.trim().is_empty(), "{code}.ftl has empty value for {k}");
                    }
                }
            }
            for k in &keys {
                if k.starts_with("cmp-") {
                    assert!(seen.contains(k), "{code}.ftl is missing key {k}");
                }
            }
        }
    }
}
