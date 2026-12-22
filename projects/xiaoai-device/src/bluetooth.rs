use crate::audio::config::PcmStream;
use serde::Serialize;
use std::{collections::BTreeMap, time::Duration};
use tokio::{process::Command, time::timeout};

#[derive(Serialize)]
pub(crate) struct Output {
    pub id: PcmStream,
    name: String,
    online: bool,
}

fn address(value: &str) -> Option<u64> {
    let parts: Vec<_> = value.split(':').collect();
    if parts.len() != 6
        || !parts
            .iter()
            .all(|part| part.len() == 2 && part.bytes().all(|b| b.is_ascii_hexdigit()))
    {
        return None;
    }
    let address = u64::from_str_radix(&parts.concat(), 16).ok()?;
    (address != 0).then_some(address)
}

pub(crate) fn pcm(addr: u64) -> String {
    let mac = addr.to_be_bytes()[2..]
        .iter()
        .map(|b| format!("{b:02X}"))
        .collect::<Vec<_>>()
        .join(":");
    format!("xiaoai_bluetooth:DEV={mac}")
}

async fn query(program: &str, args: &[&str]) -> anyhow::Result<String> {
    let result = timeout(
        Duration::from_secs(2),
        Command::new(program)
            .args(args)
            .env("LC_ALL", "C")
            .kill_on_drop(true)
            .output(),
    )
    .await??;
    anyhow::ensure!(
        result.status.success(),
        "{program} could not enumerate Bluetooth outputs"
    );
    Ok(String::from_utf8_lossy(&result.stdout).into_owned())
}

pub(crate) async fn list() -> anyhow::Result<Vec<Output>> {
    let (paired, pcms) = tokio::try_join!(
        query("bluetoothctl", &["devices", "Paired"]),
        query("bluealsa-aplay", &["-l"]),
    )?;
    Ok(parse(&paired, &pcms))
}

fn parse(paired: &str, pcms: &str) -> Vec<Output> {
    let names: BTreeMap<_, _> = paired
        .lines()
        .filter_map(|line| {
            let (mac, name) = line.strip_prefix("Device ")?.split_once(' ')?;
            Some((
                address(mac)?,
                name.chars()
                    .filter(|c| !c.is_control())
                    .take(80)
                    .collect::<String>(),
            ))
        })
        .collect();
    let mut playback = false;
    let mut current = None;
    let mut outputs = BTreeMap::new();
    for line in pcms.lines() {
        if line.starts_with("****") {
            playback = line.contains("PLAYBACK Bluetooth Devices");
            current = None;
        } else if playback {
            if let Some((_, rest)) = line.split_once(": ").filter(|(a, _)| a.starts_with("hci")) {
                current = rest.split_whitespace().next().and_then(address);
            } else if line.trim_start().starts_with("A2DP") {
                if let Some((addr, name)) =
                    current.and_then(|addr| names.get(&addr).map(|name| (addr, name)))
                {
                    outputs.insert(
                        addr,
                        Output {
                            id: PcmStream::Bluetooth(addr),
                            name: name.clone(),
                            online: true,
                        },
                    );
                }
            }
        }
    }
    outputs.into_values().collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_paired_a2dp_playback_is_exported() {
        let list = super::parse(
            "Device AA:BB:CC:DD:EE:01 Speaker A\nDevice AA:BB:CC:DD:EE:02 Headset\n",
            "**** List of PLAYBACK Bluetooth Devices ****\nhci0: AA:BB:CC:DD:EE:01 [Speaker A], trusted audio-card\n A2DP (SBC): S16_LE 2 channels 48000 Hz\nhci0: AA:BB:CC:DD:EE:02 [Headset], trusted headset\n SCO (CVSD): S16_LE 1 channel 8000 Hz\nhci0: AA:BB:CC:DD:EE:03 [Unknown]\n A2DP (SBC): S16_LE 2 channels 48000 Hz\n**** List of CAPTURE Bluetooth Devices ****\nhci0: AA:BB:CC:DD:EE:02 [Headset]\n A2DP (SBC): S16_LE 2 channels 48000 Hz\n",
        );
        assert_eq!(list.len(), 1);
        assert_eq!(String::from(list[0].id), "bt-aabbccddee01");
        assert_eq!(
            super::pcm(0xaabbccddee01),
            "xiaoai_bluetooth:DEV=AA:BB:CC:DD:EE:01"
        );
    }
}

pub(crate) mod bluez;
pub(crate) mod management;

pub(crate) fn normalize_address(value: &str) -> Option<String> {
    address(value).map(|_| value.to_ascii_uppercase())
}
