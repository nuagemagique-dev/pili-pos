//! A cash movement is checked before the signing lock is taken: a
//! negative amount, a movement of nothing or an empty or overlong reason
//! never reaches the FDM, and never makes the open request be sent again.

use pos_engine_testkit as common;

use common::*;

use wiremock::matchers::{method, path};
use wiremock::{Mock, ResponseTemplate};

use pos_core::user::UserRole;
use pos_engine::commands::errors;
use pos_engine::commands::financial::{
    DrawerAfter, MONEY_REASON_MAX_CHARS, MoneyDirection, do_money_in_out,
};

const MANAGER: &str = "94060242576";

async fn movement(
    app: &TestApp,
    amount_cents: i64,
    direction: MoneyDirection,
    reason: &str,
) -> Result<bool, String> {
    do_money_in_out(
        &app.state,
        MANAGER.into(),
        amount_cents,
        direction,
        reason.into(),
        DrawerAfter::Leave,
    )
    .await
    .map(|r| r.success)
}

#[tokio::test]
async fn a_bad_movement_is_refused_before_anything_is_sent() {
    let app = TestApp::new().await;
    app.login_as(MANAGER, UserRole::Admin);
    // A movement whose answer was lost: the request stays open.
    Mock::given(method("POST"))
        .and(path("/graphql"))
        .respond_with(ResponseTemplate::new(500))
        .mount(&app.fdm)
        .await;
    assert!(
        !movement(&app, 1000, MoneyDirection::In, "Fond")
            .await
            .unwrap()
    );
    let attempts = app.open_pending().unwrap().attempts;
    let sent = app.fdm.received_requests().await.unwrap().len();

    let long = "x".repeat(MONEY_REASON_MAX_CHARS + 1);
    let cases = [
        (-1, MoneyDirection::Out, "Banque", errors::AMOUNT_NEGATIVE),
        (
            -1,
            MoneyDirection::Declaration,
            "Comptage",
            errors::AMOUNT_NEGATIVE,
        ),
        (0, MoneyDirection::In, "Fond", errors::AMOUNT_ZERO),
        (0, MoneyDirection::Out, "Banque", errors::AMOUNT_ZERO),
        (500, MoneyDirection::In, "   ", errors::MONEY_REASON_INVALID),
        (
            500,
            MoneyDirection::In,
            long.as_str(),
            errors::MONEY_REASON_INVALID,
        ),
    ];
    for (amount, direction, reason, code) in cases {
        assert_eq!(
            movement(&app, amount, direction, reason).await,
            Err(code.to_string())
        );
    }
    assert_eq!(app.open_pending().unwrap().attempts, attempts, "no resend");
    assert_eq!(app.fdm.received_requests().await.unwrap().len(), sent);
}

#[tokio::test]
async fn a_count_of_an_empty_drawer_is_signed() {
    let app = TestApp::new().await;
    app.login_as(MANAGER, UserRole::Admin);
    mock_from_fixture(&app, &load_uc(&basic_set_root(), "M133")).await;
    let reason = "y".repeat(MONEY_REASON_MAX_CHARS);
    assert_eq!(
        movement(&app, 0, MoneyDirection::Declaration, &reason).await,
        Ok(true)
    );
}
