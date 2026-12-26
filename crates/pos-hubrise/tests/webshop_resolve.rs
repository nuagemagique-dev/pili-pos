#![expect(
    clippy::unwrap_used,
    reason = "test code: a failed setup is the test's failure"
)]

//! Online orders resolved against a POS menu that mirrors the mock's
//! seed catalog: every template, and every reason an order is held.

use pos_core::vat::VatCode;
use pos_hubrise::webshop::{
    Attention, Channel, LineKind, PaymentMode, Warning, ingest, load, net_total_cents,
    re_resolve_pending, resolve, set_channel,
};
use pos_hubrise_mock::builders::{OrderBuilder, order_total_cents, seed_catalog, template};
use pos_hubrise_types::{Catalog, CatalogData, Order};
use rusqlite::Connection;
use serde_json::{Value, json};

fn menu(data: CatalogData) -> Connection {
    let mut conn = Connection::open_in_memory().unwrap();
    pos_db::migrate::run_migrations(&conn).unwrap();
    let catalog = Catalog {
        id: "cat".into(),
        location_id: None,
        name: "Menu".into(),
        created_at: None,
        data: Some(data),
    };
    let outcome = pos_hubrise_mock::catalog_map::apply(&mut conn, &catalog).unwrap();
    assert!(
        matches!(outcome, pos_catalog::ApplyOutcome::Applied { .. }),
        "{outcome:?}"
    );
    conn
}

fn seeded() -> Connection {
    menu(seed_catalog())
}

/// A `HubRise` order as the API returns it: ids, status, total.
fn as_order(mut body: Value) -> Order {
    let total = order_total_cents(&body);
    body["id"] = json!("hr-1");
    body["location_id"] = json!("loc");
    body["status"] = json!("new");
    body["created_at"] = json!("2026-09-30T12:00:00+02:00");
    if body.get("total").is_none() {
        body["total"] = json!(pos_hubrise_types::money::format_cents(total));
    }
    serde_json::from_value(body).unwrap()
}

fn templated(name: &str) -> Order {
    as_order(template(name).unwrap().build())
}

fn codes(att: &[Attention]) -> Vec<String> {
    att.iter()
        .map(|a| {
            serde_json::to_value(a).unwrap()["code"]
                .as_str()
                .unwrap()
                .to_owned()
        })
        .collect()
}

#[test]
fn a_deliveroo_order_is_prepaid_by_app_with_takeaway_vat() {
    let conn = seeded();
    let r = resolve(&conn, &templated("deliveroo_prepaid")).unwrap();
    assert!(r.is_ok(), "{:?}", r.attention);
    assert_eq!(r.payment_mode, Some(PaymentMode::Prepaid));
    assert_eq!(r.channel.unwrap().payment_type, "APP");
    assert_eq!(r.lines.len(), 2);
    let maki = &r.lines[0];
    assert_eq!(maki.name, "Maki saumon 12 pièces (Soja sucrée)");
    assert_eq!((maki.quantity, maki.unit_price_cents), (2, 1050));
    assert_eq!(maki.vat_code, VatCode::C, "delivered food");
    assert_eq!(r.lines[1].vat_code, VatCode::C, "soft drink taken away");
    assert_eq!(r.warnings.len(), 0);
}

#[test]
fn an_uber_eats_order_is_prepaid_by_app() {
    let conn = seeded();
    let r = resolve(&conn, &templated("ubereats_prepaid")).unwrap();
    assert!(r.is_ok(), "{:?}", r.attention);
    assert_eq!(r.payment_mode, Some(PaymentMode::Prepaid));
    assert_eq!(r.lines[0].unit_price_cents, 990, "roll with avocado");
}

#[test]
fn the_webshop_paid_online_is_prepaid_online() {
    let conn = seeded();
    let r = resolve(&conn, &templated("webshop_online")).unwrap();
    assert!(r.is_ok(), "{:?}", r.attention);
    assert_eq!(r.channel.unwrap().payment_type, "ONLINE");
    assert_eq!(r.lines[1].vat_code, VatCode::A, "beer stays 21 %");
}

