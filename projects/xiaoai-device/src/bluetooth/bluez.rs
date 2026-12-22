//! BlueZ system-bus adapter. Pairing agents and scans are scoped to a single call.
use super::management::{Action, BoxFuture, Device, Inventory, Prompts, Radio};
use crate::protocol::ApiError;
use std::{collections::HashMap, sync::Arc, time::Duration};
use zbus::{
    fdo::{DBusProxy, ManagedObjects, ObjectManagerProxy},
    message::Header,
    names::{BusName, OwnedUniqueName},
    zvariant::{OwnedObjectPath, OwnedValue, Value},
    Connection, Proxy,
};

const SERVICE: &str = "org.bluez";
const ADAPTER: &str = "org.bluez.Adapter1";
const DEVICE: &str = "org.bluez.Device1";
const AGENT: &str = "/org/xiaoai/PairingAgent";
const AUDIO_SOURCE: &str = "0000110a-0000-1000-8000-00805f9b34fb";
const AUDIO_SINK: &str = "0000110b-0000-1000-8000-00805f9b34fb";
type Properties = HashMap<String, OwnedValue>;

pub(crate) struct Bluez;

fn unavailable() -> ApiError {
    ApiError::new(
        "CAPABILITY_UNAVAILABLE",
        "Bluetooth adapter or BlueZ service unavailable",
    )
}

fn bus_error(error: zbus::Error) -> ApiError {
    if let zbus::Error::MethodError(name, _, _) = &error {
        let (code, message) = match name.as_str().rsplit('.').next().unwrap_or_default() {
            "NotReady" | "ServiceUnknown" | "NameHasNoOwner" => return unavailable(),
            "AuthenticationCanceled" | "AuthenticationRejected" => (
                "BLUETOOTH_REJECTED",
                "Bluetooth pairing was rejected or cancelled",
            ),
            "AuthenticationFailed" | "AuthenticationTimeout" => (
                "BLUETOOTH_PAIRING_FAILED",
                "Bluetooth pairing failed; put the speaker into pairing mode and retry",
            ),
            "InProgress" => ("RESOURCE_BUSY", "Bluetooth is busy; wait and retry"),
            "NotAvailable" | "NotSupported" => (
                "BLUETOOTH_PROFILE_UNAVAILABLE",
                "Bluetooth audio profile is unavailable",
            ),
            _ => (
                "DEVICE_COMMAND_FAILED",
                "BlueZ could not complete the operation",
            ),
        };
        return ApiError::new(code, message);
    }
    ApiError::new("DEVICE_COMMAND_FAILED", "Bluetooth communication failed")
}

async fn objects(conn: &Connection) -> Result<ManagedObjects, ApiError> {
    let manager = ObjectManagerProxy::builder(conn)
        .destination(SERVICE)
        .map_err(bus_error)?
        .path("/")
        .map_err(bus_error)?
        .build()
        .await
        .map_err(bus_error)?;
    manager
        .get_managed_objects()
        .await
        .map_err(|_| unavailable())
}

fn adapter(objects: &ManagedObjects) -> Result<(&OwnedObjectPath, &Properties), ApiError> {
    objects
        .iter()
        .filter_map(|(path, interfaces)| interfaces.get(ADAPTER).map(|props| (path, props)))
        .min_by_key(|(path, _)| path.as_str())
        .ok_or_else(unavailable)
}

fn flag(props: &Properties, name: &str) -> bool {
    props
        .get(name)
        .and_then(|value| bool::try_from(value).ok())
        .unwrap_or(false)
}

