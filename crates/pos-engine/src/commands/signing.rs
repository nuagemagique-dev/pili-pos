//! Every fiscal event is signed under one lock, from the choice of its
//! ticket number to its archive, so two events never share a number and
//! a Z never misses an event signed while it was made.
//!
//! A sign request is stored, byte for byte, before it is sent
//! (`pending_signs`, migration 10). When the FDM's answer is lost
//! (timeout, cut connection, unreadable answer) the request stays open:
//! before anything else is signed it is sent again unchanged, and the
//! FDM, which may have signed it, returns its first answer (POS
//! description v2.2, duplicate requests). The event is then archived
//! with the effects stored with it, so nothing signed is ever lost and
//! no number is used twice. Until the answer comes, nothing is signed.

use pos_fiscal::types::Mode;
use std::collections::{HashMap, HashSet};
use std::time::Duration;

use pos_core::config::PosConfig;
use pos_db::queries::pending_signs::{self, NewPendingSign, PendingSign, Unsigned};
use pos_fiscal::archive::{self, ArchiveParams};
use pos_fiscal::counter::FiscalCounter;
use pos_fiscal::fdm_client::{FdmError, SignOutcome, SignRequest};
use pos_fiscal::response::SignResult;
use pos_fiscal::ticket::{FiscalTicket, OriginalControlData, TicketDraft};
use pos_fiscal::types::{EventLabel, TicketMedium};
use pos_print::report::{ReportPrintData, UserReportPrintData};
use serde::{Deserialize, Serialize};

use crate::commands::bar_slip::{self, SlipOutcome};
use crate::commands::delivery::{self, DeliveryOutcome, PaperOutcome, ResolvedDelivery};
use crate::commands::errors;
use crate::commands::gift_vouchers::{self, GiftVoucherPrint, IssuedVoucher, Redemption};
use crate::commands::report;
use crate::state::AppState;

/// How long a command waits for another event to be signed.
pub const LOCK_WAIT: Duration = Duration::from_secs(30);

/// How long after a late answer was archived the same operation still
/// counts as the retry of it ([`claim_late`]).
const RETRY_WINDOW: Duration = Duration::from_mins(10);

impl SigningLock {
    fn take_in_hand(&self, pending_id: i64) {
        if let Ok(mut ids) = self.in_hand.lock() {
            ids.insert(pending_id);
        }
    }

    fn is_in_hand(&self, pending_id: i64) -> bool {
        self.in_hand
            .lock()
            .is_ok_and(|ids| ids.contains(&pending_id))
    }

    fn release(&self, pending_id: i64) {
        if let Ok(mut ids) = self.in_hand.lock() {
            ids.remove(&pending_id);
        }
    }
}

/// The one lock every signature holds, and what became of late answers.
#[derive(Default)]
pub struct SigningLock {
    lock: tokio::sync::Mutex<()>,
    late: LateFollowUps,
    /// The requests this process archived for an operator who waits: they
    /// answer to no one else while it runs ([`claim_late`]).
    in_hand: std::sync::Mutex<HashSet<i64>>,
}

impl std::fmt::Debug for SigningLock {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SigningLock")
            .field("lock", &self.lock)
            .finish_non_exhaustive()
    }
}

/// Proof the signing lock is held: needed to number or sign an event.
#[derive(Debug)]
pub struct SignGuard<'a>(
    #[expect(
        dead_code,
        reason = "held for its Drop: the lock is released with the proof"
    )]
    tokio::sync::MutexGuard<'a, ()>,
);

/// Wait for the signing lock, at most [`LOCK_WAIT`].
pub async fn acquire(state: &AppState) -> Result<SignGuard<'_>, String> {
    tokio::time::timeout(LOCK_WAIT, state.signing.lock.lock())
        .await
        .map(SignGuard)
        .map_err(|_| errors::SIGNING_BUSY.to_string())
}

/// The signing lock if it is free now.
pub fn try_acquire(state: &AppState) -> Option<SignGuard<'_>> {
    state.signing.lock.try_lock().ok().map(SignGuard)
}

/// The ticket number the next event of `label` takes.
pub(crate) fn peek(
    db: &rusqlite::Connection,
    _guard: &SignGuard<'_>,
    label: EventLabel,
) -> Result<i64, String> {
    FiscalCounter::peek_next(db, label).map_err(errors::internal)
}

// ── Operations ─────────────────────────────────────────────────

/// What a command signs, to recognise its retry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Sale,
    Refund,
    TableOrder,
    PreBill,
    TableTransfer,
    PaymentCorrection,
    Discount,
    BillSplit,
    WebshopOrder,
    ReportX,
    ReportUserX,
    ReportZ,
    Copy,
    WorkIn,
    WorkOut,
    Money,
    Drawer,
    Invoice,
}

impl Kind {
    const ALL: [Kind; 18] = [
        Kind::Sale,
        Kind::Refund,
        Kind::TableOrder,
        Kind::PreBill,
        Kind::TableTransfer,
        Kind::PaymentCorrection,
        Kind::Discount,
        Kind::BillSplit,
        Kind::WebshopOrder,
        Kind::ReportX,
        Kind::ReportUserX,
        Kind::ReportZ,
        Kind::Copy,
        Kind::WorkIn,
        Kind::WorkOut,
        Kind::Money,
        Kind::Drawer,
        Kind::Invoice,
    ];

    pub(crate) fn name(self) -> &'static str {
        match self {
            Kind::Sale => "sale",
            Kind::Refund => "refund",
            Kind::TableOrder => "table_order",
            Kind::PreBill => "pre_bill",
            Kind::TableTransfer => "table_transfer",
            Kind::PaymentCorrection => "payment_correction",
            Kind::Discount => "discount",
            Kind::BillSplit => "bill_split",
            Kind::WebshopOrder => "webshop_order",
            Kind::ReportX => "report_x",
            Kind::ReportUserX => "report_user_x",
            Kind::ReportZ => "report_z",
            Kind::Copy => "copy",
            Kind::WorkIn => "work_in",
            Kind::WorkOut => "work_out",
            Kind::Money => "money",
            Kind::Drawer => "drawer",
            Kind::Invoice => "invoice",
        }
    }

    fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.name() == name)
    }
}

/// One operation: its kind and what it is about (an order, the sale a
/// refund reverses, the arguments of a cash movement...).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Op {
    pub kind: Kind,
    pub subject: String,
}

impl Op {
    pub(crate) fn new(kind: Kind, subject: impl ToString) -> Self {
        Self {
            kind,
            subject: subject.to_string(),
        }
    }
}

// ── What is stored with a request ─────────────────────────────

/// One event to archive once signed.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct ArchiveSpec {
    pub order_id: Option<i64>,
    pub user_insz: String,
    /// The request as archived (`fiscal_events.event_data_json`).
    pub request_json: String,
    /// `(order_id, last_entry_id)`: the order entries it transmits.
    pub sent_entries: Option<(i64, i64)>,
}

/// The ticket's medium and address.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct StoredDelivery {
    pub medium: TicketMedium,
    pub email: Option<String>,
}

impl StoredDelivery {
    pub(crate) fn of(resolved: &ResolvedDelivery) -> Self {
        Self {
            medium: resolved.medium,
            email: resolved.email.clone(),
        }
    }

    pub(crate) fn resolved(&self) -> ResolvedDelivery {
        ResolvedDelivery {
            medium: self.medium,
            email: self.email.clone(),
        }
    }
}

/// A payment row of a sale (`payments` table).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct StoredPayment {
    pub method: String,
    pub amount_cents: i64,
}

/// The bar / kitchen slip of the entries an event registers.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct BarSlip {
    pub operator_insz: String,
    pub table_number: Option<i32>,
}

/// The copy's ticket: the original rebuilt from its archive, or, when
/// it cannot be read, the copy's own data.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) enum CopyTicket {
    Original(Box<FiscalTicket>),
    Draft(Box<TicketDraft>),
    /// The copy of an invoice: the invoice print, the copy's own control data added when the
    /// copy is signed.
    Invoice(Box<pos_print::invoice::InvoicePrint>),
    /// The copy of a report: what the report printed.
    Report(Box<ReportPrintData>),
    UserReport(Box<UserReportPrintData>),
}

