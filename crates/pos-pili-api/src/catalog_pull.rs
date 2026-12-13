//! The pull of the dashboard's menu changes (contract v1.1, section 5;
//! step 3), a part of the catalog sync pass ([`crate::catalog_sync`]),
//! after the push.
//!
//! - `GET /catalog/changes?after=<cursor>&limit=200`, page after page
//!   until `more` is false. Each change is judged and journalled in its
//!   own transaction; the cursor (`next`) is stored only once the whole
//!   page is in. A change already in the journal (the POS's own, or one
//!   pulled before a crash) is skipped by its `change_id`, so a page read
//!   again changes nothing.
//! - Last write wins per field: a change applies only if its effective
//!   `changed_at` is not older than the field's clock
//!   (`catalog_field_clock`); on a tie the dashboard wins, and between two
//!   changes of one origin the greater `change_id`. A losing change is
//!   journalled `superseded` and not applied, unless it brings the value
//!   the POS already has (`remote_same`, no conflict: the first sync's
//!   replay of the POS's own values). A `_create` of a key the POS has
//!   writes only the fields it carries that differ.
//! - `reset: true` (pili-api restored, the cursor beyond its head): the
//!   POS merges `GET /catalog` again and continues from its
//!   `changes_version`.
//! - The local write goes through the engine's [`Applier`] (the menu
//!   editor's validation and queries, `menu_change_log` with
//!   `pili-api:<author>`, the allergen code path). What the POS cannot
//!   take (a bad value, an unknown key, a system row, a group or option
//!   moved) is journalled `invalid` with the reason and never blocks the
//!   cursor. A `_create` whose parent is not here yet, and a change of an
//!   entity whose `_create` waits, stay `pending` (held) and are tried
//!   again on every pass.
//! - Every pulled change is journalled with `origin = 'dashboard'` (made
//!   elsewhere than this POS), so the push never sends it back.
//! - The snapshot ([`apply_snapshot`]): when pili-api already had a
//!   catalog at the first sync (`pending_pull`), `GET /catalog` is merged
//!   into the local menu (see the rule there), then the cursor is its
//!   `changes_version` and the baseline is done.
//!
//! Nothing here touches an order: order lines keep their own name, price
//! and VAT label (AM art. 44).

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde_json::{Value, json};

use crate::catalog_sync::{SyncReport, cursor};
use crate::changes::{self, CREATE};
use crate::client::Client;
use crate::errors::{ApiError, Result};
use crate::keys::{self, Entity};
use crate::poller::lock;
use crate::sync_state;
use crate::types::{CatalogSnapshot, FeedChange, FeedPage};

/// Changes per page.
pub const PAGE_SIZE: usize = 200;
/// Pages one pass reads at most.
const MAX_PAGES: usize = 100;
/// Author of the snapshot's changes and of the `_create`s it makes the
/// POS push.
pub const SNAPSHOT_AUTHOR: &str = "pili-api snapshot";

/// One remote change as the engine writes it.
#[derive(Debug, Clone, Copy)]
pub struct Remote<'a> {
    pub entity: Entity,
    pub key: &'a str,
    pub field: &'a str,
    pub value: &'a Value,
    pub author: &'a str,
}

/// What the engine made of a remote change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Applied {
    /// Written.
    Done,
    /// The menu already holds that value: nothing written.
    Same,
    /// No local row has the key.
    Unknown,
    /// The parent is not here yet: tried again later.
    Hold(String),
    /// Refused for good, with the reason.
    Reject(String),
}

/// The engine's side of the pull: the validated local write.
pub trait Applier: Send + Sync {
    /// Apply one change in the caller's transaction (never commits). A
    /// refused change may have written part of it: the caller rolls back
    /// to before the call.
    fn apply(&self, tx: &Connection, change: &Remote<'_>) -> Result<Applied>;
    /// After a pass that changed the menu (`applied` changes): the UIs
    /// reload it.
    fn menu_changed(&self, conn: &Connection, applied: usize);
    /// After a pass that took `applied` sold-outs from the dashboard
    /// (`GET /inventory`): only the till's sold-out marks change, so the
    /// UIs refresh the grid, but nothing else follows (no menu editor
    /// notice, no new resolution of the online orders: no product, name or
    /// option changed).
    fn sold_out_changed(&self, _conn: &Connection, _applied: usize) {}
}

pub type SharedApplier = Arc<dyn Applier>;

/// What the status panel will show of the pull.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PullHealth {
    pub last_pull_at: Option<String>,
    pub pull_error: Option<String>,
    /// The kind of `pull_error` ([`crate::catalog_sync::ErrorKind`]).
    pub pull_error_code: Option<String>,
    /// Pulled changes waiting for their parent.
    pub held: i64,
    /// Pulled changes the POS refused.
    pub rejected: i64,
}

pub fn health(conn: &Connection) -> Result<PullHealth> {
    let (last_pull_at, pull_error, pull_error_code) = conn.query_row(
        "SELECT last_pull_at, pull_error, pull_error_code FROM catalog_sync_cursor WHERE id = 1",
        [],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    let count = |state: &str| -> Result<i64> {
        Ok(conn.query_row(
            "SELECT COUNT(*) FROM catalog_changes c
             JOIN catalog_change_state s ON s.change_id = c.change_id
             WHERE c.origin = 'dashboard' AND s.state = ?1",
            params![state],
            |r| r.get(0),
        )?)
    };
    Ok(PullHealth {
        last_pull_at,
        pull_error,
        pull_error_code,
        held: count("pending")?,
        rejected: count("invalid")?,
    })
}

/// How a change is judged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mode {
    /// A change of the feed, or the winning value a push result carried:
    /// last write wins against the field's clock, which it sets when it
    /// applies.
    Feed,
    /// A field of the snapshot the merge already decided to take: no clock
    /// check. `true`: pili-api gave the field's instant (the change's
    /// `changed_at`), set as its clock; `false`: no instant, no clock.
    Snapshot(bool),
}

impl Mode {
    fn sets_clock(self) -> bool {
        matches!(self, Mode::Feed | Mode::Snapshot(true))
    }
}

/// The local verdict on one change.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Verdict {
    /// Written.
    Applied,
    /// It won, but the menu already held that value: nothing written.
    Same,
    /// Nothing to apply and no clock to set: a `_create` of an entity the
    /// POS has whose fields all hold its values (or were judged one by
    /// one), or a losing change holding the local value.
    Known,
    Superseded(String),
    /// It lost, but holds the value the POS already has: kept
    /// `superseded` ("same value"), no conflict to show.
    SameValue,
    Rejected(String),
    Held(String),
}

