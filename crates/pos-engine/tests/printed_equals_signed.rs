//! What a report prints is what it signed: every amount and count of the
//! paper is read back and compared with the archived request, on a day
//! with everything in it.

#![expect(
    clippy::unwrap_used,
    reason = "test code: a failed setup is the test's failure"
)]

use std::time::Duration;

use pos_core::order::OrderType;
use pos_core::user::UserRole;
use pos_engine::commands::auth::do_set_pin;
use pos_engine::commands::checkout::{CheckoutPaymentMethod, do_checkout};
use pos_engine::commands::discount::{
    DiscountInput, DiscountKind, DiscountReason, DiscountTarget, do_apply_discount,
};
use pos_engine::commands::financial::{DrawerAfter, MoneyDirection, do_money_in_out};
use pos_engine::commands::invoice::do_sign_invoice_fiscal;
use pos_engine::commands::order::{
    AddOrderLineInput, CreateOrderInput, do_add_order_line, do_create_order, do_list_order_lines,
    do_remove_order_line,
};
use pos_engine::commands::payment_correction::do_correct_payment;
use pos_engine::commands::refund::{RefundItem, do_refund_checkout};
use pos_engine::commands::report::{do_generate_x_report, do_generate_z_report};
use pos_engine::commands::tables::{do_sign_pre_bill, do_sign_table_order};
use pos_engine_testkit::acts::{OPERATOR, PIN};
use pos_engine_testkit::devices::PrinterSink;
use pos_engine_testkit::fdm_drop::LossyFdm;
use pos_engine_testkit::harness::TestApp;
use pos_fiscal::payment::PaymentMethod;
use serde_json::{Value, json};

const COLLEAGUE: &str = "12345678958";

fn order(app: &TestApp, by: &str, table: Option<i32>, lines: &[(i64, i32)]) -> i64 {
    let order_id = do_create_order(
        &app.state,
        CreateOrderInput {
            order_type: if table.is_some() {
                OrderType::DineIn
            } else {
                OrderType::Takeaway
            },
            table_number: table,
            user_insz: by.into(),
        },
    )
    .unwrap()
    .id;
    for &(menu_item_id, quantity) in lines {
        do_add_order_line(
            &app.state,
            AddOrderLineInput {
                order_id,
                menu_item_id,
                quantity,
                modifiers_json: None,
                unit_price_cents: None,
            },
        )
        .unwrap();
    }
    order_id
}

async fn pay(app: &TestApp, order_id: i64, method: CheckoutPaymentMethod) -> i64 {
    let paid = do_checkout(&app.state, order_id, method).await.unwrap();
    assert!(paid.success, "{:?}", paid.error);
    paid.fiscal_event_id.unwrap()
}

