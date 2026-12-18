//! The refund preview (`refund_preview`): the amount the refund dialog
//! shows is the one the refund signs, discounts and cash rounding
//! included, and the quantity left of each line is what a refund may
//! still take.
//!
//! - a sale with a till discount: preview and signed refund agree, for
//!   the whole sale and for a part of its undiscounted lines;
//! - the remaining quantities after a partial refund;
//! - the preview's refusals are the refund's, and it writes nothing.
//!
//! Events are signed by the admission image's mock FDM.

#![cfg(feature = "hubrise")]
#![expect(
    clippy::unwrap_used,
    reason = "test code: a failed setup is the test's failure"
)]

use pos_engine_testkit as common;

use common::*;
use serde_json::Value;

use pos_core::order::OrderType;
use pos_core::user::UserRole;
use pos_engine::commands::checkout::{CheckoutPaymentMethod, do_checkout};
use pos_engine::commands::discount::{
    DiscountInput, DiscountKind, DiscountReason, DiscountTarget, do_apply_discount,
};
use pos_engine::commands::errors;
use pos_engine::commands::order::{
    AddOrderLineInput, CreateOrderInput, do_add_order_line, do_create_order,
};
use pos_engine::commands::refund::{
    RefundItem, RefundPreview, do_refund_checkout, do_refund_preview,
};

const MANAGER: &str = "12345678958";
const PIN: &str = "4321";

/// Catalogue: 1 Sake 6,50 A, 2 Maki 12,00 B, 5 3,33 A.
async fn world() -> TestApp {
    let app = TestApp::new().await;
    app.use_admission_mock().await;
    app.login_as(MANAGER, UserRole::Admin);
    pos_engine::commands::auth::do_set_pin(&app.state, MANAGER.into(), PIN.into(), None).unwrap();
    app.state
        .db
        .lock()
        .unwrap()
        .execute_batch(
            "INSERT INTO categories (id, sort_order, active) VALUES (1, 0, 1);
             INSERT INTO menu_items (id, category_id, price_cents, vat_code, kitchen_printer, sort_order, active) VALUES
                (1, 1, 650, 'A', 0, 0, 1),
                (2, 1, 1200, 'B', 0, 1, 1),
                (5, 1, 333, 'A', 0, 2, 1);",
        )
        .unwrap();
    app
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

async fn discount(
    app: &TestApp,
    order: i64,
    target: DiscountTarget,
    kind: DiscountKind,
    value: Option<i64>,
) {
    do_apply_discount(
        &app.state,
        order,
        DiscountInput {
            target,
            kind,
            value,
            reason_code: DiscountReason::CommercialGesture,
            reason_text: None,
        },
        MANAGER.into(),
        Some(PIN.into()),
    )
    .await
    .unwrap();
}

async fn sell(app: &TestApp, order: i64) -> i64 {
    let r = do_checkout(&app.state, order, CheckoutPaymentMethod::Cash)
        .await
        .unwrap();
    assert!(r.success, "{:?}", r.error);
    r.fiscal_event_id.unwrap()
}

fn item(line_id: i64, menu_item_id: i64, quantity: i32) -> RefundItem {
    RefundItem {
        menu_item_id,
        quantity,
        line_id: Some(line_id),
    }
}

fn cents(v: &Value) -> i64 {
    pos_core::money::cents_from_eur(v.as_f64().expect("an amount"))
}

/// (transaction total, rounding, cash out) of the last signed request.
fn signed_refund(app: &TestApp) -> (i64, i64, i64) {
    let event = app.fiscal_events().pop().expect("the signed refund");
    let request: Value = serde_json::from_str(event.event_data_json.as_deref().unwrap()).unwrap();
    let financials = request["financials"].as_array().unwrap();
    let rounding = financials
        .iter()
        .filter(|f| f["amountType"] == "ROUNDING")
        .map(|f| cents(&f["amount"]))
        .sum::<i64>();
    let paid: i64 = financials.iter().map(|f| cents(&f["amount"])).sum();
    (
        cents(&request["transaction"]["transactionTotal"]),
        rounding,
        -paid,
    )
}

/// Rows of the tables a refund order writes: a preview must leave them as they were.
fn written_rows(app: &TestApp) -> (i64, i64, i64) {
    let db = app.state.db.lock().unwrap();
    let count = |table: &str| -> i64 {
        db.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))
            .unwrap()
    };
    (
        count("orders"),
        count("order_lines"),
        count("order_price_changes"),
    )
}

fn preview(app: &TestApp, event: i64, items: Vec<RefundItem>) -> RefundPreview {
    do_refund_preview(&app.state, event, items).unwrap()
}

fn remaining(p: &RefundPreview, line_id: i64) -> i32 {
    p.lines
        .iter()
        .find(|l| l.line_id == line_id)
        .unwrap()
        .remaining_quantity
}

