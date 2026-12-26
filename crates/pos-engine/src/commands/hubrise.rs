//! Engine functions behind the online order commands.
//!
//! Online orders come from pili-api (`crates/pos-pili-api`, contract
//! `docs/internal/design/EXTERNAL_ORDERS_API.md`): the POS pulls them,
//! signs them like any sale, and pushes their statuses back. The POS
//! never talks to `HubRise` itself. The IPC wrappers call these on
//! behalf of the UI. All functions return `Result<_, String>` for
//! consistent JSON-serialized error display.

use std::sync::Arc;

use pos_hubrise::outbox;
use pos_hubrise::pili_fields::{Extra, ExtraLabel, PiliFields};
use pos_pili_api::client::Client;
use pos_pili_api::poller::{ClientSource, PollerCtx};
use rusqlite::OptionalExtension;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::commands::access::{self, Access};
use crate::commands::errors;
use crate::commands::online_options::WebshopOption;
use crate::commands::online_times::{AcceptChoices, OnlineOrder};
use crate::state::AppState;

/// The pili-api client of the installation: the `pili_api` section of
/// `pos.json` as loaded, its token file read again on each pass (a fixed
/// token file works without a restart). `None` without the section,
/// `Err` with the configuration problem (never the token).
pub fn client_source(state: &AppState) -> ClientSource {
    let section = state
        .config
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .pili_api
        .clone();
    let http = state.shared_http.clone();
    Arc::new(move || {
        section
            .as_ref()
            .map(|cfg| Client::from_config(http.clone(), cfg))
            .transpose()
    })
}

/// The order pull's context over the app state: the loop started by
/// `background.rs` and the "pull now" command share it.
pub fn poller_ctx(state: &AppState) -> PollerCtx {
    PollerCtx {
        client: client_source(state),
        db: Arc::clone(&state.poller_db),
        poll_now: Arc::clone(&state.hubrise_poll_now),
        outbox_wake: Some(Arc::clone(&state.hubrise_outbox_wake)),
        enabled: state.hubrise_switch.clone(),
        on_orders: None,
        pass: Arc::clone(&state.pili_api_pull),
    }
}

/// The status push's context over the app state.
pub fn outbox_ctx(state: &AppState) -> pos_pili_api::outbox::OutboxCtx {
    pos_pili_api::outbox::OutboxCtx {
        client: client_source(state),
        db: Arc::clone(&state.poller_db),
        wake: Arc::clone(&state.hubrise_outbox_wake),
        poll_now: Some(Arc::clone(&state.hubrise_poll_now)),
        enabled: state.hubrise_switch.clone(),
        pos_sw_version: state.identity.as_str().to_string(),
        catalog_put: Arc::clone(&state.catalog_put),
        catalog_applier: Some(Arc::new(crate::commands::menu_remote::MenuApplier::new(
            state
                .config
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .language
                .clone(),
            Arc::clone(&state.events),
        ))),
    }
}

/// Whether the installation has a `pili_api` section.
fn pili_api_configured(state: &AppState) -> Result<bool, String> {
    Ok(state
        .config
        .lock()
        .map_err(errors::internal)?
        .pili_api
        .is_some())
}

/// Pull the online orders now (the "Actualiser" button), without
/// waiting for the next 10 s pass. Returns how many orders the pass
/// read plus how many waiting orders it released. Staff only.
///
/// The menu is synced first (push, then the dashboard's changes), with
/// the push's backoff ended: like the worker, whenever `pili_api` is
/// configured, online orders switched on or not. The orders do not wait
/// for that pass longer than [`MENU_PASS_WAIT`]. The order part stays
/// refused while they are off (`hubrise_disabled`), after that sync.
pub async fn do_pull_online_orders(state: &AppState) -> Result<usize, String> {
    let orders_on = crate::commands::integrations::require_hubrise(state);
    let configured = pili_api_configured(state)?;
    if orders_on.is_err() && !configured {
        return orders_on.map(|()| 0);
    }
    access::operator(state, Access::Staff)?;
    if !configured {
        return Err(errors::hubrise::NOT_CONFIGURED.to_string());
    }
    sync_menu_now(state).await;
    orders_on?;
    // The button first resolves again the orders waiting for review (a
    // product put back in the menu, a channel set): local work, done even
    // when pili-api is out of reach. A failure there is logged only.
    let released = {
        let db = state.db.lock().map_err(errors::internal)?;
        crate::commands::menu_admin::release_waiting_orders(state, &db)
    };
    let mut ctx = poller_ctx(state);
    let sink = Arc::clone(&state.events);
    ctx.on_orders = Some(Arc::new(move |report| {
        sink.emit(crate::events::event_for_pull(report));
    }));
    let report = pos_pili_api::poller::poll_once(&ctx)
        .await
        .map_err(api_error)?;
    if report.unauthorized {
        return Err(errors::hubrise::NOT_CONNECTED.to_string());
    }
    Ok(report.orders + released)
}

/// How long "Actualiser les commandes" waits for its menu pass before it
/// pulls the orders anyway.
pub const MENU_PASS_WAIT: std::time::Duration = std::time::Duration::from_secs(3);

