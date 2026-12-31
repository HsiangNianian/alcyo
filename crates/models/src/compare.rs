//! Provenance-backed comparison tables for the board model and speech pickers (#348).
//!
//! Every measured number cites the repository report, dataset, and date it came from. Display strings use Fluent
//! message keys or language-neutral measured values so all 11 interface locales render without hardcoded prose.

use crate::voice::Pack;

/// Where a comparison table's measured figures came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Provenance {
    /// Repository-relative path to the report or source file backing the numbers.
    pub report_path: &'static str,
    /// Dataset, hardware, or suite description.
    pub dataset: &'static str,
    /// Date or period when the measurement was recorded.
    pub measured: &'static str,
}

/// A column's identity and header metadata.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CompareColumn {
    /// Stable identifier: board catalog ID or `"remote"`; speech `"builtin"` or `"apple"`.
    pub id: &'static str,
    /// Display title or Fluent message key (when `title_is_key` is true).
    pub title: &'static str,
    pub title_is_key: bool,
    /// Fluent message key describing the column's role beneath the title.
    pub subtitle_key: &'static str,
    /// Whether this column is the recommended default.
    pub recommended: bool,
}

/// An i18n-friendly cell value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MetricValue {
    /// Language-neutral measured or formatted value (e.g. `"0.735"`, `"705 / 2263 ms"`, `"3464 MiB"`).
    Literal(&'static str),
    /// A Fluent message key translated by the UI.
    Key(&'static str),
    /// A Fluent message key with a single `{ $size }` argument.
    KeySize { key: &'static str, size_bytes: u64 },
    /// A byte count formatted by the UI (`GB` or `MB`).
    SizeBytes(u64),
    /// A measured literal paired with a translated qualifier key.
    Annotated { value: &'static str, note_key: &'static str },
}

/// A single cell in a comparison row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MetricCell {
    pub value: MetricValue,
    /// True when this cell is the strongest option in its row (rendered bold).
    pub best: bool,
}

impl MetricCell {
    pub const fn lit(value: &'static str, best: bool) -> Self {
        Self { value: MetricValue::Literal(value), best }
    }

    pub const fn key(key: &'static str, best: bool) -> Self {
        Self { value: MetricValue::Key(key), best }
    }

    pub const fn key_size(key: &'static str, size_bytes: u64, best: bool) -> Self {
        Self { value: MetricValue::KeySize { key, size_bytes }, best }
    }

    pub const fn size(bytes: u64, best: bool) -> Self {
        Self { value: MetricValue::SizeBytes(bytes), best }
    }

    pub const fn annotated(value: &'static str, note_key: &'static str, best: bool) -> Self {
        Self { value: MetricValue::Annotated { value, note_key }, best }
    }
}

/// A metric row across all columns of a [`Comparison`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MetricRow {
    /// Fluent message key for the row label.
    pub label_key: &'static str,
    /// Optional Fluent message key for a brief caveat/hint beneath the label.
    pub hint_key: Option<&'static str>,
    /// One cell per column, matching [`Comparison::columns`] order.
    pub cells: Vec<MetricCell>,
}

/// A complete comparison table ready for rendering on Desktop or iPad.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Comparison {
    pub columns: Vec<CompareColumn>,
    pub rows: Vec<MetricRow>,
    pub provenance: Vec<Provenance>,
}

/// Normalize a BCP-47 speech language setting (e.g. `"zh-CN"`, `"en-US"`, `"ja-JP"`) to one of `"zh"`, `"en"`, `"ja"`, `"auto"`.
pub fn normalize_speech_lang(lang: &str) -> &'static str {
    let lower = lang.trim().to_ascii_lowercase();
    let primary = lower.split(['-', '_']).next().unwrap_or_default();
    match primary {
        "zh" => "zh",
        "en" => "en",
        "ja" => "ja",
        _ => "auto",
    }
}

