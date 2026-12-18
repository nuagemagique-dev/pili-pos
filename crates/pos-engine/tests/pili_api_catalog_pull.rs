//! The two-way catalog sync, the dashboard's side (contract v1.1, section 5; step 3): the
//! catalog pass pulls `GET /catalog/changes` after its push and applies each change, last write
//! wins per field (a tie goes to the dashboard), through the menu editor's rules; at the first
//! sync onto a catalog pili-api already holds, `GET /catalog` is merged first.

#![cfg(feature = "hubrise")]
#![expect(
    clippy::unwrap_used,
    reason = "test code: a failed setup is the test's failure"
)]

use pos_engine_testkit as common;

use common::TestApp;
use common::pili_api::{
    PiliApiMock, catalog_sync_due_now, connected_app, record_events, sync_catalog,
};
use pos_core::order::OrderType;
use pos_core::user::UserRole;
use pos_engine::commands::checkout::{CheckoutPaymentMethod, do_checkout};
use pos_engine::commands::errors;
use pos_engine::commands::hubrise::{do_export_catalog, do_pull_online_orders, outbox_ctx};
use pos_engine::commands::menu_admin::{
    SaveCategoryInput, SaveModifierGroupInput, SaveModifierInput, SaveProductInput,
    do_menu_admin_get, do_menu_save_category, do_menu_save_modifier, do_menu_save_modifier_group,
    do_menu_save_product,
};
use pos_engine::commands::order::{
    AddOrderLineInput, CreateOrderInput, do_add_order_line, do_create_order,
    do_update_order_line_quantity,
};
use pos_pili_api::catalog_sync::{Baseline, cursor};
use serde_json::{Value, json};

const MANAGER: &str = "85073003328";

async fn app() -> (TestApp, tempfile::TempDir, PiliApiMock) {
    let (app, dir, mock) = connected_app().await;
    app.login_as(MANAGER, UserRole::Admin);
    (app, dir, mock)
}

/// An app whose baseline is done (pili-api had no catalog). The same pass
/// read the feed from the baseline's `changes_version`, the head BEFORE the
/// first sync's own changes: their replay (a `_create` of every entity the
/// export held) writes nothing, keeps no conflict and leaves every POS
/// clock as it was.
async fn synced() -> (TestApp, tempfile::TempDir, PiliApiMock) {
    let (app, dir, mock) = app().await;
    let clocks = |app: &TestApp| -> Vec<(String, String, String, String)> {
        let db = app.state.db.lock().unwrap();
        let mut stmt = db
            .prepare(
                "SELECT entity, key, field, changed_at FROM catalog_field_clock
                 ORDER BY entity, key, field",
            )
            .unwrap();
        stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap()
    };
    let before = clocks(&app);
    let report = sync_catalog(&app).await;
    assert!(report.baseline_sent, "{report:?}");
    let replayed = mock.catalog_feed().len();
    assert!(replayed > 0);
    assert_eq!(
        (
            report.remote_same,
            report.remote_applied,
            report.remote_superseded,
            report.remote_rejected,
            report.remote_held
        ),
        (replayed, 0, 0, 0, 0),
        "{report:?}"
    );
    assert_eq!(clocks(&app), before, "the replay sets no clock");
    let quiet: i64 = query(
        &app,
        "SELECT COUNT(*) FROM catalog_change_state WHERE state <> 'applied'
         AND change_id IN (SELECT change_id FROM catalog_changes WHERE origin = 'dashboard')",
        [],
    );
    assert_eq!(quiet, 0);
    (app, dir, mock)
}

fn query<T: rusqlite::types::FromSql>(app: &TestApp, sql: &str, p: impl rusqlite::Params) -> T {
    app.state
        .db
        .lock()
        .unwrap()
        .query_row(sql, p, |r| r.get(0))
        .unwrap()
}

/// The first `n` products of the seeded menu the editor can change: (id, key).
fn seeded_products(app: &TestApp, n: usize) -> Vec<(i64, String)> {
    let db = app.state.db.lock().unwrap();
    let mut stmt = db
        .prepare(
            "SELECT m.id, m.external_id FROM menu_items m JOIN categories c ON c.id = m.category_id
             WHERE m.kind = 'product' AND m.on_pos = 1 AND m.active = 1 AND c.hidden = 0
               AND c.active = 1 AND m.external_id NOT LIKE 'pili:%' ORDER BY m.id",
        )
        .unwrap();
    let all: Vec<(i64, String)> = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    assert!(all.len() >= n, "the seed has {} products", all.len());
    all.into_iter().take(n).collect()
}

fn seeded_product(app: &TestApp) -> (i64, String) {
    seeded_products(app, 1).remove(0)
}

fn category_key_of(app: &TestApp, product: i64) -> String {
    query(
        app,
        "SELECT c.external_id FROM menu_items m JOIN categories c ON c.id = m.category_id
         WHERE m.id = ?1",
        [product],
    )
}

fn price(app: &TestApp, id: i64) -> i64 {
    query(
        app,
        "SELECT price_cents FROM menu_items WHERE id = ?1",
        [id],
    )
}

fn product_input(app: &TestApp, id: i64) -> SaveProductInput {
    let menu = do_menu_admin_get(&app.state).unwrap();
    let p = menu.products.iter().find(|p| p.id == id).unwrap();
    SaveProductInput {
        id: Some(p.id),
        category_id: p.category_id,
        names: p.names.clone(),
        price_cents: p.price_cents,
        vat_code: p.vat_code.clone(),
        vat_code_takeaway: p.vat_code_takeaway.clone(),
        kitchen_printer: p.kitchen_printer,
        code: p.code.clone(),
        open_price: p.open_price,
        sold_by_weight: p.sold_by_weight,
        scale_tare_grams: p.scale_tare_grams,
        sort_order: p.sort_order,
        active: p.active,
        base: None,
    }
}

fn set_price(app: &TestApp, id: i64, cents: i64) {
    let mut input = product_input(app, id);
    input.price_cents = cents;
    do_menu_save_product(&app.state, input).unwrap();
}

