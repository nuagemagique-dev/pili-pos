//! The open booking period in a few figures, for the screens that open and
//! close the day: what the next Z will close, before it is signed.
//!
//! Read only: nothing is signed or stored here. The figures are taken from
//! the turnover of the Z itself (`report_totals::turnover`), so the summary
//! and the report can not disagree.

use pos_db::queries::booking;
use pos_fiscal::archive;
use pos_fiscal::report_totals::{self, ReportEvent, cents};
use pos_fiscal::types::{EventLabel, Mode, PaymentLineType, PaymentType};
use serde::Serialize;
use serde_json::Value;

use crate::commands::access::{self, Access};
use crate::commands::{cash_position, errors};
use crate::state::AppState;

/// The open booking period; all zero and false when none is open.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenDay {
    /// The sale tickets, refunds included (`ticketCount` of label N).
    pub ticket_count: i64,
    /// The turnover: sales less refunds, before the cash rounding.
    pub sales_cents: i64,
    /// Really taken in cash, the rounding included, less the refunds and
    /// after the payment corrections.
    pub cash_cents: i64,
    pub card_cents: i64,
    /// Meal vouchers, gift vouchers, platforms, online payments.
    pub other_cents: i64,
    /// The cash rounding: `cash + card + other = sales + rounding`.
    pub rounding_cents: i64,
    /// Whether the period holds any event, a clock-in included: the rule
    /// under which a Z has something to close (`z_report_empty`).
    pub has_events: bool,
    /// Whether the drawer was counted in the period (M133).
    pub has_drawer_count: bool,
}

/// The figures of the open booking period, for a manager. In training mode,
/// those of the training: the two are never added up.
pub fn do_get_open_day(state: &AppState) -> Result<OpenDay, String> {
    access::operator(state, Access::Admin)?;
    let training = state.config.lock().map_err(errors::internal)?.training_mode;
    let count_label = EventLabel::F.in_mode(Mode::from(training));
    let db = state.db.lock().map_err(errors::internal)?;
    let Some(period) = booking::open_period(&db).map_err(errors::internal)? else {
        return Ok(OpenDay::default());
    };
    let events = archive::events_in_booking_period(&db, &period.id).map_err(errors::internal)?;
    let has_events = !events.is_empty();
    let events = events
        .into_iter()
        .map(|e| cash_position::read(e).map(|(_, event)| event))
        .collect::<Result<Vec<_>, _>>()?;
    let has_drawer_count = events.iter().any(|e| {
        e.label == count_label && e.request["financials"][0]["amountType"] == "DRAWER_DECLARATION"
    });
    let events = if training {
        events.into_iter().filter_map(as_real).collect()
    } else {
        events
    };
    Ok(OpenDay {
        has_events,
        has_drawer_count,
        ..figures(&events)
    })
}

/// A training sale or payment correction under the label of its real twin,
/// for the turnover to count it; `None` for every other event.
fn as_real(event: ReportEvent) -> Option<ReportEvent> {
    if event.label != EventLabel::T {
        return None;
    }
    let label = match event.response["eventOperation"].as_str()? {
        "SALE" => EventLabel::N,
        "PAYMENT_CORRECTION" => EventLabel::F,
        _ => return None,
    };
    Some(ReportEvent { label, ..event })
}

fn figures(events: &[ReportEvent]) -> OpenDay {
    let turnover = report_totals::turnover(events);
    let mut day = OpenDay::default();
    for total in &turnover.transactions {
        if total.event_label == EventLabel::N {
            day.ticket_count += total.ticket_count;
            day.sales_cents += cents(&Value::from(total.amount));
        }
    }
    for payment in &turnover.payments {
        for total in &payment.amount {
            let amount = cents(&Value::from(total.total_amount));
            match payment.payment_type {
                PaymentType::Cash => day.cash_cents += amount,
                PaymentType::CardUnknown
                | PaymentType::CardDebit
                | PaymentType::CardCredit
                | PaymentType::CardOther => day.card_cents += amount,
                _ => day.other_cents += amount,
            }
            if total.amount_type == PaymentLineType::Rounding {
                day.rounding_cents += amount;
            }
        }
    }
    day
}
