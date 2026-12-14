#!/bin/sh
# watchdog.sh <hours>: stop any plan-A setting whose run-setting.sh has run longer than <hours> (thinking settings
# take under 1 h; LFM2.5 ran 30.8 h). Writes a "capped" line to the setting's run.log, then kills by PID.
set -u
H="$1"; R="$HOME/.cache/alcyo-bench/runs/small-models-2612"; L="$HOME/.cache/alcyo-387-tmp/builds.log"
while pgrep -f scripts/grid.sh > /dev/null; do
  for p in $(pgrep -f "scripts/run-setting.sh" -o); do
    e=$(ps -o etimes= -p "$p" | tr -d ' '); [ -n "$e" ] || continue
    if [ "$e" -gt $((H * 3600)) ]; then
      s=$(ps -o args= -p "$p" | awk '{print $3}')
      echo "$(date -Iseconds) capped $s both: stopped by watchdog after $H h" >> "$R/$s/run.log"
      kids=$(pgrep -P "$p"); sub=$(for k in $kids; do pgrep -P "$k"; done)
      ae=$(pgrep -f "agent-eval .*/$s/"); te=$(pgrep -f "tidy-eval .*/$s/"); rl=$(pgrep -f "relay.py .*/$s/"); ls=$(pgrep -f "llama-server .*-m .*$(ps -o args= -p "$p" | awk '{print $4}')")
      kill "$p" $ae $te $rl $ls $kids 2>/dev/null
      echo "$(date -Iseconds) GPU STOP  [smallbench-2612 $s both] llama-server :8092 (capped by watchdog, $H h)" >> "$L"
      echo "$(date -Iseconds) watchdog capped $s after $H h" >> "$R/grid.log"
    fi
  done
  sleep 60
done
