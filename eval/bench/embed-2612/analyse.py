"""The embedding benchmark's numbers, beside the small-model benchmark's own (eval/bench/smallbench.py, reused as is).

    python3 -I eval/bench/embed-2612/analyse.py <out dir> [--metric-url http://127.0.0.1:8295]

Reads ~/.cache/alcyo-bench/runs/small-models-2612 (baselines A = qwen3.5-4b, A' = qwen3-4b-2507, cases, gold,
references) and ~/.cache/alcyo-bench/runs/embed-2612 (B, C, D, D', E). Writes <out dir>/embed-all.json (every
number per meeting), embed-headline.csv, embed-paired.csv (paired bootstrap against each setting's baseline),
embed-tidy.csv and embed-merges.jsonl (every merge and move the embedding tidy made, to read for the v5c check).

Measures added to smallbench's:
- near-duplicate pairs: pairs of a board's points (topics left out) whose cosine is at least TAU under
  Qwen3-Embedding-0.6B, a different model from the EmbeddingGemma the switches use, so the guard is not graded
  by its own model; per 100 points, and the share of points with such a partner;
- empty topics (a topic with nothing under it) and orphans (a point under no topic);
- embedding cost: the client's milliseconds per request (p50/p90, requests that embedded anything and all),
  the embedding server's CPU seconds and peak resident memory;
- the guard's decisions (dropped, kept for negation or numbers, capped).
"""

import array
import base64
import json
import operator
import sys
import urllib.request
from pathlib import Path
import importlib.util

HERE = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location("smallbench", HERE.parent / "smallbench.py")
sb = importlib.util.module_from_spec(spec)
spec.loader.exec_module(sb)

SMALL = Path.home() / ".cache/alcyo-bench/runs/small-models-2612"
EMB = Path.home() / ".cache/alcyo-bench/runs/embed-2612"
# (key, folder, label, baseline key). E draws nothing: its boards are D's, tidied by the embedding tidy.
SETTINGS = [
    ("A", SMALL / "qwen3.5-4b", "Qwen3.5-4B (A)", None),
    ("B", EMB / "B", "A + context by meaning (B)", "A"),
    ("C", EMB / "C", "A + dedupe guard (C)", "A"),
    ("D", EMB / "D", "A + B + C (D)", "A"),
    ("A'", SMALL / "qwen3-4b-2507", "Qwen3-4B-2507 (A')", None),
    ("D'", EMB / "Dp", "Qwen3-4B-2507 + B + C (D')", "A'"),
]
TAU = 0.90
DIMS = 512
INSTRUCT = "Instruct: Retrieve text that says the same as the given note from a meeting board\nQuery:"


class Metric:
    """Qwen3-Embedding-0.6B vectors for labels, cached on disk (the first DIMS values at unit length)."""

    def __init__(self, url: str | None, cache: Path):
        self.url, self.path, self.v = url, cache, {}
        if cache.exists():
            for line in cache.read_text().splitlines():
                d = json.loads(line)
                self.v[d["t"]] = array.array("f", base64.b64decode(d["v"]))

    def get(self, texts: list[str]) -> dict:
        missing = sorted({t for t in texts if t not in self.v})
        if missing and not self.url:
            raise SystemExit(f"{len(missing)} labels without a vector and no --metric-url")
        new = []
        for i in range(0, len(missing), 32):
            batch = missing[i:i + 32]
            body = json.dumps({"input": [INSTRUCT + t for t in batch]}).encode()
            req = urllib.request.Request(self.url + "/v1/embeddings", body, {"Content-Type": "application/json"})
            data = sorted(json.loads(urllib.request.urlopen(req, timeout=600).read())["data"], key=lambda d: d["index"])
            for t, d in zip(batch, data):
                v = d["embedding"][:DIMS]
                n = sum(x * x for x in v) ** 0.5 or 1.0
                self.v[t] = array.array("f", [x / n for x in v])
                new.append(t)
        if new:
            with self.path.open("a") as f:
                for t in new:
                    f.write(json.dumps({"t": t, "v": base64.b64encode(self.v[t].tobytes()).decode()}, ensure_ascii=False) + "\n")
        return {t: self.v[t] for t in texts}


