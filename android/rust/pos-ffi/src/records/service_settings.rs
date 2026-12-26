//! Record of the service settings (engine module `service_settings`). Mirrors the engine type (PD56).

/// `pos_engine::commands::service_settings::ServiceSettings`: how the service runs on the screens.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, uniffi::Record)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ServiceSettings {
    /// Go back to the tables once a round went to the kitchen.
    pub return_to_tables: bool,
    /// Minutes after which a table is shown as waiting; 0 never shows it.
    pub table_wait_minutes: i64,
}
