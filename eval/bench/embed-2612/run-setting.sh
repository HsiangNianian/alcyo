#!/bin/sh
# run-setting.sh <setting> <gguf> <phase:board|tidy|both|etidy> <cases>...
# One setting of the embedding benchmark, as smallbench-2612/run-setting.sh runs one (the app's flags, thinking off,
# relay in front, agent-eval --turns, then tidy-eval), with the embedding model beside it on the CPU (llama-server
# --device none -ngl 0; from setting C on, small buffers to keep RAM low: -c 2048 -np 1 -b 512 -ub 512 --threads 4) and env/<setting> sourced for the switches
# (alcyo_agent::semantic). Phase etidy draws nothing: it runs the embedding tidy (tidy-eval --embed-tidy $ETIDY) on
# the boards setting $BOARDS_FROM drew, into <name>.etidy.json. The embedding server's resident memory and CPU time
# are sampled every 2 s into embed-<phase>.txt (time, RSS kB, utime+stime ticks).
set -u
S="$1"; G="$2"; PH="$3"; shift 3
B="$HOME/.cache/alcyo-bench"; R="${RUNS:-$B/runs/embed-2612}"; O="$R/$S"; L="$HOME/.cache/alcyo-387-tmp/builds.log"
X="$HOME/.cache/alcyo-embedbench-tmp"; TOOLS="$B/bin/alcyo-tools-emb2612"; ROOT="$HOME/.cache/alcyo-smallbench-tmp/root"; W="$X/wt"
EMB="${EMB:-$B/models/embed/embeddinggemma-300M-Q8_0.gguf}"
PORT=8292; RP=8293; EP=8294
mkdir -p "$O"; export TMPDIR="$X/tmp"
[ -f "$W/eval/bench/embed-2612/env/$S" ] && . "$W/eval/bench/embed-2612/env/$S"
log() { echo "$(date -Iseconds) $*" | tee -a "$O/run.log"; }
# RAM: wait for 8 GB available before starting anything (owner's rule after the study once ran the machine out).
until [ "$(awk '/MemAvailable/{print int($2/1048576)}' /proc/meminfo)" -ge 8 ]; do sleep 30; done
until [ "$(nvidia-smi --query-gpu=memory.used --format=csv,noheader,nounits | head -1)" -lt 1200 ] && ! pgrep -f "llama-server .*-ngl 99" > /dev/null; do sleep 30; done
llama-server -m "$EMB" --embeddings --host 127.0.0.1 --port $EP -c 2048 -np 1 -b 512 -ub 512 --threads 4 --device none -ngl 0 > "$O/embed-server-$PH.log" 2>&1 &
EPID=$!
# Whatever happens, the servers this started are stopped by PID.
trap 'kill $RLP $LP $EPID $VP $EMP 2>/dev/null' EXIT INT TERM
RLP=""; LP=""; VP=""; EMP=""
export ALCYO_BOARD_EMBED="http://127.0.0.1:$EP"
echo "$(date -Iseconds) GPU START [embed-2612 $S $PH] llama-server :$PORT $G -c 6144 (+ CPU embed :$EP $(basename "$EMB"))" >> "$L"
log "start $S $G phase=$PH tools=$(sha256sum "$TOOLS" | cut -c1-16) env: $(env | grep ^ALCYO_BOARD_ | sort | tr '\n' ' ') ETIDY=${ETIDY:-} BOARDS_FROM=${BOARDS_FROM:-}"
t0=$(date +%s.%N)
llama-server -m "$B/models/$G" --host 127.0.0.1 --port $PORT -c 6144 -np 1 --jinja --cache-ram 1024 -ngl 99 -t 4 > "$O/llama-server-$PH.log" 2>&1 &
LP=$!
i=0; until curl -sf http://127.0.0.1:$PORT/health > /dev/null && curl -sf http://127.0.0.1:$EP/health > /dev/null; do i=$((i+1)); [ $i -gt 600 ] && break; sleep 0.2; done
t1=$(date +%s.%N); log "loaded in $(echo "$t1 - $t0" | bc) s (board pid $LP, embed pid $EPID)"
echo "{\"setting\":\"$S\",\"phase\":\"$PH\",\"load_s\":$(echo "$t1 - $t0" | bc | xargs printf "%.3f")}" >> "$O/load.jsonl"
( while kill -0 $LP 2>/dev/null; do printf "%s %s\n" "$(date +%s)" "$(nvidia-smi --query-compute-apps=pid,used_memory --format=csv,noheader,nounits | awk -F', ' -v p=$LP '$1==p{print $2}')"; sleep 2; done ) >> "$O/vram-$PH.txt" &
VP=$!
( while kill -0 $EPID 2>/dev/null; do printf "%s %s %s\n" "$(date +%s.%N)" "$(awk '/VmRSS/{print $2}' /proc/$EPID/status)" "$(awk '{print $14+$15}' /proc/$EPID/stat)"; sleep 2; done ) >> "$O/embed-$PH.txt" &
EMP=$!
nice -n 19 python3 -I "$W/eval/bench/relay.py" $RP http://127.0.0.1:$PORT "$O/requests-$PH.jsonl" &
RLP=$!
sleep 1
for C in "$@"; do
  n=$(basename "$C" .json)
  if [ "$PH" = board ] || [ "$PH" = both ]; then
    log "board $n"
    nice -n 19 "$TOOLS" agent-eval "$ROOT" "$O/$n.json" --cases "$C" --turns --llm http://127.0.0.1:$RP --label "$S" > "$O/$n.agent-eval.log" 2>&1 || log "board $n: agent-eval exit $?"
  fi
  if { [ "$PH" = tidy ] || [ "$PH" = both ]; } && [ -f "$O/$n.json" ]; then
    log "tidy $n"
    nice -n 19 "$TOOLS" tidy-eval "$O/$n.json" "$C" "$O/$n.tidy.json" --llm http://127.0.0.1:$RP > "$O/$n.tidy.log" 2>&1 || log "tidy $n: exit $?"
  fi
  if [ "$PH" = etidy ] && [ -f "$R/$BOARDS_FROM/$n.json" ]; then
    log "etidy $n (boards of $BOARDS_FROM, $ETIDY)"
    nice -n 19 "$TOOLS" tidy-eval "$R/$BOARDS_FROM/$n.json" "$C" "$O/$n.etidy.json" --llm http://127.0.0.1:$RP --embed-tidy $ETIDY > "$O/$n.etidy.log" 2>&1 || log "etidy $n: exit $?"
  fi
done
kill $RLP; kill $LP; kill $EPID; sleep 2; kill $VP $EMP 2>/dev/null
echo "$(date -Iseconds) GPU STOP  [embed-2612 $S $PH] llama-server :$PORT" >> "$L"
log "done $S $PH"
