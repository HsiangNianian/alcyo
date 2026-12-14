"""Everything the paper reads that comes from the runs: the manifest, the CSV files, and generated/*.tex.

    python3 -I make_data.py [<runs dir>]          (default ~/.cache/alcyo-bench/runs/small-models-2612)

1. Writes <runs dir>/manifest.json: every setting (model file, repository, revision, SHA-256 and size from
   models/PROVENANCE-2612.tsv, thinking, context) and the case files with their SHA-256.
2. Runs eval/bench/smallbench.py on the runs into generated/ (headline.csv, permeeting.csv, paired.csv,
   tidy.csv, perf.csv, all.json).
3. Writes the tables, numbers and status line, in English and Chinese, as generated/<name>.<en|zh>.tex.
"""

import csv
import hashlib
import json
import statistics
import subprocess
import sys
from datetime import datetime
from pathlib import Path

HERE = Path(__file__).resolve().parent
BENCH = HERE.parents[1] / "bench"
MODELS = Path.home() / ".cache/alcyo-bench/models"

# id, label, family, file, thinking, parameters (billions, as the model card gives them), note
SETTINGS = [
    ("qwen3-4b-2507", "Qwen3-4B-Instruct-2507", "Qwen3", "Qwen3-4B-Instruct-2507-Q4_K_M.gguf", "off", 4.0, "shipped"),
    ("qwen3-4b-thinking-2507", "Qwen3-4B-Thinking-2507", "Qwen3", "Qwen3-4B-Thinking-2507-Q4_K_M.gguf", "on", 4.0, ""),
    ("qwen3-vl-4b-instruct", "Qwen3-VL-4B-Instruct", "Qwen3-VL", "Qwen3-VL-4B-Instruct-1M-Q4_K_M.gguf", "off", 4.4, ""),
    ("qwen3-vl-4b-thinking", "Qwen3-VL-4B-Thinking", "Qwen3-VL", "Qwen3-VL-4B-Thinking-1M-Q4_K_M.gguf", "on", 4.4, ""),
    ("qwen3-vl-2b-instruct", "Qwen3-VL-2B-Instruct", "Qwen3-VL", "Qwen3-VL-2B-Instruct-1M-Q4_K_M.gguf", "off", 2.1, ""),
    ("qwen3-vl-2b-thinking", "Qwen3-VL-2B-Thinking", "Qwen3-VL", "Qwen3-VL-2B-Thinking-1M-Q4_K_M.gguf", "on", 2.1, ""),
    ("qwen3.5-4b", "Qwen3.5-4B", "Qwen3.5", "Qwen3.5-4B-Q4_K_M.gguf", "off", 4.2, "hybrid"),
    ("qwen3.5-4b-think", "Qwen3.5-4B", "Qwen3.5", "Qwen3.5-4B-Q4_K_M.gguf", "on", 4.2, "hybrid"),
    ("qwen3.5-2b", "Qwen3.5-2B", "Qwen3.5", "Qwen3.5-2B-Q4_K_M.gguf", "off", 1.9, "hybrid"),
    ("qwen3.5-2b-think", "Qwen3.5-2B", "Qwen3.5", "Qwen3.5-2B-Q4_K_M.gguf", "on", 1.9, "hybrid"),
    ("gemma-4-e2b", "Gemma-4-E2B-it", "Gemma 4", "gemma-4-E2B-it-Q4_K_M.gguf", "off", 5.1, "hybrid; 2.3B effective"),
    ("gemma-4-e2b-think", "Gemma-4-E2B-it", "Gemma 4", "gemma-4-E2B-it-Q4_K_M.gguf", "on", 5.1, "hybrid; 2.3B effective"),
    ("phi-4-mini", "Phi-4-mini-instruct", "Phi-4", "Phi-4-mini-instruct-Q4_K_M.gguf", "off", 3.8, ""),
    ("llama-3.2-3b", "Llama-3.2-3B-Instruct", "Llama 3.2", "Llama-3.2-3B-Instruct-Q4_K_M.gguf", "off", 3.2, ""),
    ("granite-4.1-3b", "Granite-4.1-3B", "Granite 4.1", "granite-4.1-3b-Q4_K_M.gguf", "off", 3.4, ""),
    ("lfm2.5-1.2b", "LFM2.5-1.2B-Instruct", "LFM2.5", "LFM2.5-1.2B-Instruct-Q4_K_M.gguf", "off", 1.2, ""),
    ("ministral-3-3b", "Ministral-3-3B-Instruct-2512", "Ministral 3", "Ministral-3-3B-Instruct-2512-Q4_K_M.gguf", "off", 3.4, ""),
]
PILOT = [("pilot-qwen3-4b-2507", "Qwen3-4B-Instruct-2507 (pilot)", "Qwen3", "Qwen3-4B-Instruct-2507-Q4_K_M.gguf", "off", 4.0, "pilot"),
         ("pilot-qwen3.5-4b-think", "Qwen3.5-4B (pilot)", "Qwen3.5", "Qwen3.5-4B-Q4_K_M.gguf", "on", 4.2, "pilot")]


THINK_PAIRS = (("qwen3.5-4b", "qwen3.5-4b-think"), ("qwen3.5-2b", "qwen3.5-2b-think"), ("gemma-4-e2b", "gemma-4-e2b-think"),
               ("qwen3-vl-4b-instruct", "qwen3-vl-4b-thinking"), ("qwen3-vl-2b-instruct", "qwen3-vl-2b-thinking"),
               ("qwen3-4b-2507", "qwen3-4b-thinking-2507"))


