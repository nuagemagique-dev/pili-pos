//! The push of the catalog change journal ([`crate::changes`]) to pili-api
//! (contract v1.1, section 5), a pass of the outbox worker.
//!
//! - Baseline first: before the first push, `GET /catalog`. pili-api has
//!   no catalog (404 `no_catalog`): the whole menu goes with `PUT /catalog`
//!   and its `changes_version` is the cursor; the changes journalled up to
//!   that read are carried by it (state `baseline`). pili-api has one: the
//!   POS has to read it first (step 3), the state stays `pending_pull` and
//!   nothing is pushed.
//! - Then the pending changes, oldest first, at most 200 a request
//!   (`POST /catalog/changes`), each one settled by its result: `applied`
//!   (with pili-api's version), `superseded` or `invalid` (final, with the
//!   message).
//! - A 5xx, a 429 or a network error holds the whole queue with the
//!   outbox backoff (30 s doubling, at most 30 min): changes always go out
//!   in their order, and a retry sends the same `change_id`s, which
//!   pili-api applies once. 400, 413 and 422 settle the batch as invalid;
//!   401 marks the token. Offline, the changes simply wait.
//!
//! Runs whenever the `pili_api` section is configured, online orders
//! switched on or not: the menu is synced for itself.

use std::sync::{Arc, Mutex};

use rusqlite::{Connection, OptionalExtension, params};

use crate::client::Client;
use crate::errors::{ApiError, Result};
use crate::poller::lock;
use crate::sync_state;
use crate::types::{
    CatalogAccepted, CatalogChange, CatalogChanges, CatalogChangesAnswer, CatalogSnapshot,
};

/// The most changes of one `POST /catalog/changes`.
pub const BATCH_MAX: usize = 200;
const BASE_BACKOFF_SECS: i64 = 30;
const MAX_BACKOFF_SECS: i64 = 30 * 60;
/// Batches sent in one pass at most.
const MAX_BATCHES: usize = 50;

/// Where the baseline is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Baseline {
    /// Not done: the next pass reads `GET /catalog`.
    None,
    Done,
    /// pili-api already had a catalog: step 3 reads and applies it first.
    PendingPull,
}

impl Baseline {
    fn parse(s: &str) -> Self {
        match s {
            "done" => Self::Done,
            "pending_pull" => Self::PendingPull,
            _ => Self::None,
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Done => "done",
            Self::PendingPull => "pending_pull",
        }
    }
}

/// The one row of `catalog_sync_cursor`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cursor {
    pub changes_version: Option<i64>,
    pub baseline: Baseline,
    pub failures: i64,
    /// No backoff running.
    pub due: bool,
    pub last_error: Option<String>,
}

pub fn cursor(conn: &Connection) -> Result<Cursor> {
    Ok(conn.query_row(
        "SELECT changes_version, baseline, failures,
                next_attempt_at IS NULL OR next_attempt_at <= datetime('now'), last_error
         FROM catalog_sync_cursor WHERE id = 1",
        [],
        |r| {
            Ok(Cursor {
                changes_version: r.get(0)?,
                baseline: Baseline::parse(&r.get::<_, String>(1)?),
                failures: r.get(2)?,
                due: r.get(3)?,
                last_error: r.get(4)?,
            })
        },
    )?)
}

/// How many changes wait to be sent.
pub fn pending_count(conn: &Connection) -> Result<i64> {
    Ok(conn.query_row(
        "SELECT COUNT(*) FROM catalog_change_state WHERE state = 'pending'",
        [],
        |r| r.get(0),
    )?)
}

/// What one pass did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SyncReport {
    /// The whole catalog was sent as the baseline.
    pub baseline_sent: bool,
    /// pili-api has a catalog the POS has to read first (step 3).
    pub baseline_pending_pull: bool,
    pub batches: usize,
    pub applied: usize,
    pub superseded: usize,
    pub invalid: usize,
    /// Changes left pending for a retry.
    pub retried: usize,
    pub unauthorized: bool,
}

