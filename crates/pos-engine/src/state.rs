#[cfg(feature = "hubrise")]
use std::sync::Arc;
use std::sync::Mutex;

use pos_core::config::PosConfig;
use rusqlite::Connection;
use tokio_util::sync::CancellationToken;

/// Shared application state, owned by [`crate::engine::Engine`].
///
/// `db` is the connection used by UI command handlers; `poller_db`
/// is a separate connection dedicated to the background `HubRise`
/// poller so the two paths never contend on the same mutex.
///
/// `shared_http` is the single `reqwest::Client` used for all `HubRise`
/// traffic - cloning it is cheap (internal Arc) and enables HTTP
/// keep-alive across calls.
///
/// `shutdown_token` is cancelled by [`crate::engine::Engine::shutdown`]; the
/// poller task observes it via `tokio::select!` to exit gracefully.
///
/// `poller_db` and `shared_http` are gated behind the `hubrise` feature
/// because they only exist to serve the webshop integration. The
/// certification build includes the feature; each installation
/// switches the integration on or off at run time.
pub struct AppState {
    /// Where the engine keeps its data (database, backups).
    pub paths: crate::engine::EnginePaths,
    pub db: Mutex<Connection>,
    #[cfg(feature = "hubrise")]
    pub poller_db: Arc<Mutex<Connection>>,
    pub config: Mutex<PosConfig>,
    /// The `posSwVersion` of every event and ticket, given by the shell
    /// ([`crate::engine::EngineConfig::identity`]).
    pub identity: pos_fiscal::identity::SoftwareIdentity,
    /// Whom the engine's HTTPS clients trust
    /// ([`crate::engine::EngineConfig::http_tls`]); checked at open.
    pub http_tls: pos_fiscal::http_tls::HttpTls,
    /// The FDM client, kept between calls (each opens its own connection).
    pub fdm_clients: pos_fiscal::fdm_client::FdmClientCache,
    /// Current booking period ID (UUID, set on first sale of the day / shift).
    #[cfg(feature = "hubrise")]
    pub shared_http: reqwest::Client,
    /// Wakes the `HubRise` poller for an early pass (`HubRise` only).
    #[cfg(feature = "hubrise")]
    pub hubrise_poll_now: Arc<tokio::sync::Notify>,
    /// Wakes the `HubRise` outbox: a change to send now (`HubRise` only).
    #[cfg(feature = "hubrise")]
    pub hubrise_outbox_wake: Arc<tokio::sync::Notify>,
    /// Whether the `HubRise` integration runs (`commands::integrations`).
    #[cfg(feature = "hubrise")]
    pub hubrise_switch: pos_hubrise::switch::Switch,
    /// One pili-api order pull at a time (the loop and "pull now").
    #[cfg(feature = "hubrise")]
    pub pili_api_pull: Arc<tokio::sync::Mutex<()>>,
    /// One whole-catalog `PUT /catalog` at a time (the sync's baseline and
    /// the manual export), so their answers are recorded in order.
    #[cfg(feature = "hubrise")]
    pub catalog_put: Arc<tokio::sync::Mutex<()>>,
    pub shutdown_token: CancellationToken,
    /// Where the engine sends its events (`crate::events`).
    pub events: std::sync::Arc<dyn crate::events::EventSink>,
    /// The intervals of the background loops (`crate::background`).
    pub timers: crate::engine::EngineTimers,
    /// Digital ticket email client (disabled when not configured).
    pub mail: crate::commands::delivery::MailState,
    /// The logged-in operator (`commands::access`): set by `login`,
    /// cleared by `logout`, `None` at start-up.
    pub session: Mutex<Option<pos_core::user::User>>,
    /// Remote support program and its running session
    /// (`commands::support`).
    pub support: crate::commands::support::SupportState,
    /// Wrong PIN attempts (`commands::access::verify_pin`).
    pub pin_throttle: crate::commands::access::PinThrottle,
    /// Failed gift voucher lookups of the last minute
    /// (`commands::gift_vouchers`).
    pub gift_voucher_lookups: crate::commands::gift_vouchers::LookupThrottle,
    /// Held while a fiscal event is signed (`commands::signing`).
    pub signing: crate::commands::signing::SigningLock,
    /// The last FDM status answer (`commands::checkout::do_check_fdm_status`).
    pub fdm_status_cache: Mutex<Option<FdmStatusAnswer>>,
    /// The order on screen and the lock (`commands::session`).
    pub session_rules: crate::commands::session::SessionRules,
    /// The last FDM health and the monitor's backoff
    /// (`commands::fdm_monitor`).
    pub fdm_monitor: crate::commands::fdm_monitor::FdmMonitorState,
    /// The nightly export after each real Z: its settings, its HTTPS
    /// client and the wake-up of its background loop
    /// (`commands::export`). Disabled without an `export` section.
    pub export: crate::commands::export::ExportState,
    /// Wakes the Peppol delivery queue: an invoice was signed or a
    /// parked delivery re-queued (`commands::peppol_queue`).
    pub peppol_wake: tokio::sync::Notify,
    /// The terminal running the payment in progress, with its reference
    /// (`commands::eft`): an abort goes to the same instance, which
    /// keeps the state of the call (a cancel ends as Cancelled).
    pub eft_in_flight: Mutex<Option<(String, std::sync::Arc<pos_eft::Terminal>)>>,
    /// The terminal's line: a terminal serves one connection at a time,
    /// so a payment and a status question hold it for their whole
    /// exchange and the reachability probe only looks at it
    /// (`commands::eft`). An abort never takes it: it reaches the
    /// payment's own instance, or opens its own connection.
    pub eft_line: tokio::sync::Mutex<()>,
    /// What the reachability probe reads when the line is taken: held by
    /// a card payment, or by another probe (`commands::eft`).
    pub eft_watch: crate::commands::eft::TerminalWatch,
    /// The devices looked for on the local network
    /// (`commands::network_devices`).
    pub network: crate::commands::network_devices::NetworkState,
    /// The checkout scale's driver (`commands::scale`).
    pub scale: crate::commands::scale::ScaleSlot,
    /// Badge scans being handled or just handled, by badge hash
    /// (`commands::badges`, L5-D10). In memory: a restart clears it.
    pub badge_repeats: Mutex<std::collections::HashMap<String, Repeat>>,
    /// Fiscal events whose original is being printed right now
    /// (`commands::delivery::print_original_once`): the claim that keeps
    /// two concurrent calls from printing two originals. In memory on
    /// purpose, `original_prints` is append-only.
    pub originals_printing: Mutex<std::collections::HashSet<i64>>,
    /// The bar / kitchen slips that did not come out, to print them again.
    pub failed_slips: Mutex<crate::commands::slip_printers::FailedSlips>,
    /// What the owner alert worker remembers between passes
    /// (`crate::alerts`).
    pub owner_alerts: crate::alerts::AlertRuntime,
    /// A terminal that answers from a script, used in place of the
    /// configured one (`commands::eft`). Tests only: the field exists
    /// under the `eft-scripted` feature, which no shipped build enables.
    #[cfg(feature = "eft-scripted")]
    pub eft_terminal_override: Option<std::sync::Arc<pos_eft::scripted::Script>>,
}

