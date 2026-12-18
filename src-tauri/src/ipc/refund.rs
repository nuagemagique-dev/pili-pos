use pos_db::queries::fiscal::RefundableEvent;
use tauri::State;

use pos_engine::commands::checkout::CheckoutResult;
use pos_engine::commands::delivery::TicketDeliveryRequest;
use pos_engine::commands::refund::{RefundItem, RefundPreview, TicketLookup};

use super::Managed;

/// List recent closed N-events that can be refunded.
#[tauri::command(async)]
pub fn list_refundable_events(
    state: State<'_, Managed>,
    limit: Option<i64>,
) -> Result<Vec<RefundableEvent>, String> {
    pos_engine::commands::refund::do_list_refundable_events(state.inner(), limit)
}

/// Find a ticket of the archive by the number printed on it, for the copy and
/// the refund (managers only). A sale that cannot be refunded carries the reason.
#[tauri::command(async)]
pub fn find_ticket_by_number(
    state: State<'_, Managed>,
    number: i64,
) -> Result<TicketLookup, String> {
    pos_engine::commands::refund::do_find_ticket_by_number(state.inner(), number)
}

/// What the cash refund of `items` would sign (discounts and rounding
/// included) and what is left to refund of each line (managers only).
/// Nothing is signed or kept.
#[tauri::command(async)]
pub fn refund_preview(
    state: State<'_, Managed>,
    original_fiscal_event_id: i64,
    items: Vec<RefundItem>,
) -> Result<RefundPreview, String> {
    pos_engine::commands::refund::do_refund_preview(state.inner(), original_fiscal_event_id, items)
}

/// Process a full or partial refund for a previously signed ticket.
///
/// Creates a new Event N with:
/// - negative-quantity lines (negQuantityReason = REFUND)
/// - fdmRef referencing the original ticket
/// - cash payment (refund handed to customer)
///
/// Archives the event, prints a REFUND receipt, opens the drawer.
#[tauri::command]
pub async fn refund_checkout(
    state: State<'_, Managed>,
    original_fiscal_event_id: i64,
    items: Vec<RefundItem>,
    employee_insz: String,
    delivery: Option<TicketDeliveryRequest>,
) -> Result<CheckoutResult, String> {
    pos_engine::commands::refund::do_refund_checkout_with(
        state.inner(),
        original_fiscal_event_id,
        items,
        employee_insz,
        delivery.as_ref(),
    )
    .await
}
