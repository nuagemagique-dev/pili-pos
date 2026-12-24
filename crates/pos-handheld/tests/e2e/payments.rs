//! Card payments, from the tap to the ticket, whatever is lost on the way.

use std::time::Duration;

use axum::http::StatusCode;
use pos_engine::commands::delivery::do_print_missing_original;
use pos_engine::commands::eft::{ManualCardKind, ManualEftOutcome};
use pos_engine::commands::handheld::OpenPaymentState;
use pos_handheld::*;

use crate::device::{Tap, code, eventually};
use crate::proxy::Fault;
use crate::rig::{HARDWARE, Rig, TOTAL};
use crate::till::{MANAGER, PIN, SAKE, TABLE};

const INTENT: &str = "payments";
const RESULT: &str = "payments/*/result";
const PRINTED: &str = "tickets/*/printed";

/// Print the one ticket.
async fn print(rig: &Rig) -> Vec<u8> {
    let job = rig.tickets().remove(0);
    rig.client().print_starting(job.id.clone()).await.unwrap();
    rig.client().print_done(job.id).unwrap();
    job.escpos
}

#[tokio::test(flavor = "multi_thread")]
async fn a_table_is_served_billed_and_paid_by_card() {
    let (mut rig, order) = Rig::served().await;
    let bill = rig.client().pre_bill(order).await.unwrap();
    assert_eq!((bill.kind, bill.amount_cents), (PrintKind::PreBill, TOTAL));
    let reference = rig.start(order, TOTAL).await;
    rig.tap(&reference, Tap::Approve).await;
    rig.reaches(&reference, &PaymentStep::Signed).await;
    rig.check(1, 1).await;
    let ticket = print(&rig).await;
    assert_ne!(ticket, bill.escpos);
    eventually("the till hears of the ticket", || {
        rig.proxy.seen(PRINTED).len() == 1
    })
    .await;

    // The FDM signed for this device.
    for op in ["signOrder", "signPreBill", "signSale"] {
        let sent = rig.till.fdm.sent_op(op);
        assert_eq!(sent.len(), 1, "{op}");
        assert_eq!(sent[0].variables()["data"]["deviceId"], HARDWARE);
    }
    let table = rig.client().table(TABLE).await.unwrap();
    assert_eq!((table.order, table.payment), (None, None));
    assert!(rig.client().open_payments().unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_lost_or_doubled_intent_charges_once() {
    for fault in [
        Fault::LoseRequest,
        Fault::LoseReply,
        Fault::CutWhileWorking,
        Fault::Twice,
    ] {
        let (mut rig, order) = Rig::served().await;
        rig.proxy.fault(INTENT, fault);
        let first = rig.client().payment_start(order, TOTAL).await.unwrap();
        if fault != Fault::Twice {
            assert_eq!(first.step, PaymentStep::Requested, "{fault:?}");
            rig.log_in().await;
        }
        let reference = rig.start(order, TOTAL).await;
        assert_eq!(reference, first.reference);
        rig.tap(&reference, Tap::Approve).await;
        rig.reaches(&reference, &PaymentStep::Signed).await;
        rig.check(1, 1).await;
        assert_eq!(rig.till.count("SELECT COUNT(*) FROM eft_payments"), 1);
    }
}

/// The till stored the payment, its answer was lost and it restarted: nobody
/// presented a card, so the next tap closes the old one and starts another.
#[tokio::test(flavor = "multi_thread")]
async fn a_lost_intent_and_a_restarted_till_take_one_more_payment() {
    for fault in [Fault::LoseRequest, Fault::LoseReply, Fault::CutWhileWorking] {
        let (mut rig, order) = Rig::served().await;
        rig.proxy.fault(INTENT, fault);
        let first = rig.client().payment_start(order, TOTAL).await.unwrap();
        assert_eq!(first.step, PaymentStep::Requested, "{fault:?}");
        rig.restart_till().await;
        let reference = rig.start(order, TOTAL).await;
        if fault == Fault::LoseRequest {
            assert_eq!(reference, first.reference);
        } else {
            assert_ne!(reference, first.reference, "{fault:?}");
            assert_eq!(rig.status(&first.reference), "not_sent");
        }
        rig.tap(&reference, Tap::Approve).await;
        rig.reaches(&reference, &PaymentStep::Signed).await;
        rig.check(1, 1).await;
    }
}

/// Accepted, then left on the table while the till closed it (R4).
#[tokio::test(flavor = "multi_thread")]
async fn a_payment_the_till_gave_up_is_never_launched() {
    let (mut rig, order) = Rig::served().await;
    rig.ready_fresh = Duration::ZERO;
    rig.restart_app();
    rig.log_in().await;

    // The till restarted: the payment is unknown there.
    let reference = rig.start(order, TOTAL).await;
    rig.restart_till().await;
    assert_eq!(rig.status(&reference), "unknown");
    let refused = rig.client().payment_launch(reference.clone()).await;
    assert_eq!(code(refused), "payment_void");
    rig.reaches(&reference, &PaymentStep::NotCharged).await;
    assert_eq!(rig.status(&reference), "not_sent", "the table is free");

    // Without an answer of the till nothing is presented either.
    let reference = rig.start(order, TOTAL).await;
    rig.proxy.fault(INTENT, Fault::LoseReply);
    let lost = rig.client().payment_launch(reference.clone()).await;
    assert_eq!(code(lost), "offline");
    rig.check(0, 0).await;
    // Still `sent` there: launched, with one payment and one sale.
    rig.tap(&reference, Tap::Approve).await;
    rig.reaches(&reference, &PaymentStep::Signed).await;
    rig.check(1, 1).await;
}

/// The original comes out at one place (R5).
#[tokio::test(flavor = "multi_thread")]
async fn the_till_does_not_print_what_the_handheld_prints() {
    let (mut rig, order) = Rig::served().await;
    let printer = pos_engine_testkit::PrinterSink::start().await;
    let reference = rig.start(order, TOTAL).await;
    rig.tap(&reference, Tap::Approve).await;
    rig.reaches(&reference, &PaymentStep::Signed).await;
    rig.till.config.lock().unwrap().printer_address = Some(printer.addr.clone());
    let event = rig
        .till
        .count("SELECT id FROM fiscal_events WHERE event_type = 'N'");
    let job = rig.tickets().remove(0);
    rig.till.at_till(MANAGER);

    rig.client().print_starting(job.id.clone()).await.unwrap();
    let refused = do_print_missing_original(&rig.till, event).await;
    assert_eq!(refused, Err("handheld_ticket_claimed".into()));
    // No paper on the handheld: the till may at once, and the job is over.
    rig.client()
        .print_failed(job.id.clone(), "print_no_paper".into())
        .unwrap();
    eventually("released", || {
        rig.till
            .count("SELECT COUNT(*) FROM handheld_ticket_claims")
            == 0
    })
    .await;
    do_print_missing_original(&rig.till, event).await.unwrap();
    assert_eq!(printer.settle(1).await.len(), 1);
    let late = rig.client().print_starting(job.id).await;
    assert_eq!(code(late), "print_already_done");
    assert!(rig.tickets().is_empty());
}

/// The manager declined it, the card was charged after all: the till lists it
/// until a manager takes note (R6).
#[tokio::test(flavor = "multi_thread")]
async fn a_charge_after_a_manual_decline_is_listed_at_the_till() {
    let (mut rig, order) = Rig::served().await;
    let reference = rig.start(order, TOTAL).await;
    rig.lose_sight(&reference).await;
    rig.resolve_by_hand(&reference, ManualEftOutcome::Declined);
    rig.reaches(&reference, &PaymentStep::Declined).await;
    let launch = rig.client().payment_recover(reference.clone()).unwrap();
    let extras = rig.app.recover(&launch);
    rig.answer(&reference, extras).await;
    rig.reaches(&reference, &PaymentStep::FinishAtTill).await;
    let message = rig.client().payment(reference.clone()).unwrap().message;
    assert_eq!(message.unwrap().code, "payment_conflict");

    rig.till.restart().await;
    rig.till.at_till(MANAGER);
    let engine = rig.till.engine();
    let open = rig.till.lan.open_payments(&engine).await.unwrap();
    assert_eq!(open.len(), 1);
    assert_eq!(open[0].state, OpenPaymentState::Conflict);
    assert_eq!((open[0].amount_cents, open[0].order_id), (TOTAL, order));
    assert_eq!(open[0].reference, reference);
    let id = open[0].payment_id;
    let note = rig
        .till
        .lan
        .acknowledge_conflict(&engine, id, PIN.to_owned());
    note.await.unwrap();
    let open = rig.till.lan.open_payments(&engine).await.unwrap();
    assert_eq!(open, Vec::new());
    drop(engine);
    // The table can still be paid.
    rig.log_in().await;
    let reference = rig.start(order, TOTAL).await;
    rig.tap(&reference, Tap::Approve).await;
    rig.reaches(&reference, &PaymentStep::Signed).await;
    rig.check(2, 1).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_lost_or_doubled_result_signs_one_sale() {
    for fault in [
        Fault::LoseRequest,
        Fault::LoseReply,
        Fault::CutWhileWorking,
        Fault::Twice,
    ] {
        let (mut rig, order) = Rig::served().await;
        let reference = rig.start(order, TOTAL).await;
        for _ in 0..2 {
            rig.proxy.fault(RESULT, fault);
        }
        rig.tap(&reference, Tap::Approve).await;
        rig.reaches(&reference, &PaymentStep::Signed).await;
        rig.check(1, 1).await;
        assert_eq!(rig.till.fdm.sent_op("signSale").len(), 1, "{fault:?}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_result_survives_the_restart_of_the_till_and_of_the_app() {
    for fault in [Fault::LoseRequest, Fault::LoseReply] {
        let (mut rig, order) = Rig::served().await;
        let reference = rig.start(order, TOTAL).await;
        // The till restarts during the tap: the payment is unknown there.
        rig.till.restart().await;
        assert_eq!(rig.status(&reference), "unknown");
        let launch = rig
            .client()
            .payment_launch(reference.clone())
            .await
            .unwrap();
        let extras = rig.app.charge(&launch, Tap::Approve);
        rig.proxy.fault(RESULT, fault);
        rig.answer(&reference, extras).await;
        eventually("the result left", || !rig.proxy.seen(RESULT).is_empty()).await;
        rig.till.restart().await;
        rig.restart_app();
        // Nobody logged in again: the result needs no session.
        rig.reaches(&reference, &PaymentStep::Signed).await;
        rig.check(1, 1).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_app_killed_during_the_charge_asks_what_became_of_it() {
    let (mut rig, order) = Rig::served().await;
    let reference = rig.start(order, TOTAL).await;
    let launch = rig
        .client()
        .payment_launch(reference.clone())
        .await
        .unwrap();
    rig.app.charge(&launch, Tap::Approve);
    rig.restart_app();
    assert_eq!(rig.step(&reference), PaymentStep::NeedsRecovery);
    let launch = rig.client().payment_recover(reference.clone()).unwrap();
    let extras = rig.app.recover(&launch);
    rig.answer(&reference, extras).await;
    rig.reaches(&reference, &PaymentStep::Signed).await;
    rig.check(1, 1).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_lost_print_confirmation_is_sent_again() {
    for fault in [Fault::LoseRequest, Fault::LoseReply, Fault::Twice] {
        let (mut rig, order) = Rig::served().await;
        rig.proxy.fault(PRINTED, fault);
        let reference = rig.start(order, TOTAL).await;
        rig.tap(&reference, Tap::Approve).await;
        rig.reaches(&reference, &PaymentStep::Signed).await;
        rig.check(1, 1).await;
        print(&rig).await;
        let calls = if fault == Fault::Twice { 1 } else { 2 };
        eventually("confirmed", || rig.proxy.seen(PRINTED).len() == calls).await;
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert!(rig.client().print_jobs().unwrap().is_empty());
        assert_eq!(rig.proxy.seen(PRINTED).len(), calls);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_sale_waits_for_the_fdm() {
    let (mut rig, order) = Rig::served().await;
    let reference = rig.start(order, TOTAL).await;
    rig.fdm_up(false);
    rig.tap(&reference, Tap::Approve).await;
    rig.reaches(&reference, &PaymentStep::WaitingForSale).await;
    // The card is charged: no second payment for this order.
    let again = rig.client().payment_start(order, TOTAL).await;
    assert_eq!(code(again), "payment_open");
    rig.check(1, 0).await;
    rig.restart_app();
    rig.fdm_up(true);
    rig.reaches(&reference, &PaymentStep::Signed).await;
    rig.check(1, 1).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_lost_answer_of_the_fdm_signs_one_sale() {
    let (mut rig, order) = Rig::served().await;
    rig.till.fdm.lose_first("signSale");
    let reference = rig.start(order, TOTAL).await;
    rig.tap(&reference, Tap::Approve).await;
    rig.reaches(&reference, &PaymentStep::Signed).await;
    rig.check(1, 1).await;
    let bodies: Vec<_> = rig.till.fdm.sent_op("signSale");
    assert!(bodies.iter().all(|sent| sent.body == bodies[0].body));
}

#[tokio::test(flavor = "multi_thread")]
async fn lines_added_during_the_tap_are_paid_by_a_second_card() {
    let (mut rig, order) = Rig::served().await;
    let reference = rig.start(order, TOTAL).await;
    assert_eq!(rig.till.till_adds(SAKE), order);
    rig.tap(&reference, Tap::Approve).await;
    let remaining = PaymentStep::Remaining { due_cents: 650 };
    rig.reaches(&reference, &remaining).await;
    rig.check(1, 0).await;
    let table = rig.client().table(TABLE).await.unwrap().order.unwrap();
    assert_eq!((table.paid_cents, table.due_cents), (TOTAL, 650));

    let second = rig.start(order, 650).await;
    rig.tap(&second, Tap::Approve).await;
    rig.reaches(&second, &PaymentStep::Signed).await;
    rig.reaches(&reference, &PaymentStep::Signed).await;
    rig.check(2, 1).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_blocked_sale_is_finished_at_the_till() {
    let (mut rig, order) = Rig::served().await;
    let reference = rig.start(order, TOTAL).await;
    let role = |role: &str| {
        let sql = format!("UPDATE users SET role = '{role}' WHERE name = 'Carl'");
        rig.till.db.lock().unwrap().execute(&sql, []).unwrap();
    };
    role("waiter");
    rig.tap(&reference, Tap::Approve).await;
    rig.reaches(&reference, &PaymentStep::FinishAtTill).await;
    let blocked = rig.client().payment(reference.clone()).unwrap();
    assert_eq!(blocked.message.unwrap().code, "forbidden");
    rig.check(1, 0).await;

    rig.cash_at_till(order).await;
    rig.reaches(&reference, &PaymentStep::Signed).await;
    // The till has no printer here: the original comes out on the handheld.
    rig.check(1, 1).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_payment_given_up_is_void_even_if_its_intent_arrives_later() {
    let (mut rig, order) = Rig::served().await;
    rig.proxy.fault(INTENT, Fault::Late);
    let lost = rig.client().payment_start(order, TOTAL).await.unwrap();
    let reference = lost.reference;
    rig.client()
        .payment_give_up(reference.clone())
        .await
        .unwrap();
    rig.reaches(&reference, &PaymentStep::NotCharged).await;
    rig.till.restart().await;
    let answers = rig.proxy.deliver().await;
    assert_eq!(answers[0].0, StatusCode::UNAUTHORIZED, "{answers:?}");
    assert_eq!(rig.status(&reference), "none");
    rig.log_in().await;

    // The same with the session alive: refused for the reference.
    rig.proxy.fault(INTENT, Fault::Late);
    let lost = rig.client().payment_start(order, TOTAL).await.unwrap();
    let reference = lost.reference;
    rig.client()
        .payment_give_up(reference.clone())
        .await
        .unwrap();
    rig.reaches(&reference, &PaymentStep::NotCharged).await;
    let answers = rig.proxy.deliver().await;
    assert!(answers[0].0.is_client_error(), "{answers:?}");
    assert_eq!(rig.status(&reference), "none");

    // The table is free.
    let reference = rig.start(order, TOTAL).await;
    rig.tap(&reference, Tap::Approve).await;
    rig.reaches(&reference, &PaymentStep::Signed).await;
    rig.check(1, 1).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_accepted_payment_given_up_frees_the_table() {
    let (rig, order) = Rig::served().await;
    let reference = rig.start(order, TOTAL).await;
    assert_eq!(rig.status(&reference), "sent");
    rig.proxy.fault(RESULT, Fault::LoseReply);
    rig.client()
        .payment_give_up(reference.clone())
        .await
        .unwrap();
    rig.reaches(&reference, &PaymentStep::NotCharged).await;
    assert_eq!(rig.status(&reference), "not_sent");
    rig.start(order, TOTAL).await;
    rig.check(0, 0).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_refused_card_can_be_followed_by_another() {
    let (mut rig, order) = Rig::served().await;
    for (tap, step) in [
        (Tap::Decline, PaymentStep::Declined),
        (Tap::Cancel, PaymentStep::Cancelled),
        (Tap::Approve, PaymentStep::Signed),
    ] {
        let reference = rig.start(order, TOTAL).await;
        rig.tap(&reference, tap).await;
        rig.reaches(&reference, &step).await;
    }
    rig.check(3, 1).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_manager_who_finds_no_charge_frees_the_table() {
    let (mut rig, order) = Rig::served().await;
    let reference = rig.start(order, TOTAL).await;
    rig.lose_sight(&reference).await;
    // Nobody may charge this order meanwhile.
    let again = rig.client().payment_start(order, TOTAL).await;
    assert_eq!(code(again), "eft_pending");
    rig.resolve_by_hand(&reference, ManualEftOutcome::Declined);
    rig.reaches(&reference, &PaymentStep::Declined).await;
    // The refused one too is told to the till, as never sent.
    eventually("nothing open", || {
        rig.client().open_payments().unwrap().is_empty()
    })
    .await;
    rig.check(1, 0).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_manager_who_finds_the_charge_ends_the_payment() {
    let (mut rig, order) = Rig::served().await;
    let reference = rig.start(order, TOTAL).await;
    rig.lose_sight(&reference).await;
    let found = ManualEftOutcome::Approved {
        terminal_reference: "J-9".into(),
        card_type: ManualCardKind::Credit,
        brand: Some("visa".into()),
    };
    rig.resolve_by_hand(&reference, found);
    // The till cashes what was decided there, the handheld only follows.
    rig.reaches(&reference, &PaymentStep::FinishAtTill).await;
    rig.check(1, 0).await;
    rig.cash_at_till(order).await;
    rig.reaches(&reference, &PaymentStep::Signed).await;
    rig.check(1, 1).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn after_pairing_again_an_old_payment_is_for_the_manager() {
    let (mut rig, order) = Rig::served().await;
    let reference = rig.start(order, TOTAL).await;
    let launch = rig
        .client()
        .payment_launch(reference.clone())
        .await
        .unwrap();
    let extras = rig.app.charge(&launch, Tap::Approve);
    rig.pair_again().await;
    assert_eq!(rig.status(&reference), "unknown");
    rig.answer(&reference, extras).await;
    rig.reaches(&reference, &PaymentStep::FinishAtTill).await;
    let again = rig.client().payment_start(order, TOTAL).await;
    assert_eq!(code(again), "eft_pending");
    rig.check(1, 0).await;
}
