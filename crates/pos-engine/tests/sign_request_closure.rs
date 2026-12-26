//! An open sign request the FDM keeps refusing with a code that does not
//! say whether it was signed blocks every later event. A manager, with
//! their PIN, may close it once the FDM gave the same well-formed refusal
//! `CLOSE_AFTER_REFUSALS` times in a row, the last one to the manager's
//! own resend (`signing::do_close_refused_sign_request`). A request whose
//! answer was lost or unreadable can never be closed this way.

#![expect(
    clippy::unwrap_used,
    reason = "test code: a failed setup is the test's failure"
)]

use pos_engine_testkit as common;

use common::*;

use serde_json::json;
use wiremock::matchers::{method, path};
use wiremock::{Mock, ResponseTemplate};

use pos_core::order::OrderType;
use pos_core::user::UserRole;
use pos_core::vat::VatCode;
use pos_db::queries::orders::NewOrderLine;
use pos_engine::commands::access::ERR_FORBIDDEN;
use pos_engine::commands::auth::do_set_pin;
use pos_engine::commands::checkout::{CheckoutPaymentMethod, do_checkout};
use pos_engine::commands::errors;
use pos_engine::commands::signing::{
    CLOSE_AFTER_REFUSALS, SignRequestState, do_close_refused_sign_request,
};
use pos_fiscal::types::EventLabel;

const MANAGER: &str = "94060242576";
const CASHIER: &str = "84022899837";
const PIN: &str = "4321";

fn seed_open_order(app: &TestApp) -> i64 {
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
    let order = pos_db::queries::orders::create_order(&conn, OrderType::DineIn, Some(1), MANAGER)
        .expect("create order");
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
    .expect("add line");
    order.id
}

/// The manager logged in with a PIN, and an open order.
async fn app() -> (TestApp, i64) {
    let app = TestApp::new().await;
    app.login_as(MANAGER, UserRole::Admin);
    do_set_pin(&app.state, MANAGER.into(), PIN.into(), None).unwrap();
    let order_id = seed_open_order(&app);
    (app, order_id)
}

/// The FDM answers every request with a well-formed refusal whose code
/// is not one known to mean "not signed".
async fn refuse_forever(app: &TestApp) {
    Mock::given(method("POST"))
        .and(path("/graphql"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "errors": [{
                "message": "something the POS does not know",
                "extensions": { "category": "SPF_FOD", "code": "UNDEFINED_ERROR", "showPos": "OPTIONAL" }
            }]
        })))
        .mount(&app.fdm)
        .await;
}

async fn close(app: &TestApp) -> Result<pos_engine::commands::signing::SignRequestClosure, String> {
    do_close_refused_sign_request(&app.state, MANAGER.into(), PIN.into()).await
}

