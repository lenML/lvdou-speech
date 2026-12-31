# 🌱 绿豆 TTS

🦀 用 Rust 写的绿豆 TTS 本地执行器：一个把模型编进程序里的命令行工具，一个可自行接模型的命令行工具，还有一个兼容 OpenAI 接口的本地 API 服务。

[CLI 程序](#cli-program) · [核心版 CLI](#核心版-cli) · [API Server](#api-server) · [模型出处](#模型出处) · [构建](#构建) · [开发与测试](#开发与测试) · [项目结构](#项目结构)

## CLI 程序

`lvdou-speech` 把语音模型和 G2P 模型一起编进可执行文件。Windows 下就是 `lvdou-speech.exe`，不用传 `--model` 或 `--g2p`，也不能切换模型。

```powershell
.\lvdou-speech.exe --format wav --output hello.wav "你好，我是绿豆。"
```

支持的输出格式：`wav`、`pcm`、`mp3`、`flac`、`opus`、`aac`。省略 `--output` 时，音频会写到标准输出。

常用参数：

| 参数 | 默认值 | 说明 |
|---|---|---|
| `--format` | `wav` | 输出格式 |
| `--speed` | `1.0` | 语速，范围 0.25–4.0 |
| `--output` | 标准输出 | 输出文件路径 |

## 核心版 CLI

`lvdou-speech-core` 不带模型。语音模型和 G2P 模型通过参数传入，适合替换模型或做本地实验。

```powershell
.\lvdou-speech-core.exe `
  --model .\models\lvdou-89kb.lvd `
  --g2p .\models\g2p.zg2u `
  --format wav --output hello.wav `
  "你好，我是绿豆。"
```

直接输入带声调拼音时不需要 G2P：

```powershell
.\lvdou-speech-core.exe --model .\models\lvdou-89kb.lvd --pinyin `
  --format mp3 --output hello.mp3 "ni3 hao3"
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

需要 Rust stable（项目声明 MSRV 1.85，CI 使用最新 stable）。

```powershell
cargo build --release
```

生成的文件：

- `target/release/lvdou-speech`（Windows：`lvdou-speech.exe`）
- `target/release/lvdou-speech-core`（Windows：`lvdou-speech-core.exe`）
- `target/release/lvdou-speech-server`（Windows：`lvdou-speech-server.exe`）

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

- [second-state/kitten_tts_rs](https://github.com/second-state/kitten_tts_rs)：Rust 原生 TTS 与 OpenAI 兼容服务的工程结构参考。
