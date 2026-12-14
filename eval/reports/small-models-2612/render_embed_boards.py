"""The embedding study's boards for the appendix, drawn as render_boards.py draws them (the app's renderer, one scale):
setting D's board on each chosen meeting before Tidy, after the usual Tidy (rule pass + local arrangement) and after
the embedding tidy (rule pass + setting E's same/different/opposite questions).

    python3 -I render_embed_boards.py <alcyo-tools> <repo root> <embed runs dir> <out dir> <meeting>...

<out dir>/embed-boards.tex gets, per meeting, D before and after the usual Tidy, then D before and after E's tidy,
one landscape page per slice pair (\\embedboardpage, preamble.tex).
"""

import importlib.util
import json
import sys
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location("render_boards", HERE / "render_boards.py")
rb = importlib.util.module_from_spec(spec)
spec.loader.exec_module(rb)


def main() -> None:
    a = sys.argv[1:]
    if len(a) < 5:
        sys.exit(__doc__)
    tools, root, runs, out, meetings = a[0], a[1], Path(a[2]).expanduser(), Path(a[3]), a[4:]
    img = out / "embed-boards"
    img.mkdir(parents=True, exist_ok=True)
    for old in img.glob("*.png"):
        old.unlink()
    tmpdir = tempfile.TemporaryDirectory(dir=Path.home() / ".cache/alcyo-embedbench-tmp/tmp")
    tmp = Path(tmpdir.name)
    scale = rb.HALF_MM / rb.TILE_PX
    slice_px = int(rb.SLICE_MM / scale)
    tex = []
    for m in meetings:
        variants = []
        for tag, folder, suffix in (("tidy", runs / "D", "tidy"), ("etidy", runs / "E", "etidy")):
            row = None
            for s in rb.SETS:
                f = folder / f"{s}.{suffix}.json"
                if f.exists():
                    row = next((r for r in json.loads(f.read_text()) if r["id"] == m), None)
                    if row:
                        break
            if row:
                variants.append((tag, row))
        if not variants:
            continue
        tex.append(f"\\boardmeeting{{{m.replace('_', chr(92) + '_')}}}{{{rb.ABOUT.get(m, '')}}}")
        for tag, row in variants:
            t = tmp / f"{m}--{tag}"
            t.mkdir()
            (t / "b.json").write_text(json.dumps([{"id": "before", "graph": row["before"]}, {"id": "after", "graph": row["graph"]}], ensure_ascii=False))
            rb.run(tools, "board-svg", root, str(t / "b.json"), str(t))
            slices = {}
            for side in ("before", "after"):
                rb.run("rsvg-convert", "-f", "png", "-o", str(t / f"{side}.png"), str(t / f"{side}.svg"))
                png = t / f"{side}.png"
                w, h = rb.size(png)
                n_y = max(1, -(-h // slice_px))
                step = -(-h // n_y)
                names = []
                for x0, tw in rb.cuts(png, w):
                    for y0 in range(0, h, step):
                        name = f"{m}--{tag}--{side}-{len(names) + 1}.png"
                        rb.run("magick", str(png), "-crop", f"{tw}x{step}+{x0}+{y0}", "+repage", "-background", "#fbfbf9",
                               "-flatten", "-colors", "16", "-strip", f"PNG8:{img / name}")
                        names.append((name, tw, min(step, h - y0)))
                slices[side] = names
            n = max(len(slices["before"]), len(slices["after"]))
            nb, na = len(row["before"]["nodes"]), len(row["graph"]["nodes"])
            for k in range(n):
                cells = []
                for side in ("before", "after"):
                    if k < len(slices[side]):
                        name, w, _ = slices[side][k]
                        cells.append(f"\\boardimg{{{(img / name).as_posix()}}}{{{w * scale:.1f}mm}}")
                    else:
                        cells.append("")
                tex.append(f"\\embedboardpage{{{"E" if tag == "etidy" else "T"}}}{{{m.replace('_', chr(92) + '_')}}}{{{k + 1}}}{{{n}}}{{{nb}}}{{{na}}}\\boardpair{{{cells[0]}}}{{{cells[1]}}}")
            print(m, tag, {k: len(v) for k, v in slices.items()}, file=sys.stderr)
    (out / "embed-boards.tex").write_text("\n".join(tex) + "\n")


if __name__ == "__main__":
    main()
