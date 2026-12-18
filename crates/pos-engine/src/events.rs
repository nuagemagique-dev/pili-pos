//! What the engine tells its shell: [`EngineEvent`]s handed to an
//! [`EventSink`] the shell provides in [`crate::EngineConfig`].
//!
//! The Linux shell forwards each event to the webview under its
//! [`EngineEvent::topic`]; the Android FFI (phase P2) pulls them
//! instead. The topics and payloads are the ones the UI has always
//! listened to.

#[cfg(feature = "hubrise")]
use pos_hubrise_types::CallbackEvent;

/// An event the engine raises on its own, outside any command call.
#[derive(Debug, Clone)]
pub enum EngineEvent {
    /// The warnings and informations the FDM attached to a signed
    /// event (POS description v2.2, Message).
    FdmSignMessages(pos_fiscal::fdm_client::SignMessages),
    /// The FDM status monitor checked the FDM (`commands::fdm_monitor`,
    /// planner decision PD36): its classified health.
    FdmStatus(crate::commands::fdm_monitor::FdmHealth),
    /// The session was locked (`commands::session`): the UI goes to the
    /// login screen.
    SessionLocked(crate::commands::session::SessionLocked),
    /// The idle lock is near, or the operator was active again
    /// (`commands::session`): the UI shows or hides the countdown banner.
    IdleLockWarning(crate::commands::session::IdleLockWarning),
    /// The clock-in queued by a login was not registered
    /// (`commands::social`): the UI shows the presence toast.
    PresenceFailed(crate::commands::social::PresenceFailed),
    /// A clock-in queued by a login was registered (`commands::social`):
    /// the UI dismisses the presence-failed toast of that employee.
    PresenceRegistered(crate::commands::social::PresenceRegistered),
    /// Where the weighing in progress stands (`commands::scale`).
    ScaleProgress(crate::commands::scale::ScaleProgress),
    /// The menu changed outside the menu editor (changes pulled from
    /// pili-api's dashboard): the UIs reload it.
    MenuChanged(MenuChanged),
    /// An online order arrived.
    #[cfg(feature = "hubrise")]
    WebshopOrderReceived(CallbackEvent),
    /// An online order changed.
    #[cfg(feature = "hubrise")]
    WebshopOrderUpdated(CallbackEvent),
}

impl EngineEvent {
    /// The name the UI listens to.
    pub fn topic(&self) -> &'static str {
        match self {
            EngineEvent::FdmSignMessages(_) => "fdm-sign-messages",
            EngineEvent::FdmStatus(_) => "fdm-status",
            EngineEvent::SessionLocked(_) => "session-locked",
            EngineEvent::IdleLockWarning(_) => "idle-lock-warning",
            EngineEvent::PresenceFailed(_) => "presence-failed",
            EngineEvent::PresenceRegistered(_) => "presence-registered",
            EngineEvent::ScaleProgress(_) => "scale-progress",
            EngineEvent::MenuChanged(_) => "menu-changed",
            #[cfg(feature = "hubrise")]
            EngineEvent::WebshopOrderReceived(_) => "webshop-order-received",
            #[cfg(feature = "hubrise")]
            EngineEvent::WebshopOrderUpdated(_) => "webshop-order-updated",
        }
    }
}

/// Payload of [`EngineEvent::MenuChanged`]: how many changes were
/// applied, nothing else (the UI reloads the menu).
///
/// - `applied`: menu changes pulled from the dashboard (the open menu
///   editor shows its notice only when this is not 0);
/// - `sold_out`: sold-outs taken from the dashboard (`GET /inventory`):
///   the grid refreshes its sold-out marks, nothing else.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MenuChanged {
    pub applied: usize,
    pub sold_out: usize,
}

/// The event a pili-api order pull stands for: a new order (one got
/// its acknowledgement queued) or changed ones. The UI only reloads the
/// list, so the payload names the kind of change and nothing else.
#[cfg(feature = "hubrise")]
pub fn event_for_pull(report: pos_pili_api::poller::PollReport) -> EngineEvent {
    let event = CallbackEvent {
        id: "pili-api".to_string(),
        resource_type: "order".to_string(),
        event_type: if report.acknowledged > 0 {
            "create"
        } else {
            "update"
        }
        .to_string(),
        created_at: chrono::Utc::now().to_rfc3339(),
        previous_state: None,
        new_state: None,
        extra: serde_json::Map::new(),
    };
    if report.acknowledged > 0 {
        EngineEvent::WebshopOrderReceived(event)
    } else {
        EngineEvent::WebshopOrderUpdated(event)
    }
}

/// Where the engine sends its events. Called from the background tasks
/// and from the FDM client, so it must not block.
pub trait EventSink: Send + Sync {
    fn emit(&self, event: EngineEvent);
}

/// A sink that drops every event (tests, headless runs).
#[derive(Debug, Clone, Copy, Default)]
pub struct NullSink;

