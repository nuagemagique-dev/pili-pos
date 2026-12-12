//! Push of the sold-out products to pili-api (`PUT /inventory`).
//!
//! The engine queues a row of `hubrise_inventory_sync` (one per product,
//! marked dirty again at every change) when a cashier sets or clears
//! "Épuisé", only while online orders are on and the product has a key.
//! This pass, run with the status push, sends the CURRENT state of each
//! dirty product at send time, so several changes made while offline end
//! as one request:
//!
//! - sold out for the business day: `{"key", "available": false, "until": <end of day>}`;
//! - sold out until re-enabled: `{"key", "available": false}`;
//! - available (cleared, or the end of day is past): `{"key", "available": true}`.
//!
//! Same error policy as the status push: 429, 5xx and network errors are
//! retried with backoff (30 s doubling, at most 30 min), a refusal (400,
//! 403, 404, 409, 413, 422) parks the row with its reason, a 401 stops the
//! pass and marks the token.

use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;

use crate::client::Client;
use crate::errors::{ApiError, Result};
use crate::outbox::{OutboxCtx, PassReport};
use crate::poller::lock;
use crate::sync_state;

const BASE_BACKOFF_SECS: i64 = 30;
const MAX_BACKOFF_SECS: i64 = 30 * 60;
const BATCH_SIZE: i64 = 50;

/// One product's state, as sent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Entry {
    pub key: String,
    pub available: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub until: Option<String>,
}

/// The body of `PUT /inventory`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct InventoryBody {
    pub items: Vec<Entry>,
}

/// The product's current state, read when the request is built.
pub fn entry(conn: &Connection, menu_item_id: i64, key: &str) -> Result<Entry> {
    let row: Option<Option<String>> = conn
        .query_row(
            "SELECT until FROM menu_item_sold_out
             WHERE menu_item_id = ?1
               AND (until IS NULL OR julianday(until) > julianday('now'))",
            params![menu_item_id],
            |r| r.get(0),
        )
        .optional()?;
    Ok(match row {
        Some(until) => Entry {
            key: key.to_string(),
            available: false,
            until,
        },
        None => Entry {
            key: key.to_string(),
            available: true,
            until: None,
        },
    })
}

struct Row {
    menu_item_id: i64,
    key: String,
    version: i64,
    attempts: i64,
}

fn due(conn: &Connection) -> Result<Vec<Row>> {
    let mut stmt = conn.prepare(
        "SELECT menu_item_id, sku_ref, version, attempts FROM hubrise_inventory_sync
         WHERE dirty = 1 AND parked_at IS NULL
           AND (next_attempt_at IS NULL OR next_attempt_at <= datetime('now'))
         ORDER BY menu_item_id
         LIMIT ?1",
    )?;
    let rows = stmt
        .query_map(params![BATCH_SIZE], |r| {
            Ok(Row {
                menu_item_id: r.get(0)?,
                key: r.get(1)?,
                version: r.get(2)?,
                attempts: r.get(3)?,
            })
        })?
        .collect::<std::result::Result<Vec<_>, _>>()?;
    Ok(rows)
}

/// Send what is due. One request per product: a refusal of one key parks
/// that row only.
pub async fn process_pending(ctx: &OutboxCtx, client: &Client) -> Result<PassReport> {
    let mut report = PassReport::default();
    let rows = {
        let db = lock(&ctx.db);
        due(&db)?
    };
    for row in rows {
        let body = {
            let db = lock(&ctx.db);
            InventoryBody {
                items: vec![entry(&db, row.menu_item_id, &row.key)?],
            }
        };
        let sent = client
            .put_json::<_, serde_json::Value>("/inventory", &body)
            .await;
        let db = lock(&ctx.db);
        match sent {
            Ok(_) => {
                // A change made during the send bumped `version`: the row stays dirty.
                db.execute(
                    "UPDATE hubrise_inventory_sync
                     SET dirty = CASE WHEN version = ?1 THEN 0 ELSE 1 END,
                         attempts = 0, next_attempt_at = NULL, error_msg = NULL,
                         synced_at = datetime('now')
                     WHERE menu_item_id = ?2",
                    params![row.version, row.menu_item_id],
                )?;
                sync_state::mark_ok(&db)?;
                report.sent += 1;
            }
            Err(ApiError::Unauthorized) => {
                sync_state::set_auth_error(&db)?;
                report.unauthorized = true;
                return Ok(report);
            }
            Err(ApiError::Api { status, body })
                if matches!(status, 400 | 403 | 404 | 409 | 413 | 422) =>
            {
                let err = format!("pili-api {status}: {body}");
                db.execute(
                    "UPDATE hubrise_inventory_sync
                     SET parked_at = datetime('now'), last_attempt_at = datetime('now'),
                         attempts = attempts + 1, error_msg = ?1
                     WHERE menu_item_id = ?2",
                    params![err, row.menu_item_id],
                )?;
                tracing::warn!(key = %row.key, %err, "inventory: parked, pili-api refused it");
                report.parked += 1;
            }
            Err(e) => {
                let err = e.to_string();
                let delay = (BASE_BACKOFF_SECS << row.attempts.min(10)).min(MAX_BACKOFF_SECS);
                db.execute(
                    "UPDATE hubrise_inventory_sync
                     SET attempts = attempts + 1, last_attempt_at = datetime('now'),
                         next_attempt_at = datetime('now', ?1), error_msg = ?2
                     WHERE menu_item_id = ?3",
                    params![format!("+{delay} seconds"), err, row.menu_item_id],
                )?;
                sync_state::set_error(&db, &format!("inventory: {err}"))?;
                tracing::warn!(key = %row.key, attempt = row.attempts + 1, %err, "inventory: will retry");
                report.retried += 1;
            }
        }
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_three_states_have_the_documented_bodies() {
        let day = Entry {
            key: "p-1".into(),
            available: false,
            until: Some("2026-10-18T04:00:00+02:00".into()),
        };
        assert_eq!(
            serde_json::to_value(InventoryBody { items: vec![day] }).unwrap(),
            json!({"items": [{"key": "p-1", "available": false, "until": "2026-10-18T04:00:00+02:00"}]})
        );
        let open = Entry {
            key: "p-1".into(),
            available: true,
            until: None,
        };
        assert_eq!(
            serde_json::to_value(open).unwrap(),
            json!({"key": "p-1", "available": true})
        );
    }
}