#[test]
fn cash_at_collection_is_unpaid() {
    let conn = seeded();
    let r = resolve(&conn, &templated("webshop_cash_collection")).unwrap();
    assert!(r.is_ok(), "{:?}", r.attention);
    assert_eq!(r.payment_mode, Some(PaymentMode::Unpaid));
}

#[test]
fn cash_at_the_door_is_unpaid_and_the_delivery_charge_is_a_line() {
    let conn = seeded();
    let r = resolve(&conn, &templated("webshop_cash_delivery")).unwrap();
    assert!(r.is_ok(), "{:?}", r.attention);
    assert_eq!(r.payment_mode, Some(PaymentMode::Unpaid));
    let fee = r.lines.last().unwrap();
    assert_eq!(fee.kind, LineKind::Charge);
    assert_eq!((fee.unit_price_cents, fee.vat_code), (250, VatCode::C));
}

fn charge_lines(r: &pos_hubrise::webshop::Resolution) -> Vec<(VatCode, i64)> {
    r.lines
        .iter()
        .filter(|l| l.kind == LineKind::Charge)
        .map(|l| (l.vat_code, l.unit_price_cents))
        .collect()
}

#[test]
fn a_delivery_charge_follows_the_food_and_drinks_pro_rata() {
    let conn = seeded();
    // 10,00 of food (C) and 9,00 of beer (A): 2,50 split 1000 : 900.
    let body = OrderBuilder::new("Website", "delivery")
        .item("MAKI-SAUMON-12", "Maki saumon", 1000, 1)
        .item("ASAHI-33", "Bière Asahi 33cl", 450, 2)
        .charge("DELIVERY", "Livraison", 250)
        .build();
    let r = resolve(&conn, &as_order(body)).unwrap();
    assert!(r.is_ok(), "{:?}", r.attention);
    assert_eq!(
        charge_lines(&r),
        vec![(VatCode::C, 132), (VatCode::A, 118)],
        "the label with the most first, to the cent"
    );
}

#[test]
fn a_charge_larger_than_the_products_is_split_whole() {
    let conn = seeded();
    let body = OrderBuilder::new("Website", "delivery")
        .item("MISO-1", "Soupe miso", 350, 1)
        .item("ASAHI-33", "Bière Asahi 33cl", 450, 1)
        .charge("DELIVERY", "Livraison", 2000)
        .build();
    let r = resolve(&conn, &as_order(body)).unwrap();
    let shares = charge_lines(&r);
    assert_eq!(
        shares,
        vec![(VatCode::A, 1125), (VatCode::C, 875)],
        "450 : 350"
    );
}

#[test]
/// Since migration 94 pili-api leaves a platform's own fees out of the
/// orders it sends, so every channel includes the charges it receives.
fn every_channel_includes_its_charges() {
    let conn = seeded();
    let body = OrderBuilder::new("Deliveroo", "delivery")
        .item("MAKI-SAUMON-12", "Maki saumon", 1000, 1)
        .charge("DELIVERY", "Livraison", 250)
        .paid_by("DELIVEROO", "Deliveroo")
        .build();
    let r = resolve(&conn, &as_order(body)).unwrap();
    assert!(r.is_ok(), "{:?}", r.attention);
    assert!(!charge_lines(&r).is_empty(), "the restaurant's own fee");
    assert_eq!(r.channel.unwrap().charge_policy, "include");
    let website = pos_hubrise::webshop::channel(&conn, "website")
        .unwrap()
        .unwrap();
    assert_eq!(website.charge_policy, "include", "the webshop's own fee");
}

#[test]
fn an_unknown_channel_is_held_and_a_mapping_releases_it() {
    let conn = seeded();
    let order = templated("eat_in");
    let r = resolve(&conn, &order).unwrap();
    assert_eq!(codes(&r.attention), vec!["unknown_channel"]);
    assert_eq!(r.lines[0].vat_code, VatCode::B, "food eaten in");
    assert_eq!(r.lines[1].vat_code, VatCode::A);

    ingest(&conn, &order).unwrap();
    let fixed = set_channel(
        &conn,
        &Channel {
            channel: "Table QR".into(),
            kind: "platform".into(),
            payment_type: "APP".into(),
            charge_policy: "include".into(),
        },
    )
    .unwrap();
    assert_eq!(fixed, 1);
}

