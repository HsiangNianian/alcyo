"""Small local board models compared without a judge: every measure behind eval/reports/small-models-2612.

    python3 -I eval/bench/smallbench.py <runs dir> <out dir>

<runs dir> is ~/.cache/alcyo-bench/runs/small-models-2612: manifest.json (the settings: model file, sha256,
thinking, context), cases/ (the meetings and AMI's gold, as ami_cases.py and zh_cases.py wrote them), and one
folder per setting from run-setting.sh: <set>.json (agent-eval), <set>.tidy.json (tidy-eval), requests-*.jsonl
(relay.py: every request with llama-server's timings), vram-*.txt, load.jsonl and run.log. <out dir> gets the
CSV files the report reads and all.json with every number per meeting.

No model judges anything here (the owner stopped DeepSeek, and no paid API is used). The measures:

- lexical recall: of AMI's gold decisions and actions, the share for which some board node holds at least half
  of the gold sentence's content words (proxy.py's measure);
- glance (lexical): the same, but only over the board's first 450 words in outline order, about two minutes of
  reading: a stand-in for the glance test, which needs a reader and a grader;
- lexically unsupported: of the board's points (topic titles left out), the share whose content words (English)
  or character pairs (Chinese) are less than half found anywhere in the meeting's manual transcript. A rough
  stand-in for the judge's "unsupported": it catches words never said, not wrong owners or numbers;
- stray language: on an English meeting, nodes with Chinese or Japanese characters; on a Chinese meeting, nodes
  with a Latin word of 3 or more letters that the transcript never has (a translation, not a name said);
- size, failures (requests that failed after the agent's retries, non-200 replies, replies cut off by length),
  lag behind speech (judge.py's replay), speed (llama-server's own timings), thoughts per request, peak VRAM;
- Tidy: the same measures on each board after the rule pass and the local arrangement, and its failures.

Intervals are 95% bootstrap over meetings (2,000 resamples, seed 0), rates as totals over meetings as judge.py
reports them; a setting is compared with the shipped model by a paired bootstrap over the same meetings.
"""

import csv
import importlib.util
import json
import random
import re
import statistics
import sys
from datetime import datetime
from pathlib import Path

HERE = Path(__file__).parent


def load(name: str):
    spec = importlib.util.spec_from_file_location(f"bench_{name}", HERE / f"{name}.py")
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


proxy = load("proxy")
judge = load("judge")

HAN = re.compile(r"[㐀-鿿豈-﫿]")
KANA = re.compile(r"[぀-ヿ]")
LATIN_WORD = re.compile(r"[A-Za-z]{3,}")
GLANCE_WORDS = 450
SHIPPED = "qwen3-4b-2507"
SETS = {"ami-reference": "AMI ref", "ami-heard-sdm": "AMI SDM", "alimeeting-heard": "AliMeeting", "aishell4-heard": "AISHELL-4"}


def zh_tokens(text: str) -> set[str]:
    han = "".join(HAN.findall(text))
    pairs = {han[i:i + 2] for i in range(len(han) - 1)}
    return pairs | {w.lower() for w in LATIN_WORD.findall(text)}


def tokens(text: str, zh: bool) -> set[str]:
    return zh_tokens(text) if zh else proxy.words(text)


def outline(graph: dict) -> list[dict]:
    """Nodes in board order: each root (in the order drawn), then what sits under it, depth first."""
    nodes = graph.get("nodes", [])
    ids = {n["id"] for n in nodes}
    kids: dict[str | None, list[dict]] = {}
    for n in nodes:
        p = n.get("parent") if n.get("parent") in ids else None
        kids.setdefault(p, []).append(n)
    out, seen = [], set()

    def walk(n):
        if n["id"] in seen:
            return
        seen.add(n["id"])
        out.append(n)
        for c in kids.get(n["id"], []):
            walk(c)

    for r in kids.get(None, []):
        walk(r)
    out.extend(n for n in nodes if n["id"] not in seen)
    return out


def size_words(label: str) -> int:
    """Words, a Chinese character counting as one."""
    return len(HAN.findall(label)) + len(re.findall(r"[A-Za-z0-9]+", label))


