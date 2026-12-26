//! The bar / kitchen printers of this installation: which slip comes out where.
//!
//! A list kept in the owner settings store (key `slip_printers`, every change
//! logged in the append-only `owner_settings_log`): each printer has a name
//! ("Bar", "Sushi"), an address, a paper roll and the language of its slips
//! (`slip_chinese`). A category goes to one
//! printer, a product may name another one; what names none goes to the first
//! printer of the list. A round is cut into one slip per printer, each with
//! its own products only.
//!
//! An empty list (the default) keeps the single slip printer of `pos.json`
//! (`kitchen_printer_address`, else `printer_address`), exactly as before.
//!
//! A slip that did not come out is kept in memory ([`FailedSlips`]) with the
//! name of its printer, so the staff can print it again once the printer is
//! back. Local data, never fiscal: no signed request, ticket or report
//! depends on any of it (`tests/slip_printers.rs`).

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use pos_core::config::{PaperWidth, PosConfig, SlipLanguage};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use crate::commands::access::{self, Access};
use crate::commands::bar_slip::{self, SlipOutcome};
use crate::commands::errors;
use crate::commands::network_devices;
use crate::commands::owner_settings;
use crate::state::AppState;

/// The key of the list in the owner settings store.
pub const KEY_SLIP_PRINTERS: &str = "slip_printers";

/// The most printers the list holds.
pub const MAX_SLIP_PRINTERS: usize = 8;

/// The longest printer name, in characters.
pub const MAX_PRINTER_NAME: usize = 24;

/// The most failed slips kept; the oldest is dropped first.
pub const MAX_FAILED_SLIPS: usize = 50;

/// One bar / kitchen printer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SlipPrinter {
    /// Chosen by the UI, unique in the list; the routes name it.
    pub id: i64,
    pub name: String,
    /// `host` or `host:port` (9100 when absent), like `printer_address`.
    pub address: String,
    /// 80 or 58.
    #[serde(default)]
    pub paper_mm: PaperWidth,
    /// What its slips are written in.
    #[serde(default)]
    pub language: SlipLanguage,
}

/// What goes to a printer: a category or a product.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SlipRoute {
    /// The category or menu item id.
    pub id: i64,
    pub printer_id: i64,
}

/// The printers and what each one prints.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SlipPrinters {
    /// In display order; the first one takes what no route names.
    #[serde(default)]
    pub printers: Vec<SlipPrinter>,
    #[serde(default)]
    pub categories: Vec<SlipRoute>,
    /// Products that do not follow their category.
    #[serde(default)]
    pub products: Vec<SlipRoute>,
}

/// The printers, for any logged-in operator.
pub fn do_get_slip_printers(state: &AppState) -> Result<SlipPrinters, String> {
    access::operator(state, Access::Staff)?;
    let db = state.db.lock().map_err(errors::internal)?;
    owner_settings::get(&db, KEY_SLIP_PRINTERS)
}

/// Store the printers (managers only); returns the list as stored.
///
/// Names and addresses are trimmed. Refused with `slip_printers_invalid`: too
/// many printers, a blank, long or repeated name, a blank address or one with
/// a space, a repeated id. A route to a printer that is not in the list is
/// dropped (its printer was just removed), and so is a second route of the
/// same category or product.
pub fn do_set_slip_printers(state: &AppState, input: SlipPrinters) -> Result<SlipPrinters, String> {
    let operator = access::operator(state, Access::Admin)?;
    let stored = clean(input)?;
    let db = state.db.lock().map_err(errors::internal)?;
    owner_settings::set(&db, KEY_SLIP_PRINTERS, &stored, Some(&operator.insz))?;
    Ok(stored)
}

fn clean(input: SlipPrinters) -> Result<SlipPrinters, String> {
    let invalid = || errors::SLIP_PRINTERS_INVALID.to_string();
    if input.printers.len() > MAX_SLIP_PRINTERS {
        return Err(invalid());
    }
    let mut ids = BTreeSet::new();
    let mut names = BTreeSet::new();
    let mut printers = Vec::with_capacity(input.printers.len());
    for printer in input.printers {
        let name = printer.name.trim().to_string();
        let address = printer.address.trim().to_string();
        let name_ok = !name.is_empty()
            && name.chars().count() <= MAX_PRINTER_NAME
            && !name.chars().any(char::is_control);
        let address_ok =
            !address.is_empty() && !address.chars().any(|c| c.is_whitespace() || c.is_control());
        if !name_ok || !address_ok || !ids.insert(printer.id) || !names.insert(name.to_lowercase())
        {
            return Err(invalid());
        }
        printers.push(SlipPrinter {
            id: printer.id,
            name,
            address,
            paper_mm: printer.paper_mm,
            language: printer.language,
        });
    }
    let routes = |routes: Vec<SlipRoute>| {
        let mut seen = BTreeSet::new();
        routes
            .into_iter()
            .filter(|r| ids.contains(&r.printer_id) && seen.insert(r.id))
            .collect::<Vec<_>>()
    };
    Ok(SlipPrinters {
        categories: routes(input.categories),
        products: routes(input.products),
        printers,
    })
}

