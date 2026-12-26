//! Sends the status changes staff make to pili-api.
//!
//! The rows are the `patch_order` rows of `hubrise_outbox`, written by
//! the online order rules in the same transaction as the change (no
//! network there). They are sent in queue order per order, a later one
//! waiting for the earlier. Each carries a stable idempotency key, so a
//! retry after a lost answer is done once.
//!
//! Answers: 2xx sent; 409 the order was cancelled upstream (parked, the
//! next pull brings the cancellation); 400, 404, 422 refused (parked
//! with the reason); 401 stops the pass and marks the token; anything
//! else is retried with backoff (30 s doubling, at most 30 min).
//! `create_order` rows (the former echo of till sales) are never sent.
//!
//! The same worker sends the catalog changes and pulls the dashboard's
//! ([`crate::catalog_sync`]), whether online orders are switched on or not.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use rusqlite::{Connection, params};
use serde_json::Value;
use tokio::time::interval;
use tokio_util::sync::CancellationToken;

use crate::client::{Client, path_segment};
use crate::errors::{ApiError, Result};
use crate::poller::{ClientSource, lock};
use crate::sync_state;
use crate::types::StatusPatch;

const BASE_BACKOFF_SECS: i64 = 30;
const MAX_BACKOFF_SECS: i64 = 30 * 60;
const TICK_INTERVAL: Duration = Duration::from_secs(30);
const BATCH_SIZE: i64 = 50;

pub struct OutboxCtx {
    pub client: ClientSource,
    pub db: Arc<Mutex<Connection>>,
    pub wake: Arc<tokio::sync::Notify>,
    /// Wakes the poller after a 409 (cancelled upstream).
    pub poll_now: Option<Arc<tokio::sync::Notify>>,
    /// The online orders switch: the statuses and the sold-out products
    /// go only while it is on. The catalog changes do not depend on it.
    pub enabled: pos_hubrise::switch::Switch,
    /// `pos_sw_version` of the baseline `PUT /catalog`.
    pub pos_sw_version: String,
    /// Shared with the manual export: one whole-catalog `PUT` at a time.
    pub catalog_put: crate::catalog_sync::PutLock,
    /// The engine's validated write of the dashboard's changes; without
    /// it nothing is pulled.
    pub catalog_applier: Option<crate::catalog_pull::SharedApplier>,
}

impl std::fmt::Debug for OutboxCtx {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OutboxCtx")
            .field("enabled", &self.enabled)
            .finish_non_exhaustive()
    }
}

pub async fn run_loop(ctx: OutboxCtx, cancel: CancellationToken) {
    let mut ticker = interval(TICK_INTERVAL);
    ticker.tick().await;
    loop {
        tokio::select! {
            () = cancel.cancelled() => return,
            _ = ticker.tick() => {}
            () = ctx.wake.notified() => {}
        }
        if ctx.enabled.is_on()
            && let Err(e) = process_pending(&ctx).await
        {
            tracing::warn!(error = %e, "pili-api outbox pass");
        }
        // The menu is synced whenever pili-api is configured, online
        // orders switched on or not.
        if let Err(e) = process_catalog(&ctx, crate::catalog_sync::Backoff::Keep).await {
            tracing::warn!(error = %e, "pili-api catalog sync pass");
        }
    }
}

