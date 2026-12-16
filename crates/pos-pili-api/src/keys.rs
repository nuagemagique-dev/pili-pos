//! The stable keys of the menu: the one rule that gives a row made on the
//! POS its key, used by the catalog export and by the change journal.
//!
//! A row imported earlier keeps its `external_id`. A row made on the POS
//! gets `pos-c<id>` (category), `pos-i<id>` (product), `charge:pos-i<id>`
//! (charge), `pos-g<id>` (option group), `<group key>|pos-o<id>` (option),
//! written once, when the row is first saved in the menu editor or first
//! exported, whichever comes first, and never changed afterwards (only a
//! row without a key is ever written). The system rows (`pili:%`, the gift
//! voucher) already have theirs and never leave the POS.

use rusqlite::{Connection, OptionalExtension, params};

use crate::errors::Result;

/// The gift voucher's system category (migration 63).
pub const SYSTEM_CATEGORY_ID: i64 = 990_000;

/// A synced entity, as the contract names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Entity {
    Category,
    Item,
    Group,
    Option,
}

impl Entity {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Category => "category",
            Self::Item => "item",
            Self::Group => "group",
            Self::Option => "option",
        }
    }

    /// The contract's name back to the entity.
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "category" => Some(Self::Category),
            "item" => Some(Self::Item),
            "group" => Some(Self::Group),
            "option" => Some(Self::Option),
            _ => None,
        }
    }

    /// The table of the entity's rows.
    pub(crate) fn table(self) -> &'static str {
        match self {
            Self::Category => "categories",
            Self::Item => "menu_items",
            Self::Group => "modifier_groups",
            Self::Option => "modifiers",
        }
    }

    /// The key of a row without one, as an SQL expression over the row.
    fn key_expr(self) -> &'static str {
        match self {
            Self::Category => "'pos-c' || id",
            Self::Item => {
                "CASE kind WHEN 'charge' THEN 'charge:pos-i' || id ELSE 'pos-i' || id END"
            }
            Self::Group => "'pos-g' || id",
            Self::Option => {
                "(SELECT g.external_id FROM modifier_groups g WHERE g.id = modifiers.group_id)
                 || '|pos-o' || id"
            }
        }
    }

    /// Rows that never get a POS key (the system category).
    fn filter(self) -> &'static str {
        match self {
            Self::Category => "id <> 990000",
            _ => "1",
        }
    }
}

/// The parents' order: an option's key is made of its group's.
const ORDER: [Entity; 4] = [
    Entity::Category,
    Entity::Item,
    Entity::Group,
    Entity::Option,
];

/// Give every row without a key its key (all rows, active or not).
pub fn assign_all(conn: &Connection) -> Result<()> {
    for entity in ORDER {
        conn.execute(
            &format!(
                "UPDATE {} SET external_id = {} WHERE external_id IS NULL AND {}",
                entity.table(),
                entity.key_expr(),
                entity.filter()
            ),
            [],
        )?;
    }
    Ok(())
}