/// Store what a `PUT /catalog` answered (the automatic baseline or the
/// manual export): the cursor, and, while there is no baseline yet,
/// whether this catalog was it. `mark` is the last journal id the sent
/// catalog was read after ([`crate::catalog::export_marked`]).
pub fn record_put(conn: &Connection, accepted: &CatalogAccepted, mark: i64) -> Result<()> {
    let Some(version) = accepted.changes_version else {
        // A v1 server: no change feed, nothing to store.
        return Ok(());
    };
    let tx = conn.unchecked_transaction()?;
    tx.execute(
        "UPDATE catalog_sync_cursor
         SET changes_version = max(COALESCE(changes_version, 0), ?1) WHERE id = 1",
        params![version],
    )?;
    if cursor(&tx)?.baseline == Baseline::None {
        // Counts only come when pili-api already had a catalog and turned
        // this one into changes: then the POS has to read it first.
        let first = accepted.applied.is_none() && accepted.superseded.is_none();
        let state = if first {
            Baseline::Done
        } else {
            Baseline::PendingPull
        };
        tx.execute(
            "UPDATE catalog_sync_cursor SET baseline = ?1, baseline_at = datetime('now')
             WHERE id = 1",
            params![state.as_str()],
        )?;
        if first {
            tx.execute(
                "UPDATE catalog_change_state
                 SET state = 'baseline', settled_at = datetime('now'),
                     message = 'carried by the first catalog'
                 WHERE state = 'pending' AND change_id IN
                    (SELECT change_id FROM catalog_changes WHERE id <= ?1 AND origin = 'pos')",
                params![mark],
            )?;
        }
    }
    tx.commit()?;
    Ok(())
}

/// One pass: the baseline if needed, then the pending changes.
pub async fn sync(
    db: &Arc<Mutex<Connection>>,
    client: &Client,
    pos_sw_version: &str,
) -> Result<SyncReport> {
    let mut report = SyncReport::default();
    let state = cursor(&lock(db))?;
    if !state.due {
        return Ok(report);
    }
    match state.baseline {
        Baseline::PendingPull => {
            report.baseline_pending_pull = true;
            return Ok(report);
        }
        Baseline::None => {
            if !baseline(db, client, pos_sw_version, &mut report).await? {
                return Ok(report);
            }
        }
        Baseline::Done => {}
    }
    for _ in 0..MAX_BATCHES {
        let batch = pending(&lock(db))?;
        if batch.is_empty() {
            break;
        }
        let body = CatalogChanges { changes: batch };
        match client
            .post_json::<_, Option<CatalogChangesAnswer>>("/catalog/changes", &body)
            .await
        {
            Ok(answer) => {
                report.batches += 1;
                let settled = settle(
                    &lock(db),
                    &body.changes,
                    &answer.unwrap_or_default(),
                    &mut report,
                )?;
                if settled == 0 {
                    // Nothing of the batch came back settled: try later
                    // rather than send it again at once.
                    failure(&lock(db), "pili-api settled none of the changes")?;
                    break;
                }
            }
            Err(ApiError::Unauthorized) => {
                sync_state::set_auth_error(&lock(db))?;
                report.unauthorized = true;
                break;
            }
            Err(ApiError::Api { status, body: text }) if matches!(status, 400 | 413 | 422) => {
                let message = format!("pili-api {status}: {text}");
                let db = lock(db);
                for change in &body.changes {
                    settle_one(&db, &change.change_id, "invalid", None, Some(&message))?;
                    report.invalid += 1;
                }
                tracing::warn!(%message, "catalog changes refused");
            }
            Err(e) => {
                let db = lock(db);
                attempted(&db, &body.changes)?;
                failure(&db, &e.to_string())?;
                report.retried += body.changes.len();
                break;
            }
        }
    }
    Ok(report)
}

