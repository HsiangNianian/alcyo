# Board spec, December 2026: Tidy toward the agreed board

The runs behind the board-spec report (`RESULTS.md`). The target is the board agreed with
the owner on 2026-12-17 (mockup `ideal-board-1217`): a strip across the top whose columns the scene chooses (General:
Decided / To do / Open, givens apart), the topics below, about 15 to 40 points, statements rather than quotes, no small
talk, no repeats, the numbers kept, nothing made up.

- `run.sh <name> <board|tidy|all> <cases>...`: Qwen3-4B-Instruct-2507 Q4_K_M draws each case set as the app does
  (`agent-eval --turns`, thinking off, `-c 6144`), with the dedupe guard as shipped (EmbeddingGemma-300M Q8_0 on the
  CPU, cosine 0.95, at most 6 new nodes a reply). Then on every finished board, Tidy as now (`tidy-eval`: rules,
  arrangement by id, sorting into the strip) into `<set>.tidy.json`, and as before the strip (`--arrange-only`) into
  `<set>.arrange.json`. `SCENE=eng|team|edu` draws and tidies in that scene; `ONLY=<id,...>` runs only those
  meetings. Ports 8392 (board), 8393 (relay), 8394 (embedding); nothing starts under 8 GB available, every server is
  stopped by its PID.
- `analyse.py <out> --tools <alcyo-tools> --metric-url <url> --variant <label>=<rows.json>:<field>[:<scene>]...`:
  points, topics, small talk and quotes by rule (`alcyo-tools board-shape`, crates/tools/src/board_shape.rs), the
  strip's share of points, and coverage against the hand-written ideal boards (`eval/ideal-boards/`) by cosine under
  Qwen3-Embedding-0.6B Q8_0 on the CPU (a different model from the guard's).
- `ideal_from_mockup.mjs <mockup dir> <out dir>`: the ideal boards of the mockup (kept outside the repository) as
  reference files: ES2004a (General and Engineering), ES2004c (Engineering), AliMeeting R8009_M8026 (General and Team).

Cases: AMI test, reference transcripts (`ami-reference.json`, 12 meetings, ES2004c among them) and the two AliMeeting
meetings as heard (`alimeeting-heard.json`), from `~/.cache/alcyo-bench/runs/small-models-2612/cases/plan-a`. No
remote or paid model is asked anywhere. Outputs in `~/.cache/alcyo-bench/runs/board-spec-2612/`.
