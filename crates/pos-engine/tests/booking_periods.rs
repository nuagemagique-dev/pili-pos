//! A booking period is opened by the archive transaction of its first
//! signed event, never by a read (P18): a first event the FDM did not
//! sign leaves no empty period, and a manual Z with nothing archived
//! since the last one is refused instead of signing an empty Z.

#![expect(
    clippy::unwrap_used,
    reason = "test code: a failed setup is the test's failure"
)]

use pos_engine_testkit as common;

use common::*;

use wiremock::matchers::{method, path};
use wiremock::{Mock, ResponseTemplate};

use pos_core::order::OrderType;
use pos_core::user::UserRole;
use pos_core::vat::VatCode;
use pos_db::queries::booking::open_period;
use pos_db::queries::orders::NewOrderLine;
use pos_engine::commands::checkout::{CheckoutPaymentMethod, do_checkout};
use pos_engine::commands::errors;
use pos_engine::commands::report::{do_generate_x_report, do_generate_z_report};
use pos_fiscal::types::EventLabel;

const MANAGER: &str = "94060242576";

fn open_order(app: &TestApp) -> i64 {
    let conn = app.state.db.lock().unwrap();
    conn.execute(
        "INSERT OR IGNORE INTO categories (id, sort_order, active) VALUES (1, 0, 1)",
        [],
    )
    .unwrap();
    conn.execute(
        "INSERT OR IGNORE INTO menu_items
         (id, category_id, price_cents, vat_code, sort_order, active)
         VALUES (1, 1, 1000, 'B', 0, 1)",
        [],
    )
    .unwrap();
    let order =
        pos_db::queries::orders::create_order(&conn, OrderType::DineIn, Some(1), MANAGER).unwrap();
    pos_db::queries::orders::add_order_line(
        &conn,
        NewOrderLine {
            order_id: order.id,
            menu_item_id: 1,
            quantity: 1,
            unit_price_cents: 1000,
            vat_code: VatCode::B,
            name: "Test item",
            modifiers_json: None,
            department_id: "1",
            department_name: "Test",
        },
    )
    .unwrap();
    order.id
}

fn period_count(app: &TestApp) -> i64 {
    let conn = app.state.db.lock().unwrap();
    conn.query_row("SELECT COUNT(*) FROM booking_periods", [], |r| r.get(0))
        .unwrap()
}

fn is_open(app: &TestApp) -> bool {
    open_period(&app.state.db.lock().unwrap())
        .unwrap()
        .is_some()
}

async fn app() -> TestApp {
    let app = TestApp::new().await;
    app.login_as(MANAGER, UserRole::Admin);
    app
}

#[tokio::test]
async fn a_first_event_the_fdm_did_not_sign_opens_no_period() {
    let app = app().await;
    let order_id = open_order(&app);
    Mock::given(method("POST"))
        .and(path("/graphql"))
        .respond_with(ResponseTemplate::new(500))
        .mount(&app.fdm)
        .await;
    let sale = do_checkout(&app.state, order_id, CheckoutPaymentMethod::Cash)
        .await
        .unwrap();
    assert!(!sale.success);
    assert_eq!(period_count(&app), 0, "no period before a signed event");

    // The late answer archives the sale and opens its period then.
    app.fdm.reset().await;
    mock_from_fixture(&app, &load_uc(&basic_set_root(), "M110")).await;
    let sale = do_checkout(&app.state, order_id, CheckoutPaymentMethod::Cash)
        .await
        .unwrap();
    assert!(sale.success, "{:?}", sale.error);
    assert_eq!(period_count(&app), 1);
    assert!(is_open(&app));
    let conn = app.state.db.lock().unwrap();
    let (period, event_period): (String, String) = conn
        .query_row(
            "SELECT (SELECT id FROM booking_periods),
                    json_extract(event_data_json, '$.bookingPeriodId')
             FROM fiscal_events",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(period, event_period);
}

#[tokio::test]
async fn a_manual_z_with_nothing_recorded_is_refused() {
    let app = app().await;
    let z = do_generate_z_report(&app.state, MANAGER.into())
        .await
        .unwrap();
    assert!(!z.success);
    assert_eq!(z.error.as_deref(), Some(errors::Z_REPORT_EMPTY));
    assert_eq!(period_count(&app), 0);
    assert_eq!(app.counter_for(EventLabel::R), 0);
    assert!(
        app.fdm.received_requests().await.unwrap().is_empty(),
        "nothing sent"
    );
}

#[tokio::test]
async fn a_second_tap_on_z_signs_no_empty_z() {
    let app = app().await;
    let order_id = open_order(&app);
    mock_from_fixture(&app, &load_uc(&basic_set_root(), "M110")).await;
    let sale = do_checkout(&app.state, order_id, CheckoutPaymentMethod::Cash)
        .await
        .unwrap();
    assert!(sale.success, "{:?}", sale.error);

    app.fdm.reset().await;
    mock_from_fixture(&app, &load_uc(&reports_root(), "M184")).await;
    let z = do_generate_z_report(&app.state, MANAGER.into())
        .await
        .unwrap();
    assert!(z.success, "{:?}", z.error);
    assert!(!is_open(&app));
    let r_events = app.counter_for(EventLabel::R);

    let again = do_generate_z_report(&app.state, MANAGER.into())
        .await
        .unwrap();
    assert_eq!(again.error.as_deref(), Some(errors::Z_REPORT_EMPTY));
    assert_eq!(app.counter_for(EventLabel::R), r_events);
    assert_eq!(period_count(&app), 1, "no new period");
}

#[tokio::test]
async fn an_x_report_opens_the_period_with_its_own_event_only() {
    let app = app().await;
    mock_from_fixture(&app, &load_uc(&reports_root(), "M180")).await;
    assert_eq!(period_count(&app), 0);
    let x = do_generate_x_report(&app.state, MANAGER.into())
        .await
        .unwrap();
    assert!(x.success, "{:?}", x.error);
    // The X is an archived event of the period it opened.
    assert_eq!(period_count(&app), 1);
    assert!(is_open(&app));
}
