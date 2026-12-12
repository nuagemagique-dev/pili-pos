//! A pili-api mock (contract v1, `docs/internal/design/EXTERNAL_ORDERS_API.md`)
//! served in-process on an ephemeral port, and a `TestApp` linked to it.
//!
//! The orders are written with the `HubRise` order builders of
//! `pos-hubrise-mock` (the templates the suites always used) and turned
//! into `ExternalOrder`s here, as pili-api does with what the order hub
//! sends. The menu of a linked app is the mock's seed catalog, applied
//! once and left editable on the POS (the keys pili-api sends back).

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use axum::body::Bytes;
use axum::extract::State;
use axum::http::{HeaderMap, Method, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use pos_hubrise_mock::builders;
use serde_json::{Value, json};

use super::harness::TestApp;

/// The bearer token the mock accepts.
pub const POS_TOKEN: &str = "pili-pos-test-token";

/// A request the mock received.
#[derive(Debug, Clone)]
pub struct LoggedRequest {
    pub method: String,
    /// The path with its query (`/orders?after=0&limit=50`).
    pub path: String,
    pub body: Option<Value>,
    /// The status the mock answered.
    pub status: u16,
}

/// An injected failure: requests whose method is `method` and path
/// starts with `path` answer `status`, `times` times (always if `None`).
#[derive(Debug, Clone)]
pub struct Fault {
    pub method: String,
    pub path: String,
    pub status: u16,
    pub times: Option<u32>,
}

/// What the mock holds.
#[derive(Debug, Default)]
pub struct Inner {
    /// `ExternalOrder` JSON by id.
    pub orders: BTreeMap<String, Value>,
    /// The last `seq` given.
    pub seq: i64,
    next_id: u64,
    pub requests: Vec<LoggedRequest>,
    pub faults: Vec<Fault>,
    /// The bodies of `PUT /catalog`, in order.
    pub catalogs: Vec<Value>,
    /// The `issues` the next `PUT /catalog` answers with.
    pub catalog_issues: Vec<Value>,
    /// The bodies of `PUT /inventory`, in order.
    pub inventory: Vec<Value>,
    /// The idempotency keys already done, with the answer given.
    done_keys: BTreeMap<String, Value>,
}

impl Inner {
    fn next_seq(&mut self) -> i64 {
        self.seq += 1;
        self.seq
    }

    fn fault_for(&mut self, method: &str, path: &str) -> Option<u16> {
        let fault = self
            .faults
            .iter_mut()
            .find(|f| f.method == method && path.starts_with(&f.path) && f.times != Some(0))?;
        if let Some(n) = fault.times.as_mut() {
            *n -= 1;
        }
        Some(fault.status)
    }
}

type Shared = Arc<Mutex<Inner>>;

fn lock(state: &Shared) -> MutexGuard<'_, Inner> {
    state.lock().unwrap_or_else(PoisonError::into_inner)
}

fn answer(status: StatusCode, body: &Value) -> Response {
    (status, axum::Json(body.clone())).into_response()
}

fn api_error(status: StatusCode, error: &str) -> Response {
    answer(status, &json!({ "error": error, "message": error }))
}

async fn handle(
    State(state): State<Shared>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let path = uri
        .path_and_query()
        .map_or_else(|| uri.path().to_string(), ToString::to_string);
    let body: Option<Value> = serde_json::from_slice(&body).ok();
    let mut inner = lock(&state);
    let response = route(&mut inner, &method, &uri, &path, &headers, body.clone());
    inner.requests.push(LoggedRequest {
        method: method.to_string(),
        path,
        body,
        status: response.status().as_u16(),
    });
    response
}

fn route(
    inner: &mut Inner,
    method: &Method,
    uri: &Uri,
    path: &str,
    headers: &HeaderMap,
    body: Option<Value>,
) -> Response {
    let authorized = headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v == format!("Bearer {POS_TOKEN}"));
    if !authorized {
        return api_error(StatusCode::UNAUTHORIZED, "unauthorized");
    }
    if let Some(status) = inner.fault_for(method.as_str(), path) {
        let status = StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
        return api_error(status, "injected fault");
    }
    match (method.as_str(), uri.path()) {
        ("GET", "/orders") => list_orders(inner, uri.query().unwrap_or_default()),
        ("PATCH", p) if p.starts_with("/orders/") => {
            let id = p.trim_start_matches("/orders/").to_string();
            patch_order(inner, &id, &body.unwrap_or(Value::Null))
        }
        ("PUT", "/catalog") => {
            inner.catalogs.push(body.unwrap_or(Value::Null));
            let version = format!("v{}", inner.catalogs.len());
            answer(
                StatusCode::ACCEPTED,
                &json!({ "catalog_version": version, "issues": std::mem::take(&mut inner.catalog_issues) }),
            )
        }
        ("PUT", "/inventory") => {
            inner.inventory.push(body.unwrap_or(Value::Null));
            answer(StatusCode::OK, &json!({}))
        }
        _ => api_error(StatusCode::NOT_FOUND, "not_found"),
    }
}