def structure(graph: dict, metric: Metric | None, tau: float = TAU) -> dict:
    nodes = graph.get("nodes", [])
    ids = {n["id"] for n in nodes}
    has_child = {n.get("parent") for n in nodes if n.get("parent") in ids}
    topics = [n for n in nodes if n.get("kind") == "topic"]
    points = [n for n in nodes if n.get("kind") in (None, "node", "item", "note", "question") and n.get("label", "").strip()]
    m = {"empty_topics": sum(1 for t in topics if t["id"] not in has_child),
         # A point alone at the top: under nothing, nothing under it (a question at the top heads a thread, so is not one).
         "orphans": sum(1 for n in points if n.get("parent") not in ids and n["id"] not in has_child and n.get("kind") != "question")}
    if metric is not None:
        labels = [n["label"] for n in points]
        vec = metric.get(labels)
        vs = [vec[t] for t in labels]
        pairs, partnered = 0, set()
        for i in range(len(vs)):
            for j in range(i + 1, len(vs)):
                if sum(map(operator.mul, vs[i], vs[j])) >= tau:
                    pairs += 1
                    partnered |= {i, j}
        m.update(dup_pairs=pairs, dup_points=len(partnered), n_points=len(vs))
    return m


def guard_stats(row: dict) -> dict:
    out = {"dropped": 0, "kept_negation": 0, "kept_number": 0, "capped": 0, "embed_ms": [], "embedded": 0}
    for t in row.get("turns_log", []):
        s = t.get("semantic")
        if not s:
            continue
        out["embed_ms"].append(s.get("embed_ms", 0))
        out["embedded"] += s.get("embedded", 0)
        for e in s.get("events", []):
            a = e.get("action")
            if a == "dropped":
                out["dropped"] += 1
            elif a == "kept-negation":
                out["kept_negation"] += 1
            elif a == "kept-number":
                out["kept_number"] += 1
            if "capped" in e:
                out["capped"] += 1
    return out


def server_cost(folder: Path, phase: str) -> dict:
    f = folder / f"embed-{phase}.txt"
    if not f.exists():
        return {}
    rows = [l.split() for l in f.read_text().splitlines() if len(l.split()) == 3]
    if not rows:
        return {}
    ticks = int(rows[-1][2]) - int(rows[0][2])
    return {"embed_cpu_s": ticks / 100.0, "embed_rss_peak_mb": max(int(r[1]) for r in rows) / 1024, "embed_wall_s": float(rows[-1][0]) - float(rows[0][0])}