/// Exact comparison of the shipped board model candidates and remote BYOK cloud API.
///
/// Sources:
/// - `#306` dev set Item F1 (`0.735` vs `0.609`): documented in `crates/models/src/lib.rs`
/// - Latency `req_ms_p50 / req_ms_p90` & VRAM `vram_mib`: `eval/reports/small-models-2612/generated/embed-headline.csv`
///   rows `A'` (`Qwen3-4B-2507`) and `A` (`Qwen3.5-4B`), RTX 3060 Laptop GPU (6 GB), llama.cpp build 9870
/// - Download & vision add-on sizes: [`crate::catalog()`] and [`crate::vision_for()`]
pub fn board_comparison() -> Comparison {
    let catalog = crate::catalog();
    let rec_id = crate::recommended();
    let qwen3 = catalog.iter().find(|m| m.id == "qwen3-4b-2507").expect("qwen3-4b-2507 in catalog");
    let qwen35 = catalog.iter().find(|m| m.id == "qwen3.5-4b").expect("qwen3.5-4b in catalog");
    let vision_bytes = crate::vision_for(&qwen35.file).map_or(0, |v| v.size);

    Comparison {
        columns: vec![
            CompareColumn {
                id: "qwen3-4b-2507",
                title: "Qwen3-4B",
                title_is_key: false,
                subtitle_key: "cmp-col-qwen3-sub",
                recommended: rec_id == "qwen3-4b-2507",
            },
            CompareColumn {
                id: "qwen3.5-4b",
                title: "Qwen3.5-4B",
                title_is_key: false,
                subtitle_key: "cmp-col-qwen35-sub",
                recommended: rec_id == "qwen3.5-4b",
            },
            CompareColumn {
                id: "remote",
                title: "cmp-col-remote",
                title_is_key: true,
                subtitle_key: "cmp-col-remote-sub",
                recommended: false,
            },
        ],
        rows: vec![
            MetricRow {
                label_key: "cmp-row-board-quality",
                hint_key: Some("cmp-hint-board-quality"),
                cells: vec![
                    MetricCell::lit("0.735", true),
                    MetricCell::lit("0.609", false),
                    MetricCell::key("cmp-val-cloud-tier", false),
                ],
            },
            MetricRow {
                label_key: "cmp-row-latency",
                hint_key: Some("cmp-hint-latency"),
                cells: vec![
                    MetricCell::lit("705 / 2263 ms", false),
                    MetricCell::lit("705 / 1243 ms", true),
                    MetricCell::annotated("~1–2 s", "cmp-note-network", false),
                ],
            },
            MetricRow {
                label_key: "cmp-row-vram",
                hint_key: None,
                cells: vec![
                    MetricCell::lit("3464 MiB", false),
                    MetricCell::lit("3064 MiB", false),
                    MetricCell::key("cmp-val-zero-local", true),
                ],
            },
            MetricRow {
                label_key: "cmp-row-images",
                hint_key: None,
                cells: vec![
                    MetricCell::key("cmp-val-no", false),
                    MetricCell::key_size("cmp-val-yes-addon", vision_bytes, true),
                    MetricCell::key("cmp-val-model-dependent", false),
                ],
            },
            MetricRow {
                label_key: "cmp-row-offline",
                hint_key: None,
                cells: vec![
                    MetricCell::key("cmp-val-offline-full", true),
                    MetricCell::key("cmp-val-offline-full", true),
                    MetricCell::key("cmp-val-online-provider", false),
                ],
            },
            MetricRow {
                label_key: "cmp-row-download",
                hint_key: None,
                cells: vec![
                    MetricCell::size(qwen3.size, false),
                    MetricCell::size(qwen35.size, false),
                    MetricCell::size(0, true),
                ],
            },
        ],
        provenance: vec![
            Provenance {
                report_path: "eval/reports/small-models-2612/generated/embed-headline.csv",
                dataset: "AMI / AliMeeting / AISHELL-4 · RTX 3060 Laptop GPU (llama.cpp 9870)",
                measured: "2026-12",
            },
            Provenance {
                report_path: "crates/models/src/lib.rs",
                dataset: "#306 dev set Item F1",
                measured: "2026",
            },
        ],
    }
}

