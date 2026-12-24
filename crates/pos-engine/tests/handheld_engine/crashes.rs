//! Every till row of the crash table of the plan (section 3), with the till
//! stopped at that point: the task is cut, the engine closed and opened
//! again on the same files.

use std::time::Duration;

use pos_engine::commands::checkout::{
    CheckoutPaymentMethod, PaymentPart, do_checkout, do_checkout_split,
};
use pos_engine::commands::eft::{ManualEftOutcome, do_eft_resolve_by_hand};
use pos_engine::commands::handheld;
use pos_engine::commands::signing;
use pos_engine_testkit::Fate;
use pos_lan_types::{
    CardResult, PaymentStatus, Registration, ResultRequest, SaleState, SendRequest,
};

use crate::support::*;

async fn table(till: &Till, h: &Handheld) -> i64 {
    till.send(h, 5, &[line(SAKE, 1)]).await.order.order_id
}

fn not_sent() -> CardResult {
    CardResult::NotSent {
        detail: "given up".into(),
    }
}

async fn until(what: impl Fn() -> bool) {
    for _ in 0..400 {
        if what() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("the awaited state never came");
}

/// Report an approval and cut the call at the moment `at` holds.
async fn cut_result(till: &Till, h: &Handheld, reference: &str, at: impl Fn() -> bool) {
    let (engine, caller, reference) = (till.engine(), till.caller(h), reference.to_string());
    let task = tokio::spawn(async move {
        let result = approved(650);
        handheld::payment_result(&engine, &caller, &reference, &ResultRequest { result }).await
    });
    until(at).await;
    task.abort();
    assert!(task.await.unwrap_err().is_cancelled());
}

#[tokio::test]
async fn the_request_was_lost_and_the_payment_given_up() {
    let (mut till, h) = Till::charging().await;
    let order = table(&till, &h).await;
    let reference = uuid();
    for _ in 0..2 {
        let reply = till.result(&h, &reference, not_sent()).await.unwrap();
        assert_eq!(reply.status, PaymentStatus::NotSent);
        assert_eq!(reply.sale, SaleState::NotNeeded);
    }
    // The intent was only late: refused, no card is presented.
    let late = till.intent(&h, &reference, order, 650).await;
    assert_eq!(code(late), "payment_void");
    till.crash();
    let read = handheld::payment(&till, &till.caller(&h), &reference).unwrap();
    assert_eq!(read.status, PaymentStatus::NotSent);
    // Any other outcome of a reference the till never saw is not taken.
    for result in [approved(650), CardResult::Cancelled] {
        assert_eq!(code(till.result(&h, &uuid(), result).await), "not_found");
    }
    let approved_void = till.result(&h, &reference, approved(650)).await;
    assert_eq!(code(approved_void), "not_found");
    assert_eq!(till.count("SELECT COUNT(*) FROM eft_payments"), 0);
}

#[tokio::test]
async fn the_reply_of_the_intent_was_lost() {
    let (mut till, mut h) = Till::charging().await;
    let order = table(&till, &h).await;
    let reference = uuid();
    let first = till.intent(&h, &reference, order, 650).await.unwrap();
    assert_eq!(
        till.intent(&h, &reference, order, 650).await.unwrap(),
        first
    );
    // Not when the till restarted meanwhile: the payment is a manager's to
    // settle, no card is presented for it any more (R4).
    till.crash();
    assert_eq!(till.payment_status(&reference).as_deref(), Some("unknown"));
    till.log_in(&mut h, CASHIER);
    let repeated = till.intent(&h, &reference, order, 650).await;
    assert_eq!(code(repeated), "payment_void");
    assert_eq!(till.count("SELECT COUNT(*) FROM eft_payments"), 1);
    // Given up: the table is free again.
    let reply = till.result(&h, &reference, not_sent()).await.unwrap();
    assert_eq!(reply.status, PaymentStatus::NotSent);
    till.intent(&h, &uuid(), order, 650).await.unwrap();
}

#[tokio::test]
async fn the_till_stops_before_the_intent_is_stored() {
    let (mut till, mut h) = Till::charging().await;
    let order = table(&till, &h).await;
    let reference = uuid();
    {
        // The intent waits for the signing lock, the last step before it.
        let lock = signing::acquire(&till).await.unwrap();
        let (engine, caller) = (till.engine(), till.caller(&h));
        let request = pos_lan_types::IntentRequest {
            reference: reference.clone(),
            order_id: order,
            expected_cents: 650,
        };
        let asked = till.fdm.sent_op("other").len();
        let task =
            tokio::spawn(async move { handheld::payment_intent(&engine, &caller, &request).await });
        until(|| till.fdm.sent_op("other").len() > asked).await;
        tokio::time::sleep(Duration::from_millis(50)).await;
        task.abort();
        assert!(task.await.unwrap_err().is_cancelled());
        drop(lock);
    }
    till.crash();
    assert_eq!(till.payment_status(&reference), None);
    till.log_in(&mut h, CASHIER);
    till.intent(&h, &reference, order, 650).await.unwrap();
    signed(till.result(&h, &reference, approved(650)).await.unwrap());
}

#[tokio::test]
async fn the_till_restarts_during_the_tap() {
    let (mut till, h) = Till::charging().await;
    let order = table(&till, &h).await;
    let reference = uuid();
    till.intent(&h, &reference, order, 650).await.unwrap();
    till.crash();
    assert_eq!(till.payment_status(&reference).as_deref(), Some("unknown"));
    // Nobody is logged in any more: the result needs no session.
    assert!(!till.caller(&h).logged_in());
    signed(till.result(&h, &reference, approved(650)).await.unwrap());
    assert_eq!(till.requests("signSale")[0]["employeeId"], CASHIER);
    assert_eq!(till.requests("signSale")[0]["deviceId"], HARDWARE);
}

/// Leaves the payment approved and no sale: the till stopped in between.
async fn stopped_before_the_sale(till: &mut Till, h: &Handheld) -> (i64, String) {
    let order = table(till, h).await;
    let reference = uuid();
    till.intent(h, &reference, order, 650).await.unwrap();
    {
        let lock = signing::acquire(till).await.unwrap();
        let approved = || till.payment_status(&reference).as_deref() == Some("approved");
        cut_result(till, h, &reference, approved).await;
        drop(lock);
    }
    till.crash();
    assert_eq!(till.payment_status(&reference).as_deref(), Some("approved"));
    assert_eq!(till.sales(), 0);
    (order, reference)
}

#[tokio::test]
async fn the_till_stops_between_the_approval_and_the_sale() {
    let (mut till, h) = Till::charging().await;
    let (_, reference) = stopped_before_the_sale(&mut till, &h).await;
    let read = handheld::payment(&till, &till.caller(&h), &reference).unwrap();
    assert!(matches!(read.sale, SaleState::Pending { .. }));
    signed(till.result(&h, &reference, approved(650)).await.unwrap());
    assert_eq!(till.sales(), 1);
}

#[tokio::test]
async fn the_till_cashes_an_approval_it_stopped_after() {
    let (mut till, h) = Till::charging().await;
    let (order, reference) = stopped_before_the_sale(&mut till, &h).await;
    till.at_till(MANAGER);
    // The charged card cannot be forgotten.
    let cash = do_checkout(&till, order, CheckoutPaymentMethod::Cash)
        .await
        .unwrap();
    assert_eq!(cash.error.as_deref(), Some("eft_payment_not_usable"));
    let id = till.count("SELECT id FROM eft_payments");
    let sold = do_checkout_split(&till, order, &[PaymentPart::terminal(650, id)], None)
        .await
        .unwrap();
    assert!(sold.success, "{:?}", sold.error);
    let (event, _) = signed(till.result(&h, &reference, approved(650)).await.unwrap());
    assert_eq!(Some(event), sold.fiscal_event_id);
    assert_eq!(till.sales(), 1);
}

#[tokio::test]
async fn the_answer_of_the_sale_is_lost_and_the_till_stops() {
    let (mut till, h) = Till::charging().await;
    let order = table(&till, &h).await;
    let reference = uuid();
    till.intent(&h, &reference, order, 650).await.unwrap();
    till.fdm.lose_first("signSale");
    let reply = till.result(&h, &reference, approved(650)).await.unwrap();
    assert!(matches!(reply.sale, SaleState::Pending { code } if code.code == "fdm"));
    till.crash();
    let (event, ticket) = signed(till.result(&h, &reference, approved(650)).await.unwrap());
    let sent = till.fdm.sent_op("signSale");
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[0].body, sent[1].body, "the stored bytes again");
    assert_eq!(till.requests("signSale")[1]["deviceId"], HARDWARE);
    assert_eq!(till.sales(), 1);
    // The reply was lost too: the same ticket, after another restart.
    till.crash();
    let again = till.result(&h, &reference, approved(650)).await.unwrap();
    assert_eq!(signed(again), (event, ticket));
}

