//! The remote model's settings, in `remote.json` in the app's settings folder, except the API key and the
//! proxy password, which are kept apart (see [`crate::secrets`]). The file is private to the user, and the
//! key is never logged.

use anyhow::{Context, Result};
use serde_json::{json, Value};
use std::fs::{self, OpenOptions};
use std::io::Write;
#[cfg(unix)]
use std::os::unix::fs::OpenOptionsExt;
use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub base_url: String,
    pub api_key: String,
    pub model: String,
    /// The API the remote service speaks: "openai" (chat completions) or "anthropic" (Messages). Empty in a file
    /// from before there was a choice, which is OpenAI-compatible (see [`crate::remote::ApiKind::resolve`]).
    pub api: String,
    /// Use the remote model rather than the local one.
    pub enabled: bool,
    /// Tell speakers apart by voice.
    pub diarize: bool,
    /// Saved people's voices are recognised in every meeting, ticked or not.
    pub recognise_people: bool,
    /// Turn to the page being talked about by itself, rather than offering it.
    pub turn_pages: bool,
    /// How names are written: see [`crate::sound::Glossary::parse`].
    pub glossary: String,
    /// Meetings to start from, saved from a board's topics: a name, and the topics.
    pub templates: Vec<(String, Vec<String>)>,
    /// Recognize speech with the system's recognizer, such as Apple's, rather than the bundled models.
    pub system_speech: bool,
    /// The language the system's recognizer listens for: "auto" for the system's own, or a locale like "ja-JP".
    pub speech_language: String,
    /// The interface's language: "auto" to follow the system, or "en" or "zh".
    pub interface_language: String,
    /// The window's look: "auto" to follow the system, or "light" or "dark".
    pub appearance: String,
    /// Where what is heard comes from: "microphone", "computer" (what it plays, the other side of an online
    /// meeting) or "both".
    pub listen: String,
    /// The microphone to listen to, by its id; empty for the system's default.
    pub input: String,
    /// The sound output whose sound is heard, by its id; empty for the system's default.
    pub computer: String,
    /// Search past meetings by what they mean, with a model that comes with the app. On until turned off.
    pub meeting_search: bool,
    /// How messy the board's handwriting is, from 0 (neat) to 1.
    pub messy: f32,
    /// The hand Chinese on the board is written in: "standard" strokes, Shouji's ("shouji", 手记), or a font by its
    /// slug (alcyo_board::hands::Face). 志莽行书 ("zhimang") for a new install and for settings that never chose;
    /// a choice saved before fonts (standard or Shouji) is kept.
    pub chinese_hand: String,
    /// A font English and other Latin letters are written in, by its slug, or "strokes" for the board's own letters,
    /// as until it is chosen.
    pub latin_hand: String,
    /// The board on white paper in black ink: what it writes by itself is black, its highlights are lines under
    /// the words, and what a hand drew keeps its colours. On for a new install; settings from before it keep
    /// the colours they had until it is chosen.
    pub board_mono: bool,
    /// The window's sidebar is put away. It is out until hidden.
    pub sidebar_hidden: bool,
    /// The map of the board is put away. It is out until closed.
    pub minimap_hidden: bool,
    /// Where the map was dragged to: whether it keeps to the board's right edge and to its bottom edge, and
    /// how far it is from those edges. None for where it starts, at the top right.
    pub minimap_at: Option<(bool, bool, f32, f32)>,
    /// The sidebar's groups of meetings folded away, by name: pinned, today, yesterday, earlier.
    pub folded_groups: Vec<String>,
    /// Keyboard shortcuts the user changed, as action and keys: ("map", "mod-shift-m"). The rest keep theirs.
    pub shortcuts: Vec<(String, String)>,
    /// How model downloads and remote models reach the internet: "system" (the system's proxy, if any),
    /// "custom" (through `proxy_url`), or "off" (directly). Nothing on this computer goes through a proxy.
    pub proxy: String,
    pub proxy_url: String,
    /// Keep each meeting's audio on this computer, so its replay and export can have its sound.
    pub keep_audio: bool,
    /// Draw the interface's animations at rest: hover, panels, listening starting.
    pub reduce_motion: bool,
    /// The custom proxy's login, if it asks for one.
    pub proxy_user: String,
    pub proxy_password: String,
    /// On the iPad: the bars step back a few seconds after the last touch while listening.
    pub fade_tools: bool,
    /// On the iPad: the screen does not lock by itself while listening.
    pub keep_screen_on: bool,
    /// On the iPad: only the Pencil marks the board, and fingers pan and zoom.
    pub pencil_only: bool,
    /// On the iPad: the board floats over other apps (Picture in Picture) when Alcyo is left while listening.
    pub float_on_leave: bool,
    /// On the iPad: what a double tap on the Pencil does: "undo", "eraser", "tools" or "off". The eraser and back
    /// unless set otherwise, as in Apple's own apps; whatever is saved is kept, "undo" too.
    pub pencil_double_tap: String,
    /// On the iPad: what squeezing a Pencil Pro does: "tools", "undo", "eraser" or "off".
    pub pencil_squeeze: String,
    /// The first run's introduction has been seen.
    pub onboarded: bool,
    /// Replays play without their sound: the time and the board go on, silent.
    pub replay_muted: bool,
    /// On the iPad: the pen rail's place, its tools' colours, widths and opacities, the saved colours and its
    /// menu's choices, as the interface keeps them (round 9). Kept whole, so it is the interface's to read.
    pub pen: Value,
    /// On the iPad: where the transcript panel and the board's map are, for each orientation and width of window,
    /// and whether the map waits for a zoom (round 9b). Kept whole, as `pen` is.
    pub panels: Value,
    /// The scene packs (#389): the scene new meetings start in, and each pack's terms switched off, the user's own
    /// terms and its speaker count. Kept whole and read by [`crate::scene::Choices`].
    pub scenes: Value,
    /// Left writable study margin beside an imported document page, as a fraction of page width (0.0–1.2).
    pub paper_margin_left: f32,
    /// Right writable study margin beside an imported document page, as a fraction of page width (0.0–1.2).
    pub paper_margin_right: f32,
    /// Paper texture drawn on the writable left/right study margins: "dots", "ruled", or "blank".
    pub paper_margin_pattern: String,
    /// Saved Paper Studio page bookmarks (0-based doc page indices), keyed by document id.
    pub paper_bookmarks: std::collections::BTreeMap<String, Vec<usize>>,
    /// Preferred Paper Studio page tint: "normal", "sepia", or "dim".
    pub paper_tint: String,
    /// Last visited 0-based document page index per document id, for resuming reading.
    pub paper_last_page: std::collections::BTreeMap<String, usize>,
    /// True once the user has opened Settings › Scenes, dismissing the one-time NEW badge.
    pub scenes_seen: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self { base_url: String::new(), api_key: String::new(), model: String::new(), api: String::new(), enabled: false, diarize: true, recognise_people: true, turn_pages: false, glossary: String::new(), templates: vec![], system_speech: false, speech_language: "auto".into(), interface_language: "en".into(), appearance: "auto".into(), listen: "microphone".into(), input: String::new(), computer: String::new(), meeting_search: true, messy: 0.0, chinese_hand: DEFAULT_CHINESE_HAND.into(), latin_hand: "strokes".into(), board_mono: true, sidebar_hidden: false, minimap_hidden: false, minimap_at: None, folded_groups: vec![], shortcuts: vec![], proxy: "system".into(), proxy_url: String::new(), proxy_user: String::new(), proxy_password: String::new(), keep_audio: true, reduce_motion: false, fade_tools: true, keep_screen_on: true, pencil_only: true, float_on_leave: false, pencil_double_tap: "eraser".into(), pencil_squeeze: "tools".into(), onboarded: false, replay_muted: false, pen: Value::Null, panels: Value::Null, scenes: Value::Null, paper_margin_left: 0.15, paper_margin_right: 0.25, paper_margin_pattern: "dots".into(), paper_bookmarks: std::collections::BTreeMap::new(), paper_tint: "normal".into(), paper_last_page: std::collections::BTreeMap::new(), scenes_seen: false }
    }
}

