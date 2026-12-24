use std::sync::atomic::Ordering;
use std::time::Duration;

use pos_handheld::{ClientEvent, NewLine, Phase};
use pos_lan_types::{HardwareIdSource, PairRequest, PairingCode};

use crate::rig::{PaymentApp, Rig, Tap, code, event, eventually, log};
use crate::till::{DEVICE_TOKEN, Fault, ORDER, PIN, SECRET, SESSION_TOKEN};

fn tea() -> NewLine {
    NewLine {
        product_id: 2,
        quantity: 1,
        option_ids: vec![],
        note: None,
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn pairing_survives_a_restart_and_the_session_does_not() {
    let mut rig = Rig::ready().await;
    let pair = rig.till.seen("POST /pair").remove(0);
    assert_eq!((pair.token, pair.proto.as_deref()), (None, Some("1")));
    let request: PairRequest = serde_json::from_value(pair.body).unwrap();
    assert_eq!(request.hardware_id, "V3H-0001");
    assert_eq!(request.hardware_id_source, HardwareIdSource::Device);
    assert!(matches!(rig.client().phase(), Phase::LoggedIn { user } if user.can_charge));
    let status = rig.client().status().await.unwrap();
    assert_eq!(status.device_name, "Terminal 1");

    rig.restart();
    let logged_out = Phase::LoggedOut {
        till_name: "Caisse 1".to_owned(),
    };
    assert_eq!(rig.client().phase(), logged_out);
    assert_eq!(code(rig.client().tables().await), "login_required");
    rig.client().staff().await.unwrap();

    rig.kill();
    let database = rig.database();
    let holds = |text: &str| {
        database
            .windows(text.len())
            .any(|window| window == text.as_bytes())
    };
    assert!(holds("Caisse 1"));
    for secret in [DEVICE_TOKEN, SESSION_TOKEN, PIN] {
        assert!(!holds(secret), "{secret} is in the database");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_typed_serial_number_is_used_when_the_device_gives_none() {
    let mut rig = Rig::unpaired().await;
    rig.hardware_id = None;
    rig.restart();
    let qr = rig.till.qr();
    for bad in [None, Some("abc".to_owned()), Some("with space".to_owned())] {
        assert_eq!(
            code(rig.client().pair(qr.clone(), bad).await),
            "hardware_id_invalid"
        );
    }
    assert!(
        rig.till.seen("POST /pair").is_empty(),
        "the code was used up"
    );
    rig.client()
        .pair(qr, Some(" SN-12345 ".to_owned()))
        .await
        .unwrap();
    let request: PairRequest =
        serde_json::from_value(rig.till.seen("POST /pair").remove(0).body).unwrap();
    assert_eq!(request.hardware_id, "SN-12345");
    assert_eq!(request.hardware_id_source, HardwareIdSource::Typed);
}

#[tokio::test(flavor = "multi_thread")]
async fn other_qr_codes_are_refused_here() {
    let rig = Rig::unpaired().await;
    let client = rig.client();
    assert_eq!(
        code(client.pair("https://x.be".into(), None).await),
        "qr_invalid"
    );
    let mut newer = PairingCode::decode(&rig.till.qr()).unwrap();
    newer.v = 2;
    assert_eq!(code(client.pair(newer.encode(), None).await), "qr_version");
    rig.till
        .fault("POST /pair", Fault::Refuse("pairing_invalid"));
    assert_eq!(
        code(client.pair(rig.till.qr(), None).await),
        "pairing_invalid"
    );
    assert_eq!(client.phase(), Phase::Unpaired);
    assert_eq!(code(client.staff().await), "not_paired");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failing_key_store_unpairs_only_until_the_next_start() {
    let mut rig = Rig::ready().await;
    rig.kill();
    rig.keys.broken.store(true, Ordering::SeqCst);
    rig.open();
    assert_eq!(rig.client().phase(), Phase::Unpaired);
    assert_eq!(
        code(rig.client().pair(rig.till.qr(), None).await),
        "storage"
    );
    rig.kill();
    rig.keys.broken.store(false, Ordering::SeqCst);
    rig.open();
    rig.client().staff().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_revoked_device_forgets_its_token_and_keeps_its_drafts() {
    let mut rig = Rig::ready().await;
    rig.client().draft_add(7, tea()).unwrap();
    // The long-poll finds out by itself.
    rig.till.touch(|data| data.revoked = true);
    event(rig.client(), |e| *e == ClientEvent::Unpaired).await;
    assert_eq!(rig.client().phase(), Phase::Unpaired);
    rig.restart();
    assert_eq!(rig.client().phase(), Phase::Unpaired);

    rig.client().pair(rig.till.qr(), None).await.unwrap();
    assert_eq!(rig.client().draft(7).unwrap().lines.len(), 1);

    // Another till: its products are others.
    let other = crate::till::Till::start().await;
    rig.client().pair(other.qr(), None).await.unwrap();
    assert!(rig.client().draft(7).unwrap().lines.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn an_expired_session_asks_for_the_pin_again() {
    let rig = Rig::ready().await;
    rig.client().draft_add(7, tea()).unwrap();
    rig.till.data().session_dead = true;
    assert_eq!(code(rig.client().tables().await), "session_expired");
    event(rig.client(), |e| *e == ClientEvent::SessionExpired).await;
    assert!(matches!(rig.client().phase(), Phase::LoggedOut { .. }));
    let wrong = rig.client().login("s1".into(), "0000".into()).await;
    assert_eq!(code(wrong), "pin_wrong");
    rig.log_in().await;
    assert_eq!(
        rig.client().tables().await.unwrap().tables[1].draft_count,
        1
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn logging_out_works_without_the_till() {
    let rig = Rig::ready().await;
    rig.till.go_offline();
    rig.client().logout().await.unwrap();
    assert!(matches!(rig.client().phase(), Phase::LoggedOut { .. }));
}

#[tokio::test(flavor = "multi_thread")]
async fn changes_and_the_link_are_announced() {
    let rig = Rig::ready().await;
    let client = rig.client();
    let link = |online| ClientEvent::Link {
        online,
        fdm_connected: online,
        training: false,
    };
    event(client, |e| *e == link(true)).await;
    eventually("the long-poll waits", || {
        rig.till.seen("GET /changes").len() > 1
    })
    .await;

    rig.till.touch(|data| data.tables_rev += 1);
    event(client, |e| *e == ClientEvent::TablesChanged).await;
    rig.till.touch(|data| {
        data.menu_rev += 1;
        data.sold_out = true;
    });
    event(client, |e| *e == ClientEvent::MenuChanged).await;
    let menu = client.menu().await.unwrap();
    assert!(menu.categories[0].products[1].sold_out && !menu.stale);

    rig.till.touch(|data| data.fdm_down = true);
    let fdm_down = |e: &ClientEvent| {
        matches!(
            e,
            ClientEvent::Link {
                online: true,
                fdm_connected: false,
                ..
            }
        )
    };
    event(client, fdm_down).await;

    rig.till.go_offline();
    event(client, |e| *e == link(false)).await;
    rig.till.data().fdm_down = false;
    rig.till.go_online();
    event(client, |e| *e == link(true)).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_menu_and_the_tables_are_kept_for_when_the_till_is_away() {
    let mut rig = Rig::ready().await;
    rig.client().menu().await.unwrap();
    eventually("the menu is known to be current", || {
        !rig.till.seen("GET /changes").is_empty()
    })
    .await;
    let asked = rig.till.seen("GET /menu").len();
    rig.client().menu().await.unwrap();
    assert_eq!(rig.till.seen("GET /menu").len(), asked);
    rig.client().tables().await.unwrap();

    rig.restart();
    rig.log_in().await;
    rig.till.go_offline();
    // A new menu is announced nowhere now; the last one still serves.
    let tables = rig.client().tables().await.unwrap();
    assert!(tables.stale_since.is_some());
    assert_eq!(tables.tables.len(), 2);
    let table = rig.client().table(4).await.unwrap();
    assert!(table.stale && table.order.is_none());
    assert_eq!(table.card.order_id, Some(ORDER));
    rig.client().draft_add(4, tea()).unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn one_client_per_directory_and_closed_is_closed() {
    let rig = Rig::ready().await;
    assert_eq!(code(rig.try_open()), "storage");
    let waiting = tokio::spawn({
        let client = std::sync::Arc::clone(rig.client());
        async move { event(&client, |e| *e == ClientEvent::Closed).await }
    });
    tokio::time::sleep(Duration::from_millis(50)).await;
    rig.client().shutdown();
    waiting.await.unwrap();
    assert_eq!(code(rig.client().staff().await), "closed");
    assert_eq!(code(rig.client().draft(4)), "closed");
}

#[tokio::test(flavor = "multi_thread")]
async fn no_secret_is_logged() {
    let rig = Rig::ready().await;
    let client = rig.client();
    client.draft_add(4, tea()).unwrap();
    client.draft_send(4).await.unwrap();
    let mut app = PaymentApp::default();
    let payment = client.payment_start(ORDER, 2000).await.unwrap();
    let launch = client
        .payment_launch(payment.reference.clone())
        .await
        .unwrap();
    let mut extras = app.charge(&launch, Tap::Approve).unwrap();
    extras.insert("RECEIPT".into(), "card-receipt-very-secret".into());
    client
        .payment_answer(payment.reference, Some(extras))
        .await
        .unwrap();
    eventually("the ticket", || !client.print_jobs().unwrap().is_empty()).await;
    rig.till.go_offline();
    assert_eq!(code(client.staff().await), "offline");

    let log = log().text();
    assert!(log.contains("no answer"), "nothing was logged");
    let secrets = [
        DEVICE_TOKEN,
        SESSION_TOKEN,
        PIN,
        &pos_lan_types::encode_token(&SECRET),
        "card-receipt-very-secret",
    ];
    for line in log.lines() {
        assert!(
            !secrets.iter().any(|s| line.contains(s)),
            "secret in: {line}"
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_panic_is_an_error_and_the_client_goes_on() {
    let rig = Rig::unpaired().await;
    rig.keys.panics.store(true, Ordering::SeqCst);
    assert_eq!(
        code(rig.client().pair(rig.till.qr(), None).await),
        "internal"
    );
    rig.keys.panics.store(false, Ordering::SeqCst);
    rig.client().pair(rig.till.qr(), None).await.unwrap();
    rig.log_in().await;
}
