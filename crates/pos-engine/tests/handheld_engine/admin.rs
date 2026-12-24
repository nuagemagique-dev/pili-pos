//! Pairing, revocation, logins and rights, and no secret in the logs.

use std::sync::{Arc, Mutex};

use pos_core::user::UserRole;
use pos_engine::commands::access;
use pos_engine::commands::auth::{do_deactivate_user, do_login, do_set_pin};
use pos_engine::commands::handheld::{
    self, HANDHELD_DISABLED, HANDHELD_NAME_INVALID, HANDHELD_PAYMENT_OPEN,
    HANDHELD_PROVIDER_INVALID, HANDHELD_SIGN_PENDING,
};
use pos_engine::commands::session::do_lock_session;
use pos_engine::commands::social::{do_clock_out_employee, do_end_shift};
use pos_lan_types::{CardResult, LoginRequest, StaffRole, decode_token};

use crate::support::*;

#[tokio::test]
async fn a_pairing_code_is_used_once_and_survives_wrong_ones() {
    let till = Till::new().await;
    assert_eq!(
        code(till.try_pair("AAAA", HARDWARE).map(|_| ())),
        "pairing_invalid"
    );
    till.at_till(MANAGER);
    let started = handheld::begin_pairing(&till, " Terrasse ").unwrap();
    assert_eq!(started.device_name, "Terrasse");
    assert_eq!(decode_token(&started.secret).unwrap().len(), 16);
    assert!(!format!("{started:?}").contains(&started.secret));
    // A refused hardware id does not use the code up.
    let pair = |secret: &str, id: &str| till.try_pair(secret, id).map(|h| h.id);
    let own = till.config().device_id.to_ascii_lowercase();
    assert_eq!(code(pair(&started.secret, "a b")), "hardware_id_invalid");
    assert_eq!(code(pair(&started.secret, &own)), "hardware_id_in_use");
    pair(&started.secret, HARDWARE).unwrap();
    assert_eq!(code(pair(&started.secret, "OTHER-1")), "pairing_invalid");

    let started = handheld::begin_pairing(&till, "Bar").unwrap();
    // Anyone on the network can send wrong codes: the right one stays (R8).
    for _ in 0..50 {
        assert_eq!(
            code(pair("AAAAAAAAAAAAAAAAAAAAAA", "OTHER-1")),
            "pairing_invalid"
        );
    }
    let bar = pair(&started.secret, "OTHER-1").unwrap();
    handheld::revoke(&till, bar).unwrap();

    let started = handheld::begin_pairing(&till, "Bar").unwrap();
    handheld::cancel_pairing(&till).unwrap();
    assert_eq!(code(pair(&started.secret, "OTHER-1")), "pairing_invalid");
    // In use by the paired one, whatever the case.
    let started = handheld::begin_pairing(&till, "Bar").unwrap();
    let same = HARDWARE.to_ascii_lowercase();
    assert_eq!(code(pair(&started.secret, &same)), "hardware_id_in_use");
    // The code of before a new one is dead.
    let newer = handheld::begin_pairing(&till, "Bar").unwrap();
    assert_eq!(code(pair(&started.secret, "OTHER-1")), "pairing_invalid");
    pair(&newer.secret, "OTHER-1").unwrap();
}

#[tokio::test(start_paused = true)]
async fn a_pairing_code_expires_and_a_session_ends_when_idle() {
    let (till, h) = Till::charging().await;
    till.at_till(MANAGER);
    let started = handheld::begin_pairing(&till, "Bar").unwrap();
    tokio::time::advance(std::time::Duration::from_secs(301)).await;
    handheld::tables(&till, &till.caller(&h)).unwrap();
    let late = till.try_pair(&started.secret, "OTHER-1").map(|_| ());
    assert_eq!(code(late), "pairing_invalid");

    // Requests of the user keep the session, those of the device do not.
    for _ in 0..3 {
        tokio::time::advance(std::time::Duration::from_secs(600)).await;
        handheld::tables(&till, &till.caller(&h)).unwrap();
    }
    for _ in 0..2 {
        tokio::time::advance(std::time::Duration::from_secs(500)).await;
        let caller = till.caller(&h);
        handheld::staff(&till, &caller).unwrap();
        if !caller.logged_in() {
            let refused = handheld::tables(&till, &caller);
            assert_eq!(code(refused), "session_expired");
            return;
        }
    }
    panic!("still logged in after 1000 s without a user request");
}

