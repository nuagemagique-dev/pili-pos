#[cfg(feature = "hubrise")]
use std::collections::BTreeMap;

#[cfg(feature = "hubrise")]
use pos_core::config::SlipLanguage;
#[cfg(feature = "hubrise")]
use pos_fiscal::ticket::ReceiptLanguage;
#[cfg(feature = "hubrise")]
use pos_hubrise::pili_fields::PiliFields;
#[cfg(feature = "hubrise")]
use pos_hubrise_types::{Order, ServiceType};
#[cfg(feature = "hubrise")]
use pos_print::customer_slip::{CustomerInfo, CustomerLine, CustomerSlip, format_customer_slip};
#[cfg(feature = "hubrise")]
use pos_print::escpos::PaperWidth;
#[cfg(feature = "hubrise")]
use pos_print::kitchen_ticket::{KitchenItem, KitchenOption, KitchenTicket, format_kitchen_ticket};
#[cfg(feature = "hubrise")]
use pos_print::slip_text::ItemZh;
use pos_print::transport;
#[cfg(feature = "hubrise")]
use rusqlite::{OptionalExtension, params};

#[cfg(feature = "hubrise")]
use crate::commands::bar_slip::SlipOutcome;
#[cfg(feature = "hubrise")]
use crate::commands::errors;
use crate::commands::network_devices::{self, Role};
#[cfg(feature = "hubrise")]
use crate::commands::online_options::WebshopOption;
#[cfg(feature = "hubrise")]
use crate::commands::slip_chinese;
#[cfg(feature = "hubrise")]
use crate::commands::slip_printers::{Routing, Slip, Target};
use crate::state::AppState;

// There is deliberately no command to print a receipt or open the
// drawer on demand: an original ticket is printed once, by the command
// that signed it (a second print is a copy, event C, POS spec v2.2
// §8.1), and the drawer only opens through a signed event (a cash
// sale or refund, or the F event of `financial::open_drawer_fiscal`).

/// Check if the printer is reachable.
pub async fn do_check_printer(state: &AppState) -> Result<bool, String> {
    let printer_address = state
        .config
        .lock()
        .map_err(|e| e.to_string())?
        .printer_address
        .clone();

    match printer_address {
        Some(address) => {
            let printer = transport::TcpPrinter::new(&address)
                .with_status_timeout(state.timers.printer_status_read);
            let answers = printer.ping().await;
            network_devices::note(state, Role::TicketPrinter, &address, answers);
            Ok(answers)
        }
        None => Ok(false),
    }
}

/// Check if the bar / kitchen printer is reachable. `None` when the
/// terminal has no separate kitchen printer (slips go to the ticket
/// printer) or when the kitchen printing is switched off
/// (`kitchen_printing`), so the header can leave its light out. With a list
/// of printers (`slip_printers`), true when they all answer.
pub async fn do_check_kitchen_printer(state: &AppState) -> Result<Option<bool>, String> {
    if !super::kitchen_printing::enabled(state) {
        return Ok(None);
    }
    let listed = super::slip_printers::do_check_slip_printers(state).await?;
    if !listed.is_empty() {
        return Ok(Some(listed.iter().all(|p| p.connected)));
    }
    let address = state
        .config
        .lock()
        .map_err(|e| e.to_string())?
        .kitchen_printer_address
        .clone();
    match address {
        Some(address) => {
            let answers = transport::TcpPrinter::new(&address).ping().await;
            network_devices::note(state, Role::KitchenPrinter, &address, answers);
            Ok(Some(answers))
        }
        None => Ok(None),
    }
}

// ── Webshop (non-fiscal) tickets ──────────────────────────────────
//
// Everything below is HubRise/webshop-specific (loads orders from
// `raw_hubrise_json` and emits non-fiscal kitchen/customer slips).
// The certification build includes the `hubrise` feature; these
// commands are refused while the installation's switch is off.

