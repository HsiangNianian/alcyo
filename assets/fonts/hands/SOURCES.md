# Handwriting fonts

The board's four fixed built-in handwriting fonts (`crates/board/src/hands.rs`), compiled into the app with the `hands`
feature of `alcyo-board`. Each is used unmodified and read in place from `assets/fonts/hands/`. User font customization
and device font import have been removed; each script uses a single fixed built-in font.

| File | Font | Script | License | SHA-256 | Bytes |
| --- | --- | --- | --- | --- | --- |
| pingfang-changan.ttf | 平方长安体 (PingFang ChangAn) | Chinese (Hanzi) | hand-pingfang-changan-NOTICE.txt (Author free commercial grant) | 7da2c64f9e4f12a951fc8aa48a0e32e07c6cfacde54348096f1f3cdbc480404c | 4257804 |
| caveat.ttf | Caveat Regular (static TTF) | Latin, European accents, Cyrillic / Russian | hand-caveat-OFL.txt (SIL OFL 1.1) | 7af58d70e539c9195cc328617a68c9961ed804a4404b0b818989ba7c013e8776 | 297900 |
| zen-kurenaido.ttf | Zen Kurenaido Regular | Japanese (Kana always; Kanji when Japanese UI/speech is active) | hand-zen-kurenaido-OFL.txt (SIL OFL 1.1) | 58b8d930d9fc10c8a5810c085bae378dacb98d0779073ee6d53d919ee6a4f | 4303112 |
| hi-melody.ttf | Hi Melody Regular | Korean (Hangul) | hand-hi-melody-OFL.txt (SIL OFL 1.1) | 360d2c0a880918aa48328d1d9219f5390788d09a1c9353e12b471de018673ae6 | 12623412 |

## Sources

- `pingfang-changan.ttf`: 罗庄区平方造字设计中心 official free-for-all announcement (`http://www.pfzzsj.com/index4.html`, 2024-05-31; reference listing `https://www.100font.com/thread-1009.htm`). Unmodified original TTF (`PingFangChangAnTi-2.ttf`, 6,892 codepoints, 6,765 Han characters).
- `caveat.ttf`: `googlefonts/caveat` (`fonts/ttf/Caveat-Regular.ttf`, static Regular TTF), SIL OFL 1.1.
- `zen-kurenaido.ttf`: `google/fonts` (`ofl/zenkurenaido/ZenKurenaido-Regular.ttf`), SIL OFL 1.1.
- `hi-melody.ttf`: `google/fonts` (`ofl/himelody/HiMelody-Regular.ttf`), SIL OFL 1.1.
