# Alcyo website

A standalone static site, separate from the desktop app, in English with a Chinese home page at `/zh/`. The page and its styles are here;
what fills and animates them is Rust compiled to WebAssembly, in `crates/site`. [Trunk](https://trunkrs.dev) builds
both, and fetches the matching wasm-bindgen itself.

```bash
rustup target add wasm32-unknown-unknown   # or your distribution's Rust WebAssembly package
cd landing
trunk serve            # http://localhost:1430, rebuilt when landing/ or crates/site changes
trunk build --release  # → landing/dist/, with relative paths, so it opens under any subpath
```

The web demo under `/demo/` is a page of its own. To open it locally, run a second server for it; the first passes
`/demo/` on to it:

```bash
cd landing/demo
trunk serve            # on port 1431, behind http://localhost:1430/demo/
```

GitHub Pages serves this page at the root; `pages.yml` builds it on pull requests and publishes it from main.

## The page

One page about the product, then the documents. crates/site-gen renders every page at build time, so all of the
content and its metadata are in the HTML without JavaScript; the WebAssembly animates it and draws its handwritten boards.

1. **Opening** — two columns on a wide screen. On the left the headline in the display face with its red italic
   second line, one sentence, three checks (no account, no bot, audio stays on your computer), the downloads and a
   fine line ("Free under the current terms · iPad in TestFlight"). On the right **the live board**: the app's window drawing a
   six-sentence meeting with its transcript (`board.rs`); its board scales to the window's width, and the draft of
   the sentence being said sits under the board's lower edge. Behind both, the stroke field: short words in the
   languages Alcyo hears, writing themselves in stroke order (`crates/site/src/field.rs`): a few sharp words in
   front, softer ones blurred behind, clear of the text and of each other, passing behind the window. Below
   1000 px the text comes first and the window under it; on a phone its transcript shows the last two lines.
2. **Scenes** — three meetings it fits (teaching, engineering, planning), each with a still board; **languages**,
   the languages it hears beside a meeting in Chinese, English and Japanese and the still board it drew; **what it
   does**, five cards, two of them with still boards and one with the "circle, then say it" figure; **away from the
   window**, four cards with small HTML/CSS drawings (the floating board, the menu bar or tray, Picture in Picture and
   the Lock Screen); **local-first**,
   four promises; a **comparison** teaser that leads to `/compare`; **iPad**, with where the app is (in TestFlight); **downloads**, three equal cards with the visitor's system first and marked (`lib.rs` tells it
   from the browser; an iPad gets the iPad's line first instead), and a bar of what the first start fetches;
   **FAQ**; and a closing frame with a second stroke field. A comment marks where measured numbers return once they are reviewed.

The page names each still board (`<svg class="bfig" data-board="scene-teach">`, with its size and description); the
WebAssembly draws it as the page starts, with the live board's own pen (`crates/site/src/scenes.rs` and
`sketch.rs`), and `site.css` writes it in, stroke by stroke, when its card comes into view. Drawn there rather than
written into the HTML, the six boards cost the page a few kilobytes instead of about 100 KB.

Everything that moves runs only while it is on screen, and holds still under reduced motion. `?t=<seconds>` holds
the page at a moment, for screenshots.

## Files

