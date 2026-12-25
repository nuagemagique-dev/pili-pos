//! The operator's retry after a lost FDM answer, when the background tick
//! (or another command) already sent the request again and archived it.
//!
//! The screen told the operator to try again and does not know the event
//! was signed in between. The retry must come back to that event: one
//! event signed, whatever the operation.

#![expect(
    clippy::unwrap_used,
    reason = "test code: a failed setup is the test's failure"
)]

use pos_engine_testkit as common;

use common::*;

use pos_core::order::OrderType;
use pos_core::user::UserRole;
use pos_engine::commands::auth::do_set_pin;
use pos_engine::commands::checkout::{CheckoutPaymentMethod, do_checkout};
use pos_engine::commands::copy::do_copy_ticket;
use pos_engine::commands::errors;
use pos_engine::commands::financial::{
    DrawerAfter, FinancialResult, MoneyDirection, do_money_in_out, do_open_drawer_fiscal,
};
use pos_engine::commands::invoice::do_sign_invoice_fiscal;
use pos_engine::commands::order::{
    AddOrderLineInput, CreateOrderInput, do_add_order_line, do_create_order,
};
use pos_engine::commands::payment_correction::do_correct_payment;
use pos_engine::commands::refund::{RefundItem, do_refund_checkout};
use pos_engine::commands::report::{
    close_overdue_day, do_generate_user_x_report, do_generate_x_report, do_generate_z_report,
};
use pos_engine::commands::social::{do_work_in, do_work_out};
use pos_engine::commands::table_transfer::do_transfer_table;
use pos_engine::commands::tables::{do_sign_pre_bill, do_sign_table_order};
use pos_fiscal::payment::PaymentMethod;

const OPERATOR: &str = "75061189702";
const PIN: &str = "4826";

async fn setup() -> (TestApp, LossyFdm) {
    let fdm = LossyFdm::start().await;
    let app = TestApp::new().await;
    app.use_lossy_fdm(&fdm);
    app.login_as(OPERATOR, UserRole::Admin);
    (app, fdm)
}

fn events(app: &TestApp) -> usize {
    app.fiscal_events().len()
}

fn assert_lost(app: &TestApp, error: Option<&str>) {
    let error = error.expect("the operator is told to try again");
    assert!(error.contains(errors::FDM_ANSWER_PENDING), "{error}");
    assert!(app.open_pending().is_some());
}

/// The minute tick: the request goes again and its event is archived.
async fn tick(app: &TestApp) {
    assert_eq!(close_overdue_day(&app.state).await, Ok(false));
    assert!(app.open_pending().is_none());
}

/// The request went twice, the same bytes, and nothing else like it.
fn assert_sent_twice(fdm: &LossyFdm, op: &str) {
    let sent = fdm.sent_op(op);
    assert_eq!(sent.len(), 2, "{op}: the first send and the tick's");
    assert_eq!(sent[0].body, sent[1].body);
}

async fn money(app: &TestApp, cents: i64, drawer: DrawerAfter) -> FinancialResult {
    do_money_in_out(
        &app.state,
        OPERATOR.into(),
        cents,
        MoneyDirection::In,
        "float".into(),
        drawer,
    )
    .await
    .unwrap()
}

fn table_order(app: &TestApp, table: i32) -> i64 {
    app.state
        .db
        .lock()
        .unwrap()
        .execute_batch(
            "INSERT OR IGNORE INTO categories (id, sort_order, active) VALUES (1, 0, 1);
             INSERT OR IGNORE INTO menu_items
                (id, category_id, price_cents, vat_code, sort_order, active)
             VALUES (900, 1, 1200, 'B', 0, 1);",
        )
        .unwrap();
    let order = do_create_order(
        &app.state,
        CreateOrderInput {
            order_type: OrderType::DineIn,
            table_number: Some(table),
            user_insz: OPERATOR.into(),
        },
    )
    .unwrap()
    .id;
    add_line(app, order);
    order
}

fn add_line(app: &TestApp, order_id: i64) {
    do_add_order_line(
        &app.state,
        AddOrderLineInput {
            order_id,
            menu_item_id: 900,
            quantity: 1,
            modifiers_json: None,
            unit_price_cents: None,
        },
    )
    .unwrap();
}