/// What an event does besides its archive, stored with its request so
/// the same happens whenever the answer comes.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub(crate) enum PendingContext {
    Sale {
        order_id: i64,
        /// No payment row (training).
        training: bool,
        payments: Vec<StoredPayment>,
        cash: bool,
        delivery: StoredDelivery,
        ticket: TicketDraft,
        bar_slip: Option<BarSlip>,
        webshop_order_id: Option<i64>,
        /// The card payments the linked terminal took that this sale
        /// settles (`eft_payments.id`): marked used with the sale, in
        /// its archive transaction, also when the answer comes late.
        /// Absent in requests stored before the terminal existed.
        #[serde(default)]
        eft_payment_ids: Vec<i64>,
        /// The gift vouchers this sale sells (codes drawn at prepare) and
        /// redeems: written in its archive transaction, also when the
        /// answer comes late, so a late answer creates the same codes.
        #[serde(default)]
        gift_vouchers_issued: Vec<IssuedVoucher>,
        #[serde(default)]
        gift_voucher_redemptions: Vec<Redemption>,
    },
    Refund {
        refund_order_id: i64,
        training: bool,
        method: String,
        total_cents: i64,
        open_drawer: bool,
        delivery: StoredDelivery,
        ticket: TicketDraft,
        webshop_order_id: Option<i64>,
        /// The gift vouchers the refunded sale sold, cancelled with this
        /// refund (`vouchers_to_cancel`).
        #[serde(default)]
        gift_vouchers_cancelled: Vec<i64>,
    },
    TableOrder {
        bar_slip: BarSlip,
    },
    PreBill {
        order_id: i64,
        ticket: TicketDraft,
    },
    /// An open order moved to another table (`signCostCenterChange`).
    TableTransfer {
        order_id: i64,
        from_table: i32,
        to_table: i32,
        operator_insz: String,
    },
    /// The payment method of sale `corrected_event_id` (its archive
    /// id) corrected (`signPaymentCorrection`). No local table changes:
    /// the reports read the archive; the context only names the sale.
    PaymentCorrection {
        corrected_event_id: i64,
    },
    WebshopOrder {
        order_id: i64,
    },
    ReportX {
        print: Box<ReportPrintData>,
    },
    ReportUserX {
        print: Box<UserReportPrintData>,
    },
    ReportZ {
        period_id: String,
        booking_date: String,
        report_no: i64,
        training: bool,
        print: Box<ReportPrintData>,
        user_print: Box<UserReportPrintData>,
    },
    Copy {
        delivery: StoredDelivery,
        ticket: Option<CopyTicket>,
    },
    Work {
        insz: String,
        is_in: bool,
        /// INSZ of who registered it when not the employee (a manager).
        /// Absent in contexts stored before migration 28.
        #[serde(default)]
        by: Option<String>,
    },
    Money,
    /// A cash movement that also opens the drawer (`open_drawer`): the
    /// same F event as `Money`, followed up by one kick of the drawer.
    MoneyDrawer,
    Drawer,
    Invoice {
        invoice_no: String,
        invoice_seq: i64,
        sale_event_ids: Vec<i64>,
        customer_id: i64,
        customer_json: String,
        issue_date: String,
        total_cents: i64,
        vat_json: String,
        print: Box<pos_print::invoice::InvoicePrint>,
        peppol: Option<crate::commands::invoice::PendingPeppol>,
    },
}

impl PendingContext {
    /// Whether the event opens the drawer once signed.
    fn opens_drawer(&self) -> bool {
        match self {
            PendingContext::Sale { cash, .. } => *cash,
            PendingContext::Refund { open_drawer, .. } => *open_drawer,
            PendingContext::Drawer | PendingContext::MoneyDrawer => true,
            _ => false,
        }
    }

    /// Whether [`follow_up`] has anything to do, and so whether the till can
    /// die between the archive of the event and its operator's screen.
    fn has_follow_up(&self) -> bool {
        !matches!(
            self,
            PendingContext::Work { .. }
                | PendingContext::PaymentCorrection { .. }
                | PendingContext::WebshopOrder { .. }
        )
    }

    /// The context once resolved: a customer's address is not kept.
    fn resolved(&self) -> Self {
        let mut context = self.clone();
        match &mut context {
            PendingContext::Sale { delivery, .. }
            | PendingContext::Refund { delivery, .. }
            | PendingContext::Copy { delivery, .. } => delivery.email = None,
            _ => {}
        }
        context
    }
}

/// A signed and archived event.
pub(crate) struct Committed {
    pub event_ids: Vec<i64>,
    pub results: Vec<SignResult>,
    pub ticket: Option<FiscalTicket>,
    pub delivery_id: Option<i64>,
    /// Its request, while nobody was told of the event yet
    /// (`late_sign_answers`): [`follow_up`] settles it.
    unshown: Option<Unshown>,
}

#[derive(Clone, Copy)]
struct Unshown {
    pending_id: i64,
    waiting: Waiting,
}

impl Committed {
    pub(crate) fn event_id(&self) -> i64 {
        self.event_ids[0]
    }

    pub(crate) fn result(&self) -> &SignResult {
        &self.results[0]
    }
}

/// What a command prepared to sign.
pub(crate) struct Prepared {
    pub op: Op,
    pub request: SignRequest,
    pub label: EventLabel,
    pub first_ticket_no: i64,
    pub events: Vec<ArchiveSpec>,
    pub order_id: Option<i64>,
    pub user_insz: String,
    pub context: PendingContext,
}

/// A signature that did not happen.
#[derive(Debug, Clone)]
pub(crate) struct SignFailure {
    pub error: String,
    /// The FDM could not be reached at all.
    pub not_connected: bool,
    /// The order changed after it was read ([`OrderBasis`]): nothing was
    /// stored or sent, and the command reads it again.
    pub order_changed: bool,
}

/// How often a command reads an order that keeps changing before it answers
/// `signing_busy`.
pub(crate) const ORDER_READS: usize = 5;

/// What an event was built from. Lines are added without the signing lock (a
/// tap on the till's screen), and until the request is stored nothing refuses
/// them: a line added in between would be marked sent by an event that does
/// not carry it, and never be billed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct OrderBasis {
    pub order_id: i64,
    pub last_entry_id: i64,
    total_cents: i64,
}

impl OrderBasis {
    /// Read with the order's lines, under one lock of the database.
    pub(crate) fn of(
        db: &rusqlite::Connection,
        order: &pos_core::order::Order,
    ) -> Result<Self, String> {
        Ok(Self {
            order_id: order.id,
            last_entry_id: pos_db::queries::orders::last_entry_id(db, order.id)
                .map_err(errors::internal)?,
            total_cents: order.total_cents,
        })
    }

    fn still_holds(&self, db: &rusqlite::Connection) -> Result<bool, String> {
        let order =
            pos_db::queries::orders::get_order(db, self.order_id).map_err(errors::internal)?;
        Ok(order.status == pos_core::order::OrderStatus::Open && Self::of(db, &order)? == *self)
    }
}

impl SignFailure {
    pub(crate) fn order_changed() -> Self {
        Self {
            error: errors::SIGNING_BUSY.into(),
            not_connected: false,
            order_changed: true,
        }
    }
}

impl From<String> for SignFailure {
    fn from(error: String) -> Self {
        Self {
            error,
            not_connected: false,
            order_changed: false,
        }
    }
}

/// `fdm`: what the FDM said (its error code, or `FDM_RESPONSE_MISMATCH`),
/// when it answered: the screens show its message first, then the
/// instruction that the same request is sent again.
pub(crate) fn answer_pending(
    label: &str,
    ticket_no: i64,
    fdm: Option<&str>,
    cause: &dyn std::fmt::Display,
) -> String {
    let mut values: Vec<(&str, &dyn std::fmt::Display)> =
        vec![("label", &label), ("ticket", &ticket_no)];
    if let Some(code) = &fdm {
        values.push(("fdm", code));
    }
    values.push(("cause", cause));
    format!(
        "FDM error: {}",
        errors::coded(errors::FDM_ANSWER_PENDING, &values)
    )
}

// ── Signing ────────────────────────────────────────────────────

/// Store `prepared`'s request, send it, and archive the event with its
/// effects. A request the FDM may have signed stays open, to be sent
/// again before anything else.
pub(crate) async fn sign(
    state: &AppState,
    guard: &SignGuard<'_>,
    config: &PosConfig,
    prepared: Prepared,
) -> Result<Committed, SignFailure> {
    sign_if_unchanged(state, guard, config, prepared, None).await
}

