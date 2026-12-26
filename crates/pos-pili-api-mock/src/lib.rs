//! A fake pili-api: contract v1 (`docs/internal/design/EXTERNAL_ORDERS_API.md`,
//! `GET /orders`, `PATCH /orders/{id}`, `PUT /catalog`, `PUT /inventory`,
//! bearer token) and the two-way catalog sync as pili-api built it (`GET
//! /catalog`, `POST` and `GET /catalog/changes`, `POST /catalog/publish`,
//! [`catalog`]; `GET /inventory`), with a `/mock/*` control API.
//!
//! Two users: the in-process suites of `crates/pos-engine/tests`, through
//! `pos-engine-testkit` ([`PiliApiMock::start`] on an ephemeral port), and
//! the real-binary end to end (`scripts/e2e_online_orders.sh`), through
//! the `pos-pili-api-mock` binary ([`serve`]).
//!
//! The orders are written with the `HubRise` order builders of
//! `pos-hubrise-mock` (the templates the suites always used) and turned
//! into `ExternalOrder`s here, as pili-api does with what the order hub
//! sends. [`seed_menu_on`] puts the mock's seed catalog on a POS
//! database, so the keys the orders carry are on the menu.
//!
//! Control API (no token, never logged as a request):
//!
//! - `GET /mock/health`: `{"ok": true}`;
//! - `POST /mock/orders`: `{"template": "deliveroo_prepaid"}`, or
//!   `{"order": <HubRise-shaped body>}`, or `{"external": <ExternalOrder>}`;
//!   answers the order as placed (with its `id`);
//! - `POST /mock/orders/{id}`: an upstream change ([`PiliApiMock::update`]);
//! - `GET /mock/orders/{id}`: `{"order", "patches", "statuses"}`;
//! - `GET /mock/requests`: every contract request, oldest first;
//! - `GET /mock/catalog`, `GET /mock/inventory`: `{"count", "last", "all"}`,
//!   the bodies of `PUT /catalog` and `PUT /inventory`;
//! - `PUT /mock/catalog`: a merged catalog pili-api already holds (its
//!   first sync made earlier, by another POS database), so `GET /catalog`
//!   answers it;
//! - `PUT /mock/dashboard-menu`: a menu made in the dashboard before the
//!   first sync, which the first `PUT /catalog` matches the export with;
//! - `POST /mock/catalog/changes`: `{"change": {...}}` or `{"changes": [...]}`,
//!   edits made in the dashboard (v1.1), answers their results;
//! - `POST /mock/catalog/feed`: `{"change": {...}}` or `{"changes": [...]}`,
//!   raw feed entries past every check and the conflict rule (a feed
//!   fault: a value pili-api should have refused), answers their versions;
//! - `GET /mock/catalog/changes`: `{"head", "feed", "received", "losing"}`,
//!   the applied changes, every change received, the losing ones;
//! - `POST /mock/catalog/link`: `{"entity", "key"}`, the owner links in
//!   the dashboard a POS entity the first sync left waiting
//!   ([`catalog::Inner::link`]);
//! - `GET /mock/catalog/publishes`: `{"publishes": [...]}`, every publish
//!   asked for; `PUT /mock/catalog/publish-hold`: `{"reason": "..."}` holds
//!   the new publishes, `{}` lets them go;
//! - `POST /mock/inventory/dashboard`: `{"key", "available", "until"?,
//!   "option"?: true}`, the dashboard's sold-out toggle (origin
//!   `dashboard` in `GET /inventory`);
//! - `POST /mock/faults` (`{"method", "path", "status", "times"}`),
//!   `DELETE /mock/faults`.
//!
//! The contract side follows pili-api's precisions: `after=0` or a
//! cursor beyond the head answers every open order in one page; a
//! `PATCH` without `status` and `confirmed_time`, with an unknown status
//! or a reason over 200 characters is 400 `invalid_request`; an
//! idempotency key reused for another order or body is 422
//! `idempotency_conflict`; a status after `completed` or `rejected`, or
//! `in_delivery` on an order that is not a delivery, is 422
//! `invalid_transition`; a repeated `rejected` keeps the first reason;
//! `cancelled` is taken from an accepted order whose `can_cancel` is true
//! (the webshop and Uber Eats), else 422, and once more is a no-op;
//! `PUT /inventory` refuses an `until` with `available: true` or more
//! than 5 minutes in the past (400). `GET /inventory` answers `{items,
//! options, server_time}`, one entry per key ever set, sorted by key, with
//! the effective state (a sold-out whose `until` passed reads available),
//! `origin` (`pos` or `dashboard`, the newest arrival) and `updated_at`.

