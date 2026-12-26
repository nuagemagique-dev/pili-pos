//! Every `/mock/*` route, the faults, the 404s and the contract checks
//! of pili-api's precisions (`docs/internal/design/EXTERNAL_ORDERS_API.md`).
#![expect(clippy::unwrap_used, reason = "test: a failure is the test's failure")]

use reqwest::Method;
use serde_json::{Value, json};

mod common;

use common::{call, server};

const TOKEN: &str = "t";

/// A server and its URL.
struct Mock {
    url: String,
}

impl Mock {
    async fn new() -> Self {
        Self {
            url: server(TOKEN).await,
        }
    }

    /// A control call (no token).
    async fn control(&self, method: Method, path: &str, body: Option<Value>) -> (u16, Value) {
        call(method, &format!("{}/mock{path}", self.url), None, body).await
    }

    /// A contract call (with the token).
    async fn api(&self, method: Method, path: &str, body: Option<Value>) -> (u16, Value) {
        call(method, &format!("{}{path}", self.url), Some(TOKEN), body).await
    }

    async fn inject(&self, template: &str) -> String {
        let (status, order) = self
            .control(
                Method::POST,
                "/orders",
                Some(json!({ "template": template })),
            )
            .await;
        assert_eq!(status, 201);
        order["id"].as_str().unwrap().to_string()
    }

    async fn patch(&self, id: &str, body: Value) -> (u16, Value) {
        self.api(Method::PATCH, &format!("/orders/{id}"), Some(body))
            .await
    }

    async fn page(&self, query: &str) -> Value {
        let (status, page) = self
            .api(Method::GET, &format!("/orders?{query}"), None)
            .await;
        assert_eq!(status, 200);
        page
    }

    async fn inventory(&self, item: Value) -> (u16, Value) {
        self.api(Method::PUT, "/inventory", Some(json!({ "items": [item] })))
            .await
    }
}

fn ids(page: &Value) -> Vec<&str> {
    page["orders"]
        .as_array()
        .unwrap()
        .iter()
        .map(|o| o["id"].as_str().unwrap())
        .collect()
}

fn in_minutes(minutes: i64) -> String {
    (chrono::Utc::now() + chrono::Duration::minutes(minutes)).to_rfc3339()
}

// ── The control API ─────────────────────────────────────────────

#[tokio::test]
async fn health_answers_ok() {
    let mock = Mock::new().await;
    assert_eq!(
        mock.control(Method::GET, "/health", None).await,
        (200, json!({ "ok": true }))
    );
}

#[tokio::test]
async fn orders_are_placed_from_a_template_a_hubrise_body_or_an_external_order() {
    let mock = Mock::new().await;
    let (status, from_template) = mock
        .control(
            Method::POST,
            "/orders",
            Some(json!({ "template": "webshop_cash_collection" })),
        )
        .await;
    assert_eq!(status, 201);
    assert_eq!(from_template["source"], "webshop");
    assert_eq!(
        (
            from_template["seq"].clone(),
            from_template["revision"].clone()
        ),
        (json!(1), json!(1))
    );

    let body = pos_hubrise_mock::builders::template("ubereats_prepaid")
        .unwrap()
        .build();
    let (status, from_body) = mock
        .control(Method::POST, "/orders", Some(json!({ "order": body })))
        .await;
    assert_eq!(status, 201);
    assert_eq!(from_body["source"], "uber_eats");
    assert_eq!(from_body["seq"], 2);

    let external = json!({ "id": "ord_own", "source": "other", "status": "new",
                           "service_type": "collection", "items": [], "total_cents": 0 });
    let (status, from_external) = mock
        .control(
            Method::POST,
            "/orders",
            Some(json!({ "external": external })),
        )
        .await;
    assert_eq!(status, 201);
    assert_eq!(from_external["id"], "ord_own");
    assert_eq!(from_external["seq"], 3);

    for bad in [
        json!({}),
        json!({ "template": "nope" }),
        json!({ "order": 3 }),
    ] {
        let (status, _) = mock.control(Method::POST, "/orders", Some(bad)).await;
        assert_eq!(status, 400);
    }
}

