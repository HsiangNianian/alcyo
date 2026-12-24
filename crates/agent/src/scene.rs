//! Scene packs (#389): presets that fit the board to a kind of small meeting, Education, an engineering
//! brainstorm or team planning. A pack brings three things: the terms to hear right, how the board draws, and
//! about how many people speak.
//!
//! The terms are hints and nothing more. The user's own glossary rewrites the transcript
//! ([`crate::sound::Glossary::correct`]), and matches Chinese by any toneless reading of each character, so a pack
//! of everyday subject words in that list would turn 现成 into 线程 and 滑雪 into 化学 in ordinary speech. Pack
//! terms never go there: only those the line seems to say are named to the board model, within a small budget,
//! the way [`crate::sound::board_hints`] names the board's labels.
//!
//! The packs themselves are data, in `crates/agent/scenes/*.json`: the terms with where they come from, the
//! guidance added to the line-by-line prompt, the parts a summary is laid out in, the columns of the board's top
//! strip ([`Scene::strip`]), and an example board written in the board model's own commands.
//!
//! A good board, as agreed for every scene: a strip across the top whose columns the scene chooses (General: what was
//! decided, what is to do, what is still open, and the givens apart, never as decisions), then the topics below. A
//! column with nothing in it is not drawn, and with every column empty there is no strip, only the topics. Statements,
//! not quotes; no small talk, no repeats, the numbers kept, nothing made up.

use crate::sound::{self, Term};
use alcyo_board::graph::{parse_ops, Graph};
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::OnceLock;

/// What kind of meeting this is. A meeting saved before scenes, or with a scene this version does not know, is
/// [`Scene::General`]: the user's glossary and the usual board.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Scene {
    #[default]
    General,
    Education,
    Engineering,
    Team,
    Research,
    Product,
}

impl Scene {
    /// In the order they are offered.
    pub const ALL: [Scene; 6] = [Scene::General, Scene::Education, Scene::Engineering, Scene::Team, Scene::Research, Scene::Product];
    /// The ones with a pack.
    pub const PACKS: [Scene; 5] = [Scene::Education, Scene::Engineering, Scene::Team, Scene::Research, Scene::Product];

    /// As a meeting file and the settings keep it.
    pub fn id(self) -> &'static str {
        match self {
            Self::General => "general",
            Self::Education => "edu",
            Self::Engineering => "eng",
            Self::Team => "team",
            Self::Research => "paper",
            Self::Product => "prod",
        }
    }

    pub fn from_id(id: &str) -> Self {
        Self::ALL.into_iter().find(|s| s.id() == id).unwrap_or_default()
    }

    /// The scene a meeting file names; General when it names none.
    pub fn of_meeting(raw: Option<&Value>) -> Self {
        raw.and_then(Value::as_str).map_or(Self::General, Self::from_id)
    }

    /// The columns of the board's top strip in this scene, in order: the pack's, or General's.
    pub fn strip(self) -> &'static [Column] {
        self.pack().map_or_else(general_strip, |p| p.strip.as_slice())
    }

    pub fn pack(self) -> Option<&'static Pack> {
        let all = packs();
        match self {
            Self::General => None,
            Self::Education => Some(&all[0]),
            Self::Engineering => Some(&all[1]),
            Self::Team => Some(&all[2]),
            Self::Research => Some(&all[3]),
            Self::Product => Some(&all[4]),
        }
    }
}

#[derive(Clone, Debug, Deserialize)]
pub struct Both<T> {
    pub zh: T,
    pub en: T,
}

impl<T> Both<T> {
    pub fn get(&self, english: bool) -> &T {
        if english {
            &self.en
        } else {
            &self.zh
        }
    }
}

/// One list of a pack's terms and where it comes from: only sources whose licence lets them ship (written for
/// the app, THUOCL, Wikidata, jieba or HanLP), never termonline, the IEEE Thesaurus or CC-CEDICT.
#[derive(Clone, Debug, Deserialize)]
pub struct TermList {
    pub source: String,
    /// Each as the glossary writes it, `Name` or `Name = heard, heard`; `|off` after it when the pack starts
    /// with it switched off.
    pub terms: Vec<String>,
}

