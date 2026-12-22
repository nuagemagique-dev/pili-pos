use pos_engine::commands::bar_slip::SlipOutcome;
use pos_engine::commands::slip_printers::{FailedSlip, SlipPrinterStatus, SlipPrinters};
use tauri::State;

use super::Managed;

/// The bar / kitchen printers and what each one prints, for any logged-in operator.
#[tauri::command(async)]
pub fn get_slip_printers(state: State<'_, Managed>) -> Result<SlipPrinters, String> {
    pos_engine::commands::slip_printers::do_get_slip_printers(state.inner())
}

/// Store the bar / kitchen printers; managers only.
#[tauri::command(async)]
pub fn set_slip_printers(
    state: State<'_, Managed>,
    input: SlipPrinters,
) -> Result<SlipPrinters, String> {
    pos_engine::commands::slip_printers::do_set_slip_printers(state.inner(), input)
}

/// Whether each printer of the list answers.
#[tauri::command]
pub async fn check_slip_printers(
    state: State<'_, Managed>,
) -> Result<Vec<SlipPrinterStatus>, String> {
    pos_engine::commands::slip_printers::do_check_slip_printers(state.inner()).await
}

/// The slips that did not come out, oldest first.
#[tauri::command(async)]
pub fn list_failed_slips(state: State<'_, Managed>) -> Result<Vec<FailedSlip>, String> {
    pos_engine::commands::slip_printers::do_list_failed_slips(state.inner())
}

/// Print a failed slip again, headed as a reprint.
#[tauri::command]
pub async fn reprint_failed_slip(
    state: State<'_, Managed>,
    id: i64,
) -> Result<SlipOutcome, String> {
    pos_engine::commands::slip_printers::do_reprint_failed_slip(state.inner(), id).await
}

/// Take a failed slip off the list without printing it.
#[tauri::command(async)]
pub fn dismiss_failed_slip(state: State<'_, Managed>, id: i64) -> Result<(), String> {
    pos_engine::commands::slip_printers::do_dismiss_failed_slip(state.inner(), id)
}
