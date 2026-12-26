//! Online orders signed by the FDM (feature `hubrise`).
//!
//! Every online order ends in an N event (SPF FAQ Q203):
//! - prepaid (paid in the platform's app or on the webshop): the sale
//!   N is signed when staff accept the order, payment type APP or
//!   ONLINE, and the VAT ticket is printed;
//! - unpaid (cash at the door or at collection): the order is
//!   registered (P) at acceptance, and the sale N is signed at handover
//!   with the same PLATFORM / WEBSHOP cost center, which closes the P
//!   (Q203 b).
//!
//! A rejected order is never signed. The event is created on this
//! terminal, in the name of the staff member who accepts, so the
//! deviceId stays the terminal's own.
//!
//! Acceptance claims the order (`pending` to `signing`) before calling
//! the FDM, so a double tap or a second terminal never signs twice;
//! if the FDM is unreachable or refuses, the order goes back to
//! `pending` and `HubRise` is told nothing. `accepted` is queued for
//! `HubRise` in the transaction that records the signature.

use pos_fiscal::event::build_order_input;
use pos_fiscal::fdm_client::{SignMutation, SignRequest};
use pos_fiscal::inputs::CostCenterInput;
use pos_fiscal::payment::{PaymentMethod, PaymentPart};
use pos_fiscal::types::Mode;
use pos_fiscal::types::{CostCenterType, EventLabel, PaymentType};
use pos_hubrise::webshop::{self, WebshopState};
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::commands::access::{self, Access};
use crate::commands::checkout::{CheckoutResult, Payment, SaleOptions, sell};
use crate::commands::delivery::TicketDeliveryRequest;
use crate::commands::errors;
use crate::commands::refund::{RefundLines, RefundSpec, refund_sale};
use crate::commands::signing::{self, ArchiveSpec, Begin, Kind, Op, PendingContext, Prepared};
use crate::state::AppState;

/// What acceptance did.
#[derive(Debug, Serialize)]
pub struct AcceptResult {
    /// `signed_n` (prepaid) or `signed_p` (unpaid, to be collected).
    pub fiscal_state: String,
    pub fiscal_event_id: i64,
    /// The sale, for a prepaid order: its ticket and delivery.
    pub sale: Option<CheckoutResult>,
    /// Whether the kitchen ticket printed.
    pub kitchen_printed: bool,
}

#[derive(Debug, Deserialize)]
pub struct AcceptRequest {
    pub order_id: i64,
    /// The time the customer is told (RFC 3339), sent to `HubRise` with
    /// `accepted`.
    #[serde(default)]
    pub confirmed_time: Option<String>,
}

/// The order's cost center: PLATFORM for a platform's order, WEBSHOP
/// for the restaurant's own webshop; the id names the channel, the
/// reference is the order's first id (`fiscal_reference`), shared by
/// its P and its N, also across the switch to pili-api.
fn cost_center(state: &WebshopState) -> CostCenterInput {
    let platform = state.channel_kind.as_deref() == Some("platform");
    CostCenterInput {
        id: state.channel.to_uppercase(),
        cost_center_type: if platform {
            CostCenterType::Platform
        } else {
            CostCenterType::Webshop
        },
        reference: state.fiscal_reference.clone(),
        cost_center: None,
    }
}

fn load(state: &AppState, order_id: i64) -> Result<WebshopState, String> {
    let db = state.db.lock().map_err(errors::internal)?;
    webshop::load(&db, order_id)
        .map_err(errors::internal)?
        .ok_or_else(|| errors::hubrise::ORDER_UNKNOWN.to_string())
}

/// Move the order from `from` to `to`; false when it was not in
/// `from` (someone else got there first).
fn transition(state: &AppState, order_id: i64, from: &str, to: &str) -> Result<bool, String> {
    let db = state.db.lock().map_err(errors::internal)?;
    let n = db
        .execute(
            "UPDATE webshop_orders SET fiscal_state = ?3
             WHERE order_id = ?1 AND fiscal_state = ?2",
            params![order_id, from, to],
        )
        .map_err(errors::internal)?;
    Ok(n == 1)
}

/// Move a pending order whose resolution is `ok` to `signing`, in one
/// statement; false when it is not pending or needs review.
fn claim_for_signing(state: &AppState, order_id: i64) -> Result<bool, String> {
    let db = state.db.lock().map_err(errors::internal)?;
    let n = db
        .execute(
            "UPDATE webshop_orders SET fiscal_state = 'signing'
             WHERE order_id = ?1 AND fiscal_state = 'pending' AND resolution = 'ok'",
            params![order_id],
        )
        .map_err(errors::internal)?;
    Ok(n == 1)
}

