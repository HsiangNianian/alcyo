# Development, evaluation and releases

**English** · [中文](development.zh.md) · [Back to the README](../README.md)

## Build

The desktop app is a Cargo workspace; [crates/README.md](../crates/README.md) describes each crate. On Linux, install the packages the CI installs: `pkg-config libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev libx11-xcb-dev libxcb1-dev libvulkan-dev libasound2-dev libssl-dev libzstd-dev libfontconfig-dev libfreetype-dev` on Debian or Ubuntu.

```sh
git clone https://github.com/HsiangNianian/alcyo.git
cd alcyo
cargo run --release -p alcyo-ui     # the desktop app
cargo test --workspace
sh packaging/linux/package.sh       # target/package/alcyo-<version>-<arch>-linux.tar.gz
```

No font needs installing: the app's fonts are built into the program. See [fonts and credits](fonts-and-credits.md).

Everything is Rust, the website included: it is built with [Trunk](https://trunkrs.dev) (`cd landing && trunk serve`); see [landing/README.md](../landing/README.md).

## Evaluation

| Set | Current size | Purpose |
|---|---|---|
| [`eval/cases.json`](../eval/cases.json) | 34 meetings | Development and regression, including English, a real-meeting regression, and the known failures: a chain through a middle node, one very long line, and several sentences arriving as one turn |
| [`eval/holdout.json`](../eval/holdout.json) | 27 meetings | Held out from prompt tuning |
| [`eval/pointing.json`](../eval/pointing.json) | 18 cases | Chinese and English pointing cases with fixed starting boards |
| [`eval/pages.json`](../eval/pages.json) | 10 cases | An imported page: cutting a table, rows or a paragraph out as clips when asked, and not when only looking or marking; scored as Crop F1 by how the boxes overlap |
| [`eval/revisions.json`](../eval/revisions.json) | 3 cases | Transcription revisions that must keep node identity and unrelated content; not run until the GPUI app revises transcripts |

Start a working llama-server, then run:

```sh
cargo run --release -p alcyo-tools -- agent-eval . board.json --llm http://127.0.0.1:8080 --set dev --label my-model
cargo run --release -p alcyo-tools -- agent-eval . board.json --llm http://127.0.0.1:8080 --set holdout --label my-model
cargo run --release -p alcyo-tools -- agent-eval . board.json --llm http://127.0.0.1:8080 --set pointing --repeat 3 --label my-model
```

Or a remote model: any OpenAI-compatible service with `--remote <url> --model <name>` and the key in `ALCYO_API_KEY`, DeepSeek with `--deepseek` and `DEEPSEEK_API_KEY`, or the remote model saved in the app's Settings with `--saved`. `summary-eval` and `demo-record` take the same options. A report is named after the service and model, and no key is written to it; the output file records each case's input, cached and output tokens, for what a run costs.

```sh
ALCYO_API_KEY=… cargo run --release -p alcyo-tools -- agent-eval . board.json --remote https://api.example.com/v1 --model some-model --set all --workers 4
cargo run --release -p alcyo-tools -- agent-eval . board.json --saved --set all --repeat 3 --workers 4
```

The model is asked as the app asks it: a remote model with tool calls (one tool per board command, `crates/agent/src/tools.rs`), a local one with command lines held to a grammar. `--harness commands|tools|tools-check` asks it another way; `tools-check` also shows the model the board its calls drew and lets it correct them, for up to two more rounds.

Each run also writes a `.json` summary beside its Markdown report in `eval/reports/`. `eval-report` draws one or more of them side by side as a page to print: scores, latency, cost (with `--price <label>=<hit>,<miss>,<out>` per 1M tokens), the trend over a folder of earlier reports (`--history`), and every case. The Eval workflow does this on every board change and puts `board-eval.pdf` in its `eval-report` artifact; with a `DEEPSEEK_API_KEY` secret it also runs DeepSeek on the same cases, for comparison and cost.

```sh
cargo run --release -p alcyo-tools -- eval-report . report.html --history old-reports/ eval/reports/*.json
google-chrome --headless --print-to-pdf=report.pdf report.html
```

Speech recognition has its own suites:

```sh
cargo build --release -p alcyo-asr-eval
target/release/asr-eval download . --suite quick   # fetch and verify the recordings, and write a listening page
target/release/asr-eval run . --suite quick        # the app's own hearing, scored by language
target/release/asr-eval run . --suite meetings     # nine ~10-minute clips across industries; needs ffmpeg
```

See [speech evaluation](../eval/asr/README.md) for the configurations, reference quality and [dataset licenses](../eval/asr/LICENSES.md). CI runs these in the [Eval](../.github/workflows/eval.yml) workflow with Qwen3-4B. The model can omit content, connect the wrong items or misread emphasis, and recognition affects the result, so check important conclusions.

## Releases

Raise the version in `Cargo.toml`'s `[workspace.package]` and the workspace's entries in `Cargo.lock`, as a commit of its own, and merge it. Then push an annotated tag whose message is the release notes: `git tag -a v<version> -m "…"` and `git push origin v<version>`. The [Release](../.github/workflows/release.yml) workflow builds one package for each platform: Linux, the Mac (Apple silicon and Intel) and Windows. Speech models are not in them: they are voice packs the app downloads (see [packaging/models.sh](../packaging/models.sh)). It writes the update manifest (Linux packages only, as only Linux installs updates itself) and publishes `v<version>` as the latest release, which is where installed copies look for updates. Its notes are the tag's message followed by [packaging/release-notes.md](../packaging/release-notes.md); a tag without a message gets notes generated from the merged pull requests. A version with a pre-release part, such as `1.0.0-rc.1`, is published as a pre-release, which installed copies are not offered. Linux, file names, the program and GitHub keep the whole version; Apple's Info.plist files take only numbers, so the Mac and the iPad show `1.0.0`, with a build number of their own: `BUILD_NUMBER` if set, else the time in UTC to the second ([packaging/apple-version.sh](../packaging/apple-version.sh)). Mac and Windows builds that fail hold nothing up: "Re-run failed jobs" adds them later. The iPad app goes to TestFlight from a job of its own. [CHANGELOG.md](../CHANGELOG.md) covers the older app up to 0.21.0 only and is no longer updated: each release's GitHub page describes it. Commit subjects name the part changed first, such as `Board: …` or `Packaging: …`.
