use rusqlite::{Connection, params};

/// Minimal fiscal event info needed for copy operations.
#[derive(Debug, Clone)]
pub struct FiscalEventRef {
    pub id: i64,
    pub event_type: String,
    pub sequence_number: i64,
    pub order_id: Option<i64>,
    pub fdm_id: Option<String>,
    pub fdm_datetime: Option<String>,
    pub event_label: Option<String>,
    pub event_counter: Option<i64>,
    pub total_counter: Option<i64>,
    pub short_signature: Option<String>,
    pub qr_data: Option<String>,
    pub fdm_response_json: Option<String>,
    /// Operator who registered the event.
    pub user_insz: String,
    /// The signed request, as sent to the FDM.
    pub event_data_json: String,
}

/// Get a fiscal event by ID.
pub fn get_fiscal_event(
    conn: &Connection,
    event_id: i64,
) -> Result<Option<FiscalEventRef>, rusqlite::Error> {
    let mut stmt = conn.prepare(
        "SELECT id, event_type, sequence_number, order_id,
                fdm_id, fdm_datetime, event_label,
                short_signature, qr_data, fdm_response_json,
                user_insz, event_data_json
         FROM fiscal_events WHERE id = ?1",
    )?;

    let mut rows = stmt.query_map(params![event_id], |row| {
        Ok(FiscalEventRef {
            id: row.get(0)?,
            event_type: row.get(1)?,
            sequence_number: row.get(2)?,
            order_id: row.get(3)?,
            fdm_id: row.get(4)?,
            fdm_datetime: row.get(5)?,
            event_label: row.get(6)?,
            event_counter: None,
            total_counter: None,
            short_signature: row.get(7)?,
            qr_data: row.get(8)?,
            fdm_response_json: row.get(9)?,
            user_insz: row.get(10)?,
            event_data_json: row.get(11)?,
        })
    })?;

    match rows.next() {
        Some(Ok(mut event)) => {
            // Extract counters from fdm_response_json if available
            if let Some(fdm_ref) = event
                .fdm_response_json
                .as_deref()
                .and_then(|s| serde_json::from_str::<serde_json::Value>(s).ok())
                .and_then(|val| val.get("fdmRef").cloned())
            {
                event.event_counter = fdm_ref
                    .get("eventCounter")
                    .and_then(serde_json::Value::as_i64);
                event.total_counter = fdm_ref
                    .get("totalCounter")
                    .and_then(serde_json::Value::as_i64);
            }
            Ok(Some(event))
        }
        Some(Err(e)) => Err(e),
        None => Ok(None),
    }
}

/// The query of [`find_by_fdm_ref`]: `idx_fiscal_events_fdm_total` (migration 103) serves it.
const FIND_BY_FDM_REF_SQL: &str = "SELECT id FROM fiscal_events
     WHERE json_valid(fdm_response_json)
       AND fdm_id = ?1 AND event_label = ?2
       AND json_extract(fdm_response_json, '$.fdmRef.eventCounter') = ?3
       AND json_extract(fdm_response_json, '$.fdmRef.totalCounter') = ?4";

/// The archived event the FDM signed as `fdm_id` / `event_label` /
/// `event_counter` / `total_counter`, if any.
pub fn find_by_fdm_ref(
    conn: &Connection,
    fdm_id: &str,
    event_label: &str,
    event_counter: i64,
    total_counter: i64,
) -> Result<Option<FiscalEventRef>, rusqlite::Error> {
    let id: Option<i64> = conn
        .query_row(
            FIND_BY_FDM_REF_SQL,
            params![fdm_id, event_label, event_counter, total_counter],
            |r| r.get(0),
        )
        .map(Some)
        .or_else(|e| match e {
            rusqlite::Error::QueryReturnedNoRows => Ok(None),
            e => Err(e),
        })?;
    match id {
        Some(id) => get_fiscal_event(conn, id),
        None => Ok(None),
    }
}

