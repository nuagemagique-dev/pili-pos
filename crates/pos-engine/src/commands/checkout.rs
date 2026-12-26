use pos_fiscal::types::Mode;
use serde::Serialize;

use pos_fiscal::event::build_sale_input_split;
use pos_fiscal::fdm_client::{FdmError, SignMutation, SignRequest};
use pos_fiscal::payment::{PaymentError, Settlement, payment_line_identity};
use pos_fiscal::ticket::{FiscalTicket, TicketDraft, TicketPayment};
use pos_fiscal::types::{EventLabel, PaymentType};

use crate::commands::access::{self, Access};
use crate::commands::bar_slip::SlipOutcome;
use crate::commands::delivery::{self, DeliveryOutcome, TicketDeliveryRequest};
use crate::commands::eft;
use crate::commands::errors;
use crate::commands::gift_vouchers::{self, GiftVoucherPrint};
use crate::commands::network_devices::{self, Role};
use crate::commands::signing::{
    self, ArchiveSpec, BarSlip, Begin, Kind, Op, OrderBasis, PendingContext, Prepared, SignGuard,
    StoredDelivery, StoredPayment,
};
use crate::state::AppState;

/// A payment method the operator takes: cash, card or meal vouchers.
pub use pos_fiscal::payment::PaymentMethod as CheckoutPaymentMethod;
pub use pos_fiscal::payment::PaymentPart;

#[derive(Debug, Serialize)]
pub struct CheckoutResult {
    pub success: bool,
    pub ticket: Option<FiscalTicket>,
    pub error: Option<String>,
    pub fdm_connected: bool,
    /// Archive id of the signed event.
    pub fiscal_event_id: Option<i64>,
    /// How the ticket reached the customer (paper and/or email).
    pub delivery: Option<DeliveryOutcome>,
    /// The bar / kitchen slip of the lines not yet sent (sales only).
    pub kitchen_slip: Option<SlipOutcome>,
    /// The gift vouchers the sale sold and the balance slips it gave
    ///; empty for any other sale.
    pub gift_voucher_prints: Vec<GiftVoucherPrint>,
    /// The operation was signed on a later send of a request made by an
    /// earlier attempt (its answer had been lost): the payment, the
    /// ticket medium and the lines are that attempt's, not this call's.
    /// The screen says so; sent only when true.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub recovered: bool,
}

impl CheckoutResult {
    /// A checkout refused before anything was signed.
    pub fn refused(error: impl Into<String>) -> Self {
        Self {
            success: false,
            ticket: None,
            error: Some(error.into()),
            fdm_connected: false,
            fiscal_event_id: None,
            delivery: None,
            kitchen_slip: None,
            gift_voucher_prints: Vec::new(),
            recovered: false,
        }
    }
}

/// Checkout with a single payment method; the `checkout` IPC command
/// takes several payments and calls [`do_checkout_split`].
pub async fn do_checkout(
    state: &AppState,
    order_id: i64,
    payment_method: CheckoutPaymentMethod,
) -> Result<CheckoutResult, String> {
    do_checkout_with(state, order_id, payment_method, None).await
}

/// [`do_checkout`] with the operator's ticket choice (paper, email or
/// both). The medium is part of the signed request, so it is settled
/// before the FDM call.
pub async fn do_checkout_with(
    state: &AppState,
    order_id: i64,
    payment_method: CheckoutPaymentMethod,
    delivery_request: Option<&TicketDeliveryRequest>,
) -> Result<CheckoutResult, String> {
    // One method pays the whole sale: its amount is the order total
    // (cash always pays the rest).
    let part = match payment_method {
        CheckoutPaymentMethod::Cash => PaymentPart::cash(),
        method => {
            let total = {
                let db = state.db.lock().map_err(|e| e.to_string())?;
                pos_db::queries::orders::get_order(&db, order_id)
                    .map_err(errors::internal)?
                    .total_cents
            };
            PaymentPart::of(method, total)
        }
    };
    do_checkout_split(state, order_id, &[part], delivery_request).await
}

