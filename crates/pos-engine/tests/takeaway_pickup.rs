//! The takeaway paid on collection ("À emporter, payer au retrait"): the
//! kitchen gets it before the customer pays.
//!
//! - off by default, and then nothing changes: a takeaway stays a draft
//!   until its N (FAQ Q205);
//! - switched on, it is registered like a table: a P for each change, then
//!   the N of the sale, tied by one cost center (`OTHER`, the number of the
//!   takeaway, the order's reference);
//! - an order cancelled after the kitchen got it ends in an N of 0,00 EUR;
//! - an FDM that answers late signs nothing twice and prints one slip;
//! - the name, the phone and the time never reach an FDM request.

#![expect(
    clippy::unwrap_used,
    reason = "test code: a failed setup is the test's failure"
)]

use pos_engine_testkit as common;

use common::*;

use pos_core::order::OrderType;
use pos_core::user::UserRole;
use pos_engine::commands::bar_slip::SlipOutcome;
use pos_engine::commands::checkout::{CheckoutPaymentMethod, do_checkout, do_checkout_split};
use pos_engine::commands::errors;
use pos_engine::commands::order::{
    AddOrderLineInput, CreateOrderInput, do_add_order_line, do_create_order, do_remove_order_line,
};
use pos_engine::commands::session::{LeaveReason, do_leave_order};
use pos_engine::commands::settings::do_get_settings;
use pos_engine::commands::tables::{do_list_open_takeaways, do_sign_pre_bill, do_sign_table_order};
use pos_engine::commands::takeaway::{
    do_get_takeaway_tag, do_set_takeaway_customer, do_set_takeaway_pickup,
};
use serde_json::{Value, json};

const MANAGER: &str = "12345678958";
const WAITER: &str = "85010100115";

#[expect(
    clippy::fn_params_excessive_bools,
    reason = "the one switch under test"
)]
async fn app(enabled: bool) -> (TestApp, LossyFdm) {
    let fdm = LossyFdm::start().await;
    let app = TestApp::new().await;
    app.use_lossy_fdm(&fdm);
    app.login_as(MANAGER, UserRole::Admin);
    app.state.config.lock().unwrap().takeaway_pay_on_collection = enabled;
    app.state
        .db
        .lock()
        .unwrap()
        .execute_batch(
            "INSERT INTO categories (id, sort_order, active) VALUES (1, 0, 1);
             INSERT INTO menu_items (id, category_id, price_cents, vat_code, kitchen_printer, sort_order, active) VALUES
                (1, 1, 650, 'A', 1, 0, 1),
                (2, 1, 1200, 'B', 1, 1, 1);
             INSERT INTO translations (entity_type, entity_id, field, lang, value) VALUES
                ('menu_item', 1, 'name', 'fr', 'Sake'),
                ('menu_item', 2, 'name', 'fr', 'Maki saumon');",
        )
        .unwrap();
    (app, fdm)
}

fn takeaway(app: &TestApp) -> i64 {
    do_create_order(
        &app.state,
        CreateOrderInput {
            order_type: OrderType::Takeaway,
            table_number: None,
            user_insz: MANAGER.into(),
        },
    )
    .unwrap()
    .id
}

fn add(app: &TestApp, order: i64, item: i64) -> i64 {
    do_add_order_line(
        &app.state,
        AddOrderLineInput {
            order_id: order,
            menu_item_id: item,
            quantity: 1,
            modifiers_json: None,
            unit_price_cents: None,
        },
    )
    .unwrap()
    .id
}

fn on_collection(app: &TestApp, order: i64, time: Option<&str>) {
    let tag = do_set_takeaway_pickup(&app.state, order, true, time.map(str::to_string)).unwrap();
    assert!(tag.pay_on_collection);
}

async fn leave(app: &TestApp, order: i64) -> Result<SlipOutcome, String> {
    do_leave_order(&app.state, order, LeaveReason::Navigate).await
}

/// The archived events: label and request, oldest first.
fn events(app: &TestApp) -> Vec<(String, Value)> {
    app.fiscal_events()
        .iter()
        .map(|e| {
            let request = serde_json::from_str(e.event_data_json.as_deref().unwrap()).unwrap();
            (e.event_type.clone(), request)
        })
        .collect()
}

fn labels(app: &TestApp) -> Vec<String> {
    events(app).into_iter().map(|(label, _)| label).collect()
}

