//! The push of the catalog change journal ([`crate::changes`]) to pili-api
//! (contract v1.1, section 5), a pass of the outbox worker.
//!
//! - Baseline first: before the first push, `GET /catalog`. pili-api has
//!   no catalog (404 `no_catalog`): the whole menu goes with `PUT /catalog`
//!   and its `changes_version` is the cursor; the changes journalled up to
//!   that read, of the keys that catalog holds, are carried by it (state
//!   `baseline`). pili-api has one: when it is the catalog this POS sent
//!   last (its `catalog_version`, the content hash, is the hash of the
//!   catalog remembered before the `PUT`: the answer got lost), the
//!   baseline is done; otherwise the state is `pending_pull` and the POS
//!   merges pili-api's catalog first ([`crate::catalog_pull::snapshot`]),
//!   nothing being pushed before. A manual export
//!   completes the baseline the same way.
//! - The worker's baseline and a manual export never overlap (the PUT
//!   lock, held for the whole pass), so their answers are recorded in the
//!   order they were sent.
//! - Then the pending changes, oldest first, at most 200 a request
//!   (`POST /catalog/changes`), each one settled by its result: `applied`
//!   (with pili-api's version), `superseded` or `invalid` (final, with the
//!   message). A change of a key pili-api does not know (a row the
//!   baseline left out: inactive, or under an inactive parent) goes as a
//!   `_create` of the whole entity ([`crate::changes::promote_unknown`]).
//! - A 5xx, a 413, a 429 or a network error holds the whole queue with the
//!   outbox backoff (30 s doubling, at most 30 min): changes always go out
//!   in their order, and a retry sends the same `change_id`s, which
//!   pili-api applies once. A 400 or 422 on a batch sends its changes
//!   again one at a time: only a change's own answer (its result, or the
//!   refusal of a request that carried it alone) makes it invalid. 401
//!   marks the token. Offline, the changes simply wait.
//!
//! - Last, the dashboard's changes are pulled and applied
//!   ([`crate::catalog_pull::pull`]), whatever the push's backoff.
//!
//! Runs whenever the `pili_api` section is configured, online orders
//! switched on or not: the menu is synced for itself.

use std::sync::{Arc, Mutex};

use rusqlite::{Connection, OptionalExtension, params};

use crate::catalog::{Marked, SoldOut, keys_of};
use crate::catalog_pull::{Applier, Mode, SharedApplier};
use crate::changes;
use crate::client::Client;
use crate::errors::{ApiError, Result};
use crate::poller::lock;
use crate::sync_state;
use crate::types::{
    CatalogAccepted, CatalogChange, CatalogChanges, CatalogChangesAnswer, CatalogSnapshot,
    CurrentValue, FeedChange,
};

/// Serialises the whole-catalog `PUT`s (the worker's pass and a manual
/// export) of one POS.
pub type PutLock = Arc<tokio::sync::Mutex<()>>;

/// The most changes of one `POST /catalog/changes`.
pub const BATCH_MAX: usize = 200;
const BASE_BACKOFF_SECS: i64 = 30;
const MAX_BACKOFF_SECS: i64 = 30 * 60;
/// Batches sent in one pass at most.
const MAX_BATCHES: usize = 50;

/// The kind of a catalog sync failure, stored beside its text
/// (`last_error_code`, `pull_error_code`) for the screens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorKind {
    /// The network: pili-api could not be reached.
    Unreachable,
    /// pili-api refused the request (a 4xx other than 401, 413 and 429).
    Refused,
    /// The queue is held for a while: 413, 429, or nothing of a batch
    /// settled.
    Held,
    /// Anything else: a 5xx, an unreadable answer or snapshot, a local fault.
    Failed,
}

impl ErrorKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Unreachable => "unreachable",
            Self::Refused => "refused",
            Self::Held => "held",
            Self::Failed => "failed",
        }
    }

    /// The stored text back; an unknown or missing one is `Failed`.
    pub fn parse(s: Option<&str>) -> Self {
        match s {
            Some("unreachable") => Self::Unreachable,
            Some("refused") => Self::Refused,
            Some("held") => Self::Held,
            _ => Self::Failed,
        }
    }

    /// The kind of a request's error.
    pub fn of(e: &ApiError) -> Self {
        match e {
            ApiError::Http(_) => Self::Unreachable,
            ApiError::Api {
                status: 413 | 429, ..
            } => Self::Held,
            ApiError::Api { status, .. } if (400..500).contains(status) => Self::Refused,
            _ => Self::Failed,
        }
    }
}

