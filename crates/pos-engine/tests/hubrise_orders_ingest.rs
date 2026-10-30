//! Online orders from the mock reach the board resolved against the
//! menu, acknowledged, and never among the POS's tables and takeaways.
//! Nothing is signed at this stage.

#![cfg(feature = "hubrise")]

use pos_engine_testkit as common;

use common::TestApp;
use common::hubrise::{POS_TOKEN, connected_app, poller};
use pos_core::order::OrderType;
use pos_engine::commands::hubrise as cmd;
use pos_engine::commands::order::{CreateOrderInput, do_create_order, do_list_open_orders};
use pos_engine::commands::tables::do_list_open_takeaways;
use pos_hubrise::poller::{poll_once, start};
use pos_hubrise_mock::builders::{FOOD, OrderBuilder, seed_catalog_builder, template};

async fn started() -> (TestApp, tempfile::TempDir, common::hubrise::HubriseMock) {
    let (app, dir, mock) = connected_app().await;
    start(&poller(&app)).await.unwrap();
    (app, dir, mock)
}

fn board(app: &TestApp) -> Vec<cmd::WebshopOrderSummary> {
    cmd::do_list_webshop_orders(&app.state).unwrap()
}

fn fiscal_events(app: &TestApp) -> i64 {
    app.state
        .db
        .lock()
        .unwrap()
        .query_row("SELECT COUNT(*) FROM fiscal_events", [], |r| r.get(0))
        .unwrap()
}

#[tokio::test]
async fn every_template_reaches_the_board_resolved_and_unsigned() {
    let (app, _db, mock) = started().await;
    for name in pos_hubrise_mock::builders::TEMPLATES {
        mock.inject(name);
    }
    poll_once(&poller(&app)).await.unwrap();

    let orders = board(&app);
    assert_eq!(orders.len(), pos_hubrise_mock::builders::TEMPLATES.len());
    let by_source = |source: &str, service: &str| {
        orders
            .iter()
            .find(|o| o.source == source && o.service_type.as_deref() == Some(service))
            .and_then(|o| o.webshop.clone())
            .unwrap_or_else(|| panic!("{source} {service}"))
    };

    let deliveroo = by_source("Deliveroo", "delivery");
    assert_eq!(deliveroo.resolution, "ok", "{:?}", deliveroo.attention);
    assert_eq!(deliveroo.payment_mode.as_deref(), Some("prepaid"));
    assert_eq!(deliveroo.payment_type.as_deref(), Some("APP"));
    assert_eq!(deliveroo.fiscal_state, "pending");

    let cash = by_source("Website", "delivery");
    assert_eq!(cash.resolution, "ok", "{:?}", cash.attention);
    assert_eq!(cash.payment_mode.as_deref(), Some("unpaid"));
    assert_eq!(cash.payment_type, None);

    let qr = by_source("Table QR", "eat_in");
    assert_eq!(qr.resolution, "needs_review");

    assert_eq!(fiscal_events(&app), 0, "nothing is signed on ingest");
}

#[tokio::test]
async fn online_orders_stay_out_of_tables_and_takeaways() {
    let (app, _db, mock) = started().await;
    mock.inject("webshop_cash_collection");
    mock.inject("eat_in");
    poll_once(&poller(&app)).await.unwrap();
    // A POS takeaway, to show the lists still work.
    app.login_as("12345678958", pos_core::user::UserRole::Admin);
    let local = do_create_order(
        &app.state,
        CreateOrderInput {
            order_type: OrderType::Takeaway,
            table_number: None,
            user_insz: "12345678958".into(),
        },
    )
    .unwrap();

    let open: Vec<i64> = do_list_open_orders(&app.state)
        .unwrap()
        .into_iter()
        .map(|o| o.id)
        .collect();
    assert_eq!(open, vec![local.id]);
    assert!(do_list_open_takeaways(&app.state).unwrap().is_empty());
    assert_eq!(board(&app).len(), 2);
}

#[tokio::test]
async fn a_new_order_is_acknowledged_once() {
    let (app, _db, mock) = started().await;
    let order = mock.inject("ubereats_prepaid");
    let id = order["id"].as_str().unwrap().to_owned();
    let ctx = poller(&app);
    poll_once(&ctx).await.unwrap();
    common::hubrise::drain_outbox(&app).await;
    assert_eq!(mock.order(&id)["status"], "received");
}