/// One catalog sync pass now (the manual "Actualiser"): the push's
/// backoff is ended first (under the PUT lock). A failure is logged only:
/// the order pull that follows reports the link's state.
///
/// The pass runs as a task of its own, awaited at most
/// [`MENU_PASS_WAIT`]: a pili-api slow to answer the menu (or a whole
/// pass in progress holding the PUT lock) never holds the order pull
/// back. A pass still running goes on; when it writes the dashboard's
/// changes it resolves the orders waiting for review again itself
/// (`MenuApplier::menu_changed`), as the worker's passes do.
async fn sync_menu_now(state: &AppState) {
    let ctx = outbox_ctx(state);
    let pass = tokio::spawn(async move {
        match pos_pili_api::outbox::process_catalog(&ctx, pos_pili_api::catalog_sync::Backoff::End)
            .await
        {
            Ok(report) => tracing::info!(?report, "catalog sync on request"),
            Err(e) => tracing::warn!(error = %e, "catalog sync on request"),
        }
    });
    if tokio::time::timeout(MENU_PASS_WAIT, pass).await.is_err() {
        tracing::info!("catalog sync on request still running, orders pulled meanwhile");
    }
}

/// A pili-api failure as the code the screens translate: a setting to
/// fix, a refused token, the server out of reach (with the detail), or
/// a refusal of what was sent (a 4xx), or a local fault.
pub(crate) fn api_error(e: pos_pili_api::ApiError) -> String {
    use pos_pili_api::ApiError;
    match e {
        ApiError::Config(problem) => {
            errors::coded(errors::CONFIG_PILI_API, &[("detail", &problem)])
        }
        ApiError::Unauthorized => errors::hubrise::NOT_CONNECTED.to_string(),
        ApiError::Db(_) | ApiError::Json(_) | ApiError::Orders(_) | ApiError::Invalid(_) => {
            errors::internal(e)
        }
        ApiError::Api { status, .. } if (400..500).contains(&status) => {
            errors::coded(errors::hubrise::REFUSED, &[("detail", &e)])
        }
        other => errors::coded(errors::hubrise::UNREACHABLE, &[("detail", &other)]),
    }
}

/// What the manual catalog export sent and what pili-api said of it.
#[derive(Debug, Clone, Serialize)]
pub struct CatalogExportOutcome {
    /// pili-api's name for the catalog it now holds, if it gave one.
    pub catalog_version: Option<String>,
    pub categories: usize,
    pub products: usize,
    /// What pili-api could not take as sent (the rest was taken): at
    /// most [`EXPORT_ISSUES_MAX`], each message cut to
    /// [`EXPORT_ISSUE_CHARS`] characters.
    pub issues: Vec<pos_pili_api::types::CatalogIssue>,
    /// How many issues pili-api gave in all (more than `issues` holds
    /// when the list was cut).
    pub issue_count: usize,
    /// The publish of the merged catalog to the order hub this export asked
    /// for (pili-api step 6b), `None` on the export that made the first
    /// sync (never a publish).
    pub publish: Option<pos_pili_api::catalog_publish::PublishState>,
}

/// The issues of an export shown on the screen.
pub const EXPORT_ISSUES_MAX: usize = 50;
/// The length of an issue's message (and key) on the screen.
pub const EXPORT_ISSUE_CHARS: usize = 200;

fn shown_issues(
    issues: Vec<pos_pili_api::types::CatalogIssue>,
) -> Vec<pos_pili_api::types::CatalogIssue> {
    let cut = |s: String| s.chars().take(EXPORT_ISSUE_CHARS).collect::<String>();
    issues
        .into_iter()
        .take(EXPORT_ISSUES_MAX)
        .map(|i| pos_pili_api::types::CatalogIssue {
            key: i.key.map(cut),
            message: cut(i.message),
        })
        .collect()
}

/// "Exporter le catalogue": one menu sync pass, the same as
/// `sync_catalog_now` (contract v1.1, section 5). Kept for the clients
/// that still call it. Rows made on the POS get their stable key at their
/// first save or export. The result (or the failure) is kept for the
/// status panel.
///
/// It needs only the `pili_api` section, online orders switched on or
/// not: the menu is synced for itself, and the switch governs orders,
/// statuses and sold-out only (sold-out products are `available: false`
/// only while it is on).
///
/// Before the first sync the pass reads `GET /catalog` first: the whole
/// menu goes (`PUT /catalog`) only when pili-api has none (`no_catalog`),
/// else pili-api's catalog is merged. A `PUT /catalog` never lands on a
/// pili-api that already holds a catalog. After the first sync the pass
/// pushes the pending changes, then pulls the dashboard's.
pub async fn do_export_catalog(state: &AppState) -> Result<CatalogExportOutcome, String> {
    let user = access::operator(state, Access::Admin)?;
    match (client_source(state))() {
        Ok(Some(_)) => {}
        Ok(None) => return Err(errors::hubrise::NOT_CONFIGURED.to_string()),
        Err(problem) => return Err(api_error(pos_pili_api::ApiError::Config(problem))),
    }
    export_by_sync(state, &user.name).await
}