/// The settings folder (`ALCYO_CONFIG`, or the system's place for an app's settings), as a diagnostic bundle reads it.
pub fn config_dir() -> Result<PathBuf> {
    if let Ok(dir) = std::env::var("ALCYO_CONFIG") {
        return Ok(PathBuf::from(dir));
    }
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    let base = PathBuf::from(std::env::var("HOME").context("HOME is not set")?).join("Library/Application Support");
    #[cfg(windows)]
    let base = PathBuf::from(std::env::var("APPDATA").context("APPDATA is not set")?);
    #[cfg(not(any(target_os = "macos", target_os = "ios", windows)))]
    let base = match std::env::var("XDG_CONFIG_HOME") {
        Ok(dir) => PathBuf::from(dir),
        Err(_) => PathBuf::from(std::env::var("HOME").context("HOME is not set")?).join(".config"),
    };
    Ok(base.join("app.alcyo.board"))
}

/// What a Pencil's double tap or squeeze can do.
/// The hand Chinese is written in until another is chosen: 志莽行书, a running hand built into the app.
pub const DEFAULT_CHINESE_HAND: &str = "zhimang";

pub const PENCIL_ACTIONS: [&str; 4] = ["undo", "eraser", "tools", "off"];

/// The names the secrets are kept under.
const API_KEY: &str = "api-key";
const PROXY_PASSWORD: &str = "proxy-password";

