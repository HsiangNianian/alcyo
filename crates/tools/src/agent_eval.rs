//! Runs eval cases through the board model the app uses, line by line with no window, and scores each final
//! board against its answer. It replaces eval/run.ts, which measured the earlier app's TypeScript engine.
//!
//!   agent-eval <root> <output.json> [--set dev|holdout|pointing|all] [--repeat N] [--label name] [--only id,id]
//!                [<model>] [--harness commands|tools|tools-check] [--skill | --rules-only | --hints-only] [--workers N]
//!                [--consolidate N]   rewrite the board every N lines and at the end (see alcyo_agent::consolidate)
//!                [--consolidate-prompt <file>]   consolidate with these instructions instead of skills/board-consolidate
//!                [--consolidate-effort high|medium|low|none]   reasoning effort; none skips local thinking
//!                [--turns]           draw whole turns put back together from the lines, as the app does
//!                [--context N]       how many earlier transcript lines the model reads with each turn (2, or
//!                                    6 with --turns, as the app)
//!                [--consolidate-by saved|<llama-server url>]   consolidate with another model than draws the lines:
//!                                    the remote one saved in Settings, or a local server
//!                [--scene own|edu|eng|team]   draw with a scene pack (#389), its guidance and hint-only terms:
//!                                    `own` is each case's own scene (`--set scenes`), General for a case with none
//!                [--wrong-scene]     run each case once with every pack but its own, as `<id>@<pack>`: what a pack
//!                                    costs the meetings it does not fit (#389's ship gate: at most 0.02 F1)
//!                [--cases <file>]    these cases instead of a set, such as meetings converted from a corpus by
//!                                    eval/bench/ami_cases.py; the file's name names the set
//!                [--summary]         also write the meeting's summary at the end, as the app does, into the output
//!   Use `--set consolidation --consolidate 80 --consolidate-effort none` to test the final rewrite of a
//!   recorded draft without drawing the meeting again.
//!
//! Each step of a case's log in the output says how long the model took (`ms`), where in the recording the
//! lines it drew had ended (`heard_until`, when the case's lines have times) and how many nodes the board then
//! had, so a replay can tell when each item would have appeared.
//!
//! The output file keeps each case's final board and what the layout checker found. A Markdown report goes to
//! eval/reports/ and, in GitHub Actions, the job summary. A failed request fails the run, since a case it
//! breaks scores like a bad answer. `<model>` is the same in every tool (model_flags.rs): `--llm <url>`,
//! `--deepseek`, `--remote <url> --model <name>` or `--saved`; without one, the app's llama-server port. A run is
//! named after its model unless `--label` names it; no key is ever written.

use crate::score::{f1, score, Gold};
use anyhow::{bail, Context, Result};
use alcyo_agent::consolidate::When;
use alcyo_agent::{propose, Guidance, Provider, CONTEXT_LINES};
use alcyo_board::board_layout::StableLayout;
use alcyo_board::check::check_and_repair;
use alcyo_board::glyphs::Glyphs;
use alcyo_board::graph::{board_is_english, parse_ops, shown_label, Graph, Kind, Utterance};
use serde::Deserialize;
use serde_json::{json, Map, Value};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

#[derive(Deserialize, Clone)]
struct Case {
    id: String,
    /// The scene the meeting is in, for the scene sets: "edu", "eng" or "team".
    #[serde(default)]
    scene: Option<String>,
    /// The scene pack this run draws with, chosen by `--scene` or `--wrong-scene`; General when None.
    #[serde(skip)]
    drawn_in: Option<alcyo_agent::scene::Scene>,
    /// The set the case comes from: dev, holdout or pointing.
    #[serde(skip)]
    set: String,
    #[serde(default)]
    name: String,
    /// Where the meeting starts, for cases about a board already drawn; otherwise empty.
    #[serde(default)]
    board: Option<Graph>,
    /// Lines the model has already heard.
    #[serde(default)]
    history: Vec<Turn>,
    turns: Vec<Turn>,
    #[serde(default)]
    gold: Gold,
}

#[derive(Deserialize, Clone)]
struct Turn {
    speaker: Option<String>,
    text: String,
    /// What was circled while this was said.
    #[serde(default)]
    pointing: Vec<String>,
    /// Where in the recording it was said, in seconds, for cases taken from what the app heard.
    #[serde(default)]
    start: Option<f64>,
    #[serde(default)]
    end: Option<f64>,
}

/// A case's lines as the board is asked about them: each line alone, or, with `--turns`, put back together
/// into whole turns (alcyo_agent::turns), each with the lines that went into it or were said during it.
///
/// Turns that one line makes ready together, as a turn held when a line points at the board, are one request,
/// as in the app ([`alcyo_agent::turns::together`]). The app also merges turns that queued while the model was
/// busy with the last; how many do depends on how fast the model answers, so the eval leaves that out and
/// gives the same requests on every run.
fn steps(case: &Case, turns: bool) -> Vec<(Option<Utterance>, Vec<Utterance>)> {
    if !turns {
        return case.turns.iter().map(|t| (Some(t.utterance()), vec![t.utterance()])).collect();
    }
    struct Timed(Utterance, Option<(f64, f64)>);
    impl alcyo_agent::turns::Piece for Timed {
        fn utterance(&self) -> &Utterance {
            &self.0
        }
        fn span(&self) -> Option<(f64, f64)> {
            self.1
        }
        fn urgent(&self) -> bool {
            !self.0.pointing.is_empty()
        }
    }
    let mut assembler = alcyo_agent::turns::Assembler::default();
    let mut out = vec![];
    for t in &case.turns {
        out.push(assembler.push(Timed(t.utterance(), t.start.zip(t.end))));
    }
    out.push(assembler.flush().into_iter().collect());
    out.into_iter()
        .filter(|ready| !ready.is_empty())
        .map(|ready| {
            let turns: Vec<Utterance> = ready.iter().filter_map(|r| r.turn.clone()).collect();
            (alcyo_agent::turns::together(&turns), ready.into_iter().flat_map(|r| r.pieces).map(|p| p.0).collect())
        })
        .collect()
}

