use crate::{
    audio::{
        config::{AudioConfig, PcmStream},
        play::AudioPlayer,
    },
    config::{Config, Hardware},
    device::Device,
    protocol::{ApiError, Operation},
    shell::run_shell,
    speaker::SpeakerManager,
};
use futures_util::future::BoxFuture;
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    sync::Arc,
};
use tokio::sync::{Mutex, OwnedMutexGuard};

pub trait Backend: Send + Sync {
    fn name(&self) -> &'static str;
    fn available(&self, op: &Operation) -> Result<(), ApiError>;
    fn execute<'a>(&'a self, op: &'a Operation) -> BoxFuture<'a, Result<Value, ApiError>>;
}

pub fn executable(program: &str) -> bool {
    use std::os::unix::fs::PermissionsExt;
    let check = |path: &Path| {
        path.metadata()
            .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
    };
    if program.contains('/') {
        return check(Path::new(program));
    }
    std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
        .any(|p| check(&p.join(program)))
}

fn requirements(op: &Operation) -> &'static [&'static str] {
    use Operation::*;
    match op {
        Speak(_) => &["/usr/sbin/tts_play.sh"],
        Play(_) => &["miplayer", "killall"],
        Pause | Resume => &["mphelper", "pidof", "kill"],
        Stop => &["killall", "mphelper"],
        MixerGet | MixerSet(_) | VolumeDuck | VolumeUnduck => &["amixer"],
        VolumeGet | VolumeSet(_) | VolumeAdjust(_) => &["mphelper"],
        LedShow(_) => &["/bin/show_led"],
        LedHide(_) => &["/bin/shut_led"],
        PcmStart(_) | PcmWrite(_) | PcmStop | PcmWriteStream(_, _) | PcmStopStream(_) => &["aplay"],
        MicSet(_) | Wake(_) | NativeAsk(_) => &["ubus"],
        PlayStatus => &["mphelper"],
        BootGet => &["fw_env"],
        _ => &[],
    }
}