// ── Routing ────────────────────────────────────────────────────

/// Where a slip goes.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Target {
    /// Place in the list: slips go out in that order.
    order: usize,
    /// `None` for the single printer of `pos.json`.
    pub printer_id: Option<i64>,
    /// Empty for the single printer of `pos.json`.
    pub name: String,
    pub address: String,
    paper_mm: u16,
    pub language: SlipLanguage,
}

impl Target {
    pub(crate) fn paper(&self) -> PaperWidth {
        PaperWidth::try_from(self.paper_mm).unwrap_or_default()
    }

    fn single(config: &PosConfig, address: &str) -> Self {
        Self {
            order: 0,
            printer_id: None,
            name: String::new(),
            address: address.to_string(),
            paper_mm: config.paper_for(address).into(),
            language: SlipLanguage::Ticket,
        }
    }
}

/// The printers as one print job reads them.
#[derive(Debug, Default)]
pub(crate) struct Routing {
    targets: Vec<Target>,
    categories: BTreeMap<i64, usize>,
    products: BTreeMap<i64, usize>,
}

impl Routing {
    /// The routing in force. With no printer in the list, everything goes to
    /// `fallback`, the address `pos.json` gives (none: nothing prints).
    pub(crate) fn load(db: &Connection, config: &PosConfig, fallback: Option<&str>) -> Self {
        // A list that cannot be read never stops the slips.
        let stored = owner_settings::get::<SlipPrinters>(db, KEY_SLIP_PRINTERS)
            .inspect_err(|err| tracing::warn!(%err, "slip printers unreadable"))
            .unwrap_or_default();
        if stored.printers.is_empty() {
            return Self {
                targets: fallback
                    .map(|address| Target::single(config, address))
                    .into_iter()
                    .collect(),
                ..Self::default()
            };
        }
        let place: BTreeMap<i64, usize> = stored
            .printers
            .iter()
            .enumerate()
            .map(|(at, p)| (p.id, at))
            .collect();
        let routes = |routes: &[SlipRoute]| {
            routes
                .iter()
                .filter_map(|r| Some((r.id, *place.get(&r.printer_id)?)))
                .collect()
        };
        Self {
            categories: routes(&stored.categories),
            products: routes(&stored.products),
            targets: stored
                .printers
                .into_iter()
                .enumerate()
                .map(|(order, p)| Target {
                    order,
                    printer_id: Some(p.id),
                    name: p.name,
                    address: p.address,
                    paper_mm: p.paper_mm.into(),
                    language: p.language,
                })
                .collect(),
        }
    }

    /// The printer of a product; `None` when no printer is set at all. An
    /// unknown product goes to the first printer.
    pub(crate) fn target(&self, db: &Connection, menu_item_id: Option<i64>) -> Option<Target> {
        let at = menu_item_id
            .and_then(|item| {
                self.products.get(&item).copied().or_else(|| {
                    let category: i64 = db
                        .query_row(
                            "SELECT category_id FROM menu_items WHERE id = ?1",
                            [item],
                            |r| r.get(0),
                        )
                        .ok()?;
                    self.categories.get(&category).copied()
                })
            })
            .unwrap_or(0);
        self.targets.get(at).cloned()
    }

    /// Every printer in force.
    pub(crate) fn targets(&self) -> &[Target] {
        &self.targets
    }

    /// Whether the list of the settings is in use (else `pos.json`).
    pub(crate) fn is_listed(&self) -> bool {
        self.targets.iter().any(|t| t.printer_id.is_some())
    }
}

/// The addresses of the list, empty when it is not in use.
pub(crate) fn addresses(state: &AppState) -> Vec<String> {
    let Ok(db) = state.db.lock() else {
        return Vec::new();
    };
    owner_settings::get::<SlipPrinters>(&db, KEY_SLIP_PRINTERS)
        .map(|list| list.printers.into_iter().map(|p| p.address).collect())
        .unwrap_or_default()
}

