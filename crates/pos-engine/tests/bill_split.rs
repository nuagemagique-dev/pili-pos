//! The split bill: one VAT ticket per person, the table stays open with the
//! rest (SPF Advanced Set `UC4103bis`, with whole units). The signed requests,
//! what leaves the table and when, the discounts to the cent, the answers
//! that come late, a card already charged, the refund and the Z.

#![cfg(feature = "hubrise")]
#![expect(
    clippy::unwrap_used,
    reason = "test code: a failed setup is the test's failure"
)]

use pos_engine_testkit as common;

use common::*;
use serde_json::{Value, json};

use pos_core::order::OrderType;
use pos_engine::commands::bar_slip::SlipOutcome;
use pos_engine::commands::bill_split::{
    BillSplit, BillUnits, do_cancel_bill_split, do_get_open_bill_split, do_start_bill_split,
};
use pos_engine::commands::checkout::{CheckoutPaymentMethod, do_checkout, do_checkout_split};
use pos_engine::commands::discount::{
    DiscountInput, DiscountKind, DiscountReason, DiscountTarget, do_apply_discount,
};
use pos_engine::commands::eft::do_eft_pay;
use pos_engine::commands::errors;
use pos_engine::commands::invoice::{
    B2bCustomerInput, do_list_invoices, do_save_b2b_customer, do_sign_invoice_fiscal,
};
use pos_engine::commands::order::{
    AddOrderLineInput, CreateOrderInput, do_add_order_line, do_create_order, do_get_order,
    do_list_order_lines, do_remove_order_line, do_update_order_line_quantity,
};
use pos_engine::commands::refund::{RefundItem, do_refund_checkout};
use pos_engine::commands::report::do_generate_z_report;
use pos_engine::commands::session::{LeaveReason, do_leave_order, do_set_active_order};
use pos_engine::commands::table_transfer::do_transfer_table;
use pos_engine::commands::tables::{
    do_list_configured_tables, do_sign_pre_bill, do_sign_table_order,
};
use pos_fiscal::payment::PaymentPart;

const OPERATOR: &str = "12345678958";
const PIN: &str = "4321";

/// The dishes of `UC4103bis`: 1 Carpaccio 20,00 B, 2 Burger 28,00 B, 3 Dame
/// Blanche 9,00 B, 4 Dry martini 12,00 A, 5 Bourgogne 35,00 A.
async fn app_with(fdm: &LossyFdm) -> TestApp {
    let app = TestApp::new().await;
    app.use_lossy_fdm(fdm);
    app.login_as(OPERATOR, pos_core::user::UserRole::Admin);
    pos_engine::commands::auth::do_set_pin(&app.state, OPERATOR.into(), PIN.into(), None).unwrap();
    app.state
        .db
        .lock()
        .unwrap()
        .execute_batch(
            "INSERT INTO categories (id, sort_order, active) VALUES (1, 0, 1);
             INSERT INTO menu_items (id, category_id, price_cents, vat_code, kitchen_printer, sort_order, active) VALUES
                (1, 1, 2000, 'B', 1, 0, 1), (2, 1, 2800, 'B', 1, 1, 1), (3, 1, 900, 'B', 1, 2, 1),
                (4, 1, 1200, 'A', 1, 3, 1), (5, 1, 3500, 'A', 1, 4, 1);
             INSERT INTO translations (entity_type, entity_id, field, lang, value) VALUES
                ('menu_item', 1, 'name', 'fr', 'Carpaccio'), ('menu_item', 2, 'name', 'fr', 'Burger'),
                ('menu_item', 3, 'name', 'fr', 'Dame Blanche'), ('menu_item', 4, 'name', 'fr', 'Dry martini'),
                ('menu_item', 5, 'name', 'fr', 'Bourgogne');",
        )
        .unwrap();
    app
}

fn table(app: &TestApp, number: i32) -> i64 {
    do_create_order(
        &app.state,
        CreateOrderInput {
            order_type: OrderType::DineIn,
            table_number: Some(number),
            user_insz: OPERATOR.into(),
        },
    )
    .unwrap()
    .id
}

fn try_add(app: &TestApp, order: i64, item: i64, quantity: i32) -> Result<i64, String> {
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
    .map(|l| l.id)
}

fn add(app: &TestApp, order: i64, item: i64, quantity: i32) -> i64 {
    try_add(app, order, item, quantity).unwrap()
}

