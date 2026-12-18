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
///
/// It also adds `fiscal_events.fdm_raw_response`, nullable: the FDM's answer body exactly as
/// it came over the wire, next to the parsed `fdm_response_json`. Like every column of the
/// archive it is written by the INSERT of the event and never after (migration 4 refuses any
/// UPDATE); NULL for the events archived before, and for those without an answer.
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

ALTER TABLE fiscal_events ADD COLUMN fdm_raw_response TEXT;
";

/// v104 - integrity triggers (review P25 and the low findings): rules the Rust code follows,
/// now kept by the database too, so a bug or a stray statement cannot break them.
///
/// - `order_entries.sent_event_id` is set once, from NULL to the event that sent the entry:
///   reset to NULL, the entries would be sent again (migration 2 left the column out of its
///   append-only trigger so it could be set).
/// - A resolved `pending_signs` row keeps its context (migration 10 froze every other column).
/// - A closed order never changes status again, and a voided one never reopens. A voided
///   order may still close: the engine voids an unsigned refund order after an FDM failure,
///   and the FDM's late answer, applied at the retry, closes it (the signed event wins).
/// - The fiscal content of the lines of an order that is no longer open does not change: no
///   new line, no deleted line, no change of item, quantity, price, VAT, name, options,
///   weight or department. The local columns (kitchen notes, their print mark) stay
///   writable.
/// - `payments` is append-only.
/// - A fiscal counter only goes up, but for its wrap from 999 999 999 back to 1 (SCE 2.0);
///   its row is never deleted.
/// - The line deletion, payment deletion and counter rules apply once the database holds a
///   fiscal event: before that, nothing was signed and a seed may start again
///   (`install::apply_seed` refuses a database with events; `seed_spf_test.sql` and the
///   Android demo seed delete the orders, lines, payments and counters of an earlier seed).
///   `fiscal_events` is append-only, so once an event exists the rules cannot be lifted.
///   The live FDM kit's counter restore (`pos-engine-testkit` `live.rs`,
///   `scripts/live_app/start.sh`: `ON CONFLICT ... DO UPDATE SET current_value = ...`)
///   runs on a database just made or seeded, with no event, so it may set any value.
/// - A Z number is used once (`next_z_report_number` is MAX + 1). A trigger rather than a
///   UNIQUE index: an index would refuse to build, and the till to start, on a database
///   that already holds a duplicate; the trigger refuses only the new ones. A training Z
///   stores no row.
/// - A gift voucher's balance never goes below zero: one positive issue first, then
///   negative redeems and at most one cancel, none above the balance and none after the
///   cancel.
pub(crate) const MIGRATION_104_INTEGRITY_TRIGGERS: &str = r"
CREATE TRIGGER IF NOT EXISTS order_entries_sent_once
BEFORE UPDATE OF sent_event_id ON order_entries
WHEN OLD.sent_event_id IS NOT NULL AND NEW.sent_event_id IS NOT OLD.sent_event_id
BEGIN
    SELECT RAISE(ABORT, 'an order entry is sent once');
END;

CREATE TRIGGER IF NOT EXISTS pending_signs_context_frozen
BEFORE UPDATE OF context_json ON pending_signs
WHEN OLD.status <> 'open' AND NEW.context_json IS NOT OLD.context_json
BEGIN
    SELECT RAISE(ABORT, 'a resolved sign request cannot change');
END;

CREATE TRIGGER IF NOT EXISTS orders_no_reopen
BEFORE UPDATE OF status ON orders
WHEN OLD.status <> 'open' AND NEW.status IS NOT OLD.status
    AND NOT (OLD.status = 'voided' AND NEW.status = 'closed')
BEGIN
    SELECT RAISE(ABORT, 'a closed or voided order cannot change status');
END;

CREATE TRIGGER IF NOT EXISTS order_lines_no_insert_unless_open
BEFORE INSERT ON order_lines
WHEN (SELECT status FROM orders WHERE id = NEW.order_id) <> 'open'
BEGIN
    SELECT RAISE(ABORT, 'the order is not open');
END;

CREATE TRIGGER IF NOT EXISTS order_lines_no_delete_unless_open
BEFORE DELETE ON order_lines
WHEN EXISTS (SELECT 1 FROM fiscal_events)
    AND (SELECT status FROM orders WHERE id = OLD.order_id) <> 'open'
BEGIN
    SELECT RAISE(ABORT, 'the order is not open');
END;