def board_measures(graph: dict, gold: dict | None, ref_tokens: set[str], heard_text: str, zh: bool) -> dict:
    nodes = graph.get("nodes", [])
    points = [n for n in nodes if n.get("kind") != "topic"]
    m = {"nodes": len(nodes), "points": len(points), "topics": len(nodes) - len(points),
         "words": sum(size_words(n["label"]) for n in nodes)}
    # Lexically unsupported points.
    unsup, counted = 0, 0
    for n in points:
        t = tokens(n["label"], zh)
        if not t:
            continue
        counted += 1
        unsup += len(t & ref_tokens) / len(t) < 0.5
    m["support_counted"], m["unsupported"] = counted, unsup
    # Stray language.
    heard_latin = {w.lower() for w in LATIN_WORD.findall(heard_text)}
    stray = 0
    for n in nodes:
        if zh:
            stray += any(w.lower() not in heard_latin for w in LATIN_WORD.findall(n["label"]))
        else:
            stray += bool(HAN.search(n["label"]) or KANA.search(n["label"]))
    m["stray"] = stray
    # Lexical recall and its glance version.
    if gold:
        order = outline(graph)
        glance, used = [], 0
        for n in order:
            if used >= GLANCE_WORDS:
                break
            glance.append(n)
            used += size_words(n["label"])
        all_words = [proxy.words(n["label"]) for n in nodes]
        glance_words = [proxy.words(n["label"]) for n in glance]
        hits, ghits, total = 0, 0, 0
        for section in ("decisions", "actions"):
            for g in gold.get(section, []):
                w = proxy.words(g["text"])
                if not w:
                    continue
                total += 1
                hits += any(len(w & nw) / len(w) >= 0.5 for nw in all_words)
                ghits += any(len(w & nw) / len(w) >= 0.5 for nw in glance_words)
        m.update(gold_items=total, recall_hits=hits, glance_hits=ghits)
    return m


def boot(rows: list, num: str, den: str, n: int = 2000, seed: int = 0):
    rows = [r for r in rows if r.get(den)]
    if not rows:
        return None, None, None
    rate = sum(r[num] for r in rows) / sum(r[den] for r in rows)
    rng = random.Random(seed)
    xs = []
    for _ in range(n):
        s = [rows[rng.randrange(len(rows))] for _ in rows]
        d = sum(r[den] for r in s)
        if d:
            xs.append(sum(r[num] for r in s) / d)
    xs.sort()
    return rate, xs[int(0.025 * len(xs))], xs[int(0.975 * len(xs)) - 1]


def paired(a: dict, b: dict, num: str, den: str, n: int = 2000, seed: int = 0):
    """Setting a minus setting b, over the meetings both have, by a paired bootstrap."""
    ids = sorted(set(a) & set(b))
    ids = [i for i in ids if a[i].get(den) and b[i].get(den)]
    if not ids:
        return None, None, None, 0
    rate = lambda rows, keys: sum(rows[k][num] for k in keys) / max(1, sum(rows[k][den] for k in keys))
    d0 = rate(a, ids) - rate(b, ids)
    rng = random.Random(seed)
    xs = sorted(rate(a, s) - rate(b, s) for s in ([ids[rng.randrange(len(ids))] for _ in ids] for _ in range(n)))
    return d0, xs[int(0.025 * n)], xs[int(0.975 * n) - 1], len(ids)


def q(xs: list, p: float):
    xs = sorted(x for x in xs if x is not None)
    return xs[min(len(xs) - 1, int(p * len(xs)))] if xs else None


def phases(run_log: Path) -> list[tuple[float, str, str]]:
    """(start time, phase, set) from run.log: which requests belong to which set's drawing or tidying."""
    out = []
    for line in run_log.read_text().splitlines():
        m = re.match(r"(\S+) (board|tidy) (\S+)$", line)
        if m:
            out.append((datetime.fromisoformat(m.group(1)).timestamp(), m.group(2), m.group(3)))
        m = re.match(r"(\S+) (done|start) ", line)
        if m:
            out.append((datetime.fromisoformat(m.group(1)).timestamp(), m.group(2), ""))
    return sorted(out)


