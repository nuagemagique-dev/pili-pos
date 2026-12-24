//! The tickets a handheld prints on its own 58 mm printer.

use pos_core::config::PaperWidth;
use pos_db::handheld as store;
use pos_db::queries::prints;
use pos_fiscal::ticket::FiscalTicket;
use pos_lan_types::{Ack, Document, ErrorBody, PrintedRequest, codes};

use super::{Caller, internal};
use crate::state::AppState;

pub(super) fn document(ticket: &FiscalTicket) -> Document {
    Document::from_escpos(&pos_print::receipt::format_receipt(
        ticket,
        PaperWidth::Handheld,
    ))
}

/// Record that the handheld printed the VAT ticket of the sale `event_id`:
/// from then on the till refuses to print the original again. Repeating it
/// changes nothing. Only for a sale that settled a payment of this device.
pub fn ticket_printed(
    state: &AppState,
    caller: &Caller,
    event_id: i64,
    request: &PrintedRequest,
) -> Result<Ack, ErrorBody> {
    chrono::DateTime::parse_from_rfc3339(&request.printed_at)
        .map_err(|_| ErrorBody::new(codes::BAD_REQUEST))?;
    let db = state.db.lock().map_err(internal)?;
    if !store::is_sale_of_device(&db, event_id, caller.device.id).map_err(internal)? {
        return Err(ErrorBody::new(codes::NOT_FOUND));
    }
    if prints::record_original_print(&db, event_id).map_err(internal)? {
        tracing::info!(event_id, printed_at = %request.printed_at, "ticket printed on a handheld");
    }
    Ok(Ack {})
}
