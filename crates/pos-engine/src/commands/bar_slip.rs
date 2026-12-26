//! Bar / kitchen order slip, printed once the order lines it carries
//! have been signed (table order P, or the sale N of a direct sale).
//!
//! The slip lists only the lines just transmitted, corrections
//! included, for the products flagged `kitchen_printer`. It is not a
//! fiscal document: a printer failure never undoes the signing, the
//! caller reports the outcome to the UI instead.
//!
//! A line's kitchen note (migration 31) prints under its item; a note
//! changed after its line went to the kitchen prints on its own note
//! slip. The note is local: it never reaches a fiscal message.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use serde::Serialize;

use pos_core::config::{PosConfig, SlipLanguage};
use pos_core::order::OrderLine;
use pos_fiscal::event::now_in_belgium;
use pos_fiscal::ticket::ReceiptLanguage;
use pos_print::bar_ticket::{
    BarItem, BarTicket, NoteSlip, TakeawayMark, TransferSlip, format_bar_ticket, format_note_slip,
    format_transfer_slip, reprint_heading,
};
use pos_print::slip_text::ItemZh;

use crate::commands::slip_chinese;
use crate::commands::slip_printers::{self, Routing, Slip, Target};
use crate::state::AppState;

/// What became of the slip.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SlipOutcome {
    Printed,
    /// No new line for the bar or kitchen.
    NothingToPrint,
    /// Neither `kitchen_printer_address` nor `printer_address` is set.
    NoPrinter,
    Failed,
}

/// The printer the slip goes to: the kitchen printer, else the ticket
/// printer.
fn slip_printer(config: &PosConfig) -> Option<&str> {
    config
        .kitchen_printer_address
        .as_deref()
        .or(config.printer_address.as_deref())
        .filter(|addr| !addr.is_empty())
}

/// One line of a slip.
#[derive(Debug, Clone)]
pub(crate) struct SlipItem {
    pub quantity: i32,
    pub name: String,
    /// The line's kitchen note, printed under the item (migration 31).
    pub note: Option<String>,
    /// The line whose note this item carries: its note is marked printed
    /// once the slip is.
    pub note_line: Option<i64>,
    /// The order line the item stands for, when known: a weighed bowl's
    /// options and option lines are found by it ([`fold_bowls`]).
    pub line_id: Option<i64>,
    /// The product, which decides the printer.
    pub menu_item_id: i64,
    /// Printed under the item: the options picked with a weighed bowl.
    pub options: Vec<String>,
    /// The same in Chinese, for a printer that prints it.
    pub zh: ItemZh,
}

/// A weighed bowl prints as one block: the options picked with it under
/// it, and the items of its paid option lines (its broth, signed as lines
/// of their own) folded into it. An option
/// line whose bowl is not on the slip prints on its own.
fn fold_bowls(db: &rusqlite::Connection, items: Vec<SlipItem>) -> Vec<SlipItem> {
    let bowl_of = |line: i64| {
        pos_db::queries::bowls::bowl_of(db, line).unwrap_or_else(|err| {
            tracing::warn!(%err, line, "bowl link unreadable");
            None
        })
    };
    let bowls: Vec<Option<i64>> = items.iter().map(|i| i.line_id.and_then(bowl_of)).collect();
    let mut folded = vec![false; items.len()];
    for (k, bowl) in bowls.iter().enumerate() {
        let Some(bowl) = bowl else { continue };
        let ordering = items[k].quantity > 0;
        folded[k] = items
            .iter()
            .any(|i| i.line_id == Some(*bowl) && (i.quantity > 0) == ordering);
    }
    items
        .into_iter()
        .zip(folded)
        .filter(|(_, f)| !f)
        .map(|(mut item, _)| {
            if item.quantity > 0
                && let Some(line) = item.line_id
            {
                item.options =
                    pos_db::queries::bowls::bowl_option_names(db, line).unwrap_or_else(|err| {
                        tracing::warn!(%err, line, "bowl options unreadable");
                        Vec::new()
                    });
            }
            item
        })
        .collect()
}

