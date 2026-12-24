//! Card payments taken on a handheld (plan section 3).
//!
//! The till stores the payment as `sent` BEFORE the card is presented
//! ([`payment_intent`]), and the reported result ([`payment_result`]) signs
//! the sale. Both can be repeated: the reference names one payment, which
//! launches once on the handheld and is settled by one sale.

use pos_db::handheld::{
    self as store, HandheldPayment, NewRequest, RequestKind, TERMINAL_KIND_PREFIX,
};
use pos_db::queries::eft::{self, CardKind, EftPaymentRow, NewPayment, Resolution, Status};
use pos_db::queries::{orders, prints};
use pos_fiscal::payment::PaymentPart;
use pos_lan_types::{
    CardResult, CardType, ErrorBody, IntentReply, IntentRequest, PaymentReply, PaymentSetup,
    PaymentStatus, Provider, ResultRequest, SaleState, codes,
};
use rusqlite::Connection;

use super::actor::{self, Actor};
use super::{Caller, check_uuid, internal, refusal, refuse_in_training, short, tickets, views};
use crate::commands::access::Access;
use crate::commands::checkout::{self, do_checkout_split};
use crate::commands::{copy, eft as till, errors, signing};
use crate::state::AppState;

/// The longest text kept from a payment app.
const TEXT_MAX: usize = 200;

// ── Intent ─────────────────────────────────────────────────────

fn provider_name(provider: Provider) -> &'static str {
    match provider {
        Provider::None => "none",
        Provider::Simulator => "simulator",
        Provider::WorldlineTap => "worldline_tap",
    }
}

/// The provider, if a card may be taken with it now.
fn usable_setup(db: &Connection) -> Result<PaymentSetup, ErrorBody> {
    let setup = views::payment_setup(db).map_err(internal)?;
    match setup.provider {
        Provider::None => Err(ErrorBody::new(codes::PAYMENT_DISABLED)),
        Provider::WorldlineTap if !setup.accept_unvalidated => {
            Err(ErrorBody::new(codes::SOFTPOS_UNVALIDATED))
        }
        Provider::WorldlineTap | Provider::Simulator => Ok(setup),
    }
}

/// What a reference already is: the payment of an earlier, identical intent,
/// to answer again; nothing (`None`); or a refusal.
fn known_reference(
    db: &Connection,
    caller: &Caller,
    request: &IntentRequest,
) -> Result<Option<EftPaymentRow>, ErrorBody> {
    let refuse = |code| Err(ErrorBody::new(code));
    if let Some(row) = store::request(db, &request.reference).map_err(internal)? {
        return refuse(if row.is(caller.device.id, RequestKind::PaymentVoid) {
            codes::PAYMENT_VOID
        } else {
            codes::REQUEST_REUSED
        });
    }
    match store::payment(db, &request.reference).map_err(internal)? {
        Some(known) if known.device_id != caller.device.id => refuse(codes::REQUEST_REUSED),
        Some(known)
            if known.payment.order_id != request.order_id
                || known.payment.amount_cents != request.expected_cents =>
        {
            refuse(codes::REQUEST_REUSED)
        }
        // Closed meanwhile (given up, or settled by a manager), or nobody
        // knew any more whether the card was presented (the till restarted,
        // ten minutes went by) and a manager may be settling it right now: no
        // card may be presented for it.
        Some(known) if known.payment.status != Status::Sent => refuse(codes::PAYMENT_VOID),
        Some(known) => Ok(Some(known.payment)),
        None if store::reference_taken(db, &request.reference).map_err(internal)? => {
            refuse(codes::REQUEST_REUSED)
        }
        None => Ok(None),
    }
}

/// What the order still owes, when a card may be charged exactly
/// `expected_cents` for it; the reason not to otherwise.
fn check_amount(
    state: &AppState,
    db: &Connection,
    request: &IntentRequest,
) -> Result<(), ErrorBody> {
    let order = views::open_table_order(db, request.order_id)?;
    views::refuse_on_till(state, order.id, order.table_number)?;
    // A payment of the order without an answer first: its amount is not
    // counted as paid, so the due below would be wrong.
    if !eft::open_for_order(db, order.id)
        .map_err(internal)?
        .is_empty()
    {
        return Err(ErrorBody::new(errors::EFT_PENDING));
    }
    let due = order.total_cents - views::paid_cents(db, order.id).map_err(internal)?;
    if due != request.expected_cents {
        return Err(ErrorBody::new(codes::AMOUNT_CHANGED).with("amount", due));
    }
    till::check_order(db, order.id, due).map_err(|e| refusal(&e))?;
    Ok(())
}

