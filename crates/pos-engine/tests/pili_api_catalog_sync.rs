//! The two-way catalog sync, POS side (contract v1.1, section 5; step 2):
//! every menu editor save and every `set_allergens` is journalled per
//! field in the transaction of the edit and pushed by the outbox worker
//! (`POST /catalog/changes`), after a baseline (`GET /catalog`, then the
//! whole menu with `PUT /catalog` when pili-api has none).

#![cfg(feature = "hubrise")]
#![expect(
    clippy::unwrap_used,
    reason = "test code: a failed setup is the test's failure"
)]

use std::collections::BTreeMap;

use pos_engine_testkit as common;

use common::TestApp;
use common::pili_api::{PiliApiMock, catalog_sync_due_now, connected_app, sync_catalog};
use pos_core::order::OrderType;
use pos_core::user::UserRole;
use pos_engine::commands::allergens::{SetAllergensInput, do_set_allergens};
use pos_engine::commands::hubrise::do_export_catalog;
use pos_engine::commands::menu_admin::{
    SaveCategoryInput, SaveModifierGroupInput, SaveModifierInput, SaveProductInput,
    do_menu_admin_get, do_menu_save_category, do_menu_save_modifier, do_menu_save_modifier_group,
    do_menu_save_product,
};
use pos_engine::commands::order::{
    AddOrderLineInput, CreateOrderInput, do_add_order_line, do_create_order,
};
use pos_engine::commands::tables::do_sign_table_order;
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
    assert_eq!(mock.inner().catalogs.len(), 1);
    (app, dir, mock)
}

fn names(fr: &str) -> BTreeMap<String, String> {
    [("fr".to_string(), fr.to_string())].into()
}

/// A product of the seeded menu the editor can change: its id and key.
fn seeded_product(app: &TestApp) -> (i64, String) {
    app.state
        .db
        .lock()
        .unwrap()
        .query_row(
            "SELECT m.id, m.external_id FROM menu_items m JOIN categories c ON c.id = m.category_id
             WHERE m.kind = 'product' AND m.on_pos = 1 AND m.active = 1 AND c.hidden = 0
               AND m.external_id NOT LIKE 'pili:%' ORDER BY m.id LIMIT 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap()
}

/// The editor's input for product `id` as it is now, with the row as its base (as both UIs send
/// it).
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
        base: Some(p.clone()),
    }
}

fn set_price(app: &TestApp, id: i64, cents: i64) {
    let mut input = product_input(app, id);
    input.price_cents = cents;
    do_menu_save_product(&app.state, input).unwrap();
}

/// The journal: (entity, key, field, value, state).
/// The feed without the first sync's own changes: what the POS pushed (and
/// the dashboard's edits).
fn pushed(mock: &PiliApiMock) -> Vec<Value> {
    mock.catalog_feed()
        .into_iter()
        .filter(|c| c["author"] != "first sync")
        .collect()
}

fn query<T: rusqlite::types::FromSql>(app: &TestApp, sql: &str, p: impl rusqlite::Params) -> T {
    app.state
        .db
        .lock()
        .unwrap()
        .query_row(sql, p, |r| r.get(0))
        .unwrap()
}

fn journal(app: &TestApp) -> Vec<(String, String, String, Value, String)> {
    let db = app.state.db.lock().unwrap();
    let mut stmt = db
        .prepare(
            "SELECT c.entity, c.key, c.field, c.value_json, s.state
             FROM catalog_changes c JOIN catalog_change_state s ON s.change_id = c.change_id
             WHERE c.author <> 'first sync'
             ORDER BY c.id",
        )
        .unwrap();
    stmt.query_map([], |r| {
        Ok((
            r.get(0)?,
            r.get(1)?,
            r.get(2)?,
            serde_json::from_str::<Value>(&r.get::<_, String>(3)?).unwrap(),
            r.get(4)?,
        ))
    })
    .unwrap()
    .collect::<rusqlite::Result<_>>()
    .unwrap()
}

fn pending(app: &TestApp) -> i64 {
    pos_pili_api::catalog_sync::pending_count(&app.state.db.lock().unwrap()).unwrap()
}

fn posts(mock: &PiliApiMock) -> Vec<Value> {
    mock.requests("POST", "/catalog/changes")
        .into_iter()
        .filter_map(|r| r.body)
        .collect()
}

fn point_at(app: &TestApp, url: &str) {
    if let Some(section) = app.state.config.lock().unwrap().pili_api.as_mut() {
        section.url = url.to_string();
    }
}

