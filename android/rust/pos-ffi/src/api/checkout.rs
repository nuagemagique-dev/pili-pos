//! The checkout facade (engine modules checkout, unpaid, refund, copy, delivery, print): 16
//! cert commands as async methods of [`PosEngine`], plus the money helpers `settle_preview` and
//! `cash_due_cents` (PD62).
//!
//! Each method mirrors its Tauri wrapper (`src-tauri/src/ipc/{checkout,unpaid,refund,copy,
//! delivery,print}.rs`): the same parameter names, the single engine call (`do_checkout_split`,
//! `do_copy_ticket_with`, `do_refund_checkout_with` for the three `_with` commands), run on the
//! blocking pool for a synchronous engine function and on the engine's runtime for an async one.
//! Inputs go through `convert::inp`, outputs through `convert::out`, except the answers of the
//! signing commands: [`checkout_out`] and [`copy_out`] never turn a signed event into an error.
//!
//! `check_fdm_status` and `list_fiscal_events` answer a `serde_json::Value` in the engine; here
//! they are typed ([`FdmStatusReport`], `Vec<FiscalEventSummary>`) from that JSON.

use std::collections::HashMap;

use pos_engine::commands::checkout::CheckoutResult as EngineCheckoutResult;
use pos_engine::commands::copy::CopyResult as EngineCopyResult;
use pos_engine::commands::delivery::TicketDeliveryRequest as EngineDeliveryRequest;
use pos_engine::commands::errors;
use pos_engine::commands::refund::RefundItem as EngineRefundItem;
use pos_fiscal::payment::{self as engine_payment, PaymentError, PaymentPart as EnginePaymentPart};

use crate::convert;
use crate::core::PosEngine;
use crate::error::PosError;
use crate::records::checkout::{
    CopyResult, CopyableTicket, DeliveryView, FdmStatusReport, FiscalEventSummary, MailStatus,
    RefundItem, RefundPreview, RefundableEvent, SettledPaymentRow, SettlementPreview, TicketLookup,
};
use crate::records::common::{CheckoutResult, PaymentPart, TicketDeliveryRequest};

#[uniffi::export]
impl PosEngine {
    /// Sign and close a sale paid in one or several parts.
    pub async fn checkout(
        &self,
        order_id: i64,
        payments: Vec<PaymentPart>,
        delivery: Option<TicketDeliveryRequest>,
    ) -> Result<CheckoutResult, PosError> {
        let payments: Vec<EnginePaymentPart> = convert::inp(&payments)?;
        let delivery: Option<EngineDeliveryRequest> = convert::inp(&delivery)?;
        let result = self
            .spawn(move |engine| async move {
                pos_engine::commands::checkout::do_checkout_split(
                    &engine,
                    order_id,
                    &payments,
                    delivery.as_ref(),
                )
                .await
            })
            .await?;
        Ok(checkout_out(&result))
    }

    /// Check the FDM connection and read its status (messages in the operator's language).
    pub async fn check_fdm_status(&self) -> Result<FdmStatusReport, PosError> {
        let value = self
            .spawn(|engine| async move {
                pos_engine::commands::checkout::do_check_fdm_status(&engine).await
            })
            .await?;
        convert::out(&value)
    }

    /// Close an order unpaid, confirmed by a manager's INSZ and PIN (no PIN: the staff switch option
    /// stands in for it, else `pin_required`).
    pub async fn close_unpaid(
        &self,
        order_id: i64,
        insz: String,
        pin: Option<String>,
    ) -> Result<CheckoutResult, PosError> {
        let result = self
            .spawn(move |engine| async move {
                pos_engine::commands::unpaid::do_close_unpaid(
                    &engine,
                    order_id,
                    &insz,
                    pin.as_deref(),
                )
                .await
            })
            .await?;
        Ok(checkout_out(&result))
    }

