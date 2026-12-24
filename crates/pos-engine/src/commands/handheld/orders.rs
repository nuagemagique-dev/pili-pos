//! Sending a draft to the kitchen and the provisional bill.
//!
//! A send is one transaction (the lines, their notes and the request), then
//! the event P. The same request again, whatever happened to its answer,
//! adds nothing: it signs what is still unsigned and returns the order.

use std::sync::Arc;

use pos_core::order::OrderType;
use pos_db::handheld::{self as store, NewRequest, RequestKind};
use pos_db::queries::orders;
use pos_lan_types::{
    ErrorBody, MAX_SEND_LINES, NewLine, PreBillReply, PreBillRequest, Registration, RequestState,
    RequestStatusReply, SendReply, SendRequest, SlipState, codes,
};
use rusqlite::{Connection, OptionalExtension};

use super::actor::{self, Actor};
use super::{
    Caller, check_uuid, hub, internal, language, login, refusal, refuse_in_training, sha256,
    tickets, views,
};
use crate::commands::access::Access;
use crate::commands::bar_slip::SlipOutcome;
use crate::commands::order::{CreateOrderInput, clean_note, do_create_order};
use crate::commands::tables::{do_sign_pre_bill, do_sign_table_order};
use crate::commands::{errors, signing, table_plan};
use crate::state::AppState;

/// The most pieces of one line, and the most options: above, the request
/// is a mistake of the client.
const QUANTITY_MAX: i32 = 999;
const OPTIONS_MAX: usize = 100;

fn slip_state(outcome: SlipOutcome) -> SlipState {
    match outcome {
        SlipOutcome::Printed => SlipState::Printed,
        SlipOutcome::NothingToPrint => SlipState::NothingToPrint,
        SlipOutcome::NoPrinter => SlipState::NoPrinter,
        SlipOutcome::Failed => SlipState::Failed,
    }
}

// ── Send ───────────────────────────────────────────────────────

/// Put the lines on the order of the table (a new one when it is free) and
/// register them with the FDM. `Pending`: they are on the order but not
/// signed; the same request signs them later, and so does the till.
pub async fn send_order(
    state: &AppState,
    caller: &Caller,
    request: &SendRequest,
) -> Result<SendReply, ErrorBody> {
    let actor = caller.actor(state, Access::Staff)?;
    refuse_in_training(state)?;
    check_uuid(&request.request_id)?;
    check_lines(&request.lines)?;
    let _running = hub(state).running(caller.device.id, &request.request_id);
    let content = serde_json::to_vec(&(request.table_number, &request.lines)).map_err(internal)?;
    let body_hash = hex::encode(sha256(&content));
    let new = NewRequest {
        request_id: &request.request_id,
        device_id: caller.device.id,
        kind: RequestKind::Send,
        body_hash: &body_hash,
    };

    let order_id = match store_lines_locked(state, &actor, request, &new).await {
        Ok(order_id) => order_id,
        // The till closed or voided the order between our two steps.
        Err(e) if e == errors::ORDER_NOT_OPEN => store_lines_locked(state, &actor, request, &new)
            .await
            .map_err(|e| refusal(&e))?,
        // The FDM owes an answer for this order: ask it again first.
        Err(e) if e == errors::ORDER_SIGN_PENDING => {
            let waiting = {
                let db = state.db.lock().map_err(internal)?;
                order_on(&db, request.table_number).map_err(internal)?
            };
            if let Some(order_id) = waiting {
                actor::run(&actor, do_sign_table_order(state, order_id))
                    .await
                    .map_err(|e| refusal(&e))?;
            }
            store_lines_locked(state, &actor, request, &new)
                .await
                .map_err(|e| refusal(&e))?
        }
        Err(e) => return Err(refusal(&e)),
    };

    login::sign_clock_ins(state).await;
    let signed = actor::run(&actor, do_sign_table_order(state, order_id)).await;
    let (registered, kitchen_slip) = match signed {
        Ok(slip) => (Registration::Signed, slip_state(slip)),
        Err(e) => {
            tracing::warn!(order_id, error = %e, "lines of a handheld not registered yet");
            let code = refusal(&e);
            (Registration::Pending { code }, SlipState::NothingToPrint)
        }
    };
    Ok(SendReply {
        order: views::order_view(state, order_id)?,
        registered,
        kitchen_slip,
    })
}

fn check_lines(lines: &[NewLine]) -> Result<(), ErrorBody> {
    if lines.iter().any(|line| line.quantity <= 0) {
        return Err(ErrorBody::new(errors::QUANTITY_POSITIVE));
    }
    let absurd = lines.len() > MAX_SEND_LINES
        || lines
            .iter()
            .any(|line| line.quantity > QUANTITY_MAX || line.option_ids.len() > OPTIONS_MAX);
    if absurd {
        return Err(ErrorBody::new(codes::BAD_REQUEST));
    }
    Ok(())
}

