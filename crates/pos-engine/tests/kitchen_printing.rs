//! The kitchen printing switch (`commands/kitchen_printing.rs`): on by
//! default, off stops every bar / kitchen slip without touching the
//! signed events, the sale ticket or the order flow, and turning it back
//! on does not print what the kitchen already got.

#![expect(
    clippy::unwrap_used,
    reason = "test code: a failed setup is the test's failure"
)]

use pos_engine_testkit as common;

use common::*;

use pos_core::order::OrderType;
use pos_core::user::UserRole;
use pos_engine::commands::bar_slip::SlipOutcome;
use pos_engine::commands::errors;
use pos_engine::commands::kitchen_printing::{do_get_kitchen_printing, do_set_kitchen_printing};
use pos_engine::commands::order::{
    AddOrderLineInput, CreateOrderInput, do_add_order_line, do_create_order,
};
use pos_engine::commands::print::do_check_kitchen_printer;
use pos_engine::commands::tables::do_sign_table_order;

const MANAGER: &str = "12345678958";
const WAITER: &str = "85073100155";

async fn app() -> (TestApp, LossyFdm, PrinterSink) {
    let fdm = LossyFdm::start().await;
    let app = TestApp::new().await;
    app.use_lossy_fdm(&fdm);
    let printer = PrinterSink::start().await;
    app.set_printer(&printer.addr);
    app.login_as(MANAGER, UserRole::Admin);
    app.state
        .db
        .lock()
        .unwrap()
        .execute_batch(
            "INSERT INTO categories (id, sort_order, active) VALUES (1, 0, 1);
             INSERT INTO menu_items (id, category_id, price_cents, vat_code, kitchen_printer, sort_order, active) VALUES
                (1, 1, 1200, 'B', 1, 0, 1);
             INSERT INTO translations (entity_type, entity_id, field, lang, value) VALUES
                ('menu_item', 1, 'name', 'fr', 'Maki saumon');",
        )
        .unwrap();
    (app, fdm, printer)
}

fn table_order(app: &TestApp, table: i32) -> i64 {
    let order = do_create_order(
        &app.state,
        CreateOrderInput {
            order_type: OrderType::DineIn,
            table_number: Some(table),
            user_insz: MANAGER.into(),
        },
    )
    .unwrap()
    .id;
    do_add_order_line(
        &app.state,
        AddOrderLineInput {
            order_id: order,
            menu_item_id: 1,
            quantity: 2,
            modifiers_json: None,
            unit_price_cents: None,
        },
    )
    .unwrap();
    order
}

#[tokio::test]
async fn kitchen_printing_is_on_until_a_manager_switches_it_off() {
    let (app, _fdm, _printer) = app().await;
    assert_eq!(do_get_kitchen_printing(&app.state), Ok(true));
    assert_eq!(do_set_kitchen_printing(&app.state, false), Ok(false));
    assert_eq!(do_get_kitchen_printing(&app.state), Ok(false));

    // A waiter reads it but may not change it; every change is logged.
    app.login_as(WAITER, UserRole::Waiter);
    assert_eq!(do_get_kitchen_printing(&app.state), Ok(false));
    let refused = do_set_kitchen_printing(&app.state, true).unwrap_err();
    assert!(refused.starts_with(errors::FORBIDDEN), "{refused}");
    let logged: i64 = app
        .state
        .db
        .lock()
        .unwrap()
        .query_row(
            "SELECT COUNT(*) FROM owner_settings_log WHERE key = 'kitchen_printing'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(logged, 1);

    // The login screen reads it before anyone is logged in.
    app.logout();
    assert_eq!(do_get_kitchen_printing(&app.state), Ok(false));
}

#[tokio::test]
async fn off_the_order_is_signed_but_no_slip_prints_and_on_again_prints_only_new_lines() {
    let (app, _fdm, printer) = app().await;
    do_set_kitchen_printing(&app.state, false).unwrap();
    assert_eq!(do_check_kitchen_printer(&app.state).await, Ok(None));

    let order = table_order(&app, 4);
    assert_eq!(
        do_sign_table_order(&app.state, order).await.unwrap(),
        SlipOutcome::NothingToPrint
    );
    // The P ORDER is signed as usual.
    assert!(
        app.fiscal_events()
            .iter()
            .any(|e| e.event_type == "P" && e.order_id == Some(order))
    );
    assert_eq!(printer.bar_slips().len(), 0);

    // Back on: the lines already handled are not printed again.
    do_set_kitchen_printing(&app.state, true).unwrap();
    let second = table_order(&app, 5);
    assert_eq!(
        do_sign_table_order(&app.state, second).await.unwrap(),
        SlipOutcome::Printed
    );
    let slips = printer.settle_slips(1).await;
    assert_eq!(slips.len(), 1, "{slips:?}");
    assert_eq!(
        do_sign_table_order(&app.state, order).await.unwrap(),
        SlipOutcome::NothingToPrint
    );
}