/// Where a badge's last scan stands, for the repeat window.
#[derive(Debug, Clone, Copy)]
pub enum Repeat {
    /// The scan is still being handled.
    InFlight,
    /// The scan finished at this instant.
    Done(std::time::Instant),
}

/// One cached FDM status answer: the key of everything that reaches the
/// FDM (its URL, the token and TLS files, the message language), when it
/// was fetched, and the answer. A changed setting queries the FDM again
/// at once.
pub type FdmStatusAnswer = (String, std::time::Instant, serde_json::Value);

impl std::fmt::Debug for AppState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // The config, the session and the connections hold secrets and
        // personal data: only where the engine keeps its files is shown.
        f.debug_struct("AppState")
            .field("paths", &self.paths)
            .finish_non_exhaustive()
    }
}

impl AppState {
    /// The client of the configured FDM. The warnings and informations
    /// of every event it signs reach the engine's sink as
    /// [`crate::events::EngineEvent::FdmSignMessages`] (POS description
    /// v2.2, Message), whichever command signed.
    pub fn fdm_client(&self, config: &PosConfig) -> pos_fiscal::fdm_client::FdmClient {
        let events = std::sync::Arc::clone(&self.events);
        self.fdm_clients
            .get(config, &self.http_tls)
            .with_sign_messages(std::sync::Arc::new(move |messages| {
                events.emit(crate::events::EngineEvent::FdmSignMessages(
                    messages.clone(),
                ));
            }))
    }
}

