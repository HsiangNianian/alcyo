"""Concision and structure of boards before and after Tidy, against the board agreed for every meeting.

    python3 -I eval/bench/board-spec-2612/analyse.py <out dir> --tools <alcyo-tools> [--metric-url http://127.0.0.1:8295]
        [--variant <label>=<rows.json>:<field>[:<scene>]]...

Each variant is a file of rows as agent-eval (`graph`) or tidy-eval (`before`, `rules`, `graph`) writes them, the
field holding the board, and the scene it was drawn in (General when not given), which picks the ideal board. Measures, per meeting and summed over a variant:

- points (everything on the board but topics), topics, and how many meetings land in 15-40 points;
- small talk and quotes, by rule (`alcyo-tools board-shape`, crates/tools/src/board_shape.rs), as shares of points;
- the strip: its columns and the share of points in them;
- coverage against the hand-written ideal boards (eval/ideal-boards/*.json, from the agreed mockup): the share of
  the ideal's items some point says, by cosine under Qwen3-Embedding-0.6B (a different model from the EmbeddingGemma
  the app's guard uses; its llama-server on the CPU) at TAUS; the share of points that say some ideal item; and of the
  ideal's strip items (decided, to do, open, given), the share said by a point in the strip column of the same role.

Writes <out dir>/board-spec.json (every number) and prints the tables as markdown.
"""

import json
import statistics
import subprocess
import sys
from pathlib import Path
import importlib.util

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[2]
spec = importlib.util.spec_from_file_location("embed_analyse", HERE.parent / "embed-2612" / "analyse.py")
ea = importlib.util.module_from_spec(spec)
spec.loader.exec_module(ea)

TAUS = (0.70, 0.80)
STRIP_ROLES = ("decision", "action", "open", "given")
REFS = {p.stem: json.loads(p.read_text()) for p in (REPO / "eval" / "ideal-boards").glob("*.json")}


def points(graph: dict) -> list[dict]:
    return [n for n in graph.get("nodes", []) if n.get("kind") not in ("topic", "region", "clip") and n.get("label", "").strip()]


def column_of(graph: dict, node: dict) -> str | None:
    """The strip column a point stands in: the role of its topmost topic, if that is the strip's."""
    by_id = {n["id"]: n for n in graph.get("nodes", [])}
    at = node
    for _ in range(len(by_id)):
        parent = by_id.get(at.get("parent"))
        if parent is None:
            break
        at = parent
    return at.get("strip") if at is not node else None


def coverage(graph: dict, ref: list[dict], metric) -> dict:
    pts = points(graph)
    labels = [n["label"] for n in pts]
    texts = [r["text"] for r in ref]
    vec = metric.get(labels + texts)
    out = {"ref_items": len(ref), "ref_strip": sum(1 for r in ref if r["role"] in STRIP_ROLES)}
    best_for_ref = []
    for r in ref:
        scores = [(sum(a * b for a, b in zip(vec[r["text"]], vec[l])), i) for i, l in enumerate(labels)]
        best_for_ref.append(max(scores) if scores else (0.0, -1))
    best_for_point = [max((sum(a * b for a, b in zip(vec[l], vec[t])) for t in texts), default=0.0) for l in labels]
    out["mean_best"] = round(statistics.mean(s for s, _ in best_for_ref), 4) if ref else None
    for tau in TAUS:
        key = f"{tau:.2f}"
        out[f"covered@{key}"] = sum(1 for s, _ in best_for_ref if s >= tau) / len(ref)
        out[f"on_target@{key}"] = sum(1 for s in best_for_point if s >= tau) / len(labels) if labels else 0.0
        hits = 0
        for r, (s, i) in zip(ref, best_for_ref):
            if r["role"] in STRIP_ROLES and s >= tau:
                # Any point in the right column that says it counts, not only the nearest.
                right = [j for j, n in enumerate(pts) if column_of(graph, n) == r["role"]]
                if any(sum(a * b for a, b in zip(vec[r["text"]], vec[labels[j]])) >= tau for j in right):
                    hits += 1
        out[f"strip_covered@{key}"] = hits / out["ref_strip"] if out["ref_strip"] else None
    return out