struct PcmSession {
    output: Option<Arc<OwnedMutexGuard<()>>>,
    player: Arc<AudioPlayer>,
    config: AudioConfig,
}
pub struct NativeBackend {
    bluetooth: crate::bluetooth::management::Manager,
    config: Config,
    device: Device,
    output: Arc<Mutex<()>>,
    pcm: Mutex<BTreeMap<PcmStream, PcmSession>>,
    volume: Mutex<Option<u8>>,
    led: Mutex<()>,
}
impl NativeBackend {
    pub fn new(config: Config) -> Self {
        Self {
            device: Device::new(config.device.clone()),
            bluetooth: crate::bluetooth::management::Manager::new(crate::bluetooth::bluez::Bluez),
            config,
            output: Arc::new(Mutex::new(())),
            pcm: Mutex::new(BTreeMap::new()),
            volume: Mutex::new(None),
            led: Mutex::new(()),
        }
    }
    async fn start_pcm(&self, config: &AudioConfig) -> Result<Value, ApiError> {
        let mut playback = config.clone();
        if let PcmStream::Bluetooth(address) = config.stream {
            if self.config.hardware != Hardware::Alsa {
                return Err(ApiError::new(
                    "CAPABILITY_UNAVAILABLE",
                    "Bluetooth output backend unavailable",
                ));
            }
            let outputs = crate::bluetooth::list().await.map_err(native_error)?;
            if !outputs.iter().any(|output| output.id == config.stream) {
                return Err(ApiError::new(
                    "RESOURCE_BUSY",
                    "Bluetooth output is offline",
                ));
            }
            playback.pcm = crate::bluetooth::pcm(address);
        }
        let bluetooth = matches!(config.stream, PcmStream::Bluetooth(_));
        let mut sessions = self.pcm.lock().await;
        let onboard = sessions.values().find_map(|session| session.output.clone());
        if sessions.len() >= 16
            || sessions.contains_key(&config.stream)
            || (!bluetooth
                && onboard.is_some()
                && (config.stream == PcmStream::Main || sessions.contains_key(&PcmStream::Main)))
        {
            return Err(ApiError::new(
                "RESOURCE_BUSY",
                "PCM stream is active or conflicts with legacy output",
            ));
        }
        let output = if bluetooth || onboard.is_some() {
            if bluetooth {
                None
            } else {
                onboard
            }
        } else {
            Some(Arc::new(self.output.clone().try_lock_owned().map_err(
                |_| ApiError::new("RESOURCE_BUSY", "audio output is busy"),
            )?))
        };
        let player = Arc::new(AudioPlayer::new());
        player
            .start(Some(playback))
            .await
            .map_err(|e| ApiError::new("DEVICE_COMMAND_FAILED", e.to_string()))?;
        sessions.insert(
            config.stream,
            PcmSession {
                output,
                player,
                config: config.clone(),
            },
        );
        Ok(
            json!({"completion":"process_started","stream":config.stream,"pcm":config.pcm,"state_verified":false}),
        )
    }
    async fn write_pcm(&self, stream: PcmStream, bytes: &[u8]) -> Result<Value, ApiError> {
        let sessions = self.pcm.lock().await;
        let session = sessions
            .get(&stream)
            .ok_or_else(|| ApiError::new("RESOURCE_BUSY", "PCM session not started"))?;
        let align =
            usize::from(session.config.channels) * usize::from(session.config.bits_per_sample / 8);
        if !bytes.len().is_multiple_of(align) {
            return Err(ApiError::new(
                "INVALID_PARAMS",
                "PCM chunk is not frame aligned",
            ));
        }
        let player = session.player.clone();
        drop(sessions);
        player
            .play(bytes.to_vec())
            .await
            .map_err(|e| ApiError::new("DEVICE_COMMAND_FAILED", e.to_string()))?;
        Ok(json!({"bytes_queued":bytes.len(),"completion":"queued","stream":stream}))
    }
    async fn stop_pcm(&self, stream: Option<PcmStream>) -> Result<Value, ApiError> {
        let mut sessions = self.pcm.lock().await;
        let stopped: Vec<_> = match stream {
            Some(id) => sessions.remove(&id).into_iter().collect(),
            None => std::mem::take(&mut *sessions).into_values().collect(),
        };
        let mut error = None;
        for session in &stopped {
            if let Err(e) = session.player.stop().await {
                error.get_or_insert(e);
            }
        }
        if let Some(e) = error {
            return Err(ApiError::new("DEVICE_COMMAND_FAILED", e.to_string()));
        }
        Ok(json!({"completion":"process_stopped","stream":stream}))
    }
    async fn mixer_get(&self) -> Result<u8, ApiError> {
        let text = checked(&self.config.playback_volume_get_command).await?;
        parse_volume(&text)
    }
    async fn mixer_set(&self, value: u8) -> Result<(), ApiError> {
        let script = self
            .config
            .playback_volume_set_command
            .replace("{value}", shell_words::quote(&value.to_string()).as_ref());
        checked(&script).await?;
        Ok(())
    }
    async fn master_get(&self) -> Result<u8, ApiError> {
        let text = checked(&self.config.volume_get_command).await?;
        let value = text.trim().parse::<u8>().map_err(|_| {
            ApiError::new(
                "DEVICE_COMMAND_FAILED",
                "volume command returned invalid volume",
            )
        })?;
        if value > 100 {
            return Err(ApiError::new(
                "DEVICE_COMMAND_FAILED",
                "master volume out of range",
            ));
        }
        Ok(value)
    }
    async fn master_set(&self, value: u8) -> Result<(), ApiError> {
        checked(
            &self
                .config
                .volume_set_command
                .replace("{value}", shell_words::quote(&value.to_string()).as_ref()),
        )
        .await?;
        Ok(())
    }
}

pub fn parse_volume(text: &str) -> Result<u8, ApiError> {
    for part in text.split('[').skip(1) {
        if let Some((number, _)) = part.split_once("%]") {
            if let Ok(n) = number.parse::<u8>() {
                if n <= 100 {
                    return Ok(n);
                }
            }
        }
    }
    Err(ApiError::new(
        "DEVICE_COMMAND_FAILED",
        "amixer returned no valid percentage",
    ))
}

/// stock tts_play.sh 将参数直接插入 JSON 字符串；先编码内容，避免引号/换行损坏 ubus 请求。
pub fn encode_stock_tts(text: &str) -> String {
    let encoded = serde_json::to_string(text).expect("string serialization cannot fail");
    let content = &encoded[1..encoded.len() - 1];
    if let Some(rest) = content.strip_prefix('-') {
        format!("\\u002d{rest}")
    } else {
        content.to_owned()
    }
}

