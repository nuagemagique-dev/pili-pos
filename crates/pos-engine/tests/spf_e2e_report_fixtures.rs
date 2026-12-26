//! SPF Reports v1.3, replayed end to end through the real commands.
//!
//! The scenario's service day (`InputReport` T1–T8) is played on the
//! manual's catalogue exactly as an operator would: a table order, its
//! sale and refund, a takeaway paid by card, a second table ordered in
//! two rounds (one with the free-price dish of the day), its pre-bill
//! and its sale. Each event is signed by a mock FDM replaying the
//! scenario's own response. The X, user X and Z reports pili-pos then
//! builds from its archive are compared with the published M180, M182
//! and M184 reports (M181 and M183 carry the same totals).
//!
//! Compared exactly: event counts and amounts, departments (id and
//! amount), VAT (rate, taxable, VAT, total), payments (type and every
//! amount), negative quantities, drawer openings, per-user totals,
//! payments and presence. Intended differences:
//! - P tickets: 4 events, 250 € (T1, T5, T6, T7) where the published
//!   report counts 3 (198 €); the spec counts every event of the label
//!   (§2.2.2 `ticketCount`). See `pos-fiscal/tests/report_totals_fixtures.rs`.
//! - Payment id and name are pili-pos's own; card payments are
//!   `CARD_DEBIT` (the operator does not tell debit from credit cards),
//!   `CARD_CREDIT` in the scenario.
//! - Department names are the catalogue's French names.
//! - T4: the takeaway Coca Cola carries VAT label C, as the
//!   certification manual's product table says; the scenario (2024)
//!   uses A. The mock FDM replays the scenario's VAT, so the reports
//!   still compare with the published ones.
//! - posDevices / fdmDevices are this single terminal and the mock FDM.

#![expect(
    clippy::unwrap_used,
    reason = "test code: a failed setup is the test's failure"
)]

use pos_engine_testkit as common;

use common::*;
use serde_json::{Value, json};

use pos_core::order::OrderType;
use pos_engine::commands::checkout::{CheckoutPaymentMethod, do_checkout};
use pos_engine::commands::order::{
    AddOrderLineInput, do_add_order_line, do_update_order_line_quantity,
};
use pos_engine::commands::refund::{RefundItem, do_refund_checkout};
use pos_engine::commands::report::{
    do_generate_user_x_report, do_generate_x_report, do_generate_z_report,
};
use pos_engine::commands::tables::{do_sign_pre_bill, do_sign_table_order};

const U1: &str = "75061189702";
const U2: &str = "84022899837";

