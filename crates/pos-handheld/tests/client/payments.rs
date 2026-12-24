use std::time::Duration;

use pos_handheld::{ClientEvent, PaymentStep, PaymentView};
use pos_lan_types::{CardResult, ErrorBody, PaymentStatus, Provider, ResultRequest, SaleState};

use crate::rig::{PaymentApp, Rig, Tap, code, event, eventually};
use crate::till::{Fault, ORDER, line};

const INTENT: &str = "POST /payments";
const RESULT: &str = "POST /payments/*/result";

fn step(rig: &Rig, reference: &str) -> PaymentStep {
    rig.client().payment(reference.to_owned()).unwrap().step
}

async fn reaches(rig: &Rig, reference: &str, wanted: PaymentStep) {
    let name = format!("{wanted:?}");
    eventually(&name, || step(rig, reference) == wanted).await;
}

/// Pay the order of table 4 to the signed sale.
pub(crate) async fn pay(rig: &Rig, cents: i64) -> PaymentView {
    let payment = rig.client().payment_start(ORDER, cents).await.unwrap();
    let reference = payment.reference.clone();
    let launch = rig
        .client()
        .payment_launch(reference.clone())
        .await
        .unwrap();
    let extras = PaymentApp::default().charge(&launch, Tap::Approve);
    rig.client()
        .payment_answer(reference.clone(), extras)
        .await
        .unwrap();
    reaches(rig, &reference, PaymentStep::Signed).await;
    rig.client().payment(reference).unwrap()
}

