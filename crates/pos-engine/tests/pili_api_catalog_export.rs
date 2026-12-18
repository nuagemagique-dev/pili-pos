//! The manual catalog export: a manager runs one menu sync pass, online
//! orders switched on or not. Before the first sync the pass reads
//! `GET /catalog` first and sends the whole menu (`PUT /catalog`) only
//! when pili-api has none; nothing comes back into the menu here (the
//! per-field sync of v1.1 is `pili_api_catalog_sync.rs`).

#![cfg(feature = "hubrise")]
#![expect(
    clippy::unwrap_used,
    reason = "test code: a failed setup is the test's failure"
)]

use pos_engine_testkit as common;

use common::TestApp;
use common::pili_api::{PiliApiMock, connected_app};
use pos_core::user::UserRole;
use pos_engine::commands::errors;
use pos_engine::commands::hubrise::{do_export_catalog, do_online_orders_status};
use pos_engine::commands::integrations::do_set_hubrise_enabled;
use pos_engine::commands::menu_admin::{SaveCategoryInput, do_menu_save_category};
use serde_json::Value;

const CASHIER: &str = "12345678958";
const MANAGER: &str = "85073003328";

async fn app() -> (TestApp, tempfile::TempDir, PiliApiMock) {
    let (app, dir, mock) = connected_app().await;
    app.login_as(MANAGER, UserRole::Admin);
    (app, dir, mock)
}

fn menu_prices(app: &TestApp) -> Vec<(i64, i64, i64)> {
    let db = app.state.db.lock().unwrap();
    let mut stmt = db
        .prepare("SELECT id, price_cents, active FROM menu_items ORDER BY id")
        .unwrap();
    stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

fn keys(body: &Value, list: &str) -> Vec<String> {
    body["catalog"][list]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["key"].as_str().unwrap().to_string())
        .collect()
}

#[tokio::test]
async fn a_manager_sends_the_menu_and_the_result_is_kept() {
    let (app, _dir, mock) = app().await;
    let before = menu_prices(&app);
    let outcome = do_export_catalog(&app.state).await.unwrap();
    // The content hash of the catalog sent.
    let sent: pos_catalog::Catalog =
        serde_json::from_value(mock.inner().catalogs[0]["catalog"].clone()).unwrap();
    let version = pos_catalog::hash(&sent);
    assert_eq!(outcome.catalog_version.as_deref(), Some(version.as_str()));
    assert!(outcome.products > 0 && outcome.categories > 0);
    assert_eq!(outcome.issues.len(), 0);

    let catalogs = mock.inner().catalogs.clone();
    assert_eq!(catalogs.len(), 1);
    let body = &catalogs[0];
    assert!(
        body["pos_sw_version"]
            .as_str()
            .unwrap()
            .starts_with("pili-pos")
    );
    assert_eq!(keys(body, "items").len(), outcome.products);
    assert!(
        !keys(body, "items").iter().any(|k| k.starts_with("pili:")),
        "the gift voucher product stays on the POS"
    );

    let sync = do_online_orders_status(&app.state).unwrap().sync;
    assert_eq!(sync.catalog_version.as_deref(), Some(version.as_str()));
    assert!(sync.catalog_exported_at.is_some());
    assert!(sync.catalog_export_error.is_none());
    // The export only reads the menu.
    assert_eq!(menu_prices(&app), before);
}

