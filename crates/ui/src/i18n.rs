//! Interface text, in Fluent (https://projectfluent.org): one file of messages for each language in
//! `crates/ui/i18n/`, all sharing the same message IDs. English is the source, and the fallback for
//! anything a language lacks. Code names a message by its ID: `t("id")` for plain text, `ta!("id", n = 3)`
//! when it takes values, which the translation places, inflects and pluralizes as its language needs.

use fluent_bundle::concurrent::FluentBundle;
use fluent_bundle::{FluentArgs, FluentResource};
use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};

/// Every language the interface speaks: its code, as Settings keeps it, and its name in itself.
pub const LANGUAGES: [(&str, &str); 11] = [
    ("en", "English"),
    ("zh-Hans", "简体中文"),
    ("zh-Hant", "繁體中文"),
    ("ja", "日本語"),
    ("ko", "한국어"),
    ("es", "Español"),
    ("fr", "Français"),
    ("de", "Deutsch"),
    ("pt", "Português"),
    ("ru", "Русский"),
    ("it", "Italiano"),
];

const SOURCES: [&str; 11] = [
    include_str!("../i18n/en.ftl"),
    include_str!("../i18n/zh-Hans.ftl"),
    include_str!("../i18n/zh-Hant.ftl"),
    include_str!("../i18n/ja.ftl"),
    include_str!("../i18n/ko.ftl"),
    include_str!("../i18n/es.ftl"),
    include_str!("../i18n/fr.ftl"),
    include_str!("../i18n/de.ftl"),
    include_str!("../i18n/pt.ftl"),
    include_str!("../i18n/ru.ftl"),
    include_str!("../i18n/it.ftl"),
];

const ENGLISH: usize = 0;
/// The choice that follows the system's language.
const SYSTEM: usize = usize::MAX;

static CHOICE: AtomicUsize = AtomicUsize::new(ENGLISH);

/// The language the system prefers, of those there are, or English. A Mac app opened from the Finder has no
/// `LANG`, so this asks the platform rather than the environment.
fn system() -> usize {
    static FOUND: OnceLock<usize> = OnceLock::new();
    *FOUND.get_or_init(|| sys_locale::get_locale().map_or(ENGLISH, |locale| best(&locale)))
}

/// The closest language to a locale such as `zh-TW`, `ja_JP.UTF-8` or `pt-BR`.
fn best(locale: &str) -> usize {
    let locale = locale.replace('_', "-").to_ascii_lowercase();
    let primary = locale.split(['-', '.']).next().unwrap_or_default();
    let code = match primary {
        // Traditional script, or the places that write it.
        "zh" if ["hant", "tw", "hk", "mo"].iter().any(|t| locale.split(['-', '.']).any(|p| p == *t)) => "zh-Hant",
        "zh" => "zh-Hans",
        other => other,
    };
    LANGUAGES.iter().position(|(c, _)| c.eq_ignore_ascii_case(code)).unwrap_or(ENGLISH)
}

fn current() -> usize {
    match CHOICE.load(Ordering::Relaxed) {
        SYSTEM => system(),
        chosen => chosen,
    }
}

/// The code of the language shown now.
pub fn code() -> &'static str {
    LANGUAGES[current()].0
}

/// Whether the interface is in Chinese, for what is written in English or Chinese only.
pub fn chinese() -> bool {
    code().starts_with("zh")
}

/// Use a language by its code, or follow the system for "auto". "zh" is what earlier versions kept for
/// Simplified Chinese. Text drawn from then on follows it.
pub fn choose(language: &str) {
    let choice = match language {
        "auto" => SYSTEM,
        "zh" => 1,
        code => LANGUAGES.iter().position(|(c, _)| *c == code).unwrap_or(ENGLISH),
    };
    CHOICE.store(choice, Ordering::Relaxed);
}

fn bundles() -> &'static [FluentBundle<FluentResource>] {
    static BUNDLES: OnceLock<Vec<FluentBundle<FluentResource>>> = OnceLock::new();
    BUNDLES.get_or_init(|| {
        LANGUAGES
            .iter()
            .zip(SOURCES)
            .map(|((code, _), source)| {
                let id: unic_langid::LanguageIdentifier = code.parse().unwrap_or_default();
                let mut bundle = FluentBundle::new_concurrent(vec![id]);
                // The marks that keep right-to-left text apart are not needed by these languages, and the
                // interface's fonts would show them.
                bundle.set_use_isolating(false);
                let resource = FluentResource::try_new(source.to_string()).unwrap_or_else(|(resource, errors)| {
                    eprintln!("{code}.ftl: {errors:?}");
                    resource
                });
                if let Err(errors) = bundle.add_resource(resource) {
                    eprintln!("{code}.ftl: {errors:?}");
                }
                bundle
            })
            .collect()
    })
}

/// A message in one language, if it has it.
fn format(language: usize, id: &str, args: Option<&FluentArgs>) -> Option<String> {
    let bundle = &bundles()[language];
    let pattern = bundle.get_message(id)?.value()?;
    let mut errors = vec![];
    let text = bundle.format_pattern(pattern, args, &mut errors).into_owned();
    if !errors.is_empty() {
        eprintln!("{}: {id}: {errors:?}", LANGUAGES[language].0);
    }
    Some(text)
}