pub mod catalog;

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use axum::body::Bytes;
use axum::extract::State;
use axum::http::{HeaderMap, Method, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use pos_hubrise_mock::builders;
use serde::Serialize;
use serde_json::{Value, json};

/// The bearer token the mock accepts.
pub const POS_TOKEN: &str = "pili-pos-test-token";

/// A request the mock received.
#[derive(Debug, Clone, Serialize)]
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
#[derive(Debug)]
pub struct Inner {
    /// The bearer token the mock accepts.
    pub token: String,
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
    /// The sold-out state pili-api holds, by (`items` or `options`, key):
    /// `{key, available, until, origin, updated_at}` as last written.
    pub inventory_state: BTreeMap<(String, String), Value>,
    /// The catalog of v1.1: as pili-api holds it, its change feed and the
    /// per-field clocks ([`catalog`]).
    pub catalog: catalog::CatalogSync,
    /// The idempotency keys already done: the order id and the body
    /// they came with, and the answer given.
    done_keys: BTreeMap<String, DoneKey>,
    /// Run once when the next `PUT /catalog` is received, before it is
    /// judged (a test makes a local edit while the export is on its way).
    pub before_put: Option<Hook>,
    /// Requests whose method and path start match wait this long before
    /// they are answered (a pili-api that is slow or silent).
    pub stalls: Vec<(String, String, std::time::Duration)>,
}

/// A test's action run by the mock ([`Inner::before_put`]).
pub struct Hook(pub Box<dyn FnOnce() + Send>);

impl std::fmt::Debug for Hook {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Hook")
    }
}

impl Inner {
    fn new(token: &str) -> Self {
        Self {
            token: token.to_string(),
            orders: BTreeMap::new(),
            seq: 0,
            next_id: 0,
            requests: Vec::new(),
            faults: Vec::new(),
            catalogs: Vec::new(),
            catalog_issues: Vec::new(),
            inventory: Vec::new(),
            inventory_state: BTreeMap::new(),
            catalog: catalog::CatalogSync::default(),
            done_keys: BTreeMap::new(),
            before_put: None,
            stalls: Vec::new(),
        }
    }

    /// Write the sold-out state of a key (`kind` `items` or `options`) as
    /// `origin` wrote it now.
    pub fn set_inventory(&mut self, kind: &str, entry: &Value, origin: &str) {
        let key = entry["key"].as_str().unwrap_or_default().to_string();
        let available = entry["available"].as_bool().unwrap_or(true);
        let mut state = json!({ "key": key, "available": available, "origin": origin,
                                "updated_at": now() });
        if !available && !entry["until"].is_null() {
            state["until"] = entry["until"].clone();
        }
        self.inventory_state.insert((kind.to_string(), key), state);
    }

