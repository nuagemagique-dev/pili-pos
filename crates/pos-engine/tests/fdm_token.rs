//! The FDM's bearer token entered in the settings (`commands::fdm_token`):
//!
//! - managers only, and nothing gives the token back;
//! - the next request to the FDM carries it;
//! - every change is logged (who, when), the token itself is nowhere in the
//!   database;
//! - it survives a restart and the same bundle installed again, and gives way
//!   to a bundle with another token.

#![expect(
    clippy::unwrap_used,
    reason = "test code: a failed setup is the test's failure"
)]

use std::path::Path;

use pos_engine_testkit as common;

use common::*;

use pos_core::config::PosConfig;
use pos_core::user::UserRole;
use pos_db::queries::owner_settings;
use pos_engine::commands::access::{ERR_FORBIDDEN, ERR_NOT_LOGGED_IN};
use pos_engine::commands::checkout::do_check_fdm_status;
use pos_engine::commands::errors;
use pos_engine::commands::fdm_token::{
    KEY_FDM_TOKEN, TOKEN_FILE, apply, do_get_fdm_token_state, do_set_fdm_token,
};

const MANAGER: &str = "12345678958";
const SERVER: &str = "85010100156";
const FIRST: &str = "abcd-efgh-jkmn-pqrs-abcd-efgh-jkmn-pqrs";
const SECOND: &str = "2345-6789-tuvw-xyz2-2345-6789-tuvw-xyz2";

fn history(app: &TestApp) -> Vec<owner_settings::SettingChange> {
    let db = app.state.db.lock().unwrap();
    owner_settings::history(&db, KEY_FDM_TOKEN, 100).unwrap()
}

/// The configuration of a restart: a bundle whose token file is `bundle`.
fn restart(app: &TestApp, bundle: Option<&Path>) -> Option<String> {
    let mut config = PosConfig {
        fdm_token_file: bundle.map(|path| path.to_string_lossy().into_owned()),
        ..PosConfig::default()
    };
    let db = app.state.db.lock().unwrap();
    apply(&mut config, &app.state.paths.data_dir, &db);
    config
        .fdm_token_file
        .map(|path| std::fs::read_to_string(path).unwrap().trim().to_string())
}

#[tokio::test]
async fn only_a_manager_reads_the_state_and_sets_the_token() {
    let app = TestApp::new().await;
    *app.state.session.lock().unwrap() = None;
    assert_eq!(
        do_set_fdm_token(&app.state, FIRST).unwrap_err(),
        ERR_NOT_LOGGED_IN
    );
    app.login_as(SERVER, UserRole::Waiter);
    assert_eq!(
        do_set_fdm_token(&app.state, FIRST).unwrap_err(),
        ERR_FORBIDDEN
    );
    assert_eq!(
        do_get_fdm_token_state(&app.state).unwrap_err(),
        ERR_FORBIDDEN
    );
    assert_eq!(history(&app).len(), 0);
    assert!(!app.state.paths.data_dir.join(TOKEN_FILE).exists());
}

#[tokio::test]
async fn the_next_request_carries_the_token_and_nothing_gives_it_back() {
    let app = TestApp::new().await;
    app.login_as(MANAGER, UserRole::Admin);
    let before = do_get_fdm_token_state(&app.state).unwrap();
    assert!(!before.present && !before.entered && before.changed_at.is_none());

    let after = do_set_fdm_token(&app.state, &format!("  {FIRST}\n")).unwrap();
    assert!(after.present && after.entered);
    assert!(after.changed_at.is_some() && after.changed_by.is_some());
    assert!(!serde_json::to_string(&after).unwrap().contains(FIRST));

    let _ = do_check_fdm_status(&app.state).await;
    // A second token is in force at once, not after the 20 s of the cache.
    do_set_fdm_token(&app.state, SECOND).unwrap();
    let _ = do_check_fdm_status(&app.state).await;
    let sent: Vec<String> = app
        .fdm
        .received_requests()
        .await
        .unwrap()
        .iter()
        .filter_map(|request| request.headers.get("authorization"))
        .map(|value| value.to_str().unwrap().to_string())
        .collect();
    assert_eq!(sent.first(), Some(&format!("Bearer {FIRST}")));
    assert_eq!(sent.last(), Some(&format!("Bearer {SECOND}")));
}