// ── Cash ───────────────────────────────────────────────────────────

#[tokio::test]
async fn a_money_movement_archived_by_the_tick_is_not_signed_twice() {
    let (app, fdm) = setup().await;
    let printer = PrinterSink::start().await;
    app.set_printer(&printer.addr);
    fdm.lose_first("signMoneyInOut");

    let first = money(&app, 10_000, DrawerAfter::Kick).await;
    assert_lost(&app, first.error.as_deref());
    tick(&app).await;
    assert_eq!(printer.drawer_kicks(), 0, "nobody was waiting");

    let retry = money(&app, 10_000, DrawerAfter::Kick).await;
    assert!(retry.success, "{:?}", retry.error);
    assert!(retry.recovered, "the screen can say it was done already");
    assert_eq!(events(&app), 1);
    assert_sent_twice(&fdm, "signMoneyInOut");
    let _ = printer.settle(1).await;
    assert_eq!(printer.drawer_kicks(), 1, "the drawer opens for the retry");

    // The retry is answered once: the same amount again is a new movement.
    let second = money(&app, 10_000, DrawerAfter::Kick).await;
    assert!(second.success && !second.recovered);
    assert_eq!(events(&app), 2);
}

/// The request was lost before the FDM saw it (a connection it had just
/// closed): the tick signs it, the retry comes back to that event.
#[tokio::test]
async fn a_request_lost_before_it_was_signed_is_signed_once() {
    let (app, fdm) = setup().await;
    fdm.first("signMoneyInOut", Fate::LoseRequest);
    let first = money(&app, 10_000, DrawerAfter::Leave).await;
    assert_lost(&app, first.error.as_deref());
    tick(&app).await;
    let retry = money(&app, 10_000, DrawerAfter::Leave).await;
    assert!(retry.success && retry.recovered, "{:?}", retry.error);
    assert_eq!(events(&app), 1);

    fdm.first("signSale", Fate::LoseRequest);
    let order = app.order_of(1_200);
    let sell = || do_checkout(&app.state, order, CheckoutPaymentMethod::Cash);
    let lost = sell().await.unwrap();
    assert_lost(&app, lost.error.as_deref());
    tick(&app).await;
    let sold = sell().await.unwrap();
    assert!(sold.success, "{:?}", sold.error);

    for op in ["signMoneyInOut", "signSale"] {
        assert_sent_twice(&fdm, op);
        let sent = fdm.sent_op(op);
        assert!(sent[0].answer.is_none(), "{op}: the FDM never saw it");
        assert!(sent[1].answer.is_some(), "{op}: signed once, by the tick");
    }
}

/// An FDM that closes an idle connection just when it is used again: no
/// request of the till ever meets one.
#[tokio::test]
async fn a_closed_idle_connection_loses_no_request() {
    let (app, fdm) = setup().await;
    fdm.drop_reused_connections();
    for cents in [10_000, 5_000, 2_500] {
        let done = money(&app, cents, DrawerAfter::Leave).await;
        assert!(done.success && !done.recovered, "{:?}", done.error);
    }
    assert_eq!(events(&app), 3);
    assert_eq!(fdm.sent_op("signMoneyInOut").len(), 3, "each sent once");
}

#[tokio::test]
async fn another_movement_is_signed_and_the_lost_one_still_recognised() {
    let (app, fdm) = setup().await;
    fdm.lose_first("signMoneyInOut");
    let first = money(&app, 10_000, DrawerAfter::Leave).await;
    assert_lost(&app, first.error.as_deref());

    // Another amount: it resolves the open request, then signs its own.
    let other = money(&app, 5_000, DrawerAfter::Leave).await;
    assert!(other.success && !other.recovered);
    assert_eq!(events(&app), 2);

    let retry = money(&app, 10_000, DrawerAfter::Leave).await;
    assert!(retry.success && retry.recovered);
    assert_eq!(events(&app), 2);
}

#[tokio::test]
async fn a_retry_in_the_other_mode_is_a_new_movement() {
    let (app, fdm) = setup().await;
    fdm.lose_first("signMoneyInOut");
    let first = money(&app, 10_000, DrawerAfter::Leave).await;
    assert_lost(&app, first.error.as_deref());
    tick(&app).await;

    app.state.config.lock().unwrap().training_mode = true;
    let training = money(&app, 10_000, DrawerAfter::Leave).await;
    assert!(training.success && !training.recovered);
    assert_eq!(events(&app), 2);
}