/// Print the slip for `entries`, the order entries just signed.
pub(crate) async fn print_bar_slip(
    state: &AppState,
    config: &PosConfig,
    operator_insz: &str,
    table: Option<i32>,
    entries: &[OrderLine],
) -> SlipOutcome {
    let items: Vec<SlipItem> = {
        let Ok(db) = state.db.lock() else {
            return SlipOutcome::Failed;
        };
        // The entries of a PRICE_CHANGE pair (a till discount) order
        // nothing: they never print.
        #[cfg(feature = "hubrise")]
        let price_changes = entries
            .first()
            .map(|e| pos_db::queries::till_discounts::price_change_entry_ids(&db, e.order_id))
            .transpose()
            .unwrap_or_else(|err| {
                tracing::warn!(%err, "price change entries unreadable");
                None
            })
            .unwrap_or_default();
        #[cfg(not(feature = "hubrise"))]
        let price_changes = std::collections::BTreeSet::<i64>::new();
        let notes = pos_db::queries::orders::entry_notes(
            &db,
            &entries.iter().map(|e| e.id).collect::<Vec<_>>(),
        )
        .unwrap_or_else(|err| {
            tracing::warn!(%err, "kitchen notes unreadable");
            std::collections::BTreeMap::default()
        });
        let items: Vec<SlipItem> = entries
            .iter()
            .filter(|e| e.quantity != 0)
            .filter(|e| !price_changes.contains(&e.id))
            .filter(|e| {
                pos_db::queries::menu::sends_to_kitchen(&db, e.menu_item_id).unwrap_or_else(|err| {
                    tracing::warn!(%err, menu_item_id = e.menu_item_id, "kitchen flag unreadable");
                    true
                })
            })
            .map(|e| {
                // A correction (negative quantity) prints without a note.
                let (note_line, note) = notes
                    .get(&e.id)
                    .filter(|_| e.quantity > 0)
                    .and_then(|(line_id, note)| note.clone().map(|n| (Some(*line_id), Some(n))))
                    .unwrap_or((None, None));
                SlipItem {
                    quantity: e.quantity,
                    name: e.name.clone(),
                    note,
                    note_line,
                    line_id: notes.get(&e.id).map(|(line_id, _)| *line_id),
                    menu_item_id: e.menu_item_id,
                    options: Vec::new(),
                    zh: ItemZh::default(),
                }
            })
            .collect();
        fold_bowls(&db, items)
    };
    print_items(
        state,
        config,
        operator_insz,
        table,
        items,
        entries.first().map(|e| e.order_id),
    )
    .await
}