/// The journal's pulled changes of `key`: (field, state, message).
fn pulled(app: &TestApp, key: &str) -> Vec<(String, String, Option<String>)> {
    let db = app.state.db.lock().unwrap();
    let mut stmt = db
        .prepare(
            "SELECT c.field, s.state, s.message FROM catalog_changes c
             JOIN catalog_change_state s ON s.change_id = c.change_id
             WHERE c.origin = 'dashboard' AND c.key = ?1 AND c.author <> 'first sync'
             ORDER BY c.id",
        )
        .unwrap();
    stmt.query_map([key], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap()
}

/// The last local change of `id`'s price: its `changed_at`.
fn last_local_change(app: &TestApp) -> String {
    query(
        app,
        "SELECT changed_at FROM catalog_changes WHERE origin = 'pos' ORDER BY id DESC LIMIT 1",
        [],
    )
}

/// The product of `key` in pili-api's merged catalog.
fn merged_item(mock: &PiliApiMock, key: &str) -> Value {
    mock.inner().catalog.current.as_ref().unwrap()["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["key"] == json!(key))
        .cloned()
        .unwrap_or(Value::Null)
}

/// The value pili-api holds for one field: the value of its last applied change, else the field
/// of the entity in its merged catalog.
fn remote_field(mock: &PiliApiMock, entity: &str, key: &str, field: &str) -> Option<Value> {
    let inner = mock.inner();
    if let Some(clock) =
        inner
            .catalog
            .clocks
            .get(&(entity.to_string(), key.to_string(), field.to_string()))
    {
        return Some(clock.value.clone());
    }
    let obj = remote_entity(inner.catalog.current.as_ref()?, entity, key)?;
    match field.strip_prefix("names.") {
        Some(lang) => Some(obj["names"][lang].clone()),
        None => obj.get(field).cloned(),
    }
}

/// An entity of pili-api's merged catalog by its key.
fn remote_entity(catalog: &Value, entity: &str, key: &str) -> Option<Value> {
    let list = |v: &Value, field: &str| v[field].as_array().cloned().unwrap_or_default();
    let mut all = Vec::new();
    for c in list(catalog, "categories") {
        all.push(("category", c));
    }
    for i in list(catalog, "items") {
        for g in list(&i, "groups") {
            for o in list(&g, "options") {
                all.push(("option", o));
            }
            all.push(("group", g));
        }
        all.push(("item", i));
    }
    all.into_iter()
        .find(|(e, v)| *e == entity && v["key"] == json!(key))
        .map(|(_, v)| v)
}

/// The two sides hold the same menu: every synced field of every entity both have (categories,
/// products, groups and options, hidden ones included: names, prices, VAT labels, category,
/// `active`, `sort_order`, code, allergens, ...), as the POS's journal reads it against pili-api's
/// value of the field.
fn assert_converged(app: &TestApp, mock: &PiliApiMock) {
    use pos_pili_api::keys::Entity;
    let local: Vec<(Entity, String, std::collections::BTreeMap<String, Value>)> = {
        let db = app.state.db.lock().unwrap();
        let mut out = Vec::new();
        for (entity, table) in [
            (Entity::Category, "categories"),
            (Entity::Item, "menu_items"),
            (Entity::Group, "modifier_groups"),
            (Entity::Option, "modifiers"),
        ] {
            let ids: Vec<i64> = db
                .prepare(&format!(
                    "SELECT id FROM {table} WHERE external_id IS NOT NULL
                     AND external_id NOT LIKE 'pili:%' ORDER BY id"
                ))
                .unwrap()
                .query_map([], |r| r.get(0))
                .unwrap()
                .collect::<rusqlite::Result<_>>()
                .unwrap();
            for id in ids {
                if let Some(snap) = pos_pili_api::changes::prepare(&db, entity, id).unwrap() {
                    out.push((entity, snap.key, snap.fields));
                }
            }
        }
        out
    };
    let mut compared = std::collections::BTreeSet::new();
    for (entity, key, fields) in &local {
        let known = mock
            .inner()
            .catalog
            .known
            .contains(&(entity.as_str().to_string(), key.clone()));
        if !known {
            continue;
        }
        for (field, mine) in fields {
            let Some(remote) = remote_field(mock, entity.as_str(), key, field) else {
                continue;
            };
            assert_eq!(&remote, mine, "{} {key} {field}", entity.as_str());
            compared.insert(entity.as_str());
        }
        // A language pili-api holds and the POS lacks is a difference too.
        let current = mock.inner().catalog.current.clone();
        if let Some(obj) = current.and_then(|c| remote_entity(&c, entity.as_str(), key))
            && let Some(names) = obj["names"].as_object()
        {
            for lang in names.keys() {
                let field = format!("names.{lang}");
                let remote = remote_field(mock, entity.as_str(), key, &field).unwrap();
                let mine = fields.get(&field).cloned().unwrap_or(Value::Null);
                assert_eq!(remote, mine, "{} {key} {field}", entity.as_str());
            }
        }
    }
    assert!(
        compared.contains("item") && compared.contains("category"),
        "{compared:?}"
    );
}

fn menu_log(app: &TestApp, id: i64) -> Vec<(String, Option<String>, String, String)> {
    let db = app.state.db.lock().unwrap();
    let mut stmt = db
        .prepare(
            "SELECT action, before_json, after_json, changed_by FROM menu_change_log
             WHERE entity_type = 'product' AND entity_id = ?1 ORDER BY id",
        )
        .unwrap();
    stmt.query_map([id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap()
}

#[tokio::test]
async fn a_dashboard_price_change_is_applied_and_logged() {
    let (app, _dir, mock) = synced().await;
    let (id, key) = seeded_product(&app);
    let before = price(&app, id);
    let result = mock.dashboard_change(json!({ "entity": "item", "key": key,
        "field": "price_cents", "value": 1250, "author": "Marie" }));
    assert_eq!(result["outcome"], "applied");

    let report = sync_catalog(&app).await;
    assert_eq!(report.remote_applied, 1, "{report:?}");
    assert_eq!(price(&app, id), 1250);
    let log = menu_log(&app, id);
    let (action, before_json, after_json, by) = log.last().unwrap();
    assert_eq!((action.as_str(), by.as_str()), ("update", "pili-api:Marie"));
    let before_json: Value = serde_json::from_str(before_json.as_deref().unwrap()).unwrap();
    let after_json: Value = serde_json::from_str(after_json).unwrap();
    assert_eq!(before_json["price_cents"], before);
    assert_eq!(after_json["price_cents"], 1250);
    assert_eq!(
        pulled(&app, &key),
        vec![("price_cents".into(), "applied".into(), None)]
    );
    let state = cursor(&app.state.db.lock().unwrap()).unwrap();
    assert_eq!(state.changes_version, Some(mock.inner().catalog.head));
    // Applied locally, never pushed back.
    assert_eq!(
        pos_pili_api::catalog_sync::pending_count(&app.state.db.lock().unwrap()).unwrap(),
        0
    );
    assert_eq!(mock.requests("POST", "/catalog/changes").len(), 0);
}

#[tokio::test]
async fn an_older_dashboard_change_loses_to_a_newer_local_edit_and_both_sides_converge() {
    let (app, _dir, mock) = synced().await;
    let (id, key) = seeded_product(&app);
    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    let dashboard_at = chrono::Utc::now().to_rfc3339();
    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    set_price(&app, id, 700);
    // The dashboard's edit is older than the local one but newer than the baseline: pili-api
    // takes it.
    let result = mock.dashboard_change(json!({ "entity": "item", "key": key,
        "field": "price_cents", "value": 900, "changed_at": dashboard_at }));
    assert_eq!(result["outcome"], "applied");
    assert_eq!(merged_item(&mock, &key)["price_cents"], 900);

    // The push fails: the pull judges the dashboard's change first.
    mock.fault("POST", "/catalog/changes", 503, Some(1));
    let report = sync_catalog(&app).await;
    assert_eq!(
        (
            report.retried,
            report.remote_superseded,
            report.remote_applied
        ),
        (1, 1, 0),
        "{report:?}"
    );
    assert_eq!(price(&app, id), 700, "the local edit stands");
    assert_eq!(pulled(&app, &key)[0].1, "superseded");

    // Then the local edit goes out and wins there too.
    catalog_sync_due_now(&app);
    let report = sync_catalog(&app).await;
    assert_eq!(report.applied, 1, "{report:?}");
    assert_eq!(
        report.remote_skipped, 1,
        "its own change comes back in the feed"
    );
    assert_eq!(merged_item(&mock, &key)["price_cents"], 700);
    assert_converged(&app, &mock);
}

#[tokio::test]
async fn on_a_tie_the_dashboard_wins_on_both_sides() {
    let (app, _dir, mock) = synced().await;
    let (id, key) = seeded_product(&app);
    set_price(&app, id, 800);
    let at = last_local_change(&app);
    mock.fault("POST", "/catalog/changes", 503, Some(1));
    mock.dashboard_change(json!({ "entity": "item", "key": key,
        "field": "price_cents", "value": 850, "changed_at": at }));

    let report = sync_catalog(&app).await;
    assert_eq!(report.remote_applied, 1, "{report:?}");
    assert_eq!(price(&app, id), 850);

    catalog_sync_due_now(&app);
    let report = sync_catalog(&app).await;
    assert_eq!(report.superseded, 1, "{report:?}");
    assert_eq!(merged_item(&mock, &key)["price_cents"], 850);
    assert_converged(&app, &mock);
}

#[tokio::test]
async fn a_dashboard_product_is_created_sold_online_only() {
    let (app, _dir, mock) = synced().await;
    let (seeded, _) = seeded_product(&app);
    let category = category_key_of(&app, seeded);
    // Each child is its own `_create`, parent first (pili-api refuses nested
    // children).
    let value = json!({ "key": "d-poke", "category_key": category, "kind": "product",
        "names": { "fr": "Poke bowl", "zh": "波奇饭" }, "price_cents": 1350,
        "vat_eat_in": "B", "vat_takeaway": "C", "open_price": false, "kitchen": true,
        "on_pos": false, "available": true, "groups": [] });
    for (entity, key, value) in [
        ("item", "d-poke", value),
        (
            "group",
            "d-sauce",
            json!({ "key": "d-sauce", "item_key": "d-poke",
            "names": { "fr": "Sauce" }, "min": 0, "max": 1, "options": [] }),
        ),
        (
            "option",
            "d-soja",
            json!({ "key": "d-soja", "group_key": "d-sauce",
            "names": { "fr": "Soja" }, "price_cents": 50, "available": true }),
        ),
    ] {
        let result = mock.dashboard_change(json!({ "entity": entity, "key": key,
            "field": "_create", "value": value }));
        assert_eq!(result["outcome"], "applied", "{result}");
    }

    let report = sync_catalog(&app).await;
    assert_eq!(report.remote_applied, 3, "{report:?}");
    let (id, on_pos, vat_takeaway): (i64, bool, String) = app
        .state
        .db
        .lock()
        .unwrap()
        .query_row(
            "SELECT id, on_pos, vat_code_takeaway FROM menu_items WHERE external_id = 'd-poke'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap();
    assert!(
        !on_pos,
        "sold online only until someone puts it on the till"
    );
    assert_eq!(price(&app, id), 1350);
    assert_eq!(vat_takeaway, "C");
    let option_price: i64 = query(
        &app,
        "SELECT price_cents FROM modifiers WHERE external_id = 'd-soja'",
        [],
    );
    assert_eq!(option_price, 50);
    assert_eq!(menu_log(&app, id)[0].0, "create");
    // Not on the till's grid.
    assert!(
        !do_menu_admin_get(&app.state)
            .unwrap()
            .products
            .iter()
            .any(|p| p.id == id)
    );
    // Every field of what it made has its clock; pili-api knows the nested keys.
    let clocks: i64 = query(
        &app,
        "SELECT COUNT(*) FROM catalog_field_clock WHERE key IN ('d-poke', 'd-sauce', 'd-soja')",
        [],
    );
    assert!(clocks >= 15, "{clocks}");
    assert!(
        pos_pili_api::changes::is_known(&app.state.db.lock().unwrap(), "option", "d-soja").unwrap()
    );
    // A later local edit of it is a plain field change, not a `_create`.
    let journal_before: i64 = query(&app, "SELECT COUNT(*) FROM catalog_changes", []);
    assert!(journal_before >= 1);
}

#[tokio::test]
async fn a_create_whose_parent_comes_later_is_held_then_applied() {
    let (app, _dir, mock) = synced().await;
    // A faulty feed order: the product before its category, then a change of the product.
    mock.inject_feed(
        json!({ "entity": "item", "key": "d-gyoza", "field": "_create",
        "value": { "key": "d-gyoza", "category_key": "d-entrees", "kind": "product",
                   "names": { "fr": "Gyoza" }, "price_cents": 650, "vat_eat_in": "B",
                   "vat_takeaway": "C", "open_price": false, "kitchen": true,
                   "on_pos": false, "available": true, "groups": [] } }),
    );
    mock.inject_feed(
        json!({ "entity": "item", "key": "d-gyoza", "field": "price_cents",
        "value": 700 }),
    );
    let report = sync_catalog(&app).await;
    assert_eq!(report.remote_held, 2, "{report:?}");
    let states: Vec<String> = pulled(&app, "d-gyoza").into_iter().map(|p| p.1).collect();
    assert_eq!(states, ["pending", "pending"]);
    // The cursor moved on all the same.
    let head = mock.inner().catalog.head;
    assert_eq!(
        cursor(&app.state.db.lock().unwrap())
            .unwrap()
            .changes_version,
        Some(head)
    );

    mock.inject_feed(
        json!({ "entity": "category", "key": "d-entrees", "field": "_create",
        "value": { "key": "d-entrees", "names": { "fr": "Entrées" }, "visible": true } }),
    );
    let report = sync_catalog(&app).await;
    assert_eq!(report.remote_applied, 3, "{report:?}");
    let id: i64 = query(
        &app,
        "SELECT id FROM menu_items WHERE external_id = 'd-gyoza'",
        [],
    );
    assert_eq!(price(&app, id), 700);
    let states: Vec<String> = pulled(&app, "d-gyoza").into_iter().map(|p| p.1).collect();
    assert_eq!(states, ["applied", "applied"]);
    // The category's creation is logged with its key and whether it is hidden.
    let logged: String = query(
        &app,
        "SELECT l.after_json FROM menu_change_log l JOIN categories c ON c.id = l.entity_id
         WHERE l.entity_type = 'category' AND c.external_id = 'd-entrees' AND l.action = 'create'",
        [],
    );
    let logged: Value = serde_json::from_str(&logged).unwrap();
    assert_eq!(
        (&logged["key"], &logged["hidden"]),
        (&json!("d-entrees"), &json!(false))
    );
}

#[tokio::test]
async fn an_invalid_vat_letter_is_refused_without_blocking_the_feed() {
    let (app, _dir, mock) = synced().await;
    let (id, key) = seeded_product(&app);
    let vat_before: String = query(&app, "SELECT vat_code FROM menu_items WHERE id = ?1", [id]);
    mock.inject_feed(json!({ "entity": "item", "key": key, "field": "vat_eat_in",
        "value": "E" }));
    mock.inject_feed(json!({ "entity": "item", "key": key, "field": "frobnicate",
        "value": 1 }));
    mock.dashboard_change(
        json!({ "entity": "item", "key": key, "field": "price_cents",
        "value": 1111 }),
    );

    let report = sync_catalog(&app).await;
    assert_eq!(
        (report.remote_rejected, report.remote_applied),
        (2, 1),
        "{report:?}"
    );
    let vat_after: String = query(&app, "SELECT vat_code FROM menu_items WHERE id = ?1", [id]);
    assert_eq!(vat_after, vat_before);
    assert_eq!(price(&app, id), 1111);
    let changes = pulled(&app, &key);
    assert_eq!(changes[0].1, "invalid");
    assert!(
        changes[0].2.as_deref().unwrap().contains("vat_code"),
        "{changes:?}"
    );
    assert_eq!(changes[1].1, "invalid");
    assert_eq!(
        cursor(&app.state.db.lock().unwrap())
            .unwrap()
            .changes_version,
        Some(mock.inner().catalog.head)
    );
    let health = pos_pili_api::catalog_pull::health(&app.state.db.lock().unwrap()).unwrap();
    assert_eq!((health.rejected, health.held), (2, 0));
    assert!(health.last_pull_at.is_some() && health.pull_error.is_none());
}

#[tokio::test]
async fn the_gift_voucher_product_is_never_changed() {
    let (app, _dir, mock) = synced().await;
    let before: (i64, String, i64) = app
        .state
        .db
        .lock()
        .unwrap()
        .query_row(
            "SELECT price_cents, vat_code, active FROM menu_items WHERE id = 990001",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap();
    for change in [
        json!({ "entity": "item", "key": "pili:gift-voucher", "field": "price_cents", "value": 1 }),
        json!({ "entity": "item", "key": "pili:gift-voucher", "field": "vat_eat_in", "value": "A" }),
        json!({ "entity": "category", "key": "pili:system", "field": "active", "value": true }),
        json!({ "entity": "item", "key": "pili:gift-voucher", "field": "_create",
                "value": { "key": "pili:gift-voucher" } }),
    ] {
        mock.inject_feed(change);
    }
    let report = sync_catalog(&app).await;
    assert_eq!(report.remote_rejected, 4, "{report:?}");
    let after: (i64, String, i64) = app
        .state
        .db
        .lock()
        .unwrap()
        .query_row(
            "SELECT price_cents, vat_code, active FROM menu_items WHERE id = 990001",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap();
    assert_eq!(after, before);
    let logged: i64 = query(
        &app,
        "SELECT COUNT(*) FROM menu_change_log WHERE entity_id IN (990000, 990001)",
        [],
    );
    assert_eq!(logged, 0);
}

#[tokio::test]
async fn names_and_allergens_come_through_their_own_rules() {
    let (app, _dir, mock) = synced().await;
    let (id, key) = seeded_product(&app);
    for (field, value) in [
        ("names.zh", json!("三文鱼卷")),
        ("names.fr", json!("Maki saumon frais")),
        (
            "allergens",
            json!({ "contains": ["fish"], "may_contain": ["sesame"] }),
        ),
    ] {
        mock.dashboard_change(json!({ "entity": "item", "key": key, "field": field,
            "value": value, "author": "Lin" }));
    }
    // The establishment's name cannot be removed (pili-api refuses it too:
    // a faulty feed).
    mock.inject_feed(json!({ "entity": "item", "key": key, "field": "names.fr",
        "value": null }));
    let report = sync_catalog(&app).await;
    assert_eq!(
        (report.remote_applied, report.remote_rejected),
        (3, 1),
        "{report:?}"
    );
    let name = |lang: &str| -> String {
        query(
            &app,
            "SELECT value FROM translations
             WHERE entity_type = 'menu_item' AND entity_id = ?1 AND field = 'name' AND lang = ?2",
            rusqlite::params![id, lang],
        )
    };
    assert_eq!(name("fr"), "Maki saumon frais");
    assert_eq!(name("zh"), "三文鱼卷");
    let set = pos_db::queries::allergens::get(
        &app.state.db.lock().unwrap(),
        pos_db::queries::allergens::Entity::MenuItem,
        id,
    )
    .unwrap()
    .unwrap();
    assert_eq!(
        (set.contains, set.may_contain),
        (vec!["fish".to_string()], vec!["sesame".to_string()])
    );
    let (by, source): (String, String) = app
        .state
        .db
        .lock()
        .unwrap()
        .query_row(
            "SELECT changed_by, source FROM allergen_change_log
             WHERE entity_type = 'menu_item' AND entity_id = ?1 ORDER BY id DESC LIMIT 1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!((by.as_str(), source.as_str()), ("pili-api:Lin", "catalog"));
    let last = pulled(&app, &key).pop().unwrap();
    assert_eq!(last.1, "invalid");
}

#[tokio::test]
async fn more_than_200_changes_are_read_page_by_page() {
    let (app, _dir, mock) = synced().await;
    let (id, key) = seeded_product(&app);
    for n in 1..=250 {
        mock.dashboard_change(json!({ "entity": "item", "key": key, "field": "sort_order",
            "value": n }));
    }
    let earlier = mock.requests("GET", "/catalog/changes").len();
    let start = cursor(&app.state.db.lock().unwrap())
        .unwrap()
        .changes_version
        .unwrap();
    let report = sync_catalog(&app).await;
    assert_eq!(
        (report.pulled_pages, report.remote_applied),
        (2, 250),
        "{report:?}"
    );
    let sort: i64 = query(
        &app,
        "SELECT sort_order FROM menu_items WHERE id = ?1",
        [id],
    );
    assert_eq!(sort, 250);
    let gets: Vec<String> = mock
        .requests("GET", "/catalog/changes")
        .into_iter()
        .skip(earlier)
        .map(|r| r.path)
        .collect();
    assert_eq!(gets.len(), 2, "{gets:?}");
    assert!(
        gets[1].contains(&format!("after={}", start + 200)),
        "{gets:?}"
    );
}

#[tokio::test]
async fn a_page_read_again_after_a_crash_changes_nothing() {
    let (app, _dir, mock) = synced().await;
    let (id, key) = seeded_product(&app);
    let before = cursor(&app.state.db.lock().unwrap())
        .unwrap()
        .changes_version;
    mock.dashboard_change(
        json!({ "entity": "item", "key": key, "field": "price_cents",
        "value": 1999 }),
    );
    sync_catalog(&app).await;
    let counts = |app: &TestApp| -> (i64, i64, i64) {
        (
            query(app, "SELECT COUNT(*) FROM catalog_changes", []),
            query(app, "SELECT COUNT(*) FROM menu_change_log", []),
            query(app, "SELECT COUNT(*) FROM catalog_field_clock", []),
        )
    };
    let applied = counts(&app);
    // The change was applied but the cursor not stored (a crash in between).
    app.state
        .db
        .lock()
        .unwrap()
        .execute(
            "UPDATE catalog_sync_cursor SET changes_version = ?1 WHERE id = 1",
            [before],
        )
        .unwrap();
    let report = sync_catalog(&app).await;
    assert_eq!(
        (report.remote_skipped, report.remote_applied),
        (1, 0),
        "{report:?}"
    );
    assert_eq!(counts(&app), applied);
    assert_eq!(price(&app, id), 1999);
}

#[tokio::test]
async fn a_feed_failure_is_recorded_and_the_next_pass_reads_it() {
    let (app, _dir, mock) = synced().await;
    let (id, key) = seeded_product(&app);
    mock.dashboard_change(
        json!({ "entity": "item", "key": key, "field": "price_cents",
        "value": 2020 }),
    );
    mock.fault("GET", "/catalog/changes", 500, Some(1));
    let report = sync_catalog(&app).await;
    assert!(report.pull_failed, "{report:?}");
    let health = pos_pili_api::catalog_pull::health(&app.state.db.lock().unwrap()).unwrap();
    assert!(health.pull_error.is_some());
    assert_ne!(price(&app, id), 2020);
    // No backoff on the pull: the next pass reads it.
    let report = sync_catalog(&app).await;
    assert_eq!(report.remote_applied, 1, "{report:?}");
    assert_eq!(price(&app, id), 2020);
    let health = pos_pili_api::catalog_pull::health(&app.state.db.lock().unwrap()).unwrap();
    assert!(health.pull_error.is_none());
}

#[tokio::test]
async fn a_snapshot_is_merged_with_local_edits_winning_and_local_rows_pushed() {
    let (app, _dir, mock) = app().await;
    let products = seeded_products(&app, 3);
    let (edited, edited_key) = products[0].clone();
    let (untouched, untouched_key) = products[1].clone();
    let (local_only, local_only_key) = products[2].clone();
    set_price(&app, edited, 555);
    // pili-api's catalog: the POS's menu as an earlier export left it, then edited in the
    // dashboard, without one product and with one of its own.
    let mut catalog = {
        let mut db = app.state.db.lock().unwrap();
        // As `GET /catalog` serves it: with every `sort_order`.
        pos_pili_api::catalog::export_marked(&mut db, pos_pili_api::catalog::SoldOut::Left)
            .unwrap()
            .wire()
            .unwrap()
    };
    let category = category_key_of(&app, untouched);
    let items = catalog["items"].as_array_mut().unwrap();
    items.retain(|i| i["key"] != json!(local_only_key));
    for item in items.iter_mut() {
        if item["key"] == json!(edited_key) {
            item["price_cents"] = json!(111);
        }
        if item["key"] == json!(untouched_key) {
            item["price_cents"] = json!(222);
            item["names"]["zh"] = json!("新名字");
        }
    }
    items.push(
        json!({ "key": "d-snap", "category_key": category, "kind": "product",
        "names": { "fr": "Onigiri" }, "price_cents": 400, "vat_eat_in": "B",
        "vat_takeaway": "C", "open_price": false, "kitchen": true, "on_pos": false,
        "available": true, "groups": [] }),
    );
    mock.hold_catalog(catalog);

    let report = sync_catalog(&app).await;
    assert!(
        report.snapshot_applied && !report.baseline_sent,
        "{report:?}"
    );
    // The pending local edit went out before the merge (pili-api took it): the second read of
    // the catalog already holds it, nothing is left to keep against it.
    assert!(report.applied >= 1, "{report:?}");
    assert_eq!(report.snapshot_kept_local, 0, "{report:?}");
    assert!(report.snapshot_pushed_creates >= 1, "{report:?}");
    let state = cursor(&app.state.db.lock().unwrap()).unwrap();
    assert_eq!(state.baseline, Baseline::Done);
    assert_eq!(mock.inner().catalogs.len(), 0, "never a whole PUT onto it");
    // The local edit wins and is pushed; the untouched product takes the dashboard's values.
    assert_eq!(price(&app, edited), 555);
    assert_eq!(price(&app, untouched), 222);
    let zh: String = query(
        &app,
        "SELECT value FROM translations WHERE entity_type = 'menu_item' AND entity_id = ?1
         AND field = 'name' AND lang = 'zh'",
        [untouched],
    );
    assert_eq!(zh, "新名字");
    assert_eq!(merged_item(&mock, &edited_key)["price_cents"], 555);
    // The dashboard's product is here, sold online only; the local-only one went as a create.
    let snap: (bool, i64) = app
        .state
        .db
        .lock()
        .unwrap()
        .query_row(
            "SELECT on_pos, price_cents FROM menu_items WHERE external_id = 'd-snap'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(snap, (false, 400));
    assert_eq!(
        merged_item(&mock, &local_only_key)["key"],
        json!(local_only_key)
    );
    assert_eq!(
        price(&app, local_only),
        merged_item(&mock, &local_only_key)["price_cents"]
            .as_i64()
            .unwrap()
    );
    assert_converged(&app, &mock);
    // A later dashboard edit comes through the feed.
    mock.dashboard_change(
        json!({ "entity": "item", "key": "d-snap", "field": "price_cents",
        "value": 450 }),
    );
    assert_eq!(sync_catalog(&app).await.remote_applied, 1);
    let snap_price: i64 = query(
        &app,
        "SELECT price_cents FROM menu_items WHERE external_id = 'd-snap'",
        [],
    );
    assert_eq!(snap_price, 450);
}

/// AM art. 44: a dashboard edit of the price, the VAT label and the name of a product that sits
/// unsigned in an open order changes neither the order line nor what is signed.
#[tokio::test]
async fn a_remote_edit_never_changes_an_open_order_or_what_is_signed() {
    let (app, _dir, mock) = synced().await;
    app.use_admission_mock().await;
    let (id, key) = seeded_product(&app);
    let order = do_create_order(
        &app.state,
        CreateOrderInput {
            order_type: OrderType::DineIn,
            table_number: Some(7),
            user_insz: MANAGER.into(),
        },
    )
    .unwrap()
    .id;
    let line = do_add_order_line(
        &app.state,
        AddOrderLineInput {
            order_id: order,
            menu_item_id: id,
            quantity: 2,
            modifiers_json: None,
            unit_price_cents: None,
        },
    )
    .unwrap();
    let archive_before = app.fiscal_events();
    let new_vat = if line.vat_code.to_string() == "A" {
        "B"
    } else {
        "A"
    };
    for (field, value) in [
        ("price_cents", json!(line.unit_price_cents + 700)),
        ("vat_eat_in", json!(new_vat)),
        ("names.fr", json!("Nom changé au tableau de bord")),
    ] {
        mock.dashboard_change(json!({ "entity": "item", "key": key, "field": field,
            "value": value }));
    }
    let report = sync_catalog(&app).await;
    assert_eq!(report.remote_applied, 3, "{report:?}");
    assert_eq!(price(&app, id), line.unit_price_cents + 700);

    let lines = {
        let db = app.state.db.lock().unwrap();
        pos_db::queries::orders::get_order_lines(&db, order).unwrap()
    };
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].name, line.name);
    assert_eq!(lines[0].unit_price_cents, line.unit_price_cents);
    assert_eq!(lines[0].vat_code, line.vat_code);
    assert_eq!(lines[0].department_name, line.department_name);
    let archive = app.fiscal_events();
    assert_eq!(archive.len(), archive_before.len());
    for (a, b) in archive.iter().zip(&archive_before) {
        assert_eq!(a.event_data_json, b.event_data_json);
    }

    // The sale signs the line as the order holds it.
    let result = do_checkout(&app.state, order, CheckoutPaymentMethod::Cash)
        .await
        .unwrap();
    assert!(result.success, "{:?}", result.error);
    let events = app.fiscal_events();
    let sale = events.iter().find(|e| e.event_type == "N").unwrap();
    let sent: Value = serde_json::from_str(sale.event_data_json.as_deref().unwrap()).unwrap();
    let lines_sent = sent["transaction"]["transactionLines"].as_array().unwrap();
    assert_eq!(lines_sent.len(), 1);
    let main = &lines_sent[0]["mainProduct"];
    assert_eq!(
        main["productName"],
        json!(pos_fiscal::text::fdm_text(&line.name))
    );
    assert_eq!(main["vats"][0]["label"], json!(line.vat_code.to_string()));
    let unit = f64::from(i32::try_from(line.unit_price_cents).unwrap()) / 100.0;
    assert_eq!(main["unitPrice"].as_f64(), Some(unit));
    // Nothing signed before was touched.
    for (a, b) in events.iter().zip(&archive_before) {
        assert_eq!(a.event_data_json, b.event_data_json);
        assert_eq!(a.fdm_response_json, b.fdm_response_json);
    }
}

/// A dashboard switch of a product in an open cart to "sold by weight" or "free price" leaves its
/// line as it is: the sale signs it by the piece at the line's price. Only a new line follows the
/// new setting (a weighed product needs the scale, a free price needs its price).
#[tokio::test]
async fn a_remote_weight_or_free_price_switch_leaves_an_open_line_by_the_piece() {
    let (app, _dir, mock) = synced().await;
    app.use_admission_mock().await;
    let products = seeded_products(&app, 2);
    let (weighed, weighed_key) = products[0].clone();
    let (free, free_key) = products[1].clone();
    let order = do_create_order(
        &app.state,
        CreateOrderInput {
            order_type: OrderType::DineIn,
            table_number: Some(8),
            user_insz: MANAGER.into(),
        },
    )
    .unwrap()
    .id;
    let add = |item: i64, price: Option<i64>| {
        do_add_order_line(
            &app.state,
            AddOrderLineInput {
                order_id: order,
                menu_item_id: item,
                quantity: 2,
                modifiers_json: None,
                unit_price_cents: price,
            },
        )
    };
    let weighed_line = add(weighed, None).unwrap();
    let free_line = add(free, None).unwrap();
    mock.dashboard_change(json!({ "entity": "item", "key": weighed_key,
        "field": "sold_by_weight", "value": true }));
    mock.dashboard_change(json!({ "entity": "item", "key": free_key,
        "field": "open_price", "value": true }));
    let report = sync_catalog(&app).await;
    assert_eq!(report.remote_applied, 2, "{report:?}");

    // A new line follows the new setting.
    assert_eq!(add(weighed, None).unwrap_err(), errors::LINE_NEEDS_SCALE);
    assert!(add(free, None).is_err(), "a free price needs its price");
    // The open lines stay by the piece; their quantity still changes.
    do_update_order_line_quantity(&app.state, weighed_line.id, 3).unwrap();
    let lines = {
        let db = app.state.db.lock().unwrap();
        pos_db::queries::orders::get_order_lines(&db, order).unwrap()
    };
    assert_eq!(lines.len(), 2);
    assert!(lines.iter().all(|l| l.weight_grams.is_none()));

    let result = do_checkout(&app.state, order, CheckoutPaymentMethod::Cash)
        .await
        .unwrap();
    assert!(result.success, "{:?}", result.error);
    let events = app.fiscal_events();
    let sale = events.iter().find(|e| e.event_type == "N").unwrap();
    let sent: Value = serde_json::from_str(sale.event_data_json.as_deref().unwrap()).unwrap();
    let lines_sent = sent["transaction"]["transactionLines"].as_array().unwrap();
    // The quantity added later is an entry of its own: still by the piece, at the line's price.
    let mut quantities = std::collections::BTreeMap::new();
    for sent in lines_sent {
        let main = &sent["mainProduct"];
        assert_eq!(main["quantityType"], "PIECE", "{main}");
        let line = if main["productId"] == json!(weighed.to_string()) {
            &weighed_line
        } else {
            &free_line
        };
        let unit = f64::from(i32::try_from(line.unit_price_cents).unwrap()) / 100.0;
        assert_eq!(main["unitPrice"].as_f64(), Some(unit));
        *quantities.entry(line.id).or_insert(0.0) += main["quantity"].as_f64().unwrap();
    }
    assert_eq!(quantities[&weighed_line.id], 3.0);
    assert_eq!(quantities[&free_line.id], 2.0);
}

#[tokio::test]
async fn with_online_orders_off_the_refresh_syncs_the_menu_but_pulls_no_order() {
    let (app, _dir, mock) = synced().await;
    let (id, key) = seeded_product(&app);
    app.state.hubrise_switch.set(false);
    mock.dashboard_change(
        json!({ "entity": "item", "key": key, "field": "price_cents",
        "value": 3030 }),
    );
    mock.inject("deliveroo_prepaid");

    let err = do_pull_online_orders(&app.state).await.unwrap_err();
    assert_eq!(err, errors::hubrise::DISABLED);
    assert_eq!(price(&app, id), 3030, "the menu came through");
    assert!(
        mock.requests("GET", "/orders").is_empty(),
        "no order pulled"
    );
    let orders: i64 = query(
        &app,
        "SELECT COUNT(*) FROM orders WHERE hubrise_order_id IS NOT NULL",
        [],
    );
    assert_eq!(orders, 0);

    // Switched on, the same button pulls the menu and the orders.
    app.state.hubrise_switch.set(true);
    mock.dashboard_change(
        json!({ "entity": "item", "key": key, "field": "price_cents",
        "value": 3131 }),
    );
    do_pull_online_orders(&app.state).await.unwrap();
    assert_eq!(price(&app, id), 3131);
    assert!(!mock.requests("GET", "/orders").is_empty());
}

/// Review of the menu sync, item 7: "Actualiser les commandes" does not wait for a menu pass
/// pili-api is slow to answer. The orders are pulled after at most `MENU_PASS_WAIT`; the pass goes
/// on by itself.
#[tokio::test]
async fn the_refresh_pulls_the_orders_while_the_menu_pass_hangs() {
    let (app, _dir, mock) = synced().await;
    for method in ["GET", "POST", "PUT"] {
        mock.stall(method, "/catalog", std::time::Duration::from_secs(60));
    }
    mock.inject("deliveroo_prepaid");
    let started = std::time::Instant::now();
    let pulled = tokio::time::timeout(
        std::time::Duration::from_secs(20),
        do_pull_online_orders(&app.state),
    )
    .await
    .expect("the order pull waited for the menu pass")
    .unwrap();
    assert_eq!(pulled, 1);
    assert!(
        started.elapsed() < pos_engine::commands::hubrise::MENU_PASS_WAIT * 3,
        "{:?}",
        started.elapsed()
    );
    let orders: i64 = query(
        &app,
        "SELECT COUNT(*) FROM orders WHERE hubrise_order_id IS NOT NULL",
        [],
    );
    assert_eq!(orders, 1);
}

fn at(s: &str) -> chrono::DateTime<chrono::FixedOffset> {
    chrono::DateTime::parse_from_rfc3339(s).unwrap()
}

fn product_row(app: &TestApp, id: i64) -> pos_db::queries::menu_admin::AdminProduct {
    do_menu_admin_get(&app.state)
        .unwrap()
        .products
        .into_iter()
        .find(|p| p.id == id)
        .unwrap()
}

/// The states of the pulled changes of `key`, oldest first.
fn states_of(app: &TestApp, key: &str) -> Vec<String> {
    pulled(app, key).into_iter().map(|p| p.1).collect()
}

/// Review of step 3, item 1 (proposal C): once the baseline is done, "Exporter le catalogue" is a
/// sync pass, so a dashboard creation and a hide the POS has not pulled yet are not skipped by a
/// cursor a whole PUT would have moved past them.
#[tokio::test]
async fn an_export_after_the_baseline_syncs_and_never_skips_a_dashboard_change() {
    let (app, _dir, mock) = synced().await;
    let (seeded, key) = seeded_product(&app);
    let category = category_key_of(&app, seeded);
    mock.dashboard_change(
        json!({ "entity": "item", "key": "d-ramen", "field": "_create",
        "value": { "key": "d-ramen", "category_key": category, "kind": "product",
                   "names": { "fr": "Ramen" }, "price_cents": 1450, "vat_eat_in": "B",
                   "vat_takeaway": "C", "open_price": false, "kitchen": true, "on_pos": true,
                   "available": true, "groups": [] } }),
    );
    mock.dashboard_change(json!({ "entity": "item", "key": key, "field": "active",
        "value": false }));
    let puts = mock.inner().catalogs.len();

    let outcome = do_export_catalog(&app.state).await.unwrap();
    assert_eq!(
        mock.inner().catalogs.len(),
        puts,
        "no whole PUT after the baseline"
    );
    assert!(outcome.products > 0);
    let ramen: i64 = query(
        &app,
        "SELECT id FROM menu_items WHERE external_id = 'd-ramen'",
        [],
    );
    assert_eq!(price(&app, ramen), 1450);
    let active: bool = query(
        &app,
        "SELECT active FROM menu_items WHERE id = ?1",
        [seeded],
    );
    assert!(!active, "the dashboard's hide came through");
    assert_eq!(
        cursor(&app.state.db.lock().unwrap())
            .unwrap()
            .changes_version,
        Some(mock.inner().catalog.head)
    );
    // The creation's log row carries every field of what was made (review item 12).
    let (action, _, after_json, by) = menu_log(&app, ramen).remove(0);
    assert_eq!(action, "create");
    assert!(by.starts_with("pili-api:"), "{by}");
    let logged: Value = serde_json::from_str(&after_json).unwrap();
    assert_eq!(
        (&logged["key"], &logged["kind"], &logged["on_pos"]),
        (&json!("d-ramen"), &json!("product"), &json!(true))
    );
    assert!(logged.get("allergens").is_some());
    // Nothing more to pull.
    assert_eq!(sync_catalog(&app).await.remote_applied, 0);
    assert_converged(&app, &mock);
}

/// Review item 2 (proposal B): the POS's clock runs 10 minutes ahead. pili-api clamps its change
/// to the receive time; the POS takes that instant as its clock when the feed brings the change
/// back, so a dashboard edit made after it wins on both sides.
#[tokio::test]
async fn a_pos_clock_ahead_is_clamped_and_a_later_dashboard_edit_wins_on_both_sides() {
    let (app, _dir, mock) = synced().await;
    let (id, key) = seeded_product(&app);
    let ahead = (chrono::Utc::now() + chrono::Duration::minutes(10)).to_rfc3339();
    app.state
        .db
        .lock()
        .unwrap()
        .execute(
            "INSERT INTO catalog_field_clock (entity, key, field, changed_at, change_id, origin)
             VALUES ('item', ?1, 'price_cents', ?2, 'skewed', 'pos')
             ON CONFLICT(entity, key, field) DO UPDATE SET changed_at = excluded.changed_at,
                change_id = excluded.change_id, origin = 'pos'",
            rusqlite::params![key, ahead],
        )
        .unwrap();
    set_price(&app, id, 760);
    let stamped = at(&last_local_change(&app));
    assert!(stamped > chrono::Utc::now() + chrono::Duration::minutes(9));

    let report = sync_catalog(&app).await;
    assert_eq!(report.applied, 1, "{report:?}");
    let fed = mock.catalog_feed().last().cloned().unwrap();
    assert_ne!(
        at(fed["changed_at"].as_str().unwrap()),
        stamped,
        "clamped by pili-api"
    );
    let clock: String = query(
        &app,
        "SELECT changed_at FROM catalog_field_clock WHERE entity = 'item' AND key = ?1
         AND field = 'price_cents'",
        [&key],
    );
    assert_eq!(at(&clock), at(fed["changed_at"].as_str().unwrap()));

    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    let result = mock.dashboard_change(json!({ "entity": "item", "key": key,
        "field": "price_cents", "value": 990 }));
    assert_eq!(result["outcome"], "applied");
    let report = sync_catalog(&app).await;
    assert_eq!(report.remote_applied, 1, "{report:?}");
    assert_eq!(price(&app, id), 990);
    assert_eq!(merged_item(&mock, &key)["price_cents"], 990);
    assert_converged(&app, &mock);
}

/// Review item 3: a product form left open while a dashboard edit is pulled. Its save writes only
/// what the form changed; a field changed on both sides is refused; an older client without a
/// base writes its form whole, as before.
#[tokio::test]
async fn a_form_left_open_never_reverts_a_newer_dashboard_edit() {
    let (app, _dir, mock) = synced().await;
    let (id, key) = seeded_product(&app);
    let loaded = product_row(&app, id);
    let mut form = product_input(&app, id);
    form.base = Some(loaded.clone());

    mock.dashboard_change(
        json!({ "entity": "item", "key": key, "field": "price_cents",
        "value": 1777 }),
    );
    sync_catalog(&app).await;
    assert_eq!(price(&app, id), 1777);

    let journal = |app: &TestApp| -> i64 {
        query(
            app,
            "SELECT COUNT(*) FROM catalog_changes WHERE origin = 'pos'",
            [],
        )
    };
    let before = journal(&app);
    form.names.insert("zh".into(), "鲑鱼卷".into());
    do_menu_save_product(&app.state, form.clone()).unwrap();
    assert_eq!(price(&app, id), 1777, "the dashboard's price stands");
    let written = journal(&app) - before;
    let fields: Vec<String> = {
        let db = app.state.db.lock().unwrap();
        let mut stmt = db
            .prepare(
                "SELECT field FROM catalog_changes WHERE origin = 'pos' AND key = ?1
                 ORDER BY id DESC LIMIT ?2",
            )
            .unwrap();
        stmt.query_map(rusqlite::params![key, written], |r| r.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap()
    };
    assert_eq!(fields, ["names.zh"], "only what the form changed");

    // The same stale form now also changes the price: refused, nothing written.
    let mut stale = form.clone();
    stale.price_cents = 1500;
    let err = do_menu_save_product(&app.state, stale).unwrap_err();
    assert_eq!(
        err,
        errors::coded(
            errors::MENU_CHANGED_MEANWHILE,
            &[("entity", &"product"), ("field", &"price_cents")]
        )
    );
    assert_eq!(price(&app, id), 1777);

    // An older client sends no base (review item 1b): the price its form still carries would
    // revert the dashboard's edit pulled just before, so the save is refused, nothing written.
    let mut old = form;
    old.base = None;
    let err = do_menu_save_product(&app.state, old.clone()).unwrap_err();
    assert_eq!(
        err,
        errors::coded(
            errors::MENU_CHANGED_MEANWHILE,
            &[("entity", &"product"), ("field", &"price_cents")]
        )
    );
    assert_eq!(price(&app, id), 1777);
    // The same form carrying the price as it now stands: what it changes is written.
    let mut fresh = old.clone();
    fresh.price_cents = 1777;
    fresh.names.insert("zh".into(), "三文鱼卷".into());
    do_menu_save_product(&app.state, fresh).unwrap();
    assert_eq!(product_row(&app, id).names["zh"], "三文鱼卷");

    // A dashboard edit that reached the POS more than ten minutes ago no longer stands in the
    // way: the form is taken to have shown it, and it is written whole, as before.
    {
        let db = app.state.db.lock().unwrap();
        db.execute(
            "INSERT INTO catalog_changes
                (change_id, origin, author, entity, key, field, value_json, changed_at,
                 recorded_at)
             VALUES ('old-dashboard', 'dashboard', 'Marie', 'item', ?1, 'price_cents', '1777',
                     '2026-01-01T10:00:00.000+01:00', '2026-01-01T09:00:00.000Z')",
            [&key],
        )
        .unwrap();
        db.execute(
            "UPDATE catalog_field_clock SET change_id = 'old-dashboard'
             WHERE entity = 'item' AND key = ?1 AND field = 'price_cents'",
            [&key],
        )
        .unwrap();
    }
    do_menu_save_product(&app.state, old).unwrap();
    assert_eq!(price(&app, id), loaded.price_cents);
}

/// Review item 1b: before the first sync no dashboard edit can be in the way, so a save without
/// a base is written whole.
#[tokio::test]
async fn before_the_first_sync_a_save_without_a_base_is_written_whole() {
    let (app, _dir, _mock) = app().await;
    let (id, key) = seeded_product(&app);
    // A dashboard clock just recorded on the price (as a snapshot merge would leave it).
    {
        let db = app.state.db.lock().unwrap();
        db.execute(
            "INSERT INTO catalog_changes
                (change_id, origin, author, entity, key, field, value_json, changed_at)
             VALUES ('fresh-dashboard', 'dashboard', 'Marie', 'item', ?1, 'price_cents', '990',
                     '2026-12-12T10:00:00.000+01:00')",
            [&key],
        )
        .unwrap();
        db.execute(
            "INSERT INTO catalog_field_clock (entity, key, field, changed_at, change_id, origin)
             VALUES ('item', ?1, 'price_cents', '2026-12-12T10:00:00.000+01:00',
                     'fresh-dashboard', 'dashboard')",
            [&key],
        )
        .unwrap();
    }
    let mut form = product_input(&app, id);
    form.base = None;
    form.price_cents = 1234;
    do_menu_save_product(&app.state, form).unwrap();
    assert_eq!(price(&app, id), 1234);
}

/// Proposal A: a local edit that lost on pili-api comes back with the winning value, applied at
/// once, even when the feed cannot be read in that pass.
#[tokio::test]
async fn a_lost_push_brings_the_winning_value_back() {
    let (app, _dir, mock) = synced().await;
    let (id, key) = seeded_product(&app);
    mock.fault("POST", "/catalog/changes", 503, Some(1));
    set_price(&app, id, 640);
    sync_catalog(&app).await;
    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    mock.dashboard_change(
        json!({ "entity": "item", "key": key, "field": "price_cents",
        "value": 880 }),
    );
    catalog_sync_due_now(&app);
    // The feed of that pass fails.
    mock.fault("GET", "/catalog/changes", 500, Some(1));
    let report = sync_catalog(&app).await;
    assert!(report.pull_failed, "{report:?}");
    assert_eq!(
        (report.superseded, report.remote_applied),
        (1, 1),
        "{report:?}"
    );
    assert_eq!(price(&app, id), 880);
    // The feed's own copy of the winning change finds the value already here.
    let report = sync_catalog(&app).await;
    assert_eq!(
        (report.remote_applied, report.remote_same),
        (0, 1),
        "{report:?}"
    );
    assert_converged(&app, &mock);
}

/// Review item 4 and proposal D: at the first sync onto pili-api's catalog the pending local
/// edits go first (pili-api judges each one), then its catalog is the truth for every field the
/// POS did not change itself later; a clock a pulled change set is no local edit (case b).
#[tokio::test]
async fn a_snapshot_with_clocks_takes_the_later_of_both_sides() {
    let (app, _dir, mock) = app().await;
    let products = seeded_products(&app, 3);
    let (older, older_key) = products[0].clone();
    let (newer, newer_key) = products[1].clone();
    let (pulled_only, pulled_key) = products[2].clone();
    set_price(&app, older, 501);
    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    let dashboard_at = chrono::Utc::now().to_rfc3339();
    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    set_price(&app, newer, 503);
    let newer_at = last_local_change(&app);
    // A clock set by a pulled change on the third product: not a local edit.
    app.state
        .db
        .lock()
        .unwrap()
        .execute(
            "INSERT INTO catalog_field_clock (entity, key, field, changed_at, change_id, origin)
             VALUES ('item', ?1, 'price_cents', ?2, 'pulled', 'dashboard')",
            rusqlite::params![
                pulled_key,
                (chrono::Utc::now() + chrono::Duration::hours(1)).to_rfc3339()
            ],
        )
        .unwrap();
    let mut catalog = {
        let mut db = app.state.db.lock().unwrap();
        // As `GET /catalog` serves it: with every `sort_order`.
        pos_pili_api::catalog::export_marked(&mut db, pos_pili_api::catalog::SoldOut::Left)
            .unwrap()
            .wire()
            .unwrap()
    };
    for item in catalog["items"].as_array_mut().unwrap() {
        for (key, cents) in [(&older_key, 111), (&newer_key, 333), (&pulled_key, 444)] {
            if item["key"] == json!(key) {
                item["price_cents"] = json!(cents);
            }
        }
    }
    mock.hold_catalog_at(catalog, &dashboard_at);

    let report = sync_catalog(&app).await;
    assert!(report.snapshot_applied, "{report:?}");
    assert_eq!(mock.inner().catalogs.len(), 0, "never a whole PUT onto it");
    assert_eq!(price(&app, older), 111, "the dashboard's later value");
    assert_eq!(price(&app, newer), 503, "the local later value");
    assert_eq!(price(&app, pulled_only), 444);
    assert_eq!(merged_item(&mock, &older_key)["price_cents"], 111);
    assert_eq!(merged_item(&mock, &newer_key)["price_cents"], 503);
    // pili-api judged the local edit at the instant it was made.
    let sent = mock
        .catalog_feed()
        .into_iter()
        .rfind(|c| c["key"] == json!(newer_key) && c["field"] == "price_cents")
        .unwrap();
    assert_eq!(at(sent["changed_at"].as_str().unwrap()), at(&newer_at));
    assert_eq!(
        cursor(&app.state.db.lock().unwrap()).unwrap().baseline,
        Baseline::Done
    );
    assert_converged(&app, &mock);
}

/// Review item 5: the merge is one transaction per entity, its changes keyed by the snapshot, so
/// one resumed after a crash before the baseline flip does nothing twice.
#[tokio::test]
async fn a_merge_resumed_after_a_crash_does_nothing_twice() {
    let (app, _dir, mock) = app().await;
    let products = seeded_products(&app, 2);
    let mut catalog = {
        let mut db = app.state.db.lock().unwrap();
        // As `GET /catalog` serves it: with every `sort_order`.
        pos_pili_api::catalog::export_marked(&mut db, pos_pili_api::catalog::SoldOut::Left)
            .unwrap()
            .wire()
            .unwrap()
    };
    let category = category_key_of(&app, products[0].0);
    let items = catalog["items"].as_array_mut().unwrap();
    items.retain(|i| i["key"] != json!(products[1].1));
    for item in items.iter_mut() {
        if item["key"] == json!(products[0].1) {
            item["price_cents"] = json!(2222);
        }
    }
    items.push(
        json!({ "key": "d-mochi", "category_key": category, "kind": "product",
        "names": { "fr": "Mochi" }, "price_cents": 300, "vat_eat_in": "B", "vat_takeaway": "C",
        "open_price": false, "kitchen": false, "on_pos": true, "available": true, "groups": [] }),
    );
    mock.hold_catalog(catalog.clone());
    let snapshot = pos_pili_api::types::CatalogSnapshot {
        catalog_version: None,
        changes_version: Some(mock.inner().catalog.head),
        baseline_export_id: None,
        catalog,
        clocks: std::collections::BTreeMap::new(),
        pending_keys: None,
    };
    let applier = outbox_ctx(&app.state).catalog_applier.unwrap();
    let counts = |app: &TestApp| -> (i64, i64, i64, i64) {
        (
            query(app, "SELECT COUNT(*) FROM catalog_changes", []),
            query(app, "SELECT COUNT(*) FROM menu_change_log", []),
            query(app, "SELECT COUNT(*) FROM menu_items", []),
            query(app, "SELECT COUNT(*) FROM catalog_field_clock", []),
        )
    };
    let mut first = pos_pili_api::catalog_sync::SyncReport::default();
    pos_pili_api::catalog_pull::apply_snapshot(
        &app.state.poller_db,
        applier.as_ref(),
        &snapshot,
        &mut first,
    )
    .unwrap();
    assert!(first.remote_applied >= 2, "{first:?}");
    // The product pili-api lacks, then each of its groups and options as a
    // `_create` of its own (never nested).
    let creates: Vec<(String, String)> = {
        let db = app.state.db.lock().unwrap();
        let mut stmt = db
            .prepare(
                "SELECT entity, value_json FROM catalog_changes
                 WHERE origin = 'pos' AND field = '_create' ORDER BY id",
            )
            .unwrap();
        stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap()
    };
    assert_eq!(first.snapshot_pushed_creates, creates.len(), "{first:?}");
    assert_eq!(creates[0].0, "item");
    for (entity, value) in &creates {
        let value: Value = serde_json::from_str(value).unwrap();
        let nested = match entity.as_str() {
            "item" => &value["groups"],
            "group" => &value["options"],
            _ => &Value::Null,
        };
        assert!(nested.as_array().is_none_or(Vec::is_empty), "{value}");
    }
    let after_first = counts(&app);
    // The flip did not happen (a crash just before it): the merge runs again.
    app.state
        .db
        .lock()
        .unwrap()
        .execute(
            "UPDATE catalog_sync_cursor SET baseline = 'pending_pull' WHERE id = 1",
            [],
        )
        .unwrap();
    let mut again = pos_pili_api::catalog_sync::SyncReport::default();
    pos_pili_api::catalog_pull::apply_snapshot(
        &app.state.poller_db,
        applier.as_ref(),
        &snapshot,
        &mut again,
    )
    .unwrap();
    assert_eq!(counts(&app), after_first);
    assert_eq!(
        (again.remote_applied, again.snapshot_pushed_creates),
        (0, 0),
        "{again:?}"
    );
    assert_eq!(price(&app, products[0].0), 2222);
}

/// Review item 6: `menu-changed` goes out once per pass and only when something was written; a
/// change that finds its value already here counts apart; a pass whose feed fails after a page
/// still reports what it wrote.
#[tokio::test]
async fn menu_changed_is_emitted_only_for_real_changes_even_when_the_pass_fails() {
    let (mut app, _dir, mock) = synced().await;
    let sink = record_events(&mut app);
    let (id, key) = seeded_product(&app);
    let current = price(&app, id);
    mock.dashboard_change(
        json!({ "entity": "item", "key": key, "field": "price_cents",
        "value": current }),
    );
    let report = sync_catalog(&app).await;
    assert_eq!(
        (report.remote_applied, report.remote_same),
        (0, 1),
        "{report:?}"
    );
    assert!(sink.menu_changes().is_empty(), "{:?}", sink.topics());

    mock.dashboard_change(
        json!({ "entity": "item", "key": key, "field": "price_cents",
        "value": current + 1 }),
    );
    sync_catalog(&app).await;
    assert_eq!(sink.menu_changes(), [1]);

    let head = mock.inner().catalog.head;
    for n in 1..=250 {
        mock.dashboard_change(json!({ "entity": "item", "key": key, "field": "sort_order",
            "value": n }));
    }
    mock.fault(
        "GET",
        &format!("/catalog/changes?after={}", head + 200),
        500,
        Some(1),
    );
    let report = sync_catalog(&app).await;
    assert!(report.pull_failed, "{report:?}");
    assert_eq!(report.remote_applied, 200, "{report:?}");
    assert_eq!(sink.menu_changes(), [1, 200]);
}

/// Review item 8: a held change is settled invalid when its parent's creation was refused, or
/// after 50 tries; the status panel counts held and refused changes.
#[tokio::test]
async fn a_held_change_is_refused_with_its_parent_or_after_fifty_tries() {
    let (app, _dir, mock) = synced().await;
    let product = |key: &str, category: &str| {
        json!({ "entity": "item", "key": key, "field": "_create",
            "value": { "key": key, "category_key": category, "kind": "product",
                       "names": { "fr": "Udon" }, "price_cents": 900, "vat_eat_in": "B",
                       "vat_takeaway": "C", "open_price": false, "kitchen": true,
                       "on_pos": false, "available": true, "groups": [] } })
    };
    // The product first (held), then its category, which the POS refuses (no French name).
    mock.inject_feed(product("d-udon", "d-noodles"));
    mock.inject_feed(
        json!({ "entity": "category", "key": "d-noodles", "field": "_create",
        "value": { "key": "d-noodles", "names": { "zh": "面" }, "visible": true } }),
    );
    let report = sync_catalog(&app).await;
    assert_eq!(states_of(&app, "d-noodles"), ["invalid"]);
    assert_eq!(states_of(&app, "d-udon"), ["invalid"], "{report:?}");
    assert!(
        pulled(&app, "d-udon")[0]
            .2
            .as_deref()
            .unwrap()
            .contains("parent")
    );

    mock.inject_feed(product("d-soba", "d-never"));
    sync_catalog(&app).await;
    assert_eq!(states_of(&app, "d-soba"), ["pending"]);
    let health = pos_pili_api::catalog_pull::health(&app.state.db.lock().unwrap()).unwrap();
    assert_eq!((health.held, health.rejected), (1, 2));
    app.state
        .db
        .lock()
        .unwrap()
        .execute(
            "UPDATE catalog_change_state SET attempts = 49 WHERE change_id IN
                (SELECT change_id FROM catalog_changes WHERE key = 'd-soba')",
            [],
        )
        .unwrap();
    sync_catalog(&app).await;
    assert_eq!(states_of(&app, "d-soba"), ["invalid"]);
    let health = pos_pili_api::catalog_pull::health(&app.state.db.lock().unwrap()).unwrap();
    assert_eq!((health.held, health.rejected), (0, 3));
    assert!(health.pull_error.is_none());
}

/// Review item 9: the guards of the POS's own rows with the keys they really have.
#[tokio::test]
async fn the_system_rows_are_guarded_under_their_real_keys() {
    let (app, _dir, mock) = synced().await;
    let (seeded, key) = seeded_product(&app);
    let category = category_key_of(&app, seeded);
    // An option group on the voucher product, as an old import could have left one.
    app.state
        .db
        .lock()
        .unwrap()
        .execute(
            "INSERT INTO modifier_groups (id, min_select, max_select, menu_item_id, active,
                external_id) VALUES (990500, 0, 1, 990001, 1, 'pos-g990500')",
            [],
        )
        .unwrap();
    let names = json!({ "fr": "Système" });
    for change in [
        json!({ "entity": "group", "key": "d-vgroup", "field": "_create",
                "value": { "key": "d-vgroup", "item_key": "pili:gift-voucher", "names": names,
                           "min": 0, "max": 1, "options": [] } }),
        json!({ "entity": "item", "key": "d-vitem", "field": "_create",
                "value": { "key": "d-vitem", "category_key": "pili:system", "kind": "product",
                           "names": names, "price_cents": 100, "vat_eat_in": "X",
                           "vat_takeaway": "X", "groups": [] } }),
        json!({ "entity": "option", "key": "d-voption", "field": "_create",
                "value": { "key": "d-voption", "group_key": "pos-g990500", "names": names,
                           "price_cents": 0 } }),
        json!({ "entity": "item", "key": key, "field": "category_key",
                "value": "pili:system" }),
    ] {
        mock.inject_feed(change);
    }
    let report = sync_catalog(&app).await;
    assert_eq!(
        (report.remote_rejected, report.remote_applied),
        (4, 0),
        "{report:?}"
    );
    let made: i64 = query(
        &app,
        "SELECT (SELECT COUNT(*) FROM modifier_groups WHERE external_id = 'd-vgroup')
              + (SELECT COUNT(*) FROM menu_items WHERE external_id = 'd-vitem')
              + (SELECT COUNT(*) FROM modifiers WHERE external_id = 'd-voption')",
        [],
    );
    assert_eq!(made, 0);
    assert_eq!(category_key_of(&app, seeded), category);
    let logged: i64 = query(
        &app,
        "SELECT COUNT(*) FROM menu_change_log WHERE changed_by LIKE 'pili-api:%'",
        [],
    );
    assert_eq!(logged, 0);
}

/// Review item 9: a dine-in label change on a product without a takeaway label of its own keeps
/// the takeaway label pili-api holds.
#[tokio::test]
async fn a_dine_in_label_change_keeps_the_takeaway_label_pili_api_holds() {
    let (app, _dir, mock) = app().await;
    let (id, key) = seeded_product(&app);
    app.state
        .db
        .lock()
        .unwrap()
        .execute(
            "UPDATE menu_items SET vat_code_takeaway = NULL WHERE id = ?1",
            [id],
        )
        .unwrap();
    assert!(sync_catalog(&app).await.baseline_sent);
    let old: String = query(&app, "SELECT vat_code FROM menu_items WHERE id = ?1", [id]);
    let new = if old == "A" { "B" } else { "A" };
    assert_eq!(merged_item(&mock, &key)["vat_takeaway"], json!(old));
    mock.dashboard_change(json!({ "entity": "item", "key": key, "field": "vat_eat_in",
        "value": new }));
    let report = sync_catalog(&app).await;
    assert_eq!(report.remote_applied, 1, "{report:?}");
    let (eat_in, takeaway): (String, Option<String>) = app
        .state
        .db
        .lock()
        .unwrap()
        .query_row(
            "SELECT vat_code, vat_code_takeaway FROM menu_items WHERE id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(
        (eat_in.as_str(), takeaway.as_deref()),
        (new, Some(old.as_str()))
    );
    assert_eq!(merged_item(&mock, &key)["vat_takeaway"], json!(old));
    assert_converged(&app, &mock);
}

/// AM art. 44, takeaway: a dashboard edit of a product sitting in an open takeaway order changes
/// neither its line nor what the sale signs.
#[tokio::test]
async fn a_remote_edit_never_changes_an_open_takeaway_order() {
    let (app, _dir, mock) = synced().await;
    app.use_admission_mock().await;
    let (id, key) = seeded_product(&app);
    let order = do_create_order(
        &app.state,
        CreateOrderInput {
            order_type: OrderType::Takeaway,
            table_number: None,
            user_insz: MANAGER.into(),
        },
    )
    .unwrap()
    .id;
    let line = do_add_order_line(
        &app.state,
        AddOrderLineInput {
            order_id: order,
            menu_item_id: id,
            quantity: 1,
            modifiers_json: None,
            unit_price_cents: None,
        },
    )
    .unwrap();
    let other = if line.vat_code.to_string() == "A" {
        "B"
    } else {
        "A"
    };
    for (field, value) in [
        ("price_cents", json!(line.unit_price_cents + 300)),
        ("vat_takeaway", json!(other)),
        ("vat_eat_in", json!(other)),
        ("names.fr", json!("Nom du tableau de bord")),
    ] {
        mock.dashboard_change(json!({ "entity": "item", "key": key, "field": field,
            "value": value }));
    }
    assert_eq!(sync_catalog(&app).await.remote_applied, 4);
    let lines = {
        let db = app.state.db.lock().unwrap();
        pos_db::queries::orders::get_order_lines(&db, order).unwrap()
    };
    assert_eq!(
        (&lines[0].name, lines[0].unit_price_cents, lines[0].vat_code),
        (&line.name, line.unit_price_cents, line.vat_code)
    );
    let result = do_checkout(&app.state, order, CheckoutPaymentMethod::Cash)
        .await
        .unwrap();
    assert!(result.success, "{:?}", result.error);
    let sale = app
        .fiscal_events()
        .into_iter()
        .find(|e| e.event_type == "N")
        .unwrap();
    let sent: Value = serde_json::from_str(sale.event_data_json.as_deref().unwrap()).unwrap();
    let main = &sent["transaction"]["transactionLines"][0]["mainProduct"];
    assert_eq!(
        main["productName"],
        json!(pos_fiscal::text::fdm_text(&line.name))
    );
    assert_eq!(main["vats"][0]["label"], json!(line.vat_code.to_string()));
}

/// Review item 10: a creation's flags are booleans or absent, a group has a maximum (as in the
/// menu editor), and a product put back on sale keeps the codes unique.
#[tokio::test]
async fn creations_take_strict_flags_and_a_reactivated_code_stays_unique() {
    let (app, _dir, mock) = synced().await;
    let products = seeded_products(&app, 2);
    let category = category_key_of(&app, products[0].0);
    let item = |key: &str, extra: (&str, Value)| {
        let mut value = json!({ "key": key, "category_key": category, "kind": "product",
            "names": { "fr": "Natto" }, "price_cents": 500, "vat_eat_in": "B",
            "vat_takeaway": "C", "groups": [] });
        value[extra.0] = extra.1;
        json!({ "entity": "item", "key": key, "field": "_create", "value": value })
    };
    mock.inject_feed(item("d-active", ("active", json!("yes"))));
    mock.inject_feed(item("d-onpos", ("on_pos", json!(1))));
    mock.inject_feed(item("d-kind", ("kind", json!("service"))));
    mock.inject_feed(
        json!({ "entity": "group", "key": "d-nomax", "field": "_create",
        "value": { "key": "d-nomax", "item_key": products[0].1, "names": { "fr": "Extras" },
                   "min": 0, "max": null, "options": [] } }),
    );
    // Two products with the same code, the second one hidden; the dashboard puts it back.
    app.state
        .db
        .lock()
        .unwrap()
        .execute_batch(&format!(
            "UPDATE menu_items SET code = 'DUP1' WHERE id IN ({}, {});
             UPDATE menu_items SET active = 0 WHERE id = {};",
            products[0].0, products[1].0, products[1].0
        ))
        .unwrap();
    mock.dashboard_change(
        json!({ "entity": "item", "key": products[1].1, "field": "active",
        "value": true }),
    );
    let report = sync_catalog(&app).await;
    assert_eq!(
        (report.remote_rejected, report.remote_applied),
        (5, 0),
        "{report:?}"
    );
    let active: bool = query(
        &app,
        "SELECT active FROM menu_items WHERE id = ?1",
        [products[1].0],
    );
    assert!(!active);
    assert!(
        pulled(&app, &products[1].1)[0]
            .2
            .as_deref()
            .unwrap()
            .contains("DUP1")
    );
}

/// The real contract: the first sync matches the export with the menu the dashboard held, keeps
/// the dashboard's presentation and gives the dashboard-only products a `d-` key. Its own changes
/// come after the baseline's `changes_version`: the POS learns the kept names and the new
/// product, takes the replay of its own values quietly, and keeps no conflict.
#[tokio::test]
async fn the_first_sync_brings_the_dashboard_presentation_without_a_conflict() {
    let (app, _dir, mock) = app().await;
    let (id, _) = seeded_product(&app);
    let name = |entity: &str, id: i64| -> String {
        query(
            &app,
            "SELECT value FROM translations WHERE entity_type = ?1 AND entity_id = ?2
             AND field = 'name' AND lang = 'fr'",
            rusqlite::params![entity, id],
        )
    };
    let category_id: i64 = query(
        &app,
        "SELECT category_id FROM menu_items WHERE id = ?1",
        [id],
    );
    let before_price = price(&app, id);
    mock.dashboard_menu(json!({
        "categories": [{ "key": "web-1", "names": { "fr": name("category", category_id),
                                                    "en": "Rolls" } }],
        "items": [
            { "key": "web-2", "category_key": "web-1", "kind": "product",
              "names": { "fr": name("menu_item", id), "en": "Salmon maki" },
              "price_cents": 1, "vat_eat_in": "B", "vat_takeaway": "C" },
            { "key": "web-3", "category_key": "web-1", "kind": "product",
              "names": { "fr": "Mochi" }, "price_cents": 300, "vat_eat_in": "B",
              "vat_takeaway": "C" }
        ]
    }));
    let report = sync_catalog(&app).await;
    assert!(report.baseline_sent, "{report:?}");
    assert_eq!(
        (
            report.remote_superseded,
            report.remote_rejected,
            report.remote_held
        ),
        (0, 0, 0),
        "{report:?}"
    );
    assert!(report.remote_applied >= 3, "{report:?}");
    let en: String = query(
        &app,
        "SELECT value FROM translations WHERE entity_type = 'menu_item' AND entity_id = ?1
         AND field = 'name' AND lang = 'en'",
        [id],
    );
    assert_eq!(
        en, "Salmon maki",
        "the dashboard's name, kept by the first sync"
    );
    assert_eq!(price(&app, id), before_price, "the POS's money fields");
    let (on_pos, key): (bool, String) = app
        .state
        .db
        .lock()
        .unwrap()
        .query_row(
            "SELECT m.on_pos, m.external_id FROM menu_items m JOIN translations t
               ON t.entity_type = 'menu_item' AND t.entity_id = m.id AND t.field = 'name'
             WHERE t.value = 'Mochi'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert!(key.starts_with("d-") && !on_pos, "{key} {on_pos}");
    let conflicts: i64 = query(
        &app,
        "SELECT COUNT(*) FROM catalog_change_state WHERE state IN ('superseded', 'invalid')",
        [],
    );
    assert_eq!(conflicts, 0);
    assert_eq!(
        cursor(&app.state.db.lock().unwrap())
            .unwrap()
            .changes_version,
        Some(mock.inner().catalog.head)
    );
    assert_converged(&app, &mock);
}

/// `reset: true` (pili-api's database restored, the cursor beyond its head): the POS merges
/// `GET /catalog` again and continues from its `changes_version`.
#[tokio::test]
async fn a_feed_reset_merges_the_catalog_again() {
    let (app, _dir, mock) = synced().await;
    let (id, key) = seeded_product(&app);
    let head = mock.inner().catalog.head;
    app.state
        .db
        .lock()
        .unwrap()
        .execute(
            "UPDATE catalog_sync_cursor SET changes_version = ?1 WHERE id = 1",
            [head + 50],
        )
        .unwrap();
    mock.dashboard_change(
        json!({ "entity": "item", "key": key, "field": "price_cents",
        "value": 4321 }),
    );
    let report = sync_catalog(&app).await;
    assert!(report.pull_reset && report.snapshot_applied, "{report:?}");
    assert_eq!(price(&app, id), 4321);
    let state = cursor(&app.state.db.lock().unwrap()).unwrap();
    assert_eq!(
        (state.baseline, state.changes_version),
        (Baseline::Done, Some(mock.inner().catalog.head))
    );
    assert_converged(&app, &mock);
}

/// A feed reset whose `GET /catalog` then answers 404 `no_catalog` (pili-api lost its catalog
/// altogether): the POS sends its whole menu again as a first sync, and that is no restore any
/// more (`restoring` cleared), so a later merge is an ordinary one.
#[tokio::test]
async fn a_reset_onto_no_catalog_makes_a_new_first_sync_and_no_restore() {
    let (app, _dir, mock) = synced().await;
    let restoring = |app: &TestApp| -> bool {
        query(
            app,
            "SELECT restoring <> 0 FROM catalog_sync_cursor WHERE id = 1",
            [],
        )
    };
    // pili-api's catalog side emptied: no catalog, no feed.
    let mut empty = mock.backup_catalog();
    drop(std::mem::take(&mut empty));
    mock.restore_catalog(empty);
    let report = sync_catalog(&app).await;
    assert!(report.pull_reset, "{report:?}");
    assert_eq!(
        cursor(&app.state.db.lock().unwrap()).unwrap().baseline,
        Baseline::None
    );
    assert!(
        !restoring(&app),
        "pili-api has no catalog: nothing to restore"
    );
    catalog_sync_due_now(&app);
    let report = sync_catalog(&app).await;
    assert!(report.baseline_sent, "{report:?}");
    assert_eq!(
        cursor(&app.state.db.lock().unwrap()).unwrap().baseline,
        Baseline::Done
    );
    assert!(!restoring(&app));
    assert_converged(&app, &mock);
}

/// A `_create` of a key pili-api already has is `superseded` with the entity as `current`: the
/// POS takes pili-api's fields, and sends again as a change of its own a local edit the
/// `_create` carried (pili-api judges it, last write wins). The dashboard's `_create` of the same
/// key, pulled later, finds its fields already there.
#[tokio::test]
async fn a_create_pili_api_already_has_takes_its_fields_and_resends_the_carried_edit() {
    let (app, _dir, mock) = app().await;
    let (id, key) = seeded_product(&app);
    let category = category_key_of(&app, id);
    // Retired before the first sync: left out of it, unknown to pili-api.
    let mut input = product_input(&app, id);
    input.active = false;
    do_menu_save_product(&app.state, input).unwrap();
    mock.fault("POST", "/catalog/changes", 503, Some(1));
    let report = sync_catalog(&app).await;
    assert!(report.baseline_sent && report.retried > 0, "{report:?}");
    // Meanwhile the dashboard makes an entity under that very key.
    let result = mock.dashboard_change(json!({ "entity": "item", "key": key, "field": "_create",
        "value": { "key": key, "category_key": category, "kind": "product",
                   "names": { "fr": "Maki du chef" }, "price_cents": 999,
                   "vat_eat_in": "B", "vat_takeaway": "C", "available": true } }));
    assert_eq!(result["outcome"], "applied", "{result}");
    catalog_sync_due_now(&app);
    let report = sync_catalog(&app).await;
    assert!(report.superseded >= 1, "{report:?}");
    assert_eq!(price(&app, id), 999, "pili-api's price, never edited here");
    let active: bool = query(&app, "SELECT active FROM menu_items WHERE id = ?1", [id]);
    assert!(
        active,
        "the retirement, older than the dashboard's creation, lost there too"
    );
    assert_converged(&app, &mock);
}

/// An `applied` result carries the effective `changed_at`: a POS clock ahead (more than 2
/// minutes) is clamped by pili-api, and the field's clock takes pili-api's instant at once.
#[tokio::test]
async fn an_applied_result_sets_the_clock_to_the_effective_instant() {
    let (app, _dir, mock) = synced().await;
    let (id, key) = seeded_product(&app);
    set_price(&app, id, 777);
    let ahead = (chrono::Utc::now() + chrono::Duration::hours(2)).to_rfc3339();
    app.state
        .db
        .lock()
        .unwrap()
        .execute_batch(&format!(
            "DROP TRIGGER catalog_changes_no_update;
             UPDATE catalog_changes SET changed_at = '{ahead}' WHERE origin = 'pos'
               AND field = 'price_cents';
             UPDATE catalog_field_clock SET changed_at = '{ahead}' WHERE key = '{key}'
               AND field = 'price_cents';"
        ))
        .unwrap();
    let report = sync_catalog(&app).await;
    assert_eq!(report.applied, 1, "{report:?}");
    let clock: String = query(
        &app,
        "SELECT changed_at FROM catalog_field_clock WHERE key = ?1 AND field = 'price_cents'",
        [&key],
    );
    let effective = chrono::DateTime::parse_from_rfc3339(&clock).unwrap();
    assert!(
        effective < chrono::Utc::now() + chrono::Duration::minutes(1),
        "{clock}"
    );
    // A dashboard edit now wins on both sides.
    mock.dashboard_change(
        json!({ "entity": "item", "key": key, "field": "price_cents",
        "value": 888 }),
    );
    sync_catalog(&app).await;
    assert_eq!(price(&app, id), 888);
    assert_converged(&app, &mock);
}

fn french_name(app: &TestApp, entity: &str, id: i64) -> String {
    query(
        app,
        "SELECT value FROM translations WHERE entity_type = ?1 AND entity_id = ?2
         AND field = 'name' AND lang = 'fr'",
        rusqlite::params![entity, id],
    )
}

fn category_of(app: &TestApp, product: i64) -> i64 {
    query(
        app,
        "SELECT category_id FROM menu_items WHERE id = ?1",
        [product],
    )
}

/// The state of every POS change of (key, field), oldest first.
fn pos_states(app: &TestApp, key: &str, field: &str) -> Vec<(String, Option<String>)> {
    let db = app.state.db.lock().unwrap();
    let mut stmt = db
        .prepare(
            "SELECT s.state, s.message FROM catalog_changes c
             JOIN catalog_change_state s ON s.change_id = c.change_id
             WHERE c.origin = 'pos' AND c.key = ?1 AND c.field = ?2 ORDER BY c.id",
        )
        .unwrap();
    stmt.query_map([key, field], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap()
}

/// pili-api is restored from a backup, twice to the same one: each time the feed answers
/// `reset`, the POS merges `GET /catalog` again and pushes back every local field newer than
/// the restored one, whoever wrote it (step 6b Q5: a dashboard rename received after the backup
/// goes back with the author `restore:dashboard` and its own instant), the local rows made
/// after the backup are unknown there again and go as `_create`s, and the second merge, at the
/// same `changes_version` as the first, is not skipped (its change ids carry the reset epoch).
#[tokio::test]
async fn a_restored_backup_gets_back_the_local_rows_made_after_it() {
    let (app, _dir, mock) = synced().await;
    let (id, key) = seeded_product(&app);
    let backup = mock.backup_catalog();
    let old_name = french_name(&app, "menu_item", id);
    // After the backup: a category and a product made on the POS, and a dashboard rename.
    let category = do_menu_save_category(
        &app.state,
        SaveCategoryInput {
            id: None,
            names: [("fr".to_string(), "Desserts".to_string())].into(),
            sort_order: 9,
            color: None,
            active: true,
            base: None,
        },
    )
    .unwrap()
    .id;
    let mut input = product_input(&app, id);
    input.id = None;
    input.category_id = category;
    input.names = [("fr".to_string(), "Mochi".to_string())].into();
    input.price_cents = 450;
    input.code = None;
    let mochi = do_menu_save_product(&app.state, input).unwrap().id;
    let mochi_key: String = query(
        &app,
        "SELECT external_id FROM menu_items WHERE id = ?1",
        [mochi],
    );
    mock.dashboard_change(
        json!({ "entity": "item", "key": key, "field": "names.fr", "value": "Maki A" }),
    );
    let report = sync_catalog(&app).await;
    assert!(report.applied >= 2, "{report:?}");
    assert_eq!(french_name(&app, "menu_item", id), "Maki A");
    assert!(merged_item(&mock, &mochi_key).is_object());

    // First restore.
    mock.restore_catalog(backup.clone());
    assert!(
        merged_item(&mock, &mochi_key).is_null(),
        "the backup lacks it"
    );
    let report = sync_catalog(&app).await;
    assert!(report.pull_reset && report.snapshot_applied, "{report:?}");
    assert!(report.snapshot_pushed_creates >= 2, "{report:?}");
    // The `_create`s go out with the next pass.
    sync_catalog(&app).await;
    assert!(
        merged_item(&mock, &mochi_key).is_object(),
        "the product made after the backup is on pili-api again"
    );
    assert_ne!(old_name, "Maki A");
    assert_eq!(
        french_name(&app, "menu_item", id),
        "Maki A",
        "the dashboard's newer value is kept and pushed back"
    );
    assert_eq!(
        remote_field(&mock, "item", &key, "names.fr"),
        Some(json!("Maki A"))
    );
    let pushed: Vec<Value> = mock
        .inner()
        .catalog
        .received
        .iter()
        .filter(|c| c["key"] == json!(key) && c["field"] == "names.fr")
        .cloned()
        .collect();
    let back = pushed.last().expect("pushed back");
    assert_eq!(back["author"], "restore:dashboard", "{back}");
    assert_eq!(back["value"], "Maki A");
    assert_converged(&app, &mock);

    // Second restore to the same backup, after another dashboard rename.
    mock.dashboard_change(
        json!({ "entity": "item", "key": key, "field": "names.fr", "value": "Maki B" }),
    );
    sync_catalog(&app).await;
    assert_eq!(french_name(&app, "menu_item", id), "Maki B");
    mock.restore_catalog(backup);
    let report = sync_catalog(&app).await;
    assert!(report.pull_reset && report.snapshot_applied, "{report:?}");
    assert!(
        report.snapshot_kept_local >= 1,
        "the second merge at the same version is not skipped: {report:?}"
    );
    assert_eq!(french_name(&app, "menu_item", id), "Maki B");
    let epochs: i64 = query(
        &app,
        "SELECT reset_epoch FROM catalog_sync_cursor WHERE id = 1",
        [],
    );
    assert_eq!(epochs, 2);
    sync_catalog(&app).await;
    assert!(merged_item(&mock, &mochi_key).is_object());
    assert_converged(&app, &mock);
}

/// A local edit made while the first export is on its way (after the read of the menu, before
/// pili-api received it): pili-api stamps the export's values at its `exported_at`, the
/// instant of the read (step 6b Q2), so the edit, sent after the first sync with its own
/// instant, is the latest write on both sides and the first sync's replay never brings the
/// exported value back. Nothing is journalled again.
#[tokio::test]
async fn an_edit_made_while_the_first_export_travels_is_not_lost_to_its_replay() {
    let (app, _dir, mock) = app().await;
    let (id, key) = seeded_product(&app);
    let exported = price(&app, id);
    let db = std::sync::Arc::clone(&app.state.poller_db);
    mock.before_put(move || {
        use pos_pili_api::keys::Entity;
        let db = db.lock().unwrap();
        let before = pos_pili_api::changes::prepare(&db, Entity::Item, id).unwrap();
        db.execute(
            "UPDATE menu_items SET price_cents = 4242 WHERE id = ?1",
            [id],
        )
        .unwrap();
        pos_pili_api::changes::record(&db, Entity::Item, id, before.as_ref(), "Till").unwrap();
    });
    assert!(
        mock.inner().catalog.first_sync_at.is_none(),
        "the dashboard's values stamped when received"
    );
    let report = sync_catalog(&app).await;
    assert!(report.baseline_sent, "{report:?}");
    assert!(
        mock.inner().before_put.is_none(),
        "the edit was made meanwhile"
    );
    assert_ne!(exported, 4242);
    assert_eq!(price(&app, id), 4242, "{report:?}");
    assert_eq!(
        remote_field(&mock, "item", &key, "price_cents"),
        Some(json!(4242))
    );
    let states = pos_states(&app, &key, "price_cents");
    assert_eq!(
        states.iter().map(|(s, _)| s.as_str()).collect::<Vec<_>>(),
        vec!["applied"],
        "{states:?}"
    );
    // pili-api stamped the export's price at `exported_at`, before the edit.
    let put = mock.inner().catalogs[0].clone();
    let exported_at =
        chrono::DateTime::parse_from_rfc3339(put["exported_at"].as_str().unwrap()).unwrap();
    let first: Value = mock
        .catalog_feed()
        .into_iter()
        .find(|c| c["key"] == json!(key) && c["field"] == "_create")
        .unwrap();
    let stamped =
        chrono::DateTime::parse_from_rfc3339(first["changed_at"].as_str().unwrap()).unwrap();
    assert!(
        (stamped - exported_at).num_milliseconds().abs() < 1,
        "{stamped} {exported_at}"
    );
    assert_converged(&app, &mock);
}

/// pili-api's first sync matches the export with the dashboard menu by code first (the same
/// normalized French name and kind needed), and a linked product keeps the dashboard's
/// category: here a category only the dashboard has, which the POS gets as a `d-` category.
#[tokio::test]
async fn a_first_sync_moves_a_pos_product_into_a_dashboard_category() {
    let (app, _dir, mock) = app().await;
    let (id, key) = seeded_product(&app);
    let mut input = product_input(&app, id);
    input.code = Some("M77".into());
    do_menu_save_product(&app.state, input).unwrap();
    let name = french_name(&app, "menu_item", id);
    let pos_category = category_of(&app, id);
    mock.dashboard_menu(json!({
        "categories": [{ "key": "web-c9", "names": { "fr": "Plats du chef" }, "sort_order": 4 }],
        "items": [{ "key": "web-i9", "category_key": "web-c9", "kind": "product", "code": "m77",
                    "names": { "fr": name.to_uppercase() },
                    "price_cents": 1, "vat_eat_in": "B", "vat_takeaway": "C" }]
    }));
    let report = sync_catalog(&app).await;
    assert!(report.baseline_sent, "{report:?}");
    let answer = &mock.requests("PUT", "/catalog")[0];
    assert_eq!(answer.status, 202);
    let moved = category_of(&app, id);
    assert_ne!(moved, pos_category);
    let moved_key: String = query(
        &app,
        "SELECT external_id FROM categories WHERE id = ?1",
        [moved],
    );
    assert!(moved_key.starts_with("d-"), "{moved_key}");
    assert_eq!(french_name(&app, "category", moved), "Plats du chef");
    assert_eq!(
        remote_field(&mock, "item", &key, "category_key"),
        Some(json!(moved_key))
    );
    assert_eq!(
        (
            report.remote_superseded,
            report.remote_rejected,
            report.remote_held
        ),
        (0, 0, 0),
        "{report:?}"
    );
    assert_converged(&app, &mock);
}

/// A code match whose French name differs waits for a manual link in the dashboard (`pending`
/// and `pending_keys` in the first sync's answer, step 6b Q1). A POS edit of that product is
/// held before it is sent (its key is in the list), and so is the `_create` of a group made
/// under it; an edit pili-api answers `held` itself (a key the list did not name) is held the
/// same way. Nothing goes again while the key waits; once the owner made the link, the key
/// shows up in the feed and the same changes go through with their own ids and instants.
#[tokio::test]
async fn a_change_of_a_product_waiting_for_a_manual_link_is_held_until_linked() {
    let (app, _dir, mock) = app().await;
    let (id, key) = seeded_product(&app);
    let mut input = product_input(&app, id);
    input.code = Some("M78".into());
    do_menu_save_product(&app.state, input).unwrap();
    mock.dashboard_menu(json!({
        "categories": [],
        "items": [{ "key": "web-i8", "category_key": "web-c0", "kind": "product", "code": "M78",
                    "names": { "fr": "Un autre nom" },
                    "price_cents": 1, "vat_eat_in": "B", "vat_takeaway": "C" }]
    }));
    let report = sync_catalog(&app).await;
    assert!(report.baseline_sent, "{report:?}");
    let put: Vec<Value> = mock.inner().catalogs.clone();
    assert_eq!(put.len(), 1);
    assert!(!mock.inner().catalog.awaiting.is_empty());
    assert!(merged_item(&mock, &key).is_null(), "not created: it waits");
    let listed: i64 = query(
        &app,
        "SELECT COUNT(*) FROM catalog_pending_keys WHERE entity = 'item' AND key = ?1",
        [&key],
    );
    assert_eq!(listed, 1, "pending_keys of the baseline answer kept");

    // Held before it is sent: the key is listed.
    set_price(&app, id, 1234);
    let posts = mock.requests("POST", "/catalog/changes").len();
    let report = sync_catalog(&app).await;
    assert_eq!(
        (report.waiting_link, report.invalid, report.applied),
        (1, 0, 0),
        "{report:?}"
    );
    assert_eq!(
        mock.requests("POST", "/catalog/changes").len(),
        posts,
        "nothing sent"
    );
    let states = pos_states(&app, &key, "price_cents");
    let (state, message) = states.last().unwrap().clone();
    assert_eq!(state, "pending");
    assert!(message.unwrap().contains("manual link"));

    // pili-api answers `held` for a key the POS did not know waits: held the same way.
    app.state
        .db
        .lock()
        .unwrap()
        .execute_batch(
            "DELETE FROM catalog_pending_keys;
             UPDATE catalog_change_state SET held_reason = NULL, held_entity = NULL,
                    held_key = NULL WHERE state = 'pending';",
        )
        .unwrap();
    catalog_sync_due_now(&app);
    let report = sync_catalog(&app).await;
    assert_eq!((report.waiting_link, report.invalid), (1, 0), "{report:?}");
    let held = mock.requests("POST", "/catalog/changes").len();
    assert_eq!(held, posts + 1, "sent once, answered held");
    let health = pos_engine::commands::menu_sync::do_catalog_sync_status(&app.state).unwrap();
    assert_eq!(health.waiting_link, 1);
    assert_eq!(health.pending, 0, "a held change is not counted as pending");
    assert_eq!(health.waiting_keys.len(), 1, "{health:?}");
    assert_eq!(health.waiting_keys[0].key, key);
    assert!(health.waiting_keys[0].name.is_some());
    // Not sent again while the key waits.
    catalog_sync_due_now(&app);
    sync_catalog(&app).await;
    assert_eq!(mock.requests("POST", "/catalog/changes").len(), held);

    let sent_id: String = query(
        &app,
        "SELECT c.change_id FROM catalog_changes c
         JOIN catalog_change_state s ON s.change_id = c.change_id
         WHERE c.origin = 'pos' AND c.key = ?1 AND c.field = 'price_cents'
         ORDER BY c.id DESC LIMIT 1",
        [&key],
    );
    mock.link("item", &key).unwrap();
    // The link shows in the feed: the key is released, the same change goes next pass.
    let report = sync_catalog(&app).await;
    let report = if report.applied == 0 {
        sync_catalog(&app).await
    } else {
        report
    };
    assert_eq!(report.applied, 1, "{report:?}");
    assert_eq!(
        pos_states(&app, &key, "price_cents").last().unwrap().0,
        "applied"
    );
    let resent = mock
        .inner()
        .catalog
        .received
        .iter()
        .filter(|c| c["change_id"] == json!(sent_id))
        .count();
    assert_eq!(resent, 2, "the same change_id, sent again once linked");
    assert_eq!(
        remote_field(&mock, "item", &key, "price_cents"),
        Some(json!(1234))
    );
    assert_eq!(price(&app, id), 1234);
    let listed: i64 = query(&app, "SELECT COUNT(*) FROM catalog_pending_keys", []);
    assert_eq!(listed, 0);
    assert_converged(&app, &mock);
}

/// A first sync whose seeded category waits for a manual link (two dashboard categories carry
/// its French name), then, on the POS, a new product in it, a later price, a group and an
/// option. Returns (category key, product id, product key, group key, option key).
async fn under_a_waiting_category(
    app: &TestApp,
    mock: &PiliApiMock,
) -> (String, i64, String, String, String) {
    let (seeded, _) = seeded_product(app);
    let category = category_of(app, seeded);
    let category_key = category_key_of(app, seeded);
    let name = french_name(app, "category", category);
    mock.dashboard_menu(json!({
        "categories": [
            { "key": "web-c1", "names": { "fr": name } },
            { "key": "web-c2", "names": { "fr": name } }
        ],
        "items": []
    }));
    let report = sync_catalog(app).await;
    assert!(report.baseline_sent, "{report:?}");
    let listed: i64 = query(
        app,
        "SELECT COUNT(*) FROM catalog_pending_keys WHERE entity = 'category' AND key = ?1",
        [&category_key],
    );
    assert_eq!(listed, 1, "the category waits for a manual link");

    let mut input = product_input(app, seeded);
    input.id = None;
    input.names = [("fr".to_string(), "Dorayaki".to_string())].into();
    input.code = None;
    input.price_cents = 400;
    let product = do_menu_save_product(&app.state, input).unwrap().id;
    let product_key: String = query(
        app,
        "SELECT external_id FROM menu_items WHERE id = ?1",
        [product],
    );
    set_price(app, product, 480);
    let group = do_menu_save_modifier_group(
        &app.state,
        SaveModifierGroupInput {
            id: None,
            menu_item_id: product,
            names: [("fr".to_string(), "Garniture".to_string())].into(),
            min_select: 0,
            max_select: 1,
            sort_order: 0,
            active: true,
            base: None,
        },
    )
    .unwrap()
    .id;
    let option = do_menu_save_modifier(
        &app.state,
        SaveModifierInput {
            id: None,
            group_id: group,
            names: [("fr".to_string(), "Anko".to_string())].into(),
            price_cents: 30,
            sort_order: 0,
            active: true,
            base: None,
        },
    )
    .unwrap()
    .id;
    let group_key: String = query(
        app,
        "SELECT external_id FROM modifier_groups WHERE id = ?1",
        [group],
    );
    let option_key: String = query(
        app,
        "SELECT external_id FROM modifiers WHERE id = ?1",
        [option],
    );
    (category_key, product, product_key, group_key, option_key)
}

/// After the link the new product, its later price, its group and its option are on pili-api,
/// and nothing of it was ever refused.
async fn linked_and_landed(
    app: &TestApp,
    mock: &PiliApiMock,
    category_key: &str,
    (product_key, group_key, option_key): (&str, &str, &str),
) {
    mock.link("category", category_key).unwrap();
    for _ in 0..3 {
        catalog_sync_due_now(app);
        sync_catalog(app).await;
    }
    assert!(
        merged_item(mock, product_key).is_object(),
        "the product is on pili-api"
    );
    assert_eq!(
        remote_field(mock, "item", product_key, "price_cents"),
        Some(json!(480)),
        "the later price"
    );
    assert!(
        remote_entity(
            mock.inner().catalog.current.as_ref().unwrap(),
            "group",
            group_key
        )
        .is_some(),
        "the group"
    );
    assert!(
        remote_entity(
            mock.inner().catalog.current.as_ref().unwrap(),
            "option",
            option_key
        )
        .is_some(),
        "the option"
    );
    let invalid: i64 = query(
        app,
        "SELECT COUNT(*) FROM catalog_change_state WHERE state = 'invalid'",
        [],
    );
    assert_eq!(invalid, 0, "nothing refused for good");
    let pending: i64 = query(
        app,
        "SELECT COUNT(*) FROM catalog_change_state s JOIN catalog_changes c
             ON c.change_id = s.change_id
         WHERE s.state = 'pending' AND c.origin = 'pos'",
        [],
    );
    assert_eq!(pending, 0, "everything went through");
}

/// The product made on the POS in a category that waits for a manual link: its `_create` is held
/// for the category before it is sent, and so are its later price and the `_create`s of its
/// group and of that group's option (pili-api does not know the product until its `_create`
/// goes through, so each would come back `invalid` for good). Once the owner links the category,
/// all of it goes out, parents first.
#[tokio::test]
async fn the_children_of_a_held_create_wait_with_it() {
    let (app, _dir, mock) = app().await;
    let (category_key, _, product_key, group_key, option_key) =
        under_a_waiting_category(&app, &mock).await;
    let posts = mock.requests("POST", "/catalog/changes").len();
    let report = sync_catalog(&app).await;
    assert_eq!(
        (report.invalid, report.applied),
        (0, 0),
        "nothing sent: {report:?}"
    );
    assert_eq!(report.waiting_link, 4, "{report:?}");
    assert_eq!(mock.requests("POST", "/catalog/changes").len(), posts);
    linked_and_landed(
        &app,
        &mock,
        &category_key,
        (&product_key, &group_key, &option_key),
    )
    .await;
}

/// The same, when the POS did not know the category waits (no list): the product's `_create`
/// goes alone, its price, group and option wait for a later batch (sent with it, pili-api would
/// answer them `invalid`, unknown product or group, and may keep that answer for their ids).
/// pili-api answers the `_create` `held`: the others are held with it before they go out, and
/// all of it goes through after the link.
#[tokio::test]
async fn a_child_refused_in_the_batch_that_held_its_parent_waits_with_it() {
    let (app, _dir, mock) = app().await;
    let (category_key, _, product_key, group_key, option_key) =
        under_a_waiting_category(&app, &mock).await;
    app.state
        .db
        .lock()
        .unwrap()
        .execute("DELETE FROM catalog_pending_keys", [])
        .unwrap();
    let report = sync_catalog(&app).await;
    assert_eq!(report.invalid, 0, "{report:?}");
    assert_eq!(report.waiting_link, 4, "{report:?}");
    let sent: Vec<(String, String)> = mock
        .inner()
        .catalog
        .received
        .iter()
        .filter(|c| {
            c["key"] == json!(product_key)
                || c["key"] == json!(group_key)
                || c["key"] == json!(option_key)
        })
        .map(|c| {
            (
                c["key"].as_str().unwrap().to_string(),
                c["field"].as_str().unwrap().to_string(),
            )
        })
        .collect();
    assert_eq!(
        sent,
        vec![(product_key.clone(), "_create".to_string())],
        "only the product's `_create` went out"
    );
    linked_and_landed(
        &app,
        &mock,
        &category_key,
        (&product_key, &group_key, &option_key),
    )
    .await;
}

/// A feed change that loses to the local clock but carries the value the POS already has is
/// journalled `superseded` with the message "same value" (never `applied`), and is no conflict:
/// the status panel does not list it.
#[tokio::test]
async fn a_losing_change_with_the_local_value_is_superseded_as_the_same_value() {
    let (app, _dir, mock) = synced().await;
    let (id, key) = seeded_product(&app);
    set_price(&app, id, 777);
    sync_catalog(&app).await;
    mock.inject_feed(
        json!({ "change_id": "d-old-777", "entity": "item", "key": key,
        "field": "price_cents", "value": 777, "changed_at": "2020-01-01T00:00:00Z" }),
    );
    let report = sync_catalog(&app).await;
    assert_eq!(
        (
            report.remote_same,
            report.remote_superseded,
            report.remote_applied
        ),
        (1, 0, 0),
        "{report:?}"
    );
    let (state, message): (String, Option<String>) = app
        .state
        .db
        .lock()
        .unwrap()
        .query_row(
            "SELECT state, message FROM catalog_change_state WHERE change_id = 'd-old-777'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(
        (state.as_str(), message.as_deref()),
        ("superseded", Some("same value"))
    );
    let status = pos_engine::commands::menu_sync::do_catalog_sync_status(&app.state).unwrap();
    let listed = serde_json::to_string(&status).unwrap();
    assert!(
        !listed.contains("d-old-777") && !listed.contains("same value"),
        "{listed}"
    );
    assert_eq!(price(&app, id), 777);
}

/// Step 6b Q3: at the first sync a linked category keeps the dashboard's `sort_order` (the
/// webshop layout, a change of origin `dashboard` the POS takes), while a linked product keeps
/// the POS's `sort_order`.
#[tokio::test]
async fn a_first_sync_keeps_the_dashboard_category_order_and_the_pos_product_order() {
    let (app, _dir, mock) = app().await;
    let (id, key) = seeded_product(&app);
    let category = category_of(&app, id);
    let category_key = category_key_of(&app, id);
    let category_name = french_name(&app, "category", category);
    let item_name = french_name(&app, "menu_item", id);
    let item_order: i64 = query(
        &app,
        "SELECT sort_order FROM menu_items WHERE id = ?1",
        [id],
    );
    mock.dashboard_menu(json!({
        "categories": [{ "key": "web-c1", "names": { "fr": category_name }, "sort_order": 77 }],
        "items": [{ "key": "web-i1", "category_key": "web-c1", "kind": "product",
                    "names": { "fr": item_name }, "sort_order": 4242,
                    "price_cents": 1, "vat_eat_in": "B", "vat_takeaway": "C" }]
    }));
    let report = sync_catalog(&app).await;
    assert!(report.baseline_sent, "{report:?}");
    let order: i64 = query(
        &app,
        "SELECT sort_order FROM categories WHERE id = ?1",
        [category],
    );
    assert_eq!(
        order, 77,
        "the dashboard's category order is kept: {report:?}"
    );
    assert_eq!(
        remote_field(&mock, "category", &category_key, "sort_order"),
        Some(json!(77))
    );
    let now: i64 = query(
        &app,
        "SELECT sort_order FROM menu_items WHERE id = ?1",
        [id],
    );
    assert_eq!(now, item_order, "the POS's product order is kept");
    assert_eq!(
        remote_field(&mock, "item", &key, "sort_order"),
        Some(json!(item_order))
    );
    // After the first sync an export overrides nothing: a later PUT is only stored.
    assert_converged(&app, &mock);
}

/// Step 6b Q5: a category made in the dashboard after a backup of pili-api reached the POS;
/// pili-api is restored: the POS sends it again as a `_create` with its `d-` key and the
/// author `restore:dashboard`, so the owner can tell it in the dashboard.
#[tokio::test]
async fn after_a_restore_a_dashboard_entity_goes_back_with_its_d_key() {
    let (app, _dir, mock) = synced().await;
    let backup = mock.backup_catalog();
    let made = mock.dashboard_change(json!({ "entity": "category", "key": "d-nouveau",
        "field": "_create",
        "value": { "key": "d-nouveau", "names": { "fr": "Nouveautés" }, "visible": true } }));
    assert_eq!(made["outcome"], "applied", "{made}");
    sync_catalog(&app).await;
    let here: i64 = query(
        &app,
        "SELECT COUNT(*) FROM categories WHERE external_id = 'd-nouveau'",
        [],
    );
    assert_eq!(here, 1);
    mock.restore_catalog(backup);
    let report = sync_catalog(&app).await;
    assert!(report.pull_reset && report.snapshot_applied, "{report:?}");
    sync_catalog(&app).await;
    let sent: Vec<Value> = mock
        .inner()
        .catalog
        .received
        .iter()
        .filter(|c| c["key"] == "d-nouveau" && c["field"] == "_create")
        .cloned()
        .collect();
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(sent[0]["author"], "restore:dashboard");
    assert_eq!(sent[0]["value"]["key"], "d-nouveau");
    let feed_has = mock
        .catalog_feed()
        .iter()
        .any(|c| c["key"] == "d-nouveau" && c["field"] == "_create");
    assert!(feed_has, "on pili-api again");
    assert_converged(&app, &mock);
}
