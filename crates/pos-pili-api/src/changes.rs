//! The catalog change journal (contract v1.1, section 5; migration 95):
//! every local menu edit as one change per changed field, written in the
//! transaction of the edit, sent later by the outbox worker
//! ([`crate::catalog_sync`]).
//!
//! The caller (the menu editor, `set_allergens`) takes a [`prepare`]d
//! snapshot of the entity before writing it, writes, then calls
//! [`record`]: the entity is read again and every field whose value
//! differs becomes a change. A new entity is one `_create` change carrying
//! the whole entity in the neutral `pos_catalog` shape. Nothing is ever
//! deleted (`active: false` is a change like another). The gift voucher's
//! system rows are never journalled; sold-out is not a field here (it
//! stays on `PUT /inventory`).

use std::collections::BTreeMap;

use chrono::SecondsFormat;
use pos_catalog::{Category, Choice, Group, Item, ItemKind};
use pos_db::queries::allergens::{self, Entity as AllergenEntity};
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};

use crate::catalog::{names, vat};
use crate::errors::Result;
use crate::keys::{self, Entity, SYSTEM_CATEGORY_ID};

/// The field of a creation.
pub const CREATE: &str = "_create";

/// An entity as the sync sees it: its key, every synced field, and the
/// whole entity for a `_create`.
#[derive(Debug, Clone, PartialEq)]
pub struct Snapshot {
    pub entity: Entity,
    pub key: String,
    /// Field name (`names.fr`, `price_cents`, ...) to its JSON value.
    pub fields: BTreeMap<String, Value>,
    /// The neutral shape plus `sort_order`, `active` and the parent's key
    /// (`item_key` of a group, `group_key` of an option).
    pub whole: Value,
}

/// Now, in Brussels time with its offset, to the millisecond.
pub fn now() -> String {
    chrono::Utc::now()
        .with_timezone(&chrono_tz::Europe::Brussels)
        .to_rfc3339_opts(SecondsFormat::Millis, false)
}

/// Give the row its key and read it; `None` for a row that does not
/// exist or is a system row (never synced).
pub fn prepare(conn: &Connection, entity: Entity, id: i64) -> Result<Option<Snapshot>> {
    if is_system(conn, entity, id)? {
        return Ok(None);
    }
    match entity {
        Entity::Category => category(conn, id),
        Entity::Item => item(conn, id),
        Entity::Group => group(conn, id),
        Entity::Option => option(conn, id),
    }
}

/// Journal what changed on row `id` since `before` (`None`: the row was
/// just created). Returns how many changes were written.
pub fn record(
    conn: &Connection,
    entity: Entity,
    id: i64,
    before: Option<&Snapshot>,
    author: &str,
) -> Result<usize> {
    let Some(after) = prepare(conn, entity, id)? else {
        return Ok(0);
    };
    let Some(before) = before else {
        create(conn, &after, author)?;
        return Ok(1);
    };
    let mut written = 0;
    let fields: std::collections::BTreeSet<&String> =
        before.fields.keys().chain(after.fields.keys()).collect();
    for field in fields {
        let old = before.fields.get(field).unwrap_or(&Value::Null);
        let new = after.fields.get(field).unwrap_or(&Value::Null);
        if old == new {
            continue;
        }
        let changed_at = stamp(conn, entity, &after.key, [field.as_str()])?;
        let change_id = append(conn, entity, &after.key, field, new, author, &changed_at)?;
        clock(conn, entity, &after.key, field, &changed_at, &change_id)?;
        written += 1;
    }
    Ok(written)
}

/// Journal a `_create` of `entity` as it is now; its instant is after
/// every clock of its fields, and each field's clock points at it.
fn create(conn: &Connection, entity: &Snapshot, author: &str) -> Result<String> {
    let fields = entity
        .fields
        .keys()
        .map(String::as_str)
        .chain(std::iter::once(CREATE));
    let changed_at = stamp(conn, entity.entity, &entity.key, fields)?;
    let change_id = append(
        conn,
        entity.entity,
        &entity.key,
        CREATE,
        &entity.whole,
        author,
        &changed_at,
    )?;
    for field in entity.fields.keys() {
        clock(
            conn,
            entity.entity,
            &entity.key,
            field,
            &changed_at,
            &change_id,
        )?;
    }
    Ok(change_id)
}

/// The instant of a new change of `fields`: now, or 1 ms after the latest
/// clock of those fields when that is not older (a clock set back, or two
/// edits within the same millisecond), so a field's changes are strictly
/// ordered. Read in the caller's transaction.
fn stamp<'a>(
    conn: &Connection,
    entity: Entity,
    key: &str,
    fields: impl IntoIterator<Item = &'a str>,
) -> Result<String> {
    let mut at = chrono::Utc::now().fixed_offset();
    let mut stmt = conn.prepare_cached(
        "SELECT changed_at FROM catalog_field_clock WHERE entity = ?1 AND key = ?2 AND field = ?3",
    )?;
    for field in fields {
        let last: Option<String> = stmt
            .query_row(params![entity.as_str(), key, field], |r| r.get(0))
            .optional()?;
        if let Some(last) = last.and_then(|l| chrono::DateTime::parse_from_rfc3339(&l).ok()) {
            let next = last + chrono::Duration::milliseconds(1);
            if next > at {
                at = next;
            }
        }
    }
    Ok(at
        .with_timezone(&chrono_tz::Europe::Brussels)
        .to_rfc3339_opts(SecondsFormat::Millis, false))
}

/// Whether pili-api knows `key` ([`mark_known`]).
pub fn is_known(conn: &Connection, entity: &str, key: &str) -> Result<bool> {
    Ok(conn
        .query_row(
            "SELECT 1 FROM catalog_known_keys WHERE entity = ?1 AND key = ?2",
            params![entity, key],
            |_| Ok(()),
        )
        .optional()?
        .is_some())
}