fn devices<'a>(
    objects: &'a ManagedObjects,
    adapter: &'a OwnedObjectPath,
) -> impl Iterator<Item = (&'a OwnedObjectPath, Device)> {
    let prefix = format!("{adapter}/");
    objects.iter().filter_map(move |(path, interfaces)| {
        if !path.as_str().starts_with(&prefix) {
            return None;
        }
        let props = interfaces.get(DEVICE)?;
        let address = super::normalize_address(props.get("Address")?.try_into().ok()?)?;
        let name = props
            .get("Alias")
            .and_then(|value| <&str>::try_from(value).ok())
            .unwrap_or(&address)
            .chars()
            .filter(|c| !c.is_control())
            .take(80)
            .collect();
        let audio_sink = props
            .get("UUIDs")
            .and_then(|value| value.try_clone().ok())
            .and_then(|value| Vec::<String>::try_from(value).ok())
            .is_some_and(|uuids| {
                uuids
                    .iter()
                    .any(|uuid| uuid.eq_ignore_ascii_case(AUDIO_SINK))
            });
        Some((
            path,
            Device {
                address,
                name,
                audio_sink,
                paired: flag(props, "Paired"),
                connected: flag(props, "Connected"),
                rssi: props
                    .get("RSSI")
                    .and_then(|value| i16::try_from(value).ok()),
            },
        ))
    })
}

fn allow_idempotent(result: zbus::Result<()>, names: &[&str]) -> Result<(), ApiError> {
    match result {
        Err(zbus::Error::MethodError(name, _, _)) if names.contains(&name.as_str()) => Ok(()),
        result => result.map_err(bus_error),
    }
}

