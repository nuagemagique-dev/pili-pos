//! Products with options (feature `hubrise`): the order screen offers
//! the option groups a mirrored catalog gives a product, and adds the
//! line with the options picked. The backend prices the options and
//! names the line ("Maki (Soja sucrée)"), as an online order's line is
//! named; the UI only says which options were picked.

use pos_core::order::{Order, OrderLine, OrderStatus, OrderType};
use pos_db::queries::menu::{
    CatalogueLine, ModifierGroup, Service, get_modifier_groups, resolve_catalogue_line,
};
use serde::{Deserialize, Serialize};

use crate::commands::access::{self, Access};
use crate::commands::errors;
use crate::state::AppState;

/// `do_get_item_modifiers` in the given language (`fr` by default).
pub fn do_get_item_modifiers_localized(
    state: &AppState,
    menu_item_id: i64,
    lang: Option<&str>,
) -> Result<Vec<ModifierGroup>, String> {
    do_get_item_modifiers(state, menu_item_id, lang.unwrap_or("fr"))
}

pub fn do_get_item_modifiers(
    state: &AppState,
    menu_item_id: i64,
    lang: &str,
) -> Result<Vec<ModifierGroup>, String> {
    let db = state.db.lock().map_err(errors::internal)?;
    get_modifier_groups(&db, menu_item_id, lang).map_err(errors::internal)
}

#[derive(Debug, Deserialize)]
pub struct AddWithModifiersInput {
    pub order_id: i64,
    pub menu_item_id: i64,
    pub quantity: i32,
    /// The options picked; an id given twice is that option twice (two miso
    /// soups in a set menu).
    pub modifier_ids: Vec<i64>,
}

/// An option as the line records it (`modifiers_json`).
#[derive(Debug, Serialize)]
pub(crate) struct Picked<'a> {
    pub id: i64,
    pub name: &'a str,
    /// Of one.
    pub price_cents: i64,
    /// How many times it was picked; left out when once.
    #[serde(skip_serializing_if = "is_one")]
    pub quantity: i64,
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde's skip_serializing_if gives a reference"
)]
fn is_one(quantity: &i64) -> bool {
    *quantity == 1
}

impl Picked<'_> {
    /// As the line's name shows it: "Soupe miso", or "2x Soupe miso" like
    /// the lines of an online order (`pos_hubrise::webshop`).
    fn label(&self) -> String {
        if self.quantity > 1 {
            format!("{}x {}", self.quantity, self.name)
        } else {
            self.name.to_string()
        }
    }
}

/// A product with options as the order takes it: named, priced, its options
/// recorded.
struct Composed {
    product: CatalogueLine,
    name: String,
    unit_price_cents: i64,
    modifiers_json: Option<String>,
}

/// Name and price `menu_item_id` with the options `ids`, checked against its
/// groups. `lang`: the establishment's language, fiscal names are in it.
fn compose(
    db: &rusqlite::Connection,
    (menu_item_id, ids): (i64, &[i64]),
    service: Service,
    lang: &str,
) -> Result<Composed, String> {
    let product = resolve_catalogue_line(db, menu_item_id, service, lang).map_err(|e| match e {
        rusqlite::Error::QueryReturnedNoRows => {
            errors::coded(errors::PRODUCT_UNAVAILABLE, &[("product", &menu_item_id)])
        }
        other => errors::internal(other),
    })?;
    if product.open_price {
        return Err(errors::hubrise::MODIFIER_OPEN_PRICE.into());
    }
    if product.sold_by_weight {
        return Err(errors::LINE_NEEDS_SCALE.into());
    }
    let groups = get_modifier_groups(db, menu_item_id, lang).map_err(errors::internal)?;
    let picked = pick(&groups, ids)?;
    let extra: i64 = picked.iter().map(|p| p.price_cents * p.quantity).sum();
    let name = if picked.is_empty() {
        product.name.clone()
    } else {
        let names: Vec<String> = picked.iter().map(Picked::label).collect();
        format!("{} ({})", product.name, names.join(", "))
    };
    let modifiers_json = (!picked.is_empty())
        .then(|| serde_json::to_string(&picked))
        .transpose()
        .map_err(errors::internal)?;
    Ok(Composed {
        name,
        unit_price_cents: product.price_cents + extra,
        modifiers_json,
        product,
    })
}

/// The establishment's language: the one of the fiscal names (see
/// `do_add_order_line`).
fn fiscal_language(state: &AppState) -> Result<&'static str, String> {
    let language = &state.config.lock().map_err(errors::internal)?.language;
    Ok(pos_fiscal::ticket::ReceiptLanguage::from_code(language).code())
}

/// The order `order_id`, open and not waiting for the FDM's answer.
fn open_order(db: &rusqlite::Connection, order_id: i64) -> Result<Order, String> {
    let order = pos_db::queries::orders::get_order(db, order_id).map_err(errors::internal)?;
    if order.status != OrderStatus::Open {
        return Err(errors::ORDER_NOT_OPEN.into());
    }
    super::order::unchanged_while_pending(db, order_id)?;
    Ok(order)
}

fn insert(
    db: &rusqlite::Connection,
    order_id: i64,
    menu_item_id: i64,
    (composed, quantity): (&Composed, i32),
) -> Result<OrderLine, String> {
    pos_db::queries::orders::add_order_line(
        db,
        pos_db::queries::orders::NewOrderLine {
            order_id,
            menu_item_id,
            quantity,
            unit_price_cents: composed.unit_price_cents,
            vat_code: composed.product.vat_code,
            name: &composed.name,
            modifiers_json: composed.modifiers_json.as_deref(),
            department_id: &composed.product.department_id,
            department_name: &composed.product.department_name,
        },
    )
    .map_err(errors::internal)
}

