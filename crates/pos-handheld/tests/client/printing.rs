use pos_handheld::{PrintKind, PrintState, SlipState};

use crate::payments::pay;
use crate::rig::{Rig, code, eventually};
use crate::till::{Fault, ORDER, TICKET};

#[tokio::test(flavor = "multi_thread")]
async fn a_printed_ticket_is_confirmed_until_the_till_knows() {
    let mut rig = Rig::ready().await;
    pay(&rig, 1000).await;
    let job = rig.client().print_jobs().unwrap().remove(0);
    assert_eq!(
        (job.kind, job.state),
        (PrintKind::VatTicket, PrintState::Waiting)
    );
    assert_eq!((job.escpos.as_slice(), job.amount_cents), (TICKET, 1000));
    assert_eq!(job.table_label, "A-4");

    rig.client().print_starting(job.id.clone()).await.unwrap();
    rig.client()
        .print_failed(job.id.clone(), "print_no_paper".into())
        .unwrap();
    assert_eq!(
        rig.client().print_jobs().unwrap()[0].state,
        PrintState::Waiting
    );

    rig.client().print_starting(job.id.clone()).await.unwrap();
    rig.till.go_offline();
    rig.client().print_done(job.id.clone()).unwrap();
    assert!(rig.client().print_jobs().unwrap().is_empty());
    assert_eq!(code(rig.client().print_starting(job.id).await), "not_found");
    rig.restart();
    rig.till.fault("POST /tickets/*/printed", Fault::LoseReply);
    rig.till.go_online();
    eventually("the confirmation", || rig.till.data().printed.len() == 2).await;
    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    assert_eq!(
        rig.till.data().printed,
        [901, 901],
        "confirmed once more than needed"
    );
}

async fn start(rig: &Rig, id: &str) -> Result<(), pos_handheld::HandheldError> {
    rig.client().print_starting(id.to_owned()).await
}

/// The till must not print the original this device prints (R5).
#[tokio::test(flavor = "multi_thread")]
async fn a_ticket_is_claimed_before_the_paper_moves() {
    let mut rig = Rig::ready().await;
    pay(&rig, 1000).await;
    let id = rig.client().print_jobs().unwrap()[0].id.clone();
    let waits = |rig: &Rig| rig.client().print_jobs().unwrap()[0].state == PrintState::Waiting;

    rig.till.go_offline();
    assert_eq!(code(start(&rig, &id).await), "offline");
    assert!(waits(&rig), "nothing was printed");
    rig.till.go_online();
    rig.till.data().till_prints = true;
    assert_eq!(code(start(&rig, &id).await), "handheld_ticket_claimed");
    assert!(waits(&rig));
    rig.till.data().till_prints = false;

    start(&rig, &id).await.unwrap();
    assert!(rig.till.data().claimed.contains(&901));
    // Out of paper, and the first release is lost.
    rig.till
        .fault("POST /tickets/*/release", Fault::LoseRequest);
    rig.client()
        .print_failed(id.clone(), "print_no_paper".into())
        .unwrap();
    eventually("given back", || rig.till.data().claimed.is_empty()).await;

    // Claimed again at once: an old release does not take it away.
    for _ in 0..20 {
        start(&rig, &id).await.unwrap();
        rig.client()
            .print_failed(id.clone(), "print_no_paper".into())
            .unwrap();
        start(&rig, &id).await.unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        assert!(rig.till.data().claimed.contains(&901));
        rig.client()
            .print_failed(id.clone(), "print_no_paper".into())
            .unwrap();
    }

    // Printed at the till meanwhile: the job is dropped.
    rig.till.data().printed.push(901);
    assert_eq!(code(start(&rig, &id).await), "print_already_done");
    assert!(rig.client().print_jobs().unwrap().is_empty());
    rig.restart();
    assert!(rig.client().print_jobs().unwrap().is_empty());
}

/// Paired with another till: nobody else holds the ticket.
#[tokio::test(flavor = "multi_thread")]
async fn a_ticket_the_till_does_not_know_is_printed() {
    let rig = Rig::ready().await;
    pay(&rig, 1000).await;
    let id = rig.client().print_jobs().unwrap()[0].id.clone();
    rig.till
        .fault("POST /tickets/*/claim", Fault::Refuse("not_found"));
    rig.client().print_starting(id).await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn killed_while_printing_the_waiter_is_asked() {
    let mut rig = Rig::ready().await;
    pay(&rig, 1000).await;
    let id = rig.client().print_jobs().unwrap()[0].id.clone();
    rig.client().print_starting(id.clone()).await.unwrap();
    rig.restart();
    let job = rig.client().print_jobs().unwrap().remove(0);
    assert_eq!(job.state, PrintState::Unsure);
    // "No": print again; then "yes".
    rig.client().print_starting(id.clone()).await.unwrap();
    rig.restart();
    rig.client().print_done(id).unwrap();
    assert!(rig.client().print_jobs().unwrap().is_empty());
    eventually("the confirmation", || !rig.till.data().printed.is_empty()).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_lost_pre_bill_is_asked_for_with_the_same_request() {
    let mut rig = Rig::ready().await;
    let client = rig.client();
    rig.till.fault("POST /orders/*/pre-bill", Fault::LoseReply);
    assert_eq!(code(client.pre_bill(ORDER).await), "offline");
    let bill = client.pre_bill(ORDER).await.unwrap();
    assert_eq!((bill.kind, bill.amount_cents), (PrintKind::PreBill, 1000));
    assert_eq!(bill.kitchen_slip, Some(SlipState::NoPrinter));
    assert_eq!(rig.till.data().pre_bills.len(), 1);
    client.pre_bill(ORDER).await.unwrap();
    assert_eq!(
        rig.till.data().pre_bills.len(),
        2,
        "a new bill when asked again"
    );

    rig.restart();
    assert_eq!(rig.client().print_jobs().unwrap().len(), 2);
    rig.client().print_done(bill.id).unwrap();
    assert_eq!(rig.client().print_jobs().unwrap().len(), 1);
}