/// Crash recovery at boot: close orders whose sale (event N) is in the
/// archive but which are still `open`. Checkout archives the event and
/// closes the order in one transaction, so this only repairs databases
/// written by older versions. Orders with only P events (a table still
/// being served) are left open. Returns the number of orders closed.
pub fn recover_orphaned_checkouts(conn: &Connection) -> rusqlite::Result<usize> {
    conn.execute(
        "UPDATE orders SET status = 'closed', closed_at = datetime('now')
         WHERE status = 'open'
           AND id IN (
             SELECT DISTINCT order_id FROM fiscal_events
             WHERE event_type = 'N' AND order_id IS NOT NULL
           )",
        [],
    )
}

/// Crash recovery at boot: void the refund orders a crash left open. A
/// refund writes its order (a takeaway whose lines are all negative)
/// before its request is stored, and voids it when the refund stops; a
/// crash in between left an open order with negative lines that could
/// be completed and paid as a sale. Such an order is voided when nothing
/// of it was signed (no archived event) and no open request may still
/// sign it (its late answer closes it). Returns the number voided.
pub fn void_unsigned_refund_orders(conn: &Connection) -> rusqlite::Result<usize> {
    conn.execute(
        "UPDATE orders SET status = 'voided'
         WHERE status = 'open'
           AND order_type = 'takeaway'
           AND EXISTS (SELECT 1 FROM order_lines l WHERE l.order_id = orders.id)
           AND NOT EXISTS (
             SELECT 1 FROM order_lines l WHERE l.order_id = orders.id AND l.quantity >= 0
           )
           AND NOT EXISTS (SELECT 1 FROM fiscal_events e WHERE e.order_id = orders.id)
           AND NOT EXISTS (
             SELECT 1 FROM pending_signs p WHERE p.order_id = orders.id AND p.status = 'open'
           )",
        [],
    )
}

/// The configuration [`crate::engine::config_source_from`] selects, loaded:
/// `env_path` is `PILI_POS_CONFIG`, `production_path` the file of the
/// installation manual. Kept for the tests of the selection order.
pub fn load_config_from(
    env_path: Option<&str>,
    production_path: &std::path::Path,
) -> anyhow::Result<PosConfig> {
    crate::engine::config_source_from(env_path, production_path).load()
}

#[cfg(test)]
mod tests {
    use super::*;
    use pos_db::schema;

