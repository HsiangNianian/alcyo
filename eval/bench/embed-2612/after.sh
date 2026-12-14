#!/bin/sh
# after.sh <setting> <phase>: run by grid.sh after each setting: the numbers (analyse.py, with the metric's
# Qwen3-Embedding server on the CPU at :8295) and the papers, rebuilt and, when their checks pass, published.
set -u
X="$HOME/.cache/alcyo-embedbench-tmp"; W="$X/wt"; R="$HOME/.cache/alcyo-bench/runs/embed-2612"
export TMPDIR="$X/tmp"
echo "$(date -Iseconds) after $1 $2: analyse"
nice -n 19 python3 -I "$W/eval/bench/embed-2612/analyse.py" "$W/eval/reports/small-models-2612/generated" --metric-url http://127.0.0.1:8295 || exit 1
[ -x "$W/eval/bench/embed-2612/paper.sh" ] && sh "$W/eval/bench/embed-2612/paper.sh"
echo "$(date -Iseconds) after $1 $2: done"
