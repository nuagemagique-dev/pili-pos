//! The push of the catalog change journal ([`crate::changes`]) to pili-api
//! (contract v1.1, section 5), a pass of the outbox worker.
//!
//! - Baseline first (pili-api's catalog sync contract,
//!   `/mnt/project-files/pili-api/catalog-sync-contract.md`): before the
//!   first push, `GET /catalog`. pili-api has no catalog (404
//!   `no_catalog`): the whole menu goes with `PUT /catalog` and an
//!   `export_id` (a UUID, remembered with the SHA-256 of the `catalog`
//!   bytes before the `PUT`). An answer of `mode` `baseline` that is ours
//!   (its `export_id`, else its `catalog_sha256`) makes its
//!   `changes_version` the cursor, and the pull then replays the first
//!   sync's own changes (dashboard names kept, `d-` products); the changes
//!   journalled up to that read, of the keys that catalog holds, are
//!   carried by it (state `baseline`). pili-api has one (or a `PUT` is
//!   answered `stored`): when its `baseline_export_id` is the export this
//!   POS remembered (the first answer got lost), the baseline is done and
//!   the POS merges `GET /catalog` once; otherwise the state is
//!   `pending_pull` and the POS merges pili-api's catalog first
//!   ([`crate::catalog_pull::snapshot`]), nothing being pushed before. A
//!   `stored` answer never moves the cursor.
//! - The worker's baseline and a manual export never overlap (the PUT
//!   lock, held for the whole pass), so their answers are recorded in the
//!   order they were sent.
//! - Then the pending changes, oldest first, at most 200 a request
//!   (`POST /catalog/changes`), each one settled by its result: `applied`
//!   (with pili-api's version), `superseded` or `invalid` (final, with the
//!   message). A change of a key pili-api does not know (a row the
//!   baseline left out: inactive, or under an inactive parent) goes as a
//!   `_create` of the whole entity ([`crate::changes::promote_unknown`]).
//! - A 413 on a batch of more than one change halves the batch for the
//!   rest of the pass, down to one. A `held` result (reason `manual_link`:
//!   the key waits for a manual link in the dashboard, nothing stored
//!   there) keeps the change pending, held until the key shows up in the
//!   feed ([`crate::holds`]); the changes of a pending key's descendants are
//!   held before they are sent.
//! - A 5xx, a 413 on one change, a 429 or a network error holds the whole
//!   queue with the outbox backoff (30 s doubling, at most 30 min): changes
//!   always go out in their order, and a retry sends the same `change_id`s, which
//!   pili-api applies once. A 400 or 422 on a batch sends its changes
//!   again one at a time: only a change's own answer (its result, or the
//!   refusal of a request that carried it alone) makes it invalid. 401
//!   marks the token. Offline, the changes simply wait.
//!
//! - Last, the dashboard's changes are pulled and applied
//!   ([`crate::catalog_pull::pull`]), whatever the push's backoff; with
//!   online orders switched on, the dashboard's sold-outs too
//!   ([`crate::inventory::pull`]). A publish a manager asked for that is
//!   still on its way is read again ([`crate::catalog_publish::poll`]);
//!   a pass of the worker never asks for one.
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

/// How many changes wait to be sent (those held for a manual link in the
/// dashboard left out: [`crate::holds::held_count`]).
pub fn pending_count(conn: &Connection) -> Result<i64> {
    Ok(conn.query_row(
        "SELECT COUNT(*) FROM catalog_changes c
         JOIN catalog_change_state s ON s.change_id = c.change_id
         WHERE s.state = 'pending' AND c.origin = 'pos' AND s.held_reason IS NULL",
        [],
        |r| r.get(0),
    )?)
}

/// What one pass did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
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
    /// Changes whose key (or a key they hang from) waits for a manual link
    /// in the dashboard: answered `held`, or held before sending. Kept
    /// pending, sent again once the key is linked.
    pub waiting_link: usize,
    /// The list of the keys waiting for a manual link was read again
    /// (`GET /catalog`) while changes were held.
    pub pending_keys_refreshed: bool,
    /// Dashboard sold-outs taken from `GET /inventory` (online orders on).
    pub inventory_applied: usize,
    /// `GET /inventory` could not be read.
    pub inventory_failed: bool,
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
    /// The feed answered `reset` (pili-api's database was restored): its
    /// catalog is merged again.
    pub pull_reset: bool,
    /// The snapshot of pili-api was merged (baseline `pending_pull` done).
    pub snapshot_applied: bool,
    /// Snapshot fields where the local value won (it is pushed).
    pub snapshot_kept_local: usize,
    /// Local rows the snapshot did not hold, pushed as `_create`s.
    pub snapshot_pushed_creates: usize,
    /// The issues pili-api gave in its answer to the baseline sent in this
    /// pass (the manual export shows them).
    pub baseline_issues: Vec<crate::types::CatalogIssue>,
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
/// (online orders switched on). The body is built once: the SHA-256
/// remembered is that of the very `catalog` bytes sent.
pub async fn put_whole(
    db: &Mutex<Connection>,
    client: &Client,
    pos_sw_version: &str,
    sold_out: SoldOut,
) -> Result<Export> {
    let (sent, body) = {
        let mut db = lock(db);
        let sent = crate::catalog::export_marked(&mut db, sold_out)?;
        let body = crate::catalog::body(&sent, pos_sw_version)?;
        remember(&db, &sent, &body.catalog_sha256)?;
        (sent, body)
    };
    let answer = crate::catalog::push(client, body).await;
    if let Ok(accepted) = &answer {
        record_put(&lock(db), accepted)?;
    }
    Ok(Export {
        categories: sent.catalog.categories.len(),
        products: sent.catalog.items.len(),
        answer,
    })
}

/// An export sent while the baseline was not done ([`remember`]).
#[derive(Debug, Clone, PartialEq)]
struct SentExport {
    /// `None` for the export a pre-98 database remembered.
    export_id: Option<String>,
    /// Hex SHA-256 of the `catalog` bytes sent.
    sha256: String,
    catalog: pos_catalog::Catalog,
    /// The journal mark of its read.
    mark: i64,
}

