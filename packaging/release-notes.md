## Which package to download

There is one package per platform. No package includes speech or board models. You choose and download them
in the app.

| Package | For |
| --- | --- |
| `alcyo-<version>-arm64-macos.zip` (and `.dmg`, when there is one) | Macs with Apple silicon, macOS 13 or later |
| `alcyo-<version>-x86_64-macos.zip` (and `.dmg`, when there is one) | Intel Macs, macOS 13 or later |
| `alcyo-<version>-x86_64-windows.zip` | Windows on x86_64 |
| `alcyo-<version>-x86_64-linux.tar.gz` | Linux on x86_64 |

## Installing

- **Mac.** Open the `.dmg` and drag Alcyo to Applications, or unzip the `.zip` and move Alcyo to Applications.
- **Windows.** Unpack the `.zip` and run `bin\alcyo.exe` inside it. There is no installer.
- **Linux.** Unpack the archive and run `install.sh`.

Only the Linux package updates itself from inside the app. On a Mac or Windows, download the newer package.

## Speech and the board

Speech and the board are set up separately.

- **Voice packs** recognize speech. You choose them by language on first run, and can change them later in
  Settings › Speech.
- **The board model** draws the board. Set it up in Settings › Board model, either as a local model the app
  downloads or as an online service used with your own API key.

On a Mac, Alcyo can also use the Mac's own speech recognizer, before a voice pack is downloaded or instead of
one. It uses SpeechAnalyzer on macOS 26 and the older speech recognizer before that. The languages it hears
depend on the Mac, and macOS asks for permission to use speech recognition.

## Guide and privacy · 手册与隐私

- [User guide](https://github.com/HsiangNianian/alcyo/blob/main/docs/guide.md) · [使用手册](https://github.com/HsiangNianian/alcyo/blob/main/docs/guide.zh.md)
- [Models and privacy](https://github.com/HsiangNianian/alcyo/blob/main/docs/models-and-privacy.md) · [模型与隐私](https://github.com/HsiangNianian/alcyo/blob/main/docs/models-and-privacy.zh.md)

Before you share a meeting's exports, check the transcript against what was said and listen to the recording. Don't
share a diagnostic bundle exported by 0.37.1 or earlier. Export it again with 0.37.2 or later, then open the ZIP and
check it.

分享会议导出前，请核对转写与原话是否一致，并试听录音。不要分享 0.37.1 及更早版本导出的诊断包。请先用 0.37.2 或更高版本重新导出，再打开 ZIP 检查。
