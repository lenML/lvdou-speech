# 打包

## 发布矩阵

`Release` 工作流（`.github/workflows/release.yml`）在推送 `v*` 标签或手动触发时构建以下目标，每个目标产出 `full` 与 `minimal` 两套包：

| 目标 | Runner | 产物 | 说明 |
|---|---|---|---|
| `x86_64-unknown-linux-gnu` | `ubuntu-22.04` | `lvdou-speech-x86_64-linux.tar.gz` | glibc 2.34 基线 |
| `aarch64-unknown-linux-gnu` | `ubuntu-22.04-arm` | `lvdou-speech-aarch64-linux.tar.gz` | glibc 2.34 基线 |
| `x86_64-apple-darwin` | `macos-15-intel` | `lvdou-speech-x86_64-macos.tar.gz` | 部署目标 11.0 |
| `aarch64-apple-darwin` | `macos-15` | `lvdou-speech-aarch64-macos.tar.gz` | 部署目标 11.0 |
| `x86_64-pc-windows-msvc` | `windows-latest` | `lvdou-speech-x86_64-windows.zip` | 无额外运行时依赖 |

`full` 包包含全部六种音频格式与默认播放；`minimal` 包只保留 WAV/PCM，关闭 `playback`，因此不链接 ALSA，也不包含 `rodio`/`cpal`。

## 包内容

```
lvdou-speech-<target>/
  lvdou-speech           # 内嵌模型，默认播放
  lvdou-speech-core      # 外部模型
  lvdou-speech-server    # OpenAI 兼容 API 服务
  models/lvdou-89kb.lvd
  models/g2p.zg2u
  docs/api.md
  README.md
  LICENSE
```

Windows 包为 `.zip`，可执行文件带 `.exe` 后缀。`lvdou-speech` 自带模型；`models/` 供 `lvdou-speech-core` 与 `lvdou-speech-server` 使用。

## Linux

- 在 Ubuntu 22.04 上构建，依赖 glibc 2.34，可运行于 Ubuntu 22.04+、Debian 12+ 等发行版；更老的系统需要自行用对应工具链构建。
- `full` 包中的 `lvdou-speech` 与 `lvdou-speech-core` 动态链接 `libasound.so.2`（Debian/Ubuntu 包名 `libasound2`），缺少时进程无法启动，连 `--help` 都会失败。`lvdou-speech-server` 不依赖 ALSA。
- 不需要播放的服务器环境请使用 `minimal` 包，或自行用 `--no-default-features --features mp3,aac,flac,opus` 构建，此时没有 ALSA 依赖。
- 工作流在打包后会解压并实际运行 `lvdou-speech --format wav` 做冒烟测试。

## macOS

- 两个架构分别在 Intel 与 Apple Silicon 的原生 runner 上构建，不做交叉编译。
- 设置 `MACOSX_DEPLOYMENT_TARGET=11.0`，覆盖 macOS Big Sur 及更新版本。
- 工作流对三个可执行文件执行 `codesign --force --sign -` 做 ad-hoc 签名。没有 Developer ID 与公证，首次从网络下载后 Gatekeeper 可能拦截；可执行 `xattr -dr com.apple.quarantine <解压目录>` 后运行。
- 音频播放使用 CoreAudio，不依赖额外的系统库。
- 打包后会解压并实际运行 `lvdou-speech --format wav` 做冒烟测试。

## Windows

- 使用 `x86_64-pc-windows-msvc` 与 `windows-latest` runner 原生构建。
- 音频播放使用 WASAPI，不依赖额外的系统库。
- 打包后会在 Windows runner 上解压并运行 `lvdou-speech --format wav`。

## 校验

- 每个平台的构建任务生成 `SHA256SUMS.txt`，发布任务合并为一个校验文件随 Release 发布。
- 本地验证结果（Ubuntu 22.04 容器）：`full` 三个二进制约 2.2 / 2.1 / 2.5 MB，`minimal` 约 0.9 / 0.8 / 1.2 MB；`full` 的 `ldd` 显示 `libasound.so.2`，`minimal` 不链接 ALSA。