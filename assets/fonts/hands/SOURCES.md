# Handwriting fonts

The fonts the board can write in (crates/board/src/hands.rs), built into the app with the `hands` feature of
alcyo-board. Each is the original file, unmodified, under the SIL Open Font License 1.1; its license is in
`assets/licenses/` and ships with every package. The app reads each one's character outlines as they are, only when
that font is chosen. Nothing made from them is stored.

| File | Font | License | SHA-256 | Bytes |
| --- | --- | --- | --- | --- |
| zhimangxing.ttf | 志莽行书 (Zhi Mang Xing), Copyright 2018 The Zhi Mang Xing Project Authors, https://github.com/googlefonts/zhimangxing | hand-zhimangxing-OFL.txt | 644e0cae9b40f0b10ab729a01bd32032e3973bac22be3dccae01bf6ae7fde969 | 4063532 |
| yozai.ttf | 悠哉手写体 (Yozai), Copyright 2020, 2024 LXGW and 2021 Y.Oz, https://github.com/lxgw/yozai-font | hand-yozai-OFL.txt | 25071998a0fe6a72f54c235e714986d259633e5ff670b1a2b5e264387f3316ac | 15605374 |
| lxgw-wenkai.ttf | 霞鹜文楷 (LXGW WenKai), Copyright 2021-2026 LXGW, https://github.com/lxgw/LxgwWenKai | hand-lxgw-wenkai-OFL.txt | 39ad71264b588165b469e35e6afb162a378dacd1f95348160240ba9038ac3009 | 25575676 |
| lxgw-marker-gothic.ttf | 霞鹜漫黑 (LXGW Marker Gothic), Copyright 2021-2026 The LXGW Marker Gothic Project Authors, https://github.com/lxgw/LxgwMarkerGothic | hand-lxgw-marker-gothic-OFL.txt | 9a1e46379442856b9fc64de1d9bd4120903780990e28d99fd6415cadee78a47d | 3179616 |
| kalam.ttf | Kalam Regular, Copyright (c) 2014 Indian Type Foundry | hand-kalam-OFL.txt | 57cecb63d4608019371954274ae1d8c397764debd5b19d4a33c1efa4dc923c0b | 427360 |
| patrick-hand.ttf | Patrick Hand Regular, Copyright (c) 2010-2012 Patrick Wagesreiter | hand-patrick-hand-OFL.txt | 0f173b3e6cb6d1af25babf7f0057c5ac4ee11f9992b0469bb817e967ef4ad0fc | 214772 |

These files match the fonts in Panache’s [East Asian](https://github.com/SXP-Simon/Panache/tree/bcc34514ca119da023256c17ac75479182af6bda/assets/font_assets) and
[Latin](https://github.com/SXP-Simon/Panache/tree/bcc34514ca119da023256c17ac75479182af6bda/assets/latin_fonts) directories byte for byte. Panache carries each as its
upstream release, and the digests above were checked on copying.

Five more fonts in Panache (李国夫手写体, 神韵英子楷书, 青叶手写体, 华阳手写体, 云烟体) are not under a license that
lets them be given away with the app. None of them, and nothing made from them, is in this repository. Someone who
has one can bring it into the app on their own device (Settings › General › East Asian scripts › Import a font from
this device…), where it is known only by its file's digest and length and kept with that device's own data.
