use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_ID: AtomicU64 = AtomicU64::new(1);
pub fn new_id() -> String {
    format!(
        "{}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis(),
        NEXT_ID.fetch_add(1, Ordering::Relaxed)
    )
}
fn empty_params() -> Value {
    json!({})
}

#[derive(Debug, Clone, Copy, Default, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Wait {
    #[default]
    Completed,
    Accepted,
}
#[derive(Debug, Clone, Copy, Default, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Execution {
    #[default]
    Sequential,
    Parallel,
}
#[derive(Debug, Clone, Copy, Default, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum OnError {
    #[default]
    Stop,
    Continue,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Command {
    #[serde(default = "new_id")]
    pub id: String,
    pub capability: String,
    pub action: String,
    #[serde(default = "empty_params")]
    pub params: Value,
    #[serde(default)]
    pub wait: Wait,
    #[serde(default = "default_timeout")]
    pub timeout_ms: u64,
}
fn default_timeout() -> u64 {
    30_000
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Batch {
    #[serde(default = "new_id")]
    pub id: String,
    #[serde(default)]
    pub execution: Execution,
    #[serde(default)]
    pub on_error: OnError,
    #[serde(default)]
    pub wait: Wait,
    pub commands: Vec<Command>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(untagged)]
pub enum ControlRequest {
    Batch(Batch),
    Single(Command),
}
impl ControlRequest {
    pub fn parse(value: Value) -> Result<Self, ApiError> {
        if value.get("commands").is_some() {
            serde_json::from_value(value).map(Self::Batch)
        } else {
            serde_json::from_value(value).map(Self::Single)
        }
        .map_err(|e| ApiError::invalid(e.to_string()))
    }
    pub fn id(&self) -> &str {
        match self {
            Self::Batch(b) => &b.id,
            Self::Single(c) => &c.id,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Accepted,
    Running,
    Completed,
    Failed,
    PartialFailed,
    Skipped,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApiError {
    pub code: String,
    pub message: String,
}
impl ApiError {
    pub fn new(code: &str, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
        }
    }
    pub fn invalid(message: impl Into<String>) -> Self {
        Self::new("INVALID_REQUEST", message)
    }
    pub fn http_status(&self) -> u16 {
        match self.code.as_str() {
            "INVALID_REQUEST" | "INVALID_PARAMS" | "UNSUPPORTED_WAIT" => 400,
            "UNAUTHORIZED" => 401,
            "UNKNOWN_OPERATION" | "NOT_FOUND" => 404,
            "RESOURCE_BUSY" => 409,
            "CAPACITY_EXCEEDED" => 429,
            "CAPABILITY_UNAVAILABLE" => 503,
            "TIMEOUT" => 504,
            _ => 502,
        }
    }
}
impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}
impl std::error::Error for ApiError {}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Reply {
    pub id: String,
    pub status: Status,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<ApiError>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub results: Option<Vec<Reply>>,
}
impl Reply {
    pub fn ok(id: String, data: Value) -> Self {
        Self {
            id,
            status: Status::Completed,
            data: Some(data),
            error: None,
            results: None,
        }
    }
    pub fn failed(id: String, error: ApiError) -> Self {
        Self {
            id,
            status: Status::Failed,
            data: None,
            error: Some(error),
            results: None,
        }
    }
    pub fn accepted(id: String, op: &str) -> Self {
        Self {
            status: Status::Accepted,
            ..Self::ok(id, json!({"operation_id":op}))
        }
    }
}

#[derive(Debug, Clone)]
pub enum Operation {
    Info,
    Capabilities,
    Diagnose,
    VolumeGet,
    VolumeSet(u8),
    VolumeAdjust(i8),
    MixerGet,
    MixerSet(u8),
    VolumeDuck,
    VolumeUnduck,
    MicGet,
    MicSet(bool),
    Wake(bool),
    NativeAsk(String),
    PlayStatus,
    BootGet,
    Speak(String),
    Play(String),
    Pause,
    Resume,
    Stop,
    LedShow(u8),
    LedHide(u8),
    AudioOutputs,
    Bluetooth(crate::bluetooth::management::Request),
    PcmStart(crate::audio::config::AudioConfig),
    PcmWrite(Vec<u8>),
    PcmStop,
    PcmWriteStream(crate::audio::config::PcmStream, Vec<u8>),
    PcmStopStream(crate::audio::config::PcmStream),
    OperationGet(String),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BluetoothAddress {
    address: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Empty {}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Volume {
    value: u8,
    #[serde(default)]
    channel: VolumeChannel,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct VolumeAdjustment {
    delta: i8,
}
#[derive(Default, Deserialize)]
#[serde(rename_all = "snake_case")]
enum VolumeChannel {
    #[default]
    Master,
    Playback,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct VolumeQuery {
    #[serde(default)]
    channel: VolumeChannel,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Speech {
    text: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PlayParams {
    #[serde(default)]
    url: Option<String>,
    #[serde(default)]
    file: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Led {
    effect_id: u8,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OpId {
    operation_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Pcm {
    data_base64: String,
    #[serde(default)]
    stream: crate::audio::config::PcmStream,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PcmStopParams {
    #[serde(default)]
    stream: crate::audio::config::PcmStream,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Enabled {
    enabled: bool,
}

fn params<T: serde::de::DeserializeOwned>(value: &Value) -> Result<T, ApiError> {
    serde_json::from_value(value.clone())
        .map_err(|e| ApiError::new("INVALID_PARAMS", e.to_string()))
}
fn no_params(value: &Value) -> Result<(), ApiError> {
    params::<Empty>(value).map(|_| ())
}

impl Command {
    pub fn validate(&self) -> Result<Operation, ApiError> {
        use Operation::*;
        if self.id.is_empty() || self.id.len() > 128 || !(1..=86_400_000).contains(&self.timeout_ms)
        {
            return Err(ApiError::invalid(
                "id must contain 1..128 bytes; timeout_ms must be 1..86400000",
            ));
        }
        let op = match (self.capability.as_str(), self.action.as_str()) {
            ("device", "info") => {
                no_params(&self.params)?;
                Info
            }
            ("device", "capabilities") => {
                no_params(&self.params)?;
                Capabilities
            }
            ("device", "diagnose") => {
                no_params(&self.params)?;
                Diagnose
            }
            ("device", "boot") => {
                no_params(&self.params)?;
                BootGet
            }
            ("microphone", "get") => {
                no_params(&self.params)?;
                MicGet
            }
            ("microphone", "set") => MicSet(params::<Enabled>(&self.params)?.enabled),
            ("native_voice", "wake") => Wake(params::<Enabled>(&self.params)?.enabled),
            ("native_voice", "ask") => {
                let p = params::<Speech>(&self.params)?;
                if p.text.trim().is_empty() || p.text.len() > 8192 || p.text.contains('\0') {
                    return Err(ApiError::new("INVALID_PARAMS", "invalid native voice text"));
                }
                NativeAsk(p.text)
            }
            ("playback", "status") => {
                no_params(&self.params)?;
                PlayStatus
            }
            ("volume", "get") => match params::<VolumeQuery>(&self.params)?.channel {
                VolumeChannel::Master => VolumeGet,
                VolumeChannel::Playback => MixerGet,
            },
            ("volume", "set") => {
                let p = params::<Volume>(&self.params)?;
                if p.value > 100 {
                    return Err(ApiError::new("INVALID_PARAMS", "volume must be 0..100"));
                }
                match p.channel {
                    VolumeChannel::Master => VolumeSet(p.value),
                    VolumeChannel::Playback => MixerSet(p.value),
                }
            }
            ("volume", "adjust") => {
                let p = params::<VolumeAdjustment>(&self.params)?;
                if p.delta == 0 || !(-10..=10).contains(&p.delta) {
                    return Err(ApiError::new(
                        "INVALID_PARAMS",
                        "delta must be -10..-1 or 1..10; adjusts master volume",
                    ));
                }
                VolumeAdjust(p.delta)
            }
            ("volume", "duck") => {
                no_params(&self.params)?;
                VolumeDuck
            }
            ("volume", "unduck") => {
                no_params(&self.params)?;
                VolumeUnduck
            }
            ("speech", "speak") => {
                let p = params::<Speech>(&self.params)?;
                if p.text.trim().is_empty() || p.text.len() > 8192 || p.text.contains('\0') {
                    return Err(ApiError::new(
                        "INVALID_PARAMS",
                        "text must contain 1..8192 bytes and no NUL",
                    ));
                }
                Speak(p.text)
            }
            ("playback", "play") => {
                let p = params::<PlayParams>(&self.params)?;
                let source = match (p.url, p.file) {
                    (Some(u), None) => {
                        let parsed = url::Url::parse(&u)
                            .map_err(|e| ApiError::new("INVALID_PARAMS", e.to_string()))?;
                        if !matches!(parsed.scheme(), "http" | "https")
                            || parsed.host_str().is_none()
                        {
                            return Err(ApiError::new(
                                "INVALID_PARAMS",
                                "url must use http or https",
                            ));
                        }
                        u
                    }
                    (None, Some(f)) if f.starts_with('/') => f,
                    _ => {
                        return Err(ApiError::new(
                            "INVALID_PARAMS",
                            "provide either url or absolute file path",
                        ))
                    }
                };
                if source.len() > 4096 || source.contains('\0') {
                    return Err(ApiError::new(
                        "INVALID_PARAMS",
                        "source too long or contains NUL",
                    ));
                }
                // 原生播放器没有可靠播放完成事件，接口仅承诺命令/进程生命周期。
                Play(source)
            }
            ("playback", "pause") => {
                no_params(&self.params)?;
                Pause
            }
            ("playback", "resume") => {
                no_params(&self.params)?;
                Resume
            }
            ("playback", "stop") => {
                no_params(&self.params)?;
                Stop
            }
            ("led", "show" | "hide") => {
                let p = params::<Led>(&self.params)?;
                if p.effect_id == 0 {
                    return Err(ApiError::new("INVALID_PARAMS", "effect_id must be 1..255"));
                }
                if self.action == "show" && p.effect_id == 8 {
                    return Err(ApiError::new("INVALID_PARAMS","effect 8 requires a device-specific RGB argument; not supported by preset-only interface"));
                }
                if self.action == "show" {
                    LedShow(p.effect_id)
                } else {
                    LedHide(p.effect_id)
                }
            }
            (
                "bluetooth",
                "list" | "scan" | "pair" | "connect" | "disconnect" | "forget" | "confirm",
            ) => {
                use crate::bluetooth::management::{Action, Confirmation, Request};
                Bluetooth(match self.action.as_str() {
                    "list" | "scan" => {
                        no_params(&self.params)?;
                        if self.action == "list" {
                            Request::List
                        } else {
                            Request::Scan
                        }
                    }
                    "confirm" => {
                        let confirmation = params::<Confirmation>(&self.params)?;
                        confirmation.validate()?;
                        Request::Confirm(confirmation)
                    }
                    action => {
                        let p = params::<BluetoothAddress>(&self.params)?;
                        let address =
                            crate::bluetooth::normalize_address(&p.address).ok_or_else(|| {
                                ApiError::new("INVALID_PARAMS", "Invalid Bluetooth address")
                            })?;
                        Request::Change(
                            match action {
                                "pair" => Action::Pair,
                                "connect" => Action::Connect,
                                "disconnect" => Action::Disconnect,
                                "forget" => Action::Forget,
                                _ => unreachable!(),
                            },
                            address,
                        )
                    }
                })
            }
            ("audio_output", "list") => {
                no_params(&self.params)?;
                AudioOutputs
            }
            ("pcm", "start") => {
                let p = params::<crate::audio::config::AudioConfig>(&self.params)?;
                if ![8000, 16000, 24000, 44100, 48000].contains(&p.sample_rate)
                    || !(1..=2).contains(&p.channels)
                    || ![16, 24, 32].contains(&p.bits_per_sample)
                    || !(32..=8192).contains(&p.period_size)
                    || p.buffer_size < p.period_size
                    || p.buffer_size > 32768
                    || p.pcm
                        != if p.stream == crate::audio::config::PcmStream::Voice {
                            "notify"
                        } else {
                            "default"
                        }
                {
                    return Err(ApiError::new(
                        "INVALID_PARAMS",
                        "invalid PCM format/buffer; voice uses notify, main/music use default",
                    ));
                }
                PcmStart(p)
            }
            ("pcm", "write") => {
                use base64::Engine;
                let p = params::<Pcm>(&self.params)?;
                let bytes = base64::engine::general_purpose::STANDARD
                    .decode(&p.data_base64)
                    .map_err(|e| ApiError::new("INVALID_PARAMS", e.to_string()))?;
                if bytes.is_empty() || bytes.len() > 32768 {
                    return Err(ApiError::new(
                        "INVALID_PARAMS",
                        "PCM chunk must be 1..32768 bytes",
                    ));
                }
                if p.stream == crate::audio::config::PcmStream::Main {
                    PcmWrite(bytes)
                } else {
                    PcmWriteStream(p.stream, bytes)
                }
            }
            ("pcm", "stop") => {
                let p = params::<PcmStopParams>(&self.params)?;
                if p.stream == crate::audio::config::PcmStream::Main {
                    PcmStop
                } else {
                    PcmStopStream(p.stream)
                }
            }
            ("operation", "get") => {
                if self.wait != Wait::Completed {
                    return Err(ApiError::new(
                        "UNSUPPORTED_WAIT",
                        "operation.get requires completed",
                    ));
                }
                OperationGet(params::<OpId>(&self.params)?.operation_id)
            }
            _ => {
                return Err(ApiError::new(
                    "UNKNOWN_OPERATION",
                    format!("{}.{}", self.capability, self.action),
                ))
            }
        };
        if self.wait == Wait::Accepted
            && matches!(
                op,
                Bluetooth(
                    crate::bluetooth::management::Request::List
                        | crate::bluetooth::management::Request::Confirm(_)
                )
            )
        {
            return Err(ApiError::new(
                "UNSUPPORTED_WAIT",
                "Bluetooth list and confirm require completed wait",
            ));
        }
        if self.timeout_ms > 120_000 && !matches!(op, Speak(_) | Play(_)) {
            return Err(ApiError::invalid(
                "only speech.speak and playback.play permit timeout_ms above 120000",
            ));
        }
        Ok(op)
    }
}
