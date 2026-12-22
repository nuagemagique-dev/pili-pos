//! The split bill: one VAT ticket per person of a table. Used by the
//! Android screens only; the Vue checkout does not offer it.

use tauri::State;

use pos_core::order::Order;
use pos_engine::commands::bill_split::{BillSplit, BillUnits};

use super::Managed;

/// Make the bill of one person from units of an open table.
#[tauri::command]
pub async fn start_bill_split(
    state: State<'_, Managed>,
    order_id: i64,
    units: Vec<BillUnits>,
) -> Result<BillSplit, String> {
    pos_engine::commands::bill_split::do_start_bill_split(state.inner(), order_id, units).await
}

/// Give up an unpaid split bill; answers the table's order.
#[tauri::command(async)]
pub fn cancel_bill_split(state: State<'_, Managed>, order_id: i64) -> Result<Order, String> {
    pos_engine::commands::bill_split::do_cancel_bill_split(state.inner(), order_id)
}

/// The split bill that waits for its payment, by its own id or its table's.
#[tauri::command(async)]
pub fn get_open_bill_split(
    state: State<'_, Managed>,
    order_id: i64,
) -> Result<Option<BillSplit>, String> {
    pos_engine::commands::bill_split::do_get_open_bill_split(state.inner(), order_id)
}
