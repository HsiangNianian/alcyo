#!/usr/bin/env bash
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

FONTS_SRC="$ROOT/../assets/fonts/hands"
FONTS_DST="$ROOT/frontend/public/fonts"
if [ -d "$FONTS_SRC" ]; then
  mkdir -p "$FONTS_DST"
  for f in "$FONTS_SRC"/*.ttf; do
    [ -e "$f" ] || continue
    base="$(basename "$f")"
    if [ ! -f "$FONTS_DST/$base" ]; then
      cp "$f" "$FONTS_DST/$base"
    fi
  done
fi

echo "Starting Alcyo Board Lab backend on :8765 ..."
(cd "$ROOT/backend" && uv run uvicorn app.main:app --host 0.0.0.0 --port 8765) &
BACK_PID=$!

echo "Starting Alcyo Board Lab frontend on :5173 ..."
(cd "$ROOT/frontend" && pnpm dev --host 0.0.0.0 --port 5173) &
FRONT_PID=$!

trap 'kill "$BACK_PID" "$FRONT_PID" 2>/dev/null || true' EXIT INT TERM
echo "Frontend: http://127.0.0.1:5173"
echo "Backend API Docs: http://127.0.0.1:8765/docs"
wait
