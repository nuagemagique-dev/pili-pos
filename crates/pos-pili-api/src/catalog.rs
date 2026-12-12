//! The catalog export: the local menu as the neutral
//! [`pos_catalog::Catalog`], sent to pili-api when staff press "Export
//! catalog" (never automatically, as the order hub's POS guide asks).
//!
//! The menu stays the POS's own; the export only reads it. Every
//! category, product, option group and option needs a stable key, the
//! key orders come back with: rows imported earlier keep their
//! `external_id`; a row made on the POS gets one when it is first saved
//! in the menu editor or first exported, whichever comes first
//! (`pos-c<id>`, `pos-i<id>`, `charge:pos-i<id>`, `pos-g<id>`,
//! `pos-g<group>|pos-o<id>`, [`crate::keys`]), written once and never
//! changed.
//!
//! Left out: deactivated rows and the system products (gift voucher).
//! A product sold out now is exported with `available: false` only while
//! online orders are switched on (sold-out belongs to the orders, section
//! 4 of the contract); otherwise every product is `available: true`.

use std::collections::BTreeMap;

use pos_catalog::{Catalog, Category, Choice, Group, Item, ItemKind, Names};
use pos_core::vat::VatCode;
use pos_db::queries::allergens::{self, Entity};
use rusqlite::{Connection, params};

use crate::client::Client;
use crate::errors::{ApiError, Result};
use crate::types::CatalogAccepted;

/// System rows (gift voucher) never leave the POS.
use crate::keys::SYSTEM_CATEGORY_ID;

/// Whether a whole catalog carries the sold-out state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SoldOut {
    /// Online orders on: a sold-out product is `available: false`.
    Sent,
    /// Online orders off: every product is `available: true`.
    Left,
}

impl SoldOut {
    /// What the online orders switch says.
    pub fn of(switch: &pos_hubrise::switch::Switch) -> Self {
        if switch.is_on() {
            Self::Sent
        } else {
            Self::Left
        }
    }
}

/// Give every row a key ([`crate::keys`]), then read the menu.
pub fn export(conn: &mut Connection, sold_out: SoldOut) -> Result<Catalog> {
    Ok(export_marked(conn, sold_out)?.catalog)
}

/// A catalog read for a `PUT /catalog`, with what the sync needs of the read.
#[derive(Debug, Clone, PartialEq)]
pub struct Marked {
    pub catalog: Catalog,
    /// The id of the last catalog change journalled when the menu was read
    /// (0 when none): the changes up to it are in this catalog.
    pub mark: i64,
    /// `exported_at` of the request: the instant of the read.
    pub exported_at: String,
    /// The `export_id` of the request, a UUID made for this read: pili-api
    /// echoes it, and names the export that made its first sync
    /// (`baseline_export_id`).
    pub export_id: String,
    /// The `sort_order` of every entity of `catalog` by (entity, key): the
    /// neutral shape has none, the `PUT` carries it beside each entity
    /// (pili-api gives a created entity 0 for a `sort_order` the export
    /// leaves out, and its first sync would bring that 0 back).
    pub sort_orders: BTreeMap<(crate::keys::Entity, String), i64>,
}

impl Marked {
    /// The `catalog` member the `PUT` carries: the neutral shape, with the
    /// `sort_order` of every entity.
    pub fn wire(&self) -> Result<serde_json::Value> {
        use crate::keys::Entity as E;
        let mut wire = serde_json::to_value(&self.catalog)?;
        let order = |entity: E, v: &mut serde_json::Value| {
            let key = v["key"].as_str().unwrap_or_default().to_string();
            if let Some(n) = self.sort_orders.get(&(entity, key)) {
                v["sort_order"] = (*n).into();
            }
        };
        for category in wire["categories"].as_array_mut().into_iter().flatten() {
            order(E::Category, category);
        }
        for item in wire["items"].as_array_mut().into_iter().flatten() {
            order(E::Item, item);
            for group in item["groups"].as_array_mut().into_iter().flatten() {
                order(E::Group, group);
                for option in group["options"].as_array_mut().into_iter().flatten() {
                    order(E::Option, option);
                }
            }
        }
        Ok(wire)
    }

    /// The bytes of the `catalog` member the `PUT` carries ([`Self::wire`]).
    pub fn catalog_bytes(&self) -> Result<Vec<u8>> {
        Ok(serde_json::to_vec(&self.wire()?)?)
    }
}

