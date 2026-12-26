//! Online orders from the mock reach the board resolved against the
//! menu, acknowledged, and never among the POS's tables and takeaways.
//! Nothing is signed at this stage.

#![cfg(feature = "hubrise")]
#![expect(
    clippy::unwrap_used,
    reason = "test code: a failed setup is the test's failure"
)]

use pos_engine_testkit as common;

use common::TestApp;
use common::pili_api::{connected_app, poller};
use pos_core::order::OrderType;
use pos_engine::commands::hubrise as cmd;
use pos_engine::commands::order::{CreateOrderInput, do_create_order, do_list_open_orders};
use pos_engine::commands::tables::do_list_open_takeaways;
use pos_hubrise_mock::builders::{OrderBuilder, template};
use pos_pili_api::poller::poll_once;

async fn started() -> (TestApp, tempfile::TempDir, common::pili_api::PiliApiMock) {
    let (app, dir, mock) = connected_app().await;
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

    let cash = by_source("Webshop", "delivery");
    assert_eq!(cash.resolution, "ok", "{:?}", cash.attention);
    assert_eq!(cash.payment_mode.as_deref(), Some("unpaid"));
    assert_eq!(cash.payment_type, None);

    // A source pili-api has no name for is the `other` channel.
    let qr = by_source("Other", "eat_in");
    assert_eq!(qr.resolution, "ok", "{:?}", qr.attention);
    assert_eq!(qr.payment_type.as_deref(), Some("APP"));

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
    common::pili_api::drain_outbox(&app).await;
    assert_eq!(mock.order(&id)["status"], "received");
}