/// pili-api knows `key`: it was in an acknowledged `PUT /catalog`, or its
/// `_create` was applied.
pub fn mark_known(conn: &Connection, entity: &str, key: &str) -> Result<()> {
    conn.execute(
        "INSERT OR IGNORE INTO catalog_known_keys (entity, key) VALUES (?1, ?2)",
        params![entity, key],
    )?;
    Ok(())
}

/// The keys pili-api knows are exactly `keys` (those of a snapshot of its
/// catalog, `GET /catalog`), whatever was known before.
pub fn rebuild_known(conn: &Connection, keys: &[(Entity, String)]) -> Result<()> {
    conn.execute("DELETE FROM catalog_known_keys", [])?;
    for (entity, key) in keys {
        mark_known(conn, entity.as_str(), key)?;
    }
    Ok(())
}

/// The keys a `_create` value brings along: the entity's own. The POS
/// never nests children in a `_create` (pili-api refuses it: each group and
/// option is its own `_create`, parent first), nor does pili-api; nested
/// groups and options are still read, for an older feed.
pub fn created_keys(entity: &str, key: &str, value: &Value) -> Vec<(String, String)> {
    let mut out = vec![(entity.to_string(), key.to_string())];
    let options = |group: &Value, out: &mut Vec<(String, String)>| {
        for option in group["options"].as_array().into_iter().flatten() {
            if let Some(k) = option["key"].as_str() {
                out.push(("option".into(), k.into()));
            }
        }
    };
    match entity {
        "item" => {
            for group in value["groups"].as_array().into_iter().flatten() {
                if let Some(k) = group["key"].as_str() {
                    out.push(("group".into(), k.into()));
                }
                options(group, &mut out);
            }
        }
        "group" => options(value, &mut out),
        _ => {}
    }
    out
}

/// The synced fields of a `_create` value (an entity in the `_create`
/// shape: pili-api's `current` of a superseded `_create`, or a pulled
/// `_create`), keyed like [`Snapshot::fields`], the members it leaves out
/// taking the POS defaults of the contract (`on_pos`, `kitchen` and
/// `active` true, `sort_order` 0, `min` 0, `max`, `code` and `allergens`
/// null, an option's `price_cents` 0, `open_price` and `sold_by_weight`
/// false). The parent's key of a group or option is not a field.
pub fn create_fields(entity: Entity, value: &Value) -> BTreeMap<String, Value> {
    let mut fields = BTreeMap::new();
    for (lang, name) in value["names"].as_object().into_iter().flatten() {
        if name.as_str().is_some_and(|n| !n.is_empty()) {
            fields.insert(format!("names.{lang}"), name.clone());
        }
    }
    let or = |member: &str, default: Value| -> Value {
        match &value[member] {
            Value::Null => default,
            v => v.clone(),
        }
    };
    let allergens = || -> Value {
        match serde_json::from_value::<pos_core::allergen::AllergenSet>(value["allergens"].clone())
        {
            Ok(set) => serde_json::to_value(set.normalized()).unwrap_or(Value::Null),
            Err(_) => value["allergens"].clone(),
        }
    };
    fields.insert("sort_order".into(), or("sort_order", json!(0)));
    fields.insert("active".into(), or("active", json!(true)));
    match entity {
        Entity::Category => {}
        Entity::Item => {
            for member in ["price_cents", "vat_eat_in", "category_key", "code"] {
                fields.insert(member.into(), value[member].clone());
            }
            fields.insert(
                "vat_takeaway".into(),
                or("vat_takeaway", value["vat_eat_in"].clone()),
            );
            fields.insert("on_pos".into(), or("on_pos", json!(true)));
            fields.insert("kitchen".into(), or("kitchen", json!(true)));
            fields.insert("open_price".into(), or("open_price", json!(false)));
            fields.insert("sold_by_weight".into(), or("sold_by_weight", json!(false)));
            fields.insert("allergens".into(), allergens());
        }
        Entity::Group => {
            fields.insert("min".into(), or("min", json!(0)));
            fields.insert("max".into(), value["max"].clone());
        }
        Entity::Option => {
            fields.insert("price_cents".into(), or("price_cents", json!(0)));
            fields.insert("allergens".into(), allergens());
        }
    }
    fields
}

/// The local entity holding `key`, as the sync sees it.
pub fn local_snapshot(conn: &Connection, entity: Entity, key: &str) -> Result<Option<Snapshot>> {
    let id: Option<i64> = conn
        .query_row(
            &format!("SELECT id FROM {} WHERE external_id = ?1", entity.table()),
            params![key],
            |r| r.get(0),
        )
        .optional()?;
    match id {
        Some(id) => prepare(conn, entity, id),
        None => Ok(None),
    }
}

/// The instant of the latest local edit of `field` that the `_create`
/// `create_change_id` carried (settled `carried` by it), if any.
pub fn carried_edit(
    conn: &Connection,
    create_change_id: &str,
    field: &str,
) -> Result<Option<String>> {
    Ok(conn
        .query_row(
            "SELECT c.changed_at FROM catalog_changes c
             JOIN catalog_change_state s ON s.change_id = c.change_id
             JOIN catalog_changes k ON k.change_id = ?1
             WHERE c.origin = 'pos' AND c.entity = k.entity AND c.key = k.key AND c.field = ?2
               AND s.state = 'carried' AND s.message = 'carried by the _create ' || ?1
             ORDER BY c.id DESC LIMIT 1",
            params![create_change_id, field],
            |r| r.get(0),
        )
        .optional()?)
}

/// The parent an entity hangs from, as (entity, value field): an item's
/// category, a group's item, an option's group.
fn parent_field(entity: &str) -> Option<(&'static str, &'static str)> {
    match entity {
        "item" => Some(("category", "category_key")),
        "group" => Some(("item", "item_key")),
        "option" => Some(("group", "group_key")),
        _ => None,
    }
}