fn query_param(query: &str, key: &str) -> Option<i64> {
    query.split('&').find_map(|kv| {
        let (k, v) = kv.split_once('=')?;
        (k == key).then(|| v.parse().ok()).flatten()
    })
}

fn list_orders(inner: &Inner, query: &str) -> Response {
    let after = query_param(query, "after").unwrap_or(0);
    let limit = usize::try_from(query_param(query, "limit").unwrap_or(50)).unwrap_or(50);
    let mut changed: Vec<&Value> = inner
        .orders
        .values()
        .filter(|o| o["seq"].as_i64().unwrap_or(0) > after)
        .collect();
    changed.sort_by_key(|o| o["seq"].as_i64().unwrap_or(0));
    let more = changed.len() > limit;
    let page: Vec<Value> = changed.into_iter().take(limit).cloned().collect();
    let next = page.last().and_then(|o| o["seq"].as_i64()).unwrap_or(after);
    answer(
        StatusCode::OK,
        &json!({ "orders": page, "next": next, "more": more, "server_time": now() }),
    )
}

fn patch_order(inner: &mut Inner, id: &str, body: &Value) -> Response {
    if let Some(key) = body["idempotency_key"].as_str()
        && let Some(done) = inner.done_keys.get(key)
    {
        return answer(StatusCode::OK, &done.clone());
    }
    let Some(order) = inner.orders.get_mut(id) else {
        return api_error(StatusCode::NOT_FOUND, "not_found");
    };
    let current = order["status"].as_str().unwrap_or_default().to_string();
    if current == "cancelled" {
        return api_error(StatusCode::CONFLICT, "cancelled");
    }
    let status = body["status"].as_str();
    if matches!(current.as_str(), "completed" | "rejected") && status.is_some_and(|s| s != current)
    {
        return api_error(StatusCode::UNPROCESSABLE_ENTITY, "final");
    }
    if let Some(status) = status {
        order["status"] = json!(status);
    }
    if let Some(time) = body["confirmed_time"].as_str() {
        order["confirmed_time"] = json!(time);
    }
    if let Some(reason) = body["reason"].as_str() {
        order["reject_reason"] = json!(reason);
    }
    // The POS's own change is not sent back in the feed: no new seq.
    let done = order.clone();
    if let Some(key) = body["idempotency_key"].as_str() {
        inner.done_keys.insert(key.to_string(), done.clone());
    }
    answer(StatusCode::OK, &done)
}

fn now() -> String {
    chrono::Utc::now().to_rfc3339()
}

fn cents(v: &Value) -> i64 {
    v.as_str()
        .and_then(|s| pos_hubrise_types::money::parse_cents(s).ok())
        .unwrap_or(0)
}

fn text(v: &Value) -> Value {
    v.as_str().map_or(Value::Null, |s| json!(s))
}

/// The pili-api source of a `HubRise` channel name.
pub fn source_of(channel: &str) -> &'static str {
    match channel.trim().to_lowercase().as_str() {
        "deliveroo" => "deliveroo",
        "uber eats" => "uber_eats",
        "takeaway.com" | "just eat takeaway" | "just eat" => "takeaway_com",
        "website" | "webshop" => "webshop",
        _ => "other",
    }
}

