//! The event stream: engine events reach Kotlin through a broadcast channel and an
//! [`EventStream`] object whose `next()` is awaited in a coroutine.

use std::sync::Arc;

use pos_engine::{EngineEvent, EventSink};
use tokio::sync::broadcast;
use tokio::sync::broadcast::error::RecvError;

use crate::convert;
use crate::error::PosError;
use crate::records::common::{
    CallbackEvent, FdmHealth, IdleLockWarning, PresenceFailed, PresenceRegistered, SessionLocked,
    SignMessages,
};
use crate::records::scale::ScaleProgress;

/// What the UI is told outside a command call: one variant per engine topic, plus the stream's own
/// `Resync` marker (PD57). The payloads are the records of `records::common`.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, uniffi::Enum)]
pub enum PosEvent {
    /// Topic `fdm-sign-messages`: the warnings and informations the FDM attached to a signed event.
    FdmSignMessages { messages: SignMessages },
    /// Topic `fdm-status`: the FDM status monitor checked the FDM.
    FdmStatus { health: FdmHealth },
    /// Topic `session-locked`: the session was locked, the UI goes to the login screen.
    SessionLocked { locked: SessionLocked },
    /// Topic `idle-lock-warning`: the idle lock is near, or the operator was active again.
    IdleLockWarning { warning: IdleLockWarning },
    /// Topic `presence-failed`: the clock-in queued by a login was not registered.
    PresenceFailed { failure: PresenceFailed },
    /// Topic `presence-registered`: the clock-in queued by a login was registered.
    PresenceRegistered { registered: PresenceRegistered },
    /// Topic `scale-progress`: where the weighing in progress stands.
    ScaleProgress { progress: ScaleProgress },
    /// Topic `webshop-order-received`: an online order arrived.
    WebshopOrderReceived { event: CallbackEvent },
    /// Topic `webshop-order-updated`: an online order changed.
    WebshopOrderUpdated { event: CallbackEvent },
    /// Topic `menu-changed`: a menu sync pass wrote the menu. `applied`: the dashboard changes it
    /// wrote (the open menu editor shows its notice only when not 0); `sold_out`: the dashboard
    /// sold-outs it took (the grid refreshes its marks, nothing else). The UIs re-fetch the menu.
    MenuChanged { applied: i64, sold_out: i64 },
    /// The receiver lagged and `missed` events were dropped, or an event payload could not be
    /// converted: the UI must re-fetch its state.
    Resync { missed: i64 },
}

impl PosEvent {
    /// The engine's topic string of this event (`"resync"` for [`PosEvent::Resync`], which has no
    /// engine topic). For tests and logs; not exported.
    pub fn topic(&self) -> &'static str {
        match self {
            PosEvent::FdmSignMessages { .. } => "fdm-sign-messages",
            PosEvent::FdmStatus { .. } => "fdm-status",
            PosEvent::SessionLocked { .. } => "session-locked",
            PosEvent::IdleLockWarning { .. } => "idle-lock-warning",
            PosEvent::PresenceFailed { .. } => "presence-failed",
            PosEvent::PresenceRegistered { .. } => "presence-registered",
            PosEvent::ScaleProgress { .. } => "scale-progress",
            PosEvent::WebshopOrderReceived { .. } => "webshop-order-received",
            PosEvent::WebshopOrderUpdated { .. } => "webshop-order-updated",
            PosEvent::MenuChanged { .. } => "menu-changed",
            PosEvent::Resync { .. } => "resync",
        }
    }
}

/// Convert every payload; the first failure is the caller's to handle.
fn convert_event(event: EngineEvent) -> Result<PosEvent, PosError> {
    Ok(match event {
        EngineEvent::FdmSignMessages(m) => PosEvent::FdmSignMessages {
            messages: convert::out(&m)?,
        },
        EngineEvent::FdmStatus(h) => PosEvent::FdmStatus {
            health: convert::out(&h)?,
        },
        EngineEvent::SessionLocked(l) => PosEvent::SessionLocked {
            locked: convert::out(&l)?,
        },
        EngineEvent::IdleLockWarning(w) => PosEvent::IdleLockWarning {
            warning: convert::out(&w)?,
        },
        EngineEvent::PresenceFailed(f) => PosEvent::PresenceFailed {
            failure: convert::out(&f)?,
        },
        EngineEvent::PresenceRegistered(r) => PosEvent::PresenceRegistered {
            registered: convert::out(&r)?,
        },
        EngineEvent::ScaleProgress(p) => PosEvent::ScaleProgress {
            progress: convert::out(&p)?,
        },
        EngineEvent::MenuChanged(m) => PosEvent::MenuChanged {
            applied: i64::try_from(m.applied).unwrap_or(i64::MAX),
            sold_out: i64::try_from(m.sold_out).unwrap_or(i64::MAX),
        },
        EngineEvent::WebshopOrderReceived(e) => PosEvent::WebshopOrderReceived {
            event: CallbackEvent::from_engine(&e)?,
        },
        EngineEvent::WebshopOrderUpdated(e) => PosEvent::WebshopOrderUpdated {
            event: CallbackEvent::from_engine(&e)?,
        },
    })
}

