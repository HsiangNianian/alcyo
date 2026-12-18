//! People on the board are written by their names, never as "I", "你", "他" or a nickname, and a rename follows
//! everywhere. A label that mentions someone keeps, beside its words, the same label with each person as a
//! reference (`extra["named"]`): `⟦p:<id>|<name>⟧` for someone saved in Settings › People, by their id, and
//! `⟦s:<speaker>|<prefix>⟧` for one of the meeting's speakers, by the name the transcript gives them. The label
//! itself is always what that template shows with today's names, so everything that reads a label (the board,
//! exports, search, the model's own view of the board) reads the names as they are now, and nothing else has to
//! know about references. Names are brought up to date when a meeting is read from disk ([`refresh_value`]), when
//! someone saved is renamed ([`refresh_graph`]), and when a speaker is renamed ([`rename_speaker_graph`]).
//!
//! A label changed by anything else since (the model, a hand edit) no longer matches its template, which is then
//! dropped and found again from the words: a reference never overwrites newer words.

use crate::graph::{is_han, Graph, Kind, Utterance};
use serde_json::{Map, Value};
use std::path::Path;

/// Where a label's template is kept, in a node's or edge's extra fields.
pub const KEY: &str = "named";
/// Who raised a point (`extra["by"]`, the transcript's name for them, which the meeting's lines share) as a
/// reference, for showing it: `{"by": <the by it was made for>, "ref": <template>}`.
pub const OWNER_KEY: &str = "byNamed";
const OPEN: char = '⟦';
const CLOSE: char = '⟧';
/// A name that is one Chinese character, or one Latin letter, is too likely to be part of another word to be
/// looked for in a label.
const SHORTEST: usize = 2;

/// Someone saved in Settings › People, as the board needs them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Person {
    pub id: String,
    /// As it should be written.
    pub name: String,
    /// Other names they go by, and ways recognition mishears their name.
    pub aliases: Vec<String>,
}

/// The saved people a board's names are written from.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Roster {
    pub people: Vec<Person>,
}

impl Roster {
    /// From the people file's contents (`{"people": [{"id", "name", "aliases": [{"text"}]}]}`).
    pub fn from_file(v: &Value) -> Self {
        let people = v["people"]
            .as_array()
            .map(|all| {
                all.iter()
                    .filter_map(|p| {
                        let id = p["id"].as_str().filter(|s| !s.is_empty())?.to_string();
                        let name = p["name"].as_str().map(str::trim).filter(|s| !s.is_empty())?.to_string();
                        let aliases = p["aliases"].as_array().map(|a| a.iter().filter_map(|a| a["text"].as_str()).map(str::to_string).collect()).unwrap_or_default();
                        Some(Person { id, name, aliases })
                    })
                    .collect()
            })
            .unwrap_or_default();
        Self { people }
    }

    /// The people saved beside the meetings in `dir`, as `people.json`; nobody when there is no such file.
    pub fn load(dir: &Path) -> Self {
        std::fs::read(dir.join("people.json")).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()).map(|v| Self::from_file(&v)).unwrap_or_default()
    }

    fn by_id(&self, id: &str) -> Option<&Person> {
        self.people.iter().find(|p| p.id == id)
    }

    fn by_name(&self, name: &str) -> Option<&Person> {
        self.people.iter().find(|p| p.name == name)
    }
}

/// A piece of a template: words as they are, or a person.
#[derive(Clone, Debug, PartialEq)]
enum Piece {
    Text(String),
    /// Someone saved, with the name they had when last written.
    Person { id: String, name: String },
    /// One of the meeting's speakers by the transcript's name for them, and what goes before a name the meeting
    /// gave itself ("说话人 ", "Speaker ") so that "B" reads "说话人 B".
    Speaker { label: String, prefix: String },
}

/// A speaker the meeting named by itself, "A" to "Z" then "A2" and on, rather than a name someone gave.
pub fn is_automatic(label: &str) -> bool {
    let mut chars = label.chars();
    chars.next().is_some_and(|c| c.is_ascii_uppercase()) && label.chars().count() <= 3 && chars.all(|c| c.is_ascii_digit())
}

fn safe(s: &str) -> bool {
    !s.is_empty() && !s.contains(OPEN) && !s.contains(CLOSE)
}

fn token(inner: &str) -> Option<Piece> {
    if let Some(rest) = inner.strip_prefix("p:") {
        let (id, name) = rest.split_once('|')?;
        return Some(Piece::Person { id: id.into(), name: name.into() });
    }
    let (label, prefix) = inner.strip_prefix("s:")?.rsplit_once('|')?;
    Some(Piece::Speaker { label: label.into(), prefix: prefix.into() })
}

fn push_text(out: &mut Vec<Piece>, text: &str) {
    if text.is_empty() {
        return;
    }
    match out.last_mut() {
        Some(Piece::Text(t)) => t.push_str(text),
        _ => out.push(Piece::Text(text.to_string())),
    }
}

fn parse(template: &str) -> Vec<Piece> {
    let mut out = vec![];
    let mut rest = template;
    while let Some(a) = rest.find(OPEN) {
        let Some(b) = rest[a..].find(CLOSE).map(|b| a + b) else { break };
        push_text(&mut out, &rest[..a]);
        match token(&rest[a + OPEN.len_utf8()..b]) {
            Some(piece) => out.push(piece),
            None => push_text(&mut out, &rest[a..b + CLOSE.len_utf8()]),
        }
        rest = &rest[b + CLOSE.len_utf8()..];
    }
    push_text(&mut out, rest);
    out
}

fn write(pieces: &[Piece]) -> String {
    pieces
        .iter()
        .map(|p| match p {
            Piece::Text(t) => t.clone(),
            Piece::Person { id, name } => format!("{OPEN}p:{id}|{name}{CLOSE}"),
            Piece::Speaker { label, prefix } => format!("{OPEN}s:{label}|{prefix}{CLOSE}"),
        })
        .collect()
}