/// Print a slip made of `items`. `NothingToPrint` for no item, `NoPrinter`
/// without an address; the notes count as printed only when the printer
/// reports it ready. `order` is the order the slip is for: a numbered
/// takeaway's slip carries its number and the customer name (local data,
/// UX audit T2).
async fn print_items(
    state: &AppState,
    config: &PosConfig,
    operator_insz: &str,
    table: Option<i32>,
    items: Vec<SlipItem>,
    order: Option<i64>,
) -> SlipOutcome {
    if items.is_empty() {
        return SlipOutcome::NothingToPrint;
    }
    // Kitchen printing switched off: the lines are handled without a slip,
    // so switching it back on never prints what the kitchen already got.
    if !super::kitchen_printing::enabled(state) {
        let noted_lines: Vec<i64> = items.iter().filter_map(|i| i.note_line).collect();
        mark_notes_printed(state, &noted_lines);
        return SlipOutcome::NothingToPrint;
    }
    let mut by_printer: BTreeMap<Target, Vec<SlipItem>> = BTreeMap::new();
    {
        let Ok(db) = state.db.lock() else {
            return SlipOutcome::Failed;
        };
        let routing = Routing::load(&db, config, slip_printer(config));
        for mut item in items {
            let Some(target) = routing.target(&db, Some(item.menu_item_id)) else {
                return SlipOutcome::NoPrinter;
            };
            if target.language != SlipLanguage::Ticket {
                item.zh =
                    slip_chinese::item(&db, item.menu_item_id, item.line_id, item.note.as_deref());
            }
            by_printer.entry(target).or_default().push(item);
        }
    }

    let zone = table.and_then(|n| super::table_plan::zone_of(state, n));
    let takeaway = takeaway_mark(state, table, order);
    let operator = super::operator_name(state, operator_insz);
    let now = now_in_belgium();
    let slips = by_printer
        .into_iter()
        .map(|(target, items)| {
            let ticket = BarTicket {
                date_time: now.format("%d/%m/%Y %H:%M:%S").to_string(),
                operator: operator.clone(),
                table,
                table_zone: zone.clone(),
                takeaway: takeaway.clone(),
                items: items
                    .iter()
                    .map(|i| BarItem {
                        quantity: i.quantity,
                        name: i.name.clone(),
                        note: i.note.clone(),
                        options: i.options.clone(),
                        zh: i.zh.clone(),
                    })
                    .collect(),
                language: target.language,
                lang: ReceiptLanguage::from_code(&config.language),
                is_training: config.training_mode,
            };
            Slip {
                label: slip_label(table, zone.as_deref(), takeaway.as_ref()),
                time: now.format("%H:%M").to_string(),
                bytes: format_bar_ticket(&ticket, target.paper()),
                note_lines: items.iter().filter_map(|i| i.note_line).collect(),
                online_order: None,
                target,
            }
        })
        .collect();
    send_all(state, slips).await
}

/// What the staff looks for in the list of failed slips: "A-19", "E-61".
/// Empty for a direct sale without a number.
fn slip_label(table: Option<i32>, zone: Option<&str>, takeaway: Option<&TakeawayMark>) -> String {
    match (table, zone, takeaway) {
        (Some(n), Some(zone), _) => format!("{zone}-{n}"),
        (Some(n), None, _) => n.to_string(),
        (None, _, Some(mark)) => mark.label.clone(),
        (None, _, None) => String::new(),
    }
}

/// The number and the customer of a numbered takeaway, for its slip; `None`
/// for a table (a table slip never changes) and for an order without a tag.
fn takeaway_mark(state: &AppState, table: Option<i32>, order: Option<i64>) -> Option<TakeawayMark> {
    let order = order.filter(|_| table.is_none())?;
    let db = state.db.lock().ok()?;
    super::takeaway::slip_mark(&db, order)
}

/// The notes of `line_ids` have reached the kitchen.
fn mark_notes_printed(state: &AppState, line_ids: &[i64]) {
    if line_ids.is_empty() {
        return;
    }
    let Ok(db) = state.db.lock() else { return };
    for line_id in line_ids {
        if let Err(err) = pos_db::queries::orders::mark_kitchen_note_printed(&db, *line_id) {
            tracing::warn!(%err, line_id, "kitchen note print mark not stored");
        }
    }
}