#[test]
fn an_unknown_product_is_held_until_the_catalog_has_it() {
    let conn = seeded();
    let body = OrderBuilder::new("Deliveroo", "delivery")
        .item("GYOZA-6", "Gyoza", 550, 1)
        .paid_by("DELIVEROO", "Deliveroo")
        .build();
    let order = as_order(body);
    let ingested = ingest(&conn, &order).unwrap();
    assert!(ingested.catalog_miss);
    let state = load(&conn, ingested.order_id).unwrap().unwrap();
    assert_eq!(state.resolution, "needs_review");
    assert_eq!(codes(&state.attention), vec!["unknown_product"]);

    // The catalog gains the product: the menu then resolves the order.
    let mut json = pos_hubrise_mock::builders::seed_catalog_builder()
        .product(
            "GYOZA",
            "MAKI",
            "Gyoza",
            pos_hubrise_mock::builders::FOOD,
            &[("GYOZA-6", None, 550, &[])],
        )
        .build_json();
    json["charges"] = json!([]);
    let mut conn2 = conn;
    let catalog = Catalog {
        id: "cat".into(),
        location_id: None,
        name: "Menu".into(),
        created_at: None,
        data: Some(serde_json::from_value(json).unwrap()),
    };
    pos_hubrise_mock::catalog_map::apply(&mut conn2, &catalog).unwrap();
    assert_eq!(re_resolve_pending(&conn2).unwrap(), 1);
    let state = load(&conn2, ingested.order_id).unwrap().unwrap();
    assert_eq!(state.resolution, "ok");
}

#[test]
fn a_product_sold_by_weight_is_held_nobody_weighs_from_a_distance() {
    let conn = seeded();
    conn.execute(
        "UPDATE menu_items SET sold_by_weight = 1 WHERE external_id = ?1",
        ["MAKI-SAUMON-12"],
    )
    .unwrap();
    let body = OrderBuilder::new("Deliveroo", "delivery")
        .item("MAKI-SAUMON-12", "Maki saumon", 1000, 1)
        .paid_by("DELIVEROO", "Deliveroo")
        .build();
    let ingested = ingest(&conn, &as_order(body)).unwrap();
    let state = load(&conn, ingested.order_id).unwrap().unwrap();
    assert_eq!(state.resolution, "needs_review");
    assert_eq!(codes(&state.attention), vec!["sold_by_weight"]);
}

/// A menu loaded without group parts in its option keys (plain keys), next
/// to a product whose two groups offer the same choice.
fn with_plain_and_twin_options() -> Connection {
    let conn = seeded();
    conn.execute_batch(
        "INSERT INTO menu_items (id, external_id, category_id, price_cents, vat_code)
            SELECT 900 + n, 'x-item' || n, (SELECT MIN(id) FROM categories WHERE active = 1), 1000, 'C'
            FROM (SELECT 1 AS n UNION SELECT 2 UNION SELECT 3);
         INSERT INTO modifier_groups (id, external_id, menu_item_id, max_select) VALUES
            (901, 'x-base', 901, 1), (902, 'x-sauces', 902, 1),
            (903, 'x-first', 903, 1), (904, 'x-second', 903, 1);
         INSERT INTO modifiers (id, external_id, group_id, price_cents, active) VALUES
            (901, 'x-rice', 901, 50, 1), (902, 'x-soy', 902, 70, 1),
            (903, 'x-first|SOY', 903, 10, 1), (904, 'x-second|SOY', 904, 200, 1),
            (905, 'x-second|MAYO', 904, 30, 1), (906, 'x-salad', 901, 0, 0),
            (907, 'x-first|x-rice', 901, 990, 1);",
    )
    .unwrap();
    conn
}