impl Radio for Bluez {
    fn inventory(&self) -> BoxFuture<'_, Inventory> {
        Box::pin(async {
            let conn = Connection::system().await.map_err(|_| unavailable())?;
            let objects = objects(&conn).await?;
            let (path, values) = adapter(&objects)?;
            let mut devices: Vec<_> = devices(&objects, path).map(|(_, device)| device).collect();
            devices
                .sort_by_key(|device| (!device.paired, !device.audio_sink, device.address.clone()));
            devices.truncate(64);
            Ok(Inventory {
                powered: flag(values, "Powered"),
                devices,
            })
        })
    }

    fn scan(&self) -> BoxFuture<'_, ()> {
        Box::pin(async {
            let conn = Connection::system().await.map_err(|_| unavailable())?;
            let objects = objects(&conn).await?;
            let (path, values) = adapter(&objects)?;
            let proxy = Proxy::new(&conn, SERVICE, path.as_str(), ADAPTER)
                .await
                .map_err(bus_error)?;
            if !flag(values, "Powered") {
                proxy
                    .set_property("Powered", true)
                    .await
                    .map_err(|_| unavailable())?;
            }
            let filter = HashMap::from([("Transport", Value::from("bredr"))]);
            proxy
                .call::<_, _, ()>("SetDiscoveryFilter", &(filter,))
                .await
                .map_err(bus_error)?;
            proxy
                .call::<_, _, ()>("StartDiscovery", &())
                .await
                .map_err(bus_error)?;
            tokio::time::sleep(Duration::from_secs(10)).await;
            proxy.call("StopDiscovery", &()).await.map_err(bus_error)
        })
    }

    fn change<'a>(
        &'a self,
        action: Action,
        address: &'a str,
        prompts: Arc<Prompts>,
    ) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            let builder = zbus::connection::Builder::system().map_err(|_| unavailable())?;
            let conn = builder
                .method_timeout(Duration::from_secs(45))
                .build()
                .await
                .map_err(|_| unavailable())?;
            let objects = objects(&conn).await?;
            let (adapter_path, _) = adapter(&objects)?;
            let Some((path, entry)) =
                devices(&objects, adapter_path).find(|(_, entry)| entry.address == address)
            else {
                return Err(ApiError::new(
                    "BLUETOOTH_DEVICE_NOT_FOUND",
                    "Bluetooth device not found; scan again",
                ));
            };
            let proxy = Proxy::new(&conn, SERVICE, path.as_str(), DEVICE)
                .await
                .map_err(bus_error)?;
            match action {
                Action::Pair => {
                    if !entry.paired {
                        let owner = DBusProxy::new(&conn)
                            .await
                            .map_err(bus_error)?
                            .get_name_owner(BusName::try_from(SERVICE).expect("valid BlueZ name"))
                            .await
                            .map_err(|_| unavailable())?;
                        let handler = Agent {
                            owner,
                            path: path.clone(),
                            address: address.to_owned(),
                            prompts,
                        };
                        conn.object_server()
                            .at(AGENT, handler)
                            .await
                            .map_err(bus_error)?;
                        let manager =
                            Proxy::new(&conn, SERVICE, "/org/bluez", "org.bluez.AgentManager1")
                                .await
                                .map_err(bus_error)?;
                        let agent_path =
                            zbus::zvariant::ObjectPath::try_from(AGENT).expect("valid agent path");
                        manager
                            .call::<_, _, ()>("RegisterAgent", &(agent_path, "KeyboardDisplay"))
                            .await
                            .map_err(bus_error)?;
                        if let Err(error) = proxy.call::<_, _, ()>("Pair", &()).await {
                            let _ = tokio::time::timeout(
                                Duration::from_secs(2),
                                proxy.call::<_, _, ()>("CancelPairing", &()),
                            )
                            .await;
                            return Err(bus_error(error));
                        }
                    }
                    let services: Vec<String> =
                        proxy.get_property("UUIDs").await.map_err(bus_error)?;
                    if !services
                        .iter()
                        .any(|uuid| uuid.eq_ignore_ascii_case(AUDIO_SINK))
                    {
                        return Err(ApiError::new(
                            "BLUETOOTH_PROFILE_UNAVAILABLE",
                            "Paired device does not advertise an A2DP sink",
                        ));
                    }
                    proxy.set_property("Trusted", true).await.map_err(|_| {
                        ApiError::new(
                            "DEVICE_COMMAND_FAILED",
                            "Device paired but could not be marked trusted",
                        )
                    })
                }
                Action::Connect => {
                    if !entry.paired {
                        return Err(ApiError::new(
                            "INVALID_PARAMS",
                            "Pair the speaker before connecting",
                        ));
                    }
                    let stream =
                        super::address(address).map(crate::audio::config::PcmStream::Bluetooth);
                    if entry.connected
                        && super::list().await.is_ok_and(|outputs| {
                            outputs.iter().any(|output| Some(output.id) == stream)
                        })
                    {
                        return Ok(());
                    }
                    allow_idempotent(
                        proxy.call("ConnectProfile", &(AUDIO_SINK,)).await,
                        &["org.bluez.Error.AlreadyConnected"],
                    )
                }
                Action::Disconnect => allow_idempotent(
                    proxy.call("Disconnect", &()).await,
                    &["org.bluez.Error.NotConnected"],
                ),
                Action::Forget => {
                    if !entry.paired {
                        return Err(ApiError::new(
                            "INVALID_PARAMS",
                            "Bluetooth device is not paired",
                        ));
                    }
                    let adapter = Proxy::new(&conn, SERVICE, adapter_path.as_str(), ADAPTER)
                        .await
                        .map_err(bus_error)?;
                    adapter
                        .call("RemoveDevice", &(path,))
                        .await
                        .map_err(bus_error)
                }
            }
        })
    }
}

#[derive(Debug, zbus::DBusError)]
#[zbus(prefix = "org.bluez.Error")]
enum AgentError {
    Rejected(String),
    #[zbus(error)]
    ZBus(zbus::Error),
}

struct Agent {
    owner: OwnedUniqueName,
    path: OwnedObjectPath,
    address: String,
    prompts: Arc<Prompts>,
}

impl Agent {
    fn authorized(&self, header: &Header<'_>) -> bool {
        header
            .sender()
            .is_some_and(|sender| sender.as_str() == self.owner.as_str())
    }