/// What a column of the board's top strip holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    /// What the meeting settled: the chair decided it or the room agreed; never one person's view.
    Decision,
    /// A task someone is to do.
    Action,
    /// A question the meeting raised and left open.
    Open,
    /// A condition given from outside (a brief's budget or target): shown apart, never as a decision.
    Given,
    /// Something stuck that holds up work.
    Blocker,
    /// A dated step of the plan.
    Milestone,
    /// What a lesson stresses.
    Key,
    /// A student's question, with its answer.
    Question,
    /// A student or matter to come back to.
    Followup,
}

impl Role {
    pub fn id(self) -> &'static str {
        match self {
            Self::Decision => "decision",
            Self::Action => "action",
            Self::Open => "open",
            Self::Given => "given",
            Self::Blocker => "blocker",
            Self::Milestone => "milestone",
            Self::Key => "key",
            Self::Question => "question",
            Self::Followup => "followup",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        [Self::Decision, Self::Action, Self::Open, Self::Given, Self::Blocker, Self::Milestone, Self::Key, Self::Question, Self::Followup].into_iter().find(|r| r.id() == id)
    }
}

/// A column of the board's top strip: what it holds and its title in either language.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Column {
    pub role: Role,
    pub zh: String,
    pub en: String,
}

impl Column {
    pub fn title(&self, english: bool) -> &str {
        if english {
            &self.en
        } else {
            &self.zh
        }
    }
}

/// The strip of a meeting with no pack: decided, to do, open, and the givens apart.
fn general_strip() -> &'static [Column] {
    static STRIP: OnceLock<Vec<Column>> = OnceLock::new();
    STRIP.get_or_init(|| {
        let column = |role, zh: &str, en: &str| Column { role, zh: zh.into(), en: en.into() };
        vec![column(Role::Decision, "决定", "Decided"), column(Role::Action, "待办", "To do"), column(Role::Open, "未决", "Open"), column(Role::Given, "已给定", "Given")]
    })
}

#[derive(Clone, Debug, Deserialize)]
pub struct Pack {
    pub id: String,
    /// About how many people speak in this kind of meeting: the speaker count a meeting in it starts with.
    pub people: usize,
    /// The parts a summary of this kind of meeting is laid out in.
    pub summary: Both<Vec<String>>,
    /// The columns of the board's top strip, in order ([`Scene::strip`]).
    pub strip: Vec<Column>,
    /// What the line-by-line prompt is told about this kind of meeting, with a few examples.
    pub guide: Both<String>,
    /// An example board, as the board model's commands: shown in the pack, and a check that the board can draw
    /// everything the guide asks for.
    pub example: Both<Vec<String>>,
    pub terms: Vec<TermList>,
}

/// A pack's term, with whether it is in use.
#[derive(Clone, Debug, PartialEq)]
pub struct PackTerm {
    pub term: Term,
    pub on: bool,
    /// Added by the user, rather than one of the pack's.
    pub own: bool,
}

fn packs() -> &'static [Pack; 5] {
    static PACKS: OnceLock<[Pack; 5]> = OnceLock::new();
    PACKS.get_or_init(|| {
        let read = |text: &str| serde_json::from_str::<Pack>(text).expect("a scene pack in the repository reads");
        [
            read(include_str!("../scenes/edu.json")),
            read(include_str!("../scenes/eng.json")),
            read(include_str!("../scenes/team.json")),
            read(include_str!("../scenes/paper.json")),
            read(include_str!("../scenes/prod.json")),
        ]
    })
}

fn parse_term(line: &str) -> Option<(Term, bool)> {
    let (line, off) = match line.strip_suffix("|off") {
        Some(rest) => (rest, true),
        None => (line, false),
    };
    let term = sound::Glossary::parse(line).terms.into_iter().next()?;
    Some((term, !off))
}

impl Pack {
    /// The pack's terms as it ships them, each with whether it starts on.
    pub fn shipped(&self) -> Vec<(Term, bool)> {
        self.terms.iter().flat_map(|l| &l.terms).filter_map(|t| parse_term(t)).collect()
    }

    /// The example board, built by the board model's own commands.
    pub fn example(&self, english: bool) -> Graph {
        let mut g = Graph::default();
        g.apply(&parse_ops(&self.example.get(english).join("\n")));
        g
    }
}

