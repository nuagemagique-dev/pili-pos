//! The background loops of the engine: the automatic Z, the digital
//! ticket outbox, the nightly export, the presence worker, the idle
//! lock, the FDM status monitor and, with the `hubrise` feature, the
//! `HubRise` poller and outbox. The shell calls [`Engine::start_background`] once the runtime
//! is up and [`Engine::shutdown`] when it closes; the loops run on the
//! runtime the shell gives and report through the engine's
//! [`crate::events::EventSink`].

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use tokio::task::JoinHandle;
use tokio::time::Instant;

use crate::commands;
use crate::commands::session::{IdleLockWarning, LockReason, PresenceJob};
use crate::engine::Engine;
use crate::events::EngineEvent;
use crate::state::AppState;

/// The idle lock (PD35): locks the session once `timers.idle_lock` has
/// passed since the last activity (`SessionRules::touch`, called by
/// `user_activity` and by every login), through the same code as the
/// lock button with reason idle. Without a session, and after a lock,
/// it waits for the next touch instead of polling. Returns when the
/// shutdown token is cancelled.
///
/// `idle_warning_lead` before the lock it emits `idle-lock-warning`
/// with the time left (UX audit L4), and emits it again with no time
/// left when a touch or the end of the session cancels the warning.
pub async fn run_idle_lock(state: Arc<AppState>) {
    let rules = &state.session_rules;
    let lead = commands::session::idle_warning_lead(state.timers.idle_lock);
    // True while the UI has been told the lock is near.
    let mut warned = false;
    let announce = |lock_in: Option<Duration>| {
        state
            .events
            .emit(EngineEvent::IdleLockWarning(IdleLockWarning {
                lock_in_ms: lock_in.map(|d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX)),
            }));
    };
    loop {
        // Enable the wait before reading the clock: a touch between the
        // two would otherwise be lost.
        let mut touched = std::pin::pin!(rules.next_activity());
        touched.as_mut().enable();

        let session_open = state.session.lock().is_ok_and(|s| s.is_some());
        if !session_open {
            if warned {
                warned = false;
                announce(None);
            }
            tokio::select! {
                () = state.shutdown_token.cancelled() => return,
                () = &mut touched => continue,
            }
        }

        let deadline = rules.last_activity() + state.timers.idle_lock;
        let warn_at = deadline.checked_sub(lead).unwrap_or(deadline);
        let now = Instant::now();
        if now < warn_at {
            // A touch cancels a warning that was showing.
            if warned {
                warned = false;
                announce(None);
            }
            tokio::select! {
                () = state.shutdown_token.cancelled() => return,
                () = &mut touched => {}
                () = tokio::time::sleep_until(warn_at) => {}
            }
            // Re-read the clock: a touch moved the deadline, a sleep
            // that ran out leaves the warning below.
            continue;
        }
        if now < deadline {
            if !warned {
                warned = true;
                announce(Some(deadline - now));
            }
            tokio::select! {
                () = state.shutdown_token.cancelled() => return,
                () = &mut touched => {}
                () = tokio::time::sleep_until(deadline) => {}
            }
            continue;
        }

        // The lock event supersedes the warning: no "over" event.
        warned = false;
        tracing::info!("idle lock: locking the session");
        let locking = commands::session::lock(&state, LockReason::Idle);
        tokio::select! {
            () = state.shutdown_token.cancelled() => return,
            result = locking => {
                if let Err(e) = result {
                    tracing::warn!(%e, "idle lock failed");
                }
            }
        }
        // Whatever happened, wait for the next touch: a failed lock must
        // not spin on a deadline that already passed.
        tokio::select! {
            () = state.shutdown_token.cancelled() => return,
            () = &mut touched => {}
        }
    }
}