fn units(list: &[(i64, i32)]) -> Vec<BillUnits> {
    list.iter()
        .map(|&(line_id, quantity)| BillUnits { line_id, quantity })
        .collect()
}

async fn split(app: &TestApp, order: i64, list: &[(i64, i32)]) -> Result<BillSplit, String> {
    do_start_bill_split(&app.state, order, units(list)).await
}

async fn pay(app: &TestApp, order: i64, method: CheckoutPaymentMethod) -> i64 {
    let paid = do_checkout(&app.state, order, method).await.unwrap();
    assert!(paid.success, "{:?}", paid.error);
    paid.fiscal_event_id.unwrap()
}

/// `(event type, request)` of the archive, oldest first.
fn archive(app: &TestApp) -> Vec<(String, Value)> {
    app.fiscal_events()
        .iter()
        .map(|e| {
            (
                e.event_type.clone(),
                serde_json::from_str(e.event_data_json.as_deref().unwrap()).unwrap(),
            )
        })
        .collect()
}

fn sales(app: &TestApp) -> Vec<Value> {
    archive(app)
        .into_iter()
        .filter(|(t, _)| t == "N")
        .map(|(_, r)| r)
        .collect()
}

/// `(name, quantity, total)` of the request's lines.
fn sold(request: &Value) -> Vec<(String, f64, f64)> {
    request["transaction"]["transactionLines"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| {
            (
                l["mainProduct"]["productName"].as_str().unwrap().into(),
                l["mainProduct"]["quantity"].as_f64().unwrap(),
                l["lineTotal"].as_f64().unwrap(),
            )
        })
        .collect()
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::as_conversions,
    reason = "a small test amount"
)]
fn cents(amount: &Value) -> i64 {
    (amount.as_f64().unwrap() * 100.0).round() as i64
}

fn total(request: &Value) -> i64 {
    cents(&request["transaction"]["transactionTotal"])
}

fn row(name: &str, quantity: f64, total: f64) -> (String, f64, f64) {
    (name.into(), quantity, total)
}

#[tokio::test]
async fn uc4103bis_two_people_get_their_own_ticket_on_the_cost_center_of_the_table() {
    let fdm = LossyFdm::start().await;
    let app = app_with(&fdm).await;
    let o = table(&app, 1);
    let carpaccio = add(&app, o, 1, 2);
    let burger = add(&app, o, 2, 2);
    let dame = add(&app, o, 3, 1);
    let martini = add(&app, o, 4, 2);
    add(&app, o, 5, 1);

    let bill = split(
        &app,
        o,
        &[(carpaccio, 1), (burger, 1), (dame, 1), (martini, 1)],
    )
    .await
    .unwrap();
    assert_eq!(bill.order.total_cents, 6900);
    assert_eq!(bill.remaining_cents, 9500);
    assert_eq!(bill.table_order_id, o);
    // Nothing leaves the table before the payment.
    assert_eq!(do_get_order(&app.state, o).unwrap().total_cents, 16400);

    pay(&app, bill.order.id, CheckoutPaymentMethod::Cash).await;
    assert_eq!(app.order_status(bill.order.id).as_deref(), Some("closed"));
    let left = do_get_order(&app.state, o).unwrap();
    assert_eq!(left.total_cents, 9500);
    assert_eq!(app.order_status(o).as_deref(), Some("open"));
    let card = do_list_configured_tables(&app.state)
        .unwrap()
        .into_iter()
        .find(|t| t.table_number == 1)
        .unwrap();
    assert_eq!((card.order_id, card.total_cents), (Some(o), 9500));

    // The last bill is the ordinary checkout.
    pay(&app, o, CheckoutPaymentMethod::Card).await;
    assert_eq!(app.order_status(o).as_deref(), Some("closed"));

    let events = archive(&app);
    let kinds: Vec<&str> = events.iter().map(|(t, _)| t.as_str()).collect();
    assert_eq!(kinds, ["P", "N", "N"]);
    let center = json!({ "id": "T01", "type": "TABLE", "reference": format!("O{o}") });
    for (_, request) in &events {
        assert_eq!(request["costCenter"]["id"], center["id"]);
        assert_eq!(request["costCenter"]["type"], center["type"]);
        assert_eq!(request["costCenter"]["reference"], center["reference"]);
    }
    assert_eq!(
        sold(&events[1].1),
        [
            row("Carpaccio", 1.0, 20.0),
            row("Burger", 1.0, 28.0),
            row("Dame Blanche", 1.0, 9.0),
            row("Dry martini", 1.0, 12.0),
        ]
    );
    assert_eq!(
        sold(&events[2].1),
        [
            row("Carpaccio", 1.0, 20.0),
            row("Burger", 1.0, 28.0),
            row("Dry martini", 1.0, 12.0),
            row("Bourgogne", 1.0, 35.0),
        ]
    );
    assert_eq!(total(&events[1].1) + total(&events[2].1), 16400);
    // Consecutive ticket numbers.
    assert_eq!(
        events[2].1["posFiscalTicketNo"].as_i64().unwrap(),
        events[1].1["posFiscalTicketNo"].as_i64().unwrap() + 1
    );
}