fn read_json(dir: &str, suffix: &str) -> Value {
    let dir = reports_root().join(dir);
    let path = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .find(|p| p.to_string_lossy().ends_with(suffix))
        .unwrap_or_else(|| panic!("no *{suffix} in {}", dir.display()));
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

/// Mount the scenario's response for input ticket `t` (T1–T8).
async fn fdm_signs(app: &TestApp, t: &str) {
    mock_response(
        app,
        read_json(&format!("InputReport/{t}"), "_Response.json"),
    )
    .await;
}

async fn fdm_signs_report(app: &TestApp, uc_dir: &str) {
    mock_response(app, read_json(uc_dir, "_Response.json")).await;
}

async fn scenario_app() -> TestApp {
    let app = TestApp::new().await;
    let conn = app.state.db.lock().unwrap();
    pos_engine::install::apply_seed(&conn, include_str!("../../../src-tauri/seed_spf_test.sql"))
        .expect("seed");
    for (insz, name) in [(U1, "Operateur 1"), (U2, "Operateur 2")] {
        conn.execute(
            "INSERT OR IGNORE INTO users (insz, name, role) VALUES (?1, ?2, 'cashier')",
            rusqlite::params![insz, name],
        )
        .unwrap();
    }
    drop(conn);
    app
}

/// `user` logs in (a manager: the scenario's users also refund and
/// run the reports) and opens an order.
fn open_order(app: &TestApp, user: &str, order_type: OrderType, table: Option<i32>) -> i64 {
    app.login_as(user, pos_core::user::UserRole::Admin);
    let conn = app.state.db.lock().unwrap();
    pos_db::queries::orders::create_order(&conn, order_type, table, user)
        .unwrap()
        .id
}

fn add(app: &TestApp, order_id: i64, menu_item_id: i64, quantity: i32, price: Option<i64>) {
    do_add_order_line(
        &app.state,
        AddOrderLineInput {
            order_id,
            menu_item_id,
            quantity,
            modifiers_json: None,
            unit_price_cents: price,
        },
    )
    .expect("add order line");
}

fn last_event_id(app: &TestApp) -> i64 {
    app.fiscal_events().last().unwrap().id
}

/// T1–T8, played through the commands the UI calls.
async fn play_service_day(app: &TestApp) {
    // T1 - table 1: 2 Dry Martini + 1 Burger, registered when the
    // waiter leaves the table (P).
    let table_1 = open_order(app, U1, OrderType::DineIn, Some(1));
    add(app, table_1, 10006, 2, None);
    add(app, table_1, 22001, 1, None);
    fdm_signs(app, "T1").await;
    do_sign_table_order(&app.state, table_1).await.unwrap();

    // T2 - table 1 pays cash (N).
    fdm_signs(app, "T2").await;
    let sale = do_checkout(&app.state, table_1, CheckoutPaymentMethod::Cash)
        .await
        .unwrap();
    assert!(sale.success, "T2: {:?}", sale.error);
    let t2 = last_event_id(app);

    // T3 - the whole T2 sale is refunded (N, REFUND).
    fdm_signs(app, "T3").await;
    let refund = do_refund_checkout(
        &app.state,
        t2,
        vec![
            RefundItem {
                line_id: None,
                menu_item_id: 10006,
                quantity: 2,
            },
            RefundItem {
                line_id: None,
                menu_item_id: 22001,
                quantity: 1,
            },
        ],
        U1.to_string(),
    )
    .await
    .unwrap();
    assert!(refund.success, "T3: {:?}", refund.error);

    // T4 - a Coca Cola to take away, paid by card (N).
    let takeaway = open_order(app, U2, OrderType::Takeaway, None);
    add(app, takeaway, 12009, 1, None);
    fdm_signs(app, "T4").await;
    let sale = do_checkout(&app.state, takeaway, CheckoutPaymentMethod::Card)
        .await
        .unwrap();
    assert!(sale.success, "T4: {:?}", sale.error);

    // T5 - table 10, first round: 2 Dry Martini (P).
    let table_10 = open_order(app, U2, OrderType::DineIn, Some(10));
    add(app, table_10, 10006, 2, None);
    fdm_signs(app, "T5").await;
    do_sign_table_order(&app.state, table_10).await.unwrap();

    // T6 - second round: 2 dishes of the day at 20 € (free price) and a
    // Bourgogne (P). Only the new entries are sent.
    add(app, table_10, 22010, 2, Some(2000));
    add(app, table_10, 15001, 1, None);
    fdm_signs(app, "T6").await;
    do_sign_table_order(&app.state, table_10).await.unwrap();

    // T7 - the pre-bill (P): nothing left to register first.
    fdm_signs(app, "T7").await;
    do_sign_pre_bill(&app.state, table_10).await.unwrap();

    // T8 - table 10 pays cash (N).
    fdm_signs(app, "T8").await;
    let sale = do_checkout(&app.state, table_10, CheckoutPaymentMethod::Cash)
        .await
        .unwrap();
    assert!(sale.success, "T8: {:?}", sale.error);

    let labels: Vec<_> = app
        .fiscal_events()
        .iter()
        .map(|e| e.event_type.clone())
        .collect();
    assert_eq!(labels, ["P", "N", "N", "N", "P", "P", "P", "N"]);
    // The reports are run by U1.
    app.login_as(U1, pos_core::user::UserRole::Admin);
}

fn archived_request(app: &TestApp, index_from_end: usize) -> Value {
    let events = app.fiscal_events();
    let e = &events[events.len() - 1 - index_from_end];
    serde_json::from_str(e.event_data_json.as_deref().unwrap()).unwrap()
}

/// Amounts equal to the cent.
fn assert_amount(what: &str, ours: &Value, fixture: &Value) {
    let (a, b) = (ours.as_f64(), fixture.as_f64());
    assert!(
        matches!((a, b), (Some(a), Some(b)) if (a - b).abs() < 0.005),
        "{what}: pili-pos {ours} vs fixture {fixture}"
    );
}

fn assert_payments(what: &str, ours: &Value, fixture: &Value) {
    let (ours, fixture) = (ours.as_array().unwrap(), fixture.as_array().unwrap());
    assert_eq!(ours.len(), fixture.len(), "{what}: payment methods");
    for (i, (o, f)) in ours.iter().zip(fixture).enumerate() {
        let expected_type = match f["type"].as_str().unwrap() {
            "CARD_CREDIT" => "CARD_DEBIT",
            other => other,
        };
        assert_eq!(o["type"], expected_type, "{what}[{i}].type");
        assert!(!o["id"].as_str().unwrap().is_empty(), "{what}[{i}].id");
        assert!(!o["name"].as_str().unwrap().is_empty(), "{what}[{i}].name");
        let (oa, fa) = (
            o["amount"].as_array().unwrap(),
            f["amount"].as_array().unwrap(),
        );
        assert_eq!(oa.len(), fa.len(), "{what}[{i}].amount");
        for (j, (x, y)) in oa.iter().zip(fa).enumerate() {
            assert_eq!(x["type"], y["type"], "{what}[{i}].amount[{j}].type");
            for k in [
                "normalAmount",
                "negativeCorrections",
                "positiveCorrections",
                "totalAmount",
            ] {
                assert_amount(&format!("{what}[{i}].amount[{j}].{k}"), &x[k], &y[k]);
            }
            assert_eq!(
                x["correctionsCount"], y["correctionsCount"],
                "{what}[{i}].amount[{j}].correctionsCount"
            );
        }
    }
}

fn assert_turnover(ours: &Value, fixture: &Value) {
    // Transactions, with the P count of the spec (see module comment).
    let expected_transactions = json!([
        fixture["transactions"][0],
        { "eventLabel": "P", "ticketCount": 4, "amount": 250 },
    ]);
    assert_eq!(fixture["transactions"][1]["ticketCount"], 3);
    let (o, f) = (
        ours["transactions"].as_array().unwrap(),
        expected_transactions.as_array().unwrap(),
    );
    assert_eq!(o.len(), f.len(), "transactions");
    for (x, y) in o.iter().zip(f) {
        assert_eq!(x["eventLabel"], y["eventLabel"]);
        assert_eq!(x["ticketCount"], y["ticketCount"], "{}", y["eventLabel"]);
        assert_amount(
            &format!("transactions.{}", y["eventLabel"]),
            &x["amount"],
            &y["amount"],
        );
    }

    let (o, f) = (
        ours["departments"].as_array().unwrap(),
        fixture["departments"].as_array().unwrap(),
    );
    assert_eq!(o.len(), f.len(), "departments");
    for (x, y) in o.iter().zip(f) {
        assert_eq!(x["departmentId"], y["departmentId"]);
        assert_ne!(x["departmentName"].as_str().unwrap().len(), 0);
        assert_amount(
            &format!("departments.{}", y["departmentId"]),
            &x["amount"],
            &y["amount"],
        );
    }

    let (o, f) = (
        ours["vats"].as_array().unwrap(),
        fixture["vats"].as_array().unwrap(),
    );
    assert_eq!(o.len(), f.len(), "vats");
    for (x, y) in o.iter().zip(f) {
        assert_eq!(x["label"], y["label"]);
        for k in ["rate", "taxableAmount", "vatAmount", "totalAmount"] {
            assert_amount(&format!("vats.{}.{k}", y["label"]), &x[k], &y[k]);
        }
    }

    assert_payments("payments", &ours["payments"], &fixture["payments"]);
    assert_eq!(ours["drawersOpenCount"], fixture["drawersOpenCount"]);

    let (o, f) = (
        ours["negQuantities"].as_array().unwrap(),
        fixture["negQuantities"].as_array().unwrap(),
    );
    assert_eq!(o.len(), f.len(), "negQuantities");
    for (x, y) in o.iter().zip(f) {
        assert_eq!(x["negQuantityReason"], y["negQuantityReason"]);
        assert_eq!(x["negQuantityCount"], y["negQuantityCount"]);
        assert_eq!(x["ticketCount"], y["ticketCount"]);
        assert_amount("negQuantities.amount", &x["amount"], &y["amount"]);
    }
    assert_eq!(ours["priceChanges"], json!([]));
}

fn assert_users(ours: &Value, fixture: &Value) {
    let (o, f) = (ours.as_array().unwrap(), fixture.as_array().unwrap());
    assert_eq!(o.len(), f.len(), "users");
    for (x, y) in o.iter().zip(f) {
        let id = y["employeeId"].as_str().unwrap();
        assert_eq!(x["employeeId"], y["employeeId"]);
        assert_amount(
            &format!("users.{id}.totalAmount"),
            &x["totalAmount"],
            &y["totalAmount"],
        );
        for k in ["firstPosDateTime", "lastPosDateTime"] {
            assert!(
                chrono::DateTime::parse_from_rfc3339(x[k].as_str().unwrap()).is_ok(),
                "users.{id}.{k}"
            );
        }
        assert_eq!(
            x["socialEvents"], y["socialEvents"],
            "users.{id}.socialEvents"
        );
        assert_payments(
            &format!("users.{id}.payments"),
            &x["payments"],
            &y["payments"],
        );
    }
}

fn assert_report_identity(report: &Value, label: &str) {
    assert!(
        report["posDevices"]
            .as_array()
            .is_some_and(|d| d.len() == 1),
        "{label}: posDevices"
    );
    let fdm = &report["fdmDevices"][0];
    assert!(
        fdm["fdmId"].as_str().is_some_and(|s| !s.is_empty()),
        "{label}: fdmId"
    );
    assert!(
        fdm["firstTotalCounter"].as_i64() <= fdm["lastTotalCounter"].as_i64(),
        "{label}: fdm counters"
    );
    assert!(
        report["bookingPeriodId"].as_str().is_some(),
        "{label}: bookingPeriodId"
    );
}

// ── The eight input tickets, one by one ────────────────────────────

/// The request pili-pos built for input ticket `t` (1 to 8) against
/// the scenario's own request, business fields only
/// (`common::compare`). `allowed` lists the paths that differ on
/// purpose, with the reason; any other difference fails, and so does a
/// listed one that no longer occurs.
async fn assert_input_ticket(t: usize, allowed: &[(&str, &str)]) {
    let app = scenario_app().await;
    Box::pin(play_service_day(&app)).await;
    let ours = archived_request(&app, 8 - t);
    let fixture = read_json(&format!("InputReport/T{t}"), "_GQL-Variables.json")["data"].clone();
    assert_eq!(
        ours["employeeId"], fixture["employeeId"],
        "T{t}: the scenario's operator"
    );
    check_own_names(&format!("T{t}"), &ours);
    let mut found = Vec::new();
    diff(
        "",
        &business_view(&ours),
        &business_view(&fixture),
        &mut found,
    );
    let unexpected: Vec<_> = found
        .iter()
        .filter(|(p, _, _)| !allowed.iter().any(|(a, _)| a == p))
        .collect();
    assert!(unexpected.is_empty(), "T{t}: {unexpected:#?}");
    let stale: Vec<_> = allowed
        .iter()
        .filter(|(a, _)| !found.iter().any(|(p, _, _)| p == a))
        .collect();
    assert!(
        stale.is_empty(),
        "T{t}: deviations no longer occur: {stale:?}"
    );
}

#[tokio::test]
async fn t1_table_1_order() {
    assert_input_ticket(1, &[]).await;
}

#[tokio::test]
async fn t2_table_1_paid_cash() {
    assert_input_ticket(2, &[]).await;
}

#[tokio::test]
async fn t3_the_t2_sale_refunded() {
    assert_input_ticket(3, &[]).await;
}

#[tokio::test]
async fn t4_takeaway_paid_by_card() {
    assert_input_ticket(
        4,
        &[
            (
                "financials[0].type",
                "the operator does not tell debit from credit cards: CARD_DEBIT",
            ),
            (
                "transaction.transactionLines[0].vats[0].label",
                "the manual's product table labels a Coca Cola to take away C, the scenario A",
            ),
        ],
    )
    .await;
}

#[tokio::test]
async fn t5_table_10_first_round() {
    assert_input_ticket(5, &[]).await;
}

#[tokio::test]
async fn t6_table_10_second_round_with_a_free_price() {
    assert_input_ticket(6, &[]).await;
}

#[tokio::test]
async fn t7_table_10_pre_bill() {
    assert_input_ticket(7, &[]).await;
}

#[tokio::test]
async fn t8_table_10_paid_cash() {
    assert_input_ticket(8, &[]).await;
}

#[tokio::test]
// covers: FAQ_Q502
async fn m180_turnover_x_of_the_scenario_day() {
    let app = scenario_app().await;
    Box::pin(play_service_day(&app)).await;

    fdm_signs_report(&app, "M180_signReportTurnoverX").await;
    let result = do_generate_x_report(&app.state, U1.to_string())
        .await
        .unwrap();
    assert!(result.success, "{:?}", result.error);

    let ours = archived_request(&app, 0);
    let fixture = read_json("M180_signReportTurnoverX", "GQL-Variables.json");
    assert_turnover(&ours["turnover"], &fixture["data"]["turnover"]);
    assert_report_identity(&ours, "M180");
    // The FDM range covers T1 (first) to T8 (last) as the FDM signed them.
    assert_eq!(ours["fdmDevices"][0]["firstTotalCounter"], 49);
    assert_eq!(ours["fdmDevices"][0]["lastTotalCounter"], 56);
    app.dump_evidence("M180");
}

#[tokio::test]
async fn m182_user_x_of_the_scenario_day() {
    let app = scenario_app().await;
    Box::pin(play_service_day(&app)).await;

    fdm_signs_report(&app, "M182_signReportUserX").await;
    let result = do_generate_user_x_report(&app.state, U1.to_string())
        .await
        .unwrap();
    assert!(result.success, "{:?}", result.error);

    let ours = archived_request(&app, 0);
    let fixture = read_json("M182_signReportUserX", "GQL-Variables.json");
    assert_users(&ours["users"], &fixture["data"]["users"]);
    assert_report_identity(&ours, "M182");
    app.dump_evidence("M182");
}

#[tokio::test]
async fn m184_combined_z_of_the_scenario_day() {
    let app = scenario_app().await;
    Box::pin(play_service_day(&app)).await;

    fdm_signs_report(&app, "M184_signReportTurnoverZUserZ").await;
    let result = do_generate_z_report(&app.state, U1.to_string())
        .await
        .unwrap();
    assert!(result.success, "{:?}", result.error);
    assert_eq!(result.report_no, Some(1));

    let fixture = read_json("M184_signReportTurnoverZUserZ", "GQL-Variables.json");
    let turnover_z = archived_request(&app, 1);
    let user_z = archived_request(&app, 0);
    assert_turnover(&turnover_z["turnover"], &fixture["turnover"]["turnover"]);
    assert_users(&user_z["users"], &fixture["user"]["users"]);
    for (r, label) in [(&turnover_z, "turnover Z"), (&user_z, "user Z")] {
        assert_report_identity(r, label);
        assert_eq!(r["reportNo"], 1, "{label}");
        assert_eq!(r["reportBookingDate"], r["bookingDate"], "{label}");
    }
    // Both Z reports and every event of the day share the period the Z
    // closes, and its booking date.
    let period = turnover_z["bookingPeriodId"].clone();
    let date = turnover_z["bookingDate"].clone();
    for e in app.fiscal_events() {
        let request: Value = serde_json::from_str(e.event_data_json.as_deref().unwrap()).unwrap();
        assert_eq!(request["bookingPeriodId"], period, "event {}", e.id);
        assert_eq!(request["bookingDate"], date, "event {}", e.id);
    }
    assert_eq!(
        pos_db::queries::booking::open_period(&app.state.db.lock().unwrap()).unwrap(),
        None,
        "the Z closes the booking period"
    );
    app.dump_evidence("M184");
}

#[tokio::test]
async fn reports_after_a_z_only_cover_the_new_period() {
    let app = scenario_app().await;
    Box::pin(play_service_day(&app)).await;
    fdm_signs_report(&app, "M184_signReportTurnoverZUserZ").await;
    do_generate_z_report(&app.state, U1.to_string())
        .await
        .unwrap();

    // Next day: one Coca Cola, then an X report.
    let takeaway = open_order(&app, U2, OrderType::Takeaway, None);
    add(&app, takeaway, 12009, 1, None);
    fdm_signs(&app, "T4").await;
    do_checkout(&app.state, takeaway, CheckoutPaymentMethod::Card)
        .await
        .unwrap();
    fdm_signs_report(&app, "M180_signReportTurnoverX").await;
    app.login_as(U1, pos_core::user::UserRole::Admin);
    do_generate_x_report(&app.state, U1.to_string())
        .await
        .unwrap();

    let x = archived_request(&app, 0);
    assert_eq!(
        x["turnover"]["transactions"],
        json!([{ "eventLabel": "N", "ticketCount": 1, "amount": 3.04 }])
    );
    assert_eq!(x["turnover"]["negQuantities"], json!([]));
}

/// FAQ Q303: a table correction counts once, in the period its order
/// registration (P, ORDER) was signed, even when the table is paid
/// after the Z.
#[tokio::test]
// covers: FAQ_Q303
async fn a_table_correction_counts_on_its_order_registration() {
    let app = scenario_app().await;
    let table = open_order(&app, U2, OrderType::DineIn, Some(10));
    let martini = do_add_order_line(
        &app.state,
        AddOrderLineInput {
            order_id: table,
            menu_item_id: 10006,
            quantity: 2,
            modifiers_json: None,
            unit_price_cents: None,
        },
    )
    .unwrap();
    fdm_signs(&app, "T5").await;
    do_sign_table_order(&app.state, table).await.unwrap();
    // One Dry Martini was a mistake: the correction is registered (P).
    do_update_order_line_quantity(&app.state, martini.id, 1).unwrap();
    fdm_signs(&app, "T6").await;
    do_sign_table_order(&app.state, table).await.unwrap();
    let correction = json!([{
        "negQuantityReason": "CORRECTION",
        "negQuantityCount": 1,
        "ticketCount": 1,
        "amount": -12.0,
    }]);

    // The X report before the sale already counts it.
    app.login_as(U1, pos_core::user::UserRole::Admin);
    fdm_signs_report(&app, "M180_signReportTurnoverX").await;
    let x = do_generate_x_report(&app.state, U1.to_string())
        .await
        .unwrap();
    assert!(x.success, "{:?}", x.error);
    assert_eq!(
        archived_request(&app, 0)["turnover"]["negQuantities"],
        correction
    );

    // The Z closes the day with the table still open.
    fdm_signs_report(&app, "M184_signReportTurnoverZUserZ").await;
    let z = do_generate_z_report(&app.state, U1.to_string())
        .await
        .unwrap();
    assert!(z.success, "{:?}", z.error);
    // The turnover Z, signed before the user Z.
    assert_eq!(
        archived_request(&app, 1)["turnover"]["negQuantities"],
        correction
    );

    // Next day: the sale resends the correction, which is not counted
    // again.
    app.login_as(U2, pos_core::user::UserRole::Admin);
    fdm_signs(&app, "T8").await;
    let sale = do_checkout(&app.state, table, CheckoutPaymentMethod::Cash)
        .await
        .unwrap();
    assert!(sale.success, "{:?}", sale.error);
    let resent = archived_request(&app, 0)["transaction"]["transactionLines"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|l| l["mainProduct"]["quantity"].as_f64().unwrap() < 0.0)
        .count();
    assert_eq!(resent, 1, "the sale carries the correction");
    app.login_as(U1, pos_core::user::UserRole::Admin);
    fdm_signs_report(&app, "M180_signReportTurnoverX").await;
    do_generate_x_report(&app.state, U1.to_string())
        .await
        .unwrap();
    assert_eq!(
        archived_request(&app, 0)["turnover"]["negQuantities"],
        json!([])
    );
}

#[tokio::test]
async fn a_training_z_neither_takes_a_z_number_nor_closes_the_period() {
    let app = scenario_app().await;
    Box::pin(play_service_day(&app)).await;
    app.state.config.lock().unwrap().training_mode = true;

    mock_response(
        &app,
        in_training(read_json("M184_signReportTurnoverZUserZ", "_Response.json")),
    )
    .await;
    let result = do_generate_z_report(&app.state, U1.to_string())
        .await
        .unwrap();
    assert!(result.success, "{:?}", result.error);

    let conn = app.state.db.lock().unwrap();
    let z_count: i64 = conn
        .query_row("SELECT COUNT(*) FROM z_reports", [], |r| r.get(0))
        .unwrap();
    assert_eq!(z_count, 0, "a training Z takes no Z number");
    assert!(
        pos_db::queries::booking::open_period(&conn)
            .unwrap()
            .is_some(),
        "a training Z leaves the booking period open"
    );
}