/// Write the resolved lines on the order, once: a retry after a failed
/// signature reuses them (order lines are an append-only journal).
fn write_lines(state: &AppState, ws: &WebshopState) -> Result<(), String> {
    let db = state.db.lock().map_err(errors::internal)?;
    let written: bool = db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM order_lines WHERE order_id = ?1)",
            params![ws.order_id],
            |r| r.get(0),
        )
        .map_err(errors::internal)?;
    if written {
        return Ok(());
    }
    let tx = db.unchecked_transaction().map_err(errors::internal)?;
    for line in &ws.lines {
        let quantity = i32::try_from(line.quantity).map_err(errors::internal)?;
        let written = pos_db::queries::orders::add_order_line(
            &tx,
            pos_db::queries::orders::NewOrderLine {
                order_id: ws.order_id,
                menu_item_id: line.menu_item_id,
                quantity,
                unit_price_cents: line.unit_price_cents,
                vat_code: line.vat_code,
                name: &line.name,
                modifiers_json: None,
                department_id: &line.department_id,
                department_name: &line.department_name,
            },
        )
        .map_err(errors::internal)?;
        let discounts: Vec<_> = line
            .discounts
            .iter()
            .map(|d| pos_db::queries::price_changes::NewPriceChange {
                grouping_id: d.grouping_id,
                change_id: &d.id,
                name: &d.name,
                scope: "EVENT",
                change_type: "PUBLIC",
                amount_cents: d.amount_cents,
            })
            .collect();
        pos_db::queries::price_changes::add_to_line(&tx, written.id, &discounts)
            .map_err(errors::internal)?;
    }
    tx.commit().map_err(errors::internal)?;
    Ok(())
}

/// Record the signature and queue the `HubRise` status in one
/// transaction. An acceptance (not a handover) owes the kitchen its slip.
fn record_signed(
    state: &AppState,
    ws: &WebshopState,
    to: &str,
    event_id: i64,
    operator: &str,
    patch: serde_json::Value,
) -> Result<(), String> {
    let db = state.db.lock().map_err(errors::internal)?;
    let tx = db.unchecked_transaction().map_err(errors::internal)?;
    let event_column = if to == "signed_p" {
        "p_event_id"
    } else {
        "n_event_id"
    };
    tx.execute(
        &format!(
            "UPDATE webshop_orders SET fiscal_state = ?2, {event_column} = ?3,
                kitchen_slip = CASE WHEN accepted_at IS NULL THEN 'due' ELSE kitchen_slip END,
                accepted_by = COALESCE(accepted_by, ?4),
                accepted_at = COALESCE(accepted_at, datetime('now'))
             WHERE order_id = ?1"
        ),
        params![ws.order_id, to, event_id, operator],
    )
    .map_err(errors::internal)?;
    tx.execute(
        "UPDATE orders SET is_fiscal = 1 WHERE id = ?1",
        params![ws.order_id],
    )
    .map_err(errors::internal)?;
    // HubRise cancelled the order while it was being signed: the
    // signature stands and waits for its refund or closing; HubRise is
    // not told anything it already refused.
    if webshop::cancelled_upstream(&tx, ws.order_id).map_err(errors::internal)? {
        webshop::follow_cancellation(&tx, ws.order_id).map_err(errors::internal)?;
        tx.commit().map_err(errors::internal)?;
        return Ok(());
    }
    pos_hubrise::outbox::enqueue_patch(&tx, ws.order_id, &ws.hubrise_order_id, &patch)
        .map_err(errors::internal)?;
    if let Some(status) = patch.get("status").and_then(|s| s.as_str()) {
        tx.execute(
            "UPDATE orders SET hubrise_status = ?2 WHERE id = ?1",
            params![ws.order_id, status],
        )
        .map_err(errors::internal)?;
    }
    tx.commit().map_err(errors::internal)?;
    state.hubrise_outbox_wake.notify_one();
    Ok(())
}

/// [`record_signed`], repaired on failure. The FDM already signed and the
/// event is archived: a failed write must not leave the order `signing`
/// until the next boot. The boot recovery runs at once for this order;
/// when it repairs it, the sale stands (the repair queues the plain
/// status, without a confirmed time).
fn record_signed_or_reconcile(
    state: &AppState,
    ws: &WebshopState,
    to: &str,
    event_id: i64,
    operator: &str,
    patch: serde_json::Value,
) -> Result<(), String> {
    let confirmed_time_dropped = patch.get("confirmed_time").is_some();
    let Err(e) = record_signed(state, ws, to, event_id, operator, patch) else {
        return Ok(());
    };
    tracing::error!(%e, order_id = ws.order_id, event_id, "online order: signature not recorded, repairing");
    let repaired = state
        .db
        .lock()
        .map_err(|_| e.clone())
        .and_then(|db| reconcile_order(&db, ws.order_id).map_err(|r| r.to_string()));
    match repaired {
        Ok(n) if n > 0 => {
            if confirmed_time_dropped {
                // The repair queues the plain status only.
                tracing::warn!(
                    order_id = ws.order_id,
                    "online order: repaired without the confirmed time the cashier chose"
                );
            }
            state.hubrise_outbox_wake.notify_one();
            Ok(())
        }
        other => {
            tracing::error!(
                ?other,
                order_id = ws.order_id,
                "online order: repair failed, left for the boot recovery"
            );
            Err(e)
        }
    }
}

fn accepted_patch(confirmed_time: Option<&str>) -> serde_json::Value {
    match confirmed_time {
        Some(t) => json!({ "status": "accepted", "confirmed_time": t }),
        None => json!({ "status": "accepted" }),
    }
}