/// The query of [`find_referencing_events`]: `idx_fiscal_events_request_ref` (migration 103)
/// serves it, so only the events whose request names the same `totalCounter` are read.
/// Public for the query plan tests of the callers (pos-engine refunds and payment
/// corrections).
pub const REFERENCING_SQL: &str =
    "SELECT event_data_json, created_at, fdm_response_json FROM fiscal_events
     WHERE json_valid(event_data_json)
       AND json_extract(event_data_json, '$.fdmRef.totalCounter') = ?5
       AND json_extract(event_data_json, '$.fdmRef.fdmId') = ?1
       AND json_extract(event_data_json, '$.fdmRef.fdmDateTime') = ?2
       AND json_extract(event_data_json, '$.fdmRef.eventLabel') = ?3
       AND json_extract(event_data_json, '$.fdmRef.eventCounter') = ?4
     ORDER BY id";

/// An archived event whose request points at another signed event (its `fdmRef`): a refund
/// or a payment correction of a sale.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReferencingEvent {
    /// The request, as sent to the FDM.
    pub event_data_json: String,
    pub created_at: String,
    /// The FDM's answer, `None` while unsigned.
    pub fdm_response_json: Option<String>,
}

/// Every archived event whose request references the signed event `fdm_id` /
/// `fdm_date_time` / `event_label` / `event_counter` / `total_counter`, in archive order.
/// Indexed by the referenced `totalCounter`, it reads only the events that name it instead of
/// parsing every request of the archive.
pub fn find_referencing_events(
    conn: &Connection,
    fdm_id: &str,
    fdm_date_time: &str,
    event_label: &str,
    event_counter: i64,
    total_counter: i64,
) -> Result<Vec<ReferencingEvent>, rusqlite::Error> {
    let mut stmt = conn.prepare(REFERENCING_SQL)?;
    let rows = stmt.query_map(
        params![
            fdm_id,
            fdm_date_time,
            event_label,
            event_counter,
            total_counter
        ],
        |row| {
            Ok(ReferencingEvent {
                event_data_json: row.get(0)?,
                created_at: row.get(1)?,
                fdm_response_json: row.get(2)?,
            })
        },
    )?;
    rows.collect()
}

/// List recent fiscal events (for copy selection).
pub fn list_recent_events(
    conn: &Connection,
    limit: i64,
) -> Result<Vec<FiscalEventRef>, rusqlite::Error> {
    let mut stmt = conn.prepare(
        "SELECT id, event_type, sequence_number, order_id,
                fdm_id, fdm_datetime, event_label,
                short_signature, qr_data, fdm_response_json,
                user_insz, event_data_json
         FROM fiscal_events
         ORDER BY id DESC LIMIT ?1",
    )?;

    let rows = stmt.query_map(params![limit], |row| {
        Ok(FiscalEventRef {
            id: row.get(0)?,
            event_type: row.get(1)?,
            sequence_number: row.get(2)?,
            order_id: row.get(3)?,
            fdm_id: row.get(4)?,
            fdm_datetime: row.get(5)?,
            event_label: row.get(6)?,
            event_counter: None,
            total_counter: None,
            short_signature: row.get(7)?,
            qr_data: row.get(8)?,
            fdm_response_json: row.get(9)?,
            user_insz: row.get(10)?,
            event_data_json: row.get(11)?,
        })
    })?;

    rows.collect()
}

/// Recent closed N-events with order info for the refund picker.
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RefundableEvent {
    pub fiscal_event_id: i64,
    pub ticket_number: i64,
    pub order_id: i64,
    pub table_number: Option<i32>,
    pub total_cents: i64,
    pub created_at: String,
}

/// List recent N-type events that can be refunded: sales, not the
/// ones closed unpaid, and not the refunds themselves (an order whose
/// quantities add up below zero, the rule of `refund_sale`).
pub fn list_refundable_events(
    conn: &Connection,
    limit: i64,
) -> Result<Vec<RefundableEvent>, rusqlite::Error> {
    let mut stmt = conn.prepare(
        "SELECT fe.id, fe.sequence_number, fe.order_id,
                o.table_number, o.total_cents, fe.created_at
         FROM fiscal_events fe
         JOIN orders o ON o.id = fe.order_id
         WHERE fe.event_type = 'N'
           AND o.status = 'closed'
           -- A sale closed unpaid (no payment line) has nothing to
           -- pay back.
           AND COALESCE(json_array_length(fe.event_data_json, '$.financials'), 1) > 0
           -- A refund is refunded by selling again, never from this list
           -- (UX review 2026-12-18 section 4.2).
           AND (SELECT COALESCE(SUM(ol.quantity), 0) FROM order_lines ol
                WHERE ol.order_id = o.id) >= 0
         ORDER BY fe.created_at DESC
         LIMIT ?1",
    )?;

    let rows = stmt.query_map(params![limit], |row| {
        Ok(RefundableEvent {
            fiscal_event_id: row.get(0)?,
            ticket_number: row.get(1)?,
            order_id: row.get(2)?,
            table_number: row.get(3)?,
            total_cents: row.get(4)?,
            created_at: row.get(5)?,
        })
    })?;

    rows.collect()
}