/// Before a push: every pending change of a key pili-api does not know
/// (a row left out of the baseline: inactive, in an inactive category, an
/// inactive group or option, or one whose `_create` was refused) is
/// replaced by a `_create` of the whole entity as it is now, its parent's
/// first when pili-api does not know the parent either. A `_create` whose
/// parent is unknown, and a product moved into an unknown category, get
/// the same treatment. The replaced changes are settled `carried`; the
/// new `_create`s are journalled after them, in the parents' order.
/// Returns how many `_create`s were written.
pub fn promote_unknown(conn: &Connection) -> Result<usize> {
    let tx = conn.unchecked_transaction()?;
    let rows: Vec<(i64, String, String, String, String, String)> = {
        let mut stmt = tx.prepare(
            "SELECT c.id, c.entity, c.key, c.field, c.value_json, c.author
             FROM catalog_changes c JOIN catalog_change_state s ON s.change_id = c.change_id
             WHERE s.state = 'pending' AND c.origin = 'pos' ORDER BY c.id",
        )?;
        stmt.query_map([], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
            ))
        })?
        .collect::<rusqlite::Result<_>>()?
    };
    let mut promoter = Promoter {
        conn: &tx,
        ready: std::collections::HashSet::new(),
        written: 0,
        restore: false,
    };
    for (id, entity, key, field, value, author) in rows {
        let still_pending: bool = tx.query_row(
            "SELECT s.state = 'pending' FROM catalog_changes c
             JOIN catalog_change_state s ON s.change_id = c.change_id WHERE c.id = ?1",
            params![id],
            |r| r.get(0),
        )?;
        if !still_pending {
            continue;
        }
        let value: Value = serde_json::from_str(&value)?;
        if field == CREATE {
            let parent = parent_field(&entity)
                .and_then(|(p, f)| value[f].as_str().map(|k| (p, k.to_string())));
            match parent {
                Some((p, k)) if !promoter.ready(p, &k)? => {
                    promoter.promote(&entity, &key, &author)?;
                }
                _ => {
                    promoter.ready.insert((entity.clone(), key.clone()));
                }
            }
            continue;
        }
        if !promoter.ready(&entity, &key)? {
            promoter.promote(&entity, &key, &author)?;
            continue;
        }
        if entity == "item"
            && field == "category_key"
            && let Some(category) = value.as_str()
            && !promoter.ready("category", category)?
        {
            promoter.promote("category", category, &author)?;
        }
    }
    let written = promoter.written;
    tx.commit()?;
    Ok(written)
}

/// Journal one POS change of `field` with its local `value`, unless one is
/// already pending (the snapshot of pili-api lost to it: it has to be
/// pushed). The change keeps `changed_at`, the instant of the local edit
/// (the field's clock), never now: pili-api judges it by when it was made.
/// Returns whether a change was written.
pub fn ensure_pushed(
    conn: &Connection,
    entity: Entity,
    key: &str,
    field: &str,
    value: &Value,
    author: &str,
    changed_at: &str,
) -> Result<bool> {
    let pending: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM catalog_changes c
                JOIN catalog_change_state s ON s.change_id = c.change_id
                WHERE s.state = 'pending' AND c.origin = 'pos'
                  AND c.entity = ?1 AND c.key = ?2 AND c.field = ?3)",
        params![entity.as_str(), key, field],
        |r| r.get(0),
    )?;
    if pending {
        return Ok(false);
    }
    let change_id = append(conn, entity, key, field, value, author, changed_at)?;
    clock(conn, entity, key, field, changed_at, &change_id)?;
    Ok(true)
}

/// Journal a `_create` for each of `keys` pili-api does not know yet (and
/// has no pending `_create` for), parents first: the local rows a
/// snapshot of pili-api did not hold. Older pending changes of those keys
/// are carried by the `_create`. Returns how many `_create`s were written.
pub fn promote_keys(conn: &Connection, keys: &[(Entity, String)], author: &str) -> Result<usize> {
    promote_keys_as(conn, keys, author, Promotion::Ordinary)
}

/// Whether a merge follows a feed reset after a restore of pili-api (step
/// 6b Q5), which changes whose local values win and who they are sent as.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Promotion {
    /// An ordinary merge.
    Ordinary,
    /// The merge after a restore.
    Restore,
}

/// The author of a change pushed back after a feed reset that followed a
/// restore of pili-api (step 6b Q5): `restore:dashboard` for a value the
/// dashboard wrote (so the owner can tell it in the dashboard), else the
/// POS author of the change that set it.
pub const RESTORE_AUTHOR: &str = "restore:dashboard";

/// [`promote_keys`] after a feed reset that followed a restore of
/// pili-api: a `d-` entity (made in the dashboard after the backup) goes
/// again as a `_create` with its `d-` key and the author
/// [`RESTORE_AUTHOR`]; a POS-made one with the author of its latest POS
/// change (else `author`).
pub fn promote_keys_restored(
    conn: &Connection,
    keys: &[(Entity, String)],
    author: &str,
) -> Result<usize> {
    promote_keys_as(conn, keys, author, Promotion::Restore)
}

fn promote_keys_as(
    conn: &Connection,
    keys: &[(Entity, String)],
    author: &str,
    promotion: Promotion,
) -> Result<usize> {
    let mut ready = std::collections::HashSet::new();
    {
        let mut stmt = conn.prepare(
            "SELECT c.entity, c.key, c.value_json FROM catalog_changes c
             JOIN catalog_change_state s ON s.change_id = c.change_id
             WHERE s.state = 'pending' AND c.origin = 'pos' AND c.field = '_create'",
        )?;
        let rows: Vec<(String, String, String)> = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<rusqlite::Result<_>>()?;
        for (entity, key, value) in rows {
            let value: Value = serde_json::from_str(&value)?;
            ready.extend(created_keys(&entity, &key, &value));
        }
    }
    let mut promoter = Promoter {
        conn,
        ready,
        written: 0,
        restore: promotion == Promotion::Restore,
    };
    let mut sorted: Vec<&(Entity, String)> = keys.iter().collect();
    sorted.sort_by_key(|(e, _)| *e);
    for (entity, key) in sorted {
        if !promoter.ready(entity.as_str(), key)? {
            promoter.promote(entity.as_str(), key, author)?;
        }
    }
    Ok(promoter.written)
}

