//! The split bill ("Partager l'addition"): one VAT ticket per person, while
//! the table stays open with the rest (SPF Advanced Set `UC4103bis`).
//!
//! [`do_start_bill_split`] registers what the kitchen has not received (event
//! P), then makes a draft bill: an order of its own with the chosen units. It
//! goes through the ordinary checkout (every payment method, the terminal,
//! the vouchers, the refund and the invoice work on it as on any sale) and its
//! N carries the cost center of the table, with the table's reference. The
//! units leave the table in the archive transaction of that N, so an answer
//! that never comes, a refusal or a crash leaves the table as it was.
//!
//! While a draft waits for its payment the table's lines are fixed. Going back
//! to the table gives the draft up ([`do_cancel_bill_split`], or
//! `set_active_order`), unless a card was charged for it or its sale is still
//! being signed. The last bill is the table's ordinary checkout.

use std::collections::{BTreeMap, BTreeSet};

use pos_core::order::{Order, OrderLine, OrderStatus, OrderType};
use pos_db::queries::bill_splits::{self, SplitUnits};
use pos_db::queries::{bowls, orders};
use pos_fiscal::event::build_split_cost_center;
use pos_fiscal::inputs::CostCenterInput;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use crate::commands::access::{self, Access};
use crate::commands::bar_slip::SlipOutcome;
use crate::commands::eft;
use crate::commands::errors;
use crate::commands::signing::{self, Begin, Kind, Op};
use crate::commands::tables::{print_registered, sign_table_order_locked};
use crate::state::AppState;

/// Units of a line of the table for one person's bill.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BillUnits {
    pub line_id: i64,
    pub quantity: i32,
}

/// A draft bill, ready for the checkout.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BillSplit {
    /// The bill: check it out like any order.
    pub order: Order,
    /// The table's order it was taken from.
    pub table_order_id: i64,
    /// What the table still owes once this bill is paid.
    pub remaining_cents: i64,
    /// The bar / kitchen slip of the lines registered on the way.
    pub kitchen_slip: SlipOutcome,
}

/// Make the bill of one person from `units` of the open table `order_id`.
/// Whoever takes payments. The options of a weighed bowl follow their bowl
/// and are not asked for. Everything that is left is refused: the last bill
/// is the ordinary checkout of the table.
pub async fn do_start_bill_split(
    state: &AppState,
    order_id: i64,
    units: Vec<BillUnits>,
) -> Result<BillSplit, String> {
    let operator = access::operator(state, Access::Cashier)?;
    let op = Op::new(Kind::BillSplit, order_id);
    let guard = match signing::begin(state, &op).await? {
        Begin::Fresh(guard) => guard,
        // The split signs nothing under its own name.
        Begin::AlreadyDone(_) => return Err(errors::internal("bill split recovered as an event")),
    };
    let config = state.config.lock().map_err(errors::internal)?.clone();
    {
        let db = state.db.lock().map_err(errors::internal)?;
        check(&db, order_id)?;
        select(&db, order_id, &units)?;
    }
    // The FDM knows every unit before one is sold apart.
    let registered = sign_table_order_locked(state, &guard, &config, order_id, &operator).await?;
    let made = make_draft(state, order_id, &units);
    drop(guard);
    let kitchen_slip = print_registered(state, &config, registered).await;
    let (order, remaining_cents) = made?;
    Ok(BillSplit {
        order,
        table_order_id: order_id,
        remaining_cents,
        kitchen_slip,
    })
}

/// Give up the draft bill `order_id` and return the table's order, unchanged.
/// Refused (`bill_split_open`) once a card was charged for the bill or while
/// its sale waits for the FDM.
pub fn do_cancel_bill_split(state: &AppState, order_id: i64) -> Result<Order, String> {
    access::operator(state, Access::Staff)?;
    let db = state.db.lock().map_err(errors::internal)?;
    let parent = bill_splits::parent_of(&db, order_id)
        .map_err(errors::internal)?
        .ok_or(errors::ORDER_NOT_OPEN)?;
    bill_splits::void_drafts(&db, Some(parent)).map_err(errors::internal)?;
    refuse_locked(&db, parent)?;
    orders::get_order(&db, parent).map_err(errors::internal)
}

/// The bill that waits for its payment, if any; `order_id` is the table's
/// order or the bill itself. The checkout asks it to know that it settles a
/// split bill, and opens one again when a card was charged for it.
pub fn do_get_open_bill_split(
    state: &AppState,
    order_id: i64,
) -> Result<Option<BillSplit>, String> {
    access::operator(state, Access::Staff)?;
    let db = state.db.lock().map_err(errors::internal)?;
    let table_order_id = bill_splits::parent_of(&db, order_id)
        .map_err(errors::internal)?
        .unwrap_or(order_id);
    let Some(draft) = bill_splits::draft_of(&db, table_order_id).map_err(errors::internal)? else {
        return Ok(None);
    };
    let order = orders::get_order(&db, draft).map_err(errors::internal)?;
    let table = orders::get_order(&db, table_order_id).map_err(errors::internal)?;
    Ok(Some(BillSplit {
        table_order_id,
        remaining_cents: table.total_cents - order.total_cents,
        order,
        kitchen_slip: SlipOutcome::NothingToPrint,
    }))
}

