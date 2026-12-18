## Which package to download

There is one package per platform. No package carries speech recognition or board models: you download what
you choose from inside the app.

| Package | For |
| --- | --- |
| `alcyo-<version>-arm64-macos.zip` (and `.dmg`, when there is one) | Macs with Apple silicon, macOS 13 or later |
| `alcyo-<version>-x86_64-macos.zip` (and `.dmg`, when there is one) | Intel Macs, macOS 13 or later |
| `alcyo-<version>-x86_64-windows.zip` | Windows, 64-bit |
| `alcyo-<version>-x86_64-linux.tar.gz` | Linux, 64-bit |

If a platform's package is missing from a release, its build has not finished yet.

## Installing

- **Mac:** open the `.dmg` and drag Alcyo to Applications, or unzip the `.zip`, which holds the same app, and
  move Alcyo to Applications.
- **Windows:** unpack the `.zip` and run `bin\alcyo.exe` inside it. There is no installer.
- **Linux:** unpack the archive and run `install.sh`.

Only the Linux package updates itself from inside the app. On a Mac or Windows, download the newer package.

## On first run

Speech recognition and the board are set up separately:

- **Voice packs** (speech recognition): chosen on first run, by language, and downloaded by the app. You can
  change them later in Settings › Speech.
- **Board model**: chosen in Settings › Board model. It is either a local model the app downloads, or an online
  provider (DeepSeek or any OpenAI-compatible service) used with your own API key.

On a Mac, the app can also use the Mac's own speech recognizer, until a voice pack is downloaded or instead of
one: SpeechAnalyzer on macOS 26, and the older speech recognizer before that. Which languages it hears depends
on the Mac, and macOS asks once for permission to use speech recognition.
