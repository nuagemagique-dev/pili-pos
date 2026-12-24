//! The loops that run without being asked: the long-poll, the results and
//! print confirmations the till still needs, the unconfirmed drafts.

use std::collections::HashMap;
use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use chrono::Utc;
use pos_lan_types::ChangesReply;
use tokio::time::{Instant, sleep, sleep_until};

use crate::core::{Core, lock};
use crate::error::HandheldError;
use crate::payments::Upkeep;
use crate::store;
use crate::till::{Patience, Request, Timings};
use crate::types::ClientEvent;

/// Start every loop. They end when the client is closed.
pub(crate) fn start(core: &Arc<Core>, runtime: &tokio::runtime::Handle) {
    supervise(core, runtime, "changes", changes);
    supervise(core, runtime, "upkeep", upkeep);
    supervise(core, runtime, "resend", resend);
}

/// Run a loop, and run it again should it panic: a payment must still be
/// reported.
fn supervise<F>(
    core: &Arc<Core>,
    runtime: &tokio::runtime::Handle,
    name: &'static str,
    run: fn(Arc<Core>) -> F,
) where
    F: Future<Output = ()> + Send + 'static,
{
    let core = Arc::clone(core);
    let closed = core.closed.clone();
    runtime.spawn(async move {
        loop {
            let mut task = tokio::spawn(run(Arc::clone(&core)));
            tokio::select! {
                _ = &mut task => tracing::error!(name, "background loop failed, starting again"),
                () = closed.cancelled() => {
                    task.abort();
                    return;
                }
            }
            sleep(Duration::from_secs(1)).await;
        }
    });
}

/// At most four polls per second, also when the till answers at once.
const CHANGES_SPACING: Duration = Duration::from_millis(250);

/// The long-poll: what changed at the till, and whether it answers.
async fn changes(core: Arc<Core>) {
    let mut link = core.link.subscribe();
    let mut last: Option<ChangesReply> = None;
    // `None` before the first answer or failure.
    let mut online: Option<bool> = None;
    let mut failures = 0;
    loop {
        if link.borrow_and_update().is_none() {
            last = None;
            online = None;
            if link.changed().await.is_err() {
                return;
            }
            continue;
        }
        let started = Instant::now();
        let mut request = Request::get("/changes").patience(Patience::Changes);
        // The till holds a poll whose revisions are its own. After a failure
        // ask without them: the answer comes at once and tells that the till
        // is back, with what a lost answer said.
        if let Some(last) = last.as_ref().filter(|_| online == Some(true)) {
            request = request
                .query("tables", &last.tables_rev)
                .query("menu", &last.menu_rev);
        }
        let result = tokio::select! {
            result = core.call::<ChangesReply>(request) => result,
            // Another till, or none.
            _ = link.changed() => {
                last = None;
                online = None;
                link.mark_changed();
                continue;
            }
            // Ask again on a new connection: this one may be dead. Without an
            // answer yet the poll is already the check.
            () = core.check_link.notified(), if online == Some(true) => {
                online = None;
                Err(HandheldError::Closed)
            }
        };
        match result {
            Ok(reply) => {
                failures = 0;
                announce(&core, last.as_ref(), online, &reply);
                online = Some(true);
                last = Some(reply);
                sleep_until(started + CHANGES_SPACING).await;
            }
            // Only this loop's own mark for "ask again".
            Err(HandheldError::Closed) => sleep(CHANGES_SPACING).await,
            Err(error) => {
                if online != Some(false) {
                    tracing::warn!(%error, "till not reachable");
                    online = Some(false);
                    core.events.push(ClientEvent::Link {
                        online: false,
                        fdm_connected: false,
                        training: last.as_ref().is_some_and(|l| l.training),
                    });
                }
                let factor = [1, 2, 4, 5].get(failures).copied().unwrap_or(5);
                failures += 1;
                tokio::select! {
                    () = sleep(core.timings.reconnect * factor) => {}
                    _ = link.changed() => link.mark_changed(),
                }
            }
        }
    }
}

fn announce(core: &Core, last: Option<&ChangesReply>, online: Option<bool>, now: &ChangesReply) {
    if last.is_none_or(|l| l.tables_rev != now.tables_rev) {
        core.events.push(ClientEvent::TablesChanged);
    }
    *lock(&core.menu_rev) = Some(now.menu_rev.clone());
    let menu_is_old = lock(&core.menu)
        .as_ref()
        .is_none_or(|menu| menu.menu_rev != now.menu_rev);
    if menu_is_old && last.is_none_or(|l| l.menu_rev != now.menu_rev) {
        core.events.push(ClientEvent::MenuChanged);
    }
    let same =
        |l: &ChangesReply| l.fdm_connected == now.fdm_connected && l.training == now.training;
    if online != Some(true) || !last.is_some_and(same) {
        core.events.push(ClientEvent::Link {
            online: true,
            fdm_connected: now.fdm_connected,
            training: now.training,
        });
    }
    if online != Some(true) {
        // Back again: do not wait for the next try.
        core.wake_reports.notify_one();
        core.wake_sends.notify_one();
    }
}