def tag_requests(folder: Path) -> list[dict]:
    reqs = []
    for f in sorted(folder.glob("requests-*.jsonl")):
        if f.name.endswith(".bodies.jsonl"):
            continue
        reqs += [json.loads(l) for l in f.read_text().splitlines() if l.strip()]
    marks = phases(folder / "run.log") if (folder / "run.log").exists() else []
    for r in reqs:
        cur = ("", "")
        for t, ph, s in marks:
            if t <= r["t"] + 1e-3:
                cur = (ph, s)
        r["phase"], r["set"] = cur
    return reqs


def perf(reqs: list[dict]) -> dict:
    ok = [r for r in reqs if r.get("status") == 200 and (r.get("timings") or {}).get("predicted_n") is not None]
    pn = sum(r["timings"].get("prompt_n") or 0 for r in ok)
    pms = sum(r["timings"].get("prompt_ms") or 0 for r in ok)
    gn = sum(r["timings"].get("predicted_n") or 0 for r in ok)
    gms = sum(r["timings"].get("predicted_ms") or 0 for r in ok)
    thoughts = [r.get("thought_tokens") or 0 for r in ok]
    return {"requests": len(reqs), "failed_http": sum(1 for r in reqs if r.get("status") != 200),
            "cut_off": sum(1 for r in ok if r.get("finish") == "length"),
            "prompt_tps": pn / pms * 1000 if pms else None, "gen_tps": gn / gms * 1000 if gms else None,
            "req_ms_p50": q([r["ms"] for r in ok], 0.5), "req_ms_p90": q([r["ms"] for r in ok], 0.9),
            "req_ms_mean": statistics.mean([r["ms"] for r in ok]) if ok else None,
            "thought_tokens_mean": statistics.mean(thoughts) if thoughts else 0,
            "thought_tokens_p50": q(thoughts, 0.5) or 0, "thought_ms_mean": statistics.mean(
                [(r.get("thought_tokens") or 0) / max(1, r["timings"].get("predicted_n") or 1) * (r["timings"].get("predicted_ms") or 0) for r in ok]) if ok else 0,
            "gen_tokens_mean": gn / len(ok) if ok else None}


def write_csv(path: Path, rows: list[dict]):
    if not rows:
        return
    keys = list(rows[0].keys())
    for r in rows[1:]:
        keys += [k for k in r if k not in keys]
    with path.open("w", newline="") as f:
        w = csv.DictWriter(f, keys, restval="nan", lineterminator="\n")
        w.writeheader()
        for r in rows:
            w.writerow({k: ("nan" if v is None else (round(v, 4) if isinstance(v, float) else v)) for k, v in r.items()})


