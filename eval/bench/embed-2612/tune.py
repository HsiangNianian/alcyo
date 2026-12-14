"""Thresholds from the AMI dev split only (dev-log: context by meaning on, the guard logging without acting).

    python3 -I eval/bench/embed-2612/tune.py <dev-log dir> [etidy json]

Prints, from the guard's log, each new point's nearest neighbour in its topic by EmbeddingGemma cosine, in bins, with
examples from each bin to read; the nodes each request added (for the cap); and, given an embedding-tidy run on the
dev boards, the board model's answers by cosine bin. The thresholds were chosen by reading these (README.md).
"""

import json
import sys
from collections import Counter
from pathlib import Path

d = Path(sys.argv[1])
rows = json.loads((d / "ami-dev6.json").read_text())
events, added = [], []
for r in rows:
    prev = 0
    for t in r["turns_log"]:
        added.append(t["nodes"] - prev)
        prev = t["nodes"]
        for e in (t.get("semantic") or {}).get("events", []):
            if "cos" in e:
                events.append({**e, "meeting": r["id"]})
bins = [0.0, 0.7, 0.8, 0.85, 0.88, 0.9, 0.92, 0.94, 0.96, 0.98, 1.01]
print(f"{len(events)} new points with a neighbour in their topic")
for lo, hi in zip(bins, bins[1:]):
    b = [e for e in events if lo <= e["cos"] < hi]
    print(f"\n[{lo:.2f}, {hi:.2f}): {len(b)}  topics {sum(1 for e in b if not e.get('topic'))}  negation/number differ {sum(1 for e in b if e['action'].startswith('kept-n'))}")
    for e in b[:: max(1, len(b) // 8)][:8]:
        print(f"   {e['cos']:.3f} {e['action']:<14} NEW «{e['new']}»  NEAR «{e['near']}»")
c = Counter(added)
print("\nnodes added per request:", sorted(c.items()))
n = len(added)
for k in (4, 5, 6, 8, 10):
    print(f"  requests adding more than {k}: {sum(v for a, v in c.items() if a > k)} of {n}")
if len(sys.argv) > 2:
    asked = [a for r in json.loads(Path(sys.argv[2]).read_text()) for a in (r.get("embed_tidy") or {}).get("asked", [])]
    for kind in ("pair", "orphan"):
        print(f"\n{kind}s asked: {sum(1 for a in asked if a['kind'] == kind)}")
        for lo, hi in zip(bins, bins[1:]):
            b = [a for a in asked if a["kind"] == kind and lo <= a["cos"] < hi]
            if b:
                print(f" [{lo:.2f},{hi:.2f}) {dict(Counter(a['answer'] for a in b))}")
                for a in b[:6]:
                    print(f"   {a['cos']:.3f} {a['answer']:<9} {a['action']:<14} «{a['a']}» | «{a['b']}»")