#[cfg(feature = "hubrise")]
/// Canonical "Printer not configured" error string. The UI maps
/// this to an i18n toast so it can present a friendly message
/// without parsing transport errors.
const ERR_PRINTER_NOT_CONFIGURED: &str = crate::commands::errors::PRINTER_NOT_CONFIGURED;

/// Load and deserialize the stored `HubRise` Order JSON for a local
/// `orders.id`. Returns the printer-ready payload or a user-facing
/// error message on failure.
#[cfg(feature = "hubrise")]
fn load_webshop_order(state: &AppState, order_id: i64) -> Result<Order, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    let raw: Option<String> = db
        .query_row(
            "SELECT raw_hubrise_json FROM orders WHERE id = ?1 AND hubrise_order_id IS NOT NULL",
            params![order_id],
            |row| row.get(0),
        )
        .map_err(|e| e.to_string())?;
    let raw = raw.ok_or_else(|| "order has no HubRise payload".to_string())?;
    serde_json::from_str::<Order>(&raw).map_err(|e| e.to_string())
}

/// What pili-api says apart from the order's note: the extras, the cash.
#[cfg(feature = "hubrise")]
fn pili_fields(order: &Order) -> PiliFields {
    order
        .custom_fields
        .as_ref()
        .and_then(|fields| fields.get("pili"))
        .and_then(|pili| serde_json::from_value(pili.clone()).ok())
        .unwrap_or_default()
}

/// Whether a platform sent the order, and whether it is still to be paid.
#[cfg(feature = "hubrise")]
fn platform_and_unpaid(state: &AppState, order_id: i64) -> Result<(bool, bool), String> {
    let db = state.db.lock().map_err(errors::internal)?;
    let ws = pos_hubrise::webshop::load(&db, order_id).map_err(errors::internal)?;
    Ok(ws.map_or((false, false), |ws| {
        (
            ws.channel_kind.as_deref() == Some("platform"),
            ws.payment_mode.as_deref() == Some("unpaid") && ws.fiscal_state != "signed_n",
        )
    }))
}

/// Pull the configured printer address from `AppState.config` or
/// return the canonical not-configured error.
#[cfg(feature = "hubrise")]
fn printer_address(state: &AppState) -> Result<(String, PaperWidth), String> {
    let config = state.config.lock().map_err(|e| e.to_string())?;
    let address = config
        .printer_address
        .clone()
        .ok_or_else(|| ERR_PRINTER_NOT_CONFIGURED.to_string())?;
    let paper = config.paper_for(&address);
    Ok((address, paper))
}

/// Map the stored `HubRise` `service_type` to a French label for
/// printing. Matches the labels used on the POS cards.
#[cfg(feature = "hubrise")]
fn service_type_label(svc: Option<ServiceType>) -> String {
    match svc {
        Some(ServiceType::Delivery) => "Livraison",
        Some(ServiceType::Collection) => "A emporter",
        Some(ServiceType::EatIn) => "Sur place",
        None => "-",
    }
    .to_string()
}

/// The order number the customer and the driver give, or the first 8
/// chars of our own order id for an order that came without one.
#[cfg(feature = "hubrise")]
fn short_ref(order: &Order) -> String {
    super::hubrise::customer_order_number(order.ref_.as_deref(), order.collection_code.as_deref())
        .unwrap_or_else(|| order.id.chars().take(8).collect())
}

/// "HH:MM" in Brussels time of an RFC3339 timestamp (`HubRise` sends UTC),
/// or None on failure.
#[cfg(feature = "hubrise")]
fn hhmm_from_rfc3339(rfc3339: &str) -> Option<String> {
    // Parsed, not byte-sliced: a multibyte HubRise value must not panic.
    chrono::DateTime::parse_from_rfc3339(rfc3339).ok().map(|t| {
        t.with_timezone(&chrono_tz::Europe::Brussels)
            .format("%H:%M")
            .to_string()
    })
}

