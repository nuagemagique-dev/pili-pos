//! What a handheld shows: the menu, the tables, an order, and the revisions
//! that say when to ask again.

use std::collections::{BTreeMap, HashMap};

use pos_core::order::{OrderStatus, OrderType};
use pos_db::queries::{eft, menu as menu_db, orders};
use pos_lan_types::{
    ChangesReply, ErrorBody, MenuCategory, MenuProduct, MenuReply, Names, OptionGroup, OptionItem,
    OrderLineView, OrderView, PaymentSetup, Provider, StatusReply, TableBusy, TableCard,
    TableOrderReply, TablesReply, Zone, codes,
};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use super::{Caller, internal, language, refusal, sha256};
use crate::commands::access::Access;
use crate::commands::quick_notes::{KEY_QUICK_NOTES, QuickNotes};
use crate::commands::{fdm_monitor, owner_settings, slip_chinese, table_plan, tables as till};
use crate::state::AppState;

// ── Status and changes ─────────────────────────────────────────

pub(super) fn now() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

/// What the handhelds show and no table of the database holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LiveState {
    /// The order on the till's screen: its table is not to be touched.
    pub order_on_till: Option<i64>,
    /// The cached status, for display only.
    pub fdm_connected: bool,
    pub training: bool,
}

/// Cheap: no database, no network.
pub fn live_state(state: &AppState) -> LiveState {
    LiveState {
        order_on_till: state.session_rules.active_order(),
        fdm_connected: fdm_monitor::do_fdm_health(state)
            .ok()
            .flatten()
            .is_some_and(|health| health.connected),
        training: state.config.lock().is_ok_and(|c| c.training_mode),
    }
}

/// The body of `GET /changes` as of now. The server holds the poll until it
/// differs from what the client has.
pub fn changes(state: &AppState) -> Result<ChangesReply, ErrorBody> {
    let live = live_state(state);
    Ok(ChangesReply {
        tables_rev: build_tables(state)?.tables_rev,
        menu_rev: build_menu(state)?.menu_rev,
        server_time: now(),
        fdm_connected: live.fdm_connected,
        training: live.training,
    })
}

/// The payment provider the till's manager chose.
pub(super) fn payment_setup(db: &Connection) -> rusqlite::Result<PaymentSetup> {
    let settings = pos_db::handheld::settings(db)?;
    Ok(PaymentSetup {
        provider: match settings.provider.as_str() {
            // Stored by another build: this one has no simulator.
            "simulator" if cfg!(feature = "handheld-simulator") => Provider::Simulator,
            "worldline_tap" => Provider::WorldlineTap,
            _ => Provider::None,
        },
        accept_unvalidated: settings.accept_unvalidated,
    })
}

pub async fn status(state: &AppState, _caller: &Caller) -> Result<StatusReply, ErrorBody> {
    // Nobody logged in at the till since it started: nothing cached yet.
    if fdm_monitor::do_fdm_health(state)
        .map_err(internal)?
        .is_none()
    {
        fdm_monitor::check(state, fdm_monitor::Wake::No)
            .await
            .map_err(internal)?;
    }
    let live = live_state(state);
    let till_name = state
        .config
        .lock()
        .map_err(internal)?
        .restaurant_name
        .clone();
    let db = state.db.lock().map_err(internal)?;
    Ok(StatusReply {
        server_time: now(),
        till_name,
        training: live.training,
        fdm_connected: live.fdm_connected,
        payment: payment_setup(&db).map_err(internal)?,
    })
}

/// A short hash of `content`, equal for equal content.
fn revision(content: &impl Serialize) -> Result<String, ErrorBody> {
    let json = serde_json::to_vec(content).map_err(internal)?;
    Ok(hex::encode(&sha256(&json)[..8]))
}

// ── Menu ───────────────────────────────────────────────────────

