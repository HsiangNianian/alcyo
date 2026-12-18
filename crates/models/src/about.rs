//! What each model is, where its weights come from and under which terms (#446): shown on demand where models are
//! downloaded or chosen, and listed in docs/models-and-privacy.md. Nothing here is fetched; the links open only when
//! tapped. A model's terms are those its weights are stated to be under, by their own page; a file Alcyo downloads
//! that someone converted (to ONNX, int8) also names that conversion, and what its page states is said of the
//! conversion only, never taken for the weights' terms. Where nothing is stated, nothing is guessed.
//!
//! Each model, its add-ons and every speech file have exactly one entry ([`of_model`], [`of_voice_file`]); the
//! sources, sizes and hashes stay the catalogues' own.

use crate::voice::VoiceFile;
use crate::{Model, Source};

/// The terms a model's weights are stated to be under.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Terms {
    /// Named, with where to read them.
    Stated { name: &'static str, url: &'static str },
    /// Its own page states none.
    NotStated,
}

/// A file converted from the weights by someone else, and what that conversion's own page states, if anything.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Conversion {
    pub url: &'static str,
    pub terms: Option<(&'static str, &'static str)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct About {
    pub name: &'static str,
    /// The weights' own page.
    pub page: &'static str,
    pub terms: Terms,
    pub conversion: Option<Conversion>,
}

const APACHE: &str = "https://www.apache.org/licenses/LICENSE-2.0";

pub static QWEN3_4B: About = About {
    name: "Qwen3-4B (Instruct 2507) · Q4_K_M",
    page: "https://huggingface.co/unsloth/Qwen3-4B-Instruct-2507-GGUF",
    terms: Terms::Stated { name: "Apache-2.0", url: APACHE },
    conversion: None,
};
pub static QWEN35_4B: About = About {
    name: "Qwen3.5-4B · Q4_K_M",
    page: "https://huggingface.co/unsloth/Qwen3.5-4B-GGUF",
    terms: Terms::Stated { name: "Apache-2.0", url: APACHE },
    conversion: None,
};
pub static QWEN35_4B_VISION: About = About {
    name: "Qwen3.5-4B vision add-on · mmproj F16",
    page: "https://huggingface.co/unsloth/Qwen3.5-4B-GGUF",
    terms: Terms::Stated { name: "Apache-2.0", url: APACHE },
    conversion: None,
};
pub static EMBEDDING_GEMMA: About = About {
    name: "EmbeddingGemma 300M · Q8_0",
    page: "https://huggingface.co/ggml-org/embeddinggemma-300M-GGUF",
    terms: Terms::Stated { name: "Gemma Terms of Use", url: "https://ai.google.dev/gemma/terms" },
    conversion: None,
};
pub static SENSE_VOICE: About = About {
    name: "SenseVoiceSmall",
    page: "https://huggingface.co/FunAudioLLM/SenseVoiceSmall",
    terms: Terms::Stated { name: "FunASR Model License 1.1", url: "https://github.com/modelscope/FunASR/blob/main/MODEL_LICENSE" },
    conversion: Some(Conversion { url: "https://huggingface.co/csukuangfj/sherpa-onnx-sense-voice-zh-en-ja-ko-yue-2024-07-17", terms: None }),
};
/// The streaming Chinese zipformer that drafts while someone speaks: the original weights' page states no terms; the
/// sherpa-onnx conversion's card states Apache-2.0 (assets/licenses/streaming-zipformer-zh-NOTICE.txt).
pub static STREAMING_ZIPFORMER_ZH: About = About {
    name: "Streaming Zipformer (Chinese) · int8",
    page: "https://huggingface.co/yuekai/icefall-asr-multi-zh-hans-zipformer-large",
    terms: Terms::NotStated,
    conversion: Some(Conversion { url: "https://huggingface.co/csukuangfj/sherpa-onnx-streaming-zipformer-zh-int8-2025-06-30", terms: Some(("Apache-2.0", APACHE)) }),
};
pub static PARAKEET: About = About {
    name: "Parakeet unified 0.6B (English) · int8",
    page: "https://huggingface.co/nvidia/parakeet-unified-en-0.6b",
    terms: Terms::Stated { name: "NVIDIA Open Model License", url: "https://www.nvidia.com/en-us/agreements/enterprise-software/nvidia-open-model-license/" },
    conversion: Some(Conversion { url: "https://huggingface.co/csukuangfj2/sherpa-onnx-nemo-parakeet-unified-en-0.6b-int8-non-streaming", terms: None }),
};
pub static REAZON_SPEECH: About = About {
    name: "ReazonSpeech K2 v2 (Japanese) · int8",
    page: "https://huggingface.co/reazon-research/reazonspeech-k2-v2",
    terms: Terms::Stated { name: "Apache-2.0", url: APACHE },
    conversion: None,
};
pub static CAMPPLUS: About = About {
    name: "CAM++ speaker embedding (zh/en)",
    page: "https://modelscope.cn/models/iic/speech_campplus_sv_zh_en_16k-common_advanced",
    terms: Terms::Stated { name: "Apache-2.0", url: APACHE },
    conversion: Some(Conversion { url: "https://huggingface.co/csukuangfj/speaker-embedding-models", terms: None }),
};
/// Its terms are kept beside the app too: assets/licenses/nemotron-3-diarization-OpenMDW-1.1.txt.
pub static NEMOTRON_DIARIZATION: About = About {
    name: "Nemotron-3-Diarization · int8",
    page: "https://huggingface.co/nvidia/Nemotron-3-Diarization",
    terms: Terms::Stated { name: "OpenMDW-1.1", url: "https://huggingface.co/nvidia/Nemotron-3-Diarization" },
    conversion: Some(Conversion { url: "https://github.com/HsiangNianian/sherpa-onnx/releases/tag/alcyo-2.0.1-4", terms: None }),
};
pub static SILERO_VAD: About = About {
    name: "Silero VAD v4",
    page: "https://github.com/snakers4/silero-vad",
    terms: Terms::Stated { name: "MIT", url: "https://github.com/snakers4/silero-vad/blob/master/LICENSE" },
    conversion: None,
};