#[tokio::test]
async fn a_row_made_on_the_pos_gets_a_key_once_and_keeps_it() {
    let (app, _dir, mock) = app().await;
    let cat = do_menu_save_category(
        &app.state,
        SaveCategoryInput {
            id: None,
            names: [("fr".to_string(), "Desserts".to_string())].into(),
            color: None,
            sort_order: 50,
            active: true,
            base: None,
        },
    )
    .unwrap()
    .id;
    let first = do_export_catalog(&app.state).await.unwrap();
    // The first export was the baseline: the second one is a sync pass, no second PUT.
    let second = do_export_catalog(&app.state).await.unwrap();
    let catalogs = mock.inner().catalogs.clone();
    assert_eq!(catalogs.len(), 1, "after the baseline the export syncs");
    let key = format!("pos-c{cat}");
    assert!(keys(&catalogs[0], "categories").contains(&key));
    let kept: String = app
        .state
        .db
        .lock()
        .unwrap()
        .query_row(
            "SELECT external_id FROM categories WHERE id = ?1",
            [cat],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(kept, key);
    assert_eq!(
        (first.categories, first.products),
        (second.categories, second.products)
    );
    assert!(!mock.requests("GET", "/catalog/changes").is_empty());
}

#[tokio::test]
async fn only_a_manager_exports_with_the_link_set_up_online_orders_on_or_off() {
    let (app, _dir, mock) = app().await;
    app.login_as(CASHIER, UserRole::Cashier);
    assert!(do_export_catalog(&app.state).await.is_err());

    app.login_as(MANAGER, UserRole::Admin);
    // A product sold out: its state belongs to the online orders.
    let sold: i64 = app
        .state
        .db
        .lock()
        .unwrap()
        .query_row(
            "SELECT id FROM menu_items WHERE active = 1 AND external_id NOT LIKE 'pili:%'
             AND kind = 'product' ORDER BY id LIMIT 1",
            [],
            |r| r.get(0),
        )
        .unwrap();
    pos_engine::commands::sold_out::do_set_sold_out(&app.state, sold, false, None).unwrap();
    do_set_hubrise_enabled(&app.state, false).unwrap();
    // Off: the menu is still exported, every product on sale.
    do_export_catalog(&app.state).await.unwrap();
    let sent = mock.inner().catalogs[0]["catalog"]["items"].clone();
    assert!(
        sent.as_array()
            .unwrap()
            .iter()
            .all(|i| i["available"] == serde_json::json!(true)),
        "no sold-out while online orders are off"
    );
    // That export was the baseline: switched on, the button syncs, no whole catalog again.
    do_set_hubrise_enabled(&app.state, true).unwrap();
    do_export_catalog(&app.state).await.unwrap();
    assert_eq!(mock.inner().catalogs.len(), 1);

    // On, on a till whose baseline is not done: the sold-out product goes as unavailable.
    let (other, _other_dir, other_mock) = self::app().await;
    let sold: i64 = other
        .state
        .db
        .lock()
        .unwrap()
        .query_row(
            "SELECT id FROM menu_items WHERE active = 1 AND external_id NOT LIKE 'pili:%'
             AND kind = 'product' ORDER BY id LIMIT 1",
            [],
            |r| r.get(0),
        )
        .unwrap();
    pos_engine::commands::sold_out::do_set_sold_out(&other.state, sold, false, None).unwrap();
    do_export_catalog(&other.state).await.unwrap();
    let unavailable = other_mock.inner().catalogs[0]["catalog"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|i| i["available"] == serde_json::json!(false))
        .count();
    assert_eq!(unavailable, 1);

    app.state.config.lock().unwrap().pili_api = None;
    assert_eq!(
        do_export_catalog(&app.state).await.unwrap_err(),
        errors::hubrise::NOT_CONFIGURED
    );
    assert_eq!(mock.inner().catalogs.len(), 1, "nothing more was sent");
}

#[tokio::test]
async fn a_failed_export_says_why_and_is_shown_until_one_succeeds() {
    let (app, dir, mock) = app().await;
    mock.fault("PUT", "/catalog", 503, Some(1));
    let err = do_export_catalog(&app.state).await.unwrap_err();
    // The same code as "Synchroniser le menu": a 5xx is not the network.
    assert!(
        err.starts_with(&format!("{}|", errors::hubrise::CATALOG_SYNC_FAILED)),
        "{err}"
    );
    let sync = do_online_orders_status(&app.state).unwrap().sync;
    assert!(sync.catalog_export_error.unwrap().contains("503"));
    assert!(sync.catalog_exported_at.is_none());

    // A refused token: the person has to fix the token file.
    std::fs::write(dir.path().join("pili-api.token"), "wrong\n").unwrap();
    assert_eq!(
        do_export_catalog(&app.state).await.unwrap_err(),
        errors::hubrise::NOT_CONNECTED
    );
    assert!(do_online_orders_status(&app.state).unwrap().auth_error);

    std::fs::write(
        dir.path().join("pili-api.token"),
        format!("{}\n", common::pili_api::POS_TOKEN),
    )
    .unwrap();
    do_export_catalog(&app.state).await.unwrap();
    let status = do_online_orders_status(&app.state).unwrap();
    assert!(!status.auth_error);
    assert!(status.sync.catalog_export_error.is_none());
    assert!(status.sync.catalog_exported_at.is_some());
}

#[tokio::test]
async fn a_catalog_pili_api_refuses_is_not_an_unreachable_server() {
    let (app, _dir, mock) = app().await;
    mock.fault("PUT", "/catalog", 422, Some(1));
    let err = do_export_catalog(&app.state).await.unwrap_err();
    assert!(
        err.starts_with(&format!("{}|", errors::hubrise::CATALOG_SYNC_REFUSED)),
        "{err}"
    );
    assert!(err.contains("422"), "{err}");
}

#[tokio::test]
async fn the_issues_pili_api_gives_are_shown_bounded() {
    let (app, _dir, mock) = app().await;
    let long = "x".repeat(1000);
    mock.inner().catalog_issues = (0..80)
        .map(|i| serde_json::json!({ "key": format!("pos-i{i}"), "message": long }))
        .collect();
    let outcome = do_export_catalog(&app.state).await.unwrap();
    assert_eq!(outcome.issue_count, 80);
    assert_eq!(outcome.issues.len(), 50);
    assert_eq!(outcome.issues[0].key.as_deref(), Some("pos-i0"));
    assert_eq!(outcome.issues[0].message.chars().count(), 200);
}

#[tokio::test]
async fn an_export_leaves_the_order_pull_error_alone() {
    let (app, _dir, mock) = app().await;
    mock.fault("GET", "/orders", 500, Some(1));
    assert!(
        pos_pili_api::poller::poll_once(&common::pili_api::poller(&app))
            .await
            .is_err()
    );
    do_export_catalog(&app.state).await.unwrap();
    let sync = do_online_orders_status(&app.state).unwrap().sync;
    assert!(sync.last_error.is_some(), "the pull's error stays shown");
}

#[tokio::test]
async fn a_cashier_is_refused_before_anything_else() {
    let (app, _dir, _mock) = app().await;
    do_set_hubrise_enabled(&app.state, false).unwrap();
    app.login_as(CASHIER, UserRole::Cashier);
    let err = do_export_catalog(&app.state).await.unwrap_err();
    assert_ne!(err, errors::hubrise::DISABLED);
}
