//! Pairing, the long-poll, revocation and the limits of the server.

use std::time::{Duration, Instant};

use pos_handheld::*;

use crate::device::{code, event, eventually};
use crate::proxy::Fault;
use crate::rig::Rig;
use crate::till::{CASHIER, SAKE, TABLE};

const CHANGES: &str = "changes";

#[expect(clippy::fn_params_excessive_bools, reason = "the state waited for")]
fn is_online(wanted: bool) -> impl Fn(&ClientEvent) -> bool {
    move |e| matches!(e, ClientEvent::Link { online, .. } if *online == wanted)
}

/// The client asks the till itself, no proxy between: the pin of the code
/// is the till's certificate.
#[tokio::test(flavor = "multi_thread")]
async fn without_the_proxy_the_till_is_pinned() {
    let rig = Rig::unpaired(Duration::from_secs(2)).await;
    let code = rig.till.pairing_code().await;
    rig.client().pair(code.encode(), None).await.unwrap();
    rig.log_in().await;
    rig.draft(2);
    let sent = rig.client().draft_send(TABLE).await.unwrap();
    assert!(sent.registered);
    assert!(rig.proxy.seen("orders/send").is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn after_a_lost_pairing_the_manager_removes_the_device_and_the_code_works() {
    let rig = Rig::unpaired(Duration::from_secs(2)).await;
    let first = rig.proxy.qr(&rig.till.pairing_code().await);
    rig.proxy.fault("pair", Fault::LoseRequest);
    let pair = |qr: &str| {
        let qr = qr.to_owned();
        let client = rig.client();
        async move { client.pair(qr, None).await }
    };
    // The till never got it: the same code again.
    assert_eq!(code(pair(&first).await), "offline");
    rig.proxy.fault("pair", Fault::LoseReply);
    assert_eq!(code(pair(&first).await), "offline");
    // Used up by the pairing this handheld never heard of.
    assert_eq!(code(pair(&first).await), "pairing_invalid");
    let second = rig.proxy.qr(&rig.till.pairing_code().await);
    assert_eq!(code(pair(&second).await), "hardware_id_in_use");
    rig.till.revoke(rig.device_id()).await;
    pair(&second).await.unwrap();
    rig.log_in().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_long_poll_tells_what_changed() {
    let rig = Rig::ready().await;
    let client = rig.client();
    event(client, is_online(true)).await;
    eventually("a poll with revisions", || {
        rig.proxy
            .seen(CHANGES)
            .iter()
            .any(|q| q.contains("tables="))
    })
    .await;
    // Nothing happens: the polls hang.
    let before = rig.proxy.seen(CHANGES).len();
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert!(rig.proxy.seen(CHANGES).len() <= before + 1);

    while tokio::time::timeout(Duration::from_millis(50), client.next_event())
        .await
        .is_ok()
    {}
    rig.till.till_adds(SAKE);
    event(client, |e| *e == ClientEvent::TablesChanged).await;
    let tables = client.tables().await.unwrap();
    let table = tables.tables.iter().find(|t| t.number == TABLE).unwrap();
    assert_eq!(table.total_cents, 650);

    let sql = "UPDATE menu_items SET price_cents = 700 WHERE id = 1";
    rig.till.db.lock().unwrap().execute(sql, []).unwrap();
    event(client, |e| *e == ClientEvent::MenuChanged).await;
    let menu = client.menu().await.unwrap();
    assert_eq!(menu.categories[0].products[0].price_cents, 700);
}

/// The till holds a poll for 4 s here and nothing changes there.
#[tokio::test(flavor = "multi_thread")]
async fn a_till_that_is_back_is_seen_at_once() {
    let rig = Rig::unpaired(Duration::from_secs(4)).await;
    rig.pair().await;
    let client = rig.client();
    event(client, is_online(true)).await;
    rig.proxy.go_offline();
    event(client, is_online(false)).await;
    rig.proxy.go_online();
    let back = Instant::now();
    event(client, is_online(true)).await;
    assert!(
        back.elapsed() < Duration::from_secs(2),
        "{:?}",
        back.elapsed()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_revocation_ends_the_long_poll_and_keeps_the_draft() {
    let rig = Rig::unpaired(Duration::from_secs(4)).await;
    rig.pair().await;
    rig.log_in().await;
    rig.draft(1);
    eventually("the poll hangs", || rig.proxy.seen(CHANGES).len() >= 2).await;
    let at = Instant::now();
    rig.till.revoke(rig.device_id()).await;
    event(rig.client(), |e| *e == ClientEvent::Unpaired).await;
    assert!(at.elapsed() < Duration::from_secs(2), "{:?}", at.elapsed());
    assert_eq!(rig.client().phase(), Phase::Unpaired);
    assert_eq!(code(rig.client().tables().await), "not_paired");
    assert_eq!(rig.client().draft(TABLE).unwrap().lines.len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn too_many_requests_lose_no_line_and_no_session() {
    let rig = Rig::ready().await;
    rig.draft(2);
    let client = rig.client();
    let mut limited = 0;
    for _ in 0..100 {
        if let Err(error) = client.tables().await {
            assert_eq!(code::<()>(Err(error)), "rate_limited");
            limited += 1;
        }
    }
    assert!(limited > 0);
    // Refused for certain: the draft is the waiter's again, or it is sent.
    if let Err(error) = client.draft_send(TABLE).await {
        assert_eq!(code::<()>(Err(error)), "rate_limited");
        assert_eq!(client.draft(TABLE).unwrap().state, DraftState::Editing);
        tokio::time::sleep(Duration::from_millis(1100)).await;
        client.draft_send(TABLE).await.unwrap();
    }
    assert_eq!(rig.till.count("SELECT COUNT(*) FROM order_lines"), 1);
    assert!(matches!(client.phase(), Phase::LoggedIn { .. }));
}

#[tokio::test(flavor = "multi_thread")]
async fn the_cashier_at_the_till_is_not_the_handhelds() {
    let rig = Rig::ready().await;
    rig.till.at_till(CASHIER);
    rig.client().logout().await.unwrap();
    assert!(rig.till.session.lock().unwrap().is_some());
}
