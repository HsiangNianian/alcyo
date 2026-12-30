<div align="center">

# Alcyo

**You talk. It draws the meeting.**

[![Latest release](https://img.shields.io/github/v/release/HsiangNianian/alcyo?style=flat-square&color=c74432)](https://github.com/HsiangNianian/alcyo/releases/latest) [![Eval](https://github.com/HsiangNianian/alcyo/actions/workflows/eval.yml/badge.svg)](https://github.com/HsiangNianian/alcyo/actions/workflows/eval.yml) [![MIT](https://img.shields.io/badge/license-MIT-24292f?style=flat-square)](LICENSE)

**English** · [中文](README.zh.md) · [Website](https://alcyo.app/) · [Changelog](CHANGELOG.md)

<img src="docs/readme/hero.gif" width="860" alt="The Alcyo window drawing a launch plan while three people talk: a flow from Beta to Feedback to Launch, two to-dos with owners, and Launch circled in red, beside the live transcript">

**[macOS](https://github.com/HsiangNianian/alcyo/releases/latest)** · **[Windows](https://github.com/HsiangNianian/alcyo/releases/latest)** · **[Linux](https://github.com/HsiangNianian/alcyo/releases/latest)** · iPad: in TestFlight testing

<sub>[Free to download](https://alcyo.app/terms/) · No account · No bot in the call · Audio stays on your device</sub>

</div>

## Privacy

Local-first: no account, no bot in your call, and audio is recognised on your device and stays there. A remote model is optional; if you set one up, it gets text only (lines, speaker names, board text), never audio. See [models and privacy](docs/models-and-privacy.md). To uninstall or clear local models and data, use **Settings › Storage** or see [uninstall & storage cleanup](docs/guide.md#install).

## Languages

Voice packs for Chinese, English and Japanese; the Chinese pack also hears Cantonese, and English mixed into Chinese. On Mac and iPad, Apple's own recognizer works too. The interface comes in 11 languages ([more](docs/guide.md#languages)).

## Shortcuts

On macOS, use `Cmd` for `Ctrl`. All of them: [guide](docs/guide.md#shortcuts).

| Key | Action | Key | Action |
|---|---|---|---|
| `Space` | Start or stop listening | `Ctrl+Shift+R` | Replay |
| `/` | Type a line | `Ctrl+N` | New meeting |
| `Esc` | Clear circles or selection | `Ctrl+Shift+N` | New board |
| `Ctrl+Z` / `Ctrl+Shift+Z` | Undo / redo | `Ctrl+K` | Search meetings |
| `Ctrl+=` / `-` / `0` | Zoom in / out / fit | `Ctrl+B` | Sidebar |
| `M` | Map of the board | `Ctrl+,` | Settings |

## Development

```sh
git clone https://github.com/HsiangNianian/alcyo.git && cd alcyo
cargo run --release -p alcyo-ui      # the desktop app
cargo test --workspace
cd landing && trunk serve            # the website
```

Linux packages, evaluation and releases: [docs/development.md](docs/development.md). What each crate does: [crates/README.md](crates/README.md).

## License

Code under [MIT](LICENSE). Fonts, stroke data and models have their own licenses: [fonts and credits](docs/fonts-and-credits.md). Report problems or send a PR in [Issues](https://github.com/HsiangNianian/alcyo/issues).
