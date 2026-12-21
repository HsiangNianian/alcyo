# /// script
# dependencies = ["fonttools[woff]==4.62.1", "pillow==12.2.0", "scikit-image==0.26.0"]
# ///
"""uv run scripts/shouji-strokes.py <yozai.ttf> [--reference <glyphs.pack>] [--all] [--jobs N] [--out <file>]

Makes "Shouji" (手记), the optional Chinese handwriting pack: centerlines of the common Chinese characters,
traced from Yozai (悠哉字体) by LXGW, a font under the SIL Open Font License. The strokes are adapted from
the font, not the font itself, and carry their own name, as the license's Reserved Font Names ask.

Getting the font: the regular weight from LXGW's releases at https://github.com/lxgw/yozai-font, or the
same file as SXP-Simon/Panache carries it at commit bcc34514ca119da023256c17ac75479182af6bda. Only that
one font file is read; the script refuses any other by its SHA-256. The same file is committed, unmodified, as
assets/fonts/hands/yozai.ttf, which the app ships to write whole characters in; Shouji stays this pack of strokes.

The output is a glyph pack in the same form as glyphs.pack (BCGLYPH1: hanzi-writer coordinates, a 1024
square with y up and the baseline at 900), by default assets/glyphs/shouji.pack. It is generated once and
committed; normal builds do not need Python, these tools or the font.

The tracing is excalifont-strokes.py's (pen.trace, then pen.tidy), at 192 pixels to the em, with each
stroke thinned to tolerance 0.0072 as xiaolai-hangul.py does. A character is left out, so that the
standard strokes still draw it, when the font maps it to a missing or shared outline, when the trace is
empty or leaves the em square, or, given --reference, when its stroke count is far from the standard one.

--reference  the standard glyph pack (lib/alcyo/glyphs.pack of an install, or one from
             `alcyo-tools pack-glyphs`), to check stroke counts against.
--all        every Chinese character the font has in U+3400..U+9FFF, not only the common ones.
--jobs N     trace in N processes (default 1). Uses about 150 MB a process.
"""
import argparse
import hashlib
import importlib.util
import os
import struct
import sys
from collections import Counter
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path

import numpy as np
from fontTools.ttLib import TTFont
from PIL import ImageFont
from skimage.measure import approximate_polygon

ROOT = Path(__file__).resolve().parents[1]
spec = importlib.util.spec_from_file_location("excalifont_strokes", Path(__file__).with_name("excalifont-strokes.py"))
pen = importlib.util.module_from_spec(spec)
sys.dont_write_bytecode = True
spec.loader.exec_module(pen)
pen.SIZE = 192

FONT_SHA256 = "25071998a0fe6a72f54c235e714986d259633e5ff670b1a2b5e264387f3316ac"
LICENSE = ROOT / "assets/licenses/handwritten-shouji-OFL.txt"
MAGIC = b"BCGLYPH1"
TOLERANCE = 0.0072
# Characters a pack missing any of is not worth shipping.
PROBE = "会议板书手记的一是不了人我在有这中大来上个们到说时要就出也年下迁頭會議書記們這說時"
# A character more strokes than this, or a stroke more points, is a bad trace.
MOST_STROKES, MOST_POINTS = 48, 96
# The em square in hanzi-writer coordinates, with a little room for a stroke's end.
LEFT, RIGHT, BOTTOM, TOP = -40, 1064, -164, 940


def common(code):
    """Simplified Chinese (GB 2312) and the frequently used Traditional characters (Big5 level 1)."""
    ch = chr(code)
    try:
        ch.encode("gb2312")
        return True
    except UnicodeEncodeError:
        pass
    try:
        b = ch.encode("big5")
    except UnicodeEncodeError:
        return False
    return len(b) == 2 and 0xA440 <= (b[0] << 8 | b[1]) <= 0xC67E


def read_pack(path):
    """Stroke counts of a BCGLYPH1 pack."""
    data = path.read_bytes()
    assert data[:8] == MAGIC, f"{path} is not a glyph pack"
    (count,) = struct.unpack_from("<I", data, 8)
    start = 12 + 8 * count
    return {code: struct.unpack_from("<H", data, start + at)[0] for code, at in struct.iter_unpack("<II", data[12:start])}


def strokes_of(face, ch):
    """A character's strokes in hanzi-writer coordinates, or why it is left out."""
    paths, _ = pen.trace(face, ch)
    if not paths:
        return None, "empty"
    # Chinese dots are written where they stand, not last as on a Latin letter.
    paths = pen.tidy(paths, False)
    out = []
    for p in paths:
        thin = approximate_polygon(np.array(p, dtype=float), tolerance=TOLERANCE)
        stroke = []
        for x, y in thin:
            q = [round(float(x) * 1024), round(900 - float(y) * 1024)]
            if not stroke or q != stroke[-1]:
                stroke.append(q)
        if len(stroke) >= 2:
            out.append(stroke)
    if not out:
        return None, "empty"
    if len(out) > MOST_STROKES or any(len(s) > MOST_POINTS for s in out):
        return None, "too many strokes"
    if any(not (LEFT <= x <= RIGHT and BOTTOM <= y <= TOP) for s in out for x, y in s):
        return None, "outside the em"
    return out, None