impl Settings {
    /// A missing or damaged file means nothing is configured yet.
    pub fn load() -> Self {
        let Ok(dir) = config_dir() else { return Self::default() };
        let mut settings = fs::read_to_string(dir.join("remote.json")).map_or_else(|_| Self::default(), |text| Self::parse(&text));
        // A file written before the secrets moved out still has them in the clear: keep them the new way,
        // and write the file again without them.
        let in_clear = !settings.api_key.is_empty() || !settings.proxy_password.is_empty();
        if !in_clear || settings.save().is_err() {
            settings.api_key = crate::secrets::load(&dir, API_KEY);
            settings.proxy_password = crate::secrets::load(&dir, PROXY_PASSWORD);
        }
        settings
    }

    /// Whether the secrets had to go to the encrypted file, as there is no system keychain.
    pub fn secrets_in_file() -> bool {
        crate::secrets::kept() == crate::secrets::Kept::File
    }

    /// What the system keychain said when it last could not be asked to read or keep a secret, if it has not
    /// answered since.
    pub fn secrets_problem() -> Option<String> {
        crate::secrets::problem()
    }

    /// Read again the secrets that could not be read before, as when iPadOS started the app before the iPad was
    /// unlocked. True when one was found.
    pub fn reload_secrets(&mut self) -> bool {
        let Ok(dir) = config_dir() else { return false };
        let mut found = false;
        for (value, name) in [(&mut self.api_key, API_KEY), (&mut self.proxy_password, PROXY_PASSWORD)] {
            if value.is_empty() {
                *value = crate::secrets::load(&dir, name);
                found |= !value.is_empty();
            }
        }
        found
    }