/// What the user has chosen about scenes, as the settings keep it (`Settings::scenes`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Choices {
    /// The scene a new meeting starts in: the last one chosen, on the empty board or in Settings.
    pub default: Scene,
    /// For each pack, its terms switched off and on against how it ships, the user's own terms (each as the
    /// glossary writes it), and its speaker count if changed.
    pub packs: Vec<(Scene, PackChoices)>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PackChoices {
    pub off: Vec<String>,
    pub on: Vec<String>,
    pub own: Vec<String>,
    pub people: Option<usize>,
}

/// The most people a speaker count may say: as many voices as are told apart.
pub const MOST_PEOPLE: usize = alcyo_board::speakers::MOST_SPEAKERS;

impl Choices {
    pub fn read(v: &Value) -> Self {
        let strings = |v: &Value| -> Vec<String> { v.as_array().map(|a| a.iter().filter_map(|s| s.as_str().map(str::to_string)).collect()).unwrap_or_default() };
        let packs = Scene::PACKS
            .into_iter()
            .filter_map(|s| {
                let p = v["packs"].get(s.id())?;
                Some((s, PackChoices { off: strings(&p["off"]), on: strings(&p["on"]), own: strings(&p["own"]), people: p["people"].as_u64().map(|n| (n as usize).clamp(1, MOST_PEOPLE)) }))
            })
            .collect();
        Self { default: v["default"].as_str().map_or(Scene::General, Scene::from_id), packs }
    }

    pub fn to_value(&self) -> Value {
        let mut packs = serde_json::Map::new();
        for (s, c) in &self.packs {
            if *c != PackChoices::default() {
                packs.insert(s.id().into(), json!({ "off": c.off, "on": c.on, "own": c.own, "people": c.people }));
            }
        }
        json!({ "default": self.default.id(), "packs": packs })
    }

    pub fn of(&self, scene: Scene) -> PackChoices {
        self.packs.iter().find(|(s, _)| *s == scene).map(|(_, c)| c.clone()).unwrap_or_default()
    }

    fn of_mut(&mut self, scene: Scene) -> &mut PackChoices {
        if !self.packs.iter().any(|(s, _)| *s == scene) {
            self.packs.push((scene, PackChoices::default()));
        }
        &mut self.packs.iter_mut().find(|(s, _)| *s == scene).expect("just added").1
    }

    /// A pack's terms as the user has them: the pack's, each on or off, then the user's own.
    pub fn terms(&self, scene: Scene) -> Vec<PackTerm> {
        let Some(pack) = scene.pack() else { return vec![] };
        let c = self.of(scene);
        let mut out: Vec<PackTerm> = pack
            .shipped()
            .into_iter()
            .map(|(term, on)| {
                let on = if c.off.contains(&term.text) { false } else { on || c.on.contains(&term.text) };
                PackTerm { term, on, own: false }
            })
            .collect();
        for line in &c.own {
            if let Some((term, _)) = parse_term(line) {
                let on = !c.off.contains(&term.text);
                out.push(PackTerm { term, on, own: true });
            }
        }
        out
    }

    /// The terms in use, and how many there are in all.
    pub fn counts(&self, scene: Scene) -> (usize, usize) {
        let terms = self.terms(scene);
        (terms.iter().filter(|t| t.on).count(), terms.len())
    }

    /// Switch a term on or off.
    pub fn toggle(&mut self, scene: Scene, text: &str) {
        let Some(term) = self.terms(scene).into_iter().find(|t| t.term.text == text) else { return };
        let shipped_on = scene.pack().is_some_and(|p| p.shipped().iter().any(|(t, on)| t.text == text && *on)) || term.own;
        let c = self.of_mut(scene);
        c.off.retain(|t| t != text);
        c.on.retain(|t| t != text);
        // Kept as a difference from how the pack ships, so a later version's own changes still reach the user.
        match (term.on, shipped_on) {
            (true, true) => c.off.push(text.to_string()),
            (false, false) => c.on.push(text.to_string()),
            _ => {}
        }
    }