fn show(pieces: &[Piece]) -> String {
    pieces
        .iter()
        .map(|p| match p {
            Piece::Text(t) => t.clone(),
            Piece::Person { name, .. } => name.clone(),
            Piece::Speaker { label, prefix } if is_automatic(label) => format!("{prefix}{label}"),
            Piece::Speaker { label, .. } => label.clone(),
        })
        .collect()
}

/// What a template shows: each person by the name it holds for them.
pub fn render(template: &str) -> String {
    show(&parse(template))
}

/// Whether a label has a person in it as a reference.
pub fn has_people(template: &str) -> bool {
    parse(template).iter().any(|p| !matches!(p, Piece::Text(_)))
}

/// How a speaker the meeting named by itself is written in a label in this language.
fn prefix(chinese: bool) -> &'static str {
    if chinese {
        "说话人 "
    } else {
        "Speaker "
    }
}

/// Whether a label is written in Chinese. In an English meeting a label is English unless it has no Latin letter
/// at all, so a person written in Chinese characters ("李翔 will review") does not turn its "I" and "Speaker B"
/// into 我 and 说话人.
fn chinese(text: &str, english: bool) -> bool {
    let han = text.chars().any(is_han);
    let latin = text.chars().any(|c| c.is_ascii_alphabetic());
    if english {
        return han && !latin;
    }
    han || !latin
}

/// Apply `change` to the people of one label's template, if the label still shows what the template does; a
/// label written over since loses its template. Whether anything changed.
fn change_one(label: &mut String, extra: &mut Map<String, Value>, change: &dyn Fn(Vec<Piece>) -> Vec<Piece>) -> bool {
    let Some(template) = extra.get(KEY).and_then(Value::as_str).map(str::to_string) else { return false };
    let pieces = parse(&template);
    if show(&pieces) != *label {
        extra.remove(KEY);
        return true;
    }
    let pieces = change(pieces);
    let (written, shown) = (write(&pieces), show(&pieces));
    if written == template && shown == *label {
        return false;
    }
    extra.insert(KEY.into(), Value::String(written));
    *label = shown;
    true
}

/// Apply `change` to who raised a point, as shown; `rename` is a speaker renamed, whom `by` was renamed from.
fn change_owner(extra: &mut Map<String, Value>, change: &dyn Fn(Vec<Piece>) -> Vec<Piece>, rename: Option<(&str, &str)>) -> bool {
    let Some(owner) = extra.get(OWNER_KEY).cloned() else { return false };
    let mut was = owner["by"].as_str().unwrap_or_default().to_string();
    if let Some((_, to)) = rename.filter(|(from, _)| was == *from) {
        was = to.to_string();
    }
    let by = extra.get("by").and_then(Value::as_str).map(str::to_string);
    let (Some(by), Some(template)) = (by.filter(|b| *b == was), owner["ref"].as_str()) else {
        extra.remove(OWNER_KEY);
        return true;
    };
    let new = serde_json::json!({ "by": by, "ref": write(&change(parse(template))) });
    if new == owner {
        return false;
    }
    extra.insert(OWNER_KEY.into(), new);
    true
}

/// Who raised a point, as the board shows them: someone saved by their name as it is now, a speaker the meeting
/// named by itself as "说话人 B" or "Speaker B" (`chinese` for the first). `None` when nobody is known.
pub fn owner(extra: &Map<String, Value>, chinese: bool) -> Option<String> {
    let by = extra.get("by").and_then(Value::as_str).filter(|s| !s.is_empty())?;
    if let Some(template) = extra.get(OWNER_KEY).filter(|o| o["by"] == by).and_then(|o| o["ref"].as_str()) {
        return Some(render(template));
    }
    Some(if is_automatic(by) { format!("{}{by}", prefix(chinese)) } else { by.to_string() })
}

/// Keep who raised a point as a reference, unless it is one already.
fn set_owner(extra: &mut Map<String, Value>, meeting: &Meeting, chinese: bool) -> bool {
    let Some(by) = extra.get("by").and_then(Value::as_str).filter(|s| !s.is_empty() && safe(s)).map(str::to_string) else { return false };
    if extra.get(OWNER_KEY).is_some_and(|o| o["by"] == by.as_str()) {
        return false;
    }
    let template = write(&[meeting.speaker(&by, chinese)]);
    extra.insert(OWNER_KEY.into(), serde_json::json!({ "by": by, "ref": template }));
    true
}

fn change_edge(label: &mut Option<String>, extra: &mut Map<String, Value>, change: &dyn Fn(Vec<Piece>) -> Vec<Piece>) -> bool {
    match label {
        Some(label) => change_one(label, extra, change),
        None => extra.remove(KEY).is_some(),
    }
}

fn change_graph(graph: &mut Graph, change: &dyn Fn(Vec<Piece>) -> Vec<Piece>, rename: Option<(&str, &str)>) -> bool {
    let mut changed = false;
    for node in &mut graph.nodes {
        let node = &mut **node;
        changed |= change_one(&mut node.label, &mut node.extra, change);
        changed |= change_owner(&mut node.extra, change, rename);
    }
    for edge in &mut graph.edges {
        let edge = &mut **edge;
        changed |= change_edge(&mut edge.label, &mut edge.extra, change);
        changed |= change_owner(&mut edge.extra, change, rename);
    }
    changed
}

/// Every label with a template, anywhere in a meeting's file: its boards, their replay records, its undo.
fn change_value(v: &mut Value, change: &dyn Fn(Vec<Piece>) -> Vec<Piece>, rename: Option<(&str, &str)>) -> bool {
    match v {
        Value::Object(fields) => {
            let mut changed = false;
            if fields.get(KEY).is_some_and(Value::is_string) {
                match fields.get("label").and_then(Value::as_str).map(str::to_string) {
                    Some(mut label) => {
                        if change_one(&mut label, fields, change) {
                            fields.insert("label".into(), Value::String(label));
                            changed = true;
                        }
                    }
                    None => changed |= fields.remove(KEY).is_some(),
                }
            }
            changed |= change_owner(fields, change, rename);
            for (_, child) in fields.iter_mut() {
                changed |= change_value(child, change, rename);
            }
            changed
        }
        Value::Array(items) => items.iter_mut().fold(false, |changed, item| change_value(item, change, rename) || changed),
        _ => false,
    }
}

