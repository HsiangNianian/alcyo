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
    cases = {f.name: sha(f) for f in sorted((runs / "cases").glob("*.json"))}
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
        out = [r for r in (rowsf(sid) for sid in order) if r is not None]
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


if __name__ == "__main__":
    main()
