//! The till side of the waiter handhelds (feature `handheld`), through the FFI object the app uses.

#![cfg(feature = "handheld")]
#![expect(
    clippy::unwrap_used,
    reason = "test code: a failed setup is the test's failure"
)]

use std::net::{IpAddr, Ipv4Addr};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use pos_ffi::handheld::{HandheldAdmin, handheld_admin};
use pos_ffi::{EngineOptions, PosEngine, PosError};
use pos_lan::Options;
use pos_lan::types::PairingCode;

const MANAGER: (&str, &str) = ("94060242576", "1111");
const CASHIER: (&str, &str) = ("75061189702", "4444");

const POS_JSON: &str = r#"{
    "pos_id": "CPOS0031234567", "terminal_id": "POS-2-ANDROID", "device_id": "bundle-device",
    "restaurant_name": "Restaurant Test", "restaurant_address": "Rue de l'Exemple 1, 4000 Liege",
    "restaurant_vat": "BE0499999960", "restaurant_est_no": "2123456791",
    "fdm_url": "http://127.0.0.1:9/graphql", "table_count": 25
}"#;

fn open(dir: &Path) -> Arc<PosEngine> {
    let (data, bundle) = (dir.join("data"), dir.join("bundle"));
    if !data.exists() {
        std::fs::create_dir_all(&bundle).unwrap();
        std::fs::write(bundle.join("pos.json"), POS_JSON).unwrap();
        let seed =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../src-tauri/seed_spf_test.sql");
        std::fs::create_dir_all(&data).unwrap();
        pos_engine::install::init_db(&data.join("pos.db"), Some(&seed)).unwrap();
    }
    PosEngine::open(EngineOptions {
        data_dir: data.to_string_lossy().into_owned(),
        config_bundle: bundle.join("pos.json").to_string_lossy().into_owned(),
        device_id: Some("TILL-0001".into()),
        timers: None,
    })
    .unwrap_or_else(|e| panic!("open: {e}"))
}

/// On the loopback and any free port: the tests run beside each other.
fn local(engine: &Arc<PosEngine>) -> Arc<HandheldAdmin> {
    HandheldAdmin::with_options(
        Arc::clone(engine),
        Options {
            address: IpAddr::V4(Ipv4Addr::LOCALHOST),
            port: Some(0),
            ..Options::default()
        },
    )
}

async fn log_in(engine: &PosEngine, (insz, pin): (&str, &str)) {
    engine
        .login(insz.into(), Some(pin.into()))
        .await
        .unwrap_or_else(|e| panic!("login: {e}"));
}

fn code<T: std::fmt::Debug>(result: Result<T, PosError>) -> String {
    match result.unwrap_err() {
        PosError::Coded { code, .. } => code,
        other => panic!("not a code: {other:?}"),
    }
}

async fn is_open(address: &str) -> bool {
    tokio::net::TcpStream::connect(address).await.is_ok()
}

#[tokio::test(flavor = "multi_thread")]
async fn every_admin_function_refuses_who_is_no_manager() {
    let dir = tempfile::tempdir().unwrap();
    let engine = open(dir.path());
    let admin = local(&engine);
    for user in [None, Some(CASHIER)] {
        let expected = if let Some(user) = user {
            log_in(&engine, user).await;
            "forbidden"
        } else {
            "not_logged_in"
        };
        let refusals = [
            code(admin.status().await),
            code(admin.set_enabled(true).await),
            code(admin.set_provider("none".into(), false).await),
            code(admin.begin_pairing("Terrasse".into()).await),
            code(admin.revoke(1).await),
            code(admin.open_payments().await),
            code(admin.acknowledge_conflict(1, "4711".into()).await),
        ];
        assert_eq!(refusals, [expected; 7]);
        // It only closes a door.
        admin.cancel_pairing().await.unwrap();
    }
    // At start nobody is logged in; the switch is off.
    let status = admin.start_if_enabled().await.unwrap();
    assert!(!status.enabled && status.listening.is_none() && status.devices.is_empty());
    engine.shutdown().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_manager_switches_pairs_and_revokes() {
    let dir = tempfile::tempdir().unwrap();
    let engine = open(dir.path());
    let admin = local(&engine);
    log_in(&engine, MANAGER).await;

    assert_eq!(
        code(admin.begin_pairing("Terrasse".into()).await),
        "handheld_disabled"
    );
    let unvalidated = admin.set_provider("worldline_tap".into(), false).await;
    assert_eq!(code(unvalidated), "softpos_unvalidated");
    let other = admin.set_provider("other".into(), true).await;
    assert_eq!(code(other), "handheld_provider_invalid");

    let on = admin.set_enabled(true).await.unwrap();
    let address = on.listening.clone().unwrap();
    assert!(on.enabled && on.provider == "none" && is_open(&address).await);
    assert_eq!(on.simulator_build, cfg!(feature = "handheld-simulator"));

    assert_eq!(
        code(admin.begin_pairing("  ".into()).await),
        "handheld_name_invalid"
    );
    let view = admin.begin_pairing("Terrasse".into()).await.unwrap();
    let qr = PairingCode::decode(&view.qr_text).unwrap();
    assert_eq!(format!("{}:{}", qr.addresses[0], qr.port), address);
    assert_eq!(
        (qr.till_name.as_str(), view.device_name.as_str()),
        ("Restaurant Test", "Terrasse")
    );
    assert!(!format!("{view:?}").contains(&view.qr_text));
    admin.cancel_pairing().await.unwrap();
    assert_eq!(admin.revoke(99).await.unwrap().devices.len(), 0);

    let off = admin.set_enabled(false).await.unwrap();
    assert!(!off.enabled && off.listening.is_none() && !is_open(&address).await);
    engine.shutdown().await.unwrap();
}

/// The server never keeps the engine open, and comes back with the switch.
#[tokio::test(flavor = "multi_thread")]
async fn the_engine_shuts_down_and_the_next_start_listens_again() {
    let dir = tempfile::tempdir().unwrap();
    let engine = open(dir.path());
    let admin = local(&engine);
    log_in(&engine, MANAGER).await;
    let on = admin.set_enabled(true).await.unwrap();
    let address = on.listening.unwrap();

    let started = Instant::now();
    engine.shutdown().await.unwrap();
    assert!(
        started.elapsed() < Duration::from_secs(10),
        "{:?}",
        started.elapsed()
    );
    assert!(!is_open(&address).await);
    assert!(matches!(admin.status().await, Err(PosError::EngineClosed)));

    let engine = open(dir.path());
    let admin = local(&engine);
    let again = admin.start_if_enabled().await.unwrap();
    assert!(is_open(&again.listening.unwrap()).await);
    engine.shutdown().await.unwrap();
}

/// What the app calls: nothing listens before the switch is on.
#[tokio::test(flavor = "multi_thread")]
async fn the_exported_constructor_starts_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let engine = open(dir.path());
    let admin = handheld_admin(Arc::clone(&engine)).await;
    let status = admin.start_if_enabled().await.unwrap();
    assert_eq!(status.listening, None);
    engine.shutdown().await.unwrap();
}
