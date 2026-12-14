# Embedding model beside the board model, December 2026: run scripts

The runs behind the "Embedding Assistance" section of `eval/reports/small-models-2612/`. The switches they turn on
are in `crates/agent/src/semantic.rs` (context by meaning, the guard before writing, the cap on new nodes) and
`crates/agent/src/embed_tidy.rs` (the embedding tidy); all are off unless their environment variables are set, so the
app is unchanged. Same harness, meetings, flags and measures as `../smallbench-2612/`; baselines A (Qwen3.5-4B) and
A' (Qwen3-4B-Instruct-2507) are that study's runs, not rerun.

- `run-setting.sh <setting> <gguf> <board|tidy|both|etidy> <cases>...`: as smallbench's, plus EmbeddingGemma-300M
  Q8_0 on the CPU (llama-server `--embeddings --device none -ngl 0`; setting B ran with the app's meeting-search
  buffers `-c 8192 -np 4 -b 2048 -ub 2048`, from C on `-c 2048 -np 1 -b 512 -ub 512 --threads 4` to keep RAM low) and
  `env/<setting>` sourced. Ports 8292 (board), 8293 (relay), 8294 (embedding). Samples the embedding server's
  resident memory and CPU ticks every 2 s (`embed-<phase>.txt`).
- `grid.sh <plan.tsv>`: settings in order (`plan-test.tsv`: B, C, D, E, D'); start it by its full path so that
  `watchdog.sh 4` finds it. `AFTER=after.sh` runs the numbers and the papers after each setting.
- `analyse.py`: every measure (smallbench.py's, reused) plus near-duplicate pairs under Qwen3-Embedding-0.6B Q8_0
  (a different model from the one the switches use; its llama-server on the CPU at :8295), empty topics, orphans,
  embedding time and the guard's decisions.
- `tune.py`: what the thresholds were read from, on the AMI dev split only (runs `dev-log`: B with the guard
  logging, and `E-dev`: the embedding tidy with loose thresholds on those boards).
- RAM: nothing starts with under 8 GB available, only one embedding server is alive at a time (the measuring model
  only between settings, in `after.sh`), and every server is stopped by its PID (traps on exit).
- `paper.sh`: tables, appendix boards, build, checks, atomic publish.

Thresholds (AMI dev: ES2011b/c, IS1008b/c, TS3004a/b, manual transcripts):

| Switch | Value | Read from |
|---|---|---|
| `ALCYO_BOARD_CONTEXT_WORDS` | 0.1 | meeting search's word weight; not tuned |
| `ALCYO_BOARD_DEDUPE` | 0.95 | below it the guard's pairs held different points ("Location sender"/"receiver" at 0.93) |
| `ALCYO_BOARD_MAX_NEW` | 6 | 4 of 1,266 dev requests added more |
| `--embed-tidy` pair, orphan | 0.88, 0.6 | below 0.88 the board model answered "same" for about half the pairs, many not the same |
| near-duplicate measure | 0.90 (Qwen3-Embedding) | above it dev pairs were mostly the same point reworded |

Models: `embeddinggemma-300M-Q8_0.gguf` sha256 b5ce9d77…0d63 (the app's catalogue file);
`Qwen3-Embedding-0.6B-Q8_0.gguf` sha256 06507c7b…c439 (from `eval/search`). Outputs in
`~/.cache/alcyo-bench/runs/embed-2612/`.
