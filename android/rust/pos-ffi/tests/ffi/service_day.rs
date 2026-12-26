//! Tests of the service settings and cash position facades (engine modules `service_settings` and
//! `cash_position`): the records are the engine's field by field, and the methods reach the engine.

use pos_engine::commands::{
    cash_position as cash, forgotten_shifts, open_day, service_settings as service,
};
use pos_ffi::PosError;
use pos_ffi::records::cash_position::CashPosition;
use pos_ffi::records::common::{contract_inp, contract_out};
use pos_ffi::records::forgotten_shifts::ForgottenShift;
use pos_ffi::records::open_day::OpenDay;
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

    let day: OpenDay = contract_out(&open_day::OpenDay {
        ticket_count: 3,
        sales_cents: 9_002,
        cash_cents: 1_000,
        card_cents: 7_000,
        other_cents: 1_000,
        rounding_cents: -2,
        has_events: true,
        has_drawer_count: true,
    })
    .unwrap();
    assert_eq!((day.ticket_count, day.rounding_cents), (3, -2));
    assert!(day.has_events && day.has_drawer_count);

    let shift: ForgottenShift = contract_out(&forgotten_shifts::ForgottenShift {
        shift_id: 7,
        insz: MANAGER_INSZ.into(),
        name: "Li".into(),
        started_at: "2026-12-25T17:00:00Z".into(),
        ended_at: None,
        left_at: Some("2026-12-25T22:00:00Z".into()),
    })
    .unwrap();
    assert_eq!((shift.shift_id, shift.name.as_str()), (7, "Li"));
    assert_eq!(shift.left_at.as_deref(), Some("2026-12-25T22:00:00Z"));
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
    assert_eq!(e.get_open_day().await.unwrap().ticket_count, 0);
    assert_eq!(e.get_forgotten_shift().await.unwrap(), None);
    assert!(e.list_forgotten_shifts().await.unwrap().is_empty());
    assert_eq!(
        code(&e.set_shift_left_at(999, "23:00".into()).await.unwrap_err()),
        "presence_not_in"
    );
    assert!(
        e.close_forgotten_shift("23:00".into())
            .await
            .unwrap()
            .success
    );
    e.shutdown().await.unwrap();
}