    /// Add the user's own term, written as the glossary writes one; one already in the pack is switched on.
    pub fn add(&mut self, scene: Scene, line: &str) -> bool {
        let Some((term, _)) = parse_term(line.trim()) else { return false };
        if let Some(have) = self.terms(scene).into_iter().find(|t| t.term.text == term.text) {
            if !have.on {
                self.toggle(scene, &term.text);
            }
            return false;
        }
        let written = if term.heard.is_empty() { term.text.clone() } else { format!("{} = {}", term.text, term.heard.join(", ")) };
        self.of_mut(scene).own.push(written);
        true
    }

    /// Take away one of the user's own terms.
    pub fn remove(&mut self, scene: Scene, text: &str) {
        let c = self.of_mut(scene);
        c.own.retain(|line| parse_term(line).is_none_or(|(t, _)| t.text != text));
        c.off.retain(|t| t != text);
    }

    /// About how many people speak in this kind of meeting.
    pub fn people(&self, scene: Scene) -> Option<usize> {
        let pack = scene.pack()?;
        Some(self.of(scene).people.unwrap_or(pack.people))
    }

    pub fn set_people(&mut self, scene: Scene, people: usize) {
        let Some(pack) = scene.pack() else { return };
        let n = people.clamp(1, MOST_PEOPLE);
        self.of_mut(scene).people = (n != pack.people).then_some(n);
    }

    /// The terms in use, as the glossary writes them, one a line: the pack's Text view.
    pub fn as_text(&self, scene: Scene) -> String {
        let mut on: Vec<Term> = self.terms(scene).into_iter().filter(|t| t.on).map(|t| t.term).collect();
        // Those with ways they are heard first, as they are the ones worth reading.
        on.sort_by_key(|t| std::cmp::Reverse(t.heard.len()));
        sound::Glossary { terms: on, ..sound::Glossary::default() }.to_text()
    }

    /// What the board model is told for a meeting in this scene: [`Hints`], or None for General.
    pub fn hints(&self, scene: Scene) -> Option<Hints> {
        scene.pack()?;
        Some(Hints { scene, terms: self.terms(scene).into_iter().filter(|t| t.on).map(|t| t.term).collect() })
    }
}

/// A meeting's scene as the board model hears it: the pack's guidance, and the terms in use, which are only ever
/// hints. Never merged into the glossary that rewrites the transcript.
#[derive(Clone, Debug, PartialEq)]
pub struct Hints {
    pub scene: Scene,
    pub terms: Vec<Term>,
}

/// The most pack terms named for one line, and the most characters they take: the local model's context is about
/// 6,000 tokens, most of them its instructions and the board.
const MOST_HINTS: usize = 6;
const HINT_CHARS: usize = 240;

/// Pack terms the line seems to say, each with what in the line it may be: a term heard as written gives no hint
/// (the model already reads it), a way it is heard gives one, and so does a run of Chinese characters reading like
/// it, or English words said like it. As [`sound::board_hints`], a reading that fits two terms says nothing.
pub fn heard_terms(text: &str, terms: &[Term]) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = vec![];
    let lower = text.to_lowercase();
    let add = |out: &mut Vec<(String, String)>, heard: String, term: &str| {
        if !out.iter().any(|(h, t)| *h == heard || t == term) {
            out.push((heard, term.to_string()));
        }
    };
    for term in terms {
        if lower.contains(&term.text.to_lowercase()) {
            continue;
        }
        for heard in &term.heard {
            let h = heard.to_lowercase();
            let latin = h.is_ascii();
            let found = if latin { word_found(&lower, &h) } else { lower.contains(&h) };
            if found {
                add(&mut out, heard.clone(), &term.text);
            }
        }
    }
    let labels: Vec<&str> = terms.iter().map(|t| t.text.as_str()).filter(|t| !text.contains(*t)).collect();
    for (heard, label) in sound::board_hints(text, &labels) {
        add(&mut out, heard, &label);
    }
    out
}

/// Whether a run of Latin words is in the text as whole words.
fn word_found(text: &str, words: &str) -> bool {
    text.match_indices(words).any(|(at, _)| {
        let before = text[..at].chars().next_back().is_none_or(|c| !c.is_ascii_alphanumeric());
        let after = text[at + words.len()..].chars().next().is_none_or(|c| !c.is_ascii_alphanumeric());
        before && after
    })
}