#[tokio::test]
async fn the_till_stops_while_the_fdm_signs() {
    let (mut till, h) = Till::charging().await;
    let printer = pos_engine_testkit::PrinterSink::start().await;
    let order = table(&till, &h).await;
    let reference = uuid();
    till.intent(&h, &reference, order, 650).await.unwrap();
    till.fdm.rule(|op, _| {
        if op == "signSale" {
            Fate::Delay(Duration::from_secs(600))
        } else {
            Fate::Answer
        }
    });
    let signing = || till.fdm.sent_op("signSale").len() == 1;
    cut_result(&till, &h, &reference, signing).await;
    till.fdm.rule(|_, _| Fate::Answer);
    till.crash();
    assert_eq!(till.sales(), 0);

    // The till's own recovery archives the sale: no ticket comes out there,
    // and the handheld gets it.
    till.config().printer_address = Some(printer.addr.clone());
    assert_eq!(
        pos_engine::commands::report::close_overdue_day(&till).await,
        Ok(false)
    );
    assert_eq!(till.sales(), 1);
    assert_eq!(printer.settle(1).await, Vec::<String>::new());
    assert_eq!(printer.drawer_kicks(), 0);
    signed(till.result(&h, &reference, approved(650)).await.unwrap());
    assert_eq!(till.sales(), 1);
}

