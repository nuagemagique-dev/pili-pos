//! The menu sync screens (contract v1.1, section 5; step 4): `sync_catalog_now`, the manager's
//! "Synchroniser le menu", and `catalog_sync_status`, the panel's state. Both need only the
//! `pili_api` section: they work with online orders switched off.

#![cfg(feature = "hubrise")]
#![expect(
    clippy::unwrap_used,
    reason = "test code: a failed setup is the test's failure"
)]

use pos_engine_testkit as common;

use common::TestApp;
use common::pili_api::{PiliApiMock, connected_app};
use pos_core::user::UserRole;
use pos_engine::commands::access::ERR_FORBIDDEN;
use pos_engine::commands::errors;
use pos_engine::commands::menu_admin::{SaveProductInput, do_menu_admin_get, do_menu_save_product};
use pos_engine::commands::menu_sync::{do_catalog_sync_status, do_sync_catalog_now};
use serde_json::json;

const MANAGER: &str = "85073003328";
const CASHIER: &str = "12345678958";

/// A connected app, online orders switched OFF, a manager logged in.
async fn app() -> (TestApp, tempfile::TempDir, PiliApiMock) {
    let (app, dir, mock) = connected_app().await;
    app.state.hubrise_switch.set(false);
    app.login_as(MANAGER, UserRole::Admin);
    (app, dir, mock)
}