/// The resolved unit price of `item` with `option` charged at `cents`, or
/// the reasons the order is held.
fn unit_price(conn: &Connection, item: &str, option: &str, cents: i64) -> Result<i64, Vec<String>> {
    let body = OrderBuilder::new("Deliveroo", "delivery")
        .item(item, "Plat", 1000, 1)
        .option("Choix", "Choix", option, cents)
        .payment("ONLINE", "Deliveroo", 1000 + cents)
        .build();
    let r = resolve(conn, &as_order(body)).unwrap();
    // A warning is a catalog price that is not the option's: another option.
    if r.attention.is_empty() && r.warnings.is_empty() {
        Ok(r.lines[0].unit_price_cents)
    } else {
        Err(codes(&r.attention))
    }
}

#[test]
fn an_option_is_found_by_its_whole_key_plain_or_with_its_group() {
    let conn = with_plain_and_twin_options();
    // A plain key wins over another option that only ends the same.
    assert_eq!(unit_price(&conn, "x-item1", "x-rice", 50), Ok(1050));
    assert_eq!(unit_price(&conn, "x-item2", "x-soy", 70), Ok(1070));
    assert_eq!(unit_price(&conn, "x-item3", "x-first|SOY", 10), Ok(1010));
    assert_eq!(unit_price(&conn, "x-item3", "x-second|SOY", 200), Ok(1200));
    assert_eq!(unit_price(&conn, "x-item3", "MAYO", 30), Ok(1030));
}

#[test]
fn an_ambiguous_foreign_or_inactive_option_is_held() {
    let conn = with_plain_and_twin_options();
    let held = Err(vec!["unknown_option".to_owned()]);
    // The same choice in two groups, without saying which.
    assert_eq!(unit_price(&conn, "x-item3", "SOY", 10), held);
    // An option of another product.
    assert_eq!(unit_price(&conn, "x-item1", "x-soy", 70), held);
    assert_eq!(unit_price(&conn, "x-item1", "x-second|SOY", 200), held);
    // An inactive option, a group the product does not have, half a key.
    assert_eq!(unit_price(&conn, "x-item1", "x-salad", 0), held);
    assert_eq!(unit_price(&conn, "x-item3", "x-gone|SOY", 10), held);
    assert_eq!(unit_price(&conn, "x-item1", "rice", 50), held);
}

#[test]
fn an_unknown_option_or_charge_is_held() {
    let conn = seeded();
    let body = OrderBuilder::new("Website", "delivery")
        .item("MISO-1", "Soupe miso", 350, 1)
        .option("Sauce", "Wasabi", "WASABI", 0)
        .charge("TIP", "Pourboire", 100)
        .build();
    let r = resolve(&conn, &as_order(body)).unwrap();
    assert_eq!(
        codes(&r.attention),
        vec!["unknown_option", "unknown_charge"]
    );
}

#[test]
fn an_item_without_ref_is_held() {
    let conn = seeded();
    let mut body = OrderBuilder::new("Website", "collection")
        .item("MISO-1", "Soupe miso", 350, 1)
        .build();
    body["items"][0].as_object_mut().unwrap().remove("sku_ref");
    let r = resolve(&conn, &as_order(body)).unwrap();
    assert_eq!(codes(&r.attention), vec!["item_without_ref"]);
}

#[test]
fn a_vat_rate_other_than_the_menus_is_held() {
    let conn = seeded();
    // Food eaten in is 12 %, not 6 %.
    let body = OrderBuilder::new("Website", "eat_in")
        .item("MISO-1", "Soupe miso", 350, 1)
        .tax_rate("6.0")
        .build();
    let r = resolve(&conn, &as_order(body)).unwrap();
    assert_eq!(
        r.attention,
        vec![Attention::VatMismatch {
            at: "MISO-1".into(),
            order: "6.0".into(),
            menu: VatCode::B,
        }]
    );
}

#[test]
fn a_platform_markup_is_a_warning_not_a_hold() {
    let conn = seeded();
    let body = OrderBuilder::new("Deliveroo", "delivery")
        .item("MISO-1", "Soupe miso", 420, 1)
        .paid_by("DELIVEROO", "Deliveroo")
        .build();
    let r = resolve(&conn, &as_order(body)).unwrap();
    assert!(r.is_ok(), "{:?}", r.attention);
    assert_eq!(
        r.warnings,
        vec![Warning::PriceDiffers {
            at: "MISO-1".into(),
            catalog_cents: 350,
            charged_cents: 420,
        }]
    );
    assert_eq!(
        r.lines[0].unit_price_cents, 420,
        "the charged price is signed"
    );
}

