//! One tap on a name once clocked in (`commands::staff_switch`).
//!
//! - off by default, and then every PIN is asked as before;
//! - on, the PIN or the badge of the day opens the next sessions of an
//!   employee on shift, managers included, and stands in for the PIN of a
//!   discount, a sale closed unpaid, a payment correction and the training
//!   mode;
//! - someone not on shift, on shift since the day before, clocked in by a
//!   manager, or whose PIN or badge a manager changed, types the PIN again;
//! - setting a PIN, linking a badge and ending a shift always ask for it;
//! - every event names the person of the session it was signed in: the
//!   order on screen is registered by the one who leaves, before the next
//!   session opens, and nothing switches during a card payment.

#![cfg(feature = "hubrise")]
#![expect(
    clippy::unwrap_used,
    reason = "test code: a failed setup is the test's failure"
)]

use std::time::Duration;

use pos_engine_testkit as common;

use common::*;

use pos_core::order::OrderType;
use pos_core::user::UserRole;
use pos_db::queries::eft::{NewPayment, insert_sent};
use pos_engine::commands::access::{ERR_FORBIDDEN, ERR_NOT_LOGGED_IN};
use pos_engine::commands::auth::{
    CreateUserInput, do_create_user, do_login, do_logout, do_set_pin,
};
use pos_engine::commands::badges::{
    BadgeOutcomeKind, BadgeSettingsInput, do_badge_tap, do_link_badge, do_revoke_badge,
    do_set_badge_settings,
};
use pos_engine::commands::checkout::{CheckoutPaymentMethod, do_checkout};
use pos_engine::commands::discount::{
    DiscountInput, DiscountKind, DiscountReason, DiscountTarget, do_apply_discount,
    do_remove_discount,
};
use pos_engine::commands::errors;
use pos_engine::commands::order::{
    AddOrderLineInput, CreateOrderInput, do_add_order_line, do_create_order,
};
use pos_engine::commands::payment_correction::do_correct_payment;
use pos_engine::commands::session::{do_lock_session, do_set_active_order};
use pos_engine::commands::settings::do_set_training_mode;
use pos_engine::commands::social::{
    do_clock_in_employee, do_clock_out_employee, do_end_shift, do_work_in, do_work_out,
};
use pos_engine::commands::staff_switch::{
    do_get_staff_switch, do_set_staff_switch, do_switch_user,
};
use pos_engine::commands::unpaid::do_close_unpaid;
use pos_fiscal::payment::PaymentMethod;

const MANAGER: &str = "12345678958";
const OTHER_MANAGER: &str = "94060242576";
const WAITER: &str = "84022899837";
const PIN: &str = "4321";
const OTHER_PIN: &str = "1111";
const WAITER_PIN: &str = "2222";

/// Two managers and a waiter, each with a PIN; nobody on shift, the
/// first manager logged in. The option is still off.
async fn world() -> TestApp {
    let mut app = TestApp::new().await;
    app.use_admission_mock().await;
    app.state.timers.badge_repeat = Duration::ZERO;
    app.login_as(MANAGER, UserRole::Admin);
    {
        let db = app.state.db.lock().unwrap();
        for (insz, role, pin) in [
            (MANAGER, "admin", PIN),
            (OTHER_MANAGER, "admin", OTHER_PIN),
            (WAITER, "waiter", WAITER_PIN),
        ] {
            db.execute(
                "INSERT INTO users (insz, name, role, active) VALUES (?1, ?1, ?2, 1)
                 ON CONFLICT(insz) DO NOTHING",
                [insz, role],
            )
            .unwrap();
            let hash = bcrypt::hash(pin, 4).unwrap();
            pos_db::queries::users::set_pin_hash(&db, insz, &hash).unwrap();
        }
        db.execute_batch(
            "INSERT INTO categories (id, sort_order, active) VALUES (1, 0, 1);
             INSERT INTO menu_items (id, category_id, price_cents, vat_code, sort_order, active)
             VALUES (1, 1, 1200, 'B', 0, 1);
             INSERT INTO translations (entity_type, entity_id, field, lang, value)
             VALUES ('menu_item', 1, 'name', 'fr', 'Maki saumon');",
        )
        .unwrap();
    }
    app
}