/// Exact comparison of Alcyo's built-in voice packs vs Apple Speech for `lang` (`"zh"`, `"en"`, `"ja"`, `"auto"`, or BCP-47 tags).
///
/// Sources:
/// - `eval/asr/baseline.md`: `asr-fixtures-v1` (30 samples, VAD on, no denoising)
/// - `eval/asr/long-meetings-2026-11-02.md`: `asr-meetings-v2` (90.14 min, 9 continuous excerpts, VAD on)
/// - `crates/audio/apple/speech.swift`: `SpeechAnalyzer` (macOS/iPadOS 26) / `SFSpeechRecognizer` (`requiresOnDeviceRecognition`, `shouldReportPartialResults = false`)
pub fn speech_comparison(lang: &str) -> Comparison {
    let norm = normalize_speech_lang(lang);
    let (builtin_sub, live_builtin, err_hint, err_builtin, size_bytes, err_prov) = match norm {
        "zh" => (
            "cmp-speech-zh-sub",
            MetricCell::key("cmp-val-yes-zipformer", true),
            Some("cmp-hint-err-zh"),
            MetricCell::annotated("13.95% CER", "cmp-note-diag", true),
            Pack::Zh.size() + Pack::Live.size(),
            Provenance {
                report_path: "eval/asr/long-meetings-2026-11-02.md",
                dataset: "AISHELL-4 · 6,710 chars (ordered diagnostic)",
                measured: "2026-11-02",
            },
        ),
        "en" => (
            "cmp-speech-en-sub",
            MetricCell::key("cmp-val-final-only", false),
            Some("cmp-hint-err-en"),
            MetricCell::lit("13.79% WER", true),
            Pack::En.size(),
            Provenance {
                report_path: "eval/asr/long-meetings-2026-11-02.md",
                dataset: "Earnings-22 · 4 calls / 7,019 words",
                measured: "2026-11-02",
            },
        ),
        "ja" => (
            "cmp-speech-ja-sub",
            MetricCell::key("cmp-val-final-only", false),
            Some("cmp-hint-err-ja"),
            MetricCell::annotated("12.01% CER", "cmp-note-ja-baseline", true),
            Pack::Ja.size(),
            Provenance {
                report_path: "eval/asr/baseline.md",
                dataset: "asr-fixtures-v1 · 558 chars (Reazon aborted on 62 ms residual in v2)",
                measured: "2026-11-01",
            },
        ),
        _ => (
            "cmp-speech-auto-sub",
            MetricCell::key("cmp-val-zh-draft", true),
            Some("cmp-hint-err-auto"),
            MetricCell::annotated("30.19% MER", "cmp-note-zh-en-mix", true),
            Pack::Zh.size(),
            Provenance {
                report_path: "eval/asr/baseline.md",
                dataset: "asr-fixtures-v1 · 53 mixed zh-en units",
                measured: "2026-11-01",
            },
        ),
    };

    let mut provenance = vec![err_prov];
    if norm == "ja" {
        provenance.push(Provenance {
            report_path: "eval/asr/long-meetings-2026-11-02.md",
            dataset: "asr-meetings-v2 · Reazon abort / SenseVoice 26.96% prov.",
            measured: "2026-11-02",
        });
    }
    provenance.push(Provenance {
        report_path: "crates/audio/apple/speech.swift",
        dataset: "SpeechAnalyzer (OS 26) / SFSpeechRecognizer (on-device)",
        measured: "2026",
    });

    Comparison {
        columns: vec![
            CompareColumn {
                id: "builtin",
                title: "cmp-col-builtin-speech",
                title_is_key: true,
                subtitle_key: builtin_sub,
                recommended: true,
            },
            CompareColumn {
                id: "apple",
                title: "cmp-col-apple-speech",
                title_is_key: true,
                subtitle_key: "cmp-speech-apple-sub",
                recommended: false,
            },
        ],
        rows: vec![
            MetricRow {
                label_key: "cmp-row-live-draft",
                hint_key: None,
                cells: vec![live_builtin, MetricCell::key("cmp-val-final-only", false)],
            },
            MetricRow {
                label_key: "cmp-row-error-rate",
                hint_key: err_hint,
                cells: vec![err_builtin, MetricCell::key("cmp-val-not-benched", false)],
            },
            MetricRow {
                label_key: "cmp-row-glossary",
                hint_key: Some("cmp-hint-glossary"),
                cells: vec![
                    MetricCell::key("cmp-val-glossary-post", false),
                    MetricCell::key("cmp-val-glossary-post", false),
                ],
            },
            MetricRow {
                label_key: "cmp-row-download",
                hint_key: None,
                cells: vec![MetricCell::size(size_bytes, false), MetricCell::size(0, true)],
            },
            MetricRow {
                label_key: "cmp-row-offline",
                hint_key: Some("cmp-hint-apple-offline"),
                cells: vec![
                    MetricCell::key("cmp-val-offline-full", true),
                    MetricCell::key("cmp-val-offline-os", false),
                ],
            },
        ],
        provenance,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn repo_root() -> &'static Path {
        // CARGO_MANIFEST_DIR is `<repo>/crates/models`.
        Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().parent().unwrap()
    }

    #[test]
    fn every_provenance_report_path_exists_in_repo() {
        let root = repo_root();
        let mut tables = vec![board_comparison()];
        for lang in ["zh", "en", "ja", "auto"] {
            tables.push(speech_comparison(lang));
        }
        for table in tables {
            assert!(!table.provenance.is_empty());
            for prov in table.provenance {
                let path = root.join(prov.report_path);
                assert!(path.is_file(), "missing provenance file: {}", path.display());
            }
        }
    }

    #[test]
    fn recommended_board_candidate_matches_catalog_recommended() {
        let table = board_comparison();
        let recommended: Vec<&str> = table.columns.iter().filter(|c| c.recommended).map(|c| c.id).collect();
        assert_eq!(recommended, vec![crate::recommended()]);
        assert_eq!(table.columns.len(), 3);
        for row in &table.rows {
            assert_eq!(row.cells.len(), table.columns.len(), "row {}", row.label_key);
        }
    }

    #[test]
    fn board_comparison_uses_exact_catalog_and_headline_figures() {
        let table = board_comparison();
        let quality = table.rows.iter().find(|r| r.label_key == "cmp-row-board-quality").unwrap();
        assert_eq!(quality.cells[0], MetricCell::lit("0.735", true));
        assert_eq!(quality.cells[1], MetricCell::lit("0.609", false));
        let latency = table.rows.iter().find(|r| r.label_key == "cmp-row-latency").unwrap();
        assert_eq!(latency.cells[0], MetricCell::lit("705 / 2263 ms", false));
        assert_eq!(latency.cells[1], MetricCell::lit("705 / 1243 ms", true));
        let vram = table.rows.iter().find(|r| r.label_key == "cmp-row-vram").unwrap();
        assert_eq!(vram.cells[0], MetricCell::lit("3464 MiB", false));
        assert_eq!(vram.cells[1], MetricCell::lit("3064 MiB", false));
        let download = table.rows.iter().find(|r| r.label_key == "cmp-row-download").unwrap();
        assert_eq!(download.cells[0], MetricCell::size(2_497_281_120, false));
        assert_eq!(download.cells[1], MetricCell::size(2_740_937_888, false));
        assert_eq!(download.cells[2], MetricCell::size(0, true));
    }

    #[test]
    fn speech_comparison_covers_all_languages_with_best_flags() {
        for (input, expected_err) in [
            ("zh", "13.95% CER"),
            ("zh-CN", "13.95% CER"),
            ("en", "13.79% WER"),
            ("en-US", "13.79% WER"),
            ("ja", "12.01% CER"),
            ("ja-JP", "12.01% CER"),
            ("auto", "30.19% MER"),
        ] {
            let table = speech_comparison(input);
            assert_eq!(table.columns.len(), 2, "{input}");
            assert!(table.columns[0].recommended && !table.columns[1].recommended, "{input}");
            for row in &table.rows {
                assert_eq!(row.cells.len(), 2, "{input}: {}", row.label_key);
            }
            let err_row = table.rows.iter().find(|r| r.label_key == "cmp-row-error-rate").unwrap();
            assert!(err_row.cells[0].best, "{input}: built-in error rate should be marked best");
            assert!(!err_row.cells[1].best, "{input}: unbenchmarked apple cell must not be best");
            match err_row.cells[0].value {
                MetricValue::Literal(v) | MetricValue::Annotated { value: v, .. } => assert_eq!(v, expected_err, "{input}"),
                other => panic!("{input}: unexpected error value {other:?}"),
            }
            let offline_row = table.rows.iter().find(|r| r.label_key == "cmp-row-offline").unwrap();
            assert!(offline_row.cells[0].best && !offline_row.cells[1].best, "{input}");
            let download_row = table.rows.iter().find(|r| r.label_key == "cmp-row-download").unwrap();
            assert!(!download_row.cells[0].best && download_row.cells[1].best, "{input}");
        }
    }

    #[test]
    fn normalize_speech_lang_maps_bcp47_codes() {
        assert_eq!(normalize_speech_lang("zh-Hans"), "zh");
        assert_eq!(normalize_speech_lang("zh-CN"), "zh");
        assert_eq!(normalize_speech_lang("en-US"), "en");
        assert_eq!(normalize_speech_lang("ja_JP"), "ja");
        assert_eq!(normalize_speech_lang("auto"), "auto");
        assert_eq!(normalize_speech_lang("fr-FR"), "auto");
    }
}
