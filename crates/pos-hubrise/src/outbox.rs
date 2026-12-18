//! Durable outbox of the changes the POS reports about online orders.
//!
//! Rows are written in the same SQLite transaction as the change they
//! report (pure SQLite, zero network). The POS no longer talks to
//! `HubRise`: `pos-pili-api` drains the `patch_order` rows to pili-api.
//!
//! - `patch_order`: a status or time change of an online order
//!   (`received`, `accepted`, `completed`, ...), sent in queue order.
//! - `create_order`: an echo of a till sale, written by older versions
//!   only; `pos-pili-api` parks what is left of them, never sends them.

use std::collections::HashSet;

use rusqlite::{Connection, OptionalExtension, params};
use serde_json::Value;

use crate::errors::Result;

/// The `private_ref` of the echo of a till sale (older versions only).
pub fn sale_private_ref(order_id: i64) -> String {
    format!("pili-order-{order_id}")
}

/// Queue an echo of a till sale as older versions did. Nothing calls it
/// in the product any more (till sales are never sent); the tests use
/// it to check that such a row left by an upgrade is never sent.
/// Queuing the same order twice keeps one row.
pub fn enqueue(conn: &Connection, order_id: i64, body_json: &str) -> Result<()> {
    let private_ref = sale_private_ref(order_id);
    let body = match serde_json::from_str::<Value>(body_json) {
        Ok(mut v) if v.is_object() => {
            v["private_ref"] = Value::String(private_ref.clone());
            v.to_string()
        }
        _ => body_json.to_string(),
    };
    conn.execute(
        "INSERT OR IGNORE INTO hubrise_outbox (order_id, body_json, kind, private_ref)
         VALUES (?1, ?2, 'create_order', ?3)",
        params![order_id, body, private_ref],
    )?;
    Ok(())
}

/// Queue a PATCH of `HubRise` order `hubrise_order_id` (local order
/// `order_id`), sent after any PATCH already queued for it.
pub fn enqueue_patch(
    conn: &Connection,
    order_id: i64,
    hubrise_order_id: &str,
    body: &Value,
) -> Result<i64> {
    conn.execute(
        "INSERT INTO hubrise_outbox (order_id, body_json, kind, hubrise_order_id)
         VALUES (?1, ?2, 'patch_order', ?3)",
        params![order_id, body.to_string(), hubrise_order_id],
    )?;
    Ok(conn.last_insert_rowid())
}

/// Why a row was set aside although nothing is wrong: the status
/// screens never count these rows as parked nor show their reason.
/// Migration 94 sets aside what was waiting for `HubRise` itself.
pub const PARKED_LINK_REMOVED: &str = "HubRise link removed (migration 94)";
/// An echo of a till sale left by an older version: never sent.
pub const PARKED_NOT_ECHOED: &str = "till sales are not echoed";
/// pili-api answered 409: the order was cancelled upstream, the pull
/// brings the cancellation.
pub const PARKED_CANCELLED_UPSTREAM: &str = "cancelled upstream";

/// The SQL condition of a row that counts on the status screens.
const COUNTED: &str = "kind = 'patch_order' AND COALESCE(error_msg, '') NOT IN \
     ('HubRise link removed (migration 94)', 'till sales are not echoed', 'cancelled upstream')";

/// Rows waiting to be sent, and rows parked on an error.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize)]
pub struct Backlog {
    pub pending: i64,
    pub parked: i64,
}

pub fn backlog(conn: &Connection) -> Result<Backlog> {
    Ok(conn.query_row(
        &format!(
            "SELECT
                COALESCE(SUM(sent_at IS NULL AND parked_at IS NULL), 0),
                COALESCE(SUM(sent_at IS NULL AND parked_at IS NOT NULL), 0)
             FROM hubrise_outbox WHERE {COUNTED}"
        ),
        [],
        |r| {
            Ok(Backlog {
                pending: r.get(0)?,
                parked: r.get(1)?,
            })
        },
    )?)
}

/// The error a parked or retried row last got, for the status screen.
pub fn last_error(conn: &Connection) -> Result<Option<String>> {
    Ok(conn
        .query_row(
            &format!(
                "SELECT error_msg FROM hubrise_outbox
                 WHERE sent_at IS NULL AND error_msg IS NOT NULL AND {COUNTED}
                 ORDER BY id DESC LIMIT 1"
            ),
            [],
            |r| r.get(0),
        )
        .optional()?)
}