    async fn ask(
        &self,
        path: OwnedObjectPath,
        kind: &'static str,
        code: Option<String>,
    ) -> Result<super::management::Confirmation, AgentError> {
        if path == self.path {
            if let Some(answer) = self
                .prompts
                .ask(self.address.clone(), kind, code)
                .await
                .filter(|answer| answer.accept)
            {
                return Ok(answer);
            }
        }
        Err(AgentError::Rejected("Pairing was not approved".into()))
    }
}

#[zbus::interface(name = "org.bluez.Agent1")]
impl Agent {
    fn release(&self, #[zbus(header)] header: Header<'_>) {
        if self.authorized(&header) {
            self.prompts.cancel(&self.address);
        }
    }

    fn cancel(&self, #[zbus(header)] header: Header<'_>) {
        if self.authorized(&header) {
            self.prompts.cancel(&self.address);
        }
    }

    async fn request_confirmation(
        &self,
        #[zbus(header)] header: Header<'_>,
        device: OwnedObjectPath,
        passkey: u32,
    ) -> Result<(), AgentError> {
        if !self.authorized(&header) {
            return Err(AgentError::Rejected("Unrecognized BlueZ caller".into()));
        }
        self.ask(device, "confirm", Some(format!("{passkey:06}")))
            .await
            .map(drop)
    }

    async fn request_authorization(
        &self,
        #[zbus(header)] header: Header<'_>,
        device: OwnedObjectPath,
    ) -> Result<(), AgentError> {
        if !self.authorized(&header) {
            return Err(AgentError::Rejected("Unrecognized BlueZ caller".into()));
        }
        self.ask(device, "confirm", None).await.map(drop)
    }

    async fn request_pin_code(
        &self,
        #[zbus(header)] header: Header<'_>,
        device: OwnedObjectPath,
    ) -> Result<String, AgentError> {
        if !self.authorized(&header) {
            return Err(AgentError::Rejected("Unrecognized BlueZ caller".into()));
        }
        self.ask(device, "pin", None)
            .await?
            .pin
            .ok_or_else(|| AgentError::Rejected("Missing PIN".into()))
    }

    async fn request_passkey(
        &self,
        #[zbus(header)] header: Header<'_>,
        device: OwnedObjectPath,
    ) -> Result<u32, AgentError> {
        if !self.authorized(&header) {
            return Err(AgentError::Rejected("Unrecognized BlueZ caller".into()));
        }
        self.ask(device, "pin", Some("numeric".into()))
            .await?
            .pin
            .and_then(|pin| pin.parse().ok())
            .ok_or_else(|| AgentError::Rejected("Invalid passkey".into()))
    }

    fn display_pin_code(
        &self,
        #[zbus(header)] header: Header<'_>,
        device: OwnedObjectPath,
        pincode: String,
    ) {
        if !self.authorized(&header) {
            return;
        }
        if device == self.path {
            self.prompts.display(self.address.clone(), pincode);
        }
    }

    fn display_passkey(
        &self,
        #[zbus(header)] header: Header<'_>,
        device: OwnedObjectPath,
        passkey: u32,
        _entered: u16,
    ) {
        if !self.authorized(&header) {
            return;
        }
        if device == self.path {
            self.prompts
                .display(self.address.clone(), format!("{passkey:06}"));
        }
    }

    fn authorize_service(
        &self,
        #[zbus(header)] header: Header<'_>,
        device: OwnedObjectPath,
        uuid: &str,
    ) -> Result<(), AgentError> {
        if !self.authorized(&header) {
            return Err(AgentError::Rejected("Unrecognized BlueZ caller".into()));
        }
        if device == self.path
            && [AUDIO_SINK, AUDIO_SOURCE]
                .iter()
                .any(|profile| uuid.eq_ignore_ascii_case(profile))
        {
            return Ok(());
        }
        Err(AgentError::Rejected(
            "Only the selected speaker audio service is authorized".into(),
        ))
    }
}
