#!/bin/sh
# fetch-model.sh <unsloth repo name> <file> <revision>: download one GGUF at a pinned revision, check its sha256
# against the Hub's LFS record, and add a line to models/PROVENANCE-2612.tsv.
set -eu
R="$1"; F="$2"; REV="$3"; M="$HOME/.cache/alcyo-bench/models"
cd "$M"
[ -f "$F" ] || curl -sfL --retry 3 -o "$F.part" "https://huggingface.co/unsloth/$R/resolve/$REV/$F" && [ -f "$F.part" ] && mv "$F.part" "$F"
want=$(curl -sf "https://huggingface.co/api/models/unsloth/$R/revision/$REV?blobs=true" | python3 -I -c "import json,sys;d=json.load(sys.stdin);print([s['lfs']['sha256'] for s in d['siblings'] if s['rfilename']=='$F'][0])")
got=$(sha256sum "$F" | cut -d' ' -f1)
[ "$want" = "$got" ] || { echo "sha256 mismatch for $F: $got != $want"; exit 1; }
grep -q "	$F	" PROVENANCE-2612.tsv 2>/dev/null || printf "unsloth/%s\t%s\t%s\t%s\t%s\n" "$R" "$F" "$REV" "$got" "$(stat -c %s "$F")" >> PROVENANCE-2612.tsv
echo "ok $F $got"