async fn checked(script: &str) -> Result<String, ApiError> {
    let output = run_shell(script)
        .await
        .map_err(|e| ApiError::new("DEVICE_COMMAND_FAILED", e.to_string()))?;
    if output.exit_code != 0 {
        return Err(ApiError::new(
            "DEVICE_COMMAND_FAILED",
            format!("exit={}: {}", output.exit_code, output.stderr.trim()),
        ));
    }
    if let Ok(value) = serde_json::from_str::<Value>(&output.stdout) {
        if value
            .get("code")
            .and_then(Value::as_i64)
            .is_some_and(|code| code != 0)
        {
            return Err(ApiError::new(
                "DEVICE_COMMAND_FAILED",
                format!("native service rejected command: {}", output.stdout.trim()),
            ));
        }
    }
    Ok(output.stdout)
}
fn native_error(e: anyhow::Error) -> ApiError {
    ApiError::new("DEVICE_COMMAND_FAILED", e.to_string())
}

fn require_success(result: Result<bool, crate::base::AppError>) -> Result<(), ApiError> {
    match result {
        Ok(true) => Ok(()),
        Ok(false) => Err(ApiError::new(
            "DEVICE_COMMAND_FAILED",
            "native command did not acknowledge success",
        )),
        Err(e) => Err(ApiError::new("DEVICE_COMMAND_FAILED", e.to_string())),
    }
}

