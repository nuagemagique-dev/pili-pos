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
//!   (`catalog_field_clock`); on a tie the dashboard wins. A losing change
//!   is journalled `superseded` and not applied.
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
}

pub type SharedApplier = Arc<dyn Applier>;

/// What the status panel will show of the pull.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PullHealth {
    pub last_pull_at: Option<String>,
    pub pull_error: Option<String>,
    /// Pulled changes waiting for their parent.
    pub held: i64,
    /// Pulled changes the POS refused.
    pub rejected: i64,
}

pub fn health(conn: &Connection) -> Result<PullHealth> {
    let (last_pull_at, pull_error) = conn.query_row(
        "SELECT last_pull_at, pull_error FROM catalog_sync_cursor WHERE id = 1",
        [],
        |r| Ok((r.get(0)?, r.get(1)?)),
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
        held: count("pending")?,
        rejected: count("invalid")?,
    })
}

/// Whether an applied change sets the clocks of what it wrote.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Clocks {
    /// A change of the feed: its `changed_at`.
    Set,
    /// A field of the snapshot: no instant, no clock.
    Leave,
}

/// The local verdict on one change.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Verdict {
    Applied,
    Superseded(String),
    Rejected(String),
    Held(String),
}

/// Pull every page after the cursor and apply it. The baseline is done
/// (the cursor is set). A failure of the feed is recorded for the status
/// panel; the push keeps its own backoff.
pub async fn pull(
    db: &Arc<Mutex<Connection>>,
    client: &Client,
    applier: &SharedApplier,
    report: &mut SyncReport,
) -> Result<()> {
    let applied_before = report.remote_applied;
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
                    "UPDATE catalog_sync_cursor SET pull_error = ?1 WHERE id = 1",
                    params![e.to_string()],
                )?;
                tracing::warn!(error = %e, "catalog feed not read");
                report.pull_failed = true;
                break;
            }
        };
        report.pulled_pages += 1;
        let mut last = after;
        {
            let mut conn = lock(db);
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
                let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
                ingest(&tx, applier.as_ref(), &change, Clocks::Set, report)?;
                tx.commit()?;
            }
            let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
            retry_held(&tx, applier.as_ref(), report)?;
            let next = page.next.unwrap_or(last).max(after);
            tx.execute(
                "UPDATE catalog_sync_cursor
                 SET changes_version = max(COALESCE(changes_version, 0), ?1),
                     last_pull_at = datetime('now'), pull_error = NULL
                 WHERE id = 1",
                params![next],
            )?;
            tx.commit()?;
        }
        if !page.more || page.changes.is_empty() {
            break;
        }
    }
    let newly = report.remote_applied - applied_before;
    if newly > 0 {
        applier.menu_changed(&lock(db), newly);
    }
    Ok(())
}

/// Whether `change_id` is in the journal already.
fn journalled(conn: &Connection, change_id: &str) -> Result<bool> {
    Ok(conn
        .query_row(
            "SELECT 1 FROM catalog_changes WHERE change_id = ?1",
            params![change_id],
            |_| Ok(()),
        )
        .optional()?
        .is_some())
}