#[tokio::test]
async fn the_first_sync_sends_the_whole_menu_and_carries_the_earlier_edits() {
    let (app, _dir, mock) = app().await;
    let (id, key) = seeded_product(&app);
    set_price(&app, id, 1234);
    assert_eq!(pending(&app), 1);

    let report = sync_catalog(&app).await;
    assert!(report.baseline_sent && !report.baseline_pending_pull);
    assert_eq!(
        mock.requests("GET", "/catalog")
            .iter()
            .filter(|r| r.path == "/catalog")
            .count(),
        1,
        "pili-api asked first"
    );
    let put = mock.inner().catalogs[0].clone();
    let item = put["catalog"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["key"] == json!(key))
        .unwrap()
        .clone();
    assert_eq!(item["price_cents"], 1234, "the edit is in the baseline");
    // The edit is carried by the baseline: not sent again.
    assert_eq!(journal(&app)[0].4, "baseline");
    assert_eq!(posts(&mock).len(), 0);
    // The baseline's cursor is the head before the first sync's own
    // changes (0); the same pass read their replay up to the head.
    assert_eq!(mock.requests("PUT", "/catalog").len(), 1);
    let state = cursor(&app.state.db.lock().unwrap()).unwrap();
    assert_eq!(
        (state.baseline, state.changes_version),
        (Baseline::Done, Some(mock.inner().catalog.head))
    );
    assert!(
        mock.requests("GET", "/catalog/changes")[0]
            .path
            .contains("after=0")
    );
}

#[tokio::test]
async fn when_pili_api_has_a_catalog_it_is_merged_before_anything_is_pushed() {
    let (app, _dir, mock) = app().await;
    mock.hold_catalog(json!({ "categories": [], "items": [] }));
    let (id, key) = seeded_product(&app);
    set_price(&app, id, 999);

    let report = sync_catalog(&app).await;
    assert!(
        report.snapshot_applied && !report.baseline_pending_pull && !report.baseline_sent,
        "{report:?}"
    );
    let state = cursor(&app.state.db.lock().unwrap()).unwrap();
    assert_eq!(state.baseline, Baseline::Done);
    // Never overwritten by a whole catalog: the local rows pili-api does
    // not hold go as `_create`s, the edit carried by its product's.
    assert_eq!(mock.inner().catalogs.len(), 0);
    assert!(report.snapshot_pushed_creates > 0, "{report:?}");
    assert_eq!(pending(&app), 0);
    let created = mock
        .catalog_feed()
        .into_iter()
        .find(|c| c["key"] == json!(key))
        .unwrap();
    assert_eq!(created["field"], "_create");
    assert_eq!(created["value"]["price_cents"], 999);
}

/// The manual export before the first sync is the same pass: `GET /catalog`
/// first, and a pili-api that already holds a catalog gets it merged, never
/// a whole `PUT /catalog` over it.
#[tokio::test]
async fn a_manual_export_onto_an_existing_catalog_merges_it_and_never_puts() {
    let (app, _dir, mock) = app().await;
    mock.hold_catalog(json!({ "categories": [], "items": [] }));
    let (id, key) = seeded_product(&app);
    set_price(&app, id, 999);

    do_export_catalog(&app.state).await.unwrap();
    assert!(mock.requests("PUT", "/catalog").is_empty(), "no whole PUT");
    assert_eq!(mock.inner().catalogs.len(), 0);
    assert!(!mock.requests("GET", "/catalog").is_empty());
    let state = cursor(&app.state.db.lock().unwrap()).unwrap();
    assert_eq!(state.baseline, Baseline::Done);
    let created = mock
        .catalog_feed()
        .into_iter()
        .find(|c| c["key"] == json!(key))
        .unwrap();
    assert_eq!(created["field"], "_create");
    assert_eq!(created["value"]["price_cents"], 999);
}