    /// Recent closed sales that can be refunded.
    pub async fn list_refundable_events(
        &self,
        limit: Option<i64>,
    ) -> Result<Vec<RefundableEvent>, PosError> {
        let events = self
            .blocking(move |state| {
                pos_engine::commands::refund::do_list_refundable_events(state, limit)
            })
            .await?;
        convert::out(&events)
    }

    /// Find a ticket of the archive by the number printed on it (managers only), for the copy and
    /// the refund. A sale that cannot be refunded carries the reason.
    pub async fn find_ticket_by_number(&self, number: i64) -> Result<TicketLookup, PosError> {
        let lookup = self
            .blocking(move |state| {
                pos_engine::commands::refund::do_find_ticket_by_number(state, number)
            })
            .await?;
        convert::out(&lookup)
    }

    /// What the cash refund of `items` from a signed sale would sign, and what is left to refund
    /// of each of its lines (managers only). Nothing is signed or kept; empty `items` give the
    /// lines alone. A refund that would be refused carries its code in `error`.
    pub async fn refund_preview(
        &self,
        original_fiscal_event_id: i64,
        items: Vec<RefundItem>,
    ) -> Result<RefundPreview, PosError> {
        let items: Vec<EngineRefundItem> = convert::inp(&items)?;
        let preview = self
            .blocking(move |state| {
                pos_engine::commands::refund::do_refund_preview(
                    state,
                    original_fiscal_event_id,
                    items,
                )
            })
            .await?;
        convert::out(&preview)
    }

    /// Refund a signed sale, in full or in part.
    pub async fn refund_checkout(
        &self,
        original_fiscal_event_id: i64,
        items: Vec<RefundItem>,
        employee_insz: String,
        delivery: Option<TicketDeliveryRequest>,
    ) -> Result<CheckoutResult, PosError> {
        let items: Vec<EngineRefundItem> = convert::inp(&items)?;
        let delivery: Option<EngineDeliveryRequest> = convert::inp(&delivery)?;
        let result = self
            .spawn(move |engine| async move {
                pos_engine::commands::refund::do_refund_checkout_with(
                    &engine,
                    original_fiscal_event_id,
                    items,
                    employee_insz,
                    delivery.as_ref(),
                )
                .await
            })
            .await?;
        Ok(checkout_out(&result))
    }

    /// Create a copy (event C) of a previous fiscal event.
    pub async fn copy_ticket(
        &self,
        fiscal_event_id: i64,
        employee_insz: String,
        delivery: Option<TicketDeliveryRequest>,
    ) -> Result<CopyResult, PosError> {
        let delivery: Option<EngineDeliveryRequest> = convert::inp(&delivery)?;
        let result = self
            .spawn(move |engine| async move {
                pos_engine::commands::copy::do_copy_ticket_with(
                    &engine,
                    fiscal_event_id,
                    employee_insz,
                    delivery.as_ref(),
                )
                .await
            })
            .await?;
        Ok(copy_out(&result))
    }

    /// Recent tickets a customer received, for the copy picker (managers only).
    pub async fn list_copyable_tickets(
        &self,
        limit: Option<i64>,
    ) -> Result<Vec<CopyableTicket>, PosError> {
        let tickets = self
            .blocking(move |state| {
                pos_engine::commands::copy::do_list_copyable_tickets(state, limit)
            })
            .await?;
        convert::out(&tickets)
    }

    /// Recent fiscal events.
    pub async fn list_fiscal_events(
        &self,
        limit: Option<i64>,
    ) -> Result<Vec<FiscalEventSummary>, PosError> {
        let events = self
            .blocking(move |state| pos_engine::commands::copy::do_list_fiscal_events(state, limit))
            .await?;
        convert::out(&events)
    }

    /// Email availability for the ticket picker.
    pub async fn check_mail_status(&self) -> Result<MailStatus, PosError> {
        let status = self
            .spawn(|engine| async move {
                pos_engine::commands::delivery::do_check_mail_status(&engine).await
            })
            .await?;
        convert::out(&status)
    }