/// [`sign`], unless the order is no longer what `basis` read: checked in the
/// transaction that stores the request, from which on its lines are fixed.
pub(crate) async fn sign_if_unchanged(
    state: &AppState,
    guard: &SignGuard<'_>,
    config: &PosConfig,
    prepared: Prepared,
    basis: Option<OrderBasis>,
) -> Result<Committed, SignFailure> {
    let label = format!("{:?}", prepared.label);
    let archive_json = serde_json::to_string(&prepared.events).map_err(errors::internal)?;
    let context_json = serde_json::to_string(&prepared.context).map_err(errors::internal)?;
    let pending_id = {
        let db = state.db.lock().map_err(errors::internal)?;
        let tx = db.unchecked_transaction().map_err(errors::internal)?;
        if let Some(basis) = basis
            && !basis.still_holds(&tx)?
        {
            tracing::info!(order_id = basis.order_id, "order changed before its event");
            return Err(SignFailure::order_changed());
        }
        let id = pending_signs::insert_open(
            &tx,
            &NewPendingSign {
                event_label: &label,
                first_ticket_no: prepared.first_ticket_no,
                ticket_count: i64::try_from(prepared.events.len()).map_err(errors::internal)?,
                mutation: prepared.request.mutation().name(),
                is_training: prepared.request.is_training(),
                request_body: prepared.request.body(),
                archive_json: &archive_json,
                kind: prepared.op.kind.name(),
                subject: &prepared.op.subject,
                order_id: prepared.order_id,
                context_json: &context_json,
                user_insz: &prepared.user_insz,
            },
        )
        .map_err(errors::internal)?;
        tx.commit().map_err(errors::internal)?;
        id
    };

    let sent = state.fdm_client(config).send(&prepared.request).await;
    match sent {
        Ok(results) => {
            super::fdm_monitor::note_signed(state);
            commit(
                state,
                guard,
                config,
                pending_id,
                prepared.label,
                prepared.first_ticket_no,
                &prepared.events,
                &prepared.context,
                results,
                Waiting::Yes,
            )
            .inspect_err(|e| answered_not_archived(state, pending_id, e))
            .map_err(SignFailure::from)
        }
        Err(e) => Err(failed(
            state,
            pending_id,
            &label,
            prepared.first_ticket_no,
            &e,
        )),
    }
}

/// Record a failed send and say what the operator sees.
fn failed(
    state: &AppState,
    pending_id: i64,
    label: &str,
    ticket_no: i64,
    e: &FdmError,
) -> SignFailure {
    let detail = e.to_string();
    let recorded = state.db.lock().map_err(errors::internal).and_then(|db| {
        match sign_outcome(e) {
            SignOutcome::NotSent => {
                pending_signs::mark_unsigned(&db, pending_id, Unsigned::NotSent, &detail)
            }
            SignOutcome::Refused => {
                pending_signs::mark_unsigned(&db, pending_id, Unsigned::Refused, &detail)
            }
            SignOutcome::Unknown => record_unknown(&db, pending_id, e),
        }
        .map_err(errors::internal)
    });
    if let Err(e) = recorded {
        return e.into();
    }
    match sign_outcome(e) {
        SignOutcome::Unknown => {
            tracing::error!(detail = %e.detail(), label, ticket_no, "FDM answer lost: request kept to send again");
            answer_pending(label, ticket_no, e.fdm_code().as_deref(), &detail).into()
        }
        _ => SignFailure {
            error: format!("FDM error: {e}"),
            not_connected: matches!(e, FdmError::NotConnected),
            order_changed: false,
        },
    }
}

/// The code module2 gives every field it rejects, and the key conflict.
const INVALID_REQUEST: &str = "INVALID_REQUEST";

// Whether a refusal's text says the FDM already processed an event
// under this request's key (something was signed under it): module2's
// "same key fields ... already processed", either half. The predicate
// is pos-fiscal's, so the engine and `FdmError::outcome` read a
// conflict the same way.
use pos_fiscal::fdm_client::is_key_conflict;

/// What a failed send says about the event, as the engine acts on it:
/// [`FdmError::outcome`], except that a key conflict is always
/// [`SignOutcome::Unknown`] whatever its code, so its number is never
/// freed (an event exists under that key; only the same request, sent
/// again, tells which).
fn sign_outcome(e: &FdmError) -> SignOutcome {
    match e {
        FdmError::Refused { message, .. } if is_key_conflict(message) => SignOutcome::Unknown,
        _ => e.outcome(),
    }
}

/// The codes of a well-formed refusal (`errors[]`, each with a code)
/// that does not tell whether the event was signed, sorted and comma
/// separated: what [`do_close_refused_sign_request`] may overrule once
/// the FDM gave it often enough. `None` for every other failure: a lost
/// or unreadable answer, a response that does not match its request, a
/// partly signed pair (no codes), a key conflict (module2 answers an
/// event whose key it already signed with other values "same key fields
/// ... already processed": something was signed under that key), a refusal
/// of this sending only (the token, the address) and any
/// refusal carrying `INVALID_REQUEST`, the code module2 gives that
/// conflict, so a reworded conflict text can never make it closable.
fn refusal_codes(e: &FdmError) -> Option<String> {
    let FdmError::Refused { codes, message } = e else {
        return None;
    };
    if codes.is_empty()
        || e.refuses_only_this_sending()
        || codes.iter().any(|c| c.trim().is_empty())
        || codes
            .iter()
            .any(|c| c.trim().eq_ignore_ascii_case(INVALID_REQUEST))
        || is_key_conflict(message)
    {
        return None;
    }
    let mut codes = codes.clone();
    codes.sort();
    codes.dedup();
    Some(codes.join(","))
}

/// Record an answer that leaves the outcome unknown on the open request.
fn record_unknown(
    db: &rusqlite::Connection,
    pending_id: i64,
    e: &FdmError,
) -> rusqlite::Result<()> {
    let detail = e.to_string();
    match refusal_codes(e) {
        Some(codes) => pending_signs::record_refusal(db, pending_id, &codes, &detail),
        None => pending_signs::record_attempt(db, pending_id, Some(&detail)),
    }
}

/// The FDM answered with signatures that could not be archived: the
/// request stays open (it was signed) and can never be closed as refused.
fn answered_not_archived(state: &AppState, pending_id: i64, error: &str) {
    let detail = format!("signed answer not archived: {error}");
    match state.db.lock() {
        Ok(db) => {
            if let Err(e) = pending_signs::record_attempt(&db, pending_id, Some(&detail)) {
                tracing::error!(%e, pending_id, "signed answer not recorded");
            }
        }
        Err(e) => tracing::error!(%e, pending_id, "signed answer not recorded"),
    }
    tracing::error!(%detail, pending_id, "FDM signed the request; archive failed, kept open");
}

/// Whether whoever asked for an event is there when it is archived.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Waiting {
    Yes,
    /// They were told to try again: their retry must find it
    /// ([`claim_late`]).
    Gone,
}