#[tokio::test]
async fn lines_not_sent_yet_reach_the_kitchen_once() {
    let fdm = LossyFdm::start().await;
    let app = app_with(&fdm).await;
    let printer = PrinterSink::start().await;
    app.set_printer(&printer.addr);
    let o = table(&app, 4);
    let burger = add(&app, o, 2, 3);
    let bill = split(&app, o, &[(burger, 1)]).await.unwrap();
    assert_eq!(bill.kitchen_slip, SlipOutcome::Printed);
    assert_eq!(printer.settle_slips(1).await.len(), 1);
    let paid = do_checkout(&app.state, bill.order.id, CheckoutPaymentMethod::Card)
        .await
        .unwrap();
    assert_eq!(paid.kitchen_slip, Some(SlipOutcome::NothingToPrint));
    let last = do_checkout(&app.state, o, CheckoutPaymentMethod::Card)
        .await
        .unwrap();
    assert_eq!(last.kitchen_slip, Some(SlipOutcome::NothingToPrint));
}

#[tokio::test]
async fn the_table_goes_on_ordering_and_correcting_after_a_bill() {
    let fdm = LossyFdm::start().await;
    let app = app_with(&fdm).await;
    let o = table(&app, 4);
    let burger = add(&app, o, 2, 3);
    let martini = add(&app, o, 4, 1);
    let bill = split(&app, o, &[(burger, 1), (martini, 1)]).await.unwrap();
    pay(&app, bill.order.id, CheckoutPaymentMethod::Card).await;
    // The martini left whole; two burgers stay.
    assert_eq!(do_list_order_lines(&app.state, o).unwrap().len(), 1);

    // One burger comes back, a dessert is ordered, the table moves.
    do_update_order_line_quantity(&app.state, burger, 1).unwrap();
    add(&app, o, 3, 1);
    do_transfer_table(&app.state, o, 7).await.unwrap();
    do_sign_pre_bill(&app.state, o).await.unwrap();
    pay(&app, o, CheckoutPaymentMethod::Card).await;

    let sales = sales(&app);
    assert_eq!(total(&sales[0]), 4000);
    assert_eq!(total(&sales[1]), 3700);
    assert_eq!(sales[1]["costCenter"]["id"], "T07");
    assert_eq!(sales[1]["costCenter"]["reference"], format!("O{o}"));
    // The journal of what is left: 2 burgers, 1 taken back, the dessert.
    assert_eq!(
        sold(&sales[1]),
        [
            row("Burger", 2.0, 56.0),
            row("Burger", -1.0, -28.0),
            row("Dame Blanche", 1.0, 9.0),
        ]
    );
}

