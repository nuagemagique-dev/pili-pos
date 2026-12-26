//! The service day helpers of the screens: the service settings (return to
//! the tables, waiting time), the cash that should be in the drawer, and how
//! a ticket was paid in the copy picker.
//!
//! Nothing here signs: the settings and the cash position never change what
//! reaches the FDM.

#![expect(
    clippy::unwrap_used,
    reason = "test code: a failed setup is the test's failure"
)]

use pos_engine_testkit as common;

use common::*;

use pos_core::user::UserRole;
use pos_db::queries::owner_settings;
use pos_engine::commands::access::{ERR_FORBIDDEN, ERR_NOT_LOGGED_IN};
use pos_engine::commands::auth::do_set_pin;
use pos_engine::commands::cash_position::do_get_cash_position;
use pos_engine::commands::checkout::{
    CheckoutPaymentMethod, PaymentPart, do_checkout, do_checkout_split,
};
use pos_engine::commands::copy::do_list_copyable_tickets;
use pos_engine::commands::financial::{DrawerAfter, MoneyDirection, do_money_in_out};
use pos_engine::commands::open_day::{OpenDay, do_get_open_day};
use pos_engine::commands::payment_correction::do_correct_payment;
use pos_engine::commands::refund::{RefundItem, do_refund_checkout};
use pos_engine::commands::report::do_generate_z_report;
use pos_engine::commands::service_settings::{
    KEY_SERVICE, ServiceSettings, do_get_service_settings, do_set_service_settings,
};
use pos_fiscal::payment::PaymentMethod;

const MANAGER: &str = "12345678958";
const WAITER: &str = "84022899837";
const PIN: &str = "4321";

async fn app() -> (TestApp, LossyFdm) {
    let fdm = LossyFdm::start().await;
    let app = TestApp::new().await;
    app.use_lossy_fdm(&fdm);
    app.login_as(MANAGER, UserRole::Admin);
    do_set_pin(&app.state, MANAGER.into(), PIN.into(), None).unwrap();
    (app, fdm)
}

async fn sale(app: &TestApp, cents: i64, method: CheckoutPaymentMethod) -> i64 {
    let order = app.order_of(cents);
    let r = do_checkout(&app.state, order, method).await.unwrap();
    assert!(r.success, "{:?}", r.error);
    r.fiscal_event_id.unwrap()
}

async fn movement(app: &TestApp, cents: i64, direction: MoneyDirection, reason: &str) {
    let r = do_money_in_out(
        &app.state,
        MANAGER.into(),
        cents,
        direction,
        reason.into(),
        DrawerAfter::Leave,
    )
    .await
    .unwrap();
    assert!(r.success, "{:?}", r.error);
}

async fn count(app: &TestApp, cents: i64) {
    movement(app, cents, MoneyDirection::Declaration, "Comptage").await;
}

fn expected(app: &TestApp) -> Option<i64> {
    do_get_cash_position(&app.state).unwrap().expected_cents
}

// ── Service settings ───────────────────────────────────────────────

#[tokio::test]
async fn the_settings_have_defaults_and_only_a_manager_changes_them() {
    let (app, _fdm) = app().await;
    assert_eq!(
        do_get_service_settings(&app.state).unwrap(),
        ServiceSettings {
            return_to_tables: true,
            table_wait_minutes: 30
        }
    );
    let input = ServiceSettings {
        return_to_tables: false,
        table_wait_minutes: 45,
    };
    assert_eq!(do_set_service_settings(&app.state, input).unwrap(), input);
    app.login_as(WAITER, UserRole::Waiter);
    assert_eq!(do_get_service_settings(&app.state).unwrap(), input);
    assert_eq!(
        do_set_service_settings(&app.state, ServiceSettings::default()).unwrap_err(),
        ERR_FORBIDDEN
    );
    app.logout();
    assert_eq!(
        do_get_service_settings(&app.state).unwrap_err(),
        ERR_NOT_LOGGED_IN
    );
    let db = app.state.db.lock().unwrap();
    assert_eq!(
        owner_settings::history(&db, KEY_SERVICE, 10).unwrap().len(),
        1
    );
}