/// The message of a losing change that holds the local value.
pub const SAME_VALUE: &str = "same value";

/// A held change is refused after this many tries.
pub const MAX_HELD_ATTEMPTS: i64 = 50;

/// Pull every page after the cursor and apply it. The baseline is done
/// (the cursor is set). A failure of the feed is recorded for the status
/// panel; the push keeps its own backoff. The database mutex is taken for
/// one change at a time, never across a request.
pub async fn pull(
    db: &Arc<Mutex<Connection>>,
    client: &Client,
    applier: &SharedApplier,
    report: &mut SyncReport,
) -> Result<()> {
    for _ in 0..MAX_PAGES {
        let after = cursor(&lock(db))?.changes_version.unwrap_or(0);
        let path = format!("/catalog/changes?after={after}&limit={PAGE_SIZE}");
        let page: FeedPage = match client.get_json::<Option<FeedPage>>(&path).await {
            Ok(page) => page.unwrap_or_default(),
            Err(ApiError::Unauthorized) => {
                sync_state::set_auth_error(&lock(db))?;
                report.unauthorized = true;
                break;
            }
            Err(e) => {
                lock(db).execute(
                    "UPDATE catalog_sync_cursor SET pull_error = ?1, pull_error_code = ?2
                     WHERE id = 1",
                    params![
                        e.to_string(),
                        crate::catalog_sync::ErrorKind::of(&e).as_str()
                    ],
                )?;
                tracing::warn!(error = %e, "catalog feed not read");
                report.pull_failed = true;
                break;
            }
        };
        report.pulled_pages += 1;
        if page.reset {
            // The cursor is beyond the head of the feed: pili-api's database
            // was restored. The POS merges `GET /catalog` again (its own
            // newer values go out as changes) and continues from its
            // `changes_version`.
            tracing::warn!(after, head = ?page.next, "catalog feed reset: pili-api's catalog is merged again");
            lock(db).execute(
                "UPDATE catalog_sync_cursor SET baseline = 'pending_pull', baseline_at = datetime('now'),
                        reset_epoch = reset_epoch + 1, restoring = 1,
                        last_pull_at = datetime('now'), pull_error = NULL, pull_error_code = NULL
                 WHERE id = 1",
                [],
            )?;
            report.pull_reset = true;
            break;
        }
        let mut last = after;
        for raw in &page.changes {
            if let Some(v) = raw["version"].as_i64() {
                last = last.max(v);
            }
            let change: FeedChange = match serde_json::from_value(raw.clone()) {
                Ok(c) => c,
                Err(e) => {
                    tracing::warn!(error = %e, "unreadable catalog feed change skipped");
                    report.remote_rejected += 1;
                    continue;
                }
            };
            // One change, one short transaction: the mutex is let go between
            // changes, so a sale never waits for a whole page.
            let mut conn = lock(db);
            let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
            ingest(&tx, applier.as_ref(), &change, Mode::Feed, report)?;
            tx.commit()?;
        }
        let mut conn = lock(db);
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        retry_held(&tx, applier.as_ref(), report)?;
        let next = page.next.unwrap_or(last).max(after);
        tx.execute(
            "UPDATE catalog_sync_cursor
             SET changes_version = max(COALESCE(changes_version, 0), ?1),
                 last_pull_at = datetime('now'), pull_error = NULL, pull_error_code = NULL
             WHERE id = 1",
            params![next],
        )?;
        tx.commit()?;
        drop(conn);
        if !page.more || page.changes.is_empty() {
            break;
        }
    }
    Ok(())
}

/// The origin of `change_id` in the journal, if it is there.
fn journalled(conn: &Connection, change_id: &str) -> Result<Option<String>> {
    Ok(conn
        .query_row(
            "SELECT origin FROM catalog_changes WHERE change_id = ?1",
            params![change_id],
            |r| r.get(0),
        )
        .optional()?)
}

/// pili-api's effective `changed_at` of one of the POS's own changes (an
/// `applied` result, or the change back in the feed; pili-api clamps one
/// more than 2 minutes ahead of its receive time) replaces the instant of
/// every clock that change still holds, so both sides compare the same
/// instant and a dashboard edit made after a clamped POS change wins on
/// both sides.
pub(crate) fn own_instant(conn: &Connection, change_id: &str, at: &str) -> Result<()> {
    let Ok(effective) = chrono::DateTime::parse_from_rfc3339(at) else {
        return Ok(());
    };
    let clocks: Vec<(String, String, String, String)> = {
        let mut stmt = conn.prepare(
            "SELECT entity, key, field, changed_at FROM catalog_field_clock
             WHERE change_id = ?1",
        )?;
        stmt.query_map(params![change_id], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
        })?
        .collect::<rusqlite::Result<_>>()?
    };
    for (entity, key, field, local) in clocks {
        let same = chrono::DateTime::parse_from_rfc3339(&local).is_ok_and(|l| l == effective);
        if same {
            continue;
        }
        tracing::info!(%entity, %key, %field, %local, effective = %at,
            "own catalog change: clock set to pili-api's effective instant");
        // Kept as pili-api wrote it: the very instant it compares with.
        conn.execute(
            "UPDATE catalog_field_clock SET changed_at = ?4
             WHERE entity = ?1 AND key = ?2 AND field = ?3",
            params![entity, key, field, at],
        )?;
    }
    Ok(())
}

/// Journal one pulled change with its verdict, applying it when it wins.
pub(crate) fn ingest(
    tx: &Connection,
    applier: &dyn Applier,
    change: &FeedChange,
    mode: Mode,
    report: &mut SyncReport,
) -> Result<()> {
    if change.change_id.is_empty() {
        report.remote_skipped += 1;
        return Ok(());
    }
    if mode == Mode::Feed && change.version.is_some() && !change.key.is_empty() {
        // In the feed: the key is linked (a manual link in the dashboard
        // is recorded there), its held changes go out again.
        crate::holds::release(tx, &change.entity, &change.key)?;
        if change.field == CREATE {
            for (e, k) in changes::created_keys(&change.entity, &change.key, &change.value) {
                crate::holds::release(tx, &e, &k)?;
            }
        }
    }
    if let Some(origin) = journalled(tx, &change.change_id)? {
        if origin == "pos" {
            own_instant(tx, &change.change_id, &change.changed_at)?;
        }
        report.remote_skipped += 1;
        return Ok(());
    }
    let Some(entity) = Entity::parse(&change.entity) else {
        // The journal only holds the four entities: logged, not kept.
        tracing::warn!(entity = %change.entity, change_id = %change.change_id,
            "catalog change of an unknown entity refused");
        report.remote_rejected += 1;
        return Ok(());
    };
    let verdict = judge(tx, applier, entity, change, mode, report)?;
    tx.execute(
        "INSERT INTO catalog_changes
            (change_id, origin, author, entity, key, field, value_json, changed_at)
         VALUES (?1, 'dashboard', ?2, ?3, ?4, ?5, ?6, ?7)",
        params![
            change.change_id,
            change.author,
            entity.as_str(),
            change.key,
            change.field,
            serde_json::to_string(&change.value)?,
            change.changed_at
        ],
    )?;
    tx.execute(
        "INSERT INTO catalog_change_state (change_id) VALUES (?1)",
        params![change.change_id],
    )?;
    // pili-api has it in its feed: it knows the key.
    if !change.key.is_empty() {
        changes::mark_known(tx, entity.as_str(), &change.key)?;
        if change.field == CREATE {
            for (e, k) in changes::created_keys(entity.as_str(), &change.key, &change.value) {
                changes::mark_known(tx, &e, &k)?;
            }
        }
    }
    settle(tx, entity, change, &verdict, mode, report)
}

