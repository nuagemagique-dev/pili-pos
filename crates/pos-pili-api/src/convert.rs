//! An [`ExternalOrder`] in the POS's internal online order model, the
//! one the online order rules (`pos_hubrise::webshop`: resolution
//! against the menu, payment, fiscal state) work on.
//!
//! pili-api already cleaned the order (platform quirks, channel names,
//! who delivers); this is a plain field mapping:
//!
//! - keys: `item_key` is the menu item's `external_id`; `option_key` is
//!   the full option key (`Choice.key`), as the menu export sent it;
//!   a charge's `item_key` is `charge:<ref>`;
//! - a platform's own fee (`kept_by_restaurant: false`) is not the
//!   restaurant's turnover: it is left out, and out of the total;
//! - payments: `online` is a prepayment, `cash` is collected at
//!   handover, `card` at handover too, so it is left out and the order
//!   counts as unpaid.

use pos_hubrise_types::Order;
use pos_hubrise_types::money::format_cents;
use serde_json::{Value, json};

use crate::types::{ExternalOrder, PaymentMethod, Status};

/// The internal location id of every pili-api order (one installation
/// is one location).
pub const LOCATION: &str = "pili-api";

fn status(s: Status) -> &'static str {
    match s {
        Status::New => "new",
        Status::Received => "received",
        Status::Accepted => "accepted",
        Status::InPreparation => "in_preparation",
        Status::AwaitingCollection => "awaiting_collection",
        Status::InDelivery => "in_delivery",
        Status::Completed => "completed",
        Status::Rejected => "rejected",
        Status::Cancelled => "cancelled",
    }
}

/// The charge ref the rules match (`charge:<ref>` without the prefix).
fn charge_ref(key: &str) -> &str {
    key.strip_prefix("charge:").unwrap_or(key)
}

/// The payments the rules classify. The customer paid the platform's
/// fee online too: it comes off the largest online payment that holds
/// it, so payment and total agree.
fn payments(o: &ExternalOrder, platform_fees: i64) -> Vec<Value> {
    let fee_from = o
        .payments
        .iter()
        .enumerate()
        .filter(|(_, p)| p.method == PaymentMethod::Online && p.amount_cents >= platform_fees)
        .max_by_key(|(_, p)| p.amount_cents)
        .map(|(i, _)| i);
    o.payments
        .iter()
        .enumerate()
        .filter_map(|(i, p)| {
            let r = match p.method {
                PaymentMethod::Online => "ONLINE",
                PaymentMethod::Cash => "CASH",
                PaymentMethod::Card => return None,
            };
            let amount = if Some(i) == fee_from {
                p.amount_cents - platform_fees
            } else {
                p.amount_cents
            };
            Some(json!({
                "name": p.name.clone().unwrap_or_else(|| r.to_lowercase()),
                "ref": r,
                "amount": format_cents(amount),
            }))
        })
        .collect()
}

