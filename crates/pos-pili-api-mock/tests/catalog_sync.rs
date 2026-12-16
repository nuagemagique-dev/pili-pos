//! The catalog sync routes over HTTP, as pili-api built them: `GET
//! /catalog` (404 `no_catalog` first), `PUT /catalog` (`baseline`, then
//! `stored`), `POST` and `GET /catalog/changes`, and the control routes
//! that play the dashboard.

use std::fmt::Write as _;

use reqwest::Method;
use serde_json::{Value, json};
use sha2::Digest;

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
            "changed_at": later() })
}

/// One instant a minute ahead, the same for every call (a replay compares it).
fn later() -> &'static str {
    static AT: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    AT.get_or_init(|| (chrono::Utc::now() + chrono::Duration::seconds(60)).to_rfc3339())
}

fn put_body(export_id: &str) -> Value {
    json!({ "export_id": export_id, "exported_at": chrono::Utc::now().to_rfc3339(),
            "pos_sw_version": "pili-pos/1.0.0", "catalog": catalog() })
}

#[tokio::test]
async fn no_catalog_then_a_baseline_whose_changes_the_feed_replays() {
    let url = server(TOKEN).await;
    let (status, body) = api(&url, Method::GET, "/catalog", None).await;
    assert_eq!((status, body["error"].as_str()), (404, Some("no_catalog")));

    let (status, body) = api(&url, Method::PUT, "/catalog", Some(put_body("e-1"))).await;
    assert_eq!(status, 202);
    assert_eq!(body["mode"], "baseline");
    assert_eq!(body["export_id"], "e-1");
    assert_eq!(body["baseline_export_id"], "e-1");
    assert_eq!(body["changes_version"], 0, "the head before the first sync");
    assert_eq!(body["catalog_sha256"].as_str().map(str::len), Some(64));
    assert!(body["applied"].is_null() && body["superseded"].is_null());
    assert_eq!(
        (body["created"].as_i64(), body["linked"].as_i64()),
        (Some(2), Some(0))
    );

    // The first sync's own changes: one `_create` per entity, parents first.
    let (_, feed) = api(&url, Method::GET, "/catalog/changes?after=0", None).await;
    let changes = feed["changes"].as_array().unwrap();
    assert_eq!(changes.len(), 2);
    assert_eq!(
        (changes[0]["entity"].as_str(), changes[0]["field"].as_str()),
        (Some("category"), Some("_create"))
    );
    assert_eq!(changes[1]["key"], "pos-i10");
    assert_eq!(changes[1]["value"]["groups"], json!([]));
    assert_eq!(changes[1]["origin"], "pos");

    // GET /catalog names the export of the first sync.
    let (_, snap) = api(&url, Method::GET, "/catalog", None).await;
    assert_eq!(snap["baseline_export_id"], "e-1");
    assert_eq!(snap["changes_version"], 2);
    assert_eq!(snap["catalog"]["items"][0]["active"], true);
    assert!(snap["clocks"]["item:pos-i10:price_cents"].is_string());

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
    assert_eq!(results[0]["version"], 3);
    assert!(
        results[0]["changed_at"].is_string(),
        "the effective instant"
    );
    assert_eq!(results[1]["outcome"], "invalid");
    assert_eq!(results[1]["current"]["value"], "B");
    assert!(results[1]["current"]["changed_at"].is_string());

    // The same change again answers its stored result; other content under
    // the same id is invalid.
    let (_, again) = api(
        &url,
        Method::POST,
        "/catalog/changes",
        Some(json!({ "changes": [change("c1", "price_cents", &json!(700))] })),
    )
    .await;
    assert_eq!(again["results"][0]["version"], 3);
    let (_, other) = api(
        &url,
        Method::POST,
        "/catalog/changes",
        Some(json!({ "changes": [change("c1", "price_cents", &json!(800))] })),
    )
    .await;
    assert_eq!(other["results"][0]["outcome"], "invalid");

    // The dashboard edits a name; the feed holds both, in version order.
    let (_, dash) = control(
        &url,
        Method::POST,
        "/catalog/changes",
        Some(json!({ "change": { "entity": "item", "key": "pos-i10",
                                 "field": "names.fr", "value": "Maki saumon" } })),
    )
    .await;
    assert_eq!(dash["results"][0]["version"], 4);
    let (_, feed) = api(&url, Method::GET, "/catalog/changes?after=2&limit=1", None).await;
    assert_eq!(feed["changes"].as_array().unwrap().len(), 1);
    assert_eq!(
        (feed["next"].as_i64(), feed["more"].as_bool()),
        (Some(3), Some(true))
    );
    let (_, feed) = api(&url, Method::GET, "/catalog/changes?after=3", None).await;
    assert_eq!(feed["changes"][0]["origin"], "dashboard");
    assert_eq!(feed["more"], false);
    assert!(feed["changes"][0]["origin_changed_at"].is_string());

    let (status, body) = api(&url, Method::GET, "/catalog", None).await;
    assert_eq!(status, 200);
    assert_eq!(body["changes_version"], 4);
    assert_eq!(body["catalog"]["items"][0]["price_cents"], 700);
    assert_eq!(body["catalog"]["items"][0]["names"]["fr"], "Maki saumon");

    // Beyond the head: reset.
    let (_, feed) = api(&url, Method::GET, "/catalog/changes?after=99", None).await;
    assert_eq!(
        (feed["reset"].as_bool(), feed["next"].as_i64()),
        (Some(true), Some(4))
    );
}

