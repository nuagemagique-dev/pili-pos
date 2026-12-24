//! The tickets a handheld prints on its own 58 mm printer.

use pos_core::config::PaperWidth;
use pos_db::handheld as store;
use pos_db::queries::prints;
use pos_fiscal::ticket::FiscalTicket;
use pos_lan_types::{Ack, Document, ErrorBody, PrintedRequest, TicketClaimReply, codes};

use rusqlite::Connection;

use super::{Caller, internal};
use crate::state::AppState;

pub(super) fn document(ticket: &FiscalTicket) -> Document {
    Document::from_escpos(&pos_print::receipt::format_receipt(
        ticket,
        PaperWidth::Handheld,
    ))
}

/// `not_found` unless the sale settled a payment of this device.
fn own_sale(db: &Connection, caller: &Caller, event_id: i64) -> Result<(), ErrorBody> {
    if store::is_sale_of_device(db, event_id, caller.device.id).map_err(internal)? {
        Ok(())
    } else {
        Err(ErrorBody::new(codes::NOT_FOUND))
    }
}

/// The device is about to print the VAT ticket of the sale `event_id`: for two
/// minutes the till does not. `handheld_ticket_claimed` while somebody else
/// prints it, the till included.
pub fn claim_ticket(
    state: &AppState,
    caller: &Caller,
    event_id: i64,
) -> Result<TicketClaimReply, ErrorBody> {
    let db = state.db.lock().map_err(internal)?;
    let tx = store::write(&db).map_err(internal)?;
    own_sale(&tx, caller, event_id)?;
    if prints::original_printed(&tx, event_id).map_err(internal)? {
        return Ok(TicketClaimReply {
            already_printed: true,
        });
    }
    // The till takes its own claim first, then reads ours under the database
    // lock held here: one of the two sees the other.
    let till_prints = state
        .originals_printing
        .lock()
        .map_err(internal)?
        .contains(&event_id);
    if till_prints || !store::claim_ticket(&tx, event_id, caller.device.id).map_err(internal)? {
        return Err(ErrorBody::new(codes::HANDHELD_TICKET_CLAIMED));
    }
    tx.commit().map_err(internal)?;
    Ok(TicketClaimReply {
        already_printed: false,
    })
}

/// The device could not print it: the till may, at once.
pub fn release_ticket(state: &AppState, caller: &Caller, event_id: i64) -> Result<Ack, ErrorBody> {
    let db = state.db.lock().map_err(internal)?;
    store::release_ticket(&db, event_id, caller.device.id).map_err(internal)?;
    Ok(Ack {})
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
    own_sale(&db, caller, event_id)?;
    if prints::record_original_print(&db, event_id).map_err(internal)? {
        tracing::info!(event_id, printed_at = %request.printed_at, "ticket printed on a handheld");
    }
    Ok(Ack {})
}
