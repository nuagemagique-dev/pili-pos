//! The cash that should be in the drawer, for the count at the end of the
//! day.
//!
//! Read only: it adds up what the archive holds since the last signed count
//! of the drawer (M133, `DRAWER_DECLARATION`), whatever the booking period,
//! because a Z does not empty the drawer. Nothing is signed or stored here;
//! the count itself stays `do_money_in_out` with `Declaration`.

use pos_fiscal::archive;
use pos_fiscal::report_totals::{CashMovements, ReportEvent, cash_movements};
use pos_fiscal::types::{EventLabel, Mode};
use serde::Serialize;

use crate::commands::access::{self, Access};
use crate::commands::errors;
use crate::state::AppState;

/// The last count of the drawer and what moved since.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CashPosition {
    /// The last signed count, `None` when the drawer was never counted.
    pub counted_cents: Option<i64>,
    /// When it was signed (`posDateTime`).
    pub counted_at: Option<String>,
    /// Cash taken by the sales, less the cash paid back.
    pub cash_sales_cents: i64,
    /// Cash put in the drawer outside of a sale.
    pub cash_in_cents: i64,
    /// Cash taken out of the drawer outside of a sale (positive).
    pub cash_out_cents: i64,
    /// What should be there now. `None` without a first count: the cash
    /// that was there to begin with is unknown.
    pub expected_cents: Option<i64>,
}

/// The cash position, for a manager. Without any count, the movements are
/// those of the open booking period. In training mode, those of the training.
pub fn do_get_cash_position(state: &AppState) -> Result<CashPosition, String> {
    access::operator(state, Access::Admin)?;
    let training = state.config.lock().map_err(errors::internal)?.training_mode;
    let mode = Mode::from(training);
    let db = state.db.lock().map_err(errors::internal)?;
    let count = archive::last_drawer_count(&db, EventLabel::F.in_mode(mode))
        .map_err(errors::internal)?
        .map(read)
        .transpose()?;
    let archived = match (&count, open_period_id(&db)?) {
        (Some((id, _)), _) => archive::events_after(&db, *id),
        (None, Some(period)) => archive::events_in_booking_period(&db, &period),
        (None, None) => Ok(Vec::new()),
    }
    .map_err(errors::internal)?;
    let labels = [EventLabel::N, EventLabel::F].map(|l| l.in_mode(mode));
    let events = archived
        .into_iter()
        .filter(|e| labels.contains(&e.event_type))
        .map(|e| read(e).map(|(_, event)| event))
        .collect::<Result<Vec<_>, _>>()?;
    let CashMovements {
        sales_cents,
        in_cents,
        out_cents,
    } = cash_movements(&events);
    let counted_cents = count
        .as_ref()
        .map(|(_, e)| pos_fiscal::report_totals::cents(&e.request["financials"][0]["amount"]));
    Ok(CashPosition {
        counted_cents,
        counted_at: count
            .as_ref()
            .and_then(|(_, e)| e.request["posDateTime"].as_str().map(str::to_string)),
        cash_sales_cents: sales_cents,
        cash_in_cents: in_cents,
        cash_out_cents: out_cents,
        expected_cents: counted_cents.map(|c| c + sales_cents + in_cents - out_cents),
    })
}

/// An archive row with its id, or the error of a row that cannot be read:
/// skipping it would give a wrong amount.
pub(super) fn read(event: archive::ArchivedEvent) -> Result<(i64, ReportEvent), String> {
    ReportEvent::from_archive(&event)
        .map(|e| (event.id, e))
        .ok_or_else(|| {
            errors::internal(format!("archived fiscal event {} is unreadable", event.id))
        })
}

fn open_period_id(db: &rusqlite::Connection) -> Result<Option<String>, String> {
    pos_db::queries::booking::open_period(db)
        .map(|p| p.map(|p| p.id))
        .map_err(errors::internal)
}