/// When the board is rewritten along a case of these batches of lines, as the app does with a remote model:
/// after any batch, drawn or not, that brings the lines since the last rewrite to `every`
/// (alcyo_agent CONSOLIDATE_EVERY), and once when listening stops (`Session::wrap_up`), whatever came since.
/// The last batch starts no rewrite of its own: the app holds the last turn until its speaker is quiet, and
/// the wrap-up claims the rewrite meanwhile, so it is the final one that runs. Each is the batch it comes after.
fn rewrites(batches: &[usize], every: usize) -> Vec<(usize, When)> {
    let Some(last) = batches.len().checked_sub(1).filter(|_| every > 0) else { return vec![] };
    let (mut out, mut since) = (vec![], 0);
    for (i, lines) in batches.iter().enumerate().take(last) {
        since += lines;
        if since >= every {
            since = 0;
            out.push((i, When::Piled));
        }
    }
    out.push((last, When::Final));
    out
}

impl Turn {
    fn utterance(&self) -> Utterance {
        Utterance { speaker: self.speaker.clone(), text: self.text.clone(), pointing: self.pointing.clone() }
    }
}

struct Options {
    guidance: Guidance,
    provider: Provider,
    /// Consolidate the board every this many lines, and once at the end; 0 never.
    consolidate: usize,
    /// Instructions for consolidating in place of the built-in ones, to try other wording.
    consolidate_prompt: Option<String>,
    /// How hard a reasoning model thinks when consolidating: high, medium, low, or none.
    consolidate_effort: String,
    /// The model that consolidates, when not the one drawing line by line.
    consolidator: Option<Provider>,
    /// Draw whole turns put back together from the lines, as the app does (alcyo_agent::turns).
    turns: bool,
    /// How many earlier lines of the transcript the model reads with each turn.
    context: usize,
    /// Write the meeting's summary at the end, as the app does when asked, beside the board.
    summary: bool,
}

const SETS: [(&str, &[&str]); 7] = [
    ("dev", &["cases.json"]),
    ("holdout", &["holdout.json"]),
    ("pointing", &["pointing.json"]),
    ("pages", &["pages.json"]),
    ("consolidation", &["consolidation.json"]),
    // Meetings of each scene pack's kind (#389); not part of "all", so earlier runs stay comparable.
    ("scenes", &["scenes/edu.json", "scenes/eng.json", "scenes/team.json"]),
    ("all", &["cases.json", "holdout.json", "pointing.json", "pages.json"]),
];

const METRICS: [&str; 8] = ["node", "edge", "topic", "item", "strike", "mark", "group", "crop"];

/// One case, once: its metrics, what was off, and the model's work.
struct Run {
    metrics: [Option<f64>; 8],
    violations: usize,
    detail: String,
    latencies: Vec<u128>,
    tokens_out: Vec<u64>,
    /// Per request (a line, or a whole turn with `--turns`), as llama-server reports them: prompt tokens read after its cache, and milliseconds reading
    /// and writing.
    prompt_read: Vec<u64>,
    prompt_ms: Vec<u64>,
    predicted_ms: Vec<u64>,
    errors: usize,
    row: Value,
}