    /// Recent ticket deliveries (never the address itself).
    pub async fn list_ticket_deliveries(
        &self,
        limit: Option<i64>,
    ) -> Result<Vec<DeliveryView>, PosError> {
        let deliveries = self
            .blocking(move |state| {
                pos_engine::commands::delivery::do_list_ticket_deliveries(state, limit)
            })
            .await?;
        convert::out(&deliveries)
    }

    /// Print an original that was never printed (printer failure at checkout, or a digital
    /// ticket whose email did not go out).
    pub async fn print_missing_original(&self, fiscal_event_id: i64) -> Result<(), PosError> {
        self.spawn(move |engine| async move {
            pos_engine::commands::delivery::do_print_missing_original(&engine, fiscal_event_id)
                .await
        })
        .await
    }

    /// Whether the ticket printer is reachable.
    pub async fn check_printer(&self) -> Result<bool, PosError> {
        self.spawn(
            |engine| async move { pos_engine::commands::print::do_check_printer(&engine).await },
        )
        .await
    }

    /// Whether the bar / kitchen printer is reachable; `None` when the terminal has none.
    pub async fn check_kitchen_printer(&self) -> Result<Option<bool>, PosError> {
        self.spawn(|engine| async move {
            pos_engine::commands::print::do_check_kitchen_printer(&engine).await
        })
        .await
    }

    /// Print the kitchen ticket of an online order (non-fiscal).
    pub async fn print_webshop_kitchen(&self, order_id: i64) -> Result<(), PosError> {
        self.spawn(move |engine| async move {
            pos_engine::commands::print::do_print_webshop_kitchen(&engine, order_id).await
        })
        .await
    }

    /// Print the customer slip of an online order (non-fiscal).
    pub async fn print_webshop_customer(&self, order_id: i64) -> Result<(), PosError> {
        self.spawn(move |engine| async move {
            pos_engine::commands::print::do_print_webshop_customer(&engine, order_id).await
        })
        .await
    }
}

// ───────────────────────────── Money helpers (PD62) ─────────────────────────────

/// The answer of a command that ends a sale or a refund (checkout, unpaid, refund, online order
/// handover, refund and closing). The engine has already signed and archived the event when it
/// answers, so a record that does not convert must not reach Kotlin as an error (the till would
/// show a failed sale for a signed one): the contract failure is logged by `convert::out`, and
/// the answer is [`checkout_partial`].
pub(crate) fn checkout_out(result: &EngineCheckoutResult) -> CheckoutResult {
    signed_or_partial(convert::out(result), result.fiscal_event_id, || {
        checkout_partial(result)
    })
}

/// The fallback of [`checkout_out`]: the outcome, its error text and the archive id, with each
/// other part converted on its own (a part that does not convert is left out).
fn checkout_partial(result: &EngineCheckoutResult) -> CheckoutResult {
    CheckoutResult {
        success: result.success,
        ticket: convert::out(&result.ticket).unwrap_or(None),
        error: result.error.clone(),
        fdm_connected: result.fdm_connected,
        fiscal_event_id: result.fiscal_event_id,
        delivery: convert::out(&result.delivery).unwrap_or(None),
        kitchen_slip: convert::out(&result.kitchen_slip).unwrap_or(None),
        gift_voucher_prints: convert::out(&result.gift_voucher_prints).unwrap_or_default(),
        recovered: result.recovered,
    }
}

/// The answer of `copy_ticket` (a signed C event): same rule as [`checkout_out`].
fn copy_out(result: &EngineCopyResult) -> CopyResult {
    signed_or_partial(convert::out(result), result.fiscal_event_id, || {
        copy_partial(result)
    })
}