/// Whether a pass ends the push's backoff first (the `force` of a
/// manager's request), under the PUT lock.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Backoff {
    /// The worker's pass: a running backoff holds the push.
    Keep,
    /// A manager's request: the backoff is ended once the lock is held.
    End,
}

/// Where the baseline is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Baseline {
    /// Not done: the next pass reads `GET /catalog`.
    None,
    Done,
    /// pili-api already had a catalog: the POS merges it first.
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
    /// The kind of `last_error`.
    pub last_error_code: Option<String>,
}

pub fn cursor(conn: &Connection) -> Result<Cursor> {
    Ok(conn.query_row(
        "SELECT changes_version, baseline, failures,
                next_attempt_at IS NULL OR next_attempt_at <= datetime('now'), last_error,
                last_error_code
         FROM catalog_sync_cursor WHERE id = 1",
        [],
        |r| {
            Ok(Cursor {
                changes_version: r.get(0)?,
                baseline: Baseline::parse(&r.get::<_, String>(1)?),
                failures: r.get(2)?,
                due: r.get(3)?,
                last_error: r.get(4)?,
                last_error_code: r.get(5)?,
            })
        },
    )?)
}

/// How many changes wait to be sent.
pub fn pending_count(conn: &Connection) -> Result<i64> {
    Ok(conn.query_row(
        "SELECT COUNT(*) FROM catalog_changes c
         JOIN catalog_change_state s ON s.change_id = c.change_id
         WHERE s.state = 'pending' AND c.origin = 'pos'",
        [],
        |r| r.get(0),
    )?)
}

/// What one pass did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent facts of one pass, read by the tests and the logs"
)]
pub struct SyncReport {
    /// The whole catalog was sent as the baseline.
    pub baseline_sent: bool,
    /// pili-api has a catalog the POS has to merge first, not done yet.
    pub baseline_pending_pull: bool,
    pub batches: usize,
    pub applied: usize,
    pub superseded: usize,
    pub invalid: usize,
    /// Changes left pending for a retry.
    pub retried: usize,
    pub unauthorized: bool,
    /// The pull (step 3): pages read, and the local verdicts on the
    /// pulled changes.
    pub pulled_pages: usize,
    /// Pulled changes written.
    pub remote_applied: usize,
    /// Pulled changes that won but found the value already there (nothing
    /// written, no event).
    pub remote_same: usize,
    pub remote_superseded: usize,
    pub remote_rejected: usize,
    pub remote_held: usize,
    /// Already in the journal (the POS's own, or pulled before).
    pub remote_skipped: usize,
    /// The feed could not be read.
    pub pull_failed: bool,
    /// The snapshot of pili-api was merged (baseline `pending_pull` done).
    pub snapshot_applied: bool,
    /// Snapshot fields where the local value won (it is pushed).
    pub snapshot_kept_local: usize,
    /// Local rows the snapshot did not hold, pushed as `_create`s.
    pub snapshot_pushed_creates: usize,
}

/// What a whole-catalog export did.
#[derive(Debug)]
pub struct Export {
    pub categories: usize,
    pub products: usize,
    /// pili-api's answer; the database side is already recorded.
    pub answer: std::result::Result<CatalogAccepted, ApiError>,
}

/// Read the menu, remember it while the baseline is not done, send it
/// (`PUT /catalog`) and record the answer ([`record_put`]). The caller
/// holds the [`PutLock`]. Sold-out goes only with [`SoldOut::Sent`]
/// (online orders switched on).
pub async fn put_whole(
    db: &Mutex<Connection>,
    client: &Client,
    pos_sw_version: &str,
    sold_out: SoldOut,
) -> Result<Export> {
    let sent = {
        let mut db = lock(db);
        let sent = crate::catalog::export_marked(&mut db, sold_out)?;
        remember(&db, &sent)?;
        sent
    };
    let answer = crate::catalog::push(client, &sent, pos_sw_version).await;
    if let Ok(accepted) = &answer {
        record_put(&lock(db), accepted, &sent)?;
    }
    Ok(Export {
        categories: sent.catalog.categories.len(),
        products: sent.catalog.items.len(),
        answer,
    })
}