/// Advance the counter, archive each signed event, apply its effects
/// and close the request, in one transaction.
#[expect(
    clippy::too_many_arguments,
    reason = "each argument is a distinct input of one fiscal step; a parameter struct would only rename them"
)]
fn commit(
    state: &AppState,
    _guard: &SignGuard<'_>,
    config: &PosConfig,
    pending_id: i64,
    label: EventLabel,
    first_ticket_no: i64,
    events: &[ArchiveSpec],
    context: &PendingContext,
    results: Vec<SignResult>,
    waiting: Waiting,
) -> Result<Committed, String> {
    if results.len() != events.len() {
        return Err(errors::internal(format!(
            "{} result(s) for {} event(s)",
            results.len(),
            events.len()
        )));
    }
    let db = state.db.lock().map_err(errors::internal)?;
    let tx = db.unchecked_transaction().map_err(errors::internal)?;
    for spec in events {
        open_booking_period(&tx, &spec.request_json)?;
    }
    let mut event_ids = Vec::with_capacity(events.len());
    for (i, (spec, result)) in events.iter().zip(&results).enumerate() {
        let ticket_no = first_ticket_no + i64::try_from(i).map_err(errors::internal)?;
        let committed = FiscalCounter::next(&tx, label).map_err(errors::internal)?;
        if committed != ticket_no {
            return Err(errors::concurrent(format_args!(
                "{label:?}: numbered {ticket_no}, counter at {committed}"
            )));
        }
        let id = archive::archive_event(
            &tx,
            ArchiveParams {
                event_type: label,
                sequence_number: ticket_no,
                order_id: spec.order_id,
                pos_id: &config.pos_id,
                terminal_id: &config.terminal_id,
                user_insz: &spec.user_insz,
                request_json: &spec.request_json,
                sign_result: Some(result),
            },
        )
        .map_err(archive_error)?;
        if let Some((order_id, last_entry_id)) = spec.sent_entries {
            pos_db::queries::orders::mark_order_entries_sent(&tx, order_id, last_entry_id, id)
                .map_err(errors::internal)?;
        }
        event_ids.push(id);
    }
    let (ticket, delivery_id) = apply(
        &tx,
        &state.identity,
        label,
        events,
        context,
        &event_ids,
        &results,
    )?;
    let resolved = serde_json::to_string(&context.resolved()).map_err(errors::internal)?;
    pending_signs::mark_signed(&tx, pending_id, event_ids[0], &resolved)
        .map_err(errors::internal)?;
    let unshown = (waiting == Waiting::Gone || context.has_follow_up()).then_some(Unshown {
        pending_id,
        waiting,
    });
    if unshown.is_some() {
        pending_signs::remember_late(&tx, pending_id).map_err(errors::internal)?;
    }
    tx.commit().map_err(errors::internal)?;
    if unshown.is_some() && waiting == Waiting::Yes {
        state.signing.take_in_hand(pending_id);
    }
    Ok(Committed {
        event_ids,
        results,
        ticket,
        delivery_id,
        unshown,
    })
}

/// The booking period of an event being archived is opened here, in
/// the event's own transaction, when it is the first of its period
/// (P18): reading the period never creates it.
fn open_booking_period(tx: &rusqlite::Connection, request_json: &str) -> Result<(), String> {
    let request: serde_json::Value =
        serde_json::from_str(request_json).map_err(errors::internal)?;
    let (Some(id), Some(date)) = (
        request
            .get("bookingPeriodId")
            .and_then(serde_json::Value::as_str),
        request
            .get("bookingDate")
            .and_then(serde_json::Value::as_str),
    ) else {
        return Err(errors::internal(
            "archived event without its booking period",
        ));
    };
    pos_db::queries::booking::open_for_event(tx, id, date)
        .map(|_| ())
        .map_err(errors::internal)
}

fn archive_error(e: rusqlite::Error) -> String {
    if e.to_string().contains("booking period is closed") {
        errors::PERIOD_CLOSED.to_string()
    } else {
        errors::internal(e)
    }
}

/// The effects of the event, in its archive transaction: the ticket
/// built and its email queued, the order closed, the payments recorded.
#[expect(
    clippy::too_many_lines,
    reason = "one transaction applying a signed answer to every table it touches"
)]
fn apply(
    tx: &rusqlite::Connection,
    identity: &pos_fiscal::identity::SoftwareIdentity,
    label: EventLabel,
    events: &[ArchiveSpec],
    context: &PendingContext,
    event_ids: &[i64],
    results: &[SignResult],
) -> Result<(Option<FiscalTicket>, Option<i64>), String> {
    let close_order = |order_id: i64| {
        tx.execute(
            "UPDATE orders SET status = 'closed', closed_at = datetime('now') WHERE id = ?1",
            rusqlite::params![order_id],
        )
        .map_err(errors::internal)
    };
    let pay = |order_id: i64, method: &str, amount: i64| {
        tx.execute(
            "INSERT INTO payments (order_id, method, amount_cents) VALUES (?1, ?2, ?3)",
            rusqlite::params![order_id, method, amount],
        )
        .map_err(errors::internal)
    };
    match context {
        PendingContext::Sale {
            order_id,
            training,
            payments,
            delivery,
            eft_payment_ids,
            gift_vouchers_issued,
            gift_voucher_redemptions,
            ..
        } => {
            close_order(*order_id)?;
            // One person's bill: its units leave the table with the sale.
            pos_db::queries::bill_splits::settle(tx, *order_id).map_err(errors::internal)?;
            crate::commands::eft::mark_used(tx, eft_payment_ids, event_ids[0])?;
            gift_vouchers::apply_sale(
                tx,
                *order_id,
                event_ids[0],
                Mode::from(*training),
                gift_vouchers_issued,
                gift_voucher_redemptions,
            )?;
            // Training moves no real money: no payment row.
            if !training {
                for p in payments {
                    pay(*order_id, &p.method, p.amount_cents)?;
                }
            }
            let ticket = ticket_of(context, &results[0], identity);
            let delivery_id =
                delivery::enqueue_in_tx(tx, event_ids[0], &delivery.resolved(), ticket.as_ref())?;
            Ok((ticket, delivery_id))
        }
        PendingContext::Refund {
            refund_order_id,
            training,
            method,
            total_cents,
            delivery,
            gift_vouchers_cancelled,
            ..
        } => {
            // Closed even if it was voided while its answer was awaited.
            close_order(*refund_order_id)?;
            gift_vouchers::apply_refund(
                tx,
                *refund_order_id,
                event_ids[0],
                gift_vouchers_cancelled,
            )?;
            if !training {
                pay(*refund_order_id, method, *total_cents)?;
            }
            let ticket = ticket_of(context, &results[0], identity);
            let delivery_id =
                delivery::enqueue_in_tx(tx, event_ids[0], &delivery.resolved(), ticket.as_ref())?;
            Ok((ticket, delivery_id))
        }
        PendingContext::PreBill { order_id, .. } => {
            pos_db::queries::orders::mark_pre_bill_printed(tx, *order_id)
                .map_err(errors::internal)?;
            Ok((None, None))
        }
        PendingContext::TableTransfer {
            order_id, to_table, ..
        } => {
            // The signed move is the fiscal truth, but the local state
            // must never hold two open orders on one table. An answer that
            // arrives late can find the target taken meanwhile: an open
            // order there with a line, a signed event or a payment. Then
            // the order stays on its source table (V1F-D60) and the caller
            // reports `table_transfer_not_moved`. Same query as the check
            // before signing (V1F-D68).
            if pos_db::queries::orders::table_taken(tx, *to_table, *order_id)
                .map_err(errors::internal)?
            {
                return Ok((None, None));
            }
            // A ghost order (opened and left empty) on the target does
            // not block the move; it is voided with it.
            pos_db::queries::orders::void_empty_on_table(tx, *to_table, *order_id)
                .map_err(errors::internal)?;
            tx.execute(
                "UPDATE orders SET table_number = ?1 WHERE id = ?2 AND status = 'open'",
                rusqlite::params![to_table, order_id],
            )
            .map_err(errors::internal)?;
            Ok((None, None))
        }
        PendingContext::ReportZ {
            period_id,
            booking_date,
            report_no,
            training,
            ..
        } => {
            // A training Z neither takes a Z number nor closes the period.
            if !training {
                pos_db::queries::reports::save_z_report(
                    tx,
                    booking_date,
                    *report_no,
                    &events[0].request_json,
                    Some(event_ids[0]),
                )
                .map_err(errors::internal)?;
                pos_db::queries::booking::close_period(tx, period_id, event_ids[0])
                    .map_err(errors::internal)?;
            }
            Ok((None, None))
        }
        PendingContext::Copy { delivery, .. } => {
            let ticket = ticket_of(context, &results[0], identity);
            let delivery_id =
                delivery::enqueue_in_tx(tx, event_ids[0], &delivery.resolved(), ticket.as_ref())?;
            Ok((ticket, delivery_id))
        }
        PendingContext::Work { insz, is_in, by } => {
            // The local index reflects real presence only: a training
            // (T) event registers none. The screen lock keeps a shift
            // open; only a signed clock-out ends it.
            if label != EventLabel::T {
                if *is_in {
                    pos_db::queries::shifts::open_shift(tx, insz, by.as_deref())
                } else {
                    pos_db::queries::shifts::close_shift(tx, insz, by.as_deref())
                }
                .map_err(errors::internal)?;
            }
            Ok((None, None))
        }
        PendingContext::TableOrder { .. }
        | PendingContext::WebshopOrder { .. }
        | PendingContext::ReportX { .. }
        | PendingContext::ReportUserX { .. }
        | PendingContext::Money
        | PendingContext::MoneyDrawer
        | PendingContext::Drawer
        | PendingContext::PaymentCorrection { .. } => Ok((None, None)),
        PendingContext::Invoice { .. } => {
            crate::commands::invoice::record_in_tx(
                tx,
                event_ids[0],
                &events[0].user_insz,
                context,
            )?;
            Ok((None, None))
        }
    }
}

