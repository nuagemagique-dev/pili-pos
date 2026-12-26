//! The shifts whose "Fin de service" was forgotten (Bruno, 2026-12-26).
//!
//! Somebody who goes home without ending their shift stays on shift for the
//! engine, and their arrival of the next day would not be registered. So a
//! shift started on an earlier business day (`day_end_hour`, the "day" of
//! the Z) is **forgotten**: at the next login the screen says so, the person
//! gives the hour they left at, and the engine signs their departure, then
//! their arrival.
//!
//! **What is signed.** Two ordinary S events (`signWorkOut`, `signWorkIn`)
//! dated of the moment they are signed: the POS never signs an hour that is
//! not now. The hour given is local data (`shift_departures`, append-only)
//! for the payroll, and never enters a request.
//!
//! **What is not decided for anybody.** Nothing is signed by itself at
//! night: the person can say "Plus tard" (they may really still be at work)
//! and is asked again at their next login. A manager sees every shift that
//! ran over the end of its day, completes or corrects the hour, and still
//! registers the departure of someone who does not come back with the
//! ordinary "Départ" button.

use chrono::{DateTime, NaiveTime, TimeZone, Utc};
use chrono_tz::Europe::Brussels;
use chrono_tz::Tz;
use pos_db::queries::shifts::{self, ShiftDeparture};
use serde::Serialize;

use crate::commands::access::{self, Access};
use crate::commands::social::{self, SocialResult};
use crate::commands::{business_date, errors, staff_switch};
use crate::state::AppState;

/// How far back the manager's list goes: two months of payroll.
const LIST_DAYS: i64 = 62;

/// A shift that ran over the end of its business day.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ForgottenShift {
    pub shift_id: i64,
    pub insz: String,
    pub name: String,
    /// UTC, RFC 3339, like the other times here.
    pub started_at: String,
    /// The time of the signed departure; `None` while still on shift.
    pub ended_at: Option<String>,
    /// The hour the person, or a manager, says they left at.
    pub left_at: Option<String>,
}

impl From<ShiftDeparture> for ForgottenShift {
    fn from(s: ShiftDeparture) -> Self {
        Self {
            shift_id: s.shift_id,
            insz: s.user_insz,
            name: s.name,
            started_at: s.started_at,
            ended_at: s.ended_at,
            left_at: s.left_at,
        }
    }
}

/// The shift the person of the open session forgot to end; `None` when there
/// is none, and in training mode (nothing registers a presence there).
pub fn do_get_forgotten_shift(state: &AppState) -> Result<Option<ForgottenShift>, String> {
    let user = access::operator(state, Access::Staff)?;
    if training(state)? {
        return Ok(None);
    }
    Ok(forgotten_shift_of(state, &user.insz)?.map(ForgottenShift::from))
}

/// End the forgotten shift of the person of the open session and start the
/// one of today. `left_at` is the hour they left at, "HH:MM" in Belgium.
///
/// The hour is stored first, then the departure is signed. The arrival is
/// queued for the presence worker like the one of a login: a failure raises
/// `presence-failed` and is tried again. A departure the FDM does not sign
/// is `success: false`, to be tried again with the same call.
///
/// Refused with nothing stored or signed: training mode
/// (`presence_training`), an hour that is not between the arrival and the
/// end of that business day (`shift_left_at_invalid`). When the shift ended
/// meanwhile (a lost answer that came back), only the arrival is queued.
pub async fn do_close_forgotten_shift(
    state: &AppState,
    left_at: String,
) -> Result<SocialResult, String> {
    let user = access::operator(state, Access::Staff)?;
    if training(state)? {
        return Err(errors::PRESENCE_TRAINING.to_string());
    }
    if let Some(shift) = forgotten_shift_of(state, &user.insz)? {
        store_left_at(state, &shift, &left_at, &user.insz)?;
        let result = social::sign_end_of_shift(state, user.insz.clone(), shift.shift_id).await?;
        if !result.success {
            return Ok(result);
        }
        staff_switch::stays_identified(state, &user.insz)?;
    }
    state
        .session_rules
        .queue_clock_in_since(&user.insz, &staff_switch::after_now());
    Ok(SocialResult::done())
}

/// The shifts of the last two months that ran over the end of their business
/// day, and every one still open, the latest first (managers).
pub fn do_list_forgotten_shifts(state: &AppState) -> Result<Vec<ForgottenShift>, String> {
    access::operator(state, Access::Admin)?;
    let day_end_hour = day_end_hour(state)?;
    let since = (Utc::now() - chrono::Duration::days(LIST_DAYS))
        .format("%Y-%m-%dT%H:%M:%SZ")
        .to_string();
    let rows = {
        let db = state.db.lock().map_err(errors::internal)?;
        shifts::shifts_since(&db, &since).map_err(errors::internal)?
    };
    let mut forgotten = Vec::new();
    for shift in rows {
        if ran_over(&shift, day_end_hour)? {
            forgotten.push(shift.into());
        }
    }
    Ok(forgotten)
}