/// The FFI form of an engine event. A payload that fails conversion is logged and replaced by
/// `Resync { missed: 1 }` (PD57), so the UI re-fetches instead of missing the change silently.
pub fn from_engine(event: EngineEvent) -> PosEvent {
    let topic = event.topic();
    or_resync(topic, convert_event(event))
}

/// A converted event, or the resync that stands for one that could not be converted.
fn or_resync(topic: &str, converted: Result<PosEvent, PosError>) -> PosEvent {
    match converted {
        Ok(event) => event,
        Err(err) => {
            tracing::error!(topic, error = %err, "event payload not convertible: asking for a resync");
            PosEvent::Resync { missed: 1 }
        }
    }
}

/// The engine's [`EventSink`]: converts and broadcasts. It never blocks.
pub struct FfiSink {
    pub(crate) tx: broadcast::Sender<PosEvent>,
}

impl FfiSink {
    /// A sink on a channel of its own with one subscriber already on it. For tests outside this
    /// crate that plug the sink into an engine state they build themselves.
    #[doc(hidden)]
    pub fn with_stream(capacity: usize) -> (Arc<FfiSink>, Arc<EventStream>) {
        let (tx, rx) = broadcast::channel(capacity);
        (Arc::new(FfiSink { tx }), EventStream::new(rx))
    }
}

impl std::fmt::Debug for FfiSink {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FfiSink")
            .field("subscribers", &self.tx.receiver_count())
            .finish()
    }
}

impl EventSink for FfiSink {
    fn emit(&self, event: EngineEvent) {
        // No receiver is not an error: nobody is listening yet.
        let _ = self.tx.send(from_engine(event));
    }
}

/// One subscriber's view of the events. Kotlin: `EventStream.next()` (suspend) until it answers
/// `null`, which means the engine is gone.
#[derive(uniffi::Object)]
pub struct EventStream {
    rx: tokio::sync::Mutex<broadcast::Receiver<PosEvent>>,
}

impl std::fmt::Debug for EventStream {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EventStream").finish_non_exhaustive()
    }
}

impl EventStream {
    pub(crate) fn new(rx: broadcast::Receiver<PosEvent>) -> Arc<Self> {
        Arc::new(Self {
            rx: tokio::sync::Mutex::new(rx),
        })
    }
}

#[uniffi::export]
impl EventStream {
    /// The next event; `None` when the engine is gone (channel closed). On lag it answers
    /// `Resync { missed }`, after which the stream continues from the oldest retained event.
    pub async fn next(&self) -> Option<PosEvent> {
        let mut rx = self.rx.lock().await;
        match rx.recv().await {
            Ok(event) => Some(event),
            Err(RecvError::Lagged(missed)) => Some(PosEvent::Resync {
                missed: i64::try_from(missed).unwrap_or(i64::MAX),
            }),
            Err(RecvError::Closed) => None,
        }
    }
}

#[cfg(test)]
pub(crate) fn publish_for_tests(engine: &crate::core::PosEngine, event: PosEvent) {
    let tx = engine.events_tx_for_tests().expect("engine still open");
    let _ = tx.send(event);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_conversion_failure_becomes_a_resync() {
        let failed = Err(PosError::internal("contract: SignMessages: broken"));
        assert_eq!(
            or_resync("fdm-sign-messages", failed),
            PosEvent::Resync { missed: 1 }
        );
    }

    #[test]
    fn a_converted_event_is_kept() {
        let kept = or_resync("x", Ok(PosEvent::Resync { missed: 9 }));
        assert_eq!(kept, PosEvent::Resync { missed: 9 });
    }

    #[test]
    fn a_menu_change_keeps_its_counts() {
        let event = from_engine(EngineEvent::MenuChanged(pos_engine::events::MenuChanged {
            applied: 0,
            sold_out: 2,
        }));
        assert_eq!(
            event,
            PosEvent::MenuChanged {
                applied: 0,
                sold_out: 2
            }
        );
        assert_eq!(event.topic(), "menu-changed");
    }
}