/// The FDM status monitor (PD36). While no session is open it waits and
/// sends nothing. A session that opens is checked at once; then it
/// waits `poll_delay(timers.fdm_poll, failures)` before each check, or
/// until an explicit check (`fdm_check_now`) or a session change makes it
/// recompute from now. When the session closes it stops polling.
/// Returns when the shutdown token is cancelled.
pub async fn run_fdm_monitor(state: Arc<AppState>) {
    let monitor = &state.fdm_monitor;
    let mut polling = false;
    loop {
        // Enable the waits before reading the session: a change between
        // the two would otherwise be lost (the permit would also keep it,
        // but a spurious pass costs nothing).
        let mut changed = std::pin::pin!(state.session_rules.session_changed());
        changed.as_mut().enable();
        let mut woken = std::pin::pin!(monitor.woken());
        woken.as_mut().enable();

        let session_open = state.session.lock().is_ok_and(|s| s.is_some());
        if !session_open {
            if polling {
                polling = false;
                monitor.clear_next_check();
            }
            tokio::select! {
                () = state.shutdown_token.cancelled() => return,
                () = &mut changed => continue,
            }
        }

        if !polling {
            // The session just opened: check at once, backoff restarted.
            polling = true;
            monitor.reset_failures();
            tokio::select! {
                () = state.shutdown_token.cancelled() => return,
                result = commands::fdm_monitor::check(&state, commands::fdm_monitor::Wake::No) => {
                    if let Err(e) = result {
                        tracing::warn!(%e, "FDM monitor check failed");
                    }
                }
            }
            continue;
        }

        let delay = commands::fdm_monitor::poll_delay(state.timers.fdm_poll, monitor.failures());
        tokio::select! {
            () = state.shutdown_token.cancelled() => return,
            () = &mut changed => {}
            () = &mut woken => {}
            () = tokio::time::sleep(delay) => {
                tokio::select! {
                    () = state.shutdown_token.cancelled() => return,
                    result = commands::fdm_monitor::check(&state, commands::fdm_monitor::Wake::No) => {
                        if let Err(e) = result {
                            tracing::warn!(%e, "FDM monitor check failed");
                        }
                    }
                }
            }
        }
    }
}

/// First and longest pause before a panicked worker starts again.
const RESTART_FIRST: Duration = Duration::from_secs(1);
const RESTART_MAX: Duration = Duration::from_secs(60);

/// Spawn on `rt` the worker loop `make` builds, and build it again
/// after a panic (logged, then 1 s, doubling to 60 s), so an
/// integration worker that panics does not stop silently for the rest
/// of the day. A loop that returns (the shutdown token) ends it; no
/// restart once `shutdown` is cancelled.
fn supervise<F, Fut>(
    rt: &tokio::runtime::Handle,
    name: &'static str,
    shutdown: tokio_util::sync::CancellationToken,
    make: F,
) -> JoinHandle<()>
where
    F: Fn() -> Fut + Send + 'static,
    Fut: std::future::Future<Output = ()> + Send + 'static,
{
    let inner = rt.clone();
    rt.spawn(async move {
        let mut pause = RESTART_FIRST;
        loop {
            match inner.spawn(make()).await {
                Err(e) if e.is_panic() => {
                    tracing::error!(worker = name, "background worker panicked, restarting");
                }
                // Returned (shutdown) or cancelled.
                _ => return,
            }
            tokio::select! {
                () = shutdown.cancelled() => return,
                () = tokio::time::sleep(pause) => {}
            }
            pause = (pause * 2).min(RESTART_MAX);
        }
    })
}

