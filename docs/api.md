# HTTP API

基础地址示例：`http://127.0.0.1:8080`

## GET /health

返回：

```json
{"status":"ok","sample_rate":24000,"g2p_loaded":true}
```

## GET /v1/models

返回 OpenAI 风格列表：

```json
{"object":"list","data":[{"id":"lvdou-89kb","object":"model","created":0,"owned_by":"lenml"}]}
```

## POST /v1/audio/speech

请求体：

```json
{
  "model": "lvdou-89kb",
  "input": "你好，世界！",
  "voice": "alloy",
  "response_format": "mp3",
  "speed": 1.0,
  "stream": false
}
```

| 字段 | 类型 | 默认 | 说明 |
|---|---|---|---|
| `model` | string | 可省略 | 兼容字段，当前单模型 |
| `input` | string | 必填 | 文本，最大 4096 字符；有 G2P 时可为汉字，无 G2P 时只接受带声调拼音 |
| `voice` | string | 可省略 | 兼容字段，合法 ASCII 标识符即可；所有值使用同一基础音色 |
| `response_format` | string | `mp3` | `mp3`、`wav`、`pcm`、`flac`、`opus`、`aac` |
| `speed` | number | `1.0` | 0.25–4.0 |
| `stream` | bool | `false` | 仅 `pcm` 支持，返回 SSE |

成功时响应 `Content-Type` 对应格式，正文是完整音频字节。错误为 OpenAI 风格：

```json
{"error":{"message":"...","type":"invalid_request_error","code":null}}
```

常见错误：空 `input`、非法 `speed`、未知 `response_format`、`stream=true` 却非 `pcm`、未加载 G2P 时输入非拼音中文。

### SSE

`stream: true` 时每个句子返回一个 `speech.audio.delta`，最后返回 `speech.audio.done`：

```text
data: {"type":"speech.audio.delta","delta":"<base64 signed-16-bit little-endian PCM>"}
data: {"type":"speech.audio.done"}
```

PCM 为 24 kHz 单声道；客户端需自行拼接 base64 解码后的字节。模型本身不提供帧级流式，因此首块延迟取决于第一句合成时间。