/// When to try something again: 2, 4, 8 … 30 s.
struct Retry {
    next: Instant,
    delay: Duration,
}

impl Retry {
    fn after(previous: Option<&Self>, timings: &Timings) -> Self {
        let delay = previous.map_or(timings.retry_first, |p| {
            (p.delay * 2).min(timings.retry_max)
        });
        Self {
            next: Instant::now() + delay,
            delay,
        }
    }
}

enum Task {
    Report(String),
    Watch(String),
    Acknowledge {
        job: String,
        event_id: i64,
        printed_at: String,
    },
    Release(i64),
}

impl Task {
    /// A result to send is another task than the same payment watched.
    fn key(&self) -> String {
        match self {
            Self::Report(reference) => format!("report {reference}"),
            Self::Watch(reference) => format!("watch {reference}"),
            Self::Acknowledge { job, .. } => format!("ack {job}"),
            Self::Release(event_id) => format!("release {event_id}"),
        }
    }
}

fn tasks(core: &Core) -> Result<Vec<Task>, HandheldError> {
    let now = Utc::now();
    let releases: Vec<Task> = lock(&core.releases)
        .iter()
        .map(|id| Task::Release(*id))
        .collect();
    core.store.read(|db| {
        let payments = store::payments(db)?
            .into_iter()
            .filter_map(|row| match row.upkeep(now) {
                Upkeep::Nothing => None,
                Upkeep::Report => Some(Task::Report(row.reference)),
                Upkeep::Watch => Some(Task::Watch(row.reference)),
            });
        let printed =
            store::jobs_to_acknowledge(db)?
                .into_iter()
                .map(|(job, event_id, printed_at)| Task::Acknowledge {
                    job,
                    event_id,
                    printed_at,
                });
        Ok(payments.chain(printed).chain(releases).collect())
    })
}

/// Tell the till every result and printed ticket until it has them.
async fn upkeep(core: Arc<Core>) {
    let mut link = core.link.subscribe();
    let mut retries: HashMap<String, Retry> = HashMap::new();
    loop {
        if link.borrow_and_update().is_none() {
            retries.clear();
            if link.changed().await.is_err() {
                return;
            }
            continue;
        }
        let due = tasks(&core).unwrap_or_default();
        retries.retain(|key, _| due.iter().any(|task| task.key() == *key));
        for task in due {
            let key = task.key();
            if retries.get(&key).is_some_and(|r| r.next > Instant::now()) {
                continue;
            }
            let result = match &task {
                Task::Report(reference) => core.report(reference).await,
                Task::Watch(reference) => core.watch(reference).await,
                Task::Release(event_id) => core.release_ticket(*event_id).await,
                Task::Acknowledge {
                    job,
                    event_id,
                    printed_at,
                } => {
                    core.acknowledge_print(job, *event_id, printed_at.clone())
                        .await
                }
            };
            if let Err(error) = result {
                tracing::info!(task = %key, %error, "again later");
            }
            // Also after a success: "pending" and a watched payment are
            // asked for again. A finished task leaves the map above.
            let retry = match task {
                Task::Watch(_) => Retry {
                    next: Instant::now() + core.timings.retry_max,
                    delay: core.timings.retry_max,
                },
                _ => Retry::after(retries.get(&key), &core.timings),
            };
            retries.insert(key, retry);
        }
        let wake = async {
            match retries.values().map(|r| r.next).min() {
                Some(next) => sleep_until(next).await,
                None => std::future::pending().await,
            }
        };
        tokio::select! {
            () = wake => {}
            // Something new, or the till is back: everything is due now.
            () = core.wake_reports.notified() => retries.clear(),
            _ = link.changed() => link.mark_changed(),
        }
    }
}

/// Resend the unconfirmed drafts, while somebody is logged in.
async fn resend(core: Arc<Core>) {
    loop {
        let waiting = if core.till().is_ok() && core.session().is_ok() {
            core.drafts_to_resend().unwrap_or_default()
        } else {
            Vec::new()
        };
        for table in &waiting {
            if let Err(error) = core.resend(*table).await {
                tracing::error!(table, %error, "resend");
            }
        }
        let pause = async {
            if waiting.is_empty() {
                std::future::pending::<()>().await;
            }
            sleep(core.timings.resend_every).await;
        };
        tokio::select! {
            () = pause => {}
            () = core.wake_sends.notified() => {}
        }
    }
}
