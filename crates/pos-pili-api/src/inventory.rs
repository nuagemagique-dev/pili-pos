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
//!
//! The other way ([`pull`], pili-api step 6b): `GET /inventory` gives the
//! state pili-api holds per key, with who wrote it last (`origin` `pos` or
//! `dashboard`) and when it received that write (`updated_at`). The catalog
//! sync pass reads it while online orders are switched on (the sold-out
//! state is exchanged with pili-api only then, as its push) and takes the
//! dashboard's sold-outs of products, through the sold-out tables and the
//! append-only `sold_out_log` (`by` [`DASHBOARD_BY`]), never queued for the
//! push, so nothing is echoed back. The POS has no sold-out state for an
//! option: `options` are not read.

use std::sync::{Arc, Mutex};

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

/// Who set a sold-out taken from the dashboard (`sold_out_log.by`,
/// `menu_item_sold_out.set_by`).
pub const DASHBOARD_BY: &str = "pili-api:dashboard";

/// Read `GET /inventory` and take the dashboard's sold-outs of products
/// ([`apply_entry`]). A failure is logged and counted, never holds the
/// pass; a server without the endpoint (404, 405) has nothing to give.
pub async fn pull(
    db: &Arc<Mutex<Connection>>,
    client: &Client,
    report: &mut crate::catalog_sync::SyncReport,
) -> Result<()> {
    let answer = match client
        .get_json::<Option<crate::types::InventoryAnswer>>("/inventory")
        .await
    {
        Ok(answer) => answer.unwrap_or_default(),
        Err(ApiError::Unauthorized) => {
            sync_state::set_auth_error(&lock(db))?;
            report.unauthorized = true;
            return Ok(());
        }
        Err(ApiError::Api {
            status: 404 | 405, ..
        }) => return Ok(()),
        Err(e) => {
            tracing::warn!(error = %e, "inventory of pili-api not read");
            report.inventory_failed = true;
            return Ok(());
        }
    };
    // pili-api's clock minus ours: a local write is compared with an
    // `updated_at` of pili-api in pili-api's time.
    let skew = answer
        .server_time
        .as_deref()
        .and_then(|t| chrono::DateTime::parse_from_rfc3339(t).ok())
        .map_or_else(chrono::Duration::zero, |server| {
            server.with_timezone(&chrono::Utc) - chrono::Utc::now()
        });
    let db = lock(db);
    let tx = db.unchecked_transaction()?;
    pos_db::queries::sold_out::expire_due(&tx)?;
    for entry in answer.items.iter().filter(|e| e.origin == "dashboard") {
        if apply_entry(&tx, entry, skew)? {
            report.inventory_applied += 1;
        }
    }
    tx.commit()?;
    if report.inventory_applied > 0 {
        tracing::info!(
            applied = report.inventory_applied,
            "sold-out state from the dashboard"
        );
    }
    Ok(())
}