/// Today's names: someone saved is written as they are saved now, and a speaker who has since been saved as a
/// person becomes that person. Someone no longer saved keeps the last name they had.
fn today(roster: &Roster) -> impl Fn(Vec<Piece>) -> Vec<Piece> + '_ {
    move |pieces| {
        pieces
            .into_iter()
            .map(|p| match p {
                Piece::Person { id, name } => match roster.by_id(&id) {
                    Some(person) if safe(&person.name) => Piece::Person { id, name: person.name.clone() },
                    _ => Piece::Person { id, name },
                },
                Piece::Speaker { label, prefix } => match roster.by_name(&label) {
                    Some(person) => Piece::Person { id: person.id.clone(), name: person.name.clone() },
                    None => Piece::Speaker { label, prefix },
                },
                text => text,
            })
            .collect()
    }
}

/// A speaker's new name, or two speakers becoming one. Someone written by their saved name who is renamed in the
/// meeting is written by the meeting's name for them from now on.
fn renamed<'a>(from: &'a str, to: &'a str, english: bool) -> impl Fn(Vec<Piece>) -> Vec<Piece> + 'a {
    move |pieces| {
        let chinese = chinese(&show(&pieces), english);
        pieces
            .into_iter()
            .map(|p| match p {
                Piece::Speaker { label, prefix } if label == from => Piece::Speaker { label: to.to_string(), prefix },
                Piece::Person { name, .. } if name == from => Piece::Speaker { label: to.to_string(), prefix: self::prefix(chinese).into() },
                other => other,
            })
            .collect()
    }
}

/// Write everyone on a board by their name as saved now. Whether anything changed.
pub fn refresh_graph(graph: &mut Graph, roster: &Roster) -> bool {
    change_graph(graph, &today(roster), None)
}

/// The same for anything kept as JSON: a meeting's file as read, a replay record, a stored board.
pub fn refresh_value(v: &mut Value, roster: &Roster) -> bool {
    change_value(v, &today(roster), None)
}

/// A speaker renamed in the meeting, on a board.
pub fn rename_speaker_graph(graph: &mut Graph, from: &str, to: &str) -> bool {
    change_graph(graph, &renamed(from, to, false), Some((from, to)))
}

/// The same for anything kept as JSON.
pub fn rename_speaker_value(v: &mut Value, from: &str, to: &str) -> bool {
    change_value(v, &renamed(from, to, false), Some((from, to)))
}

/// What a meeting knows about who is who, to find people in the board's words.
#[derive(Clone, Debug)]
pub struct Meeting<'a> {
    pub roster: &'a Roster,
    /// Everyone who has spoken, by the transcript's names for them.
    pub speakers: Vec<String>,
    /// The board is written in English.
    pub english: bool,
}

/// Who the pronouns of a label written for a turn stand for, as references.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pronouns {
    /// 我, I, me: who said it.
    me: Option<Piece>,
    /// 你, you: whom they spoke to, when that is clear.
    you: Option<Piece>,
    /// 他, 她, he, she: the one other person named, when there is one.
    them: Option<Piece>,
}