fn settle(
    tx: &Connection,
    entity: Entity,
    change: &FeedChange,
    verdict: &Verdict,
    mode: Mode,
    report: &mut SyncReport,
) -> Result<()> {
    let (state, message) = match verdict {
        Verdict::Applied | Verdict::Same | Verdict::Known => ("applied", None),
        Verdict::Superseded(m) => ("superseded", Some(m.as_str())),
        Verdict::SameValue => ("superseded", Some(SAME_VALUE)),
        Verdict::Rejected(m) => ("invalid", Some(m.as_str())),
        Verdict::Held(m) => {
            tx.execute(
                "UPDATE catalog_change_state
                 SET attempts = attempts + 1, last_attempt_at = datetime('now'), message = ?2
                 WHERE change_id = ?1 AND state = 'pending'",
                params![change.change_id, m],
            )?;
            report.remote_held += 1;
            return Ok(());
        }
    };
    tx.execute(
        "UPDATE catalog_change_state
         SET state = ?2, remote_version = ?3, message = ?4, attempts = attempts + 1,
             last_attempt_at = datetime('now'), settled_at = datetime('now')
         WHERE change_id = ?1 AND state = 'pending'",
        params![change.change_id, state, change.version, message],
    )?;
    match verdict {
        Verdict::Applied | Verdict::Same => {
            if matches!(verdict, Verdict::Applied) {
                report.remote_applied += 1;
            } else {
                report.remote_same += 1;
            }
            if mode.sets_clock() {
                clock_applied(tx, entity, change)?;
            }
        }
        Verdict::Known | Verdict::SameValue => report.remote_same += 1,
        Verdict::Superseded(_) => report.remote_superseded += 1,
        _ => {
            tracing::warn!(change_id = %change.change_id, key = %change.key,
                field = %change.field, ?message, "catalog change refused locally");
            report.remote_rejected += 1;
        }
    }
    Ok(())
}

/// The clocks an applied change sets: its field, or for a `_create` every
/// field of the entities it made.
fn clock_applied(tx: &Connection, entity: Entity, change: &FeedChange) -> Result<()> {
    if change.field != CREATE {
        return changes::clock_remote(
            tx,
            entity,
            &change.key,
            &change.field,
            &change.changed_at,
            &change.change_id,
            &change.origin,
        );
    }
    for (e, k) in changes::created_keys(entity.as_str(), &change.key, &change.value) {
        let Some(e) = Entity::parse(&e) else { continue };
        let Some(id) = local_id(tx, e, &k)? else {
            continue;
        };
        let Some(snapshot) = changes::prepare(tx, e, id)? else {
            continue;
        };
        for field in snapshot.fields.keys() {
            changes::clock_remote(
                tx,
                e,
                &k,
                field,
                &change.changed_at,
                &change.change_id,
                &change.origin,
            )?;
        }
    }
    Ok(())
}

/// The row of `entity` holding `key`.
fn local_id(conn: &Connection, entity: Entity, key: &str) -> Result<Option<i64>> {
    Ok(conn
        .query_row(
            &format!("SELECT id FROM {} WHERE external_id = ?1", entity.table()),
            params![key],
            |r| r.get(0),
        )
        .optional()?)
}

/// Whether a change at `at` (by `origin`, id `change_id`) wins over the
/// field's clock: the later instant wins; on a tie the dashboard wins, and
/// between two changes of the same origin the greater `change_id` (in text
/// order), as on pili-api.
fn wins(
    conn: &Connection,
    entity: Entity,
    key: &str,
    field: &str,
    at: chrono::DateTime<chrono::FixedOffset>,
    origin: &str,
    change_id: &str,
) -> Result<bool> {
    let clock: Option<(String, String, String)> = conn
        .query_row(
            "SELECT changed_at, origin, change_id FROM catalog_field_clock
             WHERE entity = ?1 AND key = ?2 AND field = ?3",
            params![entity.as_str(), key, field],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    let Some((last, last_origin, last_id)) = clock else {
        return Ok(true);
    };
    let Ok(last) = chrono::DateTime::parse_from_rfc3339(&last) else {
        return Ok(true);
    };
    let origin = if origin == "pos" { "pos" } else { "dashboard" };
    Ok(at > last
        || (at == last
            && if origin == last_origin {
                change_id >= last_id.as_str()
            } else {
                origin == "dashboard"
            }))
}

/// Whether a pulled `_create` of (entity, key) is in the journal in `state`.
fn pulled_create(conn: &Connection, entity: &str, key: &str, state: &str) -> Result<bool> {
    Ok(conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM catalog_changes c
            JOIN catalog_change_state s ON s.change_id = c.change_id
            WHERE c.origin = 'dashboard' AND s.state = ?3
              AND c.entity = ?1 AND c.key = ?2 AND c.field = '_create')",
        params![entity, key, state],
        |r| r.get(0),
    )?)
}

/// The parent a held change waits for: a `_create`'s parent, or the
/// category a product moves into.
fn awaited_parent(entity: Entity, change: &FeedChange) -> Option<(&'static str, String)> {
    let (parent, field) = match (entity, change.field.as_str()) {
        (Entity::Item, CREATE) => ("category", "category_key"),
        (Entity::Group, CREATE) => ("item", "item_key"),
        (Entity::Option, CREATE) => ("group", "group_key"),
        (Entity::Item, "category_key") => {
            return change.value.as_str().map(|k| ("category", k.to_string()));
        }
        _ => return None,
    };
    change.value[field]
        .as_str()
        .map(|k| (parent, k.to_string()))
}

