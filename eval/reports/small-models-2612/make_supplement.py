"""The supplement: what the board model was actually sent, from the request bodies relay.py logged.

    python3 -I make_supplement.py <runs dir> <setting> [<set>...]

For each case set (default: every set the setting ran) the setting's logged request bodies are cut into meetings
and each request's new lines (the text after "New line:" / "新的一句：", speaker letters as sent) are kept in
order. The board model's input differs between models only in the board and earlier lines (each model drew its
own board); the new lines are the same for every model, which make_supplement checks against every other
setting's bodies and records in the manifest.

Writes, under <runs dir>/supplement/: <set>/<meeting>.txt (one request per line: request number, tab, the new
lines as sent), prompts/*.txt (the
system prompts, worked examples, a grammar per language, the Tidy prompts, each once, named by SHA-256), and
records every file's SHA-256 in manifest.json under "supplement". Then writes supplement-content.tex here, which
supplement.tex inputs.
"""

import gzip
import hashlib
import json
import re
import sys
from datetime import datetime
from pathlib import Path

HERE = Path(__file__).resolve().parent
SETS = {"ami-reference": ("AMI, manual transcript (ref)", "AMI，人工转写（ref）"), "ami-heard-sdm": ("AMI, heard by Alcyo (SDM)", "AMI，Alcyo 识别（SDM）"),
        "alimeeting-heard": ("AliMeeting, heard by Alcyo", "AliMeeting，Alcyo 识别"), "aishell4-heard": ("AISHELL-4, heard by Alcyo", "AISHELL-4，Alcyo 识别")}
NEW = re.compile(r"(?:New line: |新的一句：)(.*)\Z", re.S)


def phases(run_log: Path):
    out = []
    for line in run_log.read_text().splitlines():
        m = re.match(r"(\S+) (board|tidy) (\S+)$", line) or re.match(r"(\S+) (done|start)()", line)
        if m:
            out.append((datetime.fromisoformat(m.group(1)).timestamp(), m.group(2), m.group(3)))
    return sorted(out)


def bodies(folder: Path):
    """Every logged body (no "sent_as" copies), with the phase and set it was sent in."""
    marks = phases(folder / "run.log")
    out = []
    files = sorted([*folder.glob("requests-*.bodies.jsonl"), *folder.glob("requests-*.bodies.jsonl.gz")])
    for f in files:
        text = gzip.decompress(f.read_bytes()).decode() if f.suffix == ".gz" else f.read_text()
        for line in text.splitlines():
            e = json.loads(line)
            if "body" not in e:
                continue
            cur = ("", "")
            for t, ph, s in marks:
                if t <= e["t"] + 1e-3:
                    cur = (ph, s)
            e["phase"], e["set"] = cur
            out.append(e)
    return out


def new_lines(body: dict) -> str | None:
    msgs = body.get("messages") or []
    if not msgs or not body.get("grammar"):
        return None
    m = NEW.search(msgs[-1].get("content") or "")
    return m.group(1) if m else None


def by_meeting(reqs: list[dict], rows: list[dict]) -> dict[str, list[tuple[str, dict]]]:
    """The set's turn requests cut into meetings, in agent-eval's order. A meeting starts at a request with no
    board yet whose new line begins as the meeting's first turn does; retries (the same body again) count once."""
    turns = [r for r in reqs if new_lines(r["body"]) is not None]
    # agent-eval's first request checks the model is there ("大家好。" on an empty board); it belongs to no meeting.
    if turns and new_lines(turns[0]["body"]) == "大家好。":
        turns = turns[1:]
    out: dict[str, list] = {r["id"]: [] for r in rows}
    k, last = -1, None
    for r in turns:
        text = new_lines(r["body"])
        content = r["body"]["messages"][-1]["content"]
        # a new meeting starts on an empty board (its earlier lines may already hold fillers that were not sent as turns)
        fresh = "Board:\n(empty)" in content or "白板：\n（空）" in content
        if fresh and k + 1 < len(rows):
            first = next((t["line"] for t in rows[k + 1].get("turns_log", []) if t.get("line")), "")
            if first and first[:12] in text:
                k += 1
                last = None
        if k < 0:
            raise SystemExit(f"a request before the first meeting: {text[:80]}")
        if r["sha256"] == last:
            continue
        last = r["sha256"]
        out[rows[k]["id"]].append((text, r))
    return out


