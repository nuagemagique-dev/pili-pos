//! Drafts and provisional bills: the kitchen gets the lines once.

use std::sync::Arc;
use std::time::Duration;

use pos_engine_testkit::Fate;
use pos_handheld::*;

use crate::device::{code, eventually};
use crate::proxy::Fault;
use crate::rig::{Rig, TOTAL};
use crate::till::TABLE;

const SEND: &str = "orders/send";
const PRE_BILL: &str = "orders/*/pre-bill";

fn lines(rig: &Rig) -> i64 {
    rig.till.count("SELECT COUNT(*) FROM order_lines")
}

fn state(rig: &Rig) -> DraftState {
    rig.client().draft(TABLE).unwrap().state
}

/// Two drinks on the table, once, signed once.
async fn arrived_once(rig: &Rig) {
    eventually("sent", || state(rig) == DraftState::Editing).await;
    let table = rig.client().table(TABLE).await.unwrap();
    assert!(table.draft.lines.is_empty());
    let order = table.order.unwrap();
    assert_eq!((order.due_cents, order.unregistered), (TOTAL, false));
    assert_eq!(lines(rig), 1);
    assert_eq!(rig.till.fdm.sent_op("signOrder").len(), 1);
    rig.check(0, 0).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_lost_or_doubled_send_adds_the_lines_once() {
    for fault in [
        Fault::LoseRequest,
        Fault::LoseReply,
        Fault::CutWhileWorking,
        Fault::Twice,
    ] {
        let rig = Rig::ready().await;
        rig.draft(2);
        rig.proxy.fault(SEND, fault);
        let sent = rig.client().draft_send(TABLE).await;
        assert_eq!(sent.is_ok(), fault == Fault::Twice, "{sent:?}");
        arrived_once(&rig).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_send_survives_the_restart_of_the_till_and_of_the_app() {
    for fault in [Fault::LoseRequest, Fault::LoseReply] {
        let mut rig = Rig::ready().await;
        rig.draft(2);
        for _ in 0..3 {
            rig.proxy.fault(SEND, fault);
        }
        assert_eq!(code(rig.client().draft_send(TABLE).await), "offline");
        rig.restart_app();
        rig.till.restart().await;
        assert_eq!(state(&rig), DraftState::Unconfirmed);
        rig.log_in().await;
        arrived_once(&rig).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_draft_is_given_back_only_when_the_till_never_got_it() {
    for (fault, got_it) in [(Fault::LoseRequest, false), (Fault::LoseReply, true)] {
        let mut rig = Rig::ready().await;
        rig.resend_window = Duration::ZERO;
        rig.restart_app();
        rig.log_in().await;
        rig.draft(2);
        rig.proxy.fault(SEND, fault);
        assert_eq!(code(rig.client().draft_send(TABLE).await), "offline");
        assert_eq!(state(&rig), DraftState::Unconfirmed);
        let unlocked = rig.client().draft_unlock(TABLE).await;
        if got_it {
            assert_eq!(code(unlocked), "draft_locked");
        } else {
            assert_eq!(unlocked.unwrap().state, DraftState::Editing);
            assert_eq!(lines(&rig), 0);
        }
        rig.client().draft_send(TABLE).await.unwrap();
        arrived_once(&rig).await;
    }
}

/// The till is still signing the lines when the handheld asks.
#[tokio::test(flavor = "multi_thread")]
async fn a_draft_the_till_is_working_on_stays_locked() {
    let mut rig = Rig::ready().await;
    rig.resend_window = Duration::ZERO;
    rig.restart_app();
    rig.log_in().await;
    rig.till
        .fdm
        .rule(|_, _| Fate::Delay(Duration::from_millis(700)));
    rig.draft(2);
    rig.proxy.fault(SEND, Fault::CutWhileWorking);
    assert_eq!(code(rig.client().draft_send(TABLE).await), "offline");
    eventually("the FDM is asked", || {
        !rig.till.fdm.sent_op("signOrder").is_empty() || lines(&rig) == 1
    })
    .await;
    let unlocked = rig.client().draft_unlock(TABLE).await;
    assert_eq!(code(unlocked), "draft_locked");
    rig.client().draft_send(TABLE).await.unwrap();
    arrived_once(&rig).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_double_tap_on_send_is_one_send() {
    let rig = Rig::ready().await;
    rig.draft(2);
    let client = Arc::clone(rig.client());
    let (first, second) = tokio::join!(client.draft_send(TABLE), client.draft_send(TABLE));
    drop(client);
    assert_eq!(first.unwrap(), second.unwrap());
    arrived_once(&rig).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn without_the_fdm_the_lines_stay_and_are_signed_later() {
    let rig = Rig::ready().await;
    rig.fdm_up(false);
    rig.draft(2);
    let sent = rig.client().draft_send(TABLE).await.unwrap();
    assert!(!sent.registered && sent.order.unregistered);
    rig.fdm_up(true);
    // An empty draft: only the signature is asked for.
    assert!(rig.client().draft_send(TABLE).await.unwrap().registered);
    arrived_once(&rig).await;
}

/// The till has the lines under the device this handheld was before.
#[tokio::test(flavor = "multi_thread")]
async fn an_unconfirmed_draft_ends_after_pairing_again() {
    for fault in [Fault::LoseRequest, Fault::LoseReply] {
        let mut rig = Rig::ready().await;
        rig.resend_window = Duration::ZERO;
        rig.restart_app();
        rig.log_in().await;
        rig.draft(2);
        rig.proxy.fault(SEND, fault);
        assert_eq!(code(rig.client().draft_send(TABLE).await), "offline");
        rig.pair_again().await;
        assert_eq!(state(&rig), DraftState::Unconfirmed);
        rig.client().draft_send(TABLE).await.unwrap();
        arrived_once(&rig).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_provisional_bill_is_signed_once() {
    for fault in [Fault::LoseRequest, Fault::LoseReply, Fault::Twice] {
        let (mut rig, order) = Rig::served().await;
        rig.proxy.fault(PRE_BILL, fault);
        let first = rig.client().pre_bill(order).await;
        if fault != Fault::Twice {
            assert_eq!(code(first), "offline");
            rig.restart_till().await;
            rig.client().pre_bill(order).await.unwrap();
        }
        assert_eq!(rig.client().print_jobs().unwrap().len(), 1);
        assert_eq!(rig.till.fdm.sent_op("signPreBill").len(), 1, "{fault:?}");
        rig.check(0, 0).await;
    }
}