/// The fallback of [`copy_out`]: same rule as [`checkout_partial`].
fn copy_partial(result: &EngineCopyResult) -> CopyResult {
    CopyResult {
        success: result.success,
        error: result.error.clone(),
        ticket: convert::out(&result.ticket).unwrap_or(None),
        fiscal_event_id: result.fiscal_event_id,
        delivery: convert::out(&result.delivery).unwrap_or(None),
        paper: convert::out(&result.paper).unwrap_or(None),
    }
}

/// The record `converted`, or, when the answer of a signed event did not convert, `partial()`
/// (logged with the archive id).
pub(crate) fn signed_or_partial<F>(
    converted: Result<F, PosError>,
    fiscal_event_id: Option<i64>,
    partial: impl FnOnce() -> F,
) -> F {
    converted.unwrap_or_else(|_| {
        tracing::error!(
            ?fiscal_event_id,
            "signing answer: contract failure, partial answer sent instead"
        );
        partial()
    })
}

/// The error `pos_engine::commands::checkout` answers for a refused payment: the code alone, no
/// values.
fn payment_error(e: PaymentError) -> PosError {
    let code = match e {
        PaymentError::Invalid => errors::PAYMENT_INVALID,
        PaymentError::ExceedsTotal => errors::PAYMENT_EXCEEDS_TOTAL,
        PaymentError::Incomplete => errors::PAYMENT_INCOMPLETE,
    };
    PosError::Coded {
        code: code.to_string(),
        params: HashMap::new(),
    }
}

/// How `parts` settle a sale of `total_cents`: the payment lines, the cash rounding and the cash
/// to hand over. Refused with the codes `checkout` answers: `payment_invalid`,
/// `payment_exceeds_total` or `payment_incomplete`. Like `checkout`, a part whose method is not
/// offered at the till (app, online) is `payment_invalid`.
#[uniffi::export]
#[expect(
    clippy::unused_async,
    reason = "UniFFI exports it as a Kotlin suspend fun: the signature is the contract"
)]
pub async fn settle_preview(
    total_cents: i64,
    parts: Vec<PaymentPart>,
) -> Result<SettlementPreview, PosError> {
    let parts: Vec<EnginePaymentPart> = convert::inp(&parts)?;
    if parts.iter().any(|p| !p.method.is_offered_at_till()) {
        return Err(payment_error(PaymentError::Invalid));
    }
    let settlement = engine_payment::settle(total_cents, &parts).map_err(payment_error)?;
    let payments: Vec<SettledPaymentRow> = settlement
        .payments
        .iter()
        .map(|p| {
            Ok(SettledPaymentRow {
                method: convert::out(&p.method)?,
                amount_cents: p.amount_cents,
            })
        })
        .collect::<Result<_, PosError>>()?;
    Ok(SettlementPreview {
        payments,
        rounding_cents: settlement.rounding_cents,
        cash_due_cents: settlement.cash_due_cents(),
        has_cash: settlement.has_cash(),
    })
}