// ── After the archive ──────────────────────────────────────────

/// What the follow-up of an event did.
#[derive(Default)]
pub(crate) struct FollowUp {
    pub delivery: Option<DeliveryOutcome>,
    pub slip: Option<SlipOutcome>,
    /// What the printer made of an invoice, a report or a copy of one
    /// (`None` for other events).
    pub paper: Option<PaperOutcome>,
    /// The voucher and balance slips of a sale that sold or redeemed
    /// gift vouchers.
    pub vouchers: Vec<GiftVoucherPrint>,
}

/// Whether the cash drawer opens when an event is followed up.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Drawer {
    Kick,
    Leave,
}

/// Print and send what an archived event gives: its ticket, its bar
/// slip, its report. The drawer opens only for `with_drawer`: the
/// operator is there to take or give the money.
#[expect(
    clippy::too_many_lines,
    reason = "the recovery of an unfinished signature, one decision tree clearer unsplit"
)]
pub(crate) async fn follow_up(
    state: &AppState,
    config: &PosConfig,
    context: &PendingContext,
    committed: &Committed,
    drawer: Drawer,
) -> FollowUp {
    let with_drawer = drawer == Drawer::Kick;
    let mut done = FollowUp::default();
    let kick = |open: bool| async move {
        if open {
            kick_drawer(state, config).await;
        }
    };
    match context {
        PendingContext::Sale {
            cash,
            delivery,
            bar_slip,
            gift_vouchers_issued,
            gift_voucher_redemptions,
            ..
        } => {
            done.delivery = Some(
                delivery::deliver(
                    state,
                    config,
                    committed.event_id(),
                    &delivery.resolved(),
                    committed.delivery_id,
                    committed.ticket.as_ref(),
                )
                .await,
            );
            kick(with_drawer && *cash).await;
            done.slip = Some(match bar_slip {
                Some(slip) => print_slip_of(state, config, slip, committed.event_id()).await,
                None => SlipOutcome::NothingToPrint,
            });
            done.vouchers = gift_vouchers::print_after_sale(
                state,
                config,
                committed.event_id(),
                gift_vouchers_issued,
                gift_voucher_redemptions,
            )
            .await;
        }
        PendingContext::Refund {
            open_drawer,
            delivery,
            ..
        } => {
            done.delivery = Some(
                delivery::deliver(
                    state,
                    config,
                    committed.event_id(),
                    &delivery.resolved(),
                    committed.delivery_id,
                    committed.ticket.as_ref(),
                )
                .await,
            );
            kick(with_drawer && *open_drawer).await;
        }
        PendingContext::Copy {
            ticket: Some(CopyTicket::Invoice(print)),
            ..
        } => {
            let mut print = (**print).clone();
            let control = crate::commands::invoice::control_of(committed.result());
            print.copy = Some(pos_print::invoice::InvoiceCopy {
                made_at: control.pos_date_time.clone(),
                control,
            });
            done.paper = Some(crate::commands::invoice::print_invoice(state, config, &print).await);
        }
        PendingContext::Copy {
            ticket: Some(CopyTicket::Report(print)),
            ..
        } => {
            let mut print = (**print).clone();
            print.copy = Some(report_copy(committed.result()));
            print.is_training |= committed.result().fdm_ref.event_label == EventLabel::T;
            done.paper = Some(report::print_report(state, config, &print).await);
        }
        PendingContext::Copy {
            ticket: Some(CopyTicket::UserReport(print)),
            ..
        } => {
            let mut print = (**print).clone();
            print.copy = Some(report_copy(committed.result()));
            print.is_training |= committed.result().fdm_ref.event_label == EventLabel::T;
            done.paper = Some(report::print_user_report(state, config, &print).await);
        }
        PendingContext::Copy { delivery, .. } => {
            done.delivery = Some(
                delivery::deliver(
                    state,
                    config,
                    committed.event_id(),
                    &delivery.resolved(),
                    committed.delivery_id,
                    committed.ticket.as_ref(),
                )
                .await,
            );
        }
        PendingContext::TableOrder { bar_slip } => {
            done.slip = Some(print_slip_of(state, config, bar_slip, committed.event_id()).await);
        }
        PendingContext::TableTransfer {
            order_id,
            from_table,
            to_table,
            operator_insz,
        } => {
            // No "moved" notice when a late commit kept the order put.
            let moved = state.db.lock().is_ok_and(|db| {
                db.query_row(
                    "SELECT table_number = ?2 FROM orders WHERE id = ?1",
                    rusqlite::params![order_id, to_table],
                    |r| r.get::<_, Option<bool>>(0),
                )
                .ok()
                .flatten()
                .unwrap_or(false)
            });
            if moved {
                done.slip = Some(
                    bar_slip::print_transfer_slip(
                        state,
                        config,
                        operator_insz,
                        *order_id,
                        *from_table,
                        *to_table,
                    )
                    .await,
                );
            }
        }
        PendingContext::PreBill { ticket, .. } => {
            if let Some(addr) = config.printer_address.as_deref() {
                let ticket = FiscalTicket::from_draft(ticket, committed.result(), &state.identity);
                let data = pos_print::receipt::format_receipt(&ticket, config.paper_for(addr));
                let _ = pos_print::transport::send_to_printer_with(
                    addr,
                    &data,
                    state.timers.printer_status_read,
                )
                .await;
            }
        }
        PendingContext::ReportX { print } => {
            let print = report::signed_report((**print).clone(), committed.result());
            done.paper = Some(report::print_report(state, config, &print).await);
        }
        PendingContext::ReportUserX { print } => {
            let print = report::signed_user_report((**print).clone(), committed.result());
            done.paper = Some(report::print_user_report(state, config, &print).await);
        }
        PendingContext::ReportZ {
            print,
            user_print,
            training,
            ..
        } => {
            // Best effort: a failed backup never undoes the Z. The copy
            // does not hold `state.db` (P17).
            if let Err(e) = report::backup_after_z(state, config).await {
                tracing::warn!(%e, "post-Z backup failed (non-fatal)");
            }
            let turnover = report::signed_report((**print).clone(), &committed.results[0]);
            let users = report::signed_user_report((**user_print).clone(), &committed.results[1]);
            done.paper = Some(
                report::print_report(state, config, &turnover)
                    .await
                    .and(report::print_user_report(state, config, &users).await),
            );
            // A real Z feeds the nightly export; a training Z takes no
            // number and exports nothing.
            if !training {
                crate::commands::export::wake_after_z(state);
            }
        }
        PendingContext::Drawer | PendingContext::MoneyDrawer => kick(with_drawer).await,
        #[cfg(feature = "hubrise")]
        PendingContext::WebshopOrder { .. } => {}
        #[cfg(not(feature = "hubrise"))]
        PendingContext::WebshopOrder { .. } => {}
        PendingContext::Work { .. }
        | PendingContext::Money
        | PendingContext::PaymentCorrection { .. } => {}
        PendingContext::Invoice { print, peppol, .. } => {
            let mut print = (**print).clone();
            print.control = Some(crate::commands::invoice::control_of(committed.result()));
            done.paper = Some(crate::commands::invoice::print_invoice(state, config, &print).await);
            if peppol.is_some() {
                state.peppol_wake.notify_one();
            }
        }
    }
    if let Some(unshown) = committed.unshown {
        followed_up(state, unshown);
    }
    done
}

/// What the copy signed as `result` adds to the report it copies.
fn report_copy(result: &SignResult) -> pos_print::report::ReportCopy {
    pos_print::report::ReportCopy {
        made_at: result.pos_date_time.clone(),
        control: OriginalControlData {
            fdm_ref: result.fdm_ref.clone(),
            short_signature: result.short_signature.clone(),
        },
    }
}