/// `(product id, quantity)` of the lines of a request.
fn lines(request: &Value) -> Vec<(String, f64)> {
    request["transaction"]["transactionLines"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| {
            let quantity = &l["mainProduct"]["quantity"];
            (
                l["mainProduct"]["productId"].as_str().unwrap().to_string(),
                quantity
                    .as_f64()
                    .or_else(|| quantity.as_str().and_then(|q| q.parse().ok()))
                    .unwrap(),
            )
        })
        .collect()
}

fn cost_center(order: i64, label: &str) -> Value {
    json!({ "id": label, "type": "OTHER", "reference": format!("O{order}") })
}

// ── Off by default ─────────────────────────────────────────────────

#[tokio::test]
async fn off_by_default_a_takeaway_cannot_be_paid_on_collection() {
    assert!(!pos_core::config::PosConfig::default().takeaway_pay_on_collection);
    let (app, _fdm) = app(false).await;
    assert!(
        !do_get_settings(&app.state)
            .unwrap()
            .takeaway_pay_on_collection
    );
    let order = takeaway(&app);
    add(&app, order, 1);
    assert_eq!(
        do_set_takeaway_pickup(&app.state, order, true, None).unwrap_err(),
        errors::TAKEAWAY_PICKUP_DISABLED
    );
    assert_eq!(leave(&app, order).await, Ok(SlipOutcome::NothingToPrint));
    assert!(app.fiscal_events().is_empty());
}

#[tokio::test]
async fn switched_on_a_takeaway_nobody_marked_still_ends_in_a_single_n() {
    let (app, _fdm) = app(true).await;
    assert!(
        do_get_settings(&app.state)
            .unwrap()
            .takeaway_pay_on_collection
    );
    let order = takeaway(&app);
    add(&app, order, 1);
    assert_eq!(leave(&app, order).await, Ok(SlipOutcome::NothingToPrint));
    assert_eq!(
        do_sign_table_order(&app.state, order).await,
        Err(errors::TAKEAWAY_NOT_REGISTERED.to_string())
    );
    let sale = do_checkout(&app.state, order, CheckoutPaymentMethod::Card)
        .await
        .unwrap();
    assert!(sale.success, "{:?}", sale.error);
    let events = events(&app);
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].0, "N");
    assert!(events[0].1.get("costCenter").is_none());
}

// ── P, corrections, N ──────────────────────────────────────────────

#[tokio::test]
async fn it_is_registered_like_a_table_and_every_event_has_the_same_cost_center() {
    let (app, _fdm) = app(true).await;
    let printer = PrinterSink::start().await;
    app.set_printer(&printer.addr);
    let order = takeaway(&app);
    let sake_line = add(&app, order, 1);
    do_set_takeaway_customer(
        &app.state,
        order,
        Some("Dupont".into()),
        Some("0470 12 34 56".into()),
    )
    .unwrap();
    on_collection(&app, order, Some("19:37"));
    assert_eq!(leave(&app, order).await, Ok(SlipOutcome::Printed));

    // The kitchen got it, with what it needs to hand it over.
    let slips: Vec<String> = printer
        .settle_slips(1)
        .await
        .iter()
        .map(|s| pos_print::render::render_plain_text(s.as_bytes()))
        .collect();
    assert_eq!(slips.len(), 1);
    for expected in ["A emporter", "E-61", "Dupont", "Retrait 19:37", "1 x Sake"] {
        assert!(slips[0].contains(expected), "{expected:?} in\n{}", slips[0]);
    }
    assert!(!slips[0].contains("0470"), "no phone on paper");

    // The customer calls again: one more product, the first one removed.
    add(&app, order, 2);
    do_remove_order_line(&app.state, sake_line).unwrap();
    leave(&app, order).await.unwrap();
    // Nothing changed: nothing more is signed.
    leave(&app, order).await.unwrap();

    let sale = do_checkout(&app.state, order, CheckoutPaymentMethod::Card)
        .await
        .unwrap();
    assert!(sale.success, "{:?}", sale.error);
    assert_eq!(app.order_status(order).as_deref(), Some("closed"));

    let events = events(&app);
    assert_eq!(labels(&app), ["P", "P", "N"]);
    for (label, request) in &events {
        assert_eq!(request["costCenter"], cost_center(order, "E-61"), "{label}");
        // The name, the phone and the time are local data.
        let text = request.to_string();
        for private in ["Dupont", "0470", "19:37"] {
            assert!(!text.contains(private), "{private} in {text}");
        }
    }
    let of = |id: &str, quantity: f64| (id.to_string(), quantity);
    assert_eq!(lines(&events[0].1), [of("1", 1.0)]);
    assert_eq!(lines(&events[1].1), [of("2", 1.0), of("1", -1.0)]);
    assert_eq!(
        lines(&events[2].1),
        [of("1", 1.0), of("2", 1.0), of("1", -1.0)],
        "the sale carries the whole journal"
    );
}