impl EventSink for NullSink {
    fn emit(&self, _event: EngineEvent) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sign_messages() -> pos_fiscal::fdm_client::SignMessages {
        pos_fiscal::fdm_client::SignMessages {
            mutation: "signOrder".to_string(),
            booking_date: None,
            warnings: vec![],
            informations: vec![],
        }
    }

    #[cfg(feature = "hubrise")]
    fn callback() -> CallbackEvent {
        CallbackEvent {
            id: "ev1".to_string(),
            resource_type: "order".to_string(),
            event_type: "create".to_string(),
            created_at: "2026-01-01T00:00:00+01:00".to_string(),
            previous_state: None,
            new_state: None,
            extra: serde_json::Map::default(),
        }
    }

    #[test]
    fn the_sign_messages_topic() {
        assert_eq!(
            EngineEvent::FdmSignMessages(sign_messages()).topic(),
            "fdm-sign-messages"
        );
    }

    #[test]
    fn the_fdm_status_topic_and_payload() {
        let event = EngineEvent::FdmStatus(crate::commands::fdm_monitor::FdmHealth {
            connected: false,
            answered: true,
            severity: crate::commands::fdm_monitor::FdmSeverity::Blocking,
            code: Some("BUFFER_FULL".to_string()),
            mandatory: true,
            checked_at: "2026-10-07T10:00:00.000Z".to_string(),
            next_check_at: None,
        });
        assert_eq!(event.topic(), "fdm-status");
        let EngineEvent::FdmStatus(payload) = event else {
            panic!("an fdm status event");
        };
        assert_eq!(
            serde_json::to_value(&payload).unwrap(),
            serde_json::json!({
                "connected": false,
                "answered": true,
                "severity": "blocking",
                "code": "BUFFER_FULL",
                "mandatory": true,
                "checkedAt": "2026-10-07T10:00:00.000Z",
                "nextCheckAt": null
            })
        );
    }

    #[test]
    fn the_session_locked_topic_and_payload() {
        let event = EngineEvent::SessionLocked(crate::commands::session::SessionLocked {
            reason: crate::commands::session::LockReason::Idle,
            order_error: None,
            idle_after_ms: Some(300_000),
        });
        assert_eq!(event.topic(), "session-locked");
        let EngineEvent::SessionLocked(payload) = event else {
            panic!("a session locked event");
        };
        assert_eq!(
            serde_json::to_value(&payload).unwrap(),
            serde_json::json!({ "reason": "idle", "orderError": null, "idleAfterMs": 300_000 })
        );
    }

    #[test]
    fn the_idle_lock_warning_topic_and_payload() {
        let event = EngineEvent::IdleLockWarning(crate::commands::session::IdleLockWarning {
            lock_in_ms: Some(30_000),
        });
        assert_eq!(event.topic(), "idle-lock-warning");
        let EngineEvent::IdleLockWarning(payload) = event else {
            panic!("an idle lock warning event");
        };
        assert_eq!(
            serde_json::to_value(&payload).unwrap(),
            serde_json::json!({ "lockInMs": 30_000 })
        );
        let over = crate::commands::session::IdleLockWarning { lock_in_ms: None };
        assert_eq!(
            serde_json::to_value(&over).unwrap(),
            serde_json::json!({ "lockInMs": null })
        );
    }

    #[test]
    fn the_presence_registered_topic_and_payload() {
        let event = EngineEvent::PresenceRegistered(crate::commands::social::PresenceRegistered {
            insz: "12345678901".to_string(),
        });
        assert_eq!(event.topic(), "presence-registered");
        let EngineEvent::PresenceRegistered(payload) = event else {
            panic!("a presence registered event");
        };
        assert_eq!(
            serde_json::to_value(&payload).unwrap(),
            serde_json::json!({ "insz": "12345678901" })
        );
    }

    #[test]
    fn the_presence_failed_topic_and_payload() {
        let event = EngineEvent::PresenceFailed(crate::commands::social::PresenceFailed {
            insz: "12345678901".to_string(),
            clock_in: true,
            error: "FDM error".to_string(),
        });
        assert_eq!(event.topic(), "presence-failed");
        let EngineEvent::PresenceFailed(payload) = event else {
            panic!("a presence failed event");
        };
        assert_eq!(
            serde_json::to_value(&payload).unwrap(),
            serde_json::json!({
                "insz": "12345678901",
                "clockIn": true,
                "error": "FDM error"
            })
        );
    }

    #[cfg(feature = "hubrise")]
    #[test]
    fn the_three_topics_are_the_ones_the_ui_listens_to() {
        let all = [
            EngineEvent::FdmSignMessages(sign_messages()),
            EngineEvent::WebshopOrderReceived(callback()),
            EngineEvent::WebshopOrderUpdated(callback()),
        ];
        let topics: Vec<&str> = all.iter().map(EngineEvent::topic).collect();
        assert_eq!(
            topics,
            [
                "fdm-sign-messages",
                "webshop-order-received",
                "webshop-order-updated",
            ]
        );
    }

    #[test]
    fn the_null_sink_takes_any_event() {
        NullSink.emit(EngineEvent::FdmSignMessages(sign_messages()));
    }
}