/// A sale paid in one or several parts (card, meal vouchers, cash for
/// the rest), with the operator's ticket choice. See
/// [`pos_fiscal::payment::settle`] for the rules.
pub async fn do_checkout_split(
    state: &AppState,
    order_id: i64,
    parts: &[PaymentPart],
    delivery_request: Option<&TicketDeliveryRequest>,
) -> Result<CheckoutResult, String> {
    // A sale is signed in the name of the cashier taking the payment.
    let cashier = match access::operator(state, Access::Cashier) {
        Ok(user) => user,
        Err(e) => return Ok(CheckoutResult::refused(e)),
    };
    // App and online payments come with online orders only, never
    // from the till.
    if parts.iter().any(|p| !p.method.is_offered_at_till()) {
        return Ok(CheckoutResult::refused(payment_error(
            PaymentError::Invalid,
        )));
    }
    sell(
        state,
        cashier,
        order_id,
        Payment::Parts(parts),
        delivery_request,
        SaleOptions::default(),
    )
    .await
}

/// How a sale differs from a sale at the till. The default is the
/// till's; only online orders (feature `hubrise`) set anything.
#[derive(Debug, Clone, Default)]
pub(crate) struct SaleOptions {
    /// The online order's cost center (platform or webshop), in place
    /// of the table's.
    pub cost_center: Option<pos_fiscal::inputs::CostCenterInput>,
    /// An online order: no echo to `HubRise` (it came from there), no
    /// bar slip (the caller prints the online kitchen ticket).
    pub online: bool,
    /// The closing of an online order cancelled after its P: every line
    /// was corrected, so the sale comes to 0,00 EUR with its journal
    /// (additions and corrections) as its only lines.
    #[cfg(feature = "hubrise")]
    pub closes_cancelled: bool,
}

/// How a sale is paid.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Payment<'a> {
    /// The parts the operator took (see [`pos_fiscal::payment::settle`]).
    Parts(&'a [PaymentPart]),
    /// Closed without payment: the customer left without paying
    /// (Advanced Set UC4109). The sale is signed with no payment line.
    Unpaid,
}

/// Sign the sale of an open order in `operator`'s name and close it.
pub(crate) async fn sell(
    state: &AppState,
    operator: pos_core::user::User,
    order_id: i64,
    payment: Payment<'_>,
    delivery_request: Option<&TicketDeliveryRequest>,
    options: SaleOptions,
) -> Result<CheckoutResult, String> {
    let op = Op::new(Kind::Sale, order_id);
    let guard = match signing::begin(state, &op).await {
        Ok(Begin::Fresh(guard)) => guard,
        // This sale, sent earlier, was signed: its ticket is printed.
        Ok(Begin::AlreadyDone(recovered)) => {
            state.session_rules.pin_grants().clear_for_order(order_id);
            return Ok(recovered_sale(*recovered));
        }
        Err(e) => return Ok(CheckoutResult::refused(e)),
    };
    let config = state.config.lock().map_err(|e| e.to_string())?.clone();
    let mut reads = 0;
    let signed = loop {
        reads += 1;
        let sale = sell_locked(
            state,
            &guard,
            &config,
            operator.clone(),
            order_id,
            payment,
            delivery_request,
            &options,
            op.clone(),
        )
        .await?;
        // A line was added while the sale was prepared: sell what the table
        // has now, or refuse.
        if let Some(sale) = sale {
            break sale;
        }
        if reads == signing::ORDER_READS {
            break Err(CheckoutResult::refused(errors::SIGNING_BUSY));
        }
    };
    drop(guard);
    let (context, committed) = match signed {
        Ok(signed) => signed,
        Err(refused) => return Ok(refused),
    };
    // The order is sold: the manager PIN kept for its discounts is over (P8).
    state.session_rules.pin_grants().clear_for_order(order_id);

    // Print and/or email the ticket, open the drawer for cash, print
    // the bar / kitchen slip of the lines not yet sent.
    let done =
        signing::follow_up(state, &config, &context, &committed, signing::Drawer::Kick).await;
    Ok(CheckoutResult {
        success: true,
        ticket: committed.ticket,
        error: None,
        fdm_connected: true,
        fiscal_event_id: Some(committed.event_ids[0]),
        delivery: done.delivery,
        kitchen_slip: done.slip,
        gift_voucher_prints: done.vouchers,
        recovered: false,
    })
}