/// Keep the catalog about to be sent while the baseline is not done: if
/// its answer gets lost, a later `GET /catalog` recognises it.
fn remember(conn: &Connection, sent: &Marked) -> Result<()> {
    conn.execute(
        "UPDATE catalog_sync_cursor SET sent_catalog = ?1, sent_mark = ?2, sent_at = ?3
         WHERE id = 1 AND baseline <> 'done'",
        params![
            serde_json::to_string(&sent.catalog)?,
            sent.mark,
            sent.exported_at
        ],
    )?;
    Ok(())
}

/// The catalog [`remember`]ed, if any.
fn remembered(conn: &Connection) -> Result<Option<Marked>> {
    let row: Option<(Option<String>, Option<i64>, Option<String>)> = conn
        .query_row(
            "SELECT sent_catalog, sent_mark, sent_at FROM catalog_sync_cursor WHERE id = 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    let Some((Some(catalog), Some(mark), Some(exported_at))) = row else {
        return Ok(None);
    };
    Ok(Some(Marked {
        catalog: serde_json::from_str(&catalog)?,
        mark,
        exported_at,
    }))
}

/// Whether pili-api's catalog is `sent`: its `catalog_version` (the
/// content hash) is the hash of `sent`, or the catalog it serves hashes
/// the same.
fn is_ours(
    catalog_version: Option<&str>,
    served: Option<&serde_json::Value>,
    sent: &Marked,
) -> bool {
    let ours = pos_catalog::hash::hash(&sent.catalog);
    catalog_version == Some(ours.as_str())
        || served
            .and_then(|c| serde_json::from_value::<pos_catalog::Catalog>(c.clone()).ok())
            .is_some_and(|c| pos_catalog::hash::hash(&c) == ours)
}

/// Store what a `PUT /catalog` answered (the automatic baseline or the
/// manual export): the cursor, the keys pili-api now knows, and, while
/// the baseline is not done, whether this catalog completes it: it was
/// the first catalog pili-api got (no counts), or pili-api's catalog is
/// now exactly this one (`catalog_version` is its hash).
pub fn record_put(conn: &Connection, accepted: &CatalogAccepted, sent: &Marked) -> Result<()> {
    let Some(version) = accepted.changes_version else {
        // A v1 server: no change feed, nothing to store.
        return Ok(());
    };
    let tx = conn.unchecked_transaction()?;
    for (entity, key) in keys_of(&sent.catalog) {
        changes::mark_known(&tx, entity.as_str(), &key)?;
    }
    let baseline = cursor(&tx)?.baseline;
    if baseline != Baseline::Done {
        // Once the baseline is done the cursor belongs to the pull: the
        // changes this PUT made are read from the feed like any other, so a
        // dashboard change before them is never skipped.
        tx.execute(
            "UPDATE catalog_sync_cursor
             SET changes_version = max(COALESCE(changes_version, 0), ?1) WHERE id = 1",
            params![version],
        )?;
        // Counts only come when pili-api already had a catalog and turned
        // this one into changes: then the POS has to read it first, unless
        // the result is exactly this catalog.
        let first = accepted.applied.is_none() && accepted.superseded.is_none();
        if first || is_ours(accepted.catalog_version.as_deref(), None, sent) {
            finish(&tx, sent, None)?;
        } else {
            tx.execute(
                "UPDATE catalog_sync_cursor SET baseline = 'pending_pull',
                        baseline_at = datetime('now'), sent_catalog = NULL, sent_mark = NULL,
                        sent_at = NULL
                 WHERE id = 1",
                [],
            )?;
        }
    }
    tx.commit()?;
    Ok(())
}