/// The manual export: one sync pass, the push's backoff ended first. The
/// outcome counts the menu as it now stands; its issues are those of the
/// whole menu sent in this pass, then the POS changes pili-api refused in
/// it.
async fn export_by_sync(state: &AppState, by: &str) -> Result<CatalogExportOutcome, String> {
    let started: String = {
        let db = state.db.lock().map_err(errors::internal)?;
        db.query_row("SELECT datetime('now')", [], |r| r.get(0))
            .map_err(errors::internal)?
    };
    // The backoff is ended under the PUT lock (`Backoff::End`).
    let report = pos_pili_api::outbox::process_catalog(
        &outbox_ctx(state),
        pos_pili_api::catalog_sync::Backoff::End,
    )
    .await
    .map_err(api_error)?;
    // The database lock lives in this block only: the future stays `Send`
    // across the publish request below.
    let (version, catalog, issues, issue_count, pending) = {
        let db = state.db.lock().map_err(errors::internal)?;
        let failure = |e: String| {
            if let Err(db_err) = pos_pili_api::sync_state::record_export(&db, None, Some(&e)) {
                tracing::warn!(%db_err, "catalog export failure not recorded");
            }
        };
        if report.unauthorized {
            failure("pili-api refused the token".into());
            return Err(errors::hubrise::NOT_CONNECTED.to_string());
        }
        let state_now = pos_pili_api::catalog_sync::cursor(&db).map_err(errors::internal)?;
        let pull = pos_pili_api::catalog_pull::health(&db).map_err(errors::internal)?;
        let held = report.retried > 0 || !state_now.due;
        // The first sync not completed (pili-api's catalog not merged yet):
        // nothing was exported.
        let unsynced = state_now.baseline != pos_pili_api::catalog_sync::Baseline::Done;
        if held || report.pull_failed || unsynced {
            let (kind, detail) = if held || !report.pull_failed {
                (state_now.last_error_code, state_now.last_error)
            } else {
                (pull.pull_error_code, pull.pull_error)
            };
            let detail = detail.unwrap_or_else(|| "catalog sync incomplete".into());
            failure(detail.clone());
            return Err(errors::coded(
                crate::commands::menu_sync::error_code(kind.as_deref()),
                &[("detail", &detail)],
            ));
        }
        let catalog = pos_pili_api::catalog::read(&db, pos_pili_api::catalog::SoldOut::Left)
            .map_err(errors::internal)?;
        // The issues of the whole menu sent in this pass (the first sync),
        // then the POS changes pili-api refused in it.
        let mut issues: Vec<pos_pili_api::types::CatalogIssue> = report.baseline_issues.clone();
        issues.extend({
            let mut stmt = db
                .prepare(
                    "SELECT c.key, COALESCE(s.message, 'invalid') FROM catalog_changes c
                 JOIN catalog_change_state s ON s.change_id = c.change_id
                 WHERE c.origin = 'pos' AND s.state = 'invalid' AND s.settled_at >= ?1
                 ORDER BY c.id",
                )
                .map_err(errors::internal)?;
            stmt.query_map([&started], |r| {
                Ok(pos_pili_api::types::CatalogIssue {
                    key: r.get(0)?,
                    message: r.get(1)?,
                })
            })
            .map_err(errors::internal)?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(errors::internal)?
        });
        let version: Option<String> = db
            .query_row(
                "SELECT catalog_version FROM pili_api_sync WHERE id = 1",
                [],
                |r| r.get(0),
            )
            .optional()
            .map_err(errors::internal)?
            .flatten();
        pos_pili_api::sync_state::record_export(&db, version.as_deref(), None)
            .map_err(errors::internal)?;
        pos_pili_api::sync_state::clear_auth_error(&db).map_err(errors::internal)?;
        tracing::info!(?report, "catalog export as a sync pass");
        let issue_count = issues.len();
        let pending = pos_pili_api::catalog_sync::pending_count(&db).map_err(errors::internal)?;
        (version, catalog, issues, issue_count, pending)
    };
    // The manual export asks for a publish once everything went out; the
    // export that made the first sync never does.
    let publish = if report.baseline_sent || pending > 0 {
        None
    } else {
        crate::commands::menu_sync::publish(state, by).await?
    };
    Ok(CatalogExportOutcome {
        catalog_version: version,
        categories: catalog.categories.len(),
        products: catalog.items.len(),
        issues: shown_issues(issues),
        issue_count,
        publish,
    })
}

/// A single line inside a webshop order, flattened for the UI.
#[derive(Debug, Clone, Serialize)]
pub struct WebshopOrderItem {
    pub product_name: String,
    pub quantity: i64,
    pub unit_price_cents: i64,
    pub line_total_cents: i64,
    /// The options of the item, those the customer took out included:
    /// see [`WebshopOption::removed`]. Empty when it has none.
    pub options: Vec<WebshopOption>,
    pub customer_notes: Option<String>,
    /// Chinese name of the menu product whose French name matches
    /// `product_name`, when there is one: the kitchen staff read
    /// Chinese first (UX guide §10).
    pub product_name_zh: Option<String>,
}

