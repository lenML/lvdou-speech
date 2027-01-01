# 架构

## 工作区

- `lvdou-core`
  - `bitstream.rs`：LVD2 自适应算术解码与量化张量读取。
  - `model.rs`：模型加载、配置校验、合成编排、WAV/PCM 辅助。
  - `network.rs`：时长预测、音高预测、频谱包络网络。
  - `vocode.rs`：零参数 DSP 声码器（脉冲、噪声、最小相位、FFT、重叠相加）。
  - `fft.rs`、`rng.rs`：固定 1024 点 FFT 与确定性随机数。
  - `frontend.rs`：带声调拼音解析与 LVD 音素表。
  - `g2p.rs`：LVP1/ZG2U 压缩读音表、上下文多音字、数字/英文/变调规则。
- `lvdou-audio`：音频编码（纯 Rust 依赖）、句子切分、静音拼接。
- `lvdou-cli`：两个命令行入口，`lvdou-speech` 内嵌模型，`lvdou-speech-core` 读取外部模型。默认启用 `playback` 特性，通过 `rodio` 直接播放合成后的 `f32` 样本，不经过音频编码；`--output` 保存文件，`--stdout` 输出编码后的音频到管道。关闭 `playback` 后不依赖 `rodio`/`cpal`，Linux 上也不再链接 ALSA。
- `lvdou-server`：`lvdou-speech-server`（Axum + Tokio），读取外部模型。

## 推理流水线

1. 中文文本 -> `G2pModel::convert` -> 带声调拼音（如 `zao3 shang4 hao3 _ ...`）。
2. 拼音 -> `parse_pinyin` -> 音素 id、声调、韵律边界。
3. `network::plan`：音素嵌入 + 编码卷积 -> 每音素帧数（按语速缩放）。
4. `network::pitch`：帧级位置特征 + 音高网络 -> 对数基频 `lf0`。
5. `network::render`：帧特征 + 解码卷积 -> 梅尔/频带包络。
6. `vocode::vocode`：DSP 声码器生成谐波与噪声两路，相加后得到 24 kHz 波形。
7. 音频编码：WAV/PCM/MP3/FLAC/Opus/AAC。

模型是只读 `Model`，每次请求独立分配缓冲；服务端用 `Arc<AppState>` 共享，合成在线程池 `spawn_blocking` 中运行，不使用全局互斥锁。

## 数值对齐

`crates/lvdou-core/tests/reference_parity.rs` 验证：

- 固定输入 `zao3 shang4 hao3 _ jin1 tian1 tian1 qi4 zhen1 bu2 cuo4 _`、seed `0x9E3779B9`。
- 输出长度 61,696 samples。
- RMS 与峰值范围。
- 多个固定采样点与 C++ 参考量化 WAV 相差 ≤ 1 LSB。

G2P 另有 4 个单元测试，覆盖参考示例、数字/全角、空输入和错误头。

## 模型边界

- 语音模型 `LVD2` 与拼音表 `LVP1` 随仓库提供；`lvdou-speech` 编译时内嵌，`lvdou-speech-core` 与 `lvdou-speech-server` 运行时读取。
- 模型无内部流式接口；SSE 在服务端按句切分。
- 当前 `voice` 为兼容字段，所有名称使用同一基础音色。
- 运行时错误分为 `Io`、`ModelFormat`、`InvalidInput`；CLI/服务层再映射为中文或 OpenAI 风格错误。