def shapes(tools: str, rows: Path, field: str) -> dict:
    run = subprocess.run([tools, "board-shape", str(rows), field], capture_output=True, text=True, check=True)
    return {d["id"]: d[field] for d in map(json.loads, run.stdout.splitlines()) if field in d}


def main(argv: list[str]) -> None:
    out = Path(argv[0])
    tools, url, variants = None, None, []
    rest = iter(argv[1:])
    for flag in rest:
        if flag == "--tools":
            tools = next(rest)
        elif flag == "--metric-url":
            url = next(rest)
        elif flag == "--variant":
            label, spec_ = next(rest).split("=", 1)
            path, field, *scene = spec_.split(":")
            variants.append((label, Path(path).expanduser(), field, scene[0] if scene else "general"))
    if not tools or not variants:
        raise SystemExit(__doc__)
    out.mkdir(parents=True, exist_ok=True)
    metric = ea.Metric(url, out / "metric-qwen3-embedding.jsonl")
    result = {}
    for label, path, field, scene in variants:
        if not path.exists():
            print(f"skip {label}: no {path}", file=sys.stderr)
            continue
        rows = json.loads(path.read_text())
        shape = shapes(tools, path, field)
        per = {}
        for row in rows:
            mid, graph = row["id"], row.get(field)
            if not isinstance(graph, dict):
                continue
            s = shape[mid]
            m = {k: s[k] for k in ("points", "topics", "chit_chat", "quotes", "strip_points", "strip_columns", "in_strip", "marked")}
            base = mid.split("@")[0]
            if base in REFS:
                boards = REFS[base]["boards"]
                ref = boards.get(scene) or boards.get("general") or next(iter(boards.values()))
                m["coverage"] = coverage(graph, ref, metric)
            per[mid] = m
        pts = [m["points"] for m in per.values()]
        total = sum(pts) or 1
        result[label] = {
            "file": str(path), "field": field, "meetings": len(per), "per_meeting": per,
            "points_mean": round(statistics.mean(pts), 1) if pts else 0, "points_median": statistics.median(pts) if pts else 0,
            "in_15_40": sum(1 for p in pts if 15 <= p <= 40),
            "chit_chat_share": sum(m["chit_chat"] for m in per.values()) / total,
            "quote_share": sum(m["quotes"] for m in per.values()) / total,
            "strip_share": sum(m["strip_points"] for m in per.values()) / total,
            "with_strip": sum(1 for m in per.values() if m["strip_columns"]),
        }
    (out / "board-spec.json").write_text(json.dumps(result, ensure_ascii=False, indent=1))
    print("| Variant | Meetings | Points (mean / median) | In 15-40 | Small talk | Quotes | In strip | With a strip |")
    print("|---|---:|---:|---:|---:|---:|---:|---:|")
    for label, r in result.items():
        print(f"| {label} | {r['meetings']} | {r['points_mean']} / {r['points_median']} | {r['in_15_40']} | {r['chit_chat_share']:.1%} | {r['quote_share']:.1%} | {r['strip_share']:.1%} | {r['with_strip']} |")
    print()
    keys = [f"{t:.2f}" for t in TAUS]
    print("| Variant | Meeting | Points | Ideal items | Covered " + " | Covered ".join(f"@{k}" for k in keys) + " | On target " + " | On target ".join(f"@{k}" for k in keys) + " | Strip covered " + " | Strip covered ".join(f"@{k}" for k in keys) + " |")
    print("|---|---|---:|---:|" + "---:|" * (3 * len(keys)))
    for label, r in result.items():
        for mid, m in r["per_meeting"].items():
            c = m.get("coverage")
            if not c:
                continue
            cells = [f"{c[f'covered@{k}']:.0%}" for k in keys] + [f"{c[f'on_target@{k}']:.0%}" for k in keys] + ["–" if c[f"strip_covered@{k}"] is None else f"{c[f'strip_covered@{k}']:.0%}" for k in keys]
            print(f"| {label} | {mid} | {m['points']} | {c['ref_items']} | " + " | ".join(cells) + " |")


if __name__ == "__main__":
    main(sys.argv[1:])
