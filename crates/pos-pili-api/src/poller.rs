//! The order pull: every 30 s (and on demand), the orders that changed
//! since the stored cursor, oldest first, page by page.
//!
//! Each order is stored by the online order rules
//! (`pos_hubrise::webshop::ingest`, keyed by its id, so the same order
//! twice is handled once) and a new one gets its `received`
//! acknowledgement queued, in the same transaction as the cursor. The
//! SQLite lock is never held across an `.await`.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use rusqlite::{Connection, params};
use serde_json::json;
use tokio::time::interval;
use tokio_util::sync::CancellationToken;

use crate::client::Client;
use crate::errors::{ApiError, Result};
use crate::types::{ExternalOrder, OrdersPage};
use crate::{convert, sync_state};

/// How often the POS asks for changed orders.
pub const POLL_INTERVAL: Duration = Duration::from_secs(30);
/// Shortest gap between two passes, even when woken on purpose.
pub const MIN_POLL_GAP: Duration = Duration::from_secs(5);
/// Orders per page.
pub const PAGE_SIZE: u32 = 50;
/// Most pages one pass reads.
const MAX_PAGES: usize = 100;

/// A ready client, or why there is none (no `pili_api` section, an
/// unreadable token file). Read again on each pass, so a fixed token
/// file works without a restart.
pub type ClientSource = Arc<dyn Fn() -> std::result::Result<Option<Client>, String> + Send + Sync>;

/// Called with the number of orders a pass stored, when not zero.
pub type OrdersHook = Arc<dyn Fn(usize) + Send + Sync>;

pub struct PollerCtx {
    pub client: ClientSource,
    /// Dedicated SQLite connection of the background workers.
    pub db: Arc<Mutex<Connection>>,
    /// Wakes the loop for an early pass.
    pub poll_now: Arc<tokio::sync::Notify>,
    /// Wakes the outbox after an acknowledgement was queued.
    pub outbox_wake: Option<Arc<tokio::sync::Notify>>,
    /// Off: no request is made.
    pub enabled: pos_hubrise::switch::Switch,
    pub on_orders: Option<OrdersHook>,
}

impl std::fmt::Debug for PollerCtx {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PollerCtx")
            .field("enabled", &self.enabled)
            .finish_non_exhaustive()
    }
}

pub(crate) fn lock(db: &Mutex<Connection>) -> std::sync::MutexGuard<'_, Connection> {
    db.lock().unwrap_or_else(PoisonError::into_inner)
}

pub async fn run_loop(ctx: PollerCtx, cancel: CancellationToken) {
    let mut ticker = interval(POLL_INTERVAL);
    let mut last_pass: Option<Instant> = None;
    loop {
        tokio::select! {
            () = cancel.cancelled() => return,
            _ = ticker.tick() => {}
            () = ctx.poll_now.notified() => {
                if last_pass.is_some_and(|t| t.elapsed() < MIN_POLL_GAP) {
                    continue;
                }
            }
        }
        if !ctx.enabled.is_on() {
            continue;
        }
        if let Err(e) = poll_once(&ctx).await {
            tracing::warn!(error = %e, "pili-api order pull");
        }
        last_pass = Some(Instant::now());
    }
}

/// What one pass did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PollReport {
    pub pages: usize,
    pub orders: usize,
    pub acknowledged: usize,
    pub unauthorized: bool,
}

/// One pass: every page after the stored cursor.
pub async fn poll_once(ctx: &PollerCtx) -> Result<PollReport> {
    let mut report = PollReport::default();
    if !ctx.enabled.is_on() {
        return Ok(report);
    }
    let client = match (ctx.client)() {
        Ok(Some(c)) => c,
        Ok(None) => return Ok(report),
        Err(problem) => {
            let db = lock(&ctx.db);
            sync_state::set_error(&db, &problem)?;
            return Ok(report);
        }
    };
    for _ in 0..MAX_PAGES {
        let after = {
            let db = lock(&ctx.db);
            sync_state::order_seq(&db)?
        };
        let path = format!("/orders?after={after}&limit={PAGE_SIZE}");
        let page: OrdersPage = match client.get_json(&path).await {
            Ok(p) => p,
            Err(ApiError::Unauthorized) => {
                let db = lock(&ctx.db);
                sync_state::set_auth_error(&db)?;
                report.unauthorized = true;
                return Ok(report);
            }
            Err(e) => {
                let db = lock(&ctx.db);
                sync_state::set_error(&db, &e.to_string())?;
                return Err(e);
            }
        };
        report.pages += 1;
        let acked = store_page(&ctx.db, &page)?;
        report.orders += page.orders.len();
        report.acknowledged += acked;
        if !page.more || page.next <= after {
            break;
        }
    }
    if report.acknowledged > 0
        && let Some(wake) = &ctx.outbox_wake
    {
        wake.notify_one();
    }
    if report.orders > 0
        && let Some(hook) = &ctx.on_orders
    {
        hook(report.orders);
    }
    Ok(report)
}

/// Store a page and its cursor in one transaction. Returns how many
/// acknowledgements were queued.
pub fn store_page(db: &Mutex<Connection>, page: &OrdersPage) -> Result<usize> {
    let mut db = lock(db);
    let tx = db.transaction()?;
    let mut acked = 0;
    for order in &page.orders {
        if store_order(&tx, order)? {
            acked += 1;
        }
    }
    sync_state::set_order_seq(&tx, page.next)?;
    sync_state::mark_ok(&tx)?;
    tx.commit()?;
    Ok(acked)
}

/// Store one order; queue its `received` once if it is new and pending.
/// Returns true when an acknowledgement was queued.
pub fn store_order(conn: &Connection, external: &ExternalOrder) -> Result<bool> {
    let order = convert::to_order(external)?;
    let ingested = pos_hubrise::webshop::ingest(conn, &order)?;
    if !(ingested.pending && order.status == pos_hubrise_types::OrderStatus::New) {
        return Ok(false);
    }
    let local_id: i64 = conn.query_row(
        "SELECT id FROM orders WHERE hubrise_order_id = ?1",
        params![order.id],
        |r| r.get(0),
    )?;
    let queued: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM hubrise_outbox
         WHERE hubrise_order_id = ?1 AND body_json LIKE '%\"received\"%')",
        params![order.id],
        |r| r.get(0),
    )?;
    if queued {
        return Ok(false);
    }
    pos_hubrise::outbox::enqueue_patch(
        conn,
        local_id,
        &order.id,
        &json!({ "status": "received" }),
    )?;
    Ok(true)
}
