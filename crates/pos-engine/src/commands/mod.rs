pub mod access;
pub mod alerts;
pub mod allergens;
pub mod auth;
pub mod badges;
pub mod bar_slip;
pub mod bill_split;
pub mod checkout;
pub mod copy;
pub mod covers;
pub mod delivery;
#[cfg(feature = "hubrise")]
pub mod discount;
pub mod eft;
pub mod errors;
pub mod export;
pub mod favourites;
pub mod fdm_monitor;
pub mod fdm_token;
pub mod financial;
pub mod gift_vouchers;
#[cfg(feature = "handheld")]
pub mod handheld;
#[cfg(feature = "hubrise")]
pub mod hubrise;
#[cfg(feature = "hubrise")]
pub mod integrations;
pub mod invoice;
pub mod kitchen_printing;
pub mod menu;
#[cfg(feature = "hubrise")]
pub mod menu_admin;
#[cfg(feature = "hubrise")]
pub(crate) mod menu_remote;
#[cfg(feature = "hubrise")]
pub mod menu_sync;
#[cfg(feature = "hubrise")]
pub mod modifiers;
pub mod order;
pub mod owner_settings;
pub mod payment_correction;
pub mod peppol_queue;
pub mod pin_grant;
#[cfg(feature = "hubrise")]
pub(crate) mod price_changes;
pub mod print;
pub mod quick_notes;
pub mod refund;
pub mod report;
pub mod sales_report;
pub mod scale;
pub mod session;
pub mod settings;
pub mod signing;
pub(crate) mod slip_chinese;
pub mod slip_printers;
pub mod social;
pub mod sold_out;
pub mod staff_switch;
pub mod support;
pub mod table_plan;
pub mod table_transfer;
pub mod tables;
pub mod takeaway;
pub mod unpaid;
#[cfg(feature = "hubrise")]
pub mod webshop;

use crate::state::AppState;

/// The configuration an event is signed with: the till's. For an operation
/// asked by a waiter handheld its `device_id` is the handheld's, the input
/// device (POS spec §6.3); `pos_id` and `terminal_id` stay the till's.
pub(crate) fn signing_config(state: &AppState) -> Result<pos_core::config::PosConfig, String> {
    let config = state.config.lock().map_err(|e| e.to_string())?.clone();
    #[cfg(feature = "handheld")]
    let config = handheld::actor::with_device(config);
    Ok(config)
}

/// Name printed as the ticket's user identification (manual §VI row
/// VIII). The INSZ itself is never printed on customer tickets; it is
/// only used as a last resort when the user row is missing.
pub(crate) fn operator_name(state: &AppState, insz: &str) -> String {
    state
        .db
        .lock()
        .ok()
        .and_then(|db| pos_db::queries::users::get_user(&db, insz).ok().flatten())
        .map_or_else(|| insz.to_string(), |u| u.name)
}

/// The business day `now` belongs to: a service that runs past
/// midnight stays on its day until `day_end_hour` (Belgian time).
pub(crate) fn business_date(now: chrono::DateTime<chrono_tz::Tz>, day_end_hour: u32) -> String {
    (now - chrono::Duration::hours(i64::from(day_end_hour)))
        .date_naive()
        .to_string()
}

/// Whether `period` belongs to a business day that is over: its Z was
/// not made, and the POS makes it (producers FAQ Q501c).
pub(crate) fn period_overdue(
    period: &pos_db::queries::booking::BookingPeriod,
    now: chrono::DateTime<chrono_tz::Tz>,
    day_end_hour: u32,
) -> bool {
    period.booking_date < business_date(now, day_end_hour)
}

/// The open booking period (POS spec v2.2 §2.2.2), or the one the first
/// event after a Z report will open. Its booking date is the business
/// day in Belgium when it opened, whatever the system time zone. Nothing
/// is written here: the period is created in the archive transaction of
/// its first signed event (`signing::commit`), so an event the FDM never
/// signed leaves no empty period behind (P18).
pub(crate) fn booking_period(
    db: &rusqlite::Connection,
    _guard: &signing::SignGuard<'_>,
    config: &pos_core::config::PosConfig,
) -> Result<pos_db::queries::booking::BookingPeriod, String> {
    let today = business_date(pos_fiscal::event::now_in_belgium(), config.day_end_hour);
    pos_db::queries::booking::open_or_proposed(db, &uuid::Uuid::new_v4().to_string(), &today)
        .map_err(|e| e.to_string())
}

/// The open booking period, as carried by every fiscal event. No event
/// goes into a business day that is over: its automatic Z comes first
/// (`report::close_overdue_day`, run in the background). Training
/// events take no Z, so they are let through.
pub(crate) fn booking(
    db: &rusqlite::Connection,
    guard: &signing::SignGuard<'_>,
    config: &pos_core::config::PosConfig,
) -> Result<pos_fiscal::event::Booking, String> {
    let period = booking_period(db, guard, config)?;
    if !config.training_mode
        && period_overdue(
            &period,
            pos_fiscal::event::now_in_belgium(),
            config.day_end_hour,
        )
    {
        return Err(errors::PREVIOUS_DAY_OPEN.into());
    }
    Ok(pos_fiscal::event::Booking {
        period_id: period.id,
        date: period.booking_date,
    })
}

/// `booking`, for commands that don't hold the database lock.
pub(crate) fn current_booking(
    state: &AppState,
    guard: &signing::SignGuard<'_>,
) -> Result<pos_fiscal::event::Booking, String> {
    let config = state.config.lock().map_err(|e| e.to_string())?.clone();
    let db = state.db.lock().map_err(|e| e.to_string())?;
    booking(&db, guard, &config)
}

/// Ticket number the next event of `label` will use, without consuming
/// it: the counter advances only when the signed event is archived
/// (`signing::sign`), so a refused request leaves no gap.
pub(crate) fn peek_ticket_number(
    state: &AppState,
    guard: &signing::SignGuard<'_>,
    label: pos_fiscal::types::EventLabel,
) -> Result<i64, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    signing::peek(&db, guard, label)
}

/// The query plan of `sql`, one detail per line, every parameter bound to 1 (index tests).
#[cfg(test)]
pub(crate) fn test_query_plan(conn: &rusqlite::Connection, sql: &str) -> String {
    let mut stmt = conn.prepare(&format!("EXPLAIN QUERY PLAN {sql}")).unwrap();
    let args: Vec<i64> = vec![1; stmt.parameter_count()];
    stmt.query_map(rusqlite::params_from_iter(args), |r| r.get::<_, String>(3))
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap()
        .join("\n")
}