#[tokio::test]
async fn an_upstream_change_is_a_new_revision_back_in_the_feed() {
    let mock = Mock::new().await;
    let id = mock.inject("deliveroo_prepaid").await;
    let head = mock.page("after=0").await["next"].as_i64().unwrap();
    let (status, changed) = mock
        .control(
            Method::POST,
            &format!("/orders/{id}"),
            Some(json!({ "customer_notes": "no wasabi" })),
        )
        .await;
    assert_eq!(status, 200);
    assert_eq!(changed["revision"], 2);
    assert_eq!(changed["customer_notes"], "no wasabi");
    let page = mock.page(&format!("after={head}")).await;
    assert_eq!(ids(&page), [id.as_str()]);
    assert_eq!(page["orders"][0]["revision"], 2);

    let (status, _) = mock
        .control(Method::POST, &format!("/orders/{id}"), Some(json!([1])))
        .await;
    assert_eq!(status, 400);
}

#[tokio::test]
async fn an_order_is_reported_with_what_the_pos_sent() {
    let mock = Mock::new().await;
    let id = mock.inject("deliveroo_prepaid").await;
    let accepted = json!({ "status": "accepted", "idempotency_key": "k1" });
    assert_eq!(mock.patch(&id, accepted.clone()).await.0, 200);
    let (status, seen) = mock
        .control(Method::GET, &format!("/orders/{id}"), None)
        .await;
    assert_eq!(status, 200);
    assert_eq!(seen["order"]["status"], "accepted");
    assert_eq!(seen["patches"], json!([accepted]));
    assert_eq!(seen["statuses"], json!(["accepted"]));
}