/// The open order of a table, with lines or not.
fn order_on(db: &Connection, table: i32) -> rusqlite::Result<Option<i64>> {
    db.query_row(
        "SELECT id FROM orders
         WHERE table_number = ?1 AND status = 'open' AND order_type = 'dine_in'
         ORDER BY id LIMIT 1",
        [table],
        |r| r.get(0),
    )
    .optional()
}

/// The order of a request already stored; `request_reused` for another
/// request under the same id.
fn stored_order(db: &Connection, new: &NewRequest<'_>) -> Result<Option<i64>, String> {
    match store::request(db, new.request_id).map_err(errors::internal)? {
        None => Ok(None),
        Some(row) if row.repeats(new) => Ok(row.order_id),
        Some(_) => Err(codes::REQUEST_REUSED.into()),
    }
}

/// [`store_lines`] between two events: while a sale is being signed, a new
/// line waits for it to end.
async fn store_lines_locked(
    state: &AppState,
    actor: &Arc<Actor>,
    request: &SendRequest,
    new: &NewRequest<'_>,
) -> Result<i64, String> {
    let _signing = signing::acquire(state).await?;
    store_lines(state, actor, request, new)
}

/// Store the lines and the request in one transaction and return the order.
/// `Err` is an engine code and nothing was stored.
fn store_lines(
    state: &AppState,
    actor: &Arc<Actor>,
    request: &SendRequest,
    new: &NewRequest<'_>,
) -> Result<i64, String> {
    let table = request.table_number;
    let lang = language(state).map_err(|e| e.to_string())?;
    let planned = table_plan::plan_numbers(state)?.contains(&table);
    {
        let db = state.db.lock().map_err(errors::internal)?;
        if let Some(order_id) = stored_order(&db, new)? {
            return Ok(order_id);
        }
        let current = order_on(&db, table).map_err(errors::internal)?;
        if current.is_none() && !planned {
            return Err(codes::NOT_FOUND.into());
        }
        if current.is_none() && request.lines.is_empty() {
            return Err(errors::ORDER_NO_LINES.into());
        }
    }
    // The table's open order, or a new one: the till's own command.
    let order = actor::run_sync(actor, || {
        do_create_order(
            state,
            CreateOrderInput {
                order_type: OrderType::DineIn,
                table_number: Some(table),
                user_insz: actor.user.insz.clone(),
            },
        )
    })?;

    let db = state.db.lock().map_err(errors::internal)?;
    let stored = add_lines(state, &db, order.id, request, new, lang);
    if stored.is_err() && state.session_rules.active_order() != Some(order.id) {
        // Refused: the order opened just above does not stay behind.
        orders::void_if_empty(&db, order.id).map_err(errors::internal)?;
    }
    stored
}

fn add_lines(
    state: &AppState,
    db: &Connection,
    order_id: i64,
    request: &SendRequest,
    new: &NewRequest<'_>,
    lang: &str,
) -> Result<i64, String> {
    let tx = store::write(db).map_err(errors::internal)?;
    // Read again in the transaction: the same request may run twice at once.
    if let Some(order_id) = stored_order(&tx, new)? {
        return Ok(order_id);
    }
    let table = Some(request.table_number);
    views::refuse_on_till(state, order_id, table).map_err(|e| e.to_string())?;
    views::open_table_order(&tx, order_id).map_err(|e| e.to_string())?;
    let orderable = views::orderable_ids(&tx, lang).map_err(errors::internal)?;
    for line in &request.lines {
        // Off the menu since, or never for a handheld (by weight, open price).
        if !orderable.contains(&line.product_id) {
            return Err(errors::coded(
                errors::PRODUCT_UNAVAILABLE,
                &[("product", &line.product_id)],
            ));
        }
        let note = clean_note(line.note.clone())?;
        let line_id = add_line(&tx, order_id, line, lang)?;
        if note.is_some() {
            orders::set_kitchen_note(&tx, line_id, note.as_deref()).map_err(errors::internal)?;
        }
    }
    store::insert_request(&tx, new, Some(order_id), None).map_err(errors::internal)?;
    tx.commit().map_err(errors::internal)?;
    Ok(order_id)
}