    /// `GET /inventory`: the effective state of every key, sorted by key.
    fn inventory_answer(&self) -> Value {
        let list = |kind: &str| -> Vec<Value> {
            self.inventory_state
                .iter()
                .filter(|((k, _), _)| k == kind)
                .map(|(_, state)| {
                    let mut out = state.clone();
                    let passed = rfc3339(&state["until"]).is_some_and(|u| u <= chrono::Utc::now());
                    if passed {
                        out["available"] = json!(true);
                    }
                    if out["available"] == json!(true)
                        && let Some(obj) = out.as_object_mut()
                    {
                        obj.remove("until");
                    }
                    out
                })
                .collect()
        };
        json!({ "items": list("items"), "options": list("options"), "server_time": now() })
    }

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

/// A `PATCH` done under an idempotency key.
#[derive(Debug, Clone)]
struct DoneKey {
    order_id: String,
    body: Value,
    answer: Value,
}

/// The statuses the POS may push (contract v1, section 2).
pub const PUSH_STATUSES: [&str; 8] = [
    "received",
    "accepted",
    "rejected",
    "in_preparation",
    "awaiting_collection",
    "in_delivery",
    "completed",
    "cancelled",
];

/// The statuses an order is cancelled from: accepted, not handed over.
const CANCELLABLE: [&str; 4] = [
    "accepted",
    "in_preparation",
    "awaiting_collection",
    "in_delivery",
];

/// The longest `reason` pili-api takes.
pub const MAX_REASON_CHARS: usize = 200;

/// How far in the past an inventory `until` may be.
const UNTIL_PAST_TOLERANCE_SECS: i64 = 5 * 60;

/// The statuses that close an order on pili-api's side.
fn is_closed(status: &str) -> bool {
    matches!(status, "completed" | "rejected" | "cancelled")
}

pub type Shared = Arc<Mutex<Inner>>;

fn lock(state: &Shared) -> MutexGuard<'_, Inner> {
    state.lock().unwrap_or_else(PoisonError::into_inner)
}

fn answer(status: StatusCode, body: &Value) -> Response {
    (status, axum::Json(body.clone())).into_response()
}

fn api_error(status: StatusCode, error: &str) -> Response {
    answer(status, &json!({ "error": error, "message": error }))
}

fn invalid(message: &str) -> Response {
    answer(
        StatusCode::BAD_REQUEST,
        &json!({ "error": "invalid_request", "message": message }),
    )
}

/// Whether a string of `v`, at any depth, holds a NUL character.
fn has_nul(v: &Value) -> bool {
    match v {
        Value::String(s) => s.contains('\0'),
        Value::Array(a) => a.iter().any(has_nul),
        Value::Object(o) => o.iter().any(|(k, v)| k.contains('\0') || has_nul(v)),
        _ => false,
    }
}

fn rfc3339(v: &Value) -> Option<chrono::DateTime<chrono::FixedOffset>> {
    v.as_str()
        .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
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
    let raw = body;
    let body: Option<Value> = serde_json::from_slice(&raw).ok();
    if let Some(rest) = uri.path().strip_prefix("/mock/") {
        return control(&state, &method, rest, body);
    }
    let stall = lock(&state)
        .stalls
        .iter()
        .find(|(m, p, _)| *m == method.as_str() && path.starts_with(p.as_str()))
        .map(|(_, _, d)| *d);
    if let Some(d) = stall {
        tokio::time::sleep(d).await;
    }
    if method == Method::PUT && uri.path() == "/catalog" {
        let hook = lock(&state).before_put.take();
        if let Some(Hook(run)) = hook {
            run();
        }
    }
    let mut inner = lock(&state);
    let response = route(
        &mut inner,
        &method,
        &uri,
        &path,
        &headers,
        body.clone(),
        &raw,
    );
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
    raw: &[u8],
) -> Response {
    let authorized = headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v == format!("Bearer {}", inner.token));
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
            let Some(sha) = catalog::catalog_sha256(raw) else {
                return invalid("a catalog expected");
            };
            let body = body.unwrap_or(Value::Null);
            inner.catalogs.push(body.clone());
            answer(StatusCode::ACCEPTED, &inner.put_catalog(&body, &sha))
        }
        ("GET", "/catalog") => match inner.get_catalog() {
            Some(catalog) => answer(StatusCode::OK, &catalog),
            None => api_error(StatusCode::NOT_FOUND, "no_catalog"),
        },
        ("POST", "/catalog/changes") => match inner.post_changes(&body.unwrap_or(Value::Null)) {
            Ok(results) => answer(StatusCode::OK, &results),
            Err((413, message)) => answer(
                StatusCode::PAYLOAD_TOO_LARGE,
                &json!({ "error": "too_many_changes", "message": message }),
            ),
            Err((_, message)) => invalid(&message),
        },
        ("GET", "/catalog/changes") => {
            let query = uri.query().unwrap_or_default();
            let after = query_param(query, "after").unwrap_or(0);
            let limit = usize::try_from(query_param(query, "limit").unwrap_or(200)).unwrap_or(200);
            // `limit` 1 to 500, 200 by default.
            answer(StatusCode::OK, &inner.list_changes(after, limit))
        }
        ("POST", "/catalog/publish") => match inner.publish(&body.unwrap_or(Value::Null)) {
            Ok(publish) => answer(StatusCode::ACCEPTED, &publish),
            Err((404, error)) => api_error(StatusCode::NOT_FOUND, error),
            Err((_, error)) => invalid(error),
        },
        ("PUT", "/inventory") => {
            let body = body.unwrap_or(Value::Null);
            if let Err(message) = check_inventory(&body) {
                return invalid(&message);
            }
            for item in body["items"].as_array().into_iter().flatten() {
                inner.set_inventory("items", item, "pos");
            }
            inner.inventory.push(body);
            answer(StatusCode::OK, &json!({}))
        }
        ("GET", "/inventory") => answer(StatusCode::OK, &inner.inventory_answer()),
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
    let seq_of = |o: &Value| o["seq"].as_i64().unwrap_or(0);
    // `after=0`, or a cursor beyond the head (a restored database): every
    // open order in one page, `limit` ignored, `next` = the head.
    if after <= 0 || after > inner.seq {
        let mut open: Vec<Value> = inner
            .orders
            .values()
            .filter(|o| !is_closed(o["status"].as_str().unwrap_or_default()))
            .cloned()
            .collect();
        open.sort_by_key(seq_of);
        return answer(
            StatusCode::OK,
            &json!({ "orders": open, "next": inner.seq, "more": false, "server_time": now() }),
        );
    }
    let mut changed: Vec<&Value> = inner
        .orders
        .values()
        .filter(|o| seq_of(o) > after)
        .collect();
    changed.sort_by_key(|o| seq_of(o));
    let more = changed.len() > limit;
    let page: Vec<Value> = changed.into_iter().take(limit).cloned().collect();
    let next = page.last().map_or(after, seq_of);
    answer(
        StatusCode::OK,
        &json!({ "orders": page, "next": next, "more": more, "server_time": now() }),
    )
}

