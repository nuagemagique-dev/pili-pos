//! An update installed while a request waits for its answer: the till sends
//! again the bytes the previous version stored, and goes on.

#![expect(
    clippy::unwrap_used,
    reason = "test code: a failed setup is the test's failure"
)]

use pos_core::user::UserRole;
use pos_engine_testkit::acts::{ACTS, OPERATOR, act, prepare};
use pos_engine_testkit::fdm_drop::{Fate, LossyFdm};
use pos_engine_testkit::harness::TestApp;

/// For every operation: the previous version asked the FDM for one field
/// less in its answer (`footer`), its answer was lost, the new version is
/// installed. The operation is signed once, and the till signs again.
#[tokio::test]
async fn a_request_of_the_previous_version_is_sent_again() {
    for (name, op) in ACTS {
        let fdm = LossyFdm::start().await;
        let mut app = TestApp::new().await;
        app.use_lossy_fdm(&fdm);
        app.login_as(OPERATOR, UserRole::Admin);
        let what = prepare(&app, name).await;
        let sent_before = fdm.sent_op(op).len();
        fdm.rule(move |sent, _| {
            if sent == op {
                Fate::LoseAnswer
            } else {
                Fate::Answer
            }
        });
        assert!(act(&app, &what).await.is_err(), "{name}");
        let waiting = app.open_pending().expect("a request waits");
        let older = waiting.request_body.replace(" footer", "");
        assert_ne!(older, waiting.request_body, "the selection has a footer");
        {
            let db = app.state.db.lock().unwrap();
            db.execute_batch("DROP TRIGGER pending_signs_request_immutable")
                .unwrap();
            db.execute(
                "UPDATE pending_signs SET request_body = ?2 WHERE id = ?1",
                rusqlite::params![waiting.id, older],
            )
            .unwrap();
        }
        app.restart();
        app.login_as(OPERATOR, UserRole::Admin);
        fdm.rule(|_, _| Fate::Answer);

        assert_eq!(act(&app, &what).await, Ok(()), "{name}");
        let resent = fdm.sent_op(op);
        assert_eq!(resent.last().unwrap().body, older, "{name}: the same bytes");
        assert!(resent.len() > sent_before + 1, "{name}");
        assert!(app.open_pending().is_none(), "{name}");
        app.sell_cash(1_300).await;
    }
}
