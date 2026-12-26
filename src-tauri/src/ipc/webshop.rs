use tauri::State;

use pos_engine::commands::checkout::CheckoutResult;
use pos_engine::commands::webshop::{
    AcceptRequest, AcceptResult, CancelRequest, HandoverRequest, RefundRequest,
};

use super::Managed;

#[tauri::command]
pub async fn webshop_accept_order(
    state: State<'_, Managed>,
    req: AcceptRequest,
) -> Result<AcceptResult, String> {
    pos_engine::commands::webshop::do_accept_webshop_order(
        state.inner(),
        req.order_id,
        req.confirmed_time.as_deref(),
    )
    .await
}

#[tauri::command]
pub async fn webshop_handover_order(
    state: State<'_, Managed>,
    req: HandoverRequest,
) -> Result<CheckoutResult, String> {
    pos_engine::commands::webshop::do_handover_webshop_order(
        state.inner(),
        req.order_id,
        &req.payments,
        req.delivery.as_ref(),
    )
    .await
}

#[tauri::command(async)]
pub fn webshop_reject_order(
    state: State<'_, Managed>,
    order_id: i64,
    reason: Option<String>,
) -> Result<(), String> {
    pos_engine::commands::webshop::do_reject_webshop_order(
        state.inner(),
        order_id,
        reason.as_deref(),
    )
}

#[tauri::command(async)]
pub fn webshop_complete_order(state: State<'_, Managed>, order_id: i64) -> Result<(), String> {
    pos_engine::commands::webshop::do_complete_webshop_order(state.inner(), order_id)
}

#[tauri::command]
pub async fn webshop_cancel_order(
    state: State<'_, Managed>,
    req: CancelRequest,
) -> Result<CheckoutResult, String> {
    pos_engine::commands::webshop::do_cancel_webshop_order(state.inner(), &req).await
}

#[tauri::command]
pub async fn webshop_refund_order(
    state: State<'_, Managed>,
    req: RefundRequest,
) -> Result<CheckoutResult, String> {
    pos_engine::commands::webshop::do_refund_webshop_order(
        state.inner(),
        req.order_id,
        &req.employee_insz,
        req.delivery.as_ref(),
    )
    .await
}

#[tauri::command]
pub async fn webshop_close_cancelled_order(
    state: State<'_, Managed>,
    order_id: i64,
) -> Result<CheckoutResult, String> {
    pos_engine::commands::webshop::do_close_cancelled_webshop_order(state.inner(), order_id).await
}
