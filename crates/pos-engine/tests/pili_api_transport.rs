//! The pili-api link against the in-process mock: the order pull and
//! its cursor, the acknowledgements, the status push, errors.

#![cfg(feature = "hubrise")]
#![expect(
    clippy::unwrap_used,
    reason = "test code: a failed setup is the test's failure"
)]

use std::time::{Duration, Instant};

use pos_engine_testkit as common;

use common::TestApp;
use common::pili_api::{connected_app, drain_outbox, outbox_due_now, poller};
use pos_engine::commands::hubrise as cmd;
use pos_pili_api::poller::poll_once;
use serde_json::json;

fn local_orders(app: &TestApp) -> Vec<(String, String)> {
    let db = app.state.db.lock().unwrap();
    let mut stmt = db
        .prepare("SELECT hubrise_order_id, hubrise_status FROM orders WHERE hubrise_order_id IS NOT NULL ORDER BY id")
        .unwrap();
    stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

fn acknowledgements(app: &TestApp) -> i64 {
    app.state
        .db
        .lock()
        .unwrap()
        .query_row(
            "SELECT COUNT(*) FROM hubrise_outbox WHERE kind = 'patch_order'",
            [],
            |r| r.get(0),
        )
        .unwrap()
}

fn status(app: &TestApp) -> cmd::OnlineOrdersStatus {
    cmd::do_online_orders_status(&app.state).unwrap()
}

#[tokio::test]
async fn a_new_order_is_stored_and_acknowledged_received() {
    let (app, _db, mock) = connected_app().await;
    let order = mock.inject("webshop_online");
    let id = order["id"].as_str().unwrap();

    let report = poll_once(&poller(&app)).await.unwrap();
    assert_eq!((report.orders, report.acknowledged), (1, 1));
    assert_eq!(local_orders(&app), vec![(id.to_string(), "new".into())]);
    assert_eq!(status(&app).sync.order_seq, 1);

    let pass = drain_outbox(&app).await;
    assert_eq!(pass.sent, 1);
    let sent = mock.patches(id);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["status"], "received");
    assert!(sent[0]["pos_order_id"].as_i64().unwrap() > 0);
    assert!(
        sent[0]["idempotency_key"]
            .as_str()
            .unwrap()
            .starts_with("pili-pos-")
    );
    assert_eq!(mock.order(id)["status"], "received");
}

#[tokio::test]
async fn the_same_order_twice_makes_one_order_and_one_acknowledgement() {
    let (app, _db, mock) = connected_app().await;
    mock.inject("eat_in");
    poll_once(&poller(&app)).await.unwrap();
    // The cursor is lost (a restored backup): the feed sends it again.
    app.state
        .db
        .lock()
        .unwrap()
        .execute("UPDATE pili_api_sync SET order_seq = 0", [])
        .unwrap();
    let again = poll_once(&poller(&app)).await.unwrap();
    assert_eq!((again.orders, again.acknowledged), (1, 0));
    assert_eq!(local_orders(&app).len(), 1);
    assert_eq!(acknowledgements(&app), 1);
}

#[tokio::test]
async fn an_update_refreshes_the_stored_order() {
    let (app, _db, mock) = connected_app().await;
    let order = mock.inject("ubereats_prepaid");
    poll_once(&poller(&app)).await.unwrap();
    mock.update(
        order["id"].as_str().unwrap(),
        &json!({ "status": "cancelled" }),
    );
    let report = poll_once(&poller(&app)).await.unwrap();
    assert_eq!(report.orders, 1);
    assert_eq!(local_orders(&app)[0].1, "cancelled");
}

#[tokio::test]
async fn one_pass_reads_every_page() {
    let (app, _db, mock) = connected_app().await;
    // The first pass (`after=0`) gets every open order in one page
    // (contract v1, pili-api's precisions): start the cursor past it.
    mock.inject("deliveroo_prepaid");
    let first = poll_once(&poller(&app)).await.unwrap();
    assert_eq!((first.pages, first.orders), (1, 1));
    for _ in 0..60 {
        mock.inject("deliveroo_prepaid");
    }
    let report = poll_once(&poller(&app)).await.unwrap();
    assert_eq!((report.pages, report.orders), (2, 60));
    assert_eq!(local_orders(&app).len(), 61);
    assert_eq!(status(&app).sync.order_seq, 61);
    let pulls: Vec<String> = mock
        .requests("GET", "/orders")
        .into_iter()
        .map(|r| r.path)
        .collect();
    assert_eq!(
        pulls,
        vec![
            "/orders?after=0&limit=50",
            "/orders?after=1&limit=50",
            "/orders?after=51&limit=50"
        ]
    );
}

