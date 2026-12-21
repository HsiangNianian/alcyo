# Fonts and credits

**English** · [中文](fonts-and-credits.zh.md) · [Back to the README](../README.md)

## Fonts

No font needs installing to build or run the desktop app: the fonts it shows text in are built into the program ([crates/fonts](../crates/fonts)), so the interface and exported PDFs look the same everywhere, and nothing goes missing on a computer without Chinese, Japanese or Korean fonts. `alcyo --self-check` reports whether each one loads and draws its languages.

| Font | Used for | Install for development? | In the release packages | License |
| --- | --- | --- | --- | --- |
| DM Sans | Interface text | No, built into the program | Yes, inside the program | SIL OFL |
| JetBrains Mono | Numbers, times and shortcuts | No, built into the program | Yes, inside the program | SIL OFL |
| Noto Sans CJK SC (Regular, Bold) | Chinese, Japanese, Korean and Cyrillic in the interface, and the summary and transcript in PDFs | No, built into the program | Yes, inside the program | SIL OFL |
| Excalifont | Source of the English, Latin, Greek, Cyrillic and maths strokes | No, the strokes are committed | No, only the strokes | SIL OFL |
| Cascadia Code | Source of some maths strokes | No, the strokes are committed | No, only the strokes | Its included license |
| Xiaolai | Source of the Korean strokes | No, the strokes are committed | No, only the strokes | SIL OFL |
| Yozai | Source of Shouji, the optional Chinese handwriting, a pack of strokes of its own | No, the strokes are committed (the font too, below) | Shouji's strokes, built into the desktop and iPad app; the font itself as one of the hands below | SIL OFL |
| 志莽行书 (Zhi Mang Xing), Yozai, LXGW WenKai, LXGW Marker Gothic | The Chinese hands the board writes in (志莽行书 by default) | No, committed in [assets/fonts/hands](../assets/fonts/hands/SOURCES.md) | Yes, inside the desktop and iPad app, unmodified | SIL OFL |
| Kalam, Patrick Hand | The optional English hands | No, committed in [assets/fonts/hands](../assets/fonts/hands/SOURCES.md) | Yes, inside the desktop and iPad app, unmodified | SIL OFL |
| KanjiVG, Hanzi Writer data | Source of the kana and Chinese strokes | No, the strokes are committed | No, only the strokes | CC BY-SA 3.0, Arphic Public License |
| DM Sans, JetBrains Mono, Excalifont (WOFF2) | The website | No, part of the site | With the website | SIL OFL |

Noto Sans CJK SC draws every Chinese character, kana and Hangul in Simplified Chinese shapes; a character it lacks falls back to the system's fonts, in the interface and in PDFs. The licenses of the built-in fonts are copied into every package. `libfontconfig` and `libfreetype` in the [build packages](development.md#build) are for drawing text on Linux, not fonts.

## Handwriting fonts

The board can write Chinese, Japanese and Korean in a font's own shapes rather than in pen strokes. They are chosen under **East Asian scripts** in **Settings**, on the computer and the iPad. Kana and Hangul are written in the chosen font where it has them. A new install writes in 志莽行书 (Zhi Mang Xing), a running hand, and a choice made before (Standard or Shouji) is kept. Under **Letters & numbers**, Kalam or Patrick Hand changes the Latin letters and digits they have, and Cyrillic keeps the board's own strokes. Until one is chosen, the board's own letters are used.

- **How it draws**: each character is the font's outline, filled, so its strokes keep their weight and 中, 口 and 回 keep their counters. Each one appears whole as it is written; there is no stroke-by-stroke animation, and no line is drawn round or through it. The whole character tilts and moves with the hand's messiness. Layouts stay the same: Chinese takes one square, and English letters are as wide as the board's own.
- **What a font lacks**: only that character is written in Shouji's strokes, then in the standard ones. A Chinese character missing from both, in any hand, is written whole in LXGW WenKai, then Yozai; one none of these has may still be left blank.
- **Where it shows**: the screen, the meetings' pictures, PNG, PDF, SVG, the replay page, GIF and video all follow the board. Sharing sends only the shapes of the characters on the board, never a font file, its name on the device, or where it is kept.
- **Size**: the six fonts total about 50 MB, built in with the `hands` feature of alcyo-board, which only the app turns on. Only the chosen font is read, once, when it is chosen; LXGW WenKai and Yozai are read, once each, the first time a character no hand has is written.
- **Fonts from your device**: 李国夫手写体, 神韵英子楷书, 青叶手写体, 华阳手写体 and 云烟体 may not be given away with Alcyo, so they aren't in it. If you have one of the files, **Import a font from this device…** (or choosing the font) brings it in, on the computer and the iPad. Only those five exact files are accepted: the length is checked before the file is read, then its SHA-256. The copy is kept in a `hands` folder of Alcyo's settings folder, on this device only. A diagnostic report doesn't include it. A copy that is changed or damaged is shown as such and not used, and can be imported again.
- **Licenses**: each font's license is in `assets/licenses/hand-*-OFL.txt` and goes into every package with the others. The app shows the chosen font's license under the hands. Sources and digests are listed in [assets/fonts/hands/SOURCES.md](../assets/fonts/hands/SOURCES.md).