/// A message in the language shown, or in English, or its ID if neither has it.
fn message(id: &str, args: Option<&FluentArgs>) -> String {
    message_in(current(), id, args)
}

fn message_in(language: usize, id: &str, args: Option<&FluentArgs>) -> String {
    format(language, id, args).or_else(|| (language != ENGLISH).then(|| format(ENGLISH, id, args)).flatten()).unwrap_or_else(|| id.to_string())
}

/// A message that takes no values. Each is worked out once for each language, so the interface can hold it
/// as long as it likes.
pub fn t(id: &str) -> &'static str {
    static MADE: OnceLock<Mutex<HashMap<(usize, String), &'static str>>> = OnceLock::new();
    let key = (current(), id.to_string());
    let mut made = MADE.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner());
    if let Some(text) = made.get(&key) {
        return text;
    }
    let text: &'static str = Box::leak(message(id, None).into_boxed_str());
    made.insert(key, text);
    text
}

/// A message with values; `ta!` builds the values.
pub fn t_args(id: &str, args: &FluentArgs) -> String {
    message(id, Some(args))
}

/// A message with values by name: `ta!("saved-to", path = shown)`. Numbers stay numbers, so a translation
/// can choose its plural.
#[macro_export]
macro_rules! ta {
    ($id:expr $(, $name:ident = $value:expr)* $(,)?) => {{
        #[allow(unused_mut)]
        let mut args = fluent_bundle::FluentArgs::new();
        $(args.set(stringify!($name), $value);)*
        $crate::i18n::t_args($id, &args)
    }};
}

/// A note about a change made by hand, kept in the transcript: its text in English, which is what the meeting
/// keeps as its text and what a model reads, and the message that shows it in the language of whoever looks.
/// Built with `note!`.
pub fn note(id: &str, args: serde_json::Map<String, serde_json::Value>) -> alcyo_meetings::Note {
    let text = format(ENGLISH, id, Some(&fluent_args(&args))).unwrap_or_else(|| id.to_string());
    alcyo_meetings::Note { text, message: serde_json::json!({ "id": id, "args": args }) }
}

/// Values for a message from what a note keeps: numbers stay numbers, so a translation can choose its plural,
/// and a mark stays its key, so each language words each mark its own way.
fn fluent_args(args: &serde_json::Map<String, serde_json::Value>) -> FluentArgs<'static> {
    let mut out = FluentArgs::new();
    for (name, value) in args {
        match value {
            serde_json::Value::Number(n) => out.set(name.clone(), n.as_f64().unwrap_or_default()),
            serde_json::Value::String(text) => out.set(name.clone(), text.clone()),
            other => out.set(name.clone(), other.to_string()),
        }
    }
    out
}

/// A note with values by name: `note!("note-board-forked", to = 3, when = "0:42")`.
#[macro_export]
macro_rules! note {
    ($id:expr $(, $name:ident = $value:expr)* $(,)?) => {{
        #[allow(unused_mut)]
        let mut args = serde_json::Map::new();
        $(args.insert(stringify!($name).to_string(), serde_json::json!($value));)*
        $crate::i18n::note($id, args)
    }};
}

/// A transcript line as the interface shows it: a note in the language shown now, whatever language it was
/// written in, or what was said, as it was said.
pub fn line_text(line: &serde_json::Value) -> String {
    line_text_in(current(), line)
}

fn line_text_in(language: usize, line: &serde_json::Value) -> String {
    line_text_cut(language, line, None)
}

/// A note about a change made by hand, which one it is and its values: kept as a message, or written as plain text
/// by an earlier version and recognised. None for what was said, and for a note this does not know.
fn note_of(line: &serde_json::Value) -> Option<(String, serde_json::Map<String, serde_json::Value>)> {
    if !line["manual"].as_bool().unwrap_or(false) {
        return None;
    }
    match line["note"]["id"].as_str() {
        Some(id) => Some((id.to_string(), line["note"]["args"].as_object().cloned().unwrap_or_default())),
        None => recognize(line["text"].as_str().unwrap_or_default()),
    }
}

/// Which note a transcript line is ("note-new-board"…), so notes of one kind in a row can be shown as one; None for
/// what was said and for a note this does not know, which are never put together.
pub fn note_kind(line: &serde_json::Value) -> Option<String> {
    note_of(line).map(|(id, _)| id)
}

/// A transcript line as [`line_text`] shows it, but a note's words quoted in it (what was moved, what was marked)
/// cut to `most` characters and "…": the note in brief, its whole text kept for whoever asks for it. What was said
/// is never cut.
pub fn line_text_brief(line: &serde_json::Value, most: usize) -> String {
    line_text_cut(current(), line, Some(most))
}

