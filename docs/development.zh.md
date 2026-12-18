# 开发、评测与发布

[English](development.md) · **中文** · [返回 README](../README.zh.md)

## 构建

桌面版是一个 Cargo workspace，各 crate 的分工见 [crates/README.md](../crates/README.md)。在 Linux 上请安装 CI 用到的这些包（Debian / Ubuntu）：`pkg-config libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev libx11-xcb-dev libxcb1-dev libvulkan-dev libasound2-dev libssl-dev libzstd-dev libfontconfig-dev libfreetype-dev`。

```sh
git clone https://github.com/HsiangNianian/alcyo.git
cd alcyo
cargo run --release -p alcyo-ui     # 桌面版
cargo test --workspace
sh packaging/linux/package.sh       # target/package/alcyo-<version>-<arch>-linux.tar.gz
```

不需要安装任何字体：应用用的字体都编进了程序，见[字体与致谢](fonts-and-credits.zh.md)。

全部代码都是 Rust，官网也一样：用 [Trunk](https://trunkrs.dev) 构建（`cd landing && trunk serve`），见 [landing/README.md](../landing/README.md)。

## 评测

| 用例集 | 当前规模 | 用途 |
|---|---|---|
| [`eval/cases.json`](../eval/cases.json) | 34 场会 | 开发与回归，包含英文、一场真实会议的回归，以及已知的难点：经过中间节点的链、一句很长的话、几句话合成一轮到达 |
| [`eval/holdout.json`](../eval/holdout.json) | 27 场会 | 不参与提示词调整的留出集 |
| [`eval/pointing.json`](../eval/pointing.json) | 18 个用例 | 中英文圈着说，起始板固定 |
| [`eval/pages.json`](../eval/pages.json) | 10 个用例 | 导入页面：要求时把表格、几行或一段剪成摘录，只是看或标记时不剪；按框的重合程度算 Crop F1 |
| [`eval/revisions.json`](../eval/revisions.json) | 3 个用例 | 转写修订，必须保留节点身份和无关内容；等 GPUI 版支持转写修订后再跑 |

先启动可用的 llama-server，然后运行：

```sh
cargo run --release -p alcyo-tools -- agent-eval . board.json --llm http://127.0.0.1:8080 --set dev --label my-model
cargo run --release -p alcyo-tools -- agent-eval . board.json --llm http://127.0.0.1:8080 --set holdout --label my-model
cargo run --release -p alcyo-tools -- agent-eval . board.json --llm http://127.0.0.1:8080 --set pointing --repeat 3 --label my-model
```

也可以用远程模型：任意 OpenAI 兼容服务用 `--remote <url> --model <name>`，key 放在 `ALCYO_API_KEY`；DeepSeek 用 `--deepseek` 和 `DEEPSEEK_API_KEY`；或者用 `--saved` 调用应用设置里保存的远程模型。`summary-eval` 和 `demo-record` 接受同样的参数。报告以服务和模型命名，不会写入 key；输出文件记录每个用例的输入、缓存和输出 token，便于算出一次评测的花费。

```sh
ALCYO_API_KEY=… cargo run --release -p alcyo-tools -- agent-eval . board.json --remote https://api.example.com/v1 --model some-model --set all --workers 4
cargo run --release -p alcyo-tools -- agent-eval . board.json --saved --set all --repeat 3 --workers 4
```

评测按应用的方式提问：远程模型用工具调用（每条板书命令一个工具，见 `crates/agent/src/tools.rs`），本地模型输出受语法约束的命令行。`--harness commands|tools|tools-check` 换一种问法；`tools-check` 还会把模型调用画出的板给它看，让它最多再改两轮。

每次运行还会在 `eval/reports/` 里的 Markdown 报告旁写一份 `.json` 摘要。`eval-report` 把一份或多份并排画成可打印的页面：分数、延迟、花费（用 `--price <label>=<hit>,<miss>,<out>` 按每百万 token 计）、一个目录里历次报告的趋势（`--history`），以及每个用例。Eval 工作流在每次板书相关的改动上这样做，把 `board-eval.pdf` 放进 `eval-report` 产物；配置了 `DEEPSEEK_API_KEY` 时也在同样的用例上跑 DeepSeek，用来对比和估算花费。

```sh
cargo run --release -p alcyo-tools -- eval-report . report.html --history old-reports/ eval/reports/*.json
google-chrome --headless --print-to-pdf=report.pdf report.html
```

语音识别有自己的评测：

```sh
cargo build --release -p alcyo-asr-eval
target/release/asr-eval download . --suite quick   # 下载并校验录音，生成试听页面
target/release/asr-eval run . --suite quick        # 用新版自己的识别流程跑，按语言打分
target/release/asr-eval run . --suite meetings     # 9 段约 10 分钟、跨行业的会议录音；需要 ffmpeg
```

各配置、参考文本质量和[数据集许可](../eval/asr/LICENSES.md)见[语音评测](../eval/asr/README.md)。CI 在 [Eval](../.github/workflows/eval.yml) 工作流里用 Qwen3-4B 运行这些评测。模型可能漏掉内容、连错对象或看错重点，识别质量也会影响结果，重要结论请再核对。

## 发布

把 `Cargo.toml` 的 `[workspace.package]` 版本号和 `Cargo.lock` 里本工作区各包的版本一起提高，单独一个提交并合并。然后推送一个带注释的 tag，注释就是发版说明：`git tag -a v<version> -m "…"`，再 `git push origin v<version>`。[Release](../.github/workflows/release.yml) 工作流为每个平台各构建一个安装包：Linux、Mac（Apple 芯片与 Intel）和 Windows。安装包里不带语音模型，它们是应用按需下载的语音包（见 [packaging/models.sh](../packaging/models.sh)）。工作流写出更新清单（只列 Linux 安装包，因为只有 Linux 会自动安装更新），并把 `v<version>` 发布为最新版本，安装版就从这里检查更新。发版说明是 tag 的注释，后面接上 [packaging/release-notes.md](../packaging/release-notes.md)；没有注释的 tag 由合并的 PR 自动生成说明。带预发布部分的版本（如 `1.0.0-rc.1`）发布为预发布版，不会推送给已安装的用户。Linux、文件名、程序和 GitHub 用完整版本号；苹果的 Info.plist 只收数字，所以 Mac 和 iPad 显示 `1.0.0`，build 号另取：设置了 `BUILD_NUMBER` 就用它，否则用精确到秒的 UTC 时间（[packaging/apple-version.sh](../packaging/apple-version.sh)）。Mac 或 Windows 构建失败不会耽误发布，之后用 “Re-run failed jobs” 补上。iPad 版由单独的任务发到 TestFlight。[CHANGELOG.md](../CHANGELOG.md) 只记录到旧版 0.21.0，已不再更新：每个版本的说明在它的 GitHub 发布页。提交标题先写改动的部分，如 `Board: …`、`Packaging: …`。
