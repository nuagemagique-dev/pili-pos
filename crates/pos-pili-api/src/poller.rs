//! The order pull: every 10 s (and on demand), the orders that changed
//! since the stored cursor, oldest first, page by page.
//!
//! Each order is stored by the online order rules
//! (`pos_hubrise::webshop::ingest`, keyed by its id, so the same order
//! twice is handled once) and a new one gets its `received`
//! acknowledgement queued, in the same transaction as the cursor. The
//! SQLite lock is never held across an `.await`.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use rusqlite::{Connection, OptionalExtension, params};
use serde_json::json;
use tokio::time::interval;
use tokio_util::sync::CancellationToken;

use crate::client::Client;
use crate::errors::{ApiError, Result};
use crate::types::{ExternalOrder, OrdersPage};
use crate::{convert, sync_state};

/// How often the POS asks for changed orders.
pub const POLL_INTERVAL: Duration = Duration::from_secs(10);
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

/// Called after a pass that read orders, with what it did.
pub type OrdersHook = Arc<dyn Fn(PollReport) + Send + Sync>;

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
    /// Held for a whole pass: two passes never interleave (the cursor
    /// only moves forward, one page after the other).
    pub pass: Arc<tokio::sync::Mutex<()>>,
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
    let _pass = ctx.pass.lock().await;
    let client = match (ctx.client)() {
        Ok(Some(c)) => c,
        Ok(None) => return Ok(report),
        Err(problem) => {
            let db = lock(&ctx.db);
            sync_state::set_error(&db, &problem)?;
            return Err(ApiError::Config(problem));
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
        let acked = match store_page(&ctx.db, &page) {
            Ok(n) => n,
            Err(e) => {
                let db = lock(&ctx.db);
                sync_state::set_error(&db, &e.to_string())?;
                return Err(e);
            }
        };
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
        hook(report);
    }
    Ok(report)
}

/// Store a page and its cursor in one transaction. Each order is stored
/// under its own savepoint: one the POS cannot read or refuses
/// ([`ApiError::is_order_fault`]) is kept in `pili_api_failed_orders`
/// with its reason, and the others go on. Any other error (the
/// database) rolls the whole page back: the cursor stays, so the next
/// pass reads the same orders again and none is set aside for a local
/// fault. Returns how many acknowledgements were queued.
pub fn store_page(db: &Mutex<Connection>, page: &OrdersPage) -> Result<usize> {
    let mut db = lock(db);
    let mut tx = db.transaction()?;
    let mut acked = 0;
    let mut failed = 0;
    for raw in &page.orders {
        let mut sp = tx.savepoint()?;
        let outcome = serde_json::from_value::<ExternalOrder>(raw.clone())
            .map_err(ApiError::from)
            .and_then(|order| store_order(&sp, &order));
        match outcome {
            Ok(queued) => {
                sp.commit()?;
                if queued {
                    acked += 1;
                }
            }
            Err(e) if !e.is_order_fault() => {
                tracing::warn!(id = ?raw.get("id"), error = %e,
                    "pili-api order not stored, the page is read again");
                return Err(e);
            }
            Err(e) => {
                sp.rollback()?;
                drop(sp);
                failed += 1;
                tracing::error!(id = ?raw.get("id"), error = %e, "pili-api order not stored");
                tx.execute(
                    "INSERT INTO pili_api_failed_orders (external_id, seq, error, raw_json)
                     VALUES (?1, ?2, ?3, ?4)",
                    params![
                        raw.get("id").and_then(|v| v.as_str()),
                        raw.get("seq").and_then(serde_json::Value::as_i64),
                        e.to_string(),
                        raw.to_string()
                    ],
                )?;
            }
        }
    }
    sync_state::set_order_seq(&tx, page.next)?;
    sync_state::mark_ok(&tx)?;
    if failed > 0 {
        sync_state::set_error(&tx, &format!("{failed} order(s) could not be stored"))?;
    }
    tx.commit()?;
    Ok(acked)
}