#[tokio::test]
async fn the_preview_of_a_discounted_sale_is_its_signed_refund() {
    let app = world().await;
    let o = takeaway(&app);
    let sake = add(&app, o, 1, 2);
    let maki = add(&app, o, 2, 1);
    // 10 % off 25,00: the button used to read 25,00, the refund signs 22,50.
    discount(
        &app,
        o,
        DiscountTarget::Order,
        DiscountKind::Percent,
        Some(10),
    )
    .await;
    let event = sell(&app, o).await;

    let before = written_rows(&app);
    let whole = vec![item(sake, 1, 2), item(maki, 2, 1)];
    let p = preview(&app, event, whole);
    assert_eq!(p.error, None);
    assert_eq!(written_rows(&app), before, "a preview writes nothing");
    assert_eq!(p.total_cents, -2250);
    assert_eq!(p.cash_out_cents, 2250);
    let gross: i64 = p.items.iter().map(|i| i.gross_cents).sum();
    let discounts: i64 = p.items.iter().map(|i| i.discount_cents).sum();
    assert_eq!((gross, discounts), (2500, -250));

    // A part of a discounted line: the refund's own refusal.
    let part = preview(&app, event, vec![item(sake, 1, 1)]);
    assert!(
        part.error
            .as_deref()
            .unwrap()
            .starts_with(errors::hubrise::REFUND_DISCOUNTED_LINE),
        "{:?}",
        part.error
    );
    assert_eq!((part.total_cents, part.cash_out_cents), (0, 0));
    assert_eq!(written_rows(&app), before);

    let r = do_refund_checkout(
        &app.state,
        event,
        vec![item(sake, 1, 2), item(maki, 2, 1)],
        MANAGER.into(),
    )
    .await
    .unwrap();
    assert!(r.success, "{:?}", r.error);
    assert_eq!(
        signed_refund(&app),
        (p.total_cents, p.rounding_cents, p.cash_out_cents)
    );

    // Everything went back.
    let after = preview(&app, event, Vec::new());
    assert_eq!((remaining(&after, sake), remaining(&after, maki)), (0, 0));
}

#[tokio::test]
async fn partial_previews_match_the_signed_partial_refunds() {
    let app = world().await;
    let o = takeaway(&app);
    let sake = add(&app, o, 1, 3);
    let maki = add(&app, o, 2, 1);
    let small = add(&app, o, 5, 2);
    // The maki is offered: a discount on that line only.
    discount(
        &app,
        o,
        DiscountTarget::Line { line_id: maki },
        DiscountKind::Free,
        None,
    )
    .await;
    let event = sell(&app, o).await;

    let start = preview(&app, event, Vec::new());
    assert_eq!(start.error, None);
    assert_eq!(
        (
            remaining(&start, sake),
            remaining(&start, maki),
            remaining(&start, small)
        ),
        (3, 1, 2)
    );

    // 2 sake + 1 at 3,33 = 16,33, paid back 16,35 in cash.
    let items = || vec![item(sake, 1, 2), item(small, 5, 1)];
    let p = preview(&app, event, items());
    assert_eq!(p.error, None);
    assert_eq!(p.total_cents, -1633);
    assert_eq!(p.cash_out_cents, 1635);
    let r = do_refund_checkout(&app.state, event, items(), MANAGER.into())
        .await
        .unwrap();
    assert!(r.success, "{:?}", r.error);
    assert_eq!(
        signed_refund(&app),
        (p.total_cents, p.rounding_cents, p.cash_out_cents)
    );

    // What is left after the first refund.
    let left = preview(&app, event, Vec::new());
    assert_eq!(
        (
            remaining(&left, sake),
            remaining(&left, maki),
            remaining(&left, small)
        ),
        (1, 1, 1)
    );

    // More than is left: the refund's own refusal, nothing written.
    let before = written_rows(&app);
    let over = preview(&app, event, vec![item(sake, 1, 2)]);
    assert!(
        over.error
            .as_deref()
            .unwrap()
            .starts_with(errors::REFUND_EXCEEDS_SOLD),
        "{:?}",
        over.error
    );
    assert_eq!(written_rows(&app), before);

    // The second partial refund, the offered maki included (refunded at 0).
    let items = || vec![item(sake, 1, 1), item(maki, 2, 1), item(small, 5, 1)];
    let p = preview(&app, event, items());
    // A part of the sale already went back: the offered line can't go now.
    assert!(
        p.error
            .as_deref()
            .unwrap()
            .starts_with(errors::hubrise::REFUND_DISCOUNTED_LINE),
        "{:?}",
        p.error
    );
    let items = || vec![item(sake, 1, 1), item(small, 5, 1)];
    let p = preview(&app, event, items());
    assert_eq!(p.error, None);
    assert_eq!(p.total_cents, -983);
    let r = do_refund_checkout(&app.state, event, items(), MANAGER.into())
        .await
        .unwrap();
    assert!(r.success, "{:?}", r.error);
    assert_eq!(
        signed_refund(&app),
        (p.total_cents, p.rounding_cents, p.cash_out_cents)
    );
}

#[tokio::test]
async fn the_preview_is_for_managers_and_refuses_training() {
    let app = world().await;
    let o = takeaway(&app);
    let sake = add(&app, o, 1, 1);
    let event = sell(&app, o).await;

    app.state.config.lock().unwrap().training_mode = true;
    let p = preview(&app, event, vec![item(sake, 1, 1)]);
    assert_eq!(
        p.error.as_deref(),
        Some(pos_engine::commands::refund::ERR_REFUND_IN_TRAINING)
    );
    assert_eq!(p.lines.len(), 1);
    app.state.config.lock().unwrap().training_mode = false;

    app.login_as("84022899837", UserRole::Waiter);
    assert!(do_refund_preview(&app.state, event, Vec::new()).is_err());
}
