//! Tests of the staff switch facade (engine module `staff_switch`): `get_staff_switch`,
//! `set_staff_switch`, `switch_user`.
//!
//! (a) Contract: the FFI record is the engine's field by field; an unknown key is a contract error.
//!
//! (b) Wiring on the seeded engine: off by default, the refusals carry their code, a manager on
//! shift is ready once the option is on.

use pos_engine::commands::staff_switch as engine;
use pos_ffi::PosError;
use pos_ffi::records::common::contract_out;
use pos_ffi::records::staff_switch::StaffSwitch;
use serde_json::json;

use crate::support::{MANAGER_INSZ, MANAGER_PIN};

const CASHIER_INSZ: &str = "75061189702";

fn code(err: &PosError) -> &str {
    match err {
        PosError::Coded { code, .. } => code,
        other => panic!("expected a coded error, got {other:?}"),
    }
}

// ───────────────────────────── (a) contract ─────────────────────────────

#[test]
fn the_record_is_the_engines_field_by_field() {
    let record: StaffSwitch = contract_out(&engine::StaffSwitch {
        enabled: true,
        ready: vec![MANAGER_INSZ.to_string()],
    })
    .unwrap();
    assert!(record.enabled);
    assert_eq!(record.ready, [MANAGER_INSZ]);
}

#[test]
fn an_unknown_key_is_a_contract_error() {
    let value = json!({ "enabled": true, "ready": [], "surprise": 1 });
    assert!(serde_json::from_value::<StaffSwitch>(value).is_err());
}

// ───────────────────────────── (b) wiring ─────────────────────────────

#[tokio::test(flavor = "multi_thread")]
async fn the_option_and_its_refusals() {
    let te = crate::support::open_seeded().await;
    let e = &te.engine;
    // Read on the login screen, before any session.
    let off = e.get_staff_switch().await.unwrap();
    assert!(!off.enabled && off.ready.is_empty());
    assert_eq!(
        code(&e.set_staff_switch(true).await.unwrap_err()),
        "not_logged_in"
    );
    assert_eq!(
        code(&e.switch_user(MANAGER_INSZ.into()).await.unwrap_err()),
        "not_logged_in"
    );

    e.login(MANAGER_INSZ.into(), Some(MANAGER_PIN.into()))
        .await
        .unwrap();
    assert_eq!(
        code(&e.switch_user(CASHIER_INSZ.into()).await.unwrap_err()),
        "staff_switch_off"
    );
    assert!(e.set_staff_switch(true).await.unwrap().enabled);
    assert_eq!(
        code(&e.switch_user(CASHIER_INSZ.into()).await.unwrap_err()),
        "pin_required"
    );
    // One's own name: the session goes on.
    let same = e.switch_user(MANAGER_INSZ.into()).await.unwrap();
    assert_eq!(same.insz, MANAGER_INSZ);
    e.shutdown().await.unwrap();
}
