//! [`HandheldClient`], the object Kotlin holds.
//!
//! It owns its Tokio runtime. An async method spawns its work there and
//! awaits the join handle (never `async_runtime = "tokio"`): when the Kotlin
//! coroutine is cancelled only the handle is dropped, the work, with every
//! state it writes down, still ends. The database writes are a few rows and
//! run on the runtime's own threads. The methods that are not async write to
//! the disk before they return: call them on `Dispatchers.IO`.

use std::collections::HashMap;
use std::future::Future;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::sync::Arc;

use pos_lan_types::codes;
use tokio::runtime::Runtime;
use tokio::sync::oneshot;

use crate::background;
use crate::core::Core;
use crate::error::{HandheldError, SecretStore, local};
use crate::store::Store;
use crate::till::Timings;
use crate::types::{
    AppLaunch, ClientEvent, DeviceInfo, DraftView, MenuView, NewLine, PaymentView, Phase, PrintJob,
    SendView, StaffMember, StatusView, TableView, TablesView, UserView,
};

/// The client of one paired till. One object per data directory: a second
/// `open` is refused with `storage` while the first one lives.
#[derive(uniffi::Object)]
pub struct HandheldClient {
    core: Arc<Core>,
    /// `Option` so that `drop` can end it without waiting: dropping a
    /// `Runtime` inside an async context panics.
    runtime: Option<Runtime>,
}

impl std::fmt::Debug for HandheldClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HandheldClient")
            .field("closed", &self.core.closed.is_cancelled())
            .finish_non_exhaustive()
    }
}

impl Drop for HandheldClient {
    fn drop(&mut self) {
        self.core.closed.cancel();
        if let Some(runtime) = self.runtime.take() {
            runtime.shutdown_background();
        }
    }
}

/// A bug: Kotlin gets `internal` like any other error, the panic itself is
/// in the log of the panic hook.
fn panicked(what: &str) -> HandheldError {
    tracing::error!(what, "panic in the client core");
    HandheldError::local(codes::INTERNAL)
}

impl HandheldClient {
    /// [`HandheldClient::open`] with other delays, for the tests.
    #[doc(hidden)]
    pub fn open_with(
        data_dir: &str,
        secrets: Arc<dyn SecretStore>,
        info: DeviceInfo,
        timings: Timings,
    ) -> Result<Arc<Self>, HandheldError> {
        let failed = |what: &str, error: &dyn std::fmt::Display| {
            tracing::error!(%error, what);
            HandheldError::local(local::STORAGE)
        };
        let dir = Path::new(data_dir);
        if !dir.is_absolute() {
            return Err(failed("data directory", &"not an absolute path"));
        }
        let core = Core::open(Store::open(dir)?, secrets, info, timings)?;
        core.recover_payments()?;
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("pos-handheld")
            .enable_all()
            .build()
            .map_err(|error| failed("runtime", &error))?;
        let core = Arc::new(core);
        background::start(&core, runtime.handle());
        Ok(Arc::new(Self {
            core,
            runtime: Some(runtime),
        }))
    }

    /// Run `work` on the client's runtime, to its end whatever happens to the
    /// caller.
    async fn run<T, F, Fut>(&self, work: F) -> Result<T, HandheldError>
    where
        F: FnOnce(Arc<Core>) -> Fut,
        Fut: Future<Output = Result<T, HandheldError>> + Send + 'static,
        T: Send + 'static,
    {
        let runtime = self.runtime.as_ref().ok_or(HandheldError::Closed)?;
        if self.core.closed.is_cancelled() {
            return Err(HandheldError::Closed);
        }
        let task = work(Arc::clone(&self.core));
        match runtime.spawn(task).await {
            Ok(result) => result,
            Err(error) if error.is_panic() => Err(panicked("async call")),
            Err(_) => Err(HandheldError::Closed),
        }
    }

    /// The same for a call that only touches this device.
    fn now<T>(
        &self,
        work: impl FnOnce(&Core) -> Result<T, HandheldError>,
    ) -> Result<T, HandheldError> {
        if self.core.closed.is_cancelled() {
            return Err(HandheldError::Closed);
        }
        catch_unwind(AssertUnwindSafe(|| work(&self.core)))
            .unwrap_or_else(|_| Err(panicked("call")))
    }
}

