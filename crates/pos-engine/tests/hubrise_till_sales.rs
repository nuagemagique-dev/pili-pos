//! Till sales stay on the POS: with online orders on, no sale made at
//! the till (plain, gift voucher sold or paid by one) is queued for
//! pili-api or sent to it. Only online orders' statuses leave the POS.

#![cfg(feature = "hubrise")]
#![expect(
    clippy::unwrap_used,
    reason = "test code: a failed setup is the test's failure"
)]

use pos_engine_testkit as common;

use common::TestApp;
use common::pili_api::{connected_app, drain_outbox};
use pos_core::order::OrderType;
use pos_core::user::UserRole;
use pos_engine::commands::checkout::{CheckoutPaymentMethod, PaymentPart, do_checkout_split};
use pos_engine::commands::gift_vouchers::{
    GiftVoucherSettings, do_add_gift_voucher_line, do_set_gift_voucher_settings,
};
use pos_engine::commands::order::{
    AddOrderLineInput, CreateOrderInput, do_add_order_line, do_create_order,
};

const INSZ: &str = "12345678958";

async fn app() -> (TestApp, tempfile::TempDir, common::pili_api::PiliApiMock) {
    let (app, dir, mock) = connected_app().await;
    app.use_admission_mock().await;
    app.login_as(INSZ, UserRole::Admin);
    do_set_gift_voucher_settings(
        &app.state,
        GiftVoucherSettings {
            enabled: true,
            ..GiftVoucherSettings::default()
        },
    )
    .unwrap();
    (app, dir, mock)
}

fn order(app: &TestApp) -> i64 {
    do_create_order(
        &app.state,
        CreateOrderInput {
            order_type: OrderType::Takeaway,
            table_number: None,
            user_insz: INSZ.into(),
        },
    )
    .unwrap()
    .id
}

fn outbox_rows(app: &TestApp) -> i64 {
    app.state
        .db
        .lock()
        .unwrap()
        .query_row("SELECT COUNT(*) FROM hubrise_outbox", [], |r| r.get(0))
        .unwrap()
}

/// Two miso soups (7,00 EUR).
fn add_soups(app: &TestApp, order_id: i64) {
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
    do_add_order_line(
        &app.state,
        AddOrderLineInput {
            order_id,
            menu_item_id: miso,
            quantity: 2,
            modifiers_json: None,
            unit_price_cents: None,
        },
    )
    .unwrap();
}

async fn sell_voucher(app: &TestApp, cents: i64) -> i64 {
    let o = order(app);
    do_add_gift_voucher_line(&app.state, o, cents).unwrap();
    let r = do_checkout_split(
        &app.state,
        o,
        &[PaymentPart::of(CheckoutPaymentMethod::Card, cents)],
        None,
    )
    .await
    .unwrap();
    assert!(r.success, "{:?}", r.error);
    app.state
        .db
        .lock()
        .unwrap()
        .query_row("SELECT MAX(id) FROM gift_vouchers", [], |r| r.get(0))
        .unwrap()
}

/// Every request the mock got that is not the order pull.
fn sent(mock: &common::pili_api::PiliApiMock) -> Vec<String> {
    mock.inner()
        .requests
        .iter()
        .filter(|r| r.method != "GET")
        .map(|r| format!("{} {}", r.method, r.path))
        .collect()
}

#[tokio::test]
async fn no_till_sale_is_ever_sent() {
    let (app, _db, mock) = app().await;
    let voucher = sell_voucher(&app, 5000).await;

    let o = order(&app);
    add_soups(&app, o);
    let r = do_checkout_split(&app.state, o, &[PaymentPart::cash()], None)
        .await
        .unwrap();
    assert!(r.success, "{:?}", r.error);

    let o = order(&app);
    add_soups(&app, o);
    let r = do_checkout_split(
        &app.state,
        o,
        &[PaymentPart::gift_voucher(500, voucher), PaymentPart::cash()],
        None,
    )
    .await
    .unwrap();
    assert!(r.success, "{:?}", r.error);

    assert_eq!(outbox_rows(&app), 0, "nothing queued");
    let report = drain_outbox(&app).await;
    assert_eq!(report.sent, 0);
    assert!(sent(&mock).is_empty(), "{:?}", sent(&mock));
}

#[tokio::test]
async fn an_old_echo_left_in_the_queue_is_parked_not_sent() {
    let (app, _db, mock) = app().await;
    {
        let db = app.state.db.lock().unwrap();
        pos_hubrise::outbox::enqueue(&db, 7, r#"{"status":"completed","items":[]}"#).unwrap();
    }
    drain_outbox(&app).await;
    assert!(sent(&mock).is_empty(), "{:?}", sent(&mock));
    let parked: i64 = app
        .state
        .db
        .lock()
        .unwrap()
        .query_row(
            "SELECT COUNT(*) FROM hubrise_outbox WHERE parked_at IS NOT NULL",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(parked, 1);
}