/// Only the scene pack's term hints that match `text`, without the static guidance (for KV-cache prefix stability).
pub fn term_hints(hints: &Hints, text: &str, english: bool) -> Option<String> {
    let mut used = 0;
    let mut said = vec![];
    for (heard, term) in heard_terms(text, &hints.terms).into_iter().take(MOST_HINTS) {
        let line = if english { format!("\"{heard}\" in the line may be the term \"{term}\".") } else { format!("这句里的「{heard}」可能是术语「{term}」。") };
        if used + line.chars().count() > HINT_CHARS {
            break;
        }
        used += line.chars().count();
        said.push(line);
    }
    (!said.is_empty()).then(|| said.join("\n"))
}

/// What the board model is told of the scene with a line: the pack's guidance, then the pack's terms the line may
/// say, as many as fit [`HINT_CHARS`]. The transcript is never changed.
pub fn note(hints: &Hints, text: &str, english: bool) -> Option<String> {
    let pack = hints.scene.pack()?;
    let mut parts = vec![pack.guide.get(english).clone()];
    if let Some(terms) = term_hints(hints, text, english) {
        parts.push(terms);
    }
    Some(parts.join("\n"))
}

/// The parts a summary of a meeting in this scene is laid out in, as `graph.extra["template"]` keeps a template's.
pub fn summary_parts(scene: Scene, english: bool) -> Vec<String> {
    scene.pack().map(|p| p.summary.get(english).clone()).unwrap_or_default()
}