/// Hex SHA-256 of `bytes`.
pub fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    use std::fmt::Write as _;
    Sha256::digest(bytes)
        .iter()
        .fold(String::with_capacity(64), |mut hex, b| {
            let _ = write!(hex, "{b:02x}");
            hex
        })
}

/// [`export`], with the journal mark and `exported_at` taken in the same
/// read transaction.
pub fn export_marked(conn: &mut Connection, sold_out: SoldOut) -> Result<Marked> {
    let tx = conn.transaction()?;
    crate::keys::assign_all(&tx)?;
    let catalog = read(&tx, sold_out)?;
    let mark: i64 = tx.query_row(
        "SELECT COALESCE(MAX(id), 0) FROM catalog_changes",
        [],
        |r| r.get(0),
    )?;
    let exported_at = crate::changes::now();
    let sort_orders = sort_orders(&tx, &catalog)?;
    tx.commit()?;
    Ok(Marked {
        catalog,
        mark,
        exported_at,
        export_id: uuid::Uuid::new_v4().to_string(),
        sort_orders,
    })
}

/// The `sort_order` of every entity of `catalog`, read by its key.
pub fn sort_orders(
    conn: &Connection,
    catalog: &Catalog,
) -> Result<BTreeMap<(crate::keys::Entity, String), i64>> {
    let mut out = BTreeMap::new();
    for (entity, key) in keys_of(catalog) {
        let n: Option<i64> = conn
            .query_row(
                &format!(
                    "SELECT sort_order FROM {} WHERE external_id = ?1",
                    entity.table()
                ),
                params![key],
                |r| r.get(0),
            )
            .ok();
        if let Some(n) = n {
            out.insert((entity, key), n);
        }
    }
    Ok(out)
}

/// Every (entity, key) a catalog holds, nested groups and options
/// included.
pub fn keys_of(catalog: &Catalog) -> Vec<(crate::keys::Entity, String)> {
    use crate::keys::Entity as E;
    let mut out: Vec<(E, String)> = catalog
        .categories
        .iter()
        .map(|c| (E::Category, c.key.clone()))
        .collect();
    for item in &catalog.items {
        out.push((E::Item, item.key.clone()));
        for group in &item.groups {
            out.push((E::Group, group.key.clone()));
            for option in &group.options {
                out.push((E::Option, option.key.clone()));
            }
        }
    }
    out
}

pub(crate) fn names(conn: &Connection, entity: &str, id: i64) -> Result<Names> {
    let mut stmt = conn.prepare(
        "SELECT lang, value FROM translations
         WHERE entity_type = ?1 AND entity_id = ?2 AND field = 'name'",
    )?;
    let rows = stmt
        .query_map(params![entity, id], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<BTreeMap<String, String>>>()?;
    Ok(rows)
}

pub(crate) fn vat(code: &str) -> Result<VatCode> {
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

/// Read the active menu (keys already assigned). A sold-out product is
/// `available: false` only with [`SoldOut::Sent`].
pub fn read(conn: &Connection, sold_out: SoldOut) -> Result<Catalog> {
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
            available: available || sold_out == SoldOut::Left,
            groups: groups(conn, id)?,
            allergens: allergens::get(conn, Entity::MenuItem, id)?,
        });
    }
    Ok(catalog)
}

pub(crate) fn groups(conn: &Connection, item_id: i64) -> Result<Vec<Group>> {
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

/// A `PUT /catalog` body built once: the bytes sent, and the hex SHA-256
/// of the very slice of them that is the `catalog` member (what pili-api
/// answers as `catalog_sha256` when it got exactly these bytes).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Body {
    pub bytes: Vec<u8>,
    pub catalog_sha256: String,
}

/// Send a built body (`PUT /catalog`), as it is.
pub async fn push(client: &Client, body: Body) -> Result<CatalogAccepted> {
    let accepted: Option<CatalogAccepted> = client.put_raw_json("/catalog", body.bytes).await?;
    Ok(accepted.unwrap_or_default())
}