    fn parse(text: &str) -> Self {
        let v: Value = serde_json::from_str(text).unwrap_or(Value::Null);
        let text = |key: &str| v[key].as_str().unwrap_or_default().to_string();
        Self {
            base_url: text("baseUrl"),
            api_key: text("apiKey"),
            model: text("model"),
            api: v["api"].as_str().filter(|a| matches!(*a, "openai" | "anthropic")).unwrap_or_default().to_string(),
            enabled: v["enabled"].as_bool().unwrap_or(false),
            diarize: v["diarize"].as_bool().unwrap_or(true),
            recognise_people: v["recognisePeople"].as_bool().unwrap_or(true),
            turn_pages: v["turnPages"].as_bool().unwrap_or(false),
            glossary: text("glossary"),
            templates: v["templates"]
                .as_array()
                .map(|all| {
                    all.iter()
                        .filter_map(|t| Some((t["name"].as_str()?.to_string(), t["topics"].as_array()?.iter().filter_map(|x| x.as_str().map(str::to_string)).collect())))
                        .collect()
                })
                .unwrap_or_default(),
            system_speech: v["systemSpeech"].as_bool().unwrap_or(false),
            speech_language: v["speechLanguage"].as_str().filter(|l| !l.is_empty()).unwrap_or("auto").to_string(),
            interface_language: v["interfaceLanguage"].as_str().filter(|l| !l.is_empty()).unwrap_or("en").to_string(),
            appearance: v["appearance"].as_str().filter(|l| !l.is_empty()).unwrap_or("auto").to_string(),
            listen: match v["listen"].as_str() {
                Some(listen @ ("microphone" | "computer" | "both")) => listen.to_string(),
                // Before there was a choice, a Linux output's monitor chosen as the input was the computer's sound.
                _ if text("input").ends_with(".monitor") => "computer".into(),
                _ => "microphone".into(),
            },
            input: Some(text("input")).filter(|i| !i.ends_with(".monitor")).unwrap_or_default(),
            computer: v["computer"].as_str().map(str::to_string).unwrap_or_else(|| Some(text("input")).filter(|i| i.ends_with(".monitor")).unwrap_or_default()),
            // 0.28 kept it as `meetingSearch`, off by default and saved either way, so a false there was rarely
            // anyone's choice. It is not read: search is on, as it now is for everyone, until turned off here.
            meeting_search: v["searchMeetings"].as_bool().unwrap_or(true),
            messy: v["messy"].as_f64().map_or(0.0, |m| m.clamp(0.0, 1.0) as f32),
            chinese_hand: v["chineseHand"].as_str().filter(|h| !h.is_empty()).unwrap_or(DEFAULT_CHINESE_HAND).to_string(),
            latin_hand: v["latinHand"].as_str().filter(|h| !h.is_empty()).unwrap_or("strokes").to_string(),
            board_mono: v["boardLook"].as_str() == Some("mono"),
            sidebar_hidden: v["sidebarHidden"].as_bool().unwrap_or(false),
            minimap_hidden: v["minimapHidden"].as_bool().unwrap_or(false),
            minimap_at: (|| {
                let at = &v["minimapAt"];
                let far = |key: &str| at[key].as_f64().filter(|d| d.is_finite() && *d >= 0.0).map(|d| d as f32);
                Some((at["right"].as_bool()?, at["bottom"].as_bool()?, far("x")?, far("y")?))
            })(),
            shortcuts: v["shortcuts"].as_object().map(|o| o.iter().filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string()))).collect()).unwrap_or_default(),
            proxy: v["proxy"].as_str().filter(|p| matches!(*p, "system" | "custom" | "off")).unwrap_or("system").to_string(),
            proxy_url: text("proxyUrl"),
            proxy_user: text("proxyUser"),
            keep_audio: v["keepAudio"].as_bool().unwrap_or(true),
            reduce_motion: v["reduceMotion"].as_bool().unwrap_or(false),
            proxy_password: text("proxyPassword"),
            fade_tools: v["fadeTools"].as_bool().unwrap_or(true),
            keep_screen_on: v["keepScreenOn"].as_bool().unwrap_or(true),
            pencil_only: v["pencilOnly"].as_bool().unwrap_or(true),
            float_on_leave: v["floatOnLeave"].as_bool().unwrap_or(false),
            pencil_double_tap: v["pencilDoubleTap"].as_str().filter(|a| PENCIL_ACTIONS.contains(a)).unwrap_or("eraser").to_string(),
            pencil_squeeze: v["pencilSqueeze"].as_str().filter(|a| PENCIL_ACTIONS.contains(a)).unwrap_or("tools").to_string(),
            onboarded: v["onboarded"].as_bool().unwrap_or(false),
            replay_muted: v["replayMuted"].as_bool().unwrap_or(false),
            pen: v["pen"].clone(),
            panels: v["panels"].clone(),
            scenes: v["scenes"].clone(),
            paper_margin_left: v["paperMarginLeft"].as_f64().map_or(0.15, |m| m.clamp(0.0, 1.2) as f32),
            paper_margin_right: v["paperMarginRight"].as_f64().map_or(0.25, |m| m.clamp(0.0, 1.2) as f32),
            paper_margin_pattern: v["paperMarginPattern"].as_str().filter(|p| matches!(*p, "dots" | "ruled" | "blank")).unwrap_or("dots").to_string(),
            paper_bookmarks: v["paperBookmarks"]
                .as_object()
                .map(|obj| {
                    obj.iter()
                        .filter_map(|(doc, arr)| {
                            let mut pages: Vec<usize> = arr.as_array()?.iter().filter_map(|x| x.as_u64().map(|n| n as usize)).collect();
                            pages.sort_unstable();
                            pages.dedup();
                            pages.truncate(200);
                            (!doc.is_empty() && !pages.is_empty()).then(|| (doc.clone(), pages))
                        })
                        .take(64)
                        .collect()
                })
                .unwrap_or_default(),
            paper_tint: v["paperTint"].as_str().filter(|t| matches!(*t, "normal" | "sepia" | "dim")).unwrap_or("normal").to_string(),
            paper_last_page: v["paperLastPage"]
                .as_object()
                .map(|obj| {
                    obj.iter()
                        .filter_map(|(doc, val)| {
                            let page = val.as_u64()? as usize;
                            (!doc.is_empty() && page > 0).then(|| (doc.clone(), page))
                        })
                        .take(64)
                        .collect()
                })
                .unwrap_or_default(),
            scenes_seen: v["scenesSeen"].as_bool().unwrap_or(false),
            folded_groups: v["foldedGroups"].as_array().map(|a| a.iter().filter_map(|g| g.as_str().map(str::to_string)).collect()).unwrap_or_default(),
        }
    }

    /// Store sorted, deduplicated bookmarks for `doc`, removing empty entries and capping stored documents to 64.
    pub fn set_paper_bookmarks(&mut self, doc: &str, pages: &std::collections::BTreeSet<usize>) {
        if doc.is_empty() {
            return;
        }
        if pages.is_empty() {
            self.paper_bookmarks.remove(doc);
            return;
        }
        let list: Vec<usize> = pages.iter().copied().take(200).collect();
        self.paper_bookmarks.insert(doc.to_string(), list);
        while self.paper_bookmarks.len() > 64 {
            if let Some(first_key) = self.paper_bookmarks.keys().next().cloned() {
                if first_key != doc {
                    self.paper_bookmarks.remove(&first_key);
                } else if let Some(last_key) = self.paper_bookmarks.keys().next_back().cloned() {
                    self.paper_bookmarks.remove(&last_key);
                } else {
                    break;
                }
            } else {
                break;
            }
        }
    }

    /// Remember the last visited 0-based page for `doc` (removes entry when on page 0; caps at 64 docs).
    pub fn set_paper_last_page(&mut self, doc: &str, page: usize) {
        if doc.is_empty() {
            return;
        }
        if page == 0 {
            self.paper_last_page.remove(doc);
            return;
        }
        self.paper_last_page.insert(doc.to_string(), page);
        while self.paper_last_page.len() > 64 {
            if let Some(first_key) = self.paper_last_page.keys().next().cloned() {
                if first_key != doc {
                    self.paper_last_page.remove(&first_key);
                } else if let Some(last_key) = self.paper_last_page.keys().next_back().cloned() {
                    self.paper_last_page.remove(&last_key);
                } else {
                    break;
                }
            } else {
                break;
            }
        }
    }

    pub fn save(&self) -> Result<()> {
        let dir = config_dir()?;
        fs::create_dir_all(&dir).with_context(|| format!("creating {}", dir.display()))?;
        let mut saved = json!({ "baseUrl": self.base_url, "model": self.model, "api": self.api, "enabled": self.enabled, "diarize": self.diarize, "recognisePeople": self.recognise_people, "turnPages": self.turn_pages, "glossary": self.glossary, "templates": self.templates.iter().map(|(name, topics)| json!({ "name": name, "topics": topics })).collect::<Vec<_>>(), "systemSpeech": self.system_speech, "speechLanguage": self.speech_language, "interfaceLanguage": self.interface_language, "appearance": self.appearance, "listen": self.listen, "input": self.input, "computer": self.computer, "searchMeetings": self.meeting_search, "messy": self.messy, "chineseHand": self.chinese_hand, "boardLook": if self.board_mono { "mono" } else { "colour" }, "sidebarHidden": self.sidebar_hidden, "minimapHidden": self.minimap_hidden, "minimapAt": self.minimap_at.map(|(right, bottom, x, y)| json!({ "right": right, "bottom": bottom, "x": x, "y": y })), "foldedGroups": self.folded_groups, "proxy": self.proxy, "proxyUrl": self.proxy_url, "proxyUser": self.proxy_user, "keepAudio": self.keep_audio, "reduceMotion": self.reduce_motion, "fadeTools": self.fade_tools, "keepScreenOn": self.keep_screen_on, "pencilOnly": self.pencil_only, "floatOnLeave": self.float_on_leave, "pencilDoubleTap": self.pencil_double_tap, "pencilSqueeze": self.pencil_squeeze, "onboarded": self.onboarded, "replayMuted": self.replay_muted, "pen": self.pen, "panels": self.panels, "scenes": self.scenes, "shortcuts": self.shortcuts.iter().map(|(k, v)| (k.clone(), json!(v))).collect::<serde_json::Map<_, _>>() });
        // Added after: one more key in the macro above passes its recursion limit.
        saved["latinHand"] = json!(self.latin_hand);
        saved["paperMarginLeft"] = json!(self.paper_margin_left);
        saved["paperMarginRight"] = json!(self.paper_margin_right);
        saved["paperMarginPattern"] = json!(self.paper_margin_pattern);
        saved["paperBookmarks"] = json!(self.paper_bookmarks);
        saved["paperTint"] = json!(self.paper_tint);
        saved["paperLastPage"] = json!(self.paper_last_page);
        saved["scenesSeen"] = json!(self.scenes_seen);
        let text = serde_json::to_string_pretty(&saved)?;
        let tmp = dir.join("remote.json.tmp");
        // Private from the first byte: the key must never sit in a file others can read.
        let _ = fs::remove_file(&tmp);
        let mut options = OpenOptions::new();
        options.create_new(true).write(true);
        // Only this user may read the key. A Windows profile folder is private to its user already.
        #[cfg(unix)]
        options.mode(0o600);
        let mut file = options.open(&tmp).with_context(|| format!("creating {}", tmp.display()))?;
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
        fs::rename(&tmp, dir.join("remote.json")).context("saving the model settings")?;
        crate::secrets::store(&dir, API_KEY, &self.api_key).context("saving the API key")?;
        crate::secrets::store(&dir, PROXY_PASSWORD, &self.proxy_password).context("saving the proxy password")?;
        Ok(())
    }

    /// Whether the fields needed for a request are filled in.
    pub fn is_complete(&self) -> bool {
        !self.base_url.trim().is_empty() && !self.api_key.trim().is_empty() && !self.model.trim().is_empty()
    }

    /// The first and last few characters, for showing which key is saved.
    pub fn key_hint(&self) -> Option<String> {
        let chars: Vec<char> = self.api_key.chars().collect();
        match chars.len() {
            0 => None,
            1..=7 => Some("…".to_string()),
            n => Some(format!("{}…{}", chars[..3].iter().collect::<String>(), chars[n - 4..].iter().collect::<String>())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_older_apps_file() {
        let s = Settings::parse(r#"{"baseUrl":"https://api.deepseek.com","apiKey":"sk-test","model":"deepseek-flash","enabled":true}"#);
        assert_eq!(s.base_url, "https://api.deepseek.com");
        assert!(s.enabled && s.is_complete());
        // A file that is there keeps the board's colours: only a new install starts on white paper.
        assert_eq!(Settings::parse("not json"), Settings { board_mono: false, ..Settings::default() });
    }

    /// A new install writes the board on white paper in black ink; settings saved before the choice existed keep
    /// the colours they had; either choice, once made, is kept.
    #[test]
    fn white_paper_is_new_installs_default_and_older_settings_keep_their_colours() {
        assert!(Settings::default().board_mono);
        assert!(!Settings::parse("{}").board_mono);
        assert!(!Settings::parse(r#"{"messy":0.4,"appearance":"dark"}"#).board_mono);
        assert!(Settings::parse(r#"{"boardLook":"mono"}"#).board_mono);
        assert!(!Settings::parse(r#"{"boardLook":"colour"}"#).board_mono);
        assert!(!Settings::parse(r#"{"boardLook":"something-else"}"#).board_mono);
        // Choosing it changes nothing else that was saved.
        let old = Settings::parse(r#"{"messy":0.4,"chineseHand":"shouji","appearance":"dark"}"#);
        let chosen = Settings::parse(&serde_json::to_string(&serde_json::json!({ "messy": 0.4, "chineseHand": "shouji", "appearance": "dark", "boardLook": "mono" })).unwrap());
        assert_eq!(Settings { board_mono: true, ..old }, chosen);
    }

    /// Chinese is in 志莽行书 for a new install and for settings that never chose a hand; Standard or Shouji, chosen
    /// before there were fonts, are kept, and a font chosen is saved by its name. English stays the board's own until
    /// a font is chosen for it.
    #[test]
    fn chinese_is_in_a_running_hand_unless_another_was_chosen() {
        assert_eq!(Settings::default().chinese_hand, "zhimang");
        assert_eq!(Settings::parse("{}").chinese_hand, "zhimang");
        assert_eq!(Settings::parse(r#"{"messy":0.4}"#).chinese_hand, "zhimang");
        assert_eq!(Settings::parse(r#"{"chineseHand":"standard"}"#).chinese_hand, "standard");
        assert_eq!(Settings::parse(r#"{"chineseHand":"shouji"}"#).chinese_hand, "shouji");
        assert_eq!(Settings::parse(r#"{"chineseHand":"wenkai"}"#).chinese_hand, "wenkai");
        assert_eq!(Settings::default().latin_hand, "strokes");
        assert_eq!(Settings::parse("{}").latin_hand, "strokes");
        assert_eq!(Settings::parse(r#"{"latinHand":"patrick"}"#).latin_hand, "patrick");
        // Saving and reading back a choice: saved_settings_round_trip_with_private_permissions.
    }

    #[test]
    fn a_file_from_before_the_api_choice_is_openai_compatible() {
        use crate::remote::ApiKind;
        let old = Settings::parse(r#"{"baseUrl":"https://api.deepseek.com","model":"deepseek-flash","enabled":true}"#);
        assert_eq!(old.api, "");
        assert_eq!(ApiKind::resolve(&old.api, &old.base_url), ApiKind::OpenAi);
        assert!(matches!(crate::Provider::from_settings(&old), crate::Provider::Remote { api: ApiKind::OpenAi, .. }));
        // An address on Anthropic's own host is its Messages API, saved kind or not.
        let typed = Settings::parse(r#"{"baseUrl":"https://api.anthropic.com","model":"claude-haiku-5-5"}"#);
        assert_eq!(ApiKind::resolve(&typed.api, &typed.base_url), ApiKind::Anthropic);
        assert_eq!(Settings::parse(r#"{"api":"anthropic"}"#).api, "anthropic");
        assert_eq!(Settings::parse(r#"{"api":"something-else"}"#).api, "", "an unknown kind reads as none");
    }

    #[test]
    fn meeting_search_is_on_unless_turned_off() {
        assert!(Settings::default().meeting_search);
        assert!(Settings::parse("{}").meeting_search);
        // What 0.28 saved for everyone, whether or not they chose it.
        assert!(Settings::parse(r#"{"meetingSearch":false}"#).meeting_search);
        assert!(!Settings::parse(r#"{"searchMeetings":false}"#).meeting_search);
    }

    #[test]
    fn audio_is_kept_unless_turned_off() {
        assert!(Settings::default().keep_audio);
        assert!(Settings::parse("{}").keep_audio, "a settings file from before the setting keeps it");
    }

    #[test]
    fn a_monitor_chosen_as_the_input_is_now_the_computers_sound() {
        let old = Settings::parse(r#"{"input":"alsa_output.pci.analog-stereo.monitor"}"#);
        assert_eq!((old.listen.as_str(), old.input.as_str(), old.computer.as_str()), ("computer", "", "alsa_output.pci.analog-stereo.monitor"));
        let mic = Settings::parse(r#"{"input":"alsa_input.usb"}"#);
        assert_eq!((mic.listen.as_str(), mic.input.as_str(), mic.computer.as_str()), ("microphone", "alsa_input.usb", ""));
        assert_eq!(Settings::parse("{}").listen, "microphone");
        assert!(!Settings::parse(r#"{"keepAudio":false}"#).keep_audio);
    }

    #[test]
    fn the_ipads_settings_start_as_the_design_has_them() {
        let s = Settings::parse("{}");
        assert!(s.fade_tools && s.keep_screen_on && s.pencil_only && !s.onboarded && !s.float_on_leave);
        assert_eq!((s.pencil_double_tap.as_str(), s.pencil_squeeze.as_str()), ("eraser", "tools"));
        // All as a new install has them, but the board's colours, which a file from before keeps.
        assert_eq!(s, Settings { board_mono: false, ..Settings::default() });
        let s = Settings::parse(r#"{"fadeTools":false,"keepScreenOn":false,"pencilOnly":false,"pencilDoubleTap":"eraser","pencilSqueeze":"off","onboarded":true}"#);
        assert!(!s.fade_tools && !s.keep_screen_on && !s.pencil_only && s.onboarded);
        assert_eq!((s.pencil_double_tap.as_str(), s.pencil_squeeze.as_str()), ("eraser", "off"));
        // Something unknown is taken as the default rather than kept.
        assert_eq!(Settings::parse(r#"{"pencilDoubleTap":"dance"}"#).pencil_double_tap, "eraser");
    }

    /// The double tap takes up the eraser and puts it down when nothing is saved for it; whatever is saved is kept,
    /// undo included, as an old file cannot say whether undo was picked. The squeeze is its own.
    #[test]
    fn a_double_tap_takes_the_eraser_unless_something_is_saved() {
        for saved in ["undo", "tools", "off", "eraser"] {
            assert_eq!(Settings::parse(&format!(r#"{{"pencilDoubleTap":"{saved}"}}"#)).pencil_double_tap, saved);
        }
        let s = Settings::parse(r#"{"pencilSqueeze":"undo"}"#);
        assert_eq!((s.pencil_double_tap.as_str(), s.pencil_squeeze.as_str()), ("eraser", "undo"));
    }

    #[test]
    fn the_hint_never_shows_the_whole_key() {
        let key = |k: &str| Settings { api_key: k.into(), ..Settings::default() }.key_hint();
        assert_eq!(key(""), None);
        assert_eq!(key("short").as_deref(), Some("…"));
        assert_eq!(key("sk-1234567890abcdef").as_deref(), Some("sk-…cdef"));
    }

    #[cfg(unix)]
    #[test]
    fn saved_settings_round_trip_with_private_permissions() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("alcyo-settings-{}", std::process::id()));
        std::env::set_var("ALCYO_CONFIG", &dir);
        let s = Settings { base_url: "https://x".into(), api_key: "sk-secret".into(), model: "m".into(), api: "anthropic".into(), enabled: true, diarize: false, recognise_people: false, turn_pages: true, glossary: "鉴权; API = A P I".into(), templates: vec![("Sprint review".into(), vec!["Done".into(), "Next".into()])], system_speech: true, speech_language: "ja-JP".into(), interface_language: "zh".into(), appearance: "dark".into(), listen: "both".into(), input: "pulse:mic".into(), computer: "pulse:sink.monitor".into(), meeting_search: false, messy: 0.25, chinese_hand: "liguofu".into(), latin_hand: "kalam".into(), board_mono: false, sidebar_hidden: true, minimap_hidden: true, minimap_at: Some((false, true, 24.0, 80.5)), folded_groups: vec!["earlier".into(), "pinned".into()], shortcuts: vec![("map".into(), "mod-shift-m".into()), ("tidy".into(), "mod-t".into())], proxy: "custom".into(), proxy_url: "socks5://127.0.0.1:7891".into(), proxy_user: "me".into(), proxy_password: "p@ss".into(), keep_audio: false, reduce_motion: true, fade_tools: false, keep_screen_on: false, pencil_only: false, float_on_leave: true, pencil_double_tap: "undo".into(), pencil_squeeze: "off".into(), onboarded: true, replay_muted: true, pen: json!({ "compact": true }), panels: json!({ "autoHide": true }), scenes: json!({ "default": "edu", "packs": { "edu": { "off": ["教研"], "own": ["韦达定理"], "people": 5 } } }), paper_margin_left: 0.35, paper_margin_right: 0.75, paper_margin_pattern: "ruled".into(), paper_bookmarks: [("doc-1".into(), vec![0, 4, 12])].into_iter().collect(), paper_tint: "sepia".into(), paper_last_page: [("doc-1".into(), 7)].into_iter().collect(), scenes_seen: true };
        s.save().unwrap();
        assert_eq!(Settings::load(), s);
        assert_eq!(fs::metadata(dir.join("remote.json")).unwrap().permissions().mode() & 0o777, 0o600);
        // The secrets are not in the settings file, nor in the clear anywhere.
        let written = fs::read_to_string(dir.join("remote.json")).unwrap() + &fs::read_to_string(dir.join("secrets.json")).unwrap();
        assert!(!written.contains("sk-secret") && !written.contains("p@ss"), "{written}");
        assert!(Settings::secrets_in_file(), "tests have no keychain");
        // A file from before, with the key in the clear: it is read, then kept apart and gone from the file.
        fs::write(dir.join("remote.json"), r#"{"baseUrl":"https://y","apiKey":"sk-old-plain","model":"m2","proxyPassword":"old-pass"}"#).unwrap();
        let old = Settings::load();
        assert_eq!((old.api_key.as_str(), old.proxy_password.as_str(), old.model.as_str()), ("sk-old-plain", "old-pass", "m2"));
        let written = fs::read_to_string(dir.join("remote.json")).unwrap();
        assert!(!written.contains("sk-old-plain") && !written.contains("old-pass") && written.contains("m2"), "{written}");
        assert!(!fs::read_to_string(dir.join("secrets.json")).unwrap().contains("sk-old-plain"));
        assert_eq!(Settings::load().api_key, "sk-old-plain");
        std::env::remove_var("ALCYO_CONFIG");
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn paper_bookmarks_helper_dedups_removes_empty_and_caps_docs() {
        let mut s = Settings::default();
        let pages: std::collections::BTreeSet<usize> = [12, 0, 4, 4].into_iter().collect();
        s.set_paper_bookmarks("paper-a", &pages);
        assert_eq!(s.paper_bookmarks.get("paper-a"), Some(&vec![0, 4, 12]));

        s.set_paper_bookmarks("", &pages);
        assert!(!s.paper_bookmarks.contains_key(""));

        let empty = std::collections::BTreeSet::new();
        s.set_paper_bookmarks("paper-a", &empty);
        assert!(!s.paper_bookmarks.contains_key("paper-a"));

        for i in 0..70 {
            let p: std::collections::BTreeSet<usize> = [i].into_iter().collect();
            s.set_paper_bookmarks(&format!("doc-{i:02}"), &p);
        }
        assert_eq!(s.paper_bookmarks.len(), 64);
        assert!(s.paper_bookmarks.contains_key("doc-69"));
    }

    #[test]
    fn paper_last_page_helper_removes_zero_and_caps_docs() {
        let mut s = Settings::default();
        s.set_paper_last_page("doc-a", 9);
        assert_eq!(s.paper_last_page.get("doc-a"), Some(&9));
        s.set_paper_last_page("", 5);
        assert!(!s.paper_last_page.contains_key(""));
        s.set_paper_last_page("doc-a", 0);
        assert!(!s.paper_last_page.contains_key("doc-a"));
        for i in 1..=70 {
            s.set_paper_last_page(&format!("doc-{i:02}"), i);
        }
        assert_eq!(s.paper_last_page.len(), 64);
        assert!(s.paper_last_page.contains_key("doc-70"));
    }

    #[test]
    fn scenes_seen_defaults_false_and_parses() {
        assert!(!Settings::default().scenes_seen);
        assert!(!Settings::parse("{}").scenes_seen);
        assert!(Settings::parse(r#"{"scenesSeen":true}"#).scenes_seen);
    }
}
