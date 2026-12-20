use std::sync::LazyLock;

use serde::{Deserialize, Serialize};
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub enum PcmStream {
    #[default]
    Main,
    Music,
    Voice,
    Bluetooth(u64),
}
impl PcmStream {
    pub fn is_main(&self) -> bool {
        *self == Self::Main
    }
}
impl TryFrom<String> for PcmStream {
    type Error = &'static str;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        match value.as_str() {
            "main" => Ok(Self::Main),
            "music" => Ok(Self::Music),
            "voice" => Ok(Self::Voice),
            _ => {
                let hex = value.strip_prefix("bt-").ok_or("invalid PCM stream")?;
                if hex.len() != 12
                    || !hex
                        .bytes()
                        .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
                {
                    return Err("invalid Bluetooth output ID");
                }
                let address =
                    u64::from_str_radix(hex, 16).map_err(|_| "invalid Bluetooth output ID")?;
                if address == 0 {
                    return Err("invalid Bluetooth output address");
                }
                Ok(Self::Bluetooth(address))
            }
        }
    }
}

impl From<PcmStream> for String {
    fn from(stream: PcmStream) -> Self {
        match stream {
            PcmStream::Main => "main".into(),
            PcmStream::Music => "music".into(),
            PcmStream::Voice => "voice".into(),
            PcmStream::Bluetooth(address) => format!("bt-{address:012x}"),
        }
    }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AudioConfig {
    #[serde(default, skip_serializing_if = "PcmStream::is_main")]
    pub stream: PcmStream,
    pub pcm: String,
    pub channels: u16,
    pub bits_per_sample: u16,
    pub sample_rate: u32,
    pub period_size: u32,
    pub buffer_size: u32,
}

pub static AUDIO_CONFIG: LazyLock<AudioConfig> = LazyLock::new(|| AudioConfig {
    stream: PcmStream::Main,
    pcm: "default".into(),
    channels: 1,
    bits_per_sample: 16,
    sample_rate: 16000,
    period_size: 160,
    buffer_size: 480,
});