/// The event's follow-up is over: its operator, if there, sees it now. When
/// that cannot be written the event stays in hand, so this process never
/// takes the next operation for a retry of it.
fn followed_up(state: &AppState, unshown: Unshown) {
    let id = unshown.pending_id;
    let written = state.db.lock().map_err(errors::internal).and_then(|db| {
        pending_signs::late_followed_up(&db, id).map_err(errors::internal)?;
        if unshown.waiting == Waiting::Yes {
            pending_signs::claim_late(&db, id).map_err(errors::internal)?;
        }
        Ok(())
    });
    match written {
        Ok(()) => state.signing.release(id),
        Err(e) => tracing::error!(%e, pending_id = id, "end of a follow-up not recorded"),
    }
}

/// Open the cash drawer, best effort: the event is already signed.
async fn kick_drawer(state: &AppState, config: &PosConfig) {
    if let Some(addr) = config.printer_address.as_deref() {
        let _ = pos_print::transport::send_to_printer_with(
            addr,
            &pos_print::drawer::kick_drawer_bytes(),
            state.timers.printer_status_read,
        )
        .await;
    }
}

/// The bar / kitchen slip of the entries event `event_id` registered.
async fn print_slip_of(
    state: &AppState,
    config: &PosConfig,
    slip: &BarSlip,
    event_id: i64,
) -> SlipOutcome {
    let entries = match state.db.lock() {
        Ok(db) => pos_db::queries::orders::get_entries_sent_in(&db, event_id).unwrap_or_else(|e| {
            tracing::warn!(event_id, %e, "slip not printed: sent entries unreadable");
            Vec::new()
        }),
        Err(e) => {
            tracing::warn!(event_id, %e, "slip not printed: db lock poisoned");
            Vec::new()
        }
    };
    bar_slip::print_bar_slip(
        state,
        config,
        &slip.operator_insz,
        slip.table_number,
        &entries,
    )
    .await
}

// ── Recovery ───────────────────────────────────────────────────

/// An event whose answer came on a later send.
pub(crate) struct Recovered {
    pub context: PendingContext,
    pub committed: Committed,
    pub follow_up: FollowUp,
}

/// How a command starts signing.
pub(crate) enum Begin<'a> {
    Fresh(SignGuard<'a>),
    /// The command's own event, sent earlier, has been signed (and
    /// followed up): nothing left to sign.
    AlreadyDone(Box<Recovered>),
}

/// Take the signing lock for `op`, after the open request, if any, is
/// resolved: nothing is signed while an answer is awaited.
pub(crate) async fn begin<'a>(state: &'a AppState, op: &Op) -> Result<Begin<'a>, String> {
    let guard = acquire(state).await?;
    // Boxed: rarely more than one look at the database, and every signing
    // command would carry both futures.
    if let Resent::Own(recovered) = Box::pin(resolve_open(state, &guard, Some(op))).await? {
        return Ok(Begin::AlreadyDone(recovered));
    }
    if let Some(recovered) = Box::pin(claim_late(state, op)).await? {
        tracing::warn!(
            kind = op.kind.name(),
            event_id = recovered.committed.event_id(),
            "retry of an event already signed by a later send: nothing signed again"
        );
        return Ok(Begin::AlreadyDone(recovered));
    }
    Ok(Begin::Fresh(guard))
}

/// What the follow-ups of the events archived late did, by request, to say
/// it to the operator who retries. Only a nicety kept in memory: which event
/// a retry comes back to is in the database (`late_sign_answers`).
#[derive(Default)]
struct LateFollowUps(std::sync::Mutex<HashMap<i64, FollowUp>>);

/// More than any till has waiting: an unclaimed one is only forgotten.
const MAX_LATE_FOLLOW_UPS: usize = 32;

impl LateFollowUps {
    fn keep(&self, pending_id: i64, done: FollowUp) {
        if let Ok(mut kept) = self.0.lock() {
            if kept.len() >= MAX_LATE_FOLLOW_UPS {
                kept.clear();
            }
            kept.insert(pending_id, done);
        }
    }

    fn take(&self, pending_id: i64) -> Option<FollowUp> {
        self.0.lock().ok()?.remove(&pending_id)
    }
}

/// The event `op` retries, when someone else's send archived it.
///
/// The background tick, or another command, sent the request again and
/// archived its event. The operator was told to try again and does not know
/// it is done: their retry must return that event, never sign a second one,
/// also after a restart of the till. Each is given back once, within
/// [`RETRY_WINDOW`], in the same mode, and only while it still answers what
/// is asked ([`still_answers`]).
///
/// The same holds when the till died once the event was archived, before its
/// operator saw it. What it prints may not have come out then: it is done
/// now (an original already printed is not printed again).
async fn claim_late(state: &AppState, op: &Op) -> Result<Option<Box<Recovered>>, String> {
    let config = state.config.lock().map_err(errors::internal)?.clone();
    let (id, mut recovered, followed_up) = {
        let db = state.db.lock().map_err(errors::internal)?;
        let found = pending_signs::late(&db, op.kind.name(), &op.subject, RETRY_WINDOW)
            .map_err(errors::internal)?;
        let Some(row) = found else {
            return Ok(None);
        };
        // Its own operator has it on their screen: this is another one.
        if state.signing.is_in_hand(row.id) {
            return Ok(None);
        }
        let mut recovered = read_late(&db, &state.identity, &row)?;
        if row.is_training != config.training_mode
            || !still_answers(&db, &recovered).map_err(errors::internal)?
        {
            // Asked again and not the same any more: it is over.
            pending_signs::claim_late(&db, row.id).map_err(errors::internal)?;
            return Ok(None);
        }
        recovered.follow_up = state.signing.late.take(row.id).unwrap_or_default();
        let followed_up =
            pending_signs::is_late_followed_up(&db, row.id).map_err(errors::internal)?;
        (row.id, recovered, followed_up)
    };
    if !followed_up {
        recovered.follow_up = follow_up(
            state,
            &config,
            &recovered.context,
            &recovered.committed,
            Drawer::Kick,
        )
        .await;
    } else if recovered.context.opens_drawer() {
        // Its follow-up ran without the drawer: nobody was waiting for it.
        kick_drawer(state, &config).await;
    }
    let db = state.db.lock().map_err(errors::internal)?;
    pending_signs::claim_late(&db, id).map_err(errors::internal)?;
    Ok(Some(Box::new(recovered)))
}

/// The archived event of a late answer, read back as it was committed.
fn read_late(
    db: &rusqlite::Connection,
    identity: &pos_fiscal::identity::SoftwareIdentity,
    row: &pending_signs::PendingSign,
) -> Result<Recovered, String> {
    let stored = Stored::read(row)?;
    let mut event_ids = Vec::new();
    let mut results: Vec<SignResult> = Vec::new();
    for (id, answer) in pending_signs::events_of(db, row).map_err(errors::internal)? {
        event_ids.push(id);
        results.push(serde_json::from_str(&answer).map_err(errors::internal)?);
    }
    if event_ids.len() != stored.events.len() {
        return Err(errors::internal("events of a late answer not found"));
    }
    let ticket = ticket_of(&stored.context, &results[0], identity);
    let delivery_id =
        pos_db::queries::deliveries::of_event(db, event_ids[0]).map_err(errors::internal)?;
    Ok(Recovered {
        context: stored.context,
        committed: Committed {
            event_ids,
            results,
            ticket,
            delivery_id,
            unshown: None,
        },
        follow_up: FollowUp::default(),
    })
}

/// The ticket a signed event gives, if it gives one.
fn ticket_of(
    context: &PendingContext,
    result: &SignResult,
    identity: &pos_fiscal::identity::SoftwareIdentity,
) -> Option<FiscalTicket> {
    match context {
        PendingContext::Sale { ticket, .. } | PendingContext::Refund { ticket, .. } => {
            Some(FiscalTicket::from_draft(ticket, result, identity))
        }
        PendingContext::Copy { ticket, .. } => match ticket.as_ref()? {
            CopyTicket::Original(original) => Some((**original).clone().into_copy(result)),
            CopyTicket::Draft(draft) => Some(FiscalTicket::from_draft(draft, result, identity)),
            // Printed as they are; no digital ticket.
            CopyTicket::Invoice(_) | CopyTicket::Report(_) | CopyTicket::UserReport(_) => None,
        },
        _ => None,
    }
}

/// The signed request that archived event `event_id`, with what it printed.
/// `None` for an event archived before requests were stored (migration 10),
/// or stored in a form this version no longer reads.
pub(crate) fn context_of_event(
    db: &rusqlite::Connection,
    event_id: i64,
) -> Result<Option<(PendingSign, PendingContext)>, String> {
    let Some(row) = pending_signs::of_event(db, event_id).map_err(errors::internal)? else {
        return Ok(None);
    };
    Ok(match serde_json::from_str(&row.context_json) {
        Ok(context) => Some((row, context)),
        Err(e) => {
            tracing::warn!(%e, event_id, "stored context of an event not readable");
            None
        }
    })
}

