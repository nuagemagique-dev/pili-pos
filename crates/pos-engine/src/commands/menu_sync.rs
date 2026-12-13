//! The menu sync screens (contract v1.1, section 5; step 4): the
//! "Synchroniser le menu" button and the status panel.
//!
//! Both need only the `pili_api` section of `pos.json`: the menu is
//! synced for itself, online orders switched on or not (the switch
//! governs orders, statuses and sold-out only).
//!
//! `export_catalog` stays for the clients that still call it: it is the
//! same sync pass as [`do_sync_catalog_now`], the first sync included
//! (`GET /catalog` first, then the whole menu only when pili-api has
//! none, else pili-api's catalog merged). The UIs call this one.
//!
//! The press is also the manual export the order hub's guide asks for
//! (pili-api step 6b): once the pass went through entirely, the engine
//! asks pili-api to publish the merged catalog to the hub
//! (`POST /catalog/publish`, [`pos_pili_api::catalog_publish`]). Never on
//! the pass that sent the whole menu as the first sync (that `PUT` never
//! publishes), nor while the first sync is not done, never from the
//! worker. A pass that completed the merge of a catalog pili-api already
//! held (`pending_pull`) does ask for one: the merged catalog is what the
//! platforms should get (pili-api holds the first merged publish for the
//! owner's confirmation).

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
    /// pili-api already had a menu and the POS merged it in this pass
    /// (the first sync onto an existing catalog).
    pub snapshot_applied: bool,
    /// ... fields of it where the POS's later value won (pushed).
    pub snapshot_kept_local: usize,
    /// ... POS entries it did not hold, sent as new entries.
    pub snapshot_pushed_creates: usize,
    /// Where the first sync stands after the pass: `none`, `pending_pull`
    /// or `done`.
    pub baseline: String,
    /// The first sync was completed by this pass (the whole menu sent, or
    /// pili-api's merged): the screens say so once.
    pub first_sync_done: bool,
    /// POS changes held until the owner links their entry in the dashboard.
    pub waiting_link: i64,
    /// The publish of the merged catalog this press asked for (or the
    /// earlier request sent again), as pili-api answered it.
    pub publish: Option<pos_pili_api::catalog_publish::PublishState>,
    /// Why no publish was asked for: `first_sync` (this pass sent the
    /// whole menu as the first sync, or the first sync is not done) or
    /// `incomplete` (the pass did not go through entirely, or changes
    /// still wait to be sent).
    pub publish_skipped: Option<String>,
    /// The pass did not go through entirely: the error code the screens
    /// translate, with its detail. What went through is counted above.
    /// `hubrise_unreachable` (the network only), `catalog_sync_refused`
    /// (a 4xx), `catalog_sync_held` (429, 413, nothing settled) or
    /// `catalog_sync_failed` (anything else).
    pub error: Option<String>,
    pub error_detail: Option<String>,
}

/// One sync pass now: the push's backoff ended, then the baseline if
/// needed, the pending changes pushed and the dashboard's pulled.
/// Managers only (like `export_catalog`).
///
/// Errors: `hubrise_not_configured` (no `pili_api` section), the
/// configuration problem, `hubrise_not_connected` (token refused). A
/// server out of reach or a refusal is not an error of the command: the
/// outcome carries its code ([`CatalogSyncOutcome::error`]) with what
/// went through.
pub async fn do_sync_catalog_now(state: &AppState) -> Result<CatalogSyncOutcome, String> {
    let user = access::operator(state, Access::Admin)?;
    match (client_source(state))() {
        Ok(Some(_)) => {}
        Ok(None) => return Err(errors::hubrise::NOT_CONFIGURED.to_string()),
        Err(problem) => return Err(api_error(pos_pili_api::ApiError::Config(problem))),
    }
    // The backoff is ended under the PUT lock (`Backoff::End`), so a worker pass
    // running now cannot set it again before this one starts.
    let report = pos_pili_api::outbox::process_catalog(
        &outbox_ctx(state),
        pos_pili_api::catalog_sync::Backoff::End,
    )
    .await
    .map_err(api_error)?;
    tracing::info!(?report, "catalog sync on a manager's request");
    if report.unauthorized {
        return Err(errors::hubrise::NOT_CONNECTED.to_string());
    }
    // The database lock lives in this block only: the future stays `Send`
    // across the publish request below.
    let (error, detail, baseline, pending, waiting_link) = {
        let db = state.db.lock().map_err(errors::internal)?;
        let cursor = pos_pili_api::catalog_sync::cursor(&db).map_err(errors::internal)?;
        let pull = pos_pili_api::catalog_pull::health(&db).map_err(errors::internal)?;
        let held = report.retried > 0 || (cursor.failures > 0 && !cursor.due);
        let (error, detail) = if held {
            // Changes left unanswered without a failure recorded: held.
            let kind = cursor.last_error_code.as_deref().or(Some("held"));
            (
                Some(error_code(kind)),
                Some(
                    cursor
                        .last_error
                        .unwrap_or_else(|| "catalog sync held".into()),
                ),
            )
        } else if report.pull_failed {
            (
                Some(error_code(pull.pull_error_code.as_deref())),
                Some(
                    pull.pull_error
                        .unwrap_or_else(|| "catalog feed not read".into()),
                ),
            )
        } else {
            (None, None)
        };
        let baseline = baseline_name(cursor.baseline);
        let pending = pos_pili_api::catalog_sync::pending_count(&db).map_err(errors::internal)?;
        let waiting_link = pos_pili_api::holds::held_count(&db).map_err(errors::internal)?;
        (error, detail, baseline, pending, waiting_link)
    };
    let (publish, publish_skipped) = if report.baseline_sent || baseline != "done" {
        (None, Some(PUBLISH_SKIPPED_FIRST_SYNC.to_string()))
    } else if error.is_some() || pending > 0 {
        (None, Some(PUBLISH_SKIPPED_INCOMPLETE.to_string()))
    } else {
        (publish(state, &user.name).await?, None)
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
        pending,
        waiting_link,
        publish,
        publish_skipped,
        snapshot_applied: report.snapshot_applied,
        snapshot_kept_local: report.snapshot_kept_local,
        snapshot_pushed_creates: report.snapshot_pushed_creates,
        first_sync_done: (report.baseline_sent || report.snapshot_applied) && baseline == "done",
        baseline: baseline.to_string(),
        error: error.map(str::to_string),
        error_detail: detail,
    })
}

