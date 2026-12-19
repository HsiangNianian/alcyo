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

## 隐私

- **默认本地**：音频在本机识别，会议也留在本机。不需要账号或 API key，也不会有机器人加入你的通话：它通过你自己的麦克风或电脑声音收听。
- **按需远程**：在**远程模型**里选 OpenAI、Anthropic、Google Gemini、Mistral、xAI、Groq、OpenRouter 或 DeepSeek，或者选自定义，填任何 OpenAI 兼容的地址（Ollama、LM Studio、vLLM 或公司网关）；填好 key，输入模型名，或者从服务商返回的列表里选，然后**测试连接**并**保存**。每句话、说话人名字和板书文字只发给该服务，不发送音频。默认仍然用本地模型。
- **key 的保存**：API key 和代理密码存在系统钥匙串里（macOS 钥匙串、Windows 凭据管理器，Linux 上是 GNOME Keyring / KWallet），不写进设置文件，也不会写进日志。没有钥匙串的 Linux 桌面上，它们存在设置目录的 `secrets.json` 里，只有你自己能读，并用绑定这台电脑的密钥加密，文件被拷到别处也打不开。

## 数据在哪里

| | 会议与模型 | 设置（`remote.json`） |
|---|---|---|
| Linux | `~/.local/share/app.alcyo.board/` | `~/.config/app.alcyo.board/` |
| macOS | `~/Library/Application Support/app.alcyo.board/` | 同一个目录 |
| Windows | `%APPDATA%\app.alcyo.board\` | 同一个目录 |

在 Linux 上，设置了 `XDG_DATA_HOME` 和 `XDG_CONFIG_HOME` 时，它们代替 `~/.local/share` 和 `~/.config`。`ALCYO_DATA` 和 `ALCYO_CONFIG` 可以把目录改到任何地方，优先于前两者。会议都是普通文件，可以自己备份。会议搜索另有一份记录说话内容的索引，放在旁边的 `search` 目录里，所以只删会议文件，它的文字仍会留在索引中。

另见官网的[隐私说明](https://alcyo.app/privacy/)（英文）。
