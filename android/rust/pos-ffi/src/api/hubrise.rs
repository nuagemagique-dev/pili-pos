//! The online orders facade (engine modules hubrise, webshop): 14 cert commands as async
//! methods of [`PosEngine`].
//!
//! Each method mirrors its Tauri wrapper (`src-tauri/src/ipc/{hubrise,webshop}.rs`): the same
//! parameter names (`req` for the request records), the single engine call, run on the blocking
//! pool for a synchronous engine function and on the engine's runtime for an async one. The two
//! wrappers declared `async` over a synchronous engine function (`hubrise_patch_order_status`,
//! `hubrise_set_confirmed_time`, a queue write in SQLite) go through `spawn`, like the Tauri
//! wrapper that runs them on the async runtime: the command map and the parity check classify
//! a command by its wrapper. Inputs go through `convert::inp`, outputs
//! through `convert::out`; `hubrise_set_channel` answers an `i64` (the engine's `usize`).
//!
//! The online order commands refuse with the `hubrise_*` and `webshop_*` codes: `hubrise_disabled`
//! while the integration is switched off, `hubrise_not_configured` without the `pili_api` section
//! of `pos.json`, `hubrise_not_connected` when pili-api refuses the token.

use pos_engine::commands::delivery::TicketDeliveryRequest as EngineDeliveryRequest;
use pos_fiscal::payment::PaymentPart as EnginePaymentPart;

use crate::api::checkout::{checkout_out, signed_or_partial};
use crate::convert;
use crate::core::PosEngine;
use crate::error::PosError;
use crate::records::common::CheckoutResult;
use crate::records::hubrise::{
    AcceptRequest, AcceptResult, CancelRequest, CatalogExportOutcome, CatalogSyncOutcome,
    CatalogSyncStatus, Channel, HandoverRequest, OnlineOrdersStatus, PatchStatusRequest,
    RefundRequest, SetConfirmedTimeRequest, WebshopOrderSummary, count,
};

// The closures name the engine function at the call, which `check_command_parity.py` looks for.
#[expect(
    clippy::redundant_closure,
    reason = "check_command_parity.py wants the engine call spelled out"
)]
#[uniffi::export]
impl PosEngine {
    /// The online orders kept locally, newest first.
    pub async fn hubrise_list_webshop_orders(&self) -> Result<Vec<WebshopOrderSummary>, PosError> {
        let orders = self
            .blocking(|state| pos_engine::commands::hubrise::do_list_webshop_orders(state))
            .await?;
        convert::out(&orders)
    }

    /// Queue a status change for `HubRise` and show it at once on the POS.
    pub async fn hubrise_patch_order_status(
        &self,
        req: PatchStatusRequest,
    ) -> Result<(), PosError> {
        let req: pos_engine::commands::hubrise::PatchStatusRequest = convert::inp(&req)?;
        self.spawn(move |engine| async move {
            pos_engine::commands::hubrise::do_patch_order_status(
                &engine,
                &req.hubrise_order_id,
                &req.new_status,
            )
        })
        .await
    }

    /// Queue a new `confirmed_time` for `HubRise` and show it at once.
    pub async fn hubrise_set_confirmed_time(
        &self,
        req: SetConfirmedTimeRequest,
    ) -> Result<(), PosError> {
        let req: pos_engine::commands::hubrise::SetConfirmedTimeRequest = convert::inp(&req)?;
        self.spawn(move |engine| async move {
            pos_engine::commands::hubrise::do_set_confirmed_time(
                &engine,
                &req.hubrise_order_id,
                &req.confirmed_time,
            )
        })
        .await
    }

    /// The online orders link: pili-api health, queue, failed and late orders.
    pub async fn online_orders_status(&self) -> Result<OnlineOrdersStatus, PosError> {
        let status = self
            .blocking(|state| pos_engine::commands::hubrise::do_online_orders_status(state))
            .await?;
        convert::out(&status)
    }