/// Add a product with its options: each group's choice count within
/// its minimum and maximum, every option one of the product's active
/// ones. The unit price is the product's plus its options'.
pub fn do_add_order_line_with_modifiers(
    state: &AppState,
    input: &AddWithModifiersInput,
) -> Result<OrderLine, String> {
    access::operator(state, Access::Staff)?;
    if input.quantity <= 0 {
        return Err(errors::QUANTITY_POSITIVE.into());
    }
    let lang = fiscal_language(state)?;
    let db = state.db.lock().map_err(errors::internal)?;
    add_with_modifiers_locked(&db, input, lang)
}

/// [`do_add_order_line_with_modifiers`] on the connection of the caller
/// (its transaction): the checks of the order and the options, then the
/// line. `lang`: the establishment's language.
pub(crate) fn add_with_modifiers_locked(
    db: &rusqlite::Connection,
    input: &AddWithModifiersInput,
    lang: &str,
) -> Result<OrderLine, String> {
    let order = open_order(db, input.order_id)?;
    super::sold_out::refuse_if_sold_out(db, input.menu_item_id)?;
    let service = Service::from(order.order_type == OrderType::Takeaway);
    let composed = compose(db, (input.menu_item_id, &input.modifier_ids), service, lang)?;
    insert(
        db,
        input.order_id,
        input.menu_item_id,
        (&composed, input.quantity),
    )
}

/// Change the options of a line ("Modifier", UX study 2026-12-22), in one
/// step instead of "Supprimer" then the whole product again. For the journal
/// and the FDM it is exactly that: the line is removed (a correction) and the
/// product is ordered again with the new options, same quantity, same kitchen
/// note. The same options change nothing. A product that sold out meanwhile
/// was ordered already: its options may still change.
///
/// Refused on a line whose options are not the till's to change (a weighed
/// bowl, an online order: `line_options_fixed`), on one with a price change
/// (`line_has_price_changes`) and, like a removal, when the total would fall
/// under what the card was charged.
pub fn do_change_line_modifiers(
    state: &AppState,
    line_id: i64,
    modifier_ids: &[i64],
) -> Result<OrderLine, String> {
    access::operator(state, Access::Staff)?;
    let lang = fiscal_language(state)?;
    let db = state.db.lock().map_err(errors::internal)?;
    let order_id = super::order::order_of_line(&db, line_id)?;
    let order = open_order(&db, order_id)?;
    let cart = pos_db::queries::orders::get_cart_lines(&db, order_id).map_err(errors::internal)?;
    let current = cart
        .into_iter()
        .find(|l| l.line.id == line_id)
        .ok_or(errors::LINE_NOT_FOUND)?;
    if current.online || current.line.is_weighed() || current.bowl_line_id.is_some() {
        return Err(errors::LINE_OPTIONS_FIXED.into());
    }
    if !current.price_changes.is_empty() {
        return Err(errors::LINE_HAS_PRICE_CHANGES.into());
    }
    let item = current.line.menu_item_id;
    let service = Service::from(order.order_type == OrderType::Takeaway);
    let composed = compose(&db, (item, modifier_ids), service, lang)?;
    if composed.modifiers_json == current.line.modifiers_json {
        return Ok(current.line);
    }
    let floor = super::eft::charged_floor(&db, order_id)?;
    let tx = db.unchecked_transaction().map_err(errors::internal)?;
    pos_db::queries::orders::remove_order_line(&tx, line_id).map_err(errors::internal)?;
    let line = insert(&tx, order_id, item, (&composed, current.line.quantity))?;
    if let Some(note) = &current.kitchen_note {
        pos_db::queries::orders::set_kitchen_note(&tx, line.id, Some(note))
            .map_err(errors::internal)?;
    }
    super::eft::keep_charged(&tx, order_id, floor)?;
    tx.commit().map_err(errors::internal)?;
    Ok(line)
}

/// The options `ids` names, in the menu's order, checked against the
/// product's groups. The same id several times counts as many choices.
pub(crate) fn pick<'a>(
    groups: &'a [ModifierGroup],
    ids: &[i64],
) -> Result<Vec<Picked<'a>>, String> {
    let mut wanted = std::collections::HashMap::<i64, i64>::new();
    for id in ids {
        let known = groups.iter().any(|g| g.options.iter().any(|o| o.id == *id));
        if !known {
            return Err(errors::coded(
                errors::hubrise::MODIFIER_UNKNOWN,
                &[("modifier", id)],
            ));
        }
        *wanted.entry(*id).or_default() += 1;
    }
    let mut picked = Vec::new();
    for group in groups {
        let chosen: Vec<_> = group
            .options
            .iter()
            .filter_map(|o| wanted.get(&o.id).map(|quantity| (o, *quantity)))
            .collect();
        let count: i64 = chosen.iter().map(|(_, quantity)| quantity).sum();
        if count < group.min || group.max.is_some_and(|max| count > max) {
            let max = group.max.map_or_else(|| "-".to_string(), |m| m.to_string());
            return Err(errors::coded(
                errors::hubrise::MODIFIER_COUNT,
                &[("group", &group.name), ("min", &group.min), ("max", &max)],
            ));
        }
        picked.extend(chosen.into_iter().map(|(o, quantity)| Picked {
            id: o.id,
            name: &o.name,
            price_cents: o.price_cents,
            quantity,
        }));
    }
    Ok(picked)
}
