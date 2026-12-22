//! Record of the staff switch (engine module `staff_switch`). Mirrors the engine type (PD56).

/// `pos_engine::commands::staff_switch::StaffSwitch`: whether staff switch with one tap once
/// clocked in, and who can now.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, uniffi::Record)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StaffSwitch {
    pub enabled: bool,
    /// INSZ of the employees whose name alone opens their session; empty while off.
    pub ready: Vec<String>,
}
