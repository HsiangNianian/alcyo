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

## Model list

Every model the app downloads or carries, with what it is for, what it downloads, where from, and the terms its weights are stated to be under, linked to where they are stated. The app shows the same, closed until tapped, under **Sizes, sources and terms** where models are downloaded or chosen (the first start, **Settings › Board model**, **Settings › Speech**, and the same on the iPad). Sizes are of the files downloaded, in decimal units; every file is checked by its size and SHA-256.

A file someone converted (to ONNX, or to int8) names that conversion apart: what a conversion's page states applies to the conversion, and is never taken for the original weights' terms. Where a page states nothing, nothing is assumed. This list is not legal advice: whether a use is allowed is for the terms themselves to say.

**Sources**: *Alcyo* is Alcyo's own mirror (models.alcyo.app), holding the same files by their hash; ModelScope and hf-mirror are reached first in mainland China; GitHub only where named.

| Model | For | Files | Download | Sources | Weights' terms | Converted file |
|---|---|---|---|---|---|---|
| [Qwen3-4B (Instruct 2507) · Q4_K_M](https://huggingface.co/unsloth/Qwen3-4B-Instruct-2507-GGUF) | Board model (default) | `Qwen3-4B-Instruct-2507-Q4_K_M.gguf` | 2.50 GB | Alcyo · ModelScope · hf-mirror · Hugging Face | [Apache-2.0](https://www.apache.org/licenses/LICENSE-2.0) | — |
| [Qwen3.5-4B · Q4_K_M](https://huggingface.co/unsloth/Qwen3.5-4B-GGUF) | Board model that reads images | `Qwen3.5-4B-Q4_K_M.gguf` | 2.74 GB | Alcyo · ModelScope · hf-mirror · Hugging Face | [Apache-2.0](https://www.apache.org/licenses/LICENSE-2.0) | — |
| [Qwen3.5-4B vision add-on · mmproj F16](https://huggingface.co/unsloth/Qwen3.5-4B-GGUF) | Lets Qwen3.5-4B read images | `Qwen3.5-4B-mmproj-F16.gguf` | 672 MB | Alcyo · ModelScope · hf-mirror · Hugging Face | [Apache-2.0](https://www.apache.org/licenses/LICENSE-2.0) | — |
| [EmbeddingGemma 300M · Q8_0](https://huggingface.co/ggml-org/embeddinggemma-300M-GGUF) | Meeting search (comes with the app) | `embeddinggemma-300M-Q8_0.gguf` | 334 MB | Alcyo · ModelScope · hf-mirror · Hugging Face | [Gemma Terms of Use](https://ai.google.dev/gemma/terms) (also in `assets/licenses/gemma-*`) | — |
| [SenseVoiceSmall](https://huggingface.co/FunAudioLLM/SenseVoiceSmall) | Speech: Chinese, with Cantonese and English mixed in | `sense-voice/model.int8.onnx` 239.2 MB, `tokens.txt` 0.3 MB | 239.5 MB | Alcyo · ModelScope · hf-mirror · Hugging Face | [FunASR Model License 1.1](https://github.com/modelscope/FunASR/blob/main/MODEL_LICENSE) | [sherpa-onnx int8](https://huggingface.co/csukuangfj/sherpa-onnx-sense-voice-zh-en-ja-ko-yue-2024-07-17) |
| [Streaming Zipformer (Chinese) · int8](https://huggingface.co/yuekai/icefall-asr-multi-zh-hans-zipformer-large) | Live captions while someone speaks | `draft-zh/encoder.int8.onnx` 161.1 MB, `decoder.onnx` 5.2 MB, `joiner.int8.onnx` 1.0 MB, `tokens.txt` 0.02 MB | 167.4 MB | Alcyo · hf-mirror · Hugging Face | None stated on the weights' page (`assets/licenses/streaming-zipformer-zh-NOTICE.txt`) | [sherpa-onnx int8](https://huggingface.co/csukuangfj/sherpa-onnx-streaming-zipformer-zh-int8-2025-06-30): its card states Apache-2.0, for the conversion |
| [Parakeet unified 0.6B (English) · int8](https://huggingface.co/nvidia/parakeet-unified-en-0.6b) | Speech: English | `parakeet-en/encoder.int8.onnx` 654.0 MB, `decoder.int8.onnx` 7.3 MB, `joiner.int8.onnx` 1.7 MB, `tokens.txt` 0.01 MB | 663.0 MB | Alcyo · hf-mirror · Hugging Face | [NVIDIA Open Model License](https://www.nvidia.com/en-us/agreements/enterprise-software/nvidia-open-model-license/) | [sherpa-onnx int8](https://huggingface.co/csukuangfj2/sherpa-onnx-nemo-parakeet-unified-en-0.6b-int8-non-streaming) |
| [ReazonSpeech K2 v2 (Japanese) · int8](https://huggingface.co/reazon-research/reazonspeech-k2-v2) | Speech: Japanese | `reazon-ja/encoder-epoch-99-avg-1.int8.onnx` 154.7 MB, `decoder-…` 3.0 MB, `joiner-…` 2.7 MB, `tokens.txt` 0.05 MB | 160.4 MB | Alcyo · hf-mirror · Hugging Face | [Apache-2.0](https://www.apache.org/licenses/LICENSE-2.0) | — |
| [CAM++ speaker embedding (zh/en)](https://modelscope.cn/models/iic/speech_campplus_sv_zh_en_16k-common_advanced) | Telling speakers apart | `speaker/campplus_zh_en.onnx` | 28.3 MB | Alcyo · hf-mirror · Hugging Face | [Apache-2.0](https://www.apache.org/licenses/LICENSE-2.0) (the model's ModelScope metadata) | [ONNX export](https://huggingface.co/csukuangfj/speaker-embedding-models): no terms of its own stated |
| [Nemotron-3-Diarization · int8](https://huggingface.co/nvidia/Nemotron-3-Diarization) | Telling speakers apart | `speaker/nemotron-3-diarization.int8.onnx` | 104.0 MB | Alcyo · GitHub | [OpenMDW-1.1](https://openmdw.ai/license/1-1/) (also in `assets/licenses/nemotron-3-diarization-OpenMDW-1.1.txt`) | [Alcyo's int8 export](https://github.com/HsiangNianian/sherpa-onnx/releases/tag/alcyo-2.0.1-4) |
| [Silero VAD v4](https://github.com/snakers4/silero-vad) | Hearing when someone speaks (comes with the app) | `silero_vad.onnx` | 1.8 MB | Alcyo · ModelScope · hf-mirror · Hugging Face | [MIT](https://github.com/snakers4/silero-vad/blob/master/LICENSE) | — |

**Totals**: the speech packs download 239.5 MB (Chinese), 167.4 MB (live captions), 663.0 MB (English), 160.4 MB (Japanese) and 132.2 MB (telling speakers apart), 1.36 GB in all; the app carries 335 MB (meeting search and voice detection); a board model is 2.50 GB, or 2.74 GB with 672 MB more to read images. Everything together is about 7.61 GB.

## Privacy

- **Local by default**: audio is recognized on your computer and meetings stay there. No account or API key is needed, and no bot joins your call: it listens through your own microphone or computer sound. **Settings › General › Keep the meeting's audio** on a computer, or **Settings › Speech › Keep the sound with the meeting** on the iPad, is on in a new install, so each meeting's sound is also kept beside it on your device. Turn it off before you start listening to keep none. Recordings already kept stay as they are. This is not the diagnostic bundle's **Recorded sound**, which is off each time the bundle's window opens (see below).
- **Remote by choice**: under **Remote**, pick OpenAI, Anthropic, Google Gemini, Mistral, xAI, Groq, OpenRouter or DeepSeek, or Custom for any OpenAI-compatible address (Ollama, LM Studio, vLLM or a company gateway), enter the key, and type a model or pick one from the list the provider returns; then **Test** and **Save**. Lines, speaker names and board text go to that service only; audio does not. The local model stays the default.
- **Key storage**: the API key and the proxy password are kept in the system keychain (the macOS Keychain, the Windows Credential Manager, or GNOME Keyring / KWallet on Linux), never in the settings file, and never logged. On a Linux desktop without a keychain they go to `secrets.json` in the settings folder, readable only by you and encrypted with a key tied to this computer, so a copy of the file is useless elsewhere.

## Diagnostic bundle

**Export diagnostic bundle** in a meeting makes one .zip to send to the developers.

Each time it opens, **Recorded sound** and **Model prompts and replies** are off. They can be turned on only with **Whole meeting** chosen.

**Whole meeting** holds the meeting's own record. That includes each line as it was before an edit or deletion. It also holds the transcript with its timing, the board step by step and as it looks, and the settings and settings files. Settings files may hold your own glossary and templates.

With **Model prompts and replies** on, the prompts and replies known to be this meeting's go in. With it off, only their sizes and times go in. With **Recorded sound** on, the sound goes in.

Part of the sound may have been kept out of the meeting, such as a command said over a circle. Then the raw sound cannot go in. For the sound, export **Recording (WAV)**, which keeps that part silent.

**Last N minutes** counts back from now. An older meeting may have nothing in that time. It holds the lines said in those minutes, how much each board change touched, the model's requests by time and size, and the log's times. It also holds the settings the app offers, the device and versions. The rest of the meeting stays out, with its title, the board's words and picture, the sound, the model's words and the settings files.

The app masks the API key and proxy password it knows of. It does not hide the meeting's own words. The app log's words are left out, and so is model text not known to be this meeting's.

Open the .zip and look through it before you share it.

Don't share a bundle exported by 0.37.1 or earlier. Export again with 0.37.2 or later, and check the new one.

## Where your data is

| | Meetings and models | Settings (`remote.json`) |
|---|---|---|
| Linux | `~/.local/share/app.alcyo.board/` | `~/.config/app.alcyo.board/` |
| macOS | `~/Library/Application Support/app.alcyo.board/` | the same folder |
| Windows | `%APPDATA%\app.alcyo.board\` | the same folder |

On Linux, `XDG_DATA_HOME` and `XDG_CONFIG_HOME` take the place of `~/.local/share` and `~/.config` when set. `ALCYO_DATA` and `ALCYO_CONFIG` move the folders anywhere, ahead of both. Meetings are plain files you can back up. Meeting search keeps its own index of what was said, in the `search` folder beside them, so removing a meeting's file alone leaves its text in that index.

See also the website's [privacy page](https://alcyo.app/privacy/).