impl Backend for NativeBackend {
    fn name(&self) -> &'static str {
        "native"
    }
    fn available(&self, op: &Operation) -> Result<(), ApiError> {
        if matches!(op, Operation::AudioOutputs | Operation::Bluetooth(_))
            && self.config.hardware != Hardware::Alsa
        {
            return Err(ApiError::new(
                "CAPABILITY_UNAVAILABLE",
                "Bluetooth output backend unavailable",
            ));
        }
        if matches!(op, Operation::Wake(_) | Operation::NativeAsk(_))
            && !self.config.native_voice_control_enabled
        {
            return Err(ApiError::new(
                "CAPABILITY_UNAVAILABLE",
                "native voice controls disabled for speech takeover",
            ));
        }
        if matches!(op, Operation::LedShow(_) | Operation::LedHide(_))
            && !self.config.device.led_enabled
        {
            return Err(ApiError::new(
                "CAPABILITY_UNAVAILABLE",
                "LED disabled in device profile",
            ));
        }
        let required = if self.config.hardware == Hardware::Alsa {
            use Operation::*;
            match op {
                Info | Capabilities | Diagnose | Stop | OperationGet(_) => &[][..],
                AudioOutputs | Bluetooth(_) => &["bluetoothctl", "bluealsa-aplay"][..],
                VolumeGet | VolumeSet(_) | VolumeAdjust(_) | MixerGet | MixerSet(_)
                | VolumeDuck | VolumeUnduck => &["amixer"][..],
                PcmStart(_) | PcmWrite(_) | PcmStop | PcmWriteStream(_, _) | PcmStopStream(_) => {
                    &["aplay"][..]
                }
                _ => return Err(ApiError::new(
                    "CAPABILITY_UNAVAILABLE",
                    "operation requires Xiaomi firmware; ALSA profile supports PCM and volume only",
                )),
            }
        } else {
            requirements(op)
        };
        let missing: Vec<_> = required
            .iter()
            .filter(|p| !executable(p))
            .copied()
            .collect();
        if missing.is_empty() {
            Ok(())
        } else {
            Err(ApiError::new(
                "CAPABILITY_UNAVAILABLE",
                format!("missing commands: {}", missing.join(", ")),
            ))
        }
    }
    fn execute<'a>(&'a self, op: &'a Operation) -> BoxFuture<'a, Result<Value, ApiError>> {
        Box::pin(async move {
            self.available(op)?;
            use Operation::*;
            let result = match op {
                Info => {
                    let mut info = device_info("native");
                    info["hardware"] = json!(self.config.hardware);
                    info["button_events"] = json!(self.config.buttons.is_some());
                    if self.config.buttons.is_some() {
                        info["event_clock_ms"] = json!(crate::buttons::clock_ms());
                        info["event_epoch"] = json!(crate::buttons::epoch());
                    }
                    info["native_voice_control_enabled"] =
                        json!(self.config.native_voice_control_enabled);
                    if executable("micocfg_model") {
                        if let Ok(model) = SpeakerManager::get_device_model().await {
                            info["model"] = json!(model);
                        }
                    }
                    info
                }
                MicGet => {
                    json!({"state":SpeakerManager::get_mic_status().await.map_err(|e|ApiError::new("DEVICE_COMMAND_FAILED",e.to_string()))?,"source":"/tmp/mipns/mute","state_verified":false})
                }
                MicSet(enabled) => {
                    let ok = if *enabled {
                        SpeakerManager::mic_on().await
                    } else {
                        SpeakerManager::mic_off().await
                    };
                    require_success(ok)?;
                    json!({"enabled":enabled,"completion":"native_command_ack"})
                }
                Wake(enabled) => {
                    require_success(SpeakerManager::wake_up(*enabled).await)?;
                    json!({"enabled":enabled,"completion":"native_command_ack"})
                }
                NativeAsk(text) => {
                    require_success(SpeakerManager::ask_xiaoai(text).await)?;
                    json!({"completion":"native_command_ack","cloud_action":true})
                }
                PlayStatus => {
                    json!({"state":SpeakerManager::get_play_status().await.map_err(|e|ApiError::new("DEVICE_COMMAND_FAILED",e.to_string()))?,"source":"mphelper mute_stat","covers_all_outputs":false})
                }
                BootGet => {
                    json!({"boot":SpeakerManager::get_boot().await.map_err(|e|ApiError::new("DEVICE_COMMAND_FAILED",e.to_string()))?})
                }
                Diagnose => {
                    let commands: &[&str] = if self.config.hardware == Hardware::Alsa {
                        &["amixer", "aplay"]
                    } else {
                        &[
                            "/usr/sbin/tts_play.sh",
                            "miplayer",
                            "mphelper",
                            "amixer",
                            "/bin/show_led",
                            "/bin/shut_led",
                            "aplay",
                            "ubus",
                        ]
                    };
                    let mut inputs = Vec::new();
                    if let Ok(entries) = std::fs::read_dir("/sys/class/input") {
                        for entry in entries.flatten().take(32) {
                            if let Some(name) = entry
                                .file_name()
                                .to_str()
                                .filter(|name| name.starts_with("event"))
                            {
                                let label =
                                    std::fs::read_to_string(entry.path().join("device/name")).ok();
                                inputs.push(json!({"device":format!("/dev/input/{name}"),"name":label.map(|s|s.trim().chars().take(128).collect::<String>())}));
                            }
                        }
                    }
                    json!({"backend":"native","hardware":self.config.hardware,"hardware_verified":false,
                        "commands":commands.iter().map(|p|json!({"command":p,"present":executable(p)})).collect::<Vec<_>>(),
                        "buttons":self.config.buttons,"input_devices":inputs,
                        "speech_socket_present":Path::new("/tmp/mico_aivs_lab/usock/speech.usock").exists()})
                }
                VolumeGet => {
                    let _guard = self.volume.lock().await;
                    json!({"value":self.master_get().await?,"channel":"master"})
                }
                VolumeSet(value) => {
                    let _guard = self.volume.lock().await;
                    self.master_set(*value).await?;
                    let actual = self.master_get().await?;
                    if actual != *value {
                        return Err(ApiError::new("DEVICE_COMMAND_FAILED",format!("master volume readback differs: requested {value}, actual {actual}; not retried")));
                    }
                    json!({"value":actual,"channel":"master","state_verified":false,"logical_volume_verified":true,"source":if self.config.hardware == Hardware::Alsa {"amixer"} else {"mphelper"},"mixer_state_verified":false})
                }
                VolumeAdjust(delta) => {
                    let _guard = self.volume.lock().await;
                    let before = self.master_get().await?;
                    let value = (i16::from(before) + i16::from(*delta)).clamp(0, 100) as u8;
                    self.master_set(value).await?;
                    let actual = self.master_get().await?;
                    if actual != value {
                        return Err(ApiError::new(
                            "DEVICE_COMMAND_FAILED",
                            "master volume readback differs; not retried",
                        ));
                    }
                    json!({"channel":"master","previous":before,"value":actual,"logical_volume_verified":true,"state_verified":false})
                }
                MixerGet => {
                    let _guard = self.volume.lock().await;
                    json!({"value":self.mixer_get().await?,"channel":"playback","mixer":if self.config.hardware == Hardware::Alsa {"Xiaoai Music"} else {"mysoftvol"}})
                }
                MixerSet(value) => {
                    let mut saved = self.volume.lock().await;
                    self.mixer_set(*value).await?;
                    // 显式设置音量覆盖 duck 的恢复目标，避免稍后恢复到旧值。
                    if saved.is_some() {
                        *saved = Some(*value);
                    }
                    json!({"value":value,"channel":"playback","mixer":if self.config.hardware == Hardware::Alsa {"Xiaoai Music"} else {"mysoftvol"}})
                }
                VolumeDuck => {
                    let mut saved = self.volume.lock().await;
                    if saved.is_none() {
                        let previous = self.mixer_get().await?;
                        self.mixer_set(previous.min(25)).await?;
                        *saved = Some(previous);
                    }
                    json!({"ducked":true,"restore_value":*saved})
                }
                VolumeUnduck => {
                    let mut saved = self.volume.lock().await;
                    if let Some(value) = *saved {
                        self.mixer_set(value).await?;
                        *saved = None;
                    }
                    json!({"ducked":false})
                }
                Speak(text) => {
                    let _guard = self
                        .output
                        .clone()
                        .try_lock_owned()
                        .map_err(|_| ApiError::new("RESOURCE_BUSY", "audio output is busy"))?;
                    let text = if self.config.tts_escape_json {
                        encode_stock_tts(text)
                    } else {
                        text.clone()
                    };
                    self.device.speak(&text).await.map_err(native_error)?;
                    json!({"completion":"process_exit","audible_completion_verified":false})
                }
                Play(source) => {
                    let _guard = self
                        .output
                        .clone()
                        .try_lock_owned()
                        .map_err(|_| ApiError::new("RESOURCE_BUSY", "audio output is busy"))?;
                    self.device.play_url(source).await.map_err(native_error)?;
                    json!({"completion":"process_exit","audible_completion_verified":false})
                }
                Pause => {
                    self.device.pause_audio().await.map_err(native_error)?;
                    json!({"completion":"command_exit","state_verified":false})
                }
                Resume => {
                    self.device.resume_audio().await.map_err(native_error)?;
                    json!({"completion":"command_exit","state_verified":false})
                }
                Stop => {
                    // 不等待 output 锁，才能打断正在进行的 TTS / miplayer。
                    self.stop_pcm(None).await?;
                    if self.config.hardware != Hardware::Alsa {
                        self.device.stop_audio().await.map_err(native_error)?;
                    }
                    json!({"scope":"all_device_output","completion":"command_exit","state_verified":false})
                }
                LedShow(id) => {
                    let _guard = self.led.lock().await;
                    self.device.show_led(*id).await.map_err(native_error)?;
                    json!({"effect_id":id,"visible":true,"state_verified":false})
                }
                LedHide(id) => {
                    let _guard = self.led.lock().await;
                    self.device.shut_led(*id).await.map_err(native_error)?;
                    json!({"effect_id":id,"visible":false,"state_verified":false})
                }
                Bluetooth(request) => self.bluetooth.execute(request).await?,
                AudioOutputs => {
                    json!({"outputs":crate::bluetooth::list().await.map_err(native_error)?})
                }
                PcmStart(config) => self.start_pcm(config).await?,
                PcmWrite(bytes) => self.write_pcm(PcmStream::Main, bytes).await?,
                PcmWriteStream(stream, bytes) => self.write_pcm(*stream, bytes).await?,
                PcmStop => self.stop_pcm(Some(PcmStream::Main)).await?,
                PcmStopStream(stream) => self.stop_pcm(Some(*stream)).await?,
                _ => {
                    return Err(ApiError::new(
                        "UNKNOWN_OPERATION",
                        "operation handled by dispatcher",
                    ))
                }
            };
            Ok(result)
        })
    }
}