/// Summary of a webshop order kept locally (`is_fiscal` = 0).
///
/// Items + customer metadata are extracted from `raw_hubrise_json`
/// at query time so the Vue view can render the full order without
/// a second IPC round-trip.
#[derive(Debug, Clone, Serialize)]
pub struct WebshopOrderSummary {
    pub id: i64,
    pub hubrise_order_id: Option<String>,
    /// The number the customer and the driver know (see
    /// [`customer_order_number`]); `hubrise_order_id` stays the key of the
    /// order and of its fiscal records.
    pub order_number: Option<String>,
    pub status: String,
    pub hubrise_status: Option<String>,
    pub source: String,
    pub service_type: Option<String>,
    pub total_cents: i64,
    pub created_at: String,
    pub items: Vec<WebshopOrderItem>,
    /// The customer's comment and delivery notes; the extras, the cash
    /// and the support code are apart.
    pub customer_notes: Option<String>,
    pub customer_name: Option<String>,
    /// The customer's number on a webshop order, the number of the
    /// platform's support on a platform's.
    pub customer_phone: Option<String>,
    /// The code to give when calling the platform's support.
    pub phone_access_code: Option<String>,
    /// Chopsticks, sauce: what the customer asked for with the order.
    pub extras: Vec<ExtraLabel>,
    /// What the customer pays with, on an order still to be paid in cash.
    pub cash_tendered_cents: Option<i64>,
    /// The change to prepare for it.
    pub cash_change_cents: Option<i64>,
    /// `HubRise` `confirmed_time` (RFC3339), so the staff sees the
    /// agreed-upon ready-at time on the card.
    pub confirmed_time: Option<String>,
    /// The time the customer asked for (RFC3339), `None` for an order
    /// wanted as soon as possible: staff see it before they accept.
    pub requested_time: Option<String>,
    /// Delivery address fields - used by the "Tokyo webshop"
    /// delivery cards (where TSB's own driver decides whether to
    /// accept or refuse based on distance). Aggregator channels
    /// (Deliveroo/Uber Eats/Takeaway) handle delivery themselves,
    /// so the UI only renders this block for TSB-origin orders.
    pub customer_address_1: Option<String>,
    pub customer_address_2: Option<String>,
    pub customer_postal_code: Option<String>,
    pub customer_city: Option<String>,
    /// When the platform gives up on the order if nobody answers (RFC3339).
    pub answer_by: Option<String>,
    /// The times to choose from before accepting, `None` when the source
    /// takes no other.
    pub accept_choices: Option<AcceptChoices>,
    /// The minutes "Retarder" may add; empty when it is not possible.
    pub delay_choices: Vec<i64>,
    /// Whether a manager may cancel the order now it is accepted.
    pub can_cancel: bool,
    /// The kitchen slip of an order in hand did not come out.
    pub kitchen_slip_missing: bool,
    /// How the order resolved against the menu and where it stands
    /// fiscally; `None` for rows stored before migration 22.
    pub webshop: Option<pos_hubrise::webshop::WebshopState>,
}

/// Parse a `HubRise` money string such as "12.50 EUR" into cents.
fn money_to_cents(raw: &str) -> i64 {
    pos_hubrise_types::money::parse_cents(raw).unwrap_or(0)
}

/// Address fields teased out of a `HubRise` `customer` object - only
/// populated for `delivery` `service_type` orders where the Vue card
/// needs to render a per-order delivery block.
#[derive(Debug, Default, Clone)]
struct CustomerAddress {
    address_1: Option<String>,
    address_2: Option<String>,
    postal_code: Option<String>,
    city: Option<String>,
}

/// The comment of the order, then the delivery notes.
fn notes_from_raw(value: &serde_json::Value, pili: &PiliFields) -> Option<String> {
    let comment = pili.comment(value.get("customer_notes").and_then(|v| v.as_str()));
    let delivery = customer_text(value, "delivery_notes");
    match (comment, delivery) {
        (Some(notes), Some(door)) if !notes.contains(&door) => Some(format!("{notes} - {door}")),
        (notes, door) => notes.or(door),
    }
}

/// A filled text of the order's customer.
fn customer_text(value: &serde_json::Value, key: &str) -> Option<String> {
    value
        .get("customer")?
        .get(key)?
        .as_str()
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(str::to_string)
}

/// The order number people outside the restaurant know: the reference of
/// the platform or the webshop, else its collection code.
pub(crate) fn customer_order_number(
    reference: Option<&str>,
    collection_code: Option<&str>,
) -> Option<String> {
    [reference, collection_code]
        .into_iter()
        .flatten()
        .map(str::trim)
        .find(|number| !number.is_empty())
        .map(str::to_string)
}

/// The keys an item of the order names the menu with.
#[derive(Debug, Default)]
struct ItemKeys {
    sku_ref: Option<String>,
    /// In the order of [`WebshopOrderItem::options`].
    options: Vec<Option<String>>,
}

/// What the card shows from the stored order.
#[derive(Debug, Default)]
struct RawSummary {
    items: Vec<WebshopOrderItem>,
    keys: Vec<ItemKeys>,
    order_number: Option<String>,
    customer_notes: Option<String>,
    customer_name: Option<String>,
    phone: Option<String>,
    access_code: Option<String>,
    ordered_at: Option<String>,
    expected_time: Option<String>,
    confirmed_time: Option<String>,
    requested_time: Option<String>,
    /// As soon as possible: `expected_time` is only an estimate.
    asap: bool,
    address: CustomerAddress,
    pili: PiliFields,
}