/// Keep every catalog sent while the baseline is not done, with its
/// `export_id` and the SHA-256 of the bytes sent (`sha256`, taken over
/// the body that went out): if an answer gets lost, `GET /catalog` (or a
/// later `PUT` answer) names the export that made the first sync
/// (`baseline_export_id`), whichever of them it was. Kept until an answer
/// settles the baseline.
fn remember(conn: &Connection, sent: &Marked, sha256: &str) -> Result<()> {
    conn.execute(
        "INSERT OR IGNORE INTO catalog_sent_exports (export_id, sha256, catalog, mark, sent_at)
         SELECT ?1, ?2, ?3, ?4, ?5
         WHERE (SELECT baseline FROM catalog_sync_cursor WHERE id = 1) <> 'done'",
        params![
            sent.export_id,
            sha256,
            serde_json::to_string(&sent.catalog)?,
            sent.mark,
            sent.exported_at
        ],
    )?;
    Ok(())
}

/// The exports [`remember`]ed, oldest first. A pre-98 one has no SHA-256
/// stored: such a POS sent the catalog text it kept, so its SHA-256 is
/// that text's (never a serialisation made again).
fn sent_exports(conn: &Connection) -> Result<Vec<SentExport>> {
    let mut stmt = conn
        .prepare("SELECT export_id, sha256, catalog, mark FROM catalog_sent_exports ORDER BY id")?;
    let rows = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, Option<String>>(0)?,
                r.get::<_, Option<String>>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, i64>(3)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    rows.into_iter()
        .map(|(export_id, sha256, catalog, mark)| {
            Ok(SentExport {
                export_id,
                sha256: sha256.unwrap_or_else(|| crate::catalog::sha256_hex(catalog.as_bytes())),
                catalog: serde_json::from_str(&catalog)?,
                mark,
            })
        })
        .collect()
}

/// Nothing is remembered any more: the baseline is settled.
pub(crate) fn forget_sent(conn: &Connection) -> Result<()> {
    conn.execute("DELETE FROM catalog_sent_exports", [])?;
    conn.execute(
        "UPDATE catalog_sync_cursor SET sent_catalog = NULL, sent_mark = NULL, sent_at = NULL,
                sent_export_id = NULL, sent_sha256 = NULL
         WHERE id = 1",
        [],
    )?;
    Ok(())
}

/// The remembered export a `PUT` answer is the answer to: the one whose
/// `export_id` it echoes, or, echoing none, the one whose bytes its
/// `catalog_sha256` names (compared with the SHA-256 stored when it was
/// sent).
fn answered<'a>(accepted: &CatalogAccepted, exports: &'a [SentExport]) -> Option<&'a SentExport> {
    if let Some(id) = accepted.export_id.as_deref() {
        return exports.iter().find(|e| e.export_id.as_deref() == Some(id));
    }
    let sha = accepted.catalog_sha256.as_deref()?;
    exports.iter().find(|e| e.sha256 == sha)
}

/// The remembered export `baseline_export_id` names, if any.
fn made_by<'a>(
    baseline_export_id: Option<&str>,
    exports: &'a [SentExport],
) -> Option<&'a SentExport> {
    let id = baseline_export_id?;
    exports.iter().find(|e| e.export_id.as_deref() == Some(id))
}

/// Where a baseline goes once its catalog is known.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Then {
    /// Done, the feed read from this cursor: the head before the first
    /// sync's own changes, which the pull then replays.
    Pull(Option<i64>),
    /// Done on pili-api, but the cursor of its changes is unknown (the
    /// answer got lost): the POS merges `GET /catalog` first.
    Merge,
}

/// Store what a `PUT /catalog` answered (the automatic baseline or a
/// manual export before the baseline is done). The export was
/// [`remember`]ed before it was sent.
///
/// - `mode` `baseline`, the answer to one of the remembered exports: this
///   export made the first sync. The keys it holds are known, the changes
///   it carried are settled `baseline`, and the cursor is its
///   `changes_version` (the head before the first sync's own changes: the
///   pull replays them).
/// - Otherwise (`stored`, or a `baseline` this POS cannot tell as its
///   own): when `baseline_export_id` names any export this POS sent (an
///   answer got lost), those keys are known and its changes carried, then
///   the snapshot is merged (`pending_pull`), the cursor of the first
///   sync being unknown. By anything else: the POS merges pili-api's
///   catalog first (`pending_pull`). A stored export never moves the
///   cursor and makes no key known: nothing of it reaches the merged
///   catalog.
/// - Once the baseline is done, an answer changes nothing.
pub fn record_put(conn: &Connection, accepted: &CatalogAccepted) -> Result<()> {
    let Some(mode) = accepted.mode.as_deref() else {
        // A v1 server: no change feed, nothing to store.
        return Ok(());
    };
    let tx = conn.unchecked_transaction()?;
    if cursor(&tx)?.baseline == Baseline::Done {
        return Ok(());
    }
    let exports = sent_exports(&tx)?;
    let ours = (mode == crate::types::MODE_BASELINE)
        .then(|| answered(accepted, &exports))
        .flatten();
    if let Some(sent) = ours {
        finish(&tx, sent, Then::Pull(accepted.changes_version))?;
        if let Some(keys) = &accepted.pending_keys {
            crate::holds::replace(&tx, keys)?;
        }
    } else if let Some(first) = made_by(accepted.baseline_export_id.as_deref(), &exports) {
        finish(&tx, first, Then::Merge)?;
    } else {
        if mode != crate::types::MODE_STORED {
            tracing::warn!(mode, export_id = ?accepted.export_id,
                "catalog export answer not recognised: pili-api's catalog is merged first");
        }
        pending_pull(&tx)?;
    }
    tx.commit()?;
    Ok(())
}

/// pili-api holds a catalog this POS did not make (or cannot tell): merge
/// it first; nothing is remembered any more.
fn pending_pull(conn: &Connection) -> Result<()> {
    conn.execute(
        "UPDATE catalog_sync_cursor SET baseline = 'pending_pull', baseline_at = datetime('now')
         WHERE id = 1",
        [],
    )?;
    forget_sent(conn)
}