/// The first field that differs between `before` and `after` whose last
/// change came from the dashboard and reached this POS less than
/// `within_secs` ago (its `recorded_at`, the local clock). The safety net
/// of a save that carries no base: such a field was most likely loaded
/// before that change, so writing it would revert it.
pub fn recent_dashboard_field(
    conn: &Connection,
    before: &Snapshot,
    after: &Snapshot,
    within_secs: i64,
) -> Result<Option<String>> {
    let mut stmt = conn.prepare_cached(
        "SELECT 1 FROM catalog_field_clock f JOIN catalog_changes c ON c.change_id = f.change_id
         WHERE f.entity = ?1 AND f.key = ?2 AND f.field = ?3 AND f.origin = 'dashboard'
           AND c.origin = 'dashboard'
           AND c.recorded_at > strftime('%Y-%m-%dT%H:%M:%fZ', 'now', ?4)",
    )?;
    let window = format!("-{within_secs} seconds");
    let fields: std::collections::BTreeSet<&String> =
        before.fields.keys().chain(after.fields.keys()).collect();
    for field in fields {
        if before.fields.get(field) == after.fields.get(field) {
            continue;
        }
        let recent = stmt
            .query_row(
                params![after.entity.as_str(), after.key, field, window],
                |_| Ok(()),
            )
            .optional()?
            .is_some();
        if recent {
            return Ok(Some(field.clone()));
        }
    }
    Ok(None)
}

/// Set the clock of `field` to a pulled change, unless the clock is
/// already later.
pub(crate) fn clock_remote(
    conn: &Connection,
    entity: Entity,
    key: &str,
    field: &str,
    changed_at: &str,
    change_id: &str,
    origin: &str,
) -> Result<()> {
    let at = chrono::DateTime::parse_from_rfc3339(changed_at).ok();
    let last: Option<String> = conn
        .query_row(
            "SELECT changed_at FROM catalog_field_clock WHERE entity = ?1 AND key = ?2 AND field = ?3",
            params![entity.as_str(), key, field],
            |r| r.get(0),
        )
        .optional()?;
    if let (Some(at), Some(last)) = (
        at,
        last.and_then(|l| chrono::DateTime::parse_from_rfc3339(&l).ok()),
    ) && last > at
    {
        return Ok(());
    }
    let origin = if origin == "pos" { "pos" } else { "dashboard" };
    conn.execute(
        "INSERT INTO catalog_field_clock (entity, key, field, changed_at, change_id, origin)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT(entity, key, field) DO UPDATE SET
            changed_at = excluded.changed_at, change_id = excluded.change_id,
            origin = excluded.origin",
        params![entity.as_str(), key, field, changed_at, change_id, origin],
    )?;
    Ok(())
}

struct Promoter<'a> {
    conn: &'a Connection,
    /// Keys pili-api will know when the changes before go through: a
    /// pending `_create` journalled earlier.
    ready: std::collections::HashSet<(String, String)>,
    written: usize,
    /// After a restore of pili-api: the author of each `_create` is that
    /// of its entity ([`promote_keys_restored`]).
    restore: bool,
}

impl Promoter<'_> {
    fn ready(&self, entity: &str, key: &str) -> Result<bool> {
        Ok(self.ready.contains(&(entity.to_string(), key.to_string()))
            || is_known(self.conn, entity, key)?)
    }

    fn promote(&mut self, entity: &str, key: &str, author: &str) -> Result<()> {
        let Some(sync) = Entity::parse(entity) else {
            return Ok(());
        };
        let id: Option<i64> = self
            .conn
            .query_row(
                &format!("SELECT id FROM {} WHERE external_id = ?1", sync.table()),
                params![key],
                |r| r.get(0),
            )
            .optional()?;
        // A key no row holds, or a system row: sent as it is, pili-api
        // answers for it.
        let Some(snapshot) = id
            .map(|id| prepare(self.conn, sync, id))
            .transpose()?
            .flatten()
        else {
            return Ok(());
        };
        if let Some((p, f)) = parent_field(entity)
            && let Some(parent) = snapshot.whole[f].as_str().map(str::to_string)
            && !self.ready(p, &parent)?
        {
            self.promote(p, &parent, author)?;
            if self.ready(entity, key)? {
                // Created with its parent, as one of its children.
                return Ok(());
            }
        }
        let author_now = if self.restore {
            restored_author(self.conn, entity, key, author)?
        } else {
            author.to_string()
        };
        let change_id = create(self.conn, &snapshot, &author_now)?;
        let new_id: i64 = self.conn.query_row(
            "SELECT id FROM catalog_changes WHERE change_id = ?1",
            params![change_id],
            |r| r.get(0),
        )?;
        self.conn.execute(
            "UPDATE catalog_change_state
             SET state = 'carried', settled_at = datetime('now'), message = ?4
             WHERE state = 'pending' AND change_id IN
                (SELECT change_id FROM catalog_changes
                 WHERE entity = ?1 AND key = ?2 AND id < ?3 AND origin = 'pos')",
            params![
                entity,
                key,
                new_id,
                format!("carried by the _create {change_id}")
            ],
        )?;
        self.ready.insert((entity.to_string(), key.to_string()));
        self.written += 1;
        // Then its children pili-api does not know, each as its own
        // `_create` (the active ones with a key, as an export holds them).
        for (child, child_key) in children(self.conn, sync, &snapshot.whole)? {
            if !self.ready(child, &child_key)? {
                self.promote(child, &child_key, author)?;
            }
        }
        Ok(())
    }
}

