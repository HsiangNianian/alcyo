#!/bin/sh
# run.sh <name> <phase: board|tidy|all> <cases>...
# The board-spec benchmark (README.md): Qwen3-4B-Instruct-2507 draws each case set as the app does (agent-eval --turns,
# thinking off, the dedupe guard on as shipped: EmbeddingGemma-300M on the CPU beside it, cosine 0.95, at most 6 new
# nodes a reply), then Tidy runs on every finished board twice: as now (tidy-eval: rules, arrangement, strip) into
# <set>.tidy.json, and as before the strip (--arrange-only) into <set>.arrange.json. SCENE=<id> draws and tidies in
# that scene, ONLY=<id,id> only those meetings. Outputs under $RUNS/<name>/ (~/.cache/alcyo-bench/runs/board-spec-2612).
set -u
S="$1"; PH="$2"; shift 2
B="$HOME/.cache/alcyo-bench"; R="${RUNS:-$B/runs/board-spec-2612}"; O="$R/$S"; L="$HOME/.cache/alcyo-387-tmp/builds.log"
X="$HOME/.cache/alcyo-board-spec-tmp"; TOOLS="${TOOLS:-$B/bin/alcyo-tools-spec2612}"; ROOT="$HOME/.cache/alcyo-smallbench-tmp/root"
W="$(cd "$(dirname "$0")/../../.." && pwd)"
G="Qwen3-4B-Instruct-2507-Q4_K_M.gguf"; EMB="$B/models/embed/embeddinggemma-300M-Q8_0.gguf"
PORT=8392; RP=8393; EP=8394
mkdir -p "$O" "$X/tmp"; export TMPDIR="$X/tmp"
log() { echo "$(date -Iseconds) $*" | tee -a "$O/run.log"; }
# RAM: nothing starts with under 8 GB available; the GPU must be free of other board models.
until [ "$(awk '/MemAvailable/{print int($2/1048576)}' /proc/meminfo)" -ge 8 ]; do sleep 30; done
until [ "$(nvidia-smi --query-gpu=memory.used --format=csv,noheader,nounits | head -1)" -lt 1200 ] && ! pgrep -f "llama-server .*-ngl 99" > /dev/null; do sleep 30; done
RLP=""; LP=""; EPID=""
# Whatever happens, the servers this started are stopped by PID.
trap 'kill $RLP $LP $EPID 2>/dev/null' EXIT INT TERM
llama-server -m "$EMB" --embeddings --host 127.0.0.1 --port $EP -c 2048 -np 1 -b 512 -ub 512 --threads 4 --device none -ngl 0 > "$O/embed-server.log" 2>&1 &
EPID=$!
export ALCYO_BOARD_EMBED="http://127.0.0.1:$EP" ALCYO_BOARD_DEDUPE=0.95 ALCYO_BOARD_MAX_NEW=6
echo "$(date -Iseconds) GPU START [board-spec-2612 $S $PH] llama-server :$PORT $G -c 6144 (+ CPU embed :$EP)" >> "$L"
log "start $S phase=$PH scene=${SCENE:-general} only=${ONLY:-all} tools=$(sha256sum "$TOOLS" | cut -c1-16)"
llama-server -m "$B/models/$G" --host 127.0.0.1 --port $PORT -c 6144 -np 1 --jinja --cache-ram 1024 -ngl 99 -t 4 > "$O/llama-server.log" 2>&1 &
LP=$!
i=0; until curl -sf http://127.0.0.1:$PORT/health > /dev/null && curl -sf http://127.0.0.1:$EP/health > /dev/null; do i=$((i+1)); [ $i -gt 600 ] && break; sleep 0.2; done
nice -n 19 python3 -I "$W/eval/bench/relay.py" $RP http://127.0.0.1:$PORT "$O/requests.jsonl" &
RLP=$!
sleep 1
SC=""; [ -n "${SCENE:-}" ] && SC="--scene $SCENE"
OL=""; [ -n "${ONLY:-}" ] && OL="--only $ONLY"
for C in "$@"; do
  n=$(basename "$C" .json)
  if [ "$PH" = board ] || [ "$PH" = all ]; then
    log "board $n"
    nice -n 19 "$TOOLS" agent-eval "$ROOT" "$O/$n.json" --cases "$C" --turns --llm http://127.0.0.1:$RP --label "$S" $SC $OL > "$O/$n.agent-eval.log" 2>&1 || log "board $n: agent-eval exit $?"
  fi
  if { [ "$PH" = tidy ] || [ "$PH" = all ]; } && [ -f "$O/$n.json" ]; then
    log "tidy $n"
    nice -n 19 "$TOOLS" tidy-eval "$O/$n.json" "$C" "$O/$n.tidy.json" --llm http://127.0.0.1:$RP --scene "${SCENE:-general}" > "$O/$n.tidy.log" 2>&1 || log "tidy $n: exit $?"
    log "arrange-only $n"
    nice -n 19 "$TOOLS" tidy-eval "$O/$n.json" "$C" "$O/$n.arrange.json" --llm http://127.0.0.1:$RP --arrange-only > "$O/$n.arrange.log" 2>&1 || log "arrange $n: exit $?"
  fi
done
kill $RLP; kill $LP; kill $EPID; sleep 2
echo "$(date -Iseconds) GPU STOP  [board-spec-2612 $S $PH] llama-server :$PORT" >> "$L"
log "done $S $PH"