/// A sale signed on a later send of its request.
fn recovered_sale(recovered: signing::Recovered) -> CheckoutResult {
    CheckoutResult {
        success: true,
        ticket: recovered.committed.ticket,
        error: None,
        fdm_connected: true,
        fiscal_event_id: Some(recovered.committed.event_ids[0]),
        delivery: recovered.follow_up.delivery,
        kitchen_slip: recovered.follow_up.slip,
        gift_voucher_prints: recovered.follow_up.vouchers,
        recovered: true,
    }
}

type SaleSigned = Result<(PendingContext, signing::Committed), CheckoutResult>;

/// Read, check and sign the sale, under the signing lock. `Err` inside
/// `Ok`: refused, nothing signed. `None`: the order changed meanwhile, nothing
/// signed either.
#[expect(
    clippy::too_many_arguments,
    reason = "each argument is a distinct input of one fiscal step; a parameter struct would only rename them"
)]
#[expect(
    clippy::too_many_lines,
    reason = "one fiscal sale under the signing lock: read, number, sign, commit and print in order, split only by moving the steps out of sight"
)]
async fn sell_locked(
    state: &AppState,
    guard: &SignGuard<'_>,
    config: &pos_core::config::PosConfig,
    cashier: pos_core::user::User,
    order_id: i64,
    payment: Payment<'_>,
    delivery_request: Option<&TicketDeliveryRequest>,
    options: &SaleOptions,
    op: Op,
) -> Result<Option<SaleSigned>, String> {
    // `lines` is the consolidated order (printed); `entries` the journal
    // of every addition and correction, sent to the FDM (§2).
    let (order, basis, lines, entries, booking_period_id, pickup, split) = {
        let db = state.db.lock().map_err(|e| e.to_string())?;
        let order = pos_db::queries::orders::get_order(&db, order_id).map_err(|e| e.to_string())?;
        let basis = OrderBasis::of(&db, &order)?;
        let lines =
            pos_db::queries::orders::get_order_lines(&db, order_id).map_err(|e| e.to_string())?;
        let entries =
            pos_db::queries::orders::get_order_entries(&db, order_id).map_err(|e| e.to_string())?;
        let bp = super::booking(&db, guard, config)?;
        let pickup = super::takeaway::pickup_cost_center(&db, &order)?;
        let split = super::bill_split::cost_center(&db, &order)?;
        (order, basis, lines, entries, bp, pickup, split)
    };
    // The lines' discounts (an online order's), by journal entry and by
    // line. Only the HubRise build records any.
    #[cfg(feature = "hubrise")]
    let (entry_changes, line_changes) = {
        let db = state.db.lock().map_err(|e| e.to_string())?;
        super::price_changes::load(&db, order_id)?
    };
    #[cfg(not(feature = "hubrise"))]
    let (entry_changes, line_changes) = (
        pos_fiscal::price_change::LineChanges::new(),
        pos_fiscal::price_change::LineChanges::new(),
    );
    let mut order = order;
    order.user_insz = cashier.insz;

    // An order the kitchen got before the payment (online, or a takeaway
    // paid on collection) and then cancelled still ends in an N: 0,00 EUR,
    // with its additions and corrections.
    let closes_cancelled = pickup.is_some() && lines.is_empty();
    #[cfg(feature = "hubrise")]
    let closes_cancelled = closes_cancelled || options.closes_cancelled;
    let nothing_to_sign = if closes_cancelled {
        entries.is_empty() || order.total_cents != 0
    } else {
        lines.is_empty()
    };
    if nothing_to_sign {
        return Ok(Some(Err(CheckoutResult::refused(errors::ORDER_NO_LINES))));
    }

    // Guard: no negative sale (a refund goes through `refund.rs`). A
    // sale that comes to 0,00 EUR is signed like any other: event N
    // and a VAT ticket (producers FAQ Q206, Q209). Together with the
    // empty-order check above, no record without a product line can
    // be made (manual §III.D).
    if order.total_cents < 0 {
        return Ok(Some(Err(CheckoutResult::refused(
            errors::ORDER_TOTAL_NEGATIVE,
        ))));
    }

    // Guard: an order is sold once. Read under the signing lock, so a
    // second tap waits for the first sale and then finds it closed.
    if order.status != pos_core::order::OrderStatus::Open {
        return Ok(Some(Err(CheckoutResult::refused(
            errors::ORDER_ALREADY_CLOSED,
        ))));
    }

    // Guard: a training order is never a real sale, nor the reverse.
    {
        let db = state.db.lock().map_err(|e| e.to_string())?;
        if let Err(e) = super::training::refuse_other_mode(&db, order_id, config.training_mode) {
            return Ok(Some(Err(CheckoutResult::refused(e))));
        }
    }

    // Guard: a table is not sold while one of its bills waits for its
    // payment, or the same units would be sold twice.
    {
        let db = state.db.lock().map_err(|e| e.to_string())?;
        if let Err(e) = super::bill_split::refuse_with_draft(&db, order_id) {
            return Ok(Some(Err(CheckoutResult::refused(e))));
        }
    }

    // An online order is signed by its own commands (acceptance,
    // handover), with its cost center: never as a till sale.
    #[cfg(feature = "hubrise")]
    let webshop_order_id = {
        let db = state.db.lock().map_err(|e| e.to_string())?;
        let online: bool = db
            .query_row(
                "SELECT hubrise_order_id IS NOT NULL FROM orders WHERE id = ?1",
                rusqlite::params![order_id],
                |r| r.get(0),
            )
            .map_err(|e| e.to_string())?;
        if online && !options.online {
            return Ok(Some(Err(CheckoutResult::refused(errors::ORDER_NOT_OPEN))));
        }
        online.then_some(order_id)
    };
    #[cfg(not(feature = "hubrise"))]
    let webshop_order_id = None;

    // Ticket medium: refused choices stop here, before any signing.
    let resolved = match delivery::resolve(delivery_request, config, &state.mail) {
        Ok(r) => r,
        Err(e) => return Ok(Some(Err(CheckoutResult::refused(e)))),
    };

    // The payment: card and meal voucher parts are exact, cash pays the
    // rest, rounded to 5 cents (a sale at 0,00 EUR is a cash payment of
    // 0, FAQ Q206). Refused before anything is signed.
    //
    // Card parts taken on the linked terminal are checked first: a card
    // that was charged is settled by this sale, to the cent, or the sale
    // is refused (`commands::eft`).
    let terminal_cards = {
        let db = state.db.lock().map_err(|e| e.to_string())?;
        let parts: &[PaymentPart] = match payment {
            Payment::Parts(parts) => parts,
            Payment::Unpaid => &[],
        };
        match eft::terminal_cards(&db, order_id, parts) {
            Ok(cards) => cards,
            Err(e) => return Ok(Some(Err(CheckoutResult::refused(e)))),
        }
    };
    let mut settlement = match payment {
        Payment::Parts(parts) => match pos_fiscal::payment::settle(order.total_cents, parts) {
            Ok(s) => s,
            Err(e) => return Ok(Some(Err(CheckoutResult::refused(payment_error(e))))),
        },
        // Nothing paid: no payment line at all (UC4109 sends
        // `financials: []`). A sale of 0,00 EUR is paid normally.
        Payment::Unpaid if order.total_cents > 0 => Settlement {
            payments: Vec::new(),
            rounding_cents: 0,
        },
        Payment::Unpaid => {
            return Ok(Some(Err(CheckoutResult::refused(
                errors::UNPAID_NOTHING_DUE,
            ))));
        }
    };
    eft::attach_cards(&mut settlement, &terminal_cards);
    let unpaid = matches!(payment, Payment::Unpaid);

    // Gift vouchers: the vouchers this sale sells and redeems are
    // checked here, under the signing lock, and the codes of the new ones
    // are drawn; they are written with the signed sale (`signing::apply`).
    let voucher_plan = {
        let db = state.db.lock().map_err(|e| e.to_string())?;
        match gift_vouchers::plan_sale(&db, config, order_id, (!unpaid).then_some(&settlement)) {
            Ok(plan) => plan,
            Err(e) => return Ok(Some(Err(CheckoutResult::refused(e)))),
        }
    };

    // The number this sale takes; the counter advances only when the
    // signed sale is archived, so a refused sale leaves no gap.
    let label = if config.training_mode {
        EventLabel::T
    } else {
        EventLabel::N
    };
    let ticket_number = {
        let db = state.db.lock().map_err(|e| e.to_string())?;
        signing::peek(&db, guard, label)?
    };

    let mut sale_input = build_sale_input_split(
        config,
        &state.identity,
        &order,
        &entries,
        ticket_number,
        &booking_period_id,
        &settlement,
    );
    pos_fiscal::price_change::apply(&mut sale_input.transaction, &entries, &entry_changes);
    // The corrections of a PRICE_CHANGE pair (a till discount) say why.
    #[cfg(feature = "hubrise")]
    {
        let pair_entries = {
            let db = state.db.lock().map_err(|e| e.to_string())?;
            pos_db::queries::till_discounts::price_change_entry_ids(&db, order_id)
                .map_err(|e| e.to_string())?
        };
        pos_fiscal::price_change::mark_price_change_reason(
            &mut sale_input.transaction,
            &entries,
            &pair_entries,
        );
    }
    sale_input.common.ticket_medium = resolved.medium;
    if let Some(cost_center) = options.cost_center.clone().or(pickup).or(split) {
        sale_input.cost_center = Some(cost_center);
    }
    let request = SignRequest::new(
        SignMutation::Sale,
        &sale_input,
        Mode::from(config.training_mode),
    )
    .map_err(errors::internal)?;
    let request_json = serde_json::to_string(&sale_input).map_err(|e| e.to_string())?;

    // The ticket: each line, then its discounts (none at the till); one
    // row per payment, the cash rounding its own line (FAQ Q403).
    let operator = super::operator_name(state, &order.user_insz);
    let mut ticket = TicketDraft::new(
        config,
        pos_fiscal::price_change::ticket_lines(&lines, &line_changes),
        ticket_payments(&settlement),
        pos_core::money::eur(order.total_cents),
        &operator,
    );
    ticket.rounding =
        (settlement.rounding_cents != 0).then(|| pos_core::money::eur(settlement.rounding_cents));
    ticket.unpaid = unpaid;

    // The order's payment history (the reports total the signed events'
    // financials instead).
    let payments = settlement
        .payments
        .iter()
        .map(|p| {
            let (method, amount_cents) = match p.method {
                CheckoutPaymentMethod::Cash => ("cash", p.amount_cents + settlement.rounding_cents),
                // A meal-voucher card taken on the linked terminal is
                // history as a meal voucher, like the signed line.
                CheckoutPaymentMethod::Card if p.payment_type() == PaymentType::ChequeMeal => {
                    ("meal_voucher", p.amount_cents)
                }
                CheckoutPaymentMethod::Card => ("card", p.amount_cents),
                CheckoutPaymentMethod::MealVoucher => ("meal_voucher", p.amount_cents),
                // Not a cash, card or meal voucher payment: "other", as the
                // nightly statistics file counts it (STATS_SCHEMA.md v1).
                CheckoutPaymentMethod::GiftVoucher => ("other", p.amount_cents),
                // Paid to the platform or the webshop's provider.
                CheckoutPaymentMethod::App | CheckoutPaymentMethod::Online => {
                    ("other", p.amount_cents)
                }
            };
            StoredPayment {
                method: method.to_string(),
                amount_cents,
            }
        })
        .collect();

    let context = PendingContext::Sale {
        order_id,
        training: label == EventLabel::T,
        payments,
        cash: settlement.has_cash(),
        delivery: StoredDelivery::of(&resolved),
        ticket,
        // An online order's kitchen ticket is printed by its caller.
        bar_slip: (!options.online).then(|| BarSlip {
            operator_insz: order.user_insz.clone(),
            table_number: order.table_number,
        }),
        webshop_order_id,
        eft_payment_ids: terminal_cards.iter().map(|(id, _)| *id).collect(),
        gift_vouchers_issued: voucher_plan.issued,
        gift_voucher_redemptions: voucher_plan.redemptions,
    };
    let prepared = Prepared {
        op,
        request,
        label,
        first_ticket_no: ticket_number,
        events: vec![ArchiveSpec {
            order_id: Some(order_id),
            user_insz: order.user_insz.clone(),
            request_json,
            sent_entries: Some((order_id, basis.last_entry_id)),
        }],
        order_id: Some(order_id),
        user_insz: order.user_insz.clone(),
        context: context.clone(),
    };
    match signing::sign_if_unchanged(state, guard, config, prepared, Some(basis)).await {
        Ok(committed) => Ok(Some(Ok((context, committed)))),
        Err(failure) if failure.order_changed => Ok(None),
        // No FDM, no sale: the POS blocks (SCE 2.0). There is no
        // offline mode, in any build.
        Err(failure) if failure.not_connected => Ok(Some(Err(CheckoutResult {
            success: false,
            ticket: None,
            error: Some("FDM not connected - cannot complete transaction".into()),
            fdm_connected: false,
            fiscal_event_id: None,
            delivery: None,
            kitchen_slip: None,
            gift_voucher_prints: Vec::new(),
            recovered: false,
        }))),
        Err(failure) => Ok(Some(Err(CheckoutResult {
            success: false,
            ticket: None,
            error: Some(failure.error),
            fdm_connected: true,
            fiscal_event_id: None,
            delivery: None,
            kitchen_slip: None,
            gift_voucher_prints: Vec::new(),
            recovered: false,
        }))),
    }
}