/// Print the slip of a note changed after its line went to the
/// kitchen: the product, the new note or the removal; no quantity, no
/// amount. On `Printed` the line's printed copy follows the note, so
/// confirming an unchanged note again prints nothing.
pub(crate) async fn print_note_slip(
    state: &AppState,
    config: &PosConfig,
    operator_insz: &str,
    line_id: i64,
    table: Option<i32>,
    product_name: &str,
    note: Option<&str>,
) -> SlipOutcome {
    if !super::kitchen_printing::enabled(state) {
        mark_notes_printed(state, &[line_id]);
        return SlipOutcome::NothingToPrint;
    }
    let (order, target, zh) = {
        let Ok(db) = state.db.lock() else {
            return SlipOutcome::Failed;
        };
        let line = pos_db::queries::orders::note_target(&db, line_id).ok();
        let target = Routing::load(&db, config, slip_printer(config))
            .target(&db, line.as_ref().map(|t| t.menu_item_id));
        let zh = match (&target, &line) {
            (Some(target), Some(line)) if target.language != SlipLanguage::Ticket => {
                slip_chinese::item(&db, line.menu_item_id, Some(line_id), note)
            }
            _ => ItemZh::default(),
        };
        (line.map(|t| t.order_id), target, zh)
    };
    let Some(target) = target else {
        return SlipOutcome::NoPrinter;
    };
    let slip = NoteSlip {
        date_time: now_in_belgium().format("%d/%m/%Y %H:%M:%S").to_string(),
        operator: super::operator_name(state, operator_insz),
        table,
        table_zone: table.and_then(|n| super::table_plan::zone_of(state, n)),
        takeaway: takeaway_mark(state, table, order),
        product_name: product_name.to_string(),
        note: note.map(str::to_string),
        zh,
        language: target.language,
        lang: ReceiptLanguage::from_code(&config.language),
        is_training: config.training_mode,
    };
    let slip = Slip {
        label: slip_label(table, slip.table_zone.as_deref(), slip.takeaway.as_ref()),
        time: now_in_belgium().format("%H:%M").to_string(),
        bytes: format_note_slip(&slip, target.paper()),
        note_lines: vec![line_id],
        online_order: None,
        target,
    };
    send_all(state, vec![slip]).await
}

/// Print the notice that the order of table `from_table` moved to
/// `to_table`: no item, no amount, the kitchen only learns where the
/// dishes go. It comes out of every printer that got something of the order
/// (`order_id`).
pub(crate) async fn print_transfer_slip(
    state: &AppState,
    config: &PosConfig,
    operator_insz: &str,
    order_id: i64,
    from_table: i32,
    to_table: i32,
) -> SlipOutcome {
    if !super::kitchen_printing::enabled(state) {
        return SlipOutcome::NothingToPrint;
    }
    let targets = {
        let Ok(db) = state.db.lock() else {
            return SlipOutcome::Failed;
        };
        let routing = Routing::load(&db, config, slip_printer(config));
        if routing.targets().is_empty() {
            return SlipOutcome::NoPrinter;
        }
        if routing.is_listed() {
            order_targets(&db, &routing, order_id).unwrap_or_else(|err| {
                tracing::warn!(%err, order_id, "printers of the moved order unreadable");
                routing.targets().iter().cloned().collect()
            })
        } else {
            routing.targets().iter().cloned().collect()
        }
    };
    if targets.is_empty() {
        return SlipOutcome::NothingToPrint;
    }
    let now = now_in_belgium();
    let mut slip = TransferSlip {
        date_time: now.format("%d/%m/%Y %H:%M:%S").to_string(),
        operator: super::operator_name(state, operator_insz),
        from_table,
        to_table,
        from_zone: super::table_plan::zone_of(state, from_table),
        to_zone: super::table_plan::zone_of(state, to_table),
        language: SlipLanguage::Ticket,
        lang: ReceiptLanguage::from_code(&config.language),
        is_training: config.training_mode,
    };
    let slips = targets
        .into_iter()
        .map(|target| Slip {
            label: slip_label(Some(to_table), slip.to_zone.as_deref(), None),
            time: now.format("%H:%M").to_string(),
            bytes: {
                slip.language = target.language;
                format_transfer_slip(&slip, target.paper())
            },
            note_lines: Vec::new(),
            online_order: None,
            target,
        })
        .collect();
    send_all(state, slips).await
}