fn line_text_cut(language: usize, line: &serde_json::Value, most: Option<usize>) -> String {
    let text = line["text"].as_str().unwrap_or_default();
    let Some((id, mut args)) = note_of(line) else { return text.to_string() };
    if let Some(most) = most {
        for value in args.values_mut() {
            if let Some(words) = value.as_str().filter(|w| w.chars().count() > most) {
                *value = format!("{}…", words.chars().take(most).collect::<String>().trim_end()).into();
            }
        }
    }
    format(language, &id, Some(&fluent_args(&args))).or_else(|| format(ENGLISH, &id, Some(&fluent_args(&args)))).unwrap_or_else(|| text.to_string())
}

/// A mark's name in the language shown, as the mark buttons and a circle's preview say it. The board keeps a mark by
/// its name in Chinese (划掉), and earlier versions in English too; a mark this does not know keeps its name.
pub fn mark_name(mark: &str) -> String {
    mark_name_in(current(), mark)
}

fn mark_name_in(language: usize, mark: &str) -> String {
    let Some((key, ..)) = MARK_NAMES.iter().find(|(key, en, zh)| [*key, *en, *zh].contains(&mark)) else { return mark.to_string() };
    let mut args = FluentArgs::new();
    args.set("mark", *key);
    message_in(language, "mark-name", Some(&args))
}

/// The notes a meeting can hold, so ones written as plain text by earlier versions are read again.
const NOTES: [&str; 8] = ["note-board-forked", "note-new-board", "note-moved-to-new-board", "note-imported-image", "note-imported-image-capped", "note-imported-pdf", "note-mark-added", "note-mark-removed"];
/// Each mark's key, by its name in the earlier app's English and Chinese.
const MARK_NAMES: [(&str, &str, &str); 5] = [("strike", "Strike", "划掉"), ("circle", "Circle", "圈出"), ("underline", "Underline", "下划线"), ("star", "Star", "星标"), ("highlight", "Highlight", "高亮")];

/// A note kept as plain text, in English or Chinese, by an earlier version: which note it is and its values.
fn recognize(text: &str) -> Option<(String, serde_json::Map<String, serde_json::Value>)> {
    // The earlier app's marks: 加上了「词」的下划线, Added Underline on "word".
    let mark_key = |name: &str| MARK_NAMES.iter().find(|(_, en, zh)| *en == name || *zh == name).map(|(key, ..)| key.to_string());
    for (removed, verb) in [(false, "加上了"), (true, "去掉了")] {
        if let Some(rest) = text.strip_prefix(verb) {
            let (what, mark) = rest.rsplit_once('的')?;
            let what = what.strip_prefix('「').and_then(|w| w.strip_suffix('」')).unwrap_or(what);
            return Some(mark_note(removed, what, &mark_key(mark)?));
        }
    }
    for (removed, verb) in [(false, "Added "), (true, "Removed ")] {
        if let Some(rest) = text.strip_prefix(verb) {
            let (mark, what) = rest.split_once(" on ")?;
            return Some(mark_note(removed, what.trim_matches('"'), &mark_key(mark)?));
        }
    }
    // This app's own notes, as they read in English or Chinese before they were kept as messages.
    for id in NOTES {
        for language in [ENGLISH, 1] {
            if let Some(args) = pattern(language, id).and_then(|p| match_pattern(&p, text)) {
                return Some((id.to_string(), args));
            }
        }
    }
    None
}

fn mark_note(removed: bool, what: &str, mark: &str) -> (String, serde_json::Map<String, serde_json::Value>) {
    let mut args = serde_json::Map::new();
    args.insert("mark".into(), mark.into());
    args.insert("what".into(), what.into());
    (if removed { "note-mark-removed" } else { "note-mark-added" }.to_string(), args)
}

/// A message's text as written in a language's file, if it is a single line.
fn pattern(language: usize, id: &str) -> Option<String> {
    let prefix = format!("{id} = ");
    SOURCES[language].lines().find_map(|l| l.strip_prefix(&prefix)).filter(|p| !p.trim().is_empty() && !p.contains("->")).map(str::to_string)
}