/// The baseline is `sent`: done, the cursor at least `changes_version`,
/// and the pending changes up to its mark of the keys it holds carried by
/// it. The others (rows it left out) stay pending and go as `_create`s.
fn finish(conn: &Connection, sent: &Marked, changes_version: Option<i64>) -> Result<()> {
    conn.execute(
        "UPDATE catalog_sync_cursor
         SET baseline = 'done', baseline_at = datetime('now'),
             changes_version = max(COALESCE(changes_version, 0), COALESCE(?1, 0)),
             sent_catalog = NULL, sent_mark = NULL, sent_at = NULL
         WHERE id = 1",
        params![changes_version],
    )?;
    for (entity, key) in keys_of(&sent.catalog) {
        changes::mark_known(conn, entity.as_str(), &key)?;
        conn.execute(
            "UPDATE catalog_change_state
             SET state = 'baseline', settled_at = datetime('now'),
                 message = 'carried by the first catalog'
             WHERE state = 'pending' AND change_id IN
                (SELECT change_id FROM catalog_changes
                 WHERE id <= ?1 AND origin = 'pos' AND entity = ?2 AND key = ?3)",
            params![sent.mark, entity.as_str(), key],
        )?;
    }
    Ok(())
}

/// One pass: the baseline if needed, then the pending changes, then the
/// dashboard's. Holds `put_lock` throughout; sold-out goes with a baseline
/// only with [`SoldOut::Sent`]. When pulled changes were written (even in
/// a pass that then failed), the applier is told once, at the end.
/// [`Backoff::End`] (a manager's request, the "force") ends the backoff
/// first, under the lock, so a pass of the worker running meanwhile cannot
/// set it again before this one starts.
pub async fn sync(
    db: &Arc<Mutex<Connection>>,
    client: &Client,
    pos_sw_version: &str,
    sold_out: SoldOut,
    put_lock: &PutLock,
    applier: Option<&SharedApplier>,
    backoff: Backoff,
) -> Result<SyncReport> {
    let _put = put_lock.lock().await;
    if backoff == Backoff::End {
        lock(db).execute(
            "UPDATE catalog_sync_cursor SET next_attempt_at = NULL WHERE id = 1",
            [],
        )?;
    }
    let mut report = SyncReport::default();
    let outcome = pass(db, client, pos_sw_version, sold_out, applier, &mut report).await;
    if report.remote_applied > 0
        && let Some(applier) = applier
    {
        applier.menu_changed(&lock(db), report.remote_applied);
    }
    outcome.map(|()| report)
}

async fn pass(
    db: &Arc<Mutex<Connection>>,
    client: &Client,
    pos_sw_version: &str,
    sold_out: SoldOut,
    applier: Option<&SharedApplier>,
    report: &mut SyncReport,
) -> Result<()> {
    let state = cursor(&lock(db))?;
    if state.baseline != Baseline::Done && !state.due {
        return Ok(());
    }
    let mut baseline_state = state.baseline;
    if baseline_state == Baseline::None {
        if baseline(db, client, pos_sw_version, sold_out, report).await? {
            baseline_state = Baseline::Done;
        } else {
            baseline_state = cursor(&lock(db))?.baseline;
        }
    }
    if baseline_state == Baseline::PendingPull {
        // pili-api already had a catalog: merge it first (step 3).
        report.baseline_pending_pull = true;
        let Some(applier) = applier else {
            return Ok(());
        };
        if !crate::catalog_pull::snapshot(db, client, applier, report).await? {
            return Ok(());
        }
        report.baseline_pending_pull = false;
        baseline_state = Baseline::Done;
    }
    if baseline_state != Baseline::Done {
        return Ok(());
    }
    if cursor(&lock(db))?.due {
        push(db, client, applier, report).await?;
    }
    // Then the dashboard's changes, whatever the push's backoff.
    if !report.unauthorized
        && let Some(applier) = applier
    {
        crate::catalog_pull::pull(db, client, applier, report).await?;
    }
    Ok(())
}

/// The pending changes, oldest first, in batches.
pub(crate) async fn push(
    db: &Arc<Mutex<Connection>>,
    client: &Client,
    applier: Option<&SharedApplier>,
    report: &mut SyncReport,
) -> Result<()> {
    for _ in 0..MAX_BATCHES {
        let batch = {
            let db = lock(db);
            changes::promote_unknown(&db)?;
            pending(&db)?
        };
        if batch.is_empty() {
            break;
        }
        match post(db, client, batch, applier, report).await? {
            Step::Go => {}
            Step::Stop => break,
            Step::OneByOne(changes) => {
                let mut stop = false;
                for change in changes {
                    if matches!(
                        post(db, client, vec![change], applier, report).await?,
                        Step::Stop
                    ) {
                        stop = true;
                        break;
                    }
                }
                if stop {
                    break;
                }
            }
        }
    }
    Ok(())
}