    /// Pull the online orders from pili-api now; answers how many orders the pass read.
    pub async fn pull_online_orders(&self) -> Result<i64, PosError> {
        let read = self
            .spawn(|engine| async move {
                pos_engine::commands::hubrise::do_pull_online_orders(&engine).await
            })
            .await?;
        count(read)
    }

    /// Send the menu to pili-api (the manual catalog export).
    pub async fn export_catalog(&self) -> Result<CatalogExportOutcome, PosError> {
        let outcome = self
            .spawn(|engine| async move {
                pos_engine::commands::hubrise::do_export_catalog(&engine).await
            })
            .await?;
        convert::out(&outcome)
    }

    /// Sync the menu with pili-api now (push, then the dashboard's changes); managers only.
    pub async fn sync_catalog_now(&self) -> Result<CatalogSyncOutcome, PosError> {
        let outcome = self
            .spawn(|engine| async move {
                pos_engine::commands::menu_sync::do_sync_catalog_now(&engine).await
            })
            .await?;
        convert::out(&outcome)
    }

    /// The menu sync panel (managers): pending changes, last sync, error and the refused changes.
    pub async fn catalog_sync_status(&self) -> Result<CatalogSyncStatus, PosError> {
        let status = self
            .blocking(|state| pos_engine::commands::menu_sync::do_catalog_sync_status(state))
            .await?;
        convert::out(&status)
    }

    /// How each `HubRise` channel is signed.
    pub async fn hubrise_list_channels(&self) -> Result<Vec<Channel>, PosError> {
        let channels = self
            .blocking(|state| pos_engine::commands::hubrise::do_list_channels(state))
            .await?;
        convert::out(&channels)
    }

    /// Add or change a channel; pending orders resolve again. Answers how many of them now
    /// resolve cleanly.
    pub async fn hubrise_set_channel(&self, channel: Channel) -> Result<i64, PosError> {
        let channel: pos_hubrise::webshop::Channel = convert::inp(&channel)?;
        let resolved = self
            .blocking(move |state| pos_engine::commands::hubrise::do_set_channel(state, &channel))
            .await?;
        count(resolved)
    }

    /// Accept an online order: sign it (prepaid) or register it (unpaid) and tell `HubRise`.
    pub async fn webshop_accept_order(&self, req: AcceptRequest) -> Result<AcceptResult, PosError> {
        let req: pos_engine::commands::webshop::AcceptRequest = convert::inp(&req)?;
        let result = self
            .spawn(move |engine| async move {
                pos_engine::commands::webshop::do_accept_webshop_order(
                    &engine,
                    req.order_id,
                    req.confirmed_time.as_deref(),
                )
                .await
            })
            .await?;
        Ok(accept_out(&result))
    }

    /// Collect an unpaid online order ("Encaisser").
    pub async fn webshop_handover_order(
        &self,
        req: HandoverRequest,
    ) -> Result<CheckoutResult, PosError> {
        let req: pos_engine::commands::webshop::HandoverRequest = convert::inp(&req)?;
        let result = self
            .spawn(move |engine| async move {
                let payments: &[EnginePaymentPart] = &req.payments;
                let delivery: Option<&EngineDeliveryRequest> = req.delivery.as_ref();
                pos_engine::commands::webshop::do_handover_webshop_order(
                    &engine,
                    req.order_id,
                    payments,
                    delivery,
                )
                .await
            })
            .await?;
        Ok(checkout_out(&result))
    }

    /// Reject an online order (never signed), with the reason staff gave, if any.
    pub async fn webshop_reject_order(
        &self,
        order_id: i64,
        reason: Option<String>,
    ) -> Result<(), PosError> {
        self.blocking(move |state| {
            pos_engine::commands::webshop::do_reject_webshop_order(
                state,
                order_id,
                reason.as_deref(),
            )
        })
        .await
    }