pub fn menu(state: &AppState, caller: &Caller) -> Result<MenuReply, ErrorBody> {
    caller.actor(state, Access::Staff)?;
    build_menu(state)
}

/// The products a handheld can order, by category: those of the till's grid,
/// without what needs the till's scale or a price typed in.
fn orderable(
    db: &Connection,
    lang: &str,
) -> rusqlite::Result<impl Iterator<Item = pos_core::menu::MenuItem> + use<>> {
    Ok(menu_db::get_menu_items(db, None, lang)?
        .into_iter()
        .filter(|item| !item.sold_by_weight && !item.open_price))
}

/// The ids of [`orderable`].
pub(super) fn orderable_ids(
    db: &Connection,
    lang: &str,
) -> rusqlite::Result<std::collections::HashSet<i64>> {
    Ok(orderable(db, lang)?.map(|item| item.id).collect())
}

fn build_menu(state: &AppState) -> Result<MenuReply, ErrorBody> {
    let lang = language(state)?;
    let db = state.db.lock().map_err(internal)?;
    let texts = option_names(&db).map_err(internal)?;
    let mut by_category: HashMap<i64, Vec<MenuProduct>> = HashMap::new();
    for item in orderable(&db, lang).map_err(internal)? {
        let groups = if item.has_modifiers {
            option_groups(&db, item.id, lang, &texts).map_err(internal)?
        } else {
            Vec::new()
        };
        by_category
            .entry(item.category_id)
            .or_default()
            .push(MenuProduct {
                id: item.id,
                names: Names {
                    name: item.name,
                    fr: item.name_fr,
                    zh: item.name_zh,
                },
                code: item.code,
                price_cents: item.price_cents,
                sold_out: item.sold_out,
                groups,
            });
    }
    let categories = menu_db::get_categories(&db, lang)
        .map_err(internal)?
        .into_iter()
        .filter_map(|category| {
            Some(MenuCategory {
                products: by_category.remove(&category.id)?,
                id: category.id,
                names: Names {
                    name: category.name,
                    fr: category.name_fr,
                    zh: category.name_zh,
                },
                color: category.color,
            })
        })
        .collect();
    let quick_notes = owner_settings::get::<QuickNotes>(&db, KEY_QUICK_NOTES)
        .map_err(internal)?
        .notes
        .into_iter()
        .map(|name| Names {
            fr: None,
            zh: slip_chinese::note(&name),
            name,
        })
        .collect();
    let mut reply = MenuReply {
        menu_rev: String::new(),
        categories,
        quick_notes,
    };
    reply.menu_rev = revision(&reply)?;
    Ok(reply)
}

/// The French and Chinese names of the options and their groups, by entity,
/// id and language.
type OptionNames = HashMap<(String, i64, String), String>;

fn option_names(db: &Connection) -> rusqlite::Result<OptionNames> {
    db.prepare(
        "SELECT entity_type, entity_id, lang, value FROM translations
         WHERE entity_type IN ('modifier', 'modifier_group') AND field = 'name'
           AND lang IN ('fr', 'zh')",
    )?
    .query_map([], |r| Ok(((r.get(0)?, r.get(1)?, r.get(2)?), r.get(3)?)))?
    .collect()
}

#[cfg(feature = "hubrise")]
fn option_groups(
    db: &Connection,
    product: i64,
    lang: &str,
    texts: &OptionNames,
) -> rusqlite::Result<Vec<OptionGroup>> {
    let names = |entity: &str, id: i64, name: String| {
        let text = |lang: &str| {
            texts
                .get(&(entity.to_string(), id, lang.to_string()))
                .cloned()
        };
        Names {
            name,
            fr: text("fr"),
            zh: text("zh"),
        }
    };
    Ok(menu_db::get_modifier_groups(db, product, lang)?
        .into_iter()
        .map(|group| OptionGroup {
            id: group.id,
            names: names("modifier_group", group.id, group.name),
            min: group.min,
            max: group.max,
            options: group
                .options
                .into_iter()
                .map(|option| OptionItem {
                    id: option.id,
                    names: names("modifier", option.id, option.name),
                    price_cents: option.price_cents,
                })
                .collect(),
        })
        .collect())
}

