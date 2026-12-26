//! Record of the open day (engine module `open_day`). Mirrors the engine type (PD56).

/// `pos_engine::commands::open_day::OpenDay`: the open booking period before its Z; all zero and
/// false when none is open.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, uniffi::Record)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OpenDay {
    /// The sale tickets, refunds included.
    pub ticket_count: i64,
    /// The turnover: sales less refunds, before the cash rounding.
    pub sales_cents: i64,
    /// Really taken in cash, the rounding included, less the refunds and after the payment
    /// corrections.
    pub cash_cents: i64,
    pub card_cents: i64,
    /// Meal vouchers, gift vouchers, platforms, online payments.
    pub other_cents: i64,
    /// The cash rounding: cash + card + other = sales + rounding.
    pub rounding_cents: i64,
    /// Whether the period holds any event, a clock-in included: a Z has something to close.
    pub has_events: bool,
    /// Whether the drawer was counted in the period.
    pub has_drawer_count: bool,
}