/// Whether the late event is still what its operation asks for. An
/// operation that can rightly come again on the same subject (a report
/// after more sales, a bill after more dishes) is a new one as soon as
/// what it is about changed.
fn still_answers(db: &rusqlite::Connection, late: &Recovered) -> rusqlite::Result<bool> {
    match &late.context {
        // The figures are those of the last event.
        PendingContext::ReportX { .. }
        | PendingContext::ReportUserX { .. }
        | PendingContext::ReportZ { .. } => db.query_row(
            "SELECT COALESCE(MAX(id), 0) = ?1 FROM fiscal_events",
            [late.committed.event_ids.last()],
            |r| r.get(0),
        ),
        // The order entries not registered yet need a P of their own.
        PendingContext::TableOrder { .. } => Ok(false),
        // Cleared as soon as the order changes.
        PendingContext::PreBill { order_id, .. } => db.query_row(
            "SELECT pre_bill_at IS NOT NULL AND status = 'open' FROM orders WHERE id = ?1",
            [order_id],
            |r| r.get(0),
        ),
        PendingContext::TableTransfer {
            order_id, to_table, ..
        } => db.query_row(
            "SELECT COALESCE(table_number = ?2, 0) FROM orders WHERE id = ?1",
            rusqlite::params![order_id, to_table],
            |r| r.get(0),
        ),
        PendingContext::Work { insz, is_in, .. } => {
            Ok(pos_db::queries::shifts::has_open_shift(db, insz)? == *is_in)
        }
        PendingContext::Sale { .. }
        | PendingContext::Refund { .. }
        | PendingContext::PaymentCorrection { .. }
        | PendingContext::WebshopOrder { .. }
        | PendingContext::Copy { .. }
        | PendingContext::Money
        | PendingContext::MoneyDrawer
        | PendingContext::Drawer
        | PendingContext::Invoice { .. } => Ok(true),
    }
}

/// What became of the open request.
pub(crate) enum Resent {
    /// Nothing was open, or the FDM refused it (its number was never used).
    Nothing,
    /// Signed and archived: the event the caller asked for.
    Own(Box<Recovered>),
    /// Signed and archived: another operation's event, remembered for its
    /// operator's retry ([`claim_late`]).
    Other,
}

/// Send the open request again, if any, and archive its event. An error
/// while the answer is still awaited.
pub(crate) async fn resolve_open(
    state: &AppState,
    guard: &SignGuard<'_>,
    current: Option<&Op>,
) -> Result<Resent, String> {
    let row = {
        let db = state.db.lock().map_err(errors::internal)?;
        pending_signs::open(&db).map_err(errors::internal)?
    };
    let Some(row) = row else {
        return Ok(Resent::Nothing);
    };
    let config = state.config.lock().map_err(errors::internal)?.clone();
    let stored = Stored::read(&row)?;
    let request = SignRequest::from_stored(
        &row.mutation,
        Mode::from(row.is_training),
        row.request_body.clone(),
    )
    .map_err(errors::internal)?;

    let results = match state.fdm_client(&config).send(&request).await {
        Ok(results) => results,
        // A refused token or address says nothing about the first sending: the
        // request stays open.
        Err(e) if sign_outcome(&e) == SignOutcome::Refused && !e.refuses_only_this_sending() => {
            {
                let db = state.db.lock().map_err(errors::internal)?;
                pending_signs::mark_unsigned(&db, row.id, Unsigned::Refused, &e.to_string())
                    .map_err(errors::internal)?;
            }
            tracing::warn!(%e, label = %row.event_label, ticket = row.first_ticket_no, "pending request refused: its number is free");
            #[cfg(feature = "hubrise")]
            reconcile_webshop(state, &stored.context);
            return Ok(Resent::Nothing);
        }
        Err(e) => {
            let db = state.db.lock().map_err(errors::internal)?;
            record_unknown(&db, row.id, &e).map_err(errors::internal)?;
            tracing::warn!(detail = %e.detail(), label = %row.event_label, ticket = row.first_ticket_no, "pending request still unanswered");
            return Err(answer_pending(
                &row.event_label,
                row.first_ticket_no,
                e.fdm_code().as_deref(),
                &e,
            ));
        }
    };
    super::fdm_monitor::note_signed(state);

    let op = Op {
        kind: stored.kind,
        subject: row.subject.clone(),
    };
    let same = current == Some(&op);
    // An automatic Z has no operator to try again.
    let waiting = if same || row.user_insz == pos_core::user::SYSTEM_INSZ {
        Waiting::Yes
    } else {
        Waiting::Gone
    };
    let committed = commit(
        state,
        guard,
        &config,
        row.id,
        stored.label,
        row.first_ticket_no,
        &stored.events,
        &stored.context,
        results,
        waiting,
    )
    .inspect_err(|e| answered_not_archived(state, row.id, e))?;
    tracing::warn!(
        label = %row.event_label,
        ticket = row.first_ticket_no,
        kind = %row.kind,
        "pending request answered and archived"
    );
    #[cfg(feature = "hubrise")]
    reconcile_webshop(state, &stored.context);

    let follow_up = follow_up(
        state,
        &config,
        &stored.context,
        &committed,
        if same { Drawer::Kick } else { Drawer::Leave },
    )
    .await;
    if same {
        return Ok(Resent::Own(Box::new(Recovered {
            context: stored.context,
            committed,
            follow_up,
        })));
    }
    if waiting == Waiting::Gone {
        state.signing.late.keep(row.id, follow_up);
    }
    Ok(Resent::Other)
}

/// An online order whose event was archived late: its state follows.
#[cfg(feature = "hubrise")]
fn reconcile_webshop(state: &AppState, context: &PendingContext) {
    let order_id = match context {
        PendingContext::Sale {
            webshop_order_id, ..
        }
        | PendingContext::Refund {
            webshop_order_id, ..
        } => *webshop_order_id,
        PendingContext::WebshopOrder { order_id } => Some(*order_id),
        _ => None,
    };
    if let Some(order_id) = order_id
        && let Ok(db) = state.db.lock()
        && let Err(e) = crate::commands::webshop::reconcile_order(&db, order_id)
    {
        tracing::error!(%e, order_id, "online order state not repaired");
    }
    state.hubrise_outbox_wake.notify_one();
}

// ── Closing a request the FDM keeps refusing ──────────────────

/// Identical well-formed refusals in a row, the last one given to the
/// manager's own resend, before a manager may close an open request.
pub const CLOSE_AFTER_REFUSALS: i64 = 3;

/// What became of the open request when a manager asked to close it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SignRequestState {
    /// No request was waiting: signing was not blocked.
    NothingOpen,
    /// The resend was signed and archived: nothing was closed.
    Signed,
    /// The FDM refused the resend with a code that says it was not
    /// signed: the request closed by itself.
    RefusedByFdm,
    /// The manager closed it: its ticket number was never used.
    Closed,
}

/// The answer of [`do_close_refused_sign_request`].
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SignRequestClosure {
    pub state: SignRequestState,
    /// The request's event label and first ticket number, if one was open.
    pub label: Option<String>,
    pub ticket_no: Option<i64>,
    /// The FDM's codes of the refusal it kept giving (`Closed` only).
    pub fdm_codes: Option<String>,
    /// The identical refusals in a row it was closed after.
    pub refusals: i64,
}

