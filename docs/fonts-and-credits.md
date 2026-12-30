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
| 平方长安体 (PingFang ChangAn) | Fixed Chinese handwriting font on the board | No, committed in [assets/fonts/hands](../assets/fonts/hands/SOURCES.md) | Yes, inside the desktop and iPad app, unmodified | Free commercial grant (author notice) |
| Caveat Regular | Fixed Latin, European accent, and Cyrillic (Russian) handwriting font | No, committed in [assets/fonts/hands](../assets/fonts/hands/SOURCES.md) | Yes, inside the desktop and iPad app, unmodified | SIL OFL 1.1 |
| Zen Kurenaido | Fixed and only Japanese handwriting font (kana always; kanji in Japanese UI/speech mode) | No, committed in [assets/fonts/hands](../assets/fonts/hands/SOURCES.md) | Yes, inside the desktop and iPad app, unmodified | SIL OFL 1.1 |
| Hi Melody | Fixed Korean Hangul handwriting font | No, committed in [assets/fonts/hands](../assets/fonts/hands/SOURCES.md) | Yes, inside the desktop and iPad app, unmodified | SIL OFL 1.1 |
| KanjiVG, Hanzi Writer data | Source of the kana and Chinese strokes | No, the strokes are committed | No, only the strokes | CC BY-SA 3.0, Arphic Public License |
| DM Sans, JetBrains Mono, Excalifont (WOFF2) | The website | No, part of the site | With the website | SIL OFL |

Noto Sans CJK SC draws every Chinese character, kana and Hangul in Simplified Chinese shapes; a character it lacks falls back to the system's fonts, in the interface and in PDFs. The licenses of the built-in fonts are copied into every package. `libfontconfig` and `libfreetype` in the [build packages](development.md#build) are for drawing text on Linux, not fonts.

## Handwriting fonts

Alcyo ships four fixed built-in handwriting fonts — there is no user font picker and no device font import:

- **Chinese (Hanzi)**: **平方长安体 (PingFang ChangAn)** (`pingfang-changan.ttf`, 罗庄区平方造字设计中心)
- **Latin & Cyrillic (English, European languages, Russian)**: **Caveat Regular** (`caveat.ttf`, static TTF, SIL OFL 1.1)
- **Japanese (kana always; kanji when UI or speech language is Japanese)**: **Zen Kurenaido** (`zen-kurenaido.ttf`, SIL OFL 1.1)
- **Korean (Hangul)**: **Hi Melody** (`hi-melody.ttf`, SIL OFL 1.1)

- **How it draws**: each character is the font's outline, filled, so its strokes keep their weight and 中, 口 and 回 keep their counters. Each one appears whole as it is written, and tilts/moves with the neat↔messy slider.
- **Fallbacks**: characters absent from the primary font fall back cleanly — Hanzi to Shouji/standard strokes and the other CJK font (`Zen Kurenaido` ↔ `平方长安体`), kana to built-in kana strokes, and Latin/Cyrillic to the built-in strokes.
- **Where it shows**: the screen, meeting pictures, PNG, PDF, SVG, the replay page, GIF and video all follow the board. Sharing sends only the shapes of characters on the board, never font files.
- **Size**: the four fonts total about 21 MB, built in with the `hands` feature of `alcyo-board`. Each font is parsed lazily once when first needed.
- **Licenses**: the three SIL OFL 1.1 texts are in `assets/licenses/hand-*-OFL.txt` and `hand-pingfang-changan-NOTICE.txt` records the official 2024-05-31 free-use grant (`http://www.pfzzsj.com/index4.html`). All ship in every package. Sources and digests are listed in [assets/fonts/hands/SOURCES.md](../assets/fonts/hands/SOURCES.md).

## Stroke data and other credits

