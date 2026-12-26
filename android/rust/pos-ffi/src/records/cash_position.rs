//! Record of the cash position (engine module `cash_position`). Mirrors the engine type (PD56).

/// `pos_engine::commands::cash_position::CashPosition`: the last drawer count and what moved since.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, uniffi::Record)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CashPosition {
    /// The last signed count, `None` when the drawer was never counted.
    pub counted_cents: Option<i64>,
    /// When it was signed (`posDateTime`).
    pub counted_at: Option<String>,
    /// Cash taken by the sales, less the cash paid back.
    pub cash_sales_cents: i64,
    /// Cash put in the drawer outside of a sale.
    pub cash_in_cents: i64,
    /// Cash taken out of the drawer outside of a sale (positive).
    pub cash_out_cents: i64,
    /// What should be there now, `None` without a first count.
    pub expected_cents: Option<i64>,
}
