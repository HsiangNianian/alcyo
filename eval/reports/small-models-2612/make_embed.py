"""The embedding study's tables and status line for both papers, from generated/embed-all.json (eval/bench/embed-2612/analyse.py).

    python3 -I make_embed.py [<generated dir>]

Writes generated/embed-main, embed-paired, embed-tidy and embed-cost (.en.tex / .zh.tex) and generated/embed-status
(the status line while the study runs). Numbers only; the reading of them is text/embed.<lang>.tex.
"""

import importlib.util
import json
import sys
from datetime import datetime
from pathlib import Path

HERE = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location("smallbench", HERE.parents[1] / "bench" / "smallbench.py")
sb = importlib.util.module_from_spec(spec)
spec.loader.exec_module(sb)

GEN = Path(sys.argv[1]) if len(sys.argv) > 1 else HERE / "generated"
RUNS = Path.home() / ".cache/alcyo-bench/runs/embed-2612"
STUDY = ["B", "C", "D", "E", "D'"]
FOLDER = {"B": "B", "C": "C", "D": "D", "E": "E", "D'": "Dp"}
ZH = ("alimeeting-heard", "aishell4-heard")
NAME = {"A": (r"Qwen3.5-4B (A)", r"Qwen3.5-4B（A）"), "B": (r"\quad + context by meaning (B)", r"\quad + 语义上下文（B）"),
        "C": (r"\quad + dedupe guard (C)", r"\quad + 去重守卫（C）"), "D": (r"\quad + both (D)", r"\quad + 两者（D）"),
        "A'": (r"Qwen3-4B-2507$^\ast$ (A$'$)", r"Qwen3-4B-2507$^\ast$（A$'$）"), "D'": (r"\quad + both (D$'$)", r"\quad + 两者（D$'$）")}


def write(name, en, zh):
    (GEN / f"{name}.en.tex").write_text(en)
    (GEN / f"{name}.zh.tex").write_text(zh)


def p(v, d=1):
    return r"\na" if v is None else f"{v * 100:.{d}f}"


def pci(t, d=1):
    v, lo, hi = t[:3]
    return r"\na" if v is None else f"{v * 100:.{d}f}\\,\\ci{{{lo * 100:.{d}f}}}{{{hi * 100:.{d}f}}}"


def dci(t, d=1):
    v, lo, hi = t[:3]
    if v is None:
        return r"\na"
    s = lambda x: f"{x * 100:+.{d}f}".replace("-", "$-$")
    return f"{s(v)}\\,\\ci{{{s(lo)}}}{{{s(hi)}}}"


def f(v, d=1):
    return r"\na" if v is None else f"{v:.{d}f}"


def rows(res, sets):
    return [r for s in sets for r in res["sets"].get(s, {}).values()]


def per(res, sets):
    return {f"{s}/{m}": r for s in sets for m, r in res["sets"].get(s, {}).items()}


def status(done: list[str]) -> None:
    now = datetime.now().strftime("%Y-%m-%d %H:%M")
    capped = [k for k in STUDY if k not in done and (RUNS / FOLDER[k] / "run.log").exists() and "capped" in (RUNS / FOLDER[k] / "run.log").read_text()]
    n = len(done) + len(capped)
    if n < len(STUDY):
        write("embed-status", f"\\def\\statusline{{Embedding study (Section~\\ref{{sec:embed}}): {n} of {len(STUDY)} settings done ({now})}}\n",
              f"\\def\\statusline{{嵌入模型研究（第~\\ref{{sec:embed}}~节）：{len(STUDY)} 个设置中已完成 {n} 个（{now}）}}\n")
    else:
        write("embed-status", "\\def\\statusline{}\n", "\\def\\statusline{}\n")


