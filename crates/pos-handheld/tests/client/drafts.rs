use std::sync::Arc;
use std::time::Duration;

use pos_handheld::{ClientEvent, DraftState, HandheldError, NewLine};
use pos_lan_types::SendRequest;

use crate::rig::{Rig, code, event, eventually};
use crate::till::{Fault, Till};

fn new(product_id: i64, option_ids: &[i64], note: Option<&str>) -> NewLine {
    NewLine {
        product_id,
        quantity: 1,
        option_ids: option_ids.to_vec(),
        note: note.map(str::to_owned),
    }
}

/// The sends the till received, with their request ids.
fn sends(till: &Till) -> Vec<SendRequest> {
    till.seen("POST /orders/send")
        .into_iter()
        .map(|seen| serde_json::from_value(seen.body).unwrap())
        .collect()
}

fn lines_on(till: &Till, table: i32) -> usize {
    till.data().orders.get(&table).map_or(0, |o| o.lines.len())
}

#[tokio::test(flavor = "multi_thread")]
async fn a_draft_is_edited_priced_and_survives_a_restart() {
    let mut rig = Rig::ready().await;
    let client = rig.client();
    client
        .draft_add(7, new(1, &[12, 21, 21], Some(" Sans sel ")))
        .unwrap();
    client.draft_add(7, new(2, &[], None)).unwrap();
    let draft = client
        .draft_add(7, new(1, &[21, 12, 21], Some("Sans sel")))
        .unwrap();
    assert_eq!(draft.lines.len(), 2, "the same line twice");
    let ramen = &draft.lines[0];
    // 10,00 + 1,50 + 2 x 1,00, twice.
    assert_eq!((ramen.quantity, ramen.total_cents), (2, 2700));
    assert_eq!(ramen.options.len(), 3);
    assert_eq!(draft.estimate_cents, 3000);
    // With what is on the table already, 10,00 on table 4.
    client.draft_add(4, new(2, &[], None)).unwrap();
    let table = client.table(4).await.unwrap();
    let sent = table.order.unwrap().total_cents;
    assert_eq!(table.table_estimate_cents, sent + 300);

    let key = draft.lines[1].key.clone();
    client.draft_set_quantity(7, key.clone(), 3).unwrap();
    client
        .draft_set_note(7, key.clone(), Some("Froid".into()))
        .unwrap();
    assert_eq!(
        code(client.draft_set_note(7, key.clone(), Some("x".repeat(61)))),
        "note_too_long"
    );
    assert_eq!(
        code(client.draft_set_note(7, key.clone(), Some("a\nb".into()))),
        "note_unprintable"
    );
    assert_eq!(
        code(client.draft_set_quantity(7, key.clone(), -1)),
        "quantity_positive"
    );
    assert_eq!(
        code(client.draft_set_quantity(7, "?".into(), 1)),
        "not_found"
    );

    rig.restart();
    let client = rig.client();
    let draft = client.draft(7).unwrap();
    assert_eq!(draft.lines[1].note.as_deref(), Some("Froid"));
    assert_eq!(draft.estimate_cents, 3600, "the menu is still known");
    let draft = client.draft_set_quantity(7, key, 0).unwrap();
    assert_eq!(draft.lines.len(), 1);
    client.draft_clear(7).unwrap();
    assert!(client.draft(7).unwrap().lines.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn lines_the_till_would_refuse_are_refused_here() {
    let rig = Rig::ready().await;
    let client = rig.client();
    let refusal = |line| client.draft_add(7, line).unwrap_err();
    let HandheldError::Server { error } = refusal(new(1, &[], None)) else {
        panic!("a coded refusal");
    };
    assert_eq!(error.code, "modifier_count");
    assert_eq!(
        (&*error.params["group"], &*error.params["max"]),
        ("Bouillon", "1")
    );
    assert_eq!(
        code(client.draft_add(7, new(1, &[11, 12], None))),
        "modifier_count"
    );
    assert_eq!(
        code(client.draft_add(7, new(1, &[11, 99], None))),
        "modifier_unknown"
    );
    assert_eq!(
        code(client.draft_add(7, new(99, &[], None))),
        "product_unavailable"
    );
    let none = NewLine {
        quantity: 0,
        ..new(2, &[], None)
    };
    assert_eq!(code(client.draft_add(7, none)), "quantity_positive");

    client.draft_add(7, new(2, &[], None)).unwrap();
    rig.till.touch(|data| {
        data.menu_rev += 1;
        data.sold_out = true;
    });
    eventually("the sold-out reaches the draft", || {
        let menu = tokio::task::block_in_place(|| {
            tokio::runtime::Handle::current().block_on(client.menu())
        });
        menu.is_ok() && client.draft(7).unwrap().lines[0].sold_out
    })
    .await;
    assert_eq!(
        code(client.draft_add(7, new(2, &[], None))),
        "product_sold_out"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_send_empties_the_draft() {
    let rig = Rig::ready().await;
    let client = rig.client();
    client.draft_add(7, new(1, &[11], Some("Froid"))).unwrap();
    let sent = client.draft_send(7).await.unwrap();
    assert!(sent.registered && sent.pending.is_none());
    assert_eq!(sent.order.lines.len(), 1);
    assert!(client.draft(7).unwrap().lines.is_empty());
    let request = sends(&rig.till).remove(0);
    assert_eq!(request.lines[0].note.as_deref(), Some("Froid"));
    assert_eq!(code(client.draft_send(7).await), "draft_empty");
    assert_eq!(sends(&rig.till).len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_empty_draft_has_unsigned_lines_signed() {
    let rig = Rig::ready().await;
    let client = rig.client();
    rig.till.data().fdm_down = true;
    client.draft_add(7, new(2, &[], None)).unwrap();
    let sent = client.draft_send(7).await.unwrap();
    assert!(!sent.registered);
    assert_eq!(sent.pending.unwrap().code, "fdm");
    rig.till.data().fdm_down = false;
    assert!(client.draft_send(7).await.unwrap().registered);
    let sends = sends(&rig.till);
    assert!(sends[1].lines.is_empty() && sends[0].request_id != sends[1].request_id);
    assert_eq!(lines_on(&rig.till, 7), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_refused_first_send_gives_the_draft_back() {
    let rig = Rig::ready().await;
    let client = rig.client();
    client.draft_add(7, new(2, &[], None)).unwrap();
    for refusal in ["table_in_use_on_till", "product_sold_out"] {
        rig.till.fault("POST /orders/send", Fault::Refuse(refusal));
        assert_eq!(code(client.draft_send(7).await), refusal);
        assert_eq!(client.draft(7).unwrap().state, DraftState::Editing);
    }
    // The menu is asked for again.
    event(client, |e| *e == ClientEvent::MenuChanged).await;
    client.draft_send(7).await.unwrap();
    let ids: Vec<_> = sends(&rig.till).into_iter().map(|s| s.request_id).collect();
    assert!(ids[0] != ids[1] && ids[1] != ids[2]);
}

/// The request or its reply is lost: the draft is locked and resent by
/// itself with the same id, and the till has the lines once.
async fn lost(fault: Fault) {
    let rig = Rig::ready().await;
    let client = rig.client();
    client.draft_add(7, new(2, &[], None)).unwrap();
    // The first resends fail too, so that the locked draft can be seen.
    for _ in 0..4 {
        rig.till.fault("POST /orders/send", fault);
    }
    assert_eq!(code(client.draft_send(7).await), "offline");
    assert_ne!(client.draft(7).unwrap().state, DraftState::Editing);
    assert_eq!(code(client.draft_add(7, new(2, &[], None))), "draft_locked");
    assert_eq!(code(client.draft_clear(7)), "draft_locked");
    eventually("the resend", || client.draft(7).unwrap().lines.is_empty()).await;
    event(client, |e| *e == ClientEvent::TablesChanged).await;
    let sends = sends(&rig.till);
    assert_eq!(sends.len(), 5);
    assert!(sends.iter().all(|s| *s == sends[0]));
    assert_eq!(lines_on(&rig.till, 7), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_lost_send_request_is_sent_again() {
    lost(Fault::LoseRequest).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_lost_send_reply_does_not_double_the_lines() {
    lost(Fault::LoseReply).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn after_the_window_only_the_waiter_resends() {
    let mut rig = Rig::unpaired().await;
    rig.timings.resend_window = Duration::ZERO;
    rig.restart();
    rig.client().pair(rig.till.qr(), None).await.unwrap();
    rig.log_in().await;
    rig.client().draft_add(7, new(2, &[], None)).unwrap();
    rig.till.fault("POST /orders/send", Fault::LoseReply);
    assert_eq!(code(rig.client().draft_send(7).await), "offline");
    rig.restart();
    rig.log_in().await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(
        rig.client().draft(7).unwrap().state,
        DraftState::Unconfirmed
    );
    assert_eq!(sends(&rig.till).len(), 1);
    // The till has it: it cannot be edited any more, only confirmed.
    assert_eq!(code(rig.client().draft_unlock(7).await), "draft_locked");
    rig.client().draft_send(7).await.unwrap();
    let sends = sends(&rig.till);
    assert_eq!(sends[0], sends[1]);
    assert_eq!(lines_on(&rig.till, 7), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_send_the_till_never_got_can_be_taken_back() {
    let mut rig = Rig::unpaired().await;
    rig.timings.resend_window = Duration::ZERO;
    rig.restart();
    rig.client().pair(rig.till.qr(), None).await.unwrap();
    rig.log_in().await;
    let client = rig.client();
    client.draft_add(7, new(2, &[], None)).unwrap();
    rig.till.fault("POST /orders/send", Fault::LoseRequest);
    assert_eq!(code(client.draft_send(7).await), "offline");
    rig.till.go_offline();
    assert_eq!(code(client.draft_unlock(7).await), "offline");
    assert_eq!(client.draft(7).unwrap().state, DraftState::Unconfirmed);
    rig.till.go_online();
    assert_eq!(
        client.draft_unlock(7).await.unwrap().state,
        DraftState::Editing
    );
    client.draft_add(7, new(2, &[], None)).unwrap();
    client.draft_send(7).await.unwrap();
    let sends = sends(&rig.till);
    assert_ne!(sends[0].request_id, sends[1].request_id);
}

/// A resend refused before the till looks at the request proves nothing.
#[tokio::test(flavor = "multi_thread")]
async fn a_refused_resend_unlocks_only_what_the_till_does_not_have() {
    for (fault, state) in [
        (Fault::LoseReply, DraftState::Unconfirmed),
        (Fault::LoseRequest, DraftState::Editing),
    ] {
        let mut rig = Rig::unpaired().await;
        rig.timings.resend_window = Duration::ZERO;
        rig.restart();
        rig.client().pair(rig.till.qr(), None).await.unwrap();
        rig.log_in().await;
        let client = rig.client();
        client.draft_add(7, new(2, &[], None)).unwrap();
        rig.till.fault("POST /orders/send", fault);
        assert_eq!(code(client.draft_send(7).await), "offline");
        rig.till
            .fault("POST /orders/send", Fault::Refuse("handheld_training"));
        assert_eq!(code(client.draft_send(7).await), "handheld_training");
        assert_eq!(client.draft(7).unwrap().state, state, "{fault:?}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn killed_while_sending_the_same_request_goes_out_again() {
    let mut rig = Rig::ready().await;
    rig.client().draft_add(7, new(2, &[], None)).unwrap();
    rig.till.fault("POST /orders/send", Fault::LoseReply);
    // The caller goes away as soon as the till has the request.
    let mut send = Box::pin({
        let client = Arc::clone(rig.client());
        async move { client.draft_send(7).await }
    });
    tokio::select! {
        _ = &mut send => {}
        () = eventually("the send", || !sends(&rig.till).is_empty()) => {}
    }
    drop(send);
    rig.restart();
    assert_eq!(
        rig.client().draft(7).unwrap().state,
        DraftState::Unconfirmed
    );
    rig.log_in().await;
    eventually("the resend", || {
        rig.client().draft(7).unwrap().lines.is_empty()
    })
    .await;
    assert_eq!(lines_on(&rig.till, 7), 1);
    let sends = sends(&rig.till);
    assert!(sends.iter().all(|s| *s == sends[0]));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_cancelled_caller_does_not_stop_the_send() {
    let rig = Rig::ready().await;
    let client = rig.client();
    client.draft_add(7, new(2, &[], None)).unwrap();
    // Polled once: the work is on the client's runtime.
    let cancelled = tokio::time::timeout(Duration::ZERO, client.draft_send(7)).await;
    assert!(cancelled.is_err());
    eventually("the send ends", || {
        client.draft(7).unwrap().lines.is_empty() && lines_on(&rig.till, 7) == 1
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_double_tap_sends_once() {
    let rig = Rig::ready().await;
    let client = rig.client();
    client.draft_add(7, new(2, &[], None)).unwrap();
    let (first, second) = tokio::join!(client.draft_send(7), client.draft_send(7));
    assert!(first.is_ok() || second.is_ok());
    assert_eq!(lines_on(&rig.till, 7), 1);
}