#[tokio::test]
async fn each_change_is_logged_without_the_token() {
    let app = TestApp::new().await;
    app.login_as(MANAGER, UserRole::Admin);
    do_set_fdm_token(&app.state, FIRST).unwrap();
    do_set_fdm_token(&app.state, FIRST).unwrap();
    do_set_fdm_token(&app.state, SECOND).unwrap();

    let changes = history(&app);
    assert_eq!(
        changes.len(),
        3,
        "the same token entered again is logged too"
    );
    for change in &changes {
        assert_eq!(change.changed_by.as_deref(), Some(MANAGER));
        assert!(change.value_json.contains("\"entered\""));
        assert!(!change.value_json.contains(FIRST) && !change.value_json.contains(SECOND));
    }
    let state = do_get_fdm_token_state(&app.state).unwrap();
    assert_eq!(state.changed_at.as_ref(), Some(&changes[0].changed_at));

    // Nor anywhere else in the database files, so in no backup.
    app.state
        .db
        .lock()
        .unwrap()
        .execute_batch("PRAGMA wal_checkpoint(TRUNCATE)")
        .unwrap();
    for entry in std::fs::read_dir(&app.state.paths.data_dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_file() && path.file_name() != Some(TOKEN_FILE.as_ref()) {
            let bytes = std::fs::read(&path).unwrap();
            for token in [FIRST, SECOND] {
                let found = bytes.windows(token.len()).any(|w| w == token.as_bytes());
                assert!(!found, "{}", path.display());
            }
        }
    }
}

#[tokio::test]
async fn a_text_a_header_cannot_carry_is_refused_and_changes_nothing() {
    let app = TestApp::new().await;
    app.login_as(MANAGER, UserRole::Admin);
    do_set_fdm_token(&app.state, FIRST).unwrap();
    for wrong in ["", "too-short", "a token with spaces in it"] {
        assert_eq!(
            do_set_fdm_token(&app.state, wrong).unwrap_err(),
            errors::FDM_TOKEN_INVALID
        );
    }
    assert_eq!(history(&app).len(), 1);
    assert_eq!(restart(&app, None).as_deref(), Some(FIRST));
}

#[cfg(unix)]
#[tokio::test]
async fn the_file_is_readable_by_the_program_only() {
    use std::os::unix::fs::PermissionsExt;
    let app = TestApp::new().await;
    app.login_as(MANAGER, UserRole::Admin);
    do_set_fdm_token(&app.state, FIRST).unwrap();
    let file = app.state.paths.data_dir.join(TOKEN_FILE);
    assert_eq!(
        std::fs::metadata(file).unwrap().permissions().mode() & 0o777,
        0o600
    );
}

#[tokio::test]
async fn a_bundle_with_another_token_wins_and_the_same_one_does_not() {
    let app = TestApp::new().await;
    app.login_as(MANAGER, UserRole::Admin);
    let bundle = app.state.paths.data_dir.join("bundle.token");
    std::fs::write(&bundle, "token-of-the-installation\n").unwrap();
    app.state.config.lock().unwrap().fdm_token_file = Some(bundle.to_string_lossy().into_owned());
    assert!(!do_get_fdm_token_state(&app.state).unwrap().entered);

    do_set_fdm_token(&app.state, FIRST).unwrap();
    do_set_fdm_token(&app.state, SECOND).unwrap();
    // A restart, then the same bundle installed again, or one without a token.
    assert_eq!(restart(&app, Some(&bundle)).as_deref(), Some(SECOND));
    assert_eq!(restart(&app, None).as_deref(), Some(SECOND));

    std::fs::write(&bundle, "another-token-of-the-installation").unwrap();
    assert_eq!(
        restart(&app, Some(&bundle)).as_deref(),
        Some("another-token-of-the-installation")
    );
    assert!(!app.state.paths.data_dir.join(TOKEN_FILE).exists());
    let last = &history(&app)[0];
    assert!(last.value_json.contains("\"installation\"") && last.changed_by.is_none());
}