/// A ticket the customer received, for the copy picker.
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CopyableTicket {
    pub fiscal_event_id: i64,
    /// N (sale or refund), P (pre-bill) or T (training).
    pub event_label: String,
    /// `posFiscalTicketNo`, as printed on the ticket.
    pub ticket_number: i64,
    pub table_number: Option<i32>,
    /// The ticket's own total (`transactionTotal`), negative for a
    /// refund: never the order's current total, which a pre-bill's
    /// table may have changed since.
    pub total_cents: i64,
    pub created_at: String,
    /// How it was paid, in signing order without repeats: `cash`, `card`
    /// or `other`. Empty when nothing was paid (a pre-bill, a free sale).
    pub payment_methods: Vec<String>,
}

/// The payment methods of a signed request's `financials`, as
/// [`CopyableTicket::payment_methods`] names them.
fn payment_methods(financials: Option<String>) -> Vec<String> {
    let lines: Vec<serde_json::Value> = financials
        .and_then(|json| serde_json::from_str(&json).ok())
        .unwrap_or_default();
    let mut methods: Vec<String> = Vec::new();
    for line in lines.iter().filter(|l| l["amountType"] == "PAYMENT") {
        let method = match line["type"].as_str().unwrap_or_default() {
            "CASH" => "cash",
            t if t.starts_with("CARD_") => "card",
            _ => "other",
        };
        if !methods.iter().any(|m| m == method) {
            methods.push(method.to_string());
        }
    }
    methods
}

/// Recent tickets that may be copied (event C): signed N, P and T
/// events a customer received (`ticketMedium` other than NONE). Order
/// registrations (P, NONE), social, cash and report events are left
/// out; newest first.
pub fn list_copyable_tickets(
    conn: &Connection,
    limit: i64,
) -> Result<Vec<CopyableTicket>, rusqlite::Error> {
    let mut stmt = conn.prepare(
        "SELECT fe.id, fe.event_label,
                json_extract(fe.event_data_json, '$.posFiscalTicketNo'),
                o.table_number,
                CAST(ROUND(COALESCE(json_extract(fe.event_data_json,
                    '$.transaction.transactionTotal'), 0) * 100) AS INTEGER),
                fe.created_at,
                json_extract(fe.event_data_json, '$.financials')
         FROM fiscal_events fe
         LEFT JOIN orders o ON o.id = fe.order_id
         WHERE fe.event_type IN ('N', 'P', 'T')
           AND fe.fdm_id IS NOT NULL
           AND COALESCE(json_extract(fe.event_data_json, '$.ticketMedium'), 'NONE') <> 'NONE'
         ORDER BY fe.id DESC
         LIMIT ?1",
    )?;
    let rows = stmt.query_map(params![limit], |row| {
        Ok(CopyableTicket {
            fiscal_event_id: row.get(0)?,
            event_label: row.get(1)?,
            ticket_number: row.get(2)?,
            table_number: row.get(3)?,
            total_cents: row.get(4)?,
            created_at: row.get(5)?,
            payment_methods: payment_methods(row.get(6)?),
        })
    })?;
    rows.collect()
}

/// A signed ticket found by the number printed on it.
#[derive(Debug, Clone)]
pub struct TicketByNumber {
    pub fiscal_event_id: i64,
    /// N (sale or refund), P (pre-bill) or T (training).
    pub event_label: String,
    /// `posFiscalTicketNo`, as printed on the ticket.
    pub ticket_number: i64,
    pub order_id: Option<i64>,
    pub order_status: Option<String>,
    pub table_number: Option<i32>,
    /// The order's total, as the refund list shows it.
    pub order_total_cents: Option<i64>,
    /// The ticket's own total (`transactionTotal`), negative for a refund.
    pub total_cents: i64,
    /// `ticketMedium` of the request: NONE when no ticket was given.
    pub ticket_medium: String,
    pub created_at: String,
    /// See [`CopyableTicket::payment_methods`].
    pub payment_methods: Vec<String>,
}