/// Why a held change is given up, if it is: its parent's `_create` was
/// refused (it can never come), or it was tried too often.
fn give_up(tx: &Connection, entity: Entity, change: &FeedChange) -> Result<Option<String>> {
    if let Some((parent, key)) = awaited_parent(entity, change)
        && let Some(parent_entity) = Entity::parse(parent)
        && local_id(tx, parent_entity, &key)?.is_none()
        && pulled_create(tx, parent, &key, "invalid")?
    {
        return Ok(Some(format!(
            "the _create of its parent {parent} {key} was refused"
        )));
    }
    let attempts: i64 = tx
        .query_row(
            "SELECT attempts FROM catalog_change_state WHERE change_id = ?1",
            params![change.change_id],
            |r| r.get(0),
        )
        .optional()?
        .unwrap_or(0);
    if attempts + 1 >= MAX_HELD_ATTEMPTS {
        return Ok(Some(format!("held for {MAX_HELD_ATTEMPTS} passes")));
    }
    Ok(None)
}

/// The verdict on one change, the local write done when it wins.
fn judge(
    tx: &Connection,
    applier: &dyn Applier,
    entity: Entity,
    change: &FeedChange,
    mode: Mode,
    report: &mut SyncReport,
) -> Result<Verdict> {
    if change.key.is_empty() {
        return Ok(Verdict::Rejected("a key expected".into()));
    }
    if change.key.starts_with("pili:") {
        return Ok(Verdict::Rejected("a system row of the POS".into()));
    }
    let Ok(at) = chrono::DateTime::parse_from_rfc3339(&change.changed_at) else {
        return Ok(Verdict::Rejected(format!(
            "changed_at is not RFC 3339: {}",
            change.changed_at
        )));
    };
    if change.field == CREATE {
        if change.value["key"].as_str() != Some(change.key.as_str()) {
            return Ok(Verdict::Rejected(
                "the _create value carries another key".into(),
            ));
        }
        if let Some(local) = changes::local_snapshot(tx, entity, &change.key)? {
            return known_create(tx, applier, entity, change, &local, mode, report);
        }
    } else if mode == Mode::Feed
        && !wins(
            tx,
            entity,
            &change.key,
            &change.field,
            at,
            &change.origin,
            &change.change_id,
        )?
    {
        // A change that loses but holds the value the POS already has (the
        // first sync's replay of a field, an older step of a field's
        // history) is no conflict: nothing to write, nothing to show.
        if changes::local_snapshot(tx, entity, &change.key)?
            .is_some_and(|local| local.fields.get(&change.field) == Some(&change.value))
        {
            return Ok(Verdict::SameValue);
        }
        return Ok(Verdict::Superseded(
            "a later local change of the field won".into(),
        ));
    }
    tx.execute_batch("SAVEPOINT remote_apply")?;
    let outcome = applier.apply(
        tx,
        &Remote {
            entity,
            key: &change.key,
            field: &change.field,
            value: &change.value,
            author: &change.author,
        },
    );
    let keep = matches!(outcome, Ok(Applied::Done | Applied::Same));
    if !keep {
        tx.execute_batch("ROLLBACK TO remote_apply")?;
    }
    tx.execute_batch("RELEASE remote_apply")?;
    let held = |reason: String| -> Result<Verdict> {
        Ok(match give_up(tx, entity, change)? {
            Some(why) => Verdict::Rejected(why),
            None => Verdict::Held(reason),
        })
    };
    match outcome? {
        Applied::Done => Ok(Verdict::Applied),
        Applied::Same => Ok(Verdict::Same),
        Applied::Hold(m) => held(m),
        Applied::Reject(m) => Ok(Verdict::Rejected(m)),
        Applied::Unknown => {
            if pulled_create(tx, entity.as_str(), &change.key, "pending")? {
                held(format!("waits for the _create of {}", change.key))
            } else {
                Ok(Verdict::Rejected(format!(
                    "unknown {} {}",
                    entity.as_str(),
                    change.key
                )))
            }
        }
    }
}

/// A `_create` of a key the POS already has: the first sync's replay of an
/// entity it created from the POS's export, or a creation that crossed one
/// of the POS's. Its fields are judged one by one like pulled changes of
/// their own (`<change_id>#<field>`, last write wins against the field's
/// clock), only those whose value differs from the local one; the
/// `_create` itself writes nothing and sets no clock.
fn known_create(
    tx: &Connection,
    applier: &dyn Applier,
    entity: Entity,
    change: &FeedChange,
    local: &changes::Snapshot,
    mode: Mode,
    report: &mut SyncReport,
) -> Result<Verdict> {
    let theirs = changes::create_fields(entity, &change.value);
    for (field, value) in &theirs {
        if local.fields.get(field) == Some(value) {
            continue;
        }
        let one = FeedChange {
            change_id: format!("{}#{field}", change.change_id),
            field: field.clone(),
            value: value.clone(),
            ..change.clone()
        };
        ingest(tx, applier, &one, mode, report)?;
    }
    Ok(Verdict::Known)
}

/// Try the held changes again, oldest first, until none moves.
fn retry_held(tx: &Connection, applier: &dyn Applier, report: &mut SyncReport) -> Result<()> {
    loop {
        let held: Vec<FeedChange> = {
            let mut stmt = tx.prepare(
                "SELECT c.change_id, c.author, c.entity, c.key, c.field, c.value_json,
                        c.changed_at, s.remote_version
                 FROM catalog_changes c JOIN catalog_change_state s ON s.change_id = c.change_id
                 WHERE c.origin = 'dashboard' AND s.state = 'pending' ORDER BY c.id",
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
                        r.get::<_, Option<i64>>(7)?,
                    ))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            rows.into_iter()
                .map(
                    |(change_id, author, entity, key, field, value, changed_at, version)| {
                        Ok(FeedChange {
                            change_id,
                            origin: "dashboard".into(),
                            author,
                            entity,
                            key,
                            field,
                            value: serde_json::from_str(&value)?,
                            changed_at,
                            origin_changed_at: None,
                            version,
                        })
                    },
                )
                .collect::<Result<_>>()?
        };
        let mut moved = false;
        for change in held {
            let Some(entity) = Entity::parse(&change.entity) else {
                continue;
            };
            let verdict = judge(tx, applier, entity, &change, Mode::Feed, report)?;
            if let Verdict::Held(m) = &verdict {
                // One more try counted.
                tx.execute(
                    "UPDATE catalog_change_state
                     SET attempts = attempts + 1, last_attempt_at = datetime('now'), message = ?2
                     WHERE change_id = ?1 AND state = 'pending'",
                    params![change.change_id, m],
                )?;
                continue;
            }
            moved = true;
            settle(tx, entity, &change, &verdict, Mode::Feed, report)?;
        }
        if !moved {
            return Ok(());
        }
    }
}