| File | What it does |
|---|---|
| `site.css` | The look every page shares: tokens, type, buttons, navigation, footer, and the home page |
| `pages.css` | FAQ, privacy and terms |
| `zh.css` | The Chinese pages: Song headlines and a Kai red line, from subsets only they load (`scripts/site-zh-fonts.py`) |
| `demo/demo.css` | The web demo's window, in the same look |
| `crates/site-gen/pages/*.html` | Each page's content; `nav.html` and `footer.html` are shared; `zh/` holds the Chinese pages and their own nav and footer |
| `crates/site-gen/pages/figs/` | Generated markup: `scripts/site-how.py` (the two "how it works" figures, which also writes `how.js` and their block of `site.css`), `scripts/site-figures.py` (result charts, privacy), `scripts/site-sprite.py` (icons) |
| `how.js` | The "how it works" figures' play, pause, scrubbing and pointing; generated |
| `field-words.bin` | The stroke field's words, fetched after the first paint; generated |
| `public/favicon.*`, `public/apple-touch-icon.png` | The nav's pen mark, by `scripts/site-favicon.sh` |
| `crates/site-gen/src/main.rs` | The shared layout, and the constants: download addresses (`DOWNLOADS`) and the App Store listing (`APP_STORE`) |
| `crates/site/src/field.rs` | The stroke field |
| `crates/site/src/board.rs` | The live board and the small "circle, then say it" figure |
| `crates/site/src/sketch.rs` | Hand-drawn lines, boxes, arrows and loops, shared by the live board and the still boards |
| `crates/site/src/scenes.rs` | The home page's still boards; `hanzi.json` holds the hanzi and kana they write, from `scripts/site-hanzi.py` |
| `crates/site/src/pen.rs` | Text as Excalifont centerlines |

The App Store badge is Apple's own artwork, unmodified (`crates/site-gen/pages/icons/app-store-badge.svg`). Apple
allows it only for a live listing, so until the iPad app is listed the iPad section shows its status instead (in
TestFlight now); set `APP_STORE` and the section shows the badge, linked to the listing, and
the page's other mentions of the iPad follow. The board model's download size on the page and in the FAQ is the
default model's, from the app's own catalog (`crates/models`).

## Other pages

`demo/` is the web demo, built from `crates/demo`: the app's own board code replaying the sample meetings with
their recordings. `how/` is how it works: "Relay", one sentence's path through six stops, and "Score", the same
sentence against the clock, then the result charts and where each kind of data can go. `compare/` sets Alcyo beside
other meeting tools, with its sources. `faq/`, `privacy/` and `terms/` are documents styled by `pages.css`. The Rust crates listed in the
terms are generated: run `python3 scripts/site-licenses.py` after dependencies change.

Every page names its address on https://alcyo.app/ as canonical. `public/og.png` is the 1200×630 picture a shared
link shows: the opening's headline beside a slice of the stroke field.

## Fonts

The headlines are a Latin subset of Playfair Display, renamed "Alcyo Display" as its Reserved Font Name asks;
the text is DM Sans and the small labels JetBrains Mono, the Latin files from Fontsource. The board's handwriting
is an unmodified Latin subset of Excalifont (`fonts/excalifont-latin.woff2`), and the pens on the home page write
along the same strokes (`crates/site/src/excalifont.json`, written by `scripts/excalifont-strokes.py`). The stroke
field writes short words in the languages Alcyo hears: English, German, French, Spanish and Italian (the last four
through Apple's recognizer), Japanese, Korean and Chinese, about 45 : 20 : 20 : 15. `scripts/site-field-words.py`
lays them out in stroke order from the app's own handwriting data (Excalifont, KanjiVG, Xiaolai Hangul and
hanzi-writer-data) into `field-words.bin`: about 500 words, so none needs to show twice at once, each glyph stored
once, about 46 KB (39 KB compressed). All the fonts are under the SIL OFL; their licenses are
in `public/licenses/`.

## Chinese

`/zh/` is the home page in Chinese (`Lang::Zh` in site-gen), with `lang="zh-CN"` and hreflang alternates both ways.
Its live board plays a lesson-planning meeting in Chinese (`data-script="zh"`) and its still boards are the `-zh`
ones. `/zh/faq/`, `/zh/privacy/`, `/zh/terms/` and `/zh/compare/` are translations; the privacy and terms pages say at the top that the English version governs, and the terms show the English page's crate list as it is. How it works, whose figures are generated in English, and the web demo are linked in English, marked （英文）. The EN / 中文 switch at the right of the
navigation marks the page's language and rings the browser's when it is the other; it never redirects. The
headlines are Noto Serif CJK SC Black and the red line LXGW WenKai, each a subset of the characters the Chinese
headlines use, about 20 KB together; run `scripts/site-zh-fonts.py` after changing one (site-gen's test says when).