/// A board model, its vision add-on or the meeting search model, by its id.
pub fn of_model(id: &str) -> Option<&'static About> {
    Some(match id {
        "qwen3-4b-2507" => &QWEN3_4B,
        "qwen3.5-4b" => &QWEN35_4B,
        "qwen3.5-4b-vision" => &QWEN35_4B_VISION,
        "embeddinggemma-300m" => &EMBEDDING_GEMMA,
        _ => return None,
    })
}

/// A speech file, by its path in a folder of speech models (`VoiceFile::path`).
pub fn of_voice_file(path: &str) -> Option<&'static About> {
    let under = |folder: &str| path.starts_with(folder);
    Some(match () {
        _ if under("sense-voice/") => &SENSE_VOICE,
        _ if under("draft-zh/") => &STREAMING_ZIPFORMER_ZH,
        _ if under("parakeet-en/") => &PARAKEET,
        _ if under("reazon-ja/") => &REAZON_SPEECH,
        _ if under("speaker/campplus") => &CAMPPLUS,
        _ if under("speaker/nemotron") => &NEMOTRON_DIARIZATION,
        _ if path == "silero_vad.onnx" => &SILERO_VAD,
        _ => return None,
    })
}

/// A model as it is offered: what it is, how much it downloads, and the places it comes from, by name, each once in
/// the order they are tried.
#[derive(Clone, Debug, PartialEq)]
pub struct Facts {
    pub about: &'static About,
    pub size: u64,
    pub sources: Vec<String>,
}

fn names(sources: &[Source]) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for source in sources {
        if !out.contains(&source.name) {
            out.push(source.name.clone());
        }
    }
    out
}