/// Options come with the mirrored catalog.
#[cfg(not(feature = "hubrise"))]
fn option_groups(
    _: &Connection,
    _: i64,
    _: &str,
    _: &OptionNames,
) -> rusqlite::Result<Vec<OptionGroup>> {
    Ok(Vec::new())
}

// ── Tables ─────────────────────────────────────────────────────

pub fn tables(state: &AppState, caller: &Caller) -> Result<TablesReply, ErrorBody> {
    caller.actor(state, Access::Staff)?;
    build_tables(state)
}

fn build_tables(state: &AppState) -> Result<TablesReply, ErrorBody> {
    let listed = till::do_list_configured_tables(state).map_err(|e| refusal(&e))?;
    let mut zones: BTreeMap<String, Option<String>> = BTreeMap::new();
    for table in &listed {
        if let Some(zone) = &table.zone {
            zones.insert(zone.clone(), table.zone_name.clone());
        }
    }
    let on_till = state.session_rules.active_order();
    let db = state.db.lock().map_err(internal)?;
    let on_till_table = on_till
        .and_then(|id| orders::get_order(&db, id).ok())
        .and_then(|order| order.table_number);
    let open = eft::open(&db).map_err(internal)?;
    let tables = listed
        .into_iter()
        .map(|table| {
            let payment = |status| {
                open.iter()
                    .any(|p| Some(p.order_id) == table.order_id && p.status == status)
            };
            let busy = if payment(eft::Status::Unknown) {
                Some(TableBusy::PaymentUnknown)
            } else if payment(eft::Status::Sent) {
                Some(TableBusy::PaymentInProgress)
            } else if on_till_table == Some(table.table_number) {
                Some(TableBusy::OnTill)
            } else {
                None
            };
            TableCard {
                number: table.table_number,
                label: table.label,
                zone: table.zone,
                order_id: table.order_id,
                total_cents: table.total_cents,
                line_count: table.line_count,
                opened_at: table.opened_at,
                opened_by_initial: table.opened_by_initial,
                pre_bill_printed: table.pre_bill_printed,
                busy,
            }
        })
        .collect();
    drop(db);
    let mut reply = TablesReply {
        tables_rev: String::new(),
        zones: zones
            .into_iter()
            .map(|(letter, name)| Zone { letter, name })
            .collect(),
        tables,
    };
    reply.tables_rev = revision(&reply)?;
    Ok(reply)
}

/// The card of `table`, `not_found` when the till has no such table.
pub(super) fn card(state: &AppState, table: i32) -> Result<TableCard, ErrorBody> {
    build_tables(state)?
        .tables
        .into_iter()
        .find(|card| card.number == table)
        .ok_or_else(|| ErrorBody::new(codes::NOT_FOUND))
}

pub fn table_order(
    state: &AppState,
    caller: &Caller,
    table: i32,
) -> Result<TableOrderReply, ErrorBody> {
    caller.actor(state, Access::Staff)?;
    let card = card(state, table)?;
    let order = card
        .order_id
        .map(|order_id| order_view(state, order_id))
        .transpose()?;
    Ok(TableOrderReply { table: card, order })
}

// ── Orders ─────────────────────────────────────────────────────