/// What to do after one request.
enum Step {
    Go,
    /// Hold the queue: the pass ends.
    Stop,
    /// The batch was refused as a whole: send its changes one at a time.
    OneByOne(Vec<CatalogChange>),
}

/// Send `changes` in one `POST /catalog/changes` and settle what came back.
async fn post(
    db: &Arc<Mutex<Connection>>,
    client: &Client,
    changes: Vec<CatalogChange>,
    applier: Option<&SharedApplier>,
    report: &mut SyncReport,
) -> Result<Step> {
    let body = CatalogChanges { changes };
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
                applier.map(AsRef::as_ref),
                report,
            )?;
            if settled == 0 {
                // Nothing of the batch came back settled: try later
                // rather than send it again at once.
                failure(
                    &lock(db),
                    ErrorKind::Held,
                    "pili-api settled none of the changes",
                )?;
                return Ok(Step::Stop);
            }
            Ok(Step::Go)
        }
        Err(ApiError::Unauthorized) => {
            sync_state::set_auth_error(&lock(db))?;
            report.unauthorized = true;
            Ok(Step::Stop)
        }
        Err(ApiError::Api { status, body: text }) if matches!(status, 400 | 422) => {
            if body.changes.len() > 1 {
                tracing::warn!(status, %text, "catalog batch refused, sent again one at a time");
                return Ok(Step::OneByOne(body.changes));
            }
            // A request that carried this change alone: its own refusal.
            let message = format!("pili-api {status}: {text}");
            let db = lock(db);
            for change in &body.changes {
                settle_one(&db, &change.change_id, "invalid", None, Some(&message))?;
                report.invalid += 1;
            }
            tracing::warn!(%message, "catalog change refused");
            Ok(Step::Go)
        }
        Err(e) => {
            // 413 (a smaller limit than ours), 429, 5xx, the network: hold.
            let db = lock(db);
            attempted(&db, &body.changes)?;
            failure(&db, ErrorKind::of(&e), &e.to_string())?;
            report.retried += body.changes.len();
            Ok(Step::Stop)
        }
    }
}