#[tokio::test]
async fn a_table_discount_is_shared_and_the_cents_left_go_on_the_last_bill() {
    for sent_before in [false, true] {
        let fdm = LossyFdm::start().await;
        let app = app_with(&fdm).await;
        let o = table(&app, 4);
        let carpaccio = add(&app, o, 1, 3);
        let dame = add(&app, o, 3, 1);
        if sent_before {
            do_sign_table_order(&app.state, o).await.unwrap();
        }
        let ten_euros = DiscountInput {
            target: DiscountTarget::Order,
            kind: DiscountKind::Amount,
            value: Some(1000),
            reason_code: DiscountReason::Other,
            reason_text: None,
        };
        do_apply_discount(&app.state, o, ten_euros, OPERATOR.into(), Some(PIN.into()))
            .await
            .unwrap();
        assert_eq!(do_get_order(&app.state, o).unwrap().total_cents, 5900);

        let mut paid = 0;
        for _ in 0..2 {
            let bill = split(&app, o, &[(carpaccio, 1)]).await.unwrap();
            let before = do_get_order(&app.state, o).unwrap().total_cents;
            assert_eq!(bill.order.total_cents + bill.remaining_cents, before);
            pay(&app, bill.order.id, CheckoutPaymentMethod::Card).await;
            assert_eq!(
                do_get_order(&app.state, o).unwrap().total_cents,
                bill.remaining_cents
            );
            paid += bill.order.total_cents;
        }
        let _ = dame;
        pay(&app, o, CheckoutPaymentMethod::Card).await;
        let sales = sales(&app);
        assert_eq!(sales.len(), 3);
        assert_eq!(sales.iter().map(total).sum::<i64>(), 5900);
        assert_eq!(total(&sales[0]) + total(&sales[1]), paid);
        for sale in &sales {
            // Each request adds up on its own.
            let lines: i64 = sale["transaction"]["transactionLines"]
                .as_array()
                .unwrap()
                .iter()
                .map(|l| cents(&l["lineTotal"]))
                .sum();
            assert_eq!(lines, total(sale), "sent before: {sent_before}");
        }
    }
}

/// Three units of one discounted line, on two bills and the table: each
/// ticket has its own share to the cent, and the journal of the table is
/// left with what was not sold.
#[tokio::test]
async fn the_units_of_one_discounted_line_take_their_share_of_it() {
    for sent_before in [false, true] {
        let fdm = LossyFdm::start().await;
        let app = app_with(&fdm).await;
        let o = table(&app, 4);
        let carpaccio = add(&app, o, 1, 4);
        if sent_before {
            do_sign_table_order(&app.state, o).await.unwrap();
        }
        let ten_euros = DiscountInput {
            target: DiscountTarget::Order,
            kind: DiscountKind::Amount,
            value: Some(1000),
            reason_code: DiscountReason::Other,
            reason_text: None,
        };
        do_apply_discount(&app.state, o, ten_euros, OPERATOR.into(), Some(PIN.into()))
            .await
            .unwrap();

        // 80,00 - 10,00 for four: 17,50 each, 35,00 for two.
        for (units, due, left) in [(2, 3500, 3500), (1, 1750, 1750)] {
            let bill = split(&app, o, &[(carpaccio, units)]).await.unwrap();
            assert_eq!(
                (bill.order.total_cents, bill.remaining_cents),
                (due, left),
                "{units} units, sent before: {sent_before}"
            );
            pay(&app, bill.order.id, CheckoutPaymentMethod::Card).await;
            let line = &do_list_order_lines(&app.state, o).unwrap()[0];
            let journal: i32 = app
                .state
                .db
                .lock()
                .unwrap()
                .query_row(
                    "SELECT SUM(e.quantity - COALESCE((SELECT SUM(s.quantity)
                         FROM bill_split_entries s WHERE s.parent_entry_id = e.id), 0))
                     FROM order_entries e WHERE e.line_id = ?1",
                    [carpaccio],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(journal, line.quantity, "sent before: {sent_before}");
        }
        pay(&app, o, CheckoutPaymentMethod::Card).await;
        let sales = sales(&app);
        assert_eq!(
            sales.iter().map(total).collect::<Vec<_>>(),
            [3500, 1750, 1750]
        );
        let quantities: Vec<f64> = sales
            .iter()
            .map(|s| sold(s).iter().map(|(_, quantity, _)| quantity).sum())
            .collect();
        assert_eq!(quantities, [2.0, 1.0, 1.0], "sent before: {sent_before}");
    }
}