/// The cash to hand over for a sale of `total_cents` paid with `parts`: `settle_preview`'s
/// `cash_due_cents`.
#[uniffi::export]
pub async fn cash_due_cents(total_cents: i64, parts: Vec<PaymentPart>) -> Result<i64, PosError> {
    Ok(settle_preview(total_cents, parts).await?.cash_due_cents)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::records::common::SlipOutcome;
    use pos_engine::commands::bar_slip::SlipOutcome as EngineSlipOutcome;
    use pos_engine::commands::delivery::{DeliveryOutcome, EmailStatus, PaperOutcome};
    use pos_engine::commands::gift_vouchers::GiftVoucherPrint;
    use pos_fiscal::ticket::FiscalTicket;
    use pos_fiscal::types::TicketMedium;

    fn signed_sale() -> EngineCheckoutResult {
        EngineCheckoutResult {
            success: true,
            ticket: None,
            error: None,
            fdm_connected: true,
            fiscal_event_id: Some(42),
            delivery: None,
            kitchen_slip: Some(EngineSlipOutcome::Failed),
            gift_voucher_prints: Vec::new(),
            recovered: false,
        }
    }

    /// A ticket with every optional part filled (control data, VAT, payments, original).
    fn full_ticket() -> FiscalTicket {
        let fdm_ref = serde_json::json!({
            "fdmId": "FDM02030462",
            "fdmDateTime": "2026-12-18T10:00:00+01:00",
            "eventLabel": "N",
            "eventCounter": 12,
            "totalCounter": 40,
        });
        serde_json::from_value(serde_json::json!({
            "restaurant_name": "Tokyo Sushi Bar",
            "restaurant_address": "Rue Test 1, 4000 Liege",
            "restaurant_vat": "BE0499999960",
            "restaurant_est_no": "2123456789",
            "restaurant_legal_name": "Societe Exemple SRL",
            "pos_id": "CPOS0031234567",
            "pos_sw_version": "pili-pos-android/0.1.19",
            "terminal_id": "POS1",
            "device_id": "aa:bb:cc:dd:ee:ff",
            "operator": "Marie",
            "pos_datetime": "2026-12-18T10:00:00+01:00",
            "ticket_number": 12,
            "event_label": "N",
            "is_training": false,
            "lines": [{
                "quantity": 2.0,
                "description": "Saumon roll",
                "unit_price": 7.68,
                "total": 15.36,
                "vat_code": "B",
            }, {
                "quantity": 0.412,
                "description": "Poke bowl",
                "unit_price": 24.9,
                "total": 10.26,
                "vat_code": "B",
                "weighed": true,
            }],
            "subtotal": 15.36,
            "total": 15.35,
            "vat_breakdown": [{
                "label": "B",
                "rate": 12.0,
                "taxableAmount": 13.71,
                "vatAmount": 1.65,
                "totalAmount": 15.36,
                "outOfScope": false,
            }],
            "payments": [{"method": "Card", "amount": 15.35, "brand": "Bancontact"}],
            "rounding": -0.01,
            "fdm_ref": fdm_ref,
            "short_signature": "ABCDEFGHIJKLMNOPQRST",
            "verification_url": "https://example.be/q",
            "footer": ["Merci"],
            "ticket_type_label": "TICKET DE CAISSE T.V.A.",
            "is_refund": false,
            "lang": "fr",
            "original": {"fdm_ref": fdm_ref, "short_signature": "TSRQPONMLKJIHGFEDCBA"},
            "copy_made_at": "2026-12-18T10:05:00+01:00",
            "unpaid": false,
        }))
        .expect("a fiscal ticket")
    }

    fn full_delivery() -> DeliveryOutcome {
        DeliveryOutcome {
            fiscal_event_id: 42,
            delivery_id: Some(5),
            medium: TicketMedium::PaperDigital,
            email: EmailStatus::Queued,
            recipient_hint: Some("c***@example.be".into()),
            paper_printed: false,
            needs_paper: true,
            printer_warning: Some("paper_end".into()),
        }
    }

    /// A signed sale with every part filled: ticket, delivery, kitchen slip, voucher prints.
    pub(crate) fn populated_sale() -> EngineCheckoutResult {
        EngineCheckoutResult {
            success: true,
            ticket: Some(full_ticket()),
            error: Some("printer_offline".into()),
            fdm_connected: true,
            fiscal_event_id: Some(42),
            delivery: Some(full_delivery()),
            kitchen_slip: Some(EngineSlipOutcome::Printed),
            gift_voucher_prints: vec![
                GiftVoucherPrint {
                    voucher_id: 3,
                    kind: "voucher".into(),
                    outcome: EngineSlipOutcome::Printed,
                },
                GiftVoucherPrint {
                    voucher_id: 4,
                    kind: "balance".into(),
                    outcome: EngineSlipOutcome::Failed,
                },
            ],
            recovered: true,
        }
    }

    fn populated_copy() -> EngineCopyResult {
        EngineCopyResult {
            success: true,
            error: None,
            ticket: Some(full_ticket()),
            fiscal_event_id: Some(43),
            delivery: Some(full_delivery()),
            paper: Some(PaperOutcome {
                printed: true,
                printer_warning: Some("paper_end".into()),
            }),
        }
    }

    fn contract_failure<F>() -> Result<F, PosError> {
        Err(PosError::Internal {
            detail: "contract: test".into(),
        })
    }

    #[test]
    fn a_signed_sale_converts_whole() {
        let record = checkout_out(&signed_sale());
        assert!(record.success);
        assert_eq!(record.fiscal_event_id, Some(42));
        assert_eq!(record.kitchen_slip, Some(SlipOutcome::Failed));
    }

    #[test]
    fn a_signed_sale_of_a_weighed_product_converts_whole_with_its_ticket() {
        // The engine writes `"weighed": true` on a weighed line; the record must read it, or the
        // sale would reach the screen without its ticket.
        let result = populated_sale();
        let whole: CheckoutResult = convert::out(&result).expect("the whole answer converts");
        let ticket = whole.ticket.expect("the ticket converts");
        assert_eq!(ticket.lines.len(), 2);
        assert!(!ticket.lines[0].weighed);
        assert!(ticket.lines[1].weighed);
        assert_eq!(ticket.lines[1].quantity, 0.412);
        let record = checkout_out(&result);
        assert!(record.ticket.is_some_and(|t| t.lines[1].weighed));
    }

    #[test]
    fn the_sale_fallback_converts_every_part_of_a_full_answer() {
        let result = populated_sale();
        let whole: CheckoutResult = convert::out(&result).expect("the whole answer converts");
        assert!(whole.ticket.is_some() && whole.delivery.is_some());
        assert_eq!(whole.gift_voucher_prints.len(), 2);
        assert!(whole.recovered);
        assert_eq!(
            whole
                .delivery
                .as_ref()
                .and_then(|d| d.printer_warning.as_deref()),
            Some("paper_end")
        );
        assert_eq!(checkout_partial(&result), whole);
    }

    #[test]
    fn the_copy_fallback_converts_every_part_of_a_full_answer() {
        let result = populated_copy();
        let whole: CopyResult = convert::out(&result).expect("the whole answer converts");
        assert!(whole.ticket.is_some() && whole.delivery.is_some() && whole.paper.is_some());
        assert_eq!(copy_partial(&result), whole);
    }

    #[test]
    fn a_contract_failure_after_signing_keeps_the_signed_outcome() {
        let result = populated_sale();
        let whole: CheckoutResult = convert::out(&result).expect("the whole answer converts");
        let record = signed_or_partial(contract_failure(), result.fiscal_event_id, || {
            checkout_partial(&result)
        });
        assert!(
            record.success,
            "a signed sale must never come back as a failure"
        );
        assert_eq!(record, whole);

        let copy = populated_copy();
        let whole: CopyResult = convert::out(&copy).expect("the whole answer converts");
        let record = signed_or_partial(contract_failure(), copy.fiscal_event_id, || {
            copy_partial(&copy)
        });
        assert_eq!(record, whole);
    }

    #[test]
    fn a_converted_answer_is_kept_and_the_fallback_not_run() {
        let result = populated_sale();
        let whole: CheckoutResult = convert::out(&result).expect("the whole answer converts");
        let record = signed_or_partial(Ok(whole.clone()), result.fiscal_event_id, || {
            panic!("the fallback runs only on a contract failure")
        });
        assert_eq!(record, whole);
    }

    #[test]
    fn a_part_that_does_not_convert_is_left_out() {
        // A nested value that no FFI record accepts stands for an engine shape the records lag.
        let bad: Result<Option<SlipOutcome>, PosError> =
            convert::out(&Some(serde_json::json!({"unknown": 1})));
        assert!(bad.is_err());
        assert_eq!(bad.unwrap_or(None), None);
    }
}
