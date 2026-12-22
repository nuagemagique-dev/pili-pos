//! Record of the FDM token (engine module `fdm_token`): what the settings screen shows of it.
//! Mirrors the engine type (PD56): same field names, same serde form, `deny_unknown_fields`.

/// `pos_engine::commands::fdm_token::FdmTokenState`: never the token itself.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, uniffi::Record)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FdmTokenState {
    /// The requests carry a token.
    pub present: bool,
    /// It was entered on this terminal (else the installation brought it).
    pub entered: bool,
    /// When it was entered (UTC, `YYYY-MM-DD HH:MM:SS`).
    pub changed_at: Option<String>,
    /// Who entered it.
    pub changed_by: Option<String>,
}