/// The 400 checks of a `PATCH /orders/{id}` body (pili-api's precisions).
fn check_patch(body: &Value) -> Result<(), String> {
    if !body.is_object() {
        return Err("a JSON object expected".into());
    }
    if has_nul(body) {
        return Err("a NUL character".into());
    }
    let status = &body["status"];
    let time = &body["confirmed_time"];
    if status.is_null() && time.is_null() {
        return Err("status or confirmed_time expected".into());
    }
    if !status.is_null() && !status.as_str().is_some_and(|s| PUSH_STATUSES.contains(&s)) {
        return Err(format!("unknown status {status}"));
    }
    if !time.is_null() && rfc3339(time).is_none() {
        return Err(format!("confirmed_time is not RFC 3339: {time}"));
    }
    match &body["reason"] {
        Value::Null => {}
        Value::String(r) if r.chars().count() <= MAX_REASON_CHARS => {}
        Value::String(_) => return Err(format!("reason over {MAX_REASON_CHARS} characters")),
        other => return Err(format!("reason is not a string: {other}")),
    }
    if !matches!(body["idempotency_key"], Value::Null | Value::String(_)) {
        return Err("idempotency_key is not a string".into());
    }
    Ok(())
}

/// The 400 checks of a `PUT /inventory` body.
fn check_inventory(body: &Value) -> Result<(), String> {
    if has_nul(body) {
        return Err("a NUL character".into());
    }
    let Some(items) = body["items"].as_array() else {
        return Err("items expected".into());
    };
    for item in items {
        if item["key"].as_str().is_none_or(str::is_empty) {
            return Err(format!("an item without a key: {item}"));
        }
        let Some(available) = item["available"].as_bool() else {
            return Err(format!("an item without available: {item}"));
        };
        let until = &item["until"];
        if until.is_null() {
            continue;
        }
        if available {
            return Err("until with available: true".into());
        }
        let Some(until) = rfc3339(until) else {
            return Err(format!("until is not RFC 3339: {until}"));
        };
        let floor = chrono::Utc::now() - chrono::Duration::seconds(UNTIL_PAST_TOLERANCE_SECS);
        if until < floor {
            return Err("until more than 5 minutes in the past".into());
        }
    }
    Ok(())
}