/// The query of [`find_tickets_by_number`]: `idx_fiscal_events_ticket_no` (migration 103)
/// serves it.
const TICKETS_BY_NUMBER_SQL: &str = "SELECT fe.id, fe.event_label,
                json_extract(fe.event_data_json, '$.posFiscalTicketNo'),
                fe.order_id, o.status, o.table_number, o.total_cents,
                CAST(ROUND(COALESCE(json_extract(fe.event_data_json,
                    '$.transaction.transactionTotal'), 0) * 100) AS INTEGER),
                COALESCE(json_extract(fe.event_data_json, '$.ticketMedium'), 'NONE'),
                fe.created_at,
                json_extract(fe.event_data_json, '$.financials')
         FROM fiscal_events fe
         LEFT JOIN orders o ON o.id = fe.order_id
         WHERE fe.event_type IN ('N', 'P', 'T')
           AND fe.fdm_id IS NOT NULL
           AND json_valid(fe.event_data_json)
           AND json_extract(fe.event_data_json, '$.posFiscalTicketNo') = ?1
           AND (fe.event_type = 'N'
                OR COALESCE(json_extract(fe.event_data_json, '$.ticketMedium'), 'NONE') <> 'NONE')
         ORDER BY fe.id DESC
         LIMIT ?2";

