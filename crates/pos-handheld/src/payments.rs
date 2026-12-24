//! Card payments on this device.
//!
//! `pos_softpos::next` decides, this module writes every state down before
//! acting on it: `Launched` before the payment app opens, the outcome before
//! anything else happens with it. A payment that was launched is never
//! launched again, not even after the app was killed; it is only asked about.

use std::collections::HashMap;

use chrono::{DateTime, TimeDelta, Utc};
use pos_lan_types::{
    ErrorBody, IntentReply, IntentRequest, PaymentReply, PaymentStatus, Provider, ResultRequest,
    SaleState, codes,
};
use pos_softpos::{AppResponse, ChargeState, Event, Final, ProviderKind, SoftPosError};
use rusqlite::Connection;
use uuid::Uuid;

use crate::core::{Core, lock};
use crate::error::{ErrorView, HandheldError, PAYMENT_DECLINED, local};
use crate::store::{self, JobRow, JobState, PaymentRow, Sale, TillAnswer};
use crate::till::{Patience, Request};
use crate::types::{AppLaunch, PaymentStep, PaymentView, PrintKind};

/// How long a payment the manager finishes at the till stays in
/// `open_payments`.
const FINISH_AT_TILL_HOURS: i64 = 24;

impl PaymentRow {
    /// Take one step, or refuse it with `payment_state`.
    fn apply(&mut self, event: Event) -> Result<(), HandheldError> {
        self.state = pos_softpos::next(&self.state, event).map_err(|error| {
            tracing::warn!(reference = %self.reference, %error, "payment step refused");
            HandheldError::local(local::PAYMENT_STATE)
        })?;
        Ok(())
    }

    fn step(&self) -> (PaymentStep, Option<ErrorView>) {
        let known = match &self.state {
            ChargeState::Requested => return (PaymentStep::Requested, None),
            ChargeState::Ready => return (PaymentStep::ReadyToLaunch, None),
            ChargeState::Launched => return (PaymentStep::InPaymentApp, None),
            ChargeState::Recovering { .. } => return (PaymentStep::NeedsRecovery, None),
            ChargeState::Signed => return (PaymentStep::Signed, None),
            // Shown at once: the screen must say "do not charge again".
            ChargeState::Resolved(Final::Unknown { .. }) => return (PaymentStep::Unknown, None),
            ChargeState::Resolved(known) => {
                let approved = matches!(known, Final::Approved(_));
                return (PaymentStep::Reporting { approved }, None);
            }
            ChargeState::Reported(known) => known,
        };
        let Some(answer) = &self.answer else {
            return (PaymentStep::Unknown, None);
        };
        match &answer.sale {
            Sale::Signed { .. } => return (PaymentStep::Signed, None),
            // Nobody on this device knows of the charge: a manager found it in
            // the journal, and the till sells it when they do.
            Sale::Pending { .. }
                if matches!(known, Final::Unknown { .. })
                    && answer.status == PaymentStatus::Approved =>
            {
                return (PaymentStep::FinishAtTill, None);
            }
            Sale::Pending { code } => {
                return (PaymentStep::WaitingForSale, Some(code.clone().into()));
            }
            Sale::Remaining { due_cents } => {
                let due_cents = *due_cents;
                return (PaymentStep::Remaining { due_cents }, None);
            }
            Sale::Blocked { code } => {
                return (PaymentStep::FinishAtTill, Some(code.clone().into()));
            }
            Sale::NotNeeded => {}
        }
        // The till's word counts: a manager may have decided there.
        match answer.status {
            PaymentStatus::Declined => {
                let message = match known {
                    Final::Declined { .. } => Some(ErrorView::new(PAYMENT_DECLINED)),
                    _ => None,
                };
                (PaymentStep::Declined, message)
            }
            PaymentStatus::Cancelled => (PaymentStep::Cancelled, None),
            PaymentStatus::NotSent => {
                let message = match known {
                    // The code of the till's refusal, when it was one.
                    Final::NotSent { detail } if codes::is_known(detail) => {
                        Some(ErrorView::new(detail))
                    }
                    _ => None,
                };
                (PaymentStep::NotCharged, message)
            }
            PaymentStatus::Approved => (PaymentStep::FinishAtTill, None),
            PaymentStatus::Unknown | PaymentStatus::Sent => (PaymentStep::Unknown, None),
        }
    }