/// The payment rows of a sale's ticket: the name the printer
/// translates ("Cash", "Card", "Meal voucher") and the amount paid.
fn ticket_payments(settlement: &Settlement) -> Vec<TicketPayment> {
    settlement
        .payments
        .iter()
        .map(|p| TicketPayment {
            method: payment_line_identity(p.payment_type()).1.to_string(),
            amount: pos_core::money::eur(p.amount_cents),
            brand: p
                .terminal_card()
                .and_then(|t| t.brand.clone())
                .filter(|b| !b.trim().is_empty()),
        })
        .collect()
}

fn payment_error(e: PaymentError) -> &'static str {
    match e {
        PaymentError::Invalid => errors::PAYMENT_INVALID,
        PaymentError::ExceedsTotal => errors::PAYMENT_EXCEEDS_TOTAL,
        PaymentError::Incomplete => errors::PAYMENT_INCOMPLETE,
    }
}

/// How long a status answer is reused: two screens polling at once, or
/// a screen mounting again, cost the FDM one query, not several.
const STATUS_CACHE_TTL: std::time::Duration = std::time::Duration::from_secs(20);

/// How long after an unanswered status query the second one goes, and how
/// long that one may take: one lost packet is not a failed FDM.
const STATUS_SECOND_CHECK_AFTER: std::time::Duration = std::time::Duration::from_millis(500);
const STATUS_SECOND_CHECK_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(3);