/// One catalog sync pass ([`crate::catalog_sync`]); nothing without a
/// `pili_api` section. [`crate::catalog_sync::Backoff::End`] (a manager's
/// request) ends the backoff first, under the PUT lock.
pub async fn process_catalog(
    ctx: &OutboxCtx,
    backoff: crate::catalog_sync::Backoff,
) -> Result<crate::catalog_sync::SyncReport> {
    let Ok(Some(client)) = (ctx.client)() else {
        return Ok(crate::catalog_sync::SyncReport::default());
    };
    crate::catalog_sync::sync(
        &ctx.db,
        &client,
        &ctx.pos_sw_version,
        crate::catalog::SoldOut::of(&ctx.enabled),
        &ctx.catalog_put,
        ctx.catalog_applier.as_ref(),
        backoff,
    )
    .await
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PassReport {
    pub sent: usize,
    pub retried: usize,
    pub parked: usize,
    pub cancelled_upstream: usize,
    pub unauthorized: bool,
}

struct Row {
    id: i64,
    order_id: i64,
    body: String,
    attempts: i64,
    external_id: Option<String>,
}

enum Outcome {
    Sent,
    Retry(String),
    Park(String),
    CancelledUpstream,
    Unauthorized,
}

/// Send what is due, in queue order, until nothing more goes.
pub async fn process_pending(ctx: &OutboxCtx) -> Result<PassReport> {
    let mut total = PassReport::default();
    {
        let db = lock(&ctx.db);
        park_echoes(&db)?;
    }
    let Ok(Some(client)) = (ctx.client)() else {
        return Ok(total);
    };
    for _ in 0..20 {
        let round = process_round(ctx, &client).await?;
        total.sent += round.sent;
        total.retried += round.retried;
        total.parked += round.parked;
        total.cancelled_upstream += round.cancelled_upstream;
        total.unauthorized |= round.unauthorized;
        if round.sent == 0 || round.unauthorized {
            break;
        }
    }
    if !total.unauthorized {
        let stock = crate::inventory::process_pending(ctx, &client).await?;
        total.sent += stock.sent;
        total.retried += stock.retried;
        total.parked += stock.parked;
        total.unauthorized |= stock.unauthorized;
    }
    if total.cancelled_upstream > 0
        && let Some(p) = &ctx.poll_now
    {
        p.notify_one();
    }
    Ok(total)
}

/// Till sales are no longer echoed anywhere.
fn park_echoes(conn: &Connection) -> Result<()> {
    conn.execute(
        "UPDATE hubrise_outbox
         SET parked_at = datetime('now'), error_msg = ?1
         WHERE kind = 'create_order' AND sent_at IS NULL AND parked_at IS NULL",
        [pos_hubrise::outbox::PARKED_NOT_ECHOED],
    )?;
    Ok(())
}

async fn process_round(ctx: &OutboxCtx, client: &Client) -> Result<PassReport> {
    let mut report = PassReport::default();
    let rows = {
        let db = lock(&ctx.db);
        let mut stmt = db.prepare(
            "SELECT id, order_id, body_json, attempts, hubrise_order_id
             FROM hubrise_outbox o
             WHERE kind = 'patch_order' AND sent_at IS NULL AND parked_at IS NULL
               AND (next_attempt_at IS NULL OR next_attempt_at <= datetime('now'))
               AND NOT EXISTS (
                   SELECT 1 FROM hubrise_outbox e
                   WHERE e.hubrise_order_id = o.hubrise_order_id
                     AND e.sent_at IS NULL AND e.parked_at IS NULL AND e.id < o.id)
             ORDER BY id LIMIT ?1",
        )?;
        stmt.query_map(params![BATCH_SIZE], |r| {
            Ok(Row {
                id: r.get(0)?,
                order_id: r.get(1)?,
                body: r.get(2)?,
                attempts: r.get(3)?,
                external_id: r.get(4)?,
            })
        })?
        .collect::<std::result::Result<Vec<_>, _>>()?
    };
    for row in rows {
        let outcome = match (&row.external_id, patch_of(&row)) {
            (None, _) => Outcome::Park("status change without an order id".into()),
            (_, None) => Outcome::Park("nothing to send".into()),
            (Some(id), Some(patch)) => send(client, id, &patch).await,
        };
        let db = lock(&ctx.db);
        match outcome {
            Outcome::Sent => {
                db.execute(
                    "UPDATE hubrise_outbox SET sent_at = datetime('now'), error_msg = NULL WHERE id = ?1",
                    params![row.id],
                )?;
                sync_state::mark_ok(&db)?;
                report.sent += 1;
            }
            Outcome::Retry(err) => {
                let delay = (BASE_BACKOFF_SECS << row.attempts.min(10)).min(MAX_BACKOFF_SECS);
                db.execute(
                    "UPDATE hubrise_outbox
                     SET attempts = attempts + 1, last_attempt_at = datetime('now'),
                         next_attempt_at = datetime('now', ?1), error_msg = ?2
                     WHERE id = ?3",
                    params![format!("+{delay} seconds"), err, row.id],
                )?;
                sync_state::set_error(&db, &err)?;
                report.retried += 1;
            }
            Outcome::Park(err) => {
                park(&db, row.id, &err)?;
                tracing::warn!(id = row.id, %err, "pili-api outbox: parked");
                report.parked += 1;
            }
            Outcome::CancelledUpstream => {
                park(&db, row.id, pos_hubrise::outbox::PARKED_CANCELLED_UPSTREAM)?;
                report.cancelled_upstream += 1;
            }
            Outcome::Unauthorized => {
                sync_state::set_auth_error(&db)?;
                report.unauthorized = true;
                return Ok(report);
            }
        }
    }
    Ok(report)
}

fn park(db: &Connection, id: i64, err: &str) -> Result<()> {
    db.execute(
        "UPDATE hubrise_outbox
         SET parked_at = datetime('now'), last_attempt_at = datetime('now'),
             attempts = attempts + 1, error_msg = ?1
         WHERE id = ?2",
        params![err, id],
    )?;
    Ok(())
}

/// The contract's body of a queued row (`{status?, confirmed_time?, reason?}`).
fn patch_of(row: &Row) -> Option<StatusPatch> {
    let body: Value = serde_json::from_str(&row.body).ok()?;
    let status = body["status"].as_str().map(|s| match s {
        // HubRise's old name of the same step.
        "awaiting_shipment" => "awaiting_collection".to_string(),
        other => other.to_string(),
    });
    let confirmed_time = body["confirmed_time"].as_str().map(str::to_string);
    if status.is_none() && confirmed_time.is_none() {
        return None;
    }
    Some(StatusPatch {
        status,
        confirmed_time,
        reason: body["reason"].as_str().map(str::to_string),
        pos_order_id: row.order_id,
        idempotency_key: format!("pili-pos-{}", row.id),
    })
}

async fn send(client: &Client, external_id: &str, patch: &StatusPatch) -> Outcome {
    match client
        .patch_json::<_, Value>(&format!("/orders/{}", path_segment(external_id)), patch)
        .await
    {
        Ok(_) => Outcome::Sent,
        Err(ApiError::Unauthorized) => Outcome::Unauthorized,
        Err(ApiError::Api { status: 409, .. }) => Outcome::CancelledUpstream,
        Err(ApiError::Api { status, body }) if matches!(status, 400 | 403 | 404 | 413 | 422) => {
            Outcome::Park(format!("pili-api {status}: {body}"))
        }
        Err(e) => Outcome::Retry(e.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(body: &str) -> Row {
        Row {
            id: 7,
            order_id: 812,
            body: body.into(),
            attempts: 0,
            external_id: Some("ord_1".into()),
        }
    }

    #[test]
    fn a_queued_row_becomes_the_contract_body() {
        let p = patch_of(&row(
            r#"{"status":"accepted","confirmed_time":"2026-12-12T19:30:00+01:00"}"#,
        ))
        .unwrap();
        assert_eq!(p.status.as_deref(), Some("accepted"));
        assert_eq!(p.pos_order_id, 812);
        assert_eq!(p.idempotency_key, "pili-pos-7");
        let old = patch_of(&row(r#"{"status":"awaiting_shipment"}"#)).unwrap();
        assert_eq!(old.status.as_deref(), Some("awaiting_collection"));
        assert!(patch_of(&row("{}")).is_none());
    }
}