// ── State of each printer ──────────────────────────────────────

/// Whether a printer of the list answers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SlipPrinterStatus {
    pub id: i64,
    pub name: String,
    pub connected: bool,
}

/// Ask every printer of the list whether it answers, all at once. Empty when
/// the list is empty or the kitchen printing is switched off.
pub async fn do_check_slip_printers(state: &AppState) -> Result<Vec<SlipPrinterStatus>, String> {
    if !super::kitchen_printing::enabled(state) {
        return Ok(Vec::new());
    }
    let printers = {
        let db = state.db.lock().map_err(errors::internal)?;
        owner_settings::get::<SlipPrinters>(&db, KEY_SLIP_PRINTERS)?.printers
    };
    let pings: Vec<_> = printers
        .into_iter()
        .map(|p| {
            tokio::spawn(async move {
                let connected = pos_print::transport::TcpPrinter::new(&p.address)
                    .ping()
                    .await;
                let status = SlipPrinterStatus {
                    id: p.id,
                    name: p.name,
                    connected,
                };
                (p.address, status)
            })
        })
        .collect();
    let mut states = Vec::with_capacity(pings.len());
    for ping in pings {
        let (address, answer) = ping.await.map_err(errors::internal)?;
        let role = network_devices::Role::SlipPrinter(answer.id);
        network_devices::note(state, role, &address, answer.connected);
        states.push(answer);
    }
    Ok(states)
}

// ── Slips that did not come out ────────────────────────────────

/// A slip as it was sent, kept to print it again.
#[derive(Debug, Clone)]
pub(crate) struct Slip {
    pub target: Target,
    /// "Table A-19", "E-61": what the staff looks for.
    pub label: String,
    /// "12:09".
    pub time: String,
    pub bytes: Vec<u8>,
    /// The lines whose kitchen note this slip carries.
    pub note_lines: Vec<i64>,
    /// The online order it is the kitchen slip of: its card says so until
    /// the slip is out.
    pub online_order: Option<i64>,
}

/// The slips that did not come out, oldest first. In memory only: after a
/// restart the service has moved on and the kitchen was told by hand.
#[derive(Debug, Default)]
pub struct FailedSlips {
    next_id: i64,
    slips: VecDeque<(i64, Slip)>,
}

impl FailedSlips {
    pub(crate) fn push(&mut self, slip: Slip) {
        self.next_id += 1;
        self.slips.push_back((self.next_id, slip));
        while self.slips.len() > MAX_FAILED_SLIPS {
            self.slips.pop_front();
        }
    }

    /// Whether a slip of this online order is still to come out.
    #[cfg(feature = "hubrise")]
    pub(crate) fn holds_online_order(&self, order_id: i64) -> bool {
        self.slips
            .iter()
            .any(|(_, slip)| slip.online_order == Some(order_id))
    }

    /// Forget the slips of this online order: a whole new set prints.
    #[cfg(feature = "hubrise")]
    pub(crate) fn drop_online_order(&mut self, order_id: i64) {
        self.slips
            .retain(|(_, slip)| slip.online_order != Some(order_id));
    }
}

/// A slip that did not come out, as the UI lists it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FailedSlip {
    pub id: i64,
    /// Empty when the installation has a single slip printer.
    pub printer_name: String,
    pub label: String,
    pub time: String,
}

/// The slips that did not come out, for any logged-in operator.
pub fn do_list_failed_slips(state: &AppState) -> Result<Vec<FailedSlip>, String> {
    access::operator(state, Access::Staff)?;
    let failed = state.failed_slips.lock().map_err(errors::internal)?;
    Ok(failed
        .slips
        .iter()
        .map(|(id, slip)| FailedSlip {
            id: *id,
            printer_name: slip.target.name.clone(),
            label: slip.label.clone(),
            time: slip.time.clone(),
        })
        .collect())
}

