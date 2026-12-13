"""A second look at the board items the judge did not find supported: a fair summary, wrong, or invented?

    python3 -I eval/bench/reclass.py prepare <judged.json> <cases.json> <requests.jsonl>
    alcyo-tools ask <requests.jsonl> <replies.jsonl> --saved --workers 4
    python3 -I eval/bench/reclass.py score <judged.json> <replies.jsonl> <out.json>

judge.py's "unsupported" and "partial" include notes a careful note-taker would rightly write: a conclusion
drawn from what was said, a heading that sums a stretch up. Each board item (not summary points) the judge
marked so is asked again, with the transcript, as exactly one of:

- fair summary: a generalisation or conclusion a careful note-taker would draw from what was said;
- wrong: contradicts the transcript, or has the wrong owner, decision, number or name;
- invented: nothing in the meeting supports it.

The real error rate is wrong plus invented, over all board items the judge looked at ("structure" excluded).
"""

import json
import re
import sys
from pathlib import Path

SYSTEM = """You check notes taken on a whiteboard during a meeting against the meeting's transcript (lines with ids like [L120], speaker letter and time).
Each item below was flagged as not plainly stated in the transcript. Classify each into exactly one class:
- "fair": a fair summary: a generalisation, heading or conclusion a careful note-taker would draw from what was said (different words are fine, merging several remarks is fine).
- "wrong": it contradicts the transcript, or has the wrong owner, decision, number or name, or states as decided what was only proposed.
- "invented": nothing in the meeting supports it.
Judge only against this transcript. Cite up to 3 line ids.
Reply with JSON only: {"classes": [{"id": "n7", "class": "fair|wrong|invented", "lines": ["L120"], "why": "<= 20 words"}]}"""


def load_judge():
    import importlib.util

    spec = importlib.util.spec_from_file_location("bench_judge", Path(__file__).with_name("judge.py"))
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


def prepare(judged_path: str, cases_path: str, out: str) -> None:
    judge = load_judge()
    judged = json.loads(Path(judged_path).read_text())
    cases = {c["id"]: c for c in json.loads(Path(cases_path).read_text())}
    if "heard" in next(iter(cases.values())).get("name", ""):
        cases = {c["id"]: c for c in json.loads(Path(cases_path).with_name("ami-reference.json").read_text())}
    reqs = []
    for mid, m in judged["meetings"].items():
        flagged = [s for s in m["support"] if s["id"].startswith("n") and s["verdict"] in ("unsupported", "partial")]
        for k in range(0, len(flagged), 10):
            listed = "\n".join(f"[{s['id']}] {s['label']}" + (f"   (under: {s['under']})" if s.get("under") else "") for s in flagged[k:k + 10])
            reqs.append({"id": f"{mid}/{k // 10}", "json": True, "max_tokens": 32000, "messages": [
                {"role": "system", "content": SYSTEM},
                {"role": "user", "content": f"TRANSCRIPT\n{judge.transcript(cases[mid])}\n\nITEMS\n{listed}"}]})
    with open(out, "w") as f:
        for r in reqs:
            f.write(json.dumps(r, ensure_ascii=False) + "\n")
    print(f"{len(reqs)} requests")


def score(judged_path: str, replies_path: str, out: str) -> None:
    judged = json.loads(Path(judged_path).read_text())
    got = {}
    for line in Path(replies_path).read_text().splitlines():
        r = json.loads(line)
        if "reply" in r:
            m = re.search(r"\{.*\}", r["reply"], re.S)
            if m:
                for c in json.loads(m.group(0))["classes"]:
                    got[(r["id"].split("/")[0], c["id"])] = c
    counts = {"fair": 0, "wrong": 0, "invented": 0, "unclassified": 0}
    examples = {"fair": [], "wrong": [], "invented": []}
    nodes = 0
    for mid, m in judged["meetings"].items():
        for s in m["support"]:
            if not s["id"].startswith("n") or s["verdict"] == "structure":
                continue
            nodes += 1
            if s["verdict"] in ("unsupported", "partial"):
                c = got.get((mid, s["id"]))
                cls = c["class"] if c and c.get("class") in examples else "unclassified"
                counts[cls] += 1
                if cls in examples:
                    examples[cls].append({"meeting": mid, "id": s["id"], "label": s["label"], "under": s.get("under", ""), "first": s["verdict"], "why": c.get("why", "")})
    share = {k: v / nodes for k, v in counts.items()}
    res = {"nodes": nodes, "counts": counts, "share of all nodes": share, "real error rate (wrong + invented)": share["wrong"] + share["invented"], "examples": examples}
    Path(out).write_text(json.dumps(res, indent=1, ensure_ascii=False))
    print(json.dumps({k: v for k, v in res.items() if k != "examples"}, indent=1))


if __name__ == "__main__":
    a = sys.argv[1:]
    if a[:1] == ["prepare"] and len(a) == 4:
        prepare(*a[1:])
    elif a[:1] == ["score"] and len(a) == 4:
        score(*a[1:])
    else:
        sys.exit(__doc__)
