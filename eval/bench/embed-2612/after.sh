#!/bin/sh
# after.sh <setting> <phase>: run by grid.sh after each setting, when the setting's servers are stopped: the measuring
# model (Qwen3-Embedding-0.6B, CPU, small buffers, port 8295) is started, the numbers computed (analyse.py), the model
# stopped by its PID, then the papers rebuilt and, when their checks pass, published. Only one embedding server is ever
# alive, and nothing starts with under 8 GB of RAM available.
set -u
X="$HOME/.cache/alcyo-embedbench-tmp"; W="$X/wt"; B="$HOME/.cache/alcyo-bench"
export TMPDIR="$X/tmp"
until [ "$(awk '/MemAvailable/{print int($2/1048576)}' /proc/meminfo)" -ge 8 ] && ! pgrep -f "llama-server .*--embeddings" > /dev/null; do sleep 30; done
echo "$(date -Iseconds) after $1 $2: analyse"
llama-server -m "$B/models/embed/Qwen3-Embedding-0.6B-Q8_0.gguf" --embeddings --host 127.0.0.1 --port 8295 -c 2048 -np 1 -b 512 -ub 512 --threads 4 --device none -ngl 0 > "$B/runs/embed-2612/metric-server.log" 2>&1 &
MP=$!
trap 'kill $MP 2>/dev/null' EXIT INT TERM
i=0; until curl -sf http://127.0.0.1:8295/health > /dev/null; do i=$((i+1)); [ $i -gt 300 ] && break; sleep 0.2; done
nice -n 19 python3 -I "$W/eval/bench/embed-2612/analyse.py" "$W/eval/reports/small-models-2612/generated" --metric-url http://127.0.0.1:8295
rc=$?
kill $MP; wait $MP 2>/dev/null
[ $rc -eq 0 ] || exit 1
sh "$W/eval/bench/embed-2612/paper.sh"
echo "$(date -Iseconds) after $1 $2: done"
