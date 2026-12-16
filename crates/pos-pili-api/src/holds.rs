//! The POS keys waiting for a manual link in the dashboard and the POS
//! changes held for them (pili-api step 6b, Q1; migration 100).
//!
//! pili-api's first sync leaves an ambiguous match (a code carried by a
//! dashboard product with another name, two products of the same name)
//! waiting for the owner to link it in the dashboard. Its POS keys come in
//! `pending_keys` (the baseline answer of `PUT /catalog`, `GET /catalog`),
//! kept here in `catalog_pending_keys`. A change of such a key, or the
//! `_create` of a child under it, is answered `held` (reason
//! `manual_link`), and nothing of it is stored there: the POS keeps the
//! change pending and sends it again, the same `change_id` and
//! `changed_at`, once the key shows up in the feed (the link is recorded
//! there), and then gets its real outcome.
//!
//! A key not in the list but under a pending one (a group of a pending
//! product, an option of its group) is unknown to pili-api until the link:
//! the POS holds the changes of the descendants of a pending key before
//! sending them ([`waiting_on`]), as pili-api asks, so none of them comes
//! back `invalid` ("unknown group"), which would be final.
//!
//! A key leaves the list when a change of it comes in the feed
//! ([`release`]), when a change of it is applied or superseded, or when a
//! later list no longer holds it ([`replace`]). While changes are held the
//! worker reads `GET /catalog` again now and then ([`refresh_due`]) for the
//! list, in case the link shows in the feed under the dashboard's key only;
//! it reads it once anyway when it never did (a first sync made before
//! migration 100).
//!
//! An entity made on the POS whose `_create` is held is unknown to
//! pili-api as well: its later changes and its children's `_create`s are
//! held with it ([`waiting_on`]). So that a `_create` pili-api answers
//! `held` (a key the list did not name) holds its children before they go
//! out, a change goes in a later batch than the `_create` of an entity it
//! needs ([`needs`]): it never reaches pili-api in the same batch, where it
//! would be answered `invalid` (unknown entity), an answer pili-api may
//! keep for its `change_id`. Should a child still come back `invalid` in
//! the batch that held its parent, that answer is not taken as final: the
//! child is held with its parent (`catalog_sync::settle`).

use rusqlite::{Connection, OptionalExtension, params};

use crate::changes::CREATE;
use crate::errors::Result;
use crate::types::{CatalogChange, PendingKey, REASON_MANUAL_LINK};

/// How often the list is read again while changes are held (seconds).
pub const REFRESH_SECS: i64 = 15 * 60;

/// The list pili-api gave replaces the one kept. The held changes whose
/// key left it are due again.
pub fn replace(conn: &Connection, keys: &[PendingKey]) -> Result<()> {
    conn.execute("DELETE FROM catalog_pending_keys", [])?;
    for k in keys {
        if crate::keys::Entity::parse(&k.entity).is_none() || k.key.is_empty() {
            continue;
        }
        add(
            conn,
            &k.entity,
            &k.key,
            k.reason.as_deref().unwrap_or(REASON_MANUAL_LINK),
            k.message.as_deref(),
        )?;
    }
    conn.execute(
        "UPDATE catalog_sync_cursor
         SET pending_keys_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now') WHERE id = 1",
        [],
    )?;
    clear_stale(conn)?;
    Ok(())
}

/// `key` waits for a manual link (a `held` answer named it).
pub fn add(
    conn: &Connection,
    entity: &str,
    key: &str,
    reason: &str,
    message: Option<&str>,
) -> Result<()> {
    conn.execute(
        "INSERT INTO catalog_pending_keys (entity, key, reason, message) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(entity, key) DO UPDATE SET reason = excluded.reason,
             message = COALESCE(excluded.message, catalog_pending_keys.message)",
        params![entity, key, reason, message],
    )?;
    Ok(())
}

/// Whether `key` waits for a manual link.
pub fn is_pending(conn: &Connection, entity: &str, key: &str) -> Result<bool> {
    Ok(conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM catalog_pending_keys WHERE entity = ?1 AND key = ?2)",
        params![entity, key],
        |r| r.get(0),
    )?)
}