/// The values that make `text` from a pattern such as `Moved “{ $t }” to a new board`, if it does.
fn match_pattern(pattern: &str, text: &str) -> Option<serde_json::Map<String, serde_json::Value>> {
    // The pattern as literal pieces and the names between them.
    let mut pieces = vec![];
    let mut names = vec![];
    let mut rest = pattern;
    while let Some(open) = rest.find("{ $") {
        pieces.push(rest[..open].to_string());
        let close = rest[open..].find('}')? + open;
        names.push(rest[open + 3..close].trim().to_string());
        rest = &rest[close + 1..];
    }
    pieces.push(rest.to_string());
    let mut at = text.strip_prefix(pieces[0].as_str())?;
    let mut args = serde_json::Map::new();
    for (name, next) in names.iter().zip(&pieces[1..]) {
        let end = if next.is_empty() { at.len() } else { at.find(next.as_str())? };
        let value = &at[..end];
        if value.is_empty() {
            return None;
        }
        args.insert(name.clone(), value.parse::<f64>().map_or_else(|_| value.into(), |n| serde_json::json!(n)));
        at = &at[end + next.len()..];
    }
    at.is_empty().then_some(args)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    /// Each message's ID and the variables its text uses, read from a file's text.
    fn messages(source: &str) -> HashMap<String, BTreeSet<String>> {
        let mut out: HashMap<String, BTreeSet<String>> = HashMap::new();
        let mut current: Option<String> = None;
        for line in source.lines() {
            if line.starts_with('#') || line.trim().is_empty() {
                continue;
            }
            if !line.starts_with(' ') {
                if let Some((id, _)) = line.split_once(" =") {
                    current = Some(id.trim().to_string());
                    out.entry(id.trim().to_string()).or_default();
                }
            }
            if let Some(id) = &current {
                let mut rest = line;
                while let Some(at) = rest.find('$') {
                    let name: String = rest[at + 1..].chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-').collect();
                    out.get_mut(id).expect("added above").insert(name);
                    rest = &rest[at + 1..];
                }
            }
        }
        out
    }

    #[test]
    fn every_language_reads_cleanly_and_uses_only_englishs_values() {
        let english = messages(SOURCES[ENGLISH]);
        for ((code, _), source) in LANGUAGES.iter().zip(SOURCES) {
            if let Err((_, errors)) = FluentResource::try_new(source.to_string()) {
                panic!("{code}.ftl does not read: {errors:?}");
            }
            for (id, used) in messages(source) {
                let Some(known) = english.get(&id) else { panic!("{code}.ftl has {id}, which English does not") };
                assert!(used.is_subset(known), "{code}.ftl: {id} uses {used:?}, English gives {known:?}");
            }
        }
    }

    /// Each language tells the five marks apart, whether the board keeps one in Chinese or English or by its key;
    /// one not known keeps its name. (In English a circle's preview once said 划掉.)
    #[test]
    fn every_mark_is_named_in_every_language() {
        for (language, (code, _)) in LANGUAGES.iter().enumerate() {
            let names: BTreeSet<String> = MARK_NAMES.iter().map(|(key, ..)| mark_name_in(language, key)).collect();
            assert_eq!(names.len(), MARK_NAMES.len(), "{code}: {names:?}");
            for (key, en, zh) in MARK_NAMES {
                let name = mark_name_in(language, key);
                assert_eq!((mark_name_in(language, en), mark_name_in(language, zh)), (name.clone(), name.clone()), "{code}: {key}");
            }
            assert_eq!(mark_name_in(language, "波浪线"), "波浪线", "{code}");
        }
        let name = |code: &str, mark: &str| mark_name_in(LANGUAGES.iter().position(|(c, _)| *c == code).unwrap(), mark);
        assert_eq!(name("en", "划掉"), "Strike");
        assert_eq!(name("zh-Hans", "Strike"), "划掉");
        assert_eq!(name("ja", "star"), "星印");
        assert_eq!(name("de", "高亮"), "Hervorheben");
    }

    #[test]
    fn every_message_the_code_names_is_in_english() {
        let english = messages(SOURCES[ENGLISH]);
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/src");
        let mut missing = vec![];
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            // This file names messages only in its examples.
            if path.ends_with("i18n.rs") {
                continue;
            }
            let source = std::fs::read_to_string(&path).unwrap();
            for opening in ["t(\"", "ta!(\""] {
                for (at, _) in source.match_indices(opening) {
                    // Only a whole name: not `.t("`, nor `fn t(`.
                    if source[..at].ends_with(|c: char| c.is_ascii_alphanumeric() || c == '_' || c == '.') {
                        continue;
                    }
                    let id: String = source[at + opening.len()..].chars().take_while(|c| *c != '"').collect();
                    if !english.contains_key(&id) {
                        missing.push(format!("{}: {id}", path.file_name().unwrap().to_string_lossy()));
                    }
                }
            }
        }
        // The messages named from tables, by their keys.
        let built = crate::shortcuts::ACTIONS.iter().map(|a| format!("action-{}", a.1)).chain(crate::shortcuts::FIXED.iter().map(|(_, id)| id.to_string()));
        missing.extend(built.filter(|id| !english.contains_key(id)));
        assert!(missing.is_empty(), "not in en.ftl: {missing:?}");
    }

    #[test]
    fn every_language_has_every_english_key() {
        let english = messages(SOURCES[ENGLISH]);
        let mut missing_all = vec![];
        for ((code, _), source) in LANGUAGES.iter().zip(SOURCES) {
            let own = messages(source);
            let miss: Vec<&str> = english.keys().filter(|k| !own.contains_key(k.as_str())).map(String::as_str).collect();
            if !miss.is_empty() {
                missing_all.push(format!("{code}: {} missing (e.g. {:?})", miss.len(), &miss[..miss.len().min(5)]));
            }
        }
        assert!(missing_all.is_empty(), "missing translations:\n{}", missing_all.join("\n"));
    }

    /// The widget extension cannot read these files: packaging/ios/widgets/strings.py makes its strings tables of
    /// the `widget-` messages when the app is built. Each must be one plain line, and every one its Swift names
    /// must be there.
    #[test]
    fn the_widget_extension_s_messages_are_plain_and_there() {
        let english = messages(SOURCES[ENGLISH]);
        for ((code, _), source) in LANGUAGES.iter().zip(SOURCES) {
            for line in source.lines().filter(|l| l.starts_with("widget-")) {
                let (id, text) = line.split_once(" = ").unwrap_or_else(|| panic!("{code}: {line}: not `id = text`"));
                assert!(!text.trim().is_empty() && !text.contains('{'), "{code}: {id}: the widget's strings take no variables or blocks");
            }
        }
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
        let mut named = 0;
        for dir in ["crates/ui/apple", "packaging/ios/widgets/Widgets"] {
            for entry in std::fs::read_dir(format!("{root}/{dir}")).unwrap() {
                let path = entry.unwrap().path();
                if path.extension().is_none_or(|e| e != "swift") {
                    continue;
                }
                let source = std::fs::read_to_string(&path).unwrap();
                for (at, _) in source.match_indices("\"widget-") {
                    let id: String = source[at + 1..].chars().take_while(|c| *c != '"').collect();
                    assert!(english.contains_key(&id), "{}: {id} is not in en.ftl", path.display());
                    named += 1;
                }
            }
        }
        assert!(named > 0, "the Swift names no widget- messages: has it moved?");
    }

    #[test]
    fn the_quick_actions_titles_are_plain_in_every_language_and_the_ones_info_plist_names() {
        let plist = include_str!("../../../packaging/ios/Info.plist.in");
        let titles: Vec<&str> = plist.split("<key>UIApplicationShortcutItemTitle</key>").skip(1).filter_map(|rest| rest.split("<string>").nth(1)?.split("</string>").next()).collect();
        assert_eq!(titles.len(), 3, "{titles:?}");
        for ((code, _), source) in LANGUAGES.iter().zip(SOURCES) {
            let own = messages(source);
            for title in &titles {
                assert!(own.contains_key(*title), "{code}: no {title}, which Info.plist names");
            }
            for line in source.lines().filter(|l| l.starts_with("quick-action-")) {
                let (id, text) = line.split_once(" = ").unwrap_or_else(|| panic!("{code}: {line}: not `id = text`"));
                assert!(!text.trim().is_empty() && !text.contains('{'), "{code}: {id}: a quick action's title takes no variables or blocks");
            }
        }
    }

    /// Messages added for TestFlight 0.36.1 (the tidy's result, the voice packs' note over the dock, the quick
    /// actions) are in every language, translated: not left to English.
    #[test]
    fn the_messages_new_in_0_36_1_are_in_every_language() {
        const IDS: [&str; 31] = [
            "tidied-by-rule", "tidied-by-rule-details", "tidy-details",
            "vp-apple-until", "vp-download-size", "vp-stopped-at", "vp-stopped-hint", "vp-wait-note", "vp-all-ready", "vp-apple-listening",
            "vp-built-in", "vp-cancel", "vp-choose", "vp-delete", "vp-none-yet", "vp-none-yet-hint", "vp-not-now", "vp-pause", "vp-paused",
            "vp-ready-listening", "vp-ready-next", "vp-resume", "vp-retry", "vp-start-when-ready", "vp-stopped-short", "vp-updating", "vp-wait-hint",
            "quick-action-listen", "quick-action-new-meeting", "quick-action-import", "quick-action-untitled",
        ];
        let english = messages(SOURCES[ENGLISH]);
        for ((code, _), source) in LANGUAGES.iter().zip(SOURCES) {
            let own = messages(source);
            for id in IDS {
                assert!(own.contains_key(id), "{code}: no {id}");
            }
        }
        assert!(english.contains_key("tidied-by-rule") && !english.contains_key("tidy-model-after-listening"));
        // The words differ from English where the language's own differ (only German shares "Details").
        let text = |source: &str, id: &str| source.lines().find_map(|l| l.strip_prefix(&format!("{id} = ")).map(str::to_string));
        for ((code, _), source) in LANGUAGES.iter().zip(SOURCES).filter(|((code, _), _)| *code != "en") {
            for id in ["tidied-by-rule-details", "vp-not-now", "quick-action-import"] {
                assert_ne!(text(source, id), text(SOURCES[ENGLISH], id), "{code}: {id} is English");
            }
        }
    }

    /// A recording that could not be read is said in every language, not left to English; so is the notice it is said
    /// in, with the file's name and why.
    #[test]
    fn the_unreadable_recording_is_said_in_every_language() {
        let text = |source: &str, id: &str| source.lines().find_map(|l| l.strip_prefix(&format!("{id} = ")).map(str::to_string));
        for ((code, _), source) in LANGUAGES.iter().zip(SOURCES) {
            assert!(text(source, "import-recording-unreadable").is_some_and(|t| t.contains("WAV")), "{code}");
            // On an iPad card, short: the failure and WAV in a line a narrow card shows whole.
            assert!(text(source, "home-import-unreadable").is_some_and(|t| t.contains("WAV") && t.chars().count() <= 30), "{code}: home-import-unreadable");
            assert!(text(source, "imp-failed").is_some_and(|t| t.contains("{ $name }") && t.contains("{ $error }")), "{code}: imp-failed");
            if *code != "en" {
                for id in ["import-recording-unreadable", "imp-failed", "home-import-unreadable"] {
                    assert_ne!(text(source, id), text(SOURCES[ENGLISH], id), "{code}: {id} is English");
                }
            }
        }
    }

    #[test]
    fn every_message_formats_in_every_language() {
        let english = messages(SOURCES[ENGLISH]);
        for (language, (code, _)) in LANGUAGES.iter().enumerate() {
            let bundle = &bundles()[language];
            for (id, names) in &english {
                let Some(pattern) = bundle.get_message(id).and_then(|m| m.value()) else { continue };
                let mut args = FluentArgs::new();
                for name in names {
                    args.set(name.as_str(), 3);
                }
                let mut errors = vec![];
                let text = bundle.format_pattern(pattern, Some(&args), &mut errors);
                assert!(errors.is_empty(), "{code}: {id}: {errors:?}");
                assert!(!text.trim().is_empty(), "{code}: {id} is empty");
            }
        }
    }

    /// The new meeting's dialog on the desktop and the Import menu, every message they use, in every language: in
    /// German they fell back to English (pc22g), and so did each person's voiceprint badge beside them (PC 17a).
    /// Their counts take the language's plural.
    #[test]
    fn the_desktop_new_meeting_dialog_and_import_menu_are_in_every_language() {
        const IDS: [&str; 34] = [
            "ppl-who-title", "ppl-who-hint", "ppl-none-saved-dot", "ppl-none-saved-desk", "ppl-open-settings", "ppl-saved-people", "ppl-edit-dots",
            "ppl-how-many-people", "ppl-others-not-saved", "ppl-tell-apart-by-voice", "ppl-auto", "ppl-exactly", "ppl-auto-up-to-8",
            "ppl-known-number-short", "ppl-auto-a", "ppl-auto-b", "ppl-auto-c", "ppl-auto-named-rest", "ppl-names-over-voices", "ppl-total-bold", "ppl-total-rest",
            "ppl-names-two", "ppl-names-more", "ppl-import-instead-dots", "ppl-skip", "ppl-start-meeting",
            "ppl-voice", "ppl-no-voice", "ppl-voice-rerecord",
            "imp-menu-recording", "imp-menu-recording-sub", "imp-menu-recording-files", "imp-menu-document", "imp-menu-document-sub",
        ];
        let text = |source: &str, id: &str| source.lines().find_map(|l| l.strip_prefix(&format!("{id} = ")).map(str::to_string));
        for ((code, _), source) in LANGUAGES.iter().zip(SOURCES) {
            let own = messages(source);
            for id in IDS {
                assert!(own.contains_key(id), "{code}: no {id}");
            }
            if *code != "en" {
                for id in ["ppl-who-title", "ppl-who-hint", "ppl-skip", "ppl-start-meeting", "ppl-import-instead-dots", "imp-menu-recording", "imp-menu-document", "ppl-voice", "ppl-no-voice", "ppl-voice-rerecord"] {
                    assert_ne!(text(source, id), text(SOURCES[ENGLISH], id), "{code}: {id} is English");
                }
            }
        }
        let total = |code: &str, n: usize| {
            let language = LANGUAGES.iter().position(|(c, _)| *c == code).unwrap();
            let mut args = FluentArgs::new();
            args.set("total", n);
            format(language, "ppl-total-bold", Some(&args)).unwrap()
        };
        // More ticked than voices told apart: each language says both, the cap as a figure, in its own words.
        for ((code, _), source) in LANGUAGES.iter().zip(SOURCES) {
            let said = text(source, "ppl-names-over-voices").unwrap();
            assert!(said.contains('8') && !said.contains('{'), "{code}: {said}");
            if *code != "en" {
                assert_ne!(Some(said), text(SOURCES[ENGLISH], "ppl-names-over-voices"), "{code}");
            }
        }
        assert_eq!([total("de", 1), total("de", 3)], ["1 Person", "3 Personen"]);
        assert_eq!([total("ru", 1), total("ru", 3), total("ru", 5)], ["1 человек", "3 человека", "5 человек"]);
    }

    /// Settings › People on the desktop, as reached from the new meeting's dialog: what shows of its list, an empty
    /// one, a person's name, Latin spelling, role and other names, deleting them and a person with no voiceprint yet,
    /// in every language, not left in English (German showed "Search people", "Delete person"), each with English's
    /// names for what it is given.
    #[test]
    fn the_desktop_people_page_is_in_every_language() {
        const IDS: [&str; 18] = [
            "ppl-search", "ppl-stay-computer-short", "ppl-empty-title", "ppl-empty-hint", "ppl-add-a-person", "ppl-latin", "ppl-role-note",
            "ppl-note-placeholder", "ppl-delete-person-short", "ppl-also-called", "ppl-nicknames-desk", "ppl-alias-placeholder",
            "ppl-delete-person-q", "ppl-delete-person-hint", "ppl-no-voiceprint", "ppl-record-hint", "ppl-record", "ppl-privacy-computer",
        ];
        let english = messages(SOURCES[ENGLISH]);
        let text = |source: &str, id: &str| source.lines().find_map(|l| l.strip_prefix(&format!("{id} = ")).map(str::to_string));
        for ((code, _), source) in LANGUAGES.iter().zip(SOURCES) {
            let own = messages(source);
            for id in IDS {
                assert_eq!(own.get(id), english.get(id), "{code}: {id} is not there, or not with English's names");
                if *code != "en" {
                    assert_ne!(text(source, id), text(SOURCES[ENGLISH], id), "{code}: {id} is English");
                }
            }
        }
        assert!(english["ppl-delete-person-q"].contains("name") && english["ppl-stay-computer-short"].contains("kb"));
    }

    #[test]
    fn counts_take_their_languages_plural() {
        let count = |language: usize, n: usize| {
            let mut args = FluentArgs::new();
            args.set("n", n);
            format(language, "line-count", Some(&args)).unwrap()
        };
        let russian = LANGUAGES.iter().position(|(c, _)| *c == "ru").unwrap();
        assert_eq!(count(ENGLISH, 1), "1 line");
        assert_eq!(count(ENGLISH, 4), "4 lines");
        assert_eq!([count(russian, 1), count(russian, 3), count(russian, 5)], ["1 строка", "3 строки", "5 строк"]);
    }

    #[test]
    fn notes_read_in_the_language_shown_and_are_kept_in_english() {
        let kept = crate::note!("note-moved-to-new-board", t = "Pricing");
        assert_eq!(kept.text, "Moved “Pricing” to a new board");
        let line = serde_json::json!({ "text": kept.text, "manual": true, "note": kept.message });
        // Each language asked for directly: the language shown is shared by every test running at once.
        let chinese = LANGUAGES.iter().position(|(c, _)| *c == "zh-Hans").unwrap();
        assert_eq!(line_text_in(chinese, &line), "把「Pricing」移到了新的一张板");
        // Written as plain text by earlier versions, in either language.
        assert_eq!(line_text_in(chinese, &serde_json::json!({ "text": "Moved “Pricing” to a new board", "manual": true })), "把「Pricing」移到了新的一张板");
        assert_eq!(line_text_in(chinese, &serde_json::json!({ "text": "加上了「One printer for fifteen people?」的下划线", "manual": true })), "加上了「One printer for fifteen people?」的下划线");
        assert_eq!(line_text_in(ENGLISH, &serde_json::json!({ "text": "加上了「One printer for fifteen people?」的下划线", "manual": true })), "Underlined “One printer for fifteen people?”");
        assert_eq!(line_text_in(ENGLISH, &serde_json::json!({ "text": "Removed Highlight on \"a word\"", "manual": true })), "Removed the highlight from “a word”");
        assert_eq!(line_text_in(ENGLISH, &serde_json::json!({ "text": "said as it was", "manual": false })), "said as it was");
        assert_eq!(line_text_in(ENGLISH, &serde_json::json!({ "text": "a note nobody knows", "manual": true })), "a note nobody knows");
    }

    /// A note in brief cuts the words quoted in it, however long, and says which note it is; what was said, and a note
    /// nobody knows, is never cut or put with others.
    #[test]
    fn a_note_in_brief_cuts_only_its_quoted_words() {
        let long = "整段数百字".repeat(80);
        let moved = crate::note!("note-moved-to-new-board", t = long.clone());
        let line = serde_json::json!({ "text": moved.text, "manual": true, "note": moved.message });
        let brief = line_text_cut(ENGLISH, &line, Some(24));
        assert_eq!(brief, format!("Moved “{}…” to a new board", long.chars().take(24).collect::<String>()));
        assert_eq!(line_text_cut(ENGLISH, &line, None), format!("Moved “{long}” to a new board"), "the whole note kept");
        assert_eq!(note_kind(&line).as_deref(), Some("note-moved-to-new-board"));
        // Written as plain text by an earlier version: recognised, and cut the same way.
        let old = serde_json::json!({ "text": format!("Moved “{long}” to a new board"), "manual": true });
        assert_eq!((note_kind(&old).as_deref(), line_text_cut(ENGLISH, &old, Some(24))), (Some("note-moved-to-new-board"), brief));
        let said = serde_json::json!({ "text": long.clone() });
        assert_eq!((note_kind(&said), line_text_cut(ENGLISH, &said, Some(24))), (None, long.clone()));
        let unknown = serde_json::json!({ "text": long.clone(), "manual": true });
        assert_eq!((note_kind(&unknown), line_text_cut(ENGLISH, &unknown, Some(24))), (None, long));
        // A mark's key is short, and stays the key its message chooses by.
        let marked = crate::note!("note-mark-added", mark = "underline", what = "word");
        let marked = serde_json::json!({ "text": marked.text, "manual": true, "note": marked.message });
        assert_eq!(line_text_cut(ENGLISH, &marked, Some(24)), "Underlined “word”");
    }

    #[test]
    fn every_note_reads_in_every_language() {
        for id in NOTES {
            for (language, (code, _)) in LANGUAGES.iter().enumerate() {
                let mut args = serde_json::Map::new();
                for name in ["to", "from", "when", "t", "name", "read", "pages", "boards", "what"] {
                    args.insert(name.into(), serde_json::json!(2));
                }
                args.insert("mark".into(), "underline".into());
                let text = format(language, id, Some(&fluent_args(&args)));
                assert!(text.is_some_and(|t| !t.is_empty()), "{code}: {id}");
            }
        }
    }

    #[test]
    fn a_system_locale_finds_its_language() {
        assert_eq!(LANGUAGES[best("zh-CN")].0, "zh-Hans");
        assert_eq!(LANGUAGES[best("zh_TW.UTF-8")].0, "zh-Hant");
        assert_eq!(LANGUAGES[best("zh-Hant-HK")].0, "zh-Hant");
        assert_eq!(LANGUAGES[best("ja-JP")].0, "ja");
        assert_eq!(LANGUAGES[best("pt-BR")].0, "pt");
        assert_eq!(LANGUAGES[best("nl-NL")].0, "en", "a language there is no file for is English");
    }

    #[test]
    fn values_are_placed_and_a_missing_message_falls_back() {
        let mut args = FluentArgs::new();
        args.set("n", 2);
        assert_eq!(format(ENGLISH, "no-such-message", Some(&args)), None);
        let japanese = LANGUAGES.iter().position(|(c, _)| *c == "ja").unwrap();
        assert_eq!(message_in(japanese, "no-such-message", None), "no-such-message");
    }

    /// The tip on the desktop's line menu button, and what an edit on a board kept without steps says, are in every
    /// language, translated.
    #[test]
    fn the_desktop_line_menu_s_tip_is_in_every_language() {
        let text = |source: &str, id: &str| source.lines().find_map(|l| l.strip_prefix(&format!("{id} = ")).map(str::to_string));
        for id in ["line-menu-hint", "edit-board-unrecorded"] {
            for ((code, _), source) in LANGUAGES.iter().zip(SOURCES) {
                let own = text(source, id);
                assert!(own.as_deref().is_some_and(|t| !t.trim().is_empty()), "{code}: no {id}");
                if *code != "en" {
                    assert_ne!(own, text(SOURCES[ENGLISH], id), "{code}: {id} is English");
                }
            }
        }
    }

    /// The examples a circle's request field and its guidance give, in each language that has them, do what they say
    /// when typed: renaming the one, making the several one topic.
    #[test]
    fn the_circle_examples_are_read_as_they_say() {
        use alcyo_agent::lasso::{typed, Typed};
        let text = |source: &str, id: &str| source.lines().find_map(|l| l.strip_prefix(&format!("{id} = ")).map(str::to_string));
        for (i, (code, _)) in LANGUAGES.iter().enumerate().take(3) {
            let source = SOURCES[i];
            for (id, one) in [("circle-edit-placeholder", false), ("circle-edit-placeholder-one", true), ("circle-group-plain-one", true), ("circle-group-plain-many", false)] {
                let line = text(source, id).unwrap_or_else(|| panic!("{code}: no {id}"));
                // The example: after "例如：", "e.g. " or the guidance's colon, up to its "，或" / ", or" / end.
                let from = ["例如：", "e.g. ", "請用：", "请用：", "these together: "].iter().filter_map(|m| line.find(m).map(|at| at + m.len())).min().unwrap_or(0);
                let example = line[from..].split(['，', '。']).next().unwrap_or_default().split(", or").next().unwrap_or_default().trim_end_matches('.');
                let read = typed(example);
                if one {
                    assert!(matches!(read, Some(Typed::Rename(ref n)) if !n.is_empty()), "{code}: {id}: {example} read as {read:?}");
                } else {
                    assert!(matches!(read, Some(Typed::OneTopic(Some(ref n))) if !n.is_empty()), "{code}: {id}: {example} read as {read:?}");
                }
            }
        }
    }

    /// Messages added for first use and recovery from a failure (no board model, a start that failed, a line that
    /// drew nothing, an untitled meeting, no voice pack) are in every language, translated: not left to English.
    #[test]
    fn the_first_use_messages_are_in_every_language() {
        const IDS: [&str; 8] = ["redraw-no-model", "no-board-model-line-kept", "board-model-did-not-start", "open-board-model-settings", "line-board-unchanged-said", "line-board-unchanged", "vp-listen-needs-pack", "vp-board-model-apart"];
        let text = |source: &str, id: &str| source.lines().find_map(|l| l.strip_prefix(&format!("{id} = ")).map(str::to_string));
        for ((code, _), source) in LANGUAGES.iter().zip(SOURCES) {
            for id in IDS {
                let own = text(source, id);
                assert!(own.as_deref().is_some_and(|t| !t.trim().is_empty()), "{code}: no {id}");
                if *code != "en" {
                    assert_ne!(own, text(SOURCES[ENGLISH], id), "{code}: {id} is English");
                }
            }
        }
    }
}
