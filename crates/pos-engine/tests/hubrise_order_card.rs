//! What the card of an online order tells the staff: how long they have to
//! answer, the times they may give, who to call, what goes with the order,
//! the change to prepare, and a kitchen slip that did not come out.

#![cfg(feature = "hubrise")]
#![expect(
    clippy::unwrap_used,
    reason = "test code: a failed setup is the test's failure"
)]

use pos_engine_testkit as common;

use common::pili_api::{PiliApiMock, connected_app, poller, record_events};
use common::{PrinterSink, TestApp};
use pos_core::user::UserRole;
use pos_engine::commands::checkout::PaymentPart;
use pos_engine::commands::hubrise::{WebshopOrderSummary, do_list_webshop_orders};
use pos_engine::commands::online_times::AcceptFrom;
use pos_engine::commands::print::{do_print_webshop_customer, do_print_webshop_kitchen};
use pos_engine::commands::slip_printers::{
    do_dismiss_failed_slip, do_list_failed_slips, do_reprint_failed_slip,
};
use pos_engine::commands::webshop::{
    do_accept_webshop_order, do_handover_webshop_order, recover_webshop_orders,
};
use pos_hubrise_mock::builders::{OrderBuilder, template};
use pos_pili_api::poller::poll_once;
use serde_json::{Value, json};
use std::time::Duration;

const CASHIER: &str = "12345678958";
/// Nothing listens there.
const DEAD: &str = "127.0.0.1:1";

struct World {
    app: TestApp,
    _db: tempfile::TempDir,
    mock: PiliApiMock,
}

async fn world() -> World {
    let (app, db, mock) = connected_app().await;
    app.use_admission_mock().await;
    app.login_as(CASHIER, UserRole::Cashier);
    World { app, _db: db, mock }
}

impl World {
    async fn order(&self, body: Value) -> WebshopOrderSummary {
        let hr_id = self.mock.inject_body(body)["id"]
            .as_str()
            .unwrap()
            .to_owned();
        poll_once(&poller(&self.app)).await.unwrap();
        self.board()
            .into_iter()
            .find(|o| o.hubrise_order_id.as_deref() == Some(hr_id.as_str()))
            .unwrap()
    }

    fn board(&self) -> Vec<WebshopOrderSummary> {
        do_list_webshop_orders(&self.app.state).unwrap()
    }

    fn card(&self, id: i64) -> WebshopOrderSummary {
        self.board().into_iter().find(|o| o.id == id).unwrap()
    }

    async fn accept(&self, id: i64) {
        do_accept_webshop_order(&self.app.state, id, None)
            .await
            .unwrap();
    }