fn run_case(case: &Case, root: &Path, options: &Options) -> Result<Run> {
    let mut glyphs = Glyphs::from_checkout(root)?;
    let mut graph = case.board.clone().unwrap_or_default();
    let mut board = StableLayout::default();
    let mut history: Vec<Utterance> = case.history.iter().map(Turn::utterance).collect();
    let mut hint: Option<String> = None;
    let (mut hard_steps, mut hints_sent, mut soft_total, mut empty, mut errors) = (0, 0, 0, 0, 0);
    let (mut latencies, mut tokens_out, mut log) = (vec![], vec![], String::new());
    // Each line, what the model did with it, and what it thought: the reasons behind a board, to read.
    let mut turns_log: Vec<Value> = vec![];
    // Input tokens, and how many of them the service had cached, for what a run costs.
    let (mut tokens_in, mut tokens_cached) = (0_u64, 0_u64);
    let (mut prompt_read, mut prompt_ms, mut predicted_ms) = (vec![], vec![], vec![]);
    let steps = steps(case, options.turns);
    let plan = rewrites(&steps.iter().map(|(_, pieces)| pieces.len()).collect::<Vec<_>>(), options.consolidate);
    // Lines of the case heard so far, and where in the recording the last of them ended, when it says.
    let mut consumed = 0_usize;
    for (i, (turn, pieces)) in steps.into_iter().enumerate() {
        consumed += pieces.len();
        let heard_until = consumed.checked_sub(1).and_then(|i| case.turns.get(i)).and_then(|t| t.end);
        let Some(next) = turn else {
            // Nothing to draw: it only joins the discussion the model reads.
            let _ = writeln!(log, "> {}\n  (no turn)", pieces.iter().map(|p| p.text.as_str()).collect::<Vec<_>>().join(" / "));
            history.extend(pieces);
            for &(_, when) in plan.iter().filter(|(after, _)| *after == i) {
                rewrite_scored(case, options, &mut graph, &history, &mut turns_log, &mut log, &mut errors, when);
            }
            continue;
        };
        let recent = &history[history.len().saturating_sub(options.context)..];
        if options.guidance.hint && hint.is_some() {
            hints_sent += 1;
        }
        // A scene pack's terms are only hints: they go beside the line, never into it.
        let glossary = alcyo_agent::sound::Glossary { pack: case.drawn_in.and_then(|s| alcyo_agent::scene::Choices::default().hints(s)), ..Default::default() };
        match alcyo_agent::propose_with(&options.provider, &graph, recent, &next, options.guidance, hint.as_deref(), &glossary, &[]) {
            Ok(reply) => {
                latencies.push(reply.ms);
                tokens_out.push(reply.tokens_out);
                tokens_in += reply.tokens_in;
                tokens_cached += reply.tokens_cached;
                prompt_read.extend(reply.prompt_read);
                prompt_ms.extend(reply.prompt_ms.map(|ms| ms.round() as u64));
                predicted_ms.extend(reply.predicted_ms.map(|ms| ms.round() as u64));
                let ops = reply.ops.trim();
                empty += usize::from(ops.is_empty());
                let _ = writeln!(log, "> {}\n{}\n  ({} ms, {} tokens out)", next.text, if ops.is_empty() { "-" } else { ops }, reply.ms, reply.tokens_out);
                graph.apply(&parse_ops(&reply.ops));
                turns_log.push(json!({ "speaker": next.speaker, "line": next.text, "ops": ops, "thinking": reply.thinking, "tokens_in": reply.tokens_in, "tokens_out": reply.tokens_out, "reasoning_tokens": reply.reasoning_tokens, "ms": reply.ms, "heard_until": heard_until, "nodes": graph.nodes.len() }));
            }
            Err(e) => {
                errors += 1;
                let _ = writeln!(log, "> {}\n! {e:#}", next.text);
            }
        }
        let (found, repaired) = check_and_repair(&graph, &mut board, &mut glyphs);
        hard_steps += usize::from(!found.hard.is_empty());
        let current = repaired.unwrap_or(found);
        soft_total += current.soft.len();
        hint = current.hint();
        history.extend(pieces);
        for &(_, when) in plan.iter().filter(|(after, _)| *after == i) {
            rewrite_scored(case, options, &mut graph, &history, &mut turns_log, &mut log, &mut errors, when);
            if let Some(entry) = turns_log.last_mut().filter(|e| e["consolidate"] == true) {
                entry["heard_until"] = json!(heard_until);
                entry["nodes"] = json!(graph.nodes.len());
            }
        }
    }
    // The summary the app writes from the board and the transcript, when the meeting is over.
    let (mut summary, mut summary_ms) = (None, None);
    if options.summary {
        let lines: Vec<alcyo_agent::summary::Line> = case.history.iter().chain(&case.turns).map(|t| alcyo_agent::summary::Line { speaker: t.speaker.clone(), text: t.text.clone(), page: 0, has_page: true }).collect();
        let started = std::time::Instant::now();
        match alcyo_agent::summary::summarize(&options.provider, std::slice::from_ref(&graph), &lines, &std::sync::atomic::AtomicBool::new(false), &mut |_| {}) {
            Ok(text) => (summary, summary_ms) = (Some(text), Some(started.elapsed().as_millis())),
            Err(e) => {
                errors += 1;
                let _ = writeln!(log, "= summary failed: {e:#}");
            }
        }
    }
    // A saved draft can go straight to the final rewrite with its recorded transcript.
    if options.consolidate > 0 && case.turns.is_empty() && !history.is_empty() {
        rewrite_scored(case, options, &mut graph, &history, &mut turns_log, &mut log, &mut errors, When::Final);
    }
    let (found, repaired) = check_and_repair(&graph, &mut board, &mut glyphs);
    let last = repaired.unwrap_or(found);
    let s = score(&graph, &case.gold);
    let nonempty = |v: Option<usize>| v.is_some_and(|n| n > 0);
    let metrics = [
        nonempty(case.gold.nodes.as_ref().map(Vec::len)).then(|| f1(s.node_p, s.node_r)),
        nonempty(case.gold.edges.as_ref().map(Vec::len)).then(|| f1(s.edge_p, s.edge_r)),
        s.topic_r,
        s.item_p.zip(s.item_r).map(|(p, r)| f1(p, r)),
        s.strike_p.zip(s.strike_r).map(|(p, r)| f1(p, r)),
        s.mark_acc,
        s.group_acc,
        s.crop_p.zip(s.crop_r).map(|(p, r)| f1(p, r)),
    ];
    let mut off: Vec<String> = vec![];
    if !s.missing.is_empty() {
        off.push(format!("missing: {}", s.missing.join(", ")));
    }
    if !s.extra.is_empty() {
        off.push(format!("extra: {}", s.extra.join(", ")));
    }
    off.extend(s.violations.iter().cloned());
    let listed = if off.is_empty() { "- all right".to_string() } else { off.iter().map(|x| format!("- {x}")).collect::<Vec<_>>().join("\n") };
    let detail = format!(
        "### {} · {}\n\n{listed}\n\n<details><summary>Each line's operations and the final board</summary>\n\n```\n{log}\n{}\n```\n</details>\n",
        case.id,
        case.name,
        graph.describe(),
    );
    let row = json!({
        "id": case.id,
        "graph": graph,
        "final_soft": last.soft,
        "final_hard": last.hard,
        "fit_zoom": last.fit_zoom,
        "hard_steps": hard_steps,
        "soft_over_turns": soft_total,
        "hints_sent": hints_sent,
        "model_ms": latencies.iter().sum::<u128>(),
        "turns": case.turns.len(),
        "tokens_in": tokens_in,
        "tokens_cached": tokens_cached,
        "tokens_out": tokens_out.iter().sum::<u64>(),
        "empty_replies": empty,
        "errors": errors,
        "turns_log": turns_log,
        "summary": summary,
        "summary_ms": summary_ms,
    });
    Ok(Run { metrics, violations: s.violations.len(), detail, latencies, tokens_out, prompt_read, prompt_ms, predicted_ms, errors, row })
}

