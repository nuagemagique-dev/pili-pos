//! Products with options on the order screen: the groups come from the
//! mirrored catalog, the backend checks each group's minimum and
//! maximum, prices the options and names the line.

#![cfg(feature = "hubrise")]
#![expect(
    clippy::unwrap_used,
    reason = "test code: a failed setup is the test's failure"
)]

use pos_engine_testkit as common;

use common::TestApp;
use common::pili_api::connected_app;
use pos_core::order::OrderType;
use pos_core::user::UserRole;
use pos_engine::commands::errors;
use pos_engine::commands::modifiers::{
    AddWithModifiersInput, do_add_order_line_with_modifiers, do_change_line_modifiers,
    do_get_item_modifiers,
};
use pos_engine::commands::order::{
    CreateOrderInput, do_create_order, do_list_cart_lines, do_set_line_note,
};
use pos_engine::commands::sold_out::do_set_sold_out;

const INSZ: &str = "12345678958";

async fn started() -> (TestApp, tempfile::TempDir) {
    let (app, dir, _mock) = connected_app().await;
    app.login_as(INSZ, UserRole::Cashier);
    (app, dir)
}

fn item(app: &TestApp, sku: &str) -> i64 {
    app.state
        .db
        .lock()
        .unwrap()
        .query_row(
            "SELECT id FROM menu_items WHERE external_id = ?1",
            [sku],
            |r| r.get(0),
        )
        .unwrap()
}

fn option(app: &TestApp, menu_item_id: i64, name: &str) -> i64 {
    do_get_item_modifiers(&app.state, menu_item_id, "fr")
        .unwrap()
        .iter()
        .flat_map(|g| g.options.iter())
        .find(|o| o.name == name)
        .unwrap_or_else(|| panic!("{name}"))
        .id
}

fn order(app: &TestApp, order_type: OrderType) -> i64 {
    do_create_order(
        &app.state,
        CreateOrderInput {
            order_type,
            table_number: (order_type == OrderType::DineIn).then_some(4),
            user_insz: INSZ.into(),
        },
    )
    .unwrap()
    .id
}

fn add(
    app: &TestApp,
    order_id: i64,
    menu_item_id: i64,
    ids: Vec<i64>,
) -> Result<pos_core::order::OrderLine, String> {
    do_add_order_line_with_modifiers(
        &app.state,
        &AddWithModifiersInput {
            order_id,
            menu_item_id,
            quantity: 2,
            modifier_ids: ids,
        },
    )
}

#[tokio::test]
async fn the_groups_come_from_the_catalog() {
    let (app, _db) = started().await;
    let california = item(&app, "CALIFORNIA-8");
    let groups = do_get_item_modifiers(&app.state, california, "fr").unwrap();
    let names: Vec<_> = groups.iter().map(|g| g.name.as_str()).collect();
    assert_eq!(names, ["Sauce", "Suppléments"]);
    assert_eq!((groups[0].min, groups[0].max), (0, Some(1)));
    assert_eq!(groups[1].max, None);
    assert_eq!(groups[1].options.len(), 2);
    assert_eq!(
        do_get_item_modifiers(&app.state, item(&app, "COCA-33"), "fr")
            .unwrap()
            .len(),
        0
    );
}

#[tokio::test]
async fn options_are_priced_and_named_by_the_backend() {
    let (app, _db) = started().await;
    let california = item(&app, "CALIFORNIA-8");
    let ids = vec![
        option(&app, california, "Cheese"),
        option(&app, california, "Soja sucrée"),
        option(&app, california, "Avocat"),
    ];
    let line = add(&app, order(&app, OrderType::DineIn), california, ids).unwrap();
    assert_eq!(line.unit_price_cents, 890 + 50 + 100 + 80);
    // Groups in the menu's order, options in theirs.
    assert!(
        line.name.ends_with("(Soja sucrée, Avocat, Cheese)"),
        "{}",
        line.name
    );
    let picked: serde_json::Value =
        serde_json::from_str(line.modifiers_json.as_deref().unwrap()).unwrap();
    assert_eq!(picked.as_array().unwrap().len(), 3);
    assert_eq!(line.quantity, 2);
}