#[test]
fn lines_that_do_not_add_up_are_held() {
    let conn = seeded();
    let mut body = template("webshop_online").unwrap().build();
    body["total"] = json!("99.00 EUR");
    body["payments"][0]["amount"] = json!("99.00 EUR");
    let r = resolve(&conn, &as_order(body)).unwrap();
    assert_eq!(codes(&r.attention), vec!["total_mismatch"]);
}

#[test]
fn a_discount_is_spread_over_the_products() {
    let conn = seeded();
    // 2 x 3,50 + 1 x 10,00 = 17,00; 1,00 off then 0,50 off.
    let body = OrderBuilder::new("Deliveroo", "delivery")
        .item("MISO-1", "Soupe miso", 350, 2)
        .item("MAKI-SAUMON-12", "Maki saumon", 1000, 1)
        .discount("PROMO", "Promo", 100)
        .discount("", "Fidélité", 50)
        .paid_by("DELIVEROO", "Deliveroo")
        .build();
    let r = resolve(&conn, &as_order(body)).unwrap();
    assert!(r.attention.is_empty(), "{:?}", r.attention);
    let products: Vec<_> = r
        .lines
        .iter()
        .filter(|l| l.kind == LineKind::Product)
        .collect();
    let promo: Vec<i64> = products
        .iter()
        .map(|l| {
            l.discounts
                .iter()
                .filter(|d| d.grouping_id == 1)
                .map(|d| d.amount_cents)
                .sum()
        })
        .collect();
    assert_eq!(promo, vec![-41, -59], "in proportion to 700 and 1000");
    assert!(products.iter().all(|l| {
        l.discounts
            .iter()
            .all(|d| d.grouping_id != 1 || d.id == "PROMO")
    }));
    let second = &products[1]
        .discounts
        .iter()
        .find(|d| d.grouping_id == 2)
        .unwrap();
    assert_eq!(
        (second.id.as_str(), second.name.as_str()),
        ("discount:2", "Fidélité")
    );
    let gross: i64 = r
        .lines
        .iter()
        .map(pos_hubrise::webshop::ResolvedLine::total_cents)
        .sum();
    assert_eq!(net_total_cents(&r.lines), gross - 150);
    // Charges are not discounted.
    assert!(
        r.lines
            .iter()
            .filter(|l| l.kind == LineKind::Charge)
            .all(|l| l.discounts.is_empty())
    );
}

#[test]
fn a_discount_larger_than_the_products_is_held() {
    let conn = seeded();
    let body = OrderBuilder::new("Deliveroo", "delivery")
        .item("MISO-1", "Soupe miso", 350, 2)
        .discount("PROMO", "Promo", 800)
        .paid_by("DELIVEROO", "Deliveroo")
        .build();
    let r = resolve(&conn, &as_order(body)).unwrap();
    assert!(
        codes(&r.attention).iter().any(|c| c == "discount"),
        "{:?}",
        r.attention
    );
}

#[test]
fn a_partial_or_mixed_payment_is_held() {
    let conn = seeded();
    let partial = OrderBuilder::new("Website", "collection")
        .item("MISO-1", "Soupe miso", 350, 2)
        .payment("ONLINE", "En ligne", 300)
        .build();
    let r = resolve(&conn, &as_order(partial)).unwrap();
    assert_eq!(r.payment_mode, None);
    assert_eq!(
        r.attention,
        vec![Attention::PaymentUnclear {
            paid_cents: 300,
            total_cents: 700
        }]
    );

    let mixed = OrderBuilder::new("Website", "collection")
        .item("MISO-1", "Soupe miso", 350, 2)
        .payment("ONLINE", "En ligne", 400)
        .payment("CASH", "Espèces", 300)
        .build();
    let r = resolve(&conn, &as_order(mixed)).unwrap();
    assert_eq!(codes(&r.attention), vec!["payment_unclear"]);
}

