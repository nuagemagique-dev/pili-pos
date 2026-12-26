//! How the service runs on the screens of this installation: what happens
//! after a round went to the kitchen, and when a table has waited too long.
//!
//! Kept in the owner settings store (key `service`, every change logged in
//! the append-only `owner_settings_log`). Any logged-in operator reads it,
//! only a manager changes it. Local data, never fiscal: it decides what a
//! screen shows, never what is signed.

use serde::{Deserialize, Serialize};

use crate::commands::access::{self, Access};
use crate::commands::errors;
use crate::commands::owner_settings;
use crate::state::AppState;

/// The key of these settings in the owner settings store.
pub const KEY_SERVICE: &str = "service";

/// The shortest and longest waiting time a table may be flagged after.
pub const TABLE_WAIT_MINUTES: std::ops::RangeInclusive<i64> = 5..=180;

/// The service settings of this installation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ServiceSettings {
    /// Go back to the tables once a round went to the kitchen.
    pub return_to_tables: bool,
    /// Minutes after which a table is shown as waiting; 0 never shows it.
    pub table_wait_minutes: i64,
}

impl Default for ServiceSettings {
    fn default() -> Self {
        Self {
            return_to_tables: true,
            table_wait_minutes: 30,
        }
    }
}

/// The settings, for any logged-in operator (the screens read them).
pub fn do_get_service_settings(state: &AppState) -> Result<ServiceSettings, String> {
    access::operator(state, Access::Staff)?;
    let db = state.db.lock().map_err(errors::internal)?;
    owner_settings::get::<ServiceSettings>(&db, KEY_SERVICE)
}

/// Store the settings (managers only). The waiting time is 0 or within
/// [`TABLE_WAIT_MINUTES`] (`service_settings_invalid`).
pub fn do_set_service_settings(
    state: &AppState,
    input: ServiceSettings,
) -> Result<ServiceSettings, String> {
    let operator = access::operator(state, Access::Admin)?;
    let minutes = input.table_wait_minutes;
    if minutes != 0 && !TABLE_WAIT_MINUTES.contains(&minutes) {
        return Err(errors::coded(
            errors::SERVICE_SETTINGS_INVALID,
            &[
                ("min", TABLE_WAIT_MINUTES.start()),
                ("max", TABLE_WAIT_MINUTES.end()),
            ],
        ));
    }
    let db = state.db.lock().map_err(errors::internal)?;
    owner_settings::set(&db, KEY_SERVICE, &input, Some(&operator.insz))?;
    Ok(input)
}