/// Store one order; queue its `received` once if it is new and pending.
/// Returns true when an acknowledgement was queued. An older revision
/// than the stored one is ignored.
pub fn store_order(conn: &Connection, external: &ExternalOrder) -> Result<bool> {
    adopt_hub_order(conn, external)?;
    let stored: Option<i64> = conn
        .query_row(
            "SELECT json_extract(raw_hubrise_json, '$.custom_fields.pili.revision')
             FROM orders WHERE hubrise_order_id = ?1",
            params![external.id],
            |r| r.get(0),
        )
        .optional()?
        .flatten();
    if stored.is_some_and(|r| external.revision < r) {
        return Ok(false);
    }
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

/// At the switch to pili-api, an order the POS already holds under its
/// order hub id is the same order: it takes the pili-api id, so it is
/// refreshed, never ingested (and signed) a second time. Its costCenter
/// reference stays the hub id (`fiscal_reference`), so an N after a P
/// signed before the switch carries the reference of that P (FAQ
/// Q211/Q212), whatever was signed or in flight at the switch. The status
/// changes staff queued under the hub id and not sent yet move with it,
/// so they go to the pili-api id.
///
/// The same hub order under a second pili-api id is refused
/// ([`ApiError::Invalid`], kept aside): the POS holds it already (adopted,
/// or stored with that hub id), and a second order would be signed a
/// second time.
fn adopt_hub_order(conn: &Connection, external: &ExternalOrder) -> Result<()> {
    let Some(hub_id) = external.hubrise_id.as_deref().filter(|h| *h != external.id) else {
        return Ok(());
    };
    let taken: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM orders WHERE hubrise_order_id = ?1)",
        params![external.id],
        |r| r.get(0),
    )?;
    if taken {
        return Ok(());
    }
    let twin: Option<String> = conn
        .query_row(
            "SELECT o.hubrise_order_id FROM orders o
             LEFT JOIN webshop_orders w ON w.order_id = o.id
             WHERE o.hubrise_order_id IS NOT NULL AND o.hubrise_order_id <> ?1
               AND (w.fiscal_reference = ?1
                    OR json_extract(o.raw_hubrise_json, '$.custom_fields.pili.hubrise_id') = ?1)
             LIMIT 1",
            params![hub_id],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(twin) = twin {
        return Err(ApiError::Invalid(format!(
            "order hub id {hub_id} is already held as pili-api order {twin}"
        )));
    }
    conn.execute(
        "UPDATE orders SET hubrise_order_id = ?1 WHERE hubrise_order_id = ?2",
        params![external.id, hub_id],
    )?;
    conn.execute(
        "UPDATE webshop_orders
         SET fiscal_reference = COALESCE(fiscal_reference, hubrise_order_id),
             hubrise_order_id = ?1
         WHERE hubrise_order_id = ?2",
        params![external.id, hub_id],
    )?;
    conn.execute(
        "UPDATE hubrise_outbox SET hubrise_order_id = ?1
         WHERE hubrise_order_id = ?2 AND kind = 'patch_order'
           AND sent_at IS NULL AND parked_at IS NULL",
        params![external.id, hub_id],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use pos_db::schema::run_migrations;

    fn db() -> Mutex<Connection> {
        let c = Connection::open_in_memory().unwrap();
        run_migrations(&c).unwrap();
        Mutex::new(c)
    }

    fn order(id: &str, seq: i64, revision: i64, status: &str) -> serde_json::Value {
        json!({
            "id": id, "seq": seq, "revision": revision, "source": "deliveroo",
            "status": status, "service_type": "delivery",
            "created_at": "2026-12-12T19:00:00+01:00",
            "items": [], "total_cents": 0
        })
    }

    fn count(db: &Mutex<Connection>, sql: &str) -> i64 {
        lock(db).query_row(sql, [], |r| r.get(0)).unwrap()
    }

    #[test]
    fn a_bad_order_is_kept_aside_and_the_cursor_moves() {
        let db = db();
        let page = OrdersPage {
            orders: vec![
                order("a", 1, 1, "new"),
                json!({"id": "b", "seq": 2, "status": "teleported"}),
                order("c", 3, 1, "new"),
            ],
            next: 3,
            more: false,
        };
        store_page(&db, &page).unwrap();
        assert_eq!(
            count(
                &db,
                "SELECT COUNT(*) FROM orders WHERE hubrise_order_id IN ('a','c')"
            ),
            2
        );
        assert_eq!(
            count(
                &db,
                "SELECT COUNT(*) FROM pili_api_failed_orders WHERE external_id = 'b'"
            ),
            1
        );
        assert_eq!(sync_state::order_seq(&lock(&db)).unwrap(), 3);
        assert!(sync_state::health(&lock(&db)).unwrap().last_error.is_some());
    }

    #[test]
    fn an_older_revision_does_not_overwrite() {
        let db = db();
        let page = |o| OrdersPage {
            orders: vec![o],
            next: 1,
            more: false,
        };
        store_page(&db, &page(order("a", 1, 2, "cancelled"))).unwrap();
        store_page(&db, &page(order("a", 1, 1, "new"))).unwrap();
        let status: String = lock(&db)
            .query_row(
                "SELECT hubrise_status FROM orders WHERE hubrise_order_id = 'a'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(status, "cancelled");
    }

    #[test]
    fn an_order_held_under_its_hub_id_is_the_same_order() {
        let db = db();
        let mut hub =
            convert::to_order(&serde_json::from_value(order("hr-1", 0, 0, "new")).unwrap())
                .unwrap();
        hub.location_id = "hubrise".into();
        pos_hubrise::webshop::ingest(&lock(&db), &hub).unwrap();
        let mut o = order("ord_1", 5, 1, "accepted");
        o["hubrise_id"] = json!("hr-1");
        store_page(
            &db,
            &OrdersPage {
                orders: vec![o],
                next: 5,
                more: false,
            },
        )
        .unwrap();
        assert_eq!(
            count(
                &db,
                "SELECT COUNT(*) FROM orders WHERE hubrise_order_id IS NOT NULL"
            ),
            1
        );
        assert_eq!(
            count(
                &db,
                "SELECT COUNT(*) FROM webshop_orders
                 WHERE hubrise_order_id = 'ord_1' AND fiscal_reference = 'hr-1'"
            ),
            1,
            "matched by the pili-api id, signed with the hub id"
        );
    }

    #[test]
    fn a_new_order_is_acknowledged_once() {
        let db = db();
        let page = OrdersPage {
            orders: vec![order("a", 1, 1, "new")],
            next: 1,
            more: false,
        };
        assert_eq!(store_page(&db, &page).unwrap(), 1);
        assert_eq!(store_page(&db, &page).unwrap(), 0);
    }

    fn page(orders: Vec<serde_json::Value>, next: i64) -> OrdersPage {
        OrdersPage {
            orders,
            next,
            more: false,
        }
    }

    /// An order held under its hub id, as the POS stored it before pili-api.
    fn hub_order(db: &Mutex<Connection>, hub_id: &str) -> i64 {
        let mut o = order(hub_id, 0, 0, "new");
        o["items"] = json!([{ "line_id": "l1", "item_key": "p-1", "name": "Maki",
            "quantity": "1", "unit_price_cents": 650, "options": [] }]);
        o["total_cents"] = json!(650);
        let mut hub = convert::to_order(&serde_json::from_value(o).unwrap()).unwrap();
        hub.location_id = "hubrise".into();
        hub.custom_fields = None;
        pos_hubrise::webshop::ingest(&lock(db), &hub)
            .unwrap()
            .order_id
    }

    fn attention(db: &Mutex<Connection>, external_id: &str) -> String {
        lock(db)
            .query_row(
                "SELECT attention_json FROM webshop_orders WHERE hubrise_order_id = ?1",
                [external_id],
                |r| r.get(0),
            )
            .unwrap()
    }

    #[test]
    fn an_adopted_signed_order_is_not_changed_after_signing() {
        let db = db();
        hub_order(&db, "hr-1");
        lock(&db)
            .execute(
                "UPDATE webshop_orders SET fiscal_state = 'signed_n' WHERE hubrise_order_id = 'hr-1'",
                [],
            )
            .unwrap();
        let mut o = order("ord_1", 5, 1, "accepted");
        o["hubrise_id"] = json!("hr-1");
        o["items"] = json!([{ "line_id": "x9", "item_key": "p-1", "name": "Maki",
            "quantity": "1", "unit_price_cents": 650, "options": [] }]);
        o["total_cents"] = json!(650);
        store_page(&db, &page(vec![o.clone()], 5)).unwrap();
        assert!(
            !attention(&db, "ord_1").contains("changed_after_signing"),
            "{}",
            attention(&db, "ord_1")
        );
        // A real change after that is still seen.
        o["revision"] = json!(2);
        o["seq"] = json!(6);
        o["total_cents"] = json!(1300);
        o["items"][0]["quantity"] = json!("2");
        store_page(&db, &page(vec![o], 6)).unwrap();
        assert!(attention(&db, "ord_1").contains("changed_after_signing"));
    }

    #[test]
    fn statuses_queued_under_the_hub_id_follow_the_adoption() {
        let db = db();
        let local = hub_order(&db, "hr-1");
        {
            let c = lock(&db);
            pos_hubrise::outbox::enqueue_patch(&c, local, "hr-1", &json!({"status": "accepted"}))
                .unwrap();
            let parked = pos_hubrise::outbox::enqueue_patch(
                &c,
                local,
                "hr-1",
                &json!({"status": "received"}),
            )
            .unwrap();
            c.execute(
                "UPDATE hubrise_outbox SET parked_at = datetime('now'), error_msg = 'x' WHERE id = ?1",
                [parked],
            )
            .unwrap();
        }
        let mut o = order("ord_1", 5, 1, "accepted");
        o["hubrise_id"] = json!("hr-1");
        store_page(&db, &page(vec![o], 5)).unwrap();
        assert_eq!(
            count(
                &db,
                "SELECT COUNT(*) FROM hubrise_outbox
                 WHERE hubrise_order_id = 'ord_1' AND body_json LIKE '%accepted%'"
            ),
            1,
            "the unsent status goes to the pili-api id"
        );
        assert_eq!(
            count(
                &db,
                "SELECT COUNT(*) FROM hubrise_outbox
                 WHERE hubrise_order_id = 'hr-1' AND parked_at IS NOT NULL"
            ),
            1,
            "a parked row is left as it is"
        );
    }

    #[test]
    fn a_local_fault_rolls_the_page_back_and_the_cursor_stays() {
        let db = db();
        lock(&db)
            .execute_batch(
                "CREATE TEMP TRIGGER fail_b BEFORE INSERT ON orders
                 WHEN NEW.hubrise_order_id = 'b'
                 BEGIN SELECT RAISE(ABORT, 'disk on fire'); END;",
            )
            .unwrap();
        let p = page(
            vec![
                order("a", 1, 1, "new"),
                order("b", 2, 1, "new"),
                order("c", 3, 1, "new"),
            ],
            3,
        );
        assert!(matches!(store_page(&db, &p), Err(ApiError::Orders(_))));
        assert_eq!(sync_state::order_seq(&lock(&db)).unwrap(), 0);
        assert_eq!(count(&db, "SELECT COUNT(*) FROM pili_api_failed_orders"), 0);
        assert_eq!(
            count(
                &db,
                "SELECT COUNT(*) FROM orders WHERE hubrise_order_id IS NOT NULL"
            ),
            0
        );
        lock(&db).execute_batch("DROP TRIGGER fail_b;").unwrap();
        assert_eq!(
            store_page(&db, &p).unwrap(),
            3,
            "read again, all three stored"
        );
        assert_eq!(sync_state::order_seq(&lock(&db)).unwrap(), 3);
    }

    #[test]
    fn the_same_hub_order_under_a_second_id_is_kept_aside() {
        let db = db();
        // Stored first by pili-api with its hub id.
        let mut first = order("ord_1", 1, 1, "new");
        first["hubrise_id"] = json!("hr-1");
        let mut second = order("ord_2", 2, 1, "new");
        second["hubrise_id"] = json!("hr-1");
        // Adopted from the hub, then seen again under another id.
        hub_order(&db, "hr-2");
        let mut adopted = order("ord_3", 3, 1, "new");
        adopted["hubrise_id"] = json!("hr-2");
        let mut again = order("ord_4", 4, 1, "new");
        again["hubrise_id"] = json!("hr-2");
        store_page(&db, &page(vec![first, adopted], 3)).unwrap();
        store_page(&db, &page(vec![second, again], 4)).unwrap();
        assert_eq!(
            count(
                &db,
                "SELECT COUNT(*) FROM orders WHERE hubrise_order_id IS NOT NULL"
            ),
            2
        );
        assert_eq!(
            count(
                &db,
                "SELECT COUNT(*) FROM orders WHERE hubrise_order_id IN ('ord_1', 'ord_3')"
            ),
            2
        );
        assert_eq!(
            count(
                &db,
                "SELECT COUNT(*) FROM pili_api_failed_orders
                 WHERE external_id IN ('ord_2', 'ord_4')"
            ),
            2
        );
        assert_eq!(sync_state::order_seq(&lock(&db)).unwrap(), 4);
    }
}
