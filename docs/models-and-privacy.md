# Models and privacy

**English** · [中文](models-and-privacy.zh.md) · [Back to the README](../README.md)

## Board model

The app bundles llama.cpp's `llama-server` and runs it for you: Vulkan on Linux and Metal on macOS, falling back to the CPU where needed. Choose a board model in **Settings › Board model**:

| Model | Download | Notes |
|---|---|---|
| **Qwen3-4B (Instruct 2507) · Q4_K_M** | about 2.5 GB | The default; works on laptops and integrated graphics. Reads no images. |
| **Qwen3.5-4B · Q4_K_M** | about 2.7 GB | Reads images with its vision add-on (about 670 MB); draws boards less well than Qwen3-4B. |

Downloads can be paused and resumed, check free space and verify SHA-256, taking the faster of Alcyo's own mirror (models.alcyo.app) and ModelScope, with hf-mirror and Hugging Face as fallbacks. The first start compiles shaders for your graphics card, which takes about half a minute, once.

## Meeting search

Meeting search finds what was said in any meeting from a question in your own words. It uses [EmbeddingGemma 300M](https://huggingface.co/google/embeddinggemma-300m), which comes with every package and runs on your computer, under the [Gemma Terms of Use](https://ai.google.dev/gemma/terms). It is on unless you turn it off in **Settings › General**; the first start builds an index of every meeting, which takes a while.

## Privacy

- **Local by default**: audio is recognized on your computer and meetings stay there. No account or API key is needed, and no bot joins your call: it listens through your own microphone or computer sound.
- **Remote by choice**: under **Remote**, pick OpenAI, Anthropic, Google Gemini, Mistral, xAI, Groq, OpenRouter or DeepSeek, or Custom for any OpenAI-compatible address (Ollama, LM Studio, vLLM or a company gateway), enter the key, and type a model or pick one from the list the provider returns; then **Test** and **Save**. Lines, speaker names and board text go to that service only; audio does not. The local model stays the default.
- **Key storage**: the API key and the proxy password are kept in the system keychain (the macOS Keychain, the Windows Credential Manager, or GNOME Keyring / KWallet on Linux), never in the settings file, and never logged. On a Linux desktop without a keychain they go to `secrets.json` in the settings folder, readable only by you and encrypted with a key tied to this computer, so a copy of the file is useless elsewhere.

## Where your data is

| | Meetings and models | Settings (`remote.json`) |
|---|---|---|
| Linux | `~/.local/share/app.alcyo.board/` | `~/.config/app.alcyo.board/` |
| macOS | `~/Library/Application Support/app.alcyo.board/` | the same folder |
| Windows | `%APPDATA%\app.alcyo.board\` | the same folder |

On Linux, `XDG_DATA_HOME` and `XDG_CONFIG_HOME` take the place of `~/.local/share` and `~/.config` when set. `ALCYO_DATA` and `ALCYO_CONFIG` move the folders anywhere, ahead of both. Meetings are plain files you can back up. Meeting search keeps its own index of what was said, in the `search` folder beside them, so removing a meeting's file alone leaves its text in that index.

See also the website's [privacy page](https://alcyo.app/privacy/).