#[tokio::test]
async fn an_offered_line_stays_offered_on_the_bill_that_takes_it() {
    let fdm = LossyFdm::start().await;
    let app = app_with(&fdm).await;
    let o = table(&app, 4);
    let dame = add(&app, o, 3, 1);
    add(&app, o, 2, 1);
    let free = DiscountInput {
        target: DiscountTarget::Line { line_id: dame },
        kind: DiscountKind::Free,
        value: None,
        reason_code: DiscountReason::Other,
        reason_text: None,
    };
    do_apply_discount(&app.state, o, free, OPERATOR.into(), Some(PIN.into()))
        .await
        .unwrap();
    let bill = split(&app, o, &[(dame, 1)]).await.unwrap();
    assert_eq!((bill.order.total_cents, bill.remaining_cents), (0, 2800));
    pay(&app, bill.order.id, CheckoutPaymentMethod::Cash).await;
    pay(&app, o, CheckoutPaymentMethod::Card).await;
    let sales = sales(&app);
    assert_eq!((total(&sales[0]), total(&sales[1])), (0, 2800));
    assert_eq!(sold(&sales[1]), [row("Burger", 1.0, 28.0)]);
}

#[tokio::test]
async fn what_cannot_be_split_is_refused_and_signs_nothing() {
    let fdm = LossyFdm::start().await;
    let app = app_with(&fdm).await;
    let o = table(&app, 4);
    let burger = add(&app, o, 2, 2);
    let dame = add(&app, o, 3, 1);
    let other = table(&app, 5);
    let foreign = add(&app, other, 1, 1);
    for bad in [
        &[][..],
        &[(burger, 0)],
        &[(burger, 3)],
        &[(burger, 1), (burger, 1)],
        &[(foreign, 1)],
        // All of it: the ordinary checkout.
        &[(burger, 2), (dame, 1)],
    ] {
        assert_eq!(
            split(&app, o, bad).await.unwrap_err(),
            errors::BILL_SPLIT_INVALID,
            "{bad:?}"
        );
    }
    let takeaway = do_create_order(
        &app.state,
        CreateOrderInput {
            order_type: OrderType::Takeaway,
            table_number: None,
            user_insz: OPERATOR.into(),
        },
    )
    .unwrap()
    .id;
    let line = add(&app, takeaway, 2, 2);
    assert_eq!(
        split(&app, takeaway, &[(line, 1)]).await.unwrap_err(),
        errors::BILL_SPLIT_NOT_A_TABLE
    );
    assert!(app.fiscal_events().is_empty());
    // A bill is not split again.
    let bill = split(&app, o, &[(burger, 2)]).await.unwrap();
    let copy = do_list_order_lines(&app.state, bill.order.id).unwrap()[0].id;
    assert_eq!(
        split(&app, bill.order.id, &[(copy, 1)]).await.unwrap_err(),
        errors::BILL_SPLIT_OPEN
    );
}

#[tokio::test]
async fn while_a_bill_waits_the_table_is_fixed_and_giving_it_up_changes_nothing() {
    let fdm = LossyFdm::start().await;
    let app = app_with(&fdm).await;
    let o = table(&app, 4);
    let burger = add(&app, o, 2, 2);
    let bill = split(&app, o, &[(burger, 1)]).await.unwrap().order.id;
    assert_eq!(
        do_get_open_bill_split(&app.state, o)
            .unwrap()
            .unwrap()
            .order
            .id,
        bill
    );
    let open = errors::BILL_SPLIT_OPEN;
    for order in [o, bill] {
        assert_eq!(try_add(&app, order, 1, 1).unwrap_err(), open);
        assert_eq!(do_sign_pre_bill(&app.state, order).await.unwrap_err(), open);
        assert_eq!(
            do_transfer_table(&app.state, order, 9).await.unwrap_err(),
            open
        );
    }
    assert_eq!(do_remove_order_line(&app.state, burger).unwrap_err(), open);
    assert_eq!(
        do_update_order_line_quantity(&app.state, burger, 3).unwrap_err(),
        open
    );
    let percent = DiscountInput {
        target: DiscountTarget::Order,
        kind: DiscountKind::Percent,
        value: Some(10),
        reason_code: DiscountReason::Other,
        reason_text: None,
    };
    let discounted =
        do_apply_discount(&app.state, o, percent, OPERATOR.into(), Some(PIN.into())).await;
    assert_eq!(discounted.unwrap_err(), open);
    let table_sale = do_checkout(&app.state, o, CheckoutPaymentMethod::Card)
        .await
        .unwrap();
    assert_eq!(table_sale.error.as_deref(), Some(open));

    assert_eq!(do_cancel_bill_split(&app.state, bill).unwrap().id, o);
    assert_eq!(app.order_status(bill).as_deref(), Some("voided"));
    assert!(do_get_open_bill_split(&app.state, o).unwrap().is_none());
    // The bill given up is never sold.
    let late = do_checkout(&app.state, bill, CheckoutPaymentMethod::Card)
        .await
        .unwrap();
    assert!(!late.success);
    // Opening the table again gives up a bill the screen forgot.
    let forgotten = split(&app, o, &[(burger, 1)]).await.unwrap().order.id;
    do_set_active_order(&app.state, Some(o)).unwrap();
    assert_eq!(app.order_status(forgotten).as_deref(), Some("voided"));

    pay(&app, o, CheckoutPaymentMethod::Card).await;
    let sales = sales(&app);
    assert_eq!(sales.len(), 1);
    assert_eq!(sold(&sales[0]), [row("Burger", 2.0, 56.0)]);
}