pub fn device_info(backend: &str) -> Value {
    fn read(path: &str) -> Option<String> {
        std::fs::read_to_string(path).ok().map(|s| {
            s.chars()
                .take(4096)
                .collect::<String>()
                .trim_matches(|c: char| c == '\0' || c.is_whitespace())
                .into()
        })
    }
    json!({"service":"xiaoai-device","version":env!("CARGO_PKG_VERSION"),"backend":backend,"os":std::env::consts::OS,"arch":std::env::consts::ARCH,"model":read("/tmp/sysinfo/model").or_else(||read("/proc/device-tree/model")),"firmware":read("/etc/os-release"),"uptime":read("/proc/uptime"),"hardware_verified":false,"pcm_streams":["main","music","voice"]})
}

/// 显式 --mock 模式用于协议联调；响应始终标记 simulated。
#[derive(Default)]
pub struct MockBackend {
    state: Mutex<MockState>,
}
#[derive(Default)]
struct MockState {
    volume: u8,
    mixer: u8,
    saved: Option<u8>,
    pcm: BTreeSet<PcmStream>,
}
impl Backend for MockBackend {
    fn name(&self) -> &'static str {
        "mock"
    }
    fn available(&self, op: &Operation) -> Result<(), ApiError> {
        if matches!(op, Operation::Bluetooth(_)) {
            return Err(ApiError::new(
                "CAPABILITY_UNAVAILABLE",
                "Bluetooth management requires a native BlueZ adapter",
            ));
        }
        Ok(())
    }
    fn execute<'a>(&'a self, op: &'a Operation) -> BoxFuture<'a, Result<Value, ApiError>> {
        Box::pin(async move {
            use Operation::*;
            if matches!(op, Speak(_) | Play(_)) {
                tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            }
            let mut state = self.state.lock().await;
            let mut result = match op {
                Info => device_info("mock"),
                Diagnose => json!({"backend":"mock","hardware_verified":false}),
                VolumeGet => json!({"value":state.volume}),
                VolumeSet(v) => {
                    state.volume = *v;
                    json!({"value":v,"channel":"master"})
                }
                VolumeAdjust(delta) => {
                    let previous = state.volume;
                    state.volume = (i16::from(previous) + i16::from(*delta)).clamp(0, 100) as u8;
                    json!({"channel":"master","previous":previous,"value":state.volume})
                }
                MixerGet => json!({"value":state.mixer,"channel":"playback"}),
                MixerSet(v) => {
                    state.mixer = *v;
                    if state.saved.is_some() {
                        state.saved = Some(*v);
                    }
                    json!({"value":v})
                }
                VolumeDuck => {
                    if state.saved.is_none() {
                        state.saved = Some(state.mixer);
                        state.mixer = state.mixer.min(25);
                    }
                    json!({"ducked":true})
                }
                VolumeUnduck => {
                    if let Some(v) = state.saved.take() {
                        state.mixer = v;
                    }
                    json!({"ducked":false})
                }
                PcmStart(config) => {
                    if state.pcm.contains(&config.stream)
                        || (!state.pcm.is_empty()
                            && (config.stream == PcmStream::Main
                                || state.pcm.contains(&PcmStream::Main)))
                    {
                        return Err(ApiError::new("RESOURCE_BUSY", "PCM already active"));
                    }
                    state.pcm.insert(config.stream);
                    json!({"started":true,"stream":config.stream})
                }
                PcmWrite(bytes) | PcmWriteStream(PcmStream::Main, bytes) => {
                    if !state.pcm.contains(&PcmStream::Main) {
                        return Err(ApiError::new("RESOURCE_BUSY", "PCM not started"));
                    }
                    json!({"bytes_queued":bytes.len()})
                }
                PcmWriteStream(stream, bytes) => {
                    if !state.pcm.contains(stream) {
                        return Err(ApiError::new("RESOURCE_BUSY", "PCM not started"));
                    }
                    json!({"bytes_queued":bytes.len(),"stream":stream})
                }
                Stop => {
                    state.pcm.clear();
                    json!({"stopped":true})
                }
                PcmStop => {
                    state.pcm.remove(&PcmStream::Main);
                    json!({"stopped":true})
                }
                PcmStopStream(stream) => {
                    state.pcm.remove(stream);
                    json!({"stopped":true,"stream":stream})
                }
                _ => json!({"completion":"simulated"}),
            };
            result["simulated"] = json!(true);
            Ok(result)
        })
    }
}