#[tokio::test]
async fn a_drawer_opening_archived_by_the_tick_opens_the_drawer_once() {
    let (app, fdm) = setup().await;
    let printer = PrinterSink::start().await;
    app.set_printer(&printer.addr);
    fdm.lose_first("signDrawerOpen");
    let open = || do_open_drawer_fiscal(&app.state, OPERATOR.into());

    assert_lost(&app, open().await.unwrap().error.as_deref());
    tick(&app).await;
    let retry = open().await.unwrap();
    assert!(retry.success && retry.recovered, "{:?}", retry.error);

    assert_eq!(events(&app), 1);
    assert_sent_twice(&fdm, "signDrawerOpen");
    let _ = printer.settle(1).await;
    assert_eq!(printer.drawer_kicks(), 1);
}

#[tokio::test]
async fn a_payment_correction_archived_by_the_tick_is_a_success() {
    let (app, fdm) = setup().await;
    do_set_pin(&app.state, OPERATOR.into(), PIN.into(), None).unwrap();
    let sale = app.sell_cash(5_200).await;
    fdm.lose_first("signPaymentCorrection");
    let correct = || {
        do_correct_payment(
            &app.state,
            sale,
            0,
            PaymentMethod::Card,
            OPERATOR.into(),
            Some(PIN.into()),
        )
    };

    assert_lost(&app, correct().await.unwrap().error.as_deref());
    tick(&app).await;
    let retry = correct().await.unwrap();
    assert!(retry.success, "{:?}", retry.error);
    assert_eq!(events(&app), 2);
    assert_sent_twice(&fdm, "signPaymentCorrection");
}

// ── Sales, refunds, copies, invoices ───────────────────────────────

#[tokio::test]
async fn a_sale_archived_by_the_tick_gives_its_ticket_back() {
    let (app, fdm) = setup().await;
    fdm.lose_first("signSale");
    let order = app.order_of(1_200);
    let pay = || do_checkout(&app.state, order, CheckoutPaymentMethod::Cash);

    assert_lost(&app, pay().await.unwrap().error.as_deref());
    tick(&app).await;
    let retry = pay().await.unwrap();
    assert!(retry.success, "{:?}", retry.error);
    assert!(retry.recovered && retry.ticket.is_some());
    assert_eq!(events(&app), 1);
    assert_sent_twice(&fdm, "signSale");
}

#[tokio::test]
async fn a_partial_refund_archived_by_the_tick_is_not_given_back_twice() {
    let (app, fdm) = setup().await;
    let order = table_order(&app, 1);
    for _ in 0..2 {
        add_line(&app, order);
    }
    let sale = do_checkout(&app.state, order, CheckoutPaymentMethod::Cash)
        .await
        .unwrap()
        .fiscal_event_id
        .unwrap();
    fdm.lose_first("signSale");
    let refund = |quantity| {
        do_refund_checkout(
            &app.state,
            sale,
            vec![RefundItem {
                line_id: None,
                menu_item_id: 900,
                quantity,
            }],
            OPERATOR.into(),
        )
    };

    assert_lost(&app, refund(1).await.unwrap().error.as_deref());
    tick(&app).await;
    let events_before = events(&app);
    let retry = refund(1).await.unwrap();
    assert!(retry.success && retry.recovered, "{:?}", retry.error);
    assert_eq!(events(&app), events_before, "one of three given back once");

    // The rest of the sale is another refund.
    let rest = refund(2).await.unwrap();
    assert!(rest.success && !rest.recovered, "{:?}", rest.error);
    assert_eq!(events(&app), events_before + 1);
}

#[tokio::test]
async fn a_copy_archived_by_the_tick_is_not_signed_twice() {
    let (app, fdm) = setup().await;
    let sale = app.sell_cash(1_200).await;
    fdm.lose_first("signCopy");
    let copy = || do_copy_ticket(&app.state, sale, OPERATOR.into());

    assert_lost(&app, copy().await.unwrap().error.as_deref());
    tick(&app).await;
    let retry = copy().await.unwrap();
    assert!(retry.success, "{:?}", retry.error);
    assert_eq!(events(&app), 2);
    assert_sent_twice(&fdm, "signCopy");
}