/// The cases as they are run with scene packs: each in the one `--scene` names (`own` being its own), or with
/// `--wrong-scene` once in each pack but its own, named `<id>@<pack>`.
fn with_scenes(cases: Vec<Case>, scene: Option<&str>, wrong: bool) -> Result<Vec<Case>> {
    use alcyo_agent::scene::Scene;
    let own = |c: &Case| c.scene.as_deref().map(Scene::from_id).filter(|s| *s != Scene::General);
    if wrong {
        if scene.is_some() {
            bail!("--wrong-scene runs every pack but a case's own; leave out --scene");
        }
        return Ok(cases
            .iter()
            .flat_map(|c| {
                Scene::PACKS.into_iter().filter(|s| Some(*s) != own(c)).map(|s| Case { id: format!("{}@{}", c.id, s.id()), drawn_in: Some(s), ..c.clone() }).collect::<Vec<_>>()
            })
            .collect());
    }
    let Some(scene) = scene else { return Ok(cases) };
    let chosen = match scene {
        "own" => None,
        id => match Scene::from_id(id) {
            Scene::General if id != "general" => bail!("--scene is own, general, edu, eng or team, not {id}"),
            s => Some(s),
        },
    };
    Ok(cases.into_iter().map(|c| Case { drawn_in: if scene == "own" { own(&c) } else { chosen.filter(|s| *s != Scene::General) }, ..c }).collect())
}

/// Item F1 of a board, for watching it change along a case.
fn item_f1(graph: &Graph, gold: &Gold) -> Option<f64> {
    let s = score(graph, gold);
    s.item_p.zip(s.item_r).map(|(p, r)| f1(p, r))
}

/// [`consolidate_case`], with the board scored before and after in its log entry: whether a pass that ends
/// badly went wrong line by line or in one rewrite.
#[allow(clippy::too_many_arguments)]
fn rewrite_scored(case: &Case, options: &Options, graph: &mut Graph, history: &[Utterance], turns_log: &mut Vec<Value>, log: &mut String, errors: &mut usize, when: When) {
    let before = item_f1(graph, &case.gold);
    let logged = turns_log.len();
    consolidate_case(options, graph, history, turns_log, log, errors, when);
    let after = item_f1(graph, &case.gold);
    if let Some(entry) = turns_log.get_mut(logged) {
        entry["item_before"] = json!(before);
        entry["item_after"] = json!(after);
        entry["lines_heard"] = json!(history.len());
    }
}

/// The board as an outline of its labels (`  L Decided: Rubber case [星标]`), as proxy.py reads a rewrite's: a local
/// model's own outline names notes by id only.
fn labelled(graph: &Graph) -> String {
    fn walk(graph: &Graph, id: Option<&str>, depth: usize, lines: &mut Vec<String>) {
        for node in graph.nodes.iter().filter(|n| n.parent.as_deref() == id) {
            let tag = match node.kind {
                Kind::Topic => "T",
                Kind::Note => "K",
                Kind::Question => "Q",
                _ => "L",
            };
            let marks: String = node.marks.iter().map(|m| format!(" [{m}]")).collect();
            // An action shows no status on the board; the outline names it, as a rewrite's would.
            let label = match alcyo_board::graph::status_of_node(node) {
                Some(status @ ("Action" | "待办")) if !node.label.starts_with(status) => format!("{status}{}{}", if status.is_ascii() { ": " } else { "：" }, node.label),
                _ => shown_label(node).into_owned(),
            };
            lines.push(format!("{}{tag} {}{marks}", "  ".repeat(depth), label.replace('\n', " ")));
            if depth < 16 {
                walk(graph, Some(&node.id), depth + 1, lines);
            }
        }
    }
    let mut lines = vec![];
    walk(graph, None, 0, &mut lines);
    lines.join("\n")
}

/// Rewrite the board as the app does every few lines, logging the outline and what the model thought.
fn consolidate_case(options: &Options, graph: &mut Graph, history: &[Utterance], turns_log: &mut Vec<Value>, log: &mut String, errors: &mut usize, when: When) {
    let english = history.split_last().is_some_and(|(last, before)| board_is_english(before, last));
    let provider = options.consolidator.as_ref().unwrap_or(&options.provider);
    match alcyo_agent::consolidate::consolidate(provider, graph, history, english, options.consolidate_prompt.as_deref(), &options.consolidate_effort, when) {
        Ok(Some(done)) => {
            let _ = writeln!(log, "= consolidated as {} ({} ms)\n{}", done.style.map_or("given instructions", alcyo_agent::consolidate::Style::name), done.ms, done.outline.trim());
            turns_log.push(json!({ "consolidate": true, "outline": done.outline, "arranged": labelled(&done.graph), "thinking": done.thinking, "ms": done.ms, "tokens_in": done.tokens_in, "tokens_out": done.tokens_out, "reasoning_tokens": done.reasoning_tokens, "style": done.style.map(alcyo_agent::consolidate::Style::name) }));
            *graph = done.graph;
        }
        Ok(None) => {}
        Err(e) => {
            *errors += 1;
            let _ = writeln!(log, "= consolidating failed: {e:#}");
        }
    }
}

fn mean(xs: &[f64]) -> f64 {
    xs.iter().sum::<f64>() / xs.len() as f64
}

fn sd(xs: &[f64]) -> f64 {
    if xs.len() < 2 {
        return 0.0;
    }
    let m = mean(xs);
    (xs.iter().map(|x| (x - m).powi(2)).sum::<f64>() / (xs.len() - 1) as f64).sqrt()
}

fn percentile<T: Copy + Ord>(xs: &[T], p: usize) -> Option<T> {
    let mut s = xs.to_vec();
    s.sort();
    s.get((p * s.len() / 100).min(s.len().saturating_sub(1))).copied()
}

