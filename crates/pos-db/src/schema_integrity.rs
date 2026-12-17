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

/// v103 - expression indexes of the archive look-ups (review P-db-2).
///
/// `fiscal_events` is append-only (migration 4 refuses every UPDATE), so no column can be
/// filled after the insert: the look-ups get indexes on the very `json_extract` expressions
/// they filter on, which SQLite keeps up to date at insert time and builds over the existing
/// rows here (no backfill).
///
/// Each index is partial, `WHERE json_valid(<column>)`: `json_extract` raises an error on
/// malformed JSON, and an index on it alone would refuse to build over such a row (the till
/// would not start) or refuse to archive one. A query uses a partial index only when it
/// carries the same `json_valid(<column>)` term, so the look-ups of this crate add it:
/// - by FDM reference of the signed answer ([`crate::queries::fiscal::find_by_fdm_ref`], the
///   counter regression check of the archive): `fdm_id` and the answer's `totalCounter`, then
///   the `totalCounter` alone for the queries that read the FDM id from the JSON;
/// - by FDM reference a request points at (the refunds and payment corrections of a sale,
///   [`crate::queries::fiscal::find_referencing_events`]): the request's `fdmRef.totalCounter`;
/// - by printed ticket number ([`crate::queries::fiscal::find_tickets_by_number`]): the
///   request's `posFiscalTicketNo`;
/// - by booking period (the X and Z reports): the request's `bookingPeriodId`.
pub(crate) const MIGRATION_103_ARCHIVE_LOOKUP_INDEXES: &str = r"
CREATE INDEX IF NOT EXISTS idx_fiscal_events_fdm_total
    ON fiscal_events(fdm_id, json_extract(fdm_response_json, '$.fdmRef.totalCounter'))
    WHERE json_valid(fdm_response_json);
CREATE INDEX IF NOT EXISTS idx_fiscal_events_response_total
    ON fiscal_events(json_extract(fdm_response_json, '$.fdmRef.totalCounter'))
    WHERE json_valid(fdm_response_json);
CREATE INDEX IF NOT EXISTS idx_fiscal_events_request_ref
    ON fiscal_events(json_extract(event_data_json, '$.fdmRef.totalCounter'))
    WHERE json_valid(event_data_json);
CREATE INDEX IF NOT EXISTS idx_fiscal_events_ticket_no
    ON fiscal_events(json_extract(event_data_json, '$.posFiscalTicketNo'))
    WHERE json_valid(event_data_json);
CREATE INDEX IF NOT EXISTS idx_fiscal_events_booking_period
    ON fiscal_events(json_extract(event_data_json, '$.bookingPeriodId'))
    WHERE json_valid(event_data_json);
";
