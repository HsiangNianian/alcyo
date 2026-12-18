//! A small text-embedding model beside the local board model: a guard before writing, on by default, and context by
//! meaning, behind a switch for the embedding benchmark (eval/bench/embed-2612).
//!
//! - A guard before writing: a point the model adds that says what a point already in its topic says, above a strict
//!   cosine, is taken as already there and not added; later lines of the same reply naming it go to the one there.
//!   One saying the opposite ("use A" against "don't use A") or another number embeds close too, so a difference in
//!   negation or in numbers keeps it: a duplicate missed costs less than a distinct point lost. And a reply adds at
//!   most so many points, so a model that floods the board cannot. On by default for a local board model (cosine
//!   0.95, at most 6 new nodes a reply), as the embedding study chose on AMI dev and its blind review preferred for
//!   Qwen3-4B-Instruct-2507; the cap needs no embedding model, the guard does and is off without one.
//! - Context by meaning: a board too large for a local prompt shows in full the topics nearest the line in meaning,
//!   plus the share of its letter pairs they have, instead of by letter pairs alone (`Graph::describe_within_ranked`).
//!   A paraphrase, or a line in the other language, then still finds its topic. Off unless switched on.
//!
//! The embedding model is the meeting search model, on the CPU: the app installs it ([`install`]) while meeting search
//! runs, asked through the search worker, so it is never loaded twice. Not downloaded, or search turned off, the guard
//! stays off and nothing else changes; a request it does not answer in time leaves the reply as it was.
//!
//! Vectors are kept by the text they are of, so a node is embedded once, and again only when it is renamed.
//!
//! The switches, read once from the environment:
//!
//! - `ALCYO_BOARD_EMBED=<url>`: an embedding model's llama-server (on the CPU: `--device none -ngl 0`), in place of
//!   the one the app installs, as the benchmark runs it.
//! - `ALCYO_BOARD_EMBED_FAMILY=gemma|qwen3` (gemma), `ALCYO_BOARD_EMBED_DIMS=<n>` (512).
//! - `ALCYO_BOARD_CONTEXT=semantic`, `ALCYO_BOARD_CONTEXT_WORDS=<w>` (0.1): context by meaning.
//! - `ALCYO_BOARD_DEDUPE=<cosine>` (0.95; 0 turns the guard off); `ALCYO_BOARD_DEDUPE_LOG=1` only logs what it would do.
//! - `ALCYO_BOARD_MAX_NEW=<n>` (6; 0 lifts the cap): the most nodes one reply adds.

use alcyo_board::graph::{parse_ops, Graph, Kind, Node, Relevance};
use alcyo_search::{Embedder, Family};
use anyhow::Result;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;

/// Turns texts into unit vectors, one for each, in order.
pub type EmbedFn = Box<dyn Fn(&[String]) -> Result<Vec<Vec<f32>>> + Send + Sync>;

/// The guard's cosine and the cap on new nodes when the environment sets neither.
pub const DEDUPE: f32 = 0.95;
pub const MAX_NEW: usize = 6;
/// Vectors kept at most; past it the cache starts again, so an app open for weeks does not keep every label.
const CACHE_MAX: usize = 20_000;

pub struct Semantic {
    /// The embedding model: the environment's, fixed, or else the one the app installs ([`install`]), by its token.
    embed: Mutex<Option<(u64, Arc<EmbedFn>)>>,
    fixed: bool,
    family: Family,
    /// Context by meaning, and what a topic's share of the line's letter pairs adds to its cosine.
    pub context: bool,
    pub word_weight: f32,
    /// The guard's cosine; with `dedupe_log` it only logs.
    pub dedupe: Option<f32>,
    pub dedupe_log: bool,
    pub max_new: Option<usize>,
    cache: Mutex<HashMap<String, Vec<f32>>>,
    /// Milliseconds spent embedding since this started.
    total_ms: Mutex<f64>,
    /// What was done for the request under way, taken by whoever logs it ([`take_stats`]).
    stats: Mutex<Stats>,
}