#[tokio::test]
async fn a_platform_cancelling_before_acceptance_voids_it() {
    let (app, _db, mock) = started().await;
    let order = mock.inject("deliveroo_prepaid");
    let id = order["id"].as_str().unwrap().to_owned();
    let ctx = poller(&app);
    poll_once(&ctx).await.unwrap();
    mock.update(&id, serde_json::json!({ "status": "cancelled" }));
    poll_once(&ctx).await.unwrap();

    let entry = board(&app)
        .into_iter()
        .find(|o| o.hubrise_order_id.as_deref() == Some(id.as_str()))
        .unwrap();
    assert_eq!(entry.status, "voided");
    assert_eq!(entry.webshop.unwrap().fiscal_state, "voided");
    assert_eq!(fiscal_events(&app), 0);
}

#[tokio::test]
async fn an_order_ahead_of_the_catalog_triggers_a_catalog_refresh() {
    let (app, _db, mock) = started().await;
    {
        // The catalog gains a product without an event to the POS.
        let mut inner = mock.state.inner.lock().unwrap();
        let catalog_id = inner.default_catalog_id.clone();
        let data = seed_catalog_builder()
            .product(
                "GYOZA",
                "MAKI",
                "Gyoza",
                FOOD,
                &[("GYOZA-6", None, 550, &[])],
            )
            .build();
        inner.replace_catalog(POS_TOKEN, &catalog_id, None, data);
    }
    // The last sync is older than the one-minute debounce.
    app.state
        .db
        .lock()
        .unwrap()
        .execute(
            "UPDATE hubrise_connection SET last_catalog_sync_at = datetime('now', '-2 minutes')",
            [],
        )
        .unwrap();
    mock.inject_body(
        OrderBuilder::new("Deliveroo", "delivery")
            .item("GYOZA-6", "Gyoza", 550, 1)
            .paid_by("DELIVEROO", "Deliveroo")
            .build(),
    );
    poll_once(&poller(&app)).await.unwrap();

    let state = board(&app)[0].webshop.clone().unwrap();
    assert_eq!(state.resolution, "ok", "{:?}", state.attention);
    assert_eq!(state.lines[0].name, "Gyoza");
}

#[tokio::test]
async fn the_catalog_refresh_waits_a_minute_between_tries() {
    let (app, _db, mock) = started().await;
    mock.inject_body(
        OrderBuilder::new("Deliveroo", "delivery")
            .item("NOPE-1", "Inconnu", 100, 1)
            .paid_by("DELIVEROO", "Deliveroo")
            .build(),
    );
    let reads = mock.requests("GET", "/v1/catalogs/").len();
    poll_once(&poller(&app)).await.unwrap();
    poll_once(&poller(&app)).await.unwrap();
    assert_eq!(
        mock.requests("GET", "/v1/catalogs/").len(),
        reads,
        "synced at start less than a minute ago"
    );
    let state = board(&app)[0].webshop.clone().unwrap();
    assert_eq!(state.resolution, "needs_review");
}

#[tokio::test]
async fn mapping_a_channel_releases_its_orders() {
    let (app, _db, mock) = started().await;
    mock.inject("eat_in");
    poll_once(&poller(&app)).await.unwrap();
    let fixed = cmd::do_set_channel(
        &app.state,
        &pos_hubrise::webshop::Channel {
            channel: "Table QR".into(),
            kind: "platform".into(),
            payment_type: "APP".into(),
            charge_policy: "include".into(),
        },
    )
    .unwrap();
    assert_eq!(fixed, 1);
    let state = board(&app)[0].webshop.clone().unwrap();
    assert_eq!(
        (state.resolution.as_str(), state.payment_type.as_deref()),
        ("ok", Some("APP"))
    );
    assert!(
        cmd::do_list_channels(&app.state)
            .unwrap()
            .iter()
            .any(|c| c.channel == "table qr")
    );
}

