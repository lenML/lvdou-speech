# 🌱 绿豆 TTS

🦀 用 Rust 写的 [绿豆 TTS](https://github.com/di404/lvdou-tts) 本地执行器：一个把模型编进程序里的命令行工具，一个可自行接模型的命令行工具，还有一个兼容 OpenAI 接口的本地 API 服务。

[CLI 程序](#cli-program) · [核心版 CLI](#核心版-cli) · [API Server](#api-server) · [模型出处](#模型出处) · [构建](#构建) · [发布包](#发布包) · [开发与测试](#开发与测试) · [项目结构](#项目结构)

**下载：**
[📦 下载最新版本](https://github.com/lenML/lvdou-speech/releases/latest) · [全部 Release](https://github.com/lenML/lvdou-speech/releases)

[Windows x64](https://github.com/lenML/lvdou-speech/releases/download/v0.1.0/lvdou-speech-v0.1.0-x86_64-windows.zip) · [Linux x64](https://github.com/lenML/lvdou-speech/releases/download/v0.1.0/lvdou-speech-v0.1.0-x86_64-linux.tar.gz) · [Linux arm64](https://github.com/lenML/lvdou-speech/releases/download/v0.1.0/lvdou-speech-v0.1.0-aarch64-linux.tar.gz) · [macOS Intel](https://github.com/lenML/lvdou-speech/releases/download/v0.1.0/lvdou-speech-v0.1.0-x86_64-macos.tar.gz) · [macOS Apple Silicon](https://github.com/lenML/lvdou-speech/releases/download/v0.1.0/lvdou-speech-v0.1.0-aarch64-macos.tar.gz)

## CLI 程序

`lvdou-speech` 把语音模型和 G2P 模型一起编进可执行文件。Windows 下就是 `lvdou-speech.exe`，不用传 `--model` 或 `--g2p`，也不能切换模型。

默认直接播放，最简只需一句：

```powershell
.\lvdou-speech.exe "好的，收到"
```

需要保存文件时再指定 `--output`。支持的输出格式：`wav`、`pcm`、`mp3`、`flac`、`opus`、`aac`。

```powershell
.\lvdou-speech.exe --format wav --output .temp\hello.wav "你好，我是绿豆。"
```

脚本或管道场景用 `--stdout` 显式输出到标准输出，不会播放：

```powershell
.\lvdou-speech.exe --stdout --format wav "你好，我是绿豆。" > .temp\hello.wav
```

常用参数：

| 参数       | 默认值 | 说明                                                         |
| ---------- | ------ | ------------------------------------------------------------ |
| `--output` | 播放   | 保存到文件；省略且未指定 `--stdout` 时直接播放               |
| `--stdout` | 关闭   | 将编码后的音频写到标准输出，便于管道使用；与 `--output` 互斥 |
| `--format` | `wav`  | 保存文件或写标准输出时的编码格式，直接播放时不使用           |
| `--speed`  | `1.0`  | 语速，范围 0.25–4.0                                          |

直接播放使用系统默认音频输出设备，不经过编码。无法打开设备时会给出提示，可改用 `--output` 或 `--stdout`。

## 核心版 CLI

`lvdou-speech-core` 不带模型。语音模型和 G2P 模型通过参数传入，适合替换模型或做本地实验。

它和 `lvdou-speech` 一样默认直接播放：

```powershell
.\lvdou-speech-core.exe `
  --model .\models\lvdou-89kb.lvd `
  --g2p .\models\g2p.zg2u `
  "你好，我是绿豆。"
```

保存文件时加上 `--output`：

```powershell
.\lvdou-speech-core.exe `
  --model .\models\lvdou-89kb.lvd `
  --g2p .\models\g2p.zg2u `
  --format wav --output .temp\hello.wav `
  "你好，我是绿豆。"
```

直接输入带声调拼音时不需要 G2P：

```powershell
.\lvdou-speech-core.exe --model .\models\lvdou-89kb.lvd --pinyin `
  --format mp3 --output .temp\hello.mp3 "ni3 hao3"
```

## API Server

`lvdou-speech-server` 提供三个端点：`POST /v1/audio/speech`、`GET /v1/models` 和 `GET /health`。

```powershell
.\lvdou-speech-server.exe `
  --model .\models\lvdou-89kb.lvd `
  --g2p .\models\g2p.zg2u `
  --host 127.0.0.1 --port 8080
```

```powershell
curl.exe -X POST http://127.0.0.1:8080/v1/audio/speech `
  -H "Content-Type: application/json" `
  -d '{"model":"lvdou-89kb","input":"你好，世界！","voice":"alloy","response_format":"mp3","speed":1.0}' `
  --output speech.mp3
```

请求字段与 OpenAI 的 TTS 接口对齐：`model`、`input`、`voice`、`response_format`、`speed`、`stream`。`response_format` 默认是 `mp3`。`voice` 只是兼容字段，所有名称都使用同一个基础音色。

`stream: true` 只支持 `response_format: "pcm"`。服务端按句子切分后，通过 SSE 返回 `speech.audio.delta`，最后返回 `speech.audio.done`。模型本身没有帧级流式接口，所以首块延迟取决于第一句的合成时间。

完整字段、错误格式和流式说明见 [docs/api.md](docs/api.md)。

## 模型出处

- 语音模型：[di404/lvdou-tts](https://github.com/di404/lvdou-tts)，仓库内文件为 `models/lvdou-89kb.lvd`。
- 汉字转拼音模型：[di404/zhima-tts](https://github.com/di404/zhima-tts)，仓库内文件为 `models/g2p.zg2u`。
- 模型由本项目作者开发，已随仓库提供，构建 `lvdou-speech` 时会直接编进二进制。

## 构建

需要 Rust stable（项目声明 MSRV 1.88，CI 使用最新 stable）。Linux 构建需要 ALSA 开发库：

```bash
sudo apt-get install -y libasound2-dev pkg-config
```

```powershell
cargo build --release
```

默认构建包含全部六种格式。只保留 WAV 和 PCM 可以大幅缩小可执行文件（Windows 上 `lvdou-speech.exe` 约 0.6 MB）：

```powershell
cargo build --release --no-default-features
```

精简构建下 `--format` 只接受 `wav` 和 `pcm`，传入其他格式会返回错误。需要其他格式时按需启用对应特性，例如只加 MP3：

```powershell
cargo build --release --no-default-features --features mp3
```

生成的文件：

- `target/release/lvdou-speech`（Windows：`lvdou-speech.exe`）
- `target/release/lvdou-speech-core`（Windows：`lvdou-speech-core.exe`）
- `target/release/lvdou-speech-server`（Windows：`lvdou-speech-server.exe`）

### 播放特性

默认构建包含 `playback` 特性，CLI 通过系统默认音频设备直接播放。Linux 上该特性会链接 ALSA，需要安装 `libasound2`；没有 ALSA 的服务器环境可以关闭它，只用保存文件或管道输出：

```bash
cargo build --release --no-default-features --features mp3,aac,flac,opus
```

关闭 `playback` 后不依赖 ALSA，不指定 `--output` 或 `--stdout` 时会提示改用文件或标准输出。

## 发布包

推送 `v*` 标签或手动触发 `Release` 工作流，会为以下平台生成 `full`（全部六种格式）和 `minimal`（仅 WAV/PCM）两套压缩包，并附带 `SHA256SUMS.txt`：

| 平台                | 目标                        | 完整版下载                                                                                                                                          | 精简版下载                                                                                                                                                          |
| ------------------- | --------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Linux x86_64        | `x86_64-unknown-linux-gnu`  | [lvdou-speech-v0.1.0-x86_64-linux.tar.gz](https://github.com/lenML/lvdou-speech/releases/download/v0.1.0/lvdou-speech-v0.1.0-x86_64-linux.tar.gz)   | [lvdou-speech-v0.1.0-x86_64-linux-minimal.tar.gz](https://github.com/lenML/lvdou-speech/releases/download/v0.1.0/lvdou-speech-v0.1.0-x86_64-linux-minimal.tar.gz)   |
| Linux aarch64       | `aarch64-unknown-linux-gnu` | [lvdou-speech-v0.1.0-aarch64-linux.tar.gz](https://github.com/lenML/lvdou-speech/releases/download/v0.1.0/lvdou-speech-v0.1.0-aarch64-linux.tar.gz) | [lvdou-speech-v0.1.0-aarch64-linux-minimal.tar.gz](https://github.com/lenML/lvdou-speech/releases/download/v0.1.0/lvdou-speech-v0.1.0-aarch64-linux-minimal.tar.gz) |
| macOS Intel         | `x86_64-apple-darwin`       | [lvdou-speech-v0.1.0-x86_64-macos.tar.gz](https://github.com/lenML/lvdou-speech/releases/download/v0.1.0/lvdou-speech-v0.1.0-x86_64-macos.tar.gz)   | [lvdou-speech-v0.1.0-x86_64-macos-minimal.tar.gz](https://github.com/lenML/lvdou-speech/releases/download/v0.1.0/lvdou-speech-v0.1.0-x86_64-macos-minimal.tar.gz)   |
| macOS Apple Silicon | `aarch64-apple-darwin`      | [lvdou-speech-v0.1.0-aarch64-macos.tar.gz](https://github.com/lenML/lvdou-speech/releases/download/v0.1.0/lvdou-speech-v0.1.0-aarch64-macos.tar.gz) | [lvdou-speech-v0.1.0-aarch64-macos-minimal.tar.gz](https://github.com/lenML/lvdou-speech/releases/download/v0.1.0/lvdou-speech-v0.1.0-aarch64-macos-minimal.tar.gz) |
| Windows x86_64      | `x86_64-pc-windows-msvc`    | [lvdou-speech-v0.1.0-x86_64-windows.zip](https://github.com/lenML/lvdou-speech/releases/download/v0.1.0/lvdou-speech-v0.1.0-x86_64-windows.zip)     | [lvdou-speech-v0.1.0-x86_64-windows-minimal.zip](https://github.com/lenML/lvdou-speech/releases/download/v0.1.0/lvdou-speech-v0.1.0-x86_64-windows-minimal.zip)     |

校验和：[SHA256SUMS.txt](https://github.com/lenML/lvdou-speech/releases/download/v0.1.0/SHA256SUMS.txt)

每个包内包含三个可执行文件、`models/`（供 `lvdou-speech-core` 与 `lvdou-speech-server` 使用）、`docs/api.md`、`README.md` 和 `LICENSE`。

- Linux 包在 Ubuntu 22.04 上构建，要求 glibc ≥ 2.34。`full` 包需要系统安装 `libasound2`；`minimal` 包不链接 ALSA。
- macOS 包部署目标为 11.0，使用 ad-hoc 签名；从网络下载后如被 Gatekeeper 拦截，可执行 `xattr -dr com.apple.quarantine <目录>`。
- 构建与打包细节见 [docs/packaging.md](docs/packaging.md)。

## 开发与测试

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --release
```

`lvdou-core` 的对拍测试读取 `models/lvdou-89kb.lvd`，G2P 测试读取 `models/g2p.zg2u`。仓库已经包含这两个文件，测试不需要额外下载。

## 项目结构

```
crates/
  lvdou-core/    LVD2 推理、ZG2U G2P、拼音前端、FFT 与 DSP 声码器
  lvdou-audio/   音频编码、文本分句与拼接
  lvdou-cli/     lvdou-speech 与 lvdou-speech-core
  lvdou-server/  lvdou-speech-server（Axum）
```

更细的模块划分见 [docs/architecture.md](docs/architecture.md)。

## 参考项目

- [lvdou-tts](https://github.com/di404/lvdou-tts)：基础模型和推理逻辑
- [second-state/kitten_tts_rs](https://github.com/second-state/kitten_tts_rs)：Rust 原生 TTS 与 OpenAI 兼容服务的工程结构参考。