def sha(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as f:
        for block in iter(lambda: f.read(1 << 20), b""):
            h.update(block)
    return h.hexdigest()


def manifest(runs: Path) -> dict:
    if len(sys.argv) > 2:
        return json.loads((runs / "manifest.json").read_text())
    prov = {}
    tsv = MODELS / "PROVENANCE-2612.tsv"
    if tsv.exists():
        for line in tsv.read_text().splitlines():
            repo, file, rev, digest, size = line.split("\t")
            prov[file] = {"repo": repo, "revision": rev, "sha256": digest, "file_bytes": int(size)}
    settings = []
    for sid, label, family, file, think, params, note in SETTINGS + PILOT:
        p = prov.get(file, {"repo": "", "revision": "", "sha256": "", "file_bytes": 0})
        settings.append({"id": sid, "label": label, "family": family, "file": file, "think": think, "params_b": params, "note": note,
                         "ctx": 8192 if think == "on" else 6144, "reasoning_budget": 1024 if think == "on" else None, **p})
    cases = {str(f.relative_to(runs / "cases")): sha(f) for f in sorted((runs / "cases").rglob("*.json"))}
    m = {"llama_cpp": "9870 (29700cb), CUDA", "gpu": "RTX 3060 Laptop 6 GB", "cpu": "i7-12700H",
         "refs": str(Path.home() / ".cache/alcyo-bench/data/refs"), "cases": cases, "settings": settings}
    old = runs / "manifest.json"
    if old.exists():
        m["supplement"] = json.loads(old.read_text()).get("supplement", {})
    old.write_text(json.dumps(m, indent=1, ensure_ascii=False))
    return m


def rows(path: Path) -> list[dict]:
    return list(csv.DictReader(path.open())) if path.exists() else []


def num(x, digits=1, pct=False):
    try:
        v = float(x)
    except (TypeError, ValueError):
        return r"\na"
    if v != v:
        return r"\na"
    return f"{v * 100:.{digits}f}" if pct else f"{v:.{digits}f}"


def write(name: str, en: str, zh: str):
    gen = Path(sys.argv[2]) if len(sys.argv) > 2 else HERE / "generated"
    gen.mkdir(exist_ok=True)
    (gen / f"{name}.en.tex").write_text(en)
    (gen / f"{name}.zh.tex").write_text(zh)


def main() -> None:
    runs = Path(sys.argv[1] if len(sys.argv) > 1 else Path.home() / ".cache/alcyo-bench/runs/small-models-2612").expanduser()
    m = manifest(runs)
    gen = Path(sys.argv[2]) if len(sys.argv) > 2 else HERE / "generated"
    gen.mkdir(parents=True, exist_ok=True)
    for old in [*gen.glob("*.tex"), *gen.glob("*.csv")]:
        if old.name != "boards.tex" and not old.name.startswith("embed-"):
            old.unlink()
    subprocess.run([sys.executable, "-I", str(BENCH / "smallbench.py"), str(runs), str(gen)], check=True)
    done = [s for s in SETTINGS if (runs / s[0] / "run.log").exists() and f"done {s[0]} both" in (runs / s[0] / "run.log").read_text()]
    # Only finished settings go into the papers; the one running is left out until it is done.
    head = {r["id"]: r for r in rows(gen / "headline.csv") if r["id"] in {s[0] for s in done}}
    now = datetime.now().strftime("%Y-%m-%d %H:%M")
    global CAPPED
    CAPPED = [s[0] for s in SETTINGS if s not in done and (runs / s[0] / "run.log").exists() and f"capped {s[0]} " in (runs / s[0] / "run.log").read_text()]
    fin = len(done) + len(CAPPED)
    if fin < len(SETTINGS):
        cap_en = f", {len(CAPPED)} of them stopped early" if CAPPED else ""
        cap_zh = f"，其中 {len(CAPPED)} 个提前中止" if CAPPED else ""
        write("status", f"\\def\\statusline{{Status: {fin} of {len(SETTINGS)} configurations done{cap_en} ({now})}}\n",
              f"\\def\\statusline{{状态：{len(SETTINGS)} 个配置中已完成 {fin} 个{cap_zh}（{now}）}}\n")
    else:
        write("status", "\\def\\statusline{}\n", "\\def\\statusline{}\n")
    # Provenance table.
    lines = []
    for s in m["settings"]:
        if s["note"] == "pilot":
            continue
        lines.append(f"{s['label']} & {s['think']} & {s['params_b']} & \\texttt{{{s['repo'].removeprefix('unsloth/').replace('_', chr(92) + '_')}}} & \\texttt{{{s['revision'][:10]}}} & \\texttt{{{s['sha256'][:16]}}} & {(f"{s['file_bytes'] / 1e9:.2f}" if s['file_bytes'] else chr(92) + 'na')} \\\\")
    body = "\n".join(lines)
    tab = lambda cap, hdr: (f"\\begin{{table}}[h]\\centering\\footnotesize\\caption{{{cap}}}\\label{{tab:models}}\n\\begin{{tabular}}{{lcrlllr}}\\toprule\n{hdr}\\\\\\midrule\n{body}\n\\bottomrule\\end{{tabular}}\\end{{table}}\n")
    write("provenance",
          tab("Models and settings. All files Q4\\_K\\_M from Unsloth (repositories under \\texttt{unsloth/}); SHA-256 checked after download (first 16 hex digits shown; full values in the run manifest).",
              "Model & Thinking & Params (B) & Repository & Revision & SHA-256 & GB"),
          tab("模型与设置。所有文件均为 Unsloth 的 Q4\\_K\\_M（仓库位于 \\texttt{unsloth/} 下）；下载后校验 SHA-256（此处列前 16 位，完整值见运行清单）。",
              "模型 & 思考 & 参数 (B) & 仓库 & 版本 & SHA-256 & GB"))
    figures(gen, head, m)
    results(gen, head, m)
    print(f"{len(done)} of {len(SETTINGS)} settings done; {len(head)} with results")


CAPPED: list = []
# Notes on thinking settings whose numbers depend on the harness, in both languages.
THINK_NOTES = {
    "gemma-4-e2b-think": ("For Gemma-4-E2B with thinking on, 224 of its 369 requests (61\\,\\%) never reached the closing tag of the thought: llama-server did not end the thought at the 1,024-token budget, so the reply was cut off at the request's token limit and the board was left unchanged; in the other 145 the budget held. "
                          "Its thinking-on numbers therefore show how this harness and llama-server handle Gemma~4's thought channel as much as the model itself; a run that enforces the budget could differ.",
                          "Gemma-4-E2B 开启思考时，369 个请求中有 224 个（61\\,\\%）的思考始终没有写到结束标记：llama-server 没有在 1024 个 token 的预算处结束思考，回复在请求的 token 上限处被截断，白板保持不变；其余 145 个请求预算生效。"
                          "因此它开启思考的数字既反映模型本身，也反映本测试框架与 llama-server 对 Gemma~4 思考通道的处理；强制执行预算的运行结果可能不同。"),
}
# Settings stopped before they finished (run.log has "capped <id>"), with the reason, in both languages.
CAPPED_TEXT = {
    "lfm2.5-1.2b": ("@ was stopped by hand after 30.8\\,h and has no results: in 741 requests it finished 2 of the 12 AMI ref meetings and saved no board. "
                    "It floods the board (hundreds of nodes, links drawn both ways, text copied from the prompt's examples; node ids passed n690 within one meeting), "
                    "and the agent's own processing between requests grew with the board to about 16\\,minutes while model time stayed under 1\\,s per request. "
                    "It was not a grammar or JSON failure: 731 of the 741 requests ended normally under the grammar and 10 were cut off at \\texttt{max\\_tokens}.",
                    "@ 在运行 30.8\\,小时后被手动中止，没有结果：741 个请求只完成了 12 场 AMI ref 会议中的 2 场，没有保存白板。"
                    "它不断往白板上堆内容（数百个节点、双向连线、照抄提示词示例的文字；一场会议内节点编号超过 n690），"
                    "智能体在两次请求之间的自身处理时间随白板增大，涨到约 16\\,分钟，而模型每次请求的耗时始终不到 1\\,秒。"
                    "这不是语法或 JSON 失败：741 个请求中 731 个在语法约束下正常结束，10 个在 \\texttt{max\\_tokens} 处被截断。"),
    "*": ("@ ran past the 4\\,h per-setting limit and was stopped; it has no results.",
          "@ 超过每个设置 4\\,小时的上限而被中止，没有结果。"),
}


SHORT = {"qwen3-4b-2507": "Qwen3-4B-2507", "qwen3-4b-thinking-2507": "Qwen3-4B-T-2507", "qwen3-vl-4b-instruct": "Qwen3-VL-4B-I",
         "qwen3-vl-4b-thinking": "Qwen3-VL-4B-T", "qwen3-vl-2b-instruct": "Qwen3-VL-2B-I", "qwen3-vl-2b-thinking": "Qwen3-VL-2B-T",
         "qwen3.5-4b": "Qwen3.5-4B", "qwen3.5-4b-think": "Qwen3.5-4B+T", "qwen3.5-2b": "Qwen3.5-2B", "qwen3.5-2b-think": "Qwen3.5-2B+T",
         "gemma-4-e2b": "Gemma-4-E2B", "gemma-4-e2b-think": "Gemma-4-E2B+T", "phi-4-mini": "Phi-4-mini", "llama-3.2-3b": "Llama-3.2-3B",
         "granite-4.1-3b": "Granite-4.1-3B", "lfm2.5-1.2b": "LFM2.5-1.2B", "ministral-3-3b": "Ministral-3-3B"}


def fnum(x):
    try:
        v = float(x)
        return v if v == v else None
    except (TypeError, ValueError):
        return None


def figures(gen: Path, head: dict, m: dict):
    """One small CSV per figure: idx, short label, class (shipped / think / nothink) and the plotted values."""
    order = [s["id"] for s in m["settings"] if s["id"] in head and s["note"] != "pilot"]
    cls = lambda sid: "shipped" if sid == "qwen3-4b-2507" else ("think" if head[sid]["think"] == "on" else "nothink")
    def dump(name, cols, rowsf):
        out = [r for r in (rowsf(sid) for sid in order) if r is not None and any(v is not None for v in r[2:])]
        if not out:
            return
        with (gen / f"{name}.csv").open("w", newline="") as f:
            w = csv.writer(f, lineterminator="\n")
            w.writerow(["idx", "short", "cls"] + cols)
            for i, r in enumerate(out):
                w.writerow([i, r[0], r[1]] + [("nan" if v is None else round(v, 4)) for v in r[2:]])
    # Quality plots compare like with like: only thinking-off settings, which all ran the same 12 AMI test meetings
    # (thinking-on settings ran two; they are in the thinking figure and table).
    def pareto(sid):
        h = head[sid]
        if h["think"] == "on":
            return None
        y, lo, hi, x = (fnum(h.get(k)) for k in ("ami_reference_recall", "ami_reference_recall_lo", "ami_reference_recall_hi", "ami_reference_rtf"))
        if y is None or x is None:
            return None
        return (SHORT.get(sid, sid), cls(sid), x, y * 100, (y - lo) * 100, (hi - y) * 100)
    dump("fig-pareto", ["rtf", "recall", "elo", "ehi"], pareto)
    # The scatter plots number their points (names would overlap); the key goes under the figure.
    pk = rows(gen / "fig-pareto.csv")
    if pk:
        key = "; ".join(f"{int(r['idx']) + 1}~{r['short']}" for r in pk)
        (gen / "fig-key.tex").write_text("{\\scriptsize\\color{muted}" + key + "\\par}\n")
    def size(sid):
        h = head[sid]
        if h["think"] == "on":
            return None
        y = fnum(h.get("ami_reference_recall"))
        return None if y is None else (SHORT.get(sid, sid), cls(sid), fnum(h["file_gb"]), y * 100, fnum(h.get("vram_mib")))
    dump("fig-size", ["gb", "recall", "vram"], size)
    def perf(sid):
        h = head[sid]
        return (SHORT.get(sid, sid), cls(sid), fnum(h.get("vram_mib")), fnum(h.get("perf_gen_tps")), fnum(h.get("perf_prompt_tps")),
                fnum(h.get("ami_reference_lag_p50")), fnum(h.get("ami_reference_lag_p90")), fnum(h.get("perf_thought_tokens_mean")))
    dump("fig-perf", ["vram", "gen_tps", "prompt_tps", "lag50", "lag90", "thought"], perf)
    # Thinking pairs: the same weights with thinking off and on, on the AMI ref meetings both ran (the thinking-on
    # settings ran on two), so the bars compare like with like.
    allj = json.loads((gen / "all.json").read_text()) if (gen / "all.json").exists() else {}
    pairs = [(a, b) for a, b in THINK_PAIRS if "ami-reference" in allj.get(a, {}).get("sets", {}) and "ami-reference" in allj.get(b, {}).get("sets", {})]
    if pairs:
        with (gen / "fig-think.csv").open("w", newline="") as f:
            w = csv.writer(f, lineterminator="\n")
            w.writerow(["idx", "short", "recall_off", "recall_on", "unsup_off", "unsup_on", "lag90_off", "lag90_on", "req_off", "req_on", "meetings"])
            for i, (a, b) in enumerate(pairs):
                pa, pb = allj[a]["sets"]["ami-reference"], allj[b]["sets"]["ami-reference"]
                common = sorted(set(pa) & set(pb))
                rate = lambda per, n, d: 100 * sum(per[k][n] for k in common) / max(1, sum(per[k][d] for k in common))
                lag = lambda per: statistics.median([per[k]["lag_p90_s"] for k in common if per[k].get("lag_p90_s") is not None] or [float("nan")])
                sec = lambda per: sum(per[k]["model_s"] for k in common) / max(1, sum(per[k]["requests"] for k in common))
                w.writerow([i, SHORT[a].replace("-I", "").replace("-2507", ""), round(rate(pa, "recall_hits", "gold_items"), 2), round(rate(pb, "recall_hits", "gold_items"), 2),
                            round(rate(pa, "unsupported", "support_counted"), 2), round(rate(pb, "unsupported", "support_counted"), 2),
                            round(lag(pa), 2), round(lag(pb), 2), round(sec(pa), 3), round(sec(pb), 3), len(common)])
    tidy = rows(gen / "tidy.csv")
    if tidy:
        with (gen / "fig-tidy.csv").open("w", newline="") as f:
            w = csv.writer(f, lineterminator="\n")
            w.writerow(["idx", "short", "cls", "before", "rule", "after", "recall_before", "recall_after", "failed", "meetings"])
            i = 0
            for sid in order:
                t = next((r for r in tidy if r["id"] == sid and r["set"] == "ami-reference"), None)
                if t:
                    sc = lambda v: "nan" if fnum(v) is None else round(fnum(v) * 100, 2)
                    w.writerow([i, SHORT.get(sid, sid), cls(sid), t["nodes_before"], t["nodes_rule"], t["nodes_after"], sc(t.get("recall_before")), sc(t.get("recall_after")), t["failed"], t["meetings"]])
                    i += 1
    pm = rows(gen / "permeeting.csv")
    if pm:
        with (gen / "fig-permeeting.csv").open("w", newline="") as f:
            w = csv.writer(f, lineterminator="\n")
            w.writerow(["row", "short", "cls", "meeting", "recall"])
            pidx = {r["short"]: int(r["idx"]) for r in rows(gen / "fig-pareto.csv")}
            for sid in order:
                if SHORT.get(sid, sid) not in pidx:
                    continue
                i = pidx[SHORT.get(sid, sid)]
                for r in pm:
                    if r["id"] == sid and r["set"] == "ami-reference" and fnum(r["gold_items"]):
                        w.writerow([i, SHORT.get(sid, sid), cls(sid), r["meeting"], round(fnum(r["recall_hits"]) / fnum(r["gold_items"]) * 100, 2)])


# ---------------------------------------------------------------------------------------------------------------
# Results text and tables, in both languages, from the CSV files and all.json. Numbers only; the reading of them
# (discussion, abstract, conclusion) is written by hand in text/.

def smallbench():
    import importlib.util
    spec = importlib.util.spec_from_file_location("smallbench", BENCH / "smallbench.py")
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


def pct(v, d=1):
    v = fnum(v)
    return r"\na" if v is None else f"{v * 100:.{d}f}"


def pci(v, lo, hi, d=1):
    v, lo, hi = fnum(v), fnum(lo), fnum(hi)
    if v is None:
        return r"\na"
    return f"{v * 100:.{d}f}" + ("" if lo is None else f"\\,\\ci{{{lo * 100:.{d}f}}}{{{hi * 100:.{d}f}}}")


def pooled(per_sets: list[dict], num: str, den: str):
    rows = [r for per in per_sets for r in per.values() if r.get(den)]
    return (sum(r[num] for r in rows) / sum(r[den] for r in rows)) if rows else None


def results(gen: Path, head: dict, m: dict) -> None:
    allj = json.loads((gen / "all.json").read_text()) if (gen / "all.json").exists() else {}
    sb = smallbench()
    st = {s["id"]: s for s in m["settings"]}
    ids = [s[0] for s in SETTINGS if s[0] in head]
    off = [i for i in ids if head[i]["think"] == "off"]
    on = [i for i in ids if head[i]["think"] == "on"]
    off_sorted = sorted(off, key=lambda i: (i != "qwen3-4b-2507", -(fnum(head[i].get("ami_reference_recall")) or 0)))
    on_sorted = sorted(on, key=lambda i: -(fnum(head[i].get("ami_reference_recall")) or 0))
    sets = lambda i: allj.get(i, {}).get("sets", {})
    # Failures: requests the agent gave up on after its retries, replies cut off at max_tokens, non-200 replies.
    def fails(i):
        h = head[i]
        e = sum(fnum(h.get(f"{k}_errors")) or 0 for k in ("ami_reference", "ami_heard_sdm", "alimeeting_heard", "aishell4_heard"))
        return int(e + (fnum(h.get("perf_cut_off")) or 0) + (fnum(h.get("perf_failed_http")) or 0))
    def reqs(i):
        return int(fnum(head[i].get("perf_requests")) or 0)
    # ---- headline table
    def line(i):
        h, ss = head[i], sets(i)
        zh = [ss[k] for k in ("alimeeting-heard", "aishell4-heard") if k in ss]
        stray_en = pooled([ss[k] for k in ("ami-reference", "ami-heard-sdm") if k in ss], "stray", "nodes")
        stray_zh = pooled(zh, "stray", "nodes")
        n = h.get("ami_reference_meetings") or "0"
        name = h["label"] + (r"$^\ast$" if i == "qwen3-4b-2507" else "")
        think = r"\tr{on}{开}" if h["think"] == "on" else r"\tr{off}{关}"
        nodes = fnum(h.get("ami_reference_nodes_med"))
        lag = fnum(h.get("ami_reference_lag_p90"))
        tps = fnum(h.get("perf_gen_tps"))
        vram = fnum(h.get("vram_mib"))
        return " & ".join([name, think, str(n), pci(h.get("ami_reference_recall"), h.get("ami_reference_recall_lo"), h.get("ami_reference_recall_hi")),
                           pct(h.get("ami_reference_glance")), pct(h.get("ami_reference_unsup")), r"\na" if nodes is None else f"{nodes:.0f}",
                           pci(h.get("ami_heard_sdm_recall"), h.get("ami_heard_sdm_recall_lo"), h.get("ami_heard_sdm_recall_hi")),
                           pct(h.get("ami_heard_sdm_unsup")), pct(pooled(zh, "unsupported", "support_counted")),
                           f"{pct(stray_en)}/{pct(stray_zh)}",
                           r"\na" if lag is None else f"{lag:.1f}", r"\na" if tps is None else f"{tps:.0f}",
                           r"\na" if vram is None else f"{vram / 1024:.2f}", f"{fails(i)}/{reqs(i)}"]) + r" \\"
    body = "\n".join(line(i) for i in off_sorted)
    if on_sorted:
        body += "\n\\midrule\n" + "\n".join(line(i) for i in on_sorted)
    def headline(cap, hdr1, hdr2):
        return ("\\begin{table*}[t]\\centering\\scriptsize\\setlength{\\tabcolsep}{3pt}\n\\caption{" + cap + "}\\label{tab:headline}\n"
                "\\begin{tabular}{@{}lcrrrrrrrrcrrrr@{}}\\toprule\n" + hdr1 + "\\\\\n" + hdr2 + "\\\\\\midrule\n" + body + "\n\\bottomrule\\end{tabular}\\end{table*}\n")
    write("table-headline",
          headline("Headline results (judge-free). AMI ref: manual transcript, test meetings ($n$); AMI SDM: Alcyo's own recognition, 12 test meetings; "
                   "Chinese: 2 AliMeeting + 2 AISHELL-4 meetings heard by Alcyo. Recall and glance: \\% of gold decisions and actions (lexical); "
                   "unsupported: \\% of points lexically unsupported by the transcript; stray: \\% of nodes in the wrong language (AMI / Chinese); "
                   "lag: p90 of seconds behind speech on AMI ref (median over meetings); fail: failed or cut-off requests / all requests. "
                   "95\\% bootstrap intervals over meetings in grey. $^\\ast$Shipped. Thinking-on settings ran on 2 AMI ref meetings only.",
                   "& & & \\multicolumn{4}{c}{AMI ref} & \\multicolumn{2}{c}{AMI SDM} & \\multicolumn{1}{c}{\\tr{Chinese}{中文}} & & & & & \\\\\\cmidrule(lr){4-7}\\cmidrule(lr){8-9}\\cmidrule(lr){10-10}",
                   "Model & Think & $n$ & Recall & Glance & Unsup. & Nodes & Recall & Unsup. & Unsup. & Stray & Lag p90 & tok/s & VRAM GB & Fail"),
          headline("主要结果（无评委）。AMI ref：人工转写，测试会议（$n$ 场）；AMI SDM：Alcyo 自己的识别，12 场测试会议；"
                   "中文：Alcyo 识别的 AliMeeting 与 AISHELL-4 各 2 场。召回与速读：金标准决定与行动被覆盖的百分比（词面）；"
                   "无据：要点在转写中找不到词面依据的百分比；串语：语言不对的节点百分比（AMI / 中文）；"
                   "延迟：AMI ref 上落后语音秒数的 p90（各会议中位数）；失败：失败或被截断的请求 / 全部请求。"
                   "灰色为按会议 bootstrap 的 95\\% 区间。$^\\ast$发布模型。开启思考的设置只在 2 场 AMI ref 会议上运行。",
                   "& & & \\multicolumn{4}{c}{AMI ref} & \\multicolumn{2}{c}{AMI SDM} & \\multicolumn{1}{c}{中文} & & & & & \\\\\\cmidrule(lr){4-7}\\cmidrule(lr){8-9}\\cmidrule(lr){10-10}",
                   "模型 & 思考 & $n$ & 召回 & 速读 & 无据 & 节点 & 召回 & 无据 & 无据 & 串语 & 延迟 p90 & tok/s & 显存 GB & 失败"))
    # ---- paired differences against the shipped model (appendix), and thinking on minus off on the same meetings
    pr = rows(gen / "paired.csv")
    def prow(i):
        cells = []
        for s_, meas in (("ami-reference", "recall"), ("ami-reference", "unsup"), ("ami-heard-sdm", "recall"), ("ami-heard-sdm", "unsup"),
                         ("alimeeting-heard", "unsup"), ("aishell4-heard", "unsup")):
            r = next((x for x in pr if x["id"] == i and x["set"] == s_ and x["measure"] == meas), None)
            if not r or fnum(r["diff"]) is None:
                cells.append(r"\na")
                continue
            d, lo, hi = fnum(r["diff"]) * 100, fnum(r["lo"]) * 100, fnum(r["hi"]) * 100
            mark = r"\textbf{" if (lo > 0 or hi < 0) else "{"
            cells.append(f"{mark}{d:+.1f}}}\\,\\ci{{{lo:+.1f}}}{{{hi:+.1f}}}")
        return f"{head[i]['label']} & {'on' if head[i]['think'] == 'on' else 'off'} & " + " & ".join(cells) + r" \\"
    pbody = "\n".join(prow(i) for i in off_sorted + on_sorted if i != "qwen3-4b-2507")
    def ptab(cap, hdr):
        return ("\\begin{table*}[h]\\centering\\scriptsize\\setlength{\\tabcolsep}{4pt}\\caption{" + cap + "}\\label{tab:paired}\n"
                "\\begin{tabular}{@{}lcrrrrrr@{}}\\toprule\n" + hdr + "\\\\\\midrule\n" + pbody + "\n\\bottomrule\\end{tabular}\\end{table*}\n")
    ptables = ptab("Each setting minus the shipped model, in percentage points, over the meetings both ran (paired bootstrap, 95\\%). Bold: the interval excludes zero. "
                   "Recall: higher is better; unsupported: lower is better.",
                   "Model & Think & Recall ref & Unsup. ref & Recall SDM & Unsup. SDM & Unsup. AliMeeting & Unsup. AISHELL-4") if pbody else ""
    ptables_zh = ptab("各设置减去发布模型（百分点），只在两者都运行过的会议上配对 bootstrap（95\\%）。粗体：区间不含 0。召回越高越好；无据越低越好。",
                      "模型 & 思考 & 召回 ref & 无据 ref & 召回 SDM & 无据 SDM & 无据 AliMeeting & 无据 AISHELL-4") if pbody else ""
    # thinking on minus off, same weights, same meetings
    think_rows = []
    for a, b in THINK_PAIRS:
        if a in allj and b in allj and "ami-reference" in sets(a) and "ami-reference" in sets(b):
            pa, pb = sets(a)["ami-reference"], sets(b)["ami-reference"]
            common = sorted(set(pa) & set(pb))
            pa_c = {k: pa[k] for k in common}
            dr = sb.paired(pb, pa_c, "recall_hits", "gold_items")
            du = sb.paired(pb, pa_c, "unsupported", "support_counted")
            lag = lambda per: statistics.median([per[k].get("lag_p90_s") for k in common if per[k].get("lag_p90_s") is not None] or [float("nan")])
            ms = lambda per: sum(per[k]["model_s"] for k in common)
            # with two meetings a bootstrap interval says little: the table gives each meeting's difference instead
            per_m = lambda n, d: [pb[k][n] / pb[k][d] - pa[k][n] / pa[k][d] if pa[k][d] and pb[k][d] else None for k in common]
            dr = (dr[0], per_m("recall_hits", "gold_items"))
            du = (du[0], per_m("unsupported", "support_counted"))
            think_rows.append((a, b, len(common), dr, du, lag(pa), lag(pb), ms(pa), ms(pb)))
    def trow(t):
        a, b, n, dr, du, la, lb, ma, mb = t
        f = lambda d: r"\na" if d[0] is None else f"{d[0] * 100:+.1f}\\,{{\\color{{muted}}\\scriptsize(" + "; ".join("--" if x is None else f"{x * 100:+.0f}" for x in d[1]) + ")}"
        name = SHORT.get(a, a) if head[a]["label"] == head[b]["label"] else SHORT.get(a, a).replace("-I", "").replace("-2507", "") + " I/T"
        return f"{name} & {n} & {f(dr)} & {f(du)} & {la:.1f} $\\to$ {lb:.1f} & {mb / max(ma, 1e-9):.1f}$\\times$ \\\\"
    tbody = "\n".join(trow(t) for t in think_rows)
    def ttab(cap, hdr):
        return ("\\begin{table}[h]\\centering\\scriptsize\\setlength{\\tabcolsep}{3pt}\\caption{" + cap + "}\\label{tab:think}\n"
                "\\begin{tabular}{@{}lrrrrr@{}}\\toprule\n" + hdr + "\\\\\\midrule\n" + tbody + "\n\\bottomrule\\end{tabular}\\end{table}\n")
    write("table-think",
          ttab("Thinking on minus off, same weights (or the Instruct/Thinking pair of one release), on the AMI ref meetings both ran: recall and unsupported in points "
               "(pooled over the meetings; in grey each meeting's own difference, IS1009a; TS3003a), lag p90 in seconds (median over meetings), model time ratio. I/T: the Instruct release against the Thinking release.",
               "Off / on & $n$ & $\\Delta$Recall & $\\Delta$Unsup. & Lag p90 (s) & Time") if tbody else "",
          ttab("思考开减去思考关（同一权重，或同一发布的 Instruct/Thinking 两版），只在两者都运行过的 AMI ref 会议上：召回与无据为百分点（按会议合并；灰色为每场会议各自的差值，依次为 IS1009a、TS3003a），"
               "延迟为 p90 秒数（各会议中位数），以及模型耗时之比。I/T：Instruct 版对 Thinking 版。",
               "关 / 开 & $n$ & $\\Delta$召回 & $\\Delta$无据 & 延迟 p90 (s) & 耗时") if tbody else "")
    # ---- Tidy table and performance table (appendix)
    td = rows(gen / "tidy.csv")
    SETNAME = {"ami-reference": "AMI ref", "ami-heard-sdm": "AMI SDM", "alimeeting-heard": "AliMeeting", "aishell4-heard": "AISHELL-4"}
    def tdrows(i):
        out = []
        for s_ in ("ami-reference", "ami-heard-sdm", "alimeeting-heard", "aishell4-heard"):
            t = next((x for x in td if x["id"] == i and x["set"] == s_), None)
            if not t:
                continue
            q = "recall" if s_.startswith("ami") else "stray"
            ts = fnum(t.get("tidy_s_p50"))
            out.append(" & ".join([head[i]["label"] if not out else "", ("on" if head[i]["think"] == "on" else "off") if not out else "", SETNAME[s_],
                                   f"{fnum(t['nodes_before']):.0f}$\\to${fnum(t['nodes_rule']):.0f}$\\to${fnum(t['nodes_after']):.0f}",
                                   f"{pct(t.get(q + '_before'))}$\\to${pct(t.get(q + '_after'))}" + ("" if q == "recall" else r"$^\dagger$"),
                                   f"{pct(t.get('unsup_before'))}$\\to${pct(t.get('unsup_after'))}",
                                   f"{t['applied']}/{t['meetings']}", f"{t['failed']}", r"\na" if ts is None else f"{ts:.0f}"]) + r" \\")
        return out
    tdbody = "\n".join("\n".join(tdrows(i)) for i in off_sorted + on_sorted if any(x["id"] == i for x in td))
    def tdtab(cap, hdr):
        return ("\\begin{table*}[h]\\centering\\scriptsize\\setlength{\\tabcolsep}{4pt}\\caption{" + cap + "}\\label{tab:tidy}\n"
                "\\begin{tabular}{@{}lclllllrr@{}}\\toprule\n" + hdr + "\\\\\\midrule\n" + tdbody + "\n\\bottomrule\\end{tabular}\\end{table*}\n")
    tdtables = tdtab("Tidy on each finished board: nodes (median over meetings) before $\\to$ rule pass $\\to$ local arrangement; recall, or $^\\dagger$stray language on the Chinese sets, "
                     "and the unsupported share, \\% before $\\to$ after; meetings where the model's arrangement applied; failed Tidy runs (the rule pass's board is kept); median seconds of the arrangement.",
                     "Model & Think & Set & Nodes & Recall / stray & Unsup. & Applied & Failed & s") if tdbody else ""
    tdtables_zh = tdtab("对每块完成的白板做 Tidy：节点数（各会议中位数）整理前 $\\to$ 规则整理 $\\to$ 本地排列；召回（中文集为 $^\\dagger$串语）与无据比例，整理前 $\\to$ 后的百分比；模型排列生效的会议数；Tidy 失败次数（保留规则整理的白板）；排列耗时中位数（秒）。",
                        "模型 & 思考 & 数据集 & 节点 & 召回 / 串语 & 无据 & 生效 & 失败 & 秒") if tdbody else ""
    pf = {r["id"]: r for r in rows(gen / "perf.csv")}
    def pfrow(i):
        r, h = pf.get(i, {}), head[i]
        g = lambda k, d=0, sc=1: r"\na" if fnum(r.get(k)) is None else f"{fnum(r.get(k)) * sc:.{d}f}"
        lag = lambda k: r"\na" if fnum(h.get(k)) is None else f"{fnum(h.get(k)):.1f}"
        return " & ".join([h["label"], "on" if h["think"] == "on" else "off", g("vram_mib", 2, 1 / 1024), g("load_s", 1),
                           g("prompt_tps"), g("gen_tps"), g("req_ms_p50", 2, 1e-3), g("req_ms_p90", 2, 1e-3), g("gen_tokens_mean", 0), g("thought_tokens_mean", 0),
                           lag("ami_reference_lag_p50"), lag("ami_reference_lag_p90"),
                           r"\na" if fnum(h.get("ami_reference_rtf")) is None else f"{fnum(h['ami_reference_rtf']):.2f}"]) + r" \\"
    pfbody = "\n".join(pfrow(i) for i in off_sorted + on_sorted)
    def pftab(cap, hdr):
        return ("\\begin{table*}[h]\\centering\\scriptsize\\setlength{\\tabcolsep}{3pt}\\caption{" + cap + "}\\label{tab:perf}\n"
                "\\begin{tabular}{@{}lcrrrrrrrrrrr@{}}\\toprule\n" + hdr + "\\\\\\midrule\n" + pfbody + "\n\\bottomrule\\end{tabular}\\end{table*}\n")
    pftables = pftab("Speed and memory on the RTX 3060 Laptop (6\\,GB), llama.cpp's own timings over every board request: peak VRAM of the server process, load time, "
                     "prompt and generation tokens/s, request time p50/p90, reply and thought tokens per request, lag behind speech p50/p90 on AMI ref "
                     "(median over meetings), and model time per second of meeting (AMI ref).",
                     "Model & Think & VRAM GB & Load s & Prompt t/s & Gen t/s & Req p50 s & p90 s & Tok/req & Thought & Lag p50 & p90 & Time/s") if pfbody else ""
    pftables_zh = pftab("RTX 3060 Laptop（6\\,GB）上的速度与内存，取 llama.cpp 对每个白板请求的计时：服务进程显存峰值、加载时间、提示与生成 token/s、"
                        "请求耗时 p50/p90、每请求回复与思考 token、AMI ref 上落后语音的 p50/p90（各会议中位数），以及每秒会议所需模型时间（AMI ref）。",
                        "模型 & 思考 & 显存 GB & 加载 s & 提示 t/s & 生成 t/s & 请求 p50 s & p90 s & 每请求 tok & 思考 tok & 延迟 p50 & p90 & 时间/秒") if pfbody else ""
    write("fulltables", (ptables + pftables + tdtables) or r"\pending", (ptables_zh + pftables_zh + tdtables_zh) or r"\pending")
    # ---- result paragraphs: the numbers, stated plainly
    S = "qwen3-4b-2507"
    if S not in head or fnum(head[S].get("ami_reference_recall")) is None:
        return
    h0 = head[S]
    sig = lambda i, s_, meas: next(((fnum(x["diff"]), fnum(x["lo"]), fnum(x["hi"])) for x in pr if x["id"] == i and x["set"] == s_ and x["measure"] == meas), None)
    better = [i for i in off if i != S and (d := sig(i, "ami-reference", "recall")) and d[1] is not None and d[1] > 0]
    worse = [i for i in off if i != S and (d := sig(i, "ami-reference", "recall")) and d[2] is not None and d[2] < 0]
    same = [i for i in off if i != S and i not in better and i not in worse and sig(i, "ami-reference", "recall")]
    names = lambda xs: ", ".join(head[i]["label"] for i in xs) or None
    en = (f"On the AMI manual transcripts the shipped Qwen3-4B-Instruct-2507 covers {pct(h0.get('ami_reference_recall'))}\\% of the gold decisions and actions "
          f"(95\\% interval {pct(h0.get('ami_reference_recall_lo'))}--{pct(h0.get('ami_reference_recall_hi'))}), {pct(h0.get('ami_reference_glance'))}\\% within the first two minutes of reading, "
          f"with {pct(h0.get('ami_reference_unsup'))}\\% of its points lexically unsupported (Table~\\ref{{tab:headline}}). "
          f"On its own recognition of the same meetings (SDM) recall is {pct(h0.get('ami_heard_sdm_recall'))}\\%. ")
    zh = (f"在 AMI 人工转写上，发布的 Qwen3-4B-Instruct-2507 覆盖了 {pct(h0.get('ami_reference_recall'))}\\% 的金标准决定与行动"
          f"（95\\% 区间 {pct(h0.get('ami_reference_recall_lo'))}--{pct(h0.get('ami_reference_recall_hi'))}），其中 {pct(h0.get('ami_reference_glance'))}\\% 在前两分钟的阅读范围内，"
          f"{pct(h0.get('ami_reference_unsup'))}\\% 的要点在词面上找不到依据（表~\\ref{{tab:headline}}）。"
          f"在同一批会议的自家识别结果（SDM）上，召回为 {pct(h0.get('ami_heard_sdm_recall'))}\\%。")
    n_off = len([i for i in off if i != S])
    if n_off:
        en += (f"Against it, paired over the same meetings (Table~\\ref{{tab:paired}}), of the {n_off} other thinking-off settings "
               + (f"{names(better)} recall{'s' if len(better) == 1 else ''} more, " if better else "none recalls clearly more, ")
               + (f"{names(worse)} recall{'s' if len(worse) == 1 else ''} less, " if worse else "none recalls clearly less, ")
               + (f"and the rest ({names(same)}) are within the interval of no difference." if same else "and none is within the interval of no difference."))
        zh += (f"与其在相同会议上配对比较（表~\\ref{{tab:paired}}），其余 {n_off} 个关闭思考的设置中，"
               + (f"召回明显更高的是 {names(better)}；" if better else "没有召回明显更高的；")
               + (f"明显更低的是 {names(worse)}；" if worse else "没有明显更低的；")
               + (f"其余（{names(same)}）的差异区间包含 0。" if same else "没有差异区间包含 0 的。"))
    write("res-ami", en + "\n", zh + "\n")
    L = lambda i: head[i]["label"] if i in head else next(x[1] for x in SETTINGS if x[0] == i)
    # Pareto: thinking-off settings that no other is both faster than and better than (AMI ref recall, model time).
    pts = {i: (fnum(head[i].get("ami_reference_rtf")), fnum(head[i].get("ami_reference_recall"))) for i in off}
    pts = {i: v for i, v in pts.items() if None not in v}
    front = [i for i, (x, y) in pts.items() if not any((x2 <= x and y2 >= y) and (x2, y2) != (x, y) for j, (x2, y2) in pts.items() if j != i)]
    front.sort(key=lambda i: pts[i][0])
    slow = [i for i, (x, y) in pts.items() if x > 1]
    if pts:
        en = (f"Fig.~\\ref{{fig:pareto}} sets recall against model time per second of meeting. "
              f"Model time ranges from {min(v[0] for v in pts.values()):.2f} to {max(v[0] for v in pts.values()):.2f} seconds per second of speech. "
              f"No other thinking-off setting is both faster and higher in recall than {', '.join(L(i) for i in front)}. "
              + (f"{', '.join(L(i) for i in slow)} need{'s' if len(slow) == 1 else ''} more model time than the meeting lasts, so on this GPU they fall further behind as the meeting goes on. " if slow else "Every thinking-off setting needs less model time than the meeting lasts. ")
              + "Fig.~\\ref{fig:size} sets recall against file size.")
        zh = (f"图~\\ref{{fig:pareto}} 给出召回与每秒会议所需模型时间的关系。模型时间在每秒语音 {min(v[0] for v in pts.values()):.2f} 到 {max(v[0] for v in pts.values()):.2f} 秒之间。"
              f"没有其他关闭思考的设置能在速度与召回上同时胜过 {'、'.join(L(i) for i in front)}。"
              + (f"{'、'.join(L(i) for i in slow)} 所需模型时间超过会议本身，因此在这块 GPU 上会越落越远。" if slow else "所有关闭思考的设置所需模型时间都少于会议时长。")
              + "图~\\ref{fig:size} 给出召回与文件大小的关系。")
        write("res-pareto", en + "\n", zh + "\n")
    # Thinking.
    if think_rows:
        ratios = [t[8] / max(t[7], 1e-9) for t in think_rows]
        write("thinkcost", f"\\def\\thinkcost{{{min(ratios):.0f}--{max(ratios):.0f}$\\times$}}\n", f"\\def\\thinkcost{{{min(ratios):.0f}--{max(ratios):.0f}}}\n")
        lags = [(t[5], t[6]) for t in think_rows]
        dr = [t[3][0] * 100 for t in think_rows if t[3][0] is not None]
        sig_r = [t for t in think_rows if t[3][1] and all(x is not None and x < 0 for x in t[3][1])]
        up_r = [t for t in think_rows if t[3][1] and all(x is not None and x > 0 for x in t[3][1])]
        en = (f"With thinking on, a meeting took {min(ratios):.1f} to {max(ratios):.1f} times the model time of the same weights with thinking off "
              f"(Table~\\ref{{tab:think}}), and the p90 lag behind speech went from {min(a for a, _ in lags):.1f}--{max(a for a, _ in lags):.1f}\\,s to {min(b for _, b in lags):.1f}--{max(b for _, b in lags):.1f}\\,s. "
              f"Recall changed by {min(dr):+.1f} to {max(dr):+.1f} points on the two meetings; "
              + (f"recall fell on both meetings for {', '.join(SHORT.get(t[1], t[1]) for t in sig_r)}" if sig_r else "no setting lost recall on both meetings")
              + (f" and rose on both for {', '.join(SHORT.get(t[1], t[1]) for t in up_r)}" if up_r else "")
              + ". Two meetings cannot show a quality difference of a few points either way; what they do show is the cost.")
        zh = (f"开启思考后，一场会议所需模型时间是同一权重关闭思考时的 {min(ratios):.1f} 到 {max(ratios):.1f} 倍（表~\\ref{{tab:think}}），"
              f"落后语音的 p90 从 {min(a for a, _ in lags):.1f}--{max(a for a, _ in lags):.1f}\\,s 变为 {min(b for _, b in lags):.1f}--{max(b for _, b in lags):.1f}\\,s。"
              f"两场会议上召回变化 {min(dr):+.1f} 到 {max(dr):+.1f} 个百分点；"
              + (f"{'、'.join(SHORT.get(t[1], t[1]) for t in sig_r)} 在两场会议上召回都下降" if sig_r else "没有设置在两场会议上召回都下降")
              + (f"，{'、'.join(SHORT.get(t[1], t[1]) for t in up_r)} 在两场上都上升" if up_r else "")
              + "。两场会议无法显示几个百分点的质量差异；它们能显示的是成本。")
        for k, (ne, nz) in THINK_NOTES.items():
            if k in head:
                en += " " + ne; zh += nz
        write("res-think", en + "\n", zh + "\n")
    # Chinese meetings.
    zrows = []
    for i in off:
        ss = sets(i)
        zh_sets = [ss[k] for k in ("alimeeting-heard", "aishell4-heard") if k in ss]
        if zh_sets:
            zrows.append((i, pooled(zh_sets, "unsupported", "support_counted"), pooled(zh_sets, "stray", "nodes"),
                          statistics.median([r["nodes"] for per in zh_sets for r in per.values()]),
                          sum(r["errors"] for per in zh_sets for r in per.values())))
    if zrows:
        us = sorted(zrows, key=lambda r: r[1] if r[1] is not None else 9)
        stray_bad = [r for r in zrows if (r[2] or 0) > 0.02]
        en = (f"On the four Chinese meetings, heard by Alcyo, the share of lexically unsupported points ranges from {pct(us[0][1])}\\% ({L(us[0][0])}) to {pct(us[-1][1])}\\% ({L(us[-1][0])}); "
              f"the shipped model is at {pct(next((r[1] for r in zrows if r[0] == S), None))}\\%. "
              + (f"More than 2\\% of nodes are in the wrong language (a Latin word the meeting never had) for {', '.join(L(r[0]) for r in stray_bad)}. " if stray_bad else "No setting writes more than 2\\% of nodes in the wrong language. ")
              + f"Median board size is {min(r[3] for r in zrows):.0f} to {max(r[3] for r in zrows):.0f} nodes. Per-set values are in Appendix~\\ref{{app:tables}}.")
        zh = (f"在 Alcyo 识别的四场中文会议上，词面无据要点的比例从 {pct(us[0][1])}\\%（{L(us[0][0])}）到 {pct(us[-1][1])}\\%（{L(us[-1][0])}）；"
              f"发布模型为 {pct(next((r[1] for r in zrows if r[0] == S), None))}\\%。"
              + (f"{'、'.join(L(r[0]) for r in stray_bad)} 有超过 2\\% 的节点语言不对（会上没有出现过的拉丁字母单词）。" if stray_bad else "没有设置有超过 2\\% 的节点语言不对。")
              + f"白板大小的中位数为 {min(r[3] for r in zrows):.0f} 到 {max(r[3] for r in zrows):.0f} 个节点。分集数值见附录~\\ref{{app:tables}}。")
        write("res-zh", en + "\n", zh + "\n")
    # Tidy.
    if td:
        amit = [t for t in td if t["set"] == "ami-reference" and t["id"] in head and head[t["id"]]["think"] == "off"]
        fails_t = sum(int(t["failed"]) for t in td)
        runs_t = sum(int(t["meetings"]) for t in td)
        if amit:
            shrink = [1 - fnum(t["nodes_after"]) / max(1, fnum(t["nodes_before"])) for t in amit]
            drec = [(fnum(t.get("recall_after")) or 0) - (fnum(t.get("recall_before")) or 0) for t in amit]
            dun = [(fnum(t.get("unsup_after")) or 0) - (fnum(t.get("unsup_before")) or 0) for t in amit]
            en = (f"Tidy (rule pass, then the local arrangement by the same model) ran on every finished board: {runs_t} runs, {fails_t} of them failed and kept the rule pass's board (Table~\\ref{{tab:tidy}}). "
                  f"On AMI ref it changed the median board size by {-max(shrink) * 100:+.0f}\\% to {-min(shrink) * 100:+.0f}\\%, recall by {min(drec) * 100:+.1f} to {max(drec) * 100:+.1f} points and the unsupported share by {min(dun) * 100:+.1f} to {max(dun) * 100:+.1f} points across settings.")
            zh = (f"Tidy（规则整理，再由同一模型做本地排列）在每块完成的白板上都运行了：共 {runs_t} 次，其中 {fails_t} 次失败并保留规则整理的结果（表~\\ref{{tab:tidy}}）。"
                  f"在 AMI ref 上，各设置的白板节点数中位数变化 {-max(shrink) * 100:+.0f}\\% 到 {-min(shrink) * 100:+.0f}\\%，召回变化 {min(drec) * 100:+.1f} 到 {max(drec) * 100:+.1f} 个百分点，无据比例变化 {min(dun) * 100:+.1f} 到 {max(dun) * 100:+.1f} 个百分点。")
            write("res-tidy", en + "\n", zh + "\n")
    # Reliability.
    rel = [(i, fails(i), reqs(i)) for i in ids if reqs(i)]
    if rel:
        bad = [r for r in rel if r[1] / max(1, r[2]) > 0.01]
        tot_f, tot_r = sum(r[1] for r in rel), sum(r[2] for r in rel)
        en = (f"Over {tot_r:,} board requests, {tot_f} failed after the agent's retries or were cut off at \\texttt{{max\\_tokens}}. "
              + (f"More than 1\\% of requests failed for {', '.join(f'{L(i)} ({f}/{n})' for i, f, n in bad)}." if bad else "No setting failed on more than 1\\% of its requests.")
              + " A failed request leaves the board as it was; the lines are not drawn." + "".join(" " + CAPPED_TEXT.get(c, CAPPED_TEXT["*"])[0].replace("@", L(c)) for c in CAPPED))
        zh = (f"在 {tot_r:,} 个白板请求中，有 {tot_f} 个在智能体重试后仍失败或因 \\texttt{{max\\_tokens}} 被截断。"
              + (f"失败超过 1\\% 的设置：{'、'.join(f'{L(i)}（{f}/{n}）' for i, f, n in bad)}。" if bad else "没有设置的失败超过其请求的 1\\%。")
              + "失败的请求不改变白板，那几句话不会被画上。" + "".join(CAPPED_TEXT.get(c, CAPPED_TEXT["*"])[1].replace("@", L(c)) for c in CAPPED))
        write("res-rel", en.replace(f"{tot_r:,}", f"{tot_r:,}".replace(",", "\\,")) + "\n", zh.replace(f"{tot_r:,}", f"{tot_r:,}".replace(",", "\\,")) + "\n")
    # Speed and memory.
    pfr = [(i, fnum(pf.get(i, {}).get("vram_mib")), fnum(pf.get(i, {}).get("gen_tps")), fnum(head[i]["file_gb"])) for i in ids]
    pfr = [r for r in pfr if r[1] is not None and r[2] is not None]
    if pfr:
        en = (f"On the RTX 3060 Laptop every setting fit in its 6\\,GB: the server's peak was {min(r[1] for r in pfr) / 1024:.2f} to {max(r[1] for r in pfr) / 1024:.2f}\\,GB "
              f"(Table~\\ref{{tab:perf}}), and generation ran at {min(r[2] for r in pfr):.0f} to {max(r[2] for r in pfr):.0f} tokens/s.")
        zh = (f"在 RTX 3060 Laptop 上所有设置都放得进 6\\,GB：服务进程显存峰值为 {min(r[1] for r in pfr) / 1024:.2f} 到 {max(r[1] for r in pfr) / 1024:.2f}\\,GB（表~\\ref{{tab:perf}}），"
              f"生成速度为每秒 {min(r[2] for r in pfr):.0f} 到 {max(r[2] for r in pfr):.0f} 个 token。")
        write("res-perf", en + "\n", zh + "\n")


if __name__ == "__main__":
    main()