impl Meeting<'_> {
    /// A speaker as a reference: someone saved when the speaker has their name.
    fn speaker(&self, label: &str, chinese: bool) -> Piece {
        match self.roster.by_name(label) {
            Some(p) => Piece::Person { id: p.id.clone(), name: p.name.clone() },
            None => Piece::Speaker { label: label.to_string(), prefix: prefix(chinese).into() },
        }
    }

    /// The words that name someone, longest first, each with who it is. Other names and misheard spellings only
    /// when `aliases`.
    fn words(&self, aliases: bool, chinese: bool) -> Vec<(String, Piece)> {
        let mut words: Vec<(String, Piece)> = vec![];
        let long_enough = |w: &str| w.chars().count() >= SHORTEST && safe(w);
        for p in &self.roster.people {
            if long_enough(&p.name) {
                words.push((p.name.clone(), Piece::Person { id: p.id.clone(), name: p.name.clone() }));
            }
        }
        for s in &self.speakers {
            if is_automatic(s) {
                for (form, zh) in [(format!("说话人 {s}"), true), (format!("说话人{s}"), true), (format!("Speaker {s}"), false)] {
                    words.push((form, Piece::Speaker { label: s.clone(), prefix: prefix(zh).into() }));
                }
            } else if long_enough(s) && self.roster.by_name(s).is_none() {
                words.push((s.clone(), self.speaker(s, chinese)));
            }
        }
        if aliases {
            for p in &self.roster.people {
                for a in p.aliases.iter().map(|a| a.trim()) {
                    let taken = words.iter().any(|(w, _)| w == a);
                    if long_enough(a) && !taken {
                        words.push((a.to_string(), Piece::Person { id: p.id.clone(), name: p.name.clone() }));
                    }
                }
            }
        }
        // Longest first, so "李翔宇" is taken before "李翔"; a name before another's alias of the same length.
        words.sort_by_key(|(w, _)| std::cmp::Reverse(w.len()));
        words
    }

    /// Who a turn's pronouns stand for. `by` is who raised what was drawn, `lines` the turn and `recent` what was
    /// said just before it.
    pub fn pronouns(&self, by: Option<&str>, lines: &[Utterance], recent: &[Utterance]) -> Pronouns {
        let chinese = !self.english;
        let me = by.filter(|s| !s.is_empty()).map(str::to_string).or_else(|| lines.iter().rev().find_map(|l| l.speaker.clone().filter(|s| !s.is_empty())));
        let me_piece = me.as_deref().map(|m| self.speaker(m, chinese));
        let around: Vec<&Utterance> = recent.iter().rev().take(4).rev().chain(lines).collect();
        // Someone named at the head of a line is being spoken to: "李翔，你……".
        let words = self.words(true, chinese);
        let mut called: Vec<Piece> = vec![];
        let mut named: Vec<Piece> = vec![];
        for line in &around {
            for (at, end, piece) in find(&line.text, &words) {
                if me_piece.as_ref().is_some_and(|m| same(m, &piece)) {
                    continue;
                }
                let head = line.text[..at].trim().is_empty() && line.text[end..].starts_with([',', '，', ':', '：', '、', ' ']);
                let list = if head && line.speaker == me { &mut called } else { &mut named };
                if !list.iter().any(|p| same(p, &piece)) {
                    list.push(piece);
                }
            }
        }
        let others: Vec<&str> = {
            let mut seen: Vec<&str> = vec![];
            for s in around.iter().filter_map(|l| l.speaker.as_deref()) {
                if !s.is_empty() && Some(s) != me.as_deref() && !seen.contains(&s) {
                    seen.push(s);
                }
            }
            seen
        };
        let you = match called.as_slice() {
            [one] => Some(one.clone()),
            [] if others.len() == 1 => Some(self.speaker(others[0], chinese)),
            _ => None,
        };
        named.retain(|p| !you.as_ref().is_some_and(|y| same(y, p)));
        let them = match named.as_slice() {
            [one] => Some(one.clone()),
            _ => None,
        };
        Pronouns { me: me_piece, you, them }
    }

    /// A label with the people in it as references: their names, other names and the meeting's names for its
    /// speakers, and with `pronouns`, 我, 你, 他 and I, you, he as the people they stand for. `None` when
    /// nobody is in it and nothing changed; a template without references when a pronoun stood for nobody known.
    pub fn resolve(&self, label: &str, pronouns: Option<&Pronouns>) -> Option<String> {
        if !safe(label) {
            return None;
        }
        let chinese = chinese(label, self.english);
        let words = self.words(pronouns.is_some(), chinese);
        let mut pieces = vec![];
        let mut last = 0;
        for (at, end, piece) in find(label, &words) {
            push_text(&mut pieces, &label[last..at]);
            pieces.push(piece);
            last = end;
        }
        push_text(&mut pieces, &label[last..]);
        if let Some(said) = pronouns {
            pieces = pieces
                .into_iter()
                .flat_map(|p| match p {
                    Piece::Text(t) => replace_pronouns(&t, said, chinese),
                    other => vec![other],
                })
                .fold(vec![], |mut out, p| {
                    match p {
                        Piece::Text(t) => push_text(&mut out, &t),
                        other => out.push(other),
                    }
                    out
                });
        }
        let people = pieces.iter().any(|p| !matches!(p, Piece::Text(_)));
        ((people || write(&pieces) != label) && pieces.iter().all(|p| match p {
            Piece::Text(_) => true,
            Piece::Person { name, .. } => safe(name),
            Piece::Speaker { label, .. } => safe(label),
        }))
        .then(|| write(&pieces))
    }
}

/// Whether two references are the same person, however each is written.
fn same(a: &Piece, b: &Piece) -> bool {
    match (a, b) {
        (Piece::Person { id: x, .. }, Piece::Person { id: y, .. }) => x == y,
        (Piece::Speaker { label: x, .. }, Piece::Speaker { label: y, .. }) => x == y,
        _ => false,
    }
}

fn at_edge(text: &str, start: usize, end: usize) -> bool {
    let edge = |c: Option<char>| c.is_none_or(|c| !c.is_ascii_alphanumeric());
    edge(text[..start].chars().last()) && edge(text[end..].chars().next())
}

/// The end of `needle` if it is at `at` in `text`: Latin without case and only as a whole word.
fn found_at(text: &str, at: usize, needle: &str) -> Option<usize> {
    let end = at + needle.len();
    let here = text.get(at..end)?;
    if needle.is_ascii() {
        (here.eq_ignore_ascii_case(needle) && at_edge(text, at, end)).then_some(end)
    } else {
        (here == needle).then_some(end)
    }
}

/// Where each word names someone in `text`, the longest at each place, never overlapping.
fn find(text: &str, words: &[(String, Piece)]) -> Vec<(usize, usize, Piece)> {
    let mut out = vec![];
    let mut at = 0;
    while at < text.len() {
        match words.iter().find_map(|(w, p)| found_at(text, at, w).map(|end| (end, p))) {
            Some((end, piece)) => {
                out.push((at, end, piece.clone()));
                at = end;
            }
            None => at += text[at..].chars().next().map_or(1, char::len_utf8),
        }
    }
    out
}

#[derive(Clone, Copy, PartialEq)]
enum Who {
    Me,
    You,
    Them,
}

