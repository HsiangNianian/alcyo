#!/bin/sh
# grid.sh: plan A, one setting after another (shipped first). Thinking off: AMI test ref + SDM (12 meetings each),
# 2 AliMeeting + 2 AISHELL-4 meetings; thinking on: 2 AMI ref meetings. Each model is fetched (pinned revision,
# sha256 checked) just before its first setting. A setting already finished (run.log has "done <id> both") is skipped.
# env/<id>, if present when the setting starts, is sourced (e.g. TAGS for a model's thinking tags).
# Disk: when under 8 GB is free before a fetch, GGUFs this study downloaded that no unfinished setting needs are
# deleted (their sha256 and revision stay in PROVENANCE-2612.tsv); the shipped model, there before, is never deleted.
set -u
X="$HOME/.cache/alcyo-smallbench-tmp/scripts"; R="$HOME/.cache/alcyo-bench/runs/small-models-2612"; C="$R/cases"
M="$HOME/.cache/alcyo-bench/models"
OFF="$C/plan-a/ami-reference.json $C/plan-a/ami-heard-sdm.json $C/plan-a/alimeeting-heard.json $C/plan-a/aishell4-heard.json"
ON="$C/think/ami-reference.json"
done_id() { grep -q "done $1 both" "$R/$1/run.log" 2>/dev/null; }
free_gb() { df --output=avail -BG "$M" | tail -1 | tr -dc 0-9; }
cleanup() {
  cut -f2 "$M/PROVENANCE-2612.tsv" | while read -r f; do
    [ "$f" = Qwen3-4B-Instruct-2507-Q4_K_M.gguf ] && continue; [ -f "$M/$f" ] || continue
    need=0; while read -r i r ff v t; do [ "$ff" = "$f" ] && ! done_id "$i" && need=1; done < "$X/grid.tsv"
    [ $need = 0 ] && rm -f "$M/$f" && echo "$(date -Iseconds) deleted $f (all its settings done; free $(free_gb) GB)" >> "$R/grid.log"
  done
}
cp "$X/grid.tsv" "$R/grid.tsv"
exec 3< "$X/grid.tsv"
while read -r id repo file rev think <&3; do
  case "$id" in ''|'#'*) continue;; esac
  done_id "$id" && continue
  if [ ! -f "$M/$file" ]; then
    [ "$(free_gb)" -lt 8 ] && cleanup
    "$X/fetch-model.sh" "$repo" "$file" "$rev" >> "$R/grid.log" 2>&1 || { echo "$(date -Iseconds) fetch failed $id" >> "$R/grid.log"; continue; }
  fi
  echo "$(date -Iseconds) setting start $id" >> "$R/grid.log"
  ( [ -f "$X/env/$id" ] && . "$X/env/$id"
    if [ "$think" = on ]; then "$X/run-setting.sh" "$id" "$file" on both $ON; else "$X/run-setting.sh" "$id" "$file" off both $OFF; fi ) > "$R/grid-$id.out" 2>&1
  echo "$(date -Iseconds) setting done $id" >> "$R/grid.log"
done
echo "$(date -Iseconds) grid done" >> "$R/grid.log"