def main() -> None:
    out = Path(sys.argv[1])
    url = sys.argv[sys.argv.index("--metric-url") + 1] if "--metric-url" in sys.argv else None
    out.mkdir(parents=True, exist_ok=True)
    metric = Metric(url, EMB / "metric-qwen3-embedding.jsonl")
    cases_dir = SMALL / "cases"
    golds = {g["meeting"]: g for g in json.loads((cases_dir / "ami-gold.json").read_text())}
    ami_ref = {c["id"]: c for c in json.loads((cases_dir / "ami-reference.json").read_text())}
    manifest = json.loads((SMALL / "manifest.json").read_text())
    zh_ref: dict[str, str] = {}
    for s in ("alimeeting", "aishell4"):
        for seg in json.loads((Path(manifest["refs"]).expanduser() / f"{s}.seglst.json").read_text()):
            zh_ref[seg["session_id"]] = zh_ref.get(seg["session_id"], "") + seg["words"] + "\n"
    cases = {s: {c["id"]: c for c in json.loads((cases_dir / f"{s}.json").read_text())} for s in sb.SETS}
    rt_cache: dict = {}

    def measure(graph, s, mid):
        zh = not s.startswith("ami")
        if (mid, zh) not in rt_cache:
            rt_cache[(mid, zh)] = sb.tokens(zh_ref.get(mid, "") if zh else "\n".join(t["text"] for t in ami_ref[mid]["turns"]), zh)
        case = cases[s][mid]
        m = sb.board_measures(graph, None if zh else golds.get(mid), rt_cache[(mid, zh)], "\n".join(t["text"] for t in case["turns"]), zh)
        m.update(structure(graph, metric))
        return m

    everything: dict = {}
    for key, folder, label, base in SETTINGS:
        if not all((folder / f"{s}.json").exists() for s in sb.SETS):
            continue
        log = (folder / "run.log").read_text() if (folder / "run.log").exists() else ""
        if folder.parent == EMB and "done " not in log:
            continue
        reqs = sb.tag_requests(folder)
        vram = [int(l.split()[1]) for f in folder.glob("vram-*.txt") for l in f.read_text().splitlines() if len(l.split()) == 2 and l.split()[1].isdigit()]
        res = {"label": label, "base": base, "sets": {}, "perf": sb.perf([r for r in reqs if r["phase"] == "board"]),
               "vram_peak_mib": max(vram) if vram else None, **server_cost(folder, "both")}
        for s in sb.SETS:
            rows = json.loads((folder / f"{s}.json").read_text())
            tidy = {r["id"]: r for r in json.loads((folder / f"{s}.tidy.json").read_text())} if (folder / f"{s}.tidy.json").exists() else {}
            per = {}
            for row in rows:
                mid = row["id"]
                m = measure(row["graph"], s, mid)
                m["errors"] = row.get("errors", 0)
                m["requests"] = len([t for t in row.get("turns_log", []) if not t.get("consolidate")]) + row.get("errors", 0)
                m.update({k: v for k, v in sb.judge.replay(row, cases[s][mid]).items() if k.startswith("lag")})
                m.update(guard_stats(row))
                if mid in tidy:
                    tm = measure(tidy[mid]["graph"], s, mid)
                    m.update({f"tidy_{k}": v for k, v in tm.items()})
                    m["tidy_failed"] = int(bool(tidy[mid].get("error")))
                per[mid] = m
            res["sets"][s] = per
        everything[key] = res
    # E: D's boards, after the rule pass and the embedding tidy.
    efolder = EMB / "E"
    if "D" in everything and all((efolder / f"{s}.etidy.json").exists() for s in sb.SETS):
        res = {"label": "D + embedding tidy (E)", "base": "D", "sets": {}, **server_cost(efolder, "etidy")}
        reqs = sb.tag_requests(efolder)
        res["perf"] = sb.perf(reqs)
        merges = []
        for s in sb.SETS:
            per = {}
            for r in json.loads((efolder / f"{s}.etidy.json").read_text()):
                mid = r["id"]
                before = {n["label"] for n in r["before"]["nodes"]} | {a for n in r["before"]["nodes"] for a in n.get("aliases", [])}
                m = {f"before_{k}": v for k, v in measure(r["before"], s, mid).items()}
                m.update({f"rule_{k}": v for k, v in measure(r["rules"], s, mid).items()})
                m.update(measure(r["graph"], s, mid))
                e = r.get("embed_tidy") or {}
                asked = e.get("asked", [])
                m.update(asked=len(asked), merged=sum(1 for a in asked if a["action"] == "merged"), attached=sum(1 for a in asked if a["action"] == "attached"),
                         answered_same=sum(1 for a in asked if a["answer"] == "same"), answered_opposite=sum(1 for a in asked if a["answer"] == "opposite"),
                         blocked=sum(1 for a in asked if a["action"].startswith("kept-")), tidy_s=r.get("model_ms", 0) / 1000,
                         failed=int(bool(r.get("error"))), invented=sum(1 for n in r["graph"]["nodes"] if n["label"] not in before))
                for a in asked:
                    if a["action"] in ("merged", "attached") or a["answer"] == "opposite":
                        merges.append({"set": s, "meeting": mid, **a})
                per[mid] = m
            res["sets"][s] = per
        everything["E"] = res
        (out / "embed-merges.jsonl").write_text("".join(json.dumps(x, ensure_ascii=False) + "\n" for x in merges))
    (out / "embed-all.json").write_text(json.dumps(everything, indent=1, ensure_ascii=False) + "\n")
    summarise(everything, out)


def pooled(rows, num, den):
    d = sum(r.get(den, 0) for r in rows)
    return sum(r.get(num, 0) for r in rows) / d if d else None