/// An open table order, the only kind a handheld works on: a takeaway, an
/// online order and a closed order are `order_not_open`.
pub(super) fn open_table_order(
    db: &Connection,
    order_id: i64,
) -> Result<pos_core::order::Order, ErrorBody> {
    let closed = || ErrorBody::new(crate::commands::errors::ORDER_NOT_OPEN);
    let order = match orders::get_order(db, order_id) {
        Ok(order) => order,
        Err(rusqlite::Error::QueryReturnedNoRows) => return Err(closed()),
        Err(e) => return Err(internal(e)),
    };
    #[cfg(feature = "hubrise")]
    let online: bool = db
        .query_row(
            "SELECT hubrise_order_id IS NOT NULL FROM orders WHERE id = ?1",
            [order_id],
            |r| r.get(0),
        )
        .map_err(internal)?;
    #[cfg(not(feature = "hubrise"))]
    let online = false;
    if order.status != OrderStatus::Open || order.order_type != OrderType::DineIn || online {
        return Err(closed());
    }
    Ok(order)
}

/// `table_in_use_on_till` when the order is on the till's screen.
pub(super) fn refuse_on_till(
    state: &AppState,
    order_id: i64,
    table: Option<i32>,
) -> Result<(), ErrorBody> {
    if state.session_rules.active_order() == Some(order_id) {
        return Err(
            ErrorBody::new(codes::TABLE_IN_USE_ON_TILL).with("table", table.unwrap_or_default())
        );
    }
    Ok(())
}

/// Approved card payments of the order not yet in a sale.
pub(super) fn paid_cents(db: &Connection, order_id: i64) -> rusqlite::Result<i64> {
    Ok(eft::usable_for_order(db, order_id)?
        .iter()
        .map(|payment| payment.amount_cents)
        .sum())
}

pub(super) fn order_view(state: &AppState, order_id: i64) -> Result<OrderView, ErrorBody> {
    let zones = table_plan::zone_by_table(state).map_err(internal)?;
    let db = state.db.lock().map_err(internal)?;
    let order = orders::get_order(&db, order_id).map_err(internal)?;
    let table_number = order.table_number.unwrap_or_default();
    let lines = orders::get_cart_lines(&db, order_id)
        .map_err(internal)?
        .into_iter()
        .map(line_view)
        .collect();
    let paid = paid_cents(&db, order_id).map_err(internal)?;
    Ok(OrderView {
        order_id,
        table_number,
        label: pos_core::table_plan::label(
            zones.get(&table_number).map(String::as_str),
            i64::from(table_number),
        ),
        lines,
        total_cents: order.total_cents,
        paid_cents: paid,
        due_cents: order.total_cents.saturating_sub(paid),
        unregistered: order.status == OrderStatus::Open
            && !orders::get_unsent_order_entries(&db, order_id)
                .map_err(internal)?
                .is_empty(),
    })
}

/// An option as its line records it (`modifiers_json`).
#[derive(Deserialize)]
struct Picked {
    name: String,
    #[serde(default = "once")]
    quantity: i64,
}

fn once() -> i64 {
    1
}

/// The line's name is the product's, followed by its options in brackets:
/// the handheld shows them apart.
fn line_view(cart: orders::CartLine) -> OrderLineView {
    let total_cents = cart.line.line_total().saturating_add(cart.discount_cents);
    let line = cart.line;
    let picked: Vec<Picked> = line
        .modifiers_json
        .as_deref()
        .and_then(|json| serde_json::from_str(json).ok())
        .unwrap_or_default();
    let options: Vec<String> = picked
        .into_iter()
        .map(|option| {
            if option.quantity > 1 {
                format!("{}x {}", option.quantity, option.name)
            } else {
                option.name
            }
        })
        .collect();
    let suffix = format!(" ({})", options.join(", "));
    let (name, options) = match line.name.strip_suffix(&suffix) {
        Some(product) if !options.is_empty() => (product.to_string(), options),
        // A weighed bowl has its options beside its name; any other name is
        // shown as the ticket prints it.
        _ => (line.name.clone(), cart.bowl_options),
    };
    OrderLineView {
        line_id: line.id,
        product_id: line.menu_item_id,
        name,
        quantity: line.quantity,
        options,
        note: cart.kitchen_note,
        total_cents,
    }
}