#[uniffi::export]
#[expect(
    clippy::needless_pass_by_value,
    reason = "UniFFI hands over owned values: the signatures are the contract"
)]
impl HandheldClient {
    /// Open the client on the app's data directory and start its background
    /// loops. A payment that was running when the app died comes back as
    /// `NeedsRecovery`, or `NotCharged` when its app was never opened.
    #[uniffi::constructor]
    pub fn open(
        data_dir: String,
        secrets: Arc<dyn SecretStore>,
        info: DeviceInfo,
    ) -> Result<Arc<Self>, HandheldError> {
        catch_unwind(AssertUnwindSafe(|| {
            Self::open_with(&data_dir, secrets, info, Timings::default())
        }))
        .unwrap_or_else(|_| Err(panicked("open")))
    }

    /// End the loops and `next_event` (`Closed`); every later call is
    /// `Closed`. The directory can be opened again once the object is gone.
    pub fn shutdown(&self) {
        self.core.closed.cancel();
    }

    pub fn phase(&self) -> Phase {
        self.core.phase()
    }

    /// Waits for the next event. One consumer. `Closed` is the last one.
    pub async fn next_event(&self) -> ClientEvent {
        self.core.events.next(&self.core.closed).await
    }

    /// Pair with the till whose QR code was scanned. `typed_hardware_id`
    /// counts only when the device gave none.
    pub async fn pair(
        &self,
        qr_text: String,
        typed_hardware_id: Option<String>,
    ) -> Result<(), HandheldError> {
        self.run(|core| async move { core.pair(qr_text, typed_hardware_id).await })
            .await
    }

    /// Refused with `payment_open` while the till waits for a payment's
    /// result. The drafts are lost.
    pub async fn forget_till(&self) -> Result<(), HandheldError> {
        self.run(|core| async move { core.forget_till() }).await
    }

    /// The till's state and payment provider, and this device's names.
    pub async fn status(&self) -> Result<StatusView, HandheldError> {
        self.run(|core| async move { core.status().await }).await
    }

    pub async fn staff(&self) -> Result<Vec<StaffMember>, HandheldError> {
        self.run(|core| async move { core.staff().await }).await
    }

    pub async fn login(&self, staff_id: String, pin: String) -> Result<UserView, HandheldError> {
        self.run(|core| async move { core.login(staff_id, pin).await })
            .await
    }

    /// Locks this device at once, also when the till does not answer.
    pub async fn logout(&self) -> Result<(), HandheldError> {
        let (locked, is_locked) = oneshot::channel();
        // The work goes on when nobody waits: the till is told meanwhile.
        let told = self.run(|core| async move {
            let session = core.logout();
            let _ = locked.send(());
            core.tell_logout(session).await;
            Ok(())
        });
        tokio::select! {
            result = told => result,
            _ = is_locked => Ok(()),
        }
    }

    /// The menu: from this device while the till has no newer one, or does
    /// not answer (`stale`).
    pub async fn menu(&self) -> Result<MenuView, HandheldError> {
        self.run(|core| async move { core.menu().await }).await
    }

    pub async fn tables(&self) -> Result<TablesView, HandheldError> {
        self.run(|core| async move { core.tables().await }).await
    }

    /// The order, draft and unfinished payment of a table.
    pub async fn table(&self, number: i32) -> Result<TableView, HandheldError> {
        self.run(move |core| async move { core.table(number).await })
            .await
    }

    // ── Draft ──

    pub fn draft(&self, table: i32) -> Result<DraftView, HandheldError> {
        self.now(|core| core.draft(table))
    }

    /// Add a line, or raise the quantity of the same one. Checks the options
    /// against the menu of this device.
    pub fn draft_add(&self, table: i32, line: NewLine) -> Result<DraftView, HandheldError> {
        self.now(|core| core.draft_add(table, line))
    }

    /// 0 removes the line.
    pub fn draft_set_quantity(
        &self,
        table: i32,
        line_key: String,
        quantity: i32,
    ) -> Result<DraftView, HandheldError> {
        self.now(|core| core.draft_set_quantity(table, &line_key, quantity))
    }

    pub fn draft_set_note(
        &self,
        table: i32,
        line_key: String,
        note: Option<String>,
    ) -> Result<DraftView, HandheldError> {
        self.now(|core| core.draft_set_note(table, &line_key, note))
    }

