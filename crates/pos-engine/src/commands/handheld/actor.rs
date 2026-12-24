//! Who asks, for an operation of a waiter handheld (plan D9).
//!
//! The engine has one session, the till's. A handheld's operation runs in
//! the scope of a task-local [`Actor`] instead: `access::operator` answers
//! its user and `signing_config` signs with its device, so every role check
//! holds and the till's session, active order and idle clock are untouched.
//! Outside [`run`] and [`run_sync`] there is no actor, and the engine does
//! what it always did. A task spawned inside a scope has none either.

use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};

use pos_core::config::PosConfig;
use pos_core::user::User;
use pos_db::handheld::DeviceRow;
use pos_fiscal::ticket::FiscalTicket;
use tokio::task::futures::TaskLocalFuture;

/// The user and the device of one operation.
#[derive(Debug)]
pub(crate) struct Actor {
    pub user: User,
    device_id: i64,
    hardware_id: String,
    /// The provisional bill signed for this device during the operation: it
    /// is printed on the handheld.
    pre_bill: Mutex<Option<FiscalTicket>>,
}

tokio::task_local! {
    static ACTOR: Arc<Actor>;
}

impl Actor {
    pub(super) fn new(user: User, device: &DeviceRow) -> Arc<Self> {
        Arc::new(Self {
            user,
            device_id: device.id,
            hardware_id: device.hardware_id.clone(),
            pre_bill: Mutex::new(None),
        })
    }

    /// The provisional bill the operation left, once.
    pub(super) fn take_pre_bill(&self) -> Option<FiscalTicket> {
        self.pre_bill.lock().ok()?.take()
    }
}

/// The actor of the current task, `None` for an operation of the till.
pub(crate) fn current() -> Option<Arc<Actor>> {
    ACTOR.try_with(Arc::clone).ok()
}

/// Run a command as `actor`. Boxed: the futures of the signing commands are
/// large.
pub(super) fn run<F: Future>(
    actor: &Arc<Actor>,
    command: F,
) -> Pin<Box<TaskLocalFuture<Arc<Actor>, F>>> {
    Box::pin(ACTOR.scope(Arc::clone(actor), command))
}

/// [`run`] for a command that does not wait.
pub(super) fn run_sync<T>(actor: &Arc<Actor>, command: impl FnOnce() -> T) -> T {
    ACTOR.sync_scope(Arc::clone(actor), command)
}

/// `config` with the `device_id` of the handheld that asks, if one does.
pub(crate) fn with_device(mut config: PosConfig) -> PosConfig {
    if let Some(actor) = current() {
        config.device_id.clone_from(&actor.hardware_id);
    }
    config
}

/// The handheld that asks, stored with the sign request: its ticket is not
/// printed at the till, whenever the FDM answers.
pub(crate) fn origin() -> Option<i64> {
    current().map(|actor| actor.device_id)
}

/// Hand the signed provisional bill to the operation of the handheld that
/// asked for it. When its answer came during another operation the bill is
/// only logged: the handheld asks for a new one.
pub(crate) fn keep_pre_bill(device_id: i64, ticket: FiscalTicket) {
    if let Some(actor) = current().filter(|actor| actor.device_id == device_id) {
        if let Ok(mut slot) = actor.pre_bill.lock() {
            *slot = Some(ticket);
        }
    } else {
        tracing::warn!(
            device_id,
            "provisional bill of a handheld signed late: not printed"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn actor() -> Arc<Actor> {
        let user = User {
            insz: "12345678958".into(),
            name: "Test".into(),
            role: pos_core::user::UserRole::Waiter,
            active: true,
            has_pin: true,
            presence_only: false,
        };
        let device = DeviceRow {
            id: 7,
            name: "Terrasse".into(),
            hardware_id: "V3H-1".into(),
            hardware_id_source: "device".into(),
            model: "V3H".into(),
            paired_at: String::new(),
            last_seen_at: None,
            revoked_at: None,
        };
        Actor::new(user, &device)
    }

    /// Slips, retries and pushes run in tasks spawned by a command: none of
    /// them inherits the handheld's rights or its device.
    #[tokio::test]
    async fn a_task_spawned_by_an_operation_has_no_actor() {
        assert!(current().is_none());
        let spawned = run(&actor(), async {
            assert_eq!(origin(), Some(7));
            tokio::spawn(async { current().is_none() }).await
        });
        assert!(spawned.await.unwrap());
        assert!(current().is_none());
        run_sync(&actor(), || assert_eq!(origin(), Some(7)));
        assert!(current().is_none());
    }
}
