//! Switch staff without a PIN once clocked in (decided by Bruno,
//! 2026-12-22): an option of the installation, off by default.
//!
//! On, an employee identifies themself with their PIN or their badge when
//! they start their shift, and with one of them again when they end it.
//! Between the two one tap on their name opens their session, managers
//! included, and a manager is not asked again for the PIN of a discount, of
//! a sale closed unpaid, of a payment correction or of the training mode.
//! Off, every rule is the one of before.
//!
//! **What stands in for the PIN** ([`covers`]). The engine remembers who
//! identified themself ([`Identifications`]), in memory only: a restart
//! forgets it and the PIN is asked once more, which is the safe side. It
//! holds while all of this is true:
//!
//! - the identification is of the current business day (`day_end_hour`,
//!   the "day" of the Z): a shift left open from the day before asks for
//!   the PIN again;
//! - the employee is on shift now, and ended no shift since;
//! - their PIN was not set by a manager and their badge was not removed
//!   since ([`forget`]).
//!
//! A clock-in registered by a manager for someone else is not an
//! identification: that person still types their PIN once.
//!
//! **What still asks for the PIN.** Setting a PIN (one's own included,
//! while the option is on: the open session no longer proves who taps),
//! creating a manager, linking a badge, ending a shift.
//!
//! **What is signed.** Every event keeps naming the person of the open
//! session, with their INSZ (AM of 29 April 2024, art. 15 and 30).
//! [`do_switch_user`] registers the order on screen in the name of the one
//! who leaves before the next session opens, and is refused while a card
//! payment of that order is not settled.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use pos_core::user::User;
use serde::{Deserialize, Serialize};

use crate::commands::access::{self, Access};
use crate::commands::auth;
use crate::commands::errors;
use crate::commands::owner_settings;
use crate::commands::session::{self, LeaveReason};
use crate::commands::signing;
use crate::state::AppState;

/// The key of the option in the owner settings store.
pub const KEY_STAFF_SWITCH: &str = "staff_switch";

/// The stored option; the default is off.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Stored {
    enabled: bool,
}

/// The option, and who one tap logs in right now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StaffSwitch {
    pub enabled: bool,
    /// INSZ of the employees on shift whose name alone opens their
    /// session. Empty while the option is off.
    pub ready: Vec<String>,
}

/// When an employee last identified themself (PIN or badge).
#[derive(Debug, Clone, PartialEq, Eq)]
struct Identification {
    /// UTC, in the format of `staff_shifts`, so the two compare as text.
    at: String,
    business_date: String,
}

/// Who identified themself with a PIN or a badge, by INSZ.
#[derive(Debug, Default)]
pub struct Identifications(Mutex<HashMap<String, Identification>>);

impl Identifications {
    /// A poisoned lock still answers: an entry is only ever replaced or
    /// removed, never half written.
    fn table(&self) -> MutexGuard<'_, HashMap<String, Identification>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn get(&self, insz: &str) -> Option<Identification> {
        self.table().get(insz).cloned()
    }
}

fn today(state: &AppState) -> Result<String, String> {
    let day_end_hour = state.config.lock().map_err(errors::internal)?.day_end_hour;
    Ok(super::business_date(
        pos_fiscal::event::now_in_belgium(),
        day_end_hour,
    ))
}

/// `insz` just proved who they are, with their PIN or their badge.
/// Remembered with the option on or off, so switching it on in the
/// middle of a service asks nobody again.
pub(crate) fn identified(state: &AppState, insz: &str) -> Result<(), String> {
    let identification = Identification {
        at: chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string(),
        business_date: today(state)?,
    };
    state
        .session_rules
        .identifications()
        .table()
        .insert(insz.to_string(), identification);
    Ok(())
}

/// The shift of `insz` that just ended was one they forgot to end: they are
/// here, and what they proved today still stands for the shift that follows.
/// Without an identification of today, nothing changes.
pub(crate) fn stays_identified(state: &AppState, insz: &str) -> Result<(), String> {
    let today = today(state)?;
    if let Some(known) = state
        .session_rules
        .identifications()
        .table()
        .get_mut(insz)
        .filter(|known| known.business_date == today)
    {
        known.at = after_now();
    }
    Ok(())
}

/// The second after this one, in the format of `staff_shifts`: a shift that
/// ended just now ended before it.
pub(crate) fn after_now() -> String {
    (chrono::Utc::now() + chrono::Duration::seconds(1))
        .format("%Y-%m-%dT%H:%M:%SZ")
        .to_string()
}

/// Forget that `insz` identified themself: their PIN or badge changed
/// hands, the next login asks again.
pub(crate) fn forget(state: &AppState, insz: &str) {
    state.session_rules.identifications().table().remove(insz);
}

