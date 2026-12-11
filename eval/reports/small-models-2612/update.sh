#!/bin/sh
# update.sh: after a setting finishes, regenerate everything the papers read from the runs and build them with the
# checks (build.sh). Publishing is a separate step, after the rendered pages have been looked at: sh build.sh publish.
set -eu
cd "$(dirname "$0")"
RUNS="${RUNS:-$HOME/.cache/alcyo-bench/runs/small-models-2612}"
TOOLS="${TOOLS:-$HOME/.cache/alcyo-bench/bin/alcyo-tools-sm2612}"
ROOT="${ROOT:-$HOME/.cache/alcyo-smallbench-tmp/root}"
export TMPDIR="${TMPDIR:-$HOME/.cache/alcyo-smallbench-tmp/tmp}"
nice -n 19 python3 -I make_data.py "$RUNS"
# The boards appendix: one English meeting (AMI ref, also in the thinking runs) and one Chinese meeting.
nice -n 19 python3 -I render_boards.py "$TOOLS" "$ROOT" "$RUNS" generated IS1009a R8006_M8012 2> generated/boards.log
nice -n 19 sh build.sh
