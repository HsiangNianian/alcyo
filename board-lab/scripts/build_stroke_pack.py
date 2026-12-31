#!/usr/bin/env python3
"""Build compact stroke-order packs for board-lab from Alcyo's glyph assets.

Writes strictly into board-lab/frontend/public/strokes/:
  - latin.json       (ASCII, Latin, digits, symbols + hand-authored CJK/whiteboard punct)
  - hanzi.json.gz    (U+4E00..U+9FFF MakeMeAHanzi stroke medians, quantized to 0..100 int)
"""

from __future__ import annotations

import glob
import gzip
import json
import os
from pathlib import Path

LAB_ROOT = Path(__file__).resolve().parent.parent
BOARDCAST_ASSETS = Path(os.environ.get("ALCYO_ASSETS_DIR", str(LAB_ROOT.parent / "assets")))
OUT_DIR = LAB_ROOT / "frontend" / "public" / "strokes"


def clamp(v: float, lo: float = 0, hi: float = 100) -> int:
    return int(max(lo, min(hi, round(v))))


def sample_points(pts: list[list[float]], max_pts: int) -> list[list[float]]:
    if len(pts) <= max_pts:
        return pts
    idxs = [round(i * (len(pts) - 1) / (max_pts - 1)) for i in range(max_pts)]
    return [pts[i] for i in idxs]


def build_latin() -> dict[str, list[list[list[int]]]]:
    hw_path = BOARDCAST_ASSETS / "glyphs" / "handwritten.json"
    hw = json.loads(hw_path.read_text(encoding="utf-8"))
    out: dict[str, list[list[list[int]]]] = {}

    for ch, glyph in hw.items():
        if len(ch) != 1:
            continue
        strokes = glyph.get("strokes") or []
        if not strokes:
            continue
        adv = float(glyph.get("advance") or 0.6)
        if adv <= 0.05:
            adv = 0.6
        # Keep narrow punctuation (like i, l, !, .) centered reasonably inside 0..100
        eff_adv = max(adv, 0.25)
        q_strokes: list[list[list[int]]] = []
        for s in strokes:
            if not s:
                continue
            pts = sample_points(s, 6)
            qs: list[list[int]] = []
            for x, y in pts:
                # Map x across [0..eff_adv] -> [8..92], y across [0..1.15] -> [6..96]
                nx = 8.0 + (float(x) / eff_adv) * 84.0
                ny = 6.0 + (float(y) / 1.15) * 90.0
                # Gentle -0.10 top-right shear to match Alcyo Caveat cursive slant
                nx = nx + (55.0 - ny) * 0.10
                qs.append([clamp(nx, 4, 96), clamp(ny, 4, 96)])
            q_strokes.append(qs)
        if q_strokes:
            out[ch] = q_strokes

    # Hand-authored Chinese & whiteboard punctuation / symbol strokes (0..100 SVG Y-down)
    extra: dict[str, list[list[list[int]]]] = {
        "·": [[[46, 46], [54, 52]]],
        "–": [[[10, 52], [90, 52]]],
        "—": [[[6, 52], [94, 52]]],
        "−": [[[16, 52], [84, 52]]],
        "，": [[[38, 66], [46, 76], [34, 92]]],
        "。": [[[40, 68], [56, 66], [62, 78], [48, 88], [34, 78], [40, 68]]],
        "、": [[[30, 64], [54, 84]]],
        "：": [[[46, 32], [52, 38]], [[46, 68], [52, 74]]],
        "；": [[[46, 32], [52, 38]], [[50, 66], [40, 88]]],
        "？": [[[24, 28], [40, 14], [66, 16], [72, 34], [50, 50], [48, 66]], [[48, 82], [50, 88]]],
        "！": [[[50, 14], [48, 66]], [[48, 82], [50, 88]]],
        "（": [[[64, 10], [40, 36], [40, 66], [64, 92]]],
        "）": [[[36, 10], [60, 36], [60, 66], [36, 92]]],
        "「": [[[68, 12], [38, 12], [38, 68]]],
        "」": [[[62, 32], [62, 88], [32, 88]]],
        "→": [[[10, 52], [86, 52]], [[62, 32], [88, 52], [62, 72]]],
        "⇒": [[[10, 42], [74, 42]], [[10, 62], [74, 62]], [[58, 28], [88, 52], [58, 76]]],
        "×": [[[22, 28], [78, 78]], [[78, 28], [22, 78]]],
        "★": [[[50, 10], [62, 40], [92, 42], [68, 62], [76, 92], [50, 74], [24, 92], [32, 62], [8, 42], [38, 40], [50, 10]]],
        "✓": [[[16, 54], [40, 78], [86, 24]]],
        "□": [[[18, 20], [82, 20]], [[82, 20], [82, 82]], [[82, 82], [18, 82]], [[18, 82], [18, 20]]],
        "⚡": [[[60, 10], [28, 54], [54, 54], [40, 92]]],
        "@": [[[64, 40], [46, 36], [34, 50], [40, 66], [58, 62], [66, 40], [66, 68]], [[76, 76], [52, 86], [24, 78], [16, 50], [26, 22], [56, 16], [82, 28], [84, 58]]],
        "/": [[[76, 12], [24, 90]]],
        "+": [[[50, 22], [50, 82]], [[20, 52], [80, 52]]],
        "%": [[[28, 26], [34, 24], [32, 34], [26, 32], [28, 26]], [[78, 16], [22, 86]], [[68, 72], [74, 70], [72, 80], [66, 78], [68, 72]]],
        "↑": [[[50, 88], [50, 14]], [[28, 38], [50, 14], [72, 38]]],
        "↓": [[[50, 14], [50, 88]], [[28, 64], [50, 88], [72, 64]]],
        "•": [[[46, 46], [54, 54]]],
        "…": [[[18, 76], [22, 78]], [[48, 76], [52, 78]], [[78, 76], [82, 78]]],
    }
    out.update(extra)
    return out