#[tokio::test]
async fn an_fdm_that_does_not_answer_never_sells_twice() {
    let fdm = LossyFdm::start().await;
    fdm.lose_first("signSale");
    let app = app_with(&fdm).await;
    let o = table(&app, 4);
    let burger = add(&app, o, 2, 2);
    let bill = split(&app, o, &[(burger, 1)]).await.unwrap().order.id;
    let first = do_checkout(&app.state, bill, CheckoutPaymentMethod::Card)
        .await
        .unwrap();
    assert!(!first.success);
    // Not archived: the table keeps both burgers, the bill cannot be dropped.
    assert_eq!(do_get_order(&app.state, o).unwrap().total_cents, 5600);
    assert_eq!(
        do_cancel_bill_split(&app.state, bill).unwrap_err(),
        errors::BILL_SPLIT_OPEN
    );
    do_set_active_order(&app.state, Some(o)).unwrap();
    assert_eq!(app.order_status(bill).as_deref(), Some("open"));

    // The same request again gets its first answer.
    pay(&app, bill, CheckoutPaymentMethod::Card).await;
    assert_eq!(
        fdm.sent_op("signSale")[0].body,
        fdm.sent_op("signSale")[1].body
    );
    assert_eq!(do_get_order(&app.state, o).unwrap().total_cents, 2800);
    pay(&app, o, CheckoutPaymentMethod::Card).await;
    assert_eq!(sales(&app).iter().map(total).sum::<i64>(), 5600);
}

#[tokio::test]
async fn a_charged_card_keeps_the_bill_until_its_sale() {
    let fdm = LossyFdm::start().await;
    let mut app = app_with(&fdm).await;
    let script = app.link_terminal();
    let o = table(&app, 4);
    let burger = add(&app, o, 2, 2);
    let bill = split(&app, o, &[(burger, 1)]).await.unwrap().order.id;
    script.on_pay(Ok(approval(2800, "Bancontact", pos_eft::CardType::Debit)));
    let payment = do_eft_pay(&app.state, bill, 2800).await.unwrap().id;
    assert_eq!(
        do_eft_pay(&app.state, o, 2800).await.unwrap_err(),
        errors::BILL_SPLIT_OPEN
    );
    assert_eq!(
        do_cancel_bill_split(&app.state, bill).unwrap_err(),
        errors::BILL_SPLIT_OPEN
    );
    do_set_active_order(&app.state, Some(o)).unwrap();
    assert_eq!(
        do_get_open_bill_split(&app.state, o)
            .unwrap()
            .unwrap()
            .order
            .id,
        bill
    );
    let paid = do_checkout_split(
        &app.state,
        bill,
        &[PaymentPart::terminal(2800, payment)],
        None,
    )
    .await
    .unwrap();
    assert!(paid.success, "{:?}", paid.error);
    assert_eq!(do_get_order(&app.state, o).unwrap().total_cents, 2800);

    // A card charged for the table itself is settled by the table.
    let more = add(&app, o, 3, 1);
    script.on_pay(Ok(approval(1000, "Bancontact", pos_eft::CardType::Debit)));
    do_eft_pay(&app.state, o, 1000).await.unwrap();
    assert_eq!(
        split(&app, o, &[(more, 1)]).await.unwrap_err(),
        errors::EFT_PAYMENT_NOT_USABLE
    );
}

