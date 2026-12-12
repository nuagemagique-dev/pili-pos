//! The v1.1 catalog routes over HTTP: `GET /catalog` (404 `no_catalog`
//! first), `PUT /catalog` with `changes_version`, `POST` and `GET
//! /catalog/changes`, and the control routes that play the dashboard.

use reqwest::Method;
use serde_json::{Value, json};

mod common;

use common::{call, server};

const TOKEN: &str = "t";

async fn api(url: &str, method: Method, path: &str, body: Option<Value>) -> (u16, Value) {
    call(method, &format!("{url}{path}"), Some(TOKEN), body).await
}

async fn control(url: &str, method: Method, path: &str, body: Option<Value>) -> (u16, Value) {
    call(method, &format!("{url}/mock{path}"), None, body).await
}

fn catalog() -> Value {
    json!({
        "categories": [{ "key": "pos-c1", "names": { "fr": "Sushi" }, "visible": true }],
        "items": [{
            "key": "pos-i10", "category_key": "pos-c1", "kind": "product",
            "names": { "fr": "Maki" }, "price_cents": 650, "vat_eat_in": "B",
            "vat_takeaway": "C", "open_price": false, "kitchen": true, "on_pos": true,
            "available": true, "groups": []
        }]
    })
}

fn change(id: &str, field: &str, value: &Value) -> Value {
    json!({ "change_id": id, "origin": "pos", "author": "Marie", "entity": "item",
            "key": "pos-i10", "field": field, "value": value,
            "changed_at": chrono::Utc::now().to_rfc3339() })
}

#[tokio::test]
async fn no_catalog_then_a_baseline_then_changes_in_the_feed() {
    let url = server(TOKEN).await;
    let (status, body) = api(&url, Method::GET, "/catalog", None).await;
    assert_eq!((status, body["error"].as_str()), (404, Some("no_catalog")));

    let put = json!({ "exported_at": chrono::Utc::now().to_rfc3339(),
                      "pos_sw_version": "pili-pos/1.0.0", "catalog": catalog() });
    let (status, body) = api(&url, Method::PUT, "/catalog", Some(put)).await;
    assert_eq!(status, 202);
    assert_eq!(body["changes_version"], 0);
    assert!(
        body["applied"].is_null(),
        "the first catalog is the baseline"
    );

    let (status, body) = api(
        &url,
        Method::POST,
        "/catalog/changes",
        Some(
            json!({ "changes": [change("c1", "price_cents", &json!(700)),
                                 change("c2", "vat_eat_in", &json!("Q"))] }),
        ),
    )
    .await;
    assert_eq!(status, 200);
    let results = body["results"].as_array().unwrap();
    assert_eq!(results[0]["outcome"], "applied");
    assert_eq!(results[0]["version"], 1);
    assert_eq!(results[1]["outcome"], "invalid");
    assert!(results[1]["message"].is_string());

    // The same change again is done once.
    let (_, again) = api(
        &url,
        Method::POST,
        "/catalog/changes",
        Some(json!({ "changes": [change("c1", "price_cents", &json!(700))] })),
    )
    .await;
    assert_eq!(again["results"][0]["version"], 1);

    // The dashboard edits a name; the feed holds both, in version order.
    let (_, dash) = control(
        &url,
        Method::POST,
        "/catalog/changes",
        Some(json!({ "change": { "entity": "item", "key": "pos-i10",
                                 "field": "names.fr", "value": "Maki saumon" } })),
    )
    .await;
    assert_eq!(dash["results"][0]["version"], 2);
    let (_, feed) = api(&url, Method::GET, "/catalog/changes?after=0&limit=1", None).await;
    assert_eq!(feed["changes"].as_array().unwrap().len(), 1);
    assert_eq!(
        (feed["next"].as_i64(), feed["more"].as_bool()),
        (Some(1), Some(true))
    );
    let (_, feed) = api(&url, Method::GET, "/catalog/changes?after=1", None).await;
    assert_eq!(feed["changes"][0]["origin"], "dashboard");
    assert_eq!(feed["more"], false);
    assert!(feed["changes"][0]["origin_changed_at"].is_string());

    // GET /catalog now answers the catalog with both edits.
    let (status, body) = api(&url, Method::GET, "/catalog", None).await;
    assert_eq!(status, 200);
    assert_eq!(body["changes_version"], 2);
    assert_eq!(body["catalog"]["items"][0]["price_cents"], 700);
    assert_eq!(body["catalog"]["items"][0]["names"]["fr"], "Maki saumon");

    let (_, stored) = control(&url, Method::GET, "/catalog/changes", None).await;
    assert_eq!(stored["head"], 2);
    assert_eq!(stored["received"].as_array().unwrap().len(), 3);
}