/// The baseline step; `Ok(true)` when changes may be pushed now.
async fn baseline(
    db: &Arc<Mutex<Connection>>,
    client: &Client,
    pos_sw_version: &str,
    sold_out: SoldOut,
    report: &mut SyncReport,
) -> Result<bool> {
    match client.get_json::<Option<CatalogSnapshot>>("/catalog").await {
        Ok(snapshot) => {
            let db = lock(db);
            let snapshot = snapshot.unwrap_or_default();
            // The catalog this POS sent, whose answer got lost?
            if let Some(sent) = remembered(&db)?
                && is_ours(
                    snapshot.catalog_version.as_deref(),
                    Some(&snapshot.catalog),
                    &sent,
                )
            {
                let tx = db.unchecked_transaction()?;
                finish(&tx, &sent, snapshot.changes_version)?;
                succeeded(&tx)?;
                tx.commit()?;
                report.baseline_sent = true;
                return Ok(true);
            }
            // pili-api already holds a catalog (made in the dashboard, or
            // sent by an earlier export): step 3 reads it first.
            db.execute(
                "UPDATE catalog_sync_cursor SET baseline = 'pending_pull',
                        baseline_at = datetime('now'), failures = 0, next_attempt_at = NULL,
                        last_error = NULL, last_error_code = NULL, sent_catalog = NULL, sent_mark = NULL, sent_at = NULL
                 WHERE id = 1",
                [],
            )?;
            report.baseline_pending_pull = true;
            Ok(false)
        }
        Err(ApiError::Api { status: 404, body }) if body.contains("no_catalog") => {
            let export = put_whole(db, client, pos_sw_version, sold_out).await?;
            match export.answer {
                Ok(accepted) => {
                    let db = lock(db);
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
    failure(&db, ErrorKind::of(e), &format!("catalog baseline: {e}"))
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
    applier: Option<&dyn Applier>,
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
                if change.field == changes::CREATE && outcome != "invalid" {
                    // Applied, or superseded by an entity pili-api already had.
                    for (entity, key) in
                        changes::created_keys(&change.entity, &change.key, &change.value)
                    {
                        changes::mark_known(&tx, &entity, &key)?;
                    }
                }
                settled += 1;
                if outcome != "applied"
                    && let (Some(current), Some(applier)) = (&result.current, applier)
                {
                    take_current(&tx, applier, change, outcome, current, report)?;
                }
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

/// A POS change pili-api did not take (`superseded`, or `invalid`) came
/// back with the field's winning value (proposal A): the POS applies it
/// like a pulled change, last write wins against its clock, under the id
/// `current:<change_id>` (so a result read twice applies once). An
/// `invalid` change never counted on pili-api: while the field's clock is
/// still that change, the clock takes the winner's instant first, so the
/// refused value does not stand against it.
fn take_current(
    tx: &Connection,
    applier: &dyn Applier,
    change: &CatalogChange,
    outcome: &str,
    current: &CurrentValue,
    report: &mut SyncReport,
) -> Result<()> {
    if change.field == changes::CREATE {
        return Ok(());
    }
    if outcome == "invalid" {
        tx.execute(
            "UPDATE catalog_field_clock SET changed_at = ?2, origin = 'dashboard'
             WHERE change_id = ?1 AND entity = ?3 AND key = ?4 AND field = ?5",
            params![
                change.change_id,
                current.changed_at,
                change.entity,
                change.key,
                change.field
            ],
        )?;
    }
    let winner = FeedChange {
        change_id: format!("current:{}", change.change_id),
        origin: "dashboard".into(),
        author: CURRENT_AUTHOR.into(),
        entity: change.entity.clone(),
        key: change.key.clone(),
        field: change.field.clone(),
        value: current.value.clone(),
        changed_at: current.changed_at.clone(),
        origin_changed_at: None,
        version: None,
    };
    crate::catalog_pull::ingest(tx, applier, &winner, Mode::Feed, report)
}

/// Author of the winning values a push result brings back.
pub const CURRENT_AUTHOR: &str = "pili-api";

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
         SET failures = 0, next_attempt_at = NULL, last_error = NULL, last_error_code = NULL,
             last_push_at = datetime('now')
         WHERE id = 1",
        [],
    )?;
    Ok(())
}

/// Hold the catalog pass (push and snapshot) with the backoff.
pub(crate) fn hold(conn: &Connection, kind: ErrorKind, error: &str) -> Result<()> {
    failure(conn, kind, error)
}

/// Hold the queue: the backoff doubles with each failure in a row.
fn failure(conn: &Connection, kind: ErrorKind, error: &str) -> Result<()> {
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
         SET failures = failures + 1, next_attempt_at = datetime('now', ?1), last_error = ?2,
             last_error_code = ?3
         WHERE id = 1",
        params![format!("+{delay} seconds"), error, kind.as_str()],
    )?;
    tracing::warn!(error, delay, "catalog sync held");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use pos_db::schema::run_migrations;

    fn sent(keys: &[&str], mark: i64) -> Marked {
        Marked {
            catalog: pos_catalog::Catalog {
                categories: keys
                    .iter()
                    .map(|k| pos_catalog::Category {
                        key: (*k).to_string(),
                        names: [("fr".to_string(), (*k).to_string())].into(),
                        visible: true,
                    })
                    .collect(),
                items: Vec::new(),
            },
            mark,
            exported_at: "2026-12-12T18:00:00.000+01:00".into(),
        }
    }

    fn journal(c: &Connection, rows: &[(&str, &str)]) {
        for (id, key) in rows {
            c.execute(
                "INSERT INTO catalog_changes
                    (change_id, origin, author, entity, key, field, value_json, changed_at)
                 VALUES (?1, 'pos', 'M', 'category', ?2, 'names.fr', '\"x\"', 't')",
                params![id, key],
            )
            .unwrap();
            c.execute(
                "INSERT INTO catalog_change_state (change_id) VALUES (?1)",
                params![id],
            )
            .unwrap();
        }
    }

    fn state_of(c: &Connection, id: &str) -> String {
        c.query_row(
            "SELECT state FROM catalog_change_state WHERE change_id = ?1",
            params![id],
            |r| r.get(0),
        )
        .unwrap()
    }

    #[test]
    fn a_first_catalog_is_the_baseline_and_carries_the_older_changes_of_its_keys() {
        let c = Connection::open_in_memory().unwrap();
        run_migrations(&c).unwrap();
        // b: after the read; z: a key the catalog left out (inactive).
        journal(&c, &[("a", "k"), ("z", "gone"), ("b", "k")]);
        let catalog = sent(&["k"], 2);
        let v1 = CatalogAccepted::default();
        record_put(&c, &v1, &catalog).unwrap();
        assert_eq!(cursor(&c).unwrap().baseline, Baseline::None, "a v1 answer");
        let first = CatalogAccepted {
            changes_version: Some(4),
            ..Default::default()
        };
        record_put(&c, &first, &catalog).unwrap();
        let state = cursor(&c).unwrap();
        assert_eq!(
            (state.baseline, state.changes_version),
            (Baseline::Done, Some(4))
        );
        assert_eq!(state_of(&c, "a"), "baseline");
        assert_eq!(
            state_of(&c, "z"),
            "pending",
            "not in the catalog: sent later"
        );
        assert_eq!(state_of(&c, "b"), "pending", "after the read");
        assert!(changes::is_known(&c, "category", "k").unwrap());
        assert!(!changes::is_known(&c, "category", "gone").unwrap());
        // Once the baseline is done a later export never moves the cursor.
        let later = CatalogAccepted {
            changes_version: Some(2),
            applied: Some(0),
            superseded: Some(0),
            ..Default::default()
        };
        record_put(&c, &later, &sent(&["k"], 3)).unwrap();
        let state = cursor(&c).unwrap();
        assert_eq!(
            (state.baseline, state.changes_version),
            (Baseline::Done, Some(4))
        );
    }

    #[test]
    fn an_export_onto_a_catalog_waits_for_the_pull_unless_the_result_is_ours() {
        let c = Connection::open_in_memory().unwrap();
        run_migrations(&c).unwrap();
        let ours = sent(&["k"], 0);
        let onto = CatalogAccepted {
            changes_version: Some(9),
            applied: Some(3),
            superseded: Some(1),
            catalog_version: Some("someone-else".into()),
            ..Default::default()
        };
        record_put(&c, &onto, &ours).unwrap();
        assert_eq!(cursor(&c).unwrap().baseline, Baseline::PendingPull);
        // A later manual export after which pili-api holds exactly this
        // catalog completes it.
        let same = CatalogAccepted {
            changes_version: Some(11),
            applied: Some(1),
            superseded: Some(0),
            catalog_version: Some(pos_catalog::hash(&ours.catalog)),
            ..Default::default()
        };
        record_put(&c, &same, &ours).unwrap();
        let state = cursor(&c).unwrap();
        assert_eq!(
            (state.baseline, state.changes_version),
            (Baseline::Done, Some(11))
        );
    }

    #[test]
    fn the_remembered_catalog_is_recognised_by_its_hash() {
        let c = Connection::open_in_memory().unwrap();
        run_migrations(&c).unwrap();
        let ours = sent(&["k"], 0);
        remember(&c, &ours).unwrap();
        assert_eq!(remembered(&c).unwrap(), Some(ours.clone()));
        let hash = pos_catalog::hash(&ours.catalog);
        assert!(is_ours(Some(&hash), None, &ours));
        let served = serde_json::to_value(&ours.catalog).unwrap();
        assert!(
            is_ours(Some("other"), Some(&served), &ours),
            "the served content"
        );
        assert!(!is_ours(Some("other"), None, &ours));
        let theirs = serde_json::to_value(&sent(&["k", "d-1"], 0).catalog).unwrap();
        assert!(!is_ours(None, Some(&theirs), &ours));
        // Nothing is remembered once the baseline is done.
        finish(&c, &ours, Some(3)).unwrap();
        assert_eq!(remembered(&c).unwrap(), None);
        remember(&c, &ours).unwrap();
        assert_eq!(remembered(&c).unwrap(), None);
    }
}