    /// Whether this device or a person still has something to do.
    pub(crate) fn is_open(&self, now: DateTime<Utc>) -> bool {
        match self.step().0 {
            PaymentStep::Signed
            | PaymentStep::Declined
            | PaymentStep::Cancelled
            | PaymentStep::NotCharged => false,
            PaymentStep::FinishAtTill => {
                now.signed_duration_since(self.updated_at) < TimeDelta::hours(FINISH_AT_TILL_HOURS)
            }
            _ => true,
        }
    }

    /// The payment app was opened and has not settled the charge.
    fn is_in_payment_app(&self) -> bool {
        matches!(
            self.state,
            ChargeState::Launched | ChargeState::Recovering { .. }
        )
    }

    /// Whether `payment_start` for `order_id` must wait for this one.
    fn blocks(&self, order_id: i64) -> bool {
        match self.state {
            ChargeState::Signed => false,
            ChargeState::Reported(_) => {
                self.order_id == order_id && self.step().0 == PaymentStep::WaitingForSale
            }
            _ => true,
        }
    }

    fn is_unknown(&self) -> bool {
        matches!(
            self.state,
            ChargeState::Resolved(Final::Unknown { .. })
                | ChargeState::Reported(Final::Unknown { .. })
        )
    }

    /// What the till still has to hear or tell about this payment.
    pub(crate) fn upkeep(&self, now: DateTime<Utc>) -> Upkeep {
        match self.state {
            ChargeState::Resolved(_) => Upkeep::Report,
            ChargeState::Reported(_) => match self.step().0 {
                PaymentStep::WaitingForSale
                    if matches!(self.state, ChargeState::Reported(Final::Approved(_))) =>
                {
                    Upkeep::Report
                }
                _ if self.is_open(now) => Upkeep::Watch,
                _ => Upkeep::Nothing,
            },
            _ => Upkeep::Nothing,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Upkeep {
    Nothing,
    /// Send the result, until the till has signed the sale.
    Report,
    /// Ask now and then: a manager settles it at the till.
    Watch,
}

fn provider_kind(provider: Provider) -> Option<ProviderKind> {
    match provider {
        Provider::None => None,
        Provider::Simulator => Some(ProviderKind::Simulator),
        Provider::WorldlineTap => Some(ProviderKind::WorldlineTap),
    }
}

fn provider_error(error: &SoftPosError) -> HandheldError {
    tracing::error!(%error, "payment provider");
    HandheldError::refused(match error {
        SoftPosError::Unvalidated => codes::SOFTPOS_UNVALIDATED,
        SoftPosError::NotInThisBuild => codes::PAYMENT_DISABLED,
        SoftPosError::InvalidRequest(_) => codes::INTERNAL,
    })
}

/// The provider of a payment the till accepted: the acceptance of an
/// unvalidated one was checked then.
fn provider_of(row: &PaymentRow) -> Result<Box<dyn pos_softpos::SoftPosProvider>, SoftPosError> {
    pos_softpos::provider(row.provider.ok_or(SoftPosError::NotInThisBuild)?, true)
}

/// Refuse to open the payment app for `row` while it may still be busy with
/// another payment: it only remembers the last one.
fn check_app_free(tx: &Connection, row: &PaymentRow) -> Result<(), HandheldError> {
    let busy = store::payments(tx)?
        .iter()
        .any(|other| other.reference != row.reference && other.is_in_payment_app());
    if busy {
        return Err(HandheldError::local(local::PAYMENT_OPEN));
    }
    Ok(())
}

impl Core {
    /// Nothing survives a restart as "about to charge": what was not
    /// launched is given up, what was launched is asked about.
    pub(crate) fn recover_payments(&self) -> Result<(), HandheldError> {
        self.store.write(|tx| {
            for mut row in store::payments(tx)? {
                let before = row.state.clone();
                row.apply(Event::Restarted)?;
                if row.state != before {
                    store::save_payment(tx, &row)?;
                }
            }
            Ok(())
        })
    }

    fn payment_view(&self, row: &PaymentRow) -> Result<PaymentView, HandheldError> {
        let event_id = match &row.answer {
            Some(TillAnswer {
                sale: Sale::Signed { event_id },
                ..
            }) => Some(*event_id),
            _ => None,
        };
        let job = match event_id {
            Some(id) => self.store.read(|db| store::job_of_event(db, id))?,
            None => None,
        };
        let (step, message) = row.step();
        Ok(PaymentView {
            reference: row.reference.clone(),
            table: row.table,
            order_id: row.order_id,
            amount_cents: row.amount_cents,
            step,
            message,
            ticket_job: job
                .filter(|job| matches!(job.state, JobState::Waiting | JobState::Printing))
                .map(|job| job.id),
        })
    }

    pub(crate) fn payment(&self, reference: &str) -> Result<PaymentView, HandheldError> {
        let row = self.store.read(|db| store::payment(db, reference))?;
        self.payment_view(&row)
    }

    pub(crate) fn open_payments(&self) -> Result<Vec<PaymentView>, HandheldError> {
        let now = Utc::now();
        self.store
            .read(store::payments)?
            .iter()
            .filter(|row| row.is_open(now))
            .map(|row| self.payment_view(row))
            .collect()
    }

    // ── Before the payment app ──

    pub(crate) async fn payment_start(
        &self,
        order_id: i64,
        expected_cents: i64,
    ) -> Result<PaymentView, HandheldError> {
        let _guard = self.starting.lock().await;
        self.till()?;
        self.session()?;
        if expected_cents <= 0 {
            return Err(HandheldError::refused("eft_amount_invalid"));
        }
        let wanted =
            |row: &PaymentRow| row.order_id == order_id && row.amount_cents == expected_cents;
        for row in self.store.read(store::payments)? {
            match row.state {
                ChargeState::Ready if wanted(&row) => return self.payment_view(&row),
                // The till's answer was lost: ask again, same reference.
                ChargeState::Requested if wanted(&row) => {
                    let reference = row.reference.clone();
                    match self.request_intent(row).await {
                        // The till had it and gave it up meanwhile: no card
                        // was presented, so this tap starts a new one.
                        Err(error) if error.code() == Some(codes::PAYMENT_VOID) => {
                            self.report(&reference).await?;
                        }
                        answered => return answered,
                    }
                }
                // The amount on the screen is another one now: never charge
                // the old one.
                ChargeState::Requested | ChargeState::Ready if row.order_id == order_id => {
                    self.payment_give_up(&row.reference)?;
                    self.report(&row.reference).await?;
                }
                ChargeState::Resolved(_) => self.report(&row.reference).await?,
                _ => {}
            }
        }
        let rows = self.store.read(store::payments)?;
        if rows.iter().any(|row| row.blocks(order_id)) {
            return Err(HandheldError::local(local::PAYMENT_OPEN));
        }
        let place = self.place(order_id).await?;
        let now = Utc::now();
        let row = PaymentRow {
            reference: Uuid::new_v4().to_string(),
            session_id: Uuid::new_v4().to_string(),
            provider: None,
            order_id,
            table: place.table,
            table_label: place.label,
            amount_cents: expected_cents,
            language: String::new(),
            state: ChargeState::Requested,
            answer: None,
            created_at: now,
            updated_at: now,
        };
        self.store.write(|tx| store::save_payment(tx, &row))?;
        self.request_intent(row).await
    }

    /// Ask the till for `row`, which is `Requested`.
    async fn request_intent(&self, row: PaymentRow) -> Result<PaymentView, HandheldError> {
        let accepted = match self.call::<IntentReply>(intent(&row)?).await {
            Ok(reply) => check_intent(&row, &reply).map(|kind| (kind, reply.language)),
            Err(error) if error.is_uncertain() => {
                // The till may hold the intent: stay `Requested`.
                let mut view = self.payment(&row.reference)?;
                if view.step == PaymentStep::Requested {
                    view.message = Some(match error {
                        HandheldError::Server { error } => error,
                        _ => ErrorView::new(local::OFFLINE),
                    });
                }
                return Ok(view);
            }
            Err(error) => Err(error),
        };
        let (row, refusal) = self.store.write(|tx| {
            let mut row = store::payment(tx, &row.reference)?;
            // Given up while the till was asked: that stays.
            if row.state != ChargeState::Requested {
                return Ok((row, None));
            }
            let refusal = match accepted {
                Ok((kind, language)) => {
                    row.provider = Some(kind);
                    row.language = language;
                    row.apply(Event::IntentAccepted)?;
                    None
                }
                Err(error) => {
                    let code = error.code().unwrap_or(codes::INTERNAL).to_owned();
                    row.apply(Event::IntentRefused { code })?;
                    Some(error)
                }
            };
            store::save_payment(tx, &row)?;
            Ok((row, refusal))
        })?;
        match refusal {
            None => self.payment_view(&row),
            Some(error) => {
                // The till frees the table, should it have accepted before.
                self.wake_reports.notify_one();
                Err(error)
            }
        }
    }

    pub(crate) fn payment_give_up(&self, reference: &str) -> Result<PaymentView, HandheldError> {
        let row = self.store.write(|tx| {
            let mut row = store::payment(tx, reference)?;
            row.apply(Event::GaveUp)?;
            store::save_payment(tx, &row)?;
            Ok(row)
        })?;
        self.wake_reports.notify_one();
        self.payment_view(&row)
    }

    // ── The payment app ──

    /// Ask the till again before a payment it accepted a while ago is
    /// launched: it may have given it up, or a manager may have settled it.
    async fn confirm_intent(&self, reference: &str) -> Result<(), HandheldError> {
        let row = self.store.read(|db| store::payment(db, reference))?;
        let fresh = TimeDelta::from_std(self.timings.ready_fresh).unwrap_or(TimeDelta::MAX);
        let age = Utc::now().signed_duration_since(row.updated_at);
        // From the future: the clock was set back, its age is not known.
        let is_fresh = (TimeDelta::zero()..fresh).contains(&age);
        if row.state != ChargeState::Ready || is_fresh {
            return Ok(());
        }
        let refusal = match self.call::<IntentReply>(intent(&row)?).await {
            Ok(reply) => check_intent(&row, &reply).err(),
            Err(error) => Some(error),
        };
        let given_up = refusal.as_ref().and_then(HandheldError::code).filter(|c| {
            // Any other refusal may pass: the payment stays ready.
            [codes::PAYMENT_VOID, codes::REQUEST_REUSED].contains(c)
        });
        self.store.write(|tx| {
            let mut row = store::payment(tx, reference)?;
            if row.state != ChargeState::Ready {
                return Ok(());
            }
            if let Some(code) = given_up {
                let code = code.to_owned();
                row.apply(Event::IntentRefused { code })?;
            } else if refusal.is_some() {
                return Ok(());
            }
            store::save_payment(tx, &row)
        })?;
        if given_up.is_some() {
            self.wake_reports.notify_one();
        }
        refusal.map_or(Ok(()), Err)
    }

    pub(crate) async fn payment_launch(&self, reference: &str) -> Result<AppLaunch, HandheldError> {
        self.confirm_intent(reference).await?;
        self.store.write(|tx| {
            let mut row = store::payment(tx, reference)?;
            check_app_free(tx, &row)?;
            row.apply(Event::Launching)?;
            let launch = provider_of(&row)
                .and_then(|provider| provider.charge(&row.request(), &row.session_id))
                .map_err(|error| provider_error(&error))?;
            // On the disk before Kotlin can open the app.
            store::save_payment(tx, &row)?;
            Ok(launch.into())
        })
    }

    pub(crate) fn payment_recover(&self, reference: &str) -> Result<AppLaunch, HandheldError> {
        let launch = self.store.write(|tx| {
            let mut row = store::payment(tx, reference)?;
            check_app_free(tx, &row)?;
            if !row.is_unknown() && !matches!(row.state, ChargeState::Recovering { .. }) {
                return Err(HandheldError::local(local::PAYMENT_STATE));
            }
            let launch = provider_of(&row).and_then(|provider| provider.recover(&row.session_id));
            // A provider that cannot even be asked uses up a try, so that the
            // payment ends as unknown instead of blocking the next ones.
            row.apply(if launch.is_ok() {
                Event::RecoveryStarted
            } else {
                Event::NoAnswer
            })?;
            store::save_payment(tx, &row)?;
            Ok(launch)
        })?;
        match launch {
            Ok(launch) => {
                lock(&self.recovering).insert(reference.to_owned());
                Ok(launch.into())
            }
            Err(error) => {
                self.wake_reports.notify_one();
                Err(provider_error(&error))
            }
        }
    }

    /// Android could not open the payment app. A charge may have been seen by
    /// it all the same, so it is asked about; a recovery uses up a try, or one
    /// that never opens would be asked for without end.
    pub(crate) fn payment_not_opened(&self, reference: &str) -> Result<PaymentView, HandheldError> {
        lock(&self.recovering).remove(reference);
        let row = self.store.write(|tx| {
            let mut row = store::payment(tx, reference)?;
            if row.is_in_payment_app() {
                row.apply(Event::NoAnswer)?;
                store::save_payment(tx, &row)?;
            }
            Ok(row)
        })?;
        self.wake_reports.notify_one();
        self.payment_view(&row)
    }

    /// What the payment app returned, for the launch or for the recovery.
    pub(crate) fn payment_answer(
        &self,
        reference: &str,
        extras: Option<HashMap<String, String>>,
    ) -> Result<PaymentView, HandheldError> {
        let returned_nothing = extras.is_none();
        let response = AppResponse {
            extras: extras.map(|extras| extras.into_iter().collect()),
        };
        // Android can deliver the answer of the charge to a restarted app:
        // it is the recovery's only when this process launched one.
        let of_recovery = lock(&self.recovering).remove(reference);
        let row = self.store.write(|tx| {
            let mut row = store::payment(tx, reference)?;
            let settled = !row.is_in_payment_app() && !row.is_unknown();
            if settled && !matches!(row.state, ChargeState::Requested | ChargeState::Ready) {
                // Delivered twice.
                return Ok(row);
            }
            let event = match provider_of(&row) {
                Ok(provider) if of_recovery && !returned_nothing => {
                    Event::RecoveryAnswer(provider.read_recovery(&row.request(), &response))
                }
                // Nothing for a recovery is a failed try, nothing for the
                // charge starts one.
                Ok(_)
                    if returned_nothing && (of_recovery || row.state == ChargeState::Launched) =>
                {
                    Event::NoAnswer
                }
                Ok(_) if returned_nothing => return Ok(row),
                Ok(provider) => Event::Answer(provider.read_charge(&row.request(), &response)),
                Err(error) => {
                    tracing::error!(%error, "payment provider");
                    Event::NoAnswer
                }
            };
            row.apply(event)?;
            if let ChargeState::Resolved(Final::Declined { reason }) = &row.state {
                tracing::info!(reference, reason, "card declined");
            }
            store::save_payment(tx, &row)?;
            Ok(row)
        })?;
        self.wake_reports.notify_one();
        self.payment_view(&row)
    }

    // ── The till ──

    /// Send the result of a payment, if the till still needs it, and write
    /// down what it answers.
    pub(crate) async fn report(&self, reference: &str) -> Result<(), HandheldError> {
        let _guard = self.reporting.lock().await;
        let row = self.store.read(|db| store::payment(db, reference))?;
        if row.upkeep(Utc::now()) != Upkeep::Report {
            return Ok(());
        }
        let Some(result) = row.result() else {
            return Ok(());
        };
        let request = Request::post(
            format!("/payments/{reference}/result"),
            &ResultRequest { result },
        )?
        .patience(Patience::Slow);
        let reply = match self.call::<PaymentReply>(request).await {
            Ok(reply) => reply,
            // Paired again, or another till: only a person can match it.
            Err(error) if error.code() == Some(codes::NOT_FOUND) => not_known_there(&row),
            Err(error) => return Err(error),
        };
        self.store_answer(&row, reply, Acknowledge::Yes)
    }

    /// Ask what became of a payment somebody settles at the till.
    pub(crate) async fn watch(&self, reference: &str) -> Result<(), HandheldError> {
        let row = self.store.read(|db| store::payment(db, reference))?;
        if row.upkeep(Utc::now()) != Upkeep::Watch {
            return Ok(());
        }
        let request = Request::get(format!("/payments/{reference}"));
        match self.call::<PaymentReply>(request).await {
            Ok(reply) => self.store_answer(&row, reply, Acknowledge::No),
            Err(error) if error.code() == Some(codes::NOT_FOUND) => Ok(()),
            Err(error) => Err(error),
        }
    }

    /// `asked` is the payment as it was when the till was asked: an answer
    /// to an older state says nothing about the new one.
    fn store_answer(
        &self,
        asked: &PaymentRow,
        reply: PaymentReply,
        acknowledge: Acknowledge,
    ) -> Result<(), HandheldError> {
        let changed = self.store.write(|tx| {
            let mut row = store::payment(tx, &asked.reference)?;
            if row.state != asked.state {
                return Ok(false);
            }
            if acknowledge == Acknowledge::Yes {
                row.apply(Event::Acknowledged)?;
            }
            let sale = match reply.sale {
                SaleState::NotNeeded => Sale::NotNeeded,
                SaleState::Pending { code } => Sale::Pending { code },
                SaleState::Remaining { due_cents } => Sale::Remaining { due_cents },
                SaleState::Blocked { code } => Sale::Blocked { code },
                SaleState::Signed {
                    event_id,
                    ticket,
                    already_printed,
                } => {
                    if !already_printed {
                        add_ticket(tx, &row, event_id, ticket.escpos())?;
                    }
                    // Refused after "declined": the sale was signed for
                    // another reason. The answer says so.
                    if let Ok(signed) = pos_softpos::next(&row.state, Event::SaleSigned) {
                        row.state = signed;
                    }
                    Sale::Signed { event_id }
                }
            };
            row.answer = Some(TillAnswer {
                status: reply.status,
                sale,
            });
            if row.state == asked.state && row.answer == asked.answer {
                return Ok(false);
            }
            store::save_payment(tx, &row)?;
            Ok(true)
        })?;
        if changed {
            self.events.push(crate::types::ClientEvent::PaymentChanged {
                reference: asked.reference.clone(),
            });
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Acknowledge {
    Yes,
    No,
}

fn intent(row: &PaymentRow) -> Result<Request, HandheldError> {
    let body = IntentRequest {
        reference: row.reference.clone(),
        order_id: row.order_id,
        expected_cents: row.amount_cents,
    };
    Ok(Request::post("/payments", &body)?.by_user())
}

/// The till's yes must be for this payment and for a provider of this build.
fn check_intent(row: &PaymentRow, reply: &IntentReply) -> Result<ProviderKind, HandheldError> {
    if reply.reference != row.reference || reply.amount_cents != row.amount_cents {
        tracing::error!(reference = %row.reference, "the till accepted another payment");
        return Err(HandheldError::refused(codes::INTERNAL));
    }
    let kind = provider_kind(reply.payment.provider)
        .ok_or_else(|| HandheldError::refused(codes::PAYMENT_DISABLED))?;
    pos_softpos::provider(kind, reply.payment.accept_unvalidated)
        .map_err(|error| provider_error(&error))?;
    Ok(kind)
}

/// The answer in place of `not_found`: a payment without a charge is over,
/// any other is for the manager.
fn not_known_there(row: &PaymentRow) -> PaymentReply {
    let blocked = || SaleState::Blocked {
        code: ErrorBody::new(codes::NOT_FOUND),
    };
    let (status, sale) = match &row.state {
        ChargeState::Resolved(Final::Declined { .. }) => {
            (PaymentStatus::Declined, SaleState::NotNeeded)
        }
        ChargeState::Resolved(Final::Cancelled) => (PaymentStatus::Cancelled, SaleState::NotNeeded),
        ChargeState::Resolved(Final::NotSent { .. }) => {
            (PaymentStatus::NotSent, SaleState::NotNeeded)
        }
        ChargeState::Resolved(Final::Unknown { .. }) => (PaymentStatus::Unknown, blocked()),
        _ => (PaymentStatus::Approved, blocked()),
    };
    tracing::error!(reference = %row.reference, "the till does not know this payment");
    PaymentReply {
        reference: row.reference.clone(),
        status,
        amount_cents: row.amount_cents,
        sale,
    }
}

/// One ticket per sale, whatever the number of payments and answers.
fn add_ticket(
    tx: &Connection,
    row: &PaymentRow,
    event_id: i64,
    escpos: Option<Vec<u8>>,
) -> Result<(), HandheldError> {
    if store::job_of_event(tx, event_id)?.is_some() {
        return Ok(());
    }
    let Some(escpos) = escpos else {
        // The till can still print it (missing original).
        tracing::error!(event_id, "ticket bytes not understood");
        return Ok(());
    };
    store::add_job(
        tx,
        &JobRow {
            id: Uuid::new_v4().to_string(),
            kind: PrintKind::VatTicket,
            event_id: Some(event_id),
            escpos,
            table_label: row.table_label.clone(),
            amount_cents: row.amount_cents,
            state: JobState::Waiting,
        },
    )
}