#[tokio::test]
async fn the_fdm_goes_down_during_the_tap() {
    let (till, h) = Till::charging().await;
    let order = table(&till, &h).await;
    let reference = uuid();
    till.intent(&h, &reference, order, 650).await.unwrap();
    till.fdm_up(false);
    for _ in 0..2 {
        let reply = till.result(&h, &reference, approved(650)).await.unwrap();
        assert_eq!(reply.status, PaymentStatus::Approved);
        assert!(matches!(reply.sale, SaleState::Pending { code } if code.code == "fdm"));
    }
    // The money is there: no second charge.
    till.fdm_up(true);
    let second = till.intent(&h, &uuid(), order, 650).await;
    assert_eq!(code(second), "amount_changed|amount=0");
    signed(till.result(&h, &reference, approved(650)).await.unwrap());
    assert_eq!(till.sales(), 1);
}

#[tokio::test]
async fn a_revoked_handheld_leaves_its_payment_to_the_manager() {
    let (till, h) = Till::charging().await;
    let order = table(&till, &h).await;
    let reference = uuid();
    till.intent(&h, &reference, order, 650).await.unwrap();
    till.at_till(MANAGER);
    handheld::revoke(&till, h.id).unwrap();
    assert_eq!(till.payment_status(&reference).as_deref(), Some("unknown"));
    let refused = handheld::authenticate(&till, &h.token, h.session.as_deref());
    assert_eq!(code(refused), "device_unknown");
    let id = till.count("SELECT id FROM eft_payments");
    do_eft_resolve_by_hand(
        &till,
        id,
        ManualEftOutcome::Declined,
        "nothing on the journal".into(),
        MANAGER.into(),
        PIN.into(),
    )
    .unwrap();
    let cash = do_checkout(&till, order, CheckoutPaymentMethod::Cash)
        .await
        .unwrap();
    assert!(cash.success, "{:?}", cash.error);
}