/// Journal one pulled change with its verdict, applying it when it wins.
/// `clocks`: whether an applied change sets the clocks of what it wrote
/// (the snapshot's fields have no instant and set none).
fn ingest(
    tx: &Connection,
    applier: &dyn Applier,
    change: &FeedChange,
    clocks: Clocks,
    report: &mut SyncReport,
) -> Result<()> {
    if change.change_id.is_empty() || journalled(tx, &change.change_id)? {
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
    let verdict = judge(tx, applier, entity, change)?;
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
    settle(tx, entity, change, &verdict, clocks, report)
}

fn settle(
    tx: &Connection,
    entity: Entity,
    change: &FeedChange,
    verdict: &Verdict,
    clocks: Clocks,
    report: &mut SyncReport,
) -> Result<()> {
    let (state, message) = match verdict {
        Verdict::Applied => ("applied", None),
        Verdict::Superseded(m) => ("superseded", Some(m.as_str())),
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
        Verdict::Applied => {
            report.remote_applied += 1;
            if clocks == Clocks::Set {
                clock_applied(tx, entity, change)?;
            }
        }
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

/// Whether a change at `at` (by `origin`) wins over the field's clock.
fn wins(
    conn: &Connection,
    entity: Entity,
    key: &str,
    field: &str,
    at: chrono::DateTime<chrono::FixedOffset>,
    origin: &str,
) -> Result<bool> {
    let clock: Option<(String, String)> = conn
        .query_row(
            "SELECT changed_at, origin FROM catalog_field_clock
             WHERE entity = ?1 AND key = ?2 AND field = ?3",
            params![entity.as_str(), key, field],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let Some((last, last_origin)) = clock else {
        return Ok(true);
    };
    let Ok(last) = chrono::DateTime::parse_from_rfc3339(&last) else {
        return Ok(true);
    };
    Ok(at > last || (at == last && (origin != "pos" || last_origin != "dashboard")))
}

/// Whether a `_create` of (entity, key) is held in the journal.
fn create_held(conn: &Connection, entity: Entity, key: &str) -> Result<bool> {
    Ok(conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM catalog_changes c
            JOIN catalog_change_state s ON s.change_id = c.change_id
            WHERE c.origin = 'dashboard' AND s.state = 'pending'
              AND c.entity = ?1 AND c.key = ?2 AND c.field = '_create')",
        params![entity.as_str(), key],
        |r| r.get(0),
    )?)
}

/// The verdict on one change, the local write done when it wins.
fn judge(
    tx: &Connection,
    applier: &dyn Applier,
    entity: Entity,
    change: &FeedChange,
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
        if local_id(tx, entity, &change.key)?.is_some() {
            return Ok(Verdict::Superseded("the entity is already here".into()));
        }
    } else if !wins(tx, entity, &change.key, &change.field, at, &change.origin)? {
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
    Ok(match outcome? {
        Applied::Done | Applied::Same => Verdict::Applied,
        Applied::Hold(m) => Verdict::Held(m),
        Applied::Reject(m) => Verdict::Rejected(m),
        Applied::Unknown => {
            if create_held(tx, entity, &change.key)? {
                Verdict::Held(format!("waits for the _create of {}", change.key))
            } else {
                Verdict::Rejected(format!("unknown {} {}", entity.as_str(), change.key))
            }
        }
    })
}

/// Try the held changes again, oldest first, until none moves.
fn retry_held(tx: &Connection, applier: &dyn Applier, report: &mut SyncReport) -> Result<()> {
    loop {
        let held: Vec<(FeedChange, Option<i64>)> = {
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
                    |(change_id, author, entity, key, field, value, changed_at, v)| {
                        Ok((
                            FeedChange {
                                change_id,
                                origin: "dashboard".into(),
                                author,
                                entity,
                                key,
                                field,
                                value: serde_json::from_str(&value)?,
                                changed_at,
                                origin_changed_at: None,
                                version: v,
                            },
                            v,
                        ))
                    },
                )
                .collect::<Result<_>>()?
        };
        let mut moved = false;
        for (change, _) in held {
            let Some(entity) = Entity::parse(&change.entity) else {
                continue;
            };
            let verdict = judge(tx, applier, entity, &change)?;
            if matches!(verdict, Verdict::Held(_)) {
                continue;
            }
            moved = true;
            settle(tx, entity, &change, &verdict, Clocks::Set, report)?;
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

/// Merge pili-api's catalog (`GET /catalog`, baseline `pending_pull`) into
/// the local menu, then finish the baseline at its `changes_version`.
///
/// The snapshot carries no instant per field, so each of its fields counts
/// as older than every local change:
/// - an entity both sides hold (same key): a field the POS changed since
///   the journal began (it has a clock) keeps its local value, which is
///   pushed (a pending change, journalled now if none waits); a field the
///   POS never changed takes pili-api's value (journalled as a pulled
///   change, applied through the engine, no clock set); a language the
///   snapshot does not name is left as it is;
/// - an entity only pili-api holds is created locally (like a `_create`);
/// - an active local row pili-api does not hold (what the whole catalog
///   would send) is pushed as a `_create`, parents first;
/// - every key of the snapshot is known to pili-api.
///
/// One transaction: a failure leaves the baseline `pending_pull`.
pub fn apply_snapshot(
    conn: &mut Connection,
    applier: &dyn Applier,
    snapshot: &CatalogSnapshot,
    report: &mut SyncReport,
) -> Result<()> {
    let catalog: pos_catalog::Catalog = serde_json::from_value(snapshot.catalog.clone())
        .map_err(|e| ApiError::Catalog(format!("snapshot of pili-api unreadable: {e}")))?;
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    keys::assign_all(&tx)?;
    let at = changes::now();
    let synthetic = |entity: Entity, key: &str, field: &str, value: &Value| FeedChange {
        change_id: format!("snapshot:{}", uuid::Uuid::new_v4()),
        origin: "dashboard".into(),
        author: SNAPSHOT_AUTHOR.into(),
        entity: entity.as_str().into(),
        key: key.into(),
        field: field.into(),
        value: value.clone(),
        changed_at: at.clone(),
        origin_changed_at: None,
        version: None,
    };
    let entities = entities_of(&catalog)?;
    let mut remote_keys = BTreeSet::new();
    for (entity, key, whole, fields) in &entities {
        remote_keys.insert((*entity, key.clone()));
        let Some(id) = local_id(&tx, *entity, key)? else {
            ingest(
                &tx,
                applier,
                &synthetic(*entity, key, CREATE, whole),
                Clocks::Leave,
                report,
            )?;
            continue;
        };
        let Some(local) = changes::prepare(&tx, *entity, id)? else {
            // A system row: never synced.
            continue;
        };
        let parent = local_parent(&tx, *entity, id)?;
        for (field, value) in fields {
            if matches!(field.as_str(), "item_key" | "group_key") {
                if parent.as_deref() != value.as_str() {
                    // Moved to another parent: refused, journalled.
                    ingest(
                        &tx,
                        applier,
                        &synthetic(*entity, key, field, value),
                        Clocks::Leave,
                        report,
                    )?;
                }
                continue;
            }
            let mine = local.fields.get(field).unwrap_or(&Value::Null);
            if mine == value {
                continue;
            }
            let clocked: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM catalog_field_clock
                    WHERE entity = ?1 AND key = ?2 AND field = ?3)",
                params![entity.as_str(), key, field],
                |r| r.get(0),
            )?;
            if clocked {
                changes::ensure_pushed(&tx, *entity, key, field, mine, SNAPSHOT_AUTHOR)?;
                report.snapshot_kept_local += 1;
            } else {
                ingest(
                    &tx,
                    applier,
                    &synthetic(*entity, key, field, value),
                    Clocks::Leave,
                    report,
                )?;
            }
        }
    }
    for (entity, key) in &remote_keys {
        changes::mark_known(&tx, entity.as_str(), key)?;
    }
    let local = crate::catalog::read(&tx, crate::catalog::SoldOut::Left)?;
    let local_only: Vec<(Entity, String)> = crate::catalog::keys_of(&local)
        .into_iter()
        .filter(|k| !remote_keys.contains(k))
        .collect();
    report.snapshot_pushed_creates += changes::promote_keys(&tx, &local_only, SNAPSHOT_AUTHOR)?;
    retry_held(&tx, applier, report)?;
    tx.execute(
        "UPDATE catalog_sync_cursor
         SET baseline = 'done', baseline_at = datetime('now'),
             changes_version = max(COALESCE(changes_version, 0), COALESCE(?1, 0)),
             sent_catalog = NULL, sent_mark = NULL, sent_at = NULL,
             failures = 0, next_attempt_at = NULL, last_error = NULL
         WHERE id = 1",
        params![snapshot.changes_version],
    )?;
    tx.commit()?;
    report.snapshot_applied = true;
    Ok(())
}

/// The snapshot step of a pass (`pending_pull`): read `GET /catalog` and
/// merge it. `Ok(true)` when the baseline is now done.
pub async fn snapshot(
    db: &Arc<Mutex<Connection>>,
    client: &Client,
    applier: &SharedApplier,
    report: &mut SyncReport,
) -> Result<bool> {
    match client.get_json::<Option<CatalogSnapshot>>("/catalog").await {
        Ok(snap) => {
            let snap = snap.unwrap_or_default();
            let applied_before = report.remote_applied;
            let mut conn = lock(db);
            if let Err(e) = apply_snapshot(&mut conn, applier.as_ref(), &snap, report) {
                crate::catalog_sync::hold(&conn, &format!("catalog snapshot: {e}"))?;
                return Ok(false);
            }
            let newly = report.remote_applied - applied_before;
            if newly > 0 {
                applier.menu_changed(&conn, newly);
            }
            Ok(true)
        }
        Err(ApiError::Api { status: 404, body }) if body.contains("no_catalog") => {
            // pili-api has no catalog any more: the next pass sends ours.
            lock(db).execute(
                "UPDATE catalog_sync_cursor SET baseline = 'none' WHERE id = 1",
                [],
            )?;
            Ok(false)
        }
        Err(ApiError::Unauthorized) => {
            sync_state::set_auth_error(&lock(db))?;
            report.unauthorized = true;
            Ok(false)
        }
        Err(e) => {
            crate::catalog_sync::hold(&lock(db), &format!("catalog snapshot: {e}"))?;
            Ok(false)
        }
    }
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
            Clocks::Set,
            &mut report,
        )
        .unwrap();
        ingest(
            &c,
            &Yes,
            &change("tie", "dashboard", "2026-12-12T17:00:00Z"),
            Clocks::Set,
            &mut report,
        )
        .unwrap();
        ingest(
            &c,
            &Yes,
            &change("tie", "dashboard", "2026-12-12T17:00:00Z"),
            Clocks::Set,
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
            Clocks::Set,
            &mut report,
        )
        .unwrap();
        assert_eq!(state(&c, "pos"), "superseded");
        // Pulled changes are never pushed.
        assert_eq!(crate::catalog_sync::pending_count(&c).unwrap(), 0);
    }
}