/// One entity of a snapshot: (entity, key, `_create` value, synced fields).
type SnapshotEntity = (Entity, String, Value, Vec<(String, Value)>);

fn name_fields(names: &pos_catalog::Names, out: &mut Vec<(String, Value)>) {
    for (lang, name) in names {
        out.push((format!("names.{lang}"), json!(name)));
    }
}

/// The entities of a neutral catalog, parents first, with the fields the
/// journal compares (the names it holds, never a missing language).
fn entities_of(catalog: &pos_catalog::Catalog) -> Result<Vec<SnapshotEntity>> {
    let mut out = Vec::new();
    for category in &catalog.categories {
        let mut fields = Vec::new();
        name_fields(&category.names, &mut fields);
        out.push((
            Entity::Category,
            category.key.clone(),
            serde_json::to_value(category)?,
            fields,
        ));
    }
    let mut groups = Vec::new();
    let mut options = Vec::new();
    for item in &catalog.items {
        let mut fields = Vec::new();
        name_fields(&item.names, &mut fields);
        fields.extend([
            ("price_cents".to_string(), json!(item.price_cents)),
            (
                "vat_eat_in".to_string(),
                serde_json::to_value(item.vat_eat_in)?,
            ),
            (
                "vat_takeaway".to_string(),
                serde_json::to_value(item.vat_takeaway)?,
            ),
            ("category_key".to_string(), json!(item.category_key)),
            ("on_pos".to_string(), json!(item.on_pos)),
            ("code".to_string(), json!(item.code)),
            (
                "allergens".to_string(),
                serde_json::to_value(&item.allergens)?,
            ),
            ("kitchen".to_string(), json!(item.kitchen)),
            ("open_price".to_string(), json!(item.open_price)),
            ("sold_by_weight".to_string(), json!(item.sold_by_weight)),
        ]);
        out.push((
            Entity::Item,
            item.key.clone(),
            serde_json::to_value(item)?,
            fields,
        ));
        for group in &item.groups {
            let mut fields = Vec::new();
            name_fields(&group.names, &mut fields);
            fields.extend([
                ("item_key".to_string(), json!(item.key)),
                ("min".to_string(), json!(group.min)),
                ("max".to_string(), json!(group.max)),
            ]);
            let mut whole = serde_json::to_value(group)?;
            whole["item_key"] = json!(item.key);
            groups.push((Entity::Group, group.key.clone(), whole, fields));
            for option in &group.options {
                let mut fields = Vec::new();
                name_fields(&option.names, &mut fields);
                fields.extend([
                    ("group_key".to_string(), json!(group.key)),
                    ("price_cents".to_string(), json!(option.price_cents)),
                    (
                        "allergens".to_string(),
                        serde_json::to_value(&option.allergens)?,
                    ),
                ]);
                let mut whole = serde_json::to_value(option)?;
                whole["group_key"] = json!(group.key);
                options.push((Entity::Option, option.key.clone(), whole, fields));
            }
        }
    }
    out.extend(groups);
    out.extend(options);
    Ok(out)
}

/// `GET /catalog` gives every entity its `sort_order` and `active` (a
/// retired one is listed with `active: false`), beside the neutral shape:
/// both become fields of the merge and members of a `_create` of an
/// entity only pili-api holds. An entity without them keeps the local
/// values.
fn with_order_and_state(entities: &mut [SnapshotEntity], raw: &Value) {
    let mut extra = std::collections::HashMap::new();
    let mut put = |entity: Entity, v: &Value| {
        if let Some(key) = v["key"].as_str() {
            extra.insert(
                (entity, key.to_string()),
                (v["sort_order"].clone(), v["active"].clone()),
            );
        }
    };
    for category in raw["categories"].as_array().into_iter().flatten() {
        put(Entity::Category, category);
    }
    for item in raw["items"].as_array().into_iter().flatten() {
        put(Entity::Item, item);
        for group in item["groups"].as_array().into_iter().flatten() {
            put(Entity::Group, group);
            for option in group["options"].as_array().into_iter().flatten() {
                put(Entity::Option, option);
            }
        }
    }
    for (entity, key, whole, fields) in entities.iter_mut() {
        let Some((sort_order, active)) = extra.get(&(*entity, key.clone())) else {
            continue;
        };
        for (field, value) in [("sort_order", sort_order), ("active", active)] {
            if value.is_null() {
                continue;
            }
            fields.push((field.to_string(), value.clone()));
            whole[field] = value.clone();
        }
    }
}

/// The parent key a local row hangs from, as the snapshot names it
/// (`item_key` of a group, `group_key` of an option).
fn local_parent(conn: &Connection, entity: Entity, id: i64) -> Result<Option<String>> {
    let sql = match entity {
        Entity::Group => {
            "SELECT m.external_id FROM modifier_groups g JOIN menu_items m ON m.id = g.menu_item_id
             WHERE g.id = ?1"
        }
        Entity::Option => {
            "SELECT g.external_id FROM modifiers o JOIN modifier_groups g ON g.id = o.group_id
             WHERE o.id = ?1"
        }
        _ => return Ok(None),
    };
    Ok(conn
        .query_row(sql, params![id], |r| r.get::<_, Option<String>>(0))
        .optional()?
        .flatten())
}

/// The POS's own clock of a field (origin `pos`): (`changed_at`, `change_id`).
/// A clock a pulled change set is not a local edit.
fn pos_clock(
    conn: &Connection,
    entity: Entity,
    key: &str,
    field: &str,
) -> Result<Option<(String, String)>> {
    Ok(conn
        .query_row(
            "SELECT changed_at, change_id FROM catalog_field_clock
             WHERE entity = ?1 AND key = ?2 AND field = ?3 AND origin = 'pos'",
            params![entity.as_str(), key, field],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?)
}

/// The local clock of a field, whoever set it: (`changed_at`, `change_id`).
fn any_clock(
    conn: &Connection,
    entity: Entity,
    key: &str,
    field: &str,
) -> Result<Option<(String, String)>> {
    Ok(conn
        .query_row(
            "SELECT changed_at, change_id FROM catalog_field_clock
             WHERE entity = ?1 AND key = ?2 AND field = ?3",
            params![entity.as_str(), key, field],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?)
}

/// Whether a POS change of the field still waits to be sent.
fn pending_local(conn: &Connection, entity: Entity, key: &str, field: &str) -> Result<bool> {
    Ok(conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM catalog_changes c
            JOIN catalog_change_state s ON s.change_id = c.change_id
            WHERE s.state = 'pending' AND c.origin = 'pos'
              AND c.entity = ?1 AND c.key = ?2 AND c.field = ?3)",
        params![entity.as_str(), key, field],
        |r| r.get(0),
    )?)
}