/// Store that a card is about to be charged what the order owes. Refused,
/// with nothing stored, whenever the sale could not be signed right after:
/// the FDM is down or owes an answer, the day is over, the order changed.
pub async fn payment_intent(
    state: &AppState,
    caller: &Caller,
    request: &IntentRequest,
) -> Result<IntentReply, ErrorBody> {
    let actor = caller.actor(state, Access::Cashier)?;
    check_uuid(&request.reference)?;
    let language = state.config.lock().map_err(internal)?.language.clone();
    let reply = |setup: PaymentSetup, amount_cents| IntentReply {
        reference: request.reference.clone(),
        amount_cents,
        payment: setup,
        language: language.clone(),
    };
    refuse_in_training(state)?;
    {
        let db = state.db.lock().map_err(internal)?;
        usable_setup(&db)?;
        // Fail fast, before the FDM is asked. A repeat of an intent already
        // stored goes on: its card is only presented after this answer.
        if known_reference(&db, caller, request)?.is_none() {
            check_amount(state, &db, request)?;
        }
    }
    // Never charge a card for a sale that cannot be signed (AM art. 14).
    let operational = checkout::fdm_operational_now(state)
        .await
        .unwrap_or_else(|e| {
            tracing::warn!(%e, "FDM status check failed before a handheld payment");
            false
        });
    if !operational {
        return Err(refusal(till::FDM_NOT_CONNECTED));
    }

    // Under the signing lock no sale and no Z slips in between the checks
    // and the stored payment.
    let guard = signing::acquire(state).await.map_err(|e| refusal(&e))?;
    till::refuse_while_fdm_answer_awaited(state).map_err(|e| refusal(&e))?;
    refuse_in_training(state)?;
    let config = state.config.lock().map_err(internal)?.clone();
    let db = state.db.lock().map_err(internal)?;
    crate::commands::booking(&db, &guard, &config).map_err(|e| refusal(&e))?;
    let tx = store::write(&db).map_err(internal)?;
    // Switched off or revoked since the request came in.
    if !store::settings(&tx).map_err(internal)?.enabled {
        return Err(ErrorBody::new(codes::NOT_FOUND));
    }
    if !store::is_live(&tx, caller.device.id).map_err(internal)? {
        return Err(ErrorBody::new(codes::DEVICE_UNKNOWN));
    }
    let setup = usable_setup(&tx)?;
    // The answer of the first try was lost: the same payment again.
    if let Some(known) = known_reference(&tx, caller, request)? {
        return Ok(reply(setup, known.amount_cents));
    }
    if store::device_has_payment_sent(&tx, caller.device.id).map_err(internal)? {
        return Err(ErrorBody::new(codes::DEVICE_PAYMENT_OPEN));
    }
    check_amount(state, &tx, request)?;
    let terminal_kind = format!("{TERMINAL_KIND_PREFIX}{}", provider_name(setup.provider));
    let id = store::insert_payment(
        &tx,
        caller.device.id,
        &NewPayment {
            reference: &request.reference,
            order_id: request.order_id,
            terminal_kind: &terminal_kind,
            amount_cents: request.expected_cents,
            user_insz: &actor.user.insz,
        },
    )
    .map_err(internal)?;
    tx.commit().map_err(internal)?;
    tracing::info!(
        id,
        order_id = request.order_id,
        amount_cents = request.expected_cents,
        device_id = caller.device.id,
        "card payment asked of a handheld"
    );
    Ok(reply(setup, request.expected_cents))
}

// ── Result ─────────────────────────────────────────────────────

/// The payment of this device named `reference`.
fn own_payment(
    db: &Connection,
    caller: &Caller,
    reference: &str,
) -> Result<Option<HandheldPayment>, ErrorBody> {
    Ok(store::payment(db, reference)
        .map_err(internal)?
        .filter(|payment| payment.device_id == caller.device.id))
}