def main() -> None:
    allp = GEN / "embed-all.json"
    ev = json.loads(allp.read_text()) if allp.exists() else {}
    status([k for k in STUDY if k in ev])
    ami = ("ami-reference",)
    sdm = ("ami-heard-sdm",)
    # Main table.
    lines = []
    for k in ("A", "B", "C", "D", "A'", "D'"):
        if k not in ev:
            if k in STUDY:
                lines.append((NAME[k][0], NAME[k][1], r"\multicolumn{12}{l}{\pending}"))
            continue
        res = ev[k]
        ref, sd, zh = rows(res, ami), rows(res, sdm), rows(res, ZH)
        allr = ref + sd + zh
        cells = [pci(sb.boot(ref, "recall_hits", "gold_items")), pci(sb.boot(sd, "recall_hits", "gold_items")),
                 p(sb.boot(ref, "glance_hits", "gold_items")[0]), p(sb.boot(ref, "unsupported", "support_counted")[0]),
                 p(sb.boot(zh, "unsupported", "support_counted")[0]),
                 pci(sb.boot(ref, "dup_pairs", "n_points")), p(sb.boot(sd, "dup_pairs", "n_points")[0]), p(sb.boot(zh, "dup_pairs", "n_points")[0]),
                 f"{sum(r['empty_topics'] for r in allr)}/{sum(r['orphans'] for r in allr)}",
                 f"{sb.q([r['nodes'] for r in ref], 0.5)}",
                 f"{f(sb.q([r.get('lag_p50_s') for r in ref], 0.5))}/{f(sb.q([r.get('lag_p90_s') for r in ref], 0.5))}",
                 f"{sum(r['errors'] for r in allr)}/{res['perf']['requests']}"]
        lines.append((NAME[k][0], NAME[k][1], " & ".join(cells)))
    def table(en):
        cap = ("Embedding study on the test meetings (thinking off, the app's flags). Recall, glance: \\% of AMI's gold decisions and actions (lexical); "
               "unsup.: \\% of points lexically unsupported; near-dup.: pairs of points with cosine $\\ge 0.90$ under Qwen3-Embedding-0.6B (not the EmbeddingGemma the switches use) per 100 points; "
               "empty/orphan: topics with nothing under them / points alone at the top, all 28 meetings; nodes: median, AMI ref; lag: seconds behind speech, p50/p90, AMI ref (median over meetings); "
               "fail: failed requests / requests. 95\\% bootstrap intervals over meetings in grey. $^\\ast$Shipped."
               if en else
               "嵌入模型研究，测试会议（思考关，应用参数）。召回、速览：AMI 金标准决定与行动项的百分比（词汇匹配）；无据：词汇上无转写支持的要点百分比；"
               "近重复：在 Qwen3-Embedding-0.6B（不是开关所用的 EmbeddingGemma）下余弦 $\\ge 0.90$ 的要点对数，每 100 个要点；"
               "空/孤：下面没有内容的话题 / 独自在顶层的要点，全部 28 场会议；节点：AMI 人工转写中位数；滞后：落后于语音的秒数 p50/p90，AMI 人工转写（会议中位数）；"
               "失败：失败请求 / 请求数。灰色为会议层面的 95\\% bootstrap 区间。$^\\ast$已发布模型。")
        hdr = ("Setting & Recall & Glance & Unsup. & Recall & Unsup. & Near-dup. & Near-dup. & Near-dup. & Empty/orphan & Nodes & Lag & Fail"
               if en else "设置 & 召回 & 速览 & 无据 & 召回 & 无据 & 近重复 & 近重复 & 近重复 & 空/孤 & 节点 & 滞后 & 失败")
        # Columns: name | ref recall | ref glance | ref unsup | sdm recall | zh unsup | dup ref | dup sdm | dup zh | empty/orphan | nodes | lag | fail
        body = []
        for en_name, zh_name, cells in lines:
            name = en_name if en else zh_name
            if cells.startswith(r"\multicolumn"):
                body.append(f"{name} & {cells} \\\\")
                continue
            c = cells.split(" & ")
            body.append(" & ".join([name, c[0], c[2], c[3], c[1], c[4], c[5], c[6], c[7], c[8], c[9], c[10], c[11]]) + " \\\\")
        group = ("& \\multicolumn{3}{c}{AMI ref} & \\multicolumn{1}{c}{AMI SDM} & \\multicolumn{1}{c}{" + ("Chinese" if en else "中文") +
                 "} & \\multicolumn{3}{c}{" + ("Near-dup. /100 points" if en else "近重复 /100 要点") + "} & & & & \\\\\\cmidrule(lr){2-4}\\cmidrule(lr){5-5}\\cmidrule(lr){6-6}\\cmidrule(lr){7-9}\n")
        sub = ("& Recall & Glance & Unsup. & Recall & Unsup. & ref & SDM & zh & Empty/orph. & Nodes & Lag s & Fail" if en else
               "& 召回 & 速览 & 无据 & 召回 & 无据 & ref & SDM & 中文 & 空/孤 & 节点 & 滞后 s & 失败")
        return (f"\\begin{{table*}}[t]\\centering\\scriptsize\\setlength{{\\tabcolsep}}{{3pt}}\n\\caption{{{cap}}}\\label{{tab:embed}}\n"
                f"\\begin{{tabular}}{{@{{}}lrrrrrrrrcrcr@{{}}}}\\toprule\n{group}{sub}\\\\\\midrule\n" + "\n".join(body[:4]) +
                ("\n\\midrule\n" if len(body) > 4 else "\n") + "\n".join(body[4:]) + "\n\\bottomrule\\end{tabular}\\end{table*}\n")
    write("embed-main", table(True), table(False))
    # Paired differences against each setting's baseline.
    pl = []
    for k, base in (("B", "A"), ("C", "A"), ("D", "A"), ("D'", "A'")):
        if k not in ev or base not in ev:
            continue
        a, b = ev[k], ev[base]
        cells = [dci(sb.paired(per(a, ami), per(b, ami), "recall_hits", "gold_items")), dci(sb.paired(per(a, sdm), per(b, sdm), "recall_hits", "gold_items")),
                 dci(sb.paired(per(a, ami), per(b, ami), "glance_hits", "gold_items")),
                 dci(sb.paired(per(a, ami), per(b, ami), "dup_pairs", "n_points")), dci(sb.paired(per(a, sdm), per(b, sdm), "dup_pairs", "n_points")),
                 dci(sb.paired(per(a, ZH), per(b, ZH), "dup_pairs", "n_points"))]
        pl.append((k, base, " & ".join(cells)))
    def ptable(en):
        cap = ("Paired differences against the baseline on the same meetings (percentage points; near-dup. in pairs per 100 points), 95\\% paired bootstrap intervals in grey. An interval spanning 0 is no evidence either way."
               if en else "与基线在相同会议上的配对差（百分点；近重复为每 100 个要点的对数），灰色为 95\\% 配对 bootstrap 区间。区间跨过 0 即两边都没有证据。")
        hdr = ("Setting & vs & $\\Delta$Recall ref & $\\Delta$Recall SDM & $\\Delta$Glance ref & $\\Delta$Near-dup. ref & $\\Delta$Near-dup. SDM & $\\Delta$Near-dup. zh" if en else
               "设置 & 对照 & $\\Delta$召回 ref & $\\Delta$召回 SDM & $\\Delta$速览 ref & $\\Delta$近重复 ref & $\\Delta$近重复 SDM & $\\Delta$近重复 中文")
        body = "\n".join(f"{k.replace(chr(39), '$' + chr(39) + '$')} & {b.replace(chr(39), '$' + chr(39) + '$')} & {c} \\\\" for k, b, c in pl) or f"\\multicolumn{{8}}{{l}}{{\\pending}}\\\\"
        return (f"\\begin{{table*}}[t]\\centering\\scriptsize\\setlength{{\\tabcolsep}}{{3pt}}\n\\caption{{{cap}}}\\label{{tab:embed-paired}}\n"
                f"\\begin{{tabular}}{{@{{}}llrrrrrr@{{}}}}\\toprule\n{hdr}\\\\\\midrule\n{body}\n\\bottomrule\\end{{tabular}}\\end{{table*}}\n")
    write("embed-paired", ptable(True), ptable(False))
    # Tidy: D's boards before tidy, after the usual Tidy, after the embedding tidy (E).
    tl = []
    if "E" in ev and "D" in ev:
        e, d = ev["E"], ev["D"]
        for label_en, label_zh, sets in (("AMI ref", "AMI ref", ami), ("AMI SDM", "AMI SDM", sdm), ("Chinese", "中文", ZH)):
            er, dr = rows(e, sets), rows(d, sets)
            pool = lambda rs, num, den: (sum(r.get(num, 0) for r in rs) / max(1, sum(r.get(den, 0) for r in rs)))
            cells = [f"{sb.q([r['before_nodes'] for r in er], 0.5)}/{sb.q([r['tidy_nodes'] for r in dr], 0.5)}/{sb.q([r['nodes'] for r in er], 0.5)}",
                     f"{p(pool(er, 'before_dup_pairs', 'before_n_points'))}/{p(pool(dr, 'tidy_dup_pairs', 'tidy_n_points'))}/{p(pool(er, 'dup_pairs', 'n_points'))}",
                     (f"{p(pool(er, 'before_recall_hits', 'before_gold_items'))}/{p(pool(dr, 'tidy_recall_hits', 'tidy_gold_items'))}/{p(pool(er, 'recall_hits', 'gold_items'))}" if sets != ZH else r"\na"),
                     f"{sum(r['before_orphans'] for r in er)}/{sum(r['tidy_orphans'] for r in dr)}/{sum(r['orphans'] for r in er)}",
                     f"{sum(r['asked'] for r in er)}", f"{sum(r['answered_same'] for r in er)}", f"{sum(r['answered_opposite'] for r in er)}",
                     f"{sum(r['blocked'] for r in er)}", f"{sum(r['merged'] for r in er)}", f"{sum(r['attached'] for r in er)}", f"{sum(r['invented'] for r in er)}",
                     f"{f(sb.q([r['tidy_s'] for r in er], 0.5))}"]
            tl.append((label_en, label_zh, " & ".join(cells)))
    def ttable(en):
        cap = ("Tidy on setting D's boards: before / after the usual Tidy (rule pass + local arrangement) / after the embedding tidy (E: rule pass + per-pair questions). "
               "Nodes: median; near-dup.: pairs per 100 points (Qwen3-Embedding, $\\ge 0.90$); recall: AMI only; orphans: summed. Then E's questions: pairs and orphans asked, "
               "answered \\emph{same}, answered \\emph{opposite}, \\emph{same} but blocked by the negation/number check, merges made, orphans moved, labels not on the board before (invented), and E's seconds per board (median)."
               if en else
               "设置 D 白板上的 Tidy：整理前 / 常规 Tidy 后（规则整理 + 本地排列）/ 嵌入式 Tidy 后（E：规则整理 + 逐对提问）。节点：中位数；近重复：每 100 个要点的对数（Qwen3-Embedding，$\\ge 0.90$）；"
               "召回：仅 AMI；孤立：合计。随后是 E 的提问：提问数、回答 \\emph{same}、回答 \\emph{opposite}、回答 \\emph{same} 但被否定/数字检查拦下、实际合并、移动的孤立要点、整理前白板上没有的文字（编造），以及 E 每块白板的秒数（中位数）。")
        hdr = ("Meetings & Nodes & Near-dup. & Recall & Orphans & Asked & Same & Opp. & Blocked & Merged & Moved & Invented & s" if en else
               "会议 & 节点 & 近重复 & 召回 & 孤立 & 提问 & 相同 & 相反 & 拦下 & 合并 & 移动 & 编造 & 秒")
        body = "\n".join(f"{a if en else b} & {c} \\\\" for a, b, c in tl) or "\\multicolumn{13}{l}{\\pending}\\\\"
        return (f"\\begin{{table*}}[t]\\centering\\scriptsize\\setlength{{\\tabcolsep}}{{3pt}}\n\\caption{{{cap}}}\\label{{tab:embed-tidy}}\n"
                f"\\begin{{tabular}}{{@{{}}lcccrrrrrrrrr@{{}}}}\\toprule\n{hdr}\\\\\\midrule\n{body}\n\\bottomrule\\end{{tabular}}\\end{{table*}}\n")
    write("embed-tidy", ttable(True), ttable(False))
    # Cost of the embedding model.
    cl = []
    for k in ("B", "C", "D", "D'"):
        if k not in ev:
            continue
        r = ev[k]
        ems = [x for s in r["sets"].values() for m in s.values() for x in m.get("embed_ms", [])]
        nz = [x for x in ems if x > 0]
        allr = [m for s in r["sets"].values() for m in s.values()]
        cl.append(f"{k.replace(chr(39), '$' + chr(39) + '$')} & {len(nz)}/{len(ems)} & {f(sb.q(nz, 0.5), 0)} & {f(sb.q(nz, 0.9), 0)} & {f(r.get('embed_cpu_s'), 0)} & {f(r.get('embed_rss_peak_mb'), 0)} & "
                  f"{sum(m['dropped'] for m in allr)} & {sum(m['kept_negation'] + m['kept_number'] for m in allr)} & {sum(m['capped'] for m in allr)} \\\\")
    def ctable(en):
        cap = ("The embedding model's cost and the guard's decisions, all 28 test meetings. Requests: those that embedded anything / all requests; ms: the client's time embedding per such request (p50, p90), "
               "which the line waits for; CPU s: the embedding server's CPU time over the whole run (drawing and Tidy); RSS: its peak resident memory; dropped: points the guard took as already there; "
               "kept: points above the cosine kept because negation or numbers differ; capped: lines past 6 new nodes in a reply."
               if en else
               "嵌入模型的开销与守卫的决定，全部 28 场测试会议。请求：做了嵌入的请求 / 全部请求；毫秒：每个这样的请求客户端花在嵌入上的时间（p50、p90），这句话要等它；CPU 秒：嵌入服务在整个运行（绘制与 Tidy）中的 CPU 时间；"
               "RSS：其常驻内存峰值；丢弃：守卫认为已在白板上的要点；保留：余弦超过阈值但否定或数字不同而保留的要点；截断：一次回复超过 6 个新节点之后的命令行。")
        hdr = ("Setting & Requests & ms p50 & ms p90 & CPU s & RSS MB & Dropped & Kept & Capped" if en else "设置 & 请求 & 毫秒 p50 & 毫秒 p90 & CPU 秒 & RSS MB & 丢弃 & 保留 & 截断")
        body = "\n".join(cl) or "\\multicolumn{9}{l}{\\pending}\\\\"
        return (f"\\begin{{table}}[t]\\centering\\scriptsize\\setlength{{\\tabcolsep}}{{2.5pt}}\n\\caption{{{cap}}}\\label{{tab:embed-cost}}\n"
                f"\\begin{{tabular}}{{@{{}}lrrrrrrrr@{{}}}}\\toprule\n{hdr}\\\\\\midrule\n{body}\n\\bottomrule\\end{{tabular}}\\end{{table}}\n")
    write("embed-cost", ctable(True), ctable(False))
    print(f"embedding study: {[k for k in STUDY if k in ev]} done")


if __name__ == "__main__":
    main()
