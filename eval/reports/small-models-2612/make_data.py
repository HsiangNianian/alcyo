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
        if old.name != "boards.tex":
            old.unlink()
    subprocess.run([sys.executable, "-I", str(BENCH / "smallbench.py"), str(runs), str(gen)], check=True)
    head = {r["id"]: r for r in rows(gen / "headline.csv")}
    done = [s for s in SETTINGS if (runs / s[0] / "run.log").exists() and "done" in (runs / s[0] / "run.log").read_text()]
    now = datetime.now().strftime("%Y-%m-%d %H:%M")
    if len(done) < len(SETTINGS):
        write("status", f"\\def\\statusline{{Status: {len(done)} of {len(SETTINGS)} configurations done ({now})}}\n",
              f"\\def\\statusline{{状态：{len(SETTINGS)} 个配置中已完成 {len(done)} 个（{now}）}}\n")
    else:
        write("status", "\\def\\statusline{}\n", "\\def\\statusline{}\n")
    # Provenance table.
    lines = []
    for s in m["settings"]:
        if s["note"] == "pilot":
            continue
        lines.append(f"{s['label']} & {s['think']} & {s['params_b']} & \\texttt{{{s['repo'].replace('_', chr(92) + '_')}}} & \\texttt{{{s['revision'][:10]}}} & \\texttt{{{s['sha256'][:16]}}} & {(f"{s['file_bytes'] / 1e9:.2f}" if s['file_bytes'] else chr(92) + 'na')} \\\\")
    body = "\n".join(lines)
    tab = lambda cap, hdr: (f"\\begin{{table}}[h]\\centering\\footnotesize\\caption{{{cap}}}\\label{{tab:models}}\n\\begin{{tabular}}{{lcrlllr}}\\toprule\n{hdr}\\\\\\midrule\n{body}\n\\bottomrule\\end{{tabular}}\\end{{table}}\n")
    write("provenance",
          tab("Models and settings. All files Q4\\_K\\_M from Unsloth; SHA-256 checked after download (first 16 hex digits shown; full values in the run manifest).",
              "Model & Thinking & Params (B) & Repository & Revision & SHA-256 & GB"),
          tab("模型与设置。所有文件均为 Unsloth 的 Q4\\_K\\_M；下载后校验 SHA-256（此处列前 16 位，完整值见运行清单）。",
              "模型 & 思考 & 参数 (B) & 仓库 & 版本 & SHA-256 & GB"))
    figures(gen, head, m)
    results(gen, head, m)
    print(f"{len(done)} of {len(SETTINGS)} settings done; {len(head)} with results")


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
            w = csv.writer(f)
            w.writerow(["idx", "short", "cls"] + cols)
            for i, r in enumerate(out):
                w.writerow([i, r[0], r[1]] + [("nan" if v is None else round(v, 4)) for v in r[2:]])
    def pareto(sid):
        h = head[sid]
        y, lo, hi, x = (fnum(h.get(k)) for k in ("ami_reference_recall", "ami_reference_recall_lo", "ami_reference_recall_hi", "ami_reference_rtf"))
        if y is None or x is None:
            return None
        return (SHORT.get(sid, sid), cls(sid), x, y * 100, (y - lo) * 100, (hi - y) * 100)
    dump("fig-pareto", ["rtf", "recall", "elo", "ehi"], pareto)
    def size(sid):
        h = head[sid]
        y = fnum(h.get("ami_reference_recall"))
        return None if y is None else (SHORT.get(sid, sid), cls(sid), fnum(h["file_gb"]), y * 100, fnum(h.get("vram_mib")))
    dump("fig-size", ["gb", "recall", "vram"], size)
    def perf(sid):
        h = head[sid]
        return (SHORT.get(sid, sid), cls(sid), fnum(h.get("vram_mib")), fnum(h.get("perf_gen_tps")), fnum(h.get("perf_prompt_tps")),
                fnum(h.get("ami_reference_lag_p50")), fnum(h.get("ami_reference_lag_p90")), fnum(h.get("perf_thought_tokens_mean")))
    dump("fig-perf", ["vram", "gen_tps", "prompt_tps", "lag50", "lag90", "thought"], perf)
    # Thinking pairs: the same weights with thinking off and on.
    pairs = [(a, b) for a, b in (("qwen3.5-4b", "qwen3.5-4b-think"), ("qwen3.5-2b", "qwen3.5-2b-think"), ("gemma-4-e2b", "gemma-4-e2b-think"),
                                 ("qwen3-vl-4b-instruct", "qwen3-vl-4b-thinking"), ("qwen3-vl-2b-instruct", "qwen3-vl-2b-thinking"),
                                 ("qwen3-4b-2507", "qwen3-4b-thinking-2507")) if a in head and b in head]
    if pairs:
        with (gen / "fig-think.csv").open("w", newline="") as f:
            w = csv.writer(f)
            w.writerow(["idx", "short", "recall_off", "recall_on", "unsup_off", "unsup_on", "lag90_off", "lag90_on", "req_off", "req_on"])
            for i, (a, b) in enumerate(pairs):
                g = lambda sid, k, sc=1: (lambda v: "nan" if v is None else round(v * sc, 4))(fnum(head[sid].get(k)))
                w.writerow([i, SHORT[a].replace("-I", "").replace("-2507", ""), g(a, "ami_reference_recall", 100), g(b, "ami_reference_recall", 100),
                            g(a, "ami_reference_unsup", 100), g(b, "ami_reference_unsup", 100), g(a, "ami_reference_lag_p90"), g(b, "ami_reference_lag_p90"),
                            g(a, "perf_req_ms_p50", 0.001), g(b, "perf_req_ms_p50", 0.001)])
    tidy = rows(gen / "tidy.csv")
    if tidy:
        with (gen / "fig-tidy.csv").open("w", newline="") as f:
            w = csv.writer(f)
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
            w = csv.writer(f)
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