/// The till's own rules: price, VAT, option counts, sold out.
#[cfg(feature = "hubrise")]
fn add_line(tx: &Connection, order_id: i64, line: &NewLine, lang: &str) -> Result<i64, String> {
    use crate::commands::modifiers::{AddWithModifiersInput, add_with_modifiers_locked};
    let input = AddWithModifiersInput {
        order_id,
        menu_item_id: line.product_id,
        quantity: line.quantity,
        modifier_ids: line.option_ids.clone(),
    };
    Ok(add_with_modifiers_locked(tx, &input, lang)?.id)
}

#[cfg(not(feature = "hubrise"))]
fn add_line(tx: &Connection, order_id: i64, line: &NewLine, lang: &str) -> Result<i64, String> {
    use crate::commands::order::{AddOrderLineInput, add_line_locked};
    if let Some(id) = line.option_ids.first() {
        return Err(errors::coded("modifier_unknown", &[("modifier", id)]));
    }
    let input = AddOrderLineInput {
        order_id,
        menu_item_id: line.product_id,
        quantity: line.quantity,
        modifiers_json: None,
        unit_price_cents: None,
    };
    Ok(add_line_locked(tx, &input, lang)?.id)
}

/// Where a request stands, for a client that lost the answer. `Done`: its
/// effect is stored (the lines of a send may still wait for the FDM, the
/// order says so).
pub fn request_status(
    state: &AppState,
    caller: &Caller,
    request_id: &str,
) -> Result<RequestStatusReply, ErrorBody> {
    check_uuid(request_id)?;
    if hub(state).is_running(caller.device.id, request_id) {
        return Ok(RequestStatusReply {
            state: RequestState::InProgress,
        });
    }
    let db = state.db.lock().map_err(internal)?;
    let state = match store::request(&db, request_id).map_err(internal)? {
        None => RequestState::Unknown,
        Some(row) if row.device_id == caller.device.id => RequestState::Done,
        Some(_) => return Err(ErrorBody::new(codes::NOT_FOUND)),
    };
    Ok(RequestStatusReply { state })
}

// ── Provisional bill ───────────────────────────────────────────

/// Sign the provisional bill of a table (its lines first, if some are not
/// registered) and return it for the handheld's printer. The same request
/// again returns the stored bill.
pub async fn pre_bill(
    state: &AppState,
    caller: &Caller,
    order_id: i64,
    request: &PreBillRequest,
) -> Result<PreBillReply, ErrorBody> {
    let actor = caller.actor(state, Access::Cashier)?;
    refuse_in_training(state)?;
    check_uuid(&request.request_id)?;
    let _running = hub(state).running(caller.device.id, &request.request_id);
    let _one = hub(state).pre_bills.lock().await;
    let body_hash = hex::encode(sha256(order_id.to_string().as_bytes()));
    let new = NewRequest {
        request_id: &request.request_id,
        device_id: caller.device.id,
        kind: RequestKind::PreBill,
        body_hash: &body_hash,
    };
    {
        let db = state.db.lock().map_err(internal)?;
        if let Some(row) = store::request(&db, new.request_id).map_err(internal)? {
            if !row.repeats(&new) {
                return Err(ErrorBody::new(codes::REQUEST_REUSED));
            }
            let json = row.reply_json.ok_or_else(|| internal("no stored reply"))?;
            return serde_json::from_str(&json).map_err(internal);
        }
        let order = views::open_table_order(&db, order_id)?;
        views::refuse_on_till(state, order_id, order.table_number)?;
    }

    let mut kitchen_slip = sign_pre_bill(state, &actor, order_id).await?;
    let mut ticket = actor.take_pre_bill();
    if ticket.is_none() {
        // What got signed was the bill of an earlier request, kept from a
        // lost answer: it went to the one who asked for it. Ours is next.
        kitchen_slip = sign_pre_bill(state, &actor, order_id).await?;
        ticket = actor.take_pre_bill();
    }
    let ticket = ticket.ok_or_else(|| internal("provisional bill signed but not returned"))?;
    let reply = PreBillReply {
        document: tickets::document(&ticket),
        kitchen_slip,
        order: views::order_view(state, order_id)?,
    };
    // Signed: the reply goes out even if it cannot be kept.
    let kept = serde_json::to_string(&reply)
        .map_err(errors::internal)
        .and_then(|json| {
            let db = state.db.lock().map_err(errors::internal)?;
            store::insert_request(&db, &new, Some(order_id), Some(&json)).map_err(errors::internal)
        });
    if let Err(e) = kept {
        tracing::error!(%e, "reply of a provisional bill not kept");
    }
    Ok(reply)
}

async fn sign_pre_bill(
    state: &AppState,
    actor: &Arc<Actor>,
    order_id: i64,
) -> Result<SlipState, ErrorBody> {
    actor::run(actor, do_sign_pre_bill(state, order_id))
        .await
        .map(slip_state)
        .map_err(|e| refusal(&e))
}
