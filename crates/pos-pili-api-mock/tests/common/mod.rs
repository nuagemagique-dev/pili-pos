//! A stand-alone mock server and one call to it.
#![expect(clippy::unwrap_used, reason = "test: a failure is the test's failure")]
#![allow(dead_code, reason = "each test file uses its own part")]

use serde_json::Value;

pub(crate) async fn server(token: &str) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let token = token.to_string();
    tokio::spawn(async move { pos_pili_api_mock::serve(listener, &token).await });
    url
}

pub(crate) async fn call(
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
