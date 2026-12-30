//! Derives the board's fixed [`Writing`] flags from settings.
//! All handwriting fonts are fixed and built in:
//! - Chinese: 平方长安体
//! - Latin & Cyrillic (including Russian): Caveat
//! - Japanese (kana always; kanji when Japanese UI or speech language is active): Zen Kurenaido
//! - Korean: Hi Melody

use alcyo_agent::settings::Settings;
use alcyo_board::glyphs::Writing;

/// Compute the board's [`Writing`] flags from `saved`.
pub(super) fn writing_of(saved: &Settings) -> Writing {
    let japanese = saved.interface_language.starts_with("ja") || saved.speech_language.starts_with("ja");
    Writing { japanese, mono: saved.board_mono }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writing_follows_japanese_language_and_mono_mode() {
        assert_eq!(writing_of(&Settings::default()), Writing { japanese: false, mono: true });
        let ja_ui = Settings { interface_language: "ja".into(), board_mono: false, ..Settings::default() };
        assert_eq!(writing_of(&ja_ui), Writing { japanese: true, mono: false });
        let ja_speech = Settings { speech_language: "ja-JP".into(), board_mono: true, ..Settings::default() };
        assert_eq!(writing_of(&ja_speech), Writing { japanese: true, mono: true });
        let ru = Settings { interface_language: "ru".into(), speech_language: "ru-RU".into(), ..Settings::default() };
        assert_eq!(writing_of(&ru), Writing { japanese: false, mono: true });
    }
}
