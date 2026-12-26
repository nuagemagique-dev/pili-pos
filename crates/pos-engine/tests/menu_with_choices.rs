//! A menu whose dishes the customer picks (a starter, a dish with a
//! supplement): one product at one VAT rate, its
//! choices in its name. From the order to the Z, each paper and each signed
//! event must carry the same choices and the same amount.
//!
//! A menu with a drink at another rate is a composite product, which the till
//! does not offer (`spf_e2e_fixtures.rs`,
//! `a_menu_is_one_product_at_one_rate`).

#![cfg(feature = "hubrise")]
#![expect(
    clippy::unwrap_used,
    reason = "test code: a failed setup is the test's failure"
)]

use pos_core::order::OrderType;
use pos_core::user::UserRole;
use pos_engine::commands::checkout::{CheckoutPaymentMethod, do_checkout};
use pos_engine::commands::copy::do_copy_ticket;
use pos_engine::commands::errors;
use pos_engine::commands::modifiers::{AddWithModifiersInput, do_add_order_line_with_modifiers};
use pos_engine::commands::order::{CreateOrderInput, do_create_order};
use pos_engine::commands::refund::{RefundItem, do_refund_checkout};
use pos_engine::commands::report::do_generate_z_report;
use pos_engine::commands::tables::do_sign_table_order;
use pos_engine_testkit::{PrinterSink, TestApp, one_line};
use serde_json::Value;

const MANAGER: &str = "12345678958";
const MENU: i64 = 1;
const SOUP: i64 = 11;
const SALAD: i64 = 12;
const SASHIMI: i64 = 21;
const NAMED: &str = "Menu midi (Soupe miso, Sashimi)";

/// Menu midi 18,00 B: one starter (soup or salad), one dish (maki, or
/// sashimi for 2,00 more).
async fn app() -> (TestApp, PrinterSink) {
    let app = TestApp::new().await;
    app.use_admission_mock().await;
    app.login_as(MANAGER, UserRole::Admin);
    app.state
        .db
        .lock()
        .unwrap()
        .execute_batch(
            "INSERT INTO categories (id, sort_order, active) VALUES (1, 0, 1);
             INSERT INTO menu_items (id, category_id, price_cents, vat_code, kitchen_printer,
                sort_order, active) VALUES (1, 1, 1800, 'B', 1, 0, 1);
             INSERT INTO modifier_groups (id, min_select, max_select, menu_item_id, sort_order)
                VALUES (1, 1, 1, 1, 0), (2, 1, 1, 1, 1);
             INSERT INTO modifiers (id, group_id, price_cents, sort_order) VALUES
                (11, 1, 0, 0), (12, 1, 0, 1), (20, 2, 0, 0), (21, 2, 200, 1);
             INSERT INTO translations (entity_type, entity_id, field, lang, value) VALUES
                ('menu_item', 1, 'name', 'fr', 'Menu midi'),
                ('modifier_group', 1, 'name', 'fr', 'Entrée'),
                ('modifier_group', 2, 'name', 'fr', 'Plat'),
                ('modifier', 11, 'name', 'fr', 'Soupe miso'),
                ('modifier', 12, 'name', 'fr', 'Salade'),
                ('modifier', 20, 'name', 'fr', 'Maki'),
                ('modifier', 21, 'name', 'fr', 'Sashimi');",
        )
        .unwrap();
    let printer = PrinterSink::start().await;
    app.set_printer(&printer.addr);
    (app, printer)
}

fn add(app: &TestApp, order_id: i64, quantity: i32, choices: &[i64]) -> Result<i64, String> {
    do_add_order_line_with_modifiers(
        &app.state,
        &AddWithModifiersInput {
            order_id,
            menu_item_id: MENU,
            quantity,
            modifier_ids: choices.to_vec(),
        },
    )
    .map(|l| l.id)
}

fn table(app: &TestApp) -> i64 {
    do_create_order(
        &app.state,
        CreateOrderInput {
            order_type: OrderType::DineIn,
            table_number: Some(4),
            user_insz: MANAGER.into(),
        },
    )
    .unwrap()
    .id
}

fn requests(app: &TestApp) -> Vec<Value> {
    app.fiscal_events()
        .iter()
        .map(|e| serde_json::from_str(e.event_data_json.as_deref().unwrap()).unwrap())
        .collect()
}

/// `(name, quantity, unit price, VAT labels, total)` of the only line.
fn only_line(request: &Value) -> (String, f64, f64, Vec<String>, f64) {
    let lines = request["transaction"]["transactionLines"]
        .as_array()
        .unwrap();
    assert_eq!(lines.len(), 1, "{lines:?}");
    let product = &lines[0]["mainProduct"];
    let labels = product["vats"].as_array().unwrap().iter();
    (
        product["productName"].as_str().unwrap().into(),
        product["quantity"].as_f64().unwrap(),
        product["unitPrice"].as_f64().unwrap(),
        labels
            .map(|v| v["label"].as_str().unwrap().into())
            .collect(),
        lines[0]["lineTotal"].as_f64().unwrap(),
    )
}