/// A meeting's boards as its summary reads them: a meeting in a scene, started from no template, is summed up in
/// the scene's parts, the way one started from a template is in its topics (`summary::template_topics`).
pub fn summary_boards(mut boards: Vec<Graph>, scene: Scene, english: bool) -> Vec<Graph> {
    let parts = summary_parts(scene, english);
    if parts.is_empty() || boards.iter().any(|g| g.extra.contains_key("template")) {
        return boards;
    }
    if boards.is_empty() {
        boards.push(Graph::default());
    }
    boards[0].extra.insert("template".into(), json!(parts));
    boards
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_pack_reads_with_100_to_300_terms_and_a_source_for_each_list() {
        for s in Scene::PACKS {
            let pack = s.pack().unwrap();
            assert_eq!(pack.id, s.id());
            let n = pack.shipped().len();
            assert!((100..=300).contains(&n), "{}: {n} terms", s.id());
            assert!(pack.terms.iter().all(|l| !l.source.trim().is_empty()));
            for banned in ["termonline", "IEEE", "CC-CEDICT", "CEDICT"] {
                assert!(pack.terms.iter().all(|l| !l.source.contains(banned) || l.source.contains(&format!("not {banned}"))), "{banned}");
            }
            let mut names: Vec<&str> = pack.terms.iter().flat_map(|l| &l.terms).map(|t| t.split(" = ").next().unwrap().trim_end_matches("|off")).collect();
            names.sort_unstable();
            let before = names.len();
            names.dedup();
            assert_eq!(names.len(), before, "{}: no term twice", s.id());
            assert!((1..=MOST_PEOPLE).contains(&pack.people));
            assert!(pack.guide.zh.chars().count() < 450 && pack.guide.en.chars().count() < 700, "the guide stays short");
        }
    }

    #[test]
    fn every_scene_has_its_strip_and_the_live_board_names_its_columns() {
        let roles = |s: Scene| s.strip().iter().map(|c| c.role).collect::<Vec<_>>();
        assert_eq!(roles(Scene::General), [Role::Decision, Role::Action, Role::Open, Role::Given]);
        assert_eq!(roles(Scene::Engineering), [Role::Decision, Role::Open, Role::Action]);
        assert_eq!(roles(Scene::Team), [Role::Decision, Role::Blocker, Role::Milestone]);
        assert_eq!(roles(Scene::Education), [Role::Key, Role::Question, Role::Action, Role::Followup]);
        assert_eq!(roles(Scene::Research), [Role::Key, Role::Open, Role::Action]);
        assert_eq!(roles(Scene::Product), [Role::Decision, Role::Open, Role::Action]);
        for s in Scene::ALL {
            for english in [false, true] {
                let titles: Vec<&str> = s.strip().iter().map(|c| c.title(english)).collect();
                let mut distinct = titles.clone();
                distinct.dedup();
                assert_eq!(distinct.len(), titles.len(), "{s:?}");
                assert!(s.strip().iter().all(|c| Role::from_id(c.role.id()) == Some(c.role)));
            }
            let Some(pack) = s.pack() else { continue };
            // The line-by-line board writes into topics named as the columns, so a strip column is a topic already
            // there; a key point is a mark, not a topic.
            for english in [false, true] {
                let example = pack.example(english);
                for column in pack.strip.iter().filter(|c| c.role != Role::Key) {
                    assert!(pack.guide.get(english).contains(&format!("「{}」", column.title(english))), "{}: the guide names {}", s.id(), column.title(english));
                    assert!(example.nodes.iter().any(|n| n.label == column.title(english)), "{}: the example has {}", s.id(), column.title(english));
                }
            }
        }
    }

    #[test]
    fn a_scene_meeting_is_summed_up_in_its_parts_unless_it_has_a_template() {
        let boards = summary_boards(vec![Graph::default()], Scene::Education, false);
        assert_eq!(crate::summary::template_topics(&boards), ["概念", "例题", "学生的提问", "作业", "要跟进"]);
        let mut templated = Graph::default();
        templated.extra.insert("template".into(), json!(["新课"]));
        assert_eq!(crate::summary::template_topics(&summary_boards(vec![templated], Scene::Team, true)), ["新课"]);
        assert!(crate::summary::template_topics(&summary_boards(vec![Graph::default()], Scene::General, false)).is_empty());
    }

    #[test]
    fn a_meeting_without_a_scene_is_general() {
        assert_eq!(Scene::of_meeting(None), Scene::General);
        assert_eq!(Scene::of_meeting(Some(&json!("edu"))), Scene::Education);
        assert_eq!(Scene::of_meeting(Some(&json!("cooking"))), Scene::General, "an unknown scene reads as General");
        for s in Scene::ALL {
            assert_eq!(Scene::from_id(s.id()), s);
        }
    }

    #[test]
    fn every_example_board_is_drawn_with_the_new_elements() {
        for s in Scene::PACKS {
            for english in [false, true] {
                let g = s.pack().unwrap().example(english);
                let ops = s.pack().unwrap().example.get(english).len();
                assert!(g.nodes.len() >= 12, "{} {english}: {} nodes from {ops} commands", s.id(), g.nodes.len());
                // Each command is one the parser takes.
                for line in s.pack().unwrap().example.get(english) {
                    assert_eq!(parse_ops(line).len(), 1, "{} reads: {line}", s.id());
                }
            }
        }
        let eng = Scene::Engineering.pack().unwrap().example(false);
        let node = |label: &str| eng.nodes.iter().find(|n| n.label == label).unwrap_or_else(|| panic!("{label}"));
        assert_eq!(node("Postgres").icon.as_deref(), Some("数据库"));
        assert_eq!(node("App").icon.as_deref(), Some("手机"));
        assert_eq!(node("同步服务").caption("圈出"), Some("这次只改这里"));
        assert_eq!(node("方案 A · CRDT").caption("圈出"), Some("就它"));
        assert!(node("方案 A · CRDT").group.is_some() && node("方案 B · 服务端排序").group == node("方案 A · CRDT").group);
        assert_eq!(node("小陈 · Redis 压测").icon.as_deref(), Some("待办"));
        let team = Scene::Team.pack().unwrap().example(false);
        assert!(team.nodes.iter().filter(|n| n.icon.as_deref() == Some("人")).count() == 4);
        assert!(team.edges.iter().filter(|e| e.label.as_deref() == Some("等")).count() == 2);
        let edu = Scene::Education.pack().unwrap().example(false);
        let f = edu.nodes.iter().find(|n| n.label == "Δ = b² − 4ac").unwrap();
        assert!(f.marks.contains(&"高亮".to_string()));
    }

    #[test]
    fn choices_keep_terms_switched_the_users_own_and_the_speaker_count() {
        let mut c = Choices::default();
        let s = Scene::Education;
        let (on, all) = c.counts(s);
        assert!(on < all, "some ship switched off");
        c.toggle(s, "教研");
        assert!(!c.terms(s).iter().find(|t| t.term.text == "教研").unwrap().on);
        c.toggle(s, "勾股定理");
        assert!(c.terms(s).iter().find(|t| t.term.text == "勾股定理").unwrap().on, "one shipped off is switched on");
        assert!(c.add(s, "韦达定理 = 维达定理"));
        assert!(!c.add(s, "韦达定理"), "not twice");
        let own = c.terms(s).into_iter().find(|t| t.own).unwrap();
        assert_eq!((own.term.text.as_str(), own.term.heard.as_slice()), ("韦达定理", ["维达定理".to_string()].as_slice()));
        c.set_people(s, 12);
        assert_eq!(c.people(s), Some(MOST_PEOPLE), "at most eight");
        c.set_people(s, 3);
        c.default = Scene::Team;
        let back = Choices::read(&c.to_value());
        assert_eq!(back, c, "kept as it was");
        assert_eq!(back.counts(s), (on - 1 + 1 + 1, all + 1));
        c.remove(s, "韦达定理");
        assert!(!c.terms(s).iter().any(|t| t.own));
        assert!(c.as_text(Scene::Engineering).lines().next().unwrap().contains(" = "), "heard forms first");
        assert_eq!(Choices::read(&Value::Null).default, Scene::General);
        assert!(c.hints(Scene::General).is_none());
    }

    #[test]
    fn pack_terms_are_hints_and_never_rewrite_the_transcript() {
        let mut c = Choices::default();
        c.add(Scene::Engineering, "线程");
        c.add(Scene::Education, "化学");
        for (scene, said) in [(Scene::Engineering, "这个方案是现成的，直接用"), (Scene::Education, "周末我们去滑雪了")] {
            let hints = c.hints(scene).unwrap();
            assert!(hints.terms.iter().any(|t| t.text == "线程" || t.text == "化学"));
            // The meeting's glossary as the app builds it: the user's own terms, with the pack beside them.
            let glossary = sound::Glossary { pack: Some(hints.clone()), ..sound::Glossary::parse("OpenAI") };
            assert_eq!(glossary.correct(said), said, "the transcript stays as heard");
            // The same term in the user's own glossary would rewrite it: that is why packs are kept apart.
            let own = sound::Glossary::parse(if scene == Scene::Engineering { "线程" } else { "化学" });
            assert_ne!(own.correct(said), said);
            let told = sound::note(&glossary, said, &[], false).unwrap();
            assert!(told.contains(&scene.pack().unwrap().guide.zh), "the guidance reaches the model");
            assert!(!told.contains("线程、") && !told.contains("化学、"), "pack terms are not listed as the glossary's");
            let note = note(&hints, said, false).unwrap();
            // The model may be told the word could be the term; the line itself is untouched.
            assert!(note.contains("可能是术语"), "{note}");
            assert!(!note.contains(&said.replace("现成", "线程")) && !note.contains(&said.replace("滑雪", "化学")));
        }
    }

    #[test]
    fn only_terms_the_line_seems_to_say_are_named_and_within_the_budget() {
        let c = Choices::default();
        let hints = c.hints(Scene::Engineering).unwrap();
        let quiet = note(&hints, "今天天气不错", false).unwrap();
        assert_eq!(quiet, Scene::Engineering.pack().unwrap().guide.zh, "only the guidance");
        let found = heard_terms("这个接口要做健全，还有 web socket 推送", &hints.terms);
        assert!(found.iter().any(|(h, t)| h == "健全" && t == "鉴权"), "{found:?}");
        assert!(found.iter().any(|(h, t)| h == "web socket" && t == "WebSocket"), "{found:?}");
        let busy = "健全 幂灯 熔段 线流 灰度 鉴全 回宫 压策 快找 墓牌 web socket G R P C Q P S C R D T";
        let told = note(&hints, busy, false).unwrap();
        let extra = told.chars().count() - hints.scene.pack().unwrap().guide.zh.chars().count();
        assert!(extra <= HINT_CHARS + MOST_HINTS, "{extra}");
        assert!(told.lines().filter(|l| l.contains("可能是术语")).count() <= MOST_HINTS);
    }
}