impl Engine {
    /// Spawn the loops on `rt`: all of them stop when
    /// [`Engine::shutdown`] cancels the shutdown token.
    #[expect(
        clippy::too_many_lines,
        reason = "spawns each background loop in turn; a helper per loop would only hide the list"
    )]
    pub fn start_background(&self, rt: &tokio::runtime::Handle) {
        let state = Arc::clone(self.state());
        let mut spawned: Vec<JoinHandle<()>> = Vec::new();

        // Automatic Z of a business day left open (producers FAQ
        // Q501c): at start-up, then every minute. A failure (FDM
        // unreachable) is retried on the next tick; meanwhile new
        // events wait (`commands::booking`).
        {
            let state = Arc::clone(&state);
            let ticks = Arc::clone(&self.ticks);
            let token = state.shutdown_token.clone();
            spawned.push(supervise(rt, "auto_z", token, move || {
                let state = Arc::clone(&state);
                let ticks = Arc::clone(&ticks);
                async move {
                    let mut tick = tokio::time::interval(state.timers.auto_z);
                    loop {
                        tokio::select! {
                            () = state.shutdown_token.cancelled() => return,
                            _ = tick.tick() => {
                                if let Err(e) = commands::report::close_overdue_day(&state).await {
                                    tracing::warn!(%e, "automatic Z not made yet");
                                }
                                ticks.auto_z.fetch_add(1, Ordering::SeqCst);
                            }
                        }
                    }
                }
            }));
        }

        // Digital ticket outbox: retries queued emails and clears
        // addresses after 72 h. Runs in every build; it does nothing
        // when no email client is configured.
        {
            let state = Arc::clone(&state);
            let ticks = Arc::clone(&self.ticks);
            let token = state.shutdown_token.clone();
            spawned.push(supervise(rt, "mail_outbox", token, move || {
                let state = Arc::clone(&state);
                let ticks = Arc::clone(&ticks);
                async move {
                    let mut tick = tokio::time::interval(state.timers.mail_outbox);
                    loop {
                        tokio::select! {
                            () = state.shutdown_token.cancelled() => return,
                            _ = tick.tick() => {
                                commands::delivery::run_outbox_once(&state).await;
                                // Names and phones of takeaways: cleared after 72 h, like
                                // an e-mail address (the number stays).
                                commands::takeaway::purge_contacts(&state);
                                // And the customer of a settled online order.
                                commands::webshop::purge_online_contacts(&state);
                                ticks.mail_outbox.fetch_add(1, Ordering::SeqCst);
                            }
                        }
                    }
                }
            }));
        }

        // Nightly export: one pass at start-up (it catches a Z made
        // before the last shutdown), then one at every
        // `timers.export_outbox` tick and at every wake-up (a real Z, the
        // run-now command). Spawned only when the configuration has a
        // usable `export` section, so a terminal without export runs the
        // same loops as before. A pass in flight is dropped at shutdown:
        // what it uploaded is already recorded, the rest is retried at the
        // next start.
        if state.export.is_enabled() {
            let state = Arc::clone(&state);
            let ticks = Arc::clone(&self.ticks);
            let token = state.shutdown_token.clone();
            spawned.push(supervise(rt, "export", token, move || {
                let state = Arc::clone(&state);
                let ticks = Arc::clone(&ticks);
                async move {
                    tokio::select! {
                        () = state.shutdown_token.cancelled() => return,
                        () = commands::export::run_startup_pass(&state) => {}
                    }
                    ticks.export_outbox.fetch_add(1, Ordering::SeqCst);
                    let period = state.timers.export_outbox;
                    let mut tick = tokio::time::interval_at(Instant::now() + period, period);
                    loop {
                        tokio::select! {
                            () = state.shutdown_token.cancelled() => return,
                            _ = tick.tick() => {}
                            () = state.export.woken() => {}
                        }
                        tokio::select! {
                            () = state.shutdown_token.cancelled() => return,
                            () = commands::export::run_pass(&state) => {}
                        }
                        ticks.export_outbox.fetch_add(1, Ordering::SeqCst);
                    }
                }
            }));
        }

        // Peppol delivery queue: one pass at start-up, then at every
        // `timers.peppol_outbox` tick and every wake-up (an invoice signed,
        // a parked delivery re-queued). Spawned only when the configuration
        // has a `peppol` section.
        if state.config.lock().is_ok_and(|c| c.peppol.is_some()) {
            let state = Arc::clone(&state);
            let ticks = Arc::clone(&self.ticks);
            let token = state.shutdown_token.clone();
            spawned.push(supervise(rt, "peppol_outbox", token, move || {
                let state = Arc::clone(&state);
                let ticks = Arc::clone(&ticks);
                async move {
                    let mut tick = tokio::time::interval(state.timers.peppol_outbox);
                    loop {
                        tokio::select! {
                            () = state.shutdown_token.cancelled() => return,
                            _ = tick.tick() => {}
                            () = state.peppol_wake.notified() => {}
                        }
                        // Never dropped mid-delivery: the pass checks the
                        // token between deliveries and finishes the one in
                        // flight (bounded by the submit timeout).
                        commands::peppol_queue::run_pass_until(
                            &state,
                            chrono::Utc::now(),
                            &state.shutdown_token,
                        )
                        .await;
                        ticks.peppol_outbox.fetch_add(1, Ordering::SeqCst);
                    }
                }
            }));
        }

        // Presence worker: signs the clock-ins that logins queue
        // (`commands::session`), one after another in arrival order, so
        // a login never waits for the FDM. The receiver is taken once:
        // a second start spawns nothing.
        if let Some(jobs) = state.session_rules.take_presence_jobs() {
            let jobs = Arc::new(tokio::sync::Mutex::new(jobs));
            let state = Arc::clone(&state);
            let token = state.shutdown_token.clone();
            spawned.push(supervise(rt, "presence", token, move || {
                let state = Arc::clone(&state);
                let jobs = Arc::clone(&jobs);
                async move {
                    let mut jobs = jobs.lock().await;
                    loop {
                        tokio::select! {
                            () = state.shutdown_token.cancelled() => return,
                            job = jobs.recv() => match job {
                                Some(PresenceJob::ClockIn(insz)) => {
                                    commands::social::clock_in_after_login(
                                        Arc::clone(&state),
                                        insz,
                                        None,
                                    )
                                    .await;
                                }
                                Some(PresenceJob::ClockInSince { insz, since }) => {
                                    commands::social::clock_in_after_login(
                                        Arc::clone(&state),
                                        insz,
                                        Some(since),
                                    )
                                    .await;
                                }
                                None => return,
                            },
                        }
                    }
                }
            }));
        }

        // The devices whose address changed: idle while they all answer.
        {
            let state = Arc::clone(&state);
            let token = state.shutdown_token.clone();
            spawned.push(supervise(rt, "network_devices", token, move || {
                commands::network_devices::run(Arc::clone(&state))
            }));
        }

        // Remote support time limit: ends a session past its 2 h even
        // when nobody opens a screen that asks for its status.
        {
            let state = Arc::clone(&state);
            let token = state.shutdown_token.clone();
            spawned.push(supervise(rt, "support_reap", token, move || {
                let state = Arc::clone(&state);
                async move {
                    let period = state.timers.support_reap;
                    let mut tick = tokio::time::interval_at(Instant::now() + period, period);
                    loop {
                        tokio::select! {
                            () = state.shutdown_token.cancelled() => return,
                            _ = tick.tick() => commands::support::reap_expired(&state),
                        }
                    }
                }
            }));
        }

        // The idle lock: waits for the activity clock, locks an
        // unattended session (`commands::session::lock`, reason idle).
        {
            let state = Arc::clone(&state);
            let token = state.shutdown_token.clone();
            spawned.push(supervise(rt, "idle_lock", token, move || {
                run_idle_lock(Arc::clone(&state))
            }));
        }

        // The FDM status monitor: polls while a session is open.
        {
            let state = Arc::clone(&state);
            let token = state.shutdown_token.clone();
            spawned.push(supervise(rt, "fdm_monitor", token, move || {
                run_fdm_monitor(Arc::clone(&state))
            }));
        }

        // The owner alerts: one cheap read of the settings per
        // tick while they are off (the default), no probe and no HTTP
        // request. It is spawned in every start so that switching the
        // alerts on in Settings works without a restart.
        {
            let state = Arc::clone(&state);
            let token = state.shutdown_token.clone();
            spawned.push(supervise(rt, "owner_alerts", token, move || {
                crate::alerts::run_owner_alerts(Arc::clone(&state))
            }));
        }

        // The pili-api order pull and status push; a build without the
        // `hubrise` feature has no background HTTP workers at all. Each
        // run_loop returns when the shutdown token is cancelled.
        #[cfg(feature = "hubrise")]
        {
            use std::sync::Arc;

            let poller_state = Arc::clone(&state);
            let poller_cancel = state.shutdown_token.clone();
            spawned.push(supervise(
                rt,
                "pili_api_poller",
                poller_cancel.clone(),
                move || {
                    let mut poller_ctx = commands::hubrise::poller_ctx(&poller_state);
                    let sink = Arc::clone(&poller_state.events);
                    poller_ctx.on_orders = Some(Arc::new(move |report| {
                        sink.emit(crate::events::event_for_pull(report));
                    }));
                    pos_pili_api::poller::run_loop(poller_ctx, poller_cancel.clone())
                },
            ));

            let outbox_state = Arc::clone(&state);
            let outbox_cancel = state.shutdown_token.clone();
            spawned.push(supervise(
                rt,
                "pili_api_outbox",
                outbox_cancel.clone(),
                move || {
                    let outbox_ctx = commands::hubrise::outbox_ctx(&outbox_state);
                    pos_pili_api::outbox::run_loop(outbox_ctx, outbox_cancel.clone())
                },
            ));
        }

        self.tasks
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .extend(spawned);
    }

    /// Stop the background loops: cancel the shutdown token. They finish
    /// on their own; [`Engine::take_background_tasks`] hands out the
    /// handles to wait for them.
    pub fn shutdown(&self) {
        self.shutdown_token.cancel();
    }

    /// The handles of the spawned loops, removed from the engine, so a
    /// test (or a shell that wants a clean exit) can await them.
    pub fn take_background_tasks(&self) -> Vec<JoinHandle<()>> {
        std::mem::take(
            &mut *self
                .tasks
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        )
    }

    /// How many automatic Z passes have completed (for tests).
    pub fn auto_z_passes(&self) -> u64 {
        self.ticks.auto_z.load(Ordering::SeqCst)
    }

    /// How many mail outbox passes have completed (for tests).
    pub fn mail_outbox_passes(&self) -> u64 {
        self.ticks.mail_outbox.load(Ordering::SeqCst)
    }

    /// How many Peppol queue passes have completed (for tests).
    pub fn peppol_outbox_passes(&self) -> u64 {
        self.ticks.peppol_outbox.load(Ordering::SeqCst)
    }

    /// How many export passes have completed (for tests).
    pub fn export_passes(&self) -> u64 {
        self.ticks.export_outbox.load(Ordering::SeqCst)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    #[tokio::test]
    async fn a_panicked_worker_starts_again_and_a_returned_one_does_not() {
        let runs = Arc::new(AtomicUsize::new(0));
        let count = Arc::clone(&runs);
        let token = tokio_util::sync::CancellationToken::new();
        let handle = supervise(
            &tokio::runtime::Handle::current(),
            "test",
            token,
            move || {
                let count = Arc::clone(&count);
                async move {
                    assert!(count.fetch_add(1, Ordering::SeqCst) > 0, "first run panics");
                }
            },
        );
        tokio::time::timeout(Duration::from_secs(5), handle)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(runs.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn no_restart_after_shutdown() {
        let runs = Arc::new(AtomicUsize::new(0));
        let count = Arc::clone(&runs);
        let token = tokio_util::sync::CancellationToken::new();
        token.cancel();
        let handle = supervise(
            &tokio::runtime::Handle::current(),
            "test",
            token,
            move || {
                let count = Arc::clone(&count);
                async move {
                    count.fetch_add(1, Ordering::SeqCst);
                    panic!("always");
                }
            },
        );
        tokio::time::timeout(Duration::from_secs(5), handle)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(runs.load(Ordering::SeqCst), 1);
    }
}