/// Accept an online order: sign it (N if prepaid, P if unpaid), print
/// the kitchen ticket, tell `HubRise`.
pub async fn do_accept_webshop_order(
    state: &AppState,
    order_id: i64,
    confirmed_time: Option<&str>,
) -> Result<AcceptResult, String> {
    crate::commands::integrations::require_hubrise(state)?;
    let operator = access::operator(state, Access::Cashier)?;
    if let Some(t) = confirmed_time
        && chrono::DateTime::parse_from_rfc3339(t).is_err()
    {
        return Err(errors::hubrise::TIME_INVALID.to_string());
    }
    let config = state.config.lock().map_err(errors::internal)?.clone();
    // Training events are never real sales: an online order is.
    if config.training_mode {
        return Err(errors::hubrise::TRAINING.to_string());
    }

    // Claim first, then read: a re-ingest between a read and the claim
    // could change the stored lines and resolution; once `signing`, an
    // ingest no longer touches them.
    if !claim_for_signing(state, order_id)? {
        let ws = load(state, order_id)?;
        return Err(if ws.fiscal_state == "pending" {
            errors::hubrise::NEEDS_REVIEW
        } else {
            errors::hubrise::ALREADY_HANDLED
        }
        .to_string());
    }
    let ws = match load(state, order_id) {
        Ok(ws) => ws,
        Err(e) => {
            transition(state, order_id, "signing", "pending")?;
            return Err(e);
        }
    };

    let signed = match ws.payment_mode.as_deref() {
        Some("prepaid") => sign_prepaid(state, &operator, &ws).await,
        Some("unpaid") => sign_order_p(state, &config, &operator, &ws).await,
        _ => Err(errors::hubrise::NEEDS_REVIEW.to_string()),
    };
    let (to, event_id, sale) = match signed {
        Ok(done) => done,
        Err(e) => {
            // Nothing signed: the order waits again, HubRise hears
            // nothing.
            if !answer_pending(&e) {
                transition(state, order_id, "signing", "pending")?;
            }
            return Err(e);
        }
    };
    record_signed_or_reconcile(
        state,
        &ws,
        to,
        event_id,
        &operator.insz,
        accepted_patch(confirmed_time),
    )?;
    if let Some(t) = confirmed_time {
        mirror_confirmed_time(state, order_id, t)?;
    }

    let kitchen_printed = crate::commands::print::print_webshop_kitchen_ticket(state, order_id)
        .await
        .is_ok();
    Ok(AcceptResult {
        fiscal_state: to.to_string(),
        fiscal_event_id: event_id,
        sale,
        kitchen_printed,
    })
}

fn mirror_confirmed_time(state: &AppState, order_id: i64, time: &str) -> Result<(), String> {
    let db = state.db.lock().map_err(errors::internal)?;
    let raw: Option<String> = db
        .query_row(
            "SELECT raw_hubrise_json FROM orders WHERE id = ?1",
            params![order_id],
            |r| r.get(0),
        )
        .map_err(errors::internal)?;
    if let Some(mut value) = raw.and_then(|r| serde_json::from_str::<serde_json::Value>(&r).ok()) {
        value["confirmed_time"] = json!(time);
        db.execute(
            "UPDATE orders SET raw_hubrise_json = ?2 WHERE id = ?1",
            params![order_id, value.to_string()],
        )
        .map_err(errors::internal)?;
    }
    Ok(())
}

