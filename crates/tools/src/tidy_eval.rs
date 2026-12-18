//! The Tidy button on finished boards, as the app runs it with a local model: the rule pass
//! (`alcyo_board::tidy::clean`), then the local model's arrangement of the notes already on the board and its sorting
//! of them into the scene's strip (`alcyo_agent::strip::tidy_local`), with the whole meeting heard.
//!
//!   tidy-eval <run.json> <cases.json> <out.json> [--llm <url>] [--scene general|edu|eng|team] [--arrange-only]
//!             [--embed-tidy <pair cosine> <orphan cosine>]
//!
//! `--scene`: the meeting's scene, which the strip's columns follow (General when not given). `--arrange-only`: the
//! arrangement alone, as the Tidy button was before the strip (#387), to compare with.
//!
//! `--embed-tidy`: after the rule pass, the tidy of `alcyo_agent::embed_tidy` instead of the model's arrangement: an
//! embedding model (`ALCYO_BOARD_EMBED`, see `alcyo_agent::semantic`) proposes near duplicates and the nearest topic
//! of points under none, and the board model only answers same / different / opposite, or belongs / not.
//!
//! `<run.json>` is what `agent-eval --cases` wrote (each meeting's final board); `<cases.json>` the lines it was
//! given. Each meeting becomes a row of `<out.json>`: the board before, after the rule pass and after the model's
//! pass (the rule pass's board when the model's pass failed or did not apply), what the rule pass changed, how
//! long the model's pass took, in how many parts, and why it failed if it did. A failed arrangement leaves the
//! board as the rule pass left it, as in the app.

use alcyo_agent::scene::Scene;
use alcyo_agent::{arrange, consolidate, embed_tidy, strip, Provider, CONTEXT_LINES};
use alcyo_board::graph::{board_is_english, is_english, Graph, Utterance};
use anyhow::{Context, Result};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::time::Instant;

pub fn run(mut args: impl Iterator<Item = String>) -> Result<()> {
    const USAGE: &str = "tidy-eval <run.json> <cases.json> <out.json> [--llm <url>] [--scene general|edu|eng|team] [--arrange-only] [--embed-tidy <pair cosine> <orphan cosine>]";
    let run = PathBuf::from(args.next().context(USAGE)?);
    let cases = PathBuf::from(args.next().context(USAGE)?);
    let out = PathBuf::from(args.next().context(USAGE)?);
    let mut base = "http://127.0.0.1:18765".to_string();
    let mut embed: Option<embed_tidy::Options> = None;
    let mut scene = Scene::General;
    let mut arrange_only = false;
    while let Some(flag) = args.next() {
        match flag.as_str() {
            "--llm" => base = args.next().context("--llm <url>")?,
            "--scene" => scene = Scene::from_id(&args.next().context("--scene general|edu|eng|team")?),
            "--arrange-only" => arrange_only = true,
            "--embed-tidy" => {
                let pair_min = args.next().context("--embed-tidy <pair cosine> <orphan cosine>")?.parse()?;
                let orphan_min = args.next().context("--embed-tidy <pair cosine> <orphan cosine>")?.parse()?;
                embed = Some(embed_tidy::Options { pair_min, orphan_min, ..Default::default() });
            }
            other => anyhow::bail!("unknown flag {other}; {USAGE}"),
        }
    }
    let provider = Provider::Local { base };
    let read = |p: &PathBuf| -> Result<Vec<Value>> { serde_json::from_slice(&std::fs::read(p).with_context(|| p.display().to_string())?).with_context(|| p.display().to_string()) };
    let rows = read(&run)?;
    let cases = read(&cases)?;
    let mut done = vec![];
    for row in rows {
        let id = row["id"].as_str().context("a board without an id")?.to_string();
        let graph: Graph = serde_json::from_value(row["graph"].clone()).with_context(|| format!("{id}: graph"))?;
        let case = cases.iter().find(|c| c["id"] == id.as_str()).with_context(|| format!("{id}: not in the cases"))?;
        let heard: Vec<Utterance> = case["history"]
            .as_array()
            .into_iter()
            .flatten()
            .chain(case["turns"].as_array().into_iter().flatten())
            .map(|t| Utterance { speaker: t["speaker"].as_str().map(str::to_string), text: t["text"].as_str().unwrap_or_default().to_string(), pointing: vec![] })
            .collect();
        // As the app decides it for a tidy: from the last lines heard, or from the board when nothing was.
        let english = match heard.split_last() {
            Some((last, before)) => board_is_english(&before[before.len().saturating_sub(CONTEXT_LINES)..], last),
            None => is_english(graph.nodes.iter().map(|n| n.label.as_str())),
        };
        let (cleaned, rules) = alcyo_board::tidy::clean(&graph);
        let applies = consolidate::applies_to(&cleaned);
        let started = Instant::now();
        let mut parts_seen = 0;
        let mut asked = Value::Null;
        let mut sorted = Value::Null;
        let result = if let Some(options) = &embed {
            let sem = alcyo_agent::semantic::active().context("--embed-tidy needs ALCYO_BOARD_EMBED")?;
            embed_tidy::tidy(&provider, sem, &cleaned, english, options).map(|t| {
                asked = json!({ "asked": t.asked, "merged": t.merged, "attached": t.attached, "embed_ms": t.embed_ms });
                Some(arrange::Arranged { graph: t.graph, outline: String::new(), parts: 1 })
            })
        } else if applies && arrange_only {
            arrange::arrange_board(&provider, &cleaned, &heard, english, &|| false, &mut |_, total| parts_seen = total)
        } else if applies {
            strip::tidy_local(&provider, &cleaned, &heard, scene, english, &|| false, &mut |_, total| parts_seen = total).map(|t| {
                t.map(|t| {
                    sorted = json!({ "columns": t.built.columns, "moved": t.built.moved, "dropped": t.built.dropped, "merged": t.built.merged, "arrange_error": t.arrange_error });
                    arrange::Arranged { graph: t.graph, outline: String::new(), parts: t.parts }
                })
            })
        } else {
            Ok(None)
        };
        let ms = started.elapsed().as_millis() as u64;
        let (after, outline, parts, error) = match result {
            Ok(Some(a)) => (a.graph, a.outline, a.parts, None),
            Ok(None) => (cleaned.clone(), String::new(), 0, None),
            Err(e) => (cleaned.clone(), String::new(), parts_seen, Some(format!("{e:#}"))),
        };
        eprintln!(
            "{id}: {} nodes -> rules {} (empty topics {}, merged {}) -> model {} in {:.1} s{}",
            graph.nodes.len(),
            cleaned.nodes.len(),
            rules.empty_topics.len(),
            rules.merged.len(),
            after.nodes.len(),
            ms as f64 / 1000.0,
            error.as_ref().map_or_else(String::new, |e| format!(" FAILED: {}", e.chars().take(200).collect::<String>()))
        );
        done.push(json!({
            "id": id,
            "english": english,
            "before": graph,
            "rules": cleaned,
            "graph": after,
            "empty_topics": rules.empty_topics,
            "merged": rules.merged,
            "model_applies": applies,
            "model_ms": ms,
            "parts": parts,
            "outline": outline,
            "error": error,
            "embed_tidy": asked,
            "scene": scene.id(),
            "strip": sorted,
            "shape_before": crate::board_shape::shape(&graph),
            "shape": crate::board_shape::shape(&after),
        }));
    }
    std::fs::write(&out, serde_json::to_vec(&done)?)?;
    Ok(())
}