/// Note whether the kitchen slip of an online order is still owed:
/// `Some("missing")` when it did not come out, `None` when it did. The
/// board shows it; a write that fails is logged only.
#[cfg(feature = "hubrise")]
pub(crate) fn set_kitchen_slip(state: &AppState, order_id: i64, owed: Option<&str>) {
    let Ok(db) = state.db.lock() else { return };
    if let Err(err) = db.execute(
        "UPDATE webshop_orders SET kitchen_slip = ?2 WHERE order_id = ?1",
        params![order_id, owed],
    ) {
        tracing::warn!(%err, order_id, "kitchen slip state not stored");
    }
}

/// Print a kitchen ticket (items + options + notes, non-fiscal).
///
/// Reprint a kitchen ticket: a logged-in staff member, integration on.
#[cfg(feature = "hubrise")]
pub async fn do_print_webshop_kitchen(state: &AppState, order_id: i64) -> Result<(), String> {
    crate::commands::integrations::require_hubrise(state)?;
    crate::commands::access::operator(state, crate::commands::access::Access::Staff)?;
    print_webshop_kitchen_ticket(state, order_id).await
}

/// The kitchen ticket of an online order (also printed when it is
/// accepted): one per printer of the list (`slip_printers`), each with its
/// own products. A product the menu does not know goes to the first one.
///
/// The order keeps whether its slip is out ([`set_kitchen_slip`]): printed,
/// or not wanted (no printer set, kitchen printing off), nothing is owed.
/// Slips of the order still waiting from an earlier try are replaced.
#[cfg(feature = "hubrise")]
pub(crate) async fn print_webshop_kitchen_ticket(
    state: &AppState,
    order_id: i64,
) -> Result<(), String> {
    if let Ok(mut failed) = state.failed_slips.lock() {
        failed.drop_online_order(order_id);
    }
    let printed = send_kitchen_ticket(state, order_id).await;
    let owed = match &printed {
        Err(e) if e != ERR_PRINTER_NOT_CONFIGURED => Some("missing"),
        _ => None,
    };
    set_kitchen_slip(state, order_id, owed);
    printed
}

#[cfg(feature = "hubrise")]
async fn send_kitchen_ticket(state: &AppState, order_id: i64) -> Result<(), String> {
    // Kitchen printing switched off: the order reaches the kitchen another way.
    if !super::kitchen_printing::enabled(state) {
        return Ok(());
    }
    let order = load_webshop_order(state, order_id)?;
    let pili = pili_fields(&order);
    let config = state.config.lock().map_err(|e| e.to_string())?.clone();

    let mut by_printer: BTreeMap<Target, Vec<KitchenItem>> = BTreeMap::new();
    {
        let db = state.db.lock().map_err(|e| e.to_string())?;
        let routing = Routing::load(&db, &config, config.printer_address.as_deref());
        for it in &order.items {
            let product = it
                .sku_ref
                .as_deref()
                .and_then(|sku| pos_hubrise::webshop::product_id(&db, sku).ok().flatten());
            let target = routing
                .target(&db, product)
                .ok_or(ERR_PRINTER_NOT_CONFIGURED)?;
            let mut zh = if target.language == SlipLanguage::Ticket {
                ItemZh::default()
            } else {
                let keys: Vec<_> = it.options.iter().map(|o| o.ref_.clone()).collect();
                slip_chinese::online_item(&db, product, &keys)
            };
            let mut names_zh = std::mem::take(&mut zh.options).into_iter();
            let options = it
                .options
                .iter()
                .map(|o| {
                    let option = WebshopOption {
                        name: o.name.clone(),
                        name_zh: names_zh.next().flatten(),
                        quantity: o.quantity.into(),
                        removed: o.removed,
                    }
                    .tidied();
                    KitchenOption {
                        name: option.name,
                        name_zh: option.name_zh,
                        quantity: option.quantity,
                        removed: option.removed,
                    }
                })
                .collect();
            by_printer.entry(target).or_default().push(KitchenItem {
                quantity: it.quantity.parse::<i64>().unwrap_or(1),
                product_name: it.product_name.clone(),
                options,
                notes: it.customer_notes.clone(),
                zh,
            });
        }
    }

    let source = order.channel.clone().unwrap_or_else(|| "Web".to_string());
    let label = format!("{source} {}", short_ref(&order));
    let time = pos_fiscal::event::now_in_belgium()
        .format("%H:%M")
        .to_string();
    let slips = by_printer
        .into_iter()
        .map(|(target, items)| {
            let ticket = KitchenTicket {
                source: source.clone(),
                service_type: service_type_label(order.service_type),
                short_ref: short_ref(&order),
                ready_at: order
                    .confirmed_time
                    .as_deref()
                    .or(order.expected_time.as_deref())
                    .and_then(hhmm_from_rfc3339),
                items,
                order_notes: pili.comment(order.customer_notes.as_deref()),
                extras: pili
                    .extras
                    .iter()
                    .map(|extra| {
                        let label = extra.label();
                        (label.name, label.name_zh)
                    })
                    .collect(),
                lang: ReceiptLanguage::from_code(&config.language),
                language: target.language,
            };
            Slip {
                label: label.clone(),
                time: time.clone(),
                bytes: format_kitchen_ticket(&ticket, target.paper()),
                note_lines: Vec::new(),
                online_order: Some(order_id),
                target,
            }
        })
        .collect();
    match super::bar_slip::send_all(state, slips).await {
        SlipOutcome::Failed => Err(crate::commands::errors::SLIP_NOT_PRINTED.to_string()),
        _ => Ok(()),
    }
}