/// `key` is linked (it showed up in the feed, or a change of it went
/// through): it leaves the list, and the changes held for it are due
/// again. Returns how many changes were released.
pub fn release(conn: &Connection, entity: &str, key: &str) -> Result<usize> {
    let removed = conn.execute(
        "DELETE FROM catalog_pending_keys WHERE entity = ?1 AND key = ?2",
        params![entity, key],
    )?;
    if removed > 0 {
        tracing::info!(entity, key, "catalog key linked in the dashboard");
    }
    clear_stale(conn)
}

/// The held changes whose key is no longer pending are due again.
fn clear_stale(conn: &Connection) -> Result<usize> {
    Ok(conn.execute(
        "UPDATE catalog_change_state
         SET held_reason = NULL, held_entity = NULL, held_key = NULL
         WHERE state = 'pending' AND held_reason IS NOT NULL
           AND NOT EXISTS (SELECT 1 FROM catalog_pending_keys p
                           WHERE p.entity = catalog_change_state.held_entity
                             AND p.key = catalog_change_state.held_key)",
        [],
    )?)
}

/// Hold a pending change for the pending key (`entity`, `key`).
pub fn hold(
    conn: &Connection,
    change_id: &str,
    (entity, key): (&str, &str),
    reason: &str,
    message: Option<&str>,
) -> Result<()> {
    let message = message.map_or_else(
        || format!("waits for the manual link of {entity} {key} in the dashboard"),
        str::to_string,
    );
    conn.execute(
        "UPDATE catalog_change_state
         SET held_reason = ?2, held_entity = ?3, held_key = ?4, message = ?5
         WHERE change_id = ?1 AND state = 'pending'",
        params![change_id, reason, entity, key, message],
    )?;
    Ok(())
}

/// The held key of a pending change, if it is held.
pub fn held_for(conn: &Connection, change_id: &str) -> Result<Option<(String, String)>> {
    Ok(conn
        .query_row(
            "SELECT held_entity, held_key FROM catalog_change_state
             WHERE change_id = ?1 AND state = 'pending' AND held_reason IS NOT NULL",
            params![change_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?)
}

/// How many POS changes wait for a manual link.
pub fn held_count(conn: &Connection) -> Result<i64> {
    Ok(conn.query_row(
        "SELECT COUNT(*) FROM catalog_change_state s
         JOIN catalog_changes c ON c.change_id = s.change_id
         WHERE s.state = 'pending' AND c.origin = 'pos' AND s.held_reason IS NOT NULL",
        [],
        |r| r.get(0),
    )?)
}

/// Whether the worker reads `GET /catalog` for the list, once the first
/// sync is done: the list was never read (a database whose first sync was
/// made before migration 100 has none, held changes or not), or changes
/// are held and the list is older than [`REFRESH_SECS`].
pub fn refresh_due(conn: &Connection) -> Result<bool> {
    let held = held_count(conn)? > 0;
    Ok(conn.query_row(
        "SELECT baseline = 'done' AND (pending_keys_at IS NULL
             OR (?2 AND pending_keys_at <= strftime('%Y-%m-%dT%H:%M:%fZ', 'now', ?1)))
         FROM catalog_sync_cursor WHERE id = 1",
        params![format!("-{REFRESH_SECS} seconds"), held],
        |r| r.get(0),
    )?)
}

/// A pending key as the panel lists it.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct WaitingKey {
    pub entity: String,
    pub key: String,
    /// pili-api's message (which dashboard entry it could not tell apart).
    pub message: Option<String>,
}