#[tokio::test]
async fn a_lost_handheld_is_given_up_after_ten_minutes() {
    let (till, h) = Till::charging().await;
    let order = table(&till, &h).await;
    let (old, fresh) = (uuid(), uuid());
    {
        let db = till.db.lock().unwrap();
        for (reference, age) in [(&old, "-11 minutes"), (&fresh, "-9 minutes")] {
            db.execute(
                "INSERT INTO eft_payments
                    (reference, order_id, terminal_kind, amount_cents, user_insz, created_at)
                 VALUES (?1, ?2, 'handheld:worldline_tap', 650, ?3, datetime('now', ?4))",
                rusqlite::params![reference, order, CASHIER, age],
            )
            .unwrap();
            db.execute(
                "INSERT INTO handheld_payments (payment_id, device_id) VALUES (?1, ?2)",
                [db.last_insert_rowid(), h.id],
            )
            .unwrap();
        }
        // The till's own terminal is not the sweep's business.
        db.execute(
            "INSERT INTO eft_payments
                (reference, order_id, terminal_kind, amount_cents, user_insz, created_at)
             VALUES ('till', ?1, 'ccv_opi', 650, ?2, datetime('now', '-1 hour'))",
            rusqlite::params![order, CASHIER],
        )
        .unwrap();
        db.execute(
            "INSERT INTO handheld_requests (request_id, device_id, kind, body_hash, created_at)
             VALUES ('old', ?1, 'send', '', datetime('now', '-8 days'))",
            [h.id],
        )
        .unwrap();
    }
    let requests = till.count("SELECT COUNT(*) FROM handheld_requests");
    handheld::sweep(&till).await;
    assert_eq!(till.payment_status(&old).as_deref(), Some("unknown"));
    assert_eq!(till.payment_status(&fresh).as_deref(), Some("sent"));
    assert_eq!(till.payment_status("till").as_deref(), Some("sent"));
    assert_eq!(
        till.count("SELECT COUNT(*) FROM handheld_requests"),
        requests - 1
    );
}

#[tokio::test]
async fn the_till_stops_between_the_lines_and_their_signature() {
    let (mut till, mut h) = Till::charging().await;
    table(&till, &h).await;
    let id = uuid();
    let lines = [line(MAKI, 1)];
    {
        let lock = signing::acquire(&till).await.unwrap();
        let (engine, caller) = (till.engine(), till.caller(&h));
        let request = SendRequest {
            request_id: id.clone(),
            table_number: 5,
            lines: lines.to_vec(),
        };
        let task =
            tokio::spawn(async move { handheld::send_order(&engine, &caller, &request).await });
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert_eq!(till.count("SELECT COUNT(*) FROM order_lines"), 1);
        // The next event is in line behind the lines, before their own.
        let engine = till.engine();
        let next = tokio::spawn(async move {
            let _lock = signing::acquire(&engine).await.unwrap();
            std::future::pending::<()>().await;
        });
        tokio::time::sleep(Duration::from_millis(50)).await;
        drop(lock);
        until(|| till.count("SELECT COUNT(*) FROM order_lines") == 2).await;
        let running = handheld::request_status(&till, &till.caller(&h), &id).unwrap();
        assert_eq!(running.state, pos_lan_types::RequestState::InProgress);
        task.abort();
        assert!(task.await.unwrap_err().is_cancelled());
        next.abort();
        assert!(next.await.unwrap_err().is_cancelled());
    }
    till.crash();
    assert_eq!(till.fdm.sent_op("signOrder").len(), 1);
    till.log_in(&mut h, CASHIER);
    let shown = handheld::table_order(&till, &till.caller(&h), 5).unwrap();
    assert!(shown.order.unwrap().unregistered);
    let reply = till.send_as(&h, &id, 5, &lines).await.unwrap();
    assert_eq!(reply.registered, Registration::Signed);
    assert_eq!(reply.order.lines.len(), 2);
    assert_eq!(till.fdm.sent_op("signOrder").len(), 2);
}

#[tokio::test]
async fn the_till_stops_after_the_provisional_bill_before_keeping_it() {
    let (mut till, mut h) = Till::charging().await;
    let order = table(&till, &h).await;
    let id = uuid();
    till.pre_bill(&h, &id, order).await.unwrap();
    till.db
        .lock()
        .unwrap()
        .execute("DELETE FROM handheld_requests WHERE kind = 'pre_bill'", [])
        .unwrap();
    till.crash();
    till.log_in(&mut h, CASHIER);
    let unknown = handheld::request_status(&till, &till.caller(&h), &id).unwrap();
    assert_eq!(unknown.state, pos_lan_types::RequestState::Unknown);
    till.pre_bill(&h, &id, order).await.unwrap();
    assert_eq!(till.fdm.sent_op("signPreBill").len(), 2);
}
