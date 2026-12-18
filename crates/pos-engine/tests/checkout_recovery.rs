//! A sale whose answer was lost is archived by the next attempt, with
//! the payment of the attempt that was signed: the result says so
//! (`recovered`), so the screen can tell the operator.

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
use pos_db::queries::orders::NewOrderLine;
use pos_engine::commands::checkout::{CheckoutPaymentMethod, do_checkout};

const MANAGER: &str = "94060242576";

fn open_order(app: &TestApp) -> i64 {
    let conn = app.state.db.lock().unwrap();
    conn.execute_batch(
        "INSERT OR IGNORE INTO categories (id, sort_order, active) VALUES (1, 0, 1);
         INSERT OR IGNORE INTO menu_items (id, category_id, price_cents, vat_code, sort_order, active)
            VALUES (1, 1, 1000, 'B', 0, 1);",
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

#[tokio::test]
async fn a_recovered_sale_says_it_kept_the_earlier_payment() {
    let app = TestApp::new().await;
    app.login_as(MANAGER, UserRole::Admin);
    let order_id = open_order(&app);
    Mock::given(method("POST"))
        .and(path("/graphql"))
        .respond_with(ResponseTemplate::new(500))
        .up_to_n_times(1)
        .mount(&app.fdm)
        .await;
    let lost = do_checkout(&app.state, order_id, CheckoutPaymentMethod::Cash)
        .await
        .unwrap();
    assert!(!lost.success);
    assert!(!lost.recovered);

    // The operator tries again, by card: the cash sale sent first is signed.
    mock_from_fixture(&app, &load_uc(&basic_set_root(), "M110")).await;
    let again = do_checkout(&app.state, order_id, CheckoutPaymentMethod::Card)
        .await
        .unwrap();
    assert!(again.success, "{:?}", again.error);
    assert!(
        again.recovered,
        "the result says the earlier attempt was signed"
    );
    let method: String = app
        .state
        .db
        .lock()
        .unwrap()
        .query_row(
            "SELECT method FROM payments WHERE order_id = ?1",
            [order_id],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(method, "cash");
    let json = serde_json::to_value(&again).unwrap();
    assert_eq!(json["recovered"], true);

    // A sale signed at once does not carry the flag at all.
    let next = open_order(&app);
    mock_from_fixture(&app, &load_uc(&basic_set_root(), "M110")).await;
    let fresh = do_checkout(&app.state, next, CheckoutPaymentMethod::Cash)
        .await
        .unwrap();
    assert!(fresh.success, "{:?}", fresh.error);
    assert!(
        serde_json::to_value(&fresh)
            .unwrap()
            .get("recovered")
            .is_none()
    );
}