def build_hanzi() -> dict[str, list[list[list[int]]]]:
    hanzi_dir = BOARDCAST_ASSETS / "hanzi"
    out: dict[str, list[list[list[int]]]] = {}
    for file_str in glob.glob(str(hanzi_dir / "*.json")):
        ch = os.path.splitext(os.path.basename(file_str))[0]
        if len(ch) != 1 or not (0x4E00 <= ord(ch) <= 0x9FFF):
            continue
        try:
            strokes = json.loads(Path(file_str).read_text(encoding="utf-8"))
        except Exception:
            continue
        q_strokes: list[list[list[int]]] = []
        for s in strokes:
            if not s:
                continue
            pts = sample_points(s, 5)
            qs = [[clamp(float(x) / 10.24), clamp((900.0 - float(y)) / 10.24)] for x, y in pts]
            q_strokes.append(qs)
        if q_strokes:
            out[ch] = q_strokes
    return out


def main() -> None:
    OUT_DIR.mkdir(parents=True, exist_ok=True)
    latin = build_latin()
    latin_bytes = json.dumps(latin, ensure_ascii=False, separators=(",", ":")).encode("utf-8")
    (OUT_DIR / "latin.json").write_bytes(latin_bytes)

    hanzi = build_hanzi()
    hanzi_raw = json.dumps(hanzi, ensure_ascii=False, separators=(",", ":")).encode("utf-8")
    hanzi_gz = gzip.compress(hanzi_raw, compresslevel=9)
    (OUT_DIR / "hanzi.json.gz").write_bytes(hanzi_gz)

    print(f"latin.json: {len(latin)} chars, {len(latin_bytes)/1024:.1f} KB")
    print(f"hanzi.json.gz: {len(hanzi)} chars, raw {len(hanzi_raw)/1024:.1f} KB -> gz {len(hanzi_gz)/1024:.1f} KB")


if __name__ == "__main__":
    main()