    /// The slip prints after the answer to the till: wait for the card to
    /// say what became of it.
    async fn card_with_slip(
        &self,
        id: i64,
        done: fn(&WebshopOrderSummary) -> bool,
    ) -> WebshopOrderSummary {
        for _ in 0..100 {
            let card = self.card(id);
            if done(&card) {
                return card;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("the card never said it");
    }
}

fn in_minutes(minutes: i64) -> String {
    (chrono::Utc::now() + chrono::Duration::minutes(minutes)).to_rfc3339()
}

/// A Deliveroo order due in 30 minutes.
fn deliveroo() -> Value {
    OrderBuilder::new("Deliveroo", "delivery")
        .item("MISO-1", "Soupe miso", 350, 1)
        .paid_by("DELIVEROO", "Deliveroo")
        .field("expected_time", in_minutes(30))
        .customer(json!({
            "first_name": "Alex",
            "phone": "+3220000000",
            "phone_access_code": "4321",
        }))
        .build()
}

fn webshop_cash(fields: &[(&str, Value)]) -> Value {
    let mut body = template("webshop_cash_delivery").unwrap().build();
    body["payments"] = json!([]);
    for (key, value) in fields {
        body[*key] = value.clone();
    }
    body
}

#[tokio::test]
async fn a_deliveroo_order_has_its_deadline_and_the_times_deliveroo_takes() {
    let w = world().await;
    let order = w.order(deliveroo()).await;
    let answer_by =
        chrono::DateTime::parse_from_rfc3339(order.answer_by.as_deref().unwrap()).unwrap();
    let left = answer_by.to_utc() - chrono::Utc::now();
    assert!(
        left > chrono::Duration::zero() && left <= chrono::Duration::minutes(3),
        "{left}"
    );
    let choices = order.accept_choices.unwrap();
    assert_eq!(choices.from, AcceptFrom::Promised);
    assert_eq!(choices.minutes, [0, 4, 6, 10]);
    assert!(order.delay_choices.is_empty(), "nothing to move yet");

    w.accept(order.id).await;
    let accepted = w.card(order.id);
    assert_eq!(accepted.answer_by, None);
    assert_eq!(accepted.accept_choices, None);
    assert_eq!(accepted.delay_choices, [4, 6, 10]);
    assert!(!accepted.can_cancel);
}

#[tokio::test]
async fn a_webshop_order_offers_the_minutes_of_the_kitchen() {
    let w = world().await;
    let order = w.order(webshop_cash(&[])).await;
    assert_eq!(order.answer_by, None, "no platform to lose the order to");
    let choices = order.accept_choices.unwrap();
    assert_eq!(choices.from, AcceptFrom::Now);
    assert_eq!(choices.minutes, [30, 40, 50, 60, 70, 80, 90]);
    assert_eq!(choices.proposed, 40);
    w.accept(order.id).await;
    let accepted = w.card(order.id);
    assert_eq!(accepted.delay_choices, [15, 30, 45]);
    assert!(accepted.can_cancel);
}

#[tokio::test]
async fn a_requested_time_is_kept_or_moved_up_to_an_hour_and_an_estimate_is_not() {
    let w = world().await;
    let time = in_minutes(45);
    let planned = webshop_cash(&[("asap", json!(false)), ("expected_time", json!(time))]);
    let order = w.order(planned).await;
    assert_eq!(order.requested_time.as_deref(), Some(time.as_str()));
    let choices = order.accept_choices.unwrap();
    assert_eq!(choices.from, AcceptFrom::Promised);
    assert_eq!(choices.minutes, [0, 10, 20, 30, 40, 50, 60]);
    assert_eq!(choices.proposed, 0, "nobody chose: the customer's time");

    let estimated = webshop_cash(&[("asap", json!(true)), ("expected_time", json!(time))]);
    let order = w.order(estimated).await;
    assert_eq!(order.requested_time, None);
    let choices = order.accept_choices.unwrap();
    assert_eq!(choices.from, AcceptFrom::Now);
    assert_eq!(choices.proposed, 40);
}

#[tokio::test]
async fn the_number_to_call_is_apart_from_the_notes() {
    let w = world().await;
    let order = w.order(deliveroo()).await;
    assert_eq!(order.customer_phone.as_deref(), Some("+3220000000"));
    assert_eq!(order.phone_access_code.as_deref(), Some("4321"));
    assert_eq!(order.customer_notes, None, "the code is not a note");
}

#[tokio::test]
async fn the_extras_and_the_cash_are_apart_from_the_comment() {
    let w = world().await;
    let printer = PrinterSink::start().await;
    w.app.set_printer(&printer.addr);
    let order = w
        .order(webshop_cash(&[
            (
                "customer_notes",
                json!("Sans wasabi | Extras: baguettes | Paie avec 50 EUR"),
            ),
            ("customer_comment", json!("Sans wasabi")),
            (
                "extras",
                json!([{ "name": "chopsticks", "options": [] },
                       { "name": "sauce", "options": ["sweet"] }]),
            ),
            ("cash_tendered_cents", json!(5000)),
        ]))
        .await;
    assert_eq!(order.customer_notes.as_deref(), Some("Sans wasabi"));
    let extras: Vec<&str> = order.extras.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(extras, ["Baguettes", "Sauce sucrée"]);
    assert_eq!(order.total_cents, 1600);
    assert_eq!(order.cash_tendered_cents, Some(5000));
    assert_eq!(order.cash_change_cents, Some(3400));

    // The kitchen slip has the extras, the driver's slip the change.
    w.accept(order.id).await;
    let kitchen = printer.settle(1).await.join("\n");
    assert!(kitchen.contains("Baguettes"), "{kitchen}");
    assert!(kitchen.contains("Sans wasabi"), "{kitchen}");
    assert!(!kitchen.contains("50 EUR"), "{kitchen}");
    do_print_webshop_customer(&w.app.state, order.id)
        .await
        .unwrap();
    let slip = printer.settle(2).await.pop().unwrap();
    assert!(slip.contains("50.00") && slip.contains("34.00"), "{slip}");

    // Paid: nothing left to prepare.
    let sale = do_handover_webshop_order(&w.app.state, order.id, &[PaymentPart::cash()], None)
        .await
        .unwrap();
    assert!(sale.success, "{:?}", sale.error);
    let paid = w.card(order.id);
    assert_eq!(paid.cash_tendered_cents, None);
    assert_eq!(paid.cash_change_cents, None);
}

#[tokio::test]
async fn an_order_paid_online_has_no_change_to_prepare() {
    let w = world().await;
    let mut body = template("webshop_online").unwrap().build();
    body["cash_tendered_cents"] = json!(5000);
    let order = w.order(body).await;
    assert_eq!(order.cash_tendered_cents, None);
    assert_eq!(order.cash_change_cents, None);
}

#[tokio::test]
async fn a_kitchen_slip_that_did_not_come_out_stays_on_the_card() {
    let w = world().await;
    w.app.set_printer(DEAD);
    let order = w.order(deliveroo()).await;
    assert!(!order.kitchen_slip_missing, "nothing was to be printed yet");
    w.accept(order.id).await;
    w.card_with_slip(order.id, |c| c.kitchen_slip_missing).await;

    // Printed again from the card, the printer still off, then back.
    do_print_webshop_kitchen(&w.app.state, order.id)
        .await
        .unwrap_err();
    assert!(w.card(order.id).kitchen_slip_missing);
    assert_eq!(
        do_list_failed_slips(&w.app.state).unwrap().len(),
        1,
        "one slip waits, not one per try"
    );
    let printer = PrinterSink::start().await;
    w.app.set_printer(&printer.addr);
    do_print_webshop_kitchen(&w.app.state, order.id)
        .await
        .unwrap();
    assert!(!w.card(order.id).kitchen_slip_missing);
    assert_eq!(do_list_failed_slips(&w.app.state).unwrap().len(), 0);
    assert_eq!(printer.settle(1).await.len(), 1);
}

#[tokio::test]
async fn the_list_of_failed_slips_settles_the_card_too() {
    let mut w = world().await;
    let events = record_events(&mut w.app);
    w.app.set_printer(DEAD);
    let order = w.order(deliveroo()).await;
    w.accept(order.id).await;
    w.card_with_slip(order.id, |c| c.kitchen_slip_missing).await;
    let slip = do_list_failed_slips(&w.app.state).unwrap().remove(0);
    do_reprint_failed_slip(&w.app.state, slip.id).await.unwrap();
    assert!(w.card(order.id).kitchen_slip_missing, "still not out");
    let slip = do_list_failed_slips(&w.app.state).unwrap().remove(0);
    let before = events.topics().len();
    do_dismiss_failed_slip(&w.app.state, slip.id).unwrap();
    assert!(!w.card(order.id).kitchen_slip_missing);
    assert_eq!(
        events.topics()[before..],
        ["webshop-order-updated"],
        "an open board reads the list again"
    );
}

/// A till that dies while the slip prints cannot say whether it is out:
/// the card asks for it.
#[tokio::test]
async fn a_restart_while_the_slip_prints_asks_for_it() {
    let w = world().await;
    let printer = PrinterSink::start().await;
    w.app.set_printer(&printer.addr);
    let order = w.order(deliveroo()).await;
    w.accept(order.id).await;
    printer.settle(1).await;
    w.card_with_slip(order.id, |c| !c.kitchen_slip_missing)
        .await;
    let restart = |slip: &str| {
        let db = w.app.state.db.lock().unwrap();
        db.execute(
            &format!("UPDATE webshop_orders SET kitchen_slip = {slip}"),
            [],
        )
        .unwrap();
        recover_webshop_orders(&db).unwrap();
    };
    restart("'due'");
    assert!(w.card(order.id).kitchen_slip_missing);
    restart("NULL");
    assert!(!w.card(order.id).kitchen_slip_missing, "it was out");
}