/// The author of an entity sent again after a restore: [`RESTORE_AUTHOR`]
/// for a `d-` key, else the author of its latest POS change, else
/// `fallback`.
fn restored_author(conn: &Connection, entity: &str, key: &str, fallback: &str) -> Result<String> {
    if key.starts_with("d-") {
        return Ok(RESTORE_AUTHOR.to_string());
    }
    Ok(conn
        .query_row(
            "SELECT author FROM catalog_changes WHERE origin = 'pos' AND entity = ?1 AND key = ?2
             ORDER BY id DESC LIMIT 1",
            params![entity, key],
            |r| r.get::<_, String>(0),
        )
        .optional()?
        .unwrap_or_else(|| fallback.to_string()))
}

/// The author of a field pushed back after a restore (step 6b Q5):
/// [`RESTORE_AUTHOR`] when the dashboard wrote the local value (its clock
/// is of origin `dashboard`), else the author of the POS change that set
/// it, else `fallback`.
pub fn restored_field_author(
    conn: &Connection,
    entity: Entity,
    key: &str,
    field: &str,
    fallback: &str,
) -> Result<String> {
    let clock: Option<(String, String)> = conn
        .query_row(
            "SELECT origin, change_id FROM catalog_field_clock
             WHERE entity = ?1 AND key = ?2 AND field = ?3",
            params![entity.as_str(), key, field],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let Some((origin, change_id)) = clock else {
        return Ok(fallback.to_string());
    };
    if origin != "pos" {
        return Ok(RESTORE_AUTHOR.to_string());
    }
    Ok(conn
        .query_row(
            "SELECT author FROM catalog_changes WHERE change_id = ?1",
            params![change_id],
            |r| r.get::<_, String>(0),
        )
        .optional()?
        .unwrap_or_else(|| fallback.to_string()))
}

/// The active, keyed children of an entity (an item's groups, a group's
/// options), in their order.
fn children(
    conn: &Connection,
    entity: Entity,
    whole: &Value,
) -> Result<Vec<(&'static str, String)>> {
    let key = whole["key"].as_str().unwrap_or_default();
    let sql = match entity {
        Entity::Item => {
            "SELECT 'group', g.external_id FROM modifier_groups g JOIN menu_items m
                ON m.id = g.menu_item_id
             WHERE m.external_id = ?1 AND g.active = 1 AND g.external_id IS NOT NULL
             ORDER BY g.sort_order, g.id"
        }
        Entity::Group => {
            "SELECT 'option', o.external_id FROM modifiers o JOIN modifier_groups g
                ON g.id = o.group_id
             WHERE g.external_id = ?1 AND o.active = 1 AND o.external_id IS NOT NULL
             ORDER BY o.sort_order, o.id"
        }
        _ => return Ok(Vec::new()),
    };
    let mut stmt = conn.prepare(sql)?;
    let rows = stmt
        .query_map(params![key], |r| r.get::<_, String>(1))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let kind = if entity == Entity::Item {
        "group"
    } else {
        "option"
    };
    Ok(rows.into_iter().map(|k| (kind, k)).collect())
}

fn append(
    conn: &Connection,
    entity: Entity,
    key: &str,
    field: &str,
    value: &Value,
    author: &str,
    changed_at: &str,
) -> Result<String> {
    let change_id = uuid::Uuid::new_v4().to_string();
    conn.execute(
        "INSERT INTO catalog_changes
            (change_id, origin, author, entity, key, field, value_json, changed_at)
         VALUES (?1, 'pos', ?2, ?3, ?4, ?5, ?6, ?7)",
        params![
            change_id,
            author,
            entity.as_str(),
            key,
            field,
            serde_json::to_string(value)?,
            changed_at
        ],
    )?;
    conn.execute(
        "INSERT INTO catalog_change_state (change_id) VALUES (?1)",
        params![change_id],
    )?;
    Ok(change_id)
}

fn clock(
    conn: &Connection,
    entity: Entity,
    key: &str,
    field: &str,
    changed_at: &str,
    change_id: &str,
) -> Result<()> {
    conn.execute(
        "INSERT INTO catalog_field_clock (entity, key, field, changed_at, change_id, origin)
         VALUES (?1, ?2, ?3, ?4, ?5, 'pos')
         ON CONFLICT(entity, key, field) DO UPDATE SET
            changed_at = excluded.changed_at, change_id = excluded.change_id,
            origin = excluded.origin",
        params![entity.as_str(), key, field, changed_at, change_id],
    )?;
    Ok(())
}

/// The system rows: the gift voucher's category, its product and
/// anything under them.
fn is_system(conn: &Connection, entity: Entity, id: i64) -> Result<bool> {
    let sql = match entity {
        Entity::Category => {
            "SELECT id = ?2 OR COALESCE(external_id LIKE 'pili:%', 0) FROM categories WHERE id = ?1"
        }
        Entity::Item => {
            "SELECT category_id = ?2 OR COALESCE(external_id LIKE 'pili:%', 0)
             FROM menu_items WHERE id = ?1"
        }
        Entity::Group => {
            "SELECT m.category_id = ?2 OR COALESCE(m.external_id LIKE 'pili:%', 0)
             FROM modifier_groups g JOIN menu_items m ON m.id = g.menu_item_id WHERE g.id = ?1"
        }
        Entity::Option => {
            "SELECT m.category_id = ?2 OR COALESCE(m.external_id LIKE 'pili:%', 0)
             FROM modifiers o JOIN modifier_groups g ON g.id = o.group_id
             JOIN menu_items m ON m.id = g.menu_item_id WHERE o.id = ?1"
        }
    };
    Ok(conn
        .query_row(sql, params![id, SYSTEM_CATEGORY_ID], |r| {
            r.get::<_, bool>(0)
        })
        .optional()?
        .unwrap_or(false))
}

fn name_fields(fields: &mut BTreeMap<String, Value>, names: &pos_catalog::Names) {
    for (lang, value) in names {
        fields.insert(format!("names.{lang}"), json!(value));
    }
}

fn with_extra(mut whole: Value, extra: &[(&str, Value)]) -> Value {
    for (k, v) in extra {
        whole[*k] = v.clone();
    }
    whole
}

fn category(conn: &Connection, id: i64) -> Result<Option<Snapshot>> {
    let Some(key) = keys::assign(conn, Entity::Category, id)? else {
        return Ok(None);
    };
    let (sort_order, active, hidden): (i64, bool, bool) = conn.query_row(
        "SELECT sort_order, active, hidden FROM categories WHERE id = ?1",
        params![id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    let names = names(conn, "category", id)?;
    let mut fields = BTreeMap::new();
    name_fields(&mut fields, &names);
    fields.insert("sort_order".into(), json!(sort_order));
    fields.insert("active".into(), json!(active));
    let whole = serde_json::to_value(Category {
        key: key.clone(),
        names,
        visible: !hidden,
    })?;
    Ok(Some(Snapshot {
        entity: Entity::Category,
        key,
        fields,
        whole: with_extra(
            whole,
            &[("sort_order", json!(sort_order)), ("active", json!(active))],
        ),
    }))
}

type ItemRow = (
    i64,
    String,
    Option<String>,
    i64,
    String,
    String,
    bool,
    bool,
    bool,
    bool,
    i64,
    bool,
);

fn item_row(conn: &Connection, id: i64) -> Result<ItemRow> {
    Ok(conn.query_row(
        "SELECT m.category_id, m.kind, m.code, m.price_cents, m.vat_code,
                COALESCE(m.vat_code_takeaway, m.vat_code), m.open_price, m.sold_by_weight,
                m.kitchen_printer, m.on_pos, m.sort_order, m.active
         FROM menu_items m WHERE m.id = ?1",
        params![id],
        |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
                r.get(6)?,
                r.get(7)?,
                r.get(8)?,
                r.get(9)?,
                r.get(10)?,
                r.get(11)?,
            ))
        },
    )?)
}