#[tokio::test]
async fn the_first_pass_reads_the_open_orders_in_one_page() {
    let (app, _db, mock) = connected_app().await;
    for _ in 0..60 {
        mock.inject("deliveroo_prepaid");
    }
    let report = poll_once(&poller(&app)).await.unwrap();
    assert_eq!((report.pages, report.orders), (1, 60));
    assert_eq!(local_orders(&app).len(), 60);
    assert_eq!(status(&app).sync.order_seq, 60);
}

#[tokio::test]
async fn a_refused_token_shows_until_a_request_succeeds() {
    let (app, _db, mock) = connected_app().await;
    mock.fault("GET", "/orders", 401, Some(1));
    let report = poll_once(&poller(&app)).await.unwrap();
    assert!(report.unauthorized);
    assert!(status(&app).auth_error);

    poll_once(&poller(&app)).await.unwrap();
    let after = status(&app);
    assert!(!after.auth_error);
    assert!(after.sync.last_ok_at.is_some());
}

#[tokio::test]
async fn a_server_error_keeps_the_cursor_for_the_next_pass() {
    let (app, _db, mock) = connected_app().await;
    mock.inject("deliveroo_prepaid");
    mock.fault("GET", "/orders", 503, Some(1));
    assert!(poll_once(&poller(&app)).await.is_err());
    let failed = status(&app);
    assert_eq!(failed.sync.order_seq, 0);
    assert!(failed.sync.last_error.unwrap().contains("503"));
    assert_eq!(local_orders(&app).len(), 0);

    poll_once(&poller(&app)).await.unwrap();
    let ok = status(&app);
    assert_eq!(ok.sync.order_seq, 1);
    assert!(ok.sync.last_error.is_none());
    assert_eq!(local_orders(&app).len(), 1);
}

#[tokio::test]
async fn an_order_the_pos_cannot_read_is_set_aside_and_the_rest_go_on() {
    let (app, _db, mock) = connected_app().await;
    // No total: not a contract order.
    mock.inject_external(json!({
        "source": "deliveroo", "status": "new", "created_at": "2026-12-12T12:00:00Z",
        "items": [],
    }));
    let good = mock.inject("deliveroo_prepaid");
    poll_once(&poller(&app)).await.unwrap();
    assert_eq!(
        local_orders(&app),
        vec![(good["id"].as_str().unwrap().to_string(), "new".into())]
    );
    let s = status(&app);
    assert_eq!(s.failed_orders, 1);
    assert_eq!(s.sync.order_seq, 2, "the cursor moved on");
    assert!(s.sync.last_error.unwrap().contains("could not be stored"));
}

#[tokio::test]
async fn patches_of_one_order_go_in_order() {
    let (app, _db, mock) = connected_app().await;
    let order = mock.inject("webshop_online");
    let id = order["id"].as_str().unwrap().to_string();
    poll_once(&poller(&app)).await.unwrap();
    app.login_as(common::TEST_OPERATOR, pos_core::user::UserRole::Admin);
    cmd::do_patch_order_status(&app.state, &id, "in_preparation").unwrap();

    // The `received` acknowledgement fails once: `in_preparation`
    // must not overtake it.
    mock.fault("PATCH", "/orders/", 500, Some(1));
    let pass = drain_outbox(&app).await;
    assert_eq!((pass.sent, pass.retried), (0, 1));
    assert_eq!(
        mock.requests("PATCH", "/orders/").len(),
        1,
        "the second waited"
    );

    outbox_due_now(&app);
    let pass = drain_outbox(&app).await;
    assert_eq!(pass.sent, 2);
    let sent: Vec<_> = mock
        .requests("PATCH", "/orders/")
        .into_iter()
        .map(|r| {
            let body = r.body.unwrap();
            (
                r.status,
                body["status"].as_str().unwrap().to_string(),
                body["idempotency_key"].as_str().unwrap().to_string(),
            )
        })
        .collect();
    assert_eq!(sent[0].0, 500);
    assert_eq!(sent[1].0, 200);
    assert_eq!(sent[0].2, sent[1].2, "the retry keeps its idempotency key");
    let done: Vec<&str> = sent
        .iter()
        .filter(|s| s.0 == 200)
        .map(|s| s.1.as_str())
        .collect();
    assert_eq!(done, vec!["received", "in_preparation"]);
    assert_eq!(mock.order(&id)["status"], "in_preparation");
}