THINK_PAIRS = (("qwen3.5-4b", "qwen3.5-4b-think"), ("qwen3.5-2b", "qwen3.5-2b-think"), ("gemma-4-e2b", "gemma-4-e2b-think"),
               ("qwen3-vl-4b-instruct", "qwen3-vl-4b-thinking"), ("qwen3-vl-2b-instruct", "qwen3-vl-2b-thinking"),
               ("qwen3-4b-2507", "qwen3-4b-thinking-2507"))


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
            think_rows.append((a, b, len(common), dr, du, lag(pa), lag(pb), ms(pa), ms(pb)))
    def trow(t):
        a, b, n, dr, du, la, lb, ma, mb = t
        f = lambda d: r"\na" if d[0] is None else f"{d[0] * 100:+.1f}\\,\\ci{{{d[1] * 100:+.1f}}}{{{d[2] * 100:+.1f}}}"
        return f"{head[a]['label']} / {head[b]['label']} & {n} & {f(dr)} & {f(du)} & {la:.1f} $\\to$ {lb:.1f} & {mb / max(ma, 1e-9):.1f}$\\times$ \\\\"
    tbody = "\n".join(trow(t) for t in think_rows)
    def ttab(cap, hdr):
        return ("\\begin{table}[h]\\centering\\scriptsize\\setlength{\\tabcolsep}{3pt}\\caption{" + cap + "}\\label{tab:think}\n"
                "\\begin{tabular}{@{}lrrrrr@{}}\\toprule\n" + hdr + "\\\\\\midrule\n" + tbody + "\n\\bottomrule\\end{tabular}\\end{table}\n")
    write("table-think",
          ttab("Thinking on minus off, same weights (or the Instruct/Thinking pair of one release), on the AMI ref meetings both ran: recall and unsupported in points "
               "(paired bootstrap, 95\\%; with $n=2$ the intervals are close to the range of the two meetings), lag p90 in seconds (median over meetings), model time ratio.",
               "Off / on & $n$ & $\\Delta$Recall & $\\Delta$Unsup. & Lag p90 (s) & Time") if tbody else "",
          ttab("思考开减去思考关（同一权重，或同一发布的 Instruct/Thinking 两版），只在两者都运行过的 AMI ref 会议上：召回与无据为百分点（配对 bootstrap 95\\%；$n=2$ 时区间接近两场会议的取值范围），"
               "延迟为 p90 秒数（各会议中位数），以及模型耗时之比。",
               "关 / 开 & $n$ & $\\Delta$召回 & $\\Delta$无据 & 延迟 p90 (s) & 耗时") if tbody else "")
    # ---- Tidy table and performance table (appendix)
    td = rows(gen / "tidy.csv")
    def tdrow(i):
        out = []
        for s_ in ("ami-reference", "ami-heard-sdm", "alimeeting-heard", "aishell4-heard"):
            t = next((x for x in td if x["id"] == i and x["set"] == s_), None)
            if not t:
                out += [r"\na"] * 3
                continue
            out.append(f"{fnum(t['nodes_before']):.0f}$\\to${fnum(t['nodes_rule']):.0f}$\\to${fnum(t['nodes_after']):.0f}")
            if s_.startswith("ami"):
                out.append(f"{pct(t.get('recall_before'))}$\\to${pct(t.get('recall_after'))}")
            else:
                out.append(f"{pct(t.get('stray_before'))}$\\to${pct(t.get('stray_after'))}")
            out.append(f"{pct(t.get('unsup_before'))}$\\to${pct(t.get('unsup_after'))}; {t['failed']}/{t['meetings']}")
        return f"{head[i]['label']} & {'on' if head[i]['think'] == 'on' else 'off'} & " + " & ".join(out) + r" \\"
    tdbody = "\n".join(tdrow(i) for i in off_sorted + on_sorted if any(x["id"] == i for x in td))
    def tdtab(cap, hdr):
        return ("\\begin{table*}[h]\\centering\\scriptsize\\setlength{\\tabcolsep}{2.5pt}\\caption{" + cap + "}\\label{tab:tidy}\n"
                "\\begin{tabular}{@{}lc" + "lll" * 4 + "@{}}\\toprule\n" + hdr + "\\\\\\midrule\n" + tdbody + "\n\\bottomrule\\end{tabular}\\end{table*}\n")
    sethdr = "& & \\multicolumn{3}{c}{AMI ref} & \\multicolumn{3}{c}{AMI SDM} & \\multicolumn{3}{c}{AliMeeting} & \\multicolumn{3}{c}{AISHELL-4}\\\\"
    tdtables = tdtab("Tidy on each finished board: nodes (median) before $\\to$ rule pass $\\to$ local arrangement; recall (AMI) or stray language (Chinese) "
                     "and unsupported, \\% before $\\to$ after; failed Tidy runs / meetings.",
                     sethdr + "\n Model & Think & " + " & ".join(["Nodes", "Recall", "Unsup.; fail"] * 2 + ["Nodes", "Stray", "Unsup.; fail"] * 2)) if tdbody else ""
    tdtables_zh = tdtab("对每块完成的白板做 Tidy：节点数（中位数）整理前 $\\to$ 规则整理 $\\to$ 本地排列；召回（AMI）或串语（中文）与无据，整理前 $\\to$ 后的百分比；Tidy 失败次数 / 会议数。",
                        sethdr + "\n 模型 & 思考 & " + " & ".join(["节点", "召回", "无据；失败"] * 2 + ["节点", "串语", "无据；失败"] * 2)) if tdbody else ""
    pf = {r["id"]: r for r in rows(gen / "perf.csv")}
    def pfrow(i):
        r, h = pf.get(i, {}), head[i]
        g = lambda k, d=0, sc=1: r"\na" if fnum(r.get(k)) is None else f"{fnum(r.get(k)) * sc:.{d}f}"
        lag = lambda k: r"\na" if fnum(h.get(k)) is None else f"{fnum(h.get(k)):.1f}"
        return " & ".join([h["label"], "on" if h["think"] == "on" else "off", f"{fnum(h['file_gb']):.2f}", g("vram_mib", 2, 1 / 1024), g("load_s", 1),
                           g("prompt_tps"), g("gen_tps"), g("req_ms_p50", 2, 1e-3), g("req_ms_p90", 2, 1e-3), g("gen_tokens_mean", 0), g("thought_tokens_mean", 0),
                           g("thought_ms_mean", 2, 1e-3), lag("ami_reference_lag_p50"), lag("ami_reference_lag_p90"),
                           r"\na" if fnum(h.get("ami_reference_rtf")) is None else f"{fnum(h['ami_reference_rtf']):.2f}"]) + r" \\"
    pfbody = "\n".join(pfrow(i) for i in off_sorted + on_sorted)
    def pftab(cap, hdr):
        return ("\\begin{table*}[h]\\centering\\scriptsize\\setlength{\\tabcolsep}{3pt}\\caption{" + cap + "}\\label{tab:perf}\n"
                "\\begin{tabular}{@{}lcrrrrrrrrrrrrr@{}}\\toprule\n" + hdr + "\\\\\\midrule\n" + pfbody + "\n\\bottomrule\\end{tabular}\\end{table*}\n")
    pftables = pftab("Speed and memory on the RTX 3060 Laptop (6\\,GB), llama.cpp's own timings over every board request: file size, peak VRAM of the server process, load time, "
                     "prompt and generation tokens/s, request time p50/p90, reply and thought tokens per request, thought time per request, lag behind speech p50/p90 on AMI ref "
                     "(median over meetings), and model time per second of meeting (AMI ref).",
                     "Model & Think & GB & VRAM & Load s & Prompt t/s & Gen t/s & Req p50 s & p90 s & Tok/req & Thought tok & Thought s & Lag p50 & Lag p90 & Time/s") if pfbody else ""
    pftables_zh = pftab("RTX 3060 Laptop（6\\,GB）上的速度与内存，取 llama.cpp 对每个白板请求的计时：文件大小、服务进程显存峰值、加载时间、提示与生成 token/s、"
                        "请求耗时 p50/p90、每请求回复与思考 token、每请求思考耗时、AMI ref 上落后语音的 p50/p90（各会议中位数），以及每秒会议所需模型时间（AMI ref）。",
                        "模型 & 思考 & GB & 显存 & 加载 s & 提示 t/s & 生成 t/s & 请求 p50 s & p90 s & 每请求 tok & 思考 tok & 思考 s & 延迟 p50 & 延迟 p90 & 时间/秒") if pfbody else ""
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


if __name__ == "__main__":
    main()