/// The baseline step; `Ok(true)` when changes may be pushed now.
async fn baseline(
    db: &Arc<Mutex<Connection>>,
    client: &Client,
    pos_sw_version: &str,
    report: &mut SyncReport,
) -> Result<bool> {
    match client.get_json::<Option<CatalogSnapshot>>("/catalog").await {
        Ok(_) => {
            // pili-api already holds a catalog (made in the dashboard, or
            // sent by an earlier export): step 3 reads it first.
            lock(db).execute(
                "UPDATE catalog_sync_cursor SET baseline = 'pending_pull',
                        baseline_at = datetime('now'), failures = 0, next_attempt_at = NULL,
                        last_error = NULL
                 WHERE id = 1",
                [],
            )?;
            report.baseline_pending_pull = true;
            Ok(false)
        }
        Err(ApiError::Api { status: 404, body }) if body.contains("no_catalog") => {
            let (catalog, mark) = crate::catalog::export_marked(&mut lock(db))?;
            match crate::catalog::push(client, catalog, pos_sw_version).await {
                Ok(accepted) => {
                    let db = lock(db);
                    record_put(&db, &accepted, mark)?;
                    sync_state::record_export(&db, accepted.catalog_version.as_deref(), None)?;
                    succeeded(&db)?;
                    report.baseline_sent = true;
                    let now = cursor(&db)?.baseline;
                    report.baseline_pending_pull = now == Baseline::PendingPull;
                    Ok(now == Baseline::Done)
                }
                Err(e) => {
                    baseline_error(db, &e, report)?;
                    Ok(false)
                }
            }
        }
        Err(e) => {
            baseline_error(db, &e, report)?;
            Ok(false)
        }
    }
}

fn baseline_error(
    db: &Arc<Mutex<Connection>>,
    e: &ApiError,
    report: &mut SyncReport,
) -> Result<()> {
    let db = lock(db);
    if matches!(e, ApiError::Unauthorized) {
        sync_state::set_auth_error(&db)?;
        report.unauthorized = true;
        return Ok(());
    }
    failure(&db, &format!("catalog baseline: {e}"))
}