#[tokio::test]
async fn a_change_to_an_order_cancelled_upstream_is_set_aside_and_pulled_again() {
    let (app, _db, mock) = connected_app().await;
    let order = mock.inject("eat_in");
    let id = order["id"].as_str().unwrap().to_string();
    poll_once(&poller(&app)).await.unwrap();
    // The platform cancels before the acknowledgement goes out.
    mock.update(&id, &json!({ "status": "cancelled" }));
    let pass = drain_outbox(&app).await;
    assert_eq!((pass.parked, pass.cancelled_upstream), (0, 1));
    // Set aside, but nothing is wrong: the status screens do not count it.
    let s = status(&app);
    assert_eq!((s.outbox.pending, s.outbox.parked), (0, 0));
    assert_eq!(s.outbox_error, None);
    poll_once(&poller(&app)).await.unwrap();
    assert_eq!(local_orders(&app)[0].1, "cancelled");
}

#[tokio::test]
async fn a_change_pili_api_refuses_is_parked_not_retried() {
    let (app, _db, mock) = connected_app().await;
    let order = mock.inject("eat_in");
    let id = order["id"].as_str().unwrap().to_string();
    poll_once(&poller(&app)).await.unwrap();
    mock.fault("PATCH", "/orders/", 422, Some(1));
    let pass = drain_outbox(&app).await;
    assert_eq!(pass.parked, 1);
    let s = status(&app);
    assert_eq!(s.outbox.parked, 1);
    assert!(s.outbox_error.unwrap().contains("422"));
    outbox_due_now(&app);
    assert_eq!(drain_outbox(&app).await.sent, 0, "parked rows wait");
    assert_eq!(mock.patches(&id).len(), 1);
}

