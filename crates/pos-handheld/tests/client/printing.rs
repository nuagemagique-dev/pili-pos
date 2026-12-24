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

    rig.till.go_offline();
    rig.client().print_starting(job.id.clone()).await.unwrap();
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
