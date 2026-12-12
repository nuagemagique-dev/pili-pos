//! An unpaid online order registered (P) under its `HubRise` id before
//! the switch to pili-api, then adopted by pili-api under a new id: its
//! N at handover carries the costCenter reference of its P (FAQ
//! Q211/Q212), while the status goes to pili-api under the new id.

#![cfg(feature = "hubrise")]
#![expect(
    clippy::unwrap_used,
    reason = "test code: a failed setup is the test's failure"
)]

use pos_engine_testkit as common;

use common::pili_api::{connected_app, drain_outbox, external_of, poller};
use pos_engine::commands::checkout::PaymentPart;
use pos_engine::commands::webshop::{do_accept_webshop_order, do_handover_webshop_order};
use pos_pili_api::poller::poll_once;
use serde_json::{Value, json};

const INSZ: &str = "12345678958";

fn request(app: &common::TestApp, event_id: i64) -> Value {
    let row = app
        .fiscal_events()
        .into_iter()
        .find(|e| e.id == event_id)
        .expect("event");
    serde_json::from_str(row.event_data_json.as_deref().unwrap()).unwrap()
}

#[tokio::test]
async fn an_order_adopted_after_its_p_keeps_its_reference_for_the_n() {
    let (app, _db, mock) = connected_app().await;
    app.use_admission_mock().await;
    app.login_as(INSZ, pos_core::user::UserRole::Cashier);
    let body = pos_hubrise_mock::builders::template("webshop_cash_collection")
        .unwrap()
        .build();

    // Before the switch: the order is held under its HubRise id and its
    // P is signed with that id as reference.
    let mut legacy = external_of(&body);
    legacy["id"] = json!("hr-legacy-1");
    mock.inject_external(legacy);
    poll_once(&poller(&app)).await.unwrap();
    let id: i64 = app
        .state
        .db
        .lock()
        .unwrap()
        .query_row(
            "SELECT id FROM orders WHERE hubrise_order_id = 'hr-legacy-1'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let accepted = do_accept_webshop_order(&app.state, id, None).await.unwrap();
    assert_eq!(accepted.fiscal_state, "signed_p");
    let p = request(&app, accepted.fiscal_event_id);
    assert_eq!(p["costCenter"]["reference"], "hr-legacy-1");

    // pili-api sends the same order under its own id, naming the hub id.
    let mut adopted = external_of(&body);
    adopted["id"] = json!("ord_adopted");
    adopted["hubrise_id"] = json!("hr-legacy-1");
    adopted["status"] = json!("accepted");
    mock.inject_external(adopted);
    poll_once(&poller(&app)).await.unwrap();
    {
        let db = app.state.db.lock().unwrap();
        let (orders, held): (i64, i64) = db
            .query_row(
                "SELECT COUNT(*), SUM(id = ?1) FROM orders WHERE hubrise_order_id IS NOT NULL",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!((orders, held), (1, 1), "the same order, not a second one");
        let key: String = db
            .query_row(
                "SELECT hubrise_order_id FROM webshop_orders WHERE order_id = ?1",
                [id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(key, "ord_adopted", "matched by its pili-api id");
    }

    let sale = do_handover_webshop_order(&app.state, id, &[PaymentPart::cash()], None)
        .await
        .unwrap();
    assert!(sale.success, "{:?}", sale.error);
    let n = request(&app, sale.fiscal_event_id.unwrap());
    assert_eq!(
        n["costCenter"], p["costCenter"],
        "the N closes the P with the same cost center"
    );
    assert_eq!(n["costCenter"]["reference"], "hr-legacy-1");

    drain_outbox(&app).await;
    assert_eq!(mock.order("ord_adopted")["status"], "completed");
}