/// The body of a `PUT /catalog` ([`crate::types::CatalogExport`]) for a
/// read catalog, with its `export_id`, the `exported_at` of its read (the
/// snapshot instant pili-api stamps the POS's values with, step 6b Q2) and
/// `"publish": false`:
/// the `catalog` member ([`Marked::catalog_bytes`]) is written once, and
/// its SHA-256 is taken over the very bytes that go out.
pub fn body(sent: &Marked, pos_sw_version: &str) -> Result<Body> {
    let mut out = Vec::new();
    out.extend_from_slice(b"{\"export_id\":");
    out.extend(serde_json::to_vec(&sent.export_id)?);
    out.extend_from_slice(b",\"exported_at\":");
    out.extend(serde_json::to_vec(&sent.exported_at)?);
    out.extend_from_slice(b",\"pos_sw_version\":");
    out.extend(serde_json::to_vec(pos_sw_version)?);
    // Never a publish request: the baseline never publishes, and a `PUT`
    // that pili-api only stores (a first sync made meanwhile) must not
    // publish either. The POS asks for a publish with `POST
    // /catalog/publish` only, on a manager's request.
    out.extend_from_slice(b",\"publish\":false");
    out.extend_from_slice(b",\"catalog\":");
    let start = out.len();
    out.extend(sent.catalog_bytes()?);
    let catalog_sha256 = sha256_hex(&out[start..]);
    out.push(b'}');
    Ok(Body {
        bytes: out,
        catalog_sha256,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::CatalogExport;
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
        let first = export(&mut c, SoldOut::Sent).unwrap();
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
        assert_eq!(export(&mut c, SoldOut::Sent).unwrap(), first);
    }

    #[test]
    fn an_imported_key_is_kept_and_sold_out_is_unavailable() {
        let mut c = conn();
        c.execute_batch(
            "UPDATE menu_items SET external_id = 'sku-maki' WHERE id = 10;
             INSERT INTO menu_item_sold_out (menu_item_id, set_by) VALUES (10, '00000000097');",
        )
        .unwrap();
        let cat = export(&mut c, SoldOut::Sent).unwrap();
        assert_eq!(cat.items[0].key, "sku-maki");
        assert!(!cat.items[0].available);
        // Online orders off: sold-out stays out of the catalog.
        assert!(export(&mut c, SoldOut::Left).unwrap().items[0].available);
    }

    #[test]
    fn the_mark_and_exported_at_come_from_the_read() {
        let mut c = conn();
        let first = export_marked(&mut c, SoldOut::Sent).unwrap();
        assert_eq!(first.mark, 0);
        assert!(chrono::DateTime::parse_from_rfc3339(&first.exported_at).is_ok());
        let keys = keys_of(&first.catalog);
        assert!(keys.contains(&(crate::keys::Entity::Option, "pos-g5|pos-o7".into())));
        assert_eq!(keys.len(), 4, "category, product, group, option");
    }

    #[test]
    fn the_body_carries_the_export_id_and_the_exact_catalog_bytes() {
        let mut c = conn();
        let sent = export_marked(&mut c, SoldOut::Sent).unwrap();
        let built = body(&sent, "pili-pos/1.0").unwrap();
        let body = built.bytes;
        let parsed: CatalogExport = serde_json::from_slice(&body).unwrap();
        assert_eq!(parsed.export_id.as_deref(), Some(sent.export_id.as_str()));
        assert_eq!(parsed.publish, Some(false), "never a publish request");
        assert_eq!(parsed.exported_at, sent.exported_at);
        assert_eq!(parsed.catalog, sent.catalog);
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&body).unwrap()["catalog"]["items"][0]["sort_order"],
            0
        );
        let text = String::from_utf8(body).unwrap();
        let bytes = String::from_utf8(sent.catalog_bytes().unwrap()).unwrap();
        assert!(text.ends_with(&format!("\"catalog\":{bytes}}}")));
        assert_eq!(built.catalog_sha256, sha256_hex(bytes.as_bytes()));
        assert_eq!(built.catalog_sha256.len(), 64);
        assert!(uuid::Uuid::parse_str(&sent.export_id).is_ok());
    }

    #[test]
    fn the_gift_voucher_never_leaves() {
        let mut c = conn();
        let cat = export(&mut c, SoldOut::Sent).unwrap();
        assert!(cat.items.iter().all(|i| !i.key.starts_with("pili:")));
        assert!(cat.categories.iter().all(|k| k.key != "pili:system"));
    }
}