/// The first sync is `sent`: the keys it holds are known, and the pending
/// changes up to its mark of those keys are carried by it. The others
/// (rows it left out) stay pending and go as `_create`s. A pending edit
/// of those keys made after the read stays pending with its own instant:
/// pili-api stamps the export's values at its `exported_at` (the instant
/// of the read, step 6b Q2), so the later edit is the later write there,
/// and here it is later than the first sync's replay of the POS's
/// values. Then the baseline is done at the given cursor, or waits for
/// the snapshot merge.
fn finish(conn: &Connection, sent: &SentExport, then: Then) -> Result<()> {
    match then {
        Then::Pull(changes_version) => {
            conn.execute(
                "UPDATE catalog_sync_cursor
                 SET baseline = 'done', baseline_at = datetime('now'),
                     changes_version = COALESCE(?1, changes_version, 0), restoring = 0
                 WHERE id = 1",
                params![changes_version],
            )?;
            forget_sent(conn)?;
        }
        Then::Merge => pending_pull(conn)?,
    }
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
    let outcome = pass(
        db,
        client,
        pos_sw_version,
        sold_out,
        applier,
        backoff,
        &mut report,
    )
    .await;
    if let Some(applier) = applier {
        if report.remote_applied > 0 {
            applier.menu_changed(&lock(db), report.remote_applied);
        }
        // A dashboard sold-out is not a menu change: its own refresh.
        if report.inventory_applied > 0 {
            applier.sold_out_changed(&lock(db), report.inventory_applied);
        }
    }
    outcome.map(|()| report)
}

async fn pass(
    db: &Arc<Mutex<Connection>>,
    client: &Client,
    pos_sw_version: &str,
    sold_out: SoldOut,
    applier: Option<&SharedApplier>,
    backoff: Backoff,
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
        refresh_pending_keys(db, client, backoff, report).await?;
        if !report.unauthorized {
            push(db, client, applier, report).await?;
        }
    }
    // Then the dashboard's changes, whatever the push's backoff.
    if !report.unauthorized
        && let Some(applier) = applier
    {
        crate::catalog_pull::pull(db, client, applier, report).await?;
        if report.pull_reset && crate::catalog_pull::snapshot(db, client, applier, report).await? {
            crate::catalog_pull::pull(db, client, applier, report).await?;
        }
    }
    // The dashboard's sold-outs, only while online orders are on (the
    // sold-out state belongs to them, as its push does).
    if !report.unauthorized && sold_out == SoldOut::Sent {
        crate::inventory::pull(db, client, report).await?;
    }
    // A publish a manager asked for, still on its way: read again.
    if !report.unauthorized {
        crate::catalog_publish::poll(db, client).await?;
    }
    Ok(())
}

/// While POS changes are held for a manual link, read `GET /catalog`
/// again now and then (always on a manager's request) for the list of the
/// keys still waiting: a key the owner linked leaves it and its changes go
/// out. The list is read once as well when it never was (a first sync made
/// before migration 100), held changes or not. An older pili-api gives no
/// list: every held change is sent again, and pili-api holds again those
/// still waiting.
async fn refresh_pending_keys(
    db: &Arc<Mutex<Connection>>,
    client: &Client,
    backoff: Backoff,
    report: &mut SyncReport,
) -> Result<()> {
    // A manager's pass (`Backoff::End`) always reads the list.
    let force = backoff == Backoff::End;
    let due = {
        let db = lock(db);
        crate::holds::refresh_due(&db)? || (force && crate::holds::held_count(&db)? > 0)
    };
    if !due {
        return Ok(());
    }
    match client.get_json::<Option<CatalogSnapshot>>("/catalog").await {
        Ok(snapshot) => {
            let keys = snapshot.and_then(|s| s.pending_keys).unwrap_or_default();
            crate::holds::replace(&lock(db), &keys)?;
            report.pending_keys_refreshed = true;
        }
        Err(ApiError::Unauthorized) => {
            sync_state::set_auth_error(&lock(db))?;
            report.unauthorized = true;
        }
        Err(e) => tracing::warn!(error = %e, "catalog keys waiting for a link not read"),
    }
    Ok(())
}

