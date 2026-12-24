//! The waiter handhelds change nothing of what the till signs: the requests
//! of a clock-in, a table order (P), a provisional bill and two sales (N),
//! made at the till, are compared byte for byte with the recording in
//! `handheld_golden/`, taken before the handheld code existed. The same file
//! serves every build: with the feature `handheld` and without it.
//!
//! Recorded per event: the body sent to the FDM, the request as archived and
//! the context stored with the sign request. Only what changes at each run is
//! replaced: the clock and the random booking period.
//!
//! `HANDHELD_GOLDEN=write` records the file again (never needed unless the
//! till itself changes what it signs).

#![expect(
    clippy::unwrap_used,
    reason = "test code: a failed setup is the test's failure"
)]

use std::fmt::Write as _;

use pos_engine_testkit as common;

use common::*;
use pos_core::order::OrderType;
use pos_core::user::UserRole;
use pos_engine::commands::checkout::{CheckoutPaymentMethod, do_checkout};
use pos_engine::commands::modifiers::{AddWithModifiersInput, do_add_order_line_with_modifiers};
use pos_engine::commands::order::{
    AddOrderLineInput, CreateOrderInput, do_add_order_line, do_create_order, do_remove_order_line,
    do_set_line_note,
};
use pos_engine::commands::social::do_work_in;
use pos_engine::commands::tables::{do_sign_pre_bill, do_sign_table_order};
use serde_json::Value;

const CASHIER: &str = "12345678958";
const GOLDEN: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/handheld_golden/till_requests.txt"
);

fn seed(app: &TestApp) {
    app.login_as(CASHIER, UserRole::Cashier);
    app.state
        .db
        .lock()
        .unwrap()
        .execute_batch(
            "INSERT INTO categories (id, sort_order, active) VALUES (1, 0, 1), (2, 1, 1);
             INSERT INTO menu_items (id, category_id, price_cents, vat_code, kitchen_printer, sort_order, active) VALUES
                (1, 1, 650, 'A', 1, 0, 1),
                (2, 2, 1202, 'B', 1, 1, 1),
                (3, 2, 900, 'B', 1, 2, 1);
             INSERT INTO modifier_groups (id, menu_item_id, min_select, max_select, sort_order, active)
                VALUES (1, 3, 1, 2, 0, 1);
             INSERT INTO modifiers (id, group_id, price_cents, sort_order, active)
                VALUES (1, 1, 0, 0, 1), (2, 1, 150, 1, 1);
             INSERT INTO translations (entity_type, entity_id, field, lang, value) VALUES
                ('category', 1, 'name', 'fr', 'Boissons'),
                ('category', 2, 'name', 'fr', 'Entrées'),
                ('menu_item', 1, 'name', 'fr', 'Saké'),
                ('menu_item', 2, 'name', 'fr', 'Maki saumon'),
                ('menu_item', 3, 'name', 'fr', 'Ramen'),
                ('modifier_group', 1, 'name', 'fr', 'Piquant'),
                ('modifier', 1, 'name', 'fr', 'Doux'),
                ('modifier', 2, 'name', 'fr', 'Œuf');",
        )
        .unwrap();
}

fn table_order(app: &TestApp, table: i32) -> i64 {
    do_create_order(
        &app.state,
        CreateOrderInput {
            order_type: OrderType::DineIn,
            table_number: Some(table),
            user_insz: CASHIER.into(),
        },
    )
    .unwrap()
    .id
}

fn add(app: &TestApp, order: i64, item: i64, quantity: i32) -> i64 {
    do_add_order_line(
        &app.state,
        AddOrderLineInput {
            order_id: order,
            menu_item_id: item,
            quantity,
            modifiers_json: None,
            unit_price_cents: None,
        },
    )
    .unwrap()
    .id
}

/// The values of a request that are never twice the same, longest first.
fn volatile(request: &Value) -> Vec<(String, &'static str)> {
    let mut found = Vec::new();
    for (key, mark) in [
        ("posDateTime", "<pos-date-time>"),
        ("bookingPeriodId", "<booking-period>"),
        ("bookingDate", "<booking-date>"),
    ] {
        if let Some(value) = request.get(key).and_then(Value::as_str) {
            found.push((format!("\"{value}\""), mark));
        }
    }
    found
}

