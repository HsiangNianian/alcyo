//! Speech about what is circled (iPad feedback 1204, item 7). While something is circled, what is said is a
//! command for it, not a line of the meeting: it never reaches the transcript, the board model's history, the
//! summary or a redraw. The five things the circle card offers, and the other marks, are read here without a
//! model, by their verbs; a verb the recognizer wrote in other characters with the same sound still counts, so
//! 高量 is 高亮. Anything else goes to the model once, held to what can be done to the circled ids
//! ([`ask`]), outside `Session::said`.

use crate::{message, sound, strip_thinking, Provider};
use alcyo_board::graph::{norm, parse_ops, Graph, Op, Ref, Utterance};
use alcyo_board::icons::ICONS;
use anyhow::Result;
use serde_json::{json, Value};

/// What a command does to what is circled.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verb {
    /// A mark on each, by its board name: 高亮, 圈出, 下划线, 星标 or 划掉.
    Mark(&'static str),
    /// Into one group.
    Group,
    /// Made one topic: asked for its name and shown first, as the card's One topic button does, never done unseen.
    Join,
    /// A note beside the first, in the words said after the verb, or none when nothing followed it.
    Note(Option<String>),
    /// Onto a board of their own.
    NewBoard,
    /// Off the board.
    Remove,
}

/// A command read from what was said.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Command {
    pub verb: Verb,
}

impl Command {
    /// The board operations the command makes, the same as the circle card's buttons make. A new board is not an
    /// operation (the app moves the nodes itself), so it makes none.
    pub fn ops(&self, pointed: &[String], group_name: &str, note: &str) -> Vec<Op> {
        let id = |id: &String| Ref::Id(id.clone());
        match &self.verb {
            Verb::Mark(mark) => pointed.iter().map(|p| Op::M(id(p), (*mark).to_string(), None)).collect(),
            Verb::Group => vec![Op::G(group_name.to_string(), pointed.iter().map(id).collect())],
            Verb::Note(text) => pointed.first().map(|first| vec![Op::K(id(first), text.clone().unwrap_or_else(|| note.to_string()))]).unwrap_or_default(),
            Verb::NewBoard | Verb::Join => vec![],
            Verb::Remove => pointed.iter().map(|p| Op::D(id(p))).collect(),
        }
    }
}

/// How a verb is said, and whether a word that only sounds like it counts. Taking something off the board does
/// not: 去掉 must not be heard in 去调研.
struct Way {
    verb: fn() -> Verb,
    zh: &'static [&'static str],
    en: &'static [&'static str],
    by_sound: bool,
}

const WAYS: [Way; 10] = [
    Way { verb: || Verb::Mark("高亮"), zh: &["高亮", "标黄", "标亮", "加亮", "涂黄"], en: &["highlight", "mark yellow"], by_sound: true },
    Way { verb: || Verb::Mark("圈出"), zh: &["圈出", "圈起来"], en: &["circle"], by_sound: true },
    Way { verb: || Verb::Mark("下划线"), zh: &["下划线", "划线", "画线", "画横线"], en: &["underline"], by_sound: true },
    Way { verb: || Verb::Mark("星标"), zh: &["星标", "标星", "加星", "打星"], en: &["star"], by_sound: true },
    Way { verb: || Verb::Mark("划掉"), zh: &["划掉", "画掉", "叉掉", "删除线"], en: &["strike", "strike out", "strike through", "cross out", "cross this out", "cross that out", "cross it out", "cross these out", "cross them out"], by_sound: false },
    Way { verb: || Verb::Group, zh: &["分组", "归一组", "放一组", "编组", "成一组", "分一组"], en: &["group"], by_sound: true },
    // Merging is making one topic, as typing it is: only by its own characters, and only ever to be confirmed.
    Way { verb: || Verb::Join, zh: &["合并", "合成一个", "合为一个", "合併", "合成一個", "合為一個"], en: &["merge", "one topic"], by_sound: false },
    Way { verb: || Verb::Note(None), zh: &["备注", "批注", "写上", "注上", "加注", "備註"], en: &["note", "write"], by_sound: true },
    Way { verb: || Verb::NewBoard, zh: &["新白板", "单独一张", "新的白板", "单独拿出来", "另一张板"], en: &["new board", "separate board", "own board"], by_sound: true },
    Way { verb: || Verb::Remove, zh: &["删掉", "删除", "去掉", "拿掉", "不要了"], en: &["remove", "delete"], by_sound: false },
];

/// Words before a verb that turn it around: 不要高亮, 别删掉.
const NOT_ZH: [char; 4] = ['不', '别', '没', '勿'];
const NOT_EN: [&str; 4] = ["not", "don't", "dont", "never"];

/// Where a verb was found, and whether by its own characters or only by its sound.
struct Found {
    at: usize,
    exact: bool,
    way: usize,
    /// Where the verb ends, in characters, for a note's words.
    end: usize,
}

fn chinese_matches(chars: &[char], way: usize, w: &Way, out: &mut Vec<Found>) {
    for word in w.zh {
        let verb: Vec<char> = word.chars().collect();
        let n = verb.len();
        for at in 0..chars.len().saturating_sub(n - 1) {
            let window = &chars[at..at + n];
            let exact = window == verb.as_slice();
            let alike = !exact && w.by_sound && window.iter().all(|c| sound::is_han(*c)) && {
                let (a, b): (String, String) = (window.iter().collect(), verb.iter().collect());
                sound::sound_alike(&a, &b)
            };
            if !(exact || alike) {
                continue;
            }
            // 不 just before, or two before with one between (不要高亮, 别去删掉).
            let negated = chars[at.saturating_sub(2)..at].iter().any(|c| NOT_ZH.contains(c)) && !word.starts_with('不');
            if !negated {
                out.push(Found { at, exact, way, end: at + n });
            }
        }
    }
}

fn english_matches(text: &str, way: usize, w: &Way, out: &mut Vec<Found>) {
    // Words with where each ends, in characters of the whole text.
    let mut words: Vec<(String, usize, usize)> = vec![];
    let mut start = None;
    for (i, c) in text.chars().chain([' ']).enumerate() {
        match (c.is_ascii_alphanumeric() || c == '\'', start) {
            (true, None) => start = Some(i),
            (false, Some(s)) => {
                words.push((text.chars().skip(s).take(i - s).collect::<String>().to_lowercase(), s, i));
                start = None;
            }
            _ => {}
        }
    }
    for verb in w.en {
        let key = sound::squeeze(verb);
        let n = verb.split_whitespace().count();
        // A verb may be heard as more words than it is: "high light".
        for size in n..=n + 1 {
            for at in 0..words.len().saturating_sub(size - 1) {
                let said = words[at..at + size].iter().map(|w| w.0.as_str()).collect::<Vec<_>>().join(" ");
                let squeezed = sound::squeeze(&said);
                // "highlighted", "grouping": the verb with an ending, but not "start" for "star".
                let exact = squeezed == key || (size == n && ["s", "es", "d", "ed", "ing"].iter().any(|e| squeezed == format!("{key}{e}")));
                // "hi light".
                let alike = !exact && w.by_sound && sound::said_alike(&said, verb);
                if !(exact || alike) {
                    continue;
                }
                let negated = at > 0 && NOT_EN.contains(&words[at - 1].0.as_str());
                if !negated {
                    out.push(Found { at: words[at].1, exact, way, end: words[at + size - 1].2 });
                }
            }
        }
    }
}

/// The words of a note: what follows its verb, without the "一下：" or "that" before them or the full stop after.
fn note_words(rest: &str) -> Option<String> {
    let mut s = rest.trim();
    loop {
        let before = s;
        for lead in ["一下", "一个", "一句", "说", "：", ":", "，", ",", "、", "that", "saying"] {
            if let Some(after) = s.strip_prefix(lead) {
                // An English word only as a whole word.
                if lead.is_ascii() && lead.chars().all(|c| c.is_ascii_alphabetic()) && after.chars().next().is_some_and(|c| c.is_ascii_alphanumeric()) {
                    continue;
                }
                s = after.trim_start();
            }
        }
        if s == before {
            break;
        }
    }
    let s = s.trim_end_matches(['。', '.', '！', '!', '，', ',', '…']).trim().trim_matches(['“', '”', '"', '「', '」']).trim();
    (!s.is_empty()).then(|| s.chars().take(40).collect())
}

/// What `text`, said while `pointed` is circled, asks to be done to it: the first verb said in its own words, or
/// failing any, the first that only sounds like one. None when nothing is circled or no verb was heard; the
/// model may still make sense of it ([`ask`]).
pub fn command(text: &str, pointed: &[String]) -> Option<Command> {
    if pointed.is_empty() || text.trim().is_empty() {
        return None;
    }
    let chars: Vec<char> = text.chars().collect();
    let mut found = vec![];
    for (i, way) in WAYS.iter().enumerate() {
        chinese_matches(&chars, i, way, &mut found);
        english_matches(text, i, way, &mut found);
    }
    let best = found.into_iter().min_by_key(|f| (!f.exact, f.at, std::cmp::Reverse(f.end)))?;
    let verb = match (WAYS[best.way].verb)() {
        Verb::Note(_) => Verb::Note(note_words(&chars[best.end..].iter().collect::<String>())),
        verb => verb,
    };
    Some(Command { verb })
}

/// The marks the model may make, as the board names them.
const MARKS: [&str; 5] = ["划掉", "圈出", "下划线", "星标", "高亮"];