fn closures(app: &TestApp) -> Vec<(i64, String, String, i64)> {
    let conn = app.state.db.lock().unwrap();
    let mut stmt = conn
        .prepare(
            "SELECT pending_sign_id, closed_by, refusal_codes, refusals
             FROM pending_sign_closures ORDER BY id",
        )
        .unwrap();
    stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

#[tokio::test]
async fn a_manager_closes_a_request_the_fdm_refuses_forever_and_the_next_sale_signs() {
    let (app, order_id) = app().await;
    refuse_forever(&app).await;

    let sale = do_checkout(&app.state, order_id, CheckoutPaymentMethod::Cash)
        .await
        .unwrap();
    assert!(!sale.success);
    let pending = app.open_pending().expect("the request stays open");
    assert_eq!(
        (pending.refusals, pending.refusal_codes.as_deref()),
        (1, Some("UNDEFINED_ERROR"))
    );

    // Not yet: each call resends once and counts one more refusal.
    for seen in 2..CLOSE_AFTER_REFUSALS {
        let refused = close(&app).await.unwrap_err();
        assert_eq!(
            refused,
            errors::coded(
                errors::SIGN_REQUEST_NOT_CLOSABLE,
                &[("refusals", &seen), ("needed", &CLOSE_AFTER_REFUSALS)]
            )
        );
        assert!(app.open_pending().is_some());
    }
    assert_eq!(closures(&app), vec![]);

    let closed = close(&app).await.unwrap();
    assert_eq!(closed.state, SignRequestState::Closed);
    assert_eq!(closed.label.as_deref(), Some("N"));
    assert_eq!(closed.ticket_no, Some(1));
    assert_eq!(closed.fdm_codes.as_deref(), Some("UNDEFINED_ERROR"));
    assert_eq!(closed.refusals, CLOSE_AFTER_REFUSALS);
    assert!(app.open_pending().is_none());
    assert_eq!(
        closures(&app),
        vec![(
            pending.id,
            MANAGER.to_string(),
            "UNDEFINED_ERROR".to_string(),
            CLOSE_AFTER_REFUSALS
        )]
    );
    assert_eq!(
        app.pending_statuses(),
        vec![("N".into(), 1, "refused".into())]
    );
    assert_eq!(app.counter_for(EventLabel::N), 0);
    assert_eq!(app.order_status(order_id).as_deref(), Some("open"));

    // Nothing is waiting any more.
    let again = close(&app).await.unwrap();
    assert_eq!(again.state, SignRequestState::NothingOpen);

    // A healthy FDM: the sale signs, on the number that was never used.
    app.fdm.reset().await;
    mock_from_fixture(&app, &load_uc(&basic_set_root(), "M110")).await;
    let sale = do_checkout(&app.state, order_id, CheckoutPaymentMethod::Cash)
        .await
        .unwrap();
    assert!(sale.success, "{:?}", sale.error);
    assert_eq!(app.counter_for(EventLabel::N), 1);
    assert_eq!(app.fiscal_events().len(), 1);
    assert_eq!(app.order_status(order_id).as_deref(), Some("closed"));
}

#[tokio::test]
async fn a_request_whose_answer_is_lost_can_never_be_closed() {
    let (app, order_id) = app().await;
    Mock::given(method("POST"))
        .and(path("/graphql"))
        .respond_with(ResponseTemplate::new(500))
        .mount(&app.fdm)
        .await;
    let sale = do_checkout(&app.state, order_id, CheckoutPaymentMethod::Cash)
        .await
        .unwrap();
    assert!(!sale.success);

    for _ in 0..CLOSE_AFTER_REFUSALS + 2 {
        let refused = close(&app).await.unwrap_err();
        assert!(
            refused.starts_with("sign_request_not_closable|refusals=0|"),
            "{refused}"
        );
    }
    let pending = app
        .open_pending()
        .expect("still open, may have been signed");
    assert_eq!(pending.refusals, 0);
    assert_eq!(closures(&app), vec![]);
}

#[tokio::test]
async fn a_lost_answer_between_refusals_starts_the_count_again() {
    let (app, order_id) = app().await;
    let refusal = ResponseTemplate::new(200).set_body_json(json!({
        "errors": [{
            "message": "nope",
            "extensions": { "category": "SPF_FOD", "code": "UNDEFINED_ERROR", "showPos": "OPTIONAL" }
        }]
    }));
    // Two refusals, a lost answer, then refusals for ever.
    Mock::given(method("POST"))
        .and(path("/graphql"))
        .respond_with(refusal.clone())
        .up_to_n_times(2)
        .mount(&app.fdm)
        .await;
    Mock::given(method("POST"))
        .and(path("/graphql"))
        .respond_with(ResponseTemplate::new(200).set_body_string("{not json"))
        .up_to_n_times(1)
        .mount(&app.fdm)
        .await;
    Mock::given(method("POST"))
        .and(path("/graphql"))
        .respond_with(refusal)
        .mount(&app.fdm)
        .await;

    assert!(
        !do_checkout(&app.state, order_id, CheckoutPaymentMethod::Cash)
            .await
            .unwrap()
            .success
    );
    // Refusal 2, then the lost answer: the run is back to 0.
    assert!(close(&app).await.is_err());
    let refused = close(&app).await.unwrap_err();
    assert!(refused.contains("refusals=0"), "{refused}");
    // A fresh run of CLOSE_AFTER_REFUSALS refusals is needed.
    for _ in 1..CLOSE_AFTER_REFUSALS {
        assert!(close(&app).await.is_err());
    }
    assert_eq!(close(&app).await.unwrap().state, SignRequestState::Closed);
}

#[tokio::test]
async fn only_a_manager_with_their_pin_may_close_a_request() {
    let (app, order_id) = app().await;
    refuse_forever(&app).await;
    assert!(
        !do_checkout(&app.state, order_id, CheckoutPaymentMethod::Cash)
            .await
            .unwrap()
            .success
    );
    let attempts = app.open_pending().unwrap().attempts;

    let wrong = do_close_refused_sign_request(&app.state, MANAGER.into(), "0000".into())
        .await
        .unwrap_err();
    assert_eq!(wrong, errors::PIN_WRONG);

    app.login_as(CASHIER, UserRole::Cashier);
    let forbidden = do_close_refused_sign_request(&app.state, CASHIER.into(), PIN.into())
        .await
        .unwrap_err();
    assert_eq!(forbidden, ERR_FORBIDDEN);

    // Nothing was sent for a refused command.
    assert_eq!(app.open_pending().unwrap().attempts, attempts);
}

/// module2's key conflict, as pos-fdm-mock words it: an event with this
/// request's key was already signed with other values. Something exists
/// under that ticket number, so the request may never be closed (its
/// number freed), however often the FDM repeats it.
#[tokio::test]
async fn a_key_conflict_can_never_be_closed() {
    let (app, order_id) = app().await;
    Mock::given(method("POST"))
        .and(path("/graphql"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "errors": [{
                "message": "A mutation with the same key fields but other values was already processed.",
                "extensions": { "category": "FDM", "code": "INVALID_REQUEST", "showPos": "OPTIONAL" }
            }]
        })))
        .mount(&app.fdm)
        .await;
    let sale = do_checkout(&app.state, order_id, CheckoutPaymentMethod::Cash)
        .await
        .unwrap();
    assert!(!sale.success);
    assert!(
        app.open_pending().is_some(),
        "a key conflict keeps its number"
    );

    for _ in 0..CLOSE_AFTER_REFUSALS + 2 {
        let refused = close(&app).await.unwrap_err();
        assert!(
            refused.starts_with("sign_request_not_closable|refusals=0|"),
            "{refused}"
        );
    }
    let pending = app
        .open_pending()
        .expect("still open, an event has its key");
    assert_eq!(pending.refusals, 0);
    assert_eq!(closures(&app), vec![]);
    assert_eq!(app.fiscal_events().len(), 0);
}

/// A closure needs the FDM's answer to this very call: a request the till
/// can no longer send is not closed on its earlier refusals.
#[tokio::test]
async fn a_request_that_cannot_be_sent_again_is_not_closed_on_old_refusals() {
    let (app, order_id) = app().await;
    refuse_forever(&app).await;
    let sale = do_checkout(&app.state, order_id, CheckoutPaymentMethod::Cash)
        .await
        .unwrap();
    assert!(!sale.success);
    // Refused often enough, then what is stored with it cannot be read.
    app.state
        .db
        .lock()
        .unwrap()
        .execute_batch(&format!(
            "DROP TRIGGER pending_signs_context_on_resolution;
             UPDATE pending_signs SET refusals = {CLOSE_AFTER_REFUSALS},
                context_json = '{{\"unreadable\":true}}' WHERE status = 'open'"
        ))
        .unwrap();
    let before = app.open_pending().unwrap();

    let refused = close(&app).await.unwrap_err();

    assert!(
        refused.starts_with("sign_request_not_closable|"),
        "{refused}"
    );
    let after = app.open_pending().expect("still open");
    assert_eq!(after.attempts, before.attempts, "nothing was sent");
    assert_eq!(closures(&app), vec![]);
}
