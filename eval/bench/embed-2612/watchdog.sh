#!/bin/sh
# watchdog.sh <hours>: while grid.sh runs, stop a setting whose run-setting.sh has run longer than <hours>, record it
# as stopped early in its run.log, and kill its processes by PID (as smallbench-2612/watchdog.sh).
set -u
H="$1"; R="${RUNS:-$HOME/.cache/alcyo-bench/runs/embed-2612}"; L="$HOME/.cache/alcyo-387-tmp/builds.log"
while pgrep -f embed-2612/grid.sh > /dev/null; do
  for p in $(pgrep -f "embed-2612/run-setting.sh"); do
    e=$(ps -o etimes= -p "$p" | tr -d ' '); [ -n "$e" ] || continue
    if [ "$e" -gt $((H * 3600)) ]; then
      s=$(ps -o args= -p "$p" | awk '{print $3}'); ph=$(ps -o args= -p "$p" | awk '{print $5}')
      echo "$(date -Iseconds) capped $s $ph: stopped by watchdog after $H h" >> "$R/$s/run.log"
      kids=$(pgrep -P "$p")
      ae=$(pgrep -f "agent-eval .*/embed-2612/$s/"); te=$(pgrep -f "tidy-eval .*/embed-2612/$s/"); rl=$(pgrep -f "relay.py .*/embed-2612/$s/")
      ls=$(pgrep -f "llama-server .*--port 829[24]")
      kill "$p" $ae $te $rl $ls $kids 2>/dev/null
      echo "$(date -Iseconds) GPU STOP  [embed-2612 $s $ph] llama-server :8292 (capped by watchdog, $H h)" >> "$L"
      echo "$(date -Iseconds) watchdog capped $s after $H h" >> "$R/grid.log"
    fi
  done
  sleep 60
done