/// `raw` with the volatile values of `request` replaced, nothing else
/// touched: the order of the fields and the numbers stay as they were sent.
fn normalised(raw: &str, request: &Value) -> String {
    let mut text = raw.to_string();
    for (value, mark) in volatile(request) {
        text = text.replace(&value, &format!("\"{mark}\""));
    }
    text
}

fn recording(app: &TestApp, fdm: &LossyFdm) -> String {
    let mut out = String::new();
    for sent in fdm.sent().iter().filter(|s| s.op != "other") {
        let request = &sent.variables()["data"];
        assert!(request["posDateTime"].is_string(), "{}", sent.body);
        writeln!(out, "sent {}\n{}", sent.op, normalised(&sent.body, request)).unwrap();
    }
    for event in app.fiscal_events() {
        let raw = event.event_data_json.unwrap();
        let request: Value = serde_json::from_str(&raw).unwrap();
        writeln!(
            out,
            "archived {} {}\n{}",
            event.event_type,
            event.sequence_number,
            normalised(&raw, &request)
        )
        .unwrap();
    }
    let db = app.state.db.lock().unwrap();
    let mut stmt = db
        .prepare("SELECT kind, subject, context_json FROM pending_signs ORDER BY id")
        .unwrap();
    let rows = stmt
        .query_map([], |r| {
            Ok(format!(
                "context {} {}\n{}\n",
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?
            ))
        })
        .unwrap();
    for row in rows {
        let row = row.unwrap();
        // The only clock of a context: when a line was added.
        assert!(!row.contains("created_at"), "a clock to normalise: {row}");
        out.push_str(&row);
    }
    out
}

#[tokio::test]
async fn the_till_signs_the_recorded_bytes() {
    let fdm = LossyFdm::start().await;
    let app = TestApp::new().await;
    app.use_lossy_fdm(&fdm);
    seed(&app);

    // S: the clock-in.
    let work_in = do_work_in(&app.state, CASHIER.into()).await.unwrap();
    assert!(work_in.success, "{:?}", work_in.error);

    // P: an order with options, a note and a correction.
    let table = table_order(&app, 5);
    let sake_line = add(&app, table, 1, 2);
    add(&app, table, 2, 1);
    do_set_line_note(&app.state, sake_line, Some("Sans glaçons".into()))
        .await
        .unwrap();
    do_add_order_line_with_modifiers(
        &app.state,
        &AddWithModifiersInput {
            order_id: table,
            menu_item_id: 3,
            quantity: 1,
            modifier_ids: vec![1, 2],
        },
    )
    .unwrap();
    do_sign_table_order(&app.state, table).await.unwrap();
    do_remove_order_line(&app.state, sake_line).unwrap();
    add(&app, table, 1, 1);

    // P then the provisional bill, then the sale by card.
    do_sign_pre_bill(&app.state, table).await.unwrap();
    let sale = do_checkout(&app.state, table, CheckoutPaymentMethod::Card)
        .await
        .unwrap();
    assert!(sale.success, "{:?}", sale.error);

    // A second table sold at once, cash with its rounding.
    let direct = table_order(&app, 6);
    add(&app, direct, 2, 1);
    let sale = do_checkout(&app.state, direct, CheckoutPaymentMethod::Cash)
        .await
        .unwrap();
    assert!(sale.success, "{:?}", sale.error);

    let ops: Vec<String> = fdm
        .sent()
        .into_iter()
        .map(|s| s.op)
        .filter(|op| op != "other")
        .collect();
    assert_eq!(
        ops,
        [
            "signWorkIn",
            "signOrder",
            "signOrder",
            "signPreBill",
            "signSale",
            "signSale"
        ]
    );

    let recorded = recording(&app, &fdm);
    if std::env::var("HANDHELD_GOLDEN").is_ok_and(|v| v == "write") {
        std::fs::write(GOLDEN, &recorded).unwrap();
    }
    let golden = std::fs::read_to_string(GOLDEN).unwrap();
    for (at, (now, then)) in recorded.lines().zip(golden.lines()).enumerate() {
        assert_eq!(now, then, "line {} of the recording", at + 1);
    }
    assert_eq!(recorded, golden);
}