/// The options of an item of the stored order and, in the same order, the
/// keys they name the menu with. Their Chinese is looked up later.
fn options_of(raw_item: &serde_json::Value) -> (Vec<WebshopOption>, Vec<Option<String>>) {
    raw_item
        .get("options")
        .and_then(|v| v.as_array())
        .into_iter()
        .flatten()
        .filter_map(|opt| {
            let option = WebshopOption {
                name: opt.get("name")?.as_str()?.to_string(),
                name_zh: None,
                quantity: opt
                    .get("quantity")
                    .and_then(serde_json::Value::as_i64)
                    .unwrap_or(1),
                removed: opt.get("removed").and_then(serde_json::Value::as_bool) == Some(true),
            };
            let key = opt.get("ref").and_then(|k| k.as_str()).map(str::to_string);
            Some((option.tidied(), key))
        })
        .unzip()
}

/// Best-effort extraction of items + customer fields + ready-at
/// time from a stored `HubRise` Order JSON blob. Any parse error
/// degrades to empty/None defaults so the card still renders.
fn summary_from_raw(raw: Option<String>) -> RawSummary {
    let Some(value) = raw.and_then(|r| serde_json::from_str::<serde_json::Value>(&r).ok()) else {
        return RawSummary::default();
    };
    let text = |key: &str| value.get(key).and_then(|v| v.as_str());

    let mut items: Vec<WebshopOrderItem> = Vec::new();
    let mut keys: Vec<ItemKeys> = Vec::new();
    let key_of =
        |v: &serde_json::Value, key: &str| v.get(key).and_then(|k| k.as_str()).map(str::to_string);
    if let Some(arr) = value.get("items").and_then(|v| v.as_array()) {
        for raw_item in arr {
            let product_name = raw_item
                .get("product_name")
                .and_then(|v| v.as_str())
                .unwrap_or("(item)")
                .to_string();
            // HubRise encodes quantity as a string, fall back to 1.
            let quantity = raw_item
                .get("quantity")
                .and_then(|v| v.as_str())
                .and_then(pos_hubrise_types::money::parse_quantity)
                .unwrap_or(1);
            let unit_price_cents = raw_item
                .get("price")
                .and_then(|v| v.as_str())
                .map_or(0, money_to_cents);
            let line_total_cents = unit_price_cents.saturating_mul(quantity);
            let (options, option_keys) = options_of(raw_item);
            let customer_notes = raw_item
                .get("customer_notes")
                .and_then(|v| v.as_str())
                .map(std::string::ToString::to_string);
            keys.push(ItemKeys {
                sku_ref: key_of(raw_item, "sku_ref"),
                options: option_keys,
            });
            items.push(WebshopOrderItem {
                product_name,
                quantity,
                unit_price_cents,
                line_total_cents,
                options,
                customer_notes,
                product_name_zh: None,
            });
        }
    }

    let pili = PiliFields::of(&value);
    let customer_notes = notes_from_raw(&value, &pili);
    let customer_name = value.get("customer").and_then(|c| {
        let first = c.get("first_name").and_then(|v| v.as_str()).unwrap_or("");
        let last = c.get("last_name").and_then(|v| v.as_str()).unwrap_or("");
        let joined = format!("{first} {last}").trim().to_string();
        if joined.is_empty() {
            None
        } else {
            Some(joined)
        }
    });
    // The time the platform or the customer asked for stands until the
    // restaurant says otherwise: accepting must not move it.
    let confirmed_time = text("confirmed_time")
        .or_else(|| text("expected_time"))
        .map(str::to_string);
    let asap = value.get("asap").and_then(serde_json::Value::as_bool) == Some(true);
    let requested_time = text("expected_time").filter(|_| !asap).map(str::to_string);
    let order_number = customer_order_number(text("ref"), text("collection_code"));

    let address = value
        .get("customer")
        .map(|c| CustomerAddress {
            address_1: c
                .get("address_1")
                .and_then(|v| v.as_str())
                .map(String::from),
            address_2: c
                .get("address_2")
                .and_then(|v| v.as_str())
                .map(String::from),
            postal_code: c
                .get("postal_code")
                .and_then(|v| v.as_str())
                .map(String::from),
            city: c.get("city").and_then(|v| v.as_str()).map(String::from),
        })
        .unwrap_or_default();

    RawSummary {
        items,
        keys,
        order_number,
        customer_notes,
        customer_name,
        phone: customer_text(&value, "phone"),
        access_code: customer_text(&value, "phone_access_code"),
        ordered_at: text("created_at").map(str::to_string),
        expected_time: text("expected_time").map(str::to_string),
        confirmed_time,
        requested_time,
        asap,
        address,
        pili,
    }
}