#[tokio::test]
async fn channel_settings_need_an_admin_and_valid_values() {
    let (app, _db, _mock) = started().await;
    let mut bad = pos_hubrise::webshop::Channel {
        channel: "X".into(),
        kind: "shop".into(),
        payment_type: "APP".into(),
        charge_policy: "include".into(),
    };
    assert_eq!(
        cmd::do_set_channel(&app.state, &bad).unwrap_err(),
        pos_engine::commands::errors::hubrise::CHANNEL_INVALID
    );
    bad.kind = "platform".into();
    app.login_as("12345678958", pos_core::user::UserRole::Cashier);
    assert!(cmd::do_set_channel(&app.state, &bad).is_err());
    assert!(cmd::do_list_channels(&app.state).is_err());
}

#[tokio::test]
async fn the_board_keeps_the_order_details() {
    let (app, _db, mock) = started().await;
    mock.inject_body(template("webshop_cash_delivery").unwrap().build());
    poll_once(&poller(&app)).await.unwrap();
    let order = &board(&app)[0];
    assert_eq!(order.customer_city.as_deref(), Some("Liège"));
    let state = order.webshop.clone().unwrap();
    assert_eq!(state.lines.len(), 3, "two products and the delivery charge");
    assert_eq!(order.total_cents, 1600);
}

/// The board row of `body` once fetched.
async fn on_board(
    body: serde_json::Value,
) -> (cmd::WebshopOrderSummary, TestApp, tempfile::TempDir) {
    let (app, db, mock) = started().await;
    mock.inject_body(body);
    poll_once(&poller(&app)).await.unwrap();
    let order = board(&app).remove(0);
    (order, app, db)
}

#[tokio::test]
async fn ref_codes_sent_as_names_show_the_menu_names() {
    // Deliveroo puts the ref code where the name should be.
    let (order, _app, _db) = on_board(
        OrderBuilder::new("Deliveroo", "delivery")
            .item("MAKI-SAUMON-12", "MAKI-SAUMON-12", 1000, 1)
            .option("Sauce", "SAUCE-SUCREE", "SAUCE-SUCREE", 50)
            .paid_by("DELIVEROO", "Deliveroo")
            .build(),
    )
    .await;
    let item = &order.items[0];
    assert!(item.product_name.starts_with("Maki saumon"), "{item:?}");
    assert_eq!(item.options, vec!["Soja sucrée"]);
    let state = order.webshop.unwrap();
    assert_eq!(state.resolution, "ok", "{:?}", state.attention);
    assert!(
        state.lines[0].name.contains("Soja sucrée"),
        "the fiscal line reads {}",
        state.lines[0].name
    );
}

#[tokio::test]
async fn a_name_that_is_not_the_ref_is_left_alone() {
    let (order, _app, _db) = on_board(
        OrderBuilder::new("Uber Eats", "delivery")
            .item("MISO-1", "Miso de la maison", 350, 1)
            .paid_by("UBER_EATS", "Uber Eats")
            .build(),
    )
    .await;
    assert_eq!(order.items[0].product_name, "Miso de la maison");
}

#[tokio::test]
async fn the_time_the_platform_asked_for_stands_until_the_restaurant_answers() {
    let order = |fields: &[(&str, &str)]| {
        let mut b = OrderBuilder::new("Uber Eats", "delivery")
            .item("MISO-1", "Soupe miso", 350, 1)
            .paid_by("UBER_EATS", "Uber Eats");
        for (key, value) in fields {
            b = b.field(key, *value);
        }
        b.build()
    };
    let (expected, _app, _db) =
        on_board(order(&[("expected_time", "2026-10-30T19:00:00+01:00")])).await;
    assert_eq!(
        expected.confirmed_time.as_deref(),
        Some("2026-10-30T19:00:00+01:00")
    );
    let (both, _app, _db) = on_board(order(&[
        ("expected_time", "2026-10-30T19:00:00+01:00"),
        ("confirmed_time", "2026-10-30T19:20:00+01:00"),
    ]))
    .await;
    assert_eq!(
        both.confirmed_time.as_deref(),
        Some("2026-10-30T19:20:00+01:00")
    );
}

