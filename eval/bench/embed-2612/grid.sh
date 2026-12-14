#!/bin/sh
# grid.sh <plan.tsv>: settings one after another, each line "<setting> <gguf> <phase> <cases...>" (cases relative to
# the runs directory). A setting whose run.log has "done <setting> <phase>" is skipped.
set -u
# Start it by its full path (watchdog.sh finds it by "embed-2612/grid.sh").
R="${RUNS:-$HOME/.cache/alcyo-bench/runs/embed-2612}"; X="$(dirname "$0")"
mkdir -p "$R"
while read -r s g ph cases; do
  case "$s" in ''|'#'*) continue;; esac
  grep -q "done $s $ph" "$R/$s/run.log" 2>/dev/null && continue
  echo "$(date -Iseconds) setting start $s $ph" >> "$R/grid.log"
  args=""; for c in $cases; do args="$args $R/$c"; done
  "$X/run-setting.sh" "$s" "$g" "$ph" $args > "$R/grid-$s-$ph.out" 2>&1
  echo "$(date -Iseconds) setting done $s $ph" >> "$R/grid.log"
  [ -n "${AFTER:-}" ] && sh -c "$AFTER $s $ph" >> "$R/grid.log" 2>&1
done < "$1"
echo "$(date -Iseconds) grid done $1" >> "$R/grid.log"