fn item(conn: &Connection, id: i64) -> Result<Option<Snapshot>> {
    let category_id: Option<i64> = conn
        .query_row(
            "SELECT category_id FROM menu_items WHERE id = ?1",
            params![id],
            |r| r.get(0),
        )
        .optional()?;
    let Some(category_id) = category_id else {
        return Ok(None);
    };
    let category_key = keys::assign(conn, Entity::Category, category_id)?;
    let Some(key) = keys::assign(conn, Entity::Item, id)? else {
        return Ok(None);
    };
    let row = item_row(conn, id)?;
    let (_, kind, code, price, vat_in, vat_out, open, weight, kitchen, on_pos, sort_order, active) =
        row;
    let names = names(conn, "menu_item", id)?;
    let declared = allergens::get(conn, AllergenEntity::MenuItem, id)?;
    let category_key = category_key.unwrap_or_default();
    let mut fields = BTreeMap::new();
    name_fields(&mut fields, &names);
    for (field, value) in [
        ("price_cents", json!(price)),
        ("vat_eat_in", json!(vat_in)),
        ("vat_takeaway", json!(vat_out)),
        ("category_key", json!(category_key)),
        ("sort_order", json!(sort_order)),
        ("active", json!(active)),
        ("on_pos", json!(on_pos)),
        ("code", json!(code)),
        ("allergens", serde_json::to_value(&declared)?),
        ("kitchen", json!(kitchen)),
        ("open_price", json!(open)),
        ("sold_by_weight", json!(weight)),
    ] {
        fields.insert(field.to_string(), value);
    }
    let whole = serde_json::to_value(Item {
        key: key.clone(),
        category_key,
        kind: if kind == "charge" {
            ItemKind::Charge
        } else {
            ItemKind::Product
        },
        names,
        code,
        price_cents: price,
        vat_eat_in: vat(&vat_in)?,
        vat_takeaway: vat(&vat_out)?,
        open_price: open,
        sold_by_weight: weight,
        kitchen,
        on_pos,
        // Sold-out never travels with the sync (it stays on `PUT
        // /inventory`, online orders only): a creation is on sale.
        available: true,
        // Never nested: each group is its own `_create` (pili-api refuses
        // a `_create` with children).
        groups: Vec::new(),
        allergens: declared,
    })?;
    Ok(Some(Snapshot {
        entity: Entity::Item,
        key,
        fields,
        whole: with_extra(
            whole,
            &[("sort_order", json!(sort_order)), ("active", json!(active))],
        ),
    }))
}