#[test]
fn a_missing_service_type_is_held() {
    let conn = seeded();
    let mut body = OrderBuilder::new("Website", "collection")
        .item("MISO-1", "Soupe miso", 350, 1)
        .build();
    body.as_object_mut().unwrap().remove("service_type");
    let r = resolve(&conn, &as_order(body)).unwrap();
    assert_eq!(codes(&r.attention), vec!["missing_service_type"]);
}

#[test]
fn an_excluded_charge_is_not_a_line_and_still_adds_up() {
    let conn = seeded();
    set_channel(
        &conn,
        &Channel {
            channel: "website".into(),
            kind: "webshop".into(),
            payment_type: "ONLINE".into(),
            charge_policy: "exclude".into(),
        },
    )
    .unwrap();
    let r = resolve(&conn, &templated("webshop_cash_delivery")).unwrap();
    assert!(r.is_ok(), "{:?}", r.attention);
    assert!(r.lines.iter().all(|l| l.kind == LineKind::Product));
}

#[test]
fn a_cancellation_before_acceptance_voids_the_order() {
    let conn = seeded();
    let mut order = templated("deliveroo_prepaid");
    let first = ingest(&conn, &order).unwrap();
    assert!(first.pending);
    order.status = pos_hubrise_types::OrderStatus::Cancelled;
    let again = ingest(&conn, &order).unwrap();
    assert!(!again.pending);
    assert_eq!(again.order_id, first.order_id);
    let state = load(&conn, first.order_id).unwrap().unwrap();
    assert_eq!(state.fiscal_state, "voided");
    let status: String = conn
        .query_row(
            "SELECT status FROM orders WHERE id = ?1",
            [first.order_id],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(status, "voided");
}

#[test]
fn a_signed_order_is_not_resolved_again() {
    let conn = seeded();
    let order = templated("deliveroo_prepaid");
    let first = ingest(&conn, &order).unwrap();
    conn.execute(
        "UPDATE webshop_orders SET fiscal_state = 'signed_n' WHERE order_id = ?1",
        [first.order_id],
    )
    .unwrap();
    let before = load(&conn, first.order_id).unwrap().unwrap();
    let mut changed = order;
    changed.items.clear();
    let again = ingest(&conn, &changed).unwrap();
    assert!(!again.pending);
    // The signed lines stand; the change is flagged for staff.
    let after = load(&conn, first.order_id).unwrap().unwrap();
    assert_eq!(after.lines, before.lines);
    assert_eq!(after.resolution, before.resolution);
    assert_eq!(after.attention, vec![Attention::ChangedAfterSigning]);
}

#[test]
fn every_template_ingests_once() {
    let conn = seeded();
    for name in pos_hubrise_mock::builders::TEMPLATES {
        let mut order = templated(name);
        order.id = format!("hr-{name}");
        let a = ingest(&conn, &order).unwrap();
        let b = ingest(&conn, &order).unwrap();
        assert_eq!(a.order_id, b.order_id, "{name}");
    }
    let rows: i64 = conn
        .query_row("SELECT COUNT(*) FROM webshop_orders", [], |r| r.get(0))
        .unwrap();
    assert_eq!(
        usize::try_from(rows).unwrap(),
        pos_hubrise_mock::builders::TEMPLATES.len()
    );
}

// ── Amounts and quantities that would sign a negative line (P27) ──

fn bad_prices(att: &[Attention]) -> Vec<String> {
    att.iter()
        .filter_map(|a| match a {
            Attention::BadPrice { at } => Some(at.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn a_quantity_of_zero_or_below_is_held() {
    let conn = seeded();
    for quantity in ["0", "-2", "-1.00"] {
        let mut body = OrderBuilder::new("Website", "collection")
            .item("MISO-1", "Soupe miso", 350, 1)
            .build();
        body["items"][0]["quantity"] = json!(quantity);
        let r = resolve(&conn, &as_order(body)).unwrap();
        assert!(!r.is_ok(), "{quantity}");
        assert!(
            codes(&r.attention).contains(&"fractional_quantity".to_owned()),
            "{quantity}: {:?}",
            r.attention
        );
        assert!(r.lines.is_empty(), "{quantity}: no line is signed");
    }
}

#[test]
fn a_negative_item_or_option_price_is_held() {
    let conn = seeded();
    let body = OrderBuilder::new("Website", "collection")
        .item("MISO-1", "Soupe miso", -350, 1)
        .build();
    let r = resolve(&conn, &as_order(body)).unwrap();
    assert!(!r.is_ok());
    // The item, and the order total that comes out negative with it.
    assert_eq!(bad_prices(&r.attention), vec!["MISO-1", "total"]);
    assert!(r.lines.iter().all(|l| l.unit_price_cents >= 0));

    let mut body = templated_body("deliveroo_prepaid");
    let opt = body["items"][0]["options"]
        .as_array_mut()
        .and_then(|o| o.first_mut())
        .expect("the template has an option");
    opt["price"] = json!("-1.00 EUR");
    let r = resolve(&conn, &as_order(body)).unwrap();
    assert!(!r.is_ok());
    assert!(!bad_prices(&r.attention).is_empty(), "{:?}", r.attention);
}

#[test]
fn a_negative_charge_discount_or_total_is_held() {
    let conn = seeded();
    let mut body = template("webshop_cash_delivery").unwrap().build();
    body["charges"][0]["price"] = json!("-2.50 EUR");
    let r = resolve(&conn, &as_order(body)).unwrap();
    assert!(!r.is_ok());
    assert!(!bad_prices(&r.attention).is_empty(), "{:?}", r.attention);
    assert!(
        r.lines.iter().all(|l| l.unit_price_cents >= 0),
        "no negative charge line"
    );

    let body = OrderBuilder::new("Deliveroo", "delivery")
        .item("MISO-1", "Soupe miso", 350, 2)
        .discount("PROMO", "Promo", -100)
        .paid_by("DELIVEROO", "Deliveroo")
        .build();
    let r = resolve(&conn, &as_order(body)).unwrap();
    assert!(
        bad_prices(&r.attention).contains(&"Promo".to_owned()),
        "{:?}",
        r.attention
    );

    let mut body = OrderBuilder::new("Website", "collection")
        .item("MISO-1", "Soupe miso", 350, 1)
        .build();
    body["total"] = json!("-3.50 EUR");
    let r = resolve(&conn, &as_order(body)).unwrap();
    assert!(
        bad_prices(&r.attention).contains(&"total".to_owned()),
        "{:?}",
        r.attention
    );
}

fn templated_body(name: &str) -> Value {
    template(name).unwrap().build()
}

fn stored_total(conn: &Connection) -> i64 {
    conn.query_row(
        "SELECT total_cents FROM orders WHERE hubrise_order_id = 'hr-1'",
        [],
        |r| r.get(0),
    )
    .unwrap()
}

#[test]
fn a_re_ingest_refreshes_the_total_of_a_pending_order_only() {
    let conn = seeded();
    let one = OrderBuilder::new("Website", "collection")
        .item("MISO-1", "Soupe miso", 350, 1)
        .build();
    ingest(&conn, &as_order(one)).unwrap();
    assert_eq!(stored_total(&conn), 350);
    let two = OrderBuilder::new("Website", "collection")
        .item("MISO-1", "Soupe miso", 350, 2)
        .build();
    ingest(&conn, &as_order(two)).unwrap();
    assert_eq!(stored_total(&conn), 700, "pending: follows the order");

    // Once signing, the stored total stays.
    conn.execute(
        "UPDATE webshop_orders SET fiscal_state = 'signing'
         WHERE order_id = (SELECT id FROM orders WHERE hubrise_order_id = 'hr-1')",
        [],
    )
    .unwrap();
    let three = OrderBuilder::new("Website", "collection")
        .item("MISO-1", "Soupe miso", 350, 3)
        .build();
    ingest(&conn, &as_order(three)).unwrap();
    assert_eq!(stored_total(&conn), 700);
}