/// How a pronoun is written once it is a name.
#[derive(Clone, Copy, PartialEq)]
enum Form {
    /// The name alone.
    Plain,
    /// "Mia's".
    Owner,
    /// "Mia is", "Mia will": a contraction written out.
    Verb(&'static str),
}

fn pick(said: &Pronouns, who: Who) -> Option<&Piece> {
    match who {
        Who::Me => said.me.as_ref(),
        Who::You => said.you.as_ref(),
        Who::Them => said.them.as_ref(),
    }
}

fn replace_pronouns(text: &str, said: &Pronouns, chinese: bool) -> Vec<Piece> {
    if chinese || text.chars().any(is_han) {
        replace_chinese(text, said)
    } else {
        replace_english(text, said)
    }
}

/// What 我 is the first character of when it speaks for an organisation (我公司 is the speaker's company, not the
/// speaker): with two characters, as 我公布 and 我负责 stay the speaker's own (AISHELL-4: 「我公司能。」 was written
/// 「具体解决办法请说话人 D公司负责」, and the model wrote D公司 after it, 2026-12-18).
const OUR_ORGANISATION: [&str; 13] = ["公司", "单位", "部门", "集团", "团队", "小组", "社区", "小区", "机构", "政府", "企业", "物业", "医院"];

/// 我, 你, 您, 他, 她 for one person, as the person: not 我们, 其他, 他人, 吉他, 迷你, 自我, 我方, 我公司 and the like.
fn chinese_pronoun(chars: &[char], i: usize) -> Option<Who> {
    let before = i.checked_sub(1).map(|j| chars[j]);
    let after = chars.get(i + 1).copied();
    if after == Some('们') {
        return None;
    }
    match chars[i] {
        '我' if before != Some('自') && !after.is_some_and(|c| "方司国校院厂军行".contains(c)) && !our_organisation(chars, i) => Some(Who::Me),
        '你' if before != Some('迷') => Some(Who::You),
        '您' => Some(Who::You),
        '他' if !before.is_some_and(|c| "其吉利排".contains(c)) && !after.is_some_and(|c| "人乡国者处日山".contains(c)) => Some(Who::Them),
        '她' => Some(Who::Them),
        _ => None,
    }
}

fn our_organisation(chars: &[char], i: usize) -> bool {
    let next: String = chars.iter().skip(i + 1).take(2).collect();
    OUR_ORGANISATION.contains(&next.as_str())
}

fn replace_chinese(text: &str, said: &Pronouns) -> Vec<Piece> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = vec![];
    let mut run = String::new();
    for i in 0..chars.len() {
        match chinese_pronoun(&chars, i) {
            Some(who) => {
                push_text(&mut out, &run);
                run.clear();
                match pick(said, who) {
                    Some(piece) => out.push(piece.clone()),
                    // Nobody to say it is: not a guess, and not the pronoun either.
                    None => push_text(&mut out, "有人"),
                }
            }
            None => run.push(chars[i]),
        }
    }
    push_text(&mut out, &run);
    out
}

/// An English pronoun for one person, and how it is written as a name. "I" only as a capital, and not as a
/// numeral ("Phase I"); "her" is taken as the person, not as theirs.
fn english_pronoun(word: &str, before: Option<&str>) -> Option<(Who, Form)> {
    let lower = word.to_ascii_lowercase().replace('’', "'");
    let numeral = before.is_some_and(|b| ["phase", "part", "type", "level", "stage", "class", "chapter", "section", "war", "grade", "tier", "act", "volume", "vol", "step"].contains(&b.to_ascii_lowercase().as_str()));
    let me = word == "I" || word.starts_with("I'") || word.starts_with("I’");
    Some(match lower.as_str() {
        "i" if me && !numeral => (Who::Me, Form::Plain),
        "i'm" if me => (Who::Me, Form::Verb(" is")),
        "i'll" if me => (Who::Me, Form::Verb(" will")),
        "i've" if me => (Who::Me, Form::Verb(" has")),
        "i'd" if me => (Who::Me, Form::Verb(" would")),
        "me" | "myself" => (Who::Me, Form::Plain),
        "my" | "mine" => (Who::Me, Form::Owner),
        "you" | "yourself" if !before.is_some_and(|b| b.eq_ignore_ascii_case("thank")) => (Who::You, Form::Plain),
        "your" | "yours" => (Who::You, Form::Owner),
        "you're" => (Who::You, Form::Verb(" is")),
        "you'll" => (Who::You, Form::Verb(" will")),
        "you've" => (Who::You, Form::Verb(" has")),
        "you'd" => (Who::You, Form::Verb(" would")),
        "he" | "him" | "himself" | "she" | "her" | "herself" => (Who::Them, Form::Plain),
        "his" | "hers" => (Who::Them, Form::Owner),
        "he's" | "she's" => (Who::Them, Form::Verb(" is")),
        "he'll" | "she'll" => (Who::Them, Form::Verb(" will")),
        "he'd" | "she'd" => (Who::Them, Form::Verb(" would")),
        _ => return None,
    })
}

fn replace_english(text: &str, said: &Pronouns) -> Vec<Piece> {
    // Words, with an apostrophe inside one ("I'm") kept in it.
    let mut spans: Vec<(usize, usize)> = vec![];
    let bytes: Vec<(usize, char)> = text.char_indices().collect();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i].1.is_ascii_alphabetic() {
            let start = bytes[i].0;
            let mut j = i;
            while j + 1 < bytes.len() && (bytes[j + 1].1.is_ascii_alphanumeric() || ("'’".contains(bytes[j + 1].1) && bytes.get(j + 2).is_some_and(|c| c.1.is_ascii_alphabetic()))) {
                j += 1;
            }
            let end = bytes[j].0 + bytes[j].1.len_utf8();
            spans.push((start, end));
            i = j + 1;
        } else {
            i += 1;
        }
    }
    let mut out = vec![];
    let mut last = 0;
    // A subject's verb that follows it, written for the person: "I am" is "Mia is".
    let mut fix_next: Option<Who> = None;
    for (k, &(start, end)) in spans.iter().enumerate() {
        let word = &text[start..end];
        if let Some(who) = fix_next.take() {
            let verb = match (who, word.to_ascii_lowercase().as_str()) {
                (_, "am" | "are") => Some("is"),
                (_, "have") => Some("has"),
                (_, "were") => Some("was"),
                _ => None,
            };
            if let Some(verb) = verb {
                push_text(&mut out, &text[last..start]);
                push_text(&mut out, verb);
                last = end;
                continue;
            }
        }
        let before = k.checked_sub(1).map(|b| &text[spans[b].0..spans[b].1]);
        let Some((who, form)) = english_pronoun(word, before) else { continue };
        push_text(&mut out, &text[last..start]);
        let subject = matches!(word.to_ascii_lowercase().as_str(), "i" | "you");
        match pick(said, who) {
            Some(piece) => out.push(piece.clone()),
            None => push_text(&mut out, "someone"),
        }
        match form {
            Form::Plain => {}
            Form::Owner => push_text(&mut out, "'s"),
            Form::Verb(v) => push_text(&mut out, v),
        }
        if subject && form == Form::Plain {
            fix_next = Some(who);
        }
        last = end;
    }
    push_text(&mut out, &text[last..]);
    out
}

