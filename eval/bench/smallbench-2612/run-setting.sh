#!/bin/sh
# run-setting.sh <setting> <gguf> <off|on> <phase:board|tidy|both> <cases>...
# One model setting: llama-server (+ relay) up, each case set drawn by agent-eval with the app's flags (--turns,
# no summary), then Tidy (tidy-eval) on each finished board, then everything stopped by PID. Outputs and logs go to
# runs/small-models-2612/<setting>/. Thinking on: -c 8192, --reasoning-budget $BUDGET, relay --think.
set -u
S="$1"; G="$2"; T="$3"; PH="$4"; shift 4
B="$HOME/.cache/alcyo-bench"; R="$B/runs/small-models-2612"; O="$R/$S"; L="$HOME/.cache/alcyo-387-tmp/builds.log"
X="$HOME/.cache/alcyo-smallbench-tmp"; TOOLS="$B/bin/alcyo-tools-sm2612"; ROOT="$X/root"; W="$X/wt"
BUDGET="${BUDGET:-1024}"; TAGS="${TAGS:-<think>,</think>}"; PORT=8092; RP=8093
mkdir -p "$O"; export TMPDIR="$X/tmp"
log() { echo "$(date -Iseconds) $*" | tee -a "$O/run.log"; }
until [ "$(nvidia-smi --query-gpu=memory.used --format=csv,noheader,nounits | head -1)" -lt 1200 ] && ! pgrep -x llama-server > /dev/null; do sleep 30; done
if [ "$T" = on ]; then CTX=8192; EXTRA="--reasoning-budget $BUDGET"; RFLAG="--think --tags $TAGS"; else CTX=6144; EXTRA=""; RFLAG=""; fi
echo "$(date -Iseconds) GPU START [smallbench-2612 $S $PH] llama-server :$PORT $G -c $CTX $EXTRA" >> "$L"
log "start $S $G think=$T ctx=$CTX $EXTRA tools=$(sha256sum "$TOOLS" | cut -c1-16)"
t0=$(date +%s.%N)
llama-server -m "$B/models/$G" --host 127.0.0.1 --port $PORT -c $CTX -np 1 --jinja --cache-ram 1024 -ngl 99 -t 4 $EXTRA > "$O/llama-server-$PH.log" 2>&1 &
LP=$!
i=0; until curl -sf http://127.0.0.1:$PORT/health > /dev/null; do i=$((i+1)); [ $i -gt 600 ] && break; sleep 0.2; done
t1=$(date +%s.%N); log "loaded in $(echo "$t1 - $t0" | bc) s (pid $LP)"
echo "{\"setting\":\"$S\",\"phase\":\"$PH\",\"load_s\":$(echo "$t1 - $t0" | bc | xargs printf "%.3f")}" >> "$O/load.jsonl"
( while kill -0 $LP 2>/dev/null; do printf "%s %s\n" "$(date +%s)" "$(nvidia-smi --query-compute-apps=pid,used_memory --format=csv,noheader,nounits | awk -F', ' -v p=$LP '$1==p{print $2}')"; sleep 2; done ) >> "$O/vram-$PH.txt" &
VP=$!
EXPORT_BUDGET=0; [ "$T" = on ] && EXPORT_BUDGET=$BUDGET
LLAMA_ARG_THINK_BUDGET=$EXPORT_BUDGET nice -n 19 python3 -I "$W/eval/bench/relay.py" $RP http://127.0.0.1:$PORT "$O/requests-$PH.jsonl" $RFLAG &
RLP=$!
sleep 1
for C in "$@"; do
  n=$(basename "$C" .json)
  if [ "$PH" != tidy ]; then
    log "board $n"
    nice -n 19 "$TOOLS" agent-eval "$ROOT" "$O/$n.json" --cases "$C" --turns --llm http://127.0.0.1:$RP --label "$S" > "$O/$n.agent-eval.log" 2>&1 || log "board $n: agent-eval exit $?"
  fi
  if [ "$PH" != board ] && [ -f "$O/$n.json" ]; then
    log "tidy $n"
    nice -n 19 "$TOOLS" tidy-eval "$O/$n.json" "$C" "$O/$n.tidy.json" --llm http://127.0.0.1:$RP > "$O/$n.tidy.log" 2>&1 || log "tidy $n: exit $?"
  fi
done
kill $RLP; kill $LP; sleep 2; kill $VP 2>/dev/null
echo "$(date -Iseconds) GPU STOP  [smallbench-2612 $S $PH] llama-server :$PORT" >> "$L"
log "done $S $PH"