    /// Mark an online order completed.
    pub async fn webshop_complete_order(&self, order_id: i64) -> Result<(), PosError> {
        self.blocking(move |state| {
            pos_engine::commands::webshop::do_complete_webshop_order(state, order_id)
        })
        .await
    }

    /// Cancel an accepted online order at the POS (a manager confirms), then refund or close it.
    pub async fn webshop_cancel_order(
        &self,
        req: CancelRequest,
    ) -> Result<CheckoutResult, PosError> {
        let req: pos_engine::commands::webshop::CancelRequest = convert::inp(&req)?;
        let result = self
            .spawn(move |engine| async move {
                pos_engine::commands::webshop::do_cancel_webshop_order(&engine, &req).await
            })
            .await?;
        Ok(checkout_out(&result))
    }

    /// Refund a signed online order `HubRise` cancelled (a manager confirms).
    pub async fn webshop_refund_order(
        &self,
        req: RefundRequest,
    ) -> Result<CheckoutResult, PosError> {
        let req: pos_engine::commands::webshop::RefundRequest = convert::inp(&req)?;
        let result = self
            .spawn(move |engine| async move {
                pos_engine::commands::webshop::do_refund_webshop_order(
                    &engine,
                    req.order_id,
                    &req.employee_insz,
                    req.delivery.as_ref(),
                )
                .await
            })
            .await?;
        Ok(checkout_out(&result))
    }

    /// Close a cancelled online order that was only registered (P) with corrections and an N at 0.
    pub async fn webshop_close_cancelled_order(
        &self,
        order_id: i64,
    ) -> Result<CheckoutResult, PosError> {
        let result = self
            .spawn(move |engine| async move {
                pos_engine::commands::webshop::do_close_cancelled_webshop_order(&engine, order_id)
                    .await
            })
            .await?;
        Ok(checkout_out(&result))
    }
}

/// The answer of `webshop_accept_order`: the order is already signed (N or P) when the engine
/// answers, so a contract failure keeps the signed outcome (the rule of [`checkout_out`]).
fn accept_out(result: &pos_engine::commands::webshop::AcceptResult) -> AcceptResult {
    signed_or_partial(convert::out(result), Some(result.fiscal_event_id), || {
        accept_partial(result)
    })
}

/// The fallback of [`accept_out`]: the fiscal state, the archive id and the kitchen print, with
/// the sale converted by [`checkout_out`] (its parts on their own).
fn accept_partial(result: &pos_engine::commands::webshop::AcceptResult) -> AcceptResult {
    AcceptResult {
        fiscal_state: result.fiscal_state.clone(),
        fiscal_event_id: result.fiscal_event_id,
        sale: result.sale.as_ref().map(checkout_out),
        kitchen_printed: result.kitchen_printed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::checkout::tests::populated_sale;
    use pos_engine::commands::webshop::AcceptResult as EngineAcceptResult;

    fn accepted_prepaid() -> EngineAcceptResult {
        EngineAcceptResult {
            fiscal_state: "signed_n".into(),
            fiscal_event_id: 42,
            sale: Some(populated_sale()),
            kitchen_printed: true,
        }
    }

    #[test]
    fn the_accept_fallback_converts_every_part_of_a_full_answer() {
        let result = accepted_prepaid();
        let whole: AcceptResult = convert::out(&result).expect("the whole answer converts");
        assert!(whole.sale.as_ref().is_some_and(|s| s.ticket.is_some()));
        assert_eq!(accept_partial(&result), whole);
        assert_eq!(accept_out(&result), whole);
    }

    #[test]
    fn a_contract_failure_after_acceptance_keeps_the_signed_outcome() {
        let result = accepted_prepaid();
        let whole: AcceptResult = convert::out(&result).expect("the whole answer converts");
        let failed: Result<AcceptResult, PosError> = Err(PosError::Internal {
            detail: "contract: test".into(),
        });
        let record = signed_or_partial(failed, Some(result.fiscal_event_id), || {
            accept_partial(&result)
        });
        assert_eq!(record, whole);
    }
}
