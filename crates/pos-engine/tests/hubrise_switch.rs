//! The installation's online orders switch. Off: nothing reaches pili-api and
//! no new online order is taken, but an order already signed is always
//! settled. Admins switch it; every change is logged; off waits until
//! the online orders are settled.

#![cfg(feature = "hubrise")]
#![expect(
    clippy::unwrap_used,
    reason = "test code: a failed setup is the test's failure"
)]

use pos_engine_testkit as common;

use common::TestApp;
use common::pili_api::{connected_app, drain_outbox, poller};
use pos_core::user::UserRole;
use pos_engine::commands::checkout::PaymentPart;
use pos_engine::commands::errors;
use pos_engine::commands::hubrise::{do_online_orders_status, do_pull_online_orders};
use pos_engine::commands::integrations::{do_get_integrations, do_set_hubrise_enabled};
use pos_engine::commands::webshop::{do_accept_webshop_order, do_handover_webshop_order};
use pos_pili_api::poller::poll_once;

const CASHIER: &str = "12345678958";
const MANAGER: &str = "85073003328";

async fn app() -> (TestApp, tempfile::TempDir, common::pili_api::PiliApiMock) {
    let (app, db, mock) = connected_app().await;
    app.use_admission_mock().await;
    app.login_as(CASHIER, UserRole::Cashier);
    (app, db, mock)
}

fn order_id(app: &TestApp, hubrise_id: &str) -> i64 {
    app.state
        .db
        .lock()
        .unwrap()
        .query_row(
            "SELECT id FROM orders WHERE hubrise_order_id = ?1",
            [hubrise_id],
            |r| r.get(0),
        )
        .unwrap()
}

/// A soup taken away, paid cash at the till.
async fn till_sale(app: &TestApp) -> pos_engine::commands::checkout::CheckoutResult {
    use pos_engine::commands::checkout::{CheckoutPaymentMethod, do_checkout};
    use pos_engine::commands::order::{
        AddOrderLineInput, CreateOrderInput, do_add_order_line, do_create_order,
    };
    let miso: i64 = app
        .state
        .db
        .lock()
        .unwrap()
        .query_row(
            "SELECT id FROM menu_items WHERE external_id = 'MISO-1'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let order = do_create_order(
        &app.state,
        CreateOrderInput {
            order_type: pos_core::order::OrderType::Takeaway,
            table_number: None,
            user_insz: CASHIER.into(),
        },
    )
    .unwrap();
    do_add_order_line(
        &app.state,
        AddOrderLineInput {
            order_id: order.id,
            menu_item_id: miso,
            quantity: 1,
            modifiers_json: None,
            unit_price_cents: None,
        },
    )
    .unwrap();
    do_checkout(&app.state, order.id, CheckoutPaymentMethod::Cash)
        .await
        .unwrap()
}

#[tokio::test]
async fn off_nothing_reaches_pili_api() {
    let (app, _db, mock) = app().await;
    app.state.hubrise_switch.set(false);
    mock.inject("deliveroo_prepaid");
    poll_once(&poller(&app)).await.unwrap();
    assert!(mock.inner().requests.is_empty(), "no call at all");
    let known: i64 = app
        .state
        .db
        .lock()
        .unwrap()
        .query_row("SELECT COUNT(*) FROM webshop_orders", [], |r| r.get(0))
        .unwrap();
    assert_eq!(known, 0, "no order taken");
}