/// Whether the local value of a field wins over the snapshot's: the POS
/// changed it itself (a clock of origin `pos`), later than pili-api's
/// instant for it when the snapshot gives one (a tie goes to pili-api);
/// without an instant, when that change has not gone out yet (the pending
/// changes were pushed before the snapshot was read, so what went out is
/// in it).
///
/// After a feed reset that followed a restore of pili-api (`restore`, step
/// 6b Q5) any local clock counts, whoever wrote it (a dashboard value the
/// POS received after the backup is newer than the restored one), and a
/// field the snapshot has no clock for is the local one.
fn local_wins(
    conn: &Connection,
    entity: Entity,
    key: &str,
    field: &str,
    remote_at: Option<&str>,
    promotion: crate::changes::Promotion,
) -> Result<Option<String>> {
    let restore = promotion == crate::changes::Promotion::Restore;
    let clock = if restore {
        any_clock(conn, entity, key, field)?
    } else {
        pos_clock(conn, entity, key, field)?
    };
    let Some((local_at, _)) = clock else {
        return Ok(None);
    };
    if restore {
        let wins = match remote_at.and_then(|r| chrono::DateTime::parse_from_rfc3339(r).ok()) {
            Some(remote) => {
                chrono::DateTime::parse_from_rfc3339(&local_at).is_ok_and(|local| local > remote)
            }
            None => true,
        };
        return Ok(wins.then_some(local_at));
    }
    let wins = match remote_at.and_then(|r| chrono::DateTime::parse_from_rfc3339(r).ok()) {
        Some(remote) => {
            chrono::DateTime::parse_from_rfc3339(&local_at).is_ok_and(|local| local > remote)
        }
        None => pending_local(conn, entity, key, field)?,
    };
    Ok(wins.then_some(local_at))
}

/// Merge pili-api's catalog (`GET /catalog`, baseline `pending_pull`) into
/// the local menu, then finish the baseline at its `changes_version`. The
/// POS's pending changes were pushed before the snapshot was read.
///
/// Field by field, pili-api's value is the truth unless the local value
/// wins ([`local_wins`]); a local value that wins is pushed (a pending
/// change at its clock's instant, journalled now if none waits). A
/// language the snapshot does not name is left as it is. An entity only
/// pili-api holds is created locally; an active local row pili-api does
/// not hold is pushed as a `_create`, parents first; every key of the
/// snapshot is known to pili-api.
///
/// One short transaction per entity, the baseline flip last. The changes
/// the merge journals have ids made of the snapshot's `changes_version`,
/// the entity, the key and the field, so a merge resumed after a crash
/// skips what it already did.
pub fn apply_snapshot(
    db: &Mutex<Connection>,
    applier: &dyn Applier,
    snapshot: &CatalogSnapshot,
    report: &mut SyncReport,
) -> Result<()> {
    let catalog: pos_catalog::Catalog = serde_json::from_value(snapshot.catalog.clone())
        .map_err(|e| ApiError::Catalog(format!("snapshot of pili-api unreadable: {e}")))?;
    let (epoch, restore): (i64, bool) = lock(db).query_row(
        "SELECT reset_epoch, restoring <> 0 FROM catalog_sync_cursor WHERE id = 1",
        [],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    let merge = Merge {
        applier,
        snapshot,
        epoch,
        restore,
        cv: snapshot.changes_version.unwrap_or(0),
        now: changes::now(),
    };
    keys::assign_all(&lock(db))?;
    let mut remote_keys = BTreeSet::new();
    let mut entities = entities_of(&catalog)?;
    with_order_and_state(&mut entities, &snapshot.catalog);
    for one in &entities {
        remote_keys.insert((one.0, one.1.clone()));
        let mut conn = lock(db);
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        merge.entity(&tx, one, report)?;
        tx.commit()?;
    }
    let mut conn = lock(db);
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let local = crate::catalog::read(&tx, crate::catalog::SoldOut::Left)?;
    let local_only: Vec<(Entity, String)> = crate::catalog::keys_of(&local)
        .into_iter()
        .filter(|k| !remote_keys.contains(k))
        .collect();
    report.snapshot_pushed_creates += if restore {
        changes::promote_keys_restored(&tx, &local_only, SNAPSHOT_AUTHOR)?
    } else {
        changes::promote_keys(&tx, &local_only, SNAPSHOT_AUTHOR)?
    };
    if let Some(keys) = &snapshot.pending_keys {
        crate::holds::replace(&tx, keys)?;
    }
    retry_held(&tx, applier, report)?;
    tx.commit()?;
    // The baseline flip, last.
    conn.execute(
        "UPDATE catalog_sync_cursor
         SET baseline = 'done', baseline_at = datetime('now'),
             changes_version = COALESCE(?1, 0), restoring = 0,
             failures = 0, next_attempt_at = NULL, last_error = NULL, last_error_code = NULL
         WHERE id = 1",
        params![snapshot.changes_version],
    )?;
    crate::catalog_sync::forget_sent(&conn)?;
    report.snapshot_applied = true;
    Ok(())
}

/// One merge of a snapshot ([`apply_snapshot`]).
struct Merge<'a> {
    applier: &'a dyn Applier,
    snapshot: &'a CatalogSnapshot,
    /// The feed resets so far, in the ids of the changes it journals: a
    /// merge after another reset, at the same `changes_version`, is a new
    /// merge.
    epoch: i64,
    /// The snapshot's `changes_version`, in the ids of the changes it journals.
    cv: i64,
    /// The merge follows a feed reset (pili-api restored from a backup):
    /// every newer local field goes back, whoever wrote it.
    restore: bool,
    /// The instant of a journalled field the snapshot gives none for.
    now: String,
}