#[tokio::test]
async fn an_invoice_archived_by_the_tick_gives_its_number_back() {
    let (app, fdm) = setup().await;
    app.enable_peppol_section();
    let customer = app.save_customer("BE0308357159", "Client Test SRL");
    let sale = app.sell_cash(1_200).await;
    fdm.lose_first("signInvoice");
    let invoice = || do_sign_invoice_fiscal(&app.state, vec![sale], customer, OPERATOR.into());

    assert_lost(&app, invoice().await.unwrap().error.as_deref());
    tick(&app).await;
    let retry = invoice().await.unwrap();
    assert!(retry.success, "{:?}", retry.error);
    assert!(retry.invoice_no.is_some());
    assert_eq!(events(&app), 2);
    assert_sent_twice(&fdm, "signInvoice");
}

// ── Tables ─────────────────────────────────────────────────────────

#[tokio::test]
async fn a_table_order_archived_by_the_tick_is_not_signed_twice() {
    let (app, fdm) = setup().await;
    let order = table_order(&app, 1);
    fdm.lose_first("signOrder");

    let error = do_sign_table_order(&app.state, order).await.unwrap_err();
    assert_lost(&app, Some(&error));
    tick(&app).await;
    do_sign_table_order(&app.state, order).await.unwrap();
    assert_eq!(events(&app), 1);

    // What is ordered next is registered as ever.
    add_line(&app, order);
    do_sign_table_order(&app.state, order).await.unwrap();
    assert_eq!(events(&app), 2);
}

#[tokio::test]
async fn a_line_added_after_the_tick_is_registered_by_the_retry() {
    let (app, fdm) = setup().await;
    let order = table_order(&app, 1);
    fdm.lose_first("signOrder");
    assert!(do_sign_table_order(&app.state, order).await.is_err());
    tick(&app).await;

    add_line(&app, order);
    do_sign_table_order(&app.state, order).await.unwrap();
    assert_eq!(events(&app), 2, "the new line has its own P");
}

#[tokio::test]
async fn a_pre_bill_archived_by_the_tick_is_not_signed_twice() {
    let (app, fdm) = setup().await;
    let order = table_order(&app, 1);
    fdm.lose_first("signPreBill");

    let error = do_sign_pre_bill(&app.state, order).await.unwrap_err();
    assert_lost(&app, Some(&error));
    tick(&app).await;
    do_sign_pre_bill(&app.state, order).await.unwrap();
    assert_eq!(events(&app), 2, "the order and one bill");
    assert_sent_twice(&fdm, "signPreBill");
}

#[tokio::test]
async fn a_bill_asked_after_another_dish_is_a_new_one() {
    let (app, fdm) = setup().await;
    let order = table_order(&app, 1);
    fdm.lose_first("signPreBill");
    assert!(do_sign_pre_bill(&app.state, order).await.is_err());
    tick(&app).await;

    add_line(&app, order);
    do_sign_pre_bill(&app.state, order).await.unwrap();
    assert_eq!(events(&app), 4, "order, bill, order, bill");
}

#[tokio::test]
async fn a_table_move_archived_by_the_tick_is_a_success() {
    let (app, fdm) = setup().await;
    let order = table_order(&app, 4);
    fdm.lose_first("signCostCenterChange");

    let error = do_transfer_table(&app.state, order, 8).await.unwrap_err();
    assert_lost(&app, Some(&error));
    tick(&app).await;
    let retry = do_transfer_table(&app.state, order, 8).await.unwrap();
    assert_eq!((retry.from_table, retry.to_table), (4, 8));
    assert_eq!(events(&app), 2, "the order and one move");
    assert_sent_twice(&fdm, "signCostCenterChange");
}

// ── Reports and presence ───────────────────────────────────────────