/// 每项操作公开参数 JSON Schema；MCP 可据此生成工具。
pub fn catalogue(backend: &dyn Backend) -> Value {
    let empty = json!({"type":"object","properties":{},"additionalProperties":false});
    let object = |properties: Value, required: Vec<&str>| json!({"type":"object","properties":properties,"required":required,"additionalProperties":false});
    let text = json!({"type":"string","minLength":1,"maxLength":8192});
    let stream = json!({"type":"string","pattern":"^(main|music|voice|bt-[a-f0-9]{12})$"});
    let mut entries: Vec<(&str, &str, Operation, Value)> = vec![
        ("device", "info", Operation::Info, empty.clone()),
        (
            "device",
            "capabilities",
            Operation::Capabilities,
            empty.clone(),
        ),
        ("device", "diagnose", Operation::Diagnose, empty.clone()),
        ("device", "boot", Operation::BootGet, empty.clone()),
        (
            "audio_output",
            "list",
            Operation::AudioOutputs,
            empty.clone(),
        ),
        ("microphone", "get", Operation::MicGet, empty.clone()),
        (
            "microphone",
            "set",
            Operation::MicSet(true),
            object(json!({"enabled":{"type":"boolean"}}), vec!["enabled"]),
        ),
        (
            "native_voice",
            "wake",
            Operation::Wake(true),
            object(json!({"enabled":{"type":"boolean"}}), vec!["enabled"]),
        ),
        (
            "native_voice",
            "ask",
            Operation::NativeAsk(String::new()),
            object(json!({"text":text.clone()}), vec!["text"]),
        ),
        (
            "volume",
            "get",
            Operation::VolumeGet,
            object(
                json!({"channel":{"enum":["master","playback"],"default":"master"}}),
                vec![],
            ),
        ),
        (
            "volume",
            "set",
            Operation::VolumeSet(0),
            object(
                json!({"value":{"type":"integer","minimum":0,"maximum":100},"channel":{"enum":["master","playback"],"default":"master"}}),
                vec!["value"],
            ),
        ),
        (
            "volume",
            "adjust",
            Operation::VolumeAdjust(5),
            object(
                json!({"delta":{"type":"integer","minimum":-10,"maximum":10,"description":"Relative master-volume step; zero is rejected. Reads live volume atomically, clamps to 0..100."}}),
                vec!["delta"],
            ),
        ),
        ("volume", "duck", Operation::VolumeDuck, empty.clone()),
        ("volume", "unduck", Operation::VolumeUnduck, empty.clone()),
        (
            "speech",
            "speak",
            Operation::Speak(String::new()),
            object(json!({"text":text}), vec!["text"]),
        ),
        (
            "playback",
            "play",
            Operation::Play(String::new()),
            json!({"type":"object","properties":{"url":{"type":"string","pattern":"^https?://","maxLength":4096},"file":{"type":"string","pattern":"^/","maxLength":4096}},"oneOf":[{"required":["url"]},{"required":["file"]}],"additionalProperties":false}),
        ),
        ("playback", "pause", Operation::Pause, empty.clone()),
        ("playback", "status", Operation::PlayStatus, empty.clone()),
        ("playback", "resume", Operation::Resume, empty.clone()),
        ("playback", "stop", Operation::Stop, empty.clone()),
        (
            "led",
            "show",
            Operation::LedShow(1),
            object(
                json!({"effect_id":{"type":"integer","minimum":1,"maximum":255,"not":{"const":8}}}),
                vec!["effect_id"],
            ),
        ),
        (
            "led",
            "hide",
            Operation::LedHide(1),
            object(
                json!({"effect_id":{"type":"integer","minimum":1,"maximum":255}}),
                vec!["effect_id"],
            ),
        ),
        (
            "pcm",
            "start",
            Operation::PcmStart((*crate::audio::config::AUDIO_CONFIG).clone()),
            object(
                json!({"stream":stream,"pcm":{"enum":["default","notify"]},"channels":{"type":"integer","minimum":1,"maximum":2},"bits_per_sample":{"enum":[16,24,32]},"sample_rate":{"enum":[8000,16000,24000,44100,48000]},"period_size":{"type":"integer","minimum":32,"maximum":8192},"buffer_size":{"type":"integer","minimum":32,"maximum":32768}}),
                vec![
                    "pcm",
                    "channels",
                    "bits_per_sample",
                    "sample_rate",
                    "period_size",
                    "buffer_size",
                ],
            ),
        ),
        (
            "pcm",
            "write",
            Operation::PcmWrite(vec![]),
            object(
                json!({"stream":stream,"data_base64":{"type":"string","maxLength":43692}}),
                vec!["data_base64"],
            ),
        ),
        (
            "pcm",
            "stop",
            Operation::PcmStop,
            object(json!({"stream":stream}), vec![]),
        ),
        (
            "operation",
            "get",
            Operation::OperationGet(String::new()),
            object(
                json!({"operation_id":{"type":"string"}}),
                vec!["operation_id"],
            ),
        ),
    ];
    use crate::bluetooth::management::{Action, Confirmation, Request};
    entries.extend([
        ("bluetooth", "list", Operation::Bluetooth(Request::List), empty.clone()),
        ("bluetooth", "scan", Operation::Bluetooth(Request::Scan), empty.clone()),
        ("bluetooth", "confirm", Operation::Bluetooth(Request::Confirm(Confirmation {
            challenge_id: String::new(), accept: false, pin: None
        })), object(json!({"challenge_id":{"type":"string"},"accept":{"type":"boolean"},"pin":{"type":"string","maxLength":16}}), vec!["challenge_id","accept"])),
    ]);
    for (action, operation) in [
        ("pair", Action::Pair),
        ("connect", Action::Connect),
        ("disconnect", Action::Disconnect),
        ("forget", Action::Forget),
    ] {
        entries.push(("bluetooth", action, Operation::Bluetooth(Request::Change(operation, String::new())),
            object(json!({"address":{"type":"string","pattern":"^([0-9a-fA-F]{2}:){5}[0-9a-fA-F]{2}$"}}), vec!["address"])));
    }
    json!({"protocol_version":"1","backend":backend.name(),"hardware_verified":false,"operations":entries.into_iter().map(|(capability,action,op,schema)|{
        let error=backend.available(&op).err();
        json!({"capability":capability,"action":action,"available":error.is_none(),"unavailable_reason":error,"params_schema":schema,"wait":if capability=="operation" || (capability=="bluetooth"&&matches!(action,"list"|"confirm")) {vec!["completed"]}else{vec!["completed","accepted"]},"completion_semantics":"command_or_process_exit; not guaranteed audible completion"})
    }).collect::<Vec<_>>(),"reserved":[{"capability":"speech_frontend","available":false,"reason":"managed by xiaoai-audio-client; HTTP frontend bridge unavailable"},{"capability":"infrared","available":false,"reason":"requires device-specific verification"}]})
}

