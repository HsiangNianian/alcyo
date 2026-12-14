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

# Every board is printed at one scale: TILE_PX pixels of board take half the landscape text width (IEEEtran A4:
# 236 mm), so handwriting is the same size on every page (capitals about 1.4 mm).
HALF_MM = 115
TILE_PX = 1760
# A slice is as tall as fits under the page's heading (landscape text height 181 mm, less the headings).
SLICE_MM = 158
# What each meeting is, for its heading.
ABOUT = {"IS1009a": r"\tr{AMI, manual transcript (English)}{AMI，人工转写（英文）}",
         "R8006_M8012": r"\tr{AliMeeting, Alcyo's own recognition (Chinese)}{AliMeeting，Alcyo 自己的识别（中文）}",
         "R8009_M8026": r"\tr{AliMeeting, Alcyo's own recognition (Chinese)}{AliMeeting，Alcyo 自己的识别（中文）}",
         "S_R003S03C01": r"\tr{AISHELL-4, Alcyo's own recognition (Chinese)}{AISHELL-4，Alcyo 自己的识别（中文）}",
         "S_R004S03C01": r"\tr{AISHELL-4, Alcyo's own recognition (Chinese)}{AISHELL-4，Alcyo 自己的识别（中文）}"}
SETS = ["ami-reference", "ami-heard-sdm", "alimeeting-heard", "aishell4-heard"]


def run(*cmd):
    subprocess.run(cmd, check=True, stdout=subprocess.DEVNULL)


def cuts(png: Path, w: int) -> list[tuple[int, int]]:
    """Vertical strips at most TILE_PX wide, each cut where the board is emptiest (between topic columns)."""
    ink = subprocess.run(["magick", str(png), "-colorspace", "gray", "-negate", "-scale", f"{w}x1!", "-depth", "8", "gray:-"],
                         check=True, capture_output=True).stdout
    out, x0 = [], 0
    while w - x0 > TILE_PX:
        lo, hi = x0 + TILE_PX * 3 // 5, x0 + TILE_PX
        # the middle of the widest empty gutter: ink summed over 40 px around x, the least wins, then the rightmost
        x1 = min(range(lo, hi), key=lambda x: (sum(ink[max(0, x - 20):x + 20]), -x))
        out.append((x0, x1 - x0))
        x0 = x1
    # A last strip that is a sliver or nearly empty (the board's right margin) is left out rather than given a page.
    if not out or (w - x0 >= TILE_PX // 10 and sum(ink[x0:]) > 0.005 * sum(ink)):
        out.append((x0, w - x0))
    return out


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
    tmpdir = tempfile.TemporaryDirectory(dir=Path.home() / ".cache/alcyo-smallbench-tmp/tmp")
    tmp = Path(tmpdir.name)
    for old in img.glob("*.png"):
        old.unlink()
    finished = lambda sid: (runs / sid / "run.log").exists() and f"done {sid} both" in (runs / sid / "run.log").read_text()
    for st in [x for x in manifest["settings"] if x.get("note") != "pilot" and finished(x["id"])]:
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
            t = tmp / f"{m}--{st['id']}"
            t.mkdir()
            (t / "b.json").write_text(json.dumps([{"id": "before", "graph": tidy["before"]}, {"id": "after", "graph": tidy["graph"]}], ensure_ascii=False))
            run(tools, "board-svg", root, str(t / "b.json"), str(t))
            for side in ("before", "after"):
                run("rsvg-convert", "-f", "png", "-o", str(t / f"{side}.png"), str(t / f"{side}.svg"))
            pages[m].append((st, tidy, t))
    # One scale for every board: TILE_PX pixels fill half the landscape page. A board wider than that is cut into
    # vertical strips of TILE_PX (the renderer lays topics out in columns), each strip into slices of the page's height,
    # and read strip by strip, top to bottom.
    scale = {m: HALF_MM / TILE_PX for m in meetings}
    for m in meetings:
        for i, (st, tidy, t) in enumerate(pages[m]):
            slice_px = int(SLICE_MM / scale[m])
            slices = {}
            for side in ("before", "after"):
                png = t / f"{side}.png"
                w, h = size(png)
                names = []
                n_y = max(1, -(-h // slice_px))
                step = -(-h // n_y)  # equal slices, so no page holds only a sliver
                for x0, tw in cuts(png, w):
                    for y0 in range(0, h, step):
                        name = f"{m}--{st['id']}--{side}-{len(names) + 1}.png"
                        run("magick", str(png), "-crop", f"{tw}x{step}+{x0}+{y0}", "+repage", "-background", "#fbfbf9",
                            "-flatten", "-colors", "16", "-strip", f"PNG8:{img / name}")
                        names.append((name, tw, min(step, h - y0)))
                slices[side] = names
            pages[m][i] = (st, tidy, slices)
            print(m, st["id"], {k: len(v) for k, v in slices.items()}, file=sys.stderr)
    tex = []
    for m in meetings:
        tex.append(f"\\boardmeeting{{{m.replace('_', chr(92) + '_')}}}{{{ABOUT.get(m, '')}}}")
        for st, tidy, slices in pages[m]:
            n = max(len(slices["before"]), len(slices["after"]))
            for k in range(n):
                cells = []
                for side in ("before", "after"):
                    if k < len(slices[side]):
                        name, w, h = slices[side][k]
                        cells.append(f"\\boardimg{{{(img / name).as_posix()}}}{{{w * scale[m]:.1f}mm}}")
                    else:
                        cells.append("")
                nb, na = len(tidy["before"]["nodes"]), len(tidy["graph"]["nodes"])
                note = (r"\tr{Tidy failed; the rule pass is kept}{Tidy 失败，保留规则整理结果}" if tidy.get("error")
                        else r"\tr{the model's arrangement did not apply}{模型排列未生效}" if not tidy.get("model_applies") else "")
                think = r"\tr{on}{开}" if st["think"] == "on" else r"\tr{off}{关}"
                tex.append(f"\\boardpage{{{st['label']}}}{{{think}}}{{{m.replace('_', chr(92) + '_')}}}{{{k + 1}}}{{{n}}}{{{nb}}}{{{na}}}{{{note}}}\\boardpair{{{cells[0]}}}{{{cells[1]}}}")
    (out / "boards.tex").write_text("\n".join(tex) + "\n")


if __name__ == "__main__":
    main()