/// A manager gives or corrects the hour of a shift of the list. Nothing is
/// signed: a shift still open stays open. `presence_not_in` when the shift
/// is not one of the list.
pub fn do_set_shift_left_at(
    state: &AppState,
    shift_id: i64,
    left_at: &str,
) -> Result<Vec<ForgottenShift>, String> {
    let manager = access::operator(state, Access::Admin)?;
    let shift = {
        let db = state.db.lock().map_err(errors::internal)?;
        shifts::shift(&db, shift_id).map_err(errors::internal)?
    };
    let day_end_hour = day_end_hour(state)?;
    match shift {
        Some(shift) if ran_over(&shift, day_end_hour)? => {
            store_left_at(state, &shift, left_at, &manager.insz)?;
        }
        _ => return Err(errors::PRESENCE_NOT_IN.to_string()),
    }
    do_list_forgotten_shifts(state)
}

/// The open shift of `insz` when it started on an earlier business day.
pub(crate) fn forgotten_shift_of(
    state: &AppState,
    insz: &str,
) -> Result<Option<ShiftDeparture>, String> {
    let day_end_hour = day_end_hour(state)?;
    let open = {
        let db = state.db.lock().map_err(errors::internal)?;
        shifts::open_shift_of(&db, insz).map_err(errors::internal)?
    };
    match open {
        Some(shift) if ran_over(&shift, day_end_hour)? => Ok(Some(shift)),
        _ => Ok(None),
    }
}

fn training(state: &AppState) -> Result<bool, String> {
    Ok(state.config.lock().map_err(errors::internal)?.training_mode)
}

fn day_end_hour(state: &AppState) -> Result<u32, String> {
    Ok(state.config.lock().map_err(errors::internal)?.day_end_hour)
}

/// A time of the shift index, on the clock of the restaurant.
fn in_belgium(stored: &str) -> Result<DateTime<Tz>, String> {
    DateTime::parse_from_rfc3339(stored)
        .map(|t| t.with_timezone(&Brussels))
        .map_err(errors::internal)
}

/// Whether the shift ended, or is still open, on a later business day than
/// the one it started on.
fn ran_over(shift: &ShiftDeparture, day_end_hour: u32) -> Result<bool, String> {
    let end = match &shift.ended_at {
        Some(at) => in_belgium(at)?,
        None => Utc::now().with_timezone(&Brussels),
    };
    let start = in_belgium(&shift.started_at)?;
    Ok(business_date(start, day_end_hour) < business_date(end, day_end_hour))
}

fn store_left_at(
    state: &AppState,
    shift: &ShiftDeparture,
    left_at: &str,
    entered_by: &str,
) -> Result<(), String> {
    let start = in_belgium(&shift.started_at)?;
    let left = departure(start, left_at, day_end_hour(state)?)
        .ok_or_else(|| errors::SHIFT_LEFT_AT_INVALID.to_string())?
        .with_timezone(&Utc)
        .format("%Y-%m-%dT%H:%M:%SZ")
        .to_string();
    let db = state.db.lock().map_err(errors::internal)?;
    shifts::insert_departure(&db, shift.shift_id, &left, entered_by).map_err(errors::internal)
}

/// The first "HH:MM" on the wall clock after `start`, when it is still in
/// the business day of `start`. The business day of a forgotten shift is
/// over, so the hour is never in the future.
fn departure(start: DateTime<Tz>, left_at: &str, day_end_hour: u32) -> Option<DateTime<Tz>> {
    let time = NaiveTime::parse_from_str(left_at, "%H:%M").ok()?;
    let day = start.date_naive();
    let left = [day, day.succ_opt()?]
        .into_iter()
        .flat_map(|day| {
            // Twice on the night the clocks go back, never on the other one.
            let local = Brussels.from_local_datetime(&day.and_time(time));
            [local.earliest(), local.latest()]
        })
        .flatten()
        .find(|left| *left > start)?;
    (business_date(left, day_end_hour) == business_date(start, day_end_hour)).then_some(left)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// "HH:MM" given for a shift started at `start` (Belgian time).
    fn left(start: &str, left_at: &str) -> Option<String> {
        let start = chrono::NaiveDateTime::parse_from_str(start, "%Y-%m-%d %H:%M").unwrap();
        let start = Brussels.from_local_datetime(&start).unwrap();
        departure(start, left_at, 5).map(|t| t.with_timezone(&Utc).format("%d %H:%M").to_string())
    }

    #[test]
    fn the_hour_is_the_first_one_after_the_arrival_in_its_business_day() {
        let start = "2026-12-25 18:00";
        assert_eq!(left(start, "22:30").as_deref(), Some("25 21:30"));
        assert_eq!(left(start, "00:15").as_deref(), Some("25 23:15"));
        assert_eq!(left(start, "04:59").as_deref(), Some("26 03:59"));
        // After the end of the day, or before the arrival.
        for refused in ["05:00", "17:59", "18:00", "24:00", "", "22h30"] {
            assert_eq!(left(start, refused), None, "{refused}");
        }
        // Arrived after midnight: still the business day before.
        assert_eq!(
            left("2026-12-26 01:00", "03:00").as_deref(),
            Some("26 02:00")
        );
        assert_eq!(left("2026-12-26 01:00", "23:00"), None);
    }

    #[test]
    fn the_nights_the_clocks_change() {
        // 25 October 2026: 02:30 exists twice, the first one counts.
        assert_eq!(
            left("2026-10-24 18:00", "02:30").as_deref(),
            Some("25 00:30")
        );
        // 28 March 2027: 02:30 does not exist.
        assert_eq!(left("2027-03-27 18:00", "02:30"), None);
    }
}
