//! The amounts the Vue UI computes before the engine signs them (the cash
//! rounding of the change due, the preview of a percent discount) are
//! checked against the engine with the cases the UI's own test reads
//! (`ui/src/utils/fixtures/amountCases.json`, `amountCases.test.ts`), so
//! the two cannot drift apart.

#![expect(
    clippy::unwrap_used,
    reason = "test code: a failed setup is the test's failure"
)]

use pos_engine_testkit as common;

use common::*;
use serde_json::Value;

use pos_core::order::OrderType;
use pos_core::user::UserRole;
use pos_engine::commands::discount::{
    DiscountInput, DiscountKind, DiscountReason, DiscountTarget, do_apply_discount,
};
use pos_engine::commands::order::{
    AddOrderLineInput, CreateOrderInput, do_add_order_line, do_create_order, do_get_order,
};

const MANAGER: &str = "12345678958";
const PIN: &str = "4321";

fn cases(name: &str) -> Vec<Value> {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../ui/src/utils/fixtures/amountCases.json"
    );
    let all: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    all[name].as_array().unwrap().clone()
}

fn int(case: &Value, field: &str) -> i64 {
    case[field].as_i64().unwrap()
}

#[test]
fn the_ui_cash_rounding_is_the_signed_one() {
    let cases = cases("cashRounding");
    assert_ne!(cases.len(), 0, "no cases read");
    for case in cases {
        let cents = int(&case, "cents");
        assert_eq!(
            cents + pos_fiscal::ticket::round_to_5_cents(cents),
            int(&case, "rounded"),
            "{case}"
        );
    }
}

#[tokio::test]
async fn the_ui_percent_preview_is_the_applied_discount() {
    let app = TestApp::new().await;
    app.use_admission_mock().await;
    app.login_as(MANAGER, UserRole::Admin);
    pos_engine::commands::auth::do_set_pin(&app.state, MANAGER.into(), PIN.into(), None).unwrap();
    let cases = cases("percentDiscount");
    assert_ne!(cases.len(), 0, "no cases read");
    {
        let db = app.state.db.lock().unwrap();
        db.execute_batch("INSERT INTO categories (id, sort_order, active) VALUES (1, 0, 1);")
            .unwrap();
        for (i, case) in cases.iter().enumerate() {
            db.execute(
                "INSERT INTO menu_items (id, category_id, price_cents, vat_code, kitchen_printer, sort_order, active)
                 VALUES (?1, 1, ?2, 'A', 0, ?1, 1)",
                rusqlite::params![i64::try_from(i).unwrap() + 1, int(case, "net")],
            )
            .unwrap();
        }
    }
    for (i, case) in cases.iter().enumerate() {
        let order = do_create_order(
            &app.state,
            CreateOrderInput {
                order_type: OrderType::Takeaway,
                table_number: None,
                user_insz: MANAGER.into(),
            },
        )
        .unwrap()
        .id;
        do_add_order_line(
            &app.state,
            AddOrderLineInput {
                order_id: order,
                menu_item_id: i64::try_from(i).unwrap() + 1,
                quantity: 1,
                modifiers_json: None,
                unit_price_cents: None,
            },
        )
        .unwrap();
        do_apply_discount(
            &app.state,
            order,
            DiscountInput {
                target: DiscountTarget::Order,
                kind: DiscountKind::Percent,
                value: Some(int(case, "percent")),
                reason_code: DiscountReason::CommercialGesture,
                reason_text: None,
            },
            MANAGER.into(),
            Some(PIN.into()),
        )
        .await
        .unwrap();
        let total = do_get_order(&app.state, order).unwrap().total_cents;
        assert_eq!(int(case, "net") - total, int(case, "discount"), "{case}");
    }
}