## Stroke data and other credits

- Chinese stroke data comes from [hanzi-writer-data](https://github.com/chanind/hanzi-writer-data), derived from Make Me a Hanzi and Arphic fonts under the Arphic Public License; its license is distributed with the generated data.
- Japanese kana and supplementary kanji come from [KanjiVG](https://kanjivg.tagaini.net/) by Ulrich Apel, adapted into centerlines under [CC BY-SA 3.0](../assets/licenses/kanjivg-CC-BY-SA-3.0.txt).
- Default English, accented Latin, Greek, Cyrillic and mathematical strokes are derived from Excalifont under the [SIL OFL](../assets/licenses/handwritten-OFL.txt), with additional mathematical glyphs from the bundled Cascadia Code font under its [included license](../assets/licenses/handwritten-cascadia.txt).
- Shouji (手记), the Chinese handwriting chosen under Settings › General › East Asian scripts, is centerlines adapted from [Yozai](https://github.com/lxgw/yozai-font) by LXGW (with Y.Oz), under the [SIL OFL](../assets/licenses/handwritten-shouji-OFL.txt). It has its own name, as the license's Reserved Font Names ask. [scripts/shouji-strokes.py](../scripts/shouji-strokes.py) made `assets/glyphs/shouji.pack` from the font once; Shouji stays that pack of strokes, written stroke by stroke, and the build never makes it again. The font itself, the same file, is committed too, unmodified (`assets/fonts/hands/yozai.ttf`), and ships with the app as one of the hands, for whole characters. As a font, Yozai writes kana too. Shouji, the strokes made from it, changes only the Chinese characters it has. Anything Shouji lacks, and every other script, keeps the standard strokes.
- **How the committed Shouji pack was made**, and how to check it: `uv run scripts/shouji-strokes.py <Yozai-Regular.ttf> --all --reference <glyphs.pack> --jobs 1`, with Yozai's Regular weight (SHA-256 `25071998a0fe6a72f54c235e714986d259633e5ff670b1a2b5e264387f3316ac`, which the script insists on) and, as the reference, the standard pack of a released install (`lib/alcyo/glyphs.pack`, SHA-256 `022a552ff1ad7c7856a66ad96438576bbef215ce40f4044f9ff6a6b84514d977`). The result, `assets/glyphs/shouji.pack`, holds 21,572 of the font's 21,577 characters in U+3400..U+9FFF (the other 5 fall back to the standard strokes): 9,204,608 bytes, SHA-256 `a1796176b04a0ac3535e9bbc1a43dafb114f311915cee2b24ab6f21f30173441`. `assets/fonts/hands/yozai.ttf` is that same font file (the same SHA-256). Making the pack again needs Python with the packages the script names, not the build.
- **Where Shouji's license is**: [assets/licenses/handwritten-shouji-OFL.txt](../assets/licenses/handwritten-shouji-OFL.txt) goes into every package with the other licenses: on Linux in `share/licenses/alcyo/` (installed to `/usr/share/licenses/alcyo` or under the chosen prefix), in the Mac app (Apple silicon and Intel alike) in `Alcyo.app/Contents/Resources/alcyo/licenses`, on Windows in the `licenses` folder of the install (beside `bin`), and in the iPad app's bundle. Since a file inside an app is hard to reach, and on an iPad cannot be opened at all, the app also shows the whole license: **Settings › General**, under the hands with Shouji chosen, **License of Shouji**, on the computer and on the iPad.
- Korean strokes are derived from [Xiaolai](https://github.com/lxgw/kose-font) by LXGW, itself derived from SetoFont by Nozomi Seto, under the [SIL OFL](../assets/licenses/handwritten-xiaolai-OFL.txt). They cover 11,171 syllables, every one but 썏, which the board writes in LXGW WenKai.
- Joined-up English for a messy hand comes from the Hershey script font in [hersheytext](https://github.com/techninja/hersheytextjs), under [MIT](../assets/licenses/hersheytext-MIT.txt).
- The desktop app has DM Sans, JetBrains Mono and Noto Sans CJK SC built in, all under the SIL OFL ([crates/fonts/files](../crates/fonts/files)).
- The website uses DM Sans, JetBrains Mono and an unmodified Latin subset of Excalifont, all under the SIL OFL; see [landing/public/licenses](../landing/public/licenses).
- Meeting search uses [EmbeddingGemma 300M](https://huggingface.co/google/embeddinggemma-300m) under the [Gemma Terms of Use](https://ai.google.dev/gemma/terms).