#[tokio::test]
async fn reports_archived_by_the_tick_are_not_signed_twice() {
    for op in [
        "signReportTurnoverX",
        "signReportUserX",
        "signReportTurnoverZ",
    ] {
        let (app, fdm) = setup().await;
        app.sell_cash(1_200).await;
        fdm.lose_first(op);
        let report = || async {
            let insz = OPERATOR.to_string();
            match op {
                "signReportTurnoverX" => do_generate_x_report(&app.state, insz).await,
                "signReportUserX" => do_generate_user_x_report(&app.state, insz).await,
                _ => do_generate_z_report(&app.state, insz).await,
            }
            .unwrap()
        };

        assert_lost(&app, report().await.error.as_deref());
        tick(&app).await;
        let signed = events(&app);
        let retry = report().await;
        assert!(retry.success, "{op}: {:?}", retry.error);
        assert_eq!(events(&app), signed, "{op}");
        assert_sent_twice(&fdm, op);
        if op == "signReportTurnoverZ" {
            assert_eq!(retry.report_no, Some(1));
        }

        // After another sale the report is a new one, with new figures.
        app.sell_cash(500).await;
        assert!(report().await.success);
        assert!(events(&app) > signed + 1, "{op}");
    }
}

#[tokio::test]
async fn a_report_asked_after_another_sale_is_a_new_one() {
    let (app, fdm) = setup().await;
    app.sell_cash(1_200).await;
    fdm.lose_first("signReportTurnoverX");
    let first = do_generate_x_report(&app.state, OPERATOR.into())
        .await
        .unwrap();
    assert_lost(&app, first.error.as_deref());
    tick(&app).await;

    app.sell_cash(500).await;
    let x = do_generate_x_report(&app.state, OPERATOR.into())
        .await
        .unwrap();
    assert!(x.success);
    assert_eq!(events(&app), 4, "the figures changed: a new X");
}

#[tokio::test]
async fn clocking_in_and_out_archived_by_the_tick_is_not_signed_twice() {
    let (app, fdm) = setup().await;
    fdm.lose_first("signWorkIn");
    let first = do_work_in(&app.state, OPERATOR.into()).await.unwrap();
    assert_lost(&app, first.error.as_deref());
    tick(&app).await;
    let retry = do_work_in(&app.state, OPERATOR.into()).await.unwrap();
    assert!(retry.success, "{:?}", retry.error);
    assert_eq!(events(&app), 1);

    fdm.lose_first("signWorkOut");
    let first = do_work_out(&app.state, OPERATOR.into()).await.unwrap();
    assert_lost(&app, first.error.as_deref());
    tick(&app).await;
    let retry = do_work_out(&app.state, OPERATOR.into()).await.unwrap();
    assert!(retry.success, "{:?}", retry.error);
    assert_eq!(events(&app), 2);
}

// ── The till is restarted before the retry ─────────────────────────

/// One operation of each kind the operator can be told to try again.
enum Act {
    Money,
    Drawer,
    Correction { sale: i64 },
    Sale { order: i64 },
    Refund { sale: i64 },
    Copy { sale: i64 },
    Invoice { sale: i64, customer: i64 },
    TableOrder { order: i64 },
    PreBill { order: i64 },
    Move { order: i64 },
    ReportX,
    ReportUserX,
    ReportZ,
    WorkIn,
    WorkOut,
}

/// Every operation, by the mutation it sends.
const ACTS: [(&str, &str); 15] = [
    ("money", "signMoneyInOut"),
    ("drawer", "signDrawerOpen"),
    ("correction", "signPaymentCorrection"),
    ("sale", "signSale"),
    ("refund", "signSale"),
    ("copy", "signCopy"),
    ("invoice", "signInvoice"),
    ("table order", "signOrder"),
    ("pre-bill", "signPreBill"),
    ("move", "signCostCenterChange"),
    ("x", "signReportTurnoverX"),
    ("user x", "signReportUserX"),
    ("z", "signReportTurnoverZ"),
    ("work in", "signWorkIn"),
    ("work out", "signWorkOut"),
];