#[derive(Default)]
struct Stats {
    embed_ms: f64,
    embedded: usize,
    cached: usize,
    events: Vec<Value>,
}

static FROM_ENV: OnceLock<Option<Semantic>> = OnceLock::new();

/// The switches, with the defaults where the environment sets none.
pub fn active() -> Option<&'static Semantic> {
    FROM_ENV.get_or_init(Semantic::from_env).as_ref()
}

/// Give the guard an embedding model, as the app does once meeting search runs; a token to take it back by
/// ([`uninstall`]). Where the environment names a model (`ALCYO_BOARD_EMBED`), that one stays.
pub fn install(embed: EmbedFn) -> Option<u64> {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let s = active()?;
    if s.fixed {
        return None;
    }
    let token = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    *s.embed.lock().expect("embed") = Some((token, Arc::new(embed)));
    Some(token)
}

/// Take back the model [`install`] gave under `token`, as when meeting search stops; one installed since stays.
pub fn uninstall(token: u64) {
    if let Some(s) = active() {
        let mut embed = s.embed.lock().expect("embed");
        if embed.as_ref().is_some_and(|(t, _)| *t == token) {
            *embed = None;
        }
    }
}

/// What the switches did since this was last asked: embedding time and counts, and each guard decision.
pub fn take_stats() -> Option<Value> {
    let s = active()?;
    let mut st = s.stats.lock().expect("stats");
    let out = json!({ "embed_ms": st.embed_ms, "embedded": st.embedded, "cached": st.cached, "events": st.events });
    *st = Stats::default();
    Some(out)
}

impl Semantic {
    fn from_env() -> Option<Self> {
        let var = |k: &str| std::env::var(k).ok().filter(|v| !v.trim().is_empty());
        let url = var("ALCYO_BOARD_EMBED");
        let family = var("ALCYO_BOARD_EMBED_FAMILY").and_then(|f| Family::parse(&f)).unwrap_or(Family::Gemma);
        let dims = var("ALCYO_BOARD_EMBED_DIMS").and_then(|d| d.parse().ok()).unwrap_or(alcyo_search::DIMS);
        let context = url.is_some() && var("ALCYO_BOARD_CONTEXT").as_deref() == Some("semantic");
        let (dedupe, max_new) = defaults(var("ALCYO_BOARD_DEDUPE").as_deref(), var("ALCYO_BOARD_MAX_NEW").as_deref());
        let fixed = url.is_some();
        let embed: Option<EmbedFn> = url.map(|u| {
            let e = Embedder::new(&u, family, dims);
            Box::new(move |texts: &[String]| e.embed(texts)) as EmbedFn
        });
        let mut s = Self::new(embed, family, context, var("ALCYO_BOARD_CONTEXT_WORDS").and_then(|w| w.parse().ok()).unwrap_or(0.1), dedupe, var("ALCYO_BOARD_DEDUPE_LOG").is_some(), max_new);
        s.fixed = fixed;
        Some(s)
    }

    pub fn new(embed: Option<EmbedFn>, family: Family, context: bool, word_weight: f32, dedupe: Option<f32>, dedupe_log: bool, max_new: Option<usize>) -> Self {
        let fixed = embed.is_some();
        let embed = Mutex::new(embed.map(|e| (0, Arc::new(e))));
        Self { embed, fixed, family, context, word_weight, dedupe, dedupe_log, max_new, cache: Mutex::new(HashMap::new()), total_ms: Mutex::new(0.0), stats: Mutex::new(Stats::default()) }
    }

    /// Whether there is an embedding model to ask now.
    pub fn has_model(&self) -> bool {
        self.embed.lock().expect("embed").is_some()
    }