/// Take one entry the dashboard wrote, when it is newer than the POS's own
/// last write of the product (a set or a clear in `sold_out_log`, moved to
/// pili-api's time by `skew`) and no local change of it waits to be sent.
/// A sold-out whose `until` is already past in pili-api's time
/// (`server_time`, i.e. now plus `skew`) is not taken. Returns whether the
/// local state changed.
pub fn apply_entry(
    conn: &Connection,
    entry: &crate::types::InventoryState,
    skew: chrono::Duration,
) -> Result<bool> {
    if entry.key.starts_with("pili:") {
        return Ok(false);
    }
    let id: Option<i64> = conn
        .query_row(
            "SELECT m.id FROM menu_items m WHERE m.external_id = ?1 AND m.category_id <> ?2",
            params![entry.key, crate::keys::SYSTEM_CATEGORY_ID],
            |r| r.get(0),
        )
        .optional()?;
    let Some(id) = id else {
        return Ok(false);
    };
    let unsent: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM hubrise_inventory_sync
                       WHERE menu_item_id = ?1 AND dirty = 1 AND parked_at IS NULL)",
        params![id],
        |r| r.get(0),
    )?;
    if unsent {
        // The POS's own change is newer: it goes out, the newest arrival wins.
        return Ok(false);
    }
    let Some(updated) = entry
        .updated_at
        .as_deref()
        .and_then(|t| chrono::DateTime::parse_from_rfc3339(t).ok())
    else {
        return Ok(false);
    };
    let last_local: Option<String> = conn.query_row(
        "SELECT MAX(at) FROM sold_out_log WHERE menu_item_id = ?1 AND action IN ('set', 'clear')",
        params![id],
        |r| r.get(0),
    )?;
    if let Some(last) = last_local
        .as_deref()
        .and_then(|t| chrono::NaiveDateTime::parse_from_str(t, "%Y-%m-%d %H:%M:%S").ok())
        && last.and_utc() + skew >= updated.with_timezone(&chrono::Utc)
    {
        return Ok(false);
    }
    let current: Option<Option<String>> = conn
        .query_row(
            "SELECT until FROM menu_item_sold_out
             WHERE menu_item_id = ?1 AND (until IS NULL OR julianday(until) > julianday('now'))",
            params![id],
            |r| r.get(0),
        )
        .optional()?;
    if entry.available {
        if current.is_none() {
            return Ok(false);
        }
        pos_db::queries::sold_out::clear(conn, id, DASHBOARD_BY)?;
        return Ok(true);
    }
    if let Some(until) = entry
        .until
        .as_deref()
        .and_then(|t| chrono::DateTime::parse_from_rfc3339(t).ok())
        && until.with_timezone(&chrono::Utc) <= chrono::Utc::now() + skew
    {
        // Already over in pili-api's time (`server_time`): not taken.
        return Ok(false);
    }
    if current.as_ref() == Some(&entry.until) {
        return Ok(false);
    }
    pos_db::queries::sold_out::set(conn, id, entry.until.as_deref(), DASHBOARD_BY)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn menu() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        pos_db::schema::run_migrations(&c).unwrap();
        c.execute_batch(
            "INSERT INTO categories (id, sort_order, active) VALUES (1, 0, 1);
             INSERT INTO menu_items (id, category_id, price_cents, vat_code, external_id)
                VALUES (10, 1, 650, 'B', 'pos-i10');",
        )
        .unwrap();
        c
    }

    /// The dashboard's state of `pos-i10`: sold out until `until`.
    fn sold_out(until: &str, at: &str) -> crate::types::InventoryState {
        crate::types::InventoryState {
            available: false,
            until: Some(until.to_string()),
            ..on_sale(at)
        }
    }

    /// The dashboard's state of `pos-i10`: on sale again.
    fn on_sale(at: &str) -> crate::types::InventoryState {
        crate::types::InventoryState {
            key: "pos-i10".into(),
            available: true,
            until: None,
            origin: "dashboard".into(),
            updated_at: Some(at.into()),
        }
    }

    #[test]
    fn a_newer_dashboard_sold_out_is_taken_and_never_queued() {
        let c = menu();
        let soon = (chrono::Utc::now() + chrono::Duration::hours(3)).to_rfc3339();
        let now = chrono::Utc::now().to_rfc3339();
        let zero = chrono::Duration::zero();
        assert!(apply_entry(&c, &sold_out(&soon, &now), zero).unwrap());
        assert!(pos_db::queries::sold_out::is_sold_out(&c, 10).unwrap());
        let by: String = c
            .query_row("SELECT by FROM sold_out_log ORDER BY id DESC", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(by, DASHBOARD_BY);
        let queued: i64 = c
            .query_row("SELECT COUNT(*) FROM hubrise_inventory_sync", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(queued, 0, "never echoed back");
        // The same entry again: older than the write it made.
        assert!(!apply_entry(&c, &sold_out(&soon, &now), zero).unwrap());
        // An older one loses to the local write.
        let old = (chrono::Utc::now() - chrono::Duration::hours(1)).to_rfc3339();
        assert!(!apply_entry(&c, &on_sale(&old), zero).unwrap());
        // A local change waiting to be sent wins.
        c.execute(
            "INSERT INTO hubrise_inventory_sync (menu_item_id, sku_ref) VALUES (10, 'pos-i10')",
            [],
        )
        .unwrap();
        let later = (chrono::Utc::now() + chrono::Duration::hours(1)).to_rfc3339();
        assert!(!apply_entry(&c, &on_sale(&later), zero).unwrap());
        c.execute("UPDATE hubrise_inventory_sync SET dirty = 0", [])
            .unwrap();
        assert!(apply_entry(&c, &on_sale(&later), zero).unwrap());
        assert!(!pos_db::queries::sold_out::is_sold_out(&c, 10).unwrap());
    }

    /// A dashboard sold-out whose `until` is past in pili-api's time is
    /// not taken, even when the POS clock is behind.
    #[test]
    fn a_dashboard_sold_out_already_over_is_not_taken() {
        let c = menu();
        let now = chrono::Utc::now();
        let past = (now - chrono::Duration::minutes(5)).to_rfc3339();
        let zero = chrono::Duration::zero();
        assert!(!apply_entry(&c, &sold_out(&past, &now.to_rfc3339()), zero).unwrap());
        assert!(!pos_db::queries::sold_out::is_sold_out(&c, 10).unwrap());
        // Ahead of the POS clock by an hour: pili-api's `until` in 30 min
        // of POS time is already over there.
        let soon = (now + chrono::Duration::minutes(30)).to_rfc3339();
        let updated = (now + chrono::Duration::hours(1)).to_rfc3339();
        assert!(!apply_entry(&c, &sold_out(&soon, &updated), chrono::Duration::hours(1)).unwrap());
        assert!(!pos_db::queries::sold_out::is_sold_out(&c, 10).unwrap());
        let later = (now + chrono::Duration::hours(3)).to_rfc3339();
        assert!(apply_entry(&c, &sold_out(&later, &updated), chrono::Duration::hours(1)).unwrap());
    }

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