/// The article rows and the total of an online order's customer slip, read
/// from its archived signed event: the sale N, or the P of an order still to
/// be collected. The options, their price, the charges and the discounts are
/// on it, so the rows add up to the total like those of the VAT ticket.
#[cfg(feature = "hubrise")]
fn signed_slip_lines(state: &AppState, order_id: i64) -> Result<(Vec<CustomerLine>, i64), String> {
    use pos_core::money::{cents_from_eur, round_to_i64};

    let archived: Option<String> = {
        let db = state.db.lock().map_err(errors::internal)?;
        db.query_row(
            "SELECT e.event_data_json FROM webshop_orders w
             JOIN fiscal_events e ON e.id = COALESCE(w.n_event_id, w.p_event_id)
             WHERE w.order_id = ?1",
            params![order_id],
            |r| r.get(0),
        )
        .optional()
        .map_err(errors::internal)?
    };
    let archived = archived.ok_or(errors::EVENT_NOT_FOUND)?;
    let request: serde_json::Value = serde_json::from_str(&archived).map_err(errors::internal)?;
    let total = errors::archived_cents(
        &request["transaction"]["transactionTotal"],
        "transactionTotal",
    )?;
    let lines = pos_fiscal::ticket::signed_ticket_lines(&request)
        .ok_or_else(|| errors::internal("archived transaction"))?
        .into_iter()
        .map(|line| CustomerLine {
            quantity: round_to_i64(line.quantity),
            product_name: line.description,
            line_total_cents: cents_from_eur(line.total),
        })
        .collect();
    Ok((lines, total))
}