    /// Vectors for `texts`, from the cache where it has them; the rest asked in one go.
    pub fn vectors(&self, texts: &[String]) -> Result<Vec<Vec<f32>>> {
        let Some(embed) = self.embed.lock().expect("embed").as_ref().map(|(_, e)| e.clone()) else { anyhow::bail!("no embedding model is set (ALCYO_BOARD_EMBED)") };
        let missing: Vec<String> = {
            let cache = self.cache.lock().expect("cache");
            let mut m: Vec<String> = texts.iter().filter(|t| !cache.contains_key(*t)).cloned().collect();
            m.sort();
            m.dedup();
            m
        };
        let mut st = self.stats.lock().expect("stats");
        st.cached += texts.len() - missing.len();
        if !missing.is_empty() {
            let started = Instant::now();
            let got = embed(&missing)?;
            let ms = started.elapsed().as_secs_f64() * 1000.0;
            st.embed_ms += ms;
            *self.total_ms.lock().expect("total") += ms;
            st.embedded += missing.len();
            anyhow::ensure!(got.len() == missing.len(), "asked for {} vectors, got {}", missing.len(), got.len());
            let mut cache = self.cache.lock().expect("cache");
            if cache.len() + missing.len() > CACHE_MAX {
                cache.retain(|t, _| texts.contains(t));
            }
            for (t, v) in missing.into_iter().zip(got) {
                cache.insert(t, v);
            }
        }
        drop(st);
        let cache = self.cache.lock().expect("cache");
        Ok(texts.iter().map(|t| cache[t].clone()).collect())
    }

    /// Milliseconds spent embedding since this started.
    pub fn embed_ms(&self) -> f64 {
        *self.total_ms.lock().expect("total")
    }

    fn log(&self, event: Value) {
        self.stats.lock().expect("stats").events.push(event);
    }

    /// A text as compared with another for saying the same: both sides alike.
    pub fn similar(&self, text: &str) -> String {
        match self.family {
            Family::Gemma => format!("task: sentence similarity | query: {text}"),
            Family::Qwen3 => format!("Instruct: Retrieve text that says the same as the given note from a meeting board\nQuery:{text}"),
        }
    }

    /// How close each node of `graph` is to `said` in meaning, for [`Graph::describe_within_ranked`]: `None` when
    /// context by meaning is off, the board would be shown whole anyway, or the embedding model failed (then the
    /// board is described as without it).
    pub fn relevance(&self, graph: &Graph, said: &str, english: bool, board_room: usize) -> Option<Relevance> {
        if !self.context || graph.describe_in(english).chars().count() <= board_room {
            return None;
        }
        let nodes: Vec<&Node> = graph.nodes.iter().filter(|n| !n.label.trim().is_empty()).collect();
        let root = |n: &Node| -> String {
            let mut at = n;
            for _ in 0..32 {
                match at.parent.as_deref().and_then(|p| graph.nodes.iter().find(|x| x.id == p)) {
                    Some(p) => at = p,
                    None => break,
                }
            }
            if at.id == n.id { String::new() } else { at.label.clone() }
        };
        let mut texts: Vec<String> = nodes.iter().map(|n| self.family.passage(&root(n), &n.label)).collect();
        texts.push(self.family.query(said));
        match self.vectors(&texts) {
            Ok(v) => {
                let q = &v[v.len() - 1];
                let cosine = nodes.iter().zip(&v).map(|(n, x)| (n.id.clone(), dot(x, q))).collect();
                Some(Relevance { cosine, word_weight: self.word_weight })
            }
            Err(e) => {
                self.log(json!({ "context_error": format!("{e:#}") }));
                None
            }
        }
    }