/// Put parked rows back in the queue (an operator's "retry").
pub fn retry_parked(conn: &Connection) -> Result<usize> {
    Ok(conn.execute(
        "UPDATE hubrise_outbox
         SET parked_at = NULL, attempts = 0, next_attempt_at = NULL
         WHERE sent_at IS NULL AND parked_at IS NOT NULL",
        [],
    )?)
}

/// The ids of orders with a PATCH still waiting, for tests.
pub fn orders_with_pending_patches(conn: &Connection) -> Result<HashSet<String>> {
    let mut stmt = conn.prepare(
        "SELECT DISTINCT hubrise_order_id FROM hubrise_outbox
         WHERE kind = 'patch_order' AND sent_at IS NULL AND parked_at IS NULL",
    )?;
    let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use pos_db::schema::run_migrations;
    use serde_json::json;

    fn test_conn() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        run_migrations(&conn).unwrap();
        conn
    }

    #[test]
    fn enqueue_inserts_one_row_per_order() {
        let conn = test_conn();
        enqueue(&conn, 42, r#"{"status":"completed"}"#).unwrap();
        enqueue(&conn, 42, r#"{"status":"completed"}"#).unwrap();
        let (count, body): (i64, String) = conn
            .query_row(
                "SELECT COUNT(*), MAX(body_json) FROM hubrise_outbox WHERE order_id = 42",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(count, 1, "deduplicated by private_ref");
        let body: Value = serde_json::from_str(&body).unwrap();
        assert_eq!(body["private_ref"], "pili-order-42");
    }

    #[test]
    fn patches_queue_per_order() {
        let conn = test_conn();
        enqueue_patch(&conn, 1, "o1", &json!({"status": "received"})).unwrap();
        enqueue_patch(&conn, 1, "o1", &json!({"status": "accepted"})).unwrap();
        enqueue_patch(&conn, 2, "o2", &json!({"status": "received"})).unwrap();
        assert_eq!(
            backlog(&conn).unwrap(),
            Backlog {
                pending: 3,
                parked: 0
            }
        );
        let pending = orders_with_pending_patches(&conn).unwrap();
        assert!(pending.contains("o1") && pending.contains("o2"));
    }

    #[test]
    fn rows_set_aside_for_a_known_reason_are_not_counted() {
        for reason in [
            PARKED_LINK_REMOVED,
            PARKED_NOT_ECHOED,
            PARKED_CANCELLED_UPSTREAM,
        ] {
            assert!(COUNTED.contains(&format!("'{reason}'")), "{reason}");
        }
        let conn = test_conn();
        for reason in [
            PARKED_LINK_REMOVED,
            PARKED_NOT_ECHOED,
            PARKED_CANCELLED_UPSTREAM,
        ] {
            let id = enqueue_patch(&conn, 1, "o1", &json!({"status": "accepted"})).unwrap();
            conn.execute(
                "UPDATE hubrise_outbox SET parked_at = datetime('now'), error_msg = ?1 WHERE id = ?2",
                params![reason, id],
            )
            .unwrap();
        }
        enqueue(&conn, 7, "{}").unwrap();
        assert_eq!(backlog(&conn).unwrap(), Backlog::default());
        assert_eq!(last_error(&conn).unwrap(), None);
        let id = enqueue_patch(&conn, 2, "o2", &json!({"status": "accepted"})).unwrap();
        conn.execute(
            "UPDATE hubrise_outbox SET parked_at = datetime('now'), error_msg = 'refused' WHERE id = ?1",
            params![id],
        )
        .unwrap();
        assert_eq!(backlog(&conn).unwrap().parked, 1);
        assert_eq!(last_error(&conn).unwrap().as_deref(), Some("refused"));
    }

    #[test]
    fn parked_rows_can_be_retried() {
        let conn = test_conn();
        enqueue_patch(&conn, 1, "o1", &json!({"status": "accepted"})).unwrap();
        conn.execute("UPDATE hubrise_outbox SET parked_at = datetime('now')", [])
            .unwrap();
        assert_eq!(backlog(&conn).unwrap().parked, 1);
        assert_eq!(retry_parked(&conn).unwrap(), 1);
        assert_eq!(
            backlog(&conn).unwrap(),
            Backlog {
                pending: 1,
                parked: 0
            }
        );
    }
}
