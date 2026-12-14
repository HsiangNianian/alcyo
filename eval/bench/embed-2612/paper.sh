#!/bin/sh
# paper.sh: the embedding study's tables (make_embed.py, from generated/embed-all.json), its appendix boards once D and
# E are done (render_embed_boards.py), then both papers built and checked (build.sh) and, if the checks pass, published
# atomically to runs/small-models-2612/paper/, where the owner's viewer reloads them.
set -u
X="$HOME/.cache/alcyo-embedbench-tmp"; P="$X/wt/eval/reports/small-models-2612"; R="$HOME/.cache/alcyo-bench/runs/embed-2612"
export TMPDIR="$X/tmp"
cd "$P" || exit 1
nice -n 19 python3 -I make_embed.py generated || exit 1
if grep -q "done D both" "$R/D/run.log" 2>/dev/null && grep -q "done E etidy" "$R/E/run.log" 2>/dev/null; then
  nice -n 19 python3 -I render_embed_boards.py "$HOME/.cache/alcyo-bench/bin/alcyo-tools-emb2612" "$HOME/.cache/alcyo-smallbench-tmp/root" "$R" generated IS1009a R8006_M8012 2> generated/embed-boards.log
fi
nice -n 19 sh build.sh > "$X/paper-build.log" 2>&1 && sh build.sh publish >> "$X/paper-build.log" 2>&1
tail -8 "$X/paper-build.log"
