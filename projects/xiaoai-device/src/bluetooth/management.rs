//! Device-facing Bluetooth management, independent of the radio implementation.
use crate::protocol::{new_id, ApiError};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    future::Future,
    pin::Pin,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{
    sync::{oneshot, Mutex as AsyncMutex},
    time::timeout,
};

pub(crate) type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, ApiError>> + Send + 'a>>;

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Pair,
    Connect,
    Disconnect,
    Forget,
}

#[derive(Clone, Debug)]
pub enum Request {
    List,
    Scan,
    Change(Action, String),
    Confirm(Confirmation),
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Confirmation {
    pub challenge_id: String,
    pub accept: bool,
    pub pin: Option<String>,
}

impl Confirmation {
    pub(crate) fn validate(&self) -> Result<(), ApiError> {
        if self.challenge_id.is_empty()
            || self.challenge_id.len() > 64
            || self.pin.as_ref().is_some_and(|pin| {
                pin.is_empty() || pin.len() > 16 || !pin.bytes().all(|b| b.is_ascii_alphanumeric())
            })
            || (!self.accept && self.pin.is_some())
        {
            return Err(ApiError::new(
                "INVALID_PARAMS",
                "Invalid pairing confirmation",
            ));
        }
        Ok(())
    }
}

#[derive(Serialize)]
pub(crate) struct Inventory {
    pub powered: bool,
    pub devices: Vec<Device>,
}

#[derive(Serialize)]
pub(crate) struct Device {
    pub address: String,
    pub name: String,
    pub paired: bool,
    pub connected: bool,
    pub audio_sink: bool,
    pub rssi: Option<i16>,
}

pub(crate) trait Radio: Send + Sync {
    fn inventory(&self) -> BoxFuture<'_, Inventory>;
    fn scan(&self) -> BoxFuture<'_, ()>;
    fn change<'a>(
        &'a self,
        action: Action,
        address: &'a str,
        prompts: Arc<Prompts>,
    ) -> BoxFuture<'a, ()>;
}

#[derive(Clone, Serialize)]
pub(crate) struct Challenge {
    id: String,
    address: String,
    kind: &'static str,
    code: Option<String>,
}

struct Pending {
    challenge: Challenge,
    answer: oneshot::Sender<Confirmation>,
}

#[derive(Default)]
pub(crate) struct Prompts {
    pending: Mutex<Option<Pending>>,
    display: Mutex<Option<Challenge>>,
}

impl Prompts {
    fn current(&self) -> Option<Challenge> {
        self.pending
            .lock()
            .unwrap()
            .as_ref()
            .map(|p| p.challenge.clone())
            .or_else(|| self.display.lock().unwrap().clone())
    }

    pub fn display(&self, address: String, code: String) {
        *self.display.lock().unwrap() = Some(Challenge {
            id: new_id(),
            address,
            kind: "display",
            code: Some(code),
        });
    }
    pub fn cancel(&self, address: &str) {
        let mut pending = self.pending.lock().unwrap();
        if pending
            .as_ref()
            .is_some_and(|p| p.challenge.address == address)
        {
            pending.take();
        }
        let mut display = self.display.lock().unwrap();
        if display.as_ref().is_some_and(|p| p.address == address) {
            display.take();
        }
    }

    fn confirm(&self, response: Confirmation) -> Result<(), ApiError> {
        let mut slot = self.pending.lock().unwrap();
        let Some(pending) = slot
            .as_ref()
            .filter(|p| p.challenge.id == response.challenge_id)
        else {
            return Err(ApiError::new(
                "RESOURCE_BUSY",
                "Pairing confirmation has expired",
            ));
        };
        if response.accept
            && (response.pin.is_some() != (pending.challenge.kind == "pin")
                || response.pin.as_ref().is_some_and(|pin| {
                    pending.challenge.code.as_deref() == Some("numeric")
                        && (pin.len() > 6 || !pin.bytes().all(|b| b.is_ascii_digit()))
                }))
        {
            return Err(ApiError::new(
                "INVALID_PARAMS",
                "Enter the requested pairing PIN or passkey",
            ));
        }
        slot.take()
            .unwrap()
            .answer
            .send(response)
            .map_err(|_| ApiError::new("RESOURCE_BUSY", "Pairing confirmation has expired"))
    }