/// The pending keys, at most `limit`.
pub fn list(conn: &Connection, limit: usize) -> Result<Vec<WaitingKey>> {
    let mut stmt = conn.prepare(
        "SELECT entity, key, message FROM catalog_pending_keys
         ORDER BY CASE entity WHEN 'category' THEN 0 WHEN 'item' THEN 1
                  WHEN 'group' THEN 2 ELSE 3 END, key LIMIT ?1",
    )?;
    let rows = stmt
        .query_map(params![i64::try_from(limit).unwrap_or(20)], |r| {
            Ok(WaitingKey {
                entity: r.get(0)?,
                key: r.get(1)?,
                message: r.get(2)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

/// The parent of a local entity, by key: a group's item, an option's group.
fn local_parent(conn: &Connection, entity: &str, key: &str) -> Result<Option<(String, String)>> {
    let (sql, parent) = match entity {
        "group" => (
            "SELECT m.external_id FROM modifier_groups g JOIN menu_items m ON m.id = g.menu_item_id
             WHERE g.external_id = ?1",
            "item",
        ),
        "option" => (
            "SELECT g.external_id FROM modifiers o JOIN modifier_groups g ON g.id = o.group_id
             WHERE o.external_id = ?1",
            "group",
        ),
        _ => return Ok(None),
    };
    Ok(conn
        .query_row(sql, params![key], |r| r.get::<_, Option<String>>(0))
        .optional()?
        .flatten()
        .map(|k| (parent.to_string(), k)))
}

/// The (entity, key) a change touches and every one it hangs from: the
/// entity itself, then for a `_create` the parent it names, for a
/// product's `category_key` the category it moves into, for a group its
/// product and for an option its group and that group's product. A
/// product's own category is not one of them: a linked product may sit in
/// a category that waits.
fn lineage(conn: &Connection, change: &CatalogChange) -> Result<Vec<(String, String)>> {
    let mut out = vec![(change.entity.clone(), change.key.clone())];
    let named = match (change.entity.as_str(), change.field.as_str()) {
        ("item", CREATE) => change.value["category_key"]
            .as_str()
            .map(|k| ("category".to_string(), k.to_string())),
        ("group", CREATE) => change.value["item_key"]
            .as_str()
            .map(|k| ("item".to_string(), k.to_string())),
        ("option", CREATE) => change.value["group_key"]
            .as_str()
            .map(|k| ("group".to_string(), k.to_string())),
        ("item", "category_key") => change
            .value
            .as_str()
            .map(|k| ("category".to_string(), k.to_string())),
        _ => None,
    };
    let mut next = match named {
        Some(parent) => Some(parent),
        None => local_parent(conn, &change.entity, &change.key)?,
    };
    while let Some((entity, key)) = next {
        next = local_parent(conn, &entity, &key)?;
        out.push((entity, key));
    }
    Ok(out)
}

/// The entities a change needs pili-api to know before it is judged: the
/// [`lineage`] without the change's own key for a `_create` (it makes that
/// key), with it otherwise. The push sends a change in a later batch than
/// the `_create` of any of them ([`crate::catalog_sync`]), so that a parent
/// answered `held` holds its children before they go out, rather than
/// pili-api answering them `invalid` (and keeping that answer for their
/// `change_id`).
pub fn needs(conn: &Connection, change: &CatalogChange) -> Result<Vec<(String, String)>> {
    let mut out = lineage(conn, change)?;
    if change.field == CREATE {
        out.remove(0);
    }
    Ok(out)
}

/// The pending key a change waits for, if any: its own, or one it hangs
/// from ([`lineage`]); or the key a held `_create` of one of them waits
/// for. An entity made on the POS whose `_create` is held (its parent waits
/// for a link) is unknown to pili-api until that `_create` goes through:
/// its later field changes and the `_create`s of its groups and options
/// wait with it (recursively: an option under a group whose `_create` is
/// held waits too), else they would come back `invalid` for good.
pub fn waiting_on(conn: &Connection, change: &CatalogChange) -> Result<Option<(String, String)>> {
    for (entity, key) in lineage(conn, change)? {
        if is_pending(conn, &entity, &key)? {
            return Ok(Some((entity, key)));
        }
        if let Some(held) = held_create(conn, &entity, &key, &change.change_id)? {
            return Ok(Some(held));
        }
    }
    Ok(None)
}

/// The key the pending `_create` of (`entity`, `key`) is held for, if it
/// is held (`except`: the change being judged, never its own reason).
fn held_create(
    conn: &Connection,
    entity: &str,
    key: &str,
    except: &str,
) -> Result<Option<(String, String)>> {
    Ok(conn
        .query_row(
            "SELECT s.held_entity, s.held_key FROM catalog_changes c
             JOIN catalog_change_state s ON s.change_id = c.change_id
             WHERE c.origin = 'pos' AND c.entity = ?1 AND c.key = ?2 AND c.field = ?3
               AND c.change_id <> ?4 AND s.state = 'pending' AND s.held_reason IS NOT NULL
               AND s.held_entity IS NOT NULL AND s.held_key IS NOT NULL
             ORDER BY c.id LIMIT 1",
            params![entity, key, CREATE, except],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?)
}

/// The key a `held` answer stands for: the pending one the change hangs
/// from, else the parent a `_create` names (pili-api holds a `_create` for
/// its parent), else the change's own key.
pub fn held_key(conn: &Connection, change: &CatalogChange) -> Result<(String, String)> {
    if let Some(found) = waiting_on(conn, change)? {
        return Ok(found);
    }
    let lineage = lineage(conn, change)?;
    if change.field == CREATE
        && let Some(parent) = lineage.get(1)
    {
        return Ok(parent.clone());
    }
    Ok((change.entity.clone(), change.key.clone()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use pos_db::schema::run_migrations;
    use serde_json::json;

    fn conn() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        run_migrations(&c).unwrap();
        c.execute_batch(
            "INSERT INTO categories (id, sort_order, active, external_id) VALUES (1, 0, 1, 'pos-c1');
             INSERT INTO menu_items (id, category_id, price_cents, vat_code, external_id)
                VALUES (10, 1, 650, 'B', 'pos-i10');
             INSERT INTO modifier_groups (id, min_select, max_select, menu_item_id, external_id)
                VALUES (5, 0, 1, 10, 'pos-g5');
             INSERT INTO modifiers (id, group_id, price_cents, sort_order, external_id)
                VALUES (7, 5, 0, 0, 'pos-g5|pos-o7');",
        )
        .unwrap();
        c
    }

    fn change(entity: &str, key: &str, field: &str, value: serde_json::Value) -> CatalogChange {
        CatalogChange {
            change_id: "c".into(),
            origin: "pos".into(),
            author: "M".into(),
            entity: entity.into(),
            key: key.into(),
            field: field.into(),
            value,
            changed_at: "2026-12-12T18:00:00.000+01:00".into(),
        }
    }

    /// Journal a pending POS change `id`.
    fn journal(c: &Connection, id: &str, entity: &str, key: &str, field: &str, value: &str) {
        c.execute(
            "INSERT INTO catalog_changes
                (change_id, origin, author, entity, key, field, value_json, changed_at)
             VALUES (?1, 'pos', 'M', ?2, ?3, ?4, ?5, '2026-12-12T18:00:00.000+01:00')",
            params![id, entity, key, field, value],
        )
        .unwrap();
        c.execute(
            "INSERT INTO catalog_change_state (change_id) VALUES (?1)",
            params![id],
        )
        .unwrap();
    }

    /// An entity whose `_create` is held: its field changes and its
    /// children's `_create`s (and their children's) wait for the same key.
    #[test]
    fn the_children_of_a_held_create_wait_for_its_key() {
        let c = conn();
        let category = ("category".to_string(), "pos-c1".to_string());
        replace(
            &c,
            &[PendingKey {
                entity: "category".into(),
                key: "pos-c1".into(),
                reason: None,
                message: None,
            }],
        )
        .unwrap();
        journal(
            &c,
            "create-i10",
            "item",
            "pos-i10",
            CREATE,
            r#"{"category_key":"pos-c1"}"#,
        );
        let create = change("item", "pos-i10", CREATE, json!({"category_key": "pos-c1"}));
        // Not held yet: the field change goes (a product's category is not
        // in its lineage).
        let price = change("item", "pos-i10", "price_cents", json!(480));
        assert_eq!(waiting_on(&c, &price).unwrap(), None);
        let mut held = create;
        held.change_id = "create-i10".into();
        assert_eq!(waiting_on(&c, &held).unwrap(), Some(category.clone()));
        hold(
            &c,
            "create-i10",
            ("category", "pos-c1"),
            REASON_MANUAL_LINK,
            None,
        )
        .unwrap();
        assert_eq!(waiting_on(&c, &price).unwrap(), Some(category.clone()));
        let group = change("group", "pos-g5", CREATE, json!({"item_key": "pos-i10"}));
        assert_eq!(waiting_on(&c, &group).unwrap(), Some(category.clone()));
        // An option under the group, through the group's held `_create`
        // too (the group is held for the category).
        journal(
            &c,
            "create-g5",
            "group",
            "pos-g5",
            CREATE,
            r#"{"item_key":"pos-i10"}"#,
        );
        hold(
            &c,
            "create-g5",
            ("category", "pos-c1"),
            REASON_MANUAL_LINK,
            None,
        )
        .unwrap();
        let option = change("option", "pos-g5|pos-o7", "price_cents", json!(5));
        assert_eq!(waiting_on(&c, &option).unwrap(), Some(category));
        // The link: every hold is cleared, nothing waits.
        release(&c, "category", "pos-c1").unwrap();
        assert_eq!(waiting_on(&c, &price).unwrap(), None);
        assert_eq!(waiting_on(&c, &option).unwrap(), None);
    }

    /// The list is read once the first sync is done when it never was (an
    /// upgraded database), held changes or not; then only while changes
    /// are held and it is old.
    #[test]
    fn a_list_never_read_is_due_once_the_first_sync_is_done() {
        let c = conn();
        assert!(!refresh_due(&c).unwrap(), "no first sync yet");
        c.execute(
            "UPDATE catalog_sync_cursor SET baseline = 'done' WHERE id = 1",
            [],
        )
        .unwrap();
        assert_eq!(held_count(&c).unwrap(), 0);
        assert!(refresh_due(&c).unwrap(), "never read: due");
        replace(&c, &[]).unwrap();
        assert!(!refresh_due(&c).unwrap(), "read just now");
        c.execute(
            "UPDATE catalog_sync_cursor SET pending_keys_at = '2020-01-01T00:00:00.000Z'",
            [],
        )
        .unwrap();
        assert!(!refresh_due(&c).unwrap(), "old, but nothing held");
        journal(&c, "p", "item", "pos-i10", "price_cents", "5");
        hold(&c, "p", ("item", "pos-i10"), REASON_MANUAL_LINK, None).unwrap();
        assert!(refresh_due(&c).unwrap(), "old and changes held");
    }

    #[test]
    fn a_descendant_of_a_pending_key_waits_for_it() {
        let c = conn();
        let pending = PendingKey {
            entity: "item".into(),
            key: "pos-i10".into(),
            reason: Some("manual_link".into()),
            message: None,
        };
        replace(&c, &[pending]).unwrap();
        let item = ("item".to_string(), "pos-i10".to_string());
        assert_eq!(
            waiting_on(
                &c,
                &change("option", "pos-g5|pos-o7", "price_cents", json!(5))
            )
            .unwrap(),
            Some(item.clone())
        );
        assert_eq!(
            waiting_on(
                &c,
                &change("group", "pos-g9", CREATE, json!({"item_key": "pos-i10"}))
            )
            .unwrap(),
            Some(item.clone())
        );
        assert_eq!(
            waiting_on(&c, &change("category", "pos-c1", "sort_order", json!(2))).unwrap(),
            None
        );
        // A `_create` held by pili-api stands for its parent.
        replace(&c, &[]).unwrap();
        assert_eq!(
            held_key(
                &c,
                &change("group", "pos-g9", CREATE, json!({"item_key": "pos-i10"}))
            )
            .unwrap(),
            item
        );
        assert_eq!(
            held_key(&c, &change("item", "pos-i10", "price_cents", json!(1))).unwrap(),
            ("item".to_string(), "pos-i10".to_string())
        );
    }
}