impl Merge<'_> {
    fn promotion(&self) -> crate::changes::Promotion {
        if self.restore {
            crate::changes::Promotion::Restore
        } else {
            crate::changes::Promotion::Ordinary
        }
    }

    /// A field of the snapshot as a pulled change, its id fixed by the snapshot.
    fn change(
        &self,
        entity: Entity,
        key: &str,
        field: &str,
        value: &Value,
        at: Option<&str>,
    ) -> FeedChange {
        FeedChange {
            change_id: format!(
                "snapshot:{}:{}:{}:{key}:{field}",
                self.epoch,
                self.cv,
                entity.as_str()
            ),
            origin: "dashboard".into(),
            author: SNAPSHOT_AUTHOR.into(),
            entity: entity.as_str().into(),
            key: key.into(),
            field: field.into(),
            value: value.clone(),
            changed_at: at.map_or_else(|| self.now.clone(), str::to_string),
            origin_changed_at: None,
            version: None,
        }
    }

    /// Merge one entity of the snapshot, in the caller's transaction.
    fn entity(
        &self,
        tx: &Connection,
        (entity, key, whole, fields): &SnapshotEntity,
        report: &mut SyncReport,
    ) -> Result<()> {
        let (entity, key) = (*entity, key.as_str());
        changes::mark_known(tx, entity.as_str(), key)?;
        let Some(id) = local_id(tx, entity, key)? else {
            let create = self.change(entity, key, CREATE, whole, None);
            ingest(tx, self.applier, &create, Mode::Snapshot(false), report)?;
            // pili-api's instants, when it gave them, are the clocks of what was made.
            for (field, _) in fields {
                if let Some(at) = self.snapshot.clock(entity.as_str(), key, field) {
                    changes::clock_remote(
                        tx,
                        entity,
                        key,
                        field,
                        at,
                        &create.change_id,
                        "dashboard",
                    )?;
                }
            }
            return Ok(());
        };
        let Some(local) = changes::prepare(tx, entity, id)? else {
            // A system row: never synced.
            return Ok(());
        };
        let parent = local_parent(tx, entity, id)?;
        for (field, value) in fields {
            if matches!(field.as_str(), "item_key" | "group_key") {
                if parent.as_deref() != value.as_str() {
                    // Moved to another parent: refused, journalled.
                    let moved = self.change(entity, key, field, value, None);
                    ingest(tx, self.applier, &moved, Mode::Snapshot(false), report)?;
                }
                continue;
            }
            let mine = local.fields.get(field).unwrap_or(&Value::Null);
            if mine == value {
                continue;
            }
            let remote_at = self.snapshot.clock(entity.as_str(), key, field);
            if let Some(local_at) = local_wins(tx, entity, key, field, remote_at, self.promotion())?
            {
                let author = if self.restore {
                    changes::restored_field_author(tx, entity, key, field, SNAPSHOT_AUTHOR)?
                } else {
                    SNAPSHOT_AUTHOR.to_string()
                };
                changes::ensure_pushed(tx, entity, key, field, mine, &author, &local_at)?;
                report.snapshot_kept_local += 1;
            } else {
                let theirs = self.change(entity, key, field, value, remote_at);
                let mode = Mode::Snapshot(remote_at.is_some());
                ingest(tx, self.applier, &theirs, mode, report)?;
            }
        }
        Ok(())
    }
}

/// `GET /catalog` for the snapshot step: `Ok(None)` when the pass stops
/// (no catalog any more, the token refused, a failure: recorded).
async fn read_snapshot(
    db: &Arc<Mutex<Connection>>,
    client: &Client,
    report: &mut SyncReport,
) -> Result<Option<CatalogSnapshot>> {
    match client.get_json::<Option<CatalogSnapshot>>("/catalog").await {
        Ok(snap) => Ok(Some(snap.unwrap_or_default())),
        Err(ApiError::Api { status: 404, body }) if body.contains("no_catalog") => {
            // pili-api has no catalog any more: the next pass sends ours,
            // a first sync again, not the merge of a restore.
            lock(db).execute(
                "UPDATE catalog_sync_cursor SET baseline = 'none', restoring = 0 WHERE id = 1",
                [],
            )?;
            Ok(None)
        }
        Err(ApiError::Unauthorized) => {
            sync_state::set_auth_error(&lock(db))?;
            report.unauthorized = true;
            Ok(None)
        }
        Err(e) => {
            crate::catalog_sync::hold(
                &lock(db),
                crate::catalog_sync::ErrorKind::of(&e),
                &format!("catalog snapshot: {e}"),
            )?;
            Ok(None)
        }
    }
}