/// Whether the option is on.
pub(crate) fn enabled(state: &AppState) -> Result<bool, String> {
    let db = state.db.lock().map_err(errors::internal)?;
    Ok(owner_settings::get::<Stored>(&db, KEY_STAFF_SWITCH)?.enabled)
}

/// Whether the identification of `insz` stands in for their PIN now (see
/// the module). Call without the DB lock.
pub(crate) fn covers(state: &AppState, insz: &str) -> Result<bool, String> {
    if !enabled(state)? {
        return Ok(false);
    }
    let Some(known) = state.session_rules.identifications().get(insz) else {
        return Ok(false);
    };
    if known.business_date != today(state)? {
        return Ok(false);
    }
    let db = state.db.lock().map_err(errors::internal)?;
    pos_db::queries::shifts::on_shift_since(&db, insz, &known.at).map_err(errors::internal)
}

/// The option and who one tap logs in. No session needed: the login
/// screen reads it, like the tiles and the open shifts.
pub fn do_get_staff_switch(state: &AppState) -> Result<StaffSwitch, String> {
    if !enabled(state)? {
        return Ok(StaffSwitch {
            enabled: false,
            ready: Vec::new(),
        });
    }
    let on_shift = {
        let db = state.db.lock().map_err(errors::internal)?;
        pos_db::queries::shifts::list_open_shifts(&db).map_err(errors::internal)?
    };
    let mut ready = Vec::new();
    for shift in on_shift {
        if covers(state, &shift.user_insz)? {
            ready.push(shift.user_insz);
        }
    }
    Ok(StaffSwitch {
        enabled: true,
        ready,
    })
}

/// Switch the option on or off (managers only; logged in the append-only
/// `owner_settings_log`).
#[expect(
    clippy::fn_params_excessive_bools,
    reason = "IPC/FFI contract: mirrors the bool argument of the Tauri command and the uniffi export"
)]
pub fn do_set_staff_switch(state: &AppState, enabled: bool) -> Result<StaffSwitch, String> {
    let operator = access::operator(state, Access::Admin)?;
    {
        let db = state.db.lock().map_err(errors::internal)?;
        owner_settings::set(
            &db,
            KEY_STAFF_SWITCH,
            &Stored { enabled },
            Some(&operator.insz),
        )?;
    }
    do_get_staff_switch(state)
}

/// Hand the open session over to `insz` with one tap on their name.
///
/// Refusals, in this order, the session unchanged: nobody logged in
/// (`not_logged_in`), the option off (`staff_switch_off`), a person whose
/// identification does not stand in for their PIN (`pin_required`), a card
/// payment not settled (`staff_switch_payment`), and the reason the order
/// on screen could not be registered: it was taken by the one who leaves,
/// so it is never left for the next one to sign. The switch waits for an
/// event being signed.
pub async fn do_switch_user(state: &AppState, insz: String) -> Result<User, String> {
    let from = access::operator(state, Access::Staff)?;
    if !enabled(state)? {
        return Err(errors::STAFF_SWITCH_OFF.to_string());
    }
    if from.insz == insz {
        return Ok(from);
    }
    check_can_switch_to(state, &insz)?;
    let active = state.session_rules.active_order();
    check_no_payment(state, active)?;
    if let Some(order_id) = active {
        session::do_leave_order(state, order_id, LeaveReason::Navigate).await?;
    }
    let _guard = signing::acquire(state).await?;
    // The registration can take a while: look again before the hand-over.
    access::operator_named(state, &from.insz, Access::Staff)?;
    let to = check_can_switch_to(state, &insz)?;
    check_no_payment(state, active)?;
    session_opened_for(state, &to)?;
    Ok(to)
}

/// The next session, with no order on screen.
fn session_opened_for(state: &AppState, to: &User) -> Result<(), String> {
    state.session_rules.set(None)?;
    auth::open_login_session(state, to)
}

/// `insz` may take the session over with a tap: the checks of a login
/// ([`auth::authenticate`]) whose PIN their identification stands in for.
fn check_can_switch_to(state: &AppState, insz: &str) -> Result<User, String> {
    let user = auth::login_candidate(state, insz)?;
    if user.has_pin && !covers(state, insz)? {
        return Err(errors::PIN_REQUIRED.to_string());
    }
    Ok(user)
}

/// No payment runs on the card terminal, and the order on screen has no
/// card payment taken but not settled by its sale.
fn check_no_payment(state: &AppState, order_id: Option<i64>) -> Result<(), String> {
    let db = state.db.lock().map_err(errors::internal)?;
    let running = pos_db::queries::eft::in_flight(&db)
        .map_err(errors::internal)?
        .is_some();
    let unsettled = match order_id {
        Some(id) => !pos_db::queries::eft::pending_for_order(&db, id)
            .map_err(errors::internal)?
            .is_empty(),
        None => false,
    };
    if running || unsettled {
        return Err(errors::STAFF_SWITCH_PAYMENT.to_string());
    }
    Ok(())
}