#[tokio::test]
async fn an_export_after_the_first_sync_is_only_stored() {
    let url = server(TOKEN).await;
    api(&url, Method::PUT, "/catalog", Some(put_body("e-1"))).await;
    let mut later = put_body("e-2");
    later["catalog"]["items"][0]["price_cents"] = json!(500);
    let (status, body) = api(&url, Method::PUT, "/catalog", Some(later)).await;
    assert_eq!(status, 202);
    assert_eq!(body["mode"], "stored");
    assert_eq!(body["export_id"], "e-2");
    assert_eq!(body["baseline_export_id"], "e-1");
    let (_, now) = api(&url, Method::GET, "/catalog", None).await;
    assert_eq!(
        now["catalog"]["items"][0]["price_cents"], 650,
        "never merged"
    );
}

#[tokio::test]
async fn creates_take_no_children_and_an_existing_key_is_superseded() {
    let url = server(TOKEN).await;
    api(&url, Method::PUT, "/catalog", Some(put_body("e-1"))).await;
    let create = |id: &str, entity: &str, key: &str, value: Value| {
        json!({ "change_id": id, "author": "M", "entity": entity, "key": key,
                "field": "_create", "value": value,
                "changed_at": chrono::Utc::now().to_rfc3339() })
    };
    let item = json!({ "key": "pos-i11", "category_key": "pos-c1", "names": { "fr": "Temaki" },
                       "price_cents": 500, "vat_eat_in": "B", "vat_takeaway": "C",
                       "groups": [{ "key": "pos-g1", "names": { "fr": "Sauce" } }] });
    let (_, r) = api(
        &url,
        Method::POST,
        "/catalog/changes",
        Some(json!({ "changes": [create("k1", "item", "pos-i11", item)] })),
    )
    .await;
    assert_eq!(r["results"][0]["outcome"], "invalid");
    assert!(
        r["results"][0]["message"]
            .as_str()
            .unwrap()
            .contains("without its groups")
    );
    let (_, r) = api(
        &url,
        Method::POST,
        "/catalog/changes",
        Some(json!({ "changes": [create("k2", "item", "pos-i10",
            json!({ "key": "pos-i10", "category_key": "pos-c1", "names": { "fr": "Maki" },
                    "price_cents": 1, "vat_eat_in": "B", "vat_takeaway": "C" }))] })),
    )
    .await;
    assert_eq!(r["results"][0]["outcome"], "superseded");
    assert_eq!(r["results"][0]["current"]["value"]["price_cents"], 650);
    assert_eq!(r["results"][0]["current"]["value"]["available"], true);
    assert!(r["results"][0]["superseded_by"].is_string());
    let (_, r) = api(
        &url,
        Method::POST,
        "/catalog/changes",
        Some(json!({ "changes": [create("k3", "group", "pos-g9",
            json!({ "key": "pos-g9", "item_key": "pos-i99", "names": { "fr": "Sauce" } }))] })),
    )
    .await;
    assert_eq!(r["results"][0]["outcome"], "invalid", "an unknown parent");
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
    for bad in [
        json!({}),
        json!({ "changes": [] }),
        json!({ "changes": [{ "change_id": "x", "entity": "item" }] }),
    ] {
        let (status, body) = api(&url, Method::POST, "/catalog/changes", Some(bad)).await;
        assert_eq!(
            (status, body["error"].as_str()),
            (400, Some("invalid_request"))
        );
    }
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
    assert_eq!(unknown["results"][0]["message"], "unknown item \"pos-i99\"");
}

