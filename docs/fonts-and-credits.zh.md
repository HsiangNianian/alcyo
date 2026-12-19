# 字体与致谢

[English](fonts-and-credits.md) · **中文** · [返回 README](../README.zh.md)

## 字体

构建和运行桌面版都不需要安装字体：显示文字用的字体都编进了程序（[crates/fonts](../crates/fonts)），所以界面和导出的 PDF 在哪台电脑上都一样，没有中文、日文、韩文字体的电脑也不会缺字。`alcyo --self-check` 会检查每个字体能否加载、能否显示它负责的语言。

| 字体 | 用途 | 开发时是否要安装 | 是否随发布包分发 | 许可证 |
| --- | --- | --- | --- | --- |
| DM Sans | 界面正文 | 否，已编进程序 | 是，在程序里 | SIL OFL |
| JetBrains Mono | 数字、时间和快捷键 | 否，已编进程序 | 是，在程序里 | SIL OFL |
| Noto Sans CJK SC（常规、粗体） | 界面里的中日韩文和西里尔字母，PDF 里的摘要和会议记录 | 否，已编进程序 | 是，在程序里 | SIL OFL |
| Excalifont | 英文、拉丁字母、希腊字母、西里尔字母和数学笔画的来源 | 否，笔画已提交 | 否，只分发笔画 | SIL OFL |
| Cascadia Code | 部分数学笔画的来源 | 否，笔画已提交 | 否，只分发笔画 | 随附许可证 |
| Xiaolai | 韩文笔画的来源 | 否，笔画已提交 | 否，只分发笔画 | SIL OFL |
| 悠哉字体（Yozai） | 可选中文笔迹「手记」的来源 | 否，笔画已提交 | 否，只分发笔画，内置于桌面和 iPad 应用 | SIL OFL |
| KanjiVG、Hanzi Writer 数据 | 假名和汉字笔画的来源 | 否，笔画已提交 | 否，只分发笔画 | CC BY-SA 3.0、Arphic Public License |
| DM Sans、JetBrains Mono、Excalifont（WOFF2） | 官网 | 否，属于网站 | 随网站发布 | SIL OFL |

Noto Sans CJK SC 能显示所有汉字、假名和韩文，字形是简体中文风格；它没有的字符，界面和 PDF 都会再去系统字体里找。内置字体的许可证会复制进每个安装包。[构建所需的包](development.zh.md#构建)里的 `libfontconfig` 和 `libfreetype` 是 Linux 上绘制文字用的库，不是字体。

## 笔画数据和其他致谢

- 中文笔画数据来自 [hanzi-writer-data](https://github.com/chanind/hanzi-writer-data)，源自 Make Me a Hanzi 和文鼎字体，采用 Arphic Public License，许可证随生成的数据一起分发。
- 日文假名和补充汉字来自 Ulrich Apel 的 [KanjiVG](https://kanjivg.tagaini.net/)，改为中心线后以 [CC BY-SA 3.0](../assets/licenses/kanjivg-CC-BY-SA-3.0.txt) 分发。
- 默认的英文、带调拉丁字母、希腊字母、西里尔字母和数学符号笔画源自 Excalifont，采用 [SIL OFL](../assets/licenses/handwritten-OFL.txt)；另有部分数学符号来自内置的 Cascadia Code 字体，见其[附带许可](../assets/licenses/handwritten-cascadia.txt)。
- 「手记」（Shouji）是在 设置 › 通用 › 中文笔迹 中可选的中文手写，笔画由霞鹜（LXGW，与 Y.Oz）的[悠哉字体](https://github.com/lxgw/yozai-font)改编为中心线，采用 [SIL OFL](../assets/licenses/handwritten-shouji-OFL.txt)，并按许可证对保留字体名的要求另起新名。[scripts/shouji-strokes.py](../scripts/shouji-strokes.py) 从字体一次性生成 `assets/glyphs/shouji.pack`，字体本身从不提交。它只改它收录的汉字；没收录的字和其他文字都照旧用标准笔画。
- **仓库中「手记」字库的生成方法与核对**：`uv run scripts/shouji-strokes.py <悠哉 Regular.ttf> --all --reference <glyphs.pack> --jobs 1`，字体为悠哉 Regular（SHA-256 `25071998a0fe6a72f54c235e714986d259633e5ff670b1a2b5e264387f3316ac`，脚本只认这一份），参照为已发布安装包中的标准字库（`lib/alcyo/glyphs.pack`，SHA-256 `022a552ff1ad7c7856a66ad96438576bbef215ce40f4044f9ff6a6b84514d977`）。产物 `assets/glyphs/shouji.pack` 收录字体在 U+3400..U+9FFF 中 21,577 字里的 21,572 字（其余 5 字由标准笔画兜底），9,204,608 字节，SHA-256 `a1796176b04a0ac3535e9bbc1a43dafb114f311915cee2b24ab6f21f30173441`。重新生成只需 Python 和脚本里写明的包，构建不需要。
- **「手记」许可在哪里**：[assets/licenses/handwritten-shouji-OFL.txt](../assets/licenses/handwritten-shouji-OFL.txt) 和其他许可一起放进每个安装包：Linux 在 `share/licenses/alcyo/`（安装到 `/usr/share/licenses/alcyo` 或所选前缀下），Mac 应用（Apple 芯片和 Intel 都一样）在 `Alcyo.app/Contents/Resources/alcyo/licenses`，Windows 在安装目录的 `licenses` 文件夹（与 `bin` 并列），iPad 在应用包内。应用包里的文件不好找，iPad 上更是打不开，所以应用里也能看到完整许可：电脑和 iPad 上的**设置 › 通用**，中文笔迹下方的**「手记」许可**。
- 韩文笔画源自霞鹜（LXGW）的 [Xiaolai](https://github.com/lxgw/kose-font)，它又源自 Nozomi Seto 的 SetoFont，采用 [SIL OFL](../assets/licenses/handwritten-xiaolai-OFL.txt)。
- 潦草时的英文连写来自 [hersheytext](https://github.com/techninja/hersheytextjs) 里的 Hershey 连写体，采用 [MIT](../assets/licenses/hersheytext-MIT.txt)。
- 桌面版内置 DM Sans、JetBrains Mono 和 Noto Sans CJK SC，均采用 SIL OFL（见 [crates/fonts/files](../crates/fonts/files)）。
- 官网使用 DM Sans、JetBrains Mono 和未修改的 Excalifont 拉丁子集，均采用 SIL OFL，见 [landing/public/licenses](../landing/public/licenses)。
- 会议搜索使用 [EmbeddingGemma 300M](https://huggingface.co/google/embeddinggemma-300m)，遵循 [Gemma 使用条款](https://ai.google.dev/gemma/terms)。