    fn db() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        schema::run_migrations(&conn).unwrap();
        conn
    }

    fn order(conn: &Connection, status: &str) -> i64 {
        conn.execute(
            "INSERT INTO orders (order_type, status, user_insz) VALUES ('dine_in', ?1, '00000000029')",
            [status],
        )
        .unwrap();
        conn.last_insert_rowid()
    }

    fn event(conn: &Connection, seq: i64, event_type: &str, order_id: Option<i64>) {
        conn.execute(
            "INSERT INTO fiscal_events (event_type, sequence_number, order_id, pos_id, terminal_id, user_insz, event_data_json)
             VALUES (?1, ?2, ?3, 'P', 'T1', '00000000029', '{}')",
            rusqlite::params![event_type, seq, order_id],
        )
        .unwrap();
    }

    fn status(conn: &Connection, id: i64) -> String {
        conn.query_row("SELECT status FROM orders WHERE id = ?1", [id], |r| {
            r.get(0)
        })
        .unwrap()
    }

    /// A takeaway whose lines are `quantities`.
    fn takeaway(conn: &Connection, quantities: &[i32]) -> i64 {
        conn.execute_batch(
            "INSERT OR IGNORE INTO categories (id, sort_order, active) VALUES (1, 0, 1);
             INSERT OR IGNORE INTO menu_items (id, category_id, price_cents, vat_code, sort_order, active)
                VALUES (1, 1, 500, 'B', 0, 1);",
        )
        .unwrap();
        let order = pos_db::queries::orders::create_order(
            conn,
            pos_core::order::OrderType::Takeaway,
            None,
            "00000000029",
        )
        .unwrap();
        for quantity in quantities {
            pos_db::queries::orders::add_order_line(
                conn,
                pos_db::queries::orders::NewOrderLine {
                    order_id: order.id,
                    menu_item_id: 1,
                    quantity: *quantity,
                    unit_price_cents: 500,
                    vat_code: pos_core::vat::VatCode::B,
                    name: "Maki",
                    modifiers_json: None,
                    department_id: "1",
                    department_name: "Sushi",
                },
            )
            .unwrap();
        }
        order.id
    }

    #[test]
    fn a_refund_order_a_crash_left_open_is_voided() {
        let conn = db();
        let left = takeaway(&conn, &[-2, -1]);
        let sale = takeaway(&conn, &[1]);
        let empty = takeaway(&conn, &[]);
        let signed = takeaway(&conn, &[-1]);
        event(&conn, 1, "N", Some(signed));
        let waiting = takeaway(&conn, &[-1]);
        pos_db::queries::pending_signs::insert_open(
            &conn,
            &pos_db::queries::pending_signs::NewPendingSign {
                event_label: "N",
                first_ticket_no: 2,
                ticket_count: 1,
                mutation: "signSale",
                is_training: false,
                request_body: "{}",
                archive_json: "[]",
                kind: "refund",
                subject: "1",
                order_id: Some(waiting),
                context_json: "{}",
                user_insz: "00000000029",
            },
        )
        .unwrap();

        assert_eq!(void_unsigned_refund_orders(&conn).unwrap(), 1);
        assert_eq!(status(&conn, left), "voided");
        for kept in [sale, empty, signed, waiting] {
            assert_eq!(status(&conn, kept), "open", "order {kept}");
        }
    }

    #[test]
    fn an_open_order_with_a_sale_is_closed() {
        let conn = db();
        let id = order(&conn, "open");
        event(&conn, 1, "N", Some(id));
        assert_eq!(recover_orphaned_checkouts(&conn).unwrap(), 1);
        assert_eq!(status(&conn, id), "closed");
    }

    #[test]
    fn a_table_with_only_order_events_stays_open() {
        let conn = db();
        let id = order(&conn, "open");
        event(&conn, 1, "P", Some(id));
        assert_eq!(recover_orphaned_checkouts(&conn).unwrap(), 0);
        assert_eq!(status(&conn, id), "open");
    }

    #[test]
    fn an_order_without_events_stays_open() {
        let conn = db();
        let id = order(&conn, "open");
        assert_eq!(recover_orphaned_checkouts(&conn).unwrap(), 0);
        assert_eq!(status(&conn, id), "open");
    }

    #[test]
    fn closed_and_voided_orders_are_untouched() {
        let conn = db();
        let closed = order(&conn, "closed");
        let voided = order(&conn, "voided");
        event(&conn, 1, "N", Some(closed));
        event(&conn, 2, "N", Some(voided));
        assert_eq!(recover_orphaned_checkouts(&conn).unwrap(), 0);
        assert_eq!(status(&conn, voided), "voided");
    }

    #[test]
    fn empty_open_orders_are_voided_at_boot_and_the_others_kept() {
        let conn = db();
        let empty = order(&conn, "open");
        let signed = order(&conn, "open");
        event(&conn, 1, "P", Some(signed));
        let with_line = order(&conn, "open");
        conn.execute_batch(
            "INSERT INTO categories (id, sort_order, active) VALUES (1, 0, 1);
             INSERT INTO menu_items (id, category_id, price_cents, vat_code, sort_order, active)
                VALUES (1, 1, 1000, 'B', 0, 1);",
        )
        .unwrap();
        conn.execute(
            "INSERT INTO order_lines (order_id, menu_item_id, quantity, unit_price_cents, vat_code, name)
             VALUES (?1, 1, 1, 1000, 'B', 'x')",
            [with_line],
        )
        .unwrap();
        let closed = order(&conn, "closed");

        assert_eq!(pos_db::queries::orders::void_all_empty(&conn).unwrap(), 1);
        assert_eq!(status(&conn, empty), "voided");
        assert_eq!(status(&conn, signed), "open");
        assert_eq!(status(&conn, with_line), "open");
        assert_eq!(status(&conn, closed), "closed");
        assert_eq!(pos_db::queries::orders::void_all_empty(&conn).unwrap(), 0);
    }

    #[test]
    fn recovery_is_idempotent() {
        let conn = db();
        let id = order(&conn, "open");
        event(&conn, 1, "N", Some(id));
        recover_orphaned_checkouts(&conn).unwrap();
        assert_eq!(recover_orphaned_checkouts(&conn).unwrap(), 0);
    }

    fn write(dir: &std::path::Path, name: &str, body: &str) -> std::path::PathBuf {
        let p = dir.join(name);
        std::fs::write(&p, body).unwrap();
        p
    }

    const VALID: &str = r#"{
        "pos_id": "CFOD0061234567", "terminal_id": "POS1", "device_id": "aa:bb:cc:dd:ee:ff",
        "restaurant_name": "R", "restaurant_address": "A", "restaurant_vat": "BE0499999960",
        "restaurant_est_no": "2123456791", "fdm_url": "http://192.168.1.20/graphql"
    }"#;

    #[test]
    fn the_env_path_wins_over_the_production_file() {
        let dir = tempfile::tempdir().unwrap();
        let env = write(dir.path(), "env.json", VALID);
        let prod = write(dir.path(), "pos.json", "not json");
        let c = load_config_from(Some(env.to_str().unwrap()), &prod).unwrap();
        assert_eq!(c.device_id, "aa:bb:cc:dd:ee:ff");
    }

    #[test]
    fn a_bad_env_path_is_fatal() {
        let dir = tempfile::tempdir().unwrap();
        let missing = dir.path().join("missing.json");
        assert!(load_config_from(Some(missing.to_str().unwrap()), &missing).is_err());
    }

    #[test]
    fn the_production_file_is_used_when_present() {
        let dir = tempfile::tempdir().unwrap();
        let prod = write(dir.path(), "pos.json", VALID);
        let c = load_config_from(None, &prod).unwrap();
        assert_eq!(c.restaurant_est_no, "2123456791");
    }

    #[test]
    fn a_broken_production_file_is_fatal_never_a_fallback() {
        let dir = tempfile::tempdir().unwrap();
        let prod = write(dir.path(), "pos.json", r#"{"pos_id": "CFOD0061234567"}"#);
        assert!(load_config_from(None, &prod).is_err());
    }

    #[test]
    fn without_any_file_the_dev_identity_is_a_test_one() {
        let dir = tempfile::tempdir().unwrap();
        let c = load_config_from(None, &dir.path().join("absent.json")).unwrap();
        assert_eq!(c.pos_id, "CFOD0061234567");
        assert!(c.digital_ticket.is_none());
        assert!(c.printer_address.is_none());
        assert_eq!(
            c.problems(),
            Vec::<pos_core::config::Problem>::new(),
            "the dev identity is one the FDM accepts"
        );
    }

    #[test]
    fn the_documented_example_is_a_usable_identity() {
        let dir = tempfile::tempdir().unwrap();
        let prod = write(dir.path(), "pos.json", VALID);
        let c = load_config_from(None, &prod).unwrap();
        assert_eq!(c.problems(), Vec::<pos_core::config::Problem>::new());
    }
}