#[tokio::test]
async fn a_platform_cancelling_before_acceptance_voids_it() {
    let (app, _db, mock) = started().await;
    let order = mock.inject("deliveroo_prepaid");
    let id = order["id"].as_str().unwrap().to_owned();
    let ctx = poller(&app);
    poll_once(&ctx).await.unwrap();
    mock.update(&id, &serde_json::json!({ "status": "cancelled" }));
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
async fn an_order_with_a_product_the_menu_does_not_know_waits_for_review() {
    let (app, _db, mock) = started().await;
    mock.inject_body(
        OrderBuilder::new("Deliveroo", "delivery")
            .item("NOPE-1", "Inconnu", 100, 1)
            .paid_by("DELIVEROO", "Deliveroo")
            .build(),
    );
    poll_once(&poller(&app)).await.unwrap();
    let state = board(&app)[0].webshop.clone().unwrap();
    assert_eq!(state.resolution, "needs_review");
    assert_eq!(fiscal_events(&app), 0);
}

#[tokio::test]
async fn mapping_a_channel_releases_its_orders() {
    let (app, _db, mock) = started().await;
    // An installation that dropped the `other` channel.
    app.state
        .db
        .lock()
        .unwrap()
        .execute("DELETE FROM hubrise_channels WHERE channel = 'other'", [])
        .unwrap();
    mock.inject("eat_in");
    poll_once(&poller(&app)).await.unwrap();
    let fixed = cmd::do_set_channel(
        &app.state,
        &pos_hubrise::webshop::Channel {
            channel: "other".into(),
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
            .any(|c| c.channel == "other")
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

/// A product of a switched-off category is not on sale: its order waits
/// for review, and the orders behind it come in.
#[tokio::test]
async fn an_order_for_a_switched_off_category_waits_and_the_next_ones_come_in() {
    let (app, _db, mock) = started().await;
    app.state
        .db
        .lock()
        .unwrap()
        .execute(
            "UPDATE categories SET active = 0 WHERE id =
                 (SELECT category_id FROM menu_items WHERE external_id = 'COCA-33')",
            [],
        )
        .unwrap();
    for (sku, name) in [("COCA-33", "Coca-Cola 33cl"), ("NOPE-1", "Inconnu")] {
        mock.inject_body(
            OrderBuilder::new("Deliveroo", "delivery")
                .item(sku, name, 300, 1)
                .paid_by("DELIVEROO", "Deliveroo")
                .build(),
        );
    }
    poll_once(&poller(&app)).await.unwrap();
    let resolutions: Vec<String> = board(&app)
        .into_iter()
        .map(|o| o.webshop.unwrap().resolution)
        .collect();
    assert_eq!(resolutions, ["needs_review", "needs_review"]);
    assert_eq!(fiscal_events(&app), 0);
}

/// The menu is edited at the till: once the manager puts the missing
/// product back, the waiting order resolves without a new pull.
#[tokio::test]
async fn a_menu_save_releases_an_order_waiting_for_a_product() {
    use pos_core::user::UserRole;
    use pos_engine::commands::menu_admin::{
        SaveCategoryInput, do_menu_admin_get, do_menu_save_category,
    };

    let (app, _db, mock) = started().await;
    app.state
        .db
        .lock()
        .unwrap()
        .execute(
            "UPDATE menu_items SET active = 0 WHERE external_id = 'COCA-33'",
            [],
        )
        .unwrap();
    mock.inject_body(
        OrderBuilder::new("Deliveroo", "delivery")
            .item("COCA-33", "Coca-Cola 33cl", 300, 1)
            .paid_by("DELIVEROO", "Deliveroo")
            .build(),
    );
    poll_once(&poller(&app)).await.unwrap();
    assert_eq!(
        board(&app)[0].webshop.clone().unwrap().resolution,
        "needs_review"
    );

    // Put back (as the product form would), then any save of the editor.
    app.state
        .db
        .lock()
        .unwrap()
        .execute(
            "UPDATE menu_items SET active = 1 WHERE external_id = 'COCA-33'",
            [],
        )
        .unwrap();
    app.login_as("85073003328", UserRole::Admin);
    let cat = do_menu_admin_get(&app.state).unwrap().categories[0].clone();
    do_menu_save_category(
        &app.state,
        SaveCategoryInput {
            id: Some(cat.id),
            names: cat.names.clone(),
            sort_order: cat.sort_order + 1,
            color: cat.color.clone(),
            active: cat.active,
            base: None,
        },
    )
    .unwrap();
    assert_eq!(board(&app)[0].webshop.clone().unwrap().resolution, "ok");
    assert_eq!(fiscal_events(&app), 0, "nothing is signed by itself");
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
async fn the_card_has_the_customers_number_and_the_time_asked_for() {
    let order = |asap: bool| {
        OrderBuilder::new("Uber Eats", "delivery")
            .item("MISO-1", "Soupe miso", 350, 1)
            .paid_by("UBER_EATS", "Uber Eats")
            .field("collection_code", "4821")
            .field("expected_time", "2026-10-30T19:00:00+01:00")
            .field("asap", asap)
            .build()
    };
    let (scheduled, _app, _db) = on_board(order(false)).await;
    assert_eq!(scheduled.order_number.as_deref(), Some("4821"));
    assert_ne!(scheduled.hubrise_order_id.as_deref(), Some("4821"));
    assert_eq!(
        scheduled.requested_time.as_deref(),
        Some("2026-10-30T19:00:00+01:00")
    );
    let (at_once, _app, _db) = on_board(order(true)).await;
    assert_eq!(at_once.requested_time, None);
}

#[tokio::test]
async fn a_delivery_shows_its_notes_and_the_code_apart() {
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
    assert_eq!(order.phone_access_code.as_deref(), Some("4321"));
}

/// The Chinese name of the option of key `ref_`, as the menu holds it.
fn name_option_in_chinese(app: &TestApp, ref_: &str, zh: &str) {
    let named = app
        .state
        .db
        .lock()
        .unwrap()
        .execute(
            "INSERT OR REPLACE INTO translations (entity_type, entity_id, field, lang, value)
             SELECT 'modifier', id, 'name', 'zh', ?2 FROM modifiers
             WHERE external_id = ?1 OR external_id LIKE '%|' || ?1",
            [ref_, zh],
        )
        .unwrap();
    assert!(named > 0, "{ref_} is not in the menu");
}

#[tokio::test]
async fn the_board_has_the_chinese_of_the_options_the_menu_knows() {
    let (app, _db, mock) = started().await;
    name_option_in_chinese(&app, "SAUCE-SUCREE", "甜酱油");
    mock.inject_body(
        OrderBuilder::new("Deliveroo", "delivery")
            .item("CALIFORNIA-8", "California", 890, 1)
            // The platform's own wording: the key names the option, not the text.
            .option("Sauce", "Sauce soja (sucrée)", "SAUCE-SUCREE", 50)
            .option("Suppléments", "Avocat", "EXTRA-AVOCAT", 100)
            .option("Autre", "Baguettes", "NOT-IN-THE-MENU", 0)
            .item("NOT-IN-THE-MENU", "Plat inconnu", 500, 1)
            .option("Sauce", "Soja sucrée", "SAUCE-SUCREE", 50)
            .paid_by("DELIVEROO", "Deliveroo")
            .build(),
    );
    poll_once(&poller(&app)).await.unwrap();

    let board = serde_json::to_value(board(&app)).unwrap();
    let options = |item: usize, field: &str| -> Vec<serde_json::Value> {
        board[0]["items"][item]["options"]
            .as_array()
            .unwrap()
            .iter()
            .map(|option| option[field].clone())
            .collect()
    };
    assert_eq!(
        options(0, "name"),
        ["Sauce soja (sucrée)", "Avocat", "Baguettes"],
        "the order's own text stays"
    );
    // No Chinese for the avocado, no such option for the chopsticks.
    let none = serde_json::Value::Null;
    assert_eq!(
        options(0, "name_zh"),
        ["甜酱油".into(), none.clone(), none.clone()]
    );
    assert_eq!(options(1, "name_zh"), [none]);
}

#[tokio::test]
async fn the_board_tells_a_removed_option_and_how_often_one_was_taken() {
    let (order, _app, _db) = on_board(
        OrderBuilder::new("Deliveroo", "delivery")
            .item("CALIFORNIA-8", "California", 890, 1)
            .option("Suppléments", "Wasabi", "WASABI", 0)
            .removed()
            // A platform that already words it.
            .option("Suppléments", "Sans gingembre", "GINGER", 0)
            .removed()
            .option("Sauce", "Soja sucrée", "SAUCE-SUCREE", 50)
            .times(2)
            .option("Suppléments", "Avocat", "EXTRA-AVOCAT", 100)
            .paid_by("DELIVEROO", "Deliveroo")
            .build(),
    )
    .await;
    let options = serde_json::to_value(&order.items[0].options).unwrap();
    let option = |name: &str, quantity: i64, removed: bool| {
        serde_json::json!({
            "name": name, "name_zh": null, "quantity": quantity, "removed": removed,
        })
    };
    assert_eq!(
        options,
        serde_json::json!([
            option("Wasabi", 1, true),
            option("gingembre", 1, true),
            option("Soja sucrée", 2, false),
            option("Avocat", 1, false),
        ])
    );
}