    /// The guard on a local reply's command lines for `graph`: lines adding a point already there are left out (and
    /// later lines' mentions of it, by name, go to the one there), and lines past [`Self::max_new`] new nodes too.
    pub fn guard(&self, graph: &Graph, ops: &str) -> String {
        // Without an embedding model only the cap applies.
        let dedupe = self.dedupe.filter(|_| self.has_model());
        if dedupe.is_none() && self.max_new.is_none() {
            return ops.to_string();
        }
        let mut board = graph.clone();
        let mut kept: Vec<String> = vec![];
        let mut renamed: Vec<(String, String)> = vec![];
        let mut added_total = 0;
        for raw in ops.lines() {
            let mut line = raw.to_string();
            for (label, id) in &renamed {
                line = line.replace(&format!("「{label}」"), id);
            }
            let (mut trial, mut added) = try_line(&board, &line);
            if dedupe.is_some() && self.dedupe_log {
                for n in &added {
                    self.duplicate(&board, n);
                }
            } else if dedupe.is_some() && !added.is_empty() {
                // A topic this line makes, under which it puts something, that is a topic already there: the line
                // goes under the one there.
                for _ in 0..2 {
                    let parents: Vec<&Node> = added.iter().filter(|n| added.iter().any(|c| c.parent.as_deref() == Some(n.id.as_str()))).collect();
                    let Some((p, there)) = parents.iter().find_map(|p| self.duplicate(&board, p).map(|t| (p.label.clone(), t))) else { break };
                    line = line.replace(&format!("「{p}」"), &there);
                    renamed.push((p, there));
                    (trial, added) = try_line(&board, &line);
                }
                if let [only] = added.as_slice() {
                    if let Some(there) = self.duplicate(&board, only) {
                        renamed.push((only.label.clone(), there));
                        continue;
                    }
                }
            }
            if let Some(max) = self.max_new.filter(|m| added_total + added.len() > *m && !added.is_empty()) {
                self.log(json!({ "capped": line, "max_new": max }));
                continue;
            }
            added_total += added.len();
            board = trial;
            kept.push(line);
        }
        kept.join("\n")
    }

    /// The node already on `board` that `new` says the same as, by id: word for word, or above the guard's cosine
    /// with no difference in negation or numbers. Compared with the points of its own topic, or a topic with the
    /// other topics. Logged either way, with the nearest and its cosine.
    fn duplicate(&self, board: &Graph, new: &Node) -> Option<String> {
        let threshold = self.dedupe?;
        if matches!(new.kind, Kind::Region | Kind::Clip | Kind::Formula) || new.label.trim().is_empty() {
            return None;
        }
        let candidates: Vec<&Node> = match new.parent.as_deref() {
            Some(p) => {
                let top = root_of(board, p);
                board.nodes.iter().filter(|n| n.kind != Kind::Topic && root_of(board, &n.id) == top && n.id != new.id).collect()
            }
            None => board.nodes.iter().filter(|n| n.parent.is_none() && n.kind == new.kind).collect(),
        };
        let candidates: Vec<&Node> = candidates.into_iter().filter(|n| !matches!(n.kind, Kind::Region | Kind::Clip) && !n.label.trim().is_empty()).collect();
        if candidates.is_empty() {
            return None;
        }
        let norm = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect::<String>();
        if let Some(same) = candidates.iter().find(|c| norm(&c.label) == norm(&new.label)) {
            self.log(json!({ "new": new.label, "near": same.label, "cos": 1.0, "action": if self.dedupe_log { "would-drop" } else { "dropped" } }));
            return Some(same.id.clone());
        }
        let mut texts: Vec<String> = candidates.iter().map(|c| self.similar(&c.label)).collect();
        texts.push(self.similar(&new.label));
        let v = match self.vectors(&texts) {
            Ok(v) => v,
            Err(e) => {
                self.log(json!({ "dedupe_error": format!("{e:#}") }));
                return None;
            }
        };
        let q = &v[v.len() - 1];
        let (best, cos) = candidates.iter().zip(&v).map(|(c, x)| (*c, dot(x, q))).max_by(|a, b| a.1.total_cmp(&b.1))?;
        let differ = differs(&new.label, &best.label);
        let action = match (cos >= threshold, differ) {
            (false, _) => "kept-below",
            (true, Some(why)) => why,
            (true, None) if self.dedupe_log => "would-drop",
            (true, None) => "dropped",
        };
        self.log(json!({ "new": new.label, "near": best.label, "cos": cos, "action": action, "topic": new.parent.is_some() }));
        (cos >= threshold && differ.is_none()).then(|| best.id.clone())
    }
}