#[tokio::test]
async fn at_most_five_devices_and_a_revoked_one_makes_room() {
    let till = Till::new().await;
    let devices: Vec<Handheld> = (0..5).map(|n| till.paired(&format!("V3H-{n}"))).collect();
    till.at_till(MANAGER);
    assert_eq!(
        handheld::begin_pairing(&till, "Six").unwrap_err(),
        "too_many_devices"
    );
    let status = handheld::revoke(&till, devices[0].id).unwrap();
    assert_eq!(status.devices.len(), 5, "kept as the record of the pairing");
    assert!(status.devices[4].revoked_at.is_some());
    let gone = handheld::authenticate(&till, &devices[0].token, None).map(|_| ());
    assert_eq!(code(gone), "device_unknown");
    // The same device can come back.
    till.paired("V3H-0");
    let deleted = {
        let db = till.db.lock().unwrap();
        db.execute("DELETE FROM handheld_devices", []).is_err()
    };
    assert!(deleted, "device rows are never deleted");
}

#[tokio::test]
async fn only_a_manager_at_the_till_administers() {
    let (till, h) = Till::charging().await;
    let refusals = || {
        [
            handheld::status_for_admin(&till).map(drop),
            handheld::set_enabled(&till, false).map(drop),
            handheld::set_provider(&till, "none", false).map(drop),
            handheld::begin_pairing(&till, "x").map(drop),
            handheld::open_payments(&till).map(drop),
            handheld::acknowledge_conflict(&till, 1, PIN),
            handheld::revoke(&till, h.id).map(drop),
        ]
    };
    for refused in refusals() {
        assert_eq!(refused, Err("not_logged_in".into()));
    }
    for insz in [CASHIER, APPRENTICE] {
        till.at_till(insz);
        for refused in refusals() {
            assert_eq!(refused, Err("forbidden".into()));
        }
    }
    till.at_till(MANAGER);
    for name in ["  ", &"n".repeat(41)] {
        let refused = handheld::begin_pairing(&till, name).unwrap_err();
        assert_eq!(refused, HANDHELD_NAME_INVALID);
    }
    let provider = |name, accept| handheld::set_provider(&till, name, accept).map(drop);
    assert_eq!(
        provider("worldline_tap", false),
        Err("softpos_unvalidated".into())
    );
    assert_eq!(
        provider("other", true),
        Err(HANDHELD_PROVIDER_INVALID.into())
    );
    assert_eq!(
        provider("simulator", true).is_ok(),
        cfg!(feature = "handheld-simulator")
    );
}

/// The code on the screen is the manager's: it ends with their session, and
/// closing the page works after the till locked itself (R7).
#[tokio::test]
async fn the_pairing_code_ends_with_the_managers_session() {
    let till = Till::new().await;
    let begin = || {
        till.at_till(MANAGER);
        handheld::begin_pairing(&till, "Bar").unwrap().secret
    };
    let dead = |secret: &str| code(till.try_pair(secret, "OTHER-1").map(|_| ()));

    let secret = begin();
    access::close_session(&till).unwrap();
    assert_eq!(dead(&secret), "pairing_invalid", "logout");

    // The idle lock ends the same way.
    let secret = begin();
    do_lock_session(&till).await.unwrap();
    assert_eq!(dead(&secret), "pairing_invalid", "lock");

    let secret = begin();
    do_login(&till, CASHIER.into(), Some(PIN.into())).unwrap();
    assert_eq!(dead(&secret), "pairing_invalid", "somebody else logs in");

    let secret = begin();
    till.lock_till();
    handheld::cancel_pairing(&till).unwrap();
    assert_eq!(dead(&secret), "pairing_invalid", "cancelled without a role");
}

