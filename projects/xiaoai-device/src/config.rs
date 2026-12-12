use serde::{Deserialize, Serialize};
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct DeviceConfig {
    pub tts_command: String,
    pub play_url_command: String,
    pub stop_audio_command: String,
    pub pause_audio_command: String,
    pub resume_audio_command: String,
    pub duck_audio_command: String,
    pub unduck_audio_command: String,
    pub abort_command: String,
    pub led_enabled: bool,
    pub led_listening: u8,
    pub led_user_speaking: u8,
    pub led_thinking: u8,
    pub led_speaking: u8,
}

/// 仅由本地配置文件提供；HTTP 无法修改命令模板。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    /// Xiaomi native commands or generic ALSA PCM/volume only.
    pub hardware: Hardware,
    pub buttons: Option<ButtonConfig>,
    pub device: DeviceConfig,
    pub http: HttpConfig,
    pub volume_get_command: String,
    pub volume_set_command: String,
    pub playback_volume_get_command: String,
    pub playback_volume_set_command: String,
    pub tts_escape_json: bool,
    pub native_voice_control_enabled: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Hardware {
    #[default]
    Xiaomi,
    Alsa,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ButtonConfig {
    pub input_name: String,
    pub volume_step: u8,
}

impl ButtonConfig {
    pub fn validate(&self) -> anyhow::Result<()> {
        anyhow::ensure!(
            !self.input_name.is_empty()
                && self.input_name.len() <= 64
                && !self.input_name.chars().any(char::is_control),
            "invalid evdev input name"
        );
        anyhow::ensure!(
            (1..=10).contains(&self.volume_step),
            "button volume_step must be 1..10"
        );
        Ok(())
    }
}

/// HTTP credentials are local configuration, never exposed through control APIs.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct HttpConfig {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub listen: Option<std::net::SocketAddr>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
}

impl Default for Config {
    fn default() -> Self {
        // 上游后台播放改为前台等待，以便追踪进程退出、超时和取消。
        let device = DeviceConfig {
            play_url_command: "mphelper pause 2>/dev/null || true; killall miplayer 2>/dev/null; exec miplayer -f {url}".into(),
            stop_audio_command: "killall -CONT miplayer 2>/dev/null || true; killall tts_play.sh miplayer 2>/dev/null; mphelper pause".into(),
            ..DeviceConfig::default()
        };
        Self {
            hardware: Hardware::Xiaomi,
            buttons: None,
            device,
            http: HttpConfig::default(),
            volume_get_command: "mphelper volume_get".into(),
            volume_set_command: "mphelper volume_set {value} 0".into(),
            playback_volume_get_command: "amixer sget mysoftvol".into(),
            playback_volume_set_command: "amixer sset mysoftvol {value}%".into(),
            tts_escape_json: true,
            native_voice_control_enabled: true,
        }
    }
}
impl Default for DeviceConfig {
    fn default() -> Self {
        Self {
            tts_command: "/usr/sbin/tts_play.sh --notify-pns {text}".to_string(),
            play_url_command:
                "killall miplayer 2>/dev/null; miplayer -f {url} >/tmp/xiaoai-miplayer.log 2>&1 &"
                    .to_string(),
            stop_audio_command: "killall tts_play.sh miplayer 2>/dev/null; mphelper pause"
                .to_string(),
            pause_audio_command:
                "mphelper pause 2>/dev/null || true; for p in $(pidof miplayer 2>/dev/null); do kill -STOP \"$p\" 2>/dev/null || true; done"
                    .to_string(),
            resume_audio_command:
                "pids=$(pidof miplayer 2>/dev/null); if [ -n \"$pids\" ]; then for p in $pids; do kill -CONT \"$p\" 2>/dev/null || true; done; else mphelper play 2>/dev/null || true; fi"
                    .to_string(),
            duck_audio_command:
                "amixer sget mysoftvol | awk -F'[][]' '/%/ {print $2; exit}' | tr -d '%' >/tmp/xiaoai/device/mysoftvol.before; amixer sset mysoftvol 25% >/dev/null 2>&1 || true"
                    .to_string(),
            unduck_audio_command:
                "v=$(cat /tmp/xiaoai/device/mysoftvol.before 2>/dev/null); if [ -n \"$v\" ]; then amixer sset mysoftvol \"${v}%\" >/dev/null 2>&1 || true; fi; rm -f /tmp/xiaoai/device/mysoftvol.before"
                    .to_string(),
            abort_command: "killall tts_play.sh miplayer 2>/dev/null; mphelper pause 2>/dev/null || true; ubus call mediaplayer media_control '{\"player\":\"mediaplayer\",\"action\":\"pause\",\"volume\":0}' 2>/dev/null || true; ubus call mediaplayer player_play_operation '{\"media\":\"app_ios\",\"action\":\"stop\"}' 2>/dev/null || true".to_string(),
            led_enabled: true,
            led_listening: 3,
            led_user_speaking: 4,
            led_thinking: 2,
            led_speaking: 5,
        }
    }
}

impl Config {
    /// Adapt only the known old default templates; preserve operator custom commands.
    pub fn adapt_legacy_playback_commands(&mut self) -> bool {
        let defaults = Self::default().device;
        let mut changed = false;
        if self.device.play_url_command == "killall miplayer 2>/dev/null; exec miplayer -f {url}" {
            self.device.play_url_command = defaults.play_url_command;
            changed = true;
        }
        if self.device.resume_audio_command == "for p in $(pidof miplayer 2>/dev/null); do kill -CONT \"$p\" 2>/dev/null || true; done; mphelper play 2>/dev/null || true" {
            self.device.resume_audio_command = defaults.resume_audio_command;
            changed = true;
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::Config;

    #[test]
    fn legacy_playback_migration_is_selective_and_idempotent() {
        let example: Config = serde_json::from_str(include_str!("../device.example.json")).unwrap();
        assert_eq!(
            example.device.play_url_command,
            Config::default().device.play_url_command
        );
        assert_eq!(
            example.device.resume_audio_command,
            Config::default().device.resume_audio_command
        );
        let mut config = Config::default();
        config.device.play_url_command =
            "killall miplayer 2>/dev/null; exec miplayer -f {url}".into();
        config.device.resume_audio_command = "for p in $(pidof miplayer 2>/dev/null); do kill -CONT \"$p\" 2>/dev/null || true; done; mphelper play 2>/dev/null || true".into();
        config.volume_get_command = "custom-volume-get".into();
        assert!(config.adapt_legacy_playback_commands());
        assert_eq!(
            config.device.play_url_command,
            Config::default().device.play_url_command
        );
        assert_eq!(
            config.device.resume_audio_command,
            Config::default().device.resume_audio_command
        );
        assert_eq!(config.volume_get_command, "custom-volume-get");
        assert!(!config.adapt_legacy_playback_commands());
        config.device.play_url_command = "custom-play {url}".into();
        config.device.resume_audio_command = "custom-resume".into();
        assert!(!config.adapt_legacy_playback_commands());
        assert_eq!(config.device.play_url_command, "custom-play {url}");
        assert_eq!(config.device.resume_audio_command, "custom-resume");
    }
}