fn cell(v: Option<f64>) -> String {
    v.map_or_else(String::new, |v| format!("{v:.2}"))
}

pub fn run(mut args: impl Iterator<Item = String>) -> Result<()> {
    let root = PathBuf::from(args.next().context("the repository root")?);
    let output = args.next().context("output file")?;
    // The model is asked as the app asks it (Provider::default_guidance) unless these say otherwise.
    let (mut rules, mut harness) = (None::<(bool, bool)>, None);
    let mut model = crate::model_flags::ModelFlags::default();
    let (mut set, mut only, mut workers, mut repeat, mut label) = ("all".to_string(), None::<String>, 1, 1, None::<String>);
    let mut consolidate = 0_usize;
    let mut consolidate_prompt: Option<String> = None;
    let mut consolidate_effort = "high".to_string();
    let mut consolidator: Option<Provider> = None;
    let (mut turns, mut context) = (false, None::<usize>);
    let (mut scene, mut wrong_scene) = (None::<String>, false);
    let (mut cases_file, mut write_summary) = (None::<PathBuf>, false);
    while let Some(flag) = args.next() {
        if model.take(&flag, &mut args)? {
            continue;
        }
        match flag.as_str() {
            "--skill" => rules = Some((true, true)),
            "--rules-only" => rules = Some((true, rules.is_some_and(|r| r.1))),
            "--hints-only" => rules = Some((rules.is_some_and(|r| r.0), true)),
            "--set" => set = args.next().context("set")?,
            "--only-dev" => set = "dev".into(),
            "--only-holdout" => set = "holdout".into(),
            "--only" => only = args.next(),
            "--workers" => workers = args.next().context("count")?.parse()?,
            "--consolidate" => consolidate = args.next().context("count")?.parse()?,
            "--consolidate-by" => {
                let by = args.next().context("saved, or a llama-server address")?;
                let mut flags = crate::model_flags::ModelFlags::default();
                let given = if by == "saved" { "--saved" } else { "--llm" };
                flags.take(given, &mut std::iter::once(by.clone()).filter(|_| given == "--llm"))?;
                consolidator = flags.chosen()?.map(|(p, _)| p);
            }
            "--turns" => turns = true,
            "--scene" => scene = Some(args.next().context("own, edu, eng or team")?),
            "--wrong-scene" => wrong_scene = true,
            "--cases" => cases_file = Some(PathBuf::from(args.next().context("a cases file")?)),
            "--summary" => write_summary = true,
            "--context" => context = Some(args.next().context("count")?.parse()?),
            "--consolidate-effort" => consolidate_effort = args.next().context("high, medium, low or none")?,
            "--consolidate-prompt" => {
                let path = args.next().context("file")?;
                consolidate_prompt = Some(std::fs::read_to_string(&path).with_context(|| path.clone())?);
            }
            "--repeat" => repeat = args.next().context("count")?.parse::<usize>()?.max(1),
            "--label" => label = Some(args.next().context("label")?),
            "--harness" => {
                let name = args.next().context("harness")?;
                harness = Some(alcyo_agent::tools::Harness::parse(&name).with_context(|| format!("--harness is commands, tools or tools-check, not {name}"))?);
            }
            other => bail!("unknown flag {other}"),
        }
    }
    // A run is named after its model unless the caller names it.
    let (provider, named) = model.or_local()?;
    let label = label.unwrap_or(named);
    // Runs with and without a pack are told apart by their name.
    let label = match (&scene, wrong_scene) {
        (_, true) => format!("{label}-wrong-scene"),
        (Some(scene), false) => format!("{label}-scene-{scene}"),
        (None, false) => label,
    };
    let mut guidance = provider.default_guidance();
    if let Some((r, h)) = rules {
        (guidance.rules, guidance.hint) = (r, h);
    }
    if let Some(h) = harness {
        guidance.harness = h;
    }
    let Some((_, files)) = SETS.iter().find(|(name, _)| *name == set) else {
        bail!("--set is one of {}", SETS.map(|(n, _)| n).join(", "));
    };
    if set == "consolidation" && consolidate == 0 {
        bail!("--set consolidation needs --consolidate to exercise the final rewrite");
    }
    let mut cases: Vec<Case> = vec![];
    // Cases from a file of their own, such as meetings converted from a corpus (eval/bench): its name is the set.
    if let Some(path) = &cases_file {
        let mut read: Vec<Case> = serde_json::from_slice(&std::fs::read(path).with_context(|| path.display().to_string())?).with_context(|| format!("reading {}", path.display()))?;
        set = path.file_stem().map_or_else(|| "cases".into(), |s| s.to_string_lossy().into_owned());
        read.iter_mut().for_each(|c| c.set.clone_from(&set));
        cases.extend(read);
    }
    for file in files.iter().filter(|_| cases_file.is_none()) {
        let text = std::fs::read(root.join("eval").join(file))?;
        let mut read: Vec<Case> = serde_json::from_slice(&text).with_context(|| format!("reading eval/{file}"))?;
        let from = match *file {
            "cases.json" => "dev",
            "holdout.json" => "holdout",
            "pointing.json" => "pointing",
            "pages.json" => "pages",
            "consolidation.json" => "consolidation",
            other => other.trim_start_matches("scenes/").trim_end_matches(".json"),
        };
        read.iter_mut().for_each(|c| c.set = from.to_string());
        cases.extend(read);
    }
    cases.retain(|c| only.as_ref().is_none_or(|ids| ids.split(',').any(|id| id == c.id)));
    if cases.is_empty() {
        bail!("no matching eval cases");
    }
    cases = with_scenes(cases, scene.as_deref(), wrong_scene)?;
    let options = Options { guidance, provider, consolidate, consolidate_prompt, consolidate_effort, consolidator, turns, context: context.unwrap_or(if turns { alcyo_agent::TURN_CONTEXT_LINES } else { CONTEXT_LINES }), summary: write_summary };

    // One line first: a model that cannot be reached would otherwise score every case 0, which reads like a
    // result. It also puts the fixed prompt into the server's cache, so the first case's latency is typical.
    let hello = Utterance { speaker: None, text: "大家好。".into(), pointing: vec![] };
    propose(&options.provider, &Graph::default(), &[], &hello, options.guidance, None).context("the board model did not answer; start llama-server, or pass --llm <url>")?;

    let mut passes: Vec<Vec<Run>> = vec![];
    for pass in 0..repeat {
        let next = AtomicUsize::new(0);
        let results: Mutex<Vec<(usize, Run)>> = Mutex::new(vec![]);
        let failures = Mutex::new(vec![]);
        std::thread::scope(|scope| {
            for _ in 0..workers {
                scope.spawn(|| loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(case) = cases.get(i) else { break };
                    match run_case(case, &root, &options) {
                        Ok(run) => {
                            let m = |k: usize| cell(run.metrics[k]);
                            let prefix = if repeat > 1 { format!("[{}/{repeat}] ", pass + 1) } else { String::new() };
                            eprintln!("{prefix}{}: node {} · edge {} · topic {} · item {} · mark {} · violations {}", case.id, m(0), m(1), m(2), m(3), m(5), run.violations);
                            results.lock().expect("results").push((i, run));
                        }
                        Err(e) => failures.lock().expect("failures").push(format!("{}: {e:#}", case.id)),
                    }
                });
            }
        });
        let failures = failures.into_inner().expect("failures");
        if !failures.is_empty() {
            bail!("{} of {} cases could not run:\n{}", failures.len(), cases.len(), failures.join("\n"));
        }
        let mut runs = results.into_inner().expect("results");
        runs.sort_by_key(|(i, _)| *i);
        passes.push(runs.into_iter().map(|(_, r)| r).collect());
    }

    std::fs::write(&output, serde_json::to_vec(&passes[0].iter().map(|r| &r.row).collect::<Vec<_>>())?)?;
    // Every pass, each case with its scores, beside the first: what to compare when passes disagree.
    if repeat > 1 {
        let all: Vec<Vec<Value>> = passes
            .iter()
            .map(|pass| {
                pass.iter()
                    .map(|r| {
                        let mut row = r.row.clone();
                        row["metrics"] = json!(METRICS.iter().zip(r.metrics).map(|(m, v)| (m.to_string(), json!(v))).collect::<Map<String, Value>>());
                        row["detail"] = json!(r.detail);
                        row
                    })
                    .collect()
            })
            .collect();
        std::fs::write(format!("{}.passes.json", output.trim_end_matches(".json")), serde_json::to_vec(&all)?)?;
    }
    // What one request to the board model is: a transcript line, or a whole turn.
    let unit = if options.turns { "turn" } else { "line" };
    let report = report(&cases, &passes, &label, &set, unit);
    let dir = root.join("eval/reports");
    std::fs::create_dir_all(&dir)?;
    // Seconds since 1970: they sort, and never collide within a run.
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    std::fs::write(dir.join(format!("{label}-{set}-{stamp}.md")), &report)?;
    // The same run for `eval-report` to read, which draws runs side by side and over time.
    std::fs::write(dir.join(format!("{label}-{set}-{stamp}.json")), serde_json::to_vec_pretty(&summary(&cases, &passes, &label, &set, stamp, unit))?)?;
    if let Ok(summary) = std::env::var("GITHUB_STEP_SUMMARY") {
        use std::io::Write;
        std::fs::OpenOptions::new().append(true).create(true).open(summary)?.write_all(format!("{report}\n").as_bytes())?;
    }
    println!("{}", report.lines().take(18 + cases.len()).collect::<Vec<_>>().join("\n"));
    let errors: usize = passes.iter().flatten().map(|r| r.errors).sum();
    if errors > 0 {
        bail!("{errors} requests failed, so these scores do not measure the model");
    }
    Ok(())
}

