//! Lines tapped on the till's screen while a sale or a provisional bill of
//! the same order is being built. Adding a line does not take the signing
//! lock: whatever the moment, what an event marks as sent is in it, and what
//! was served is billed.

#![expect(
    clippy::unwrap_used,
    reason = "test code: a failed setup is the test's failure"
)]

use std::time::Duration;

use pos_engine_testkit as common;

use common::*;
use serde_json::Value;

use pos_core::order::OrderType;
use pos_core::user::UserRole;
use pos_engine::commands::checkout::{CheckoutPaymentMethod, do_checkout};
use pos_engine::commands::order::{
    AddOrderLineInput, CreateOrderInput, do_add_order_line, do_create_order,
};
use pos_engine::commands::tables::{do_sign_pre_bill, do_sign_table_order};

const OPERATOR: &str = "12345678958";
const ROUNDS: u64 = 250;

async fn till(fdm: &LossyFdm) -> TestApp {
    let app = TestApp::new().await;
    app.use_lossy_fdm(fdm);
    app.login_as(OPERATOR, UserRole::Admin);
    app.state
        .db
        .lock()
        .unwrap()
        .execute_batch(
            "INSERT INTO categories (id, sort_order, active) VALUES (1, 0, 1);
             INSERT INTO menu_items (id, category_id, price_cents, vat_code, kitchen_printer, sort_order, active)
             VALUES (1, 1, 650, 'B', 1, 0, 1);
             INSERT INTO translations (entity_type, entity_id, field, lang, value)
             VALUES ('menu_item', 1, 'name', 'fr', 'Maki');",
        )
        .unwrap();
    app
}

fn add(app: &TestApp, order_id: i64) -> Result<i64, String> {
    do_add_order_line(
        &app.state,
        AddOrderLineInput {
            order_id,
            menu_item_id: 1,
            quantity: 1,
            modifiers_json: None,
            unit_price_cents: None,
        },
    )
    .map(|line| line.id)
}

fn table_with_a_line(app: &TestApp) -> i64 {
    let order = do_create_order(
        &app.state,
        CreateOrderInput {
            order_type: OrderType::DineIn,
            table_number: Some(5),
            user_insz: OPERATOR.into(),
        },
    )
    .unwrap();
    add(app, order.id).unwrap();
    order.id
}

/// Three taps, landing anywhere in the building of the event, which takes a
/// few hundred microseconds. Refused once the order is being signed or is
/// closed: then nothing was served either.
fn tap(app: &TestApp, order_id: i64, round: u64) {
    std::thread::sleep(Duration::from_micros(round * 37 % 1400));
    for _ in 0..3 {
        let _ = add(app, order_id);
        std::thread::sleep(Duration::from_micros(120));
    }
}

async fn sell(app: &TestApp, order_id: i64) {
    let sold = do_checkout(&app.state, order_id, CheckoutPaymentMethod::Cash)
        .await
        .unwrap();
    assert!(sold.success, "{:?}", sold.error);
}

fn units(request: &str) -> i64 {
    let request: Value = serde_json::from_str(request).unwrap();
    let lines = request["transaction"]["transactionLines"]
        .as_array()
        .unwrap();
    lines
        .iter()
        .map(|l| {
            let quantity = l["mainProduct"]["quantity"].as_f64().unwrap();
            format!("{quantity:.0}").parse::<i64>().unwrap()
        })
        .sum()
}

fn assert_all_billed(app: &TestApp) {
    let served: i64 = app
        .state
        .db
        .lock()
        .unwrap()
        .query_row("SELECT SUM(quantity) FROM order_entries", [], |r| r.get(0))
        .unwrap();
    let billed: i64 = app
        .fiscal_events()
        .iter()
        .filter(|e| e.event_type == "N")
        .map(|e| units(e.event_data_json.as_deref().unwrap()))
        .sum();
    assert_eq!(served - billed, 0, "units served and never billed");
}

#[test]
fn a_line_added_during_a_sale_is_billed_or_refused() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let fdm = runtime.block_on(LossyFdm::start());
    let app = runtime.block_on(till(&fdm));
    for round in 0..ROUNDS {
        let order = table_with_a_line(&app);
        std::thread::scope(|s| {
            s.spawn(|| tap(&app, order, round));
            runtime.block_on(sell(&app, order));
        });
    }
    assert_all_billed(&app);
}

/// The bill shows only what an event P registered before it, and a P marks
/// nothing it does not carry.
#[test]
fn a_provisional_bill_never_shows_an_unregistered_line() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let fdm = runtime.block_on(LossyFdm::start());
    let app = runtime.block_on(till(&fdm));
    for round in 0..ROUNDS {
        let order = table_with_a_line(&app);
        std::thread::scope(|s| {
            s.spawn(|| tap(&app, order, round));
            runtime
                .block_on(do_sign_pre_bill(&app.state, order))
                .unwrap();
        });
        runtime
            .block_on(do_sign_table_order(&app.state, order))
            .unwrap();
        runtime.block_on(sell(&app, order));
    }
    let wrong = {
        let db = app.state.db.lock().unwrap();
        let mut events = db
            .prepare(
                "SELECT e.event_data_json,
                        (SELECT SUM(quantity) FROM order_entries WHERE sent_event_id = e.id),
                        (SELECT SUM(quantity) FROM order_entries
                         WHERE order_id = e.order_id AND sent_event_id < e.id)
                 FROM fiscal_events e WHERE e.event_type = 'P'",
            )
            .unwrap();
        let rows = events
            .query_map([], |r| {
                let marked: Option<i64> = r.get(1)?;
                let registered: Option<i64> = r.get(2)?;
                Ok((r.get::<_, String>(0)?, marked.or(registered)))
            })
            .unwrap();
        rows.map(Result::unwrap)
            .filter(|(request, journal)| Some(units(request)) != *journal)
            .count()
    };
    assert_eq!(wrong, 0, "bills or orders that differ from the journal");
    assert_all_billed(&app);
}
