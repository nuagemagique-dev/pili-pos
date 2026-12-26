//! Online orders signed by the FDM: prepaid ones end in an N at
//! acceptance (APP or ONLINE), unpaid ones in a P at acceptance then an
//! N at handover with the same cost center; rejected ones are never
//! signed. Against the mock FDM, the `HubRise` mock and a recording
//! printer.

#![cfg(feature = "hubrise")]
#![expect(
    clippy::unwrap_used,
    reason = "test code: a failed setup is the test's failure"
)]

use pos_engine_testkit as common;

use common::pili_api::{PiliApiMock, connected_app, drain_outbox, outbox_due_now, poller};
use common::{PrinterSink, TestApp};
use pos_engine::commands::checkout::{CheckoutPaymentMethod, PaymentPart, do_checkout_split};
use pos_engine::commands::errors;
use pos_engine::commands::webshop::{
    do_accept_webshop_order, do_complete_webshop_order, do_handover_webshop_order,
    do_reject_webshop_order, recover_webshop_orders,
};
use pos_pili_api::poller::poll_once;
use serde_json::Value;

const INSZ: &str = "12345678958";

struct World {
    app: TestApp,
    _db: tempfile::TempDir,
    mock: PiliApiMock,
    printer: PrinterSink,
}

async fn world() -> World {
    let (app, db, mock) = connected_app().await;
    app.use_admission_mock().await;
    let printer = PrinterSink::start().await;
    app.set_printer(&printer.addr);
    app.login_as(INSZ, pos_core::user::UserRole::Cashier);
    World {
        app,
        _db: db,
        mock,
        printer,
    }
}

impl World {
    /// Inject a template and let the POS fetch it: the local order id
    /// and the `HubRise` id.
    async fn order(&self, template: &str) -> (i64, String) {
        self.order_of(
            pos_hubrise_mock::builders::template(template)
                .unwrap()
                .build(),
        )
        .await
    }

    /// Inject an order body and let the POS fetch it.
    async fn order_of(&self, body: Value) -> (i64, String) {
        let hr = self.mock.inject_body(body);
        let hr_id = hr["id"].as_str().unwrap().to_owned();
        poll_once(&poller(&self.app)).await.unwrap();
        let id = self
            .app
            .state
            .db
            .lock()
            .unwrap()
            .query_row(
                "SELECT id FROM orders WHERE hubrise_order_id = ?1",
                [&hr_id],
                |r| r.get(0),
            )
            .unwrap();
        (id, hr_id)
    }

    fn state_of(&self, order_id: i64) -> pos_hubrise::webshop::WebshopState {
        let db = self.app.state.db.lock().unwrap();
        pos_hubrise::webshop::load(&db, order_id).unwrap().unwrap()
    }

    /// The signed request of an event, as sent to the FDM.
    fn request(&self, event_id: i64) -> Value {
        let row = self
            .app
            .fiscal_events()
            .into_iter()
            .find(|e| e.id == event_id)
            .expect("event");
        serde_json::from_str(row.event_data_json.as_deref().unwrap()).unwrap()
    }

    fn events(&self) -> Vec<(String, Option<i64>)> {
        self.app
            .fiscal_events()
            .into_iter()
            .map(|e| (e.event_type, e.order_id))
            .collect()
    }

    /// Statuses the POS has sent `HubRise` for `hr_id`, in order.
    fn patches(&self, hr_id: &str) -> Vec<Value> {
        self.mock
            .requests("PATCH", &format!("/orders/{hr_id}"))
            .into_iter()
            .filter_map(|r| r.body)
            .collect()
    }
}

fn cost_center(request: &Value) -> (&str, &str, &str) {
    let cc = &request["costCenter"];
    (
        cc["type"].as_str().unwrap_or_default(),
        cc["id"].as_str().unwrap_or_default(),
        cc["reference"].as_str().unwrap_or_default(),
    )
}

fn payment_types(request: &Value) -> Vec<String> {
    request["financials"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["type"].as_str().unwrap().to_owned())
        .collect()
}

fn vat_labels(request: &Value) -> Vec<String> {
    request["transaction"]["transactionLines"]
        .as_array()
        .expect("transaction lines")
        .iter()
        .map(|l| {
            l["mainProduct"]["vats"][0]["label"]
                .as_str()
                .unwrap_or_default()
                .to_owned()
        })
        .collect()
}