fn group(conn: &Connection, id: i64) -> Result<Option<Snapshot>> {
    let item_id: Option<i64> = conn
        .query_row(
            "SELECT menu_item_id FROM modifier_groups WHERE id = ?1",
            params![id],
            |r| r.get(0),
        )
        .optional()?;
    let Some(item_id) = item_id else {
        return Ok(None);
    };
    let item_key = keys::assign(conn, Entity::Item, item_id)?;
    let Some(key) = keys::assign(conn, Entity::Group, id)? else {
        return Ok(None);
    };
    let (min, max, sort_order, active): (i64, i64, i64, bool) = conn.query_row(
        "SELECT min_select, max_select, sort_order, active FROM modifier_groups WHERE id = ?1",
        params![id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
    )?;
    let names = names(conn, "modifier_group", id)?;
    let min = u32::try_from(min.max(0)).unwrap_or(0);
    let max = u32::try_from(max).ok();
    let mut fields = BTreeMap::new();
    name_fields(&mut fields, &names);
    fields.insert("min".into(), json!(min));
    fields.insert("max".into(), json!(max));
    fields.insert("sort_order".into(), json!(sort_order));
    fields.insert("active".into(), json!(active));
    // Never nested: each option is its own `_create`.
    let whole = serde_json::to_value(Group {
        key: key.clone(),
        names,
        min,
        max,
        options: Vec::new(),
    })?;
    Ok(Some(Snapshot {
        entity: Entity::Group,
        key,
        fields,
        whole: with_extra(
            whole,
            &[
                ("sort_order", json!(sort_order)),
                ("active", json!(active)),
                ("item_key", json!(item_key)),
            ],
        ),
    }))
}

fn option(conn: &Connection, id: i64) -> Result<Option<Snapshot>> {
    let Some(key) = keys::assign(conn, Entity::Option, id)? else {
        return Ok(None);
    };
    let (group_key, price, sort_order, active): (Option<String>, i64, i64, bool) = conn.query_row(
        "SELECT g.external_id, o.price_cents, o.sort_order, o.active
             FROM modifiers o JOIN modifier_groups g ON g.id = o.group_id WHERE o.id = ?1",
        params![id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
    )?;
    let names = names(conn, "modifier", id)?;
    let declared = allergens::get(conn, AllergenEntity::Modifier, id)?;
    let mut fields = BTreeMap::new();
    name_fields(&mut fields, &names);
    fields.insert("price_cents".into(), json!(price));
    fields.insert("sort_order".into(), json!(sort_order));
    fields.insert("active".into(), json!(active));
    fields.insert("allergens".into(), serde_json::to_value(&declared)?);
    let whole = serde_json::to_value(Choice {
        key: key.clone(),
        names,
        price_cents: price,
        available: true,
        allergens: declared,
    })?;
    Ok(Some(Snapshot {
        entity: Entity::Option,
        key,
        fields,
        whole: with_extra(
            whole,
            &[
                ("sort_order", json!(sort_order)),
                ("active", json!(active)),
                ("group_key", json!(group_key)),
            ],
        ),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use pos_db::schema::run_migrations;

    fn conn() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        run_migrations(&c).unwrap();
        c.execute_batch(
            "INSERT INTO categories (id, sort_order, active) VALUES (1, 0, 1);
             INSERT INTO translations (entity_type, entity_id, field, lang, value)
                VALUES ('category', 1, 'name', 'fr', 'Sushi');
             INSERT INTO menu_items (id, category_id, price_cents, vat_code, vat_code_takeaway,
                    vat_category, kitchen_printer, sort_order, active)
                VALUES (10, 1, 650, 'B', 'C', 'food', 1, 0, 1);
             INSERT INTO translations (entity_type, entity_id, field, lang, value)
                VALUES ('menu_item', 10, 'name', 'fr', 'Maki saumon');",
        )
        .unwrap();
        c
    }

    fn journal(c: &Connection) -> Vec<(String, String, String, String)> {
        let mut stmt = c
            .prepare("SELECT entity, key, field, value_json FROM catalog_changes ORDER BY id")
            .unwrap();
        stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap()
    }

    #[test]
    fn a_creation_is_one_change_with_the_whole_entity() {
        let c = conn();
        assert_eq!(record(&c, Entity::Item, 10, None, "Marie").unwrap(), 1);
        let rows = journal(&c);
        assert_eq!(rows.len(), 1);
        let (entity, key, field, value) = &rows[0];
        assert_eq!(
            (entity.as_str(), key.as_str(), field.as_str()),
            ("item", "pos-i10", "_create")
        );
        let value: Value = serde_json::from_str(value).unwrap();
        assert_eq!(value["category_key"], "pos-c1");
        assert_eq!(value["vat_takeaway"], "C");
        assert_eq!(value["active"], true);
        // Every field's clock points at the creation.
        let clocks: i64 = c
            .query_row(
                "SELECT COUNT(*) FROM catalog_field_clock WHERE key = 'pos-i10'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(clocks >= 13);
    }

    #[test]
    fn an_update_is_one_change_per_field_that_moved() {
        let c = conn();
        let before = prepare(&c, Entity::Item, 10).unwrap();
        c.execute_batch(
            "UPDATE menu_items SET price_cents = 700, vat_code_takeaway = NULL, active = 0
                WHERE id = 10;
             INSERT INTO translations (entity_type, entity_id, field, lang, value)
                VALUES ('menu_item', 10, 'name', 'zh', '三文鱼卷');",
        )
        .unwrap();
        assert_eq!(
            record(&c, Entity::Item, 10, before.as_ref(), "Marie").unwrap(),
            4
        );
        let fields: Vec<(String, String)> =
            journal(&c).into_iter().map(|(_, _, f, v)| (f, v)).collect();
        assert_eq!(
            fields,
            vec![
                ("active".into(), "false".into()),
                ("names.zh".into(), "\"三文鱼卷\"".into()),
                ("price_cents".into(), "700".into()),
                // No takeaway label: the eat-in one applies.
                ("vat_takeaway".into(), "\"B\"".into()),
            ]
        );
        // Nothing moved: nothing written.
        let again = prepare(&c, Entity::Item, 10).unwrap();
        assert_eq!(
            record(&c, Entity::Item, 10, again.as_ref(), "Marie").unwrap(),
            0
        );
    }

    #[test]
    fn the_gift_voucher_is_never_journalled() {
        let c = conn();
        assert!(prepare(&c, Entity::Item, 990_001).unwrap().is_none());
        assert!(
            prepare(&c, Entity::Category, SYSTEM_CATEGORY_ID)
                .unwrap()
                .is_none()
        );
        assert_eq!(record(&c, Entity::Item, 990_001, None, "Marie").unwrap(), 0);
        assert_eq!(journal(&c).len(), 0);
    }

    fn states(c: &Connection) -> Vec<(String, String, String, String)> {
        let mut stmt = c
            .prepare(
                "SELECT c.entity, c.key, c.field, s.state FROM catalog_changes c
                 JOIN catalog_change_state s ON s.change_id = c.change_id ORDER BY c.id",
            )
            .unwrap();
        stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap()
    }

    #[test]
    fn a_fields_changes_are_strictly_ordered_even_with_a_clock_ahead() {
        let c = conn();
        // The field's clock is an hour ahead (a dashboard edit, a clock
        // set back since): the next change still comes after it.
        let ahead = (chrono::Utc::now() + chrono::Duration::hours(1))
            .with_timezone(&chrono_tz::Europe::Brussels)
            .to_rfc3339_opts(SecondsFormat::Millis, false);
        c.execute(
            "INSERT INTO catalog_field_clock (entity, key, field, changed_at, change_id, origin)
             VALUES ('item', 'pos-i10', 'price_cents', ?1, 'd-1', 'dashboard')",
            params![ahead],
        )
        .unwrap();
        let mut last = chrono::DateTime::parse_from_rfc3339(&ahead).unwrap();
        for price in [700, 710, 720] {
            let before = prepare(&c, Entity::Item, 10).unwrap();
            c.execute(
                "UPDATE menu_items SET price_cents = ?1 WHERE id = 10",
                params![price],
            )
            .unwrap();
            record(&c, Entity::Item, 10, before.as_ref(), "Marie").unwrap();
            let at: String = c
                .query_row(
                    "SELECT changed_at FROM catalog_changes ORDER BY id DESC LIMIT 1",
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            let at = chrono::DateTime::parse_from_rfc3339(&at).unwrap();
            assert_eq!(at - last, chrono::Duration::milliseconds(1), "{price}");
            last = at;
        }
    }

    #[test]
    fn a_creation_is_on_sale_whatever_the_sold_out_state() {
        let c = conn();
        c.execute(
            "INSERT INTO menu_item_sold_out (menu_item_id, set_by) VALUES (10, '00000000097')",
            [],
        )
        .unwrap();
        let snapshot = prepare(&c, Entity::Item, 10).unwrap().unwrap();
        assert_eq!(snapshot.whole["available"], true);
        assert!(!snapshot.fields.contains_key("available"));
    }

    #[test]
    fn a_change_of_an_unknown_key_becomes_a_create_of_the_whole_entity() {
        let c = conn();
        c.execute_batch(
            "INSERT INTO modifier_groups (id, min_select, max_select, menu_item_id, active)
                VALUES (5, 0, 1, 10, 0);
             INSERT INTO modifiers (id, group_id, price_cents, sort_order, active)
                VALUES (7, 5, 50, 0, 1);",
        )
        .unwrap();
        // pili-api knows the category and the product, not the inactive
        // group nor its option.
        prepare(&c, Entity::Option, 7).unwrap();
        mark_known(&c, "category", "pos-c1").unwrap();
        mark_known(&c, "item", "pos-i10").unwrap();
        let before = prepare(&c, Entity::Option, 7).unwrap();
        c.execute("UPDATE modifiers SET price_cents = 80 WHERE id = 7", [])
            .unwrap();
        record(&c, Entity::Option, 7, before.as_ref(), "Marie").unwrap();
        let before = prepare(&c, Entity::Item, 10).unwrap();
        c.execute("UPDATE menu_items SET price_cents = 700 WHERE id = 10", [])
            .unwrap();
        record(&c, Entity::Item, 10, before.as_ref(), "Marie").unwrap();

        assert_eq!(promote_unknown(&c).unwrap(), 2);
        let rows = states(&c);
        let row = |e: &str, k: &str, f: &str, st: &str| {
            (e.to_string(), k.to_string(), f.to_string(), st.to_string())
        };
        assert_eq!(
            rows,
            vec![
                row("option", "pos-g5|pos-o7", "price_cents", "carried"),
                row("item", "pos-i10", "price_cents", "pending"),
                row("group", "pos-g5", "_create", "pending"),
                row("option", "pos-g5|pos-o7", "_create", "pending"),
            ],
            "the group first, then the option"
        );
        let option: Value = c
            .query_row(
                "SELECT value_json FROM catalog_changes WHERE key = 'pos-g5|pos-o7'
                 AND field = '_create'",
                [],
                |r| r.get::<_, String>(0),
            )
            .map(|v| serde_json::from_str(&v).unwrap())
            .unwrap();
        assert_eq!(option["price_cents"], 80, "the entity as it is now");
        assert_eq!(option["group_key"], "pos-g5");
        // Once: the creations are pending, nothing more to promote.
        assert_eq!(promote_unknown(&c).unwrap(), 0);
        // A _create whose parent pili-api does not know: the parent first.
        assert_eq!(
            created_keys(
                "item",
                "pos-i10",
                &json!({"groups": [{"key": "g", "options": [{"key": "o"}]}]})
            ),
            vec![
                ("item".to_string(), "pos-i10".to_string()),
                ("group".to_string(), "g".to_string()),
                ("option".to_string(), "o".to_string())
            ]
        );
    }

    #[test]
    fn a_new_product_in_an_unknown_category_brings_the_category_first() {
        let c = conn();
        c.execute_batch(
            "INSERT INTO categories (id, sort_order, active) VALUES (2, 1, 0);
             INSERT INTO menu_items (id, category_id, price_cents, vat_code, vat_category,
                    kitchen_printer, sort_order, active)
                VALUES (11, 2, 900, 'B', 'food', 1, 0, 1);",
        )
        .unwrap();
        mark_known(&c, "category", "pos-c1").unwrap();
        record(&c, Entity::Item, 11, None, "Marie").unwrap();
        assert_eq!(promote_unknown(&c).unwrap(), 2);
        let rows: Vec<(String, String, String)> = states(&c)
            .into_iter()
            .map(|(e, _, f, st)| (e, f, st))
            .collect();
        assert_eq!(
            rows,
            vec![
                ("item".into(), "_create".into(), "carried".into()),
                ("category".into(), "_create".into(), "pending".into()),
                ("item".into(), "_create".into(), "pending".into()),
            ]
        );
    }
}