CREATE TRIGGER IF NOT EXISTS order_lines_no_update_unless_open
BEFORE UPDATE OF order_id, menu_item_id, quantity, unit_price_cents, vat_code, name,
    modifiers_json, department_id, department_name, weight_grams, weighed_amount_cents
ON order_lines
WHEN (SELECT status FROM orders WHERE id = OLD.order_id) <> 'open'
    OR (SELECT status FROM orders WHERE id = NEW.order_id) <> 'open'
BEGIN
    SELECT RAISE(ABORT, 'the order is not open');
END;

CREATE TRIGGER IF NOT EXISTS payments_no_update
BEFORE UPDATE ON payments
BEGIN
    SELECT RAISE(ABORT, 'payments are append-only');
END;

CREATE TRIGGER IF NOT EXISTS payments_no_delete
BEFORE DELETE ON payments
WHEN EXISTS (SELECT 1 FROM fiscal_events)
BEGIN
    SELECT RAISE(ABORT, 'payments are append-only');
END;

CREATE TRIGGER IF NOT EXISTS fiscal_counters_only_increase
BEFORE UPDATE ON fiscal_counters
WHEN EXISTS (SELECT 1 FROM fiscal_events)
    AND (NEW.event_label IS NOT OLD.event_label
        OR (NEW.current_value <= OLD.current_value
            AND NOT (NEW.current_value = 1 AND OLD.current_value >= 999999999)))
BEGIN
    SELECT RAISE(ABORT, 'a fiscal counter only goes up');
END;

CREATE TRIGGER IF NOT EXISTS fiscal_counters_no_delete
BEFORE DELETE ON fiscal_counters
WHEN EXISTS (SELECT 1 FROM fiscal_events)
BEGIN
    SELECT RAISE(ABORT, 'a fiscal counter is never deleted');
END;

CREATE TRIGGER IF NOT EXISTS gift_voucher_movements_balance
BEFORE INSERT ON gift_voucher_movements
WHEN (NEW.kind = 'issue' AND (NEW.amount_cents <= 0 OR EXISTS (
          SELECT 1 FROM gift_voucher_movements WHERE voucher_id = NEW.voucher_id)))
    OR (NEW.kind IN ('redeem', 'cancel') AND (
          NEW.amount_cents >= 0
          OR NOT EXISTS (SELECT 1 FROM gift_voucher_movements
                         WHERE voucher_id = NEW.voucher_id AND kind = 'issue')
          OR EXISTS (SELECT 1 FROM gift_voucher_movements
                     WHERE voucher_id = NEW.voucher_id AND kind = 'cancel')
          OR (SELECT SUM(amount_cents) FROM gift_voucher_movements
              WHERE voucher_id = NEW.voucher_id) + NEW.amount_cents < 0))
BEGIN
    SELECT RAISE(ABORT, 'gift voucher balance: movement refused');
END;

CREATE TRIGGER IF NOT EXISTS z_reports_unique_number
BEFORE INSERT ON z_reports
WHEN EXISTS (SELECT 1 FROM z_reports WHERE sequence_number = NEW.sequence_number)
BEGIN
    SELECT RAISE(ABORT, 'this Z number is taken');
END;
";

#[cfg(test)]
mod tests {
    use rusqlite::Connection;

