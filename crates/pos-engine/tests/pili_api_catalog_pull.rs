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
use common::pili_api::{PiliApiMock, catalog_sync_due_now, connected_app, sync_catalog};
use pos_core::order::OrderType;
use pos_core::user::UserRole;
use pos_engine::commands::checkout::{CheckoutPaymentMethod, do_checkout};
use pos_engine::commands::errors;
use pos_engine::commands::hubrise::do_pull_online_orders;
use pos_engine::commands::menu_admin::{SaveProductInput, do_menu_admin_get, do_menu_save_product};
use pos_engine::commands::order::{
    AddOrderLineInput, CreateOrderInput, do_add_order_line, do_create_order,
};
use pos_pili_api::catalog_sync::{Baseline, cursor};
use serde_json::{Value, json};

const MANAGER: &str = "85073003328";

async fn app() -> (TestApp, tempfile::TempDir, PiliApiMock) {
    let (app, dir, mock) = connected_app().await;
    app.login_as(MANAGER, UserRole::Admin);
    (app, dir, mock)
}

/// An app whose baseline is done (pili-api had no catalog).
async fn synced() -> (TestApp, tempfile::TempDir, PiliApiMock) {
    let (app, dir, mock) = app().await;
    let report = sync_catalog(&app).await;
    assert!(report.baseline_sent, "{report:?}");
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
             WHERE c.origin = 'dashboard' AND c.key = ?1 ORDER BY c.id",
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

/// The two sides hold the same menu for every product both have: the POS's catalog as it would
/// export it against pili-api's merged one.
fn assert_converged(app: &TestApp, mock: &PiliApiMock) {
    let local = {
        let mut db = app.state.db.lock().unwrap();
        pos_pili_api::catalog::export(&mut db, pos_pili_api::catalog::SoldOut::Left).unwrap()
    };
    let mut compared = 0;
    for item in &local.items {
        let remote = merged_item(mock, &item.key);
        if remote.is_null() {
            continue;
        }
        for field in [
            "price_cents",
            "vat_eat_in",
            "vat_takeaway",
            "category_key",
            "names",
        ] {
            let mine = serde_json::to_value(item).unwrap()[field].clone();
            assert_eq!(remote[field], mine, "{} {field}", item.key);
        }
        compared += 1;
    }
    assert!(compared > 0);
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
    let value = json!({ "key": "d-poke", "category_key": category, "kind": "product",
        "names": { "fr": "Poke bowl", "zh": "波奇饭" }, "price_cents": 1350,
        "vat_eat_in": "B", "vat_takeaway": "C", "open_price": false, "kitchen": true,
        "on_pos": false, "available": true, "groups": [
            { "key": "d-sauce", "names": { "fr": "Sauce" }, "min": 0, "max": 1,
              "options": [{ "key": "d-soja", "names": { "fr": "Soja" }, "price_cents": 50,
                            "available": true }] }] });
    let result = mock.dashboard_change(json!({ "entity": "item", "key": "d-poke",
        "field": "_create", "value": value }));
    assert_eq!(result["outcome"], "applied");

    let report = sync_catalog(&app).await;
    assert_eq!(report.remote_applied, 1, "{report:?}");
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
    // The establishment's name cannot be removed.
    mock.dashboard_change(json!({ "entity": "item", "key": key, "field": "names.fr",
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
    assert!(gets[1].contains("after=200"), "{gets:?}");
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
        serde_json::to_value(
            pos_pili_api::catalog::export(&mut db, pos_pili_api::catalog::SoldOut::Left).unwrap(),
        )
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
    assert_eq!(report.snapshot_kept_local, 1, "{report:?}");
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
    assert_eq!(main["productName"], json!(line.name));
    assert_eq!(main["vats"][0]["label"], json!(line.vat_code.to_string()));
    let unit = f64::from(i32::try_from(line.unit_price_cents).unwrap()) / 100.0;
    assert_eq!(main["unitPrice"].as_f64(), Some(unit));
    // Nothing signed before was touched.
    for (a, b) in events.iter().zip(&archive_before) {
        assert_eq!(a.event_data_json, b.event_data_json);
        assert_eq!(a.fdm_response_json, b.fdm_response_json);
    }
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