fn patch_order(inner: &mut Inner, id: &str, body: &Value) -> Response {
    if let Err(message) = check_patch(body) {
        return invalid(&message);
    }
    let key = body["idempotency_key"].as_str().map(str::to_string);
    if let Some(done) = key.as_ref().and_then(|k| inner.done_keys.get(k)) {
        // The same request again: pili-api does it once. The key reused
        // for another order or body: refused for good.
        if done.order_id == id && done.body == *body {
            return answer(StatusCode::OK, &done.answer.clone());
        }
        return api_error(StatusCode::UNPROCESSABLE_ENTITY, "idempotency_conflict");
    }
    let Some(order) = inner.orders.get_mut(id) else {
        return api_error(StatusCode::NOT_FOUND, "not_found");
    };
    let current = order["status"].as_str().unwrap_or_default().to_string();
    let status = body["status"].as_str();
    let repeated_cancel = current == "cancelled" && status == Some("cancelled");
    if (current == "cancelled" && !repeated_cancel)
        || (repeated_cancel && !body["confirmed_time"].is_null())
    {
        return api_error(StatusCode::CONFLICT, "cancelled");
    }
    if status == Some("cancelled")
        && !repeated_cancel
        && (order["can_cancel"] != json!(true) || !CANCELLABLE.contains(&current.as_str()))
    {
        return api_error(StatusCode::UNPROCESSABLE_ENTITY, "invalid_transition");
    }
    if matches!(current.as_str(), "completed" | "rejected") && status.is_some_and(|s| s != current)
    {
        return api_error(StatusCode::UNPROCESSABLE_ENTITY, "invalid_transition");
    }
    if status == Some("in_delivery") && order["service_type"].as_str() != Some("delivery") {
        return api_error(StatusCode::UNPROCESSABLE_ENTITY, "invalid_transition");
    }
    // A repeated `rejected` (with another reason or none) is a no-op.
    let repeated_reject = current == "rejected" && status == Some("rejected");
    if !repeated_reject && !repeated_cancel {
        if let Some(status) = status {
            order["status"] = json!(status);
        }
        if let Some(time) = body["confirmed_time"].as_str() {
            order["confirmed_time"] = json!(time);
        }
        if status == Some("rejected") {
            order["reject_reason"] = body["reason"].clone();
        }
        if status == Some("cancelled") {
            order["cancel_reason"] = body["reason"].clone();
        }
    }
    // The POS's own change is not sent back in the feed: no new seq.
    let done = order.clone();
    if let Some(key) = key {
        inner.done_keys.insert(
            key,
            DoneKey {
                order_id: id.to_string(),
                body: body.clone(),
                answer: done.clone(),
            },
        );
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
            "phone_access_code": text(&customer["phone_access_code"]),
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
        "can_cancel": matches!(source, "webshop" | "uber_eats"),
        "customer_notes": text(&body["customer_notes"]),
        // Read by pili-api from its own webshop orders; a body names them
        // as pili-api does.
        "customer_comment": text(&body["customer_comment"]),
        "extras": list("extras"),
        "cash_tendered_cents": body["cash_tendered_cents"].as_i64(),
        "customer": customer,
        "driver_pickup_url": text(&body["driver_pickup_url"]),
        "items": items,
        "discounts": discounts,
        "charges": charges,
        "payments": payments,
        "total_cents": builders::order_total_cents(body),
    })
}

/// The mock's router, on `state`.
pub fn router(state: Shared) -> axum::Router {
    axum::Router::new().fallback(handle).with_state(state)
}

/// Serve the mock on `listener` until the process ends, accepting `token`.
///
/// # Errors
/// When the server fails.
pub async fn serve(listener: tokio::net::TcpListener, token: &str) -> std::io::Result<()> {
    let state: Shared = Arc::new(Mutex::new(Inner::new(token)));
    axum::serve(listener, router(state)).await
}

/// A running mock. Its server stops when the test's runtime ends.
#[derive(Debug, Clone)]
pub struct PiliApiMock {
    pub state: Shared,
    /// The API base URL (`http://127.0.0.1:<port>`), as `pili_api.url`.
    pub url: String,
}

