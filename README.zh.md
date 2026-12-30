<div align="center">

# Alcyo

**你只管说，板书它来画。**

[![最新版本](https://img.shields.io/github/v/release/HsiangNianian/alcyo?style=flat-square&color=c74432)](https://github.com/HsiangNianian/alcyo/releases/latest) [![Eval](https://github.com/HsiangNianian/alcyo/actions/workflows/eval.yml/badge.svg)](https://github.com/HsiangNianian/alcyo/actions/workflows/eval.yml) [![MIT](https://img.shields.io/badge/license-MIT-24292f?style=flat-square)](LICENSE)

[English](README.md) · **中文** · [官网](https://alcyo.app/) · [更新日志](CHANGELOG.md)

<img src="docs/readme/hero.gif" width="860" alt="Alcyo 窗口在三个人说话时画出上线计划：从内测到反馈再到上线的流程、两条带负责人的待办、用红笔圈出的上线，旁边是实时转写">

**[macOS](https://github.com/HsiangNianian/alcyo/releases/latest)** · **[Windows](https://github.com/HsiangNianian/alcyo/releases/latest)** · **[Linux](https://github.com/HsiangNianian/alcyo/releases/latest)** · iPad：TestFlight 测试中

<sub>[当前版本免费](https://alcyo.app/zh/terms/) · 不用注册 · 不往会议里拉机器人 · 音频不出你的设备</sub>

</div>

## 边说边画

<img src="docs/readme/draws-zh.gif" width="720" alt="一笔一笔写出的板书：标题“登录流程”，两条带负责人的待办，被划掉的“密码登录”，一个红色问题，以及从“输入手机号”到“发验证码”再到“登录成功”的流程，“登录成功”被圈出">

每说完一句，就变成一个标题、一个框、一条箭头或一条待办。否掉的想法会被划掉，没定的问题标成红色。切到别的应用或锁屏也照样在听：电脑上有置顶的悬浮窗和托盘图标，iPad 上有画中画和锁屏实时活动。

## 圈着说

<img src="docs/readme/circle.webp" width="420" alt="两个手绘方框 Beta 和 Launch 用箭头相连，Launch 被红笔圈出，旁边写着 circle, then say it">

先圈住你指的东西，再说或打出要怎么办：连起来、打星、改名，或者挪到一张新板上。在 iPad 上不方便开口时，点圈选卡片上的按钮或打一句话就行，比如把两项合为一个主题：先预览再应用，一次撤销就能还原；要用说的，先点卡片上的 **语音**，只收下一句。做法和电脑上的区别见[使用指南](docs/guide.zh.md#圈着说)。

## 谁说了什么

<img src="docs/readme/speakers-zh.webp" width="720" alt="一张定价讨论的板书和说话人面板：两个人按声音认出，两个新说话人可以保存，一个预期参会的人还没发言">

按声音区分说话人，保存过的声音会直接叫出名字。鼠标移到说话人上，板上属于他的部分会突出。

## 回放与重画

<img src="docs/readme/replay.webp" width="620" alt="一张周会板书，下面是带波形的回放条，时间 1:04 / 3:12，以及“从这里新开一张板”的按钮">

带着录音回放会议，板书同步重画；也可以从任意一刻另起一张板。

## 导入资料一起讨论

<img src="docs/readme/import-zh.webp" width="860" alt="导入的设计文档：目标一段被标亮，表格里一行被圈出，待定问题加了下划线，方案对比表被剪成卡片，页面旁边有手写批注">

导入 PDF、arXiv 论文或截图。在原文上标注，把表格或段落剪成卡片，边看边讨论。

## 导出与分享

<img src="docs/readme/export.webp" width="620" alt="导出格式 Markdown、PNG、SVG、GIF、视频、PDF 和 HTML，下面是局域网地址和访问码">

Markdown、PNG、SVG、和回放一样的无声 GIF（快放）、带声音的整场会议视频（MP4 / WebM，板书按会上原样出现）、整场会 PDF、单文件回放网页。也可以让同一网络里的人用浏览器跟着看。

## iPad

<img src="docs/readme/ipad.webp" width="620" alt="iPad 上的 Alcyo：左侧笔具栏，一张带笔迹的定价讨论板书，以及转写面板">

语音在平板上识别；内存 8 GB 的 iPad 上板书模型也在平板上运行（其他 iPad 用你设置的远程模型）。用 Apple Pencil 在模型画的板上直接写，也能在输入框里手写；iPadOS 27 起还能听 iPad 自己的声音（有些会议应用不让录它的声音）。需要 iPadOS 17 或更新；现在处于 TestFlight 测试阶段。

更多内容见[使用指南](docs/guide.zh.md)：安装、语音包、裁剪、全部导出格式、共享，以及收听线上会议。

## 隐私

本地优先：不用注册，不往会议里拉机器人，音频在你的设备上识别，也只留在那里。远程模型是可选的；设置了的话，它只收到文字（每句话、说话人名字、板书文字），从不收到音频。详见[模型与隐私](docs/models-and-privacy.zh.md)。卸载或清理本地模型与数据请使用 **设置 › 存储**，或见[卸载与清理数据](docs/guide.zh.md#安装)。

## 语言

中文、英语、日语各有语音包；中文语音包也能听懂粤语，以及夹在中文里的英语。在 Mac 和 iPad 上还可以用 Apple 自带的识别器。界面有 11 种语言（[详见](docs/guide.zh.md#语言)）。

## 快捷键

macOS 上用 `Cmd` 代替 `Ctrl`。完整列表见[使用指南](docs/guide.zh.md#快捷键)。

| 按键 | 作用 | 按键 | 作用 |
|---|---|---|---|
| `空格` | 开始 / 停止收音 | `Ctrl+Shift+R` | 回放 |
| `/` | 输入一句话 | `Ctrl+N` | 新建会议 |
| `Esc` | 清除圈选或选中 | `Ctrl+Shift+N` | 新开一张板 |
| `Ctrl+Z` / `Ctrl+Shift+Z` | 撤销 / 重做 | `Ctrl+K` | 搜索会议 |
| `Ctrl+=` / `-` / `0` | 放大 / 缩小 / 适应屏幕 | `Ctrl+B` | 侧栏 |
| `M` | 板书小地图 | `Ctrl+,` | 设置 |

## 开发

```sh
git clone https://github.com/HsiangNianian/alcyo.git && cd alcyo
cargo run --release -p alcyo-ui      # 桌面版
cargo test --workspace
cd landing && trunk serve            # 官网
```

Linux 依赖包、评测与发布见 [docs/development.zh.md](docs/development.zh.md)。各 crate 的分工见 [crates/README.md](crates/README.md)。

## 许可

代码使用 [MIT](LICENSE) 许可。字体、笔画数据和模型各有许可，见[字体与致谢](docs/fonts-and-credits.zh.md)。问题和 PR 请提到 [Issues](https://github.com/HsiangNianian/alcyo/issues)。