/// The signed N, P and T events that carry ticket number `number`,
/// newest first. Each label counts its own numbers, so one number can
/// name a sale, a pre-bill and a training ticket. A ticket the
/// customer cannot hold (a P order registration, `ticketMedium` NONE)
/// is left out; a sale is kept whatever its medium, like the refund
/// list.
pub fn find_tickets_by_number(
    conn: &Connection,
    number: i64,
    limit: i64,
) -> Result<Vec<TicketByNumber>, rusqlite::Error> {
    let mut stmt = conn.prepare(TICKETS_BY_NUMBER_SQL)?;
    let rows = stmt.query_map(params![number, limit], |row| {
        Ok(TicketByNumber {
            fiscal_event_id: row.get(0)?,
            event_label: row.get(1)?,
            ticket_number: row.get(2)?,
            order_id: row.get(3)?,
            order_status: row.get(4)?,
            table_number: row.get(5)?,
            order_total_cents: row.get(6)?,
            total_cents: row.get(7)?,
            ticket_medium: row.get(8)?,
            created_at: row.get(9)?,
            payment_methods: payment_methods(row.get(10)?),
        })
    })?;
    rows.collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::run_migrations;

    fn setup() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        run_migrations(&conn).unwrap();
        conn
    }

    fn insert_event(
        conn: &Connection,
        seq: i64,
        event_type: &str,
        order_id: Option<i64>,
        response_json: Option<&str>,
    ) -> i64 {
        conn.execute(
            "INSERT INTO fiscal_events (
                event_type, sequence_number, order_id, pos_id, terminal_id,
                user_insz, event_data_json, fdm_response_json
             ) VALUES (?1, ?2, ?3, 'CFOD0061234567', 'POS1', '00000000029', '{}', ?4)",
            params![event_type, seq, order_id, response_json],
        )
        .unwrap();
        conn.last_insert_rowid()
    }

    #[test]
    fn get_fiscal_event_missing_returns_none() {
        let conn = setup();
        assert!(get_fiscal_event(&conn, 999).unwrap().is_none());
    }

    #[test]
    fn get_fiscal_event_extracts_counters_from_response() {
        let conn = setup();
        let id = insert_event(
            &conn,
            1,
            "N",
            None,
            Some(r#"{"fdmRef":{"eventCounter":7,"totalCounter":123}}"#),
        );
        let event = get_fiscal_event(&conn, id).unwrap().unwrap();
        assert_eq!(event.event_counter, Some(7));
        assert_eq!(event.total_counter, Some(123));
    }

    #[test]
    fn get_fiscal_event_without_response_has_no_counters() {
        let conn = setup();
        let id = insert_event(&conn, 1, "N", None, None);
        let event = get_fiscal_event(&conn, id).unwrap().unwrap();
        assert_eq!(event.event_counter, None);
        assert_eq!(event.total_counter, None);
    }

    #[test]
    fn get_fiscal_event_with_malformed_response_json_has_no_counters() {
        // A corrupt/partial fdm_response_json must not fail the whole
        // lookup - it just yields no counters.
        let conn = setup();
        let id = insert_event(&conn, 1, "N", None, Some("not json"));
        let event = get_fiscal_event(&conn, id).unwrap().unwrap();
        assert_eq!(event.event_counter, None);
        assert_eq!(event.total_counter, None);
    }

    #[test]
    fn list_recent_events_orders_newest_first_and_respects_limit() {
        let conn = setup();
        insert_event(&conn, 1, "N", None, None);
        insert_event(&conn, 2, "N", None, None);
        insert_event(&conn, 3, "P", None, None);

        let all = list_recent_events(&conn, 10).unwrap();
        assert_eq!(all.len(), 3);
        assert_eq!(all[0].sequence_number, 3, "newest first");
        assert_eq!(all[2].sequence_number, 1);

        let limited = list_recent_events(&conn, 2).unwrap();
        assert_eq!(limited.len(), 2);
        assert_eq!(limited[0].sequence_number, 3);
        assert_eq!(limited[1].sequence_number, 2);
    }

    fn seed_order(conn: &Connection, id: i64, table: Option<i32>, total_cents: i64) {
        conn.execute(
            "INSERT INTO orders (id, table_number, order_type, status, user_insz, total_cents)
             VALUES (?1, ?2, 'dine_in', 'closed', '00000000029', ?3)",
            params![id, table, total_cents],
        )
        .unwrap();
    }

    #[test]
    fn refundable_events_only_include_closed_n_events() {
        let conn = setup();
        seed_order(&conn, 1, Some(5), 2500);
        insert_event(&conn, 1, "N", Some(1), None);

        seed_order(&conn, 2, Some(6), 4200);
        // Training sale on order 2: NOT a refundable N event.
        insert_event(&conn, 2, "T", Some(2), None);

        seed_order(&conn, 3, Some(7), 1000);
        // Pro forma (P) is not refundable either.
        insert_event(&conn, 3, "P", Some(3), None);

        let refundable = list_refundable_events(&conn, 20).unwrap();
        assert_eq!(refundable.len(), 1);
        assert_eq!(refundable[0].order_id, 1);
        assert_eq!(refundable[0].total_cents, 2500);
        assert_eq!(refundable[0].table_number, Some(5));
    }

    #[test]
    fn refundable_events_exclude_open_orders() {
        // An N event can theoretically exist while the order is still
        // open in weird replay scenarios; the refund picker must only
        // offer genuinely closed sales.
        let conn = setup();
        conn.execute(
            "INSERT INTO orders (id, table_number, order_type, status, user_insz, total_cents)
             VALUES (1, 5, 'dine_in', 'open', '00000000029', 2500)",
            [],
        )
        .unwrap();
        insert_event(&conn, 1, "N", Some(1), None);

        assert!(list_refundable_events(&conn, 20).unwrap().is_empty());
    }

    #[test]
    fn refundable_events_respects_limit() {
        let conn = setup();
        for i in 1..=5 {
            seed_order(&conn, i, Some(i32::try_from(i).unwrap()), 1000 * i);
            insert_event(&conn, i, "N", Some(i), None);
        }
        assert_eq!(list_refundable_events(&conn, 3).unwrap().len(), 3);
        assert_eq!(list_refundable_events(&conn, 100).unwrap().len(), 5);
    }

    /// The FDM id of a ticket the FDM signed.
    const SIGNED: Option<&str> = Some("CFOD0000000001");

    fn insert_ticket(
        conn: &Connection,
        seq: i64,
        label: &str,
        medium: &str,
        total: f64,
        fdm_id: Option<&str>,
    ) -> i64 {
        let data = format!(
            r#"{{"posFiscalTicketNo":{seq},"ticketMedium":"{medium}","transaction":{{"transactionTotal":{total}}}}}"#
        );
        conn.execute(
            "INSERT INTO fiscal_events (
                event_type, sequence_number, pos_id, terminal_id, user_insz,
                event_data_json, fdm_id, event_label
             ) VALUES (?1, ?2, 'CFOD0061234567', 'POS1', '00000000029', ?3, ?4, ?1)",
            params![label, seq, data, fdm_id],
        )
        .unwrap();
        conn.last_insert_rowid()
    }

    #[test]
    fn only_tickets_a_customer_received_can_be_copied() {
        let conn = setup();
        let sale = insert_ticket(&conn, 1, "N", "PAPER", 12.3, SIGNED);
        insert_ticket(&conn, 2, "P", "NONE", 5.0, SIGNED); // order registration
        let pre_bill = insert_ticket(&conn, 3, "P", "PAPER", 5.0, SIGNED);
        let refund = insert_ticket(&conn, 4, "N", "DIGITAL", -1.1, SIGNED);
        let training = insert_ticket(&conn, 5, "T", "PAPER_DIGITAL", 3.0, SIGNED);
        insert_ticket(&conn, 6, "N", "PAPER", 9.0, None); // never signed
        insert_ticket(&conn, 7, "S", "NONE", 0.0, SIGNED);
        insert_ticket(&conn, 8, "F", "PAPER", 20.0, SIGNED);
        insert_ticket(&conn, 9, "R", "PAPER", 0.0, SIGNED);

        let listed = list_copyable_tickets(&conn, 50).unwrap();
        let ids: Vec<_> = listed.iter().map(|t| t.fiscal_event_id).collect();
        assert_eq!(ids, [training, refund, pre_bill, sale], "newest first");

        let by_id = |id| listed.iter().find(|t| t.fiscal_event_id == id).unwrap();
        assert_eq!(by_id(sale).total_cents, 1230);
        assert_eq!(by_id(sale).ticket_number, 1);
        assert_eq!(by_id(refund).total_cents, -110, "a refund keeps its sign");
        assert_eq!(by_id(training).event_label, "T");
        assert_eq!(list_copyable_tickets(&conn, 2).unwrap().len(), 2);
    }

    /// The query plan of `sql`, one detail per line.
    fn plan(conn: &Connection, sql: &str) -> String {
        let mut stmt = conn.prepare(&format!("EXPLAIN QUERY PLAN {sql}")).unwrap();
        let args: Vec<i64> = vec![1; stmt.parameter_count()];
        stmt.query_map(rusqlite::params_from_iter(args), |r| r.get::<_, String>(3))
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap()
            .join("\n")
    }

    /// `sql` searches `index` and never reads the archive whole.
    fn assert_uses(conn: &Connection, sql: &str, index: &str) {
        let plan = plan(conn, sql);
        assert!(plan.contains(index), "{index} not used:\n{plan}");
        assert!(
            !plan
                .lines()
                .any(|l| l == "SCAN fiscal_events" || l == "SCAN fe"),
            "the archive is scanned:\n{plan}"
        );
    }

    /// P-db-2: the archive look-ups search an index on the JSON field they filter on, and a
    /// malformed answer is still archived (the indexes are partial, `json_valid`).
    #[test]
    fn the_archive_lookups_use_an_index() {
        let conn = setup();
        // (A malformed request is refused already: `fiscal_events_period_open` reads it.)
        insert_event(&conn, 1, "N", None, Some("{not json"));
        assert!(find_by_fdm_ref(&conn, "F1", "N", 1, 1).unwrap().is_none());
        // The migration builds over an archive that holds such a row.
        conn.execute_batch(
            "DROP INDEX idx_fiscal_events_fdm_total; DROP INDEX idx_fiscal_events_response_total;",
        )
        .unwrap();
        for index in crate::schema_integrity::MIGRATION_103_ARCHIVE_LOOKUP_INDEXES
            .split(';')
            .filter(|sql| sql.contains("CREATE INDEX"))
        {
            conn.execute_batch(index).unwrap();
        }
        assert_uses(&conn, FIND_BY_FDM_REF_SQL, "idx_fiscal_events_fdm_total");
        assert_uses(&conn, TICKETS_BY_NUMBER_SQL, "idx_fiscal_events_ticket_no");
        assert_uses(&conn, REFERENCING_SQL, "idx_fiscal_events_request_ref");
        // The engine's refund and payment correction look-ups (refund.rs, payment_correction.rs)
        // call `find_referencing_events`; any other look-up by the referenced FDM identity
        // uses the index once it carries the `json_valid` term.
        assert_uses(
            &conn,
            "SELECT event_data_json FROM fiscal_events
             WHERE json_valid(event_data_json)
               AND json_extract(event_data_json, '$.fdmRef.fdmId') = ?1
               AND json_extract(event_data_json, '$.fdmRef.fdmDateTime') = ?2
               AND json_extract(event_data_json, '$.fdmRef.eventLabel') = ?3
               AND json_extract(event_data_json, '$.fdmRef.eventCounter') = ?4
               AND json_extract(event_data_json, '$.fdmRef.totalCounter') = ?5",
            "idx_fiscal_events_request_ref",
        );
        // The original sale of a refund, by the FDM reference of its answer (pos-fiscal).
        assert_uses(
            &conn,
            "SELECT json_extract(event_data_json, '$.transaction.transactionTotal')
             FROM fiscal_events
             WHERE json_valid(fdm_response_json)
               AND json_extract(fdm_response_json, '$.fdmRef.fdmId') = ?1
               AND json_extract(fdm_response_json, '$.fdmRef.totalCounter') = ?5",
            "idx_fiscal_events_response_total",
        );
        // The events of a booking period (the X and Z reports, pos-fiscal).
        assert_uses(
            &conn,
            "SELECT id FROM fiscal_events
             WHERE json_valid(event_data_json)
               AND json_extract(event_data_json, '$.bookingPeriodId') = ?1 ORDER BY id",
            "idx_fiscal_events_booking_period",
        );
        // The last counters of one FDM (the counter regression check, pos-fiscal).
        assert_uses(
            &conn,
            "SELECT MAX(json_extract(fdm_response_json, '$.fdmRef.totalCounter'))
             FROM fiscal_events WHERE json_valid(fdm_response_json) AND fdm_id = ?1",
            "idx_fiscal_events_fdm_total",
        );
    }

    #[test]
    fn find_by_fdm_ref_and_the_referencing_events_still_match_exactly() {
        let conn = setup();
        let answer = |total: i64| {
            format!(
                r#"{{"fdmRef":{{"fdmId":"F1","eventCounter":{total},"totalCounter":{total}}}}}"#
            )
        };
        for seq in 1..=3 {
            conn.execute(
                "INSERT INTO fiscal_events (event_type, sequence_number, pos_id, terminal_id,
                    user_insz, event_data_json, fdm_response_json, fdm_id, event_label)
                 VALUES ('N', ?1, 'P', 'T', '00000000029', '{}', ?2, 'F1', 'N')",
                params![seq, answer(seq)],
            )
            .unwrap();
        }
        let sale = find_by_fdm_ref(&conn, "F1", "N", 2, 2).unwrap().unwrap();
        assert_eq!(sale.sequence_number, 2);
        assert!(find_by_fdm_ref(&conn, "F1", "N", 2, 3).unwrap().is_none());
        assert!(find_by_fdm_ref(&conn, "F2", "N", 2, 2).unwrap().is_none());

        let refund = |seq: i64, total: i64, time: &str| {
            let data = format!(
                r#"{{"fdmRef":{{"fdmId":"F1","fdmDateTime":"{time}","eventLabel":"N","eventCounter":{total},"totalCounter":{total}}}}}"#
            );
            conn.execute(
                "INSERT INTO fiscal_events (event_type, sequence_number, pos_id, terminal_id,
                    user_insz, event_data_json)
                 VALUES ('N', ?1, 'P', 'T', '00000000029', ?2)",
                params![seq, data],
            )
            .unwrap();
        };
        refund(10, 2, "20261217120000");
        refund(11, 2, "20261217130000");
        refund(12, 3, "20261217120000");
        refund(13, 2, "20261217120000");
        let found = find_referencing_events(&conn, "F1", "20261217120000", "N", 2, 2).unwrap();
        assert_eq!(found.len(), 2, "the same reference only, in archive order");
        assert!(found.iter().all(|e| e.fdm_response_json.is_none()));
        let none = find_referencing_events(&conn, "F1", "20261217120000", "N", 2, 9).unwrap();
        assert_eq!(none, vec![]);
    }
}