fn switch_on(app: &TestApp) {
    app.login_as(MANAGER, UserRole::Admin);
    assert!(do_set_staff_switch(&app.state, true).unwrap().enabled);
    app.logout();
}

/// Log in with the PIN and clock in, as the presence worker does.
async fn arrive(app: &TestApp, insz: &str, pin: &str) {
    do_login(&app.state, insz.into(), Some(pin.into())).unwrap();
    let signed = do_work_in(&app.state, insz.into()).await.unwrap();
    assert!(signed.success, "{:?}", signed.error);
}

/// The option on, the two managers and the waiter on shift, the first
/// manager in session.
async fn service() -> TestApp {
    let app = world().await;
    switch_on(&app);
    arrive(&app, WAITER, WAITER_PIN).await;
    arrive(&app, OTHER_MANAGER, OTHER_PIN).await;
    arrive(&app, MANAGER, PIN).await;
    app
}

fn in_session(app: &TestApp) -> Option<String> {
    let session = app.state.session.lock().unwrap();
    session.as_ref().map(|u| u.insz.clone())
}

fn tap_login(app: &TestApp, insz: &str) -> Result<String, String> {
    do_login(&app.state, insz.into(), None).map(|u| u.insz)
}

fn order(app: &TestApp, table: Option<i32>, by: &str) -> i64 {
    let id = do_create_order(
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
    add_maki(app, id);
    id
}

fn add_maki(app: &TestApp, id: i64) {
    do_add_order_line(
        &app.state,
        AddOrderLineInput {
            order_id: id,
            menu_item_id: 1,
            quantity: 1,
            modifiers_json: None,
            unit_price_cents: None,
        },
    )
    .unwrap();
}

fn ten_percent() -> DiscountInput {
    DiscountInput {
        target: DiscountTarget::Order,
        kind: DiscountKind::Percent,
        value: Some(10),
        reason_code: DiscountReason::CommercialGesture,
        reason_text: None,
    }
}

fn signers(app: &TestApp) -> Vec<(String, String)> {
    let db = app.state.db.lock().unwrap();
    let mut stmt = db
        .prepare(
            "SELECT event_type, user_insz, event_data_json FROM fiscal_events
             WHERE event_type <> 'S' ORDER BY id",
        )
        .unwrap();
    stmt.query_map([], |r| {
        let archived: String = r.get(1)?;
        let sent: serde_json::Value =
            serde_json::from_str(&r.get::<_, String>(2)?).expect("the archived request");
        assert!(
            sent.to_string().contains(&archived),
            "the request names the archived person"
        );
        Ok((r.get(0)?, archived))
    })
    .unwrap()
    .collect::<Result<_, _>>()
    .unwrap()
}

// ───────────────────────────── the option ─────────────────────────────

#[tokio::test]
async fn off_by_default_every_pin_is_asked_as_before() {
    let app = world().await;
    let s = do_get_staff_switch(&app.state).unwrap();
    assert!(!s.enabled && s.ready.is_empty());

    arrive(&app, WAITER, WAITER_PIN).await;
    arrive(&app, MANAGER, PIN).await;
    assert_eq!(tap_login(&app, WAITER).unwrap_err(), errors::PIN_REQUIRED);
    assert_eq!(
        do_switch_user(&app.state, WAITER.into()).await.unwrap_err(),
        errors::STAFF_SWITCH_OFF
    );
    assert_eq!(in_session(&app).as_deref(), Some(MANAGER));

    let o = order(&app, None, MANAGER);
    let refused = do_apply_discount(&app.state, o, ten_percent(), MANAGER.into(), None).await;
    assert_eq!(refused.unwrap_err(), errors::PIN_REQUIRED);
    let unpaid = do_close_unpaid(&app.state, o, MANAGER, None).await.unwrap();
    assert_eq!(unpaid.error.as_deref(), Some(errors::PIN_REQUIRED));
    let correction =
        do_correct_payment(&app.state, 1, 0, PaymentMethod::Cash, MANAGER.into(), None)
            .await
            .unwrap();
    assert_eq!(correction.error.as_deref(), Some(errors::PIN_REQUIRED));
    assert_eq!(
        do_set_training_mode(&app.state, true, None).unwrap_err(),
        errors::PIN_REQUIRED
    );
    // One's own PIN is confirmed with the current one, option or not.
    assert_eq!(
        do_set_pin(&app.state, MANAGER.into(), "9999".into(), None).unwrap_err(),
        errors::PIN_REQUIRED
    );
    assert_eq!(
        do_set_pin(
            &app.state,
            MANAGER.into(),
            "9999".into(),
            Some("0000".into())
        )
        .unwrap_err(),
        errors::PIN_WRONG
    );
    do_set_pin(&app.state, MANAGER.into(), "9999".into(), Some(PIN.into())).unwrap();
    // The clock-out: the open session is enough.
    let out = do_work_out(&app.state, MANAGER.into()).await.unwrap();
    assert!(out.success);
}

#[tokio::test]
async fn only_a_manager_sets_the_option() {
    let app = world().await;
    app.login_as(WAITER, UserRole::Waiter);
    assert_eq!(
        do_set_staff_switch(&app.state, true).unwrap_err(),
        ERR_FORBIDDEN
    );
    app.logout();
    assert_eq!(
        do_set_staff_switch(&app.state, true).unwrap_err(),
        ERR_NOT_LOGGED_IN
    );
    switch_on(&app);
    let by: String = app
        .state
        .db
        .lock()
        .unwrap()
        .query_row("SELECT changed_by FROM owner_settings_log", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(by, MANAGER);
}

#[tokio::test]
async fn switched_on_during_the_service_nobody_types_again() {
    let app = world().await;
    arrive(&app, WAITER, WAITER_PIN).await;
    arrive(&app, MANAGER, PIN).await;
    let s = do_set_staff_switch(&app.state, true).unwrap();
    assert_eq!(s.ready, [WAITER, MANAGER]);
    // Switched off, the PIN is back at once.
    do_set_staff_switch(&app.state, false).unwrap();
    assert_eq!(tap_login(&app, WAITER).unwrap_err(), errors::PIN_REQUIRED);
}

// ───────────────────────────── who one tap logs in ─────────────────────

#[tokio::test]
async fn after_a_lock_one_tap_logs_in_managers_included() {
    let app = service().await;
    do_lock_session(&app.state).await.unwrap();
    assert_eq!(in_session(&app), None);
    assert_eq!(tap_login(&app, MANAGER).unwrap(), MANAGER);
    do_logout(&app.state).unwrap();
    assert_eq!(tap_login(&app, WAITER).unwrap(), WAITER);
}

#[tokio::test]
async fn someone_not_on_shift_types_the_pin() {
    let app = world().await;
    switch_on(&app);
    // The PIN alone, without the clock-in, is not enough.
    do_login(&app.state, WAITER.into(), Some(WAITER_PIN.into())).unwrap();
    assert_eq!(tap_login(&app, WAITER).unwrap_err(), errors::PIN_REQUIRED);
    arrive(&app, MANAGER, PIN).await;
    assert_eq!(
        do_switch_user(&app.state, OTHER_MANAGER.into())
            .await
            .unwrap_err(),
        errors::PIN_REQUIRED
    );
    assert_eq!(in_session(&app).as_deref(), Some(MANAGER));
    assert_eq!(do_get_staff_switch(&app.state).unwrap().ready, [MANAGER]);
}

#[tokio::test]
async fn a_clock_in_by_a_manager_does_not_replace_the_pin() {
    let app = world().await;
    switch_on(&app);
    arrive(&app, MANAGER, PIN).await;
    let r = do_clock_in_employee(&app.state, WAITER.into())
        .await
        .unwrap();
    assert!(r.success);
    assert_eq!(tap_login(&app, WAITER).unwrap_err(), errors::PIN_REQUIRED);
    // Typed once, it holds for the rest of the shift.
    do_login(&app.state, WAITER.into(), Some(WAITER_PIN.into())).unwrap();
    assert_eq!(tap_login(&app, WAITER).unwrap(), WAITER);
}

#[tokio::test]
async fn a_shift_left_open_from_the_day_before_asks_again() {
    let app = service().await;
    // Move the end of the business day: now belongs to another day.
    let now = chrono::Timelike::hour(&pos_fiscal::event::now_in_belgium());
    {
        let mut config = app.state.config.lock().unwrap();
        config.day_end_hour = if now < config.day_end_hour {
            0
        } else {
            now + 1
        };
    }
    assert_eq!(tap_login(&app, WAITER).unwrap_err(), errors::PIN_REQUIRED);
    assert_eq!(
        do_switch_user(&app.state, WAITER.into()).await.unwrap_err(),
        errors::PIN_REQUIRED
    );
    assert_eq!(
        do_get_staff_switch(&app.state).unwrap().ready,
        Vec::<String>::new()
    );
}

#[tokio::test]
async fn a_clock_out_ends_it_whoever_registered_it() {
    let app = service().await;
    let r = do_clock_out_employee(&app.state, WAITER.into())
        .await
        .unwrap();
    assert!(r.success);
    assert_eq!(tap_login(&app, WAITER).unwrap_err(), errors::PIN_REQUIRED);
    // Back on shift by a manager's hand: still the PIN.
    do_clock_in_employee(&app.state, WAITER.into())
        .await
        .unwrap();
    assert_eq!(tap_login(&app, WAITER).unwrap_err(), errors::PIN_REQUIRED);

    let r = do_end_shift(&app.state, MANAGER.into(), Some(PIN.into()))
        .await
        .unwrap();
    assert!(r.success);
    assert_eq!(tap_login(&app, MANAGER).unwrap_err(), errors::PIN_REQUIRED);
}

#[tokio::test]
async fn a_pin_set_by_a_manager_is_typed_once() {
    let app = service().await;
    do_set_pin(&app.state, WAITER.into(), "7777".into(), Some(PIN.into())).unwrap();
    assert_eq!(tap_login(&app, WAITER).unwrap_err(), errors::PIN_REQUIRED);
    do_login(&app.state, WAITER.into(), Some("7777".into())).unwrap();
    assert_eq!(tap_login(&app, WAITER).unwrap(), WAITER);
}

#[tokio::test]
async fn an_employee_without_a_pin_switches_as_they_log_in() {
    let app = service().await;
    app.login_as(MANAGER, UserRole::Admin);
    do_create_user(
        &app.state,
        CreateUserInput {
            insz: "85073003328".into(),
            name: "Sans PIN".into(),
            role: "waiter".into(),
            ..Default::default()
        },
    )
    .unwrap();
    let to = do_switch_user(&app.state, "85073003328".into())
        .await
        .unwrap();
    assert_eq!(to.insz, "85073003328");
}

// ───────────────────────────── what still asks for the PIN ─────────────

#[tokio::test]
async fn a_tap_never_changes_a_pin_nor_ends_a_shift() {
    let app = service().await;
    do_switch_user(&app.state, WAITER.into()).await.unwrap();

    let own = |current: Option<&str>| {
        do_set_pin(
            &app.state,
            WAITER.into(),
            "7777".into(),
            current.map(Into::into),
        )
    };
    assert_eq!(own(None).unwrap_err(), errors::PIN_REQUIRED);
    assert_eq!(own(Some("0000")).unwrap_err(), errors::PIN_WRONG);
    own(Some(WAITER_PIN)).unwrap();

    assert_eq!(
        do_work_out(&app.state, WAITER.into()).await.unwrap_err(),
        errors::PIN_REQUIRED
    );
    assert_eq!(
        do_end_shift(&app.state, WAITER.into(), None)
            .await
            .unwrap_err(),
        errors::PIN_REQUIRED
    );
    let out = do_end_shift(&app.state, WAITER.into(), Some("7777".into()))
        .await
        .unwrap();
    assert!(out.success);

    // A manager who came by a tap types their PIN to give someone else one.
    assert_eq!(tap_login(&app, MANAGER).unwrap(), MANAGER);
    assert_eq!(
        do_set_pin(&app.state, WAITER.into(), "8888".into(), None).unwrap_err(),
        errors::PIN_REQUIRED
    );
}

// ───────────────────────────── badges ─────────────────────────────

const T_MANAGER: &str = "04A1B2C6";

fn badge_login(app: &TestApp) {
    app.login_as(MANAGER, UserRole::Admin);
    do_set_badge_settings(
        &app.state,
        BadgeSettingsInput {
            reader: "usb".into(),
            login_enabled: true,
            wedge_max_gap_ms: 50,
            wedge_min_len: 6,
            wedge_max_len: 32,
        },
    )
    .unwrap();
    assert_eq!(
        do_link_badge(&app.state, MANAGER.into(), T_MANAGER.into(), None).unwrap_err(),
        errors::PIN_REQUIRED
    );
    do_link_badge(
        &app.state,
        MANAGER.into(),
        T_MANAGER.into(),
        Some(PIN.into()),
    )
    .unwrap();
    app.logout();
}

#[tokio::test]
async fn a_managers_badge_opens_the_session_with_the_option_only() {
    let app = world().await;
    badge_login(&app);
    let scan = || do_badge_tap(&app.state, T_MANAGER.into(), false);
    assert_eq!(
        scan().await.unwrap().kind,
        BadgeOutcomeKind::PinRequired,
        "off: a manager types the PIN"
    );
    switch_on(&app);
    assert_eq!(scan().await.unwrap().kind, BadgeOutcomeKind::LoggedIn);
    assert_eq!(in_session(&app).as_deref(), Some(MANAGER));
    assert!(
        do_work_in(&app.state, MANAGER.into())
            .await
            .unwrap()
            .success
    );
    do_logout(&app.state).unwrap();
    assert_eq!(tap_login(&app, MANAGER).unwrap(), MANAGER);

    // The badge removed, the PIN is asked again.
    do_revoke_badge(&app.state, MANAGER.into()).unwrap();
    assert_eq!(tap_login(&app, MANAGER).unwrap_err(), errors::PIN_REQUIRED);
}

#[tokio::test]
async fn a_badge_clock_in_counts_as_the_pin() {
    let app = world().await;
    badge_login(&app);
    switch_on(&app);
    // Another manager works; the badge clocks its holder in.
    arrive(&app, OTHER_MANAGER, OTHER_PIN).await;
    let scan = do_badge_tap(&app.state, T_MANAGER.into(), false)
        .await
        .unwrap();
    assert_eq!(scan.kind, BadgeOutcomeKind::ClockIn);
    assert_eq!(in_session(&app).as_deref(), Some(OTHER_MANAGER));
    do_switch_user(&app.state, MANAGER.into()).await.unwrap();
    assert_eq!(in_session(&app).as_deref(), Some(MANAGER));
}

// ───────────────────────────── a manager's confirmations ───────────────

#[tokio::test]
async fn a_manager_on_shift_confirms_without_the_pin() {
    let app = service().await;
    // Came by a tap, never typed anything in this session.
    do_logout(&app.state).unwrap();
    tap_login(&app, MANAGER).unwrap();

    let o = order(&app, None, MANAGER);
    let r = do_apply_discount(&app.state, o, ten_percent(), MANAGER.into(), None)
        .await
        .unwrap();
    assert!(r.pin_reused);
    let r = do_remove_discount(&app.state, o, None, MANAGER.into(), None)
        .await
        .unwrap();
    assert!(r.pin_reused);
    let reused: Vec<bool> = {
        let db = app.state.db.lock().unwrap();
        pos_db::queries::till_discounts::list(&db, o)
            .unwrap()
            .into_iter()
            .map(|row| row.pin_reused)
            .collect()
    };
    assert_eq!(reused, [true, true], "the trail says no PIN was typed");

    let sale = do_checkout(&app.state, o, CheckoutPaymentMethod::Cash)
        .await
        .unwrap();
    assert!(sale.success, "{:?}", sale.error);
    let corrected = do_correct_payment(
        &app.state,
        sale.fiscal_event_id.unwrap(),
        0,
        PaymentMethod::Card,
        MANAGER.into(),
        None,
    )
    .await
    .unwrap();
    assert!(corrected.success, "{:?}", corrected.error);

    let o = order(&app, None, MANAGER);
    let unpaid = do_close_unpaid(&app.state, o, MANAGER, None).await.unwrap();
    assert!(unpaid.success, "{:?}", unpaid.error);

    // A PIN that is typed is still checked.
    let o = order(&app, None, MANAGER);
    let wrong = do_close_unpaid(&app.state, o, MANAGER, Some("0000"))
        .await
        .unwrap();
    assert_eq!(wrong.error.as_deref(), Some(errors::PIN_WRONG));
}

#[tokio::test]
async fn a_manager_on_shift_starts_the_training_mode_without_the_pin() {
    let app = service().await;
    assert!(do_set_training_mode(&app.state, true, None).unwrap());
}

#[tokio::test]
async fn a_waiter_gains_no_managers_right() {
    let app = service().await;
    do_switch_user(&app.state, WAITER.into()).await.unwrap();
    let o = order(&app, None, WAITER);
    let refused = do_apply_discount(&app.state, o, ten_percent(), WAITER.into(), None).await;
    assert_eq!(refused.unwrap_err(), ERR_FORBIDDEN);
    let unpaid = do_close_unpaid(&app.state, o, WAITER, None).await.unwrap();
    assert_eq!(unpaid.error.as_deref(), Some(ERR_FORBIDDEN));
    assert_eq!(
        do_set_training_mode(&app.state, true, None).unwrap_err(),
        ERR_FORBIDDEN
    );
}

// ───────────────────────────── the hand-over ─────────────────────────────

#[tokio::test]
async fn each_event_names_the_person_of_its_session() {
    let app = service().await;
    let o = order(&app, Some(4), MANAGER);
    do_set_active_order(&app.state, Some(o)).unwrap();

    let to = do_switch_user(&app.state, WAITER.into()).await.unwrap();
    assert_eq!(to.insz, WAITER);
    assert_eq!(in_session(&app).as_deref(), Some(WAITER));
    assert_eq!(
        signers(&app),
        [("P".to_string(), MANAGER.to_string())],
        "the order is registered by the one who took it"
    );

    // The waiter adds to the table and hands over: that P is the waiter's,
    // and the sale is the manager's who takes the money.
    add_maki(&app, o);
    do_set_active_order(&app.state, Some(o)).unwrap();
    do_switch_user(&app.state, OTHER_MANAGER.into())
        .await
        .unwrap();
    let sale = do_checkout(&app.state, o, CheckoutPaymentMethod::Cash)
        .await
        .unwrap();
    assert!(sale.success, "{:?}", sale.error);
    assert_eq!(
        signers(&app)[1..],
        [
            ("P".to_string(), WAITER.to_string()),
            ("N".to_string(), OTHER_MANAGER.to_string())
        ]
    );
}

#[tokio::test]
async fn a_tap_on_ones_own_name_changes_nothing() {
    let app = service().await;
    let o = order(&app, Some(4), MANAGER);
    do_set_active_order(&app.state, Some(o)).unwrap();
    do_switch_user(&app.state, MANAGER.into()).await.unwrap();
    assert_eq!(signers(&app), Vec::new());
}

#[tokio::test]
async fn an_order_the_fdm_refuses_keeps_the_session() {
    let app = service().await;
    let o = order(&app, Some(4), MANAGER);
    do_set_active_order(&app.state, Some(o)).unwrap();
    app.state.config.lock().unwrap().fdm_url = "http://127.0.0.1:9/graphql".into();
    do_switch_user(&app.state, WAITER.into()).await.unwrap_err();
    assert_eq!(in_session(&app).as_deref(), Some(MANAGER));
}

#[tokio::test]
async fn nobody_switches_during_a_card_payment() {
    let app = service().await;
    let o = order(&app, None, MANAGER);
    do_set_active_order(&app.state, Some(o)).unwrap();
    let id = insert_sent(
        &app.state.db.lock().unwrap(),
        &NewPayment {
            reference: "R1",
            order_id: o,
            terminal_kind: "ccv_opi",
            amount_cents: 1200,
            user_insz: MANAGER,
        },
    )
    .unwrap();
    let refused = || do_switch_user(&app.state, WAITER.into());
    assert_eq!(refused().await.unwrap_err(), errors::STAFF_SWITCH_PAYMENT);
    // An unknown outcome still belongs to the order on screen.
    app.state
        .db
        .lock()
        .unwrap()
        .execute(
            "UPDATE eft_payments SET status = 'unknown' WHERE id = ?1",
            [id],
        )
        .unwrap();
    assert_eq!(refused().await.unwrap_err(), errors::STAFF_SWITCH_PAYMENT);
    assert_eq!(in_session(&app).as_deref(), Some(MANAGER));
}

#[tokio::test]
async fn without_a_session_there_is_nothing_to_hand_over() {
    let app = service().await;
    do_logout(&app.state).unwrap();
    assert_eq!(
        do_switch_user(&app.state, WAITER.into()).await.unwrap_err(),
        ERR_NOT_LOGGED_IN
    );
}