#[cfg(test)]
mod alsa_tests {
    use super::*;

    #[tokio::test]
    async fn relative_volume_clamps_and_validates_steps() {
        let backend = MockBackend::default();
        backend.execute(&Operation::VolumeSet(98)).await.unwrap();
        assert_eq!(
            backend.execute(&Operation::VolumeAdjust(5)).await.unwrap()["value"],
            100
        );
        assert_eq!(
            backend.execute(&Operation::VolumeAdjust(-5)).await.unwrap()["value"],
            95
        );
        backend.execute(&Operation::VolumeSet(2)).await.unwrap();
        assert_eq!(
            backend.execute(&Operation::VolumeAdjust(-5)).await.unwrap()["value"],
            0
        );
        for delta in [0, 11, -11] {
            let command: crate::protocol::Command = serde_json::from_value(
                json!({"capability":"volume","action":"adjust","params":{"delta":delta}}),
            )
            .unwrap();
            assert!(command.validate().is_err());
        }
    }

    #[tokio::test]
    async fn alsa_profile_preserves_dispatch_and_rejects_xiaomi_commands() {
        let config: Config = serde_json::from_str(include_str!("../profiles/rk3308.json")).unwrap();
        let backend = NativeBackend::new(config);
        for operation in [
            Operation::Info,
            Operation::Capabilities,
            Operation::OperationGet("test".into()),
            Operation::Stop,
        ] {
            assert!(backend.available(&operation).is_ok());
        }
        for operation in [
            Operation::Speak("hello".into()),
            Operation::MicGet,
            Operation::Pause,
            Operation::Resume,
        ] {
            assert_eq!(
                backend.available(&operation).unwrap_err().code,
                "CAPABILITY_UNAVAILABLE"
            );
        }
        assert_eq!(
            backend.execute(&Operation::Info).await.unwrap()["hardware"],
            "alsa"
        );
        assert!(backend.execute(&Operation::Stop).await.is_ok());
        assert_eq!(Config::default().hardware, Hardware::Xiaomi);
    }
}