/// Close the open sign request the FDM keeps refusing, so that signing
/// can go on. A manager confirms it with their PIN. Under the signing
/// lock the request is first sent once more, unchanged: if the FDM signs
/// it now it is archived as usual. It is closed (`refused`, its number
/// was never used) only when that resend got the same well-formed
/// refusal as at least the [`CLOSE_AFTER_REFUSALS`] - 1 answers before
/// it. A lost or unreadable answer, a response that does not match the
/// request or a signature that could not be archived ends the run: such
/// a request may have been signed and is never closed this way
/// (`sign_request_not_closable`). Every closure is written to the
/// append-only `pending_sign_closures`.
pub async fn do_close_refused_sign_request(
    state: &AppState,
    insz: String,
    pin: String,
) -> Result<SignRequestClosure, String> {
    let manager = crate::commands::access::confirmed_operator(
        state,
        &insz,
        &pin,
        crate::commands::access::Access::Admin,
    )?;
    let guard = acquire(state).await?;
    let before = {
        let db = state.db.lock().map_err(errors::internal)?;
        pending_signs::open(&db).map_err(errors::internal)?
    };
    let Some(before) = before else {
        return Ok(SignRequestClosure {
            state: SignRequestState::NothingOpen,
            label: None,
            ticket_no: None,
            fdm_codes: None,
            refusals: 0,
        });
    };
    let closure = |state| SignRequestClosure {
        state,
        label: Some(before.event_label.clone()),
        ticket_no: Some(before.first_ticket_no),
        fdm_codes: None,
        refusals: 0,
    };
    let resent = resolve_open(state, &guard, None).await;
    let after = {
        let db = state.db.lock().map_err(errors::internal)?;
        pending_signs::get(&db, before.id).map_err(errors::internal)?
    };
    match resent {
        Ok(Resent::Own(_) | Resent::Other) => {
            return Ok(closure(SignRequestState::Signed));
        }
        Ok(Resent::Nothing) => return Ok(closure(SignRequestState::RefusedByFdm)),
        Err(_) => {}
    }
    let after = after.ok_or_else(|| errors::internal("open sign request vanished"))?;
    let not_closable = || {
        errors::coded(
            errors::SIGN_REQUEST_NOT_CLOSABLE,
            &[
                ("refusals", &after.refusals),
                ("needed", &CLOSE_AFTER_REFUSALS),
            ],
        )
    };
    // This very call must have reached the FDM and been refused.
    if after.status != "open" || after.attempts != before.attempts + 1 {
        return Err(not_closable());
    }
    let closed = {
        let db = state.db.lock().map_err(errors::internal)?;
        pending_signs::close_refused(&db, after.id, CLOSE_AFTER_REFUSALS, &manager.insz)
            .map_err(errors::internal)?
    };
    let Some(closed) = closed else {
        return Err(not_closable());
    };
    tracing::warn!(
        label = %closed.event_label,
        ticket = closed.first_ticket_no,
        kind = %closed.kind,
        codes = %closed.refusal_codes,
        refusals = closed.refusals,
        manager = %manager.insz,
        "open sign request refused by the FDM closed by a manager: its number is free"
    );
    #[cfg(feature = "hubrise")]
    if let Ok(stored) = Stored::read(&after) {
        reconcile_webshop(state, &stored.context);
    }
    drop(guard);
    Ok(SignRequestClosure {
        state: SignRequestState::Closed,
        label: Some(closed.event_label),
        ticket_no: Some(closed.first_ticket_no),
        fdm_codes: Some(closed.refusal_codes),
        refusals: closed.refusals,
    })
}

/// A stored request, read back.
struct Stored {
    label: EventLabel,
    kind: Kind,
    events: Vec<ArchiveSpec>,
    context: PendingContext,
}

impl Stored {
    fn read(row: &PendingSign) -> Result<Self, String> {
        let label = serde_json::from_value(serde_json::Value::String(row.event_label.clone()))
            .map_err(errors::internal)?;
        let kind = Kind::from_name(&row.kind)
            .ok_or_else(|| errors::internal(format!("unknown kind {}", row.kind)))?;
        Ok(Self {
            label,
            kind,
            events: serde_json::from_str(&row.archive_json).map_err(errors::internal)?,
            context: serde_json::from_str(&row.context_json).map_err(errors::internal)?,
        })
    }
}

#[cfg(test)]
mod work_context_tests {
    use super::PendingContext;

    /// A `pending_signs` row written before migration 28 has no `by`.
    #[test]
    fn a_stored_work_context_without_by_still_parses() {
        for is_in in [true, false] {
            let old = format!(r#"{{"type":"work","insz":"12345678958","is_in":{is_in}}}"#);
            let context: PendingContext = serde_json::from_str(&old).expect("old context");
            match context {
                PendingContext::Work {
                    insz,
                    is_in: parsed,
                    by,
                } => {
                    assert_eq!(insz, "12345678958");
                    assert_eq!(parsed, is_in);
                    assert_eq!(by, None);
                }
                _ => panic!("not a work context"),
            }
        }
    }

    #[test]
    fn the_manager_survives_a_round_trip() {
        let context = PendingContext::Work {
            insz: "12345678958".into(),
            is_in: true,
            by: Some("94060242576".into()),
        };
        let json = serde_json::to_string(&context).unwrap();
        let back: PendingContext = serde_json::from_str(&json).unwrap();
        assert!(matches!(back, PendingContext::Work { by: Some(b), .. } if b == "94060242576"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn refused(codes: &[&str], message: &str) -> FdmError {
        FdmError::Refused {
            codes: codes.iter().map(ToString::to_string).collect(),
            message: message.to_string(),
        }
    }

    /// Only a well-formed refusal with codes counts towards a manager's
    /// closure; nothing that could hide a signature does.
    #[test]
    fn only_a_well_formed_refusal_can_be_overruled() {
        assert_eq!(
            refusal_codes(&refused(&["Z_ERR", "A_ERR", "Z_ERR"], "A_ERR: no")).as_deref(),
            Some("A_ERR,Z_ERR")
        );
        // A partly signed pair carries no codes.
        assert_eq!(refusal_codes(&refused(&[], "no")), None);
        assert_eq!(refusal_codes(&refused(&[" "], "no")), None);
        // module2's key conflict: an event with that key was signed.
        assert_eq!(
            refusal_codes(&refused(
                &["INVALID_REQUEST", "X_ERR"],
                "INVALID_REQUEST: same key fields but other values was Already Processed"
            )),
            None
        );
        // Either half of the conflict text, or the INVALID_REQUEST code
        // alone, is enough: a reworded conflict never becomes closable.
        for (codes, message) in [
            (&["X_ERR"][..], "a mutation with the SAME KEY FIELDS exists"),
            (&["X_ERR"][..], "already processed"),
            (&["INVALID_REQUEST", "X_ERR"][..], "reworded conflict"),
            (&["invalid_request", "X_ERR"][..], "reworded conflict"),
        ] {
            assert_eq!(refusal_codes(&refused(codes, message)), None, "{message}");
        }
        for lost in [
            FdmError::BadResponse("HTTP 500".into()),
            FdmError::ResponseMismatch("posId".into()),
            FdmError::GraphQl("x".into()),
            FdmError::NotConnected,
        ] {
            assert_eq!(refusal_codes(&lost), None, "{lost}");
        }
    }

    /// A key conflict never frees its number, whatever its code: the
    /// engine keeps the outcome unknown even where pos-fiscal reads
    /// `INVALID_REQUEST` as "not signed".
    #[test]
    fn a_key_conflict_keeps_the_outcome_unknown() {
        let conflict = refused(
            &["INVALID_REQUEST"],
            "A mutation with the same key fields but other values was already processed.",
        );
        assert_eq!(sign_outcome(&conflict), SignOutcome::Unknown);
        let plain = refused(&["INVALID_REQUEST"], "posDateTime is not valid");
        assert_eq!(sign_outcome(&plain), plain.outcome());
    }

    /// A sale stored before the pili-api move carried `hubrise_echo`
    /// (the till sale sent to HubRise): its late answer must still be
    /// applied, the field ignored.
    #[test]
    fn a_sale_stored_with_the_old_hubrise_echo_still_reads() {
        let sale = PendingContext::Sale {
            order_id: 7,
            training: false,
            payments: Vec::new(),
            cash: true,
            delivery: StoredDelivery {
                medium: TicketMedium::Paper,
                email: None,
            },
            ticket: TicketDraft::new(&PosConfig::default(), Vec::new(), Vec::new(), 0.0, "Op"),
            bar_slip: None,
            webshop_order_id: None,
            eft_payment_ids: Vec::new(),
            gift_vouchers_issued: Vec::new(),
            gift_voucher_redemptions: Vec::new(),
        };
        let mut stored = serde_json::to_value(&sale).expect("serialize");
        stored["hubrise_echo"] = serde_json::json!({"order_id": 7, "lines": []});
        let read: PendingContext = serde_json::from_value(stored).expect("old sale reads");
        assert!(matches!(read, PendingContext::Sale { order_id: 7, .. }));
    }
}
