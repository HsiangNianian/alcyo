"""The boards in the report, drawn by the app's own renderer: each setting's final board on the chosen meetings,
before Tidy (as drawn live) and after it (rule pass + the local arrangement), side by side.

    python3 -I render_boards.py <alcyo-tools> <repo root> <runs dir> <out dir> <meeting>...

For every setting in <runs dir>/manifest.json and every meeting, the board before and after Tidy go through
`alcyo-tools board-svg` (alcyo_export::ink: the layout and pen the app draws with), the SVG becomes a PNG at the
board's own pixel size (rsvg-convert), reduced to a 16-colour palette, and is cut into slices of SLICE_PX
pixels high, so a tall board runs over several pages at the same scale rather than being shrunk.
<out dir>/boards.tex gets one landscape page per slice pair, before on the left, after on the right.
"""

import json
import subprocess
import sys
import tempfile
from pathlib import Path

# The scale every board is printed at: 13.2 cm for 1,700 px, so handwriting is the same size on every page.
MM_PER_PX = 132 / 1700
# A slice is as tall as fits under the page's heading.
SLICE_PX = int(158 / MM_PER_PX)
SETS = ["ami-reference", "ami-heard-sdm", "alimeeting-heard", "aishell4-heard"]


def run(*cmd):
    subprocess.run(cmd, check=True, stdout=subprocess.DEVNULL)


def size(png: Path) -> tuple[int, int]:
    w, h = subprocess.run(["magick", "identify", "-format", "%w %h", str(png)], check=True, capture_output=True, text=True).stdout.split()
    return int(w), int(h)


def main() -> None:
    a = sys.argv[1:]
    if len(a) < 5:
        sys.exit(__doc__)
    tools, root, runs, out, meetings = a[0], a[1], Path(a[2]).expanduser(), Path(a[3]), a[4:]
    manifest = json.loads((runs / "manifest.json").read_text())
    img = out / "boards"
    img.mkdir(parents=True, exist_ok=True)
    pages = {m: [] for m in meetings}
    for st in manifest["settings"]:
        folder = runs / st["id"]
        for m in meetings:
            tidy = None
            for s in SETS:
                f = folder / f"{s}.tidy.json"
                if f.exists():
                    tidy = next((r for r in json.loads(f.read_text()) if r["id"] == m), None)
                    if tidy:
                        break
            if not tidy:
                continue
            slices = {}
            with tempfile.TemporaryDirectory(dir=Path.home() / ".cache/alcyo-smallbench-tmp/tmp") as tmp:
                t = Path(tmp)
                (t / "b.json").write_text(json.dumps([{"id": "before", "graph": tidy["before"]}, {"id": "after", "graph": tidy["graph"]}], ensure_ascii=False))
                run(tools, "board-svg", root, str(t / "b.json"), str(t))
                for side in ("before", "after"):
                    png = t / f"{side}.png"
                    run("rsvg-convert", "-f", "png", "-o", str(png), str(t / f"{side}.svg"))
                    w, h = size(png)
                    n = max(1, -(-h // SLICE_PX))
                    names = []
                    for k in range(n):
                        name = f"{m}--{st['id']}--{side}-{k + 1}.png"
                        run("magick", str(png), "-crop", f"{w}x{SLICE_PX}+0+{k * SLICE_PX}", "+repage", "-background", "#fbfbf9",
                            "-flatten", "-colors", "16", "-strip", f"PNG8:{img / name}")
                        names.append((name, w, min(SLICE_PX, h - k * SLICE_PX)))
                    slices[side] = names
            pages[m].append((st, tidy, slices))
            print(m, st["id"], {k: len(v) for k, v in slices.items()}, file=sys.stderr)
    tex = []
    for m in meetings:
        tex.append(f"\\boardmeeting{{{m}}}")
        for st, tidy, slices in pages[m]:
            n = max(len(slices["before"]), len(slices["after"]))
            for k in range(n):
                cells = []
                for side in ("before", "after"):
                    if k < len(slices[side]):
                        name, w, h = slices[side][k]
                        cells.append(f"\\boardimg{{boards/{name}}}{{{w * MM_PER_PX:.1f}mm}}")
                    else:
                        cells.append("")
                nb, na = len(tidy["before"]["nodes"]), len(tidy["graph"]["nodes"])
                note = "Tidy 失败，保留规则整理结果" if tidy.get("error") else ("模型整理未适用" if not tidy.get("model_applies") else "")
                tex.append(f"\\boardpage{{{st['label']}}}{{{'思考开' if st['think'] == 'on' else '思考关'}}}{{{m}}}{{{k + 1}}}{{{n}}}{{{nb}}}{{{na}}}{{{note}}}\\boardpair{{{cells[0]}}}{{{cells[1]}}}")
    (out / "boards.tex").write_text("\n".join(tex) + "\n")


if __name__ == "__main__":
    main()