FACE = None


def start_worker(font):
    global FACE
    FACE = ImageFont.truetype(font, pen.SIZE)


def work(code):
    strokes, why = strokes_of(FACE, chr(code))
    return code, strokes, why


def pack(entries):
    """The bytes of a BCGLYPH1 pack, as crates/board/src/glyphs.rs writes and reads them."""
    index, data = bytearray(), bytearray()
    for code, strokes in entries:
        index += struct.pack("<II", code, len(data))
        data += struct.pack("<H", len(strokes))
        for s in strokes:
            data += struct.pack("<H", len(s))
            data += b"".join(struct.pack("<ff", x, y) for x, y in s)
    return MAGIC + struct.pack("<I", len(entries)) + bytes(index) + bytes(data)


def main():
    args = argparse.ArgumentParser(description=__doc__.split("\n\n")[1])
    args.add_argument("font", type=Path)
    args.add_argument("--reference", type=Path)
    args.add_argument("--all", action="store_true")
    args.add_argument("--jobs", type=int, default=1)
    args.add_argument("--out", type=Path, default=ROOT / "assets/glyphs/shouji.pack")
    args.add_argument("--least", type=int, default=6000, help="fewest characters a good pack has (default 6000)")
    a = args.parse_args()

    licence = LICENSE.read_text()
    assert "SIL OPEN FONT LICENSE" in licence and "LXGW" in licence and "Shouji" in licence, LICENSE
    raw = a.font.read_bytes()
    got = hashlib.sha256(raw).hexdigest()
    assert got == FONT_SHA256, f"{a.font} is not the expected Yozai Regular (SHA-256 {got})"

    font = TTFont(a.font)
    cmap = font.getBestCmap()
    empty = {name for name in font.getGlyphOrder() if name == ".notdef"}
    if "glyf" in font:
        empty |= {name for name in font.getGlyphOrder() if font["glyf"][name].numberOfContours == 0}
    wanted = sorted(c for c in cmap if 0x3400 <= c <= 0x9FFF and (a.all or common(c)))
    # Many characters on one outline is a placeholder, not their shapes.
    shared = Counter(cmap[c] for c in wanted)
    skipped = Counter()
    todo = []
    for c in wanted:
        if cmap[c] in empty:
            skipped["no outline"] += 1
        elif shared[cmap[c]] > 2:
            skipped["shared outline"] += 1
        else:
            todo.append(c)
    font.close()
    reference = read_pack(a.reference) if a.reference else None

    entries = []
    print(f"Tracing {len(todo)} characters…", flush=True)
    with ProcessPoolExecutor(max(1, a.jobs), initializer=start_worker, initargs=(str(a.font),)) as pool:
        for n, (code, strokes, why) in enumerate(pool.map(work, todo, chunksize=64), 1):
            if why is None and reference and code in reference:
                want = reference[code]
                if not (want / 2 - 1 <= len(strokes) <= want * 2 + 2):
                    why = "stroke count far from the standard"
            if why:
                skipped[why] += 1
            else:
                entries.append((code, strokes))
            if n % 1000 == 0:
                print(f"  {n}/{len(todo)}", flush=True)

    have = {chr(c) for c, _ in entries}
    missing = [ch for ch in PROBE if ch not in have]
    assert not missing, f"Common characters left out: {''.join(missing)}"
    assert len(entries) >= a.least, f"Only {len(entries)} characters; at least {a.least} expected"

    data = pack(entries)
    # Read it back as the app does.
    (count,) = struct.unpack_from("<I", data, 8)
    assert data[:8] == MAGIC and count == len(entries)
    codes = [code for code, _ in struct.iter_unpack("<II", data[12 : 12 + 8 * count])]
    assert codes == sorted(set(codes))
    a.out.parent.mkdir(parents=True, exist_ok=True)
    temp = a.out.with_name(a.out.name + ".part")
    temp.write_bytes(data)
    temp.replace(a.out)

    print(f"Wrote {a.out} ({len(data)} bytes, SHA-256 {hashlib.sha256(data).hexdigest()})")
    print(f"{len(entries)} of {len(wanted)} characters ({len(entries) / max(1, len(wanted)):.1%}); left to the standard strokes:")
    for why, n in sorted(skipped.items()):
        print(f"  {why}: {n}")
    if reference:
        print(f"{len(have & {chr(c) for c in reference})} of them are in the standard pack too.")
    print(f"License: {LICENSE.relative_to(ROOT)}")


if __name__ == "__main__":
    main()
