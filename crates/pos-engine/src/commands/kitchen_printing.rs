//! The kitchen printing switch (Bruno's request of 2026-12-18).
//!
//! A restaurant without a bar or kitchen printer, or one that does not
//! want slips, switches the kitchen printing off in Settings. Kept per
//! installation in the owner settings store (key `kitchen_printing`, every
//! change logged in the append-only `owner_settings_log`); an absent key
//! is on, so an installation that never touched it prints as before.
//!
//! Off: no bar / kitchen slip, note slip or transfer slip is printed (the
//! lines a slip would have carried are recorded as handled, so turning it
//! back on does not print the whole day at once), the kitchen printer is
//! not checked (`check_kitchen_printer` answers `None`, the UIs hide its
//! light) and the owner alerts leave it out. Local data, never fiscal: no
//! signed request, ticket or report depends on it (`tests/kitchen_printing.rs`).

use serde::{Deserialize, Serialize};

use crate::commands::access::{self, Access};
use crate::commands::errors;
use crate::commands::owner_settings;
use crate::state::AppState;

/// The key of the switch in the owner settings store.
pub const KEY_KITCHEN_PRINTING: &str = "kitchen_printing";

/// The stored value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct KitchenPrinting {
    enabled: bool,
}

impl Default for KitchenPrinting {
    fn default() -> Self {
        Self { enabled: true }
    }
}

/// Whether bar and kitchen slips are printed. Readable without a session,
/// like `get_settings`: the login screen hides its kitchen printer row when
/// the printing is off (a plain switch, nothing personal or fiscal).
pub fn do_get_kitchen_printing(state: &AppState) -> Result<bool, String> {
    let db = state.db.lock().map_err(errors::internal)?;
    Ok(owner_settings::get::<KitchenPrinting>(&db, KEY_KITCHEN_PRINTING)?.enabled)
}

/// Switch the kitchen printing on or off (managers only); returns the value stored.
#[expect(
    clippy::fn_params_excessive_bools,
    reason = "IPC/FFI contract: mirrors the bool argument of the Tauri command and the uniffi export"
)]
pub fn do_set_kitchen_printing(state: &AppState, enabled: bool) -> Result<bool, String> {
    let operator = access::operator(state, Access::Admin)?;
    let db = state.db.lock().map_err(errors::internal)?;
    owner_settings::set(
        &db,
        KEY_KITCHEN_PRINTING,
        &KitchenPrinting { enabled },
        Some(&operator.insz),
    )?;
    Ok(enabled)
}

/// The switch as the print paths read it: on when the store cannot be read,
/// so a database hiccup never silently stops the kitchen slips.
pub(crate) fn enabled(state: &AppState) -> bool {
    let Ok(db) = state.db.lock() else {
        return true;
    };
    owner_settings::get::<KitchenPrinting>(&db, KEY_KITCHEN_PRINTING).map_or(true, |k| k.enabled)
}
