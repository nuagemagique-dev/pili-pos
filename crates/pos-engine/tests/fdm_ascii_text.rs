//! Plain ASCII text in every FDM request, and the same text on the
//! ticket (`pos_fiscal::text`).
//!
//! The SPF verification tool and the FDM description disagree on how an
//! accented letter is hashed: until the SPF says which rule counts, the
//! POS sends no character outside printable ASCII. The printed ticket
//! uses the same folding, so the customer reads what the FDM signed.
//!
//! - a sale of accented products, in an accented category, paid in cash:
//!   the request sent, the archived request and the FDM's echo hold only
//!   printable ASCII, with the folded names;
//! - the receipt prints the folded names, never the accented ones;
//! - a Chinese name is signed and printed in pinyin, the same in both;
//! - the order (P) and pre-bill events of a table are folded too.

#![expect(
    clippy::unwrap_used,
    reason = "test code: a failed setup is the test's failure"
)]

use pos_engine_testkit as common;

use common::*;

use pos_core::order::OrderType;
use pos_core::user::UserRole;
use pos_engine::commands::checkout::{CheckoutPaymentMethod, do_checkout};
use pos_engine::commands::order::{
    AddOrderLineInput, CreateOrderInput, do_add_order_line, do_create_order,
};
use pos_engine::commands::tables::{do_sign_pre_bill, do_sign_table_order};

const MANAGER: &str = "12345678958";

async fn app() -> (TestApp, LossyFdm) {
    let fdm = LossyFdm::start().await;
    let app = TestApp::new().await;
    app.use_lossy_fdm(&fdm);
    app.login_as(MANAGER, UserRole::Admin);
    app.state
        .db
        .lock()
        .unwrap()
        .execute_batch(
            "INSERT INTO categories (id, sort_order, active) VALUES (1, 0, 1);
             INSERT INTO menu_items (id, category_id, price_cents, vat_code, kitchen_printer, sort_order, active) VALUES
                (1, 1, 650, 'A', 1, 0, 1),
                (2, 1, 1200, 'B', 1, 1, 1),
                (3, 1, 800, 'B', 1, 2, 1);
             INSERT INTO translations (entity_type, entity_id, field, lang, value) VALUES
                ('category', 1, 'name', 'fr', 'Entrées & desserts'),
                ('menu_item', 1, 'name', 'fr', 'Crème brûlée'),
                ('menu_item', 2, 'name', 'fr', 'Bœuf « teriyaki »'),
                ('menu_item', 3, 'name', 'fr', 'Gyoza 餃子');",
        )
        .unwrap();
    (app, fdm)
}

fn order(app: &TestApp, order_type: OrderType, table: Option<i32>) -> i64 {
    do_create_order(
        &app.state,
        CreateOrderInput {
            order_type,
            table_number: table,
            user_insz: MANAGER.into(),
        },
    )
    .unwrap()
    .id
}

fn add(app: &TestApp, order: i64, item: i64) {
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
    .unwrap();
}

fn is_plain(text: &str) -> bool {
    text.bytes().all(|b| (0x20..0x7F).contains(&b))
}

/// Every string in `value`, keys included.
fn strings(value: &serde_json::Value, out: &mut Vec<String>) {
    match value {
        serde_json::Value::String(s) => out.push(s.clone()),
        serde_json::Value::Array(items) => items.iter().for_each(|v| strings(v, out)),
        serde_json::Value::Object(map) => {
            for (k, v) in map {
                out.push(k.clone());
                strings(v, out);
            }
        }
        _ => {}
    }
}

fn product_names(variables: &serde_json::Value) -> Vec<String> {
    let mut names = Vec::new();
    for input in variables.as_object().unwrap().values() {
        for line in input["transaction"]["transactionLines"]
            .as_array()
            .into_iter()
            .flatten()
        {
            names.push(line["mainProduct"]["productName"].as_str().unwrap().into());
            assert_eq!(
                line["mainProduct"]["departmentName"], "Entrees & desserts",
                "{line}"
            );
        }
    }
    names
}

#[tokio::test]
async fn a_sale_is_signed_and_printed_without_accents() {
    let (app, fdm) = app().await;
    let printer = PrinterSink::start().await;
    app.set_printer(&printer.addr);

    let sale = order(&app, OrderType::Takeaway, None);
    for item in [1, 2, 3] {
        add(&app, sale, item);
    }
    assert!(
        do_checkout(&app.state, sale, CheckoutPaymentMethod::Cash)
            .await
            .unwrap()
            .success
    );

    // On the wire: printable ASCII only, no `\u` escape either.
    let sent = fdm.sent_op("signSale");
    assert_eq!(sent.len(), 1);
    assert!(is_plain(&sent[0].body), "{}", sent[0].body);
    assert!(!sent[0].body.contains("\\u"), "{}", sent[0].body);
    let names = product_names(&sent[0].variables());
    assert_eq!(
        names,
        ["Creme brulee", "Boeuf \" teriyaki \"", "Gyoza Jiao Zi"]
    );
    let mut texts = Vec::new();
    strings(&sent[0].variables(), &mut texts);
    assert!(texts.iter().all(|t| is_plain(t)), "{texts:?}");

    // In the archive: the request and the FDM's answer.
    for event in app.fiscal_events() {
        let request = event.event_data_json.as_deref().unwrap_or_default();
        let response = event.fdm_response_json.as_deref().unwrap_or_default();
        assert!(is_plain(request), "{request}");
        assert!(is_plain(response), "{response}");
        assert!(!request.contains("Crème") && !request.contains("Bœuf"));
    }

    // On paper: the names as signed.
    let receipts: Vec<String> = printer
        .rendered()
        .into_iter()
        .filter(|d| d.contains("Creme brulee"))
        .collect();
    assert!(!receipts.is_empty(), "{:?}", printer.rendered());
    for receipt in &receipts {
        for signed in &names {
            assert!(receipt.contains(signed.as_str()), "{signed} in\n{receipt}");
        }
    }
    for document in printer.rendered() {
        for accented in ["Crème", "brûlée", "Bœuf", "«", "餃"] {
            assert!(!document.contains(accented), "{accented} in\n{document}");
        }
    }
}

#[tokio::test]
async fn the_order_and_the_pre_bill_of_a_table_are_signed_without_accents() {
    let (app, fdm) = app().await;
    let table = order(&app, OrderType::DineIn, Some(4));
    add(&app, table, 1);
    add(&app, table, 2);
    do_sign_table_order(&app.state, table).await.unwrap();
    do_sign_pre_bill(&app.state, table).await.unwrap();
    assert!(
        do_checkout(&app.state, table, CheckoutPaymentMethod::Cash)
            .await
            .unwrap()
            .success
    );

    for op in ["signOrder", "signPreBill", "signSale"] {
        let sent = fdm.sent_op(op);
        assert!(!sent.is_empty(), "{op}");
        for s in sent {
            assert!(is_plain(&s.body), "{op}: {}", s.body);
            let names = product_names(&s.variables());
            assert!(
                names
                    .iter()
                    .all(|n| n == "Creme brulee" || n == "Boeuf \" teriyaki \""),
                "{op}: {names:?}"
            );
        }
    }
    for event in app.fiscal_events() {
        let request = event.event_data_json.as_deref().unwrap_or_default();
        assert!(is_plain(request), "{request}");
    }
}