/// The grammar of a command's answer: only what can be done to what is circled, and only to the circled ids.
pub fn grammar(pointed: &[String], english: bool) -> String {
    let name_max = if english { 48 } else { 20 };
    let mut ids: Vec<String> = pointed.iter().map(|id| format!("\"{id}\"")).collect();
    ids.sort_by_key(|id| std::cmp::Reverse(id.len()));
    let alt = |xs: &[&str]| xs.iter().map(|x| format!("\"{x}\"")).collect::<Vec<_>>().join(" | ");
    [
        "root ::= \"-\" | op (\"\\n\" op){0,5}".to_string(),
        "op ::= m | gr | k | d | r | i | a".into(),
        format!("m ::= \"M \" ref \" \" ({})", alt(&MARKS)),
        "gr ::= \"G \" name (\" \" ref){1,6}".into(),
        "k ::= \"K \" ref \" \" name".into(),
        "d ::= \"D \" ref".into(),
        "r ::= \"R \" ref \" \" name".into(),
        format!("i ::= \"I \" ref \" \" ({})", alt(&ICONS)),
        "a ::= \"A \" ref \" \" name".into(),
        format!("ref ::= {}", ids.join(" | ")),
        format!("name ::= \"「\" [^「」\\n]{{1,{name_max}}} \"」\""),
    ]
    .join("\n")
}

/// The language of a circle-and-speak prompt, inferred from the instruction and circled labels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PromptLang {
    Zh,
    En,
    Ja,
}

fn is_kana(c: char) -> bool {
    matches!(c as u32, 0x3040..=0x309F | 0x30A0..=0x30FF | 0xFF65..=0xFF9F)
}

fn prompt_lang(graph: &Graph, text: &str, pointed: &[String]) -> PromptLang {
    let labels: Vec<&str> = pointed
        .iter()
        .filter_map(|id| graph.nodes.iter().find(|n| &n.id == id))
        .map(|n| n.label.as_str())
        .collect();
    if text.chars().any(is_kana) || (!text.chars().any(sound::is_han) && labels.iter().any(|l| l.chars().any(is_kana))) {
        return PromptLang::Ja;
    }
    let has_ascii = text.chars().any(|c| c.is_ascii_alphabetic());
    let texts = std::iter::once(text).chain(labels.iter().copied());
    if alcyo_board::graph::is_english(texts) || (has_ascii && !text.chars().any(sound::is_han)) {
        PromptLang::En
    } else {
        PromptLang::Zh
    }
}

const SYSTEM: &str = "有人在白板上圈中了几样东西，然后说了一句话。这句话是对圈中的东西下的指令，不是会议内容。\
把指令写成操作，一行一条，不解释。只能用下面这些，甲乙只能是圈中的编号：\n\
M 甲 划掉|圈出|下划线|星标|高亮   标记\n\
G 「组名」 甲 乙   放进同一组\n\
K 甲 「备注」   在甲旁边写一句\n\
D 甲   删除\n\
R 甲 「新名字」   改名\n\
I 甲 数据库|表格|手机|人|服务器|文档|云|图表|消息|待办|完成   配一个图标\n\
A 甲 「别名」   记一个别名\n\
-   听不出要做什么，或者这句话不是在说圈中的东西";

const SYSTEM_EN: &str = "Someone circled items on a whiteboard and gave an instruction about them. \
This instruction applies only to the circled items, not to the meeting transcript.\n\
Output operations only, one per line, with no explanation. Use only the forms below and only circled IDs for ID/ID1/ID2.\n\
Keep group names, notes, new names, and aliases in English (never translate into Chinese), wrapped in 「」.\n\
M ID 划掉|圈出|下划线|星标|高亮   mark (划掉=strike out, 圈出=circle, 下划线=underline, 星标=star, 高亮=highlight)\n\
G 「group name」 ID1 ID2   put into one group\n\
K ID 「note」   add a short note beside ID\n\
D ID   delete\n\
R ID 「new name」   rename\n\
I ID 数据库|表格|手机|人|服务器|文档|云|图表|消息|待办|完成   add icon (database|table|phone|person|server|document|cloud|chart|message|todo|done)\n\
A ID 「alias」   record an alias\n\
-   unclear or not about the circled items";

const SYSTEM_JA: &str = "ホワイトボード上の項目を囲んだうえで、それに対する指示が出されました。これは会議の発言ではなく、囲まれた項目への操作指示です。\n\
操作のみを1行に1つ出力し、説明は書かないでください。下の形式と囲まれた項目のIDのみを使い、グループ名・メモ・新しい名前・別名は日本語で「」に入れてください：\n\
M ID 划掉|圈出|下划线|星标|高亮   マーク（划掉=取り消し線、圈出=丸で囲む、下划线=下線、星标=スター、高亮=ハイライト）\n\
G 「グループ名」 ID1 ID2   同じグループにまとめる\n\
K ID 「メモ」   IDの横に短いメモを添える\n\
D ID   削除\n\
R ID 「新しい名前」   名前を変更\n\
I ID 数据库|表格|手机|人|服务器|文档|云|图表|消息|待办|完成   アイコン（データベース|表|スマホ|人|サーバー|文書|クラウド|グラフ|メッセージ|Todo|完了）\n\
A ID 「別名」   別名を記録\n\
-   何をするか分からない、または囲まれた項目への指示ではない";

fn system_prompt(lang: PromptLang) -> &'static str {
    match lang {
        PromptLang::Zh => SYSTEM,
        PromptLang::En => SYSTEM_EN,
        PromptLang::Ja => SYSTEM_JA,
    }
}

fn canonical_mark(mark: &str) -> Option<&'static str> {
    let trimmed = mark.trim();
    if MARKS.contains(&trimmed) {
        return MARKS.iter().copied().find(|m| *m == trimmed);
    }
    match trimmed.to_ascii_lowercase().as_str() {
        "strike" | "strike out" | "strike through" | "strikeout" | "struck out" | "cross out" | "取り消し線" | "打ち消し" => Some("划掉"),
        "circle" | "circled" | "丸" | "囲む" => Some("圈出"),
        "underline" | "underlined" | "下線" => Some("下划线"),
        "star" | "starred" | "星" | "スター" => Some("星标"),
        "highlight" | "highlighted" | "ハイライト" => Some("高亮"),
        _ => None,
    }
}

fn canonical_icon(icon: &str) -> Option<&'static str> {
    let trimmed = icon.trim();
    if ICONS.contains(&trimmed) {
        return ICONS.iter().copied().find(|i| *i == trimmed);
    }
    match trimmed.to_ascii_lowercase().as_str() {
        "database" | "データベース" => Some("数据库"),
        "table" | "表" => Some("表格"),
        "phone" | "スマホ" => Some("手机"),
        "person" | "人" => Some("人"),
        "server" | "サーバー" => Some("服务器"),
        "document" | "文書" => Some("文档"),
        "cloud" | "クラウド" => Some("云"),
        "chart" | "グラフ" => Some("图表"),
        "message" | "メッセージ" => Some("消息"),
        "todo" | "to-do" => Some("待办"),
        "done" | "完了" => Some("完成"),
        _ => None,
    }
}