/// The answer for a reference given up before its intent arrived.
fn voided(reference: &str) -> PaymentReply {
    PaymentReply {
        reference: reference.to_string(),
        status: PaymentStatus::NotSent,
        amount_cents: 0,
        sale: SaleState::NotNeeded,
    }
}

fn is_voided(db: &Connection, caller: &Caller, reference: &str) -> Result<bool, ErrorBody> {
    Ok(store::request(db, reference)
        .map_err(internal)?
        .is_some_and(|row| row.is(caller.device.id, RequestKind::PaymentVoid)))
}

/// Take the outcome of a payment and, when the card was charged, sign the
/// sale in the name of the user who asked for the payment. No session is
/// needed: after a restart of the till the result must still arrive.
///
/// Repeat it until the sale is `Signed`, `NotNeeded`, `Remaining` or
/// `Blocked`: the first stored outcome wins, one sale is signed.
pub async fn payment_result(
    state: &AppState,
    caller: &Caller,
    reference: &str,
    request: &ResultRequest,
) -> Result<PaymentReply, ErrorBody> {
    check_uuid(reference)?;
    let Some(known) = record(state, caller, reference, &request.result)? else {
        return Ok(voided(reference));
    };
    let settles = known.payment.is_usable() && known.conflict_json.is_none();
    if settles {
        let sale = settle(state, caller, &known.payment).await?;
        return Ok(answer(&known.payment, sale));
    }
    let sale = stored_sale(state, &known)?;
    Ok(answer(&known.payment, sale))
}

/// Store the reported outcome and read the payment back. `None`: the
/// reference is void, now or since before.
fn record(
    state: &AppState,
    caller: &Caller,
    reference: &str,
    result: &CardResult,
) -> Result<Option<HandheldPayment>, ErrorBody> {
    let db = state.db.lock().map_err(internal)?;
    let tx = store::write(&db).map_err(internal)?;
    let Some(known) = own_payment(&tx, caller, reference)? else {
        let not_sent = matches!(result, CardResult::NotSent { .. });
        if not_sent && is_voided(&tx, caller, reference)? {
            return Ok(None);
        }
        if !not_sent || store::reference_taken(&tx, reference).map_err(internal)? {
            tracing::error!(
                reference,
                device_id = caller.device.id,
                outcome = outcome_name(result),
                "result of a payment this handheld never asked for"
            );
            return Err(ErrorBody::new(codes::NOT_FOUND));
        }
        // The intent never arrived, or is still on its way: refused then.
        let tombstone = NewRequest {
            request_id: reference,
            device_id: caller.device.id,
            kind: RequestKind::PaymentVoid,
            body_hash: "",
        };
        if store::request(&tx, reference).map_err(internal)?.is_some() {
            return Err(ErrorBody::new(codes::REQUEST_REUSED));
        }
        store::insert_request(&tx, &tombstone, None, None).map_err(internal)?;
        tx.commit().map_err(internal)?;
        return Ok(None);
    };

    let row = &known.payment;
    if row.status.is_open() {
        eft::resolve(&tx, row.id, &resolution(row, result)).map_err(internal)?;
    } else if matches!(result, CardResult::Approved { .. }) && row.status != Status::Approved {
        // Closed without a charge (by a manager, or as never sent), yet the
        // card was charged: no sale, the money goes back.
        let json = serde_json::to_string(result).map_err(internal)?;
        store::set_conflict(&tx, row.id, &json).map_err(internal)?;
        tracing::error!(
            id = row.id,
            order_id = row.order_id,
            amount_cents = row.amount_cents,
            status = row.status.as_str(),
            "handheld payment approved after it was closed: refund it on the payment app"
        );
    }
    tx.commit().map_err(internal)?;
    let known = own_payment(&db, caller, reference)?;
    let known = known.ok_or_else(|| internal("handheld payment vanished"))?;
    tracing::info!(
        id = known.payment.id,
        status = known.payment.status.as_str(),
        "handheld payment reported"
    );
    Ok(Some(known))
}

fn outcome_name(result: &CardResult) -> &'static str {
    match result {
        CardResult::Approved { .. } => "approved",
        CardResult::Declined { .. } => "declined",
        CardResult::Cancelled => "cancelled",
        CardResult::NotSent { .. } => "not_sent",
        CardResult::Unknown { .. } => "unknown",
    }
}