/// The guard's cosine and the cap from the environment's values: the defaults where unset, off where 0 (or not a
/// number).
fn defaults(dedupe: Option<&str>, max_new: Option<&str>) -> (Option<f32>, Option<usize>) {
    let dedupe = match dedupe {
        None => Some(DEDUPE),
        Some(v) => v.trim().parse::<f32>().ok().filter(|c| *c > 0.0),
    };
    let max_new = match max_new {
        None => Some(MAX_NEW),
        Some(v) => v.trim().parse::<usize>().ok().filter(|n| *n > 0),
    };
    (dedupe, max_new)
}

/// The board after one command line, and the nodes it added.
fn try_line(board: &Graph, line: &str) -> (Graph, Vec<Node>) {
    let mut trial = board.clone();
    trial.apply(&parse_ops(line));
    let added = trial.nodes.iter().filter(|n| !board.nodes.iter().any(|b| b.id == n.id)).cloned().collect();
    (trial, added)
}

/// The topmost node above `id`, by id.
pub fn root_of(g: &Graph, id: &str) -> String {
    let mut at = id.to_string();
    for _ in 0..32 {
        match g.nodes.iter().find(|n| n.id == at).and_then(|n| n.parent.clone()) {
            Some(p) if g.nodes.iter().any(|n| n.id == p) => at = p,
            _ => break,
        }
    }
    at
}

pub fn dot(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

/// Why two points close in meaning may still say different things: one is negated and the other not, or they hold
/// different numbers. Cheap and crude, so only ever used to keep a point, never to drop one.
pub fn differs(a: &str, b: &str) -> Option<&'static str> {
    if negated(a) != negated(b) {
        return Some("kept-negation");
    }
    if numbers(a) != numbers(b) {
        return Some("kept-number");
    }
    None
}

fn negated(text: &str) -> bool {
    const WORDS: [&str; 11] = ["not", "no", "never", "without", "none", "nor", "cannot", "neither", "against", "reject", "rejected"];
    const HAN: [char; 7] = ['不', '没', '别', '无', '非', '未', '否'];
    let lower = text.to_lowercase();
    let negs = lower.split(|c: char| !c.is_alphanumeric() && c != '\'').filter(|w| WORDS.contains(w) || w.ends_with("n't")).count() + lower.chars().filter(|c| HAN.contains(c)).count();
    negs % 2 == 1
}