/// The cost center of a split bill: the table's, under the reference of the
/// order its lines were registered with. `None` for every other order.
pub(crate) fn cost_center(
    db: &Connection,
    order: &Order,
) -> Result<Option<CostCenterInput>, String> {
    let parent = bill_splits::parent_of(db, order.id).map_err(errors::internal)?;
    Ok(parent
        .zip(order.table_number)
        .map(|(parent, table)| build_split_cost_center(table, parent)))
}

/// Refuse a change of a table one of whose bills waits for its payment, or of
/// the bill itself.
pub(crate) fn refuse_locked(db: &Connection, order_id: i64) -> Result<(), String> {
    if bill_splits::is_locked(db, order_id).map_err(errors::internal)? {
        return Err(errors::BILL_SPLIT_OPEN.into());
    }
    Ok(())
}

/// Refuse the payment of a table one of whose bills waits for its own.
pub(crate) fn refuse_with_draft(db: &Connection, order_id: i64) -> Result<(), String> {
    if bill_splits::draft_of(db, order_id)
        .map_err(errors::internal)?
        .is_some()
    {
        return Err(errors::BILL_SPLIT_OPEN.into());
    }
    Ok(())
}

/// The refusals that do not depend on the units.
fn check(db: &Connection, order_id: i64) -> Result<(), String> {
    let order = orders::get_order(db, order_id).map_err(|e| match e {
        rusqlite::Error::QueryReturnedNoRows => errors::ORDER_NOT_OPEN.to_string(),
        other => errors::internal(other),
    })?;
    if order.status != OrderStatus::Open {
        return Err(errors::ORDER_NOT_OPEN.into());
    }
    let online: bool = db
        .query_row(
            "SELECT hubrise_order_id IS NOT NULL FROM orders WHERE id = ?1",
            [order_id],
            |r| r.get(0),
        )
        .map_err(errors::internal)?;
    if order.order_type != OrderType::DineIn || order.table_number.is_none() || online {
        return Err(errors::BILL_SPLIT_NOT_A_TABLE.into());
    }
    refuse_locked(db, order_id)?;
    // A split bill is not split again.
    if bill_splits::parent_of(db, order_id)
        .map_err(errors::internal)?
        .is_some()
    {
        return Err(errors::BILL_SPLIT_NOT_A_TABLE.into());
    }
    // A card charged for the whole table is settled by the table's sale.
    if eft::charged_floor(db, order_id)? > 0 {
        return Err(errors::EFT_PAYMENT_NOT_USABLE.into());
    }
    Ok(())
}

/// The units as they go on the bill, the options of a bowl added to it.
fn select(db: &Connection, order_id: i64, units: &[BillUnits]) -> Result<Vec<SplitUnits>, String> {
    let lines: BTreeMap<i64, OrderLine> = orders::get_order_lines(db, order_id)
        .map_err(errors::internal)?
        .into_iter()
        .map(|l| (l.id, l))
        .collect();
    let bowl_of = bowls::links_of_order(db, order_id).map_err(errors::internal)?;
    let mut chosen: BTreeMap<i64, i32> = BTreeMap::new();
    for unit in units {
        let on_table = lines.get(&unit.line_id).map_or(0, |l| l.quantity);
        if unit.quantity < 1
            || unit.quantity > on_table
            || bowl_of.contains_key(&unit.line_id)
            || chosen.insert(unit.line_id, unit.quantity).is_some()
        {
            return Err(errors::BILL_SPLIT_INVALID.into());
        }
    }
    let bowls: BTreeSet<i64> = chosen.keys().copied().collect();
    for (option, bowl) in &bowl_of {
        if let (true, Some(line)) = (bowls.contains(bowl), lines.get(option)) {
            chosen.insert(*option, line.quantity);
        }
    }
    let left = lines
        .values()
        .any(|l| l.quantity > chosen.get(&l.id).copied().unwrap_or(0));
    if chosen.is_empty() || !left {
        return Err(errors::BILL_SPLIT_INVALID.into());
    }
    Ok(chosen
        .into_iter()
        .map(|(line_id, quantity)| SplitUnits { line_id, quantity })
        .collect())
}

/// Write the draft; its order and what the table owes besides it.
fn make_draft(
    state: &AppState,
    order_id: i64,
    units: &[BillUnits],
) -> Result<(Order, i64), String> {
    let db = state.db.lock().map_err(errors::internal)?;
    // Read again: another tap may have changed the table while the P was sent.
    check(&db, order_id)?;
    let units = select(&db, order_id, units)?;
    let draft = bill_splits::create_draft(&db, order_id, &units).map_err(errors::internal)?;
    let order = orders::get_order(&db, draft).map_err(errors::internal)?;
    let table = orders::get_order(&db, order_id).map_err(errors::internal)?;
    tracing::info!(order_id, draft, "split bill started");
    Ok((order.clone(), table.total_cents - order.total_cents))
}