fn product(app: &TestApp) -> (i64, String) {
    app.state
        .db
        .lock()
        .unwrap()
        .query_row(
            "SELECT m.id, m.external_id FROM menu_items m JOIN categories c ON c.id = m.category_id
             WHERE m.kind = 'product' AND m.on_pos = 1 AND m.active = 1 AND c.active = 1
               AND c.hidden = 0 AND m.external_id NOT LIKE 'pili:%' ORDER BY m.id LIMIT 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap()
}

fn price(app: &TestApp, id: i64) -> i64 {
    app.state
        .db
        .lock()
        .unwrap()
        .query_row(
            "SELECT price_cents FROM menu_items WHERE id = ?1",
            [id],
            |r| r.get(0),
        )
        .unwrap()
}

fn set_price(app: &TestApp, id: i64, cents: i64) {
    let menu = do_menu_admin_get(&app.state).unwrap();
    let p = menu.products.iter().find(|p| p.id == id).unwrap();
    do_menu_save_product(
        &app.state,
        SaveProductInput {
            id: Some(p.id),
            category_id: p.category_id,
            names: p.names.clone(),
            price_cents: cents,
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
        },
    )
    .unwrap();
}

#[tokio::test]
async fn with_online_orders_off_a_manager_syncs_both_ways_and_the_panel_says_up_to_date() {
    let (app, _dir, mock) = app().await;
    let before = do_catalog_sync_status(&app.state).unwrap();
    assert!(before.configured);
    assert_eq!(before.baseline, "none");
    assert!(before.last_sync_at.is_none() && before.error.is_none());

    // First press: the baseline.
    let outcome = do_sync_catalog_now(&app.state).await.unwrap();
    assert!(outcome.baseline_sent, "{outcome:?}");
    assert_eq!((outcome.pending, outcome.error.as_deref()), (0, None));

    // A local edit and a dashboard edit: one press sends one and takes the other.
    let (id, _) = product(&app);
    let (other, other_key): (i64, String) = app
        .state
        .db
        .lock()
        .unwrap()
        .query_row(
            "SELECT id, external_id FROM menu_items
             WHERE kind = 'product' AND active = 1 AND id <> ?1 AND external_id NOT LIKE 'pili:%'
             ORDER BY id LIMIT 1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    set_price(&app, id, 1234);
    assert_eq!(do_catalog_sync_status(&app.state).unwrap().pending, 1);
    mock.dashboard_change(json!({ "entity": "item", "key": other_key,
        "field": "price_cents", "value": 4321, "author": "Bruno" }));
    let outcome = do_sync_catalog_now(&app.state).await.unwrap();
    assert_eq!(
        (
            outcome.sent,
            outcome.applied_remote,
            outcome.received,
            outcome.applied_local
        ),
        (1, 1, 1, 1),
        "{outcome:?}"
    );
    assert_eq!(outcome.pending, 0);
    assert_eq!(price(&app, other), 4321);
    assert_eq!(mock.requests("POST", "/catalog/changes").len(), 1);

    let status = do_catalog_sync_status(&app.state).unwrap();
    assert_eq!(status.baseline, "done");
    assert_eq!((status.pending, status.held, status.rejected), (0, 0, 0));
    assert!(status.last_sync_at.is_some());
    assert!(status.error.is_none() && status.refused.is_empty());
    assert!(
        mock.requests("GET", "/orders").is_empty(),
        "no order pulled"
    );
}

#[tokio::test]
async fn offline_the_changes_wait_and_the_next_press_sends_them_at_once() {
    let (app, _dir, mock) = app().await;
    do_sync_catalog_now(&app.state).await.unwrap();
    let (id, _) = product(&app);
    set_price(&app, id, 999);
    // pili-api out of reach: nothing listens there.
    let url = point_at(&app, "http://127.0.0.1:9");

    let outcome = do_sync_catalog_now(&app.state).await.unwrap();
    assert_eq!(outcome.error.as_deref(), Some(errors::hubrise::UNREACHABLE));
    assert!(outcome.error_detail.is_some());
    assert_eq!((outcome.pending, outcome.sent), (1, 0));
    let status = do_catalog_sync_status(&app.state).unwrap();
    assert_eq!(status.error.as_deref(), Some(errors::hubrise::UNREACHABLE));
    assert!(status.error_detail.is_some());
    assert_eq!(status.pending, 1);
    point_at(&app, &url);
    assert!(mock.requests("POST", "/catalog/changes").is_empty());

    // The button ends the backoff: no waiting for the worker.
    let outcome = do_sync_catalog_now(&app.state).await.unwrap();
    assert_eq!(
        (outcome.error.as_deref(), outcome.pending, outcome.sent),
        (None, 0, 1),
        "{outcome:?}"
    );
    let status = do_catalog_sync_status(&app.state).unwrap();
    assert!(status.error.is_none() && status.error_detail.is_none());
}

/// Point the `pili_api` section at `url`; returns the one it had.
fn point_at(app: &TestApp, url: &str) -> String {
    let mut config = app.state.config.lock().unwrap();
    let section = config.pili_api.as_mut().unwrap();
    std::mem::replace(&mut section.url, url.to_string())
}

/// Review item 4: each failure of the menu sync has its own code, on the button and on the
/// panel; `hubrise_unreachable` is the network only.
#[tokio::test]
async fn each_failure_of_the_push_has_its_own_code() {
    let (app, _dir, mock) = app().await;
    do_sync_catalog_now(&app.state).await.unwrap();
    let (id, _) = product(&app);
    let mut cents = 900;
    for (status, code) in [
        (503, errors::hubrise::CATALOG_SYNC_FAILED),
        (500, errors::hubrise::CATALOG_SYNC_FAILED),
        (429, errors::hubrise::CATALOG_SYNC_HELD),
        (413, errors::hubrise::CATALOG_SYNC_HELD),
        (403, errors::hubrise::CATALOG_SYNC_REFUSED),
        (404, errors::hubrise::CATALOG_SYNC_REFUSED),
    ] {
        cents += 1;
        set_price(&app, id, cents);
        mock.fault("POST", "/catalog/changes", status, Some(1));
        let outcome = do_sync_catalog_now(&app.state).await.unwrap();
        assert_eq!(
            outcome.error.as_deref(),
            Some(code),
            "{status}: {outcome:?}"
        );
        assert!(outcome.error_detail.is_some(), "{status}");
        let panel = do_catalog_sync_status(&app.state).unwrap();
        assert_eq!(panel.error.as_deref(), Some(code), "{status}");
        // The next press goes through and clears it.
        let outcome = do_sync_catalog_now(&app.state).await.unwrap();
        assert_eq!(outcome.error, None, "{status}: {outcome:?}");
        assert!(do_catalog_sync_status(&app.state).unwrap().error.is_none());
    }
    // The feed that cannot be read has its code too.
    mock.fault("GET", "/catalog/changes", 502, Some(1));
    let outcome = do_sync_catalog_now(&app.state).await.unwrap();
    assert_eq!(
        outcome.error.as_deref(),
        Some(errors::hubrise::CATALOG_SYNC_FAILED),
        "{outcome:?}"
    );
    assert_eq!(
        do_catalog_sync_status(&app.state).unwrap().error.as_deref(),
        Some(errors::hubrise::CATALOG_SYNC_FAILED)
    );
}

/// Review item 8: pili-api already holds a menu. The first press merges it (the `pending_pull`
/// path), says so, and completes the first sync without a whole `PUT`.
#[tokio::test]
async fn the_first_press_onto_an_existing_menu_merges_it_and_says_so() {
    let (app, _dir, mock) = app().await;
    let (id, key) = product(&app);
    let mut catalog = {
        let mut db = app.state.db.lock().unwrap();
        // As `GET /catalog` serves it: with every `sort_order`.
        pos_pili_api::catalog::export_marked(&mut db, pos_pili_api::catalog::SoldOut::Left)
            .unwrap()
            .wire()
            .unwrap()
    };
    for item in catalog["items"].as_array_mut().unwrap() {
        if item["key"] == json!(key) {
            item["price_cents"] = json!(2468);
        }
    }
    mock.hold_catalog(catalog);
    let before = do_catalog_sync_status(&app.state).unwrap();
    assert_eq!(before.baseline, "none");

    let outcome = do_sync_catalog_now(&app.state).await.unwrap();
    assert!(outcome.snapshot_applied, "{outcome:?}");
    assert!(!outcome.baseline_sent, "{outcome:?}");
    assert!(outcome.first_sync_done, "{outcome:?}");
    assert_eq!(outcome.baseline, "done");
    assert_eq!(outcome.snapshot_kept_local, 0);
    assert_eq!(outcome.error, None);
    assert_eq!(price(&app, id), 2468, "pili-api's menu merged");
    assert_eq!(mock.inner().catalogs.len(), 0, "never a whole PUT onto it");
    assert_eq!(do_catalog_sync_status(&app.state).unwrap().baseline, "done");

    // The next press is an ordinary pass.
    let outcome = do_sync_catalog_now(&app.state).await.unwrap();
    assert!(
        !outcome.first_sync_done && !outcome.snapshot_applied,
        "{outcome:?}"
    );
}

/// Review item 9: the button ends the backoff under the PUT lock, so a pass of the worker held
/// at that moment cannot leave the press waiting for the backoff it set.
#[tokio::test]
async fn the_button_ends_the_backoff_after_the_running_pass() {
    let (app, _dir, mock) = app().await;
    do_sync_catalog_now(&app.state).await.unwrap();
    let (id, _) = product(&app);
    set_price(&app, id, 777);
    let ctx = pos_engine::commands::hubrise::outbox_ctx(&app.state);
    // A worker pass holds the lock and fails: it sets the backoff while the press waits.
    let guard = std::sync::Arc::clone(&ctx.catalog_put).lock_owned().await;
    let worker = async {
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        app.state
            .db
            .lock()
            .unwrap()
            .execute(
                "UPDATE catalog_sync_cursor SET failures = 1,
                        next_attempt_at = datetime('now', '+30 minutes'), last_error = 'held'
                 WHERE id = 1",
                [],
            )
            .unwrap();
        drop(guard);
    };
    let (press, ()) = tokio::join!(do_sync_catalog_now(&app.state), worker);
    let outcome = press.unwrap();
    assert_eq!(
        (outcome.error.as_deref(), outcome.pending, outcome.sent),
        (None, 0, 1),
        "{outcome:?}"
    );
    assert_eq!(mock.requests("POST", "/catalog/changes").len(), 1);
}

#[tokio::test]
async fn a_refused_dashboard_change_is_listed_with_its_name_field_value_and_reason() {
    let (app, _dir, mock) = app().await;
    do_sync_catalog_now(&app.state).await.unwrap();
    let (id, key) = product(&app);
    mock.inject_feed(json!({ "entity": "item", "key": key, "field": "vat_eat_in",
        "value": "E" }));
    let outcome = do_sync_catalog_now(&app.state).await.unwrap();
    assert_eq!((outcome.received, outcome.rejected), (1, 1), "{outcome:?}");

    let status = do_catalog_sync_status(&app.state).unwrap();
    assert_eq!(status.rejected, 1);
    assert_eq!(status.refused.len(), 1);
    let refused = &status.refused[0];
    assert_eq!(
        (
            refused.origin.as_str(),
            refused.field.as_str(),
            refused.outcome.as_str()
        ),
        ("dashboard", "vat_eat_in", "invalid")
    );
    assert_eq!(refused.value.as_deref(), Some("\"E\""));
    assert!(refused.reason.as_deref().unwrap().contains("vat_code"));
    let name: String = app
        .state
        .db
        .lock()
        .unwrap()
        .query_row(
            "SELECT value FROM translations WHERE entity_type = 'menu_item' AND entity_id = ?1
               AND field = 'name' AND lang = 'fr'",
            [id],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(refused.name.as_deref(), Some(name.as_str()));
    // Not an error of the link: the panel still reads "up to date".
    assert!(status.error.is_none());
}

#[tokio::test]
async fn a_refused_token_is_not_connected_on_the_button_and_on_the_panel() {
    let (app, _dir, mock) = app().await;
    mock.fault("GET", "/catalog", 401, None);
    assert_eq!(
        do_sync_catalog_now(&app.state).await.unwrap_err(),
        errors::hubrise::NOT_CONNECTED
    );
    let status = do_catalog_sync_status(&app.state).unwrap();
    assert_eq!(
        status.error.as_deref(),
        Some(errors::hubrise::NOT_CONNECTED)
    );
}

#[tokio::test]
async fn only_a_manager_presses_the_button_and_reads_the_panel() {
    let (app, _dir, mock) = app().await;
    app.login_as(CASHIER, UserRole::Waiter);
    assert_eq!(
        do_sync_catalog_now(&app.state).await.unwrap_err(),
        ERR_FORBIDDEN
    );
    assert!(mock.requests("GET", "/catalog").is_empty(), "nothing sent");
    assert_eq!(
        do_catalog_sync_status(&app.state).unwrap_err(),
        ERR_FORBIDDEN
    );
}

#[tokio::test]
async fn without_a_pili_api_section_nothing_is_configured() {
    let app = TestApp::new().await;
    app.login_as(MANAGER, UserRole::Admin);
    assert_eq!(
        do_sync_catalog_now(&app.state).await.unwrap_err(),
        errors::hubrise::NOT_CONFIGURED
    );
    let status = do_catalog_sync_status(&app.state).unwrap();
    assert!(!status.configured && status.error.is_none());
}