/// Normalize English/Japanese mark and icon words emitted by a model to canonical op tokens
/// before `parse_ops` validates them.
fn normalize_reply_aliases(reply: &str) -> String {
    const MARK_ALIASES: &[(&str, &str)] = &[
        ("strike through", "划掉"),
        ("strike out", "划掉"),
        ("struck out", "划掉"),
        ("cross out", "划掉"),
        ("strikeout", "划掉"),
        ("strike", "划掉"),
        ("取り消し線", "划掉"),
        ("打ち消し", "划掉"),
        ("underlined", "下划线"),
        ("underline", "下划线"),
        ("下線", "下划线"),
        ("highlighted", "高亮"),
        ("highlight", "高亮"),
        ("ハイライト", "高亮"),
        ("circled", "圈出"),
        ("circle", "圈出"),
        ("丸", "圈出"),
        ("囲む", "圈出"),
        ("starred", "星标"),
        ("star", "星标"),
        ("スター", "星标"),
        ("星", "星标"),
    ];
    reply
        .lines()
        .map(|line| {
            let t = line.trim();
            if let Some(rest) = t.strip_prefix("M ") {
                if let Some((id, tail)) = rest.split_once(char::is_whitespace) {
                    let tail_trimmed = tail.trim_start();
                    let tail_lower = tail_trimmed.to_ascii_lowercase();
                    for (alias, canon) in MARK_ALIASES {
                        if tail_lower.starts_with(alias) {
                            let after = &tail_trimmed[alias.len()..];
                            if after.is_empty() || after.starts_with(char::is_whitespace) {
                                return format!("M {id} {canon}{after}");
                            }
                        }
                    }
                }
            } else if let Some(rest) = t.strip_prefix("I ") {
                if let Some((id, icon)) = rest.split_once(char::is_whitespace) {
                    if let Some(canon) = canonical_icon(icon) {
                        return format!("I {id} {canon}");
                    }
                }
            }
            line.to_string()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Keep what the answer does to the circled ids, in the ways a command may.
fn allowed(ops: Vec<Op>, pointed: &[String]) -> Vec<Op> {
    let circled = |r: &Ref| matches!(r, Ref::Id(id) if pointed.contains(id));
    ops.into_iter()
        .filter_map(|op| match op {
            Op::M(r, mark, cap) if circled(&r) => canonical_mark(&mark).map(|m| Op::M(r, m.to_string(), cap)),
            Op::G(name, refs) if !refs.is_empty() && refs.iter().all(circled) => Some(Op::G(name, refs)),
            Op::K(r, s) if circled(&r) => Some(Op::K(r, s)),
            Op::D(r) if circled(&r) => Some(Op::D(r)),
            Op::R(r, s) if circled(&r) => Some(Op::R(r, s)),
            Op::Spelled(r, s) if circled(&r) => Some(Op::Spelled(r, s)),
            Op::A(r, s) if circled(&r) => Some(Op::A(r, s)),
            Op::I(r, icon) if circled(&r) => canonical_icon(&icon).map(|i| Op::I(r, i.to_string())),
            _ => None,
        })
        .collect()
}

/// What a request typed over a circle may do, before it is shown: nothing past the circle. A group is always a new
/// one ([`fresh_groups`]), so it never joins one elsewhere; something is only taken off the board when all under it
/// was circled too. Everything else is held to the circled ids as ever ([`allowed`]).
pub fn within_circle(graph: &Graph, ops: Vec<Op>, pointed: &[String]) -> Vec<Op> {
    let ops = allowed(ops, pointed).into_iter().filter(|op| !matches!(op, Op::D(Ref::Id(id)) if !graph.subtree(id).iter().all(|d| pointed.contains(d)))).collect();
    fresh_groups(graph, ops)
}

/// How many things not circled a command would take off the board with what is circled: an `Op::D` takes all under
/// it (`Graph::apply`). None, and every removal is of circled things only.
pub fn removes_uncircled(graph: &Graph, ops: &[Op], pointed: &[String]) -> usize {
    let mut gone = std::collections::HashSet::new();
    for op in ops {
        // Held to the circle first ([`allowed`]), a removal names a circled id.
        if let Op::D(Ref::Id(id)) = op {
            gone.extend(graph.subtree(id).into_iter().filter(|d| !pointed.contains(d)));
        }
    }
    gone.len()
}

/// A command over a circle, from a button, a verb said, or the model's reading of what was said, held to the circle
/// as a whole: what touches anything not circled is left out ([`allowed`]); a group is a new one ([`fresh_groups`]);
/// and a removal that would take something not circled with it is not done at all, rather than in part. `Err` is
/// how many such things there are, to say why.
pub fn held_to_circle(graph: &Graph, ops: Vec<Op>, pointed: &[String]) -> Result<Vec<Op>, usize> {
    let ops = allowed(ops, pointed);
    match removes_uncircled(graph, &ops, pointed) {
        0 => Ok(fresh_groups(graph, ops)),
        n => Err(n),
    }
}

/// Groups made new, whatever they are called: one named as a group on the board already is (`Graph::apply` matches
/// group names by [`norm`]) is given a fresh name instead, so it never joins that group and what is in it. One
/// command's groups of the same name stay one group.
pub fn fresh_groups(graph: &Graph, ops: Vec<Op>) -> Vec<Op> {
    let mut renamed: Vec<(String, String)> = vec![];
    let mut made = graph.clone();
    ops.into_iter()
        .map(|op| match op {
            Op::G(name, members) => {
                let key = norm(&name);
                let fresh = match renamed.iter().find(|(k, _)| *k == key) {
                    Some((_, fresh)) => fresh.clone(),
                    None => {
                        let fresh = fresh_group_name(&made, &name);
                        made.groups.push(alcyo_board::graph::Group { id: String::new(), label: fresh.clone() });
                        renamed.push((key, fresh.clone()));
                        fresh
                    }
                };
                Op::G(fresh, members)
            }
            op => op,
        })
        .collect()
}

/// A group's name not yet used on `graph`, as `Graph::apply` compares them ([`norm`]: case, spaces and punctuation
/// aside): `base`, else `base 2`, `base 3` and on, so a group made of what is circled never joins one elsewhere.
pub fn fresh_group_name(graph: &Graph, base: &str) -> String {
    let taken = |name: &str| graph.groups.iter().any(|g| norm(&g.label) == norm(name));
    if !taken(base) {
        return base.to_string();
    }
    (2..).map(|n| format!("{base} {n}")).find(|name| !taken(name)).expect("some number is free")
}

/// A typed request that is plainly one of these, read without a model.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Typed {
    /// Make what is circled one topic, named as given if it was.
    OneTopic(Option<String>),
    /// Give the one circled thing this name.
    Rename(String),
    /// A note beside the first circled, in these words exactly as typed: its prefix said it is one.
    Note(String),
}

/// What says a typed request is a note, before its words: the card's own words for one, in each script it knows.
const NOTE_LEADS: [&str; 8] = ["备注", "批注", "注上", "加注", "写上", "備註", "note", "write"];

/// The words of a note typed with its lead (`NOTE_LEADS`): what follows it, past a colon or spaces, exactly as typed.
/// An English lead is a word of its own ("note that…", "note: …", not "notebook"); a Chinese one may run straight on
/// ("备注说明书…"). None when it is not such a lead, or nothing with a letter or digit follows.
fn typed_note(t: &str, lower: &str) -> Option<Option<String>> {
    let lead = NOTE_LEADS.iter().find(|lead| lower.starts_with(**lead))?;
    let rest = &t[lead.len()..];
    if lead.is_ascii() && rest.chars().next().is_some_and(|c| c.is_alphanumeric() || c == '\'' || c == '-') {
        return None;
    }
    let words = rest.trim_start();
    let words = words.strip_prefix(['：', ':']).unwrap_or(words).trim();
    Some(words.chars().any(char::is_alphanumeric).then(|| words.to_string()))
}

/// The one name quoted in `rest` (「」, “” or ""), if there is just one: more, and which is meant is not guessed.
fn one_quoted(rest: &str) -> Result<Option<String>, ()> {
    let mut found = quoted(rest).into_iter().map(|q| rest[q].trim()).filter(|q| !q.is_empty());
    match (found.next(), found.next()) {
        (None, _) => Ok(None),
        (Some(q), None) => Ok(Some(q.to_string())),
        _ => Err(()),
    }
}

/// Where the words inside each closed quote in `t` are (「」, “” or ""), as byte ranges: each kind read once through.
fn quoted(t: &str) -> Vec<std::ops::Range<usize>> {
    let mut spans = vec![];
    for (open, close) in [('「', '」'), ('“', '”'), ('"', '"')] {
        let mut from = 0;
        while let Some(o) = t[from..].find(open) {
            let start = from + o + open.len_utf8();
            let Some(c) = t[start..].find(close) else { break };
            spans.push(start..start + c);
            from = start + c + close.len_utf8();
        }
    }
    spans
}

/// Read a typed request that says to make the circled one topic ("把这两项合为一个主题", "make it one topic") or to
/// rename it ("改名为登录与注册", "rename to Sign-in"). None for anything else, for [`command`] and the model, and
/// for one said not to be done ([`request`] tells those apart).
pub fn typed(text: &str) -> Option<Typed> {
    read_typed(text).and_then(Result::ok)
}

/// [`typed`], and Err when what it asks is said not to be done ("不要把它们合为一个主题", "don't make it one topic") or
/// names more than one ("改名为「B」或「C」"): not done, and not for the model either.
fn read_typed(text: &str) -> Option<Result<Typed, ()>> {
    let t = text.trim();
    // A note typed as one, "备注：", "备注 ", "备注…" or "note that…": its words exactly as typed, whatever they say
    // ("备注：不要合并成一个主题", "备注：删掉旧版"), nothing taken off their start or end nor cut short, as speech's words
    // are (note_words would make 说明书 明书). A lead with nothing after it is the card's Note: [`command`] writes it.
    match typed_note(t, &t.to_ascii_lowercase()) {
        Some(note) => note.map(|words| Ok(Typed::Note(words))),
        None => read_asked(t, &unquoted(t)),
    }
}

/// [`read_typed`] past a note: one topic or a rename, looked for in `m`, `t` with its quotes blanked ([`unquoted`]),
/// as quotes hold names (改名为「合为一个主题」); each place in `m` is the same place in `t`.
fn read_asked(t: &str, m: &str) -> Option<Result<Typed, ()>> {
    // ASCII only, so each byte stays where it was in `m` and a place found in one is a place in the other.
    let lower_m = m.to_ascii_lowercase();
    let m_chars: Vec<char> = m.chars().collect();
    // Said not to in the clause it is asked in ("不要改名为…", "don't make it one topic"): a name may hold such words
    // ("改名为不锈钢"), and another clause says nothing of it ("不要删除，合为一个主题…", "不同方面，合为…").
    let turned = |at: usize| said_not(&clause_before(&m_chars, m[..at].chars().count()));
    let topic_at = ["一个主题", "一个话题", "同一个主题", "一个标题下", "一個主題", "一個話題", "同一個主題", "一個標題下"].iter().filter_map(|w| m.find(w)).min();
    let joined_at = ["合", "并", "併", "归", "歸", "放", "变", "變", "成"].iter().filter_map(|w| m.find(w)).min();
    let one_topic = match (topic_at, joined_at) {
        (Some(a), Some(b)) => Some(a.min(b)),
        _ => ["one topic", "single topic", "under a topic", "into a topic"].iter().filter_map(|w| lower_m.find(w)).min(),
    };
    // Renaming, where it is said before any one topic.
    const RENAME_ZH: [&str; 10] = ["改名为", "改名成", "改名叫", "重命名为", "改叫", "名字改成", "名字改为", "改名為", "重新命名為", "名字改為"];
    const RENAME_EN: [&str; 3] = ["rename to ", "rename it to ", "call it "];
    let rename = RENAME_ZH.iter().filter_map(|lead| m.find(lead).map(|at| (at, at + lead.len()))).chain(RENAME_EN.iter().filter_map(|lead| lower_m.find(lead).map(|at| (at, at + lead.len())))).min();
    if let Some(at) = one_topic.filter(|at| rename.is_none_or(|(r, _)| *at < r)) {
        if turned(at) {
            return Some(Err(()));
        }
        // Its name only as quoted after it is asked: what is quoted before is what is circled (把「A」和「B」合为…);
        // more than one after, none is guessed, and the alert asks for it.
        return Some(Ok(Typed::OneTopic(one_quoted(&t[at..]).ok().flatten())));
    }
    let (at, end) = rename?;
    if turned(at) {
        return Some(Err(()));
    }
    // The name after the lead: the one quoted there, whatever was quoted before it (「A」改名为「B」); more than one
    // there, none is guessed; else its words, without the colon, quotes or full stop round them.
    let rest = &t[end..];
    let name = match one_quoted(rest) {
        Ok(Some(name)) => name,
        Ok(None) => rest.trim().trim_matches(['：', ':', '“', '”', '"', '。', '.']).trim().to_string(),
        Err(()) => return Some(Err(())),
    };
    (!name.is_empty()).then_some(Ok(Typed::Rename(name)))
}

/// What a request typed over a circle asks, read here, with no model: the one way the iPad's request field and its
/// "goes where" note both read it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Request {
    /// One topic, a rename or a note, typed as such ([`typed`]).
    Typed(Typed),
    /// What a card's button does, plainly asked.
    Command(Command),
    /// It speaks of what the card does, but not plainly: said not to ("请不要把这些内容删除"), a removal that is not
    /// plainly of all of it ("只删除第一项", "是否删除？"), a name of several, or too long to read here. Nothing is
    /// done and nothing sent: the words stay, to change, or the card's own buttons do it.
    Unclear,
    /// Nothing the card does: for the model, only once where it goes was said and Send tapped.
    Model,
}

/// Read what was typed over `pointed` ([`Request`]). Unlike speech ([`command`]), a verb is taken only as written,
/// outside quotes, and where its own clause does not say not to; and a removal only when the whole request plainly
/// says to take all of it off ([`plain_words`]).
pub fn request(text: &str, pointed: &[String]) -> Request {
    let t = text.trim();
    // As read_typed reads it, with the quotes blanked once for all that follows.
    let note = typed_note(t, &t.to_ascii_lowercase());
    if let Some(Some(words)) = &note {
        return Request::Typed(Typed::Note(words.clone()));
    }
    let m = unquoted(t);
    match note.map_or_else(|| read_asked(t, &m), |_| None) {
        Some(Ok(typed)) => return Request::Typed(typed),
        Some(Err(())) => return Request::Unclear,
        None => {}
    }
    if pointed.is_empty() || t.is_empty() {
        return Request::Model;
    }
    // Read on every frame the field is shown (its "goes where" note): a long request is not searched verb by verb,
    // and one speaking of what the card does is left to be put plainly.
    if t.chars().count() > MAX_READ_HERE {
        return if mentions_a_verb(&m) { Request::Unclear } else { Request::Model };
    }
    let chars: Vec<char> = m.chars().collect();
    let mut found = vec![];
    for (i, way) in WAYS.iter().enumerate() {
        chinese_matches(&chars, i, way, &mut found);
        english_matches(&m, i, way, &mut found);
    }
    // Typed, a verb is as written: a word only sounding like one is speech's ("not" is no "note").
    found.retain(|f| f.exact && !said_not(&clause_before(&chars, f.at)));
    let Some(best) = found.iter().min_by_key(|f| (!f.exact, f.at, std::cmp::Reverse(f.end))) else {
        return if mentions_a_verb(&m) { Request::Unclear } else { Request::Model };
    };
    let verb = match (WAYS[best.way].verb)() {
        // A note asked for, not one spoken of ("without deleting the notes").
        Verb::Note(_) if !plain_words(&chars[..best.at], &PLAIN_BEFORE_ZH, &PLAIN_BEFORE_EN) => return Request::Unclear,
        Verb::Note(_) => Verb::Note(note_words(&t.chars().skip(best.end).collect::<String>())),
        Verb::Remove if found.len() != 1 || m != t || !plain_words(&chars[..best.at], &PLAIN_BEFORE_ZH, &PLAIN_BEFORE_EN) || !plain_words(&chars[best.end..], &REMOVE_AFTER_ZH, &REMOVE_AFTER_EN) => return Request::Unclear,
        verb => verb,
    };
    Request::Command(Command { verb })
}

/// The longest request read here, in characters, past a note's lead (a note is read whole, however long).
const MAX_READ_HERE: usize = 120;

/// What may stand round a removal typed for it to plainly mean all that is circled: "删掉", "请把这些删除", "这几个不要了",
/// "delete these", "please remove them"; and before a note asked for ("把这些备注一下…"). Anything else round it
/// ("只删除第一项", "是否删除？", "不允许删除", "删除方案是什么", "delete the first one", "without deleting…") is not read
/// as one: what else it says is not guessed.
const PLAIN_BEFORE_ZH: [&str; 14] = ["请", "帮我", "麻烦", "把", "将", "这些", "这几项", "这几个", "这几条", "它们", "全部", "都", "内容", "圈中的"];
const REMOVE_AFTER_ZH: [&str; 8] = ["掉", "吧", "了", "全部", "它们", "这些", "这几项", "这几个"];
const PLAIN_BEFORE_EN: [&str; 1] = ["please"];
const REMOVE_AFTER_EN: [&str; 8] = ["these", "them", "all", "of", "it", "the", "items", "everything"];

/// Whether `words`, beside a verb, are only those `zh` or `en` allow (e.g. [`PLAIN_BEFORE_ZH`]), past spaces and
/// punctuation, with nothing asked ("？").
fn plain_words(words: &[char], zh: &[&str], en: &[&str]) -> bool {
    if words.iter().any(|c| matches!(c, '？' | '?')) {
        return false;
    }
    let mut rest: String = words.iter().filter(|c| !c.is_whitespace() && !matches!(c, '，' | ',' | '。' | '.' | '！' | '!' | '、' | '：' | ':')).collect();
    if rest.is_ascii() {
        let lower: String = words.iter().collect::<String>().to_ascii_lowercase();
        return lower.split(|c: char| !c.is_ascii_alphanumeric()).filter(|w| !w.is_empty()).all(|w| en.contains(&w));
    }
    while let Some(word) = zh.iter().find(|w| rest.starts_with(**w)) {
        rest.drain(..word.len());
    }
    rest.is_empty()
}

/// Words that say not to, before what they turn around: whole words, so 不同, 不少 or 区别 say nothing of the kind.
const NO_ZH: [&str; 15] = ["不要", "不用", "不必", "不想", "不能", "不许", "不准", "不该", "不应", "不需", "别", "勿", "没有", "没", "甭"];
const NO_EN: [&str; 10] = ["not", "don't", "dont", "never", "no", "cannot", "can't", "won't", "shouldn't", "mustn't"];
/// 别 in a word of its own (分别, 特别, 区别, 别的…) is no "don't".
const BIE_IN_A_WORD: [char; 12] = ['分', '特', '区', '类', '个', '识', '告', '差', '级', '派', '鉴', '辨'];
/// Where a clause ends.
const CLAUSE_ENDS: [char; 11] = ['，', ',', '。', '.', '；', ';', '！', '!', '？', '?', '\n'];

/// Whether `words` say not to: one of `NO_ZH` or `NO_EN`, or a 不 just before what follows them (不合并).
fn said_not(words: &str) -> bool {
    let w = words.trim_end();
    let in_a_word = |at: usize| w[..at].chars().next_back().is_some_and(|p| BIE_IN_A_WORD.contains(&p)) || w[at + '别'.len_utf8()..].starts_with('的');
    let zh = NO_ZH.iter().any(|no| w.match_indices(no).any(|(at, _)| *no != "别" || !in_a_word(at)));
    let en = w.split(|c: char| !c.is_ascii_alphanumeric() && c != '\'' && c != '’').any(|word| NO_EN.iter().any(|no| word.replace('’', "'").eq_ignore_ascii_case(no)));
    zh || en || w.ends_with('不')
}

/// The words before the character `at` in its own clause.
fn clause_before(chars: &[char], at: usize) -> String {
    let from = chars[..at].iter().rposition(|c| CLAUSE_ENDS.contains(c)).map_or(0, |i| i + 1);
    chars[from..at].iter().collect()
}

/// Whether one of the card's verbs is written here at all, as its own characters or whole English words, however
/// turned around.
fn mentions_a_verb(m: &str) -> bool {
    let lower = m.replace('’', "'").to_ascii_lowercase();
    let words: Vec<&str> = lower.split(|c: char| !c.is_ascii_alphanumeric() && c != '\'').filter(|w| !w.is_empty()).collect();
    let spaced = format!(" {} ", words.join(" "));
    WAYS.iter().any(|w| w.zh.iter().any(|v| m.contains(v)) || w.en.iter().any(|v| spaced.contains(&format!(" {v} "))))
}

/// `t` with what is quoted in it ([`quoted`]) blanked, each character by one as long in UTF-8, so a place in one is
/// the same place, in bytes or characters, in the other. Once through `t`, the quotes in order of where they open,
/// however many, and however their kinds overlap.
fn unquoted(t: &str) -> String {
    let mut spans = quoted(t);
    spans.sort_unstable_by_key(|s| s.start);
    let mut spans = spans.into_iter().peekable();
    // Blanked up to here: the furthest end of a quote opened by now.
    let mut until = 0;
    t.char_indices()
        .map(|(i, c)| {
            while let Some(s) = spans.next_if(|s| s.start <= i) {
                until = until.max(s.end);
            }
            match (i < until, c.len_utf8()) {
                (false, _) => c,
                (true, 1) => '_',
                (true, 2) => '¦',
                (true, 3) => '□',
                (true, _) => '\u{1F532}',
            }
        })
        .collect()
}

/// What a command over a circle, said or typed, is asked with: the circled things' own words and the request, nothing else of
/// the board and nothing of the meeting ([`ask`]).
pub fn circled_request(graph: &Graph, text: &str, pointed: &[String]) -> String {
    let lang = prompt_lang(graph, text, pointed);
    let circled: Vec<String> = pointed
        .iter()
        .filter_map(|id| graph.nodes.iter().find(|n| &n.id == id))
        .map(|n| {
            let label: String = n.label.chars().take(80).collect();
            match lang {
                PromptLang::En => format!("{} ({label})", n.id),
                PromptLang::Zh | PromptLang::Ja => format!("{}（{label}）", n.id),
            }
        })
        .collect();
    match lang {
        PromptLang::Zh => format!("圈中的：{}\n指令：{text}", circled.join("、")),
        PromptLang::En => format!("Circled: {}\nInstruction: {text}", circled.join(", ")),
        PromptLang::Ja => format!("囲まれた項目：{}\n指示：{text}", circled.join("、")),
    }
}

/// What came of a command over a circle made on the board itself ([`make_circled`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Circled {
    /// Made, as one change.
    Made,
    /// Nothing of it was left to make: nothing is changed, so there is nothing to undo.
    Nothing,
    /// It would have taken off this many things not circled: nothing is changed.
    Uncircled(usize),
}

