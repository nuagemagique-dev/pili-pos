//! Tests of the service settings and cash position facades (engine modules `service_settings` and
//! `cash_position`): the records are the engine's field by field, and the methods reach the engine.

use pos_engine::commands::{cash_position as cash, service_settings as service};
use pos_ffi::PosError;
use pos_ffi::records::cash_position::CashPosition;
use pos_ffi::records::common::{contract_inp, contract_out};
use pos_ffi::records::service_settings::ServiceSettings;

use crate::support::{MANAGER_INSZ, MANAGER_PIN};

fn code(err: &PosError) -> &str {
    match err {
        PosError::Coded { code, .. } => code,
        other => panic!("expected a coded error, got {other:?}"),
    }
}

#[test]
fn the_records_are_the_engines_field_by_field() {
    let input = ServiceSettings {
        return_to_tables: false,
        table_wait_minutes: 45,
    };
    let engine: service::ServiceSettings = contract_inp(&input).unwrap();
    assert_eq!(contract_out::<_, ServiceSettings>(&engine).unwrap(), input);

    let position: CashPosition = contract_out(&cash::CashPosition {
        counted_cents: Some(20_000),
        counted_at: Some("2026-12-26T10:00:00+01:00".into()),
        cash_sales_cents: 5_000,
        cash_in_cents: 1_000,
        cash_out_cents: 500,
        expected_cents: Some(25_500),
    })
    .unwrap();
    assert_eq!(position.counted_cents, Some(20_000));
    assert_eq!(position.expected_cents, Some(25_500));
}

#[tokio::test(flavor = "multi_thread")]
async fn the_methods_reach_the_engine() {
    let te = crate::support::open_seeded().await;
    let e = &te.engine;
    assert_eq!(
        code(&e.get_cash_position().await.unwrap_err()),
        "not_logged_in"
    );
    e.login(MANAGER_INSZ.into(), Some(MANAGER_PIN.into()))
        .await
        .unwrap();
    let mut settings = e.get_service_settings().await.unwrap();
    assert!(settings.return_to_tables);
    assert_eq!(settings.table_wait_minutes, 30);
    settings.table_wait_minutes = 0;
    assert_eq!(
        e.set_service_settings(settings.clone()).await.unwrap(),
        settings
    );
    settings.table_wait_minutes = 4;
    assert_eq!(
        code(&e.set_service_settings(settings).await.unwrap_err()),
        "service_settings_invalid"
    );
    assert_eq!(e.get_cash_position().await.unwrap().expected_cents, None);
    e.shutdown().await.unwrap();
}