#[tokio::test]
async fn paid_before_it_was_sent_it_is_one_n_with_its_cost_center() {
    let (app, _fdm) = app(true).await;
    let order = takeaway(&app);
    add(&app, order, 1);
    on_collection(&app, order, None);
    assert!(
        do_checkout(&app.state, order, CheckoutPaymentMethod::Cash)
            .await
            .unwrap()
            .success
    );
    let events = events(&app);
    assert_eq!(labels(&app), ["N"]);
    assert_eq!(events[0].1["costCenter"], cost_center(order, "E-61"));
}

#[tokio::test]
async fn an_order_cancelled_after_the_kitchen_got_it_ends_in_an_n_of_zero() {
    let (app, _fdm) = app(true).await;
    let order = takeaway(&app);
    let line = add(&app, order, 1);
    on_collection(&app, order, None);
    leave(&app, order).await.unwrap();
    do_remove_order_line(&app.state, line).unwrap();
    leave(&app, order).await.unwrap();

    // Emptied, it stays on the list until it is closed.
    let open = do_list_open_takeaways(&app.state).unwrap();
    assert_eq!((open.len(), open[0].line_count), (1, 0));
    assert_eq!(app.order_status(order).as_deref(), Some("open"));

    // As both screens do: nothing to pay, no payment part.
    let closed = do_checkout_split(&app.state, order, &[], None)
        .await
        .unwrap();
    assert!(closed.success, "{:?}", closed.error);
    assert_eq!(labels(&app), ["P", "P", "N"]);
    let sale = &events(&app)[2].1;
    assert_eq!(sale["costCenter"], cost_center(order, "E-61"));
    assert_eq!(
        lines(sale),
        [("1".to_string(), 1.0), ("1".to_string(), -1.0)]
    );
    assert!(do_list_open_takeaways(&app.state).unwrap().is_empty());
}

#[tokio::test]
async fn emptied_before_anything_was_signed_its_entries_are_still_registered() {
    let (app, _fdm) = app(true).await;
    let order = takeaway(&app);
    let line = add(&app, order, 1);
    on_collection(&app, order, None);
    do_remove_order_line(&app.state, line).unwrap();
    leave(&app, order).await.unwrap();
    assert_eq!(app.order_status(order).as_deref(), Some("open"));
    assert_eq!(labels(&app), ["P"]);
}

#[tokio::test]
async fn left_with_nothing_ever_on_it_is_voided() {
    let (app, _fdm) = app(true).await;
    let order = takeaway(&app);
    on_collection(&app, order, None);
    leave(&app, order).await.unwrap();
    assert_eq!(app.order_status(order).as_deref(), Some("voided"));
    assert!(app.fiscal_events().is_empty());
}

// ── The FDM ────────────────────────────────────────────────────────

#[tokio::test]
async fn a_lost_answer_signs_nothing_twice_and_prints_one_slip() {
    let (app, fdm) = app(true).await;
    let printer = PrinterSink::start().await;
    app.set_printer(&printer.addr);
    let order = takeaway(&app);
    add(&app, order, 1);
    on_collection(&app, order, None);
    // Every answer is lost: the order waits, nothing goes to the kitchen.
    fdm.rule(|_, _| Fate::LoseAnswer);
    assert!(leave(&app, order).await.is_err());
    assert!(app.fiscal_events().is_empty());
    assert!(app.open_pending().is_some());
    // While the answer is awaited, the order stays what it is.
    assert_eq!(
        do_set_takeaway_pickup(&app.state, order, false, None).unwrap_err(),
        errors::ORDER_SIGN_PENDING
    );

    // The FDM answers again: the same request, one event, one slip.
    fdm.rule(|_, _| Fate::Answer);
    assert_eq!(leave(&app, order).await, Ok(SlipOutcome::Printed));
    assert_eq!(labels(&app), ["P"]);
    assert!(app.open_pending().is_none());
    let slips = printer.settle_slips(1).await;
    assert_eq!(slips.len(), 1);
    assert!(slips[0].contains("E-61"));

    assert!(
        do_checkout(&app.state, order, CheckoutPaymentMethod::Card)
            .await
            .unwrap()
            .success
    );
    assert_eq!(labels(&app), ["P", "N"]);
}