/// What must be there before `name`, all signed.
async fn prepare(app: &TestApp, name: &str) -> Act {
    match name {
        "money" => Act::Money,
        "drawer" => Act::Drawer,
        "correction" => {
            do_set_pin(&app.state, OPERATOR.into(), PIN.into(), None).unwrap();
            let sale = app.sell_cash(5_200).await;
            Act::Correction { sale }
        }
        "sale" => Act::Sale {
            order: app.order_of(1_200),
        },
        "refund" => {
            let order = table_order(app, 1);
            add_line(app, order);
            let sold = do_checkout(&app.state, order, CheckoutPaymentMethod::Cash)
                .await
                .unwrap();
            Act::Refund {
                sale: sold.fiscal_event_id.unwrap(),
            }
        }
        "copy" => Act::Copy {
            sale: app.sell_cash(1_200).await,
        },
        "invoice" => {
            app.enable_peppol_section();
            Act::Invoice {
                customer: app.save_customer("BE0308357159", "Client Test SRL"),
                sale: app.sell_cash(1_200).await,
            }
        }
        "table order" => Act::TableOrder {
            order: table_order(app, 1),
        },
        "pre-bill" | "move" => {
            let order = table_order(app, 4);
            do_sign_table_order(&app.state, order).await.unwrap();
            if name == "move" {
                Act::Move { order }
            } else {
                Act::PreBill { order }
            }
        }
        "work in" => Act::WorkIn,
        "work out" => {
            assert!(
                do_work_in(&app.state, OPERATOR.into())
                    .await
                    .unwrap()
                    .success
            );
            Act::WorkOut
        }
        report => {
            app.sell_cash(1_200).await;
            match report {
                "x" => Act::ReportX,
                "user x" => Act::ReportUserX,
                "z" => Act::ReportZ,
                other => panic!("{other}"),
            }
        }
    }
}

/// Do it, or give the error the operator reads.
async fn act(app: &TestApp, act: &Act) -> Result<(), String> {
    let state = &app.state;
    let me = || OPERATOR.to_string();
    let told = |success: bool, error: Option<String>| {
        if success {
            Ok(())
        } else {
            Err(error.unwrap_or_default())
        }
    };
    match *act {
        Act::Money => {
            let r = money(app, 10_000, DrawerAfter::Kick).await;
            told(r.success, r.error)
        }
        Act::Drawer => {
            let r = do_open_drawer_fiscal(state, me()).await?;
            told(r.success, r.error)
        }
        Act::Correction { sale } => {
            let pin = Some(PIN.to_string());
            let r = do_correct_payment(state, sale, 0, PaymentMethod::Card, me(), pin).await?;
            told(r.success, r.error)
        }
        Act::Sale { order } => {
            let r = do_checkout(state, order, CheckoutPaymentMethod::Cash).await?;
            assert!(!r.success || r.ticket.is_some(), "the sale's ticket");
            told(r.success, r.error)
        }
        Act::Refund { sale } => {
            let one = RefundItem {
                line_id: None,
                menu_item_id: 900,
                quantity: 1,
            };
            let r = do_refund_checkout(state, sale, vec![one], me()).await?;
            told(r.success, r.error)
        }
        Act::Copy { sale } => {
            let r = do_copy_ticket(state, sale, me()).await?;
            told(r.success, r.error)
        }
        Act::Invoice { sale, customer } => {
            let r = do_sign_invoice_fiscal(state, vec![sale], customer, me()).await?;
            assert!(!r.success || r.invoice_no.is_some(), "the invoice's number");
            told(r.success, r.error)
        }
        Act::TableOrder { order } => do_sign_table_order(state, order).await.map(drop),
        Act::PreBill { order } => do_sign_pre_bill(state, order).await.map(drop),
        Act::Move { order } => {
            let moved = do_transfer_table(state, order, 8).await?;
            assert_eq!((moved.from_table, moved.to_table), (4, 8));
            Ok(())
        }
        Act::ReportX => {
            let r = do_generate_x_report(state, me()).await?;
            told(r.success, r.error)
        }
        Act::ReportUserX => {
            let r = do_generate_user_x_report(state, me()).await?;
            told(r.success, r.error)
        }
        Act::ReportZ => {
            let r = do_generate_z_report(state, me()).await?;
            assert!(!r.success || r.report_no == Some(1), "the Z's number");
            told(r.success, r.error)
        }
        Act::WorkIn => {
            let r = do_work_in(state, me()).await?;
            told(r.success, r.error)
        }
        Act::WorkOut => {
            let r = do_work_out(state, me()).await?;
            told(r.success, r.error)
        }
    }
}