def summarise(everything: dict, out: Path) -> None:
    head, pairs, tidy_rows = [], [], []
    for key, res in everything.items():
        row = {"key": key, "label": res["label"], "vram_mib": res.get("vram_peak_mib"), "embed_cpu_s": res.get("embed_cpu_s"),
               "embed_rss_peak_mb": res.get("embed_rss_peak_mb"), "requests": res["perf"]["requests"], "failed_http": res["perf"]["failed_http"],
               "cut_off": res["perf"]["cut_off"], "req_ms_p50": res["perf"]["req_ms_p50"], "req_ms_p90": res["perf"]["req_ms_p90"]}
        allrows = [r for per in res["sets"].values() for r in per.values()]
        if key != "E":
            ems = [x for r in allrows for x in r.get("embed_ms", [])]
            nz = [x for x in ems if x > 0]
            row.update(embed_ms_p50=sb.q(ems, 0.5), embed_ms_p90=sb.q(ems, 0.9), embed_ms_p50_nz=sb.q(nz, 0.5), embed_ms_p90_nz=sb.q(nz, 0.9),
                       embed_requests=len(nz), dropped=sum(r["dropped"] for r in allrows), kept_negation=sum(r["kept_negation"] for r in allrows),
                       kept_number=sum(r["kept_number"] for r in allrows), capped=sum(r["capped"] for r in allrows),
                       errors=sum(r["errors"] for r in allrows))
        for s, per in res["sets"].items():
            rows = list(per.values())
            k = s.replace("-", "_")
            meas = [("unsup", "unsupported", "support_counted"), ("dup", "dup_pairs", "n_points"), ("dupshare", "dup_points", "n_points")]
            if s.startswith("ami"):
                meas = [("recall", "recall_hits", "gold_items"), ("glance", "glance_hits", "gold_items")] + meas
            for name, num, den in meas:
                r, lo, hi = sb.boot(rows, num, den)
                row[f"{k}_{name}"], row[f"{k}_{name}_lo"], row[f"{k}_{name}_hi"] = r, lo, hi
                base = res.get("base")
                if base and base in everything and s in everything[base]["sets"]:
                    bper = everything[base]["sets"][s]
                    if key == "E":
                        # E against D's boards before any tidy, and against D's own tidy.
                        bper = {m: {kk.removeprefix("before_"): v for kk, v in x.items() if kk.startswith("before_")} for m, x in per.items()}
                    d, dlo, dhi, n = sb.paired(per, bper, num, den)
                    pairs.append({"key": key, "base": base if key != "E" else "D (before tidy)", "set": s, "measure": name, "diff": d, "lo": dlo, "hi": dhi, "meetings": n})
            row[f"{k}_nodes_med"] = sb.q([r["nodes"] for r in rows], 0.5)
            row[f"{k}_empty_topics"] = sum(r["empty_topics"] for r in rows)
            row[f"{k}_orphans"] = sum(r["orphans"] for r in rows)
            if key != "E":
                row[f"{k}_lag_p50"] = sb.q([r.get("lag_p50_s") for r in rows], 0.5)
                row[f"{k}_lag_p90"] = sb.q([r.get("lag_p90_s") for r in rows], 0.5)
            else:
                tr = {"set": s, "meetings": len(rows), "asked": sum(r["asked"] for r in rows), "merged": sum(r["merged"] for r in rows),
                      "attached": sum(r["attached"] for r in rows), "opposite": sum(r["answered_opposite"] for r in rows),
                      "blocked": sum(r["blocked"] for r in rows), "invented": sum(r["invented"] for r in rows), "failed": sum(r["failed"] for r in rows),
                      "tidy_s_p50": sb.q([r["tidy_s"] for r in rows], 0.5),
                      "nodes_before": sb.q([r["before_nodes"] for r in rows], 0.5), "nodes_rule": sb.q([r["rule_nodes"] for r in rows], 0.5), "nodes_after": sb.q([r["nodes"] for r in rows], 0.5)}
                for name, num, den in (("dup", "dup_pairs", "n_points"), ("unsup", "unsupported", "support_counted"), ("recall", "recall_hits", "gold_items")):
                    for tag, pre in (("before", "before_"), ("rule", "rule_"), ("after", "")):
                        tr[f"{name}_{tag}"] = pooled(rows, pre + num, pre + den)
                for tag, pre in (("before", "before_"), ("rule", "rule_"), ("after", "")):
                    tr[f"orphans_{tag}"] = sum(r[pre + "orphans"] for r in rows)
                    tr[f"empty_{tag}"] = sum(r[pre + "empty_topics"] for r in rows)
                tidy_rows.append(tr)
        head.append(row)
    sb.write_csv(out / "embed-headline.csv", head)
    sb.write_csv(out / "embed-paired.csv", pairs)
    sb.write_csv(out / "embed-tidy.csv", tidy_rows)
    print(f"{len(head)} settings -> {out}")


if __name__ == "__main__":
    main()