/// The pending changes, oldest first, in batches. A 413 (pili-api's
/// limit is smaller than ours) halves the batch for the rest of the pass,
/// down to one change; a 413 on a single change holds the queue.
pub(crate) async fn push(
    db: &Arc<Mutex<Connection>>,
    client: &Client,
    applier: Option<&SharedApplier>,
    report: &mut SyncReport,
) -> Result<()> {
    let mut size = BATCH_MAX;
    for _ in 0..MAX_BATCHES {
        let batch = {
            let db = lock(db);
            changes::promote_unknown(&db)?;
            let (batch, held) = pending(&db, size)?;
            report.waiting_link += held;
            batch
        };
        if batch.is_empty() {
            break;
        }
        match post(db, client, batch, applier, report).await? {
            Step::Go => {}
            Step::Stop => break,
            Step::Smaller(sent) => {
                size = (sent / 2).max(1);
                tracing::warn!(size, "catalog batch too large for pili-api: halved");
            }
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
    /// 413 `too_many_changes` on a batch of more than one: send it again
    /// in batches of half its size.
    Smaller(usize),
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
        Err(ApiError::Api { status: 413, .. }) if body.changes.len() > 1 => {
            Ok(Step::Smaller(body.changes.len()))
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
            // 413 on one change, 429, 5xx, the network: hold.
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
            let tx = db.unchecked_transaction()?;
            if let Some(keys) = &snapshot.pending_keys {
                crate::holds::replace(&tx, keys)?;
            }
            // The catalog this POS sent, whose answer got lost? Its first
            // sync is done, but the cursor of its changes is unknown: the
            // snapshot is merged (its changes are in it).
            let exports = sent_exports(&tx)?;
            match made_by(snapshot.baseline_export_id.as_deref(), &exports) {
                Some(sent) => finish(&tx, sent, Then::Merge)?,
                // pili-api already holds a catalog (made by another POS
                // database, or by an export whose answer is lost and that
                // this POS no longer knows): step 3 merges it first.
                None => pending_pull(&tx)?,
            }
            succeeded(&tx)?;
            tx.commit()?;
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
                    report.baseline_issues = accepted.issues;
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

/// The pending changes due now, oldest first, at most `size`. A change
/// held for a key waiting for a manual link stays out while the key is
/// pending; a change of a pending key or of one of its descendants that is
/// not held yet is held now, before it goes out ([`crate::holds`]). A
/// change that needs an entity whose `_create` is in this batch (a field
/// of it, a child, a product moving into it) waits for the next batch
/// ([`crate::holds::needs`]): if pili-api holds the `_create`, the change
/// is held with it instead of being answered `invalid`.
fn pending(conn: &Connection, size: usize) -> Result<(Vec<CatalogChange>, usize)> {
    let mut stmt = conn.prepare(
        "SELECT c.change_id, c.origin, c.author, c.entity, c.key, c.field, c.value_json,
                c.changed_at, s.held_reason IS NOT NULL
         FROM catalog_changes c JOIN catalog_change_state s ON s.change_id = c.change_id
         WHERE s.state = 'pending' AND c.origin = 'pos'
         ORDER BY c.id",
    )?;
    let rows = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, String>(6)?,
                r.get::<_, String>(7)?,
                r.get::<_, bool>(8)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut out = Vec::new();
    let mut held_now = 0;
    // The `_create`s in this batch: a change that needs one of them waits
    // for a later batch (its outcome first: a `held` one holds it).
    let mut creating = std::collections::HashSet::new();
    for (change_id, origin, author, entity, key, field, value, changed_at, held) in rows {
        if out.len() >= size {
            break;
        }
        if held {
            // Still held: its key is pending (a key leaving the list
            // clears the hold of its changes).
            continue;
        }
        let change = CatalogChange {
            change_id,
            origin,
            author,
            entity,
            key,
            field,
            value: serde_json::from_str(&value)?,
            changed_at,
        };
        if let Some((e, k)) = crate::holds::waiting_on(conn, &change)? {
            crate::holds::hold(
                conn,
                &change.change_id,
                (&e, &k),
                crate::types::REASON_MANUAL_LINK,
                None,
            )?;
            held_now += 1;
            continue;
        }
        if crate::holds::needs(conn, &change)?
            .iter()
            .any(|k| creating.contains(k))
        {
            continue;
        }
        if change.field == changes::CREATE {
            creating.insert((change.entity.clone(), change.key.clone()));
        }
        out.push(change);
    }
    Ok((out, held_now))
}

/// Hold a sent change for the pending key (`entity`, `key`) and count the
/// attempt: it stays pending, sent again once the key is linked.
fn set_aside(
    tx: &Connection,
    change: &CatalogChange,
    held_for: (&str, &str),
    reason: &str,
    message: Option<&str>,
) -> Result<()> {
    crate::holds::hold(tx, &change.change_id, held_for, reason, message)?;
    tx.execute(
        "UPDATE catalog_change_state
         SET attempts = attempts + 1, last_attempt_at = datetime('now')
         WHERE change_id = ?1 AND state = 'pending'",
        params![change.change_id],
    )?;
    Ok(())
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
        if result.outcome == "held" {
            // Not stored by pili-api: the owner links the entity in the
            // dashboard, then the same change (same id, same instant) goes
            // through.
            let reason = result
                .reason
                .as_deref()
                .unwrap_or(crate::types::REASON_MANUAL_LINK);
            let (entity, key) = crate::holds::held_key(&tx, change)?;
            crate::holds::add(&tx, &entity, &key, reason, result.message.as_deref())?;
            set_aside(
                &tx,
                change,
                (&entity, &key),
                reason,
                result.message.as_deref(),
            )?;
            tracing::info!(change_id = %change.change_id, %entity, %key,
                "catalog change held for a manual link in the dashboard");
            report.waiting_link += 1;
            settled += 1;
            continue;
        }
        if result.outcome == "invalid"
            && let Some((entity, key)) = crate::holds::waiting_on(&tx, change)?
        {
            // A child of an entity a `held` answer earlier in this batch
            // held is unknown to pili-api: not final, it waits with it.
            let reason = crate::types::REASON_MANUAL_LINK;
            set_aside(&tx, change, (&entity, &key), reason, None)?;
            tracing::info!(change_id = %change.change_id, %entity, %key, "held with its parent");
            report.waiting_link += 1;
            settled += 1;
            continue;
        }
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
                    changes::mark_known(&tx, &change.entity, &change.key)?;
                }
                if outcome != "invalid" {
                    // pili-api took a change of the key: it is linked.
                    crate::holds::release(&tx, &change.entity, &change.key)?;
                }
                settled += 1;
                if outcome == "applied"
                    && let Some(at) = result.changed_at.as_deref()
                {
                    // The effective instant pili-api compares with.
                    crate::catalog_pull::own_instant(&tx, &change.change_id, at)?;
                }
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
/// back with the value pili-api holds (`current`): the POS applies it like
/// a pulled change, last write wins against its clock, under the id
/// `current:<change_id>` (so a result read twice applies once). The
/// refused change never counted on pili-api: while the field's clock is
/// still that change, the clock takes pili-api's instant first, so the
/// refused value does not stand against it. Without an instant (a field
/// with no clock on pili-api) the value is taken only while the clock is
/// still the refused change's.
///
/// A `_create` of an entity pili-api already has is `superseded` with the
/// entity as it is ([`take_current_entity`]).
fn take_current(
    tx: &Connection,
    applier: &dyn Applier,
    change: &CatalogChange,
    outcome: &str,
    current: &CurrentValue,
    report: &mut SyncReport,
) -> Result<()> {
    if change.field == changes::CREATE {
        return take_current_entity(tx, applier, change, current, report);
    }
    take_current_field(
        tx,
        applier,
        change,
        &change.field,
        &current.value,
        current.changed_at.as_deref(),
        if outcome == "invalid" {
            Counted::Never
        } else {
            Counted::Lost
        },
        report,
    )
}

/// Whether a refused change ever counted on pili-api.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Counted {
    /// `superseded`: kept there, lost to a newer write.
    Lost,
    /// `invalid`, or a `_create` of an entity pili-api had: it never
    /// counted, so its instant stands against nothing.
    Never,
}

/// [`take_current`] for one field of `change`'s entity.
#[expect(
    clippy::too_many_arguments,
    reason = "one field of a refused change: where, what pili-api holds, and how it was refused"
)]
fn take_current_field(
    tx: &Connection,
    applier: &dyn Applier,
    change: &CatalogChange,
    field: &str,
    value: &serde_json::Value,
    changed_at: Option<&str>,
    counted: Counted,
    report: &mut SyncReport,
) -> Result<()> {
    let still_ours: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM catalog_field_clock
            WHERE change_id = ?1 AND entity = ?2 AND key = ?3 AND field = ?4)",
        params![change.change_id, change.entity, change.key, field],
        |r| r.get(0),
    )?;
    let id = if field == change.field {
        format!("current:{}", change.change_id)
    } else {
        format!("current:{}:{field}", change.change_id)
    };
    let winner = |at: String| FeedChange {
        change_id: id.clone(),
        origin: "dashboard".into(),
        author: CURRENT_AUTHOR.into(),
        entity: change.entity.clone(),
        key: change.key.clone(),
        field: field.to_string(),
        value: value.clone(),
        changed_at: at,
        origin_changed_at: None,
        version: None,
    };
    match changed_at {
        Some(at) => {
            if counted == Counted::Never && still_ours {
                // The refused change never counted: the clock becomes the
                // winner's own (instant, origin and id), so `current`,
                // authoritative, applies and is never lost to the
                // same-origin tie-break against the refused change's id.
                tx.execute(
                    "UPDATE catalog_field_clock
                     SET changed_at = ?2, origin = 'dashboard', change_id = ?6
                     WHERE change_id = ?1 AND entity = ?3 AND key = ?4 AND field = ?5",
                    params![change.change_id, at, change.entity, change.key, field, id],
                )?;
            }
            crate::catalog_pull::ingest(tx, applier, &winner(at.to_string()), Mode::Feed, report)
        }
        None if still_ours => crate::catalog_pull::ingest(
            tx,
            applier,
            &winner(changes::now()),
            Mode::Snapshot(false),
            report,
        ),
        None => Ok(()),
    }
}