/// The lines of a `HubRise` order as `ExternalOrder` items (deleted lines left out).
fn items_of(items: &[Value]) -> Vec<Value> {
    items
        .iter()
        .enumerate()
        .filter(|(_, i)| !i["deleted"].as_bool().unwrap_or(false))
        .map(|(n, i)| {
            let options: Vec<Value> = i["options"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .iter()
                .map(|o| {
                    json!({
                        "group_name": text(&o["option_list_name"]),
                        "option_key": text(&o["ref"]),
                        "name": o["name"].as_str().unwrap_or_default(),
                        "price_cents": cents(&o["price"]),
                        "quantity": o["quantity"].as_u64().unwrap_or(1),
                        "removed": o["removed"].as_bool().unwrap_or(false),
                    })
                })
                .collect();
            json!({
                "line_id": i["id"].as_str().map_or_else(|| format!("l{n}"), str::to_string),
                "item_key": text(&i["sku_ref"]),
                "name": i["product_name"].as_str().unwrap_or_default(),
                "quantity": i["quantity"].as_str().unwrap_or("1"),
                "unit_price_cents": cents(&i["price"]),
                "notes": text(&i["customer_notes"]),
                "options": options,
            })
        })
        .collect()
}

/// A `HubRise` order body as pili-api sends it to the POS (without `id`,
/// `seq` and `revision`, which the mock gives).
pub fn external_of(body: &Value) -> Value {
    let source = source_of(body["channel"].as_str().unwrap_or_default());
    let service_type = body["service_type"].as_str();
    let delivered_by = match (source, service_type) {
        (_, Some("delivery")) if source == "webshop" || source == "other" => json!("restaurant"),
        (_, Some("delivery")) => json!("platform"),
        _ => Value::Null,
    };
    let list = |key: &str| body[key].as_array().cloned().unwrap_or_default();
    let items = items_of(&list("items"));
    let discounts: Vec<Value> = list("discounts")
        .iter()
        .map(|d| {
            json!({
                "name": d["name"].as_str().unwrap_or_default(),
                "ref": text(&d["ref"]),
                "amount_cents": cents(&d["price_off"]),
            })
        })
        .collect();
    let charges: Vec<Value> = list("charges")
        .iter()
        .map(|c| {
            json!({
                "name": c["name"].as_str().unwrap_or_default(),
                "item_key": c["ref"].as_str().map(|r| format!("charge:{r}")),
                "kind": text(&c["type"]),
                "amount_cents": cents(&c["price"]),
                "kept_by_restaurant": true,
            })
        })
        .collect();
    let payments: Vec<Value> = list("payments")
        .iter()
        .map(|p| {
            let method = match p["ref"].as_str().unwrap_or_default() {
                "CASH" | "CSH" => "cash",
                _ => "online",
            };
            json!({
                "method": method,
                "name": text(&p["name"]),
                "amount_cents": cents(&p["amount"]),
            })
        })
        .collect();
    let customer = &body["customer"];
    let customer = customer.is_object().then(|| {
        let name = [
            customer["first_name"].as_str(),
            customer["last_name"].as_str(),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" ");
        json!({
            "name": (!name.is_empty()).then_some(name),
            "phone": text(&customer["phone"]),
            "address_1": text(&customer["address_1"]),
            "address_2": text(&customer["address_2"]),
            "postal_code": text(&customer["postal_code"]),
            "city": text(&customer["city"]),
            "delivery_notes": text(&customer["delivery_notes"]),
        })
    });
    json!({
        "source": source,
        "source_ref": text(&body["collection_code"]),
        "collection_code": text(&body["collection_code"]),
        "status": body["status"].as_str().unwrap_or("new"),
        "service_type": service_type,
        "delivered_by": delivered_by,
        "created_at": now(),
        "expected_time": text(&body["expected_time"]),
        "asap": body["asap"].as_bool(),
        "confirmed_time": text(&body["confirmed_time"]),
        "customer_notes": text(&body["customer_notes"]),
        "customer": customer,
        "items": items,
        "discounts": discounts,
        "charges": charges,
        "payments": payments,
        "total_cents": builders::order_total_cents(body),
    })
}

/// A running mock. Its server stops when the test's runtime ends.
#[derive(Debug, Clone)]
pub struct PiliApiMock {
    pub state: Shared,
    /// The API base URL (`http://127.0.0.1:<port>`), as `pili_api.url`.
    pub url: String,
}

impl PiliApiMock {
    pub async fn start() -> Self {
        let state: Shared = Arc::default();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind mock");
        let url = format!("http://{}", listener.local_addr().expect("mock address"));
        let app = axum::Router::new()
            .fallback(handle)
            .with_state(Arc::clone(&state));
        tokio::spawn(async move {
            axum::serve(listener, app).await.expect("serve mock");
        });
        Self { state, url }
    }

    pub fn inner(&self) -> MutexGuard<'_, Inner> {
        lock(&self.state)
    }

    /// Place a template order (`builders::TEMPLATES`).
    pub fn inject(&self, template: &str) -> Value {
        let body = builders::template(template).expect("template").build();
        self.inject_body(body)
    }

    /// Place a `HubRise`-shaped order body, as pili-api forwards it.
    #[expect(
        clippy::needless_pass_by_value,
        reason = "the suites hand over the body they built"
    )]
    pub fn inject_body(&self, body: Value) -> Value {
        self.inject_external(external_of(&body))
    }

    /// Place an `ExternalOrder` (without `id`, `seq`, `revision`, which
    /// the mock gives unless set).
    pub fn inject_external(&self, mut order: Value) -> Value {
        let mut inner = self.inner();
        inner.next_id += 1;
        if order.get("id").is_none_or(Value::is_null) {
            order["id"] = json!(format!("ord_{}", inner.next_id));
        }
        order["seq"] = json!(inner.next_seq());
        order["revision"] = json!(1);
        let id = order["id"].as_str().expect("id").to_string();
        inner.orders.insert(id, order.clone());
        order
    }

    /// Change an order upstream (a platform cancelling, a customer note,
    /// a line deleted with `{"items": [{"line_id": .., "deleted": true}]}`):
    /// a new revision, back in the feed.
    pub fn update(&self, order_id: &str, patch: &Value) -> Value {
        let mut inner = self.inner();
        let seq = inner.next_seq();
        let order = inner.orders.get_mut(order_id).expect("order");
        for (key, value) in patch.as_object().expect("patch object") {
            if key == "items" {
                let gone: Vec<&str> = value
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|i| i["deleted"].as_bool().unwrap_or(false))
                    .filter_map(|i| i["line_id"].as_str())
                    .collect();
                let mut removed = 0;
                if let Some(items) = order["items"].as_array_mut() {
                    let before = items.clone();
                    items.retain(|i| !gone.contains(&i["line_id"].as_str().unwrap_or_default()));
                    for item in before
                        .iter()
                        .filter(|i| gone.contains(&i["line_id"].as_str().unwrap_or_default()))
                    {
                        removed += line_cents(item);
                    }
                }
                let total = order["total_cents"].as_i64().unwrap_or(0) - removed;
                order["total_cents"] = json!(total);
            } else {
                order[key] = value.clone();
            }
        }
        order["seq"] = json!(seq);
        let revision = order["revision"].as_i64().unwrap_or(0) + 1;
        order["revision"] = json!(revision);
        order.clone()
    }

    /// The order as pili-api holds it.
    pub fn order(&self, order_id: &str) -> Value {
        self.inner().orders[order_id].clone()
    }

    pub fn fault(&self, method: &str, path: &str, status: u16, times: Option<u32>) {
        self.inner().faults.push(Fault {
            method: method.to_string(),
            path: path.to_string(),
            status,
            times,
        });
    }

    pub fn clear_faults(&self) {
        self.inner().faults.clear();
    }

    /// Requests received whose method is `method` and path starts
    /// with `path`.
    pub fn requests(&self, method: &str, path: &str) -> Vec<LoggedRequest> {
        self.inner()
            .requests
            .iter()
            .filter(|r| r.method == method && r.path.starts_with(path))
            .cloned()
            .collect()
    }

    /// The bodies the POS sent for `order_id`, in order.
    pub fn patches(&self, order_id: &str) -> Vec<Value> {
        self.requests("PATCH", &format!("/orders/{order_id}"))
            .into_iter()
            .filter_map(|r| r.body)
            .collect()
    }

    /// The statuses the POS sent for `order_id`, in order.
    pub fn statuses(&self, order_id: &str) -> Vec<String> {
        self.patches(order_id)
            .iter()
            .filter_map(|b| b["status"].as_str().map(str::to_string))
            .collect()
    }
}

/// An order line's amount: (unit + options) x quantity.
fn line_cents(item: &Value) -> i64 {
    let unit = item["unit_price_cents"].as_i64().unwrap_or(0);
    let options: i64 = item["options"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|o| o["price_cents"].as_i64().unwrap_or(0) * o["quantity"].as_i64().unwrap_or(1))
        .sum();
    let quantity: i64 = item["quantity"]
        .as_str()
        .and_then(|q| q.parse().ok())
        .unwrap_or(1);
    (unit + options) * quantity
}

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
    let (catalog, issues) = pos_hubrise_mock::catalog_map::to_neutral(&builders::seed_catalog());
    assert!(issues.is_empty(), "seed catalog issues: {issues:?}");
    let outcome = pos_catalog::apply(db, "seed", &catalog).expect("apply seed menu");
    if matches!(outcome, pos_catalog::ApplyOutcome::AwaitingAdoption) {
        pos_catalog::adopt_and_apply(db, "seed", &[]).expect("adopt seed menu");
    }
    pos_catalog::release(db, "seed").expect("release seed menu");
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