    pub async fn ask(
        &self,
        address: String,
        kind: &'static str,
        code: Option<String>,
    ) -> Option<Confirmation> {
        let (answer, receiver) = oneshot::channel();
        let id = new_id();
        {
            let mut slot = self.pending.lock().unwrap();
            if slot.is_some() {
                return None;
            }
            *slot = Some(Pending {
                challenge: Challenge {
                    id: id.clone(),
                    address,
                    kind,
                    code,
                },
                answer,
            });
        }
        // Clear the request if the selected device or Bluetooth operation disappears.
        let _clear = ClearPrompt {
            prompts: self,
            id: &id,
        };
        timeout(Duration::from_secs(30), receiver).await.ok()?.ok()
    }
}

struct ClearPrompt<'a> {
    prompts: &'a Prompts,
    id: &'a str,
}
impl Drop for ClearPrompt<'_> {
    fn drop(&mut self) {
        let mut slot = self.prompts.pending.lock().unwrap();
        if slot
            .as_ref()
            .is_some_and(|pending| pending.challenge.id == self.id)
        {
            slot.take();
        }
    }
}

pub(crate) struct Manager {
    radio: Box<dyn Radio>,
    activity: AsyncMutex<()>,
    prompts: Arc<Prompts>,
}

impl Manager {
    pub fn new(radio: impl Radio + 'static) -> Self {
        Self {
            radio: Box::new(radio),
            activity: AsyncMutex::new(()),
            prompts: Arc::default(),
        }
    }

    pub async fn execute(&self, request: &Request) -> Result<Value, ApiError> {
        match request {
            Request::List => {
                let (inventory, outputs) = tokio::join!(self.radio.inventory(), super::list());
                let inventory = inventory?;
                let outputs = outputs.ok();
                let mut devices = Vec::with_capacity(inventory.devices.len());
                for entry in inventory.devices {
                    let mut device = serde_json::to_value(&entry).expect("serializable device");
                    let stream = super::address(&entry.address)
                        .map(crate::audio::config::PcmStream::Bluetooth);
                    device["playable"] = json!(outputs
                        .as_ref()
                        .map(|items| { items.iter().any(|output| Some(output.id) == stream) }));
                    devices.push(device);
                }
                return Ok(
                    json!({"powered":inventory.powered,"devices":devices,"challenge":self.prompts.current()}),
                );
            }
            Request::Confirm(response) => {
                self.prompts.confirm(response.clone())?;
                return Ok(json!({"submitted":true}));
            }
            _ => {}
        }
        let _activity = self.activity.try_lock().map_err(|_| {
            ApiError::new("RESOURCE_BUSY", "Another Bluetooth operation is running")
        })?;
        match request {
            Request::Scan => self.radio.scan().await?,
            Request::Change(action, address) => {
                let _clear = ClearInteraction {
                    prompts: &self.prompts,
                    address,
                };
                self.radio
                    .change(*action, address, self.prompts.clone())
                    .await?;
            }
            _ => unreachable!(),
        }
        Ok(json!({"applied":true}))
    }
}

struct ClearInteraction<'a> {
    prompts: &'a Prompts,
    address: &'a str,
}
impl Drop for ClearInteraction<'_> {
    fn drop(&mut self) {
        self.prompts.cancel(self.address);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn pairing_rejects_stale_ids_and_clears_cancelled_prompts() {
        let prompts = Prompts::default();
        let address = "AA:BB:CC:DD:EE:FF".to_owned();
        let task = prompts.ask(address.clone(), "pin", Some("numeric".into()));
        tokio::pin!(task);
        assert!(futures_util::poll!(&mut task).is_pending());
        let challenge = prompts.current().unwrap();
        let confirmation = |id: String, pin: &str| Confirmation {
            challenge_id: id,
            accept: true,
            pin: Some(pin.into()),
        };
        assert!(prompts
            .confirm(confirmation("stale".into(), "123456"))
            .is_err());
        assert!(prompts
            .confirm(confirmation(challenge.id.clone(), "ABCD"))
            .is_err());
        prompts
            .confirm(confirmation(challenge.id, "001234"))
            .unwrap();
        assert_eq!(task.await.unwrap().pin.as_deref(), Some("001234"));
        assert!(prompts.current().is_none());

        let task = prompts.ask(address.clone(), "confirm", None);
        tokio::pin!(task);
        assert!(futures_util::poll!(&mut task).is_pending());
        prompts.cancel(&address);
        assert!(task.await.is_none());
        assert!(prompts.current().is_none());
    }
}