fn shifts_of(till: &Till, insz: &str) -> i64 {
    till.count(&format!(
        "SELECT COUNT(*) FROM staff_shifts WHERE user_insz = '{insz}'"
    ))
}

/// A shift that ends, a new PIN and a closed account end the handheld
/// sessions of that person, and of nobody else (R2).
#[tokio::test]
async fn leaving_ends_the_handheld_sessions_of_that_person() {
    let (till, h) = Till::charging().await;
    let mut other = till.handheld("V3H-SN:0002", APPRENTICE);
    let mut h = h;
    handheld::sign_clock_ins(&till).await;
    let live = |h: &Handheld| till.caller(h).logged_in();

    // End of shift at the till, by themselves.
    let ended = do_end_shift(&till, CASHIER.into(), Some(PIN.into()))
        .await
        .unwrap();
    assert!(ended.success, "{:?}", ended.error);
    assert!(!live(&h));
    assert!(live(&other));

    // The same with the FDM down: they are leaving all the same. (A login in
    // the second of a clock-out is taken as its past.)
    tokio::time::sleep(std::time::Duration::from_millis(1100)).await;
    till.log_in(&mut h, CASHIER);
    handheld::sign_clock_ins(&till).await;
    till.fdm_up(false);
    let ended = do_end_shift(&till, CASHIER.into(), Some(PIN.into()))
        .await
        .unwrap();
    assert!(!ended.success);
    assert!(!live(&h));
    till.fdm_up(true);

    // Clocked out by a manager.
    till.log_in(&mut h, CASHIER);
    till.at_till(MANAGER);
    let out = do_clock_out_employee(&till, CASHIER.into()).await.unwrap();
    assert!(out.success, "{:?}", out.error);
    assert!(!live(&h));

    // A manager sets a new PIN; the person sets their own.
    till.log_in(&mut h, CASHIER);
    till.at_till(MANAGER);
    do_set_pin(&till, CASHIER.into(), "2580".into(), Some(PIN.into())).unwrap();
    assert!(!live(&h));
    h.session = Some(till.try_login(&h, CASHIER, "2580").unwrap());
    till.at_till(CASHIER);
    do_set_pin(&till, CASHIER.into(), PIN.into(), None).unwrap();
    assert!(!live(&h));

    // The account is closed, and opened again: the old session stays dead.
    till.log_in(&mut h, CASHIER);
    till.at_till(MANAGER);
    do_deactivate_user(&till, CASHIER.into()).unwrap();
    assert!(!live(&h));
    till.db
        .lock()
        .unwrap()
        .execute("UPDATE users SET active = 1 WHERE insz = ?1", [CASHIER])
        .unwrap();
    assert!(!live(&h));
    assert!(live(&other), "nobody else was logged out");
    till.log_in(&mut other, APPRENTICE);
}

/// The clock-in a login queued while the FDM was down is not signed once the
/// person is gone (R2).
#[tokio::test]
async fn leaving_forgets_the_clock_in_of_the_login() {
    let till = Till::new().await;
    let h = till.paired(HARDWARE);
    till.fdm_up(false);
    till.try_login(&h, CASHIER, PIN).unwrap();
    handheld::sign_clock_ins(&till).await;
    till.at_till(MANAGER);
    do_set_pin(&till, CASHIER.into(), "2580".into(), Some(PIN.into())).unwrap();
    till.fdm_up(true);
    handheld::sign_clock_ins(&till).await;
    assert_eq!(shifts_of(&till, CASHIER), 0);
    // Kept while they stay.
    till.fdm_up(false);
    till.try_login(&h, APPRENTICE, PIN).unwrap();
    handheld::sign_clock_ins(&till).await;
    till.fdm_up(true);
    handheld::sign_clock_ins(&till).await;
    assert_eq!(shifts_of(&till, APPRENTICE), 1);
}