/// What to store for a reported outcome of the payment `row`.
fn resolution(row: &EftPaymentRow, result: &CardResult) -> Resolution {
    let text = |text: &str| short(text, TEXT_MAX).unwrap_or_default();
    match result {
        // The whole amount or nothing: a person sorts anything else out.
        CardResult::Approved { amount_cents, .. } if *amount_cents != row.amount_cents => {
            tracing::error!(
                id = row.id,
                amount_cents,
                asked = row.amount_cents,
                "handheld payment approved for another amount: kept unknown"
            );
            Resolution::Unknown {
                detail: format!(
                    "approved amount {} differs from {}, check the payment app",
                    pos_eft::amount_text(*amount_cents),
                    pos_eft::amount_text(row.amount_cents)
                ),
            }
        }
        CardResult::Approved {
            card_type,
            brand,
            provider_reference,
            authorisation_code,
            masked_pan,
            ..
        } => Resolution::Approved {
            card_type: match card_type {
                CardType::Debit => CardKind::Debit,
                CardType::Credit => CardKind::Credit,
                CardType::Unknown => CardKind::Unknown,
            },
            brand: brand
                .as_deref()
                .and_then(|b| short(b, TEXT_MAX))
                .and_then(|b| pos_eft::brand::normalize(&b)),
            terminal_reference: provider_reference
                .as_deref()
                .and_then(|r| short(r, TEXT_MAX)),
            authorisation_code: authorisation_code
                .as_deref()
                .and_then(|c| short(c, TEXT_MAX)),
            masked_pan: masked_pan.as_deref().and_then(last_four),
            customer_receipt: None,
        },
        CardResult::Declined { reason } => Resolution::Declined {
            reason: text(reason),
        },
        CardResult::Cancelled => Resolution::Cancelled,
        CardResult::NotSent { detail } => Resolution::NotSent {
            detail: text(detail),
        },
        CardResult::Unknown { detail } => Resolution::Unknown {
            detail: text(detail),
        },
    }
}

/// The last 4 digits of a card number, whatever the client sent: the till
/// never keeps more.
fn last_four(pan: &str) -> Option<String> {
    let digits: Vec<char> = pan.chars().filter(char::is_ascii_digit).collect();
    let last: String = digits.iter().skip(digits.len().saturating_sub(4)).collect();
    (!last.is_empty()).then(|| format!("****{last}"))
}

// ── Sale ───────────────────────────────────────────────────────

/// Sign the sale of the order `payment` was charged for, with every approved
/// payment of the order, or say what stands in the way. The card IS charged
/// here: every refusal is a state the handheld shows, never an error.
async fn settle(
    state: &AppState,
    caller: &Caller,
    payment: &EftPaymentRow,
) -> Result<SaleState, ErrorBody> {
    let blocked = |code: ErrorBody| Ok(SaleState::Blocked { code });
    // A training ticket is no sale: wait until the till is back in service.
    if let Err(code) = refuse_in_training(state) {
        return Ok(SaleState::Pending { code });
    }
    let order_id = payment.order_id;
    let (user, parts) = {
        let db = state.db.lock().map_err(internal)?;
        let user = pos_db::queries::users::get_user(&db, &payment.user_insz).map_err(internal)?;
        let parts: Vec<PaymentPart> = eft::usable_for_order(&db, order_id)
            .map_err(internal)?
            .iter()
            .map(|p| PaymentPart::terminal(p.amount_cents, p.id))
            .collect();
        (user, parts)
    };
    // The account was closed during the payment: the till signs the sale.
    let Some(user) = user else {
        return blocked(ErrorBody::new(errors::USER_UNKNOWN));
    };
    let actor = Actor::new(user, &caller.device);
    let sold = actor::run(&actor, do_checkout_split(state, order_id, &parts, None)).await;

    // Whoever signed it (this call, a repeat at the same time, the recovery
    // of a lost answer), the row says so.
    let settled_by = {
        let db = state.db.lock().map_err(internal)?;
        eft::get(&db, payment.id)
            .map_err(internal)?
            .and_then(|row| row.used_event_id)
    };
    if let Some(event_id) = settled_by {
        return signed(state, event_id);
    }
    let error = match sold {
        Ok(result) if result.success => {
            return Err(internal("sale signed without its card payment"));
        }
        Ok(result) => result.error.unwrap_or_default(),
        Err(error) => error,
    };
    tracing::warn!(id = payment.id, order_id, %error, "handheld payment approved, sale not signed");
    let code = error.split('|').next().unwrap_or_default();
    if code == errors::PAYMENT_INCOMPLETE {
        let db = state.db.lock().map_err(internal)?;
        return remaining(&db, order_id);
    }
    let body = refusal(&error);
    // Another call later can succeed: the FDM is back, the overdue Z is
    // made, the other card has its answer. `internal` too: a busy database
    // must not strand a charged card.
    let passes = [
        codes::FDM,
        codes::INTERNAL,
        errors::PREVIOUS_DAY_OPEN,
        errors::EFT_PENDING,
    ]
    .contains(&body.code.as_str());
    if passes {
        Ok(SaleState::Pending { code: body })
    } else {
        blocked(body)
    }
}

