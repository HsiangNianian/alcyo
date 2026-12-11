"""Chinese meetings (AliMeeting, AISHELL-4) as board cases for `alcyo-tools agent-eval --cases`, from what Alcyo
heard (asr-eval hear), as ami_cases.py does for AMI.

    python3 -I eval/bench/zh_cases.py <hear dir> <set name> <out.json> [<session>...]

Each sentence the app heard is a line, said by the speaker the app gave it, with its start and end. There is no
gold summary for these sets; they are measured without a judge (smallbench.py): failures, size, language,
latency, and how much of each board the reference transcript (refs.py) bears out word for word.
"""

import json
import sys
from pathlib import Path


def main() -> None:
    a = sys.argv[1:]
    if len(a) < 3:
        sys.exit(__doc__)
    hear, name, out, only = Path(a[0]).expanduser(), a[1], Path(a[2]), set(a[3:])
    cases = []
    for path in sorted(hear.glob("*.json")):
        if only and path.stem not in only:
            continue
        said = json.loads(path.read_text())
        lines = [{"speaker": s.get("speaker"), "text": s["text"], "start": s["start"], "end": s["end"]} for s in said["sentences"] if s["text"].strip()]
        cases.append({"id": path.stem, "name": f"{name} {path.stem}, heard", "turns": lines, "gold": {}})
    out.write_text(json.dumps(cases, ensure_ascii=False, indent=0))
    print(f"{name}: {len(cases)} meetings, {sum(len(c['turns']) for c in cases)} lines")


if __name__ == "__main__":
    main()