#[tokio::test]
async fn a_refused_token_stops_the_outbox_without_counting() {
    let (app, _db, mock) = connected_app().await;
    mock.inject("eat_in");
    poll_once(&poller(&app)).await.unwrap();
    mock.fault("PATCH", "/orders/", 401, Some(1));
    let pass = drain_outbox(&app).await;
    assert!(pass.unauthorized);
    assert!(status(&app).auth_error);
    let attempts: i64 = app
        .state
        .db
        .lock()
        .unwrap()
        .query_row(
            "SELECT attempts FROM hubrise_outbox WHERE kind = 'patch_order'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(attempts, 0);
    assert_eq!(drain_outbox(&app).await.sent, 1);
}

#[tokio::test]
async fn staff_status_changes_are_checked_and_mirrored() {
    let (app, _db, mock) = connected_app().await;
    let order = mock.inject("webshop_cash_collection");
    let id = order["id"].as_str().unwrap().to_string();
    poll_once(&poller(&app)).await.unwrap();

    app.logout();
    assert_eq!(
        cmd::do_patch_order_status(&app.state, &id, "in_preparation").unwrap_err(),
        "not_logged_in"
    );
    app.login_as("84022899837", pos_core::user::UserRole::Waiter);
    for fiscal in ["accepted", "rejected", "completed", "cancelled", "bogus"] {
        assert_eq!(
            cmd::do_patch_order_status(&app.state, &id, fiscal).unwrap_err(),
            "hubrise_status_not_allowed",
            "{fiscal}"
        );
    }
    assert_eq!(
        cmd::do_patch_order_status(&app.state, "nope", "in_preparation").unwrap_err(),
        "hubrise_order_unknown"
    );
    // A collected order is never "in delivery" (pili-api takes it only
    // for a delivered one).
    assert_eq!(
        cmd::do_patch_order_status(&app.state, &id, "in_delivery").unwrap_err(),
        "hubrise_status_not_allowed"
    );
    cmd::do_patch_order_status(&app.state, &id, "awaiting_collection").unwrap();
    assert_eq!(local_orders(&app)[0].1, "awaiting_collection");

    assert_eq!(
        cmd::do_set_confirmed_time(&app.state, &id, "tomorrow").unwrap_err(),
        "hubrise_time_invalid"
    );
    cmd::do_set_confirmed_time(&app.state, &id, "2026-09-27T19:30:00Z").unwrap();
    let raw: String = app
        .state
        .db
        .lock()
        .unwrap()
        .query_row(
            "SELECT raw_hubrise_json FROM orders WHERE hubrise_order_id = ?1",
            [&id],
            |r| r.get(0),
        )
        .unwrap();
    assert!(raw.contains("2026-09-27T19:30:00Z"));

    drain_outbox(&app).await;
    let o = mock.order(&id);
    assert_eq!(o["status"], "awaiting_collection");
    assert_eq!(o["confirmed_time"], "2026-09-27T19:30:00Z");
}

#[tokio::test]
async fn the_background_loops_pull_and_acknowledge_by_themselves() {
    let (app, _db, mock) = connected_app().await;
    let cancel = tokio_util::sync::CancellationToken::new();
    let pull = tokio::spawn(pos_pili_api::poller::run_loop(poller(&app), cancel.clone()));
    let push = tokio::spawn(pos_pili_api::outbox::run_loop(
        cmd::outbox_ctx(&app.state),
        cancel.clone(),
    ));
    let order = mock.inject("deliveroo_prepaid");
    let id = order["id"].as_str().unwrap().to_string();
    app.state.hubrise_poll_now.notify_one();
    let deadline = Instant::now() + Duration::from_secs(10);
    while mock.order(&id)["status"] != "received" && Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(mock.order(&id)["status"], "received");
    assert_eq!(local_orders(&app).len(), 1);

    cancel.cancel();
    for task in [pull, push] {
        tokio::time::timeout(Duration::from_secs(5), task)
            .await
            .expect("the loop stops with its token")
            .unwrap();
    }
}

#[tokio::test]
async fn a_delivered_order_can_be_set_in_delivery() {
    let (app, _db, mock) = connected_app().await;
    let order = mock.inject("deliveroo_prepaid");
    let id = order["id"].as_str().unwrap().to_string();
    assert_eq!(order["service_type"], "delivery");
    poll_once(&poller(&app)).await.unwrap();
    app.login_as("84022899837", pos_core::user::UserRole::Waiter);
    cmd::do_patch_order_status(&app.state, &id, "in_delivery").unwrap();
    drain_outbox(&app).await;
    assert_eq!(mock.order(&id)["status"], "in_delivery");
}

/// Review of the menu sync, item 1: a `pili_api.url` in plain http to a remote host gives no
/// client, so the token is never sent; the pull records the configuration problem.
#[tokio::test]
async fn a_plain_http_remote_url_sends_no_request_and_the_pull_says_why() {
    let (app, _dir, mock) = connected_app().await;
    mock.inject("deliveroo_prepaid");
    app.state
        .config
        .lock()
        .unwrap()
        .pili_api
        .as_mut()
        .unwrap()
        .url = "http://pili.invalid/pos/v1".into();
    let err = poll_once(&poller(&app)).await.unwrap_err();
    assert!(
        matches!(&err, pos_pili_api::ApiError::Config(p) if p.starts_with("pili_api.url")),
        "{err:?}"
    );
    let health = pos_pili_api::sync_state::health(&app.state.db.lock().unwrap()).unwrap();
    assert!(
        health
            .last_error
            .as_deref()
            .is_some_and(|e| e.starts_with("pili_api.url")),
        "{health:?}"
    );
    let pull = cmd::do_pull_online_orders(&app.state).await.unwrap_err();
    assert!(
        pull.starts_with(pos_engine::commands::errors::CONFIG_PILI_API),
        "{pull}"
    );
    assert_eq!(local_orders(&app), Vec::<(String, String)>::new());
}