/// Four VAT rates, two users, cash and card, a discount, a refund, a
/// corrected payment, an invoice, money in and out, a pre-bill, a training
/// sale.
async fn a_full_day(app: &TestApp) {
    let me = || OPERATOR.to_string();
    let pin = || Some(PIN.to_string());
    use CheckoutPaymentMethod::{Card, Cash};

    let sold = pay(
        app,
        order(app, OPERATOR, None, &[(1, 2), (2, 1), (3, 3)]),
        Cash,
    )
    .await;
    let on_card = pay(app, order(app, OPERATOR, Some(3), &[(1, 1), (4, 2)]), Card).await;
    let discounted = order(app, OPERATOR, None, &[(2, 2)]);
    let input = DiscountInput {
        target: DiscountTarget::Order,
        kind: DiscountKind::Percent,
        value: Some(10),
        reason_code: DiscountReason::CommercialGesture,
        reason_text: None,
    };
    do_apply_discount(&app.state, discounted, input, me(), pin())
        .await
        .unwrap();
    let invoiced = pay(app, discounted, Cash).await;
    let one = RefundItem {
        line_id: None,
        menu_item_id: 3,
        quantity: 1,
    };
    let back = do_refund_checkout(&app.state, sold, vec![one], me())
        .await
        .unwrap();
    assert!(back.success, "{:?}", back.error);
    let fixed = do_correct_payment(&app.state, on_card, 0, PaymentMethod::Cash, me(), pin())
        .await
        .unwrap();
    assert!(fixed.success, "{:?}", fixed.error);
    app.enable_peppol_section();
    let customer = app.save_customer("BE0308357159", "Client Test SRL");
    let invoice = do_sign_invoice_fiscal(&app.state, vec![invoiced], customer, me())
        .await
        .unwrap();
    assert!(invoice.success, "{:?}", invoice.error);
    for (cents, direction) in [(10_000, MoneyDirection::In), (2_500, MoneyDirection::Out)] {
        let moved = do_money_in_out(
            &app.state,
            me(),
            cents,
            direction,
            "fond_de_caisse".into(),
            DrawerAfter::Leave,
        )
        .await
        .unwrap();
        assert!(moved.success, "{:?}", moved.error);
    }
    let table = order(app, OPERATOR, Some(7), &[(1, 1)]);
    do_sign_pre_bill(&app.state, table).await.unwrap();
    // A dish the kitchen has, taken off again and never paid for.
    let corrected = order(app, OPERATOR, Some(8), &[(2, 1), (4, 1)]);
    do_sign_table_order(&app.state, corrected).await.unwrap();
    let line = do_list_order_lines(&app.state, corrected).unwrap()[1].id;
    do_remove_order_line(&app.state, line).unwrap();
    pay(app, corrected, Card).await;

    app.login_as(COLLEAGUE, UserRole::Admin);
    pay(app, order(app, COLLEAGUE, None, &[(1, 5)]), Card).await;
    app.state.config.lock().unwrap().training_mode = true;
    pay(app, order(app, COLLEAGUE, None, &[(2, 4)]), Cash).await;
    app.state.config.lock().unwrap().training_mode = false;
    app.login_as(OPERATOR, UserRole::Admin);
}

async fn app() -> (TestApp, LossyFdm, PrinterSink) {
    let fdm = LossyFdm::start().await;
    let app = TestApp::new().await;
    app.use_lossy_fdm(&fdm);
    app.login_as(COLLEAGUE, UserRole::Admin);
    app.login_as(OPERATOR, UserRole::Admin);
    do_set_pin(&app.state, OPERATOR.into(), PIN.into(), None).unwrap();
    app.state
        .db
        .lock()
        .unwrap()
        .execute_batch(
            "INSERT INTO categories (id, sort_order, active) VALUES (1, 0, 1);
             INSERT INTO menu_items (id, category_id, price_cents, vat_code, sort_order, active)
             VALUES (1, 1, 1210, 'A', 0, 1), (2, 1, 2000, 'B', 1, 1),
                    (3, 1, 530, 'C', 2, 1), (4, 1, 700, 'D', 3, 1);",
        )
        .unwrap();
    let printer = PrinterSink::start().await;
    app.set_printer(&printer.addr);
    (app, fdm, printer)
}

/// The rows of a paper, spaces squeezed.
fn rows(paper: &str) -> Vec<String> {
    paper
        .lines()
        .map(|l| l.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|l| !l.is_empty())
        .collect()
}

/// An amount as the paper writes it: -5.3 is "-5,30".
fn eur(amount: &Value) -> String {
    format!("{:.2}", amount.as_f64().unwrap() + 0.0).replace('.', ",")
}

fn array(value: &Value) -> &[Value] {
    value.as_array().map_or(&[], Vec::as_slice)
}

fn sum(amounts: impl Iterator<Item = f64>) -> String {
    eur(&json!((amounts.sum::<f64>() * 100.0).round() / 100.0))
}

/// The amount rows of `paper` (the ones that end on "12,34") must be
/// `expected`, in any order: none missing, none more.
fn assert_amounts(paper: &str, mut expected: Vec<String>) {
    let is_amount = |row: &String| {
        row.rsplit_once(',').is_some_and(|(before, cents)| {
            cents.len() == 2
                && cents.chars().all(|c| c.is_ascii_digit())
                && before.ends_with(|c: char| c.is_ascii_digit())
        })
    };
    let mut printed: Vec<String> = rows(paper).into_iter().filter(is_amount).collect();
    printed.sort();
    expected.sort();
    assert_eq!(printed, expected, "{paper}");
}

fn method(id: &str) -> &'static str {
    match id {
        "1" => "Especes",
        "2" => "Carte",
        other => panic!("method {other}"),
    }
}