fn one_sale_one_ticket(rig: &Rig) {
    assert_eq!(rig.till.data().sales, 1);
    assert_eq!(rig.client().print_jobs().unwrap().len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_payment_from_the_table_to_the_ticket() {
    let rig = Rig::ready().await;
    let client = rig.client();
    let payment = client.payment_start(ORDER, 1000).await.unwrap();
    assert_eq!(payment.step, PaymentStep::ReadyToLaunch);
    assert_eq!((payment.table, payment.amount_cents), (4, 1000));
    // A second tap is the same payment.
    let again = client.payment_start(ORDER, 1000).await.unwrap();
    assert_eq!(again.reference, payment.reference);

    let reference = payment.reference;
    let launch = client.payment_launch(reference.clone()).await.unwrap();
    assert_eq!(launch.extras["SIM_AMOUNT"], "1000");
    assert_eq!(
        code(client.payment_launch(reference.clone()).await),
        "payment_state"
    );
    assert_eq!(
        code(client.payment_give_up(reference.clone()).await),
        "payment_state"
    );
    assert_eq!(
        client.table(4).await.unwrap().payment.unwrap().step,
        PaymentStep::InPaymentApp
    );

    let extras = PaymentApp::default().charge(&launch, Tap::Approve);
    let answered = client
        .payment_answer(reference.clone(), extras.clone())
        .await
        .unwrap();
    assert_eq!(answered.step, PaymentStep::Reporting { approved: true });
    let changed = ClientEvent::PaymentChanged {
        reference: reference.clone(),
    };
    event(client, |e| *e == changed).await;
    reaches(&rig, &reference, PaymentStep::Signed).await;
    one_sale_one_ticket(&rig);
    let done = client.payment(reference.clone()).unwrap();
    assert_eq!(
        done.ticket_job,
        Some(client.print_jobs().unwrap()[0].id.clone())
    );
    assert!(client.open_payments().unwrap().is_empty());
    // Android delivers the answer once more.
    let late = client.payment_answer(reference, extras).await.unwrap();
    assert_eq!(late.step, PaymentStep::Signed);
    // The result goes without the user's session.
    let seen = rig.till.seen(RESULT);
    assert_eq!((seen.len(), seen[0].session.as_deref()), (1, None));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_declined_and_a_cancelled_card_free_the_table() {
    let rig = Rig::ready().await;
    let client = rig.client();
    let mut app = PaymentApp::default();
    for (tap, end) in [
        (Tap::Decline, PaymentStep::Declined),
        (Tap::Cancel, PaymentStep::Cancelled),
        (Tap::Approve, PaymentStep::Signed),
    ] {
        // At once after the last one: its result is flushed first.
        let payment = client.payment_start(ORDER, 1000).await.unwrap();
        let launch = client
            .payment_launch(payment.reference.clone())
            .await
            .unwrap();
        let extras = app.charge(&launch, tap);
        client
            .payment_answer(payment.reference.clone(), extras)
            .await
            .unwrap();
        if tap == Tap::Decline {
            continue;
        }
        reaches(&rig, &payment.reference, end).await;
    }
    assert_eq!(app.charges(), 3);
    one_sale_one_ticket(&rig);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_lost_intent_is_asked_again_with_the_same_reference() {
    for fault in [Fault::LoseRequest, Fault::LoseReply] {
        let rig = Rig::ready().await;
        let client = rig.client();
        rig.till.fault(INTENT, fault);
        let lost = client.payment_start(ORDER, 1000).await.unwrap();
        assert_eq!(lost.step, PaymentStep::Requested);
        assert_eq!(lost.message.unwrap().code, "offline");
        assert_eq!(
            code(client.payment_launch(lost.reference.clone()).await),
            "payment_state"
        );
        let ready = client.payment_start(ORDER, 1000).await.unwrap();
        assert_eq!(
            (ready.step, &ready.reference),
            (PaymentStep::ReadyToLaunch, &lost.reference)
        );
        assert_eq!(rig.till.data().payments.len(), 1);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn giving_up_a_lost_intent_frees_the_table() {
    for fault in [Fault::LoseRequest, Fault::LoseReply] {
        let rig = Rig::ready().await;
        rig.till.fault(INTENT, fault);
        let lost = rig.client().payment_start(ORDER, 1000).await.unwrap();
        let given_up = rig
            .client()
            .payment_give_up(lost.reference.clone())
            .await
            .unwrap();
        assert_eq!(given_up.step, PaymentStep::Reporting { approved: false });
        reaches(&rig, &lost.reference, PaymentStep::NotCharged).await;
        assert_eq!(
            rig.till.data().payments[&lost.reference].status,
            PaymentStatus::NotSent
        );
        pay(&rig, 1000).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_new_amount_never_charges_the_old_one() {
    let rig = Rig::ready().await;
    let client = rig.client();
    rig.till.fault(INTENT, Fault::LoseReply);
    let old = client.payment_start(ORDER, 1000).await.unwrap();
    rig.till
        .data()
        .orders
        .get_mut(&4)
        .unwrap()
        .lines
        .push(line(2, 1, 500));
    let new = client.payment_start(ORDER, 1500).await.unwrap();
    assert_ne!(new.reference, old.reference);
    assert_eq!(
        (new.step, new.amount_cents),
        (PaymentStep::ReadyToLaunch, 1500)
    );
    assert_eq!(step(&rig, &old.reference), PaymentStep::NotCharged);
}

#[tokio::test(flavor = "multi_thread")]
async fn refused_intents_charge_nothing() {
    let rig = Rig::ready().await;
    let client = rig.client();
    assert_eq!(
        code(client.payment_start(ORDER, 0).await),
        "eft_amount_invalid"
    );
    assert_eq!(
        code(client.payment_start(ORDER, 900).await),
        "amount_changed"
    );
    rig.till.data().provider = Some(Provider::None);
    assert_eq!(
        code(client.payment_start(ORDER, 1000).await),
        "payment_disabled"
    );
    // Not accepted at the till: this device refuses too, and says so there.
    rig.till.data().provider = Some(Provider::WorldlineTap);
    assert_eq!(
        code(client.payment_start(ORDER, 1000).await),
        "softpos_unvalidated"
    );
    rig.till.data().session_dead = true;
    assert_eq!(
        code(client.payment_start(ORDER, 1000).await),
        "session_expired"
    );
    eventually("the till knows", || {
        client.open_payments().unwrap().is_empty()
            && !rig
                .till
                .data()
                .payments
                .values()
                .any(|p| p.status == PaymentStatus::Sent)
    })
    .await;
    assert_eq!(rig.till.data().sales, 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_lost_result_is_reported_until_acknowledged() {
    for fault in [
        Fault::LoseRequest,
        Fault::LoseReply,
        Fault::Refuse("internal"),
    ] {
        let rig = Rig::ready().await;
        for _ in 0..3 {
            rig.till.fault(RESULT, fault);
        }
        pay(&rig, 1000).await;
        assert_eq!(rig.till.seen(RESULT).len(), 4);
        one_sale_one_ticket(&rig);
    }
}

/// The states a payment can be in when the app dies.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kill {
    Requested,
    Ready,
    /// `Launched` is on the disk, the payment app was never opened.
    BeforeTheApp,
    /// The card was charged, the answer never came.
    AfterTheCharge,
    Recovering,
    Resolved,
    Reported,
    Signed,
}

async fn killed_in(kill: Kill) {
    let mut rig = Rig::ready().await;
    let mut app = PaymentApp::default();
    if kill == Kill::Requested {
        rig.till.fault(INTENT, Fault::LoseReply);
    }
    let reference = rig
        .client()
        .payment_start(ORDER, 1000)
        .await
        .unwrap()
        .reference;
    let mut extras = None;
    if !matches!(kill, Kill::Requested | Kill::Ready) {
        let launch = rig
            .client()
            .payment_launch(reference.clone())
            .await
            .unwrap();
        if kill != Kill::BeforeTheApp {
            extras = app.charge(&launch, Tap::Approve);
        }
    }
    match kill {
        Kill::Recovering => {
            // The app returned nothing, and dies while asking again.
            let view = rig
                .client()
                .payment_answer(reference.clone(), None)
                .await
                .unwrap();
            assert_eq!(view.step, PaymentStep::NeedsRecovery);
            rig.client().payment_recover(reference.clone()).unwrap();
        }
        Kill::Resolved => {
            rig.till.go_offline();
            rig.client()
                .payment_answer(reference.clone(), extras)
                .await
                .unwrap();
        }
        Kill::Reported => {
            rig.till.data().fdm_down = true;
            rig.client()
                .payment_answer(reference.clone(), extras)
                .await
                .unwrap();
            reaches(&rig, &reference, PaymentStep::WaitingForSale).await;
        }
        Kill::Signed => {
            rig.client()
                .payment_answer(reference.clone(), extras)
                .await
                .unwrap();
            reaches(&rig, &reference, PaymentStep::Signed).await;
        }
        _ => {}
    }
    rig.till.go_offline();
    rig.restart();
    // Whatever happened, no second launch.
    assert_eq!(
        code(rig.client().payment_launch(reference.clone()).await),
        "payment_state"
    );
    rig.till.go_online();
    rig.till.data().fdm_down = false;

    if matches!(
        kill,
        Kill::BeforeTheApp | Kill::AfterTheCharge | Kill::Recovering
    ) {
        assert_eq!(step(&rig, &reference), PaymentStep::NeedsRecovery);
        // Three tries at most.
        for _ in 0..3 {
            if step(&rig, &reference) != PaymentStep::NeedsRecovery {
                break;
            }
            let launch = rig.client().payment_recover(reference.clone()).unwrap();
            let answer = app.recover(&launch);
            rig.client()
                .payment_answer(reference.clone(), answer)
                .await
                .unwrap();
        }
    }
    let end = match kill {
        Kill::Requested | Kill::Ready => PaymentStep::NotCharged,
        Kill::BeforeTheApp => PaymentStep::Unknown,
        _ => PaymentStep::Signed,
    };
    reaches(&rig, &reference, end.clone()).await;
    assert!(app.charges() <= 1);
    match end {
        PaymentStep::Signed => one_sale_one_ticket(&rig),
        _ => assert_eq!(rig.till.data().sales, 0),
    }
    // And once more: the end is the end.
    rig.restart();
    assert_eq!(step(&rig, &reference), end);
}

#[tokio::test(flavor = "multi_thread")]
async fn killed_in_every_state_there_is_at_most_one_charge_one_sale_one_ticket() {
    for kill in [
        Kill::Requested,
        Kill::Ready,
        Kill::BeforeTheApp,
        Kill::AfterTheCharge,
        Kill::Recovering,
        Kill::Resolved,
        Kill::Reported,
        Kill::Signed,
    ] {
        println!("killed in {kill:?}");
        killed_in(kill).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_charges_own_answer_may_come_after_the_restart() {
    let mut rig = Rig::ready().await;
    let reference = rig
        .client()
        .payment_start(ORDER, 1000)
        .await
        .unwrap()
        .reference;
    let launch = rig
        .client()
        .payment_launch(reference.clone())
        .await
        .unwrap();
    let extras = PaymentApp::default().charge(&launch, Tap::Approve);
    rig.restart();
    // Android first answers "nothing": that is not a failed recovery.
    for _ in 0..5 {
        let view = rig
            .client()
            .payment_answer(reference.clone(), None)
            .await
            .unwrap();
        assert_eq!(view.step, PaymentStep::NeedsRecovery);
    }
    rig.client()
        .payment_answer(reference.clone(), extras)
        .await
        .unwrap();
    reaches(&rig, &reference, PaymentStep::Signed).await;
    one_sale_one_ticket(&rig);
}

/// A payment nobody can tell about, reported as such.
async fn unknown(rig: &Rig) -> (String, PaymentApp) {
    let client = rig.client();
    let reference = client.payment_start(ORDER, 1000).await.unwrap().reference;
    let mut app = PaymentApp::default();
    app.charge(
        &client.payment_launch(reference.clone()).await.unwrap(),
        Tap::Approve,
    );
    client
        .payment_answer(reference.clone(), None)
        .await
        .unwrap();
    for _ in 0..3 {
        client.payment_recover(reference.clone()).unwrap();
        client
            .payment_answer(reference.clone(), None)
            .await
            .unwrap();
    }
    assert_eq!(step(rig, &reference), PaymentStep::Unknown);
    eventually("the till knows", || {
        rig.till.data().payments[&reference].status == PaymentStatus::Unknown
    })
    .await;
    (reference, app)
}

#[tokio::test(flavor = "multi_thread")]
async fn an_unknown_payment_can_still_be_found_out() {
    let rig = Rig::ready().await;
    let (reference, app) = unknown(&rig).await;
    assert_eq!(rig.client().open_payments().unwrap().len(), 1);
    let launch = rig.client().payment_recover(reference.clone()).unwrap();
    let extras = app.recover(&launch);
    rig.client()
        .payment_answer(reference.clone(), extras)
        .await
        .unwrap();
    reaches(&rig, &reference, PaymentStep::Signed).await;
    one_sale_one_ticket(&rig);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_manager_settles_an_unknown_payment_at_the_till() {
    for (status, end) in [
        (PaymentStatus::Declined, PaymentStep::Declined),
        (PaymentStatus::Approved, PaymentStep::Signed),
    ] {
        let rig = Rig::ready().await;
        let (reference, _) = unknown(&rig).await;
        {
            let mut data = rig.till.data();
            data.payments.get_mut(&reference).unwrap().status = status;
            if status == PaymentStatus::Approved {
                data.settle(ORDER);
            }
        }
        reaches(&rig, &reference, end).await;
        assert!(rig.client().open_payments().unwrap().is_empty());
    }
}

/// Approved by a manager and not sold yet: the waiter is told to finish at
/// the till, not to wait for a sale that nobody signs (R3).
#[tokio::test(flavor = "multi_thread")]
async fn a_charge_found_by_the_manager_is_finished_at_the_till() {
    let mut rig = Rig::ready().await;
    let (reference, _) = unknown(&rig).await;
    {
        let mut data = rig.till.data();
        data.fdm_down = true;
        data.payments.get_mut(&reference).unwrap().status = PaymentStatus::Approved;
    }
    reaches(&rig, &reference, PaymentStep::FinishAtTill).await;
    assert_eq!(rig.client().open_payments().unwrap().len(), 1);
    rig.restart();
    assert_eq!(step(&rig, &reference), PaymentStep::FinishAtTill);
    // Still followed: the till sells it.
    {
        let mut data = rig.till.data();
        data.fdm_down = false;
        data.settle(ORDER);
    }
    reaches(&rig, &reference, PaymentStep::Signed).await;
    one_sale_one_ticket(&rig);
}

/// A payment accepted a while ago is launched only if the till still wants it
/// (R4).
#[tokio::test(flavor = "multi_thread")]
async fn an_old_yes_is_asked_for_again_before_the_launch() {
    let mut rig = Rig::ready().await;
    rig.timings.ready_fresh = Duration::ZERO;
    rig.restart();
    rig.log_in().await;
    let client = rig.client();
    let reference = client.payment_start(ORDER, 1000).await.unwrap().reference;
    let launch = || client.payment_launch(reference.clone());

    // No answer, or a refusal that passes: nothing is launched or given up.
    rig.till.go_offline();
    assert_eq!(code(launch().await), "offline");
    rig.till.go_online();
    rig.till.fault(INTENT, Fault::Refuse("fdm"));
    assert_eq!(code(launch().await), "fdm");
    assert_eq!(step(&rig, &reference), PaymentStep::ReadyToLaunch);

    // The manager closed it: no card is presented.
    rig.till.fault(INTENT, Fault::Refuse("payment_void"));
    assert_eq!(code(launch().await), "payment_void");
    reaches(&rig, &reference, PaymentStep::NotCharged).await;
    assert_eq!(code(launch().await), "payment_state");

    // Still wanted: the same reference, launched once.
    let reference = client.payment_start(ORDER, 1000).await.unwrap().reference;
    let asked = rig.till.seen(INTENT).len();
    client.payment_launch(reference.clone()).await.unwrap();
    let seen = rig.till.seen(INTENT);
    assert_eq!(seen.len(), asked + 1);
    assert_eq!(seen[asked].body["reference"], reference.as_str());
    let again = client.payment_launch(reference).await;
    assert_eq!(code(again), "payment_state");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_fresh_yes_is_launched_at_once() {
    let rig = Rig::ready().await;
    let reference = rig.client().payment_start(ORDER, 1000).await.unwrap();
    rig.client()
        .payment_launch(reference.reference)
        .await
        .unwrap();
    assert_eq!(rig.till.seen(INTENT).len(), 1);
}

async fn not_opened(rig: &Rig, reference: &str) -> PaymentView {
    let view = rig.client().payment_not_opened(reference.to_owned()).await;
    view.unwrap()
}

/// A payment app that never opens ends as unknown after three tries, for the
/// manager, instead of asking for ever (R10).
#[tokio::test(flavor = "multi_thread")]
async fn a_recovery_that_never_opens_uses_up_its_tries() {
    let mut rig = Rig::ready().await;
    let reference = rig
        .client()
        .payment_start(ORDER, 1000)
        .await
        .unwrap()
        .reference;
    rig.client()
        .payment_launch(reference.clone())
        .await
        .unwrap();
    // The charge is asked about, never launched again.
    let view = not_opened(&rig, &reference).await;
    assert_eq!(view.step, PaymentStep::NeedsRecovery);
    let charge = rig.client().payment_launch(reference.clone()).await;
    assert_eq!(code(charge), "payment_state");
    for left in (0..3).rev() {
        rig.client().payment_recover(reference.clone()).unwrap();
        // The app died after the launch: the try counts all the same.
        if left == 1 {
            rig.restart();
        }
        let view = not_opened(&rig, &reference).await;
        assert_eq!(view.step == PaymentStep::NeedsRecovery, left > 0, "{left}");
    }
    reaches(&rig, &reference, PaymentStep::Unknown).await;
    eventually("the till knows", || {
        rig.till.data().payments[&reference].status == PaymentStatus::Unknown
    })
    .await;
    // Another table can be paid.
    let still = not_opened(&rig, &reference).await;
    assert_eq!(still.step, PaymentStep::Unknown);
}

/// The payment app speaks English or numbers: that is for the log (R9).
#[tokio::test(flavor = "multi_thread")]
async fn the_reason_of_a_refusal_stays_in_the_log() {
    let rig = Rig::ready().await;
    let client = rig.client();
    let reference = client.payment_start(ORDER, 1000).await.unwrap().reference;
    let launch = client.payment_launch(reference.clone()).await.unwrap();
    let extras = PaymentApp::default().charge(&launch, Tap::Decline);
    client
        .payment_answer(reference.clone(), extras)
        .await
        .unwrap();
    reaches(&rig, &reference, PaymentStep::Declined).await;
    let message = client.payment(reference).unwrap().message.unwrap();
    assert_eq!(message.code, "payment_declined");
    assert!(message.params.is_empty(), "{message:?}");
    assert!(
        crate::rig::log()
            .text()
            .contains("declined by the simulator")
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn lines_added_during_the_tap_are_paid_by_a_second_payment() {
    let rig = Rig::ready().await;
    let client = rig.client();
    let mut app = PaymentApp::default();
    let first = client.payment_start(ORDER, 1000).await.unwrap().reference;
    let extras = app.charge(
        &client.payment_launch(first.clone()).await.unwrap(),
        Tap::Approve,
    );
    rig.till
        .data()
        .orders
        .get_mut(&4)
        .unwrap()
        .lines
        .push(line(2, 1, 500));
    client.payment_answer(first.clone(), extras).await.unwrap();
    reaches(&rig, &first, PaymentStep::Remaining { due_cents: 500 }).await;
    pay(&rig, 500).await;
    // One ticket for both, also when the first hears of the sale.
    reaches(&rig, &first, PaymentStep::Signed).await;
    one_sale_one_ticket(&rig);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_sale_the_till_cannot_finish_is_for_the_manager() {
    let rig = Rig::ready().await;
    let client = rig.client();
    rig.till.data().sale = Some(SaleState::Blocked {
        code: ErrorBody::new("payment_conflict"),
    });
    let reference = client.payment_start(ORDER, 1000).await.unwrap().reference;
    let launch = client.payment_launch(reference.clone()).await.unwrap();
    let extras = PaymentApp::default().charge(&launch, Tap::Approve);
    rig.till.data().fdm_down = true;
    client
        .payment_answer(reference.clone(), extras)
        .await
        .unwrap();
    reaches(&rig, &reference, PaymentStep::FinishAtTill).await;
    let listed = client.open_payments().unwrap().remove(0);
    assert_eq!(listed.message.unwrap().code, "payment_conflict");
    assert_eq!(rig.till.seen(RESULT).len(), 1, "reported once");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_sale_already_printed_at_the_till_makes_no_job() {
    let rig = Rig::ready().await;
    rig.till.data().printed.push(901);
    let done = pay(&rig, 1000).await;
    assert_eq!(done.ticket_job, None);
    assert!(rig.client().print_jobs().unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn one_payment_at_a_time_on_this_device() {
    let rig = Rig::ready().await;
    let client = rig.client();
    let line = pos_handheld::NewLine {
        product_id: 2,
        quantity: 1,
        option_ids: vec![],
        note: None,
    };
    client.draft_add(7, line).unwrap();
    let other = client.draft_send(7).await.unwrap().order.order_id;
    let first = client.payment_start(ORDER, 1000).await.unwrap().reference;
    assert_eq!(
        code(client.payment_start(other, 1000).await),
        "payment_open"
    );
    client.payment_launch(first.clone()).await.unwrap();
    assert_eq!(
        code(client.payment_start(other, 1000).await),
        "payment_open"
    );
    client.payment_answer(first, None).await.unwrap();
    assert_eq!(
        code(client.payment_start(other, 1000).await),
        "payment_open"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn the_till_is_not_forgotten_with_a_payment_open() {
    let rig = Rig::ready().await;
    let client = rig.client();
    let reference = client.payment_start(ORDER, 1000).await.unwrap().reference;
    assert_eq!(code(client.forget_till().await), "payment_open");
    let launch = client.payment_launch(reference.clone()).await.unwrap();
    assert_eq!(code(client.forget_till().await), "payment_open");
    let qr = rig.till.qr();
    assert_eq!(code(client.pair(qr, None).await), "payment_open");
    let extras = PaymentApp::default().charge(&launch, Tap::Approve);
    rig.till.go_offline();
    client
        .payment_answer(reference.clone(), extras)
        .await
        .unwrap();
    assert_eq!(code(client.forget_till().await), "payment_open");
    rig.till.go_online();
    reaches(&rig, &reference, PaymentStep::Signed).await;
    client.forget_till().await.unwrap();
    assert_eq!(client.phase(), pos_handheld::Phase::Unpaired);
    // The customer's ticket is still there.
    assert_eq!(client.print_jobs().unwrap().len(), 1);
}

/// Revoked while the card is tapped: the approval stays listed, and after a
/// new pairing the till does not know it, so the manager must.
#[tokio::test(flavor = "multi_thread")]
async fn a_payment_of_a_revoked_device_is_never_lost() {
    let mut rig = Rig::ready().await;
    let reference = rig
        .client()
        .payment_start(ORDER, 1000)
        .await
        .unwrap()
        .reference;
    let launch = rig
        .client()
        .payment_launch(reference.clone())
        .await
        .unwrap();
    rig.till.touch(|data| data.revoked = true);
    event(rig.client(), |e| *e == ClientEvent::Unpaired).await;
    let extras = PaymentApp::default().charge(&launch, Tap::Approve);
    rig.client()
        .payment_answer(reference.clone(), extras)
        .await
        .unwrap();
    rig.restart();
    let listed = rig.client().open_payments().unwrap().remove(0);
    assert_eq!(listed.step, PaymentStep::Reporting { approved: true });
    rig.till.data().payments.clear();
    rig.client().pair(rig.till.qr(), None).await.unwrap();
    reaches(&rig, &reference, PaymentStep::FinishAtTill).await;
    let sent: ResultRequest = serde_json::from_value(rig.till.seen(RESULT).remove(0).body).unwrap();
    assert!(matches!(
        sent.result,
        CardResult::Approved {
            amount_cents: 1000,
            ..
        }
    ));
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(rig.client().open_payments().unwrap().len(), 1);
}

/// "Unknown" is on its way to the till when the answer is found after all:
/// the till's reply to the old result says nothing about the new one.
#[tokio::test(flavor = "multi_thread")]
async fn a_reply_to_an_older_result_does_not_end_the_payment() {
    let rig = Rig::ready().await;
    let client = rig.client();
    let reference = client.payment_start(ORDER, 1000).await.unwrap().reference;
    let mut app = PaymentApp::default();
    app.charge(
        &client.payment_launch(reference.clone()).await.unwrap(),
        Tap::Approve,
    );
    client
        .payment_answer(reference.clone(), None)
        .await
        .unwrap();
    rig.till.fault(RESULT, Fault::Slow);
    for _ in 0..3 {
        client.payment_recover(reference.clone()).unwrap();
        client
            .payment_answer(reference.clone(), None)
            .await
            .unwrap();
    }
    eventually("the till has it", || rig.till.seen(RESULT).len() == 1).await;
    let launch = client.payment_recover(reference.clone()).unwrap();
    client
        .payment_answer(reference.clone(), app.recover(&launch))
        .await
        .unwrap();
    reaches(&rig, &reference, PaymentStep::Signed).await;
    one_sale_one_ticket(&rig);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_cancelled_caller_does_not_lose_the_intent() {
    let rig = Rig::ready().await;
    let client = rig.client();
    client.tables().await.unwrap();
    rig.till.fault(INTENT, Fault::Slow);
    let cancelled = tokio::time::timeout(
        Duration::from_millis(200),
        client.payment_start(ORDER, 1000),
    )
    .await;
    assert!(cancelled.is_err());
    let listed = client.open_payments().unwrap().remove(0);
    assert_eq!(listed.step, PaymentStep::Requested);
    reaches(&rig, &listed.reference, PaymentStep::ReadyToLaunch).await;
}