#[tokio::test]
async fn no_option_is_the_plain_product() {
    let (app, _db) = started().await;
    let maki = item(&app, "MAKI-SAUMON-12");
    let line = add(&app, order(&app, OrderType::Takeaway), maki, vec![]).unwrap();
    assert_eq!(line.unit_price_cents, 1000);
    assert!(!line.name.contains('('));
    assert_eq!(line.modifiers_json, None);
}

#[tokio::test]
async fn a_group_maximum_and_foreign_options_are_refused() {
    let (app, _db) = started().await;
    let order_id = order(&app, OrderType::DineIn);
    let california = item(&app, "CALIFORNIA-8");
    let maki = item(&app, "MAKI-SAUMON-12");
    let two_sauces = vec![
        option(&app, california, "Soja"),
        option(&app, california, "Soja sucrée"),
    ];
    let err = add(&app, order_id, california, two_sauces).unwrap_err();
    assert!(err.starts_with(errors::hubrise::MODIFIER_COUNT), "{err}");

    // The maki's own sauce group is another group than the California's.
    let foreign = option(&app, california, "Avocat");
    let err = add(&app, order_id, maki, vec![foreign]).unwrap_err();
    assert!(err.starts_with(errors::hubrise::MODIFIER_UNKNOWN), "{err}");

    let soja = option(&app, california, "Soja");
    let err = add(&app, order_id, california, vec![soja, soja]).unwrap_err();
    assert!(err.starts_with(errors::hubrise::MODIFIER_COUNT), "{err}");

    let lines: i64 = app
        .state
        .db
        .lock()
        .unwrap()
        .query_row(
            "SELECT COUNT(*) FROM order_lines WHERE order_id = ?1",
            [order_id],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(lines, 0);
}

/// "Plateau Tokyo": four soups out of fewer options.
#[tokio::test]
async fn the_same_option_counts_as_often_as_it_is_picked() {
    let (app, _db) = started().await;
    let california = item(&app, "CALIFORNIA-8");
    app.state
        .db
        .lock()
        .unwrap()
        .execute(
            "UPDATE modifier_groups SET min_select = 4, max_select = 4
             WHERE menu_item_id = ?1 AND max_select <> 1",
            [california],
        )
        .unwrap();
    let order_id = order(&app, OrderType::DineIn);
    let avocat = option(&app, california, "Avocat");
    let cheese = option(&app, california, "Cheese");
    let line = add(
        &app,
        order_id,
        california,
        vec![avocat, cheese, avocat, avocat],
    )
    .unwrap();
    assert!(line.name.ends_with("(3x Avocat, Cheese)"), "{}", line.name);
    assert_eq!(line.unit_price_cents, 890 + 3 * 100 + 80);
    let picked: serde_json::Value =
        serde_json::from_str(line.modifiers_json.as_deref().unwrap()).unwrap();
    assert_eq!(picked[0]["quantity"], 3);
    assert_eq!(picked[1].get("quantity"), None);

    for ids in [vec![avocat; 3], vec![avocat; 5]] {
        let err = add(&app, order_id, california, ids).unwrap_err();
        assert!(err.starts_with(errors::hubrise::MODIFIER_COUNT), "{err}");
    }
}

#[tokio::test]
async fn a_required_group_needs_its_choice() {
    let (app, _db) = started().await;
    let california = item(&app, "CALIFORNIA-8");
    app.state
        .db
        .lock()
        .unwrap()
        .execute(
            "UPDATE modifier_groups SET min_select = 1
             WHERE menu_item_id = ?1 AND max_select = 1",
            [california],
        )
        .unwrap();
    let order_id = order(&app, OrderType::DineIn);
    let err = add(&app, order_id, california, vec![]).unwrap_err();
    assert!(err.starts_with(errors::hubrise::MODIFIER_COUNT), "{err}");
    let soja = option(&app, california, "Soja");
    assert!(add(&app, order_id, california, vec![soja]).is_ok());
}

#[tokio::test]
async fn a_waiter_adds_but_nobody_logged_out_does() {
    let (app, _db) = started().await;
    let order_id = order(&app, OrderType::DineIn);
    let maki = item(&app, "MAKI-SAUMON-12");
    app.login_as(INSZ, UserRole::Waiter);
    assert!(add(&app, order_id, maki, vec![]).is_ok());
    app.logout();
    assert!(add(&app, order_id, maki, vec![]).is_err());
}

/// The journal of the order as the FDM gets it: quantity and name.
fn journal(app: &TestApp, order_id: i64) -> Vec<(i32, String)> {
    let db = app.state.db.lock().unwrap();
    pos_db::queries::orders::get_order_entries(&db, order_id)
        .unwrap()
        .into_iter()
        .map(|e| (e.quantity, e.name))
        .collect()
}

#[tokio::test]
async fn changing_the_options_corrects_the_line_and_orders_the_product_again() {
    let (app, _db) = started().await;
    let california = item(&app, "CALIFORNIA-8");
    let order_id = order(&app, OrderType::DineIn);
    let avocat = option(&app, california, "Avocat");
    let cheese = option(&app, california, "Cheese");
    let before = add(&app, order_id, california, vec![avocat]).unwrap();
    do_set_line_note(&app.state, before.id, Some("sans wasabi".into()))
        .await
        .unwrap();
    // Sold out since: what was ordered may still change.
    app.login_as(INSZ, UserRole::Admin);
    do_set_sold_out(&app.state, california, false, None).unwrap();
    app.login_as(INSZ, UserRole::Waiter);

    let after = do_change_line_modifiers(&app.state, before.id, &[cheese, cheese]).unwrap();
    assert_ne!(after.id, before.id);
    assert_eq!(after.quantity, before.quantity);
    assert_eq!(after.unit_price_cents, 890 + 2 * 80);
    assert!(after.name.ends_with("(2x Cheese)"), "{}", after.name);

    let cart = do_list_cart_lines(&app.state, order_id).unwrap();
    assert_eq!(cart.len(), 1);
    assert_eq!(cart[0].line.id, after.id);
    assert_eq!(cart[0].kitchen_note.as_deref(), Some("sans wasabi"));
    // Nothing is hidden: the first order, its correction, the new order.
    assert_eq!(
        journal(&app, order_id),
        [
            (2, before.name.clone()),
            (-2, before.name),
            (2, after.name.clone()),
        ]
    );

    // The same options change nothing.
    let same = do_change_line_modifiers(&app.state, after.id, &[cheese, cheese]).unwrap();
    assert_eq!(same.id, after.id);
    assert_eq!(journal(&app, order_id).len(), 3);
}

#[tokio::test]
async fn a_refused_change_of_options_leaves_the_line_as_it_was() {
    let (app, _db) = started().await;
    let california = item(&app, "CALIFORNIA-8");
    let order_id = order(&app, OrderType::DineIn);
    let soja = option(&app, california, "Soja");
    let line = add(&app, order_id, california, vec![soja]).unwrap();
    let err = do_change_line_modifiers(&app.state, line.id, &[soja, soja]).unwrap_err();
    assert!(err.starts_with(errors::hubrise::MODIFIER_COUNT), "{err}");
    let err = do_change_line_modifiers(&app.state, 987_654, &[soja]).unwrap_err();
    assert_eq!(err, errors::LINE_NOT_FOUND);
    assert_eq!(journal(&app, order_id).len(), 1);

    // An order that came from the platform keeps its lines.
    app.state
        .db
        .lock()
        .unwrap()
        .execute(
            "UPDATE orders SET hubrise_order_id = 'web-1' WHERE id = ?1",
            [order_id],
        )
        .unwrap();
    let err = do_change_line_modifiers(&app.state, line.id, &[]).unwrap_err();
    assert_eq!(err, errors::LINE_OPTIONS_FIXED);

    app.logout();
    assert!(do_change_line_modifiers(&app.state, line.id, &[]).is_err());
}