/// A downloadable model's facts, if it has an entry.
pub fn facts_of_model(model: &Model) -> Option<Facts> {
    Some(Facts { about: of_model(model.id)?, size: model.size, sources: names(&model.sources) })
}

/// Speech files' facts, one for each model among them, in their order, its files' sizes added up.
pub fn facts_of_voice(files: &[VoiceFile]) -> Vec<Facts> {
    let mut out: Vec<Facts> = vec![];
    for file in files {
        let Some(about) = of_voice_file(file.path()) else { continue };
        let sources = names(&file.sources());
        match out.iter_mut().find(|f| f.about == about) {
            Some(facts) => {
                facts.size += file.size;
                for source in sources {
                    if !facts.sources.contains(&source) {
                        facts.sources.push(source);
                    }
                }
            }
            None => out.push(Facts { about, size: file.size, sources }),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::voice::{bundled, files, Pack};

    /// Every model, add-on and speech file is described, each by one entry, and every entry is someone's.
    #[test]
    fn every_model_and_speech_file_has_one_entry() {
        let mut models: Vec<Model> = crate::catalog();
        models.extend(crate::catalog().iter().filter_map(|m| crate::vision_for(&m.file)));
        models.push(crate::embedding());
        for model in &models {
            assert!(of_model(model.id).is_some(), "{} has no entry", model.id);
        }
        for file in files() {
            assert!(of_voice_file(file.path()).is_some(), "{} has no entry", file.path());
        }
        let all = [QWEN3_4B, QWEN35_4B, QWEN35_4B_VISION, EMBEDDING_GEMMA, SENSE_VOICE, STREAMING_ZIPFORMER_ZH, PARAKEET, REAZON_SPEECH, CAMPPLUS, NEMOTRON_DIARIZATION, SILERO_VAD];
        for about in &all {
            let used = models.iter().any(|m| of_model(m.id) == Some(about)) || files().iter().any(|f| of_voice_file(f.path()) == Some(about));
            assert!(used, "{} describes nothing", about.name);
            assert!(about.page.starts_with("https://"), "{}", about.name);
            if let Terms::Stated { url, .. } = about.terms {
                assert!(url.starts_with("https://"), "{}", about.name);
            }
        }
    }

    /// A conversion's own terms are never the weights': the zipformer's original states none, whatever its
    /// conversion's card says.
    #[test]
    fn a_conversions_terms_are_not_the_weights() {
        assert_eq!(STREAMING_ZIPFORMER_ZH.terms, Terms::NotStated);
        assert_eq!(STREAMING_ZIPFORMER_ZH.conversion.and_then(|c| c.terms).map(|(name, _)| name), Some("Apache-2.0"));
    }

    /// A pack's facts add up to what it downloads, from its own sources, each once; the speaker pack is two models.
    #[test]
    fn a_packs_facts_add_up_to_its_size() {
        for pack in Pack::ALL {
            let facts = facts_of_voice(&pack.files());
            assert_eq!(facts.iter().map(|f| f.size).sum::<u64>(), pack.size(), "{pack:?}");
            for f in &facts {
                let mut seen = f.sources.clone();
                seen.dedup();
                assert_eq!(seen.len(), f.sources.len());
                assert!(f.sources.iter().any(|s| s == "Alcyo"), "{pack:?}: the mirror first");
            }
        }
        let names: Vec<&str> = facts_of_voice(&Pack::Spk.files()).iter().map(|f| f.about.name).collect();
        assert_eq!(names, [CAMPPLUS.name, NEMOTRON_DIARIZATION.name]);
        assert_eq!(facts_of_voice(&bundled()).iter().map(|f| f.about).collect::<Vec<_>>(), [&SILERO_VAD]);
        let qwen = crate::catalog().into_iter().find(|m| m.id == "qwen3-4b-2507").unwrap();
        let facts = facts_of_model(&qwen).unwrap();
        assert_eq!((facts.size, facts.sources.as_slice()), (qwen.size, &["Alcyo", "ModelScope", "hf-mirror", "Hugging Face"].map(String::from)[..]));
    }
}
