//! The till next to its handhelds: its session, its screen, its terminal and
//! its printers are its own.

use std::sync::Arc;
use std::time::Duration;

use pos_engine::commands::checkout::{CheckoutPaymentMethod, do_checkout};
use pos_engine::commands::eft::{do_eft_abort, do_eft_pay};
use pos_engine::commands::handheld;
use pos_engine::commands::pin_grant::PinGrant;
use pos_engine::commands::session::do_set_active_order;
use pos_engine_testkit::{LossyFdm, TestApp, approval};
use pos_lan_types::{
    HardwareIdSource, IntentRequest, LoginRequest, PairRequest, ResultRequest, SendRequest,
};
use tokio::time::Instant;

use crate::support::*;

#[tokio::test]
async fn the_tills_session_screen_and_clock_are_untouched_by_a_handheld() {
    let (till, mut h) = Till::charging().await;
    let shown = till.till_adds(9, MAKI, 1);
    till.at_till(MANAGER);
    do_set_active_order(&till, Some(shown)).unwrap();
    let grants = till.session_rules.pin_grants();
    let hour = Duration::from_secs(3600);
    grants.give(PinGrant::new(MANAGER, shown, Instant::now(), hour));
    let activity = till.session_rules.last_activity();
    let device = till.config().device_id.clone();
    tokio::time::sleep(Duration::from_millis(5)).await;

    till.log_in(&mut h, CASHIER);
    let order = till.send(&h, 5, &[line(SAKE, 1)]).await.order.order_id;
    till.pre_bill(&h, &uuid(), order).await.unwrap();
    let reference = uuid();
    till.intent(&h, &reference, order, 650).await.unwrap();
    signed(till.result(&h, &reference, approved(650)).await.unwrap());
    handheld::logout(&till, &till.caller(&h)).unwrap();

    assert_eq!(till.till_user().unwrap().insz, MANAGER);
    assert_eq!(till.session_rules.active_order(), Some(shown));
    assert_eq!(till.session_rules.last_activity(), activity);
    assert!(grants.covers(MANAGER, shown, Instant::now()));
    assert_eq!(till.config().device_id, device);

    // What the till signs next is the till's.
    let sold = do_checkout(&till, shown, CheckoutPaymentMethod::Cash)
        .await
        .unwrap();
    assert!(sold.success, "{:?}", sold.error);
    let sales = till.requests("signSale");
    assert_eq!(sales[0]["deviceId"], HARDWARE);
    assert_eq!(sales[1]["deviceId"], device.as_str());
    assert_eq!(sales[1]["employeeId"], MANAGER);
    for request in till.requests("signOrder") {
        assert_eq!(request["deviceId"], HARDWARE);
    }
}

#[tokio::test]
async fn a_kitchen_slip_comes_out_at_the_tills_printer() {
    let (till, h) = Till::charging().await;
    let printer = pos_engine_testkit::PrinterSink::start().await;
    till.config().printer_address = Some(printer.addr.clone());
    let reply = till.send(&h, 5, &[line(SAKE, 1)]).await;
    assert_eq!(reply.kitchen_slip, pos_lan_types::SlipState::Printed);
    assert_eq!(printer.settle_slips(1).await.len(), 1);
    // Lines the sale registers itself get their slip as well.
    let order = reply.order.order_id;
    till.till_adds(5, MAKI, 1);
    let reference = uuid();
    till.intent(&h, &reference, order, 1852).await.unwrap();
    signed(till.result(&h, &reference, approved(1852)).await.unwrap());
    assert_eq!(printer.settle_slips(2).await.len(), 2);
    assert_eq!(printer.receipts(), Vec::<String>::new());
}

/// The scripted terminal of the till exists only in the test harness's app.
#[tokio::test]
async fn the_tills_terminal_and_a_handheld_take_cards_at_the_same_time() {
    let fdm = LossyFdm::start().await;
    let mut app = TestApp::new().await;
    app.use_lossy_fdm(&fdm);
    app.login_as(MANAGER, pos_core::user::UserRole::Admin);
    let terminal = app.link_terminal();
    let at_till = app.order_of(2200);
    let state = &app.state;
    let item = {
        let db = state.db.lock().unwrap();
        pos_db::handheld::ensure_schema(&db).unwrap();
        let hash = bcrypt::hash(PIN, 4).unwrap();
        pos_db::queries::users::set_pin_hash(&db, MANAGER, &hash).unwrap();
        db.query_row("SELECT id FROM menu_items", [], |r| r.get(0))
            .unwrap()
    };
    handheld::set_enabled(state, true).unwrap();
    handheld::set_provider(state, "worldline_tap", true).unwrap();
    let secret = handheld::begin_pairing(state, "Terrasse").unwrap().secret;
    let device = handheld::pair(
        state,
        &PairRequest {
            secret,
            hardware_id: HARDWARE.into(),
            hardware_id_source: HardwareIdSource::Typed,
            model: "V3H".into(),
            app_version: "1".into(),
        },
    )
    .unwrap();
    let caller = handheld::authenticate(state, &device.device_token, None).unwrap();
    let staff = handheld::staff(state, &caller).unwrap().staff;
    let name = {
        let db = state.db.lock().unwrap();
        pos_db::queries::users::get_user(&db, MANAGER)
            .unwrap()
            .unwrap()
            .name
    };
    let manager = staff.iter().find(|s| s.name == name).unwrap();
    let login = LoginRequest {
        staff_id: manager.staff_id.clone(),
        pin: PIN.into(),
    };
    let session = handheld::login(state, &caller, &login).unwrap();
    let caller =
        handheld::authenticate(state, &device.device_token, Some(&session.session_token)).unwrap();
    let request = SendRequest {
        request_id: uuid(),
        table_number: 5,
        lines: vec![line(item, 1)],
    };
    let order = handheld::send_order(state, &caller, &request)
        .await
        .unwrap()
        .order;

    // The handheld waits for its card; the till's terminal is free.
    let intent = IntentRequest {
        reference: uuid(),
        order_id: order.order_id,
        expected_cents: order.due_cents,
    };
    handheld::payment_intent(state, &caller, &intent)
        .await
        .unwrap();
    terminal.on_pay(Ok(approval(2200, "Bancontact", pos_eft::CardType::Debit)));
    let paid = do_eft_pay(state, at_till, 2200).await.unwrap();
    assert_eq!(paid.status, "approved");
    // Nothing of the till's to abort: the tap goes on, the terminal is not
    // called.
    let calls = terminal.calls().len();
    do_eft_abort(state).await.unwrap();
    assert_eq!(terminal.calls().len(), calls);
    let result = ResultRequest {
        result: approved(order.due_cents),
    };
    let reply = handheld::payment_result(state, &caller, &intent.reference, &result)
        .await
        .unwrap();
    signed(reply);
}

/// The server runs each call in a task of its own.
#[test]
fn the_functions_can_run_in_a_spawned_task() {
    fn sendable<F: Future + Send>(_: impl FnOnce(Arc<pos_engine::engine::Engine>) -> F) {}
    sendable(|e| async move { handheld::sign_clock_ins(&e).await });
    sendable(|e| async move { handheld::sweep(&e).await });
    sendable(|e| async move {
        let caller = handheld::authenticate(&e, "", None)?;
        handheld::status(&e, &caller).await.map(drop)?;
        let request_id = String::new();
        let bill = pos_lan_types::PreBillRequest { request_id };
        handheld::pre_bill(&e, &caller, 1, &bill).await.map(drop)
    });
}
