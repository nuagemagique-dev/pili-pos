//! Record of the forgotten shifts (engine module `forgotten_shifts`). Mirrors the engine type
//! (PD56).

/// `pos_engine::commands::forgotten_shifts::ForgottenShift`: a shift that ran over the end of its
/// business day. The times are UTC, RFC 3339.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, uniffi::Record)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ForgottenShift {
    pub shift_id: i64,
    pub insz: String,
    pub name: String,
    pub started_at: String,
    /// The time of the signed departure; `None` while still on shift.
    pub ended_at: Option<String>,
    /// The hour the person, or a manager, says they left at.
    pub left_at: Option<String>,
}