/// The amount rows of the turnover report that signed `request`.
fn turnover_rows(request: &Value) -> Vec<String> {
    let t = &request["turnover"];
    let mut rows = Vec::new();
    for tx in array(&t["transactions"]) {
        let (count, amount) = (&tx["ticketCount"], eur(&tx["amount"]));
        let label = match tx["eventLabel"].as_str().unwrap() {
            "N" => "Event N Ventes",
            "P" => "Event P Pro forma",
            "T" => {
                rows.push(format!("Tickets de formation {count} {amount}"));
                "Event T Formation"
            }
            other => panic!("label {other}"),
        };
        rows.push(format!("{label} {count} {amount}"));
    }
    if !array(&t["transactions"])
        .iter()
        .any(|tx| tx["eventLabel"] == "T")
    {
        rows.push("Tickets de formation 0 0,00".into());
    }
    let vats = array(&t["vats"]);
    for v in vats {
        rows.push(format!(
            "{}% {} {} {}",
            v["rate"].as_f64().unwrap(),
            eur(&v["taxableAmount"]),
            eur(&v["vatAmount"]),
            eur(&v["totalAmount"])
        ));
    }
    let of = |field: &str| sum(vats.iter().map(|v| v[field].as_f64().unwrap()));
    rows.push(format!(
        "Total {} {} {}",
        of("taxableAmount"),
        of("vatAmount"),
        of("totalAmount")
    ));
    for d in array(&t["departments"]) {
        let name = d["departmentName"].as_str().unwrap();
        rows.push(format!("{name} {}", eur(&d["amount"])));
    }
    let negative = |reason: &str| {
        let of_reason = array(&t["negQuantities"])
            .iter()
            .filter(|n| n["negQuantityReason"] == reason);
        let count: i64 = of_reason
            .clone()
            .map(|n| n["negQuantityCount"].as_i64().unwrap())
            .sum();
        (count, sum(of_reason.map(|n| n["amount"].as_f64().unwrap())))
    };
    // The corrections are an amount only (AM art. 29, v).
    rows.push(format!("Corrections {}", negative("CORRECTION").1));
    rows.push(match negative("REFUND") {
        (0, amount) => format!("Remboursements {amount}"),
        (count, amount) => format!("Remboursements {count} {amount}"),
    });
    let reductions = array(&t["priceChanges"]);
    let reduced = sum(reductions
        .iter()
        .flat_map(|c| array(&c["amount"]))
        .map(|a| a["negative"].as_f64().unwrap()));
    rows.push("Reductions de lignes 0 0,00".into());
    rows.push(format!(
        "Reductions d'evenements {} {reduced}",
        reductions.len()
    ));
    for i in array(&t["invoices"]) {
        let number = i["invoiceNo"].as_str().unwrap();
        rows.push(format!("Facture nr. {number} {}", eur(&i["amount"])));
    }
    let payments = || {
        array(&t["payments"]).iter().flat_map(|p| {
            array(&p["amount"])
                .iter()
                .map(move |a| (p["id"].as_str().unwrap(), a))
        })
    };
    let mut corrections = 0;
    let mut corrected = 0.0;
    for (id, a) in payments().filter(|(_, a)| a["type"] == "PAYMENT") {
        rows.push(format!("{} {}", method(id), eur(&a["totalAmount"])));
        let up = a["positiveCorrections"].as_f64().unwrap();
        if up != 0.0 {
            corrections += a["correctionsCount"].as_i64().unwrap();
            corrected += up;
        }
    }
    let total_of = |kind: &str| {
        sum(payments()
            .filter(|(_, a)| a["type"] == kind)
            .map(|(_, a)| a["totalAmount"].as_f64().unwrap()))
    };
    rows.push(format!("Total des paiements {}", total_of("PAYMENT")));
    rows.push(format!("Arrondis {}", total_of("ROUNDING")));
    if corrections > 0 {
        let corrected = eur(&json!(corrected));
        rows.push(format!("Corrections de paiement {corrections} {corrected}"));
    }
    rows
}

