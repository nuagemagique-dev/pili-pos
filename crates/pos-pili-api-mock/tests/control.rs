//! The stand-alone server: the bearer token and the control API.
#![expect(clippy::unwrap_used, reason = "test: a failure is the test's failure")]

use serde_json::{Value, json};

async fn server(token: &str) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let token = token.to_string();
    tokio::spawn(async move { pos_pili_api_mock::serve(listener, &token).await });
    url
}

async fn call(
    method: reqwest::Method,
    url: &str,
    token: Option<&str>,
    body: Option<Value>,
) -> (u16, Value) {
    let mut req = reqwest::Client::new().request(method, url);
    if let Some(token) = token {
        req = req.bearer_auth(token);
    }
    if let Some(body) = body {
        req = req.json(&body);
    }
    let res = req.send().await.unwrap();
    let status = res.status().as_u16();
    (status, res.json().await.unwrap_or(Value::Null))
}

#[tokio::test]
async fn the_token_is_checked() {
    let url = server("s3cret").await;
    let (status, _) = call(reqwest::Method::GET, &format!("{url}/orders"), None, None).await;
    assert_eq!(status, 401);
    let (status, _) = call(
        reqwest::Method::GET,
        &format!("{url}/orders"),
        Some("nope"),
        None,
    )
    .await;
    assert_eq!(status, 401);
    let (status, page) = call(
        reqwest::Method::GET,
        &format!("{url}/orders?after=0"),
        Some("s3cret"),
        None,
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(page["orders"], json!([]));
}

#[tokio::test]
async fn the_control_api_injects_and_reports() {
    let url = server("t").await;
    let get = reqwest::Method::GET;
    let (status, order) = call(
        reqwest::Method::POST,
        &format!("{url}/mock/orders"),
        None,
        Some(json!({ "template": "deliveroo_prepaid" })),
    )
    .await;
    assert_eq!(status, 201);
    let id = order["id"].as_str().unwrap().to_string();
    assert_eq!(order["source"], "deliveroo");

    let (_, page) = call(
        get.clone(),
        &format!("{url}/orders?after=0"),
        Some("t"),
        None,
    )
    .await;
    assert_eq!(page["orders"][0]["id"], json!(id));
    let patch = json!({ "status": "rejected", "reason": "too_busy", "idempotency_key": "k1" });
    let (status, _) = call(
        reqwest::Method::PATCH,
        &format!("{url}/orders/{id}"),
        Some("t"),
        Some(patch.clone()),
    )
    .await;
    assert_eq!(status, 200);
    let (_, seen) = call(get.clone(), &format!("{url}/mock/orders/{id}"), None, None).await;
    assert_eq!(seen["statuses"], json!(["rejected"]));
    assert_eq!(seen["patches"][0], patch);
    assert_eq!(seen["order"]["reject_reason"], "too_busy");

    let (status, _) = call(
        reqwest::Method::PUT,
        &format!("{url}/catalog"),
        Some("t"),
        Some(json!({ "products": [] })),
    )
    .await;
    assert_eq!(status, 202);
    let (_, catalog) = call(get.clone(), &format!("{url}/mock/catalog"), None, None).await;
    assert_eq!(catalog["count"], 1);
    assert_eq!(catalog["last"], json!({ "products": [] }));
    let (_, inventory) = call(get.clone(), &format!("{url}/mock/inventory"), None, None).await;
    assert_eq!(inventory["count"], 0);

    // Control calls are not logged; the contract calls are.
    let (_, log) = call(get, &format!("{url}/mock/requests"), None, None).await;
    let methods: Vec<&str> = log
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["method"].as_str().unwrap())
        .collect();
    assert_eq!(methods, ["GET", "PATCH", "PUT"]);
    assert_eq!(log[0]["status"], 200);

    let (status, _) = call(
        reqwest::Method::POST,
        &format!("{url}/mock/orders"),
        None,
        Some(json!({ "template": "nope" })),
    )
    .await;
    assert_eq!(status, 400);
}