/// Print a slip again (any logged-in operator), under a "reprint" heading: a
/// printer out of paper may still hold the first one. It goes to the address
/// its printer has now. Printed, it leaves the list; failed again, it stays.
/// A slip no longer listed (someone else printed it) is `NothingToPrint`.
pub async fn do_reprint_failed_slip(state: &AppState, id: i64) -> Result<SlipOutcome, String> {
    access::operator(state, Access::Staff)?;
    // Taken out while it prints, so two taps never print it twice.
    let mut slip = {
        let mut failed = state.failed_slips.lock().map_err(errors::internal)?;
        let Some(at) = failed.slips.iter().position(|(i, _)| *i == id) else {
            return Ok(SlipOutcome::NothingToPrint);
        };
        match failed.slips.remove(at) {
            Some((_, slip)) => slip,
            None => return Ok(SlipOutcome::NothingToPrint),
        }
    };
    // A list that cannot be read keeps the address the slip had.
    if let Some(printer_id) = slip.target.printer_id
        && let Ok(db) = state.db.lock()
        && let Ok(list) = owner_settings::get::<SlipPrinters>(&db, KEY_SLIP_PRINTERS)
        && let Some(now) = list.printers.into_iter().find(|p| p.id == printer_id)
    {
        slip.target.address = now.address;
    }
    Ok(bar_slip::resend(state, slip, id).await)
}

/// Take a slip off the list without printing it (any logged-in operator).
pub fn do_dismiss_failed_slip(state: &AppState, id: i64) -> Result<(), String> {
    access::operator(state, Access::Staff)?;
    let dismissed = {
        let mut failed = state.failed_slips.lock().map_err(errors::internal)?;
        let at = failed.slips.iter().position(|(i, _)| *i == id);
        at.and_then(|at| failed.slips.remove(at))
    };
    if let Some((_, slip)) = dismissed {
        online_slip_settled(state, &slip);
    }
    Ok(())
}

/// `slip` came out, or somebody took it off the list: the card of its
/// online order stops asking for it once no other slip of it waits.
pub(crate) fn online_slip_settled(state: &AppState, slip: &Slip) {
    #[cfg(feature = "hubrise")]
    if let Some(order_id) = slip.online_order
        && let Ok(failed) = state.failed_slips.lock()
        && !failed.holds_online_order(order_id)
    {
        drop(failed);
        super::print::set_kitchen_slip(state, order_id, None);
        // The board may be open beside the list of the failed slips.
        state.events.emit(crate::events::event_for_pull(
            pos_pili_api::poller::PollReport {
                orders: 1,
                ..Default::default()
            },
        ));
    }
    #[cfg(not(feature = "hubrise"))]
    let _ = (state, slip);
}

/// Put a slip that failed again back under its own id.
pub(crate) fn put_back(state: &AppState, id: i64, slip: Slip) {
    if let Ok(mut failed) = state.failed_slips.lock() {
        let at = failed.slips.partition_point(|(i, _)| *i < id);
        failed.slips.insert(at, (id, slip));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn printer(id: i64, name: &str) -> SlipPrinter {
        SlipPrinter {
            id,
            name: name.into(),
            address: format!("10.0.0.{id}"),
            paper_mm: PaperWidth::Mm80,
            language: SlipLanguage::Both,
        }
    }

    #[test]
    fn a_list_is_trimmed_and_loses_the_routes_of_a_removed_printer() {
        let route = |id, printer_id| SlipRoute { id, printer_id };
        let mut bar = printer(1, "  Bar ");
        bar.address = " 10.0.0.1:9100 ".into();
        let stored = clean(SlipPrinters {
            printers: vec![bar, printer(2, "Sushi")],
            categories: vec![route(5, 1), route(6, 9), route(5, 2)],
            products: vec![route(70, 2)],
        })
        .unwrap();
        assert_eq!(stored.printers[0].name, "Bar");
        assert_eq!(stored.printers[0].address, "10.0.0.1:9100");
        assert_eq!(stored.printers[0].language, SlipLanguage::Both);
        assert_eq!(stored.categories, vec![route(5, 1)]);
        assert_eq!(stored.products, vec![route(70, 2)]);
    }

    #[test]
    fn a_wrong_list_is_refused() {
        let list = |printers| SlipPrinters {
            printers,
            ..SlipPrinters::default()
        };
        let mut no_address = printer(1, "Bar");
        no_address.address = "  ".into();
        let mut spaced = printer(1, "Bar");
        spaced.address = "10.0.0.1 9100".into();
        for wrong in [
            vec![printer(1, " ")],
            vec![printer(1, &"x".repeat(MAX_PRINTER_NAME + 1))],
            vec![no_address],
            vec![spaced],
            vec![printer(1, "Bar"), printer(1, "Sushi")],
            vec![printer(1, "Bar"), printer(2, "BAR")],
            (1..=9).map(|i| printer(i, &format!("P{i}"))).collect(),
        ] {
            assert_eq!(
                clean(list(wrong)).unwrap_err(),
                errors::SLIP_PRINTERS_INVALID
            );
        }
    }
}