def main() -> None:
    a = sys.argv[1:]
    if len(a) != 2:
        sys.exit(__doc__)
    runs, out = Path(a[0]).expanduser(), Path(a[1])
    out.mkdir(parents=True, exist_ok=True)
    manifest = json.loads((runs / "manifest.json").read_text())
    cases_dir = runs / "cases"
    golds = {g["meeting"]: g for g in json.loads((cases_dir / "ami-gold.json").read_text())}
    ami_ref = {c["id"]: c for c in json.loads((cases_dir / "ami-reference.json").read_text())}
    refs_dir = Path(manifest["refs"]).expanduser()
    zh_ref: dict[str, str] = {}
    for s in ("alimeeting", "aishell4"):
        for seg in json.loads((refs_dir / f"{s}.seglst.json").read_text()):
            zh_ref[seg["session_id"]] = zh_ref.get(seg["session_id"], "") + seg["words"] + "\n"
    cases = {s: {c["id"]: c for c in json.loads((cases_dir / f"{s}.json").read_text())} for s in SETS if (cases_dir / f"{s}.json").exists()}
    ref_tok_cache: dict[tuple, set] = {}

    def ref_tokens(set_name: str, mid: str, zh: bool) -> set:
        key = (mid, zh)
        if key not in ref_tok_cache:
            text = zh_ref.get(mid, "") if zh else "\n".join(t["text"] for t in ami_ref[mid]["turns"])
            ref_tok_cache[key] = tokens(text, zh)
        return ref_tok_cache[key]

    everything = {}
    for st in manifest["settings"]:
        sid = st["id"]
        folder = runs / sid
        if not folder.is_dir():
            continue
        reqs = tag_requests(folder)
        vram = [int(l.split()[1]) for f in folder.glob("vram-*.txt") for l in f.read_text().splitlines() if len(l.split()) == 2 and l.split()[1].isdigit()]
        loads = [json.loads(re.sub(r'":(-?)\.', r'":\g<1>0.', l))["load_s"] for l in (folder / "load.jsonl").read_text().splitlines()] if (folder / "load.jsonl").exists() else []
        res = {"setting": st, "sets": {}, "perf": perf([r for r in reqs if r["phase"] == "board"]),
               "perf_tidy": perf([r for r in reqs if r["phase"] == "tidy"]),
               "vram_peak_mib": max(vram) if vram else None, "load_s": min(loads) if loads else None}
        for s in SETS:
            path = folder / f"{s}.json"
            if not path.exists() or s not in cases:
                continue
            zh = not s.startswith("ami")
            rows = json.loads(path.read_text())
            tidy = {r["id"]: r for r in json.loads((folder / f"{s}.tidy.json").read_text())} if (folder / f"{s}.tidy.json").exists() else {}
            per = {}
            for row in rows:
                mid = row["id"]
                case = cases[s][mid]
                heard_text = "\n".join(t["text"] for t in case["turns"])
                gold = golds.get(mid) if not zh else None
                rt = ref_tokens(s, mid, zh)
                m = board_measures(row["graph"], gold, rt, heard_text, zh)
                m["errors"] = row.get("errors", 0)
                m["empty_replies"] = row.get("empty_replies", 0)
                m["requests"] = len([t for t in row.get("turns_log", []) if not t.get("consolidate")]) + row.get("errors", 0)
                m["model_s"] = row.get("model_ms", 0) / 1000
                m["meeting_s"] = max((t.get("end") or 0) for t in case["turns"])
                m.update({k: v for k, v in judge.replay(row, case).items() if k.startswith(("lag", "board_done", "first", "backlog"))})
                thoughts = [t.get("reasoning_tokens") or 0 for t in row.get("turns_log", [])]
                m["thought_tokens_reported"] = sum(thoughts)
                if mid in tidy:
                    t = tidy[mid]
                    for tag, g in (("rule", t["rules"]), ("tidy", t["graph"])):
                        tm = board_measures(g, gold, rt, heard_text, zh)
                        m.update({f"{tag}_{k}": v for k, v in tm.items()})
                    m["tidy_failed"] = int(bool(t.get("error")))
                    m["tidy_applies"] = int(bool(t.get("model_applies")))
                    m["tidy_s"] = t.get("model_ms", 0) / 1000
                    m["tidy_error"] = (t.get("error") or "")[:200]
                    m["tidy_merged"] = len(t.get("merged", []))
                    m["tidy_empty_topics"] = len(t.get("empty_topics", []))
                per[mid] = m
            res["sets"][s] = per
        everything[sid] = res

    (out / "all.json").write_text(json.dumps(everything, indent=1, ensure_ascii=False) + "\n")
    summarise(everything, manifest, out)