/// No operator check on purpose: the Android order board loads the
/// orders as soon as the engine is ready, before anyone signs in, so a
/// new online order is seen (and its chime heard) on a locked till.
/// Read only.
pub fn do_list_webshop_orders(state: &AppState) -> Result<Vec<WebshopOrderSummary>, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    let mut stmt = db
        .prepare(
            "SELECT o.id, o.hubrise_order_id, o.status, o.hubrise_status, o.source,
                    o.service_type, o.total_cents, o.created_at, o.raw_hubrise_json,
                    COALESCE(w.kitchen_slip = 'missing', 0)
             FROM orders o LEFT JOIN webshop_orders w ON w.order_id = o.id
             WHERE o.hubrise_order_id IS NOT NULL
             ORDER BY o.created_at DESC
             LIMIT 200",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |row| {
            let raw = summary_from_raw(row.get(8)?);
            let summary = WebshopOrderSummary {
                id: row.get(0)?,
                hubrise_order_id: row.get(1)?,
                order_number: raw.order_number.clone(),
                status: row.get(2)?,
                hubrise_status: row.get(3)?,
                source: row.get(4)?,
                service_type: row.get(5)?,
                total_cents: row.get(6)?,
                created_at: row.get(7)?,
                items: raw.items.clone(),
                customer_notes: raw.customer_notes.clone(),
                customer_name: raw.customer_name.clone(),
                customer_phone: raw.phone.clone(),
                phone_access_code: raw.access_code.clone(),
                extras: raw.pili.extras.iter().map(Extra::label).collect(),
                cash_tendered_cents: None,
                cash_change_cents: None,
                confirmed_time: raw.confirmed_time.clone(),
                requested_time: raw.requested_time.clone(),
                customer_address_1: raw.address.address_1.clone(),
                customer_address_2: raw.address.address_2.clone(),
                customer_postal_code: raw.address.postal_code.clone(),
                customer_city: raw.address.city.clone(),
                answer_by: None,
                accept_choices: None,
                delay_choices: Vec::new(),
                can_cancel: false,
                kitchen_slip_missing: row.get(9)?,
                webshop: None,
            };
            Ok((summary, raw))
        })
        .map_err(|e| e.to_string())?;
    let now = chrono::Utc::now();
    let mut out = Vec::new();
    let mut names = OptionNames::default();
    for r in rows {
        let (mut order, raw) = r.map_err(|e| e.to_string())?;
        for (item, keys) in order.items.iter_mut().zip(&raw.keys) {
            for (option, zh) in item.options.iter_mut().zip(names.of(&db, keys)) {
                option.name_zh = zh;
                *option = option.clone().tidied();
            }
        }
        order.webshop = pos_hubrise::webshop::load(&db, order.id).map_err(errors::internal)?;
        rules_of_the_moment(&mut order, &raw, now);
        out.push(order);
    }
    let chinese = chinese_names_by_french_name(&db).map_err(|e| e.to_string())?;
    for item in out.iter_mut().flat_map(|o| o.items.iter_mut()) {
        item.product_name_zh = chinese.get(&item.product_name.to_lowercase()).cloned();
    }
    Ok(out)
}

/// The statuses of an order in the restaurant's hands: accepted, not
/// handed over.
pub(crate) const IN_HAND_STATUSES: &[&str] = &[
    "accepted",
    "in_preparation",
    "awaiting_shipment",
    "awaiting_collection",
    "in_delivery",
];

/// What staff may do with the order at `now`, and the cash to prepare.
fn rules_of_the_moment(
    order: &mut WebshopOrderSummary,
    raw: &RawSummary,
    now: chrono::DateTime<chrono::Utc>,
) {
    let fiscal = order.webshop.as_ref().map(|w| w.fiscal_state.as_str());
    let status = order.hubrise_status.as_deref().unwrap_or("new");
    let in_hand =
        matches!(fiscal, Some("signed_n" | "signed_p")) && IN_HAND_STATUSES.contains(&status);
    order.can_cancel = in_hand && raw.pili.can_cancel;
    order.kitchen_slip_missing &= in_hand;

    let to_pay = matches!(fiscal, Some("pending" | "signed_p"))
        && order
            .webshop
            .as_ref()
            .and_then(|w| w.payment_mode.as_deref())
            == Some("unpaid");
    if to_pay && let Some(tendered) = raw.pili.cash_tendered_cents {
        order.cash_tendered_cents = Some(tendered);
        order.cash_change_cents = cash_change(tendered, order.total_cents);
    }

    let channel_kind = order
        .webshop
        .as_ref()
        .and_then(|w| w.channel_kind.as_deref());
    let address = [
        &raw.address.address_1,
        &raw.address.address_2,
        &raw.address.postal_code,
        &raw.address.city,
    ];
    // A platform sends the address only for the orders the restaurant
    // delivers itself.
    let restaurant_delivers = order.service_type.as_deref() == Some("delivery")
        && (channel_kind != Some("platform")
            || address
                .iter()
                .any(|a| a.as_deref().is_some_and(|t| !t.trim().is_empty())));
    let rules = OnlineOrder {
        source: &order.source,
        channel_kind,
        status,
        asap: raw.asap,
        restaurant_delivers,
        ordered_at: raw.ordered_at.as_deref(),
        expected_time: raw.expected_time.as_deref(),
        promised_time: order.confirmed_time.as_deref(),
    };
    let (answer_by, accept_choices, delay_choices) = match fiscal {
        Some("pending") => (rules.answer_by(), rules.accept_choices(), Vec::new()),
        Some("signed_n" | "signed_p") => (None, None, rules.delay_choices(now)),
        _ => (None, None, Vec::new()),
    };
    order.answer_by = answer_by;
    order.accept_choices = accept_choices;
    order.delay_choices = delay_choices;
}