/// The amount rows of the user report that signed `request`. The paper
/// also counts the payments of each user, which are not signed: they are
/// those of the `archive`'s sales.
fn user_rows(request: &Value, archive: &[(String, Value)]) -> Vec<String> {
    let mut rows = Vec::new();
    let users = array(&request["users"]);
    for user in users {
        let id = user["employeeId"].as_str().unwrap();
        rows.push(format!("INSZ {id} {}", eur(&user["totalAmount"])));
        for p in array(&user["payments"]) {
            let used = archive
                .iter()
                .filter(|(label, r)| label == "N" && r["employeeId"] == id)
                .flat_map(|(_, r)| array(&r["financials"]))
                .filter(|f| f["id"] == p["id"] && f["amountType"] == "PAYMENT")
                .count();
            let total = &p["amount"][0]["totalAmount"];
            let method = method(p["id"].as_str().unwrap());
            rows.push(format!("{method} ({used}x) {}", eur(total)));
        }
    }
    let total = sum(users.iter().map(|u| u["totalAmount"].as_f64().unwrap()));
    rows.push(format!("TOTAL {total}"));
    rows
}

/// `(label, request)` of the archive, oldest first.
fn archive(app: &TestApp) -> Vec<(String, Value)> {
    app.fiscal_events()
        .into_iter()
        .map(|e| {
            let request = serde_json::from_str(&e.event_data_json.unwrap()).unwrap();
            (e.event_type, request)
        })
        .collect()
}

/// The first and last FDM event of the period, on `paper`.
fn assert_fdm_range(paper: &str, request: &Value) {
    let device = &request["fdmDevices"][0];
    for (label, counter) in [
        ("Premier", &device["firstTotalCounter"]),
        ("Dernier", &device["lastTotalCounter"]),
    ] {
        assert!(
            rows(paper)
                .iter()
                .any(|r| r.starts_with(&format!("{label} {counter} 20"))),
            "{label} {counter}\n{paper}"
        );
    }
}

/// The last `count` papers, oldest first, once they came out.
async fn last_papers(printer: &PrinterSink, before: usize, count: usize) -> Vec<String> {
    for _ in 0..60 {
        if printer.rendered().len() >= before + count {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let papers = printer.rendered().split_off(before);
    assert_eq!(papers.len(), count);
    papers
}

#[tokio::test]
async fn every_amount_of_a_z_is_the_signed_one() {
    let (app, _fdm, printer) = app().await;
    a_full_day(&app).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    let before = printer.rendered().len();
    let z = do_generate_z_report(&app.state, OPERATOR.into())
        .await
        .unwrap();
    assert!(z.success, "{:?}", z.error);
    let papers = last_papers(&printer, before, 2).await;
    let archive = archive(&app);
    let [.., (_, turnover), (_, users)] = &archive[..] else {
        panic!("two reports");
    };
    // The day has what the comparison is about.
    let t = &turnover["turnover"];
    assert_eq!(array(&t["vats"]).len(), 4);
    assert_eq!(array(&t["negQuantities"]).len(), 2);
    assert_eq!(array(&t["invoices"]).len(), 1);
    assert_eq!(array(&users["users"]).len(), 2);

    assert_amounts(&papers[0], turnover_rows(turnover));
    assert_fdm_range(&papers[0], turnover);
    assert_amounts(&papers[1], user_rows(users, &archive));
    assert_fdm_range(&papers[1], users);
}

/// More cash given back than taken: the total takes the negative line in.
#[tokio::test]
async fn a_negative_payment_line_counts_in_the_total() {
    let (app, _fdm, printer) = app().await;
    let sale = order(&app, OPERATOR, Some(3), &[(1, 1), (3, 1)]);
    let sale = pay(&app, sale, CheckoutPaymentMethod::Card).await;
    let one = RefundItem {
        line_id: None,
        menu_item_id: 3,
        quantity: 1,
    };
    // Back in cash, whatever paid for it.
    let back = do_refund_checkout(&app.state, sale, vec![one], OPERATOR.into())
        .await
        .unwrap();
    assert!(back.success, "{:?}", back.error);
    tokio::time::sleep(Duration::from_millis(300)).await;
    let before = printer.rendered().len();
    let x = do_generate_x_report(&app.state, OPERATOR.into())
        .await
        .unwrap();
    assert!(x.success, "{:?}", x.error);
    let paper = last_papers(&printer, before, 1).await.remove(0);
    assert!(
        rows(&paper).contains(&"Especes -5,30".to_string()),
        "{paper}"
    );
    assert_amounts(&paper, turnover_rows(&archive(&app).pop().unwrap().1));
}