- Chinese stroke data comes from [hanzi-writer-data](https://github.com/chanind/hanzi-writer-data), derived from Make Me a Hanzi and Arphic fonts under the Arphic Public License; its license is distributed with the generated data.
- Japanese kana and supplementary kanji come from [KanjiVG](https://kanjivg.tagaini.net/) by Ulrich Apel, adapted into centerlines under [CC BY-SA 3.0](../assets/licenses/kanjivg-CC-BY-SA-3.0.txt).
- Default English, accented Latin, Greek, Cyrillic and mathematical strokes are derived from Excalifont under the [SIL OFL](../assets/licenses/handwritten-OFL.txt), with additional mathematical glyphs from the bundled Cascadia Code font under its [included license](../assets/licenses/handwritten-cascadia.txt).
- Shouji (手记), the Chinese handwriting chosen under Settings › General › East Asian scripts, is centerlines adapted from [Yozai](https://github.com/lxgw/yozai-font) by LXGW (with Y.Oz), under the [SIL OFL](../assets/licenses/handwritten-shouji-OFL.txt). It has its own name, as the license's Reserved Font Names ask. [scripts/shouji-strokes.py](../scripts/shouji-strokes.py) made `assets/glyphs/shouji.pack` from the font once; Shouji stays that pack of strokes, written stroke by stroke, and the build never makes it again. The font itself, the same file, is committed too, unmodified (`assets/fonts/hands/yozai.ttf`), and ships with the app as one of the hands, for whole characters. As a font, Yozai also writes kana. Shouji covers Chinese characters only.
- **How the committed Shouji pack was made**, and how to check it: `uv run scripts/shouji-strokes.py <Yozai-Regular.ttf> --all --reference <glyphs.pack> --jobs 1`, with Yozai's Regular weight (SHA-256 `25071998a0fe6a72f54c235e714986d259633e5ff670b1a2b5e264387f3316ac`, which the script insists on) and, as the reference, the standard pack of a released install (`lib/alcyo/glyphs.pack`, SHA-256 `022a552ff1ad7c7856a66ad96438576bbef215ce40f4044f9ff6a6b84514d977`). The result, `assets/glyphs/shouji.pack`, holds 21,572 of the font's 21,577 characters in U+3400..U+9FFF (the other 5 fall back to the standard strokes): 9,204,608 bytes, SHA-256 `a1796176b04a0ac3535e9bbc1a43dafb114f311915cee2b24ab6f21f30173441`. `assets/fonts/hands/yozai.ttf` is that same font file (the same SHA-256). Making the pack again needs Python with the packages the script names, not the build.
- **Where Shouji's license is**: [assets/licenses/handwritten-shouji-OFL.txt](../assets/licenses/handwritten-shouji-OFL.txt) goes into every package with the other licenses: on Linux in `share/licenses/alcyo/` (installed to `/usr/share/licenses/alcyo` or under the chosen prefix), in the Mac app (Apple silicon and Intel alike) in `Alcyo.app/Contents/Resources/alcyo/licenses`, on Windows in the `licenses` folder of the install (beside `bin`), and in the iPad app's bundle. Since a file inside an app is hard to reach, and on an iPad cannot be opened at all, the app also shows the whole license: **Settings › General**, under the hands with Shouji chosen, **License of Shouji**, on the computer and on the iPad.
- Korean strokes are derived from [Xiaolai](https://github.com/lxgw/kose-font) by LXGW, itself derived from SetoFont by Nozomi Seto, under the [SIL OFL](../assets/licenses/handwritten-xiaolai-OFL.txt). They cover 11,171 syllables, every one but 썏, which the board writes in LXGW WenKai.
- Joined-up English for a messy hand comes from the Hershey script font in [hersheytext](https://github.com/techninja/hersheytextjs), under [MIT](../assets/licenses/hersheytext-MIT.txt).
- The desktop app has DM Sans, JetBrains Mono and Noto Sans CJK SC built in, all under the SIL OFL ([crates/fonts/files](../crates/fonts/files)).
- The website uses DM Sans, JetBrains Mono and an unmodified Latin subset of Excalifont, all under the SIL OFL; see [landing/public/licenses](../landing/public/licenses).
- Meeting search uses [EmbeddingGemma 300M](https://huggingface.co/google/embeddinggemma-300m) under the [Gemma Terms of Use](https://ai.google.dev/gemma/terms).