#[tokio::test]
async fn a_prepaid_deliveroo_order_is_one_n_paid_by_app() {
    let w = world().await;
    let (id, hr_id) = w.order("deliveroo_prepaid").await;
    let result = do_accept_webshop_order(&w.app.state, id, Some("2026-09-30T12:30:00+02:00"))
        .await
        .unwrap();
    assert_eq!(result.fiscal_state, "signed_n");

    assert_eq!(w.events(), vec![("N".to_string(), Some(id))]);
    let request = w.request(result.fiscal_event_id);
    assert_eq!(
        cost_center(&request),
        ("PLATFORM", "DELIVEROO", hr_id.as_str())
    );
    assert_eq!(payment_types(&request), vec!["APP"]);
    let row = &w.app.fiscal_events()[0];
    assert_eq!(
        row.user_insz, INSZ,
        "signed in the accepting employee's name"
    );

    let state = w.state_of(id);
    assert_eq!(state.fiscal_state, "signed_n");
    // The VAT ticket and the kitchen ticket printed; no bar slip.
    assert!(result.sale.as_ref().unwrap().ticket.is_some());
    assert!(result.kitchen_printed);
    assert_eq!(w.printer.bar_slips().len(), 0);

    drain_outbox(&w.app).await;
    let order = w.mock.order(&hr_id);
    assert_eq!(order["status"], "accepted");
    assert_eq!(order["confirmed_time"], "2026-09-30T12:30:00+02:00");
    // No echo of the sale to HubRise: it came from there.
    assert!(w.mock.requests("POST", "/").is_empty());
    let queued: i64 = w
        .app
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
async fn delivered_food_is_c_and_the_webshop_pays_online() {
    let w = world().await;
    let (id, hr_id) = w.order("webshop_online").await;
    let result = do_accept_webshop_order(&w.app.state, id, None)
        .await
        .unwrap();
    let request = w.request(result.fiscal_event_id);
    assert_eq!(
        cost_center(&request),
        ("WEBSHOP", "WEBSHOP", hr_id.as_str())
    );
    assert_eq!(payment_types(&request), vec!["ONLINE"]);
    assert_eq!(vat_labels(&request), vec!["C", "A"]);
}

#[tokio::test]
async fn food_eaten_in_is_b() {
    let w = world().await;
    pos_engine::commands::hubrise::do_set_channel(&w.app.state, &{
        w.app.login_as(INSZ, pos_core::user::UserRole::Admin);
        pos_hubrise::webshop::Channel {
            channel: "Table QR".into(),
            kind: "platform".into(),
            payment_type: "APP".into(),
            charge_policy: "include".into(),
        }
    })
    .unwrap();
    let (id, _) = w.order("eat_in").await;
    let result = do_accept_webshop_order(&w.app.state, id, None)
        .await
        .unwrap();
    assert_eq!(
        vat_labels(&w.request(result.fiscal_event_id)),
        vec!["B", "A"]
    );
}

#[tokio::test]
async fn a_double_tap_signs_once() {
    let w = world().await;
    let (id, _) = w.order("ubereats_prepaid").await;
    let (a, b) = tokio::join!(
        do_accept_webshop_order(&w.app.state, id, None),
        do_accept_webshop_order(&w.app.state, id, None)
    );
    let ok = [a.is_ok(), b.is_ok()].iter().filter(|x| **x).count();
    assert_eq!(ok, 1);
    let err = a.err().or(b.err()).unwrap();
    assert_eq!(err, errors::hubrise::ALREADY_HANDLED);
    assert_eq!(w.events().len(), 1);
    assert_eq!(
        do_accept_webshop_order(&w.app.state, id, None)
            .await
            .unwrap_err(),
        errors::hubrise::ALREADY_HANDLED
    );
}

#[tokio::test]
async fn a_duplicate_event_or_a_restart_does_not_sign_again() {
    let w = world().await;
    let (id, hr_id) = w.order("deliveroo_prepaid").await;
    do_accept_webshop_order(&w.app.state, id, None)
        .await
        .unwrap();
    // The platform updates the order; the POS fetches it again.
    w.mock.update(
        &hr_id,
        &serde_json::json!({ "customer_notes": "Sonnez deux fois" }),
    );
    poll_once(&poller(&w.app)).await.unwrap();
    {
        let db = w.app.state.db.lock().unwrap();
        assert_eq!(recover_webshop_orders(&db).unwrap(), 0);
    }
    assert_eq!(w.events().len(), 1);
    assert_eq!(w.state_of(id).fiscal_state, "signed_n");
}

#[tokio::test]
async fn an_order_to_check_cannot_be_accepted() {
    let w = world().await;
    // A product pili-api could not match to the POS menu.
    let (id, _) = w
        .order_of(
            pos_hubrise_mock::builders::OrderBuilder::new("Deliveroo", "delivery")
                .item("NOPE-1", "Inconnu", 100, 1)
                .paid_by("DELIVEROO", "Deliveroo")
                .build(),
        )
        .await;
    assert_eq!(
        do_accept_webshop_order(&w.app.state, id, None)
            .await
            .unwrap_err(),
        errors::hubrise::NEEDS_REVIEW
    );
    assert_eq!(w.events().len(), 0);
    assert_eq!(w.state_of(id).fiscal_state, "pending");
}

#[tokio::test]
async fn without_fdm_nothing_is_signed_nor_sent_and_a_retry_works() {
    let w = world().await;
    let (id, hr_id) = w.order("deliveroo_prepaid").await;
    let fdm_url = w.app.state.config.lock().unwrap().fdm_url.clone();
    w.app.state.config.lock().unwrap().fdm_url = "http://127.0.0.1:9/graphql".into();

    assert!(
        do_accept_webshop_order(&w.app.state, id, None)
            .await
            .is_err()
    );
    assert_eq!(w.events().len(), 0);
    assert_eq!(w.state_of(id).fiscal_state, "pending");
    drain_outbox(&w.app).await;
    assert!(!w.patches(&hr_id).iter().any(|p| p["status"] == "accepted"));

    w.app.state.config.lock().unwrap().fdm_url = fdm_url;
    let result = do_accept_webshop_order(&w.app.state, id, None)
        .await
        .unwrap();
    assert_eq!(result.fiscal_state, "signed_n");
    assert_eq!(w.events().len(), 1);
    // The lines were written once, by the first try.
    let lines: i64 = w
        .app
        .state
        .db
        .lock()
        .unwrap()
        .query_row(
            "SELECT COUNT(*) FROM order_lines WHERE order_id = ?1",
            [id],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(lines, 2);
}

#[tokio::test]
async fn a_hubrise_outage_after_signing_is_caught_up_by_the_outbox() {
    let w = world().await;
    let (id, hr_id) = w.order("deliveroo_prepaid").await;
    drain_outbox(&w.app).await; // the `received` acknowledgement
    w.mock
        .fault("PATCH", &format!("/orders/{hr_id}"), 500, Some(1));
    do_accept_webshop_order(&w.app.state, id, None)
        .await
        .unwrap();
    let first = drain_outbox(&w.app).await;
    assert_eq!(first.retried, 1);
    assert_eq!(w.mock.order(&hr_id)["status"], "received");

    outbox_due_now(&w.app);
    drain_outbox(&w.app).await;
    assert_eq!(w.mock.order(&hr_id)["status"], "accepted");
    assert_eq!(w.events().len(), 1);
}

#[tokio::test]
async fn an_unpaid_order_is_a_p_then_an_n_at_handover_with_the_same_cost_center() {
    let w = world().await;
    let (id, hr_id) = w.order("webshop_cash_collection").await;
    let accepted = do_accept_webshop_order(&w.app.state, id, None)
        .await
        .unwrap();
    assert_eq!(accepted.fiscal_state, "signed_p");
    let p = w.request(accepted.fiscal_event_id);
    assert_eq!(cost_center(&p), ("WEBSHOP", "WEBSHOP", hr_id.as_str()));
    assert_eq!(w.events(), vec![("P".to_string(), Some(id))]);
    assert_eq!(w.app.order_status(id).as_deref(), Some("open"));

    let drawer_before = w.printer.drawer_kicks();
    let sale = do_handover_webshop_order(&w.app.state, id, &[PaymentPart::cash()], None)
        .await
        .unwrap();
    assert!(sale.success, "{:?}", sale.error);
    let n = w.request(sale.fiscal_event_id.unwrap());
    assert_eq!(cost_center(&n), cost_center(&p), "the N closes the P");
    assert_eq!(payment_types(&n), vec!["CASH"]);
    assert_eq!(
        w.events().iter().map(|e| e.0.as_str()).collect::<Vec<_>>(),
        vec!["P", "N"]
    );
    assert_eq!(w.state_of(id).fiscal_state, "signed_n");
    w.printer.settle(1).await;
    assert!(
        w.printer.drawer_kicks() > drawer_before,
        "cash opens the drawer"
    );

    drain_outbox(&w.app).await;
    assert_eq!(w.mock.order(&hr_id)["status"], "completed");
}

#[tokio::test]
async fn only_an_accepted_unpaid_order_is_collected_and_never_by_app() {
    let w = world().await;
    let (pending, _) = w.order("webshop_cash_delivery").await;
    let r = do_handover_webshop_order(&w.app.state, pending, &[PaymentPart::cash()], None)
        .await
        .unwrap();
    assert_eq!(
        r.error.as_deref(),
        Some(errors::hubrise::NOT_AWAITING_PAYMENT)
    );

    do_accept_webshop_order(&w.app.state, pending, None)
        .await
        .unwrap();
    let r = do_handover_webshop_order(
        &w.app.state,
        pending,
        &[PaymentPart::of(CheckoutPaymentMethod::App, 1600)],
        None,
    )
    .await
    .unwrap();
    assert_eq!(
        r.error.as_deref(),
        Some(errors::hubrise::PAYMENT_NOT_AT_TILL)
    );
    assert_eq!(w.events().len(), 1, "only the P");
}

#[tokio::test]
async fn a_rejected_order_is_never_signed() {
    let w = world().await;
    let (id, hr_id) = w.order("deliveroo_prepaid").await;
    do_reject_webshop_order(&w.app.state, id, None).unwrap();
    assert_eq!(w.events().len(), 0);
    assert_eq!(w.state_of(id).fiscal_state, "rejected");
    assert_eq!(w.app.order_status(id).as_deref(), Some("voided"));
    assert_eq!(
        do_accept_webshop_order(&w.app.state, id, None)
            .await
            .unwrap_err(),
        errors::hubrise::ALREADY_HANDLED
    );
    drain_outbox(&w.app).await;
    assert_eq!(w.mock.order(&hr_id)["status"], "rejected");
}

#[tokio::test]
async fn an_order_to_check_can_be_rejected() {
    let w = world().await;
    let (id, _) = w
        .order_of(
            pos_hubrise_mock::builders::OrderBuilder::new("Deliveroo", "delivery")
                .item("NOPE-1", "Inconnu", 100, 1)
                .paid_by("DELIVEROO", "Deliveroo")
                .build(),
        )
        .await;
    do_reject_webshop_order(&w.app.state, id, None).unwrap();
    assert_eq!(w.state_of(id).fiscal_state, "rejected");
}

#[tokio::test]
async fn a_rejection_sends_the_reason_staff_gave() {
    let w = world().await;
    let (id, hr_id) = w.order("deliveroo_prepaid").await;
    let long = format!("  {}  ", "x".repeat(250));
    do_reject_webshop_order(&w.app.state, id, Some(&long)).unwrap();
    drain_outbox(&w.app).await;
    let sent = w.patches(&hr_id);
    let rejected = sent.iter().find(|p| p["status"] == "rejected").unwrap();
    assert_eq!(rejected["reason"].as_str().unwrap(), "x".repeat(200));
    assert_eq!(w.mock.order(&hr_id)["reject_reason"], "x".repeat(200));

    let (other, other_hr) = w.order("deliveroo_prepaid").await;
    do_reject_webshop_order(&w.app.state, other, Some("   ")).unwrap();
    drain_outbox(&w.app).await;
    let sent = w.patches(&other_hr);
    let rejected = sent.iter().find(|p| p["status"] == "rejected").unwrap();
    assert!(
        rejected.get("reason").is_none(),
        "a blank reason is not sent"
    );
}

#[tokio::test]
async fn not_in_training_mode_and_not_by_a_waiter() {
    let w = world().await;
    let (id, _) = w.order("deliveroo_prepaid").await;
    w.app.state.config.lock().unwrap().training_mode = true;
    assert_eq!(
        do_accept_webshop_order(&w.app.state, id, None)
            .await
            .unwrap_err(),
        errors::hubrise::TRAINING
    );
    w.app.state.config.lock().unwrap().training_mode = false;
    w.app.login_as(INSZ, pos_core::user::UserRole::Waiter);
    assert!(
        do_accept_webshop_order(&w.app.state, id, None)
            .await
            .is_err()
    );
    assert!(do_reject_webshop_order(&w.app.state, id, None).is_err());
    assert_eq!(w.events().len(), 0);
}

#[tokio::test]
async fn the_till_never_sells_an_online_order_nor_takes_app_payments() {
    let w = world().await;
    let (id, _) = w.order("webshop_cash_collection").await;
    do_accept_webshop_order(&w.app.state, id, None)
        .await
        .unwrap();
    let r = do_checkout_split(&w.app.state, id, &[PaymentPart::cash()], None)
        .await
        .unwrap();
    assert!(!r.success);
    let r = do_checkout_split(
        &w.app.state,
        id,
        &[PaymentPart::of(CheckoutPaymentMethod::Online, 100)],
        None,
    )
    .await
    .unwrap();
    assert!(!r.success);
    assert_eq!(w.events().len(), 1, "only the P");
}

#[tokio::test]
async fn a_crash_while_signing_is_repaired_at_boot() {
    let w = world().await;
    let (signed, signed_hr) = w.order("deliveroo_prepaid").await;
    let (unsigned, _) = w.order("ubereats_prepaid").await;
    do_accept_webshop_order(&w.app.state, signed, None)
        .await
        .unwrap();
    {
        // As if the POS died between the FDM's answer and recording it.
        let db = w.app.state.db.lock().unwrap();
        db.execute_batch(&format!(
            "UPDATE webshop_orders SET fiscal_state = 'signing', n_event_id = NULL
                WHERE order_id = {signed};
             UPDATE webshop_orders SET fiscal_state = 'signing' WHERE order_id = {unsigned};
             DELETE FROM hubrise_outbox WHERE body_json LIKE '%\"accepted\"%';"
        ))
        .unwrap();
        assert_eq!(recover_webshop_orders(&db).unwrap(), 2);
    }
    assert_eq!(w.state_of(signed).fiscal_state, "signed_n");
    assert_eq!(w.state_of(unsigned).fiscal_state, "pending");
    drain_outbox(&w.app).await;
    assert_eq!(w.mock.order(&signed_hr)["status"], "accepted");
    assert_eq!(w.events().len(), 1);
}

#[tokio::test]
async fn a_prepaid_order_is_completed_once_without_signing_again() {
    let w = world().await;
    let (prepaid, prepaid_hr) = w.order("deliveroo_prepaid").await;
    let (unpaid, _) = w.order("webshop_cash_collection").await;
    for id in [prepaid, unpaid] {
        do_accept_webshop_order(&w.app.state, id, None)
            .await
            .unwrap();
    }
    drain_outbox(&w.app).await;
    // The unpaid order is completed by its handover sale, not here.
    assert_eq!(
        do_complete_webshop_order(&w.app.state, unpaid).unwrap_err(),
        errors::hubrise::NOT_AWAITING_PAYMENT
    );
    do_complete_webshop_order(&w.app.state, prepaid).unwrap();
    assert_eq!(
        do_complete_webshop_order(&w.app.state, prepaid).unwrap_err(),
        errors::hubrise::ALREADY_HANDLED
    );
    drain_outbox(&w.app).await;
    assert_eq!(w.mock.order(&prepaid_hr)["status"], "completed");
    assert_eq!(w.events().len(), 2, "the N and the P, nothing more");
}

#[tokio::test]
async fn a_failed_record_after_the_signature_is_repaired_at_once() {
    let w = world().await;
    let (id, _) = w.order("deliveroo_prepaid").await;
    // Only the acceptance patch with a confirmed time fails to queue; the
    // repair queues the plain status.
    w.app
        .state
        .db
        .lock()
        .unwrap()
        .execute_batch(
            "CREATE TRIGGER fault BEFORE INSERT ON hubrise_outbox
             WHEN NEW.body_json LIKE '%confirmed_time%'
             BEGIN SELECT RAISE(ABORT, 'injected fault'); END;",
        )
        .unwrap();
    let result = do_accept_webshop_order(&w.app.state, id, Some("2026-09-30T12:30:00+02:00"))
        .await
        .unwrap();
    assert_eq!(result.fiscal_state, "signed_n");
    assert_eq!(w.state_of(id).fiscal_state, "signed_n", "not left signing");
    assert_eq!(w.events().len(), 1, "signed once");
}

/// P-int-5: the customer of a settled online order is cleared after
/// 72 h (database and nightly export), the order itself stays.
#[tokio::test]
async fn the_customer_of_a_settled_online_order_is_cleared_after_72_hours() {
    use pos_engine::commands::webshop::purge_online_contacts_at;
    let w = world().await;
    let mut body = pos_hubrise_mock::builders::template("webshop_online")
        .unwrap()
        .customer(serde_json::json!({
            "first_name": "Anna", "last_name": "Dupont",
            "phone": "+32470000000", "address_1": "Rue 1", "city": "Liège"
        }))
        .build();
    body["customer_notes"] = serde_json::json!("Code porte 1234");
    body["customer_comment"] = serde_json::json!("Sonner chez Martin");
    let (id, _) = w.order_of(body).await;
    let raw = |app: &TestApp| -> (String, String) {
        app.state
            .db
            .lock()
            .unwrap()
            .query_row(
                "SELECT status, raw_hubrise_json FROM orders WHERE id = ?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap()
    };
    let personal_data = [
        "Dupont",
        "+32470000000",
        "Rue 1",
        "Code porte 1234",
        "Sonner chez Martin",
    ];
    for personal in personal_data {
        assert!(raw(&w.app).1.contains(personal), "{personal}");
    }
    // Open: never cleared, whatever the time.
    let later = chrono::Utc::now() + chrono::Duration::hours(100);
    assert_eq!(purge_online_contacts_at(&w.app.state, later), 0);

    let result = do_accept_webshop_order(&w.app.state, id, None)
        .await
        .unwrap();
    assert!(result.fiscal_event_id > 0);
    let (status, _) = raw(&w.app);
    if status == "open" {
        do_complete_webshop_order(&w.app.state, id).unwrap();
    }
    assert_ne!(raw(&w.app).0, "open");
    // Settled a moment ago: kept for 72 h.
    let soon = chrono::Utc::now() + chrono::Duration::hours(71);
    assert_eq!(purge_online_contacts_at(&w.app.state, soon), 0);
    assert!(raw(&w.app).1.contains("Dupont"));

    assert_eq!(purge_online_contacts_at(&w.app.state, later), 1);
    let (_, json) = raw(&w.app);
    for personal in [
        "Anna",
        "Dupont",
        "anna@example.com",
        "+32470000000",
        "Rue 1",
        "Code porte 1234",
        "Sonner chez Martin",
    ] {
        assert!(!json.contains(personal), "{personal} left in {json}");
    }
    let v: Value = serde_json::from_str(&json).unwrap();
    assert!(v.get("customer").is_none());
    assert!(
        v.get("items")
            .is_some_and(|i| !i.as_array().unwrap().is_empty())
    );
    assert!(v.get("total").is_some());
    // Done once.
    assert_eq!(purge_online_contacts_at(&w.app.state, later), 0);
}

/// P-int-5: an order pili-api sent that could not be stored keeps its
/// raw JSON for a person to look at, but its customer is cleared 72 h
/// after it failed, like a settled order's.
#[tokio::test]
async fn the_customer_of_a_failed_online_order_is_cleared_after_72_hours() {
    use pos_engine::commands::webshop::purge_online_contacts_at;
    let w = world().await;
    let raw = serde_json::json!({
        "id": "ord-bad", "seq": 7, "items": [{"name": "Maki"}], "total": "x",
        "customer": {"last_name": "Dupont", "phone": "+32470000000"},
        "delivery": {"address": "Rue 1"},
        "customer_notes": "Code porte 1234"
    });
    {
        let db = w.app.state.db.lock().unwrap();
        db.execute(
            "INSERT INTO pili_api_failed_orders (external_id, seq, error, raw_json)
             VALUES ('ord-bad', 7, 'bad total', ?1)",
            [raw.to_string()],
        )
        .unwrap();
        // Not JSON: left alone, never an error.
        db.execute(
            "INSERT INTO pili_api_failed_orders (external_id, seq, error, raw_json)
             VALUES ('ord-garbled', 8, 'unreadable', 'Dupont {')",
            [],
        )
        .unwrap();
    }
    let stored = |app: &TestApp| -> String {
        app.state
            .db
            .lock()
            .unwrap()
            .query_row(
                "SELECT raw_json FROM pili_api_failed_orders WHERE external_id = 'ord-bad'",
                [],
                |r| r.get(0),
            )
            .unwrap()
    };
    let soon = chrono::Utc::now() + chrono::Duration::hours(71);
    assert_eq!(purge_online_contacts_at(&w.app.state, soon), 0);
    assert!(stored(&w.app).contains("Dupont"));

    let later = chrono::Utc::now() + chrono::Duration::hours(73);
    assert_eq!(purge_online_contacts_at(&w.app.state, later), 1);
    let json = stored(&w.app);
    for personal in ["Dupont", "+32470000000", "Rue 1", "Code porte 1234"] {
        assert!(!json.contains(personal), "{personal} left in {json}");
    }
    let v: Value = serde_json::from_str(&json).unwrap();
    assert_eq!(v["id"], "ord-bad");
    assert_eq!(v["items"][0]["name"], "Maki");
    // Done once.
    assert_eq!(purge_online_contacts_at(&w.app.state, later), 0);
}

/// The acceptance claims the order (`signing`) before it reads the
/// lines it signs: a re-ingest that lands after the claim changes
/// neither the resolution nor the lines, and a second acceptance is
/// refused.
#[tokio::test]
async fn a_claimed_order_is_not_resolved_again_by_a_re_ingest() {
    let w = world().await;
    let (id, hr_id) = w.order("webshop_online").await;
    let lines_before = w.state_of(id).lines.len();
    assert!(lines_before > 0);
    w.app
        .state
        .db
        .lock()
        .unwrap()
        .execute(
            "UPDATE webshop_orders SET fiscal_state = 'signing' WHERE order_id = ?1",
            [id],
        )
        .unwrap();
    // pili-api sends a new revision with a product the menu lacks.
    {
        let db = w.app.state.db.lock().unwrap();
        let raw: String = db
            .query_row(
                "SELECT raw_hubrise_json FROM orders WHERE id = ?1",
                [id],
                |r| r.get(0),
            )
            .unwrap();
        let mut order: pos_hubrise_types::Order = serde_json::from_str(&raw).unwrap();
        order.items[0].sku_ref = Some("NOPE-1".into());
        assert_eq!(order.id, hr_id);
        pos_hubrise::webshop::ingest(&db, &order).unwrap();
    }
    let after = w.state_of(id);
    assert_eq!(after.resolution, "ok");
    assert_eq!(after.lines.len(), lines_before);
    assert_eq!(
        do_accept_webshop_order(&w.app.state, id, None)
            .await
            .unwrap_err(),
        errors::hubrise::ALREADY_HANDLED
    );
    assert_eq!(w.events().len(), 0);
}

#[tokio::test]
async fn the_driver_reads_the_time_the_notes_and_the_support_number() {
    let w = world().await;
    let (id, _) = w
        .order_of(
            pos_hubrise_mock::builders::OrderBuilder::new("Deliveroo", "delivery")
                .item("MAKI-SAUMON-12", "Maki saumon", 1000, 1)
                .option("Sauce", "Soja sucrée", "SAUCE-SUCREE", 50)
                .paid_by("DELIVEROO", "Deliveroo")
                .field("expected_time", "2026-10-30T19:05:00+01:00")
                .field("driver_pickup_url", "https://uber.example/track/abc")
                .customer(serde_json::json!({
                    "first_name": "Alex",
                    "address_1": "Rue de Test 1",
                    "address_2": "Boite 3",
                    "delivery_notes": "Sonner fort",
                    "phone": "+3220000000",
                    "phone_access_code": "4321",
                }))
                .build(),
        )
        .await;
    do_accept_webshop_order(&w.app.state, id, None)
        .await
        .unwrap();
    pos_engine::commands::print::do_print_webshop_customer(&w.app.state, id)
        .await
        .unwrap();
    let printed = w.printer.settle(1).await.join("\n");
    assert!(printed.contains("Maki saumon"), "{printed}");
    assert!(printed.contains("Soja sucr"), "{printed}");
    assert!(!printed.contains("MAKI-SAUMON-12"), "{printed}");
    assert!(printed.contains("19:05"), "{printed}");
    assert!(printed.contains("Boite 3"), "{printed}");
    assert!(printed.contains("Sonner fort"), "{printed}");
    assert!(
        printed.contains("Support Deliveroo: +3220000000"),
        "{printed}"
    );
    assert!(
        printed.contains("Code a donner au support: 4321"),
        "{printed}"
    );
    assert!(printed.contains("Livreur"), "{printed}");
}

#[tokio::test]
async fn the_chinese_of_an_option_stays_on_the_board() {
    let w = world().await;
    w.app
        .state
        .db
        .lock()
        .unwrap()
        .execute(
            "INSERT OR REPLACE INTO translations (entity_type, entity_id, field, lang, value)
             SELECT 'modifier', id, 'name', 'zh', '甜酱油' FROM modifiers
             WHERE external_id LIKE '%SAUCE-SUCREE'",
            [],
        )
        .unwrap();
    let (id, _) = w
        .order_of(
            pos_hubrise_mock::builders::OrderBuilder::new("Deliveroo", "delivery")
                .item("MAKI-SAUMON-12", "Maki saumon", 1000, 1)
                .option("Sauce", "Soja sucrée", "SAUCE-SUCREE", 50)
                .paid_by("DELIVEROO", "Deliveroo")
                .build(),
        )
        .await;
    let board = pos_engine::commands::hubrise::do_list_webshop_orders(&w.app.state).unwrap();
    let board = serde_json::to_string(&board).unwrap();
    assert!(board.contains("甜酱油"), "{board}");

    let result = do_accept_webshop_order(&w.app.state, id, None)
        .await
        .unwrap();
    assert!(result.kitchen_printed);

    // The signed request, everything archived with it, the VAT ticket and
    // the kitchen slip: the order's text, neither Chinese nor its pinyin.
    let request = w.request(result.fiscal_event_id).to_string();
    assert!(request.contains("Soja sucree"), "{request}");
    let archived = format!("{:?}", w.app.fiscal_events());
    let printed = w.printer.settle(2).await.join("\n");
    assert!(printed.contains("Soja sucr"), "{printed}");
    for text in [&request, &archived, &printed] {
        for foreign in ["甜酱油", "Tian", "Jiang"] {
            assert!(!text.contains(foreign), "{foreign} in {text}");
        }
    }
}

/// An order with an option taken out by the customer and one taken twice.
fn order_with_a_removed_and_a_double_option() -> Value {
    pos_hubrise_mock::builders::OrderBuilder::new("Deliveroo", "delivery")
        .item("CALIFORNIA-8", "California", 890, 1)
        .option("Suppléments", "Avocat", "EXTRA-AVOCAT", 0)
        .removed()
        .option("Sauce", "Soja sucrée", "SAUCE-SUCREE", 50)
        .times(2)
        .paid_by("DELIVEROO", "Deliveroo")
        .build()
}

#[tokio::test]
async fn the_kitchen_slip_never_reads_a_removed_option_as_ordered() {
    use pos_core::config::{PaperWidth, SlipLanguage};
    use pos_engine::commands::print::do_print_webshop_kitchen;
    use pos_engine::commands::slip_printers::{SlipPrinter, SlipPrinters, do_set_slip_printers};

    let w = world().await;
    w.app.login_as(INSZ, pos_core::user::UserRole::Admin);
    w.app
        .state
        .db
        .lock()
        .unwrap()
        .execute(
            "INSERT OR REPLACE INTO translations (entity_type, entity_id, field, lang, value)
             SELECT 'modifier', id, 'name', 'zh', '甜酱油' FROM modifiers
             WHERE external_id LIKE '%SAUCE-SUCREE'",
            [],
        )
        .unwrap();
    let (id, _) = w.order_of(order_with_a_removed_and_a_double_option()).await;

    for (language, removed, double) in [
        (SlipLanguage::Ticket, "> SANS Avocat", "> 2x Soja sucr"),
        // The menu has no Chinese for the avocado: the word alone is Chinese.
        (SlipLanguage::Chinese, "Avocat", "> 2x "),
        (SlipLanguage::Both, "SANS Avocat", "> 2x "),
    ] {
        let printer = PrinterSink::start().await;
        let printers = SlipPrinters {
            printers: vec![SlipPrinter {
                id: 1,
                name: "Cuisine".into(),
                address: printer.addr.clone(),
                paper_mm: PaperWidth::Mm80,
                language,
            }],
            ..Default::default()
        };
        do_set_slip_printers(&w.app.state, printers).unwrap();
        do_print_webshop_kitchen(&w.app.state, id).await.unwrap();
        let slip = printer.settle(1).await.remove(0);
        assert!(slip.contains(removed), "{language:?}: {slip}");
        assert!(slip.contains(double), "{language:?}: {slip}");
        let chinese = language != SlipLanguage::Ticket;
        assert_eq!(slip.contains("不要"), chinese, "{language:?}: {slip}");
        assert_eq!(slip.contains("甜酱油"), chinese, "{language:?}: {slip}");
        assert!(!slip.contains("> Avocat"), "{language:?}: {slip}");
        // The legal mention stays French, whatever the cook reads.
        let paper = pos_print::render::one_line(&printer.rendered().remove(0));
        assert!(
            paper.contains("CECI N'EST PAS UN TICKET DE CAISSE T.V.A. VALABLE"),
            "{language:?}: {paper}"
        );
    }
}

/// What the FDM signs and the ticket shows for such an order: written down
/// so that the wording of the card and of the slips never reaches it.
#[tokio::test]
async fn the_signed_wording_of_a_removed_and_a_double_option_is_fixed() {
    let w = world().await;
    let (id, _) = w.order_of(order_with_a_removed_and_a_double_option()).await;
    let result = do_accept_webshop_order(&w.app.state, id, None)
        .await
        .unwrap();

    let request = w.request(result.fiscal_event_id);
    let line = &request["transaction"]["transactionLines"][0];
    assert_eq!(
        line["mainProduct"]["productName"], "California roll (sans Avocat, 2x Soja sucree)",
        "{request}"
    );
    assert_eq!(line["lineTotal"].to_string().trim_matches('"'), "9.9");
    let archived = format!("{:?}", w.app.fiscal_events());
    assert!(!archived.contains("SANS"), "{archived}");
}

/// An order whose lines need every part of the signed text to add up: a free
/// option, one taken out, one with a price taken twice, a delivery charge and
/// a discount.
fn order_with_priced_options() -> pos_hubrise_mock::builders::OrderBuilder {
    pos_hubrise_mock::builders::OrderBuilder::new("Website", "delivery")
        .item("CALIFORNIA-8", "California", 890, 2)
        .tax_rate("6.0")
        .option("Sauce", "Soja", "SAUCE-SOJA", 0)
        .option("Suppléments", "Avocat", "EXTRA-AVOCAT", 0)
        .removed()
        .option("Suppléments", "Cheese", "EXTRA-CHEESE", 80)
        .times(2)
        .item("COCA-33", "Coca", 300, 1)
        .tax_rate("6.0")
        .charge("DELIVERY", "Livraison", 250)
        .discount("PROMO", "Promo été", 200)
}

/// The article rows of a customer slip and its total, in cents.
fn slip_amounts(slip: &str) -> (Vec<i64>, i64) {
    let last_cents = |line: &str| -> Option<i64> {
        let amount = line.split_whitespace().last()?;
        let (euros, cents) = amount.split_once('.')?;
        format!("{euros}{cents}").parse().ok()
    };
    let total = slip
        .lines()
        .find(|l| l.starts_with("TOTAL"))
        .and_then(last_cents)
        .unwrap();
    let rows = slip
        .lines()
        .skip_while(|l| !l.starts_with("Ref:"))
        .take_while(|l| !l.starts_with("TOTAL"))
        .skip(1)
        .filter_map(last_cents)
        .collect();
    (rows, total)
}

/// Rename the products and options of the menu, as an edit after the sale.
fn rename_menu(app: &TestApp) {
    let db = app.state.db.lock().unwrap();
    db.execute(
        "UPDATE translations SET value = 'Autre nom' WHERE field = 'name'",
        [],
    )
    .unwrap();
}

/// What the customer reads is what was signed, on every paper: the VAT
/// ticket, its copy, the digital ticket and the customer slip printed again
/// from the board.
#[tokio::test]
async fn every_paper_of_an_online_order_shows_the_signed_lines() {
    let w = world().await;
    w.app.login_as(INSZ, pos_core::user::UserRole::Admin);
    let body = order_with_priced_options()
        .paid_by("ONLINE", "Paiement en ligne")
        .build();
    let (id, _) = w.order_of(body).await;
    let accepted = do_accept_webshop_order(&w.app.state, id, None)
        .await
        .unwrap();
    let archived = format!("{:?}", w.app.fiscal_events());
    rename_menu(&w.app);

    let signed =
        pos_fiscal::ticket::signed_ticket_lines(&w.request(accepted.fiscal_event_id)).unwrap();
    let signed = serde_json::to_value(signed).unwrap();
    assert_eq!(
        signed[0]["description"],
        "California roll (Soja, sans Avocat, 2x Cheese)"
    );

    let first = accepted.sale.unwrap().ticket.unwrap();
    assert_eq!(serde_json::to_value(&first).unwrap()["lines"], signed);
    let digital = pos_mail::render::render_ticket_text(&first);

    pos_engine::commands::print::do_print_webshop_customer(&w.app.state, id)
        .await
        .unwrap();
    w.printer.settle(3).await;
    assert_eq!(format!("{:?}", w.app.fiscal_events()), archived);
    let slip = w
        .printer
        .rendered()
        .into_iter()
        .find(|d| d.contains("Canal:"))
        .unwrap();
    let copy = pos_engine::commands::copy::do_copy_ticket(
        &w.app.state,
        accepted.fiscal_event_id,
        INSZ.into(),
    )
    .await
    .unwrap();
    assert!(copy.success, "{:?}", copy.error);
    assert_eq!(
        serde_json::to_value(copy.ticket.unwrap()).unwrap()["lines"],
        signed
    );

    for paper in [&digital, &slip] {
        for text in [
            "California roll (Soja, sans Avocat, 2x Cheese)",
            "Promo ete",
            "Coca-Cola 33cl",
        ] {
            let words = pos_print::render::one_line(paper);
            assert!(words.contains(text), "{text}:\n{paper}");
        }
    }
    assert_eq!(
        slip_amounts(&slip),
        (vec![2100, -175, 300, -25, 250], 2450),
        "{slip}"
    );
}

/// The slip of an unpaid order: from its P until the money is taken, then
/// from its N.
#[tokio::test]
async fn the_customer_slip_of_an_unpaid_order_adds_up_too() {
    let w = world().await;
    let (id, _) = w.order_of(order_with_priced_options().build()).await;
    // Nothing signed yet: there is no ticket to print again.
    assert_eq!(
        pos_engine::commands::print::do_print_webshop_customer(&w.app.state, id)
            .await
            .unwrap_err(),
        errors::EVENT_NOT_FOUND
    );
    do_accept_webshop_order(&w.app.state, id, None)
        .await
        .unwrap();
    pos_engine::commands::print::do_print_webshop_customer(&w.app.state, id)
        .await
        .unwrap();
    let paid = [PaymentPart::of(CheckoutPaymentMethod::Card, 2450)];
    let sale = do_handover_webshop_order(&w.app.state, id, &paid, None)
        .await
        .unwrap();
    assert!(sale.success, "{:?}", sale.error);
    pos_engine::commands::print::do_print_webshop_customer(&w.app.state, id)
        .await
        .unwrap();
    w.printer.settle(4).await;
    let slips: Vec<_> = w
        .printer
        .rendered()
        .into_iter()
        .filter(|d| d.contains("Canal:"))
        .collect();
    assert_eq!(slips.len(), 2);
    for slip in slips {
        let words = pos_print::render::one_line(&slip);
        assert!(words.contains("(Soja, sans Avocat, 2x Cheese)"), "{slip}");
        assert_eq!(slip_amounts(&slip).0, [2100, -175, 300, -25, 250], "{slip}");
    }
}