/// A run as data: each metric's mean in every pass, the latency and tokens, and every case's scores averaged
/// over the passes, with how far they moved. Commit and date come from CI when it runs there.
///
/// `unit` is what each latency and token sample is per: "line", or "turn" with `--turns`. Summaries from before
/// it was recorded are per line.
fn summary(cases: &[Case], passes: &[Vec<Run>], label: &str, set: &str, stamp: u64, unit: &str) -> Value {
    let pass_mean = |pass: &[Run], k: usize| {
        let xs: Vec<f64> = pass.iter().filter_map(|r| r.metrics[k]).collect();
        (!xs.is_empty()).then(|| mean(&xs))
    };
    let headline: serde_json::Map<String, Value> = METRICS
        .iter()
        .enumerate()
        .map(|(k, name)| {
            let per: Vec<f64> = passes.iter().filter_map(|p| pass_mean(p, k)).collect();
            let counted = passes[0].iter().filter(|r| r.metrics[k].is_some()).count();
            (name.to_string(), json!({ "passes": per, "cases": counted }))
        })
        .collect();
    let latencies: Vec<u128> = passes.iter().flatten().flat_map(|r| r.latencies.iter().copied()).collect();
    let total = |key: &str| passes.iter().flatten().map(|r| r.row[key].as_u64().unwrap_or(0)).sum::<u64>();
    let rows: Vec<Value> = cases
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let mut scores = serde_json::Map::new();
            let mut moved = 0.0_f64;
            for (k, name) in METRICS.iter().enumerate() {
                let xs: Vec<f64> = passes.iter().filter_map(|p| p[i].metrics[k]).collect();
                if !xs.is_empty() {
                    let (lo, hi) = xs.iter().fold((f64::MAX, f64::MIN), |(lo, hi), &x| (lo.min(x), hi.max(x)));
                    moved = moved.max(hi - lo);
                    scores.insert(name.to_string(), json!(mean(&xs)));
                }
            }
            let ms: Vec<u128> = passes.iter().flat_map(|p| p[i].latencies.iter().copied()).collect();
            json!({ "id": c.id, "set": c.set, "name": c.name, "lines": c.turns.len(), "scores": scores, "moved": moved, "p50_ms": percentile(&ms, 50) })
        })
        .collect();
    json!({
        "label": label,
        "set": set,
        "passes": passes.len(),
        "stamp": stamp,
        "commit": std::env::var("GITHUB_SHA").ok(),
        "metrics": headline,
        "unit": unit,
        "latency_ms": { "p50": percentile(&latencies, 50), "p95": percentile(&latencies, 95) },
        "failed_requests": passes.iter().flatten().map(|r| r.errors).sum::<usize>(),
        // Per pass: what one run over these cases reads and writes, for its cost.
        "tokens": { "in": total("tokens_in") / passes.len() as u64, "cached": total("tokens_cached") / passes.len() as u64, "out": total("tokens_out") / passes.len() as u64 },
        "lines": cases.iter().map(|c| c.turns.len()).sum::<usize>(),
        "cases": rows,
    })
}