/// The printers of the kitchen products of an order.
fn order_targets(
    db: &rusqlite::Connection,
    routing: &Routing,
    order_id: i64,
) -> rusqlite::Result<BTreeSet<Target>> {
    let mut products = db.prepare(
        "SELECT DISTINCT l.menu_item_id FROM order_lines l
         JOIN menu_items m ON m.id = l.menu_item_id
         WHERE l.order_id = ?1 AND m.kitchen_printer = 1",
    )?;
    let products = products.query_map([order_id], |r| r.get::<_, i64>(0))?;
    let mut targets = BTreeSet::new();
    for product in products {
        targets.extend(routing.target(db, Some(product?)));
    }
    Ok(targets)
}

/// Send the slips, all printers at once: one that is down never holds up the
/// others. Slips of one address follow each other, a printer takes one
/// connection at a time. A slip that did not come out joins the failed ones.
/// `Failed` as soon as one of them did not print.
pub(crate) async fn send_all(state: &AppState, slips: Vec<Slip>) -> SlipOutcome {
    if slips.is_empty() {
        return SlipOutcome::NothingToPrint;
    }
    let timeout = state.timers.printer_status_read;
    let mut by_address: BTreeMap<String, Vec<Slip>> = BTreeMap::new();
    for slip in slips {
        by_address
            .entry(slip.target.address.clone())
            .or_default()
            .push(slip);
    }
    let sends: Vec<_> = by_address
        .into_iter()
        .map(|(address, slips)| {
            let jobs: Vec<Vec<u8>> = slips.iter().map(|s| s.bytes.clone()).collect();
            let sent = tokio::spawn(async move {
                let mut sent = Vec::with_capacity(jobs.len());
                for bytes in jobs {
                    sent.push(send(&address, &bytes, timeout).await);
                }
                sent
            });
            (slips, sent)
        })
        .collect();
    let mut outcome = SlipOutcome::Printed;
    for (slips, sent) in sends {
        let sent = sent.await.unwrap_or_default();
        for (at, slip) in slips.into_iter().enumerate() {
            if sent.get(at).copied().unwrap_or(false) {
                mark_notes_printed(state, &slip.note_lines);
            } else {
                outcome = SlipOutcome::Failed;
                if let Ok(mut failed) = state.failed_slips.lock() {
                    failed.push(slip);
                }
            }
        }
    }
    outcome
}

/// Print a failed slip again, headed as a reprint; back on the list as `id`
/// when it fails again.
pub(crate) async fn resend(state: &AppState, slip: Slip, id: i64) -> SlipOutcome {
    let lang = state.config.lock().map_or(ReceiptLanguage::Fr, |c| {
        ReceiptLanguage::from_code(&c.language)
    });
    let mut bytes = reprint_heading(lang, slip.target.language, slip.target.paper());
    bytes.extend_from_slice(&slip.bytes);
    if send(
        &slip.target.address,
        &bytes,
        state.timers.printer_status_read,
    )
    .await
    {
        mark_notes_printed(state, &slip.note_lines);
        slip_printers::online_slip_settled(state, &slip);
        SlipOutcome::Printed
    } else {
        slip_printers::put_back(state, id, slip);
        SlipOutcome::Failed
    }
}

/// Whether the printer took the job and says it is ready.
async fn send(addr: &str, bytes: &[u8], timeout: Duration) -> bool {
    match pos_print::transport::send_to_printer_with(addr, bytes, timeout).await {
        Ok(status) if status.ready() => true,
        Ok(status) => {
            tracing::warn!(?status.warnings, addr, "bar slip printer not ready");
            false
        }
        Err(err) => {
            tracing::warn!(%err, addr, "bar slip not printed");
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vi_bar_the_kitchen_printer_comes_first() {
        let mut config = PosConfig {
            printer_address: Some("10.0.0.2:9100".into()),
            kitchen_printer_address: Some("10.0.0.3:9100".into()),
            ..Default::default()
        };
        assert_eq!(slip_printer(&config), Some("10.0.0.3:9100"));
        config.kitchen_printer_address = None;
        assert_eq!(slip_printer(&config), Some("10.0.0.2:9100"));
        config.printer_address = None;
        assert_eq!(slip_printer(&config), None);
    }
}