fn pending(conn: &Connection) -> Result<Vec<CatalogChange>> {
    let mut stmt = conn.prepare(
        "SELECT c.change_id, c.origin, c.author, c.entity, c.key, c.field, c.value_json,
                c.changed_at
         FROM catalog_changes c JOIN catalog_change_state s ON s.change_id = c.change_id
         WHERE s.state = 'pending' AND c.origin = 'pos'
         ORDER BY c.id LIMIT ?1",
    )?;
    let rows = stmt
        .query_map(params![i64::try_from(BATCH_MAX).unwrap_or(200)], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, String>(6)?,
                r.get::<_, String>(7)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    rows.into_iter()
        .map(
            |(change_id, origin, author, entity, key, field, value, changed_at)| {
                Ok(CatalogChange {
                    change_id,
                    origin,
                    author,
                    entity,
                    key,
                    field,
                    value: serde_json::from_str(&value)?,
                    changed_at,
                })
            },
        )
        .collect()
}

/// Store the results of a batch; returns how many changes were settled.
fn settle(
    conn: &Connection,
    sent: &[CatalogChange],
    answer: &CatalogChangesAnswer,
    report: &mut SyncReport,
) -> Result<usize> {
    let tx = conn.unchecked_transaction()?;
    let mut settled = 0;
    for change in sent {
        let result = answer
            .results
            .iter()
            .find(|r| r.change_id == change.change_id);
        let Some(result) = result else {
            attempted(&tx, std::slice::from_ref(change))?;
            report.retried += 1;
            continue;
        };
        match result.outcome.as_str() {
            outcome @ ("applied" | "superseded" | "invalid") => {
                settle_one(
                    &tx,
                    &change.change_id,
                    outcome,
                    result.version,
                    result.message.as_deref(),
                )?;
                settled += 1;
                match outcome {
                    "applied" => report.applied += 1,
                    "superseded" => report.superseded += 1,
                    _ => {
                        tracing::warn!(change_id = %change.change_id, message = ?result.message,
                            "catalog change invalid");
                        report.invalid += 1;
                    }
                }
            }
            other => {
                tx.execute(
                    "UPDATE catalog_change_state
                     SET attempts = attempts + 1, last_attempt_at = datetime('now'), message = ?2
                     WHERE change_id = ?1 AND state = 'pending'",
                    params![change.change_id, format!("unknown outcome {other:?}")],
                )?;
                report.retried += 1;
            }
        }
    }
    if settled > 0 {
        succeeded(&tx)?;
        sync_state::clear_auth_error(&tx)?;
    }
    tx.commit()?;
    Ok(settled)
}

fn settle_one(
    conn: &Connection,
    change_id: &str,
    state: &str,
    version: Option<i64>,
    message: Option<&str>,
) -> Result<()> {
    conn.execute(
        "UPDATE catalog_change_state
         SET state = ?2, remote_version = ?3, message = ?4, attempts = attempts + 1,
             last_attempt_at = datetime('now'), settled_at = datetime('now')
         WHERE change_id = ?1 AND state = 'pending'",
        params![change_id, state, version, message],
    )?;
    Ok(())
}

fn attempted(conn: &Connection, changes: &[CatalogChange]) -> Result<()> {
    for change in changes {
        conn.execute(
            "UPDATE catalog_change_state
             SET attempts = attempts + 1, last_attempt_at = datetime('now')
             WHERE change_id = ?1 AND state = 'pending'",
            params![change.change_id],
        )?;
    }
    Ok(())
}

fn succeeded(conn: &Connection) -> Result<()> {
    conn.execute(
        "UPDATE catalog_sync_cursor
         SET failures = 0, next_attempt_at = NULL, last_error = NULL,
             last_push_at = datetime('now')
         WHERE id = 1",
        [],
    )?;
    Ok(())
}

/// Hold the queue: the backoff doubles with each failure in a row.
fn failure(conn: &Connection, error: &str) -> Result<()> {
    let failures: i64 = conn
        .query_row(
            "SELECT failures FROM catalog_sync_cursor WHERE id = 1",
            [],
            |r| r.get(0),
        )
        .optional()?
        .unwrap_or(0);
    let delay = (BASE_BACKOFF_SECS << failures.clamp(0, 10)).min(MAX_BACKOFF_SECS);
    conn.execute(
        "UPDATE catalog_sync_cursor
         SET failures = failures + 1, next_attempt_at = datetime('now', ?1), last_error = ?2
         WHERE id = 1",
        params![format!("+{delay} seconds"), error],
    )?;
    tracing::warn!(error, delay, "catalog sync held");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use pos_db::schema::run_migrations;

    #[test]
    fn a_first_catalog_is_the_baseline_and_carries_the_older_changes() {
        let c = Connection::open_in_memory().unwrap();
        run_migrations(&c).unwrap();
        c.execute_batch(
            "INSERT INTO catalog_changes
                (change_id, origin, author, entity, key, field, value_json, changed_at)
                VALUES ('a', 'pos', 'M', 'item', 'k', 'price_cents', '1', 't'),
                       ('b', 'pos', 'M', 'item', 'k', 'price_cents', '2', 't');
             INSERT INTO catalog_change_state (change_id) VALUES ('a'), ('b');",
        )
        .unwrap();
        let v1 = CatalogAccepted::default();
        record_put(&c, &v1, 1).unwrap();
        assert_eq!(cursor(&c).unwrap().baseline, Baseline::None, "a v1 answer");
        let first = CatalogAccepted {
            changes_version: Some(4),
            ..Default::default()
        };
        record_put(&c, &first, 1).unwrap();
        let state = cursor(&c).unwrap();
        assert_eq!(
            (state.baseline, state.changes_version),
            (Baseline::Done, Some(4))
        );
        assert_eq!(
            pending_count(&c).unwrap(),
            1,
            "the change after the read waits"
        );
        // A later export never moves the cursor back.
        let later = CatalogAccepted {
            changes_version: Some(2),
            applied: Some(0),
            superseded: Some(0),
            ..Default::default()
        };
        record_put(&c, &later, 2).unwrap();
        let state = cursor(&c).unwrap();
        assert_eq!(
            (state.baseline, state.changes_version),
            (Baseline::Done, Some(4))
        );
    }

    #[test]
    fn an_export_onto_a_catalog_waits_for_the_pull() {
        let c = Connection::open_in_memory().unwrap();
        run_migrations(&c).unwrap();
        let onto = CatalogAccepted {
            changes_version: Some(9),
            applied: Some(3),
            superseded: Some(1),
            ..Default::default()
        };
        record_put(&c, &onto, 0).unwrap();
        assert_eq!(cursor(&c).unwrap().baseline, Baseline::PendingPull);
    }
}