/// Check FDM connection status.
pub async fn do_check_fdm_status(state: &AppState) -> Result<serde_json::Value, String> {
    let config = state.config.lock().map_err(|e| e.to_string())?.clone();
    let key = format!(
        "{}|{:?}|{:?}|{:?}|{:?}|{}",
        config.fdm_url,
        config.fdm_token_file,
        config.fdm_ca_file,
        config.fdm_client_cert_file,
        config.fdm_client_key_file,
        config.language
    );
    if let Ok(cache) = state.fdm_status_cache.lock()
        && let Some((cached_key, at, value)) = cache.as_ref()
        && *cached_key == key
        && at.elapsed() < STATUS_CACHE_TTL
    {
        return Ok(value.clone());
    }
    let value = query_fdm_status(state, &config).await?;
    // Only an answer is kept: "check again" after a failure must ask again.
    if super::fdm_monitor::classify(&value).answered
        && let Ok(mut cache) = state.fdm_status_cache.lock()
    {
        *cache = Some((key, std::time::Instant::now(), value.clone()));
    }
    Ok(value)
}

/// Whether the FDM answers now and has no blocking condition: the
/// answer is never taken from the cache, a card is charged on it.
pub(crate) async fn fdm_operational_now(state: &AppState) -> Result<bool, String> {
    let config = state.config.lock().map_err(|e| e.to_string())?.clone();
    let status = query_fdm_status(state, &config).await?;
    Ok(super::fdm_monitor::classify(&status).connected)
}