fn line(quantity: f64, total: f64) -> (String, f64, f64, Vec<String>, f64) {
    (NAMED.into(), quantity, 20.0, vec!["B".into()], total)
}

/// The papers printed since `before`, once `count` more came out.
async fn papers(printer: &PrinterSink, before: usize, count: usize) -> Vec<String> {
    for _ in 0..60 {
        if printer.rendered().len() >= before + count {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    let new = printer.rendered().split_off(before);
    assert_eq!(new.len(), count, "{new:#?}");
    new.iter().map(|p| one_line(p)).collect()
}

#[tokio::test]
async fn a_menu_keeps_its_choices_from_the_kitchen_to_the_z() {
    let (app, printer) = app().await;
    let order = table(&app);
    add(&app, order, 2, &[SOUP, SASHIMI]).unwrap();

    do_sign_table_order(&app.state, order).await.unwrap();
    let slip = papers(&printer, 0, 1).await.remove(0);
    for word in ["Menu midi", "Soupe miso", "Sashimi"] {
        assert!(slip.contains(word), "{word}: {slip}");
    }

    let sold = do_checkout(&app.state, order, CheckoutPaymentMethod::Card)
        .await
        .unwrap();
    assert!(sold.success, "{:?}", sold.error);
    let sale = sold.fiscal_event_id.unwrap();
    let ticket = papers(&printer, 1, 1).await.remove(0);
    assert!(ticket.contains("40,00 B"), "{ticket}");

    let one = RefundItem {
        line_id: None,
        menu_item_id: MENU,
        quantity: 1,
    };
    let back = do_refund_checkout(&app.state, sale, vec![one], MANAGER.into())
        .await
        .unwrap();
    assert!(back.success, "{:?}", back.error);
    let refund = papers(&printer, 2, 1).await.remove(0);
    assert!(refund.contains("-20,00 B"), "{refund}");

    let copied = do_copy_ticket(&app.state, sale, MANAGER.into())
        .await
        .unwrap();
    assert!(copied.success, "{:?}", copied.error);
    let copy = papers(&printer, 3, 1).await.remove(0);
    assert!(copy.contains("40,00 B"), "{copy}");
    for paper in [&ticket, &refund, &copy] {
        assert!(paper.contains(NAMED), "{paper}");
    }

    let z = do_generate_z_report(&app.state, MANAGER.into())
        .await
        .unwrap();
    assert!(z.success, "{:?}", z.error);

    let signed = requests(&app);
    // P, N, N (refund), C, then the two reports of the Z.
    assert_eq!(signed.len(), 6);
    assert_eq!(only_line(&signed[0]), line(2.0, 40.0));
    assert_eq!(only_line(&signed[1]), line(2.0, 40.0));
    assert_eq!(only_line(&signed[2]), line(-1.0, -20.0));
    let vats = signed[4]["turnover"]["vats"].as_array().unwrap();
    assert_eq!(vats.len(), 1, "one rate: {vats:?}");
    assert_eq!(
        (&vats[0]["label"], vats[0]["totalAmount"].as_f64()),
        (&Value::from("B"), Some(20.0))
    );
}

/// A menu is sold complete: a missing choice, or two in place of one, never
/// reaches the order.
#[tokio::test]
async fn a_menu_is_never_sold_with_a_choice_missing() {
    let (app, _printer) = app().await;
    let order = table(&app);
    for choices in [&[][..], &[SOUP], &[SASHIMI], &[SOUP, SALAD, SASHIMI]] {
        let refused = add(&app, order, 1, choices).unwrap_err();
        assert!(
            refused.starts_with(errors::hubrise::MODIFIER_COUNT),
            "{choices:?}: {refused}"
        );
    }
    assert!(add(&app, order, 1, &[SALAD, SASHIMI]).is_ok());
}

/// Two customers, two choices: two lines, each with its own.
#[tokio::test]
async fn the_same_menu_with_other_choices_is_another_line() {
    let (app, _printer) = app().await;
    let order = table(&app);
    add(&app, order, 1, &[SOUP, SASHIMI]).unwrap();
    add(&app, order, 1, &[SALAD, SASHIMI]).unwrap();
    let sold = do_checkout(&app.state, order, CheckoutPaymentMethod::Cash)
        .await
        .unwrap();
    assert!(sold.success, "{:?}", sold.error);
    let request = requests(&app).pop().unwrap();
    let names: Vec<&str> = request["transaction"]["transactionLines"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| l["mainProduct"]["productName"].as_str().unwrap())
        .collect();
    assert_eq!(names, [NAMED, "Menu midi (Salade, Sashimi)"]);
}
