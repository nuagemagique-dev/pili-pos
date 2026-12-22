//! Tests of the FDM token facade (engine module `fdm_token`): `get_fdm_token_state`,
//! `set_fdm_token`.

use pos_engine::commands::fdm_token as engine;
use pos_ffi::PosError;
use pos_ffi::records::common::contract_out;
use pos_ffi::records::fdm_token::FdmTokenState;

use crate::support::{MANAGER_INSZ, MANAGER_PIN};

const TOKEN: &str = "abcd-efgh-jkmn-pqrs-abcd-efgh-jkmn-pqrs";

fn code(err: &PosError) -> &str {
    match err {
        PosError::Coded { code, .. } => code,
        other => panic!("expected a coded error, got {other:?}"),
    }
}

#[test]
fn the_record_is_the_engines_field_by_field() {
    let back: FdmTokenState = contract_out(&engine::FdmTokenState {
        present: true,
        entered: true,
        changed_at: Some("2026-12-22 14:00:00".into()),
        changed_by: Some("Alice".into()),
    })
    .unwrap();
    assert!(back.present && back.entered);
    assert_eq!(back.changed_at.as_deref(), Some("2026-12-22 14:00:00"));
    assert_eq!(back.changed_by.as_deref(), Some("Alice"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_manager_sets_the_token_and_gets_its_state_only() {
    let te = crate::support::open_seeded().await;
    let e = &te.engine;
    assert_eq!(
        code(&e.set_fdm_token(TOKEN.into()).await.unwrap_err()),
        "not_logged_in"
    );
    e.login("75061189702".into(), Some("4444".into()))
        .await
        .unwrap();
    assert_eq!(
        code(&e.set_fdm_token(TOKEN.into()).await.unwrap_err()),
        "forbidden"
    );
    assert_eq!(
        code(&e.get_fdm_token_state().await.unwrap_err()),
        "forbidden"
    );
    e.login(MANAGER_INSZ.into(), Some(MANAGER_PIN.into()))
        .await
        .unwrap();
    assert!(!e.get_fdm_token_state().await.unwrap().entered);
    let refused = e.set_fdm_token("short".into()).await.unwrap_err();
    assert_eq!(code(&refused), "fdm_token_invalid");
    let state = e.set_fdm_token(TOKEN.into()).await.unwrap();
    assert!(state.present && state.entered && state.changed_by.is_some());
    assert!(!format!("{state:?}").contains(TOKEN));
    assert_eq!(e.get_fdm_token_state().await.unwrap(), state);
    e.shutdown().await.unwrap();
}