/// Give row `id` of `entity` its key if it has none (an option's group
/// first) and return it; `None` when the row does not exist.
pub fn assign(conn: &Connection, entity: Entity, id: i64) -> Result<Option<String>> {
    if entity == Entity::Option {
        let group: Option<i64> = conn
            .query_row(
                "SELECT group_id FROM modifiers WHERE id = ?1",
                params![id],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(group) = group {
            assign(conn, Entity::Group, group)?;
        }
    }
    conn.execute(
        &format!(
            "UPDATE {} SET external_id = {} WHERE id = ?1 AND external_id IS NULL AND {}",
            entity.table(),
            entity.key_expr(),
            entity.filter()
        ),
        params![id],
    )?;
    Ok(conn
        .query_row(
            &format!("SELECT external_id FROM {} WHERE id = ?1", entity.table()),
            params![id],
            |r| r.get::<_, Option<String>>(0),
        )
        .optional()?
        .flatten())
}

#[cfg(test)]
mod tests {
    use super::*;
    use pos_db::schema::run_migrations;

    fn conn() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        run_migrations(&c).unwrap();
        c.execute_batch(
            "INSERT INTO categories (id, sort_order, active) VALUES (1, 0, 1), (2, 1, 0);
             INSERT INTO menu_items (id, category_id, price_cents, vat_code, vat_category,
                    kitchen_printer, sort_order, active, kind, external_id)
                VALUES (10, 1, 650, 'B', 'food', 1, 0, 1, 'product', NULL),
                       (11, 2, 900, 'B', 'food', 1, 1, 0, 'charge', NULL),
                       (12, 1, 900, 'B', 'food', 1, 1, 1, 'product', 'sku-12');
             INSERT INTO modifier_groups (id, min_select, max_select, menu_item_id, active)
                VALUES (5, 0, 1, 10, 0), (6, 0, 1, 12, 1);
             INSERT INTO modifiers (id, group_id, price_cents, sort_order, active, external_id)
                VALUES (7, 5, 50, 0, 1, NULL), (8, 6, 0, 0, 1, 'imp|o8');",
        )
        .unwrap();
        c
    }

    fn key(c: &Connection, table: &str, id: i64) -> Option<String> {
        c.query_row(
            &format!("SELECT external_id FROM {table} WHERE id = ?1"),
            [id],
            |r| r.get(0),
        )
        .unwrap()
    }

    #[test]
    fn one_row_gets_the_same_key_the_export_gives_and_keeps_it() {
        let single = conn();
        assert_eq!(
            assign(&single, Entity::Option, 7).unwrap().as_deref(),
            Some("pos-g5|pos-o7"),
            "the group's key first, then the option's"
        );
        assert_eq!(
            key(&single, "modifier_groups", 5).as_deref(),
            Some("pos-g5")
        );
        assert_eq!(
            assign(&single, Entity::Item, 11).unwrap().as_deref(),
            Some("charge:pos-i11")
        );
        assert_eq!(
            assign(&single, Entity::Category, 2).unwrap().as_deref(),
            Some("pos-c2")
        );
        assert_eq!(
            assign(&single, Entity::Item, 12).unwrap().as_deref(),
            Some("sku-12")
        );
        assert_eq!(assign(&single, Entity::Item, 99).unwrap(), None);

        // The bulk rule gives the same keys as one row at a time,
        // inactive rows included, and imported keys stay. `single` only
        // ever goes through `assign`.
        let bulk = conn();
        assign_all(&bulk).unwrap();
        for (entity, id) in [
            (Entity::Category, 1),
            (Entity::Category, 2),
            (Entity::Item, 10),
            (Entity::Item, 11),
            (Entity::Item, 12),
            (Entity::Group, 5),
            (Entity::Group, 6),
            (Entity::Option, 7),
            (Entity::Option, 8),
        ] {
            let one = assign(&single, entity, id).unwrap();
            assert!(one.is_some(), "{entity:?} {id}");
            assert_eq!(one, key(&bulk, entity.table(), id), "{entity:?} {id}");
        }
        assert_eq!(key(&bulk, "modifiers", 8).as_deref(), Some("imp|o8"));

        // Never rewritten: a key stays even if its rule would now differ.
        bulk.execute("UPDATE menu_items SET kind = 'product' WHERE id = 11", [])
            .unwrap();
        assign_all(&bulk).unwrap();
        assert_eq!(
            assign(&bulk, Entity::Item, 11).unwrap().as_deref(),
            Some("charge:pos-i11")
        );
    }

    #[test]
    fn the_system_rows_keep_their_own_keys() {
        let c = conn();
        assign_all(&c).unwrap();
        assert_eq!(
            key(&c, "categories", SYSTEM_CATEGORY_ID).as_deref(),
            Some("pili:system")
        );
        assert_eq!(
            key(&c, "menu_items", 990_001).as_deref(),
            Some("pili:gift-voucher")
        );
    }
}
