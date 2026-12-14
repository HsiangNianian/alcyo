#!/bin/sh
# update.sh: after a setting finishes, regenerate everything the papers read from the runs and build them with the
# checks (build.sh). Publishing is a separate step, after the rendered pages have been looked at: sh build.sh publish.
set -eu
cd "$(dirname "$0")"
RUNS="${RUNS:-$HOME/.cache/alcyo-bench/runs/small-models-2612}"
TOOLS="${TOOLS:-$HOME/.cache/alcyo-bench/bin/alcyo-tools-sm2612}"
ROOT="${ROOT:-$HOME/.cache/alcyo-smallbench-tmp/root}"
export TMPDIR="${TMPDIR:-$HOME/.cache/alcyo-smallbench-tmp/tmp}"
# Each model's chat template, kept from its GGUF while the file is on disk (models may be deleted to free space).
mkdir -p "$RUNS/templates"
for g in "$HOME"/.cache/alcyo-bench/models/*.gguf; do
  t="$RUNS/templates/$(basename "$g" .gguf).json"
  [ -f "$t" ] || python3 -I ../../bench/gguf_meta.py "$g" tokenizer.chat_template general.name general.architecture > "$t"
done
# Finished settings' request bodies are compressed (about 150 MB each as text); make_supplement.py reads them either way.
for d in "$RUNS"/*/; do
  id=$(basename "$d")
  grep -q "done $id both" "$d/run.log" 2>/dev/null || continue
  for f in "$d"requests-*.bodies.jsonl; do [ -f "$f" ] && nice -n 19 gzip -9 "$f"; done
done
nice -n 19 python3 -I make_data.py "$RUNS"
# The supplement: every meeting's new lines as the shipped model was sent them, prompts, grammars, templates.
nice -n 19 python3 -I make_supplement.py "$RUNS" qwen3-4b-2507 > generated/supplement.log
# The boards appendix: one English meeting (AMI ref, also in the thinking runs) and one Chinese meeting.
nice -n 19 python3 -I render_boards.py "$TOOLS" "$ROOT" "$RUNS" generated IS1009a R8006_M8012 2> generated/boards.log
nice -n 19 sh build.sh
