//! The pili-api mock (contract v1, `docs/internal/design/EXTERNAL_ORDERS_API.md`)
//! served in-process on an ephemeral port, and a `TestApp` linked to it.
//!
//! The server lives in `pos-pili-api-mock` (shared with the stand-alone
//! binary of the real-binary end to end); this module links it to a
//! `TestApp`. The menu of a linked app is the mock's seed catalog,
//! applied once and left editable on the POS (the keys pili-api sends
//! back).

pub use pos_pili_api_mock::{
    Fault, Inner, LoggedRequest, POS_TOKEN, PiliApiMock, external_of, source_of,
};

use super::harness::TestApp;

/// A `TestApp` on one database file, linked to a fresh mock.
pub async fn connected_app() -> (TestApp, tempfile::TempDir, PiliApiMock) {
    let (app, dir) = TestApp::with_shared_db().await;
    let mock = PiliApiMock::start().await;
    connect(&app, &dir, &mock);
    seed_menu(&app);
    (app, dir, mock)
}

/// Point `app` at `mock`: the `pili_api` section with a token file in
/// `dir`, the online orders switched on.
pub fn connect(app: &TestApp, dir: &tempfile::TempDir, mock: &PiliApiMock) {
    let token_file = dir.path().join("pili-api.token");
    std::fs::write(&token_file, format!("{POS_TOKEN}\n")).expect("token file");
    app.state.config.lock().expect("config").pili_api = Some(pos_core::config::PiliApiConfig {
        url: mock.url.clone(),
        token_file: token_file.display().to_string(),
    });
    app.state.hubrise_switch.set(true);
}

/// The menu of the mock's seed catalog, applied once and left editable:
/// its keys are what the orders carry.
pub fn seed_menu(app: &TestApp) {
    let mut db = app.state.db.lock().expect("db");
    seed_menu_on(&mut db);
}

/// [`seed_menu`] on a connection.
pub fn seed_menu_on(db: &mut rusqlite::Connection) {
    pos_pili_api_mock::seed_menu_on(db).expect("seed menu");
}

/// The order pull's context the app runs with.
pub fn poller(app: &TestApp) -> pos_pili_api::poller::PollerCtx {
    pos_engine::commands::hubrise::poller_ctx(&app.state)
}

/// One pull pass.
pub async fn poll(app: &TestApp) -> pos_pili_api::poller::PollReport {
    pos_pili_api::poller::poll_once(&poller(app))
        .await
        .expect("pull pass")
}

/// One push pass (statuses, then the sold-out products).
pub async fn drain_outbox(app: &TestApp) -> pos_pili_api::outbox::PassReport {
    pos_pili_api::outbox::process_pending(&pos_engine::commands::hubrise::outbox_ctx(&app.state))
        .await
        .expect("outbox pass")
}

/// Make every retried outbox row due now.
pub fn outbox_due_now(app: &TestApp) {
    app.state
        .db
        .lock()
        .expect("db")
        .execute("UPDATE hubrise_outbox SET next_attempt_at = NULL", [])
        .expect("outbox due");
}

/// Make every retried inventory row due now.
pub fn inventory_due_now(app: &TestApp) {
    app.state
        .db
        .lock()
        .expect("db")
        .execute(
            "UPDATE hubrise_inventory_sync SET next_attempt_at = NULL",
            [],
        )
        .expect("inventory due");
}

/// One push pass, for the suites about the sold-out products: the
/// inventory goes out in the same pass as the statuses.
pub async fn drain_inventory(app: &TestApp) -> pos_pili_api::outbox::PassReport {
    drain_outbox(app).await
}

/// One catalog sync pass (the baseline if needed, then the pending
/// changes), as the outbox worker runs it.
pub async fn sync_catalog(app: &TestApp) -> pos_pili_api::catalog_sync::SyncReport {
    pos_pili_api::outbox::process_catalog(
        &pos_engine::commands::hubrise::outbox_ctx(&app.state),
        pos_pili_api::catalog_sync::Backoff::Keep,
    )
    .await
    .expect("catalog sync pass")
}

/// End the catalog sync's backoff now.
pub fn catalog_sync_due_now(app: &TestApp) {
    app.state
        .db
        .lock()
        .expect("db")
        .execute("UPDATE catalog_sync_cursor SET next_attempt_at = NULL", [])
        .expect("catalog sync due");
}

/// An event sink that keeps what the engine emits, for the tests of the
/// events the UIs listen to.
#[derive(Debug, Default)]
pub struct RecordingSink {
    events: std::sync::Mutex<Vec<pos_engine::events::EngineEvent>>,
}

impl RecordingSink {
    /// The topics emitted so far, in order.
    pub fn topics(&self) -> Vec<&'static str> {
        self.events
            .lock()
            .expect("events")
            .iter()
            .map(pos_engine::events::EngineEvent::topic)
            .collect()
    }

    /// The `applied` counts of the `menu-changed` events so far.
    pub fn menu_changes(&self) -> Vec<usize> {
        self.events
            .lock()
            .expect("events")
            .iter()
            .filter_map(|e| match e {
                pos_engine::events::EngineEvent::MenuChanged(m) => Some(m.applied),
                _ => None,
            })
            .collect()
    }

    /// The (`applied`, `sold_out`) of the `menu-changed` events so far.
    pub fn menu_events(&self) -> Vec<(usize, usize)> {
        self.events
            .lock()
            .expect("events")
            .iter()
            .filter_map(|e| match e {
                pos_engine::events::EngineEvent::MenuChanged(m) => Some((m.applied, m.sold_out)),
                _ => None,
            })
            .collect()
    }
}

impl pos_engine::events::EventSink for RecordingSink {
    fn emit(&self, event: pos_engine::events::EngineEvent) {
        self.events.lock().expect("events").push(event);
    }
}

/// Plug a [`RecordingSink`] into `app` (the catalog pass reads the sink
/// from the state each time it runs).
pub fn record_events(app: &mut TestApp) -> std::sync::Arc<RecordingSink> {
    let sink = std::sync::Arc::new(RecordingSink::default());
    app.state.events = std::sync::Arc::<RecordingSink>::clone(&sink);
    sink
}