/// The change for `tendered` on a cash payment of `total`, which is
/// rounded to 5 cents; `None` when it does not cover it.
pub(crate) fn cash_change(tendered: i64, total: i64) -> Option<i64> {
    let due = total + pos_fiscal::ticket::round_to_5_cents(total);
    (tendered >= due).then_some(tendered - due)
}

/// The Chinese names of the options of online orders, each looked up once
/// per list.
#[derive(Default)]
struct OptionNames(std::collections::HashMap<(String, String), Option<String>>);

impl OptionNames {
    /// The Chinese of the options of one item, as the kitchen slip finds
    /// them: by the keys of the product and of the option.
    fn of(&mut self, db: &rusqlite::Connection, item: &ItemKeys) -> Vec<Option<String>> {
        item.options
            .iter()
            .map(|option| {
                let key = (item.sku_ref.clone()?, option.clone()?);
                self.0
                    .entry(key)
                    .or_insert_with_key(|(sku_ref, option_ref)| {
                        option_name_zh(db, sku_ref, option_ref)
                    })
                    .clone()
            })
            .collect()
    }
}

/// An unreadable menu leaves the order's own text: the board still shows.
fn option_name_zh(db: &rusqlite::Connection, sku_ref: &str, option_ref: &str) -> Option<String> {
    let product = pos_hubrise::webshop::product_id(db, sku_ref)
        .ok()
        .flatten()?;
    super::slip_chinese::online_item(db, Some(product), &[Some(option_ref.to_string())])
        .options
        .pop()
        .flatten()
}

/// Menu products' Chinese names, keyed by their lower-cased French name.
fn chinese_names_by_french_name(
    db: &rusqlite::Connection,
) -> Result<std::collections::HashMap<String, String>, rusqlite::Error> {
    let mut stmt = db.prepare(
        "SELECT fr.value, zh.value
         FROM translations fr
         JOIN translations zh
           ON zh.entity_type = 'menu_item' AND zh.entity_id = fr.entity_id
              AND zh.field = 'name' AND zh.lang = 'zh'
         WHERE fr.entity_type = 'menu_item' AND fr.field = 'name' AND fr.lang = 'fr'",
    )?;
    let rows = stmt.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?.to_lowercase(),
            row.get::<_, String>(1)?,
        ))
    })?;
    rows.collect()
}

#[derive(Debug, Deserialize)]
pub struct PatchStatusRequest {
    pub hubrise_order_id: String,
    pub new_status: String,
}

/// The statuses staff set from the board. `accepted`, `rejected` and
/// `completed` belong to the commands that sign (or refuse to sign)
/// the order, never to a bare status change.
pub const STAFF_STATUSES: &[&str] = &[
    "in_preparation",
    "awaiting_shipment",
    "awaiting_collection",
    "in_delivery",
];