type Signed = (&'static str, i64, Option<CheckoutResult>);

/// A prepaid order: the sale N, paid APP or ONLINE for its total.
async fn sign_prepaid(
    state: &AppState,
    operator: &pos_core::user::User,
    ws: &WebshopState,
) -> Result<Signed, String> {
    let method = match ws.payment_type.as_deref() {
        Some("APP") => PaymentMethod::App,
        Some("ONLINE") => PaymentMethod::Online,
        _ => return Err(errors::hubrise::NEEDS_REVIEW.to_string()),
    };
    write_lines(state, ws)?;
    let total = pos_hubrise::webshop::net_total_cents(&ws.lines);
    let parts = [PaymentPart::of(method, total)];
    let result = sell(
        state,
        operator.clone(),
        ws.order_id,
        Payment::Parts(&parts),
        None,
        SaleOptions {
            cost_center: Some(cost_center(ws)),
            online: true,
            ..SaleOptions::default()
        },
    )
    .await?;
    match (result.success, result.fiscal_event_id) {
        (true, Some(id)) => Ok(("signed_n", id, Some(result))),
        _ => Err(result.error.unwrap_or_else(|| errors::internal("sale"))),
    }
}

/// An unpaid order: registered (P) with its cost center; the order
/// stays open until the money is collected.
async fn sign_order_p(
    state: &AppState,
    config: &pos_core::config::PosConfig,
    operator: &pos_core::user::User,
    ws: &WebshopState,
) -> Result<Signed, String> {
    let op = Op::new(Kind::WebshopOrder, ws.order_id);
    let guard = match signing::begin(state, &op).await? {
        Begin::Fresh(guard) => guard,
        Begin::AlreadyDone(recovered) => {
            return Ok(("signed_p", recovered.committed.event_ids[0], None));
        }
    };
    write_lines(state, ws)?;
    let (mut order, entries, booking, changes) = {
        let db = state.db.lock().map_err(errors::internal)?;
        let order =
            pos_db::queries::orders::get_order(&db, ws.order_id).map_err(errors::internal)?;
        let entries = pos_db::queries::orders::get_unsent_order_entries(&db, ws.order_id)
            .map_err(errors::internal)?;
        let booking = super::booking(&db, &guard, config)?;
        let (changes, _) = super::price_changes::load(&db, ws.order_id)?;
        (order, entries, booking, changes)
    };
    let Some(last_entry) = entries.last() else {
        return Err(errors::ORDER_NO_LINES.to_string());
    };
    order.user_insz = operator.insz.clone();

    let label = EventLabel::P;
    let ticket_number = super::peek_ticket_number(state, &guard, label)?;
    let mut input = build_order_input(
        config,
        &state.identity,
        &order,
        &entries,
        ticket_number,
        &booking,
    );
    input.cost_center = cost_center(ws);
    pos_fiscal::price_change::apply(&mut input.transaction, &entries, &changes);
    let request =
        SignRequest::new(SignMutation::Order, &input, Mode::Normal).map_err(errors::internal)?;
    let prepared = Prepared {
        op,
        request,
        label,
        first_ticket_no: ticket_number,
        events: vec![ArchiveSpec {
            order_id: Some(ws.order_id),
            user_insz: order.user_insz.clone(),
            request_json: serde_json::to_string(&input).map_err(|e| e.to_string())?,
            sent_entries: Some((ws.order_id, last_entry.id)),
        }],
        order_id: Some(ws.order_id),
        user_insz: order.user_insz.clone(),
        context: PendingContext::WebshopOrder {
            order_id: ws.order_id,
        },
    };
    let committed = signing::sign(state, &guard, config, prepared)
        .await
        .map_err(|f| f.error)?;
    Ok(("signed_p", committed.event_ids[0], None))
}

/// The FDM may have signed the order's event: it stays `signing` until
/// the answer comes (`commands::signing`), then follows it.
fn answer_pending(error: &str) -> bool {
    error.contains(errors::FDM_ANSWER_PENDING)
}

fn other_pending(result: &Result<CheckoutResult, String>) -> bool {
    match result {
        Ok(r) => r.error.as_deref().is_some_and(answer_pending),
        Err(e) => answer_pending(e),
    }
}

#[derive(Debug, Deserialize)]
pub struct HandoverRequest {
    pub order_id: i64,
    /// What the customer paid, as at the till (cash, card, meal
    /// vouchers).
    pub payments: Vec<PaymentPart>,
    #[serde(default)]
    pub delivery: Option<TicketDeliveryRequest>,
}

/// Collect an unpaid online order ("Encaisser"): the sale N, with the
/// order's cost center, closes its P; `HubRise` hears `completed`.
pub async fn do_handover_webshop_order(
    state: &AppState,
    order_id: i64,
    parts: &[PaymentPart],
    delivery: Option<&TicketDeliveryRequest>,
) -> Result<CheckoutResult, String> {
    let cashier = match access::operator(state, Access::Cashier) {
        Ok(user) => user,
        Err(e) => return Ok(CheckoutResult::refused(e)),
    };
    if parts.iter().any(|p| !p.method.is_offered_at_till()) {
        return Ok(CheckoutResult::refused(
            errors::hubrise::PAYMENT_NOT_AT_TILL,
        ));
    }
    let ws = load(state, order_id)?;
    if ws.fiscal_state != "signed_p" {
        return Ok(CheckoutResult::refused(
            errors::hubrise::NOT_AWAITING_PAYMENT,
        ));
    }
    // The same claim as acceptance, for the second half.
    if !transition(state, order_id, "signed_p", "signing")? {
        return Ok(CheckoutResult::refused(errors::hubrise::ALREADY_HANDLED));
    }
    let result = sell(
        state,
        cashier.clone(),
        order_id,
        Payment::Parts(parts),
        delivery,
        SaleOptions {
            cost_center: Some(cost_center(&ws)),
            online: true,
            ..SaleOptions::default()
        },
    )
    .await;
    match result {
        Ok(r) if r.success => {
            let event_id = r.fiscal_event_id.ok_or_else(|| errors::internal("sale"))?;
            record_signed_or_reconcile(
                state,
                &ws,
                "signed_n",
                event_id,
                &cashier.insz,
                json!({ "status": "completed" }),
            )?;
            Ok(r)
        }
        other => {
            if !other_pending(&other) {
                transition(state, order_id, "signing", "signed_p")?;
            }
            other
        }
    }
}

/// Longest reason sent with a rejection or a cancellation (contract v1).
const REJECT_REASON_MAX: usize = 200;

/// The reason staff gave, control characters dropped, trimmed and cut
/// to [`REJECT_REASON_MAX`] characters; `None` when blank.
fn reject_reason(reason: Option<&str>) -> Option<String> {
    let clean: String = reason?.chars().filter(|c| !c.is_control()).collect();
    let clean = clean.trim();
    (!clean.is_empty()).then(|| clean.chars().take(REJECT_REASON_MAX).collect())
}

/// Refuse an order not yet accepted: voided here, `rejected` (with the
/// reason staff gave, if any) for pili-api, nothing signed.
pub fn do_reject_webshop_order(
    state: &AppState,
    order_id: i64,
    reason: Option<&str>,
) -> Result<(), String> {
    crate::commands::integrations::require_hubrise(state)?;
    access::operator(state, Access::Cashier)?;
    let ws = load(state, order_id)?;
    let db = state.db.lock().map_err(errors::internal)?;
    super::eft::refuse_if_charged(&db, order_id)?;
    let tx = db.unchecked_transaction().map_err(errors::internal)?;
    let n = tx
        .execute(
            "UPDATE webshop_orders SET fiscal_state = 'rejected'
             WHERE order_id = ?1 AND fiscal_state = 'pending'",
            params![order_id],
        )
        .map_err(errors::internal)?;
    if n == 0 {
        return Err(errors::hubrise::ALREADY_HANDLED.to_string());
    }
    tx.execute(
        "UPDATE orders SET status = 'voided', closed_at = datetime('now'),
            hubrise_status = 'rejected'
         WHERE id = ?1 AND status = 'open'",
        params![order_id],
    )
    .map_err(errors::internal)?;
    pos_hubrise::outbox::enqueue_patch(
        &tx,
        order_id,
        &ws.hubrise_order_id,
        &match reject_reason(reason) {
            Some(reason) => json!({ "status": "rejected", "reason": reason }),
            None => json!({ "status": "rejected" }),
        },
    )
    .map_err(errors::internal)?;
    tx.commit().map_err(errors::internal)?;
    state.hubrise_outbox_wake.notify_one();
    Ok(())
}

#[derive(Debug, Deserialize)]
pub struct CancelRequest {
    pub order_id: i64,
    /// The manager confirming the cancellation.
    pub employee_insz: String,
    /// Their PIN; without it, the identification of the staff switch
    /// option stands in, else `pin_required`.
    #[serde(default)]
    pub pin: Option<String>,
    /// `out_of_stock`, `too_busy`, `closed`, `customer_request`, or none.
    #[serde(default)]
    pub reason: Option<String>,
    #[serde(default)]
    pub delivery: Option<TicketDeliveryRequest>,
}

/// Cancel an accepted order at the POS. A manager confirms it with their
/// PIN, and only where the order's source allows it (pili-api says so,
/// `can_cancel`): elsewhere staff call the platform's support.
///
/// The cancellation, with its reason, is queued for pili-api in the
/// transaction that marks the order; then a signed sale is refunded
/// ([`do_refund_webshop_order`]) and an unpaid order closed
/// ([`do_close_cancelled_webshop_order`]). When the FDM does not sign that
/// second step, the order stays cancelled and waits on the board for its
/// refund or its closing, like one the platform cancelled.
pub async fn do_cancel_webshop_order(
    state: &AppState,
    request: &CancelRequest,
) -> Result<CheckoutResult, String> {
    let order_id = request.order_id;
    let allowed = crate::commands::integrations::require_hubrise(state).and_then(|()| {
        access::trusted_operator(
            state,
            &request.employee_insz,
            request.pin.as_deref(),
            Access::Admin,
        )
    });
    let manager = match allowed {
        Ok(user) => user,
        Err(e) => return Ok(CheckoutResult::refused(e)),
    };
    if state.config.lock().map_err(errors::internal)?.training_mode {
        return Ok(CheckoutResult::refused(errors::hubrise::TRAINING));
    }
    let next = match cancel_here(state, order_id, &manager.insz, request.reason.as_deref()) {
        Ok(next) => next,
        Err(e) => return Ok(CheckoutResult::refused(e)),
    };
    state.hubrise_outbox_wake.notify_one();
    if next == "refund_pending" {
        do_refund_webshop_order(state, order_id, &manager.insz, request.delivery.as_ref()).await
    } else {
        do_close_cancelled_webshop_order(state, order_id).await
    }
}

/// Mark an accepted order cancelled by the restaurant and queue it for
/// pili-api, in one transaction. Returns what is left to sign:
/// `refund_pending` or `cancel_pending`.
fn cancel_here(
    state: &AppState,
    order_id: i64,
    manager: &str,
    reason: Option<&str>,
) -> Result<String, String> {
    let ws = load(state, order_id)?;
    let reason = reject_reason(reason);
    let db = state.db.lock().map_err(errors::internal)?;
    super::eft::refuse_if_charged(&db, order_id)?;
    let tx = db.unchecked_transaction().map_err(errors::internal)?;
    let (status, raw): (Option<String>, Option<String>) = tx
        .query_row(
            "SELECT hubrise_status, raw_hubrise_json FROM orders WHERE id = ?1",
            params![order_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .map_err(errors::internal)?;
    let in_hand = status
        .as_deref()
        .is_some_and(|s| super::hubrise::IN_HAND_STATUSES.contains(&s));
    if !in_hand || !matches!(ws.fiscal_state.as_str(), "signed_n" | "signed_p") {
        return Err(errors::hubrise::ALREADY_HANDLED.to_string());
    }
    let raw: serde_json::Value = raw
        .as_deref()
        .and_then(|r| serde_json::from_str(r).ok())
        .unwrap_or_default();
    if !pos_hubrise::pili_fields::PiliFields::of(&raw).can_cancel {
        return Err(errors::hubrise::CANCEL_NOT_POSSIBLE.to_string());
    }
    // `fiscal_state` again: a handover may have claimed the order since.
    let n = tx
        .execute(
            "UPDATE webshop_orders SET cancelled_by = ?2, cancel_reason = ?3, kitchen_slip = NULL
             WHERE order_id = ?1 AND fiscal_state IN ('signed_n', 'signed_p')",
            params![order_id, manager, reason],
        )
        .map_err(errors::internal)?;
    if n == 0 {
        return Err(errors::hubrise::ALREADY_HANDLED.to_string());
    }
    tx.execute(
        "UPDATE orders SET hubrise_status = 'cancelled' WHERE id = ?1",
        params![order_id],
    )
    .map_err(errors::internal)?;
    let next = webshop::follow_cancellation(&tx, order_id)
        .map_err(errors::internal)?
        .ok_or_else(|| errors::hubrise::ALREADY_HANDLED.to_string())?;
    let patch = match reason {
        Some(reason) => json!({ "status": "cancelled", "reason": reason }),
        None => json!({ "status": "cancelled" }),
    };
    pos_hubrise::outbox::enqueue_patch(&tx, order_id, &ws.hubrise_order_id, &patch)
        .map_err(errors::internal)?;
    tx.commit().map_err(errors::internal)?;
    Ok(next)
}

/// Hand over a prepaid order whose sale is signed: `HubRise` hears
/// `completed`. An unpaid order is completed by its handover sale.
pub fn do_complete_webshop_order(state: &AppState, order_id: i64) -> Result<(), String> {
    access::operator(state, Access::Cashier)?;
    let ws = load(state, order_id)?;
    if ws.fiscal_state != "signed_n" || ws.payment_mode.as_deref() != Some("prepaid") {
        return Err(errors::hubrise::NOT_AWAITING_PAYMENT.to_string());
    }
    let db = state.db.lock().map_err(errors::internal)?;
    let tx = db.unchecked_transaction().map_err(errors::internal)?;
    let n = tx
        .execute(
            "UPDATE orders SET hubrise_status = 'completed', status = 'closed',
                closed_at = COALESCE(closed_at, datetime('now'))
             WHERE id = ?1 AND hubrise_status IS NOT 'completed'",
            params![order_id],
        )
        .map_err(errors::internal)?;
    if n == 0 {
        return Err(errors::hubrise::ALREADY_HANDLED.to_string());
    }
    pos_hubrise::outbox::enqueue_patch(
        &tx,
        order_id,
        &ws.hubrise_order_id,
        &json!({ "status": "completed" }),
    )
    .map_err(errors::internal)?;
    tx.commit().map_err(errors::internal)?;
    state.hubrise_outbox_wake.notify_one();
    Ok(())
}

#[derive(Debug, Deserialize)]
pub struct RefundRequest {
    pub order_id: i64,
    /// The manager confirming the refund.
    pub employee_insz: String,
    #[serde(default)]
    pub delivery: Option<TicketDeliveryRequest>,
}

/// The sale an order's refund cites, and whether it is still to be
/// refunded or closed.
fn signed_events(state: &AppState, order_id: i64) -> Result<(Option<i64>, Option<i64>), String> {
    let db = state.db.lock().map_err(errors::internal)?;
    db.query_row(
        "SELECT n_event_id, p_event_id FROM webshop_orders WHERE order_id = ?1",
        params![order_id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
    .map_err(errors::internal)
}

/// Refund an order `HubRise` cancelled after its sale was signed: every
/// line at its price, charges included, citing the sale. A manager
/// confirms it; nothing refunds on its own. The platform or the payment
/// provider pays a prepaid order back (APP / ONLINE, the drawer stays
/// shut); an order paid at the till is refunded in cash.
pub async fn do_refund_webshop_order(
    state: &AppState,
    order_id: i64,
    employee_insz: &str,
    delivery: Option<&TicketDeliveryRequest>,
) -> Result<CheckoutResult, String> {
    if let Err(e) = access::operator_named(state, employee_insz, Access::Admin) {
        return Ok(CheckoutResult::refused(e));
    }
    if state.config.lock().map_err(errors::internal)?.training_mode {
        return Ok(CheckoutResult::refused(errors::hubrise::TRAINING));
    }
    let ws = load(state, order_id)?;
    let (Some(sale), _) = signed_events(state, order_id)? else {
        return Ok(CheckoutResult::refused(errors::hubrise::NOT_CANCELLED));
    };
    if ws.fiscal_state != "refund_pending" {
        return Ok(CheckoutResult::refused(errors::hubrise::NOT_CANCELLED));
    }
    if !transition(state, order_id, "refund_pending", "signing")? {
        return Ok(CheckoutResult::refused(errors::hubrise::ALREADY_HANDLED));
    }
    let spec = match ws.payment_type.as_deref() {
        Some(t) if ws.payment_mode.as_deref() == Some("prepaid") => RefundSpec {
            lines: RefundLines::Everything,
            payment_type: if t == "APP" {
                PaymentType::App
            } else {
                PaymentType::Online
            },
            open_drawer: false,
        },
        _ => RefundSpec::cash(RefundLines::Everything),
    };
    let result = refund_sale(state, sale, employee_insz, delivery, spec).await;
    match result {
        Ok(r) if r.success => {
            let db = state.db.lock().map_err(errors::internal)?;
            db.execute(
                "UPDATE webshop_orders SET fiscal_state = 'refunded', refund_event_id = ?2
                 WHERE order_id = ?1",
                params![order_id, r.fiscal_event_id],
            )
            .map_err(errors::internal)?;
            Ok(r)
        }
        other => {
            if !other_pending(&other) {
                transition(state, order_id, "signing", "refund_pending")?;
            }
            other
        }
    }
}

/// Close an unpaid order `HubRise` cancelled after its P: every line is
/// corrected, and the sale N at 0,00 EUR (payment 0, FAQ Q206 / Q209)
/// closes the P with the same cost center. Its ticket is printed.
pub async fn do_close_cancelled_webshop_order(
    state: &AppState,
    order_id: i64,
) -> Result<CheckoutResult, String> {
    let cashier = match access::operator(state, Access::Cashier) {
        Ok(user) => user,
        Err(e) => return Ok(CheckoutResult::refused(e)),
    };
    if state.config.lock().map_err(errors::internal)?.training_mode {
        return Ok(CheckoutResult::refused(errors::hubrise::TRAINING));
    }
    let ws = load(state, order_id)?;
    if ws.fiscal_state != "cancel_pending" {
        return Ok(CheckoutResult::refused(errors::hubrise::NOT_CANCELLED));
    }
    // Every line is corrected below: a card already charged on the
    // order would be left without a sale to settle it.
    {
        let db = state.db.lock().map_err(errors::internal)?;
        if let Err(e) = super::eft::refuse_if_charged(&db, order_id) {
            return Ok(CheckoutResult::refused(e));
        }
    }
    if !transition(state, order_id, "cancel_pending", "signing")? {
        return Ok(CheckoutResult::refused(errors::hubrise::ALREADY_HANDLED));
    }
    let closed = async {
        {
            // Corrections, journalled once: a retry finds no line left.
            let db = state.db.lock().map_err(errors::internal)?;
            let tx = db.unchecked_transaction().map_err(errors::internal)?;
            let lines = pos_db::queries::orders::get_order_lines(&tx, order_id)
                .map_err(errors::internal)?;
            for line in lines {
                pos_db::queries::orders::remove_order_line(&tx, line.id)
                    .map_err(errors::internal)?;
            }
            tx.commit().map_err(errors::internal)?;
        }
        sell(
            state,
            cashier,
            order_id,
            Payment::Parts(&[]),
            None,
            SaleOptions {
                cost_center: Some(cost_center(&ws)),
                online: true,
                closes_cancelled: true,
            },
        )
        .await
    }
    .await;
    match closed {
        Ok(r) if r.success => {
            let db = state.db.lock().map_err(errors::internal)?;
            db.execute(
                "UPDATE webshop_orders SET fiscal_state = 'closed', n_event_id = ?2
                 WHERE order_id = ?1",
                params![order_id, r.fiscal_event_id],
            )
            .map_err(errors::internal)?;
            Ok(r)
        }
        other => {
            if !other_pending(&other) {
                transition(state, order_id, "signing", "cancel_pending")?;
            }
            other
        }
    }
}

/// Clear the customer's contact details (name, e-mail, phone, address,
/// delivery, note) from every online order settled more than
/// [`crate::commands::takeaway::CONTACT_RETENTION`] (72 h) ago, like a
/// takeaway name or a ticket's e-mail address, so neither the database
/// nor its nightly export keeps them; the same for the orders pili-api
/// sent that could not be stored (`pili_api_failed_orders`, by
/// `failed_at`). Run by the mail-outbox tick. Returns how many orders
/// and failed orders were cleared.
pub fn purge_online_contacts(state: &AppState) -> usize {
    purge_online_contacts_at(state, chrono::Utc::now())
}

/// [`purge_online_contacts`] at the instant `now`.
pub fn purge_online_contacts_at(state: &AppState, now: chrono::DateTime<chrono::Utc>) -> usize {
    let cutoff = (now - crate::commands::takeaway::CONTACT_RETENTION)
        .format("%Y-%m-%d %H:%M:%S")
        .to_string();
    let Ok(db) = state.db.lock() else { return 0 };
    let orders = match webshop::purge_customer_contacts(&db, &cutoff) {
        Ok(cleared) => {
            if cleared > 0 {
                tracing::info!(cleared, "online order customer contacts cleared (72 h)");
            }
            cleared
        }
        Err(err) => {
            tracing::warn!(%err, "online order customer contacts not cleared");
            0
        }
    };
    // The orders pili-api sent that could not be stored keep their raw
    // JSON for a person to look at, but not its customer past 72 h.
    let failed = match webshop::purge_failed_order_contacts(&db, &cutoff) {
        Ok(cleared) => {
            if cleared > 0 {
                tracing::info!(
                    cleared,
                    "failed online order customer contacts cleared (72 h)"
                );
            }
            cleared
        }
        Err(err) => {
            tracing::warn!(%err, "failed online order customer contacts not cleared");
            0
        }
    };
    orders + failed
}

/// Boot recovery for orders a crash left in `signing`: signed if the
/// archive holds its event (and the missing `HubRise` status is queued),
/// otherwise back to where it was. A refund or a closing interrupted
/// the same way is finished or offered again. Returns how many were
/// repaired.
/// Orders whose event still waits for the FDM's answer stay
/// `signing` (`commands::signing`).
pub fn recover_webshop_orders(conn: &rusqlite::Connection) -> rusqlite::Result<usize> {
    recover(conn, None)
}

/// [`recover_webshop_orders`] for one order, once its event was
/// archived on a later send of its request (or refused).
pub fn reconcile_order(conn: &rusqlite::Connection, order_id: i64) -> rusqlite::Result<usize> {
    recover(conn, Some(order_id))
}

#[expect(
    clippy::too_many_lines,
    reason = "one recovery pass over the interrupted webshop orders"
)]
fn recover(conn: &rusqlite::Connection, only: Option<i64>) -> rusqlite::Result<usize> {
    type Stuck = (i64, String, Option<i64>, Option<i64>);
    let stuck: Vec<Stuck> = {
        let mut stmt = conn.prepare(
            "SELECT order_id, hubrise_order_id, p_event_id, n_event_id FROM webshop_orders w
             WHERE fiscal_state = 'signing' AND (?1 IS NULL OR order_id = ?1)
               AND NOT EXISTS (
                 SELECT 1 FROM pending_signs p WHERE p.status = 'open'
                   AND (p.order_id = w.order_id
                        OR json_extract(p.context_json, '$.webshop_order_id') = w.order_id))",
        )?;
        stmt.query_map([only], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
            .collect::<rusqlite::Result<_>>()?
    };
    let to_sql =
        |e: pos_hubrise::errors::HubriseError| rusqlite::Error::ToSqlConversionFailure(Box::new(e));
    // The till stopped between an acceptance and its slip: the board says
    // that it is missing, nothing prints by itself at start.
    if only.is_none() {
        conn.execute(
            "UPDATE webshop_orders SET kitchen_slip = 'missing' WHERE kitchen_slip = 'due'",
            [],
        )?;
    }
    let mut repaired = 0;
    for (order_id, hubrise_order_id, p_event_id, n_event_id) in stuck {
        let tx = conn.unchecked_transaction()?;
        let cancelled = webshop::cancelled_upstream(&tx, order_id).map_err(to_sql)?;
        let set = |state: &str, column: Option<&str>, id: Option<i64>| -> rusqlite::Result<()> {
            match (column, id) {
                (Some(column), Some(id)) => tx.execute(
                    &format!(
                        "UPDATE webshop_orders SET fiscal_state = ?2, {column} = ?3,
                            kitchen_slip = CASE WHEN accepted_at IS NULL THEN 'missing'
                                                ELSE kitchen_slip END,
                            accepted_at = COALESCE(accepted_at, datetime('now'))
                         WHERE order_id = ?1"
                    ),
                    params![order_id, state, id],
                )?,
                _ => tx.execute(
                    "UPDATE webshop_orders SET fiscal_state = ?2 WHERE order_id = ?1",
                    params![order_id, state],
                )?,
            };
            Ok(())
        };
        let event = |label: &str| -> rusqlite::Result<Option<i64>> {
            tx.query_row(
                "SELECT id FROM fiscal_events WHERE order_id = ?1 AND event_type = ?2
                 ORDER BY id DESC LIMIT 1",
                params![order_id, label],
                |r| r.get(0),
            )
            .optional()
        };

        // A refund of the signed sale, interrupted.
        if cancelled && let Some(sale) = n_event_id {
            match refund_citing(&tx, sale)? {
                Some(refund) => set("refunded", Some("refund_event_id"), Some(refund))?,
                None => set("refund_pending", None, None)?,
            }
            tx.commit()?;
            repaired += 1;
            continue;
        }

        let n = event("N")?;
        let p = event("P")?;
        // The closing of a cancelled P, interrupted: its sale at 0,00
        // EUR has no line left.
        if cancelled && p_event_id.is_some() {
            let lines_left: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM order_lines WHERE order_id = ?1)",
                params![order_id],
                |r| r.get(0),
            )?;
            match n {
                Some(n) if !lines_left => set("closed", Some("n_event_id"), Some(n))?,
                Some(n) => {
                    set("signed_n", Some("n_event_id"), Some(n))?;
                    webshop::follow_cancellation(&tx, order_id).map_err(to_sql)?;
                }
                None => set("cancel_pending", None, None)?,
            }
            tx.commit()?;
            repaired += 1;
            continue;
        }

        let (to, event_id, status) = match (n, p_event_id, p) {
            // Handover of an unpaid order signed: completed.
            (Some(n), Some(_), _) => ("signed_n", Some(n), Some("completed")),
            // Prepaid acceptance signed.
            (Some(n), None, _) => ("signed_n", Some(n), Some("accepted")),
            // Handover interrupted before its sale: still to collect.
            (None, Some(_), _) => ("signed_p", None, None),
            // Unpaid acceptance signed.
            (None, None, Some(p)) => ("signed_p", Some(p), Some("accepted")),
            (None, None, None) => ("pending", None, None),
        };
        let column = if to == "signed_p" {
            "p_event_id"
        } else {
            "n_event_id"
        };
        set(to, Some(column), event_id)?;
        if event_id.is_some() {
            tx.execute(
                "UPDATE orders SET is_fiscal = 1 WHERE id = ?1",
                params![order_id],
            )?;
        }
        if cancelled {
            // Signed while HubRise cancelled it: nothing to tell HubRise.
            webshop::follow_cancellation(&tx, order_id).map_err(to_sql)?;
        } else if let Some(status) = status {
            tx.execute(
                "UPDATE orders SET hubrise_status = ?2 WHERE id = ?1",
                params![order_id, status],
            )?;
            let queued: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM hubrise_outbox WHERE hubrise_order_id = ?1
                 AND body_json LIKE ?2)",
                params![hubrise_order_id, format!("%\"{status}\"%")],
                |r| r.get(0),
            )?;
            if !queued {
                pos_hubrise::outbox::enqueue_patch(
                    &tx,
                    order_id,
                    &hubrise_order_id,
                    &json!({ "status": status }),
                )
                .map_err(to_sql)?;
            }
        }
        tx.commit()?;
        repaired += 1;
    }
    Ok(repaired)
}

/// The refund archived against the sale `sale`: the N whose `fdmRef`
/// is that sale's FDM identity.
fn refund_citing(conn: &rusqlite::Connection, sale: i64) -> rusqlite::Result<Option<i64>> {
    conn.query_row(
        "SELECT r.id FROM fiscal_events r, fiscal_events o
         WHERE o.id = ?1 AND r.id > o.id
           AND json_extract(r.event_data_json, '$.fdmRef.fdmId') = o.fdm_id
           AND json_extract(r.event_data_json, '$.fdmRef.fdmDateTime') = o.fdm_datetime
           AND json_extract(r.event_data_json, '$.fdmRef.eventLabel') = o.event_label
           AND json_extract(r.event_data_json, '$.fdmRef.eventCounter')
               = json_extract(o.fdm_response_json, '$.fdmRef.eventCounter')
           AND json_extract(r.event_data_json, '$.fdmRef.totalCounter')
               = json_extract(o.fdm_response_json, '$.fdmRef.totalCounter')
         ORDER BY r.id LIMIT 1",
        params![sale],
        |r| r.get(0),
    )
    .optional()
}