// ── The rules of the switch and of the list ────────────────────────

#[tokio::test]
async fn it_can_go_back_to_a_direct_sale_only_before_it_is_registered() {
    let (app, _fdm) = app(true).await;
    let order = takeaway(&app);
    add(&app, order, 1);
    on_collection(&app, order, Some("19:00"));
    let back = do_set_takeaway_pickup(&app.state, order, false, Some("19:00".into())).unwrap();
    assert_eq!((back.pay_on_collection, back.pickup_time), (false, None));

    on_collection(&app, order, Some("19:00"));
    leave(&app, order).await.unwrap();
    assert_eq!(
        do_set_takeaway_pickup(&app.state, order, false, None).unwrap_err(),
        errors::TAKEAWAY_PICKUP_REGISTERED
    );
    // The time can still change, also once the option is switched off, and
    // the order still ends well.
    app.state.config.lock().unwrap().takeaway_pay_on_collection = false;
    let later = do_set_takeaway_pickup(&app.state, order, true, Some("9:30".into())).unwrap();
    assert_eq!(later.pickup_time.as_deref(), Some("09:30"));
    assert!(
        do_checkout(&app.state, order, CheckoutPaymentMethod::Card)
            .await
            .unwrap()
            .success
    );
    assert_eq!(events(&app)[1].1["costCenter"], cost_center(order, "E-61"));
    assert_eq!(
        do_set_takeaway_pickup(&app.state, order, true, None).unwrap_err(),
        errors::ORDER_NOT_OPEN
    );
}

#[tokio::test]
async fn any_staff_member_sets_it_on_a_takeaway_only_and_no_pre_bill_is_signed() {
    let (app, _fdm) = app(true).await;
    let order = takeaway(&app);
    add(&app, order, 1);
    let table = do_create_order(
        &app.state,
        CreateOrderInput {
            order_type: OrderType::DineIn,
            table_number: Some(4),
            user_insz: MANAGER.into(),
        },
    )
    .unwrap()
    .id;
    assert_eq!(
        do_set_takeaway_pickup(&app.state, table, true, None).unwrap_err(),
        errors::TAKEAWAY_CUSTOMER_NOT_TAKEAWAY
    );
    assert_eq!(
        do_set_takeaway_pickup(&app.state, order, true, Some("soon".into())).unwrap_err(),
        errors::TAKEAWAY_PICKUP_TIME_INVALID
    );
    app.login_as(WAITER, UserRole::Waiter);
    on_collection(&app, order, None);
    app.login_as(MANAGER, UserRole::Admin);
    assert_eq!(
        do_sign_pre_bill(&app.state, order).await.unwrap_err(),
        errors::TAKEAWAY_NOT_REGISTERED
    );
    assert!(app.fiscal_events().is_empty(), "nothing signed on the way");
}

#[tokio::test]
async fn the_orders_to_collect_come_first_by_time() {
    let (app, _fdm) = app(true).await;
    let orders: Vec<i64> = (0..4).map(|_| takeaway(&app)).collect();
    for order in &orders {
        add(&app, *order, 1);
    }
    on_collection(&app, orders[1], None);
    on_collection(&app, orders[2], Some("20:00"));
    on_collection(&app, orders[3], Some("18:30"));
    let open = do_list_open_takeaways(&app.state).unwrap();
    let ids: Vec<i64> = open.iter().map(|t| t.order_id).collect();
    assert_eq!(ids, [orders[3], orders[2], orders[1], orders[0]]);
    assert_eq!(open[0].pickup_time.as_deref(), Some("18:30"));
    assert!(open[2].pay_on_collection && !open[3].pay_on_collection);
    let tag = do_get_takeaway_tag(&app.state, orders[0]).unwrap().unwrap();
    assert_eq!((tag.pay_on_collection, tag.pickup_time), (false, None));
}