def summarise(everything: dict, manifest: dict, out: Path) -> None:
    head, permeet, pair_rows, tidy_rows, perf_rows = [], [], [], [], []
    base = everything.get(SHIPPED, {}).get("sets", {})
    for sid, res in everything.items():
        st = res["setting"]
        row = {"id": sid, "label": st["label"], "family": st["family"], "params_b": st["params_b"], "file_gb": st["file_bytes"] / 1e9,
               "think": st["think"], "ctx": st["ctx"], "vram_mib": res["vram_peak_mib"], "load_s": res["load_s"]}
        p = res["perf"]
        row.update({f"perf_{k}": v for k, v in p.items()})
        for s, per in res["sets"].items():
            rows = list(per.values())
            k = s.replace("-", "_")
            row[f"{k}_meetings"] = len(rows)
            for name, num, den in (("recall", "recall_hits", "gold_items"), ("glance", "glance_hits", "gold_items"),
                                   ("unsup", "unsupported", "support_counted"), ("stray", "stray", "nodes")):
                if s.startswith("ami") or name in ("unsup", "stray"):
                    r, lo, hi = boot(rows, num, den)
                    row[f"{k}_{name}"], row[f"{k}_{name}_lo"], row[f"{k}_{name}_hi"] = r, lo, hi
                    if sid != SHIPPED and s in base:
                        d, dlo, dhi, n = paired(per, base[s], num, den)
                        pair_rows.append({"id": sid, "label": st["label"], "set": s, "measure": name, "diff": d, "lo": dlo, "hi": dhi, "meetings": n})
            row[f"{k}_nodes_med"] = q([r["nodes"] for r in rows], 0.5)
            row[f"{k}_words_med"] = q([r["words"] for r in rows], 0.5)
            row[f"{k}_errors"] = sum(r["errors"] for r in rows)
            row[f"{k}_requests"] = sum(r["requests"] for r in rows)
            row[f"{k}_lag_p50"] = q([r.get("lag_p50_s") for r in rows], 0.5)
            row[f"{k}_lag_p90"] = q([r.get("lag_p90_s") for r in rows], 0.5)
            row[f"{k}_done_after_end"] = q([r.get("board_done_after_end_s") for r in rows], 0.5)
            row[f"{k}_rtf"] = sum(r["model_s"] for r in rows) / max(1, sum(r["meeting_s"] for r in rows))
            for mid, r in per.items():
                permeet.append({"id": sid, "label": st["label"], "set": s, "meeting": mid, **{x: r.get(x) for x in (
                    "nodes", "words", "recall_hits", "glance_hits", "gold_items", "unsupported", "support_counted", "stray", "errors",
                    "lag_p50_s", "lag_p90_s", "tidy_nodes", "tidy_words", "tidy_recall_hits", "tidy_unsupported", "tidy_support_counted",
                    "tidy_failed", "tidy_s")}})
            if any("tidy_nodes" in r for r in rows):
                t = [r for r in rows if "tidy_nodes" in r]
                tr = {"id": sid, "label": st["label"], "set": s, "meetings": len(t),
                      "nodes_before": q([r["nodes"] for r in t], 0.5), "nodes_rule": q([r["rule_nodes"] for r in t], 0.5),
                      "nodes_after": q([r["tidy_nodes"] for r in t], 0.5),
                      "words_before": q([r["words"] for r in t], 0.5), "words_after": q([r["tidy_words"] for r in t], 0.5),
                      "failed": sum(r["tidy_failed"] for r in t), "applied": sum(r["tidy_applies"] for r in t),
                      "tidy_s_p50": q([r["tidy_s"] for r in t if r["tidy_applies"]], 0.5),
                      "merged": sum(r["tidy_merged"] for r in t), "empty_topics": sum(r["tidy_empty_topics"] for r in t)}
                for name, num, den in (("unsup", "unsupported", "support_counted"), ("stray", "stray", "nodes"), ("recall", "recall_hits", "gold_items"), ("glance", "glance_hits", "gold_items")):
                    if name in ("recall", "glance") and not s.startswith("ami"):
                        continue
                    tr[f"{name}_before"] = boot(t, num, den)[0]
                    tr[f"{name}_after"] = boot(t, f"tidy_{num}", f"tidy_{den}")[0]
                tidy_rows.append(tr)
        pt = res["perf_tidy"]
        perf_rows.append({"id": sid, "label": st["label"], "think": st["think"], "file_gb": st["file_bytes"] / 1e9, "vram_mib": res["vram_peak_mib"],
                          "load_s": res["load_s"], **{k: v for k, v in p.items()}, "tidy_requests": pt["requests"], "tidy_failed_http": pt["failed_http"]})
        head.append(row)
    write_csv(out / "headline.csv", head)
    write_csv(out / "permeeting.csv", permeet)
    write_csv(out / "paired.csv", pair_rows)
    write_csv(out / "tidy.csv", tidy_rows)
    write_csv(out / "perf.csv", perf_rows)
    print(f"{len(head)} settings -> {out}")


if __name__ == "__main__":
    main()