#[tokio::test]
async fn the_switch_goes_off_only_with_nothing_awaited() {
    let (till, h) = Till::charging().await;
    let order = till.send(&h, 5, &[line(SAKE, 1)]).await.order.order_id;
    let reference = uuid();
    till.intent(&h, &reference, order, 650).await.unwrap();
    till.at_till(MANAGER);
    let off = || handheld::set_enabled(&till, false).map(drop);
    assert_eq!(off(), Err(HANDHELD_PAYMENT_OPEN.into()));
    till.result(&h, &reference, CardResult::Cancelled)
        .await
        .unwrap();
    till.fdm.lose_first("signOrder");
    till.send(&h, 5, &[line(SAKE, 1)]).await;
    assert_eq!(off(), Err(HANDHELD_SIGN_PENDING.into()));
    till.send(&h, 5, &[]).await;
    off().unwrap();
    assert!(!handheld::settings(&till).unwrap().enabled);
    let closed = handheld::authenticate(&till, &h.token, h.session.as_deref());
    assert_eq!(code(closed), "not_found");
    assert_eq!(
        handheld::begin_pairing(&till, "x").unwrap_err(),
        HANDHELD_DISABLED
    );
    // On again: paired still, logged out.
    handheld::set_enabled(&till, true).unwrap();
    assert!(!till.caller(&h).logged_in());
}

#[tokio::test]
async fn a_login_checks_the_pin_with_the_tills_throttle() {
    let till = Till::new().await;
    let h = till.paired(HARDWARE);
    let caller = till.caller(&h);
    let staff = handheld::staff(&till, &caller).unwrap().staff;
    let find = |name: &str| staff.iter().find(|s| s.name == name).unwrap();
    assert_eq!(find("Ada").role, StaffRole::Waiter);
    assert_eq!(find("Mia").role, StaffRole::Admin);
    assert_eq!(staff.len(), 4);
    for member in &staff {
        for insz in [MANAGER, CASHIER, APPRENTICE, NO_PIN] {
            assert!(!member.staff_id.contains(insz));
        }
    }

    assert_eq!(code(till.try_login(&h, NO_PIN, "0000")), "pin_required");
    let unknown = LoginRequest {
        staff_id: "nobody".into(),
        pin: PIN.into(),
    };
    assert_eq!(
        code(handheld::login(&till, &caller, &unknown)),
        "user_unknown"
    );
    for _ in 0..4 {
        assert_eq!(code(till.try_login(&h, CASHIER, "0000")), "pin_wrong");
    }
    assert!(code(till.try_login(&h, CASHIER, "0000")).starts_with("pin_locked|seconds="));
    // One throttle: the till refuses the right PIN as well.
    let at_till =
        pos_engine::commands::auth::do_login(&till, CASHIER.into(), Some(PIN.into())).unwrap_err();
    assert!(at_till.starts_with("pin_locked"), "{at_till}");
    assert!(till.till_user().is_none());
}

#[tokio::test]
async fn a_session_belongs_to_one_device_and_one_user_at_a_time() {
    let till = Till::new().await;
    let mut a = till.handheld("V3H-A", CASHIER);
    let b = till.paired("V3H-B");
    let stolen = Handheld {
        session: a.session.clone(),
        ..b
    };
    assert!(!till.caller(&stolen).logged_in());
    let first = a.clone();
    till.log_in(&mut a, MANAGER);
    assert!(!till.caller(&first).logged_in(), "the login before ended");
    assert!(till.caller(&a).logged_in());
    handheld::logout(&till, &till.caller(&a)).unwrap();
    assert!(!till.caller(&a).logged_in());

    // An account closed at the till ends its sessions.
    till.log_in(&mut a, CASHIER);
    till.db
        .lock()
        .unwrap()
        .execute("UPDATE users SET active = 0 WHERE insz = ?1", [CASHIER])
        .unwrap();
    assert!(!till.caller(&a).logged_in());
}