#[tokio::test]
async fn requests_catalog_and_inventory_are_logged() {
    let mock = Mock::new().await;
    mock.page("after=0").await;
    let (status, version) = mock
        .api(
            Method::PUT,
            "/catalog",
            Some(json!({ "catalog": { "items": [] } })),
        )
        .await;
    assert_eq!(status, 202);
    assert!(version["catalog_version"].is_string());
    assert_eq!(version["mode"], "baseline");
    assert_eq!(
        mock.inventory(json!({ "key": "COCA-33", "available": false }))
            .await
            .0,
        200
    );

    let (_, log) = mock.control(Method::GET, "/requests", None).await;
    let seen: Vec<(String, String, u64)> = log
        .as_array()
        .unwrap()
        .iter()
        .map(|r| {
            (
                r["method"].as_str().unwrap().to_string(),
                r["path"].as_str().unwrap().to_string(),
                r["status"].as_u64().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        seen,
        [
            ("GET".into(), "/orders?after=0".into(), 200),
            ("PUT".into(), "/catalog".into(), 202),
            ("PUT".into(), "/inventory".into(), 200),
        ]
    );
    let (_, catalog) = mock.control(Method::GET, "/catalog", None).await;
    assert_eq!(catalog["count"], 1);
    assert_eq!(catalog["last"], json!({ "catalog": { "items": [] } }));
    let (_, inventory) = mock.control(Method::GET, "/inventory", None).await;
    assert_eq!(inventory["count"], 1);
    assert_eq!(inventory["last"]["items"][0]["key"], "COCA-33");
    assert_eq!(inventory["all"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn a_fault_with_times_one_answers_once_then_clears() {
    let mock = Mock::new().await;
    let (status, _) = mock
        .control(
            Method::POST,
            "/faults",
            Some(json!({ "method": "GET", "path": "/orders", "status": 503, "times": 1 })),
        )
        .await;
    assert_eq!(status, 200);
    let (status, body) = mock.api(Method::GET, "/orders?after=0", None).await;
    assert_eq!(status, 503);
    assert_eq!(body["message"], "injected fault");
    assert_eq!(mock.api(Method::GET, "/orders?after=0", None).await.0, 200);
    // The fault matches its method only.
    assert_eq!(
        mock.inventory(json!({ "key": "COCA-33", "available": true }))
            .await
            .0,
        200
    );
}

#[tokio::test]
async fn a_fault_without_times_stays_until_deleted() {
    let mock = Mock::new().await;
    mock.control(
        Method::POST,
        "/faults",
        Some(json!({ "method": "PUT", "path": "/catalog", "status": 413 })),
    )
    .await;
    for _ in 0..3 {
        assert_eq!(
            mock.api(Method::PUT, "/catalog", Some(json!({ "catalog": {} })))
                .await
                .0,
            413
        );
    }
    assert_eq!(mock.control(Method::DELETE, "/faults", None).await.0, 200);
    assert_eq!(
        mock.api(Method::PUT, "/catalog", Some(json!({ "catalog": {} })))
            .await
            .0,
        202
    );

    let (status, _) = mock
        .control(Method::POST, "/faults", Some(json!({ "method": "GET" })))
        .await;
    assert_eq!(status, 400);
}

#[tokio::test]
async fn unknown_routes_and_orders_are_404() {
    let mock = Mock::new().await;
    for (method, path) in [
        (Method::GET, "/nope"),
        (Method::POST, "/health"),
        (Method::GET, "/orders/ord_404"),
        (Method::POST, "/orders/ord_404"),
    ] {
        let (status, body) = mock.control(method, path, Some(json!({}))).await;
        assert_eq!(
            (status, body["error"].as_str()),
            (404, Some("not_found")),
            "{path}"
        );
    }
    for (method, path) in [
        (Method::GET, "/nope"),
        (Method::DELETE, "/orders"),
        (Method::PATCH, "/orders/ord_404"),
    ] {
        let (status, body) = mock
            .api(method, path, Some(json!({ "status": "accepted" })))
            .await;
        assert_eq!(
            (status, body["error"].as_str()),
            (404, Some("not_found")),
            "{path}"
        );
    }
}

// ── GET /orders ────────────────────────────────────────────────

#[tokio::test]
async fn after_zero_answers_every_open_order_in_one_page() {
    let mock = Mock::new().await;
    let mut open = Vec::new();
    for _ in 0..3 {
        open.push(mock.inject("deliveroo_prepaid").await);
    }
    let done = mock.inject("ubereats_prepaid").await;
    assert_eq!(
        mock.patch(&done, json!({ "status": "completed" })).await.0,
        200
    );
    let gone = mock.inject("ubereats_prepaid").await;
    mock.control(
        Method::POST,
        &format!("/orders/{gone}"),
        Some(json!({ "status": "cancelled" })),
    )
    .await;
    let rejected = mock.inject("ubereats_prepaid").await;
    mock.patch(
        &rejected,
        json!({ "status": "rejected", "reason": "closed" }),
    )
    .await;
    // The head: 6 orders placed, one changed upstream.
    let head = 7;

    for query in [
        "after=0&limit=2",
        "after=0",
        &format!("after={}&limit=1", head + 10),
    ] {
        let page = mock.page(query).await;
        assert_eq!(
            ids(&page),
            open.iter().map(String::as_str).collect::<Vec<_>>(),
            "{query}"
        );
        assert_eq!(page["next"], head, "{query}");
        assert_eq!(page["more"], false, "{query}");
    }
}

#[tokio::test]
async fn a_cursor_reads_the_changes_page_by_page() {
    let mock = Mock::new().await;
    let first = mock.inject("deliveroo_prepaid").await;
    let done = mock.inject("ubereats_prepaid").await;
    let third = mock.inject("deliveroo_prepaid").await;
    mock.patch(&done, json!({ "status": "rejected" })).await;
    let page = mock.page("after=1&limit=1").await;
    assert_eq!(
        (ids(&page), page["next"].clone(), page["more"].clone()),
        (vec![done.as_str()], json!(2), json!(true))
    );
    let page = mock.page("after=2&limit=1").await;
    assert_eq!(
        (ids(&page), page["next"].clone(), page["more"].clone()),
        (vec![third.as_str()], json!(3), json!(false))
    );
    // At the head: nothing new, the cursor stays.
    let page = mock.page("after=3").await;
    assert_eq!((ids(&page).len(), page["next"].clone()), (0, json!(3)));
    assert_ne!(first, third);
}

// ── PATCH /orders/{id} ─────────────────────────────────────────

#[tokio::test]
async fn a_patch_needs_a_status_or_a_confirmed_time() {
    let mock = Mock::new().await;
    let id = mock.inject("deliveroo_prepaid").await;
    for bad in [
        json!({}),
        json!({ "status": null, "confirmed_time": null, "idempotency_key": "k" }),
        json!({ "status": "new" }),
        json!({ "status": "delivery_failed" }),
        json!({ "status": 3 }),
        json!({ "confirmed_time": "tonight" }),
        json!({ "status": "rejected", "reason": "x".repeat(201) }),
        json!({ "status": "rejected", "reason": 7 }),
        json!({ "status": "accepted", "pos_order_id": 1, "idempotency_key": "a\u{0}b" }),
        json!("accepted"),
    ] {
        let (status, body) = mock.patch(&id, bad.clone()).await;
        assert_eq!(
            (status, body["error"].as_str()),
            (400, Some("invalid_request")),
            "{bad}"
        );
    }
    assert_eq!(
        mock.control(Method::GET, &format!("/orders/{id}"), None)
            .await
            .1["order"]["status"],
        "new"
    );

    let time = "2026-12-12T19:30:00+01:00";
    let (status, order) = mock.patch(&id, json!({ "confirmed_time": time })).await;
    assert_eq!(
        (status, order["confirmed_time"].as_str()),
        (200, Some(time))
    );
    assert_eq!(order["status"], "new");
    let (status, order) = mock
        .patch(
            &id,
            json!({ "status": "rejected", "reason": "é".repeat(200) }),
        )
        .await;
    assert_eq!((status, order["status"].as_str()), (200, Some("rejected")));
}

#[tokio::test]
async fn an_idempotency_key_is_done_once_and_never_reused() {
    let mock = Mock::new().await;
    let id = mock.inject("deliveroo_prepaid").await;
    let other = mock.inject("deliveroo_prepaid").await;
    let accepted =
        json!({ "status": "accepted", "pos_order_id": 1, "idempotency_key": "pili-pos-1" });
    let (status, first) = mock.patch(&id, accepted.clone()).await;
    assert_eq!(status, 200);
    let (status, again) = mock.patch(&id, accepted.clone()).await;
    assert_eq!((status, again), (200, first));

    let mut changed = accepted.clone();
    changed["status"] = json!("in_preparation");
    for (target, body) in [(&id, changed), (&other, accepted)] {
        let (status, answer) = mock.patch(target, body).await;
        assert_eq!(
            (status, answer["error"].as_str()),
            (422, Some("idempotency_conflict"))
        );
    }
    let (_, seen) = mock
        .control(Method::GET, &format!("/orders/{id}"), None)
        .await;
    assert_eq!(seen["order"]["status"], "accepted");
    let (_, seen) = mock
        .control(Method::GET, &format!("/orders/{other}"), None)
        .await;
    assert_eq!(seen["order"]["status"], "new");
}

#[tokio::test]
async fn a_final_status_refuses_another_one() {
    let mock = Mock::new().await;
    for (start, next) in [("completed", "accepted"), ("rejected", "completed")] {
        let id = mock.inject("deliveroo_prepaid").await;
        assert_eq!(mock.patch(&id, json!({ "status": start })).await.0, 200);
        let (status, body) = mock.patch(&id, json!({ "status": next })).await;
        assert_eq!(
            (status, body["error"].as_str()),
            (422, Some("invalid_transition"))
        );
        // The same final status again is done.
        assert_eq!(mock.patch(&id, json!({ "status": start })).await.0, 200);
    }
    let id = mock.inject("deliveroo_prepaid").await;
    mock.control(
        Method::POST,
        &format!("/orders/{id}"),
        Some(json!({ "status": "cancelled" })),
    )
    .await;
    let (status, body) = mock.patch(&id, json!({ "status": "accepted" })).await;
    assert_eq!((status, body["error"].as_str()), (409, Some("cancelled")));
}

#[tokio::test]
async fn in_delivery_is_for_a_delivery_only() {
    let mock = Mock::new().await;
    let collection = mock.inject("webshop_cash_collection").await;
    let (status, body) = mock
        .patch(&collection, json!({ "status": "in_delivery" }))
        .await;
    assert_eq!(
        (status, body["error"].as_str()),
        (422, Some("invalid_transition"))
    );
    let delivery = mock.inject("webshop_cash_delivery").await;
    let (status, body) = mock
        .patch(&delivery, json!({ "status": "in_delivery" }))
        .await;
    assert_eq!(
        (status, body["status"].as_str()),
        (200, Some("in_delivery"))
    );
}

#[tokio::test]
async fn a_repeated_reject_keeps_the_first_reason() {
    let mock = Mock::new().await;
    let id = mock.inject("deliveroo_prepaid").await;
    let reject = |reason: Value, key: &str| json!({ "status": "rejected", "reason": reason, "idempotency_key": key });
    assert_eq!(
        mock.patch(&id, reject(json!("too_busy"), "k1")).await.0,
        200
    );
    for (n, reason) in [json!("closed"), Value::Null].into_iter().enumerate() {
        let (status, order) = mock
            .patch(&id, reject(reason, &format!("k{}", n + 2)))
            .await;
        assert_eq!(
            (status, order["reject_reason"].as_str()),
            (200, Some("too_busy"))
        );
    }
    let (_, seen) = mock
        .control(Method::GET, &format!("/orders/{id}"), None)
        .await;
    assert_eq!(seen["order"]["reject_reason"], "too_busy");
    assert_eq!(
        seen["statuses"],
        json!(["rejected", "rejected", "rejected"])
    );
}

// ── PUT /inventory ─────────────────────────────────────────────

#[tokio::test]
async fn an_inventory_until_follows_the_contract() {
    let mock = Mock::new().await;
    for good in [
        json!({ "key": "COCA-33", "available": false, "until": in_minutes(600) }),
        json!({ "key": "COCA-33", "available": false, "until": in_minutes(-4) }),
        json!({ "key": "COCA-33", "available": false }),
        json!({ "key": "COCA-33", "available": false, "until": null }),
        json!({ "key": "COCA-33", "available": true }),
    ] {
        assert_eq!(mock.inventory(good.clone()).await.0, 200, "{good}");
    }
    for bad in [
        json!({ "key": "COCA-33", "available": true, "until": in_minutes(600) }),
        json!({ "key": "COCA-33", "available": false, "until": in_minutes(-6) }),
        json!({ "key": "COCA-33", "available": false, "until": "demain" }),
        json!({ "key": "COCA-33" }),
        json!({ "available": false }),
        json!({ "key": "CO\u{0}CA", "available": false }),
    ] {
        let (status, body) = mock.inventory(bad.clone()).await;
        assert_eq!(
            (status, body["error"].as_str()),
            (400, Some("invalid_request")),
            "{bad}"
        );
    }
    let (status, _) = mock.api(Method::PUT, "/inventory", Some(json!({}))).await;
    assert_eq!(status, 400);
    // Only the accepted bodies are kept.
    assert_eq!(
        mock.control(Method::GET, "/inventory", None).await.1["count"],
        5
    );
}

#[tokio::test]
async fn an_accepted_order_is_cancelled_where_its_source_allows() {
    let t = Mock::new().await;
    let id = t.inject("webshop_online").await;
    let cancel = json!({ "status": "cancelled", "reason": "too_busy" });
    // Not accepted yet: it is rejected, not cancelled.
    let (status, body) = t.patch(&id, cancel.clone()).await;
    assert_eq!(
        (status, body["error"].as_str()),
        (422, Some("invalid_transition"))
    );
    t.patch(&id, json!({ "status": "accepted" })).await;
    let (status, order) = t.patch(&id, cancel.clone()).await;
    assert_eq!((status, &order["status"]), (200, &json!("cancelled")));
    assert_eq!(order["cancel_reason"], "too_busy");
    // Sent again: nothing changes. Another time: too late.
    assert_eq!(t.patch(&id, cancel.clone()).await.0, 200);
    assert_eq!(t.patch(&id, json!({ "status": "completed" })).await.0, 409);

    let platform = t.inject("deliveroo_prepaid").await;
    t.patch(&platform, json!({ "status": "accepted" })).await;
    let (status, body) = t.patch(&platform, cancel).await;
    assert_eq!(
        (status, body["error"].as_str()),
        (422, Some("invalid_transition"))
    );
}