#[tokio::test]
async fn the_bridges_channel_names_all_find_their_platform() {
    for (channel, key) in [
        ("Deliveroo", "deliveroo"),
        ("Deliveroo BE", "deliveroo"),
        ("Uber Eats", "uber eats"),
        ("UberEats", "uber eats"),
        ("uber_eats", "uber eats"),
        ("Just Eat", "just eat takeaway"),
        ("Just Eat Takeaway", "just eat takeaway"),
        ("JustEat Flyt", "just eat takeaway"),
        ("Takeaway", "just eat takeaway"),
        ("Takeaway.com", "takeaway.com"),
        ("Thuisbezorgd.nl", "just eat takeaway"),
    ] {
        let (order, _app, _db) = on_board(
            OrderBuilder::new(channel, "delivery")
                .item("MISO-1", "Soupe miso", 350, 1)
                .paid_by("APP", "App")
                .build(),
        )
        .await;
        let state = order.webshop.unwrap();
        assert_eq!(state.channel, key, "{channel}");
        assert_eq!(state.channel_kind.as_deref(), Some("platform"), "{channel}");
        assert_eq!(order.source, channel);
    }
}

#[tokio::test]
async fn a_platform_is_found_by_its_connection_when_the_channel_is_empty() {
    let (order, _app, _db) = on_board(
        OrderBuilder::new("", "delivery")
            .item("MISO-1", "Soupe miso", 350, 1)
            .paid_by("APP", "App")
            .field("connection_name", "Uber Eats Bridge")
            .build(),
    )
    .await;
    assert_eq!(order.webshop.unwrap().channel, "uber eats");
    assert_eq!(order.source, "Uber Eats Bridge");
}

#[tokio::test]
async fn an_unrelated_channel_is_not_taken_for_a_platform() {
    let (order, _app, _db) = on_board(
        OrderBuilder::new("Auberge Direct", "delivery")
            .item("MISO-1", "Soupe miso", 350, 1)
            .paid_by("APP", "App")
            .build(),
    )
    .await;
    let state = order.webshop.unwrap();
    assert_eq!(state.channel, "auberge direct");
    assert_eq!(state.resolution, "needs_review");
}

#[tokio::test]
async fn a_delivery_shows_the_door_instructions() {
    let (order, _app, _db) = on_board(
        OrderBuilder::new("Deliveroo", "delivery")
            .item("MISO-1", "Soupe miso", 350, 1)
            .paid_by("DELIVEROO", "Deliveroo")
            .field("customer_notes", "Sans wasabi")
            .customer(serde_json::json!({
                "first_name": "Alex",
                "address_1": "Rue de Test 1",
                "delivery_notes": "Phone access code: 4321. Deuxieme etage",
                "phone_access_code": "4321",
            }))
            .build(),
    )
    .await;
    assert_eq!(
        order.customer_notes.as_deref(),
        Some("Sans wasabi - Phone access code: 4321. Deuxieme etage")
    );
}

#[tokio::test]
async fn a_platform_charge_counts_only_when_the_catalog_knows_it() {
    // The fee of the platform stays out of the sale, the delivery the
    // restaurant's driver makes (mapped to the catalog's charge) is in.
    let (order, _app, _db) = on_board(
        OrderBuilder::new("Uber Eats", "delivery")
            .item("MISO-1", "Soupe miso", 350, 1)
            .charge("UBER_FEE", "Frais de plateforme", 150)
            .charge("DELIVERY", "Livraison", 250)
            .paid_by("UBER_EATS", "Uber Eats")
            .customer(serde_json::json!({ "address_1": "Rue de Test 1" }))
            .build(),
    )
    .await;
    assert_eq!(order.total_cents, 750);
    let state = order.webshop.unwrap();
    assert_eq!(state.resolution, "ok", "{:?}", state.attention);
    assert_eq!(state.lines.len(), 2, "the product and the delivery");
    assert_eq!(state.net_total_cents, 600);
}

#[tokio::test]
async fn an_option_without_its_list_name_is_still_read() {
    let mut body = OrderBuilder::new("Deliveroo", "delivery")
        .item("MAKI-SAUMON-12", "Maki saumon", 1000, 1)
        .option("Sauce", "Soja", "SAUCE-SOJA", 0)
        .paid_by("DELIVEROO", "Deliveroo")
        .build();
    body["items"][0]["options"][0]
        .as_object_mut()
        .unwrap()
        .remove("option_list_name");
    let (order, _app, _db) = on_board(body).await;
    assert_eq!(order.items[0].options, vec!["Soja"]);
    assert_eq!(order.webshop.unwrap().resolution, "ok");
}
