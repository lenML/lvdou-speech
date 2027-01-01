//! OpenAI-compatible HTTP service for Lvdou TTS.

use std::convert::Infallible;
use std::path::PathBuf;
use std::sync::Arc;

use anyhow::Result;
use axum::extract::rejection::JsonRejection;
use axum::extract::State;
use axum::http::{header, StatusCode};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use base64::Engine;
use clap::Parser;
use lvdou_audio::{encode_audio, split_sentences, AudioFormat};
use lvdou_core::{Audio, G2pModel, Model, DEFAULT_SEED};
use serde::Deserialize;
use serde_json::json;
use tokio_stream::wrappers::ReceiverStream;
use tracing_subscriber::filter::LevelFilter;

#[derive(Parser, Debug)]
#[command(
    name = "lvdou-speech-server",
    version,
    about = "绿豆 TTS OpenAI 兼容 API 服务"
)]
struct Cli {
    /// 语音模型 .lvd 文件
    #[arg(long, value_name = "FILE")]
    model: PathBuf,
    /// 汉字拼音表 .bin 或 .zg2u 文件；省略时仅支持带声调拼音输入
    #[arg(long, value_name = "FILE")]
    g2p: Option<PathBuf>,
    /// 监听地址
    #[arg(long, default_value = "127.0.0.1")]
    host: String,
    /// 监听端口
    #[arg(long, default_value_t = 8080)]
    port: u16,
}

struct AppState {
    model: Model,
    g2p: Option<G2pModel>,
}

#[derive(Debug)]
struct ApiError {
    status: StatusCode,
    message: String,
    kind: &'static str,
}

impl ApiError {
    fn bad_request(message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::BAD_REQUEST,
            message: message.into(),
            kind: "invalid_request_error",
        }
    }

    fn internal(message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::INTERNAL_SERVER_ERROR,
            message: message.into(),
            kind: "server_error",
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let body = json!({
            "error": {
                "message": self.message,
                "type": self.kind,
                "code": null,
            }
        });
        (self.status, Json(body)).into_response()
    }
}

#[derive(Debug, Deserialize)]
struct SpeechRequest {
    #[serde(default)]
    #[allow(dead_code)]
    model: Option<String>,
    input: String,
    #[serde(default)]
    voice: Option<String>,
    #[serde(default = "default_format")]
    response_format: String,
    #[serde(default = "default_speed")]
    speed: f32,
    #[serde(default)]
    stream: bool,
}

fn default_format() -> String {
    "mp3".to_string()
}
fn default_speed() -> f32 {
    1.0
}

fn validate(req: &SpeechRequest) -> Result<AudioFormat, ApiError> {
    if req.input.trim().is_empty() {
        return Err(ApiError::bad_request("'input' must not be empty"));
    }
    if req.input.chars().count() > 4096 {
        return Err(ApiError::bad_request(
            "'input' is too long (maximum 4096 characters)",
        ));
    }
    if !req.speed.is_finite() || !(0.25..=4.0).contains(&req.speed) {
        return Err(ApiError::bad_request(
            "'speed' must be between 0.25 and 4.0",
        ));
    }
    let format = AudioFormat::parse(&req.response_format).ok_or_else(|| {
        ApiError::bad_request(format!(
            "Unsupported response_format '{}'. Supported formats: {}",
            req.response_format,
            lvdou_audio::SUPPORTED_FORMATS.join(", ")
        ))
    })?;
    if req.stream && format != AudioFormat::Pcm {
        return Err(ApiError::bad_request(
            "Streaming only supports response_format 'pcm'",
        ));
    }
    if let Some(voice) = &req.voice {
        let voice = voice.trim();
        if voice.is_empty()
            || voice.len() > 64
            || !voice
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_'))
        {
            return Err(ApiError::bad_request("'voice' must be a non-empty identifier of up to 64 ASCII letters, digits, '-' or '_'"));
        }
    }
    Ok(format)
}

fn synthesize(state: &AppState, input: &str, speed: f32) -> Result<Audio, ApiError> {
    let reading = if let Some(g2p) = &state.g2p {
        g2p.convert(input)
            .map_err(|error| ApiError::bad_request(format!("G2P conversion failed: {error}")))?
    } else if input.chars().any(|ch| ch.is_alphabetic() && !ch.is_ascii()) {
        return Err(ApiError::bad_request(
            "This server was started without --g2p and only accepts numbered pinyin input",
        ));
    } else {
        input.to_string()
    };
    state
        .model
        .synthesize_pinyin(&reading, speed, DEFAULT_SEED)
        .map_err(|error| ApiError::bad_request(format!("Synthesis failed: {error}")))
}

async fn speech(
    State(state): State<Arc<AppState>>,
    payload: Result<Json<SpeechRequest>, JsonRejection>,
) -> Result<Response, ApiError> {
    let Json(req) = payload.map_err(|error| ApiError::bad_request(error.body_text()))?;
    let format = validate(&req)?;
    let input = req.input;
    let speed = req.speed;
    let stream = req.stream;

    if stream {
        return Ok(stream_pcm(state, input, speed).await);
    }

    let bytes = tokio::task::spawn_blocking(move || -> Result<Vec<u8>, ApiError> {
        let audio = synthesize(&state, &input, speed)?;
        encode_audio(&audio, format)
            .map_err(|error| ApiError::internal(format!("Audio encoding failed: {error}")))
    })
    .await
    .map_err(|error| ApiError::internal(format!("Synthesis task failed: {error}")))??;

    Ok(([(header::CONTENT_TYPE, format.content_type())], bytes).into_response())
}

