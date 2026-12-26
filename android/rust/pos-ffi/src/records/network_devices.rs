//! Records of the devices followed on the network (engine module `network_devices`): the FDM, the
//! printers, the card terminal and the scale, and what the search found. Mirror the engine types
//! (PD56): same field names, same serde form, `deny_unknown_fields`.

/// `pos_engine::commands::network_devices::NetworkDeviceState`: where a device stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize, uniffi::Enum)]
#[serde(rename_all = "snake_case")]
pub enum NetworkDeviceState {
    /// It answers, or was not asked yet.
    Ok,
    /// Looked for; nothing to choose from yet.
    Searching,
    /// Found something a person must confirm.
    Choose,
}

/// `pos_engine::commands::network_devices::CandidateMatch`: how sure the till is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize, uniffi::Enum)]
#[serde(rename_all = "snake_case")]
pub enum CandidateMatch {
    /// It says it is the same device, without proof.
    Same,
    /// It does not say who it is.
    Unknown,
    /// It says it is another device.
    Other,
}

/// `pos_engine::commands::network_devices::DeviceCandidate`: a device found that a person may
/// choose.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, uniffi::Record)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DeviceCandidate {
    /// What `use_network_device` takes.
    pub address: String,
    /// Its IP address, for the screen.
    pub host: String,
    /// The `fdmId`, serial number or `TerminalID` it gave.
    pub id: Option<String>,
    pub likeness: CandidateMatch,
}

/// `pos_engine::commands::network_devices::NetworkDevice`: a device of the till and its address.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, uniffi::Record)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NetworkDevice {
    /// `fdm`, `printer`, `kitchen_printer`, `slip_printer:<id>`, `payment_terminal` or `scale`.
    pub role: String,
    /// The name of a printer of the settings list.
    pub name: Option<String>,
    /// Its IP address; `None` for an FDM never found.
    pub host: Option<String>,
    /// Its `fdmId`, serial number or `TerminalID`, once known.
    pub id: Option<String>,
    pub state: NetworkDeviceState,
    pub candidates: Vec<DeviceCandidate>,
}