#[tokio::test]
async fn catalog_sha256_is_of_the_bytes_received() {
    let url = server(TOKEN).await;
    // The catalog member written with odd spacing: its own bytes are hashed.
    let raw = r#"{"export_id":"e-1","exported_at":"2026-12-12T18:00:00Z","pos_sw_version":"x","catalog":{ "categories": [], "items": [] }}"#;
    let client = reqwest::Client::new();
    let body: Value = client
        .put(format!("{url}/catalog"))
        .bearer_auth(TOKEN)
        .header("content-type", "application/json")
        .body(raw)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let want: String = sha2::Sha256::digest(br#"{ "categories": [], "items": [] }"#)
        .iter()
        .fold(String::new(), |mut hex, b| {
            let _ = write!(hex, "{b:02x}");
            hex
        });
    assert_eq!(body["catalog_sha256"], json!(want));
    assert_ne!(
        body["catalog_version"], body["catalog_sha256"],
        "the content hash is another one"
    );
}

/// Step 6b on the wire: a stored `PUT` is a publish request unless it says `"publish": false`;
/// `POST /catalog/publish` answers 202 with its state and reads it again with the same
/// `request_id`; `GET /inventory` gives each key's effective state with its origin.
#[tokio::test]
async fn publishes_and_the_inventory_state() {
    let url = server(TOKEN).await;
    let (status, body) = api(
        &url,
        Method::POST,
        "/catalog/publish",
        Some(json!({ "request_id": "r1" })),
    )
    .await;
    assert_eq!((status, body["error"].as_str()), (404, Some("no_catalog")));
    let (status, baseline) = api(&url, Method::PUT, "/catalog", Some(put_body("e1"))).await;
    assert_eq!((status, baseline["mode"].as_str()), (202, Some("baseline")));
    assert_eq!(baseline["pending_keys"], json!([]));
    let mut quiet = put_body("e2");
    quiet["publish"] = json!(false);
    api(&url, Method::PUT, "/catalog", Some(quiet)).await;
    let (_, list) = control(&url, Method::GET, "/catalog/publishes", None).await;
    assert_eq!(
        list["publishes"],
        json!([]),
        "baseline and publish:false never publish"
    );
    api(&url, Method::PUT, "/catalog", Some(put_body("e3"))).await;
    let (_, list) = control(&url, Method::GET, "/catalog/publishes", None).await;
    assert_eq!(list["publishes"].as_array().unwrap().len(), 1);

    let ask = Some(json!({ "request_id": "r1" }));
    let (status, first) = api(&url, Method::POST, "/catalog/publish", ask.clone()).await;
    assert_eq!((status, first["state"].as_str()), (202, Some("queued")));
    assert_eq!(first["request_id"], "r1");
    let (_, again) = api(&url, Method::POST, "/catalog/publish", ask).await;
    assert_eq!(again["state"], "published");
    assert_eq!(again["publish_id"], first["publish_id"]);
    assert!(again["published_at"].is_string());

    let (status, _) = api(
        &url,
        Method::PUT,
        "/inventory",
        Some(json!({ "items": [{ "key": "pos-i10", "available": false }] })),
    )
    .await;
    assert_eq!(status, 200);
    control(
        &url,
        Method::POST,
        "/inventory/dashboard",
        Some(json!({ "key": "pos-i11", "available": false,
                     "until": "2000-01-01T00:00:00Z" })),
    )
    .await;
    let (_, inventory) = api(&url, Method::GET, "/inventory", None).await;
    let items = inventory["items"].as_array().unwrap();
    assert_eq!(items[0]["key"], "pos-i10");
    assert_eq!(
        (items[0]["available"].as_bool(), items[0]["origin"].as_str()),
        (Some(false), Some("pos"))
    );
    assert_eq!(items[1]["origin"], "dashboard");
    assert_eq!(items[1]["available"], true, "its until passed");
    assert!(items[1].get("until").is_none());
    assert!(inventory["server_time"].is_string());
    assert_eq!(inventory["options"], json!([]));
}