#[tokio::test]
async fn off_no_new_order_is_accepted_and_no_till_sale_is_sent() {
    let (app, _db, mock) = app().await;
    let hr = mock.inject("deliveroo_prepaid");
    poll_once(&poller(&app)).await.unwrap();
    let id = order_id(&app, hr["id"].as_str().unwrap());
    app.state.hubrise_switch.set(false);
    let refused = do_accept_webshop_order(&app.state, id, None)
        .await
        .unwrap_err();
    assert_eq!(refused, errors::hubrise::DISABLED);
    assert!(app.fiscal_events().is_empty());

    // A till sale is never sent either.
    let sale = till_sale(&app).await;
    assert!(sale.success, "{:?}", sale.error);
    let queued: i64 = app
        .state
        .db
        .lock()
        .unwrap()
        .query_row(
            "SELECT COUNT(*) FROM hubrise_outbox WHERE kind = 'create_order'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(queued, 0);
}

#[tokio::test]
async fn an_order_already_signed_is_settled_with_the_switch_off() {
    let (app, _db, mock) = app().await;
    let hr = mock.inject("webshop_cash_collection");
    poll_once(&poller(&app)).await.unwrap();
    let id = order_id(&app, hr["id"].as_str().unwrap());
    let p = do_accept_webshop_order(&app.state, id, None).await.unwrap();
    assert_eq!(p.fiscal_state, "signed_p");

    // Switched off in pos.json meanwhile: the cash still closes it.
    app.state.hubrise_switch.set(false);
    let n = do_handover_webshop_order(&app.state, id, &[PaymentPart::cash()], None)
        .await
        .unwrap();
    assert!(n.success, "{:?}", n.error);
    let labels: Vec<_> = app
        .fiscal_events()
        .into_iter()
        .map(|e| e.event_type)
        .collect();
    assert_eq!(labels, vec!["P", "N"]);
    // pili-api hears of it once switched on again.
    drain_outbox(&app).await;
}

#[tokio::test]
async fn admins_switch_it_and_every_change_is_logged() {
    let (app, _db, _mock) = app().await;
    let refused = do_set_hubrise_enabled(&app.state, false).unwrap_err();
    assert!(!refused.is_empty(), "a cashier cannot");
    assert!(app.state.hubrise_switch.is_on());

    app.login_as(MANAGER, UserRole::Admin);
    {
        // The installation's starting value, as at start-up.
        let db = app.state.db.lock().unwrap();
        pos_db::queries::integrations::hubrise_at_start(
            &db,
            pos_db::queries::integrations::State::On,
        )
        .unwrap();
    }
    let off = do_set_hubrise_enabled(&app.state, false).unwrap();
    assert!(!off.hubrise_enabled);
    assert!(!app.state.hubrise_switch.is_on());
    let on = do_set_hubrise_enabled(&app.state, true).unwrap();
    assert!(on.hubrise_enabled);
    let log: Vec<_> = on
        .hubrise_log
        .iter()
        .map(|c| (c.enabled, c.source.as_str(), c.changed_by.as_deref()))
        .collect();
    assert_eq!(
        log,
        vec![
            (true, "admin", Some(MANAGER)),
            (false, "admin", Some(MANAGER)),
            (true, "config", None),
        ]
    );
}

#[tokio::test]
async fn off_waits_until_the_online_orders_are_settled() {
    let (app, _db, mock) = app().await;
    let hr = mock.inject("deliveroo_prepaid");
    poll_once(&poller(&app)).await.unwrap();
    let id = order_id(&app, hr["id"].as_str().unwrap());
    app.login_as(MANAGER, UserRole::Admin);
    {
        let db = app.state.db.lock().unwrap();
        pos_db::queries::integrations::hubrise_at_start(
            &db,
            pos_db::queries::integrations::State::On,
        )
        .unwrap();
    }
    let refused = do_set_hubrise_enabled(&app.state, false).unwrap_err();
    assert!(
        refused.starts_with(errors::hubrise::ONLINE_ORDERS_OPEN),
        "{refused}"
    );
    assert_eq!(
        do_get_integrations(&app.state).unwrap().online_orders_open,
        1
    );

    // Answered (signed N): settled, off is allowed.
    app.login_as(CASHIER, UserRole::Cashier);
    do_accept_webshop_order(&app.state, id, None).await.unwrap();
    app.login_as(MANAGER, UserRole::Admin);
    assert!(
        !do_set_hubrise_enabled(&app.state, false)
            .unwrap()
            .hubrise_enabled
    );
}

#[tokio::test]
async fn without_the_pili_api_section_nothing_is_pulled_nor_queued() {
    let (app, _db, mock) = app().await;
    let hr = mock.inject("deliveroo_prepaid");
    poll_once(&poller(&app)).await.unwrap();
    app.state.config.lock().unwrap().pili_api = None;
    mock.inner().requests.clear();

    assert_eq!(
        do_pull_online_orders(&app.state).await.unwrap_err(),
        errors::hubrise::NOT_CONFIGURED
    );
    poll_once(&poller(&app)).await.unwrap();
    assert!(mock.inner().requests.is_empty(), "no call at all");
    let status = do_online_orders_status(&app.state).unwrap();
    assert!(!status.configured);
    // Staff cannot queue a status change that could never leave.
    assert_eq!(
        pos_engine::commands::hubrise::do_patch_order_status(
            &app.state,
            hr["id"].as_str().unwrap(),
            "in_preparation"
        )
        .unwrap_err(),
        errors::hubrise::NOT_CONFIGURED
    );
}

#[tokio::test]
async fn pulling_now_needs_staff_and_reads_the_waiting_orders() {
    let (app, _db, mock) = app().await;
    mock.inject("deliveroo_prepaid");
    mock.inject("ubereats_prepaid");
    *app.state.session.lock().unwrap() = None;
    assert_eq!(
        do_pull_online_orders(&app.state).await.unwrap_err(),
        errors::NOT_LOGGED_IN
    );
    app.login_as(CASHIER, UserRole::Cashier);
    assert_eq!(do_pull_online_orders(&app.state).await.unwrap(), 2);
    assert_eq!(do_pull_online_orders(&app.state).await.unwrap(), 0);
    let status = do_online_orders_status(&app.state).unwrap();
    assert!(status.configured && !status.auth_error);
    assert_eq!(status.sync.order_seq, 2);
    assert!(status.sync.last_ok_at.is_some());
}

#[tokio::test]
async fn pulling_now_tells_an_unreachable_server_from_a_bad_setting() {
    let (app, _db, mock) = app().await;
    mock.fault("GET", "/orders", 503, Some(1));
    let err = do_pull_online_orders(&app.state).await.unwrap_err();
    assert!(
        err.starts_with(&format!("{}|", errors::hubrise::UNREACHABLE)),
        "{err}"
    );
    assert!(err.contains("503"), "{err}");

    // An unreadable token file is a setting to fix, not a network fault.
    let token = app
        .state
        .config
        .lock()
        .unwrap()
        .pili_api
        .as_ref()
        .unwrap()
        .token_file
        .clone();
    std::fs::remove_file(&token).unwrap();
    let err = do_pull_online_orders(&app.state).await.unwrap_err();
    assert!(
        err.starts_with(&format!("{}|", errors::CONFIG_PILI_API)),
        "{err}"
    );
    assert!(
        do_online_orders_status(&app.state)
            .unwrap()
            .sync
            .last_error
            .is_some()
    );
}

#[tokio::test]
async fn two_pulls_at_once_read_each_order_once() {
    let (app, _db, mock) = app().await;
    mock.inject("deliveroo_prepaid");
    mock.inject("ubereats_prepaid");
    let (a, b) = tokio::join!(
        do_pull_online_orders(&app.state),
        do_pull_online_orders(&app.state)
    );
    assert_eq!(a.unwrap() + b.unwrap(), 2);
}