/// Make a command over a circle on `graph`, held to the circle ([`held_to_circle`]) against `graph` itself: the board
/// the change is made to, under the lock it is made in (`Session::edit_circled`), not a view of it that may be a batch
/// behind. A line drawn under something circled since it was circled is not taken with it. All of it or none.
pub fn make_circled(graph: &mut Graph, ops: Vec<Op>, pointed: &[String]) -> Circled {
    match held_to_circle(graph, ops, pointed) {
        Err(n) => Circled::Uncircled(n),
        Ok(ops) if ops.is_empty() => Circled::Nothing,
        Ok(ops) => {
            graph.apply(&ops);
            Circled::Made
        }
    }
}

/// The model's reading of a command no verb matched ("rename it to 鉴权"), said or typed over a circle: one turn on
/// its own, never in the meeting's history, given the command and what is circled alone ([`circled_request`]), no
/// other part of the board nor how it is linked; held to [`grammar`]. Empty when it heard nothing to do.
pub fn ask(provider: &Provider, graph: &Graph, text: &str, pointed: &[String]) -> Result<Vec<Op>> {
    let lang = prompt_lang(graph, text, pointed);
    let english = matches!(lang, PromptLang::En);
    let messages: Vec<Value> = vec![
        json!({ "role": "system", "content": system_prompt(lang) }),
        json!({ "role": "user", "content": circled_request(graph, text, pointed) }),
    ];
    let reply = provider.call_held(messages, grammar(pointed, english))?;
    let normalized = normalize_reply_aliases(strip_thinking(message(&reply)?));
    Ok(allowed(parse_ops(&normalized), pointed))
}

