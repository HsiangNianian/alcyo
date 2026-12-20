# 模型与隐私

[English](models-and-privacy.md) · **中文** · [返回 README](../README.zh.md)

## 板书模型

应用内置 llama.cpp 的 `llama-server` 并替你管理：Linux 用 Vulkan，macOS 用 Metal，必要时退回 CPU。在**设置 › 板书模型**里选择：

| 模型 | 下载大小 | 说明 |
|---|---|---|
| **Qwen3-4B（Instruct 2507）· Q4_K_M** | 约 2.5 GB | 默认；笔记本和集成显卡都能用。不能读图。 |
| **Qwen3.5-4B · Q4_K_M** | 约 2.7 GB | 装上看图插件（约 670 MB）后能读懂图片；画板书不如 Qwen3-4B。 |

下载可以暂停和续传，会检查剩余空间并校验 SHA-256，从 Alcyo 自己的镜像（models.alcyo.app）和 ModelScope 中选更快的一个，hf-mirror 和 Hugging Face 作为后备。第一次启动会为显卡编译着色器，大约半分钟，只需一次。

## 会议搜索

用自己的话提问，就能在所有会议里找到相关的那段。用的是 [EmbeddingGemma 300M](https://huggingface.co/google/embeddinggemma-300m)，每个安装包都自带，在本机运行，遵循 [Gemma 使用条款](https://ai.google.dev/gemma/terms)。默认打开，可以在**设置 › 通用**里关掉；第一次启动会给所有会议建索引，需要一些时间。

## 模型清单

应用下载或自带的每个模型：用途、下载内容、来源，以及其权重写明适用的条款（链接到写明之处）。应用里在下载或选择模型的地方（首次启动、**设置 › 板书模型**、**设置 › 语音**，iPad 上相同位置）有**大小、来源与条款**一行，点开才显示同样内容。大小指下载的文件，十进制单位；每个文件都按大小和 SHA-256 校验。

别人转换过（转成 ONNX 或 int8）的文件另列其转换：转换页写明的内容只针对转换本身，从不当作原始权重的条款；页面未写明的，不作推定。本清单不是法律意见，某种用途是否允许以条款原文为准。

**来源**：*Alcyo* 指 Alcyo 自己的镜像（models.alcyo.app），按哈希存放同样的文件；在中国大陆优先连 ModelScope 和 hf-mirror；GitHub 只在注明处使用。

| 模型 | 用途 | 文件 | 下载大小 | 来源 | 权重条款 | 转换文件 |
|---|---|---|---|---|---|---|
| [Qwen3-4B（Instruct 2507）· Q4_K_M](https://huggingface.co/unsloth/Qwen3-4B-Instruct-2507-GGUF) | 板书模型（默认） | `Qwen3-4B-Instruct-2507-Q4_K_M.gguf` | 2.50 GB | Alcyo · ModelScope · hf-mirror · Hugging Face | [Apache-2.0](https://www.apache.org/licenses/LICENSE-2.0) | — |
| [Qwen3.5-4B · Q4_K_M](https://huggingface.co/unsloth/Qwen3.5-4B-GGUF) | 能读图的板书模型 | `Qwen3.5-4B-Q4_K_M.gguf` | 2.74 GB | Alcyo · ModelScope · hf-mirror · Hugging Face | [Apache-2.0](https://www.apache.org/licenses/LICENSE-2.0) | — |
| [Qwen3.5-4B 看图插件 · mmproj F16](https://huggingface.co/unsloth/Qwen3.5-4B-GGUF) | 让 Qwen3.5-4B 读懂图片 | `Qwen3.5-4B-mmproj-F16.gguf` | 672 MB | Alcyo · ModelScope · hf-mirror · Hugging Face | [Apache-2.0](https://www.apache.org/licenses/LICENSE-2.0) | — |
| [EmbeddingGemma 300M · Q8_0](https://huggingface.co/ggml-org/embeddinggemma-300M-GGUF) | 会议搜索（应用自带） | `embeddinggemma-300M-Q8_0.gguf` | 334 MB | Alcyo · ModelScope · hf-mirror · Hugging Face | [Gemma 使用条款](https://ai.google.dev/gemma/terms)（另见 `assets/licenses/gemma-*`） | — |
| [SenseVoiceSmall](https://huggingface.co/FunAudioLLM/SenseVoiceSmall) | 语音识别：中文，含粤语和夹杂的英语 | `sense-voice/model.int8.onnx` 239.2 MB、`tokens.txt` 0.3 MB | 239.5 MB | Alcyo · ModelScope · hf-mirror · Hugging Face | [FunASR Model License 1.1](https://github.com/modelscope/FunASR/blob/main/MODEL_LICENSE) | [sherpa-onnx int8](https://huggingface.co/csukuangfj/sherpa-onnx-sense-voice-zh-en-ja-ko-yue-2024-07-17) |
| [流式 Zipformer（中文）· int8](https://huggingface.co/yuekai/icefall-asr-multi-zh-hans-zipformer-large) | 边说边出字幕 | `draft-zh/encoder.int8.onnx` 161.1 MB、`decoder.onnx` 5.2 MB、`joiner.int8.onnx` 1.0 MB、`tokens.txt` 0.02 MB | 167.4 MB | Alcyo · hf-mirror · Hugging Face | 权重页未写明（见 `assets/licenses/streaming-zipformer-zh-NOTICE.txt`） | [sherpa-onnx int8](https://huggingface.co/csukuangfj/sherpa-onnx-streaming-zipformer-zh-int8-2025-06-30)：其模型卡写明 Apache-2.0，针对转换本身 |
| [Parakeet unified 0.6B（英语）· int8](https://huggingface.co/nvidia/parakeet-unified-en-0.6b) | 语音识别：英语 | `parakeet-en/encoder.int8.onnx` 654.0 MB、`decoder.int8.onnx` 7.3 MB、`joiner.int8.onnx` 1.7 MB、`tokens.txt` 0.01 MB | 663.0 MB | Alcyo · hf-mirror · Hugging Face | [NVIDIA Open Model License](https://www.nvidia.com/en-us/agreements/enterprise-software/nvidia-open-model-license/) | [sherpa-onnx int8](https://huggingface.co/csukuangfj2/sherpa-onnx-nemo-parakeet-unified-en-0.6b-int8-non-streaming) |
| [ReazonSpeech K2 v2（日语）· int8](https://huggingface.co/reazon-research/reazonspeech-k2-v2) | 语音识别：日语 | `reazon-ja/encoder-epoch-99-avg-1.int8.onnx` 154.7 MB、`decoder-…` 3.0 MB、`joiner-…` 2.7 MB、`tokens.txt` 0.05 MB | 160.4 MB | Alcyo · hf-mirror · Hugging Face | [Apache-2.0](https://www.apache.org/licenses/LICENSE-2.0) | — |
| [CAM++ 声纹（中英）](https://modelscope.cn/models/iic/speech_campplus_sv_zh_en_16k-common_advanced) | 区分说话人 | `speaker/campplus_zh_en.onnx` | 28.3 MB | Alcyo · hf-mirror · Hugging Face | [Apache-2.0](https://www.apache.org/licenses/LICENSE-2.0)（模型的 ModelScope 元数据） | [ONNX 导出](https://huggingface.co/csukuangfj/speaker-embedding-models)：未单独写明条款 |
| [Nemotron-3-Diarization · int8](https://huggingface.co/nvidia/Nemotron-3-Diarization) | 区分说话人 | `speaker/nemotron-3-diarization.int8.onnx` | 104.0 MB | Alcyo · GitHub | [OpenMDW-1.1](https://openmdw.ai/license/1-1/)（另见 `assets/licenses/nemotron-3-diarization-OpenMDW-1.1.txt`） | [Alcyo 的 int8 导出](https://github.com/HsiangNianian/sherpa-onnx/releases/tag/alcyo-2.0.1-4) |
| [Silero VAD v4](https://github.com/snakers4/silero-vad) | 判断有没有人在说话（应用自带） | `silero_vad.onnx` | 1.8 MB | Alcyo · ModelScope · hf-mirror · Hugging Face | [MIT](https://github.com/snakers4/silero-vad/blob/master/LICENSE) | — |

**合计**：语音包分别下载 239.5 MB（中文）、167.4 MB（实时字幕）、663.0 MB（英语）、160.4 MB（日语）和 132.2 MB（区分说话人），共 1.36 GB；应用自带 335 MB（会议搜索和人声检测）；板书模型 2.50 GB，或 2.74 GB 再加 672 MB 看图插件。全部加起来约 7.61 GB。

## 隐私

- **默认本地**：音频在本机识别，会议也留在本机。不需要账号或 API key，也不会有机器人加入你的通话：它通过你自己的麦克风或电脑声音收听。电脑上的 **设置 › 通用 › 保存会议录音**、iPad 上的 **设置 › 语音 › 随会议保存声音** 在新安装时默认打开，每场会议的声音也会保存在本机的会议旁边。不想保存，请在开始收音前关闭。已经存下的录音不受开关影响。这和诊断包里的 **录音** 是两回事：后者每次打开诊断包窗口时都不勾选（见下文）。
- **按需远程**：在**远程模型**里选 OpenAI、Anthropic、Google Gemini、Mistral、xAI、Groq、OpenRouter 或 DeepSeek，或者选自定义，填任何 OpenAI 兼容的地址（Ollama、LM Studio、vLLM 或公司网关）；填好 key，输入模型名，或者从服务商返回的列表里选，然后**测试连接**并**保存**。每句话、说话人名字和板书文字只发给该服务，不发送音频。默认仍然用本地模型。
- **key 的保存**：API key 和代理密码存在系统钥匙串里（macOS 钥匙串、Windows 凭据管理器，Linux 上是 GNOME Keyring / KWallet），不写进设置文件，也不会写进日志。没有钥匙串的 Linux 桌面上，它们存在设置目录的 `secrets.json` 里，只有你自己能读，并用绑定这台电脑的密钥加密，文件被拷到别处也打不开。

## 诊断包

会议里的 **导出诊断包** 生成一个 .zip，用来发给开发者。

每次打开时，**录音** 和 **模型提示词与回复** 都是关的。只有选 **整场会议** 时才能勾选。

**整场会议** 包含原始会议记录，里面有每句话修改、删除前的原话。还包含带时间的转写、板书的过程与画面，以及设置与设置文件。设置文件里可能有你自己填的词表和模板。

勾选 **模型提示词与回复** 后，会带上能确定属于这场会议的提示词与回复。不勾时只留长度和耗时。勾选 **录音** 后会带上录音。

会议里有不算进会议的声音时，原始录音不能附带，比如对着圈选说的指令。需要声音请用导出里的 **录音 WAV**，那部分会保持静音。

**最近 N 分钟** 从当前时间往回算，旧会议在这段时间里可能没有记录。它包含这几分钟里说的话、每次板书改动涉及几项、模型请求的时间和大小、日志时间。还包含应用提供的设置选项、设备与版本。会议的其余部分和标题、板书文字和画面、录音、模型文字和设置文件都不放进去。

程序会遮盖它知道的 API key 和代理密码。会议里的内容不会自动脱敏。应用日志的原文不放进去，无法确定属于这场会议的模型文字也不放。

分享前请打开 .zip 检查一遍。

0.37.1 和更早版本导出的诊断包请不要分享。请用 0.37.2 或更新版本重新导出，并检查新包。

## 数据在哪里

| | 会议与模型 | 设置（`remote.json`） |
|---|---|---|
| Linux | `~/.local/share/app.alcyo.board/` | `~/.config/app.alcyo.board/` |
| macOS | `~/Library/Application Support/app.alcyo.board/` | 同一个目录 |
| Windows | `%APPDATA%\app.alcyo.board\` | 同一个目录 |

在 Linux 上，设置了 `XDG_DATA_HOME` 和 `XDG_CONFIG_HOME` 时，它们代替 `~/.local/share` 和 `~/.config`。`ALCYO_DATA` 和 `ALCYO_CONFIG` 可以把目录改到任何地方，优先于前两者。会议都是普通文件，可以自己备份。会议搜索另有一份记录说话内容的索引，放在旁边的 `search` 目录里，所以只删会议文件，它的文字仍会留在索引中。

另见官网的[隐私说明](https://alcyo.app/privacy/)（英文）。
