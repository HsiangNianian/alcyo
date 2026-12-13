#!/bin/sh
# Build both papers (and the supplement) into build/, check them, render every page for a look, and only then
# put them in place: build.sh checks; build.sh publish [<out dir>] moves the checked PDFs atomically to
# <out>/main-en.pdf, main-zh.pdf (main.pdf = main-zh.pdf) and supplement.pdf.
# Checks: overfull boxes over 2pt, "Float too large", missing characters, undefined references or citations,
# "??" in the text; pages are rendered to build/qa/<doc>-<n>.png (pdftoppm -r 80) to be looked at.
set -eu
cd "$(dirname "$0")"
OUT="${2:-$HOME/.cache/alcyo-bench/runs/small-models-2612/paper}"
export TMPDIR="${TMPDIR:-$HOME/.cache/alcyo-smallbench-tmp/tmp}"
if [ "${1:-}" = publish ]; then
  [ -f build/QA-PASSED ] || { echo "no passed QA for this build"; exit 1; }
  mkdir -p "$OUT"
  for doc in main-en main-zh supplement; do
    [ -f "build/$doc.pdf" ] || continue
    cp "build/$doc.pdf" "$OUT/.$doc.pdf.tmp" && mv -f "$OUT/.$doc.pdf.tmp" "$OUT/$doc.pdf"
  done
  cp "$OUT/main-zh.pdf" "$OUT/.main.pdf.tmp" && mv -f "$OUT/.main.pdf.tmp" "$OUT/main.pdf"
  rm -f build/QA-PASSED
  echo "published to $OUT"; exit 0
fi
mkdir -p build; rm -f build/QA-PASSED build/zhpad.tex; rm -rf build/qa; mkdir -p build/qa; echo "\\def\\zhspread{1.1}" > build/zhspread.tex
bad=0
for doc in main-en main-zh supplement; do
  [ -f "$doc.tex" ] || continue
  latexmk -xelatex -interaction=nonstopmode -halt-on-error -outdir=build "$doc.tex" > "build/$doc.latexmk.log" 2>&1 || { echo "$doc failed to build; see build/$doc.log"; grep -A5 "^!" "build/$doc.log" | head -20; exit 1; }
  L="build/$doc.log"
  over=$(grep -E "^Overfull \\\\[hv]box \(([0-9.]+)pt" "$L" | sed -E 's/.*\(([0-9.]+)pt.*/\1/' | awk '$1>2' | wc -l)
  flt=$(grep -c "Float too large" "$L" || true)
  miss=$(grep -c "Missing character" "$L" || true)
  undef=$(grep -cE "undefined on input|There were undefined" "$L" || true)
  # the supplement quotes transcripts, which may contain "??"; its references are checked through the log
  if [ "$doc" = supplement ]; then qq=0; else qq=$(pdftotext "build/$doc.pdf" - | grep -c "??" || true); fi
  pages=$(pdfinfo "build/$doc.pdf" | awk '/^Pages/{print $2}')
  echo "$doc: $pages pages; overfull>2pt $over; float too large $flt; missing chars $miss; undefined refs $undef; ?? $qq"
  [ "$over" -eq 0 ] && [ "$flt" -eq 0 ] && [ "$miss" -eq 0 ] && [ "$undef" -eq 0 ] && [ "$qq" -eq 0 ] || bad=1
  [ "$doc" = supplement ] && [ "$pages" -gt 40 ] && continue
  pdftoppm -r 80 -png "build/$doc.pdf" "build/qa/$doc"
done
# Keep EN and ZH on the same pages: if the appendix starts on a different page or the page counts differ, try other
# Chinese leading values and keep the first that aligns.
apx() { sed -n 's/.*newlabel{app:provenance}{{[^}]*}{\([0-9]*\)}.*/\1/p' "build/$1.aux" | head -1; }
pg() { pdfinfo "build/$1.pdf" | awk '/^Pages/{print $2}'; }
if [ "$(apx main-en)" != "$(apx main-zh)" ] || [ "$(pg main-en)" != "$(pg main-zh)" ]; then
  rm -f build/zhpad.tex
  zhb() { latexmk -g -xelatex -interaction=nonstopmode -halt-on-error -outdir=build main-zh.tex > build/main-zh.latexmk.log 2>&1; }
  for ls in 1.1 1.15 1.05 1.2 1.0; do
    printf '\\def\\zhspread{%s}\n' "$ls" > build/zhspread.tex
    zhb || continue
    echo "zh leading $ls: appendix p.$(apx main-zh) (en $(apx main-en)), pages $(pg main-zh) (en $(pg main-en))"
    [ "$(apx main-en)" = "$(apx main-zh)" ] && [ "$(pg main-en)" = "$(pg main-zh)" ] && break
  done
  if [ "$(apx main-en)" != "$(apx main-zh)" ]; then
    # Chinese is shorter even at the widest leading: leading 1.1 and empty pages before the appendix.
    printf '\\def\\zhspread{1.1}\n' > build/zhspread.tex; rm -f build/zhpad.tex; zhb
    n=$(( $(apx main-en) - $(apx main-zh) ))
    if [ "$n" -gt 0 ]; then
      : > build/zhpad.tex; i=0; while [ $i -lt $n ]; do printf '%s\n' '\null\thispagestyle{empty}\clearpage' >> build/zhpad.tex; i=$((i+1)); done
      zhb; echo "zh: $n empty page(s) before the appendix; appendix p.$(apx main-zh) (en $(apx main-en)), pages $(pg main-zh) (en $(pg main-en))"
    fi
  fi
  L=build/main-zh.log
  [ "$(grep -E "^Overfull \\\\[hv]box" "$L" | sed -E 's/.*\(([0-9.]+)pt.*/\1/' | awk '$1>2' | wc -l)" -eq 0 ] || bad=1
  rm -f build/qa/main-zh-*.png; pdftoppm -r 80 -png build/main-zh.pdf build/qa/main-zh
fi
en=$(pdfinfo build/main-en.pdf | awk '/^Pages/{print $2}'); zh=$(pdfinfo build/main-zh.pdf | awk '/^Pages/{print $2}')
echo "page drift EN-ZH: $((en - zh)); appendix EN p.$(apx main-en), ZH p.$(apx main-zh)"
[ "$en" = "$zh" ] && [ "$(apx main-en)" = "$(apx main-zh)" ] || bad=1
[ $bad -eq 0 ] && touch build/QA-PASSED && echo "automatic checks passed; look at build/qa/*.png, then: sh build.sh publish" || { echo "automatic checks FAILED"; exit 1; }