fn report(cases: &[Case], passes: &[Vec<Run>], label: &str, set: &str, unit: &str) -> String {
    let repeat = passes.len();
    // Each pass's mean of a metric over the cases that have it.
    let pass_mean = |pass: &[Run], k: usize| {
        let xs: Vec<f64> = pass.iter().filter_map(|r| r.metrics[k]).collect();
        (!xs.is_empty()).then(|| mean(&xs))
    };
    let overall = |k: usize| {
        let per: Vec<f64> = passes.iter().filter_map(|p| pass_mean(p, k)).collect();
        if per.is_empty() {
            return "-".to_string();
        }
        let counted = passes[0].iter().filter(|r| r.metrics[k].is_some()).count();
        let spread = if repeat > 1 { format!(" ± {:.3}", sd(&per)) } else { String::new() };
        format!("{:.3}{spread} ({counted} cases)", mean(&per))
    };
    // A case's metric across passes: its mean and range.
    let per_case = |i: usize, k: usize| {
        let xs: Vec<f64> = passes.iter().filter_map(|p| p[i].metrics[k]).collect();
        let (lo, hi) = xs.iter().fold((f64::MAX, f64::MIN), |(lo, hi), &x| (lo.min(x), hi.max(x)));
        (!xs.is_empty()).then(|| (mean(&xs), hi - lo))
    };
    let unstable = |i: usize| (0..METRICS.len()).any(|k| per_case(i, k).is_some_and(|(_, range)| range >= 0.3));
    let latencies: Vec<u128> = passes.iter().flatten().flat_map(|r| r.latencies.iter().copied()).collect();
    let tokens_out: Vec<u64> = passes.iter().flatten().flat_map(|r| r.tokens_out.iter().copied()).collect();
    let all = |pick: fn(&Run) -> &Vec<u64>| passes.iter().flatten().flat_map(|r| pick(r).iter().copied()).collect::<Vec<u64>>();
    let p50 = |xs: Vec<u64>| percentile(&xs, 50).map_or_else(|| "-".into(), |v: u64| v.to_string());
    let errors: usize = passes.iter().flatten().map(|r| r.errors).sum();
    let violations: Vec<f64> = passes.iter().map(|p| p.iter().map(|r| r.violations).sum::<usize>() as f64).collect();
    let shaky: Vec<&str> = (0..cases.len()).filter(|&i| unstable(i)).map(|i| cases[i].id.as_str()).collect();
    let ms = |p| percentile(&latencies, p).map_or_else(|| "-".into(), |v| v.to_string());

    let mut out = String::new();
    let passes_note = if repeat > 1 { format!(" · {repeat} passes") } else { String::new() };
    let _ = writeln!(out, "## Board eval · {label} · {set}{passes_note}\n");
    let _ = writeln!(out, "| Metric | Value{} |\n|---|---|", if repeat > 1 { " (mean ± standard deviation between passes)" } else { "" });
    for (name, k) in [
        ("Node F1", 0),
        ("Edge F1", 1),
        ("Topic recall", 2),
        ("Item F1 (under the right topic)", 3),
        ("Strike F1 (per case, counting strikes by mistake)", 4),
        ("Marks found (strike, emphasis, question, formula)", 5),
    ] {
        let _ = writeln!(out, "| {name} | {} |", overall(k));
    }
    let _ = writeln!(out, "| Failed requests (the scores do not count while this is not zero) | {errors} |");
    let _ = writeln!(out, "| Groups right | {} |", overall(6));
    let _ = writeln!(out, "| Crop F1 (cutting the right part of a page, counting cuts by mistake) | {} |", overall(7));
    let _ = writeln!(out, "| Violations (left in, or a correction not made), per pass | {:.1} |", mean(&violations));
    let _ = writeln!(out, "| Latency per {unit} p50 / p95 | {} / {} ms |", ms(50), ms(95));
    let _ = writeln!(out, "| Output tokens per {unit} p50 | {} |", percentile(&tokens_out, 50).map_or_else(|| "-".into(), |v| v.to_string()));
    let _ = writeln!(out, "| Prompt tokens read per {unit} p50 (after the prefix cache) | {} |", p50(all(|r| &r.prompt_read)));
    let _ = writeln!(out, "| Reading / writing per {unit} p50 | {} / {} ms |", p50(all(|r| &r.prompt_ms)), p50(all(|r| &r.predicted_ms)));
    if repeat > 1 {
        let _ = writeln!(out, "| Unstable cases (a score varies by 0.3 or more between passes) | {} |", if shaky.is_empty() { "none".into() } else { shaky.join(", ") });
    }
    let _ = writeln!(out, "\n| Case | Node | Edge | Topic | Item | Strike F1 | Marks | Groups | Crop F1 | p50 ms per {unit} |\n|---|---|---|---|---|---|---|---|---|---|");
    for (i, c) in cases.iter().enumerate() {
        let cells: Vec<String> = (0..METRICS.len()).map(|k| cell(per_case(i, k).map(|(m, _)| m))).collect();
        let case_ms: Vec<u128> = passes.iter().flat_map(|p| p[i].latencies.iter().copied()).collect();
        let p50 = percentile(&case_ms, 50).map_or_else(String::new, |v| v.to_string());
        let _ = writeln!(out, "| {}{} | {} | {p50} |", c.id, if unstable(i) { " ⚠" } else { "" }, cells.join(" | "));
    }
    out.push('\n');
    for r in &passes[0] {
        out.push_str(&r.detail);
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn case(turns: Value) -> Case {
        serde_json::from_value(json!({ "id": "c", "turns": turns })).unwrap()
    }

    #[test]
    fn a_wrong_scene_run_tries_every_pack_but_a_cases_own() {
        use alcyo_agent::scene::Scene;
        let mut edu = case(json!([{ "text": "a" }]));
        edu.scene = Some("edu".into());
        let plain = case(json!([{ "text": "b" }]));
        let wrong = with_scenes(vec![edu.clone(), plain.clone()], None, true).unwrap();
        let ids: Vec<(String, Option<Scene>)> = wrong.iter().map(|c| (c.id.clone(), c.drawn_in)).collect();
        assert_eq!(ids, [("c@eng".into(), Some(Scene::Engineering)), ("c@team".into(), Some(Scene::Team)), ("c@edu".into(), Some(Scene::Education)), ("c@eng".into(), Some(Scene::Engineering)), ("c@team".into(), Some(Scene::Team))]);
        let own = with_scenes(vec![edu.clone(), plain.clone()], Some("own"), false).unwrap();
        assert_eq!(own.iter().map(|c| c.drawn_in).collect::<Vec<_>>(), [Some(Scene::Education), None]);
        assert!(with_scenes(vec![plain.clone()], None, false).unwrap()[0].drawn_in.is_none(), "no pack unless asked");
        assert!(with_scenes(vec![plain], Some("cooking"), false).is_err());
    }

    #[test]
    fn the_scene_sets_read_with_a_scene_on_every_case() {
        let root = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
        for pack in ["edu", "eng", "team"] {
            let cases: Vec<Case> = serde_json::from_slice(&std::fs::read(root.join(format!("eval/scenes/{pack}.json"))).unwrap()).unwrap();
            assert!((5..=10).contains(&cases.len()), "{pack}: {}", cases.len());
            assert!(cases.iter().all(|c| c.scene.as_deref() == Some(pack) && !c.turns.is_empty()));
        }
    }

    #[test]
    fn the_board_is_rewritten_as_the_app_does() {
        // Every 8 lines, counting batches with nothing to draw, and once at the end.
        assert_eq!(rewrites(&[3, 1, 4, 2, 6, 1], 8), [(2, When::Piled), (4, When::Piled), (5, When::Final)]);
        // A case that ends on the boundary is still rewritten at the end, by the final pass the wrap-up runs.
        assert_eq!(rewrites(&[4, 4], 8), [(1, When::Final)]);
        assert_eq!(rewrites(&[8], 8), [(0, When::Final)]);
        assert!(rewrites(&[8, 8], 0).is_empty(), "zero disables rewriting");
        assert!(rewrites(&[], 8).is_empty());
    }

    #[test]
    fn turns_ready_at_the_same_line_are_one_request() {
        let c = case(json!([
            { "speaker": "A", "text": "我们先把网关和鉴权拆开" },
            { "speaker": "A", "text": "然后各自部署" },
            { "speaker": "B", "text": "这个划掉", "pointing": ["n1"] },
            { "speaker": "B", "text": "嗯" },
            { "speaker": "C", "text": "下周二再发布" },
        ]));
        let asked = steps(&c, true);
        let shown: Vec<(Option<String>, usize)> = asked.iter().map(|(t, p)| (t.as_ref().map(|t| t.text.clone()), p.len())).collect();
        assert_eq!(
            shown,
            [
                // The pointing line hands on A's held turn with it, in one request.
                (Some("A：我们先把网关和鉴权拆开然后各自部署 B：这个划掉".to_string()), 3),
                (None, 1),
                (Some("下周二再发布".to_string()), 1),
            ]
        );
        assert_eq!(asked[0].0.as_ref().unwrap().pointing, ["n1"]);
        assert_eq!(steps(&c, false).len(), 5, "line by line, each is its own");
    }

    #[test]
    fn a_report_says_what_its_latency_is_per() {
        let c = case(json!([{ "speaker": "A", "text": "x" }]));
        let run = || Run { metrics: [None; 8], violations: 0, detail: String::new(), latencies: vec![400], tokens_out: vec![10], prompt_read: vec![], prompt_ms: vec![], predicted_ms: vec![], errors: 0, row: json!({}) };
        let passes = vec![vec![run()]];
        let turns = report(std::slice::from_ref(&c), &passes, "m", "dev", "turn");
        assert!(turns.contains("Latency per turn p50 / p95 | 400 / 400 ms"), "{turns}");
        assert!(!turns.contains("per line"), "{turns}");
        assert!(report(std::slice::from_ref(&c), &passes, "m", "dev", "line").contains("Latency per line"));
        assert_eq!(summary(&[c], &passes, "m", "dev", 0, "turn")["unit"], "turn");
    }
}