fn by_of(extra: &Map<String, Value>) -> Option<&str> {
    extra.get("by").and_then(Value::as_str)
}

/// After the model drew: every label it wrote or changed has its people as references, pronouns and other names
/// written as the people they stand for; labels written otherwise (by hand, before) have the names they hold as
/// references; and those with references show today's names. Imported text is left exactly as it is.
pub fn name_board(before: &Graph, after: &mut Graph, meeting: &Meeting, lines: &[Utterance], recent: &[Utterance]) -> bool {
    let mut changed = refresh_graph(after, meeting.roster);
    let drawn = |id: &str, label: &str| before.nodes.iter().find(|n| n.id == id).is_none_or(|n| n.label != label);
    for node in &mut after.nodes {
        let chinese = chinese(&node.label, meeting.english);
        changed |= set_owner(&mut node.extra, meeting, chinese);
        if matches!(node.kind, Kind::Region | Kind::Clip) || node.extra.contains_key(KEY) {
            continue;
        }
        let said = (node.ink == "ink" && drawn(&node.id, &node.label)).then(|| meeting.pronouns(by_of(&node.extra), lines, recent));
        if let Some(template) = meeting.resolve(&node.label, said.as_ref()) {
            let node = &mut **node;
            node.label = render(&template);
            if has_people(&template) {
                node.extra.insert(KEY.into(), Value::String(template));
            }
            changed = true;
        }
    }
    for edge in &mut after.edges {
        let chinese = chinese(edge.label.as_deref().unwrap_or_default(), meeting.english);
        changed |= set_owner(&mut edge.extra, meeting, chinese);
        let Some(label) = edge.label.clone() else { continue };
        if edge.extra.contains_key(KEY) {
            continue;
        }
        let new = edge.ink == "ink" && before.edges.iter().find(|e| e.from == edge.from && e.to == edge.to).is_none_or(|e| e.label.as_deref() != Some(label.as_str()));
        let said = new.then(|| meeting.pronouns(by_of(&edge.extra), lines, recent));
        if let Some(template) = meeting.resolve(&label, said.as_ref()) {
            let edge = &mut **edge;
            edge.label = Some(render(&template));
            if has_people(&template) {
                edge.extra.insert(KEY.into(), Value::String(template));
            }
            changed = true;
        }
    }
    changed
}

