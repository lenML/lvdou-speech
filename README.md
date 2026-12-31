# 绿豆 TTS 本地执行（Rust）

纯 Rust 实现的绿豆 TTS 推理、命令行与 OpenAI 兼容 API 服务，不依赖 Python、ONNX、C++ 运行时或系统 TTS。输出为 24 kHz 单声道音频。

> 上游模型与 G2P 权重没有提交到本仓库；运行前请使用 `scripts/fetch-models.ps1` 或手动放置到 `models/`。上游仓库当前未声明许可证，且语音模型训练语料 BZNSYP 限非商业用途；再分发或商用前请自行确认授权。

## 能力

- `lvdou-speech`：CLI，支持中文自动转拼音或直接输入带声调拼音，输出 `wav`、`pcm`、`mp3`、`flac`、`opus`、`aac`。
- `lvdou-speech-server`：HTTP 服务，提供 `POST /v1/audio/speech`、`GET /v1/models`、`GET /health`。
- OpenAI 风格请求字段：`model`、`input`、`voice`、`response_format`（默认 `mp3`）、`speed`（0.25–4.0）、`stream`。
- 纯 Rust 依赖：无 `ffmpeg`/`lame`/`espeak-ng` 外部程序；模型权重通过外部路径加载。
- 核心推理与上游 C++ 参考在相同输入、随机种子下输出长度一致，量化音频误差 ≤ 1 LSB，相关系数 > 0.9999999。

## 快速开始

### 1. 获取模型

模型不进入 Git，放到 `models/`（该目录已被 `.gitignore` 排除）：

```powershell
.\scripts\fetch-models.ps1
```

或手动下载并校验：

- `lvdou-89kb.lvd`（89,163 bytes）：
  `https://raw.githubusercontent.com/di404/lvdou-tts/main/models/lvdou-89kb.lvd`
  SHA-256 `B7D9B5D5DAD1D80B877DC22A794DA64B4A0D1B809B554A6D5DFD866049E1A018`
- `g2p.zg2u`（10,318 bytes）：
  `https://raw.githubusercontent.com/di404/lvdou-tts/main/web/models/g2p.zg2u`
  SHA-256 `59E8220039D0D700EECD64B282F7C0DD949EFDB1FF514EE8667D17DFCC5A1CBB`

### 2. 构建

需要 Rust stable（项目声明 MSRV 1.85，部分纯 Rust 音频编码依赖要求更高版本；CI 使用最新 stable）：

```powershell
cargo build --release
```

生成：

- `target/release/lvdou-speech`
- `target/release/lvdou-speech-server`

### 3. CLI

```powershell
.\target\release\lvdou-speech.exe `
  --model .\models\lvdou-89kb.lvd `
  --g2p .\models\g2p.zg2u `
  --format wav --output hello.wav `
  "你好，我是绿豆。"
```

直接输入带声调拼音（不需要 G2P）：

```powershell
.\target\release\lvdou-speech.exe --model .\models\lvdou-89kb.lvd --pinyin `
  --format mp3 --output hello.mp3 "ni3 hao3"
```

省略 `--output` 时把音频二进制写到 stdout（便于管道）。`--format` 支持 `wav/pcm/mp3/flac/opus/aac`。

### 4. API 服务

```powershell
.\target\release\lvdou-speech-server.exe `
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

端点：

| 方法 | 路径 | 说明 |
|---|---|---|
| POST | `/v1/audio/speech` | 合成音频；`response_format` 默认 `mp3` |
| GET | `/v1/models` | 列出当前模型 |
| GET | `/health` | 健康检查，返回采样率与 G2P 是否加载 |

`voice` 仅为 OpenAI 兼容字段；绿豆只有一个基础音色，`alloy/echo/fable/onyx/nova/shimmer/lvdou` 均映射到同一模型音色，不伪造多说话人能力。请求 `voice` 为空或含非法字符时返回 400。

流式：`stream: true` 只支持 `response_format: "pcm"`，按中文/英文句子切分后以 SSE 返回：

```text
data: {"type":"speech.audio.delta","delta":"<base64 PCM>"}
data: {"type":"speech.audio.done"}
```

这是服务端分句流式，不是模型内部帧级流式；每个句子仍需要整句推理。

## 架构

```
crates/
  lvdou-core/    LVD2 模型解析、算术解码、卷积网络、FFT、DSP 声码器、拼音前端、ZG2U G2P
  lvdou-audio/   音频格式编码、文本分句与拼接
  lvdou-cli/     lvdou-speech CLI
  lvdou-server/  lvdou-speech-server（Axum）
```

细节见 [docs/architecture.md](docs/architecture.md) 与 [docs/api.md](docs/api.md)。

## 开发与测试

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --release
```

真实模型的对拍测试会在 `models/lvdou-89kb.lvd` 存在时自动运行；否则跳过，不要求 CI 下载权重。G2P 测试同理读取 `models/zhima-g2p-10kb.zg2u`（或 `LVDOU_G2P_MODEL`）。本地验证可设置：

```powershell
$env:LVDOU_MODEL = "models/lvdou-89kb.lvd"
$env:LVDOU_G2P_MODEL = "models/g2p.zg2u"
cargo test -p lvdou-core --release
```

## 模型与许可

- 本仓库代码为 MIT。
- 上游 `di404/lvdou-tts` 与 `di404/zhima-tts` 当前未提供 LICENSE 文件；语音模型使用标贝 BZNSYP 语料，上游 README 说明该语料限非商业用途。
- 因此本仓库不提交、不内嵌权重，只提供独立 Rust 实现与下载脚本；在取得上游作者明确授权前，不应把模型资产作为 MIT 或商业产品再分发。
