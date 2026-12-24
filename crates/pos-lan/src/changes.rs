//! The long poll: `GET /changes` waits until something a handheld shows
//! has changed at the till.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::Duration;

use pos_engine::Engine;
use pos_engine::commands::handheld::{self, Caller, LiveState};
use pos_lan_types::{ChangesReply, ErrorBody};
use rusqlite::{Connection, OpenFlags};
use serde::Deserialize;
use tokio::sync::watch;
use tokio::time::{Instant, sleep_until, timeout_at};
use tokio_util::sync::CancellationToken;

use crate::routes::{blocking, internal};

/// How often the database is looked at while a poll waits.
const LOOK_EVERY: Duration = Duration::from_millis(200);

/// What the client has. Nothing: it wants an answer at once.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Known {
    tables: Option<String>,
    menu: Option<String>,
}

/// The two flags of a [`ChangesReply`] that have no revision.
type Flags = (bool, bool);

pub(crate) struct Changes {
    /// Moves when the till may have changed.
    moved: watch::Sender<()>,
    /// The flags each device was told last: the client does not send them.
    told: Mutex<HashMap<i64, Flags>>,
    hold: Duration,
    stopping: CancellationToken,
}

impl Changes {
    pub(crate) fn new(hold: Duration, stopping: CancellationToken) -> Self {
        Self {
            moved: watch::Sender::new(()),
            told: Mutex::default(),
            hold,
            stopping,
        }
    }

    /// Answer when the till has something else than `known`, after `hold` or
    /// when the server stops.
    pub(crate) async fn poll(
        &self,
        engine: Weak<Engine>,
        caller: Caller,
        known: Known,
        authenticate: impl Fn(&Engine) -> Result<Caller, ErrorBody> + Clone + Send + 'static,
    ) -> Result<ChangesReply, ErrorBody> {
        let device = caller.device_id();
        let until = Instant::now() + self.hold;
        // Before the first look: what changes from here on is not missed.
        let mut moved = self.moved.subscribe();
        loop {
            moved.mark_unchanged();
            // No strong reference while waiting: the engine must be able to
            // close.
            let Some(engine) = engine.upgrade() else {
                return Err(internal("the till is closing"));
            };
            let authenticate = authenticate.clone();
            let now = blocking(engine, move |engine| {
                // Revoked or switched off meanwhile.
                authenticate(engine)?;
                handheld::changes(engine)
            })
            .await?;
            let flags = (now.fdm_connected, now.training);
            let told = self.told().get(&device).copied();
            let same = known.tables.as_ref() == Some(&now.tables_rev)
                && known.menu.as_ref() == Some(&now.menu_rev)
                && told == Some(flags);
            if same {
                let woken = tokio::select! {
                    woken = timeout_at(until, moved.changed()) => woken.is_ok(),
                    () = self.stopping.cancelled() => false,
                };
                if woken {
                    continue;
                }
            }
            self.told().insert(device, flags);
            return Ok(now);
        }
    }

    fn told(&self) -> std::sync::MutexGuard<'_, HashMap<i64, Flags>> {
        self.told.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Look at the till while a poll waits, until the server stops.
    /// `PRAGMA data_version` tells whether another connection wrote; what no
    /// table holds is compared itself.
    pub(crate) async fn watch(self: Arc<Self>, engine: Weak<Engine>, database: Connection) {
        let mut last: Option<(i64, LiveState)> = None;
        let mut next = Instant::now();
        loop {
            next += LOOK_EVERY;
            tokio::select! {
                () = sleep_until(next) => {}
                () = self.stopping.cancelled() => return,
            }
            // After a pause of the machine: no burst.
            next = next.max(Instant::now());
            if self.moved.receiver_count() == 0 {
                continue;
            }
            let Some(engine) = engine.upgrade() else {
                return;
            };
            // Reads one page header in memory: not worth a thread.
            let version = database.query_row("PRAGMA data_version", [], |r| r.get(0));
            let seen = match version {
                Ok(version) => Some((version, handheld::live_state(&engine))),
                Err(error) => {
                    tracing::warn!(%error, "till database not watched");
                    // Unknown: let the polls look themselves.
                    None
                }
            };
            if seen.is_none() || seen != last {
                last = seen;
                self.moved.send_replace(());
            }
        }
    }
}

/// The server's own read connection: `data_version` counts the writes of the
/// others.
pub(crate) fn open_reader(engine: &Engine) -> rusqlite::Result<Connection> {
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let reader = Connection::open_with_flags(&engine.paths.db, flags)?;
    reader.busy_timeout(Duration::from_millis(100))?;
    Ok(reader)
}
