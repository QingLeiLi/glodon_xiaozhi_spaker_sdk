//! Linux evdev forwarding, using the audio client's existing nonblocking read
//! and short-press pattern. This profile never patches a vendor key daemon.
#[cfg(target_os = "linux")]
use crate::protocol;
use crate::{config::ButtonConfig, engine::Engine};
#[cfg(target_os = "linux")]
use serde_json::json;
use std::sync::Arc;
#[cfg(any(target_os = "linux", test))]
use std::{
    collections::HashSet,
    time::{Duration, Instant},
};

pub fn clock_ms() -> u64 {
    static START: std::sync::LazyLock<std::time::Instant> =
        std::sync::LazyLock::new(std::time::Instant::now);
    START.elapsed().as_millis().min(u128::from(u64::MAX)) as u64
}

pub fn epoch() -> &'static str {
    static EPOCH: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
        std::fs::read_to_string("/proc/sys/kernel/random/uuid")
            .map(|value| value.trim().to_owned())
            .unwrap_or_else(|_| crate::protocol::new_id())
    });
    &EPOCH
}

#[cfg(any(target_os = "linux", test))]
#[derive(Default)]
struct Keys {
    held: HashSet<u16>,
    play: Option<Instant>,
    chord: bool,
    last_volume: Option<Instant>,
}
#[cfg(any(target_os = "linux", test))]
impl Keys {
    fn event(&mut self, code: u16, value: i32, now: Instant) -> Option<&'static str> {
        if value == 1 {
            if !self.held.insert(code) {
                return None;
            }
            if self.held.len() > 1 {
                self.chord = true;
            }
            if code == 164 {
                self.play = Some(now);
                self.chord = self.held.len() > 1;
            }
        }
        if value == 0 {
            if !self.held.remove(&code) {
                return None;
            }
            let play = code == 164
                && self.play.take().is_some_and(|at| {
                    !self.chord
                        && self.held.is_empty()
                        && now.saturating_duration_since(at) <= Duration::from_millis(600)
                });
            if self.held.is_empty() {
                self.chord = false;
            }
            return play.then_some("play_pause");
        }
        if !self.chord
            && self.held.len() == 1
            && self.held.contains(&code)
            && matches!(code, 114 | 115)
            && matches!(value, 1 | 2)
            && self.last_volume.is_none_or(|last| {
                now.saturating_duration_since(last) >= Duration::from_millis(200)
            })
        {
            self.last_volume = Some(now);
            return Some(if code == 114 {
                "volume_down"
            } else {
                "volume_up"
            });
        }
        None
    }
}

#[cfg(target_os = "linux")]
async fn read_input(config: &ButtonConfig, engine: &Arc<Engine>) -> anyhow::Result<()> {
    use std::{io::Read, os::unix::fs::OpenOptionsExt};
    let mut devices = std::fs::read_dir("/sys/class/input")?.collect::<Result<Vec<_>, _>>()?;
    devices.sort_by_key(|entry| entry.file_name());
    let path = devices
        .iter()
        .find_map(|entry| {
            let name = entry.file_name();
            let name = name.to_str()?;
            if !name.strip_prefix("event").is_some_and(|suffix| {
                !suffix.is_empty() && suffix.bytes().all(|c| c.is_ascii_digit())
            }) {
                return None;
            }
            let actual = std::fs::read_to_string(entry.path().join("device/name")).ok()?;
            (actual.trim() == config.input_name)
                .then(|| std::path::Path::new("/dev/input").join(name))
        })
        .ok_or_else(|| anyhow::anyhow!("configured evdev input name was not found"))?;
    let file = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK | libc::O_CLOEXEC)
        .open(&path)?;
    let input = tokio::io::unix::AsyncFd::new(file)?;
    tracing::info!(path=%path.display(), "physical button input ready");
    engine.publish_event(
        json!({"type":"input.ready","source":"evdev","input_name":config.input_name}),
    );
    let size = std::mem::size_of::<libc::input_event>();
    let field = size - 8;
    let mut bytes = vec![0u8; size * 16];
    let mut keys = Keys::default();
    let mut dropped = false;
    loop {
        let mut ready = input.readable().await?;
        match ready.try_io(|inner| {
            let mut file = inner.get_ref();
            file.read(&mut bytes)
        }) {
            Ok(Ok(count)) => {
                anyhow::ensure!(
                    count > 0 && count.is_multiple_of(size),
                    "malformed evdev read"
                );
                for event in bytes[..count].chunks_exact(size) {
                    let kind = u16::from_ne_bytes(event[field..field + 2].try_into()?);
                    let code = u16::from_ne_bytes(event[field + 2..field + 4].try_into()?);
                    let value = i32::from_ne_bytes(event[field + 4..field + 8].try_into()?);
                    if kind == 0 && code == 3 {
                        keys = Keys::default();
                        dropped = true;
                        engine.publish_event(json!({"type":"input.gap","reason":"syn_dropped","automatic_replay":false}));
                    }
                    if dropped {
                        if kind == 0 && code == 0 {
                            dropped = false;
                        }
                        continue;
                    }
                    if kind != 1 {
                        continue;
                    }
                    if let Some(action) = keys.event(code, value, Instant::now()) {
                        let id = protocol::new_id();
                        if action == "play_pause" {
                            engine.publish_event(json!({"type":"button.pressed","id":id,"action":action,"source":"evdev","event_clock_ms":clock_ms(),"event_epoch":epoch()}));
                        } else {
                            let delta = if action == "volume_up" {
                                i16::from(config.volume_step)
                            } else {
                                -i16::from(config.volume_step)
                            };
                            let command = serde_json::from_value(
                                json!({"id":id,"capability":"volume","action":"adjust","params":{"delta":delta},"timeout_ms":1500}),
                            )?;
                            let reply = engine.submit(command).await;
                            tracing::info!(button_id=%id,action,status=?reply.status,"physical volume adjusted");
                            engine.publish_event(json!({"type":"button.volume","id":id,"action":action,"result":reply}));
                        }
                    }
                }
            }
            Ok(Err(error)) => return Err(error.into()),
            Err(_) => {}
        }
    }
}

pub async fn run(config: ButtonConfig, engine: Arc<Engine>) {
    if let Err(error) = config.validate() {
        tracing::error!(%error, "invalid physical button configuration");
        return;
    }
    #[cfg(target_os = "linux")]
    loop {
        if let Err(error) = read_input(&config, &engine).await {
            tracing::warn!(%error,"physical button input unavailable; retry in ten seconds");
            engine.publish_event(json!({"type":"input.unavailable","source":"evdev"}));
        }
        tokio::time::sleep(Duration::from_secs(10)).await;
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (config, engine);
        tracing::warn!("physical button input requires Linux");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keys_ignore_long_presses_chords_orphans_and_fast_repeats() {
        let now = Instant::now();
        let mut keys = Keys::default();
        assert_eq!(keys.event(164, 0, now), None);
        keys.event(164, 1, now);
        assert_eq!(
            keys.event(164, 0, now + Duration::from_millis(100)),
            Some("play_pause")
        );
        keys.event(164, 1, now);
        assert_eq!(keys.event(164, 0, now + Duration::from_secs(1)), None);
        assert_eq!(keys.event(115, 1, now), Some("volume_up"));
        assert_eq!(keys.event(115, 2, now + Duration::from_millis(50)), None);
        assert_eq!(
            keys.event(115, 2, now + Duration::from_millis(250)),
            Some("volume_up")
        );
        keys.event(164, 1, now);
        assert_eq!(keys.event(164, 0, now + Duration::from_millis(100)), None);
    }
}
