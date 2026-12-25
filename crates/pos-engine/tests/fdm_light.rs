//! The FDM light turns red for an FDM that is down, not for one lost
//! packet: an unanswered status query is asked once more first, and a
//! signature the FDM just gave turns a red light green at once.

#![expect(
    clippy::unwrap_used,
    reason = "test code: a failed setup is the test's failure"
)]

use pos_engine_testkit as common;

use common::*;

use pos_core::user::UserRole;
use pos_engine::commands::checkout::do_check_fdm_status;
use pos_engine::commands::fdm_monitor::{FdmSeverity, do_fdm_check_now, do_fdm_health};
use pos_engine::commands::financial::{DrawerAfter, MoneyDirection, do_money_in_out};

const OPERATOR: &str = "75061189702";

async fn setup() -> (TestApp, LossyFdm) {
    let fdm = LossyFdm::start().await;
    let app = TestApp::new().await;
    app.use_lossy_fdm(&fdm);
    app.login_as(OPERATOR, UserRole::Admin);
    (app, fdm)
}

async fn sign_something(app: &TestApp) -> bool {
    do_money_in_out(
        &app.state,
        OPERATOR.into(),
        10_000,
        MoneyDirection::In,
        "float".into(),
        DrawerAfter::Leave,
    )
    .await
    .unwrap()
    .success
}

#[tokio::test]
async fn one_lost_status_query_does_not_turn_the_light_red() {
    let (app, fdm) = setup().await;
    fdm.lose_statuses(1);
    let health = do_fdm_check_now(&app.state).await.unwrap();
    assert!(health.answered && health.connected, "{health:?}");
    assert_eq!(fdm.sent_op("other").len(), 2, "asked once more");
}

#[tokio::test]
async fn two_lost_status_queries_turn_it_red_and_the_next_check_asks_again() {
    let (app, fdm) = setup().await;
    fdm.lose_statuses(2);
    let health = do_fdm_check_now(&app.state).await.unwrap();
    assert!(!health.answered);
    assert_eq!(health.severity, FdmSeverity::Blocking);
    assert_eq!(fdm.sent_op("other").len(), 2, "twice, no more");

    // The failure is not remembered: "check again" asks the FDM.
    let health = do_fdm_check_now(&app.state).await.unwrap();
    assert!(health.connected, "{health:?}");
}

#[tokio::test]
async fn an_accepted_signature_turns_a_red_light_green() {
    let (app, fdm) = setup().await;
    fdm.lose_statuses(2);
    assert!(!do_fdm_check_now(&app.state).await.unwrap().answered);

    assert!(sign_something(&app).await);
    let health = do_fdm_health(&app.state).unwrap().unwrap();
    assert!(health.answered && health.connected, "{health:?}");
    assert_eq!(health.severity, FdmSeverity::Info);
    assert_eq!(health.code, None);
    assert!(!health.mandatory);
    assert!(health.next_check_at.is_some(), "a session is open");
}

#[tokio::test]
async fn a_lost_sign_answer_leaves_a_red_light_red() {
    let (app, fdm) = setup().await;
    fdm.lose_statuses(2);
    assert!(!do_fdm_check_now(&app.state).await.unwrap().answered);
    fdm.lose_first("signMoneyInOut");
    assert!(!sign_something(&app).await);
    assert!(!do_fdm_health(&app.state).unwrap().unwrap().answered);
}

#[tokio::test]
async fn a_signature_during_a_failing_check_keeps_the_light_green() {
    let (app, fdm) = setup().await;
    fdm.lose_statuses(2);
    // The second query goes half a second after the first: the signature
    // comes in between.
    let (health, signed) = tokio::join!(do_fdm_check_now(&app.state), async {
        tokio::time::sleep(std::time::Duration::from_millis(150)).await;
        sign_something(&app).await
    });
    assert!(signed);
    assert!(health.unwrap().connected);
    assert!(do_fdm_health(&app.state).unwrap().unwrap().connected);
}

/// What the FDM says about itself is not wiped by a signature.
#[tokio::test]
async fn a_signature_keeps_a_warning_of_the_fdm() {
    let app = TestApp::new().await;
    app.login_as(OPERATOR, UserRole::Admin);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let mock = pos_fdm_mock::app_with(pos_fdm_mock::Control {
        warnings: vec!["BUFFER_NEAR_FULL".into()],
        ..Default::default()
    });
    tokio::spawn(async move { axum::serve(listener, mock).await.unwrap() });
    app.state.config.lock().unwrap().fdm_url = format!("http://{addr}/graphql");

    let before = do_fdm_check_now(&app.state).await.unwrap();
    assert_eq!(before.code.as_deref(), Some("BUFFER_NEAR_FULL"));
    assert!(sign_something(&app).await);
    assert_eq!(do_fdm_health(&app.state).unwrap(), Some(before));
}

#[tokio::test]
async fn an_unanswered_status_is_not_kept_for_the_next_screen() {
    let (app, fdm) = setup().await;
    fdm.lose_statuses(2);
    let down = do_check_fdm_status(&app.state).await.unwrap();
    assert_eq!(down["connected"], false);
    let up = do_check_fdm_status(&app.state).await.unwrap();
    assert_eq!(up["initialized"], true);
}