/// The names a board holds as words become references, with nobody's pronouns touched: labels from before
/// references, or written by hand, so that a rename made next reaches them too.
pub fn find_names(graph: &mut Graph, meeting: &Meeting) -> bool {
    name_board(&graph.clone(), graph, meeting, &[], &[])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::NodeData;
    use serde_json::json;

    fn roster() -> Roster {
        Roster {
            people: vec![
                Person { id: "p1".into(), name: "李翔".into(), aliases: vec!["翔哥".into(), "李想".into()] },
                Person { id: "p2".into(), name: "Mia Chen".into(), aliases: vec!["Mimi".into()] },
                Person { id: "p3".into(), name: "王芳".into(), aliases: vec![] },
            ],
        }
    }

    fn line(speaker: &str, text: &str) -> Utterance {
        Utterance { speaker: Some(speaker.into()), text: text.into(), pointing: vec![] }
    }

    fn node(id: &str, label: &str, by: Option<&str>) -> crate::graph::Node {
        let mut extra = Map::new();
        if let Some(by) = by {
            extra.insert("by".into(), json!(by));
        }
        crate::graph::Ordered::new(NodeData { id: id.into(), label: label.into(), aliases: vec![], kind: Kind::Item, parent: None, group: None, marks: vec![], icon: None, ink: "ink".into(), extra })
    }

    fn drawn(labels: &[(&str, Option<&str>)], meeting: &Meeting, lines: &[Utterance], recent: &[Utterance]) -> Graph {
        let mut g = Graph::default();
        for (i, (label, by)) in labels.iter().enumerate() {
            g.nodes.push(node(&format!("n{i}"), label, *by));
        }
        name_board(&Graph::default(), &mut g, meeting, lines, recent);
        g
    }

    #[test]
    fn i_is_whoever_said_it() {
        let r = roster();
        let m = Meeting { roster: &r, speakers: vec!["李翔".into(), "B".into()], english: false };
        let g = drawn(&[("我负责部署", Some("李翔")), ("我的方案", Some("B")), ("我们周五上线", Some("李翔"))], &m, &[line("李翔", "我来负责部署")], &[]);
        assert_eq!(g.nodes[0].label, "李翔负责部署");
        assert_eq!(g.nodes[0].extra[KEY], "⟦p:p1|李翔⟧负责部署");
        assert_eq!(g.nodes[1].label, "说话人 B的方案", "a speaker without a name is written as the transcript shows them");
        assert_eq!(g.nodes[2].label, "我们周五上线", "我们 is everyone, not one person");
        assert!(!g.nodes[2].extra.contains_key(KEY));
    }

    #[test]
    fn i_in_english_with_its_verb() {
        let r = roster();
        let m = Meeting { roster: &r, speakers: vec!["Mia Chen".into(), "C".into()], english: true };
        let g = drawn(&[("I am on the release", Some("Mia Chen")), ("I'll send my notes", Some("Mia Chen")), ("Phase I rollout", Some("Mia Chen")), ("ask me", Some("C"))], &m, &[], &[]);
        assert_eq!(g.nodes[0].label, "Mia Chen is on the release");
        assert_eq!(g.nodes[1].label, "Mia Chen will send Mia Chen's notes");
        assert_eq!(g.nodes[2].label, "Phase I rollout");
        assert_eq!(g.nodes[3].label, "ask Speaker C");
    }

    #[test]
    fn an_english_label_with_a_name_in_chinese_characters_stays_english() {
        let r = roster();
        let m = Meeting { roster: &r, speakers: vec!["李翔".into(), "B".into()], english: true };
        // Who says "I" is a speaker known only by a letter: "Speaker B", not 说话人 B.
        let g = drawn(&[("李翔 and I review the plan", Some("B"))], &m, &[line("B", "李翔 and I will review the plan")], &[]);
        assert_eq!(g.nodes[0].label, "李翔 and Speaker B review the plan");
        // Three speaking and nobody named: "someone", not 有人, and not "you" either.
        let m3 = Meeting { roster: &r, speakers: vec!["李翔".into(), "王芳".into(), "C".into()], english: true };
        let three = [line("王芳", "okay"), line("C", "sure"), line("李翔", "can you check the logs, 王芳 is busy")];
        let g = drawn(&[("you check logs; 王芳 busy", Some("李翔"))], &m3, &three[2..], &three[..2]);
        assert_eq!(g.nodes[0].label, "someone check logs; 王芳 busy");
    }

    #[test]
    fn you_is_the_one_spoken_to_and_nobody_is_guessed() {
        let r = roster();
        let m = Meeting { roster: &r, speakers: vec!["李翔".into(), "王芳".into(), "C".into()], english: false };
        // Two people talking: 你 is the other one.
        let two = [line("王芳", "这个接口谁来写"), line("李翔", "你来写吧")];
        let g = drawn(&[("你写接口", Some("李翔"))], &m, &two[1..], &two[..1]);
        assert_eq!(g.nodes[0].label, "王芳写接口");
        // Called by name at the head of the line, even with three speaking.
        let called = [line("C", "嗯"), line("王芳", "好")];
        let m3 = Meeting { roster: &r, speakers: vec!["李翔".into(), "王芳".into(), "C".into()], english: false };
        let g = drawn(&[("您看日志", Some("C"))], &m3, &[line("C", "王芳，你看一下日志")], &called);
        assert_eq!(g.nodes[0].label, "王芳看日志");
        // Three people and nobody named: not a guess, and not 你 either.
        let three = [line("王芳", "嗯"), line("C", "好的"), line("李翔", "你看下日志")];
        let g = drawn(&[("你看日志", Some("李翔"))], &m3, &three[2..], &three[..2]);
        assert_eq!(g.nodes[0].label, "有人看日志");
    }

    #[test]
    fn he_is_the_one_other_person_named() {
        let r = roster();
        let m = Meeting { roster: &r, speakers: vec!["李翔".into(), "B".into()], english: false };
        let g = drawn(&[("他负责前端", Some("B")), ("其他问题", Some("B")), ("吉他社", Some("B"))], &m, &[line("B", "王芳那边呢？他负责前端")], &[]);
        assert_eq!(g.nodes[0].label, "王芳负责前端");
        assert_eq!(g.nodes[1].label, "其他问题");
        assert_eq!(g.nodes[2].label, "吉他社");
        let none = drawn(&[("她来定", Some("B"))], &m, &[line("B", "她来定")], &[]);
        assert_eq!(none.nodes[0].label, "有人来定");
        let m = Meeting { roster: &r, speakers: vec!["Mia Chen".into(), "B".into()], english: true };
        let g = drawn(&[("his draft", Some("B")), ("he'll review", Some("B"))], &m, &[line("B", "Did Mimi finish? he'll review it")], &[]);
        assert_eq!(g.nodes[0].label, "Mia Chen's draft");
        assert_eq!(g.nodes[1].label, "Mia Chen will review");
    }

    #[test]
    fn other_names_and_misheard_ones_are_written_as_the_name() {
        let r = roster();
        let m = Meeting { roster: &r, speakers: vec!["B".into()], english: false };
        let g = drawn(&[("翔哥：数据库迁移", Some("B")), ("李想跟进", Some("B"))], &m, &[], &[]);
        assert_eq!(g.nodes[0].label, "李翔：数据库迁移");
        assert_eq!(g.nodes[0].extra[KEY], "⟦p:p1|李翔⟧：数据库迁移");
        assert_eq!(g.nodes[1].label, "李翔跟进");
        // Someone else whose name holds another's is taken whole: 李翔宇 is not 李翔.
        let m = Meeting { roster: &r, speakers: vec!["B".into(), "李翔宇".into()], english: false };
        let g = drawn(&[("李翔宇的需求", Some("B"))], &m, &[], &[]);
        assert_eq!(g.nodes[0].extra[KEY], "⟦s:李翔宇|说话人 ⟧的需求");
        let m = Meeting { roster: &r, speakers: vec![], english: true };
        let g = drawn(&[("Mimi owns QA", None), ("mimicry tests", None)], &m, &[], &[]);
        assert_eq!(g.nodes[0].label, "Mia Chen owns QA");
        assert_eq!(g.nodes[1].label, "mimicry tests", "Latin names only as whole words");
    }

    #[test]
    fn a_rename_in_settings_reaches_every_label() {
        let mut r = roster();
        let m = Meeting { roster: &r, speakers: vec![], english: false };
        let mut g = drawn(&[("李翔：部署", None), ("问王芳和李翔", None)], &m, &[], &[]);
        r.people[0].name = "李小翔".into();
        assert!(refresh_graph(&mut g, &r));
        assert_eq!(g.nodes[0].label, "李小翔：部署");
        assert_eq!(g.nodes[1].label, "问王芳和李小翔");
        assert!(!refresh_graph(&mut g, &r), "nothing more to change");
        // Someone no longer saved keeps the last name they had.
        r.people.remove(0);
        refresh_graph(&mut g, &r);
        assert_eq!(g.nodes[0].label, "李小翔：部署");
    }

    #[test]
    fn a_speaker_renamed_in_the_meeting_and_then_saved() {
        let mut r = roster();
        let m = Meeting { roster: &r, speakers: vec!["B".into()], english: false };
        let mut g = drawn(&[("我来写文档", Some("B"))], &m, &[], &[]);
        assert_eq!(g.nodes[0].label, "说话人 B来写文档");
        rename_speaker_graph(&mut g, "B", "赵工");
        assert_eq!(g.nodes[0].label, "赵工来写文档");
        // Saved as a person with that name: from now on their saved name follows.
        r.people.push(Person { id: "p9".into(), name: "赵工".into(), aliases: vec![] });
        refresh_graph(&mut g, &r);
        assert_eq!(g.nodes[0].extra[KEY], "⟦p:p9|赵工⟧来写文档");
        r.people[3].name = "赵明".into();
        refresh_graph(&mut g, &r);
        assert_eq!(g.nodes[0].label, "赵明来写文档");
        // Renamed in the meeting: the meeting's name for them is written.
        rename_speaker_graph(&mut g, "赵明", "老赵");
        assert_eq!(g.nodes[0].label, "老赵来写文档");
    }

    #[test]
    fn a_label_written_over_keeps_its_new_words() {
        let r = roster();
        let m = Meeting { roster: &r, speakers: vec![], english: false };
        let mut g = drawn(&[("李翔：部署", None)], &m, &[], &[]);
        g.nodes[0].label = "部署改到下周".into();
        refresh_graph(&mut g, &r);
        assert_eq!(g.nodes[0].label, "部署改到下周");
        assert!(!g.nodes[0].extra.contains_key(KEY));
    }

    #[test]
    fn our_organisation_is_not_the_speaker_but_what_they_do_is() {
        let pronoun = |text: &str| {
            let chars: Vec<char> = text.chars().collect();
            (0..chars.len()).filter(|&i| super::chinese_pronoun(&chars, i).is_some()).count()
        };
        for organisation in ["具体解决办法请我公司负责", "我公司能。", "我单位同意", "我部门来跟", "我团队负责", "我物业会处理", "我司负责", "我方同意", "我们负责"] {
            assert_eq!(pronoun(organisation), 0, "{organisation}");
        }
        for me in ["我负责", "我公布结果", "我公开说", "我单独跟进", "我部署一下", "我小时候", "我企图", "我来", "我。"] {
            assert_eq!(pronoun(me), 1, "{me}");
        }
    }

    #[test]
    fn written_by_hand_pronouns_stay_but_names_become_references() {
        let r = roster();
        let m = Meeting { roster: &r, speakers: vec!["B".into()], english: false };
        let mut g = Graph::default();
        g.nodes.push(node("n1", "我记一下：李翔跟进", None));
        g.nodes.push(node("n2", "说话人 B 的问题", None));
        find_names(&mut g, &m);
        assert_eq!(g.nodes[0].label, "我记一下：李翔跟进");
        assert_eq!(g.nodes[0].extra[KEY], "我记一下：⟦p:p1|李翔⟧跟进");
        assert_eq!(g.nodes[1].extra[KEY], "⟦s:B|说话人 ⟧ 的问题");
    }

    #[test]
    fn a_file_read_from_disk_shows_todays_names_everywhere_in_it() {
        let mut r = roster();
        let m = Meeting { roster: &r, speakers: vec![], english: false };
        let g = drawn(&[("王芳：测试", None)], &m, &[], &[]);
        let mut file = json!({ "graph": g, "pages": [{ "graph": g, "steps": [{ "d": { "nodes": { "set": [g.nodes[0]] } } }] }] });
        r.people[2].name = "王小芳".into();
        assert!(refresh_value(&mut file, &r));
        assert_eq!(file["graph"]["nodes"][0]["label"], "王小芳：测试");
        assert_eq!(file["pages"][0]["graph"]["nodes"][0]["label"], "王小芳：测试");
        assert_eq!(file["pages"][0]["steps"][0]["d"]["nodes"]["set"][0]["label"], "王小芳：测试");
        rename_speaker_value(&mut file, "王小芳", "芳姐");
        assert_eq!(file["pages"][0]["graph"]["nodes"][0]["label"], "芳姐：测试");
    }

    #[test]
    fn the_people_file_is_read_as_saved() {
        let file = json!({ "people": [{ "id": "p1", "name": "李翔", "aliases": [{ "text": "翔哥" }, { "text": "李想", "misheard": true }], "created": 1 }, { "id": "", "name": "x" }] });
        let r = Roster::from_file(&file);
        assert_eq!(r.people, vec![Person { id: "p1".into(), name: "李翔".into(), aliases: vec!["翔哥".into(), "李想".into()] }]);
    }

    #[test]
    fn who_raised_a_point_is_shown_by_name_and_follows_renames() {
        let mut r = roster();
        let m = Meeting { roster: &r, speakers: vec!["李翔".into(), "B".into()], english: false };
        let mut g = drawn(&[("备选：园区", Some("B")), ("电商", Some("李翔"))], &m, &[], &[]);
        assert_eq!(owner(&g.nodes[0].extra, true).as_deref(), Some("说话人 B"));
        assert_eq!(owner(&g.nodes[1].extra, true).as_deref(), Some("李翔"));
        r.people[0].name = "李晓翔".into();
        refresh_graph(&mut g, &r);
        assert_eq!(owner(&g.nodes[1].extra, true).as_deref(), Some("李晓翔"));
        assert_eq!(g.nodes[1].extra["by"], "李翔", "who raised it stays as the transcript names them");
        // A speaker renamed in the meeting: `by` is renamed with the lines, and the owner shown follows.
        crate::speakers::rename_by(&mut g, "B", "赵工");
        rename_speaker_graph(&mut g, "B", "赵工");
        assert_eq!(owner(&g.nodes[0].extra, true).as_deref(), Some("赵工"));
        // Without a reference, a letter still reads as a speaker.
        let mut extra = Map::new();
        extra.insert("by".into(), json!("C"));
        assert_eq!(owner(&extra, false).as_deref(), Some("Speaker C"));
    }

    #[test]
    fn automatic_speakers_are_letters() {
        assert!(is_automatic("B") && is_automatic("A2") && !is_automatic("Bo") && !is_automatic("李翔") && !is_automatic(""));
    }
}