#[tokio::test]
async fn the_waiting_time_is_zero_or_within_its_bounds() {
    let (app, _fdm) = app().await;
    let with = |table_wait_minutes| ServiceSettings {
        return_to_tables: true,
        table_wait_minutes,
    };
    for ok in [0, 5, 180] {
        do_set_service_settings(&app.state, with(ok)).unwrap();
    }
    for bad in [-1, 1, 4, 181] {
        assert_eq!(
            do_set_service_settings(&app.state, with(bad)).unwrap_err(),
            "service_settings_invalid|min=5|max=180"
        );
    }
    // The refusals left the last value alone.
    assert_eq!(
        do_get_service_settings(&app.state)
            .unwrap()
            .table_wait_minutes,
        180
    );
}

// ── Cash position ──────────────────────────────────────────────────

#[tokio::test]
async fn without_a_count_the_movements_are_known_but_not_the_expected_cash() {
    let (app, _fdm) = app().await;
    let empty = do_get_cash_position(&app.state).unwrap();
    assert_eq!(empty.cash_sales_cents, 0);
    assert_eq!((empty.counted_cents, empty.expected_cents), (None, None));

    sale(&app, 1000, CheckoutPaymentMethod::Cash).await;
    movement(&app, 5000, MoneyDirection::In, "Fond").await;
    let p = do_get_cash_position(&app.state).unwrap();
    assert_eq!(p.cash_sales_cents, 1000);
    assert_eq!(p.cash_in_cents, 5000);
    assert_eq!((p.counted_at, p.expected_cents), (None, None));
}

#[tokio::test]
async fn the_expected_cash_starts_at_the_last_count_and_ignores_cards() {
    let (app, _fdm) = app().await;
    // Before the count: already in what was counted.
    sale(&app, 9900, CheckoutPaymentMethod::Cash).await;
    count(&app, 20_000).await;
    assert_eq!(expected(&app), Some(20_000));

    sale(&app, 1000, CheckoutPaymentMethod::Cash).await;
    sale(&app, 7000, CheckoutPaymentMethod::Card).await;
    movement(&app, 2000, MoneyDirection::In, "Monnaie").await;
    movement(&app, 1500, MoneyDirection::Out, "Banque").await;
    let p = do_get_cash_position(&app.state).unwrap();
    assert_eq!(p.counted_cents, Some(20_000));
    assert!(p.counted_at.is_some());
    assert_eq!(p.cash_sales_cents, 1000);
    assert_eq!(p.cash_in_cents, 2000);
    assert_eq!(p.cash_out_cents, 1500);
    assert_eq!(p.expected_cents, Some(21_500));

    // A new count is the new start, whatever it found.
    count(&app, 21_000).await;
    assert_eq!(expected(&app), Some(21_000));
}

#[tokio::test]
async fn a_cash_sale_counts_what_was_really_taken_after_rounding() {
    let (app, _fdm) = app().await;
    count(&app, 0).await;
    // 11,52 is paid 11,50.
    sale(&app, 1152, CheckoutPaymentMethod::Cash).await;
    assert_eq!(expected(&app), Some(1150));
}