async fn stream_pcm(state: Arc<AppState>, input: String, speed: f32) -> Response {
    let (sender, receiver) = tokio::sync::mpsc::channel::<Result<Event, Infallible>>(8);
    tokio::task::spawn_blocking(move || {
        let chunks = split_sentences(&input);
        let chunks = if chunks.is_empty() {
            vec![input]
        } else {
            chunks
        };
        let b64 = base64::engine::general_purpose::STANDARD;
        for chunk in chunks {
            let audio = match synthesize(&state, &chunk, speed) {
                Ok(audio) => audio,
                Err(error) => {
                    let event = json!({"type": "error", "error": {"message": error.message, "type": error.kind}});
                    let _ = sender.blocking_send(Ok(Event::default().data(event.to_string())));
                    return;
                }
            };
            let pcm = lvdou_audio::pcm_s16le_bytes(&audio.samples);
            let event = json!({"type": "speech.audio.delta", "delta": b64.encode(pcm)});
            if sender
                .blocking_send(Ok(Event::default().data(event.to_string())))
                .is_err()
            {
                return;
            }
        }
        let _ = sender.blocking_send(Ok(
            Event::default().data(json!({"type": "speech.audio.done"}).to_string())
        ));
    });
    Sse::new(ReceiverStream::new(receiver))
        .keep_alive(KeepAlive::default())
        .into_response()
}

async fn models() -> Json<serde_json::Value> {
    Json(json!({
        "object": "list",
        "data": [{
            "id": "lvdou-89kb",
            "object": "model",
            "created": 0,
            "owned_by": "lenml"
        }]
    }))
}

async fn health(State(state): State<Arc<AppState>>) -> Json<serde_json::Value> {
    Json(json!({
        "status": "ok",
        "sample_rate": lvdou_core::SAMPLE_RATE,
        "g2p_loaded": state.g2p.is_some()
    }))
}

#[tokio::main]
async fn main() -> Result<()> {
    let level = std::env::var("RUST_LOG")
        .ok()
        .and_then(|value| value.trim().parse::<LevelFilter>().ok())
        .unwrap_or(LevelFilter::INFO);
    tracing_subscriber::fmt().with_max_level(level).init();
    let cli = Cli::parse();
    let model = Model::from_file(&cli.model)
        .map_err(|error| anyhow::anyhow!("无法加载语音模型：{error}"))?;
    let g2p = cli
        .g2p
        .as_ref()
        .map(|path| {
            G2pModel::from_file(path).map_err(|error| anyhow::anyhow!("无法加载 G2P 模型：{error}"))
        })
        .transpose()?;
    let state = Arc::new(AppState { model, g2p });
    let app = Router::new()
        .route("/health", get(health))
        .route("/v1/models", get(models))
        .route("/v1/audio/speech", post(speech))
        .with_state(state);
    let listener = tokio::net::TcpListener::bind((cli.host.as_str(), cli.port)).await?;
    tracing::info!("Listening on http://{}:{}", cli.host, cli.port);
    axum::serve(listener, app)
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(input: &str) -> SpeechRequest {
        SpeechRequest {
            model: None,
            input: input.to_string(),
            voice: None,
            response_format: "mp3".to_string(),
            speed: 1.0,
            stream: false,
        }
    }

    #[test]
    fn defaults_to_mp3() {
        let parsed: SpeechRequest = serde_json::from_str(r#"{"input":"ni3 hao3"}"#).unwrap();
        assert_eq!(parsed.response_format, "mp3");
        assert_eq!(parsed.speed, 1.0);
        assert!(!parsed.stream);
    }

    #[test]
    fn rejects_invalid_requests() {
        assert!(validate(&request("   ")).is_err());
        let mut too_fast = request("ni3 hao3");
        too_fast.speed = 9.0;
        assert!(validate(&too_fast).is_err());
        let mut bad_format = request("ni3 hao3");
        bad_format.response_format = "ogg".to_string();
        assert!(validate(&bad_format).is_err());
        let mut stream_wav = request("ni3 hao3");
        stream_wav.response_format = "wav".to_string();
        stream_wav.stream = true;
        assert!(validate(&stream_wav).is_err());
        let mut bad_voice = request("ni3 hao3");
        bad_voice.voice = Some("bad voice!".to_string());
        assert!(validate(&bad_voice).is_err());
    }

    #[test]
    fn accepts_all_enabled_formats() {
        for format in lvdou_audio::SUPPORTED_FORMATS {
            let mut item = request("ni3 hao3");
            item.response_format = (*format).to_string();
            assert!(
                validate(&item).is_ok(),
                "format {format} should be accepted"
            );
        }
    }

    #[test]
    fn stream_requires_pcm() {
        let mut item = request("ni3 hao3");
        item.response_format = "pcm".to_string();
        item.stream = true;
        assert!(validate(&item).is_ok());
    }
}