/// The snapshot step of a pass (`pending_pull`). `Ok(true)` when the
/// baseline is now done.
///
/// 1. `GET /catalog`: the keys it holds are the ones pili-api knows (the
///    known keys are rebuilt from it), so the push sends the others, and
///    only them, as `_create`s.
/// 2. The POS's pending changes are pushed (each one judged by pili-api,
///    last write wins; a lost one brings the winning value back).
/// 3. `GET /catalog` again when something went out: the truth after the
///    push.
/// 4. The merge ([`apply_snapshot`]).
pub async fn snapshot(
    db: &Arc<Mutex<Connection>>,
    client: &Client,
    applier: &SharedApplier,
    report: &mut SyncReport,
) -> Result<bool> {
    let Some(first) = read_snapshot(db, client, report).await? else {
        return Ok(false);
    };
    let catalog: pos_catalog::Catalog = match serde_json::from_value(first.catalog.clone()) {
        Ok(c) => c,
        Err(e) => {
            crate::catalog_sync::hold(
                &lock(db),
                crate::catalog_sync::ErrorKind::Failed,
                &format!("catalog snapshot: snapshot of pili-api unreadable: {e}"),
            )?;
            return Ok(false);
        }
    };
    {
        // The keys pili-api knows are exactly the snapshot's: after a reset
        // (pili-api restored from a backup) a local row made after that
        // backup is unknown there again, and goes as a `_create`.
        let mut conn = lock(db);
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        changes::rebuild_known(&tx, &crate::catalog::keys_of(&catalog))?;
        tx.commit()?;
    }
    let pending = crate::catalog_sync::pending_count(&lock(db))?;
    let snap = if pending > 0 {
        let batches = report.batches;
        crate::catalog_sync::push(db, client, Some(applier), report).await?;
        if report.unauthorized || !cursor(&lock(db))?.due {
            // Refused token, or the push is held: the merge waits.
            return Ok(false);
        }
        if report.batches == batches {
            first
        } else {
            match read_snapshot(db, client, report).await? {
                Some(snap) => snap,
                None => return Ok(false),
            }
        }
    } else {
        first
    };
    if let Err(e) = apply_snapshot(db, applier.as_ref(), &snap, report) {
        crate::catalog_sync::hold(
            &lock(db),
            crate::catalog_sync::ErrorKind::Failed,
            &format!("catalog snapshot: {e}"),
        )?;
        return Ok(false);
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use pos_db::schema::run_migrations;

    /// Takes every change, counts nothing.
    struct Yes;

    impl Applier for Yes {
        fn apply(&self, _tx: &Connection, _change: &Remote<'_>) -> Result<Applied> {
            Ok(Applied::Done)
        }
        fn menu_changed(&self, _conn: &Connection, _applied: usize) {}
    }

    fn change(id: &str, origin: &str, at: &str) -> FeedChange {
        FeedChange {
            change_id: id.into(),
            origin: origin.into(),
            author: "M".into(),
            entity: "item".into(),
            key: "pos-i1".into(),
            field: "price_cents".into(),
            value: json!(1),
            changed_at: at.into(),
            origin_changed_at: None,
            version: Some(1),
        }
    }

    fn state(c: &Connection, id: &str) -> String {
        c.query_row(
            "SELECT state FROM catalog_change_state WHERE change_id = ?1",
            params![id],
            |r| r.get(0),
        )
        .unwrap()
    }

    #[test]
    fn last_write_wins_a_tie_goes_to_the_dashboard_and_a_repeat_is_skipped() {
        let c = Connection::open_in_memory().unwrap();
        run_migrations(&c).unwrap();
        c.execute(
            "INSERT INTO catalog_field_clock (entity, key, field, changed_at, change_id, origin)
             VALUES ('item', 'pos-i1', 'price_cents', '2026-12-12T18:00:00.000+01:00', 'l', 'pos')",
            [],
        )
        .unwrap();
        let mut report = SyncReport::default();
        // Older: loses. Same instant from the dashboard: wins. A repeat: skipped.
        ingest(
            &c,
            &Yes,
            &change("old", "dashboard", "2026-12-12T16:59:59Z"),
            Mode::Feed,
            &mut report,
        )
        .unwrap();
        ingest(
            &c,
            &Yes,
            &change("tie", "dashboard", "2026-12-12T17:00:00Z"),
            Mode::Feed,
            &mut report,
        )
        .unwrap();
        ingest(
            &c,
            &Yes,
            &change("tie", "dashboard", "2026-12-12T17:00:00Z"),
            Mode::Feed,
            &mut report,
        )
        .unwrap();
        assert_eq!(state(&c, "old"), "superseded");
        assert_eq!(state(&c, "tie"), "applied");
        assert_eq!(
            (
                report.remote_superseded,
                report.remote_applied,
                report.remote_skipped
            ),
            (1, 1, 1)
        );
        let (clock, origin): (String, String) = c
            .query_row(
                "SELECT change_id, origin FROM catalog_field_clock WHERE key = 'pos-i1'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!((clock.as_str(), origin.as_str()), ("tie", "dashboard"));
        // A POS-origin change at the same instant as a dashboard clock loses.
        ingest(
            &c,
            &Yes,
            &change("pos", "pos", "2026-12-12T17:00:00Z"),
            Mode::Feed,
            &mut report,
        )
        .unwrap();
        assert_eq!(state(&c, "pos"), "superseded");
        // Pulled changes are never pushed.
        assert_eq!(crate::catalog_sync::pending_count(&c).unwrap(), 0);
    }

    #[test]
    fn the_local_value_wins_only_by_a_later_pos_clock() {
        let c = Connection::open_in_memory().unwrap();
        run_migrations(&c).unwrap();
        let t1 = "2026-12-12T18:00:00.000+01:00";
        c.execute(
            "INSERT INTO catalog_field_clock (entity, key, field, changed_at, change_id, origin)
             VALUES ('item', 'a', 'price_cents', ?1, 'mine', 'pos'),
                    ('item', 'b', 'price_cents', ?1, 'pulled', 'dashboard')",
            params![t1],
        )
        .unwrap();
        let wins = |key: &str, remote: Option<&str>| {
            local_wins(
                &c,
                Entity::Item,
                key,
                "price_cents",
                remote,
                crate::changes::Promotion::Ordinary,
            )
            .unwrap()
        };
        // With pili-api's instant: the later one wins, a tie goes to pili-api.
        assert_eq!(
            wins("a", Some("2026-12-12T16:59:59Z")),
            Some(t1.to_string())
        );
        assert_eq!(wins("a", Some("2026-12-12T17:00:00Z")), None);
        assert_eq!(wins("a", Some("2026-12-12T17:00:01Z")), None);
        // A clock a pulled change set is not a local edit (case b).
        assert_eq!(wins("b", Some("2026-12-12T16:00:00Z")), None);
        assert_eq!(wins("b", None), None);
        // No instant: only a local change that has not gone out yet wins.
        assert_eq!(wins("a", None), None);
        c.execute(
            "INSERT INTO catalog_changes
                (change_id, origin, author, entity, key, field, value_json, changed_at)
             VALUES ('mine', 'pos', 'M', 'item', 'a', 'price_cents', '1', ?1)",
            params![t1],
        )
        .unwrap();
        c.execute(
            "INSERT INTO catalog_change_state (change_id) VALUES ('mine')",
            [],
        )
        .unwrap();
        assert_eq!(wins("a", None), Some(t1.to_string()));
    }

    #[test]
    fn an_own_change_back_from_the_feed_takes_its_effective_instant() {
        let c = Connection::open_in_memory().unwrap();
        run_migrations(&c).unwrap();
        let ahead = "2026-12-12T18:30:00.000+01:00";
        c.execute_batch(&format!(
            "INSERT INTO catalog_changes
                (change_id, origin, author, entity, key, field, value_json, changed_at)
             VALUES ('own', 'pos', 'M', 'item', 'pos-i1', 'price_cents', '1', '{ahead}');
             INSERT INTO catalog_change_state (change_id) VALUES ('own');
             INSERT INTO catalog_field_clock (entity, key, field, changed_at, change_id, origin)
             VALUES ('item', 'pos-i1', 'price_cents', '{ahead}', 'own', 'pos'),
                    ('item', 'pos-i1', 'names.fr', '{ahead}', 'later', 'pos');"
        ))
        .unwrap();
        let mut report = SyncReport::default();
        let mut fed = change("own", "pos", "2026-12-12T17:00:00.000Z");
        fed.origin_changed_at = Some(ahead.into());
        ingest(&c, &Yes, &fed, Mode::Feed, &mut report).unwrap();
        assert_eq!(report.remote_skipped, 1);
        let clock = |field: &str| -> String {
            c.query_row(
                "SELECT changed_at FROM catalog_field_clock WHERE field = ?1",
                params![field],
                |r| r.get(0),
            )
            .unwrap()
        };
        assert_eq!(clock("price_cents"), "2026-12-12T17:00:00.000Z");
        // A clock a later change holds is left alone.
        assert_eq!(clock("names.fr"), ahead);
    }
}
