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
    mock.fault("POST", "/catalog/changes", 503, Some(1));

    let outcome = do_sync_catalog_now(&app.state).await.unwrap();
    assert_eq!(outcome.error.as_deref(), Some(errors::hubrise::UNREACHABLE));
    assert!(outcome.error_detail.is_some());
    assert_eq!((outcome.pending, outcome.sent), (1, 0));
    let status = do_catalog_sync_status(&app.state).unwrap();
    assert_eq!(status.error.as_deref(), Some(errors::hubrise::UNREACHABLE));
    assert!(status.error_detail.is_some());
    assert_eq!(status.pending, 1);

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
async fn only_a_manager_presses_the_button_and_staff_read_the_panel() {
    let (app, _dir, mock) = app().await;
    app.login_as(CASHIER, UserRole::Waiter);
    assert_eq!(
        do_sync_catalog_now(&app.state).await.unwrap_err(),
        ERR_FORBIDDEN
    );
    assert!(mock.requests("GET", "/catalog").is_empty(), "nothing sent");
    assert!(do_catalog_sync_status(&app.state).unwrap().configured);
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