#[tokio::test]
async fn an_edit_made_offline_is_queued_and_pushed_later() {
    let (app, _dir, mock) = synced().await;
    let (id, key) = seeded_product(&app);
    point_at(&app, "http://127.0.0.1:9");
    set_price(&app, id, 1111);
    let report = sync_catalog(&app).await;
    assert_eq!(report.retried, 1);
    assert_eq!(pending(&app), 1, "the change waits");
    let state = cursor(&app.state.db.lock().unwrap()).unwrap();
    assert!(!state.due && state.last_error.is_some());

    // Back online: held until the backoff ends, then sent.
    point_at(&app, &mock.url);
    assert_eq!(sync_catalog(&app).await.applied, 0);
    catalog_sync_due_now(&app);
    let report = sync_catalog(&app).await;
    assert_eq!(report.applied, 1);
    assert_eq!(pending(&app), 0);
    let feed = pushed(&mock);
    assert_eq!(feed.len(), 1);
    assert_eq!(
        (&feed[0]["key"], &feed[0]["field"], &feed[0]["value"]),
        (&json!(key), &json!("price_cents"), &json!(1111))
    );
    assert_eq!(feed[0]["origin"], "pos");
    assert_eq!(feed[0]["author"], format!("Test {MANAGER}"));
    let changed_at = feed[0]["origin_changed_at"].as_str().unwrap();
    assert!(
        changed_at.ends_with("+01:00") || changed_at.ends_with("+02:00"),
        "{changed_at}: Brussels time with its offset"
    );
    let applied: (String, Option<i64>) = app
        .state
        .db
        .lock()
        .unwrap()
        .query_row(
            "SELECT state, remote_version FROM catalog_change_state",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(applied, ("applied".into(), Some(1)));
}

#[tokio::test]
async fn a_batch_over_200_is_split() {
    let (app, _dir, mock) = synced().await;
    let (id, _) = seeded_product(&app);
    for n in 0..205 {
        set_price(&app, id, 100 + n);
    }
    assert_eq!(pending(&app), 205);
    let report = sync_catalog(&app).await;
    assert_eq!((report.batches, report.applied), (2, 205));
    let sizes: Vec<usize> = posts(&mock)
        .iter()
        .map(|b| b["changes"].as_array().unwrap().len())
        .collect();
    assert_eq!(sizes, vec![200, 5]);
    // Oldest first: the last price is the one pili-api keeps.
    let feed = pushed(&mock);
    assert_eq!(feed.last().unwrap()["value"], 304);
    assert_eq!(feed.first().unwrap()["value"], 100);
}

#[tokio::test]
async fn a_retry_after_a_5xx_sends_the_same_change_once() {
    let (app, _dir, mock) = synced().await;
    let (id, _) = seeded_product(&app);
    set_price(&app, id, 777);
    mock.fault("POST", "/catalog/changes", 503, Some(1));
    let report = sync_catalog(&app).await;
    assert_eq!((report.retried, report.applied), (1, 0));
    assert_eq!(pending(&app), 1);

    // The answer of an earlier attempt got lost after pili-api applied it.
    let sent = posts(&mock);
    let change = sent[0]["changes"][0].clone();
    let first = mock.inner().submit_change(&change);
    assert_eq!(first["outcome"], "applied");

    catalog_sync_due_now(&app);
    let report = sync_catalog(&app).await;
    assert_eq!(report.applied, 1);
    let again = posts(&mock);
    assert_eq!(again.len(), 2, "the 503, then the retry");
    assert_eq!(again[1]["changes"][0]["change_id"], change["change_id"]);
    let feed = pushed(&mock);
    assert_eq!(feed.len(), 1, "applied once");
    let version: Option<i64> = app
        .state
        .db
        .lock()
        .unwrap()
        .query_row(
            "SELECT remote_version FROM catalog_change_state WHERE change_id = ?1",
            [change["change_id"].as_str().unwrap()],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(version, first["version"].as_i64());
}

#[tokio::test]
async fn an_invalid_change_is_parked_for_good() {
    let (app, _dir, mock) = synced().await;
    let (id, key) = seeded_product(&app);
    // A change pili-api refuses (the editor would never write it).
    app.state
        .db
        .lock()
        .unwrap()
        .execute_batch(&format!(
            "INSERT INTO catalog_changes
                (change_id, origin, author, entity, key, field, value_json, changed_at)
                VALUES ('bad-1', 'pos', 'M', 'item', '{key}', 'vat_eat_in', '\"Q\"',
                        '2026-12-12T18:00:00.000+01:00');
             INSERT INTO catalog_change_state (change_id) VALUES ('bad-1');"
        ))
        .unwrap();
    set_price(&app, id, 888);
    let report = sync_catalog(&app).await;
    assert_eq!((report.invalid, report.applied), (1, 1));
    let (state, message): (String, Option<String>) = app
        .state
        .db
        .lock()
        .unwrap()
        .query_row(
            "SELECT state, message FROM catalog_change_state WHERE change_id = 'bad-1'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(state, "invalid");
    assert!(message.unwrap().contains("vat_eat_in"));
    // Final: never sent again.
    sync_catalog(&app).await;
    assert_eq!(posts(&mock).len(), 1);
    assert!(
        app.state
            .db
            .lock()
            .unwrap()
            .execute(
                "UPDATE catalog_change_state SET state = 'pending' WHERE change_id = 'bad-1'",
                []
            )
            .is_err()
    );
}

#[tokio::test]
async fn the_gift_voucher_product_is_never_sent() {
    let (app, _dir, mock) = app().await;
    // The editor and the allergens refuse it.
    let mut voucher = product_input(&app, seeded_product(&app).0);
    voucher.id = Some(990_001);
    assert!(do_menu_save_product(&app.state, voucher).is_err());
    let refused = do_set_allergens(
        &app.state,
        SetAllergensInput {
            entity_type: "menu_item".into(),
            entity_id: 990_001,
            declared: true,
            contains: vec!["milk".into()],
            may_contain: vec![],
        },
    );
    assert!(refused.is_err());
    // Even asked directly, the journal leaves it out.
    {
        let db = app.state.db.lock().unwrap();
        let entity = pos_pili_api::keys::Entity::Item;
        assert!(
            pos_pili_api::changes::prepare(&db, entity, 990_001)
                .unwrap()
                .is_none()
        );
        assert_eq!(
            pos_pili_api::changes::record(&db, entity, 990_001, None, "M").unwrap(),
            0
        );
    }
    let (id, _) = seeded_product(&app);
    set_price(&app, id, 1500);
    sync_catalog(&app).await;
    catalog_sync_due_now(&app);
    set_price(&app, id, 1600);
    sync_catalog(&app).await;
    let mut everything = serde_json::to_string(&mock.inner().catalogs).unwrap();
    everything.push_str(&serde_json::to_string(&posts(&mock)).unwrap());
    assert!(
        !everything.contains("pili:"),
        "no system key leaves the POS"
    );
    assert!(
        journal(&app)
            .iter()
            .all(|(_, key, ..)| !key.starts_with("pili:"))
    );
}

#[tokio::test]
async fn an_allergen_change_is_sent() {
    let (app, _dir, mock) = synced().await;
    let (id, key) = seeded_product(&app);
    let changed = do_set_allergens(
        &app.state,
        SetAllergensInput {
            entity_type: "menu_item".into(),
            entity_id: id,
            declared: true,
            contains: vec!["sesame".into(), "fish".into()],
            may_contain: vec!["gluten".into()],
        },
    )
    .unwrap();
    assert!(changed);
    assert_eq!(sync_catalog(&app).await.applied, 1);
    let feed = pushed(&mock);
    assert_eq!(feed.len(), 1);
    assert_eq!(
        (&feed[0]["key"], &feed[0]["field"]),
        (&json!(key), &json!("allergens"))
    );
    assert_eq!(
        feed[0]["value"],
        json!({ "contains": ["fish", "sesame"], "may_contain": ["gluten"] })
    );
    // Back to "no information": null.
    do_set_allergens(
        &app.state,
        SetAllergensInput {
            entity_type: "menu_item".into(),
            entity_id: id,
            declared: false,
            contains: vec![],
            may_contain: vec![],
        },
    )
    .unwrap();
    sync_catalog(&app).await;
    assert_eq!(pushed(&mock)[1]["value"], Value::Null);
}

#[tokio::test]
async fn a_create_is_sent_with_its_key() {
    let (app, _dir, mock) = synced().await;
    let cat = do_menu_save_category(
        &app.state,
        SaveCategoryInput {
            id: None,
            names: names("Desserts"),
            sort_order: 9,
            color: None,
            active: true,
            base: None,
        },
    )
    .unwrap()
    .id;
    let mut input = product_input(&app, seeded_product(&app).0);
    input.id = None;
    input.category_id = cat;
    input.names = names("Mochi");
    input.price_cents = 450;
    input.code = None;
    let item = do_menu_save_product(&app.state, input).unwrap().id;
    let group = do_menu_save_modifier_group(
        &app.state,
        SaveModifierGroupInput {
            id: None,
            menu_item_id: item,
            names: names("Parfum"),
            min_select: 1,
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
            names: names("Matcha"),
            price_cents: 50,
            sort_order: 0,
            active: false,
            base: None,
        },
    )
    .unwrap()
    .id;
    let creates: Vec<(String, String, Value)> = journal(&app)
        .into_iter()
        .map(|(entity, key, field, value, _)| {
            assert_eq!(field, "_create");
            (entity, key, value)
        })
        .collect();
    let keys: Vec<(&str, String)> = creates
        .iter()
        .map(|(e, k, _)| (e.as_str(), k.clone()))
        .collect();
    assert_eq!(
        keys,
        vec![
            ("category", format!("pos-c{cat}")),
            ("item", format!("pos-i{item}")),
            ("group", format!("pos-g{group}")),
            ("option", format!("pos-g{group}|pos-o{option}")),
        ]
    );
    let item_value = &creates[1].2;
    assert_eq!(item_value["category_key"], json!(format!("pos-c{cat}")));
    assert_eq!(item_value["names"]["fr"], "Mochi");
    assert_eq!(item_value["price_cents"], 450);
    assert_eq!(creates[2].2["item_key"], json!(format!("pos-i{item}")));
    assert_eq!(creates[3].2["group_key"], json!(format!("pos-g{group}")));
    assert_eq!(
        creates[3].2["active"], false,
        "an inactive creation is recorded"
    );
    // The keys are on the rows already, before any export.
    let sql = "SELECT external_id FROM modifiers WHERE id = ?1";
    let stored: String = {
        app.state
            .db
            .lock()
            .unwrap()
            .query_row(sql, [option], |r| r.get(0))
    }
    .unwrap();
    assert_eq!(stored, format!("pos-g{group}|pos-o{option}"));

    assert_eq!(sync_catalog(&app).await.applied, 4);
    let current = mock.inner().catalog.current.clone().unwrap();
    let mochi = current["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["key"] == json!(format!("pos-i{item}")))
        .unwrap()
        .clone();
    assert_eq!(mochi["groups"][0]["options"][0]["names"]["fr"], "Matcha");
}

#[tokio::test]
async fn keys_are_stable_across_export_and_changes() {
    let (app, _dir, mock) = app().await;
    // A product made on the POS before this version: no key yet.
    let (seed, _) = seeded_product(&app);
    let old = {
        let db = app.state.db.lock().unwrap();
        db.execute(
            "INSERT INTO menu_items (category_id, price_cents, vat_code, vat_category,
                    kitchen_printer, sort_order, active, kind, on_pos)
             SELECT category_id, 300, 'B', 'food', 1, 99, 1, 'product', 1
             FROM menu_items WHERE id = ?1",
            [seed],
        )
        .unwrap();
        let id = db.last_insert_rowid();
        db.execute(
            "INSERT INTO translations (entity_type, entity_id, field, lang, value)
             VALUES ('menu_item', ?1, 'name', 'fr', 'Edamame')",
            [id],
        )
        .unwrap();
        id
    };
    // Its first edit gives it the key the export would have given.
    set_price(&app, old, 350);
    let expected = format!("pos-i{old}");
    let first = journal(&app);
    assert_eq!(first[0].1, expected);
    do_export_catalog(&app.state).await.unwrap();
    do_export_catalog(&app.state).await.unwrap();
    let catalogs = mock.inner().catalogs.clone();
    let keys = |catalog: &Value| -> Vec<String> {
        catalog["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|i| i["key"].as_str().unwrap().to_string())
            .collect()
    };
    // After the baseline the second export is a sync, not a second PUT.
    assert_eq!(catalogs.len(), 1);
    assert!(keys(&catalogs[0]["catalog"]).contains(&expected));
    let current = mock.inner().catalog.current.clone().unwrap();
    assert_eq!(
        keys(&catalogs[0]["catalog"]),
        keys(&current),
        "exports do not move"
    );
    // The manual export onto an empty pili-api is the baseline, and stores
    // the cursor; the pull read the first sync's replay since.
    let state = cursor(&app.state.db.lock().unwrap()).unwrap();
    assert_eq!(
        (state.baseline, state.changes_version),
        (Baseline::Done, Some(mock.inner().catalog.head))
    );
    // A later edit keeps the key.
    set_price(&app, old, 360);
    assert_eq!(journal(&app).last().unwrap().1, expected);
    sync_catalog(&app).await;
    assert_eq!(pushed(&mock).last().unwrap()["key"], json!(expected));
}

#[tokio::test]
async fn the_menu_syncs_with_online_orders_switched_off() {
    use std::time::{Duration, Instant};

    let (app, _dir, mock) = synced().await;
    app.state.hubrise_switch.set(false);
    let cancel = tokio_util::sync::CancellationToken::new();
    let task = tokio::spawn(pos_pili_api::outbox::run_loop(
        pos_engine::commands::hubrise::outbox_ctx(&app.state),
        cancel.clone(),
    ));
    // The save wakes the worker; no pass is called by the test.
    let (id, _) = seeded_product(&app);
    set_price(&app, id, 4242);
    let deadline = Instant::now() + Duration::from_secs(10);
    while pushed(&mock).is_empty() && Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(pushed(&mock)[0]["value"], 4242);
    cancel.cancel();
    tokio::time::timeout(Duration::from_secs(5), task)
        .await
        .expect("the loop stops with its token")
        .unwrap();
}

#[tokio::test]
async fn no_edit_changes_an_open_order_or_a_signed_event() {
    let (app, _dir, _mock) = synced().await;
    app.use_admission_mock().await;
    let (id, _) = seeded_product(&app);
    let order = do_create_order(
        &app.state,
        CreateOrderInput {
            order_type: OrderType::DineIn,
            table_number: Some(4),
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
    do_sign_table_order(&app.state, order).await.unwrap();
    let signed = app.fiscal_events();
    assert_eq!(signed.len(), 1);

    let mut input = product_input(&app, id);
    input.names = names("Tout autre nom");
    input.price_cents = line.unit_price_cents + 500;
    input.vat_code = "A".into();
    input.active = false;
    do_menu_save_product(&app.state, input).unwrap();
    do_set_allergens(
        &app.state,
        SetAllergensInput {
            entity_type: "menu_item".into(),
            entity_id: id,
            declared: true,
            contains: vec!["fish".into()],
            may_contain: vec![],
        },
    )
    .unwrap();
    let report = sync_catalog(&app).await;
    assert!(report.applied >= 4, "{report:?}");

    let lines = {
        let db = app.state.db.lock().unwrap();
        pos_db::queries::orders::get_order_lines(&db, order).unwrap()
    };
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].name, line.name);
    assert_eq!(lines[0].unit_price_cents, line.unit_price_cents);
    assert_eq!(lines[0].vat_code, line.vat_code);
    let after = app.fiscal_events();
    assert_eq!(after.len(), 1);
    assert_eq!(after[0].event_data_json, signed[0].event_data_json);
    assert_eq!(after[0].fdm_response_json, signed[0].fdm_response_json);
}

fn change_state(app: &TestApp, key: &str, field: &str) -> Vec<String> {
    journal(app)
        .into_iter()
        .filter(|(_, k, f, _, _)| k == key && f == field)
        .map(|(_, _, _, _, state)| state)
        .collect()
}

#[tokio::test]
async fn a_product_left_out_of_the_baseline_is_sent_as_a_create() {
    let (app, _dir, mock) = app().await;
    let (id, key) = seeded_product(&app);
    // Deactivated before the first sync: the baseline leaves it out.
    let mut input = product_input(&app, id);
    input.active = false;
    do_menu_save_product(&app.state, input).unwrap();
    let report = sync_catalog(&app).await;
    assert!(report.baseline_sent);
    let baseline = mock.inner().catalogs[0].clone();
    assert!(
        !baseline["catalog"]["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|i| i["key"] == json!(key)),
        "active rows only"
    );
    // Its change was not carried by the baseline: it went as a _create.
    assert_eq!(change_state(&app, &key, "active"), vec!["carried"]);
    assert_eq!(change_state(&app, &key, "_create"), vec!["applied"]);
    let create = mock
        .catalog_feed()
        .into_iter()
        .find(|c| c["key"] == json!(key))
        .unwrap();
    assert_eq!(create["field"], "_create");
    assert_eq!(create["value"]["active"], false);
    assert_eq!(create["value"]["available"], true);
    // pili-api knows it now: a later edit is a plain change, applied.
    set_price(&app, id, 1999);
    let report = sync_catalog(&app).await;
    assert_eq!((report.applied, report.invalid), (1, 0));
    assert_eq!(pushed(&mock).last().unwrap()["field"], "price_cents");
}

#[tokio::test]
async fn an_option_of_an_inactive_group_brings_its_group_first() {
    let (app, _dir, mock) = app().await;
    let (item, _) = seeded_product(&app);
    // An inactive group and its option, from before this version: no
    // journal, and the baseline leaves them out.
    let option = {
        let db = app.state.db.lock().unwrap();
        db.execute(
            "INSERT INTO modifier_groups (min_select, max_select, menu_item_id, active)
             VALUES (0, 1, ?1, 0)",
            [item],
        )
        .unwrap();
        let group = db.last_insert_rowid();
        db.execute(
            "INSERT INTO modifiers (group_id, price_cents, sort_order, active) VALUES (?1, 0, 0, 1)",
            [group],
        )
        .unwrap();
        let option = db.last_insert_rowid();
        db.execute(
            "INSERT INTO translations (entity_type, entity_id, field, lang, value)
             VALUES ('modifier_group', ?1, 'name', 'fr', 'Sauce'),
                    ('modifier', ?2, 'name', 'fr', 'Soja')",
            [group, option],
        )
        .unwrap();
        (group, option)
    };
    assert!(sync_catalog(&app).await.baseline_sent);
    let (group, option) = option;
    do_menu_save_modifier(
        &app.state,
        SaveModifierInput {
            id: Some(option),
            group_id: group,
            names: names("Soja"),
            price_cents: 30,
            sort_order: 0,
            active: true,
            base: None,
        },
    )
    .unwrap();
    let report = sync_catalog(&app).await;
    assert_eq!((report.applied, report.invalid), (2, 0), "{report:?}");
    let feed: Vec<(String, String)> = pushed(&mock)
        .iter()
        .map(|c| {
            (
                c["entity"].as_str().unwrap().to_string(),
                c["field"].as_str().unwrap().to_string(),
            )
        })
        .collect();
    assert_eq!(
        feed,
        vec![
            ("group".to_string(), "_create".to_string()),
            ("option".to_string(), "_create".to_string())
        ]
    );
    assert_eq!(pushed(&mock)[1]["value"]["price_cents"], 30);
    let key = format!("pos-g{group}|pos-o{option}");
    assert_eq!(change_state(&app, &key, "price_cents"), vec!["carried"]);
}

#[tokio::test]
async fn a_lost_baseline_answer_is_recognised_by_its_export_id() {
    let (app, _dir, mock) = app().await;
    let (id, _) = seeded_product(&app);
    set_price(&app, id, 1212);
    mock.fault("PUT", "/catalog", 503, Some(1));
    let report = sync_catalog(&app).await;
    assert!(!report.baseline_sent);
    // pili-api made its first sync before the answer got lost.
    let body = mock.requests("PUT", "/catalog")[0].body.clone().unwrap();
    assert!(body["export_id"].is_string());
    {
        let mut inner = mock.inner();
        inner.catalogs.push(body.clone());
        inner.put_catalog(&body, "lost");
    }
    let menu_log: i64 = query(&app, "SELECT COUNT(*) FROM menu_change_log", []);
    catalog_sync_due_now(&app);
    // `GET /catalog` names this export: the first sync is ours, its
    // cursor unknown, so the snapshot is merged (nothing to change).
    let report = sync_catalog(&app).await;
    assert!(
        report.snapshot_applied && !report.baseline_pending_pull,
        "{report:?}"
    );
    assert_eq!(report.remote_applied, 0, "{report:?}");
    assert_eq!(
        cursor(&app.state.db.lock().unwrap()).unwrap().baseline,
        Baseline::Done
    );
    assert_eq!(mock.requests("PUT", "/catalog").len(), 1, "not sent again");
    assert_eq!(journal(&app)[0].4, "baseline", "carried by the lost export");
    assert_eq!(
        mock.inner().catalog.received.len(),
        0,
        "nothing pushed again"
    );
    assert_eq!(
        query::<i64>(&app, "SELECT COUNT(*) FROM menu_change_log", []),
        menu_log
    );
    set_price(&app, id, 1313);
    assert_eq!(sync_catalog(&app).await.applied, 1);
}

#[tokio::test]
async fn a_lost_answer_then_a_dashboard_edit_merges_the_dashboard_catalog() {
    let (app, _dir, mock) = app().await;
    mock.fault("PUT", "/catalog", 503, Some(1));
    sync_catalog(&app).await;
    let body = mock.requests("PUT", "/catalog")[0].body.clone().unwrap();
    {
        let mut inner = mock.inner();
        inner.catalogs.push(body.clone());
        inner.put_catalog(&body, "lost");
    }
    let (id, key) = seeded_product(&app);
    mock.dashboard_change(
        json!({ "entity": "item", "key": key, "field": "price_cents",
                                  "value": 9999 }),
    );
    catalog_sync_due_now(&app);
    // Not our catalog any more: pili-api's is merged, the dashboard's
    // price on a field the POS never changed is taken.
    let report = sync_catalog(&app).await;
    assert!(report.snapshot_applied, "{report:?}");
    assert_eq!(
        cursor(&app.state.db.lock().unwrap()).unwrap().baseline,
        Baseline::Done
    );
    assert_eq!(product_input(&app, id).price_cents, 9999);
    set_price(&app, id, 1414);
    assert_eq!(sync_catalog(&app).await.applied, 1);
    assert_eq!(pushed(&mock).last().unwrap()["value"], 1414);
}

#[tokio::test]
async fn a_manual_export_alone_makes_the_baseline() {
    let (app, _dir, mock) = app().await;
    let (id, _) = seeded_product(&app);
    set_price(&app, id, 1515);
    do_export_catalog(&app.state).await.unwrap();
    assert_eq!(
        cursor(&app.state.db.lock().unwrap()).unwrap().baseline,
        Baseline::Done
    );
    assert_eq!(journal(&app)[0].4, "baseline");
    let report = sync_catalog(&app).await;
    assert!(!report.baseline_sent, "the worker does not send it again");
    assert_eq!(mock.inner().catalogs.len(), 1);
}

#[tokio::test]
async fn a_refused_batch_is_sent_again_one_change_at_a_time() {
    let (app, _dir, mock) = synced().await;
    let (id, _) = seeded_product(&app);
    for price in [501, 502, 503] {
        set_price(&app, id, price);
    }
    mock.fault("POST", "/catalog/changes", 400, Some(1));
    let report = sync_catalog(&app).await;
    assert_eq!((report.applied, report.invalid), (3, 0), "{report:?}");
    let sizes: Vec<usize> = posts(&mock)
        .iter()
        .map(|b| b["changes"].as_array().unwrap().len())
        .collect();
    assert_eq!(sizes, vec![3, 1, 1, 1]);

    // A change refused when sent alone is that change's own refusal.
    for price in [601, 602] {
        set_price(&app, id, price);
    }
    mock.fault("POST", "/catalog/changes", 422, Some(2));
    let report = sync_catalog(&app).await;
    assert_eq!((report.applied, report.invalid), (1, 1), "{report:?}");
    let states = change_state(&app, &seeded_product(&app).1, "price_cents");
    assert_eq!(states[3..], ["invalid".to_string(), "applied".to_string()]);
}

/// 413 `too_many_changes` (pili-api's limit smaller than ours): the batch is halved for the
/// rest of the pass, down to one change; a 413 on a single change holds the queue.
#[tokio::test]
async fn a_413_halves_the_batch_then_holds_the_queue() {
    let (app, _dir, mock) = synced().await;
    let (id, _) = seeded_product(&app);
    for cents in 701..=705 {
        set_price(&app, id, cents);
    }
    mock.inner().catalog.batch_limit = Some(2);
    let before = mock.requests("POST", "/catalog/changes").len();
    let report = sync_catalog(&app).await;
    assert_eq!(
        (report.retried, report.invalid, report.applied),
        (0, 0, 5),
        "{report:?}"
    );
    let sizes: Vec<(usize, u16)> = mock.requests("POST", "/catalog/changes")[before..]
        .iter()
        .map(|r| {
            (
                r.body.as_ref().unwrap()["changes"]
                    .as_array()
                    .unwrap()
                    .len(),
                r.status,
            )
        })
        .collect();
    assert_eq!(sizes, vec![(5, 413), (2, 200), (2, 200), (1, 200)]);
    assert_eq!(pending(&app), 0);
    // A 413 on one change: held with the backoff.
    mock.inner().catalog.batch_limit = None;
    set_price(&app, id, 706);
    mock.fault("POST", "/catalog/changes", 413, Some(1));
    let report = sync_catalog(&app).await;
    assert_eq!((report.retried, report.invalid, report.applied), (1, 0, 0));
    assert_eq!(pending(&app), 1);
    assert!(
        !cursor(&app.state.db.lock().unwrap()).unwrap().due,
        "backoff"
    );
    catalog_sync_due_now(&app);
    assert_eq!(sync_catalog(&app).await.applied, 1);
}

#[tokio::test]
async fn with_online_orders_off_only_the_menu_goes_out() {
    use std::time::{Duration, Instant};

    let (app, _dir, mock) = synced().await;
    let (id, _) = seeded_product(&app);
    // Queued while online orders were on: a sold-out product and a status.
    pos_engine::commands::sold_out::do_set_sold_out(&app.state, id, false, None).unwrap();
    pos_hubrise::outbox::enqueue_patch(
        &app.state.db.lock().unwrap(),
        1,
        "ord_1",
        &json!({ "status": "accepted" }),
    )
    .unwrap();
    app.state.hubrise_switch.set(false);
    let before = mock.inner().requests.len();

    let cancel = tokio_util::sync::CancellationToken::new();
    let outbox = tokio::spawn(pos_pili_api::outbox::run_loop(
        pos_engine::commands::hubrise::outbox_ctx(&app.state),
        cancel.clone(),
    ));
    let poller = tokio::spawn(pos_pili_api::poller::run_loop(
        pos_engine::commands::hubrise::poller_ctx(&app.state),
        cancel.clone(),
    ));
    app.state.hubrise_poll_now.notify_one();
    set_price(&app, id, 4343);
    let deadline = Instant::now() + Duration::from_secs(10);
    while pushed(&mock).is_empty() && Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(pushed(&mock)[0]["value"], 4343, "the menu change went out");
    // Give the loops another chance to send anything else.
    app.state.hubrise_poll_now.notify_one();
    app.state.hubrise_outbox_wake.notify_one();
    tokio::time::sleep(Duration::from_millis(300)).await;
    cancel.cancel();
    for task in [outbox, poller] {
        tokio::time::timeout(Duration::from_secs(5), task)
            .await
            .expect("the loop stops with its token")
            .unwrap();
    }
    let sent: Vec<(String, String)> = mock.inner().requests[before..]
        .iter()
        .map(|r| (r.method.clone(), r.path.clone()))
        .collect();
    assert!(
        sent.iter().all(|(_, path)| path.starts_with("/catalog")),
        "only the catalog: {sent:?}"
    );
    assert!(
        sent.iter()
            .any(|(m, p)| m == "POST" && p == "/catalog/changes")
    );
}

#[tokio::test]
async fn a_change_is_always_later_than_the_last_one_of_its_field() {
    let (app, _dir, _mock) = synced().await;
    let (id, key) = seeded_product(&app);
    // A clock an hour ahead (a dashboard edit applied by step 3, a clock
    // set back since).
    let ahead = (chrono::Utc::now() + chrono::Duration::hours(1)).to_rfc3339();
    app.state
        .db
        .lock()
        .unwrap()
        .execute(
            "INSERT INTO catalog_field_clock (entity, key, field, changed_at, change_id, origin)
             VALUES ('item', ?1, 'price_cents', ?2, 'd-1', 'dashboard')
             ON CONFLICT(entity, key, field) DO UPDATE SET changed_at = excluded.changed_at",
            rusqlite::params![key, ahead],
        )
        .unwrap();
    set_price(&app, id, 1616);
    let at: String = app
        .state
        .db
        .lock()
        .unwrap()
        .query_row(
            "SELECT changed_at FROM catalog_changes ORDER BY id DESC LIMIT 1",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let at = chrono::DateTime::parse_from_rfc3339(&at).unwrap();
    let ahead = chrono::DateTime::parse_from_rfc3339(&ahead).unwrap();
    assert!(at > ahead, "{at} after {ahead}");
}
