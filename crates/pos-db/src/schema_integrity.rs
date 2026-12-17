//! Schema of the database review fixes (2026-12-17), from migration 101.
//!
//! Indexes for the hot paths of the till and integrity triggers that keep in the database the
//! rules the Rust code already follows. Every build has them, except the price change index,
//! which needs the `HubRise` table.

/// v101 - indexes of the hot paths (review P11).
///
/// Without them every cart read, total and "never held anything" check scanned the whole
/// table: `order_lines` by order (`get_cart_lines`, `recalculate_order_totals`), the journal
/// by line (the unsent quantity of each cart line), the archive, the payments by order (the
/// empty order check) and the open orders by status.
pub(crate) const MIGRATION_101_HOT_PATH_INDEXES: &str = r"
CREATE INDEX IF NOT EXISTS idx_order_lines_order ON order_lines(order_id, id);
CREATE INDEX IF NOT EXISTS idx_order_entries_line ON order_entries(line_id);
CREATE INDEX IF NOT EXISTS idx_fiscal_events_order ON fiscal_events(order_id);
CREATE INDEX IF NOT EXISTS idx_payments_order ON payments(order_id);
CREATE INDEX IF NOT EXISTS idx_orders_status ON orders(status);
";

/// v102 - the price changes of a line (review P11), `HubRise` builds only: the table comes
/// from migration 23. `line_has_changes` and the correction of a line's discounts read it by
/// line.
#[cfg(feature = "hubrise")]
pub(crate) const MIGRATION_102_PRICE_CHANGE_LINE_INDEX: &str = r"
CREATE INDEX IF NOT EXISTS idx_order_price_changes_line ON order_price_changes(line_id);
";