#[tokio::test]
async fn each_function_asks_for_its_role() {
    let (till, cashier) = Till::charging().await;
    let order = till
        .send(&cashier, 5, &[line(SAKE, 1)])
        .await
        .order
        .order_id;
    let nobody = till.paired("V3H-N");
    let apprentice = till.handheld("V3H-W", APPRENTICE);
    let manager = till.handheld("V3H-M", MANAGER);

    let caller = till.caller(&nobody);
    let expired = "session_expired";
    assert_eq!(code(handheld::menu(&till, &caller)), expired);
    assert_eq!(code(handheld::tables(&till, &caller)), expired);
    assert_eq!(code(handheld::table_order(&till, &caller, 5)), expired);
    let sent = till.send_as(&nobody, &uuid(), 5, &[line(SAKE, 1)]).await;
    assert_eq!(code(sent), expired);
    assert_eq!(code(till.pre_bill(&nobody, &uuid(), order).await), expired);
    assert_eq!(
        code(till.intent(&nobody, &uuid(), order, 650).await),
        expired
    );
    // Routes of the device alone.
    handheld::status(&till, &caller).await.unwrap();
    handheld::staff(&till, &caller).unwrap();
    handheld::request_status(&till, &caller, &uuid()).unwrap();

    // An Apprenti orders but does not charge.
    handheld::menu(&till, &till.caller(&apprentice)).unwrap();
    till.send(&apprentice, 5, &[line(SAKE, 1)]).await;
    assert_eq!(
        code(till.pre_bill(&apprentice, &uuid(), order).await),
        "forbidden"
    );
    let intent = till.intent(&apprentice, &uuid(), order, 1300).await;
    assert_eq!(code(intent), "forbidden");
    // A role changed at the till counts at once.
    till.set_role(APPRENTICE, UserRole::Cashier);
    till.pre_bill(&apprentice, &uuid(), order).await.unwrap();
    till.pre_bill(&manager, &uuid(), order).await.unwrap();

    till.set_training(true);
    let sent = till.send_as(&cashier, &uuid(), 5, &[line(SAKE, 1)]).await;
    assert_eq!(code(sent), "handheld_training");
    let bill = till.pre_bill(&cashier, &uuid(), order).await;
    assert_eq!(code(bill), "handheld_training");
}

#[derive(Clone, Default)]
struct Sink(Arc<Mutex<Vec<u8>>>);

impl std::io::Write for Sink {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[tokio::test]
async fn no_token_no_pin_and_no_pairing_secret_reach_a_log_or_the_database() {
    let sink = Sink::default();
    let subscriber = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::TRACE)
        .with_ansi(false)
        .with_writer({
            let sink = sink.clone();
            move || sink.clone()
        })
        .finish();
    let _guard = tracing::subscriber::set_default(subscriber);

    let (till, h) = Till::charging().await;
    till.at_till(MANAGER);
    let started = handheld::begin_pairing(&till, "Bar").unwrap();
    till.try_pair("wrong", "OTHER-1").map(|_| ()).unwrap_err();
    let other = till.try_pair(&started.secret, "OTHER-1").unwrap();
    till.try_login(&h, APPRENTICE, "8642").unwrap_err();
    let order = till.send(&h, 5, &[line(SAKE, 1)]).await.order.order_id;
    let reference = uuid();
    till.intent(&h, &reference, order, 650).await.unwrap();
    till.fdm.lose_first("signSale");
    till.result(&h, &reference, approved(650)).await.unwrap();
    signed(till.result(&h, &reference, approved(650)).await.unwrap());
    till.result(&h, &uuid(), approved(650)).await.unwrap_err();
    tracing::info!(caller = ?till.caller(&h), "marker");

    let log = String::from_utf8(sink.0.lock().unwrap().clone()).unwrap();
    assert!(log.contains("handheld paired"), "captured: {log}");
    assert!(log.contains("marker"));
    let mut files = std::fs::read(till.db_path()).unwrap();
    files.extend(std::fs::read(till.db_path().with_extension("db-wal")).unwrap_or_default());
    let files = String::from_utf8_lossy(&files);
    let session = h.session.clone().unwrap();
    for secret in [&h.token, &other.token, &session, &started.secret] {
        assert!(!log.contains(secret.as_str()));
        assert!(!files.contains(secret.as_str()));
    }
    for pin in [PIN, "8642"] {
        for shape in [
            format!("\"{pin}\""),
            format!("={pin} "),
            format!("pin: {pin}"),
        ] {
            assert!(!log.contains(&shape));
        }
    }
    assert!(!log.contains("**** **** **** 1234"));
}