/// When the till stops, between the lost answer and the retry.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Restart {
    /// The tick archived the event, then the till restarted.
    Archived,
    /// The till restarted, then the tick archived the event.
    Open,
    /// The till restarted and the operator was faster than the tick.
    OpenAndRetried,
}

/// Lose the first answer (or request) of every operation, restart the
/// till at `when`, try again: one event, and the operator told it is done.
async fn retried_after_a_restart(when: Restart, fate: Fate) {
    let mut signed_twice = Vec::new();
    for (name, op) in ACTS {
        let (mut app, fdm) = setup().await;
        let what = prepare(&app, name).await;
        let sent_before = fdm.sent_op(op).len();
        fdm.first(op, fate);
        assert_lost(&app, act(&app, &what).await.err().as_deref());

        if when == Restart::Archived {
            tick(&app).await;
        }
        app.restart();
        app.login_as(OPERATOR, UserRole::Admin);
        if when == Restart::Open {
            tick(&app).await;
        }

        let retry = act(&app, &what).await;
        assert_eq!(retry, Ok(()), "{name}, restart {when:?}");
        let sent = fdm.sent_op(op);
        let sent = &sent[sent_before..];
        if sent.len() != 2 || sent[0].body != sent[1].body {
            signed_twice.push(name);
        }
    }
    assert!(signed_twice.is_empty(), "{when:?}: {signed_twice:?}");
}

#[tokio::test]
async fn a_restart_after_the_tick_signs_nothing_twice() {
    retried_after_a_restart(Restart::Archived, Fate::LoseAnswer).await;
}

#[tokio::test]
async fn a_restart_before_the_tick_signs_nothing_twice() {
    retried_after_a_restart(Restart::Open, Fate::LoseAnswer).await;
}

#[tokio::test]
async fn a_restart_and_a_retry_before_the_tick_sign_nothing_twice() {
    retried_after_a_restart(Restart::OpenAndRetried, Fate::LoseAnswer).await;
}

#[tokio::test]
async fn a_request_lost_before_a_restart_is_signed_once() {
    for when in [Restart::Archived, Restart::Open, Restart::OpenAndRetried] {
        retried_after_a_restart(when, Fate::LoseRequest).await;
    }
}

/// After the restart too the operator reads that it was done already, the
/// drawer opens for them, and it is said once: the same amount again is a
/// movement of its own, also when the till restarts in between.
#[tokio::test]
async fn after_a_restart_the_movement_is_given_back_once() {
    let (mut app, fdm) = setup().await;
    let printer = PrinterSink::start().await;
    app.set_printer(&printer.addr);
    fdm.lose_first("signMoneyInOut");
    let first = money(&app, 10_000, DrawerAfter::Kick).await;
    assert_lost(&app, first.error.as_deref());
    tick(&app).await;
    app.restart();
    app.login_as(OPERATOR, UserRole::Admin);

    // Another amount is not the lost one.
    let other = money(&app, 5_000, DrawerAfter::Leave).await;
    assert!(other.success && !other.recovered);

    let retry = money(&app, 10_000, DrawerAfter::Kick).await;
    assert!(retry.success && retry.recovered, "{:?}", retry.error);
    let _ = printer.settle(1).await;
    assert_eq!(printer.drawer_kicks(), 1);
    assert_eq!(events(&app), 2);

    app.restart();
    app.login_as(OPERATOR, UserRole::Admin);
    let second = money(&app, 10_000, DrawerAfter::Leave).await;
    assert!(second.success && !second.recovered);
    assert_eq!(events(&app), 3);
}

/// An answered retry is over: after a restart the same movement is new.
#[tokio::test]
async fn a_movement_the_retry_itself_archived_is_not_given_back_again() {
    let (mut app, fdm) = setup().await;
    fdm.lose_first("signMoneyInOut");
    let first = money(&app, 10_000, DrawerAfter::Leave).await;
    assert_lost(&app, first.error.as_deref());
    let retry = money(&app, 10_000, DrawerAfter::Leave).await;
    assert!(retry.success && retry.recovered);
    app.restart();
    app.login_as(OPERATOR, UserRole::Admin);
    let second = money(&app, 10_000, DrawerAfter::Leave).await;
    assert!(second.success && !second.recovered);
    assert_eq!(events(&app), 2);
}
