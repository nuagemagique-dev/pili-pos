//! The catalog export: the local menu as the neutral
//! [`pos_catalog::Catalog`], sent to pili-api when staff press "Export
//! catalog" (never automatically, as the order hub's POS guide asks).
//!
//! The menu stays the POS's own; the export only reads it. Every
//! category, product, option group and option needs a stable key, the
//! key orders come back with: rows imported earlier keep their
//! `external_id`; a row made on the POS gets one the first time it is
//! exported (`pos-c<id>`, `pos-i<id>`, `charge:pos-i<id>`, `pos-g<id>`,
//! `pos-g<group>|pos-o<id>`), written once and never changed.
//!
//! Left out: deactivated rows and the system products (gift voucher).
//! A product sold out now is exported with `available: false`.

use std::collections::BTreeMap;

use pos_catalog::{Catalog, Category, Choice, Group, Item, ItemKind, Names};
use pos_core::vat::VatCode;
use pos_db::queries::allergens::{self, Entity};
use rusqlite::{Connection, params};

use crate::client::Client;
use crate::errors::{ApiError, Result};
use crate::types::{CatalogAccepted, CatalogExport};

/// System rows (gift voucher) never leave the POS.
const SYSTEM_CATEGORY_ID: i64 = 990_000;

/// Give every exported row a key, then read the menu.
pub fn export(conn: &mut Connection) -> Result<Catalog> {
    let tx = conn.transaction()?;
    assign_keys(&tx)?;
    let catalog = read(&tx)?;
    tx.commit()?;
    Ok(catalog)
}

fn assign_keys(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "UPDATE categories SET external_id = 'pos-c' || id
            WHERE external_id IS NULL AND active = 1;
         UPDATE menu_items SET external_id =
                CASE kind WHEN 'charge' THEN 'charge:pos-i' || id ELSE 'pos-i' || id END
            WHERE external_id IS NULL AND active = 1;
         UPDATE modifier_groups SET external_id = 'pos-g' || id
            WHERE external_id IS NULL AND active = 1;
         UPDATE modifiers SET external_id =
                (SELECT g.external_id FROM modifier_groups g WHERE g.id = modifiers.group_id)
                || '|pos-o' || id
            WHERE external_id IS NULL AND active = 1;",
    )?;
    Ok(())
}

fn names(conn: &Connection, entity: &str, id: i64) -> Result<Names> {
    let mut stmt = conn.prepare(
        "SELECT lang, value FROM translations
         WHERE entity_type = ?1 AND entity_id = ?2 AND field = 'name'",
    )?;
    let rows = stmt
        .query_map(params![entity, id], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<BTreeMap<String, String>>>()?;
    Ok(rows)
}

fn vat(code: &str) -> Result<VatCode> {
    code.parse::<VatCode>()
        .map_err(|_| ApiError::Catalog(format!("VAT label {code:?}")))
}

type Row = (
    i64,
    String,
    String,
    String,
    Option<String>,
    i64,
    String,
    String,
    bool,
    bool,
    bool,
    bool,
    bool,
);

/// Read the active menu (keys already assigned).
pub fn read(conn: &Connection) -> Result<Catalog> {
    let mut catalog = Catalog::default();
    let mut stmt = conn.prepare(
        "SELECT id, external_id, hidden FROM categories
         WHERE active = 1 AND id <> ?1 AND external_id IS NOT NULL
         ORDER BY sort_order, id",
    )?;
    let cats: Vec<(i64, String, bool)> = stmt
        .query_map(params![SYSTEM_CATEGORY_ID], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })?
        .collect::<rusqlite::Result<_>>()?;
    for (id, key, hidden) in &cats {
        catalog.categories.push(Category {
            key: key.clone(),
            names: names(conn, "category", *id)?,
            visible: !hidden,
        });
    }

    let mut stmt = conn.prepare(
        "SELECT m.id, m.external_id, c.external_id, m.kind, m.code, m.price_cents,
                m.vat_code, COALESCE(m.vat_code_takeaway, m.vat_code), m.open_price,
                m.sold_by_weight, m.kitchen_printer, m.on_pos,
                NOT EXISTS (SELECT 1 FROM menu_item_sold_out s WHERE s.menu_item_id = m.id
                            AND (s.until IS NULL OR s.until > datetime('now')))
         FROM menu_items m JOIN categories c ON c.id = m.category_id
         WHERE m.active = 1 AND c.active = 1 AND c.id <> ?1
           AND m.external_id IS NOT NULL AND c.external_id IS NOT NULL
         ORDER BY c.sort_order, c.id, m.sort_order, m.id",
    )?;
    let rows: Vec<Row> = stmt
        .query_map(params![SYSTEM_CATEGORY_ID], |r| {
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
        })?
        .collect::<rusqlite::Result<_>>()?;
    for (
        id,
        key,
        category_key,
        kind,
        code,
        price,
        vat_in,
        vat_out,
        open,
        weight,
        kitchen,
        on_pos,
        available,
    ) in rows
    {
        catalog.items.push(Item {
            key,
            category_key,
            kind: if kind == "charge" {
                ItemKind::Charge
            } else {
                ItemKind::Product
            },
            names: names(conn, "menu_item", id)?,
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
            allergens: allergens::get(conn, Entity::MenuItem, id)?,
        });
    }
    Ok(catalog)
}