#[tokio::test]
async fn refunds_and_payment_corrections_move_the_expected_cash() {
    let (app, _fdm) = app().await;
    count(&app, 10_000).await;
    let refunded = sale(&app, 1000, CheckoutPaymentMethod::Cash).await;
    let item: i64 = app
        .state
        .db
        .lock()
        .unwrap()
        .query_row("SELECT MAX(menu_item_id) FROM order_lines", [], |r| {
            r.get(0)
        })
        .unwrap();
    let r = do_refund_checkout(
        &app.state,
        refunded,
        vec![RefundItem {
            menu_item_id: item,
            quantity: 1,
            line_id: None,
        }],
        MANAGER.into(),
    )
    .await
    .unwrap();
    assert!(r.success, "{:?}", r.error);
    assert_eq!(expected(&app), Some(10_000));

    // Signed as cash, really paid by card.
    let wrong = sale(&app, 3000, CheckoutPaymentMethod::Cash).await;
    assert_eq!(expected(&app), Some(13_000));
    let r = do_correct_payment(
        &app.state,
        wrong,
        0,
        PaymentMethod::Card,
        MANAGER.into(),
        Some(PIN.into()),
    )
    .await
    .unwrap();
    assert!(r.success, "{:?}", r.error);
    assert_eq!(expected(&app), Some(10_000));
}

#[tokio::test]
async fn a_z_does_not_empty_the_drawer() {
    let (app, _fdm) = app().await;
    count(&app, 10_000).await;
    sale(&app, 1000, CheckoutPaymentMethod::Cash).await;
    let z = do_generate_z_report(&app.state, MANAGER.into())
        .await
        .unwrap();
    assert!(z.success, "{:?}", z.error);
    sale(&app, 500, CheckoutPaymentMethod::Cash).await;
    assert_eq!(expected(&app), Some(11_500));
}

#[tokio::test]
async fn training_and_real_cash_never_mix() {
    let (app, _fdm) = app().await;
    count(&app, 10_000).await;
    app.state.config.lock().unwrap().training_mode = true;
    assert_eq!(expected(&app), None);
    count(&app, 100).await;
    sale(&app, 1000, CheckoutPaymentMethod::Cash).await;
    assert_eq!(expected(&app), Some(1100));
    app.state.config.lock().unwrap().training_mode = false;
    assert_eq!(expected(&app), Some(10_000));
}

#[tokio::test]
async fn reading_the_cash_position_is_for_managers_and_signs_nothing() {
    let (app, _fdm) = app().await;
    sale(&app, 1000, CheckoutPaymentMethod::Cash).await;
    let events = |app: &TestApp| -> i64 {
        let db = app.state.db.lock().unwrap();
        db.query_row("SELECT COUNT(*) FROM fiscal_events", [], |r| r.get(0))
            .unwrap()
    };
    let before = events(&app);
    do_get_cash_position(&app.state).unwrap();
    assert_eq!(events(&app), before);
    app.login_as(WAITER, UserRole::Waiter);
    assert_eq!(do_get_cash_position(&app.state).unwrap_err(), ERR_FORBIDDEN);
}

// ── The open day ───────────────────────────────────────────────────

/// Refund the whole of a sale made by [`sale`] just before.
async fn refund_last(app: &TestApp, sale: i64) {
    let menu_item_id: i64 = app
        .state
        .db
        .lock()
        .unwrap()
        .query_row("SELECT MAX(menu_item_id) FROM order_lines", [], |r| {
            r.get(0)
        })
        .unwrap();
    let item = RefundItem {
        menu_item_id,
        quantity: 1,
        line_id: None,
    };
    let r = do_refund_checkout(&app.state, sale, vec![item], MANAGER.into())
        .await
        .unwrap();
    assert!(r.success, "{:?}", r.error);
}

