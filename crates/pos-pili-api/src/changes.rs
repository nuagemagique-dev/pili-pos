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

use crate::catalog::{groups, names, vat};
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
    let changed_at = now();
    let Some(before) = before else {
        let change_id = append(
            conn,
            entity,
            &after.key,
            CREATE,
            &after.whole,
            author,
            &changed_at,
        )?;
        for field in after.fields.keys() {
            clock(conn, entity, &after.key, field, &changed_at, &change_id)?;
        }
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
        let change_id = append(conn, entity, &after.key, field, new, author, &changed_at)?;
        clock(conn, entity, &after.key, field, &changed_at, &change_id)?;
        written += 1;
    }
    Ok(written)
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
    bool,
);

fn item_row(conn: &Connection, id: i64) -> Result<ItemRow> {
    Ok(conn.query_row(
        "SELECT m.category_id, m.kind, m.code, m.price_cents, m.vat_code,
                COALESCE(m.vat_code_takeaway, m.vat_code), m.open_price, m.sold_by_weight,
                m.kitchen_printer, m.on_pos, m.sort_order, m.active,
                NOT EXISTS (SELECT 1 FROM menu_item_sold_out s WHERE s.menu_item_id = m.id
                            AND (s.until IS NULL OR s.until > datetime('now')))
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
                r.get(12)?,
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
    let (
        _,
        kind,
        code,
        price,
        vat_in,
        vat_out,
        open,
        weight,
        kitchen,
        on_pos,
        sort_order,
        active,
        available,
    ) = row;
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
        available,
        groups: groups(conn, id)?,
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
    // The options under it that already have a key (none on a creation).
    let options = groups(conn, item_id)?
        .into_iter()
        .find(|g| g.key == key)
        .map(|g| g.options)
        .unwrap_or_default();
    let whole = serde_json::to_value(Group {
        key: key.clone(),
        names,
        min,
        max,
        options,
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
}