#[tokio::test]
async fn one_bill_is_refunded_and_the_z_counts_every_ticket_once() {
    let fdm = LossyFdm::start().await;
    let app = app_with(&fdm).await;
    let o = table(&app, 4);
    let burger = add(&app, o, 2, 2);
    let bill = split(&app, o, &[(burger, 1)]).await.unwrap().order.id;
    let first = pay(&app, bill, CheckoutPaymentMethod::Cash).await;
    pay(&app, o, CheckoutPaymentMethod::Cash).await;
    let refund = do_refund_checkout(
        &app.state,
        first,
        vec![RefundItem {
            menu_item_id: 2,
            quantity: 1,
            line_id: None,
        }],
        OPERATOR.into(),
    )
    .await
    .unwrap();
    assert!(refund.success, "{:?}", refund.error);
    let z = do_generate_z_report(&app.state, OPERATOR.into())
        .await
        .unwrap();
    assert!(z.success, "{:?}", z.error);
    let sales = sales(&app);
    assert_eq!(
        sales.iter().map(total).collect::<Vec<_>>(),
        [2800, 2800, -2800]
    );
}

#[tokio::test]
async fn one_bill_is_invoiced_for_its_own_amount_only() {
    let fdm = LossyFdm::start().await;
    let app = app_with(&fdm).await;
    let o = table(&app, 4);
    let burger = add(&app, o, 2, 2);
    add(&app, o, 4, 1);
    let bill = split(&app, o, &[(burger, 1)]).await.unwrap().order.id;
    let sale = pay(&app, bill, CheckoutPaymentMethod::Card).await;
    pay(&app, o, CheckoutPaymentMethod::Card).await;

    let customer = do_save_b2b_customer(
        &app.state,
        B2bCustomerInput {
            id: None,
            vat_number: "FR40303265045".into(),
            name: "Client".into(),
            street: "Rue 1".into(),
            postal_code: "75001".into(),
            city: "Paris".into(),
            country_code: "FR".into(),
        },
    )
    .unwrap();
    do_sign_invoice_fiscal(&app.state, vec![sale], customer.id, OPERATOR.into())
        .await
        .unwrap();
    let invoices = do_list_invoices(&app.state, None).unwrap();
    assert_eq!(invoices.len(), 1);
    assert_eq!(invoices[0].total_cents, 2800);
    assert_eq!(invoices[0].sale_event_ids, [sale]);
}

#[tokio::test]
async fn the_bill_is_found_by_its_own_id_and_leaving_it_signs_nothing() {
    let fdm = LossyFdm::start().await;
    let app = app_with(&fdm).await;
    let o = table(&app, 4);
    let burger = add(&app, o, 2, 2);
    let bill = split(&app, o, &[(burger, 1)]).await.unwrap().order.id;
    for id in [o, bill] {
        let open = do_get_open_bill_split(&app.state, id).unwrap().unwrap();
        assert_eq!(
            (open.order.id, open.table_order_id, open.remaining_cents),
            (bill, o, 2800)
        );
    }
    // The till is locked, or the operator goes to the tables: no event.
    let before = archive(&app).len();
    do_set_active_order(&app.state, Some(bill)).unwrap();
    let slip = do_leave_order(&app.state, bill, LeaveReason::Navigate)
        .await
        .unwrap();
    assert_eq!(slip, SlipOutcome::NothingToPrint);
    assert_eq!(archive(&app).len(), before);
    // The table plan still shows the table, not the bill.
    let shown = do_list_configured_tables(&app.state)
        .unwrap()
        .into_iter()
        .find(|t| t.table_number == 4)
        .unwrap();
    assert_eq!((shown.order_id, shown.total_cents), (Some(o), 5600));
}

#[tokio::test]
async fn a_line_of_a_bill_never_takes_the_id_of_a_removed_one() {
    let fdm = LossyFdm::start().await;
    let app = app_with(&fdm).await;
    let o = table(&app, 4);
    let burger = add(&app, o, 2, 2);
    let wrong = add(&app, o, 4, 1);
    do_sign_table_order(&app.state, o).await.unwrap();
    do_remove_order_line(&app.state, wrong).unwrap();
    let bill = split(&app, o, &[(burger, 1)]).await.unwrap().order.id;
    let lines = do_list_order_lines(&app.state, bill).unwrap();
    assert_eq!(lines.len(), 1);
    assert!(lines[0].id > wrong, "{} reused", lines[0].id);
    pay(&app, bill, CheckoutPaymentMethod::Card).await;
    assert_eq!(sold(&sales(&app)[0]), [row("Burger", 1.0, 28.0)]);
}
