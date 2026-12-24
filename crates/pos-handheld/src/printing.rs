//! Print jobs: kept until Kotlin says the paper came out.

use std::time::{Duration, Instant};

use pos_lan_types::{Ack, PreBillReply, PreBillRequest, PrintedRequest, TicketClaimReply, codes};
use uuid::Uuid;

use crate::core::{Core, lock};
use crate::error::{HandheldError, local};
use crate::store::{self, JobRow, JobState};
use crate::till::{Patience, Request};
use crate::types::{PrintJob, PrintKind, PrintState};

/// A pre-bill without an answer is asked for again with the same request
/// (the till signs it once) for this long; later the order may have changed.
const PRE_BILL_REPEAT: Duration = Duration::from_secs(120);

fn job_view(job: JobRow) -> PrintJob {
    PrintJob {
        id: job.id,
        kind: job.kind,
        escpos: job.escpos,
        state: if job.state == JobState::Printing {
            PrintState::Unsure
        } else {
            PrintState::Waiting
        },
        table_label: job.table_label,
        amount_cents: job.amount_cents,
        kitchen_slip: None,
    }
}

impl Core {
    pub(crate) async fn pre_bill(&self, order_id: i64) -> Result<PrintJob, HandheldError> {
        let request_id = {
            let mut asked = lock(&self.pre_bills);
            match asked.get(&order_id) {
                Some((id, at)) if at.elapsed() < PRE_BILL_REPEAT => id.clone(),
                _ => {
                    let id = Uuid::new_v4().to_string();
                    asked.insert(order_id, (id.clone(), Instant::now()));
                    id
                }
            }
        };
        let request = Request::post(
            format!("/orders/{order_id}/pre-bill"),
            &PreBillRequest { request_id },
        )?
        .by_user()
        .patience(Patience::Slow);
        let result = self.call::<PreBillReply>(request).await;
        if !matches!(&result, Err(error) if error.is_uncertain()) {
            lock(&self.pre_bills).remove(&order_id);
        }
        let reply = result?;
        let escpos = reply
            .document
            .escpos()
            .ok_or_else(|| HandheldError::refused(codes::INTERNAL))?;
        let job = JobRow {
            id: Uuid::new_v4().to_string(),
            kind: PrintKind::PreBill,
            event_id: None,
            escpos,
            table_label: reply.order.label,
            amount_cents: reply.order.due_cents,
            state: JobState::Waiting,
        };
        self.store.write(|tx| store::add_job(tx, &job))?;
        Ok(PrintJob {
            kitchen_slip: Some(reply.kitchen_slip.into()),
            ..job_view(job)
        })
    }

    pub(crate) fn print_jobs(&self) -> Result<Vec<PrintJob>, HandheldError> {
        let jobs = self.store.read(store::jobs_to_print)?;
        Ok(jobs.into_iter().map(job_view).collect())
    }

    /// A job still to print, changed to what `next` says.
    fn move_job(
        &self,
        id: &str,
        next: impl FnOnce(&JobRow) -> JobState,
    ) -> Result<(), HandheldError> {
        self.store.write(|tx| {
            let job = store::job(tx, id)?
                .filter(|job| matches!(job.state, JobState::Waiting | JobState::Printing))
                .ok_or_else(|| HandheldError::local(codes::NOT_FOUND))?;
            store::set_job_state(tx, id, next(&job))
        })
    }

    pub(crate) async fn print_starting(&self, id: &str) -> Result<(), HandheldError> {
        let job = self
            .store
            .read(|db| store::job(db, id))?
            .filter(|job| matches!(job.state, JobState::Waiting | JobState::Printing))
            .ok_or_else(|| HandheldError::local(codes::NOT_FOUND))?;
        if let Some(event_id) = job.event_id
            && self.is_printed_at_till(event_id).await?
        {
            self.move_job(id, |_| JobState::Acked)?;
            return Err(HandheldError::local(local::PRINT_ALREADY_DONE));
        }
        self.move_job(id, |_| JobState::Printing)
    }

    /// Reserve the original of a sale at the till, unless it came out there.
    async fn is_printed_at_till(&self, event_id: i64) -> Result<bool, HandheldError> {
        let _guard = self.claiming.lock().await;
        lock(&self.releases).remove(&event_id);
        let request = Request::post(format!("/tickets/{event_id}/claim"), &Ack {})?;
        match self.call::<TicketClaimReply>(request).await {
            Ok(reply) => Ok(reply.already_printed),
            Err(error) if error.code() == Some(codes::NOT_FOUND) => {
                // Another till, or paired again: nobody else has the ticket.
                tracing::error!(event_id, "the till does not know this ticket");
                Ok(false)
            }
            Err(error) => Err(error),
        }
    }

    /// Give a claimed original back to the till, which can print it at once.
    /// Not kept over a restart: the claim ends by itself after two minutes.
    pub(crate) async fn release_ticket(&self, event_id: i64) -> Result<(), HandheldError> {
        let _guard = self.claiming.lock().await;
        // Claimed again meanwhile.
        if !lock(&self.releases).contains(&event_id) {
            return Ok(());
        }
        let request = Request::post(format!("/tickets/{event_id}/release"), &Ack {})?;
        match self.call::<Ack>(request).await {
            Err(HandheldError::Offline) => return Err(HandheldError::Offline),
            Err(error) => tracing::warn!(event_id, %error, "claim of a ticket not released"),
            Ok(Ack {}) => {}
        }
        lock(&self.releases).remove(&event_id);
        Ok(())
    }

    pub(crate) fn print_done(&self, id: &str) -> Result<(), HandheldError> {
        self.move_job(id, |job| {
            if job.event_id.is_some() {
                JobState::Printed
            } else {
                // Nobody waits to hear of it.
                JobState::Acked
            }
        })?;
        self.wake_reports.notify_one();
        Ok(())
    }

    pub(crate) fn print_failed(&self, id: &str, code: &str) -> Result<(), HandheldError> {
        tracing::warn!(job = id, code, "print failed");
        let mut claimed = None;
        self.move_job(id, |job| {
            claimed = job.event_id;
            JobState::Waiting
        })?;
        if let Some(event_id) = claimed {
            lock(&self.releases).insert(event_id);
            self.wake_reports.notify_one();
        }
        Ok(())
    }

    /// Tell the till that a VAT ticket came out.
    pub(crate) async fn acknowledge_print(
        &self,
        id: &str,
        event_id: i64,
        printed_at: String,
    ) -> Result<(), HandheldError> {
        let request = Request::post(
            format!("/tickets/{event_id}/printed"),
            &PrintedRequest { printed_at },
        )?;
        match self.call::<Ack>(request).await {
            Ok(Ack {}) => {}
            Err(error) if error.code() == Some(codes::NOT_FOUND) => {
                tracing::error!(event_id, "the till does not know this ticket");
            }
            Err(error) => return Err(error),
        }
        self.store
            .write(|tx| store::set_job_state(tx, id, JobState::Acked))
    }
}