async fn query_fdm_status(
    state: &AppState,
    config: &pos_core::config::PosConfig,
) -> Result<serde_json::Value, String> {
    if network_devices::is_auto(Role::Fdm, &config.fdm_url) {
        // No address yet: nothing is sent to a machine that has this name.
        network_devices::note(state, Role::Fdm, &config.fdm_url, false);
        return Ok(serde_json::json!({
            "connected": false,
            "error": "no FDM chosen yet"
        }));
    }
    let fdm = state.fdm_client(config);

    // FDM messages come back localized to the operator's UI language
    // (Q100/Q110). The FDM only speaks FR/NL/DE/EN, so unsupported UI
    // languages (zh) fall back to FR - the fiscal reference language.
    let lang = match config.language.as_str() {
        "nl" => pos_fiscal::types::Language::Nl,
        "de" => pos_fiscal::types::Language::De,
        "en" => pos_fiscal::types::Language::En,
        _ => pos_fiscal::types::Language::Fr,
    };

    let mut answer = fdm.status_with_language(lang).await;
    if let Err(first) = &answer
        && first.is_unanswered()
    {
        tracing::warn!(error = %first.detail(), "FDM status query unanswered, asking once more");
        tokio::time::sleep(STATUS_SECOND_CHECK_AFTER).await;
        let second =
            tokio::time::timeout(STATUS_SECOND_CHECK_TIMEOUT, fdm.status_with_language(lang));
        if let Ok(second) = second.await {
            answer = second;
        }
    }
    match &answer {
        Ok(status) => network_devices::note_fdm(
            state,
            &config.fdm_url,
            config.fdm_id.as_deref(),
            &status.device.fdm_id,
        ),
        Err(e) => {
            tracing::warn!(error = %e.detail(), "FDM status check failed");
            // Another machine at its address refuses the certificate check.
            if e.is_unanswered() || matches!(e, FdmError::CertificateRefused(_)) {
                network_devices::note(state, Role::Fdm, &config.fdm_url, false);
            }
        }
    }
    match answer {
        Ok(status) => serde_json::to_value(status).map_err(|e| e.to_string()),
        Err(e) => Ok(serde_json::json!({
            "connected": false,
            "error": e.to_string()
        })),
    }
}
