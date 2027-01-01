---
name: lvdou-speech
description: Generate Mandarin speech, singing, voice-changed audio, or rap locally with the lvdou-speech CLI. Use when a user asks an agent to synthesize text into audio with lvdou-speech. This skill covers local CLI audio generation only.
---

# 绿豆 TTS CLI

用 `lvdou-speech` 把文本合成为本地音频。只调用这个 CLI。

## 准备可执行文件

先检查 `lvdou-speech`（Windows 为 `lvdou-speech.exe`）是否已在 `PATH`、当前项目和 `.temp/` 中；找到后运行 `--version` 确认可执行。

如果没有，下载 GitHub 最新 Release 的 **full** 包，不要选文件名带 `-minimal` 的包：

| 系统 | 资产匹配 |
| --- | --- |
| Windows x64 | `*-x86_64-windows.zip` |
| Linux x64 | `*-x86_64-linux.tar.gz` |
| Linux arm64 | `*-aarch64-linux.tar.gz` |
| macOS Intel | `*-x86_64-macos.tar.gz` |
| macOS Apple Silicon | `*-aarch64-macos.tar.gz` |

可以用 `gh release download --repo lenML/lvdou-speech`，也可以读取 `https://api.github.com/repos/lenML/lvdou-speech/releases/latest`，从 `assets` 中按上表选择 `browser_download_url`。文件名包含版本号，因此要按通配模式选择。

把压缩包解到当前项目的 `.temp/lvdou-speech/`；不在项目中时解到系统临时目录。full 包已经包含 CLI 所需的模型，不需要另外下载模型。下文用 `lvdou-speech`（Windows 为 `lvdou-speech.exe`）表示解压后可执行文件的实际路径。

## 生成音频

优先保存为文件，再把文件路径返回给用户。这样即使当前环境没有音频设备也能工作：

```powershell
.\lvdou-speech.exe --format mp3 --output .temp\speech.mp3 "好的，收到"
```

```bash
./lvdou-speech --format mp3 --output .temp/speech.mp3 "好的，收到"
```

可用的 full 构建格式为 `wav`、`pcm`、`mp3`、`flac`、`opus`、`aac`。需要最大兼容性时用 `wav`；需要在聊天中交付时通常用 `mp3`。不要用 `--stdout` 把二进制音频打印到终端。

只有用户明确要求直接播放且当前环境有音频设备时，才省略 `--output`：

```bash
lvdou-speech "好的，收到"
```

普通说话的常用参数：

| 参数 | 用法 |
| --- | --- |
| `--speed 1.2` | 调整语速，范围 0.25–4.0 |
| `--voice robot` | 选择声音预设 |
| `--format wav` | 选择输出格式 |
| `--output path` | 保存到文件 |
| `--stdout` | 输出到管道，不要用于终端展示 |

声音预设：`lvdou`（原声）、`robot`、`child`、`uncle`、`elf`、`drama`、`cold`、`crowd`。还可以用 `--pitch`、`--range`、`--tract`、`--cord`、`--air`、`--shake`、`--crowd` 微调；不确定时优先使用预设，不要凭空编造数值。

## 唱歌

用 `--sing` 给每个音节配一个音，`音名:拍数` 中拍数可以省略。音名支持 `C4`、`F#4`、`Bb3`，也可以写 MIDI 编号：

```bash
lvdou-speech --sing "C4:1 E4:1 G4:2 C5:1" --bpm 104 \
  --format wav --output .temp/song.wav "好的收到"
```

- 每个音节必须有且只有一个音；先按文本音节数核对乐谱。
- `--bpm` 默认 104，范围 20–400。
- 可以同时使用 `--voice robot` 等预设。
- 唱歌时不能使用 `--speed`，速度由 `--bpm` 决定。

## 说唱

用 `--rap` 把歌词按 BPM 排进小节。输入中的换行表示新的一行，一行也可以直接使用：

```bash
lvdou-speech --rap --bpm 96 --format mp3 \
  --output .temp/rap.mp3 "好的收到"
```

说唱默认 96 BPM，保留说话的音高，可以叠加声音预设。唱歌和说唱目前只生成人声，不生成伴奏；`crowd` 只用于普通说话。

## 执行检查

1. 使用不会覆盖已有文件的输出路径，例如在文件名中加入时间戳或简短标题。
2. 检查命令退出码；失败时保留错误信息，不要假装音频已经生成。
3. 检查输出文件存在且非空，再向用户返回绝对路径或可用的文件链接。
4. 如果用户要求播放但系统没有音频设备，改为保存文件并说明原因。