/// A `_create` pili-api answered `superseded`: it already had the entity
/// (`current.value`, in the `_create` shape without its children). The
/// `_create` never counted there, so field by field where pili-api's value
/// differs from the local one: a local edit the `_create` carried is sent
/// again as a change of its own, at the instant it was made (pili-api
/// judges it, last write wins); any other field takes pili-api's value,
/// judged with that field's own clock (`current.clocks`).
fn take_current_entity(
    tx: &Connection,
    applier: &dyn Applier,
    change: &CatalogChange,
    current: &CurrentValue,
    report: &mut SyncReport,
) -> Result<()> {
    let Some(entity) = crate::keys::Entity::parse(&change.entity) else {
        return Ok(());
    };
    let Some(local) = changes::local_snapshot(tx, entity, &change.key)? else {
        return Ok(());
    };
    let theirs = changes::create_fields(entity, &current.value);
    let fields: std::collections::BTreeSet<&String> =
        theirs.keys().chain(local.fields.keys()).collect();
    let null = serde_json::Value::Null;
    for field in fields {
        let (mine, value) = (
            local.fields.get(field).unwrap_or(&null),
            theirs.get(field).unwrap_or(&null),
        );
        if mine == value {
            continue;
        }
        if let Some(at) = changes::carried_edit(tx, &change.change_id, field)? {
            changes::ensure_pushed(tx, entity, &change.key, field, mine, &change.author, &at)?;
            continue;
        }
        // Each field's own clock (step 6b Q4); a field `current.clocks`
        // does not name (or an older pili-api, which gives no clocks) is
        // judged with the entity's `changed_at`.
        let at = current
            .clocks
            .get(field.as_str())
            .map(String::as_str)
            .or(current.changed_at.as_deref());
        take_current_field(
            tx,
            applier,
            change,
            field,
            value,
            at,
            Counted::Never,
            report,
        )?;
    }
    Ok(())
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
    use crate::catalog_pull::{Applied, Remote};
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
            export_id: format!("export-{}-{mark}", keys.join("-")),
            sort_orders: std::collections::BTreeMap::new(),
        }
    }

    /// The SHA-256 of the bytes `sent` goes out with.
    fn sha(sent: &Marked) -> String {
        crate::catalog::body(sent, "pili-pos/test")
            .unwrap()
            .catalog_sha256
    }

    /// [`remember`] `sent` as [`put_whole`] does before sending it.
    fn send(c: &Connection, sent: &Marked) {
        remember(c, sent, &sha(sent)).unwrap();
    }

    fn remembered_ids(c: &Connection) -> Vec<Option<String>> {
        sent_exports(c)
            .unwrap()
            .into_iter()
            .map(|e| e.export_id)
            .collect()
    }

    fn journal(c: &Connection, rows: &[(&str, &str)]) {
        for (id, key) in rows {
            c.execute(
                "INSERT INTO catalog_changes
                    (change_id, origin, author, entity, key, field, value_json, changed_at)
                 VALUES (?1, 'pos', 'M', 'category', ?2, 'names.fr', '\"x\"',
                         '2026-12-12T18:00:00.000+01:00')",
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

    fn baseline_answer(sent: &Marked, changes_version: i64) -> CatalogAccepted {
        CatalogAccepted {
            mode: Some(crate::types::MODE_BASELINE.into()),
            export_id: Some(sent.export_id.clone()),
            baseline_export_id: Some(sent.export_id.clone()),
            catalog_sha256: Some(sha(sent)),
            changes_version: Some(changes_version),
            ..Default::default()
        }
    }

    fn stored_answer(sent: &Marked, baseline: Option<&str>, head: i64) -> CatalogAccepted {
        CatalogAccepted {
            mode: Some(crate::types::MODE_STORED.into()),
            export_id: Some(sent.export_id.clone()),
            baseline_export_id: baseline.map(str::to_string),
            catalog_sha256: Some(sha(sent)),
            changes_version: Some(head),
            ..Default::default()
        }
    }

    #[test]
    fn a_first_catalog_is_the_baseline_and_carries_the_older_changes_of_its_keys() {
        let c = Connection::open_in_memory().unwrap();
        run_migrations(&c).unwrap();
        // b: after the read; z: a key the catalog left out (inactive).
        journal(&c, &[("a", "k"), ("z", "gone"), ("b", "k")]);
        let catalog = sent(&["k"], 2);
        send(&c, &catalog);
        record_put(&c, &CatalogAccepted::default()).unwrap();
        assert_eq!(cursor(&c).unwrap().baseline, Baseline::None, "a v1 answer");
        // The baseline's changes_version is the head before its own changes.
        record_put(&c, &baseline_answer(&catalog, 4)).unwrap();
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
        // An edit after the read stays pending at its own instant: pili-api
        // stamps the export at its `exported_at`, so the edit is later there.
        assert_eq!(state_of(&c, "b"), "pending", "after the read");
        let rows: i64 = c
            .query_row("SELECT COUNT(*) FROM catalog_changes", [], |r| r.get(0))
            .unwrap();
        assert_eq!(rows, 3, "nothing journalled again");
        assert!(changes::is_known(&c, "category", "k").unwrap());
        assert!(!changes::is_known(&c, "category", "gone").unwrap());
        assert_eq!(remembered_ids(&c), Vec::<Option<String>>::new());
        // Once the baseline is done a stored export moves nothing.
        let later = sent(&["k", "new"], 3);
        send(&c, &later);
        assert_eq!(
            remembered_ids(&c),
            Vec::<Option<String>>::new(),
            "nothing kept once done"
        );
        record_put(&c, &stored_answer(&later, Some(&catalog.export_id), 9)).unwrap();
        let state = cursor(&c).unwrap();
        assert_eq!(
            (state.baseline, state.changes_version),
            (Baseline::Done, Some(4))
        );
        assert!(
            !changes::is_known(&c, "category", "new").unwrap(),
            "stored, not merged"
        );
    }

    #[test]
    fn a_stored_answer_waits_for_the_merge_and_recognises_any_export_sent() {
        let c = Connection::open_in_memory().unwrap();
        run_migrations(&c).unwrap();
        journal(&c, &[("a", "k")]);
        // pili-api's first sync was made by another export.
        let ours = sent(&["k"], 1);
        send(&c, &ours);
        record_put(&c, &stored_answer(&ours, Some("someone-else"), 9)).unwrap();
        let state = cursor(&c).unwrap();
        assert_eq!(
            (state.baseline, state.changes_version),
            (Baseline::PendingPull, None)
        );
        assert_eq!(state_of(&c, "a"), "pending", "pushed before the merge");
        assert!(!changes::is_known(&c, "category", "k").unwrap());
        assert_eq!(remembered_ids(&c), Vec::<Option<String>>::new());

        // Two exports went out before the baseline was settled, and the
        // SECOND one made the first sync (the first was answered 500, the
        // answer of the second got lost); a third is answered `stored`
        // naming the second.
        let c = Connection::open_in_memory().unwrap();
        run_migrations(&c).unwrap();
        journal(&c, &[("a", "k")]);
        let first = sent(&["k"], 0);
        let second = sent(&["k", "l"], 1);
        let third = sent(&["k", "l", "m"], 1);
        for export in [&first, &second, &third] {
            send(&c, export);
        }
        assert_eq!(
            remembered_ids(&c),
            vec![
                Some(first.export_id),
                Some(second.export_id.clone()),
                Some(third.export_id.clone())
            ],
            "every export is kept"
        );
        record_put(&c, &stored_answer(&third, Some(&second.export_id), 12)).unwrap();
        let state = cursor(&c).unwrap();
        assert_eq!(
            (state.baseline, state.changes_version),
            (Baseline::PendingPull, None),
            "the cursor of the first sync is unknown: the snapshot is merged"
        );
        assert_eq!(
            state_of(&c, "a"),
            "baseline",
            "carried by the second export"
        );
        assert!(changes::is_known(&c, "category", "l").unwrap());
        assert!(!changes::is_known(&c, "category", "m").unwrap());
        assert_eq!(remembered_ids(&c), Vec::<Option<String>>::new());
    }

    #[test]
    fn an_answer_is_the_one_to_its_export_id_or_its_stored_sha() {
        let c = Connection::open_in_memory().unwrap();
        run_migrations(&c).unwrap();
        let ours = sent(&["k"], 0);
        send(&c, &ours);
        let exports = sent_exports(&c).unwrap();
        assert_eq!(
            exports[0].sha256,
            sha(&ours),
            "the SHA-256 of the bytes sent"
        );
        assert!(answered(&baseline_answer(&ours, 0), &exports).is_some());
        let other = sent(&["k", "l"], 0);
        assert!(answered(&baseline_answer(&other, 0), &exports).is_none());
        // Without an export_id, the SHA-256 stored when it was sent.
        let mut by_bytes = baseline_answer(&ours, 0);
        by_bytes.export_id = None;
        assert!(answered(&by_bytes, &exports).is_some());
        by_bytes.catalog_sha256 = Some(sha(&other));
        assert!(answered(&by_bytes, &exports).is_none());
        // A baseline answer that is not ours is merged first.
        record_put(&c, &baseline_answer(&other, 3)).unwrap();
        assert_eq!(cursor(&c).unwrap().baseline, Baseline::PendingPull);
    }

    /// A database migrated from before 98 remembered its first catalog
    /// without an `export_id` or a SHA-256: migration 99 keeps it, and an
    /// answer naming the SHA-256 of that very text is recognised.
    #[test]
    fn a_pre_98_export_is_recognised_by_the_sha_of_its_text() {
        let c = Connection::open_in_memory().unwrap();
        run_migrations(&c).unwrap();
        let old = sent(&["k"], 0);
        let text = serde_json::to_string(&old.catalog).unwrap();
        c.execute(
            "INSERT INTO catalog_sent_exports (export_id, sha256, catalog, mark, sent_at)
             VALUES (NULL, NULL, ?1, 0, 't')",
            params![text],
        )
        .unwrap();
        let answer = CatalogAccepted {
            mode: Some(crate::types::MODE_BASELINE.into()),
            catalog_sha256: Some(crate::catalog::sha256_hex(text.as_bytes())),
            changes_version: Some(5),
            ..Default::default()
        };
        record_put(&c, &answer).unwrap();
        let state = cursor(&c).unwrap();
        assert_eq!(
            (state.baseline, state.changes_version),
            (Baseline::Done, Some(5))
        );
        assert!(changes::is_known(&c, "category", "k").unwrap());
    }

    #[test]
    fn nothing_is_remembered_once_the_baseline_is_done() {
        let c = Connection::open_in_memory().unwrap();
        run_migrations(&c).unwrap();
        let ours = sent(&["k"], 0);
        send(&c, &ours);
        assert_eq!(remembered_ids(&c), vec![Some(ours.export_id.clone())]);
        let exports = sent_exports(&c).unwrap();
        finish(&c, &exports[0], Then::Pull(Some(3))).unwrap();
        assert_eq!(remembered_ids(&c), Vec::<Option<String>>::new());
        send(&c, &ours);
        assert_eq!(remembered_ids(&c), Vec::<Option<String>>::new());
    }

    /// Takes every change.
    struct Yes;

    impl Applier for Yes {
        fn apply(&self, _tx: &Connection, _change: &Remote<'_>) -> Result<Applied> {
            Ok(Applied::Done)
        }
        fn menu_changed(&self, _conn: &Connection, _applied: usize) {}
    }

    /// pili-api's `current` is authoritative: an `invalid` change whose
    /// id sorts after `current:` (a UUID starting with d, e or f) used to
    /// win the same-origin tie-break against its own winner.
    #[test]
    fn the_current_of_an_invalid_change_applies_whatever_its_id() {
        for id in [
            "f0e1d2c3-0000-4000-8000-000000000001",
            "0a0b0c0d-0000-4000-8000-000000000002",
        ] {
            let c = Connection::open_in_memory().unwrap();
            run_migrations(&c).unwrap();
            let at = "2026-12-12T18:00:00.000+01:00";
            c.execute(
                "INSERT INTO catalog_changes
                    (change_id, origin, author, entity, key, field, value_json, changed_at)
                 VALUES (?1, 'pos', 'M', 'item', 'pos-i1', 'price_cents', '-5', ?2)",
                params![id, at],
            )
            .unwrap();
            c.execute(
                "INSERT INTO catalog_change_state (change_id) VALUES (?1)",
                params![id],
            )
            .unwrap();
            c.execute(
                "INSERT INTO catalog_field_clock (entity, key, field, changed_at, change_id, origin)
                 VALUES ('item', 'pos-i1', 'price_cents', ?2, ?1, 'pos')",
                params![id, at],
            )
            .unwrap();
            let change = CatalogChange {
                change_id: id.into(),
                origin: "pos".into(),
                author: "M".into(),
                entity: "item".into(),
                key: "pos-i1".into(),
                field: "price_cents".into(),
                value: serde_json::json!(-5),
                changed_at: at.into(),
            };
            // pili-api's instant is older than the refused change's.
            let current = CurrentValue {
                value: serde_json::json!(700),
                changed_at: Some("2026-12-12T16:00:00Z".into()),
                clocks: std::collections::BTreeMap::new(),
            };
            let mut report = SyncReport::default();
            take_current(&c, &Yes, &change, "invalid", &current, &mut report).unwrap();
            assert_eq!(report.remote_applied, 1, "{id}: {report:?}");
            let winner = format!("current:{id}");
            assert_eq!(
                c.query_row(
                    "SELECT s.state FROM catalog_change_state s WHERE s.change_id = ?1",
                    params![winner],
                    |r| r.get::<_, String>(0),
                )
                .unwrap(),
                "applied"
            );
            let clock: (String, String, String) = c
                .query_row(
                    "SELECT change_id, origin, changed_at FROM catalog_field_clock
                     WHERE key = 'pos-i1'",
                    [],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .unwrap();
            assert_eq!(
                clock,
                (
                    winner,
                    "dashboard".to_string(),
                    "2026-12-12T16:00:00Z".to_string()
                )
            );
        }
    }

    /// Step 6b Q4: the `current` of a superseded `_create` gives each field
    /// its own clock, and each field takes its own instant.
    #[test]
    fn a_superseded_create_takes_each_fields_own_clock() {
        let c = Connection::open_in_memory().unwrap();
        run_migrations(&c).unwrap();
        let t0 = "2026-12-12T18:00:00.000+01:00";
        c.execute_batch(&format!(
            "INSERT INTO categories (id, sort_order, active, external_id) VALUES (1, 0, 1, 'pos-c1');
             INSERT INTO translations (entity_type, entity_id, field, lang, value)
                VALUES ('category', 1, 'name', 'fr', 'Sushi');
             INSERT INTO catalog_changes
                (change_id, origin, author, entity, key, field, value_json, changed_at)
             VALUES ('x', 'pos', 'M', 'category', 'pos-c1', '_create', '{{}}', '{t0}');
             INSERT INTO catalog_change_state (change_id) VALUES ('x');
             INSERT INTO catalog_field_clock (entity, key, field, changed_at, change_id, origin)
             VALUES ('category', 'pos-c1', 'names.fr', '{t0}', 'x', 'pos'),
                    ('category', 'pos-c1', 'sort_order', '{t0}', 'x', 'pos');"
        ))
        .unwrap();
        let change = CatalogChange {
            change_id: "x".into(),
            origin: "pos".into(),
            author: "M".into(),
            entity: "category".into(),
            key: "pos-c1".into(),
            field: changes::CREATE.into(),
            value: serde_json::json!({}),
            changed_at: t0.into(),
        };
        let current = CurrentValue {
            value: serde_json::json!({"key": "pos-c1", "names": {"fr": "Makis"},
                                      "sort_order": 5, "active": true}),
            changed_at: Some("2026-12-12T17:30:00Z".into()),
            clocks: [
                ("names.fr".to_string(), "2026-12-12T16:10:00Z".to_string()),
                ("sort_order".to_string(), "2026-12-12T17:30:00Z".to_string()),
            ]
            .into(),
        };
        let mut report = SyncReport::default();
        take_current(&c, &Yes, &change, "superseded", &current, &mut report).unwrap();
        let clock = |field: &str| -> String {
            c.query_row(
                "SELECT changed_at FROM catalog_field_clock WHERE key = 'pos-c1' AND field = ?1",
                params![field],
                |r| r.get(0),
            )
            .unwrap()
        };
        assert_eq!(clock("names.fr"), "2026-12-12T16:10:00Z");
        assert_eq!(clock("sort_order"), "2026-12-12T17:30:00Z");
        assert_eq!(report.remote_applied, 2, "{report:?}");
    }

    /// Should a child still come back `invalid` in the batch whose earlier
    /// `held` answer held its parent's `_create`, that answer is not final:
    /// the child is held with its parent.
    #[test]
    fn an_invalid_child_of_a_create_held_in_the_same_batch_is_held() {
        let c = Connection::open_in_memory().unwrap();
        run_migrations(&c).unwrap();
        let t0 = "2026-12-12T18:00:00.000+01:00";
        c.execute_batch(&format!(
            "INSERT INTO categories (id, sort_order, active, external_id) VALUES (1, 0, 1, 'pos-c1');
             INSERT INTO menu_items (id, category_id, price_cents, vat_code, external_id)
                VALUES (10, 1, 650, 'B', 'pos-i10');
             INSERT INTO catalog_changes
                (change_id, origin, author, entity, key, field, value_json, changed_at)
             VALUES ('ci', 'pos', 'M', 'item', 'pos-i10', '_create', '{{\"category_key\":\"pos-c1\"}}', '{t0}'),
                    ('cg', 'pos', 'M', 'group', 'pos-g5', '_create', '{{\"item_key\":\"pos-i10\"}}', '{t0}');
             INSERT INTO catalog_change_state (change_id) VALUES ('ci'), ('cg');"
        ))
        .unwrap();
        let change = |id: &str, entity: &str, key: &str, value: serde_json::Value| CatalogChange {
            change_id: id.into(),
            origin: "pos".into(),
            author: "M".into(),
            entity: entity.into(),
            key: key.into(),
            field: changes::CREATE.into(),
            value,
            changed_at: t0.into(),
        };
        let sent = vec![
            change(
                "ci",
                "item",
                "pos-i10",
                serde_json::json!({"category_key": "pos-c1"}),
            ),
            change(
                "cg",
                "group",
                "pos-g5",
                serde_json::json!({"item_key": "pos-i10"}),
            ),
        ];
        let result = |id: &str, outcome: &str| crate::types::CatalogChangeResult {
            change_id: id.into(),
            version: None,
            outcome: outcome.into(),
            message: None,
            reason: (outcome == "held").then(|| "manual_link".to_string()),
            changed_at: None,
            superseded_by: None,
            current: None,
        };
        let answer = CatalogChangesAnswer {
            results: vec![result("ci", "held"), result("cg", "invalid")],
        };
        let mut report = SyncReport::default();
        assert_eq!(settle(&c, &sent, &answer, None, &mut report).unwrap(), 2);
        assert_eq!((report.waiting_link, report.invalid), (2, 0), "{report:?}");
        assert_eq!(state_of(&c, "cg"), "pending");
        assert_eq!(
            crate::holds::held_for(&c, "cg").unwrap(),
            Some(("category".to_string(), "pos-c1".to_string()))
        );
    }

    /// A field `current.clocks` does not name is judged with the entity's
    /// `changed_at`, as the contract doc says (never with the instant of
    /// the merge).
    #[test]
    fn a_field_without_its_own_clock_takes_the_entitys_instant() {
        let c = Connection::open_in_memory().unwrap();
        run_migrations(&c).unwrap();
        let t0 = "2026-12-12T18:00:00.000+01:00";
        c.execute_batch(&format!(
            "INSERT INTO categories (id, sort_order, active, external_id) VALUES (1, 0, 1, 'pos-c1');
             INSERT INTO translations (entity_type, entity_id, field, lang, value)
                VALUES ('category', 1, 'name', 'fr', 'Sushi');
             INSERT INTO catalog_changes
                (change_id, origin, author, entity, key, field, value_json, changed_at)
             VALUES ('x', 'pos', 'M', 'category', 'pos-c1', '_create', '{{}}', '{t0}');
             INSERT INTO catalog_change_state (change_id) VALUES ('x');
             INSERT INTO catalog_field_clock (entity, key, field, changed_at, change_id, origin)
             VALUES ('category', 'pos-c1', 'names.fr', '{t0}', 'x', 'pos'),
                    ('category', 'pos-c1', 'sort_order', '{t0}', 'x', 'pos');"
        ))
        .unwrap();
        let change = CatalogChange {
            change_id: "x".into(),
            origin: "pos".into(),
            author: "M".into(),
            entity: "category".into(),
            key: "pos-c1".into(),
            field: changes::CREATE.into(),
            value: serde_json::json!({}),
            changed_at: t0.into(),
        };
        let current = CurrentValue {
            value: serde_json::json!({"key": "pos-c1", "names": {"fr": "Makis"},
                                      "sort_order": 5, "active": true}),
            changed_at: Some("2026-12-12T17:30:00Z".into()),
            clocks: [("names.fr".to_string(), "2026-12-12T16:10:00Z".to_string())].into(),
        };
        let mut report = SyncReport::default();
        take_current(&c, &Yes, &change, "superseded", &current, &mut report).unwrap();
        let clock = |field: &str| -> String {
            c.query_row(
                "SELECT changed_at FROM catalog_field_clock WHERE key = 'pos-c1' AND field = ?1",
                params![field],
                |r| r.get(0),
            )
            .unwrap()
        };
        assert_eq!(clock("names.fr"), "2026-12-12T16:10:00Z");
        assert_eq!(clock("sort_order"), "2026-12-12T17:30:00Z");
        assert_eq!(report.remote_applied, 2, "{report:?}");
    }
}