fn remaining(db: &Connection, order_id: i64) -> Result<SaleState, ErrorBody> {
    let total = orders::get_order(db, order_id)
        .map_err(internal)?
        .total_cents;
    let paid = views::paid_cents(db, order_id).map_err(internal)?;
    Ok(SaleState::Remaining {
        due_cents: total - paid,
    })
}

/// The ticket of the signed sale, rebuilt from the archive: the same bytes
/// each time.
fn signed(state: &AppState, event_id: i64) -> Result<SaleState, ErrorBody> {
    let ticket = copy::printable_original(state, event_id).map_err(|e| refusal(&e))?;
    let db = state.db.lock().map_err(internal)?;
    Ok(SaleState::Signed {
        event_id,
        ticket: tickets::document(&ticket),
        already_printed: prints::original_printed(&db, event_id).map_err(internal)?,
    })
}

/// Where the sale of a payment stands, from what is stored: nothing is
/// signed here.
fn stored_sale(state: &AppState, known: &HandheldPayment) -> Result<SaleState, ErrorBody> {
    let row = &known.payment;
    if let Some(event_id) = row.used_event_id {
        return signed(state, event_id);
    }
    if known.conflict_json.is_some() {
        return Ok(SaleState::Blocked {
            code: ErrorBody::new(codes::PAYMENT_CONFLICT),
        });
    }
    if row.status != Status::Approved {
        return Ok(SaleState::NotNeeded);
    }
    let db = state.db.lock().map_err(internal)?;
    match remaining(&db, row.order_id)? {
        SaleState::Remaining { due_cents } if due_cents > 0 => {
            Ok(SaleState::Remaining { due_cents })
        }
        // Charged and not signed yet: reporting the result again signs it.
        _ => Ok(SaleState::Pending {
            code: ErrorBody::new(codes::FDM),
        }),
    }
}

fn answer(row: &EftPaymentRow, sale: SaleState) -> PaymentReply {
    PaymentReply {
        reference: row.reference.clone(),
        status: match row.status {
            Status::Sent => PaymentStatus::Sent,
            Status::Approved => PaymentStatus::Approved,
            Status::Declined => PaymentStatus::Declined,
            Status::Cancelled => PaymentStatus::Cancelled,
            Status::Unknown => PaymentStatus::Unknown,
            Status::NotSent => PaymentStatus::NotSent,
        },
        amount_cents: row.amount_cents,
        sale,
    }
}

/// Where a payment of this device stands. Reads only: an approved payment
/// not in a sale yet is `Pending`, and [`payment_result`], sent again, signs
/// it.
pub fn payment(
    state: &AppState,
    caller: &Caller,
    reference: &str,
) -> Result<PaymentReply, ErrorBody> {
    check_uuid(reference)?;
    let known = {
        let db = state.db.lock().map_err(internal)?;
        match own_payment(&db, caller, reference)? {
            Some(known) => known,
            None if is_voided(&db, caller, reference)? => return Ok(voided(reference)),
            None => return Err(ErrorBody::new(codes::NOT_FOUND)),
        }
    };
    let sale = stored_sale(state, &known)?;
    Ok(answer(&known.payment, sale))
}