    fn setup() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        crate::migrate::run_migrations(&conn).unwrap();
        conn.execute_batch(
            "INSERT INTO categories (id) VALUES (1);
             INSERT INTO menu_items (id, category_id, price_cents, vat_code) VALUES (1, 1, 450, 'B');
             INSERT INTO orders (id, order_type, user_insz) VALUES (1, 'dine_in', '00000000029');
             INSERT INTO order_lines (id, order_id, menu_item_id, unit_price_cents, vat_code, name)
                 VALUES (1, 1, 1, 450, 'B', 'Maki');
             INSERT INTO fiscal_events (id, event_type, sequence_number, order_id, pos_id,
                 terminal_id, user_insz, event_data_json)
                 VALUES (1, 'P', 1, 1, 'P', 'T', '00000000029', '{}'),
                        (2, 'P', 2, 1, 'P', 'T', '00000000029', '{}');",
        )
        .unwrap();
        conn
    }

    fn refused(conn: &Connection, sql: &str) -> String {
        conn.execute_batch(sql)
            .expect_err(&format!("{sql} must be refused"))
            .to_string()
    }

    /// P25: an entry is sent once; reset to NULL it would be sent again.
    #[test]
    fn an_entry_is_sent_once() {
        let conn = setup();
        conn.execute_batch(
            "INSERT INTO order_entries (id, order_id, line_id, menu_item_id, quantity,
                 unit_price_cents, vat_code, name, department_id, department_name, kind,
                 created_at)
             VALUES (1, 1, 1, 1, 1, 450, 'B', 'Maki', '1', 'Food', 'entry', '2026-12-17');
             UPDATE order_entries SET sent_event_id = NULL WHERE id = 1;
             UPDATE order_entries SET sent_event_id = 1 WHERE id = 1;
             UPDATE order_entries SET sent_event_id = 1 WHERE id = 1;",
        )
        .unwrap();
        let err = refused(&conn, "UPDATE order_entries SET sent_event_id = NULL");
        assert!(err.contains("sent once"), "{err}");
        refused(&conn, "UPDATE order_entries SET sent_event_id = 2");
    }

    /// P25: a resolved sign request keeps its context; an open one changes it only as it
    /// is resolved (migration 10).
    #[test]
    fn a_resolved_request_keeps_its_context() {
        let conn = setup();
        conn.execute_batch(
            "INSERT INTO pending_signs (event_label, first_ticket_no, ticket_count, mutation,
                 is_training, request_body, archive_json, kind, subject, context_json, user_insz)
             VALUES ('N', 1, 1, 'signSale', 0, '{}', '[]', 'sale', 's', '{}', '00000000029');
             UPDATE pending_signs SET status = 'signed', context_json = '{\"a\":1}',
                 fiscal_event_id = 1;",
        )
        .unwrap();
        let err = refused(&conn, "UPDATE pending_signs SET context_json = '{}'");
        assert!(err.contains("cannot change"), "{err}");
    }

    /// P25: a closed order stays closed, a voided one never reopens (it may close when a
    /// late FDM answer signs it).
    #[test]
    fn a_closed_order_never_reopens() {
        let conn = setup();
        conn.execute_batch(
            "UPDATE orders SET status = 'closed' WHERE id = 1;
             UPDATE orders SET status = 'closed', total_cents = 450 WHERE id = 1;",
        )
        .unwrap();
        let err = refused(&conn, "UPDATE orders SET status = 'open' WHERE id = 1");
        assert!(err.contains("cannot change status"), "{err}");
        refused(&conn, "UPDATE orders SET status = 'voided' WHERE id = 1");
        conn.execute_batch(
            "INSERT INTO orders (id, order_type, user_insz) VALUES (2, 'takeaway', '00000000029');
             UPDATE orders SET status = 'voided' WHERE id = 2;",
        )
        .unwrap();
        refused(&conn, "UPDATE orders SET status = 'open' WHERE id = 2");
        conn.execute_batch("UPDATE orders SET status = 'closed' WHERE id = 2")
            .unwrap();
        refused(&conn, "UPDATE orders SET status = 'voided' WHERE id = 2");
    }

    /// P25: the lines of an order that is no longer open keep their fiscal content; their
    /// kitchen note mark stays writable.
    #[test]
    fn the_lines_of_a_closed_order_are_frozen() {
        let conn = setup();
        conn.execute_batch(
            "UPDATE order_lines SET quantity = 2 WHERE id = 1;
             UPDATE orders SET status = 'closed' WHERE id = 1;
             UPDATE order_lines SET kitchen_note = 'x', kitchen_note_printed = 'x' WHERE id = 1;",
        )
        .unwrap();
        for sql in [
            "UPDATE order_lines SET quantity = 3 WHERE id = 1",
            "UPDATE order_lines SET unit_price_cents = 1 WHERE id = 1",
            "UPDATE order_lines SET vat_code = 'A' WHERE id = 1",
            "UPDATE order_lines SET name = 'Other' WHERE id = 1",
            "DELETE FROM order_lines WHERE id = 1",
            "INSERT INTO order_lines (order_id, menu_item_id, unit_price_cents, vat_code, name)
                 VALUES (1, 1, 450, 'B', 'Maki')",
        ] {
            let err = refused(&conn, sql);
            assert!(err.contains("not open"), "{sql}: {err}");
        }
        // Nor moved into a closed order from an open one.
        conn.execute_batch(
            "INSERT INTO orders (id, order_type, user_insz) VALUES (2, 'dine_in', '00000000029');
             INSERT INTO order_lines (id, order_id, menu_item_id, unit_price_cents, vat_code, name)
                 VALUES (2, 2, 1, 450, 'B', 'Maki');",
        )
        .unwrap();
        refused(&conn, "UPDATE order_lines SET order_id = 1 WHERE id = 2");
    }

    /// P25: payments are append-only.
    #[test]
    fn payments_are_append_only() {
        let conn = setup();
        conn.execute_batch(
            "INSERT INTO payments (order_id, method, amount_cents) VALUES (1, 'cash', 450)",
        )
        .unwrap();
        refused(&conn, "UPDATE payments SET method = 'card'");
        refused(&conn, "DELETE FROM payments");
    }

    /// P25: a counter only goes up, but for its wrap to 1 after 999 999 999.
    #[test]
    fn a_fiscal_counter_only_goes_up_but_wraps() {
        let conn = setup();
        conn.execute_batch(
            "INSERT INTO fiscal_counters (event_label, current_value) VALUES ('N', 5);
             UPDATE fiscal_counters SET current_value = 6;",
        )
        .unwrap();
        let err = refused(&conn, "UPDATE fiscal_counters SET current_value = 4");
        assert!(err.contains("only goes up"), "{err}");
        refused(&conn, "UPDATE fiscal_counters SET current_value = 6");
        refused(&conn, "UPDATE fiscal_counters SET current_value = 1");
        refused(&conn, "UPDATE fiscal_counters SET event_label = 'P'");
        refused(&conn, "DELETE FROM fiscal_counters");
        conn.execute_batch(
            "UPDATE fiscal_counters SET current_value = 999999999;
             UPDATE fiscal_counters SET current_value = 1;",
        )
        .unwrap();
    }

    /// P25: before the first fiscal event a seed starts again (the statements of
    /// `seed_spf_test.sql` and the Android demo seed: lines, payments and counters of an
    /// earlier seed deleted, counters written lower, the live kit's restore); once an event
    /// exists the same statements are refused.
    #[test]
    fn a_database_without_events_can_be_reseeded_but_not_once_one_exists() {
        const RESEED: &str = "DELETE FROM order_lines;
             DELETE FROM payments;
             DELETE FROM fiscal_counters;
             INSERT INTO fiscal_counters (event_label, current_value) VALUES ('N', 0);";
        const RESTORE: &str = "INSERT INTO fiscal_counters (event_label, current_value)
             VALUES ('N', 3)
             ON CONFLICT(event_label) DO UPDATE SET current_value = excluded.current_value";
        let conn = Connection::open_in_memory().unwrap();
        crate::migrate::run_migrations(&conn).unwrap();
        let earlier_seed = "INSERT INTO categories (id) VALUES (1);
             INSERT INTO menu_items (id, category_id, price_cents, vat_code) VALUES (1, 1, 450, 'B');
             INSERT INTO orders (id, order_type, user_insz) VALUES (1, 'dine_in', '00000000029');
             INSERT INTO order_lines (id, order_id, menu_item_id, unit_price_cents, vat_code, name)
                 VALUES (1, 1, 1, 450, 'B', 'Maki');
             INSERT INTO payments (order_id, method, amount_cents) VALUES (1, 'cash', 450);
             UPDATE orders SET status = 'closed' WHERE id = 1;
             INSERT INTO fiscal_counters (event_label, current_value) VALUES ('N', 7);";
        conn.execute_batch(earlier_seed).unwrap();
        conn.execute_batch(RESEED).unwrap();
        conn.execute_batch(RESTORE).unwrap();
        conn.execute_batch("UPDATE fiscal_counters SET current_value = 1")
            .unwrap();

        conn.execute_batch(
            "INSERT INTO order_lines (id, order_id, menu_item_id, unit_price_cents, vat_code, name)
                 VALUES (2, 1, 1, 450, 'B', 'Maki');",
        )
        .expect_err("a closed order takes no line, events or not");
        conn.execute_batch(
            "INSERT INTO orders (id, order_type, user_insz) VALUES (2, 'dine_in', '00000000029');
             INSERT INTO order_lines (id, order_id, menu_item_id, unit_price_cents, vat_code, name)
                 VALUES (2, 2, 1, 450, 'B', 'Maki');
             INSERT INTO payments (order_id, method, amount_cents) VALUES (2, 'cash', 450);
             UPDATE orders SET status = 'closed' WHERE id = 2;
             INSERT INTO fiscal_events (id, event_type, sequence_number, order_id, pos_id,
                 terminal_id, user_insz, event_data_json)
                 VALUES (1, 'N', 1, 2, 'P', 'T', '00000000029', '{}');",
        )
        .unwrap();
        refused(&conn, "DELETE FROM order_lines");
        refused(&conn, "DELETE FROM payments");
        refused(&conn, "DELETE FROM fiscal_counters");
        conn.execute_batch("UPDATE fiscal_counters SET current_value = 5")
            .unwrap();
        refused(&conn, RESTORE);
        refused(&conn, "UPDATE fiscal_counters SET current_value = 0");
    }

    /// Low: a voucher is issued once, then redeemed within its balance, and nothing moves
    /// after its cancel.
    #[test]
    fn a_gift_voucher_balance_never_goes_below_zero() {
        let conn = setup();
        conn.execute_batch(
            "INSERT INTO gift_vouchers (id, code, face_value_cents, issued_on, expires_on,
                 training, issue_event_id, issue_order_id, issue_line_id)
             VALUES (1, '123456789012', 5000, '2026-12-17', '2027-12-17', 0, 1, 1, 1);",
        )
        .unwrap();
        let movement = |kind: &str, amount: i64| {
            conn.execute(
                "INSERT INTO gift_voucher_movements (voucher_id, kind, amount_cents,
                     fiscal_event_id) VALUES (1, ?1, ?2, 1)",
                rusqlite::params![kind, amount],
            )
        };
        assert!(
            movement("redeem", -100).is_err(),
            "nothing before the issue"
        );
        assert!(movement("issue", 0).is_err());
        movement("issue", 5000).unwrap();
        assert!(movement("issue", 5000).is_err(), "issued once");
        movement("redeem", -3000).unwrap();
        assert!(movement("redeem", -2001).is_err(), "above the balance");
        assert!(movement("redeem", 100).is_err(), "a redeem is negative");
        movement("redeem", -2000).unwrap();
        assert!(movement("cancel", -1).is_err());
        movement("issue", 0).unwrap_err();
    }

    #[test]
    fn a_gift_voucher_is_cancelled_once_and_then_never_moves() {
        let conn = setup();
        conn.execute_batch(
            "INSERT INTO gift_vouchers (id, code, face_value_cents, issued_on, expires_on,
                 training, issue_event_id, issue_order_id, issue_line_id)
             VALUES (1, '123456789012', 5000, '2026-12-17', '2027-12-17', 0, 1, 1, 1);
             INSERT INTO gift_voucher_movements (voucher_id, kind, amount_cents, fiscal_event_id)
                 VALUES (1, 'issue', 5000, 1), (1, 'cancel', -5000, 2);",
        )
        .unwrap();
        for (kind, amount) in [("cancel", -1), ("redeem", -1)] {
            let err = conn
                .execute(
                    "INSERT INTO gift_voucher_movements (voucher_id, kind, amount_cents,
                         fiscal_event_id) VALUES (1, ?1, ?2, 2)",
                    rusqlite::params![kind, amount],
                )
                .unwrap_err();
            assert!(err.to_string().contains("gift voucher"), "{err}");
        }
    }

    /// Low: a Z number is used once.
    #[test]
    fn a_z_number_is_used_once() {
        let conn = setup();
        let n = crate::queries::reports::next_z_report_number(&conn).unwrap();
        crate::queries::reports::save_z_report(&conn, "2026-12-17", n, "{}", Some(1)).unwrap();
        let err = crate::queries::reports::save_z_report(&conn, "2026-12-18", n, "{}", Some(2))
            .unwrap_err();
        assert!(err.to_string().contains("Z number is taken"), "{err}");
        let next = crate::queries::reports::next_z_report_number(&conn).unwrap();
        crate::queries::reports::save_z_report(&conn, "2026-12-18", next, "{}", Some(2)).unwrap();
    }

    /// The raw FDM answer is stored with the event, NULL by default, and never rewritten.
    #[test]
    fn the_raw_fdm_answer_is_written_with_the_event_only() {
        let conn = setup();
        let raw: Option<String> = conn
            .query_row(
                "SELECT fdm_raw_response FROM fiscal_events WHERE id = 1",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(raw, None);
        conn.execute(
            "INSERT INTO fiscal_events (id, event_type, sequence_number, pos_id, terminal_id,
                 user_insz, event_data_json, fdm_raw_response)
             VALUES (3, 'N', 1, 'P', 'T', '00000000029', '{}', ?1)",
            [r#"{"data":{"signSale":{}}}"#],
        )
        .unwrap();
        refused(
            &conn,
            "UPDATE fiscal_events SET fdm_raw_response = 'x' WHERE id = 1",
        );
        refused(
            &conn,
            "UPDATE fiscal_events SET fdm_raw_response = NULL WHERE id = 3",
        );
    }
}