#[tokio::test]
async fn the_open_day_is_what_the_z_then_signs() {
    let (app, _fdm) = app().await;
    assert_eq!(do_get_open_day(&app.state).unwrap(), OpenDay::default());

    // 11,52 paid 11,50; a card sale; a refund; a cash sale moved to card.
    sale(&app, 1152, CheckoutPaymentMethod::Cash).await;
    sale(&app, 7000, CheckoutPaymentMethod::Card).await;
    let refunded = sale(&app, 1000, CheckoutPaymentMethod::Cash).await;
    refund_last(&app, refunded).await;
    let wrong = sale(&app, 3000, CheckoutPaymentMethod::Cash).await;
    let r = do_correct_payment(
        &app.state,
        wrong,
        0,
        PaymentMethod::Card,
        MANAGER.into(),
        Some(PIN.into()),
    )
    .await
    .unwrap();
    assert!(r.success, "{:?}", r.error);
    // Cash in and out of the drawer is no turnover.
    movement(&app, 5000, MoneyDirection::In, "Fond").await;
    let day = do_get_open_day(&app.state).unwrap();
    assert_eq!(
        day,
        OpenDay {
            ticket_count: 5,
            sales_cents: 11_152,
            cash_cents: 1150,
            card_cents: 10_000,
            other_cents: 0,
            rounding_cents: -2,
            has_events: true,
            has_drawer_count: false,
        }
    );
    count(&app, 6150).await;
    assert!(do_get_open_day(&app.state).unwrap().has_drawer_count);

    let z = do_generate_z_report(&app.state, MANAGER.into())
        .await
        .unwrap();
    assert!(z.success, "{:?}", z.error);
    let signed: serde_json::Value = {
        let db = app.state.db.lock().unwrap();
        let json: String = db
            .query_row(
                "SELECT event_data_json FROM fiscal_events
                 WHERE event_type = 'R' AND json_extract(event_data_json, '$.turnover') IS NOT NULL",
                [],
                |r| r.get(0),
            )
            .unwrap();
        serde_json::from_str(&json).unwrap()
    };
    let n = signed["turnover"]["transactions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["eventLabel"] == "N")
        .unwrap();
    assert_eq!(n["ticketCount"], day.ticket_count);
    assert_eq!(
        pos_fiscal::report_totals::cents(&n["amount"]),
        day.sales_cents
    );

    // The Z closed the day: the next one starts at nothing.
    assert_eq!(do_get_open_day(&app.state).unwrap(), OpenDay::default());
}

#[tokio::test]
async fn the_open_day_never_mixes_training_and_real_and_is_for_managers() {
    let (app, _fdm) = app().await;
    sale(&app, 1000, CheckoutPaymentMethod::Cash).await;
    count(&app, 1000).await;
    let real = do_get_open_day(&app.state).unwrap();
    app.state.config.lock().unwrap().training_mode = true;
    let empty = do_get_open_day(&app.state).unwrap();
    assert_eq!((empty.ticket_count, empty.has_drawer_count), (0, false));
    sale(&app, 2000, CheckoutPaymentMethod::Card).await;
    let training = do_get_open_day(&app.state).unwrap();
    assert_eq!((training.ticket_count, training.sales_cents), (1, 2000));
    assert_eq!((training.cash_cents, training.card_cents), (0, 2000));
    app.state.config.lock().unwrap().training_mode = false;
    assert_eq!(do_get_open_day(&app.state).unwrap(), real);
    app.login_as(WAITER, UserRole::Waiter);
    assert_eq!(do_get_open_day(&app.state).unwrap_err(), ERR_FORBIDDEN);
}

// ── Payment methods of a ticket ────────────────────────────────────

#[tokio::test]
async fn the_copy_picker_says_how_each_ticket_was_paid() {
    let (app, _fdm) = app().await;
    sale(&app, 1152, CheckoutPaymentMethod::Cash).await;
    sale(&app, 1000, CheckoutPaymentMethod::Card).await;
    let order = app.order_of(3000);
    let parts = [
        PaymentPart::of(PaymentMethod::Card, 1000),
        PaymentPart::cash(),
    ];
    let r = do_checkout_split(&app.state, order, &parts, None)
        .await
        .unwrap();
    assert!(r.success, "{:?}", r.error);
    let methods: Vec<_> = do_list_copyable_tickets(&app.state, None)
        .unwrap()
        .into_iter()
        .map(|t| t.payment_methods.join("+"))
        .collect();
    // Newest first; the rounding line of the cash sale adds nothing.
    assert_eq!(methods, ["card+cash", "card", "cash"]);
}