def tex_escape(s: str) -> str:
    rep = {"\\": r"\textbackslash{}", "{": r"\{", "}": r"\}", "$": r"\$", "&": r"\&", "#": r"\#", "%": r"\%", "_": r"\_",
           "^": r"\^{}", "~": r"\~{}"}
    return "".join(rep.get(c, c) for c in s)


def sha(text: str) -> str:
    return hashlib.sha256(text.encode()).hexdigest()


def main() -> None:
    a = sys.argv[1:]
    if len(a) < 2:
        sys.exit(__doc__)
    runs, setting = Path(a[0]).expanduser(), a[1]
    folder = runs / setting
    sup = runs / "supplement"
    sup.mkdir(exist_ok=True)
    sets = a[2:] or [s for s in SETS if (folder / f"{s}.json").exists()]
    allb = bodies(folder)
    files: dict[str, str] = {}
    prompts: dict[str, tuple[str, str]] = {}

    def keep(kind: str, text: str):
        if not text:
            return
        h = sha(text)
        if h not in prompts:
            prompts[h] = (kind, text)
            p = sup / "prompts" / f"{kind}-{h[:12]}.txt"
            p.parent.mkdir(exist_ok=True)
            p.write_text(text)
            files[str(p.relative_to(runs))] = h

    tex = []
    params = None
    for s in sets:
        rows = json.loads((folder / f"{s}.json").read_text())
        cases = {c["id"]: c for c in json.loads((runs / "cases" / f"{s}.json").read_text())}
        reqs = [r for r in allb if r["set"] == s and r["phase"] == "board"]
        meetings = by_meeting(reqs, rows)
        # The prompt parts, once each.
        for r in reqs:
            b = r["body"]
            if new_lines(b) is None:
                continue
            msgs = b["messages"]
            keep("system", msgs[0]["content"])
            keep("examples", "\n\n".join(f"[{m['role']}]\n{m['content']}" for m in msgs[1:-1]))
            params = params or {k: v for k, v in b.items() if k not in ("messages", "grammar")}
        first = next((r for r in reqs if new_lines(r["body"]) is not None and new_lines(r["body"]) != "大家好。"), None)
        if first:
            keep(f"grammar-{s}", first["body"]["grammar"])
            keep(f"user-message-{s}", first["body"]["messages"][-1]["content"])
        for r in allb:
            if r["set"] == s and r["phase"] == "tidy" and r["body"].get("messages"):
                keep("tidy-system", r["body"]["messages"][0]["content"])
                keep(f"tidy-grammar-{s}", r["body"].get("grammar") or "")
                break
        en, zh = SETS[s]
        tex.append(f"\\dataset{{{en}}}{{{zh}}}")
        for mid, items in meetings.items():
            lines = []
            out = sup / s / f"{mid}.txt"
            out.parent.mkdir(parents=True, exist_ok=True)
            txt = []
            for i, (text, r) in enumerate(items, 1):
                txt.append(f"{i}\t{text}")
                lines.append(f"\\req{{{i}}}{{{tex_escape(text)}}}")
            out.write_text("\n".join(txt) + "\n")
            files[str(out.relative_to(runs))] = sha(out.read_text())
            dur = max((c.get("end") or 0) for c in cases[mid]["turns"]) / 60
            tex.append(f"\\meeting{{{tex_escape(mid)}}}{{{len(items)}}}{{{dur:.0f}}}")
            tex.extend(lines)
    pr = ["\\promptsection"]
    for h, (kind, text) in prompts.items():
        pr.append(f"\\prompt{{{tex_escape(kind)}}}{{{h[:16]}}}")
        pr.append("\\begin{promptbox}")
        pr.append("\n".join(f"\\ind{{{len(l) - len(l.lstrip(' '))}}}{tex_escape(l.lstrip(' '))}\\par" for l in text.splitlines()))
        pr.append("\\end{promptbox}")
    pr.append(f"\\params{{{tex_escape(json.dumps(params or {}, ensure_ascii=False))}}}")
    pr.append(r"\serversettings")
    # Each model's chat template as read from its GGUF (runs/templates/), with its turn markers and thinking tags.
    pr.append(r"\templatesection")
    MARKERS = [("<|im_start|>", "ChatML"), ("<|turn>", "Gemma 4"), ("<start_of_turn>", "Gemma"), ("<|start_header_id|>", "Llama 3"),
               ("[INST]", "Mistral"), ("[SYSTEM_PROMPT]", "Mistral"), ("<|start_of_role|>", "Granite"), ("<|user|>", "Phi"), ("<|system|>", "Phi")]
    for f in sorted((runs / "templates").glob("*.json")):
        meta = json.loads(f.read_text())
        t = meta.get("tokenizer.chat_template") or ""
        fam = next((n for k, n in MARKERS if k in t), "?")
        tags = "<think> … </think>" if "<think>" in t else ("<|channel>thought … <channel|>" if "<|channel>" in t else "—")
        opens = re.search(r"assistant\\n<think>|<\|im_start\|>assistant\\n' \+ '<think>|add_generation_prompt[^%]*%\}[^{]*\{\{-? *'<\|im_start\|>assistant\\n<think>", t)
        toggle = ("enable_thinking" if "enable_thinking" in t else
                  "always on (the generation prompt opens <think>)" if opens else "none (no thinking mode)")
        files[str(f.relative_to(runs))] = sha(f.read_text())
        pr.append(f"\\template{{{tex_escape(f.stem)}}}{{{tex_escape(fam)}}}{{{tex_escape(tags)}}}{{{tex_escape(toggle)}}}{{{sha(t)[:16]}}}")
        pr.append("\\begin{promptbox}")
        pr.append("\n".join(f"\\ind{{{len(l) - len(l.lstrip(' '))}}}{tex_escape(l.lstrip(' '))}\\par" for l in t.splitlines()))
        pr.append("\\end{promptbox}")
    (HERE / "generated").mkdir(exist_ok=True)
    (HERE / "generated" / "supplement-content.tex").write_text("\n".join(pr + tex) + "\n")
    # The new lines are the same for every model: compare each other finished setting's sequence of new lines per set.
    def sequence(b_: list[dict], s_: str) -> list[str]:
        seq = []
        for r in b_:
            if r["set"] == s_ and r["phase"] == "board":
                t = new_lines(r["body"])
                if t is not None and t != "大家好。" and (not seq or seq[-1] != t):
                    seq.append(t)
        return seq
    ref_seq = {s: sequence(allb, s) for s in sets}
    same = {}
    for other in sorted(p for p in runs.iterdir() if p.is_dir() and p.name != setting and not p.name.startswith("pilot")):
        if not (other / "run.log").exists() or f"done {other.name} both" not in (other / "run.log").read_text():
            continue
        ob = bodies(other)
        same[other.name] = {s: (sequence(ob, s) == ref_seq[s]) if any(r["set"] == s for r in ob) else None for s in sets}
    mf = runs / "manifest.json"
    m = json.loads(mf.read_text()) if mf.exists() else {}
    m["supplement"] = {"source_setting": setting, "files": files, "same_new_lines": same}
    print("same new lines:", same)
    mf.write_text(json.dumps(m, indent=1, ensure_ascii=False))
    print(f"{len(files)} files, {sum(1 for l in tex if l.startswith(chr(92) + 'req'))} requests")


if __name__ == "__main__":
    main()