fn groups(conn: &Connection, item_id: i64) -> Result<Vec<Group>> {
    let mut stmt = conn.prepare(
        "SELECT id, external_id, min_select, max_select FROM modifier_groups
         WHERE menu_item_id = ?1 AND active = 1 AND external_id IS NOT NULL
         ORDER BY sort_order, id",
    )?;
    let rows: Vec<(i64, String, i64, i64)> = stmt
        .query_map(params![item_id], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
        })?
        .collect::<rusqlite::Result<_>>()?;
    let mut out = Vec::new();
    for (id, key, min, max) in rows {
        let mut stmt = conn.prepare(
            "SELECT id, external_id, price_cents FROM modifiers
             WHERE group_id = ?1 AND active = 1 AND external_id IS NOT NULL
             ORDER BY sort_order, id",
        )?;
        let opts: Vec<(i64, String, i64)> = stmt
            .query_map(params![id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<rusqlite::Result<_>>()?;
        let mut options = Vec::new();
        for (oid, okey, price) in opts {
            options.push(Choice {
                key: okey,
                names: names(conn, "modifier", oid)?,
                price_cents: price,
                available: true,
                allergens: allergens::get(conn, Entity::Modifier, oid)?,
            });
        }
        out.push(Group {
            key,
            names: names(conn, "modifier_group", id)?,
            min: u32::try_from(min.max(0)).unwrap_or(0),
            max: u32::try_from(max).ok(),
            options,
        });
    }
    Ok(out)
}

/// Send `catalog` (`PUT /catalog`).
pub async fn push(
    client: &Client,
    catalog: Catalog,
    pos_sw_version: &str,
) -> Result<CatalogAccepted> {
    let body = CatalogExport {
        exported_at: chrono::Utc::now().to_rfc3339(),
        pos_sw_version: pos_sw_version.to_string(),
        catalog,
    };
    let accepted: Option<CatalogAccepted> = client.put_json("/catalog", &body).await?;
    Ok(accepted.unwrap_or_default())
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
                VALUES (10, 1, 650, 'B', 'C', 'food', 1, 0, 1),
                       (11, 1, 900, 'B', 'C', 'food', 1, 1, 0);
             INSERT INTO translations (entity_type, entity_id, field, lang, value)
                VALUES ('menu_item', 10, 'name', 'fr', 'Maki saumon');
             INSERT INTO modifier_groups (id, min_select, max_select, menu_item_id)
                VALUES (5, 0, -1, 10);
             INSERT INTO modifiers (id, group_id, price_cents, sort_order) VALUES (7, 5, 50, 0);",
        )
        .unwrap();
        c
    }

    #[test]
    fn a_local_menu_gets_stable_keys_once() {
        let mut c = conn();
        let first = export(&mut c).unwrap();
        assert_eq!(first.categories[0].key, "pos-c1");
        assert_eq!(first.items.len(), 1, "the deactivated product is left out");
        let item = &first.items[0];
        assert_eq!(item.key, "pos-i10");
        assert_eq!(item.names["fr"], "Maki saumon");
        assert_eq!(
            (item.vat_eat_in, item.vat_takeaway),
            (VatCode::B, VatCode::C)
        );
        assert_eq!(item.groups[0].key, "pos-g5");
        assert_eq!(item.groups[0].max, None);
        assert_eq!(item.groups[0].options[0].key, "pos-g5|pos-o7");
        assert!(item.available);
        // Again: the same keys.
        assert_eq!(export(&mut c).unwrap(), first);
    }

    #[test]
    fn an_imported_key_is_kept_and_sold_out_is_unavailable() {
        let mut c = conn();
        c.execute_batch(
            "UPDATE menu_items SET external_id = 'sku-maki' WHERE id = 10;
             INSERT INTO menu_item_sold_out (menu_item_id, set_by) VALUES (10, '00000000097');",
        )
        .unwrap();
        let cat = export(&mut c).unwrap();
        assert_eq!(cat.items[0].key, "sku-maki");
        assert!(!cat.items[0].available);
    }

    #[test]
    fn the_gift_voucher_never_leaves() {
        let mut c = conn();
        let cat = export(&mut c).unwrap();
        assert!(cat.items.iter().all(|i| !i.key.starts_with("pili:")));
        assert!(cat.categories.iter().all(|k| k.key != "pili:system"));
    }
}
