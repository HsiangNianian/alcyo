#!/bin/sh
# serve.sh <gguf> <port> <ctx> [extra llama-server flags...]: the board model as the app runs it (-np 1 --jinja
# --cache-ram 1024, all layers on the GPU), niced, in the background; prints its PID.
M="$HOME/.cache/alcyo-bench/models/$1"; P="$2"; C="$3"; shift 3
nice -n 19 llama-server -m "$M" --host 127.0.0.1 --port "$P" -c "$C" -np 1 --jinja --cache-ram 1024 -ngl 99 -t 4 "$@" &
echo $!
