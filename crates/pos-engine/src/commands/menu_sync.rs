//! The menu sync screens (contract v1.1, section 5; step 4): the
//! "Synchroniser le menu" button and the status panel.
//!
//! Both need only the `pili_api` section of `pos.json`: the menu is
//! synced for itself, online orders switched on or not (the switch
//! governs orders, statuses and sold-out only).
//!
//! `export_catalog` stays for the clients that still call it: before the
//! baseline it sends the whole menu (`PUT /catalog`), after it it is the
//! same sync pass as [`do_sync_catalog_now`]. The UIs call this one,
//! which also runs the baseline (with the `GET /catalog` check first)
//! when it is not done.

use serde::Serialize;

use crate::commands::access::{self, Access};
use crate::commands::errors;
use crate::commands::hubrise::{api_error, client_source, outbox_ctx};
use crate::state::AppState;

/// What one "Synchroniser le menu" pass did.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct CatalogSyncOutcome {
    /// The whole menu went as the first catalog (baseline).
    pub baseline_sent: bool,
    /// POS changes pili-api answered in this pass.
    pub sent: usize,
    /// ... of which pili-api applied.
    pub applied_remote: usize,
    /// ... of which a later change of the same field already won.
    pub superseded: usize,
    /// ... of which pili-api refused.
    pub invalid: usize,
    /// Dashboard changes the POS judged in this pass.
    pub received: usize,
    /// ... of which the menu now holds (written, or already there).
    pub applied_local: usize,
    /// ... of which lost to a newer edit made on the POS.
    pub kept_local: usize,
    /// ... of which wait for their parent.
    pub held: usize,
    /// ... of which the POS refused.
    pub rejected: usize,
    /// POS changes still waiting to be sent after the pass.
    pub pending: i64,
    /// The pass did not go through entirely: the error code the screens
    /// translate (`hubrise_unreachable`), with its detail. What went
    /// through is counted above.
    pub error: Option<String>,
    pub error_detail: Option<String>,
}

/// One sync pass now: the push's backoff ended, then the baseline if
/// needed, the pending changes pushed and the dashboard's pulled.
/// Managers only (like `export_catalog`).
///
/// Errors: `hubrise_not_configured` (no `pili_api` section), the
/// configuration problem, `hubrise_not_connected` (token refused). A
/// server out of reach is not an error of the command: the outcome
/// carries `hubrise_unreachable` with what went through.
pub async fn do_sync_catalog_now(state: &AppState) -> Result<CatalogSyncOutcome, String> {
    access::operator(state, Access::Admin)?;
    match (client_source(state))() {
        Ok(Some(_)) => {}
        Ok(None) => return Err(errors::hubrise::NOT_CONFIGURED.to_string()),
        Err(problem) => return Err(api_error(pos_pili_api::ApiError::Config(problem))),
    }
    state
        .db
        .lock()
        .map_err(errors::internal)?
        .execute(
            "UPDATE catalog_sync_cursor SET next_attempt_at = NULL WHERE id = 1",
            [],
        )
        .map_err(errors::internal)?;
    let report = pos_pili_api::outbox::process_catalog(&outbox_ctx(state))
        .await
        .map_err(api_error)?;
    tracing::info!(?report, "catalog sync on a manager's request");
    if report.unauthorized {
        return Err(errors::hubrise::NOT_CONNECTED.to_string());
    }
    let db = state.db.lock().map_err(errors::internal)?;
    let cursor = pos_pili_api::catalog_sync::cursor(&db).map_err(errors::internal)?;
    let pull = pos_pili_api::catalog_pull::health(&db).map_err(errors::internal)?;
    let held = report.retried > 0 || (cursor.failures > 0 && !cursor.due);
    let detail = if held {
        Some(
            cursor
                .last_error
                .unwrap_or_else(|| "catalog sync held".into()),
        )
    } else if report.pull_failed {
        Some(
            pull.pull_error
                .unwrap_or_else(|| "catalog feed not read".into()),
        )
    } else {
        None
    };
    Ok(CatalogSyncOutcome {
        baseline_sent: report.baseline_sent,
        sent: report.applied + report.superseded + report.invalid,
        applied_remote: report.applied,
        superseded: report.superseded,
        invalid: report.invalid,
        received: report.remote_applied
            + report.remote_same
            + report.remote_superseded
            + report.remote_held
            + report.remote_rejected,
        applied_local: report.remote_applied + report.remote_same,
        kept_local: report.remote_superseded,
        held: report.remote_held,
        rejected: report.remote_rejected,
        pending: pos_pili_api::catalog_sync::pending_count(&db).map_err(errors::internal)?,
        error: detail
            .is_some()
            .then(|| errors::hubrise::UNREACHABLE.to_string()),
        error_detail: detail,
    })
}

/// What the menu sync panel shows.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct CatalogSyncStatus {
    /// The installation has a `pili_api` section: the panel is shown.
    pub configured: bool,
    /// `none`, `pending_pull` or `done` (see
    /// [`pos_pili_api::catalog_status::CatalogSyncHealth`]).
    pub baseline: String,
    /// POS changes waiting to be sent.
    pub pending: i64,
    /// The last push or pull that went through (SQLite UTC).
    pub last_sync_at: Option<String>,
    /// The link's problem, as a code the screens translate:
    /// `hubrise_not_connected` (token refused) or `hubrise_unreachable`
    /// (with `error_detail`).
    pub error: Option<String>,
    pub error_detail: Option<String>,
    /// Pulled changes waiting for their parent.
    pub held: i64,
    /// Pulled changes the POS refused.
    pub rejected: i64,
    /// The latest changes that did not take, newest first (at most 20).
    pub refused: Vec<pos_pili_api::catalog_status::RefusedChange>,
}

/// The panel's state. Any logged-in user (read only, menu data only).
pub fn do_catalog_sync_status(state: &AppState) -> Result<CatalogSyncStatus, String> {
    access::operator(state, Access::Staff)?;
    let (configured, lang) = {
        let config = state.config.lock().map_err(errors::internal)?;
        (config.pili_api.is_some(), config.language.clone())
    };
    let db = state.db.lock().map_err(errors::internal)?;
    let health = pos_pili_api::catalog_status::health(&db, &lang).map_err(errors::internal)?;
    let auth_error = pos_pili_api::sync_state::health(&db)
        .map_err(errors::internal)?
        .auth_error_at
        .is_some();
    let (error, error_detail) = if !configured {
        (None, None)
    } else if auth_error {
        (Some(errors::hubrise::NOT_CONNECTED.to_string()), None)
    } else if let Some(detail) = health.push_error.or(health.pull_error) {
        (Some(errors::hubrise::UNREACHABLE.to_string()), Some(detail))
    } else {
        (None, None)
    };
    Ok(CatalogSyncStatus {
        configured,
        baseline: health.baseline,
        pending: health.pending,
        last_sync_at: health.last_sync_at,
        error,
        error_detail,
        held: health.held,
        rejected: health.rejected,
        refused: health.refused,
    })
}