    pub fn draft_clear(&self, table: i32) -> Result<(), HandheldError> {
        self.now(|core| core.draft_clear(table))
    }

    /// Send, or resend the same request if the last answer was lost. With an
    /// empty draft: have the lines signed that the FDM has not signed yet.
    ///
    /// On `Offline` the draft is `Unconfirmed` and is resent by itself for
    /// 5 minutes; `TablesChanged` tells when that ended.
    pub async fn draft_send(&self, table: i32) -> Result<SendView, HandheldError> {
        self.run(move |core| async move { core.draft_send(table).await })
            .await
    }

    /// Make an unconfirmed draft editable again. `draft_locked` when the till
    /// has the request.
    pub async fn draft_unlock(&self, table: i32) -> Result<DraftView, HandheldError> {
        self.run(move |core| async move { core.draft_unlock(table).await })
            .await
    }

    pub async fn pre_bill(&self, order_id: i64) -> Result<PrintJob, HandheldError> {
        self.run(move |core| async move { core.pre_bill(order_id).await })
            .await
    }

    // ── Payment ──

    /// Ask the till to accept a payment. `ReadyToLaunch`, or `Requested` when
    /// it did not answer: calling again asks for the same payment.
    pub async fn payment_start(
        &self,
        order_id: i64,
        expected_cents: i64,
    ) -> Result<PaymentView, HandheldError> {
        self.run(move |core| async move { core.payment_start(order_id, expected_cents).await })
            .await
    }

    /// Writes `Launched` down, then returns the launch: once per payment.
    /// Check first that the payment app is installed. When the till accepted
    /// more than a minute ago it is asked again before; on an error nothing
    /// was launched.
    pub async fn payment_launch(&self, reference: String) -> Result<AppLaunch, HandheldError> {
        self.run(move |core| async move { core.payment_launch(&reference).await })
            .await
    }

    /// The launch just handed out never opened. The charge goes to the
    /// recovery, never back to a new charge; a recovery uses up a try.
    pub async fn payment_not_opened(
        &self,
        reference: String,
    ) -> Result<PaymentView, HandheldError> {
        self.run(move |core| async move { core.payment_not_opened(&reference) })
            .await
    }

    /// The extras of the returned intent, `None` when there are none.
    pub async fn payment_answer(
        &self,
        reference: String,
        extras: Option<HashMap<String, String>>,
    ) -> Result<PaymentView, HandheldError> {
        self.run(move |core| async move { core.payment_answer(&reference, extras) })
            .await
    }

    /// The launch that asks what became of the payment. It never charges.
    pub fn payment_recover(&self, reference: String) -> Result<AppLaunch, HandheldError> {
        self.now(|core| core.payment_recover(&reference))
    }

    /// Only before the launch.
    pub async fn payment_give_up(&self, reference: String) -> Result<PaymentView, HandheldError> {
        self.run(move |core| async move { core.payment_give_up(&reference) })
            .await
    }

    /// One payment, finished or not, after `PaymentChanged`.
    pub fn payment(&self, reference: String) -> Result<PaymentView, HandheldError> {
        self.now(|core| core.payment(&reference))
    }

    /// The payments that are not finished, oldest first. One that the manager
    /// finishes at the till is listed for a day.
    pub fn open_payments(&self) -> Result<Vec<PaymentView>, HandheldError> {
        self.now(Core::open_payments)
    }

    // ── Printing ──

    /// What still has to be printed, oldest first.
    pub fn print_jobs(&self) -> Result<Vec<PrintJob>, HandheldError> {
        self.now(Core::print_jobs)
    }

    /// Before the first byte goes to the printer: print only after `Ok`. For
    /// a VAT ticket the till is asked first, so that it does not print the
    /// same original. `print_already_done`: the till printed it, the job is
    /// gone. `Offline`: the job waits.
    pub async fn print_starting(&self, job_id: String) -> Result<(), HandheldError> {
        self.run(move |core| async move { core.print_starting(&job_id).await })
            .await
    }

    /// The paper came out. The till is told about a VAT ticket.
    pub fn print_done(&self, job_id: String) -> Result<(), HandheldError> {
        self.now(|core| core.print_done(&job_id))
    }

    /// Nothing came out: the job waits again.
    pub fn print_failed(&self, job_id: String, code: String) -> Result<(), HandheldError> {
        self.now(|core| core.print_failed(&job_id, &code))
    }
}