#[tokio::test]
async fn an_export_onto_a_catalog_becomes_changes_that_lose_to_newer_edits() {
    let url = server(TOKEN).await;
    let (status, _) = control(&url, Method::PUT, "/catalog", Some(catalog())).await;
    assert_eq!(status, 200);
    let (status, _) = api(&url, Method::GET, "/catalog", None).await;
    assert_eq!(status, 200, "pili-api already has a catalog");

    // The dashboard changed the price now; an export stamped an hour ago
    // changes the price and the name.
    control(
        &url,
        Method::POST,
        "/catalog/changes",
        Some(json!({ "change": { "entity": "item", "key": "pos-i10",
                                 "field": "price_cents", "value": 900 } })),
    )
    .await;
    let mut old = catalog();
    old["items"][0]["price_cents"] = json!(500);
    old["items"][0]["names"]["fr"] = json!("Maki 8");
    let exported_at = (chrono::Utc::now() - chrono::Duration::hours(1)).to_rfc3339();
    let (_, body) = api(
        &url,
        Method::PUT,
        "/catalog",
        Some(json!({ "exported_at": exported_at, "pos_sw_version": "x", "catalog": old })),
    )
    .await;
    assert_eq!(
        (body["applied"].as_i64(), body["superseded"].as_i64()),
        (Some(1), Some(1))
    );
    let (_, now) = api(&url, Method::GET, "/catalog", None).await;
    assert_eq!(
        now["catalog"]["items"][0]["price_cents"], 900,
        "the newer edit stays"
    );
    assert_eq!(now["catalog"]["items"][0]["names"]["fr"], "Maki 8");
}

#[tokio::test]
async fn too_many_changes_and_a_bad_body_are_refused() {
    let url = server(TOKEN).await;
    let many: Vec<Value> = (0..201)
        .map(|n| change(&format!("c{n}"), "price_cents", &json!(n)))
        .collect();
    let (status, body) = api(
        &url,
        Method::POST,
        "/catalog/changes",
        Some(json!({ "changes": many })),
    )
    .await;
    assert_eq!(
        (status, body["error"].as_str()),
        (413, Some("too_many_changes"))
    );
    let (status, body) = api(&url, Method::POST, "/catalog/changes", Some(json!({}))).await;
    assert_eq!(
        (status, body["error"].as_str()),
        (400, Some("invalid_request"))
    );
    let (status, _) = call(Method::GET, &format!("{url}/catalog/changes"), None, None).await;
    assert_eq!(status, 401);
}

#[tokio::test]
async fn a_dashboard_change_after_an_invalid_one_gets_a_new_id() {
    let url = server(TOKEN).await;
    control(&url, Method::PUT, "/catalog", Some(catalog())).await;
    let dash = |field: &str, value: Value| json!({ "change": { "entity": "item", "key": "pos-i10", "field": field, "value": value } });
    let (_, bad) = control(
        &url,
        Method::POST,
        "/catalog/changes",
        Some(dash("vat_eat_in", json!("Q"))),
    )
    .await;
    assert_eq!(bad["results"][0]["outcome"], "invalid");
    let (_, good) = control(
        &url,
        Method::POST,
        "/catalog/changes",
        Some(dash("price_cents", json!(990))),
    )
    .await;
    assert_eq!(good["results"][0]["outcome"], "applied", "{good}");
    assert_ne!(
        good["results"][0]["change_id"],
        bad["results"][0]["change_id"]
    );
    // A change of a key pili-api does not know is invalid.
    let (_, unknown) = api(
        &url,
        Method::POST,
        "/catalog/changes",
        Some(
            json!({ "changes": [{ "change_id": "x1", "origin": "pos", "author": "M",
            "entity": "item", "key": "pos-i99", "field": "price_cents", "value": 1,
            "changed_at": chrono::Utc::now().to_rfc3339() }] }),
        ),
    )
    .await;
    assert_eq!(unknown["results"][0]["outcome"], "invalid");
}

#[tokio::test]
async fn catalog_version_is_the_content_hash() {
    let url = server(TOKEN).await;
    let put = json!({ "exported_at": chrono::Utc::now().to_rfc3339(),
                      "pos_sw_version": "pili-pos/1.0.0", "catalog": catalog() });
    let (_, body) = api(&url, Method::PUT, "/catalog", Some(put)).await;
    let ours: pos_catalog::Catalog = serde_json::from_value(catalog()).unwrap();
    assert_eq!(body["catalog_version"], json!(pos_catalog::hash(&ours)));
    let (_, now) = api(&url, Method::GET, "/catalog", None).await;
    assert_eq!(now["catalog_version"], body["catalog_version"]);
}