/// Print a customer slip (items + total + customer, non-fiscal).
///
/// Print a customer slip: a logged-in staff member, integration on.
#[cfg(feature = "hubrise")]
pub async fn do_print_webshop_customer(state: &AppState, order_id: i64) -> Result<(), String> {
    crate::commands::integrations::require_hubrise(state)?;
    crate::commands::access::operator(state, crate::commands::access::Access::Staff)?;
    let order = load_webshop_order(state, order_id)?;
    let (address, paper) = printer_address(state)?;

    // Restaurant header pulled from AppState.config (configured in
    // `state.rs` at POS boot).
    let (restaurant_name, restaurant_address, lang) = {
        let cfg = state.config.lock().map_err(|e| e.to_string())?;
        (
            cfg.restaurant_name.clone(),
            cfg.restaurant_address.clone(),
            ReceiptLanguage::from_code(&cfg.language),
        )
    };

    let (lines, total_cents) = signed_slip_lines(state, order_id)?;
    let pili = pili_fields(&order);
    let (platform, unpaid) = platform_and_unpaid(state, order_id)?;

    let customer = order
        .customer
        .as_ref()
        .map(|c| {
            let name = match (&c.first_name, &c.last_name) {
                (Some(f), Some(l)) => Some(format!("{f} {l}")),
                (Some(f), None) => Some(f.clone()),
                (None, Some(l)) => Some(l.clone()),
                (None, None) => None,
            };
            CustomerInfo {
                name,
                phone: c.phone.clone(),
                phone_access_code: c.phone_access_code.clone(),
                phone_is_support: platform,
                address_1: c.address_1.clone(),
                address_2: c.address_2.clone(),
                postal_code: c.postal_code.clone(),
                city: c.city.clone(),
                delivery_notes: c.delivery_notes.clone(),
            }
        })
        .unwrap_or_default();

    let printed_at = pos_fiscal::event::now_in_belgium()
        .format("%Y-%m-%d %H:%M")
        .to_string();

    let slip = CustomerSlip {
        restaurant_name,
        restaurant_address,
        printed_at,
        source: order.channel.clone().unwrap_or_else(|| "Web".to_string()),
        service_type: service_type_label(order.service_type),
        short_ref: short_ref(&order),
        lines,
        total_cents,
        extras: pili.extras.iter().map(|e| e.label().name).collect(),
        cash: pili
            .cash_tendered_cents
            .filter(|_| unpaid)
            .and_then(|tendered| {
                let change = super::hubrise::cash_change(tendered, total_cents)?;
                Some((tendered, change))
            }),
        customer,
        driver_pickup_url: order.driver_pickup_url.clone(),
        lang,
    };

    let bytes = format_customer_slip(&slip, paper);
    transport::send_to_printer_with(&address, &bytes, state.timers.printer_status_read)
        .await
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[cfg(all(test, feature = "hubrise"))]
mod tests {
    use super::{Order, hhmm_from_rfc3339, short_ref};

    #[test]
    fn a_slip_carries_the_number_the_customer_knows() {
        let order = |fields: serde_json::Value| -> Order {
            let mut body = serde_json::json!({
                "id": "ord_01HXYZ",
                "location_id": "loc",
                "status": "new",
                "created_at": "2026-04-11T09:30:00Z",
            });
            body.as_object_mut()
                .unwrap()
                .extend(fields.as_object().unwrap().clone());
            serde_json::from_value(body).unwrap()
        };
        let both = order(serde_json::json!({ "ref": "4821", "collection_code": "C7" }));
        assert_eq!(short_ref(&both), "4821");
        let code = order(serde_json::json!({ "ref": " ", "collection_code": "C7" }));
        assert_eq!(short_ref(&code), "C7");
        assert_eq!(short_ref(&order(serde_json::json!({}))), "ord_01HX");
    }

    #[test]
    fn a_ready_time_prints_in_brussels_time() {
        // Summer (UTC+2) and winter (UTC+1), whatever offset was sent.
        assert_eq!(
            hhmm_from_rfc3339("2026-04-11T09:30:00Z").as_deref(),
            Some("11:30")
        );
        assert_eq!(
            hhmm_from_rfc3339("2026-01-11T09:30:00Z").as_deref(),
            Some("10:30")
        );
        assert_eq!(
            hhmm_from_rfc3339("2026-04-11T13:30:00+04:00").as_deref(),
            Some("11:30")
        );
        assert_eq!(hhmm_from_rfc3339("11:30"), None);
    }
}