impl PiliApiMock {
    /// A mock on an ephemeral port of 127.0.0.1, accepting [`POS_TOKEN`].
    pub async fn start() -> Self {
        let state: Shared = Arc::new(Mutex::new(Inner::new(POS_TOKEN)));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind mock");
        let url = format!("http://{}", listener.local_addr().expect("mock address"));
        let app = router(Arc::clone(&state));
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

    /// An edit made in the dashboard ([`catalog::CatalogSync`]'s rules:
    /// stamped now, or 1 µs after the field's clock when that is ahead,
    /// unless the change names its `changed_at`). Answers its result.
    pub fn dashboard_change(&self, change: Value) -> Value {
        self.inner().dashboard_edit(change)
    }

    /// The dashboard's sold-out toggle: `{key, available, until?, option?}`.
    pub fn dashboard_sold_out(&self, entry: &Value) {
        let kind = if entry["option"] == json!(true) {
            "options"
        } else {
            "items"
        };
        self.inner().set_inventory(kind, entry, "dashboard");
    }

    /// A menu made in the dashboard before the first sync: the first
    /// `PUT /catalog` matches the export with it (`PUT /mock/dashboard-menu`).
    pub fn dashboard_menu(&self, catalog: Value) {
        self.inner().catalog.dashboard_menu = Some(catalog);
    }

    /// A raw feed entry past every check ([`Inner::push_raw_feed`]).
    pub fn inject_feed(&self, change: Value) -> i64 {
        self.inner().push_raw_feed(change)
    }

    /// pili-api already holds `catalog` (made in the dashboard): the
    /// `PUT /mock/catalog` control route.
    pub fn hold_catalog(&self, catalog: Value) {
        self.inner().hold_catalog(catalog, None);
    }

    /// [`Self::hold_catalog`] with every field last changed at `at`: its
    /// `GET /catalog` then carries `clocks` (proposal D).
    pub fn hold_catalog_at(&self, catalog: Value, at: &str) {
        let at = rfc3339(&json!(at)).expect("an RFC 3339 instant");
        self.inner().hold_catalog(catalog, Some(at));
    }

    /// The owner links in the dashboard a POS entity the first sync left
    /// waiting for a manual link ([`catalog::Inner::link`]).
    pub fn link(&self, entity: &str, key: &str) -> Result<(), String> {
        self.inner().link(entity, key)
    }

    /// A backup of pili-api's catalog side (merged catalog, feed, clocks,
    /// stored results): [`Self::restore_catalog`] puts it back, as a
    /// database restored from a backup.
    pub fn backup_catalog(&self) -> catalog::CatalogSync {
        self.inner().catalog.clone()
    }

    /// Restore a [`Self::backup_catalog`]: the feed's head goes back, so a
    /// POS whose cursor is beyond it gets `reset: true`.
    pub fn restore_catalog(&self, backup: catalog::CatalogSync) {
        self.inner().catalog = backup;
    }

    /// Run `hook` when the next `PUT /catalog` is received, before it is
    /// judged.
    pub fn before_put(&self, hook: impl FnOnce() + Send + 'static) {
        self.inner().before_put = Some(Hook(Box::new(hook)));
    }

    /// The changes pili-api applied, in version order.
    pub fn catalog_feed(&self) -> Vec<Value> {
        self.inner().catalog.feed.clone()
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

    /// Requests whose method is `method` and path starts with `path` are
    /// answered only after `wait`.
    pub fn stall(&self, method: &str, path: &str, wait: std::time::Duration) {
        self.inner()
            .stalls
            .push((method.to_string(), path.to_string(), wait));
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

/// The `/mock/*` control API (`rest` is the path after `/mock/`).
fn control(state: &Shared, method: &Method, rest: &str, body: Option<Value>) -> Response {
    let mock = PiliApiMock {
        state: Arc::clone(state),
        url: String::new(),
    };
    let body = body.unwrap_or(Value::Null);
    let segments: Vec<&str> = rest.split('/').filter(|s| !s.is_empty()).collect();
    if let Some((status, answer_body)) =
        catalog::control(&mock, method.as_str(), &segments, body.clone())
    {
        let status = StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
        return answer(status, &answer_body);
    }
    match (method.as_str(), segments.as_slice()) {
        ("GET", ["health"]) => answer(StatusCode::OK, &json!({ "ok": true })),
        ("POST", ["orders"]) => {
            if let Some(name) = body["template"].as_str() {
                match builders::template(name) {
                    Some(order) => answer(StatusCode::CREATED, &mock.inject_body(order.build())),
                    None => api_error(StatusCode::BAD_REQUEST, "unknown_template"),
                }
            } else if body["order"].is_object() {
                answer(
                    StatusCode::CREATED,
                    &mock.inject_body(body["order"].clone()),
                )
            } else if body["external"].is_object() {
                answer(
                    StatusCode::CREATED,
                    &mock.inject_external(body["external"].clone()),
                )
            } else {
                api_error(
                    StatusCode::BAD_REQUEST,
                    "template, order or external expected",
                )
            }
        }
        ("GET", ["orders", id]) => {
            let Some(order) = mock.inner().orders.get(*id).cloned() else {
                return api_error(StatusCode::NOT_FOUND, "not_found");
            };
            answer(
                StatusCode::OK,
                &json!({ "order": order, "patches": mock.patches(id), "statuses": mock.statuses(id) }),
            )
        }
        ("POST", ["orders", id]) => {
            if !mock.inner().orders.contains_key(*id) {
                return api_error(StatusCode::NOT_FOUND, "not_found");
            }
            if !body.is_object() {
                return api_error(StatusCode::BAD_REQUEST, "patch object expected");
            }
            answer(StatusCode::OK, &mock.update(id, &body))
        }
        ("GET", ["requests"]) => answer(StatusCode::OK, &json!(mock.inner().requests)),
        ("POST", ["inventory", "dashboard"]) => {
            if body["key"].as_str().is_none_or(str::is_empty) || !body["available"].is_boolean() {
                return api_error(StatusCode::BAD_REQUEST, "key and available expected");
            }
            mock.dashboard_sold_out(&body);
            answer(StatusCode::OK, &json!({}))
        }
        ("GET", ["catalog"]) => bodies(&mock.inner().catalogs),
        ("GET", ["inventory"]) => bodies(&mock.inner().inventory),
        ("POST", ["faults"]) => {
            let (Some(method), Some(path), Some(status)) = (
                body["method"].as_str(),
                body["path"].as_str(),
                body["status"].as_u64().and_then(|s| u16::try_from(s).ok()),
            ) else {
                return api_error(StatusCode::BAD_REQUEST, "method, path and status expected");
            };
            let times = body["times"].as_u64().and_then(|t| u32::try_from(t).ok());
            mock.fault(method, path, status, times);
            answer(StatusCode::OK, &json!({}))
        }
        ("DELETE", ["faults"]) => {
            mock.clear_faults();
            answer(StatusCode::OK, &json!({}))
        }
        _ => api_error(StatusCode::NOT_FOUND, "not_found"),
    }
}

fn bodies(all: &[Value]) -> Response {
    answer(
        StatusCode::OK,
        &json!({ "count": all.len(), "last": all.last(), "all": all }),
    )
}

/// The menu of the mock's seed catalog, applied once on a POS database
/// and left editable: its keys are what the template orders carry.
///
/// # Errors
/// When the catalog does not map or apply.
pub fn seed_menu_on(db: &mut rusqlite::Connection) -> Result<(), String> {
    let (catalog, issues) = pos_hubrise_mock::catalog_map::to_neutral(&builders::seed_catalog());
    if !issues.is_empty() {
        return Err(format!("seed catalog issues: {issues:?}"));
    }
    let outcome = pos_catalog::apply(db, "seed", &catalog).map_err(|e| e.to_string())?;
    if matches!(outcome, pos_catalog::ApplyOutcome::AwaitingAdoption) {
        pos_catalog::adopt_and_apply(db, "seed", &[]).map_err(|e| e.to_string())?;
    }
    pos_catalog::release(db, "seed").map_err(|e| e.to_string())?;
    Ok(())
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
