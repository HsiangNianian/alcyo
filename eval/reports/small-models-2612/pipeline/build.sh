#!/bin/sh
# Icons from SVG to PDF, then the standalone check of figure.tex and its PNG preview.
set -e
cd "$(dirname "$0")"
export TMPDIR="${TMPDIR:-$HOME/.cache/alcyo-smallbench-tmp/tmp}"
for f in icons/*.svg; do rsvg-convert -f pdf -o "${f%.svg}.pdf" "$f"; done
latexmk -xelatex -interaction=nonstopmode -halt-on-error -outdir="$TMPDIR/pipeline-figure" pipeline-standalone.tex >/dev/null
pdftoppm -r 220 -png -singlefile "$TMPDIR/pipeline-figure/pipeline-standalone.pdf" "$TMPDIR/pipeline-figure/pipeline-standalone"
echo "$TMPDIR/pipeline-figure/pipeline-standalone.pdf, .png"