/// The words a command wrote on the board, with people written by name as a turn's are (`alcyo_board::names`):
/// a note's or a new name's 我, you, a nickname or a misheard name become the person. Who said the command is not
/// known, so 我 stands for nobody known; `recent` is what the meeting said just before it, read and not kept.
pub fn named(ops: Vec<Op>, text: &str, people: &[crate::people::Person], recent: &[Utterance]) -> Vec<Op> {
    let roster = crate::roster(people);
    let mut speakers: Vec<String> = vec![];
    for s in recent.iter().filter_map(|l| l.speaker.clone()) {
        if !s.is_empty() && !speakers.contains(&s) {
            speakers.push(s);
        }
    }
    let english = !text.chars().any(sound::is_han);
    let meeting = alcyo_board::names::Meeting { roster: &roster, speakers, english };
    let line = Utterance { speaker: None, text: text.to_string(), pointing: vec![] };
    let pronouns = meeting.pronouns(None, std::slice::from_ref(&line), recent);
    let name = |words: String| meeting.resolve(&words, Some(&pronouns)).map_or(words, |template| alcyo_board::names::render(&template));
    ops.into_iter()
        .map(|op| match op {
            Op::K(target, words) => Op::K(target, name(words)),
            Op::R(target, words) => Op::R(target, name(words)),
            other => other,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Typed, making one topic and renaming are read here, not taken for a group; a note's words stay notes'.
    /// What was typed with five circled on f71f61f's iPad, with no model and the microphone off (2026-12-19): a "don't
    /// delete" before the request made it a removal shown to be applied; 不同 in another clause took the name away;
    /// the first of the circled things' quoted names was taken for the new topic's. Now a request is read by what it
    /// asks, outside quotes, each "don't" in its own clause, the name only after what is asked and never guessed among
    /// several; one said not to is neither done nor sent; a removal only when plainly all that is asked.
    #[test]
    fn a_typed_request_is_read_by_what_it_asks_not_by_words_turned_around_or_quoted() {
        let five: Vec<String> = (1..=5).map(|i| format!("n{i}")).collect();
        let read = |t: &str| request(t, &five);
        let topic = |n: Option<&str>| Request::Typed(Typed::OneTopic(n.map(str::to_string)));
        let verb = |v: Verb| Request::Command(Command { verb: v });
        assert_eq!(read("不要把这些内容删除，合为一个主题「行前检查」"), topic(Some("行前检查")));
        assert_eq!(read("这是同一件事的不同方面，合为一个主题「行前检查」"), topic(Some("行前检查")));
        assert_eq!(read("这是同一件事的多个方面，合为一个主题「行前检查」"), topic(Some("行前检查")));
        assert_eq!(read("把「检查胎压」和「准备反光衣」合为一个主题「行前检查」"), topic(Some("行前检查")));
        assert_eq!(read("把特别要紧的合为一个主题「行前检查」"), topic(Some("行前检查")), "特别 is no 别");
        assert_eq!(read("合为一个主题「A」或「B」"), topic(None), "two names: the alert asks, none guessed");
        assert_eq!(read("把「A」合为一个主题"), topic(None), "a name before it is what is circled");
        for no in ["do not note these", "不要把它们合为一个主题", "请不要把这些内容删除", "不要删除", "别删掉", "这些先不删除", "don't make it one topic", "Don’t make these one topic", "do not delete these", "please don't remove them", "不要合并", "don't merge them", "不要改名为「新版」", "改名为「B」或「C」", "删掉并高亮", "不要高亮，删掉"] {
            assert_eq!(read(no), Request::Unclear, "{no}");
        }
        assert_eq!(read("高亮「删除线」"), verb(Verb::Mark("高亮")), "a quoted word is a name");
        assert_eq!(read("不要删除，高亮"), verb(Verb::Mark("高亮")), "the other clause asks it");
        // A removal only plainly of all that is circled: what else is said round it is not guessed.
        for all in ["删掉", "把这几个删除", "请把这些删除。", "这几个不要了", "删除它们吧", "delete these", "Please remove them.", "delete all of them"] {
            assert_eq!(read(all), verb(Verb::Remove), "{all}");
        }
        assert_eq!(read("把这些备注一下：周五前"), verb(Verb::Note(Some("周五前".into()))));
        for not_plain in ["只删除第一项", "delete the first one", "不允许删除", "是否删除？", "删除？", "删除方案是什么", "without deleting the notes", "不要改名为「删除二维码」", "删除「旧版」", "把重复的删除"] {
            assert_eq!(read(not_plain), Request::Unclear, "{not_plain}");
        }
        assert_eq!(read("这几项都是不同方面，合为一个主题「行前检查」"), topic(Some("行前检查")));
        // Too long to read here: put plainly, or for the model; a note is read whole however long.
        let long = format!("{}删除", "这一段写得很长".repeat(20));
        assert_eq!(read(&long), Request::Unclear);
        assert_eq!(read(&"整理一下这些".repeat(30)), Request::Model);
        let note = format!("备注：{}", "删除".repeat(100));
        assert_eq!(read(&note), Request::Typed(Typed::Note("删除".repeat(100))));
        assert_eq!(read("备注"), verb(Verb::Note(None)), "the card's Note, as before");
        // Quotes: closed ones only, of mixed kinds and overlapping, with emoji round and in them, each place kept.
        assert_eq!(read("😀把“A😀”和「B」合为一个主题「行😀前」"), topic(Some("行😀前")));
        assert_eq!(read("合为一个主题「行前检查"), topic(None), "an open quote holds no name");
        assert_eq!(read("高亮“「删除」”"), verb(Verb::Mark("高亮")));
        assert_eq!(unquoted("a「b“c」d”e😀「😀」"), "a「_□_□_”e😀「\u{1F532}」", "overlapping kinds, each blank as long as what it stands for");
        // Thousands of quotes, pasted: read once through, nothing taken from them.
        let pasted = format!("{}删除", "「删除」".repeat(5_000));
        assert_eq!(read(&pasted), Request::Unclear);
        assert_eq!(unquoted(&pasted).len(), pasted.len());
        // As before: renaming, a note's words as typed, one topic named, the card's verbs, the rest for the model.
        assert_eq!(read("改名为「合为一个主题」"), Request::Typed(Typed::Rename("合为一个主题".into())));
        assert_eq!(read("备注：不要删除"), Request::Typed(Typed::Note("不要删除".into())));
        assert_eq!(read("合为一个主题，改名为「出门准备」"), topic(Some("出门准备")));
        assert_eq!(read("one topic “Getting ready”"), topic(Some("Getting ready")));
        assert_eq!(read("高亮"), verb(Verb::Mark("高亮")));
        assert_eq!(read("分组"), verb(Verb::Group));
        assert_eq!(read("合并"), verb(Verb::Join));
        assert_eq!(read("link these to Lunch"), Request::Model);
        assert_eq!(typed("不要把它们合为一个主题"), None);
        assert!(matches!(command("不要把这项删除", &five).map(|c| c.verb), Some(Verb::Remove)), "speech's own reading is as it was; a removal said is never done (ipad_card)");
    }

    #[test]
    fn typed_requests_for_one_topic_and_renaming_are_read_without_a_model() {
        assert_eq!(typed("把这两项合为一个主题，保留两个方面"), Some(Typed::OneTopic(None)));
        assert_eq!(typed("合并成一个主题「发布计划」"), Some(Typed::OneTopic(Some("发布计划".into()))));
        assert_eq!(typed("Make these one topic"), Some(Typed::OneTopic(None)));
        assert_eq!(typed("改名为登录与注册"), Some(Typed::Rename("登录与注册".into())));
        assert_eq!(typed("改名为「登录与注册」。"), Some(Typed::Rename("登录与注册".into())));
        assert_eq!(typed("rename to Sign-in"), Some(Typed::Rename("Sign-in".into())));
        assert_eq!(typed("改名为"), None);
        // A letter longer once lowered (İ) before the words does not move where the name is cut.
        assert_eq!(typed("İ rename to 水壶"), Some(Typed::Rename("水壶".into())));
        assert_eq!(typed("ẞ RENAME TO Ärger"), Some(Typed::Rename("Ärger".into())));
        assert_eq!(typed("备注：周五前完成"), Some(Typed::Note("周五前完成".into())));
        // A note's words, and what is said not to be done, are neither renaming nor one topic.
        assert_eq!(typed("备注：不要合并成一个主题"), Some(Typed::Note("不要合并成一个主题".into())));
        assert_eq!(typed("备注：改名为登录"), Some(Typed::Note("改名为登录".into())));
        assert_eq!(typed("不要改名为登录"), None);
        assert_eq!(typed("别合成一个主题"), None);
        assert_eq!(typed("Don't make these one topic"), None);
        assert_eq!(typed("note: rename to Sign-in later"), Some(Typed::Note("rename to Sign-in later".into())));
        assert_eq!(typed("改名为不锈钢水壶"), Some(Typed::Rename("不锈钢水壶".into())), "words of the name are not a no");
        assert!(matches!(command("备注：周五前完成", &["n2".into()]).map(|c| c.verb), Some(Verb::Note(Some(_)))));
    }

    /// A note typed as one keeps its words as typed (a note_words of them made 说明书 明书): no lead word, end mark or
    /// length taken, in Chinese, either script, English; one telling to delete or merge is a note, not done. Without
    /// a colon, or with nothing after it, it is read as before.
    /// A note's lead with a space or nothing after it (a Chinese one), or an English one as a word, keeps the words as
    /// typed as the colon does: no 说 or that taken, no end mark, nothing cut. Not "notebook", not nothing but spaces
    /// or marks after it, which are the card's Note as ever.
    #[test]
    fn a_typed_note_without_a_colon_keeps_its_words_too() {
        let note = |t: &str| typed(t);
        assert_eq!(note("备注 说明书要放在抽屉里。"), Some(Typed::Note("说明书要放在抽屉里。".into())));
        assert_eq!(note("备注说明书要放在抽屉里"), Some(Typed::Note("说明书要放在抽屉里".into())));
        assert_eq!(note("備註說明書放抽屜"), Some(Typed::Note("說明書放抽屜".into())));
        assert_eq!(note("note that is the manual, in the drawer."), Some(Typed::Note("that is the manual, in the drawer.".into())));
        assert_eq!(note("Write saying hi"), Some(Typed::Note("saying hi".into())));
        let long = "说明书和保修卡都要放在第二个抽屉里，钥匙交给前台，周五之前再核对一遍型号与数量，缺的找采购补齐。";
        assert_eq!(note(&format!("备注 {long}")), Some(Typed::Note(long.into())), "not cut at 40");
        assert_eq!(note("notebook on the shelf"), None, "not the word note");
        assert_eq!(note("noted"), None);
        assert_eq!(note("备注"), None, "nothing after it: the card's Note");
        assert_eq!(note("备注 。。"), None);
        assert_eq!(note("note :"), None);
        assert!(matches!(command("备注", &["n2".into()]).map(|c| c.verb), Some(Verb::Note(None))));
    }

    /// A rename takes the name after its lead: one quoted there, even words that make one topic, and not an old name
    /// quoted before it; two quoted after it, none is guessed. One topic said first is still one topic.
    #[test]
    fn a_typed_rename_takes_the_name_after_its_lead() {
        assert_eq!(typed("改名为「合为一个主题」"), Some(Typed::Rename("合为一个主题".into())));
        assert_eq!(typed("改名为「说明书」"), Some(Typed::Rename("说明书".into())));
        assert_eq!(typed("「A」改名为「B」"), Some(Typed::Rename("B".into())));
        assert_eq!(typed("把“旧版”改名为“新版”。"), Some(Typed::Rename("新版".into())));
        assert_eq!(typed("「A」改名为B"), Some(Typed::Rename("B".into())));
        assert_eq!(typed("rename to “One topic”"), Some(Typed::Rename("One topic".into())));
        assert_eq!(typed("改名为「B」或「C」"), None, "two names: not guessed");
        assert_eq!(typed("合为一个主题，改名为「出门准备」"), Some(Typed::OneTopic(Some("出门准备".into()))), "one topic said first");
        assert_eq!(typed("不要改名为「合为一个主题」"), None);
    }

    #[test]
    fn a_typed_note_keeps_its_words_as_typed() {
        let note = |t: &str| typed(t);
        assert_eq!(note("备注：说明书要放在抽屉里"), Some(Typed::Note("说明书要放在抽屉里".into())));
        assert_eq!(note("备注: 一句话说完。"), Some(Typed::Note("一句话说完。".into())));
        assert_eq!(note("批注 ：  一个说明，见附录！ "), Some(Typed::Note("一个说明，见附录！".into())));
        assert_eq!(note("備註：說明書放抽屜"), Some(Typed::Note("說明書放抽屜".into())));
        assert_eq!(note("备注：删掉旧版"), Some(Typed::Note("删掉旧版".into())));
        assert_eq!(note("备注：不要合并"), Some(Typed::Note("不要合并".into())));
        assert_eq!(note("Note: that the manual goes in the drawer."), Some(Typed::Note("that the manual goes in the drawer.".into())));
        assert_eq!(note("write: saying hi, \"Sam\"!"), Some(Typed::Note("saying hi, \"Sam\"!".into())));
        assert_eq!(note("NOTE:remove the old one"), Some(Typed::Note("remove the old one".into())));
        let long = "说明书和保修卡都要放在第二个抽屉里，钥匙交给前台，周五之前再核对一遍型号与数量，缺的找采购补齐。";
        assert_eq!(note(&format!("备注：{long}")), Some(Typed::Note(long.into())), "not cut at 40");
        assert_eq!(note("备注说明书"), Some(Typed::Note("说明书".into())), "no colon: its words too");
        assert!(matches!(command("备注说明书", &["n2".into()]).map(|c| c.verb), Some(Verb::Note(_))));
        assert_eq!(note("备注："), None, "nothing after it");
        assert_eq!(note("notes: x"), None);
        assert_eq!(note("不要改名为登录"), None);
        assert_eq!(note("Don't make these one topic"), None);
    }

    /// What a typed request may do stays inside the circle: no group, which may join one of the same name elsewhere,
    /// and nothing taken off with what is under it unless that was circled too.
    #[test]
    fn a_typed_request_does_nothing_past_the_circle() {
        let mut g = Graph::default();
        g.apply(&parse_ops("T 「发布」\nL 「发布」 「登录页」\nL 「登录页」 「验证码」\nL 「发布」 「旧接口」"));
        let ops = parse_ops("G 「组」 n2 n4\nD n2\nD n4\nM n2 高亮");
        assert_eq!(within_circle(&g, ops.clone(), &["n2".into(), "n4".into()]), parse_ops("G 「组」 n2 n4\nD n4\nM n2 高亮"), "a group of a new name");
        // A group of a name already on the board would join it: it is made under a fresh name instead.
        g.apply(&parse_ops("G 「组」 n1"));
        assert_eq!(within_circle(&g, parse_ops("G 「组」 n2 n4"), &["n2".into(), "n4".into()]), parse_ops("G 「组 2」 n2 n4"));
        assert_eq!(fresh_group_name(&g, "组"), "组 2");
        assert_eq!(fresh_group_name(&g, "分组"), "分组");
        assert_eq!(within_circle(&g, parse_ops("D n2"), &["n2".into(), "n3".into()]), parse_ops("D n2"), "all under it circled");
    }

    /// Every way a circle is acted on is held the same: a removal that would take something not circled (all under
    /// it goes too) is not done at all, said with how many; group names are compared as `Graph::apply` compares them,
    /// so two groups made one after the other, or a model's group named like one elsewhere, never run together.
    #[test]
    fn a_circle_command_never_reaches_what_is_not_circled() {
        let mut g = Graph::default();
        g.apply(&parse_ops("T 「发布」\nL 「发布」 「登录页」\nL 「登录页」 「验证码」\nT 「人事」"));
        let circled = |ids: &[&str]| ids.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        // The card's Remove, a spoken "删掉" or the model's reply: n2 has n3 under it, not circled.
        assert_eq!(held_to_circle(&g, parse_ops("D n2"), &circled(&["n2"])), Err(1));
        assert_eq!(held_to_circle(&g, parse_ops("M n4 高亮\nD n2"), &circled(&["n2", "n4"])), Err(1), "not done in part");
        assert_eq!(held_to_circle(&g, parse_ops("D n2"), &circled(&["n2", "n3"])), Ok(parse_ops("D n2")));
        assert_eq!(held_to_circle(&g, parse_ops("D n4"), &circled(&["n4"])), Ok(parse_ops("D n4")));
        // A highlight, a note and a new board's circle are as ever.
        assert_eq!(held_to_circle(&g, parse_ops("M n2 高亮\nK n2 「备注」"), &circled(&["n2"])), Ok(parse_ops("M n2 高亮\nK n2 「备注」")));
        // Groups: "分组" and then "分 组" (the same to `Graph::apply`) are two groups, never one.
        let first = held_to_circle(&g, vec![Op::G("分组".into(), vec![Ref::Id("n2".into())])], &circled(&["n2"])).unwrap();
        g.apply(&first);
        let second = held_to_circle(&g, vec![Op::G("分 组".into(), vec![Ref::Id("n4".into())])], &circled(&["n4"])).unwrap();
        assert_eq!(second, vec![Op::G("分 组 2".into(), vec![Ref::Id("n4".into())])]);
        g.apply(&second);
        assert_eq!(g.groups.len(), 2);
        assert_ne!(g.nodes.iter().find(|n| n.id == "n2").and_then(|n| n.group.clone()), g.nodes.iter().find(|n| n.id == "n4").and_then(|n| n.group.clone()));
        // The model's group named like one on the board ("Group" against "group") is a new one, of circled ids only.
        g.apply(&parse_ops("G 「group」 n1"));
        assert_eq!(fresh_group_name(&g, "Group"), "Group 2");
        assert_eq!(held_to_circle(&g, parse_ops("G 「Group」 n3 n1"), &circled(&["n3"])), Ok(vec![]), "a member not circled: none of it");
        // One command's groups of one name stay one group.
        assert_eq!(fresh_groups(&g, parse_ops("G 「group」 n2\nG 「GROUP」 n3")), parse_ops("G 「group 2」 n2\nG 「group 2」 n3"));
    }

    /// A typed request is asked with what is circled and nothing else: not the rest of the board, not the meeting.
    #[test]
    fn a_typed_request_gives_only_what_is_circled() {
        let mut g = Graph::default();
        g.apply(&parse_ops("T 「发布」\nL 「发布」 「登录页」\nL 「发布」 「工资表」\nT 「人事」"));
        let asked = circled_request(&g, "改名为登录与注册", &["n2".into()]);
        assert_eq!(asked, "圈中的：n2（登录页）\n指令：改名为登录与注册");
        assert!(!asked.contains("工资表") && !asked.contains("人事") && !asked.contains("发布"));
        // And what comes back may only touch it.
        let back = allowed(parse_ops("R n2 「登录与注册」\nR n3 「越界」\nD n1"), &["n2".into()]);
        assert_eq!(back, vec![Op::R(Ref::Id("n2".into()), "登录与注册".into())]);
    }
    use std::sync::{Arc, Mutex};

    fn heard(text: &str) -> Option<Verb> {
        command(text, &["n7".to_string()]).map(|c| c.verb)
    }

    /// The examples the request's field and its guidance give are read as they say, in each language they are in.
    #[test]
    fn the_examples_shown_are_read_as_they_say() {
        let topic = |name: &str| Some(Typed::OneTopic(Some(name.into())));
        let rename = |name: &str| Some(Typed::Rename(name.into()));
        assert_eq!(typed("合为一个主题「出门准备」"), topic("出门准备"));
        assert_eq!(typed("改名为「出门准备」"), rename("出门准备"));
        assert_eq!(typed("合為一個主題「出門準備」"), topic("出門準備"));
        assert_eq!(typed("改名為「出門準備」"), rename("出門準備"));
        assert_eq!(typed("one topic “Getting ready”"), topic("Getting ready"));
        assert_eq!(typed("rename to “Getting ready”"), rename("Getting ready"));
        assert_eq!(heard("备注：周五前完成"), Some(Verb::Note(Some("周五前完成".into()))));
        assert_eq!(heard("備註：週五前完成"), Some(Verb::Note(Some("週五前完成".into()))));
        assert_eq!(heard("note: due Friday"), Some(Verb::Note(Some("due Friday".into()))));
        // Said: one topic, as the card's words name it, to be confirmed.
        assert_eq!(heard("合为一个主题"), Some(Verb::Join));
        assert_eq!(heard("make them one topic"), Some(Verb::Join));
        // A note's words are its words, exactly as typed: never made one topic.
        assert_eq!(typed("備註：不要合為一個主題"), Some(Typed::Note("不要合為一個主題".into())));
    }

    /// A circled title with lines two levels under it, not circled: Remove would take all three (`Op::D` takes all
    /// under it), so it is not done; with all of them circled, it is. (One level, not in part, a highlight and a note:
    /// [`a_circle_command_never_reaches_what_is_not_circled`].)
    #[test]
    fn a_circle_command_never_removes_what_is_not_circled() {
        let mut g = Graph::default();
        g.apply(&parse_ops("T 「发布」\nL 「发布」 「登录页」\nL 「登录页」 「验证码」\nL 「发布」 「旧接口」\nT 「人事」"));
        let circled = |ids: &[&str]| ids.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        // The title alone circled: three under it would go with it.
        assert_eq!(held_to_circle(&g, parse_ops("D n1"), &circled(&["n1"])), Err(3));
        assert_eq!(held_to_circle(&g, parse_ops("D n1"), &circled(&["n1", "n2", "n3", "n4"])), Ok(parse_ops("D n1")));
        // The model's removal of something not circled is left out as ever, and what is left is done.
        assert_eq!(held_to_circle(&g, parse_ops("D n5\nM n4 高亮"), &circled(&["n4"])), Ok(parse_ops("M n4 高亮")));
    }

    /// The check is made on the board the change is made to, not on the view it was circled in: a line drawn under
    /// the circled title meanwhile (or a board a batch ahead of the view) is not removed with it, and nothing at all is
    /// changed, so there is no empty undo and no "done".
    #[test]
    fn a_removal_is_checked_on_the_board_it_is_made_to() {
        let mut view = Graph::default();
        view.apply(&parse_ops("T 「发布」\nT 「人事」"));
        let circled = vec!["n1".to_string()];
        // As the view saw it, the title stood alone: removing it took nothing else.
        assert_eq!(held_to_circle(&view, parse_ops("D n1"), &circled), Ok(parse_ops("D n1")));
        // The board itself has a line under it by now.
        let mut board = view.clone();
        board.apply(&parse_ops("L n1 「登录页」"));
        let before = board.clone();
        assert_eq!(make_circled(&mut board, parse_ops("D n1"), &circled), Circled::Uncircled(1));
        assert_eq!(board, before, "nothing changed");
        // Nothing left to make: nothing changed either.
        assert_eq!(make_circled(&mut board, parse_ops("D n9\nR n2 「越界」"), &circled), Circled::Nothing);
        assert_eq!(board, before);
        // As it is, with what is under it circled too: made.
        assert_eq!(make_circled(&mut board, parse_ops("D n1"), &["n1".to_string(), "n3".to_string()]), Circled::Made);
        assert!(board.nodes.iter().all(|n| n.label != "发布" && n.label != "登录页"));
    }

    #[test]
    fn the_sentences_said_over_the_circle_in_317_are_commands() {
        // What was said over the circle in the owner's screenshot 317, as the recognizer wrote it.
        assert_eq!(heard("这一部分需要高亮起来。"), Some(Verb::Mark("高亮")));
        assert_eq!(heard("这一部分需要去高亮起来。"), Some(Verb::Mark("高亮")));
        assert_eq!(heard("这一部分需要高亮起来"), Some(Verb::Mark("高亮")));
        // 高量 is how the recognizer heard 高亮.
        assert_eq!(heard("嗯，这部分可能是要去高量的特别的去注意。"), Some(Verb::Mark("高亮")));
        // And the mockup's sentence that says nothing to do.
        assert_eq!(heard("这一部分需要……那个再看看"), None);
    }

    #[test]
    fn each_button_can_be_said() {
        assert_eq!(heard("把它标黄"), Some(Verb::Mark("高亮")));
        assert_eq!(heard("这几个分组"), Some(Verb::Group));
        assert_eq!(heard("编组一下"), Some(Verb::Group));
        // Merging is one topic, to be confirmed: never a group.
        assert_eq!(heard("这几个合并一下"), Some(Verb::Join));
        assert_eq!(heard("合并成一个主题"), Some(Verb::Join));
        assert_eq!(heard("merge these"), Some(Verb::Join));
        assert_eq!(heard("不要合并"), None);
        assert!(matches!(heard("备注：合并这两项"), Some(Verb::Note(_))));
        assert_eq!(heard("单独一张吧"), Some(Verb::NewBoard));
        assert_eq!(heard("放到新白板上"), Some(Verb::NewBoard));
        assert_eq!(heard("这个删掉"), Some(Verb::Remove));
        assert_eq!(heard("给它加个星标"), Some(Verb::Mark("星标")));
        assert_eq!(heard("下划线"), Some(Verb::Mark("下划线")));
        assert_eq!(heard("这条划掉，先不做了"), Some(Verb::Mark("划掉")));
        assert_eq!(heard("Highlight these."), Some(Verb::Mark("高亮")));
        assert_eq!(heard("high light this one"), Some(Verb::Mark("高亮")));
        assert_eq!(heard("group them"), Some(Verb::Group));
        assert_eq!(heard("put it on a new board"), Some(Verb::NewBoard));
        assert_eq!(heard("remove that"), Some(Verb::Remove));
    }

    #[test]
    fn a_note_takes_the_words_after_it() {
        assert_eq!(heard("备注一下：两点前提交。"), Some(Verb::Note(Some("两点前提交".into()))));
        assert_eq!(heard("写上 鉴权"), Some(Verb::Note(Some("鉴权".into()))));
        assert_eq!(heard("加个备注"), Some(Verb::Note(None)));
        assert_eq!(heard("note that it ships Friday"), Some(Verb::Note(Some("it ships Friday".into()))));
    }

    #[test]
    fn what_is_turned_around_or_only_sounds_like_a_removal_is_not_done() {
        assert_eq!(heard("不要高亮"), None);
        assert_eq!(heard("别删掉"), None);
        assert_eq!(heard("don't remove it"), None);
        // 去调 sounds like 去掉, but taking something away needs its own words.
        assert_eq!(heard("这块我们要去调研一下"), None);
        assert_eq!(heard("不要了"), Some(Verb::Remove));
        assert!(command("高亮", &[]).is_none(), "nothing circled");
    }

    #[test]
    fn a_command_makes_the_same_ops_as_the_buttons() {
        let ids = vec!["n7".to_string(), "n9".to_string()];
        let ops = |verb| Command { verb }.ops(&ids, "组", "备注");
        assert_eq!(ops(Verb::Mark("高亮")), vec![Op::M(Ref::Id("n7".into()), "高亮".into(), None), Op::M(Ref::Id("n9".into()), "高亮".into(), None)]);
        assert_eq!(ops(Verb::Group), vec![Op::G("组".into(), vec![Ref::Id("n7".into()), Ref::Id("n9".into())])]);
        assert_eq!(ops(Verb::Note(None)), vec![Op::K(Ref::Id("n7".into()), "备注".into())]);
        assert_eq!(ops(Verb::Remove).len(), 2);
        assert!(ops(Verb::NewBoard).is_empty());
    }

    /// Seen (a looped-back model, eight things on the board, n2 to n6 circled): n1, n7 and n8 went too. Only the five
    /// and the command go.
    #[test]
    fn five_circled_of_eight_send_those_five_alone() {
        let mut board = Graph::default();
        board.apply(&parse_ops("T 「甲题」\nL 「甲题」 「乙一」\nL 「甲题」 「乙二」\nL 「甲题」 「乙三」\nL 「甲题」 「乙四」\nL 「甲题」 「乙五」\nT 「丙题」\nL 「丙题」 「丁一」"));
        assert_eq!(board.nodes.len(), 8);
        let pointed: Vec<String> = (2..=6).map(|i| format!("n{i}")).collect();
        let said = circled_request(&board, "把这几条标成重点", &pointed);
        for kept in ["n2（乙一）", "n6（乙五）", "指令：把这几条标成重点"] {
            assert!(said.contains(kept), "{kept}: {said}");
        }
        for left in ["甲题", "丙题", "丁一", "n1", "n7", "n8"] {
            assert!(!said.contains(left), "{left} went with it: {said}");
        }
    }

    #[test]
    fn the_model_is_asked_alone_and_held_to_the_circled_ids() {
        let mut board = Graph::default();
        board.apply(&parse_ops("T 「后端」\nL 「后端」 「健全」\nL 「后端」 「限流」\nT 「前端」\nK n3 「周五上线」"));
        let pointed = vec!["n2".to_string()];
        let asked = Arc::new(Mutex::new(String::new()));
        let seen = asked.clone();
        // A model that renames what is circled and also, wrongly, deletes something that is not.
        let provider = Provider::Scripted(Arc::new(move |said: &str| {
            *seen.lock().unwrap() = said.to_string();
            Ok("R n2 「鉴权」\nD n3".into())
        }));
        let ops = ask(&provider, &board, "把它改名叫鉴权", &pointed).unwrap();
        assert_eq!(ops, vec![Op::R(Ref::Id("n2".into()), "鉴权".into())]);
        let said = asked.lock().unwrap().clone();
        assert!(said.contains("圈中的：n2（健全）") && said.contains("指令：把它改名叫鉴权"), "{said}");
        // What goes is the command and what is circled: no other topic, line or note of the board, nor its links.
        for not_circled in ["后端", "限流", "前端", "周五上线", "n1", "n3", "n4", "->"] {
            assert!(!said.contains(not_circled), "{not_circled} went with it: {said}");
        }
        let nothing = Provider::Scripted(Arc::new(|_: &str| Ok("-".into())));
        assert!(ask(&nothing, &board, "那个再看看", &pointed).unwrap().is_empty());
        let g = grammar(&pointed, false);
        assert!(g.contains("ref ::= \"n2\"") && !g.contains("\"E \"") && !g.contains("\"T \""), "{g}");
    }
    #[test]
    fn a_note_or_a_new_name_writes_people_by_name() {
        let people = [crate::people::Person { id: "p1".into(), name: "周敏".into(), aliases: vec![crate::people::Alias { text: "敏姐".into(), misheard: false }], ..Default::default() }];
        let recent = [Utterance { speaker: Some("周敏".into()), text: "那测试谁写？".into(), pointing: vec![] }];
        let id = || Ref::Id("n2".into());
        let ops = named(vec![Op::K(id(), "敏姐来跟进".into()), Op::R(id(), "敏姐的模块".into()), Op::M(id(), "高亮".into(), None)], "备注敏姐来跟进", &people, &recent);
        assert_eq!(ops, vec![Op::K(id(), "周敏来跟进".into()), Op::R(id(), "周敏的模块".into()), Op::M(id(), "高亮".into(), None)]);
        // Words with nobody in them are left as they were said.
        assert_eq!(named(vec![Op::K(id(), "两点前提交".into())], "备注两点前提交", &people, &recent), vec![Op::K(id(), "两点前提交".into())]);
    }

    #[test]
    fn english_and_japanese_lasso_commands_and_prompts_follow_meeting_language() {
        // Local verb matching for English phrases from #438.
        assert_eq!(heard("cross this out"), Some(Verb::Mark("划掉")));
        assert_eq!(heard("cross them out"), Some(Verb::Mark("划掉")));
        assert_eq!(heard("star these"), Some(Verb::Mark("星标")));
        assert_eq!(heard("strike through this"), Some(Verb::Mark("划掉")));

        // English board & English command -> English prompt + alias normalization.
        let mut en_board = Graph::default();
        en_board.apply(&parse_ops("T 「Release」\nL 「Release」 「Beta cut」\nL 「Release」 「Docs」"));
        let pointed = vec!["n2".to_string(), "n3".to_string()];
        assert_eq!(prompt_lang(&en_board, "star these", &pointed), PromptLang::En);
        assert!(system_prompt(PromptLang::En).contains("Circled") || system_prompt(PromptLang::En).contains("circled"));
        let req_en = circled_request(&en_board, "cross this out", &pointed);
        assert!(req_en.starts_with("Circled: n2 (Beta cut), n3 (Docs)\nInstruction: cross this out"), "{req_en}");

        let seen = Arc::new(Mutex::new(String::new()));
        let capture = seen.clone();
        let en_provider = Provider::Scripted(Arc::new(move |said: &str| {
            *capture.lock().unwrap() = said.to_string();
            Ok("M n2 star\nM n3 strike out\nI n2 database".into())
        }));
        let ops = ask(&en_provider, &en_board, "star beta and cross out docs", &pointed).unwrap();
        assert_eq!(
            ops,
            vec![
                Op::M(Ref::Id("n2".into()), "星标".into(), None),
                Op::M(Ref::Id("n3".into()), "划掉".into(), None),
                Op::I(Ref::Id("n2".into()), "数据库".into()),
            ]
        );
        assert!(seen.lock().unwrap().contains("Circled: n2 (Beta cut)"));

        // Japanese board & Japanese command -> Japanese prompt.
        let mut ja_board = Graph::default();
        ja_board.apply(&parse_ops("T 「計画」\nL 「計画」 「設計レビュー」"));
        let ja_pointed = vec!["n2".to_string()];
        assert_eq!(prompt_lang(&ja_board, "これにスターを付けて", &ja_pointed), PromptLang::Ja);
        assert!(system_prompt(PromptLang::Ja).contains("囲まれた項目"));
        let req_ja = circled_request(&ja_board, "これにスターを付けて", &ja_pointed);
        assert!(req_ja.starts_with("囲まれた項目：n2（設計レビュー）\n指示：これにスターを付けて"), "{req_ja}");
        let ja_provider = Provider::Scripted(Arc::new(|_: &str| Ok("M n2 スター".into())));
        let ja_ops = ask(&ja_provider, &ja_board, "これにスターを付けて", &ja_pointed).unwrap();
        assert_eq!(ja_ops, vec![Op::M(Ref::Id("n2".into()), "星标".into(), None)]);
    }
}