/// Queue a status change for `HubRise` and show it at once on the POS.
pub fn do_patch_order_status(
    state: &AppState,
    hubrise_order_id: &str,
    new_status: &str,
) -> Result<(), String> {
    crate::commands::integrations::require_hubrise(state)?;
    access::operator(state, Access::Staff)?;
    if !STAFF_STATUSES.contains(&new_status) {
        return Err(errors::hubrise::STATUS_NOT_ALLOWED.to_string());
    }
    // pili-api takes "in delivery" only for a delivered order.
    if new_status == "in_delivery" {
        let service: Option<Option<String>> = state
            .db
            .lock()
            .map_err(errors::internal)?
            .query_row(
                "SELECT service_type FROM orders WHERE hubrise_order_id = ?1",
                [hubrise_order_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(errors::internal)?;
        // An unknown order is refused by `queue_patch` below.
        if matches!(service, Some(ref s) if s.as_deref() != Some("delivery")) {
            return Err(errors::hubrise::STATUS_NOT_ALLOWED.to_string());
        }
    }
    queue_patch(
        state,
        hubrise_order_id,
        &json!({ "status": new_status }),
        |raw| raw["status"] = json!(new_status),
    )?;
    let db = state.db.lock().map_err(errors::internal)?;
    db.execute(
        "UPDATE orders SET hubrise_status = ?1 WHERE hubrise_order_id = ?2",
        rusqlite::params![new_status, hubrise_order_id],
    )
    .map_err(errors::internal)?;
    Ok(())
}

/// Queue `patch` for `HubRise` order `hubrise_order_id` and apply
/// `mirror` to the stored order, in one transaction; wake the outbox.
pub fn queue_patch(
    state: &AppState,
    hubrise_order_id: &str,
    patch: &serde_json::Value,
    mirror: impl FnOnce(&mut serde_json::Value),
) -> Result<(), String> {
    if !pili_api_configured(state)? {
        return Err(errors::hubrise::NOT_CONFIGURED.to_string());
    }
    let db = state.db.lock().map_err(errors::internal)?;
    let tx = db.unchecked_transaction().map_err(errors::internal)?;
    let row: Option<(i64, Option<String>)> = tx
        .query_row(
            "SELECT id, raw_hubrise_json FROM orders WHERE hubrise_order_id = ?1",
            rusqlite::params![hubrise_order_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(errors::internal)?;
    let Some((order_id, raw)) = row else {
        return Err(errors::hubrise::ORDER_UNKNOWN.to_string());
    };
    outbox::enqueue_patch(&tx, order_id, hubrise_order_id, patch).map_err(errors::internal)?;
    if let Some(mut value) = raw.and_then(|r| serde_json::from_str::<serde_json::Value>(&r).ok()) {
        mirror(&mut value);
        tx.execute(
            "UPDATE orders SET raw_hubrise_json = ?1 WHERE id = ?2",
            rusqlite::params![value.to_string(), order_id],
        )
        .map_err(errors::internal)?;
    }
    tx.commit().map_err(errors::internal)?;
    state.hubrise_outbox_wake.notify_one();
    Ok(())
}

#[derive(Debug, Deserialize)]
pub struct SetConfirmedTimeRequest {
    pub hubrise_order_id: String,
    /// RFC3339 UTC timestamp ("2026-04-11T11:30:00Z").
    pub confirmed_time: String,
}

/// Queue a new `confirmed_time` for `HubRise` and show it at once.
pub fn do_set_confirmed_time(
    state: &AppState,
    hubrise_order_id: &str,
    confirmed_time: &str,
) -> Result<(), String> {
    crate::commands::integrations::require_hubrise(state)?;
    access::operator(state, Access::Staff)?;
    if chrono::DateTime::parse_from_rfc3339(confirmed_time).is_err() {
        return Err(errors::hubrise::TIME_INVALID.to_string());
    }
    queue_patch(
        state,
        hubrise_order_id,
        &json!({ "confirmed_time": confirmed_time }),
        |raw| raw["confirmed_time"] = json!(confirmed_time),
    )
}

/// What the status lights and the settings panel show.
#[derive(Debug, Clone, Serialize)]
pub struct OnlineOrdersStatus {
    /// The installation has a `pili_api` section.
    pub configured: bool,
    /// pili-api refused the token (401) since the last good answer.
    pub auth_error: bool,
    /// The pull cursor, the last good answer and error, the last
    /// catalog export.
    pub sync: pos_pili_api::sync_state::Health,
    pub outbox: outbox::Backlog,
    pub outbox_error: Option<String>,
    /// Orders pili-api sent that the POS could not read or store.
    pub failed_orders: i64,
    /// Online orders still waiting for staff after 5 minutes.
    pub stale_orders: i64,
}

/// No operator check on purpose: the status lights read it on every
/// screen, the login screen included. Counts only, no customer data.
pub fn do_online_orders_status(state: &AppState) -> Result<OnlineOrdersStatus, String> {
    let configured = pili_api_configured(state)?;
    let db = state.db.lock().map_err(errors::internal)?;
    let health = pos_pili_api::sync_state::health(&db).map_err(errors::internal)?;
    let outbox = outbox::backlog(&db).map_err(errors::internal)?;
    let outbox_error = outbox::last_error(&db).map_err(errors::internal)?;
    let failed_orders: i64 = db
        .query_row("SELECT COUNT(*) FROM pili_api_failed_orders", [], |r| {
            r.get(0)
        })
        .map_err(errors::internal)?;
    let stale_orders: i64 = db
        .query_row(
            "SELECT COUNT(*) FROM orders
             WHERE hubrise_order_id IS NOT NULL AND status = 'open'
               AND hubrise_status IN ('new', 'received')
               AND created_at <= datetime('now', '-5 minutes')",
            [],
            |r| r.get(0),
        )
        .map_err(errors::internal)?;
    Ok(OnlineOrdersStatus {
        configured,
        auth_error: health.auth_error_at.is_some(),
        sync: health,
        outbox,
        outbox_error,
        failed_orders,
        stale_orders,
    })
}

/// How each `HubRise` channel is signed (Settings).
pub fn do_list_channels(state: &AppState) -> Result<Vec<pos_hubrise::webshop::Channel>, String> {
    access::operator(state, Access::Admin)?;
    let db = state.db.lock().map_err(errors::internal)?;
    pos_hubrise::webshop::list_channels(&db).map_err(errors::internal)
}

/// Add or change a channel; pending orders resolve again. Returns how
/// many of them now resolve cleanly.
pub fn do_set_channel(
    state: &AppState,
    channel: &pos_hubrise::webshop::Channel,
) -> Result<usize, String> {
    crate::commands::integrations::require_hubrise(state)?;
    access::operator(state, Access::Admin)?;
    let valid = !channel.channel.trim().is_empty()
        && ["platform", "webshop"].contains(&channel.kind.as_str())
        && ["APP", "ONLINE"].contains(&channel.payment_type.as_str())
        && ["include", "exclude"].contains(&channel.charge_policy.as_str());
    if !valid {
        return Err(errors::hubrise::CHANNEL_INVALID.to_string());
    }
    let db = state.db.lock().map_err(errors::internal)?;
    pos_hubrise::webshop::set_channel(&db, channel).map_err(errors::internal)
}