/// No publish: this pass sent the whole menu as the first sync, or the
/// first sync is not done.
pub const PUBLISH_SKIPPED_FIRST_SYNC: &str = "first_sync";
/// No publish: the pass did not go through entirely.
pub const PUBLISH_SKIPPED_INCOMPLETE: &str = "incomplete";

/// Ask pili-api to publish the merged catalog to the order hub, after a
/// manager's sync pass that went through ([`pos_pili_api::catalog_publish`]).
/// A token refused is the command's error; any other failure is kept in
/// the state it returns.
pub(crate) async fn publish(
    state: &AppState,
    requested_by: &str,
) -> Result<Option<pos_pili_api::catalog_publish::PublishState>, String> {
    let client = match (client_source(state))() {
        Ok(Some(client)) => client,
        Ok(None) => return Err(errors::hubrise::NOT_CONFIGURED.to_string()),
        Err(problem) => return Err(api_error(pos_pili_api::ApiError::Config(problem))),
    };
    let db = outbox_ctx(state).db;
    let requested = pos_pili_api::catalog_publish::request(&db, &client, requested_by)
        .await
        .map_err(api_error)?;
    if requested.unauthorized {
        return Err(errors::hubrise::NOT_CONNECTED.to_string());
    }
    Ok(requested.state)
}

/// The screens' code of a stored failure kind
/// ([`pos_pili_api::catalog_sync::ErrorKind`]); an unknown one (written
/// before the kinds were kept) is `catalog_sync_failed`.
pub(crate) fn error_code(kind: Option<&str>) -> &'static str {
    use pos_pili_api::catalog_sync::ErrorKind;
    match ErrorKind::parse(kind) {
        ErrorKind::Unreachable => errors::hubrise::UNREACHABLE,
        ErrorKind::Refused => errors::hubrise::CATALOG_SYNC_REFUSED,
        ErrorKind::Held => errors::hubrise::CATALOG_SYNC_HELD,
        ErrorKind::Failed => errors::hubrise::CATALOG_SYNC_FAILED,
    }
}

fn baseline_name(baseline: pos_pili_api::catalog_sync::Baseline) -> &'static str {
    use pos_pili_api::catalog_sync::Baseline;
    match baseline {
        Baseline::None => "none",
        Baseline::Done => "done",
        Baseline::PendingPull => "pending_pull",
    }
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
    /// `hubrise_not_connected` (token refused), else, with `error_detail`,
    /// `hubrise_unreachable` (the network), `catalog_sync_refused`,
    /// `catalog_sync_held` or `catalog_sync_failed`.
    pub error: Option<String>,
    pub error_detail: Option<String>,
    /// Pulled changes waiting for their parent.
    pub held: i64,
    /// Pulled changes the POS refused.
    pub rejected: i64,
    /// The latest changes that did not take, newest first (at most 20).
    pub refused: Vec<pos_pili_api::catalog_status::RefusedChange>,
    /// POS changes held until the owner links their entry in the dashboard.
    pub waiting_link: i64,
    /// The entries waiting for that link (at most 20).
    pub waiting_keys: Vec<pos_pili_api::catalog_status::WaitingEntry>,
    /// The last publish of the merged catalog a manager asked for.
    pub publish: Option<pos_pili_api::catalog_publish::PublishState>,
}

/// The panel's state. Managers only, like the panel and the button.
pub fn do_catalog_sync_status(state: &AppState) -> Result<CatalogSyncStatus, String> {
    access::operator(state, Access::Admin)?;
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
    } else if let Some(detail) = health.push_error {
        (
            Some(error_code(health.push_error_code.as_deref()).to_string()),
            Some(detail),
        )
    } else if let Some(detail) = health.pull_error {
        (
            Some(error_code(health.pull_error_code.as_deref()).to_string()),
            Some(detail),
        )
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
        waiting_link: health.waiting_link,
        waiting_keys: health.waiting_keys,
        publish: health.publish,
    })
}