/// Map `o` to the internal model.
pub fn to_order(o: &ExternalOrder) -> serde_json::Result<Order> {
    let items: Vec<Value> = o
        .items
        .iter()
        .map(|i| {
            json!({
                "id": i.line_id,
                "product_name": i.name,
                "sku_ref": i.item_key,
                "price": format_cents(i.unit_price_cents),
                "quantity": i.quantity,
                "customer_notes": i.notes,
                "options": i.options.iter().map(|op| json!({
                    "option_list_name": op.group_name.clone().unwrap_or_default(),
                    "name": op.name,
                    "ref": op.option_key,
                    "price": format_cents(op.price_cents),
                    "quantity": op.quantity,
                    "removed": op.removed,
                })).collect::<Vec<_>>(),
            })
        })
        .collect();
    let platform_fees: i64 = o
        .charges
        .iter()
        .filter(|c| !c.kept_by_restaurant)
        .map(|c| c.amount_cents)
        .sum();
    let charges: Vec<Value> = o
        .charges
        .iter()
        .filter(|c| c.kept_by_restaurant)
        .map(|c| {
            json!({
                "name": c.name,
                "ref": c.item_key.as_deref().map(charge_ref),
                "price": format_cents(c.amount_cents),
            })
        })
        .collect();
    let discounts: Vec<Value> = o
        .discounts
        .iter()
        .map(
            |d| json!({ "name": d.name, "ref": d.ref_, "price_off": format_cents(d.amount_cents) }),
        )
        .collect();
    let payments = payments(o, platform_fees);
    let customer = o.customer.as_ref().map(|c| {
        json!({
            "first_name": c.name,
            "phone": c.phone,
            "phone_access_code": c.phone_access_code,
            "address_1": c.address_1,
            "address_2": c.address_2,
            "postal_code": c.postal_code,
            "city": c.city,
            "delivery_notes": c.delivery_notes,
        })
    });
    let value = json!({
        "id": o.id,
        "location_id": LOCATION,
        "ref": o.source_ref,
        "status": status(o.status),
        "service_type": o.service_type,
        "created_at": o.created_at,
        "channel": o.source.label(),
        "connection_name": o.source.label(),
        "expected_time": o.expected_time,
        "asap": o.asap,
        "confirmed_time": o.confirmed_time,
        "driver_pickup_url": o.driver_pickup_url,
        "customer_notes": o.customer_notes,
        "collection_code": o.collection_code,
        "total": format_cents(o.total_cents - platform_fees),
        "items": items,
        "discounts": discounts,
        "charges": charges,
        "payments": payments,
        "customer": customer,
        "custom_fields": { "pili": {
            "seq": o.seq, "revision": o.revision, "delivered_by": o.delivered_by,
            "hubrise_id": o.hubrise_id, "can_cancel": o.can_cancel,
            "customer_comment": o.customer_comment, "extras": o.extras,
            "cash_tendered_cents": o.cash_tendered_cents,
        } },
    });
    serde_json::from_value(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use pos_hubrise_types::OrderStatus;
    use pos_hubrise_types::money::parse_cents;

    fn sample() -> ExternalOrder {
        serde_json::from_value(json!({
            "id": "ord_9f2", "seq": 1234, "revision": 3,
            "source": "deliveroo", "source_ref": "#4821", "collection_code": "4821",
            "status": "new", "service_type": "delivery", "delivered_by": "platform",
            "created_at": "2026-12-12T19:00:00+01:00", "asap": true,
            "customer": { "name": "Anna D.", "address_1": "Rue 1", "city": "Liège" },
            "items": [{
                "line_id": "l1", "item_key": "p-12", "name": "Maki saumon",
                "quantity": "2", "unit_price_cents": 650,
                "options": [{ "group_key": "g-3", "option_key": "g-3|o-7", "name": "Sésame", "price_cents": 50 }]
            }],
            "discounts": [{ "name": "-10 %", "ref": "promo10", "amount_cents": 130 }],
            "charges": [
                { "name": "Delivery", "item_key": "charge:delivery", "amount_cents": 250, "kept_by_restaurant": true },
                { "name": "Service fee", "amount_cents": 99, "kept_by_restaurant": false }
            ],
            "payments": [{ "method": "online", "name": "Deliveroo", "amount_cents": 1619 }],
            "total_cents": 1619
        }))
        .unwrap()
    }

    #[test]
    fn an_order_maps_field_by_field() {
        let o = to_order(&sample()).unwrap();
        assert_eq!(o.id, "ord_9f2");
        assert_eq!(o.status, OrderStatus::New);
        assert_eq!(o.channel.as_deref(), Some("Deliveroo"));
        assert_eq!(o.ref_.as_deref(), Some("#4821"));
        assert_eq!(o.items[0].sku_ref.as_deref(), Some("p-12"));
        assert_eq!(parse_cents(&o.items[0].price).unwrap(), 650);
        assert_eq!(o.items[0].options[0].ref_.as_deref(), Some("g-3|o-7"));
        assert_eq!(o.charges.len(), 1, "the platform fee is left out");
        assert_eq!(o.charges[0].ref_.as_deref(), Some("delivery"));
        assert_eq!(parse_cents(o.total.as_deref().unwrap()).unwrap(), 1619 - 99);
        assert_eq!(o.payments[0].ref_.as_deref(), Some("ONLINE"));
        assert_eq!(parse_cents(&o.payments[0].amount).unwrap(), 1619 - 99);
        assert_eq!(
            o.customer.as_ref().unwrap().first_name.as_deref(),
            Some("Anna D.")
        );
    }

    #[test]
    fn what_pili_api_says_apart_is_stored_apart() {
        use pos_hubrise::pili_fields::PiliFields;
        let mut v = serde_json::to_value(sample()).unwrap();
        v["can_cancel"] = json!(true);
        v["customer_notes"] = json!("Sonnez\nExtras: sauce (sweet)");
        v["customer_comment"] = json!("Sonnez");
        v["extras"] = json!([{ "name": "sauce", "options": ["sweet"] }]);
        v["cash_tendered_cents"] = json!(5000);
        let e: ExternalOrder = serde_json::from_value(v).unwrap();
        let stored = serde_json::to_value(to_order(&e).unwrap()).unwrap();
        let fields = PiliFields::of(&stored);
        assert!(fields.can_cancel);
        assert_eq!(fields.customer_comment.as_deref(), Some("Sonnez"));
        assert_eq!(fields.extras[0].label().name, "Sauce sucrée");
        assert_eq!(fields.cash_tendered_cents, Some(5000));
        // An older pili-api says none of it.
        let old = serde_json::to_value(to_order(&sample()).unwrap()).unwrap();
        assert_eq!(PiliFields::of(&old), PiliFields::default());
    }

    /// The whole way: converted, then resolved by the online order
    /// rules against a menu that has the keys.
    #[test]
    fn a_prepaid_platform_order_with_a_platform_fee_resolves() {
        let c = rusqlite::Connection::open_in_memory().unwrap();
        pos_db::schema::run_migrations(&c).unwrap();
        c.execute_batch(
            "INSERT INTO categories (id, sort_order, active, external_id) VALUES (1, 0, 1, 'pos-c1');
             INSERT INTO menu_items (id, external_id, category_id, price_cents, vat_code,
                    vat_code_takeaway, vat_category, kitchen_printer, sort_order, active, kind)
                VALUES (10, 'p-12', 1, 650, 'B', 'C', 'food', 1, 0, 1, 'product'),
                       (20, 'charge:delivery', 1, 250, 'B', 'C', 'food', 0, 1, 1, 'charge');
             INSERT INTO modifier_groups (id, external_id, min_select, max_select, menu_item_id)
                VALUES (3, 'g-3', 0, -1, 10);
             INSERT INTO modifiers (id, external_id, group_id, price_cents, sort_order)
                VALUES (7, 'g-3|o-7', 3, 50, 0);",
        )
        .unwrap();
        let r = pos_hubrise::webshop::resolve(&c, &to_order(&sample()).unwrap()).unwrap();
        assert!(r.is_ok(), "{:?}", r.attention);
        assert_eq!(
            r.payment_mode,
            Some(pos_hubrise::webshop::PaymentMode::Prepaid)
        );
    }

    #[test]
    fn a_number_quantity_reads() {
        let mut v = serde_json::to_value(sample()).unwrap();
        v["items"][0]["quantity"] = json!(2);
        let e: ExternalOrder = serde_json::from_value(v).unwrap();
        assert_eq!(e.items[0].quantity, "2");
    }

    #[test]
    fn a_card_at_handover_leaves_the_order_unpaid() {
        let mut e = sample();
        e.payments = vec![
            serde_json::from_value(json!({ "method": "card", "amount_cents": 1519 })).unwrap(),
        ];
        assert!(to_order(&e).unwrap().payments.is_empty());
        e.payments = vec![
            serde_json::from_value(json!({ "method": "cash", "amount_cents": 1519 })).unwrap(),
        ];
        assert_eq!(
            to_order(&e).unwrap().payments[0].ref_.as_deref(),
            Some("CASH")
        );
    }

    #[test]
    fn an_unmatched_line_keeps_no_key() {
        let mut e = sample();
        e.items[0].item_key = None;
        assert!(to_order(&e).unwrap().items[0].sku_ref.is_none());
    }

    #[test]
    fn an_unknown_source_is_other() {
        let mut v = serde_json::to_value(sample()).unwrap();
        v["source"] = json!("glovo");
        let e: ExternalOrder = serde_json::from_value(v).unwrap();
        assert_eq!(to_order(&e).unwrap().channel.as_deref(), Some("Other"));
    }
}
