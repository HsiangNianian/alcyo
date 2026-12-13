"""Board measures that need no model: run failures, size, rewrites, whether rewritten labels are the ones drawn,
whether decisions, actions and stars survive rewrites, and a lexical stand-in for recall.

    python3 -I eval/bench/proxy.py <gold.json> <run.json>... [--out <out.json>]

For each agent-eval run (each a list of meetings with `graph`, `turns_log`, `errors`):

- failed requests, and per meeting the board's nodes, words and the rewrites applied;
- drawn labels: of the board's points (every node but topic titles), the share whose label is byte-identical to
  text a drawing step wrote (inside that step's ops). An extractive rewrite keeps this at 100%; a rewrite that
  writes its own wording lowers it; topic titles are left out, as a rewrite may name them;
- survival: of the lines a rewrite marked as decided, an action or starred (`Decided:`, `Action:`, `[星标]`, and
  the Chinese 结论/待办), the share whose words are still on the board at the next rewrite or at the end;
- lexical recall: of the gold decisions and actions (ami_cases.py), the share for which some board node holds at
  least half of the gold sentence's content words (lower case, three letters or more, common words left out).
  Crude, but the same for every build, and it needs no judge.
"""

import json
import re
import sys
from pathlib import Path

STOP = set("""the and for that this with from have has had will would should could about there their they them then than
into onto over under were was are been being which what when where who whom whose while also just only more most
some such very much many other another each every both either neither not nor but yet any all its it's our ours
your yours his her hers him she he you can may might must shall did does doing done make made use used using group
team meeting decided decision agreed will going said says project product""".split())


def words(text: str) -> set[str]:
    return {w for w in re.findall(r"[a-z0-9]+", text.lower()) if len(w) >= 3 and w not in STOP}


MARKED = re.compile(r"^\s*[LKQ]?\s*(Decided:|Action:|结论：|待办：)|\[星标\]")


def outline_marked(outline: str) -> list[str]:
    out = []
    for line in outline.splitlines():
        if MARKED.search(line):
            label = re.sub(r"^\s*[TLKQ]\s+", "", line)
            label = re.sub(r"^(Decided:|Action:|Proposal:|Option:|Objection:|Preference:|Fact:|结论：|待办：|建议：|备选：|异议：|倾向：|事实：)\s*", "", label)
            label = re.sub(r"\[[^\]]*\]|@\w+", "", label).strip()
            if label:
                out.append(label)
    return out


def meeting(row: dict, gold: dict | None) -> dict:
    nodes = row["graph"].get("nodes", [])
    drawn = "\n".join(t.get("ops") or "" for t in row.get("turns_log", []) if not t.get("consolidate"))
    rewrites = [t for t in row.get("turns_log", []) if t.get("consolidate")]
    points = [n for n in nodes if n.get("kind") != "topic"]
    identical = sum(1 for n in points if n["label"] and n["label"] in drawn)
    final_words = words(" ".join(n["label"] for n in nodes))
    kept, marked = 0, 0
    for i, r in enumerate(rewrites):
        later = words(rewrites[i + 1].get("outline", "")) if i + 1 < len(rewrites) else final_words
        for label in outline_marked(r.get("outline", "")):
            w = words(label)
            if not w:
                continue
            marked += 1
            kept += len(w & later) / len(w) >= 0.5
    hits, total = 0, 0
    if gold:
        node_words = [words(n["label"]) for n in nodes]
        for section in ("decisions", "actions"):
            for g in gold.get(section, []):
                w = words(g["text"])
                if not w:
                    continue
                total += 1
                hits += any(len(w & nw) / len(w) >= 0.5 for nw in node_words)
    return {"errors": row.get("errors", 0), "nodes": len(nodes), "words": sum(len(n["label"].split()) for n in nodes),
            "rewrites": len(rewrites), "points": len(points), "identical": identical,
            "marked": marked, "survived": kept, "gold": total, "lexical_hits": hits}


def main() -> None:
    a = sys.argv[1:]
    out = None
    if "--out" in a:
        i = a.index("--out")
        out = a[i + 1]
        del a[i:i + 2]
    if len(a) < 2:
        sys.exit(__doc__)
    golds = {g["meeting"]: g for g in json.loads(Path(a[0]).read_text())}
    med = lambda xs: sorted(xs)[len(xs) // 2] if xs else None
    report = {}
    for path in a[1:]:
        rows = json.loads(Path(path).read_text())
        per = {r["id"]: meeting(r, golds.get(r["id"])) for r in rows}
        s = lambda k: sum(m[k] for m in per.values())
        report[Path(path).stem] = {
            "meetings": len(per), "failed requests": s("errors"),
            "nodes (median)": med([m["nodes"] for m in per.values()]), "words (median)": med([m["words"] for m in per.values()]),
            "rewrites per meeting (median)": med([m["rewrites"] for m in per.values()]),
            "points with a drawn label": s("identical") / max(1, s("points")),
            "decided/action/starred lines surviving": (s("survived") / s("marked")) if s("marked") else None, "marked lines": s("marked"),
            "lexical recall of decisions+actions": s("lexical_hits") / max(1, s("gold")), "gold": s("gold"),
            "per meeting": per,
        }
    if out:
        Path(out).write_text(json.dumps(report, indent=1, ensure_ascii=False))
    for k, v in report.items():
        print(k, json.dumps({x: (round(y, 3) if isinstance(y, float) else y) for x, y in v.items() if x != "per meeting"}))


if __name__ == "__main__":
    main()
