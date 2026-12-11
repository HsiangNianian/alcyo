#!/bin/sh
# Build both papers (and the supplement when its source exists) with latexmk/xelatex, then put each PDF in place
# atomically: <out>/main-en.pdf, main-zh.pdf (main.pdf = a copy of main-zh.pdf), supplement.pdf.
#   sh build.sh [<out dir>]
set -eu
cd "$(dirname "$0")"
OUT="${1:-$HOME/.cache/alcyo-bench/runs/small-models-2612/paper}"
mkdir -p "$OUT" build
export TMPDIR="${TMPDIR:-$HOME/.cache/alcyo-smallbench-tmp/tmp}"
for doc in main-en main-zh supplement; do
  [ -f "$doc.tex" ] || continue
  latexmk -xelatex -interaction=nonstopmode -halt-on-error -outdir=build "$doc.tex" > "build/$doc.latexmk.log" 2>&1 || { echo "$doc failed; see build/$doc.log"; tail -30 "build/$doc.log"; exit 1; }
  cp "build/$doc.pdf" "$OUT/.$doc.pdf.tmp" && mv -f "$OUT/.$doc.pdf.tmp" "$OUT/$doc.pdf"
  echo "$OUT/$doc.pdf $(pdfinfo "$OUT/$doc.pdf" | awk '/^Pages/{print $2}') pages"
done
[ -f "$OUT/main-zh.pdf" ] && cp "$OUT/main-zh.pdf" "$OUT/.main.pdf.tmp" && mv -f "$OUT/.main.pdf.tmp" "$OUT/main.pdf"