fn numbers(text: &str) -> Vec<String> {
    const HAN: &str = "零一二两三四五六七八九十百千万亿半";
    let mut out: Vec<String> = vec![];
    let mut cur = String::new();
    for c in text.chars().chain([' ']) {
        if c.is_ascii_digit() || HAN.contains(c) || (c == '.' && !cur.is_empty()) {
            cur.push(c);
        } else if !cur.is_empty() {
            out.push(cur.trim_end_matches('.').to_string());
            cur.clear();
        }
    }
    let lower = text.to_lowercase();
    const WORDS: [&str; 13] = ["one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "twelve", "twenty", "hundred"];
    out.extend(lower.split(|c: char| !c.is_alphanumeric()).filter(|w| WORDS.contains(w)).map(str::to_string));
    out.sort();
    out.dedup();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A toy embedding: a unit vector per word set, so texts sharing words are close.
    fn toy() -> EmbedFn {
        Box::new(|texts: &[String]| {
            Ok(texts
                .iter()
                .map(|t| {
                    let t = t.rsplit("query: ").next().unwrap_or(t).to_lowercase();
                    let mut v = vec![0f32; 64];
                    for w in t.split_whitespace() {
                        let h = w.bytes().fold(7u32, |h, b| h.wrapping_mul(31).wrapping_add(b as u32));
                        v[(h % 64) as usize] += 1.0;
                    }
                    alcyo_search::embed::cut(&v, 64)
                })
                .collect())
        })
    }

    fn board() -> Graph {
        let mut g = Graph::default();
        g.apply(&parse_ops("T 「Remote design」\nL 「Remote design」 「use a rubber case」\nL 「Remote design」 「battery lasts 12 months」\nT 「Budget」"));
        g
    }

    #[test]
    fn negation_and_numbers_keep_a_point() {
        assert_eq!(differs("use a rubber case", "don't use a rubber case"), Some("kept-negation"));
        assert_eq!(differs("用橡胶外壳", "不用橡胶外壳"), Some("kept-negation"));
        assert_eq!(differs("price 12.50 euro", "price 25 euro"), Some("kept-number"));
        assert_eq!(differs("一个按钮", "两个按钮"), Some("kept-number"));
        assert_eq!(differs("use a rubber case", "rubber case for the remote"), None);
    }

    #[test]
    fn the_guard_drops_a_repeat_and_keeps_an_opposite() {
        let s = Semantic::new(Some(toy()), Family::Gemma, false, 0.1, Some(0.7), false, None);
        let g = board();
        let out = s.guard(&g, "L 「Remote design」 「use the rubber case」\nL 「Remote design」 「do not use a rubber case」");
        assert_eq!(out, "L 「Remote design」 「do not use a rubber case」");
        let out = s.guard(&g, "L 「Remote design」 「battery lasts 6 months」");
        assert_eq!(out.lines().count(), 1, "another number is another point");
    }

    #[test]
    fn a_repeated_topic_takes_the_new_points() {
        let s = Semantic::new(Some(toy()), Family::Gemma, false, 0.1, Some(0.8), false, None);
        let g = board();
        let out = s.guard(&g, "L 「remote design」 「scroll wheel」\nL 「remote design」 「LCD screen」");
        let mut after = g.clone();
        after.apply(&parse_ops(&out));
        assert_eq!(after.nodes.iter().filter(|n| n.kind == Kind::Topic).count(), 2, "{out}");
        assert_eq!(after.nodes.len(), g.nodes.len() + 2, "{out}");
    }

    #[test]
    fn a_reply_adds_at_most_so_many_nodes() {
        let s = Semantic::new(None, Family::Gemma, false, 0.1, None, false, Some(2));
        let out = s.guard(&board(), "L 「Budget」 「a」\nL 「Budget」 「b」\nL 「Budget」 「c」\nM 「Budget」 星标");
        assert_eq!(out, "L 「Budget」 「a」\nL 「Budget」 「b」\nM 「Budget」 星标");
    }

    #[test]
    fn on_by_default_and_off_by_zero() {
        assert_eq!(defaults(None, None), (Some(DEDUPE), Some(MAX_NEW)));
        assert_eq!(defaults(Some("0"), Some("0")), (None, None));
        assert_eq!(defaults(Some("0.9"), Some("3")), (Some(0.9), Some(3)));
        assert_eq!(defaults(Some("off"), None), (None, Some(MAX_NEW)));
    }

    #[test]
    fn without_a_model_only_the_cap_applies() {
        let s = Semantic::new(None, Family::Gemma, false, 0.1, Some(0.5), false, Some(6));
        let ops = "L 「Remote design」 「use a rubber case」";
        assert_eq!(s.guard(&board(), ops), ops, "an exact repeat is kept without a model");
    }

    #[test]
    fn logging_only_changes_nothing() {
        let s = Semantic::new(Some(toy()), Family::Gemma, false, 0.1, Some(0.8), true, None);
        let ops = "L 「Remote design」 「Use a rubber case.」";
        assert_eq!(s.guard(&board(), ops), ops);
    }

    #[test]
    fn context_ranks_by_meaning_only_when_the_board_is_too_big() {
        let s = Semantic::new(Some(toy()), Family::Gemma, true, 0.1, None, false, None);
        let g = board();
        assert!(s.relevance(&g, "rubber case", true, 10_000).is_none());
        let r = s.relevance(&g, "rubber case", true, 10).expect("ranked");
        let best = r.cosine.iter().max_by(|a, b| a.1.total_cmp(b.1)).map(|(id, _)| id.clone()).expect("some");
        assert_eq!(g.nodes.iter().find(|n| n.id == best).map(|n| n.label.as_str()), Some("use a rubber case"));
    }
}
