use pos_core::user::SYSTEM_INSZ;
use pos_fiscal::types::Mode;
use serde::{Deserialize, Serialize};

use pos_fiscal::event::build_work_in_out;
use pos_fiscal::fdm_client::{SignMutation, SignRequest};
use pos_fiscal::types::EventLabel;

use crate::commands::access::{self, Access};
use crate::commands::auth;
use crate::commands::errors;
use crate::commands::signing::{self, ArchiveSpec, Begin, Kind, Op, PendingContext, Prepared};
use crate::commands::staff_switch;
use crate::events::EngineEvent;
use crate::state::AppState;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SocialResult {
    pub success: bool,
    pub error: Option<String>,
}

/// Register employee clock-in (ONSS presence start).
/// Sends event S (signWorkIn) to the FDM.
pub async fn do_work_in(state: &AppState, employee_insz: String) -> Result<SocialResult, String> {
    access::operator_named(state, &employee_insz, Access::Staff)?;
    sign_work_event(state, employee_insz, WorkEvent::In, None).await
}

/// Register employee clock-out (ONSS presence end).
/// Sends event S (signWorkOut) to the FDM.
///
/// With the staff switch option on, a session may have been opened by a
/// tap: a shift then ends with the PIN ([`do_end_shift`]) or the badge,
/// and this answers `pin_required`.
pub async fn do_work_out(state: &AppState, employee_insz: String) -> Result<SocialResult, String> {
    access::operator_named(state, &employee_insz, Access::Staff)?;
    if staff_switch::enabled(state)? && auth::has_stored_pin(state, &employee_insz)? {
        return Err(errors::PIN_REQUIRED.to_string());
    }
    sign_work_event(state, employee_insz, WorkEvent::Out, None).await
}

/// A manager registers the arrival of another employee (kitchen staff
/// who never use the till, or anyone who forgot). The S event is the
/// employee's (`employeeId` and the archived `user_insz`); the manager
/// is kept in `staff_shifts.started_by`.
///
/// Refusals, in this order, nothing signed: not a manager (`forbidden`),
/// training mode (`presence_training`), the system identity
/// (`system_user`), an unknown or inactive employee (`user_unknown`),
/// the manager themself (`presence_self`), an employee already on shift
/// (`presence_already_in`). An FDM failure is `Ok` with `success: false`.
pub async fn do_clock_in_employee(
    state: &AppState,
    employee_insz: String,
) -> Result<SocialResult, String> {
    let manager = check_manager_presence(state, &employee_insz, WorkEvent::In)?;
    sign_work_event(state, employee_insz, WorkEvent::In, Some(manager)).await
}

/// A manager registers the departure of another employee: the mirror of
/// [`do_clock_in_employee`], refused with `presence_not_in` when the
/// employee is not on shift.
pub async fn do_clock_out_employee(
    state: &AppState,
    employee_insz: String,
) -> Result<SocialResult, String> {
    let manager = check_manager_presence(state, &employee_insz, WorkEvent::Out)?;
    sign_work_event(state, employee_insz, WorkEvent::Out, Some(manager)).await
}

/// Which way an employee's presence goes.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum WorkEvent {
    In,
    Out,
}

impl From<bool> for WorkEvent {
    /// From the `is_in` flag of a stored request.
    fn from(is_in: bool) -> Self {
        if is_in { Self::In } else { Self::Out }
    }
}

/// The checks of a manager-registered presence; returns the manager's
/// INSZ.
fn check_manager_presence(
    state: &AppState,
    employee_insz: &str,
    event: WorkEvent,
) -> Result<String, String> {
    let manager = access::operator(state, Access::Admin)?;
    let training = state
        .config
        .lock()
        .map_err(|e| e.to_string())?
        .training_mode;
    if training {
        return Err(errors::PRESENCE_TRAINING.to_string());
    }
    if employee_insz == SYSTEM_INSZ {
        return Err(errors::SYSTEM_USER.to_string());
    }
    let db = state.db.lock().map_err(|e| e.to_string())?;
    // `get_user` only finds active users.
    pos_db::queries::users::get_user(&db, employee_insz)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| errors::USER_UNKNOWN.to_string())?;
    if manager.insz == employee_insz {
        return Err(errors::PRESENCE_SELF.to_string());
    }
    let on_shift =
        pos_db::queries::shifts::has_open_shift(&db, employee_insz).map_err(|e| e.to_string())?;
    match (event, on_shift) {
        (WorkEvent::In, true) => Err(errors::PRESENCE_ALREADY_IN.to_string()),
        (WorkEvent::Out, false) => Err(errors::PRESENCE_NOT_IN.to_string()),
        _ => Ok(manager.insz),
    }
}

/// Sign the employee's S event. `by` is the manager who registered it,
/// `None` when the employee did.
pub(crate) async fn sign_work_event(
    state: &AppState,
    employee_insz: String,
    event: WorkEvent,
    by: Option<String>,
) -> Result<SocialResult, String> {
    sign_work_event_if(state, employee_insz, event, by, Condition::None).await
}

/// End the shift `shift_id` of the employee, unless it ended meanwhile (then
/// nothing is signed and the result is a success): a second tap must not end
/// the shift that follows.
pub(crate) async fn sign_end_of_shift(
    state: &AppState,
    employee_insz: String,
    shift_id: i64,
) -> Result<SocialResult, String> {
    let condition = Condition::ShiftOpen(shift_id);
    sign_work_event_if(state, employee_insz, WorkEvent::Out, None, condition).await
}

/// What must hold once the signing lock is taken; else nothing is signed and
/// the result is a success.
#[derive(Clone, Copy)]
enum Condition<'a> {
    None,
    /// The employee is off shift and did not clock out at or after this time.
    NoPresenceSince(&'a str),
    /// This shift is still open.
    ShiftOpen(i64),
}

/// [`sign_work_event`], with a condition checked under the signing lock.
/// The check made before waiting for the lock can be stale: a retry and
/// a new login's job for the same employee may both pass it, and only
/// the first to hold the lock may sign the `WorkIn` (P19).
async fn sign_work_event_if(
    state: &AppState,
    employee_insz: String,
    event: WorkEvent,
    by: Option<String>,
    condition: Condition<'_>,
) -> Result<SocialResult, String> {
    let is_in = event == WorkEvent::In;
    let kind = if is_in { Kind::WorkIn } else { Kind::WorkOut };
    let op = Op::new(kind, &employee_insz);
    let guard = match signing::begin(state, &op).await {
        Ok(Begin::Fresh(guard)) => guard,
        // The same clock-in or out, answered late: done.
        Ok(Begin::AlreadyDone(_)) => return Ok(SocialResult::done()),
        Err(e) => return Ok(SocialResult::failed(e)),
    };
    match condition {
        Condition::None => {}
        Condition::NoPresenceSince(since) => match presence_since(state, &employee_insz, since) {
            Ok(true) => return Ok(SocialResult::done()),
            Ok(false) => {}
            Err(e) => tracing::warn!(%e, "open shifts unknown under the lock: clocking in anyway"),
        },
        Condition::ShiftOpen(shift_id) => {
            let db = state.db.lock().map_err(errors::internal)?;
            let shift = pos_db::queries::shifts::shift(&db, shift_id).map_err(errors::internal)?;
            if shift.is_none_or(|s| s.ended_at.is_some()) {
                return Ok(SocialResult::done());
            }
        }
    }
    let config = state.config.lock().map_err(|e| e.to_string())?.clone();
    let bp_id = super::current_booking(state, &guard)?;
    let label = EventLabel::S.in_mode(Mode::from(config.training_mode));
    let ticket_number = super::peek_ticket_number(state, &guard, label)?;

    let input = build_work_in_out(
        &config,
        &state.identity,
        ticket_number,
        &employee_insz,
        &bp_id,
    );
    let request_json = serde_json::to_string(&input).map_err(|e| e.to_string())?;
    let mutation = if is_in {
        SignMutation::WorkIn
    } else {
        SignMutation::WorkOut
    };
    let request = SignRequest::new(mutation, &input, Mode::from(config.training_mode))
        .map_err(errors::internal)?;

    let prepared = Prepared {
        op,
        request,
        label,
        first_ticket_no: ticket_number,
        events: vec![ArchiveSpec {
            order_id: None,
            user_insz: employee_insz.clone(),
            request_json,
            sent_entries: None,
        }],
        order_id: None,
        user_insz: employee_insz.clone(),
        context: PendingContext::Work {
            insz: employee_insz,
            is_in,
            by,
        },
    };
    match signing::sign(state, &guard, &config, prepared).await {
        Ok(_) => Ok(SocialResult::done()),
        Err(failure) => Ok(SocialResult::failed(failure.error)),
    }
}

impl SocialResult {
    pub(crate) fn done() -> Self {
        Self {
            success: true,
            error: None,
        }
    }

    pub(crate) fn failed(error: String) -> Self {
        Self {
            success: false,
            error: Some(error),
        }
    }
}

/// Employees currently on shift (clocked in, not yet clocked out),
/// shown on the login screen.
pub fn do_list_open_shifts(
    state: &AppState,
) -> Result<Vec<pos_db::queries::shifts::OpenShift>, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    pos_db::queries::shifts::list_open_shifts(&db).map_err(|e| e.to_string())
}

/// End the shift: check the PIN exactly like a login, sign the
/// employee's clock-out and close the session in every case.
///
/// The login checks are [`auth::authenticate`] (a refused PIN is an
/// `Err` with the login's code, and nothing is signed or opened). Then,
/// still with nothing signed or opened (P20):
///
/// - another employee's session is open: `end_shift_other_session` (the
///   screen is theirs; they lock it first);
/// - the employee is not on shift (no clock-in to end): `presence_not_in`,
///   except in training, whose clock-ins open no shift.
///
/// The order left on screen by the employee's own session is registered
/// (event P, as at a lock) and cleared before the clock-out. The
/// clock-out is signed in the employee's name: a failure (an error, or a
/// result that is not a success) comes back as `success: false` with the
/// error, never as `presence-failed`. It queues no clock-in: the shift
/// ends, the screen goes back to the login, whatever the FDM answered.
pub async fn do_end_shift(
    state: &AppState,
    insz: String,
    pin: Option<String>,
) -> Result<SocialResult, String> {
    let user = auth::authenticate(state, &insz, pin)?;
    let current = state
        .session
        .lock()
        .map_err(|e| e.to_string())?
        .as_ref()
        .map(|u| u.insz.clone());
    if current.as_deref().is_some_and(|open| open != insz) {
        return Err(errors::END_SHIFT_OTHER_SESSION.to_string());
    }
    let training = state
        .config
        .lock()
        .map_err(|e| e.to_string())?
        .training_mode;
    if !training {
        let db = state.db.lock().map_err(|e| e.to_string())?;
        let on_shift =
            pos_db::queries::shifts::has_open_shift(&db, &insz).map_err(|e| e.to_string())?;
        if !on_shift {
            return Err(errors::PRESENCE_NOT_IN.to_string());
        }
    }
    access::open_session(state, &user)?;
    if let Some(order_id) = state.session_rules.active_order() {
        let left = crate::commands::session::do_leave_order(
            state,
            order_id,
            crate::commands::session::LeaveReason::Lock,
        )
        .await;
        if let Err(e) = left {
            tracing::warn!(order_id, error = %e, "active order not registered at end of shift");
        }
    }
    state.session_rules.set(None)?;
    let result = match sign_work_event(state, insz, WorkEvent::Out, None).await {
        Ok(result) => result,
        Err(e) => SocialResult::failed(e),
    };
    access::close_session(state)?;
    Ok(result)
}

/// The `presence-failed` event: a clock-in the engine tried at login
/// was not registered (the UI shows the `presence_failed` toast).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PresenceFailed {
    pub insz: String,
    /// Always true for now: a clock-out is answered in the result of
    /// `end_shift`.
    pub clock_in: bool,
    pub error: String,
}

/// The `presence-registered` event: the clock-in queued by a login of
/// `insz` is registered (the UI dismisses that employee's
/// `presence_failed` toast).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PresenceRegistered {
    pub insz: String,
}

/// How many times the presence worker tries a clock-in queued by a
/// login: once at once, then after the `presence_retry` timer, doubled
/// each time (10 s, 20, 40, 80, 160 s by default: a few minutes, enough
/// for an automatic Z or a short FDM outage).
pub(crate) const CLOCK_IN_TRIES: u32 = 6;

/// What one clock-in try of the presence worker came to.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum ClockIn {
    /// Signed now, or nothing to do (on shift, or clocked out meanwhile).
    Done,
    /// Not registered: worth another try.
    Failed(String),
}

/// Clock `insz` in unless they are already on shift: the rule of the
/// UI's `clockInIfOffShift`, run by the presence worker after a login.
///
/// The login authenticated the employee when it queued the job, so the
/// clock-in does not depend on the session any more: it is signed in the
/// employee's name even when the screen was locked or another employee
/// logged in while the job waited for the signing lock (P19).
///
/// - when the lookup of open shifts fails, clock in anyway (a second
///   `WorkIn` is harmless);
/// - when the employee is already on shift (the screen was only
///   locked), do nothing;
/// - when the employee clocked out since `queued_at` (end of shift, a
///   manager), do nothing: the presence they registered stands;
/// - both checks are made again once the signing lock is held, so two
///   jobs for one employee (a retry and a new login) sign one `WorkIn`;
/// - a failure comes back as [`ClockIn::Failed`]; it never reaches the
///   login.
pub(crate) async fn clock_in_if_off_shift(
    state: &AppState,
    insz: &str,
    queued_at: &str,
) -> ClockIn {
    let on_shift = match presence_since(state, insz, queued_at) {
        Ok(settled) => settled,
        Err(e) => {
            tracing::warn!(%e, "open shifts unknown: clocking in anyway");
            false
        }
    };
    if on_shift {
        return ClockIn::Done;
    }
    // Checked again under the signing lock: another job for the same
    // employee may have signed meanwhile.
    let signed = sign_work_event_if(
        state,
        insz.to_string(),
        WorkEvent::In,
        None,
        Condition::NoPresenceSince(queued_at),
    )
    .await;
    match signed {
        Ok(SocialResult { success: true, .. }) => ClockIn::Done,
        Ok(SocialResult { error, .. }) => {
            ClockIn::Failed(error.unwrap_or_else(|| "FDM error".to_string()))
        }
        Err(e) => ClockIn::Failed(e),
    }
}

/// Whether `insz` is on shift, or clocked out at or after `since`.
fn presence_since(state: &AppState, insz: &str, since: &str) -> Result<bool, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    db.query_row(
        "SELECT EXISTS (SELECT 1 FROM staff_shifts
                        WHERE user_insz = ?1 AND (ended_at IS NULL OR ended_at >= ?2))",
        rusqlite::params![insz, since],
        |row| row.get(0),
    )
    .map_err(|e| e.to_string())
}

/// The presence worker's job for one login: try the clock-in, and when
/// it fails, raise `presence-failed` once and try again with a growing
/// delay (`EngineTimers::presence_retry`, doubled each time) until it is
/// registered, the employee is on shift or clocked out some other way,
/// the engine stops, or [`CLOCK_IN_TRIES`] tries were made. Only the
/// first try runs in the worker's order; the later ones run apart, so
/// the next login's clock-in never waits for them. `since` is when the
/// clock-in was asked for; `None` is now.
pub(crate) async fn clock_in_after_login(
    state: std::sync::Arc<AppState>,
    insz: String,
    since: Option<String>,
) {
    let queued_at =
        since.unwrap_or_else(|| chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string());
    let ClockIn::Failed(error) = clock_in_if_off_shift(&state, &insz, &queued_at).await else {
        // Registered (or already on shift): clears an older failure toast.
        state
            .events
            .emit(EngineEvent::PresenceRegistered(PresenceRegistered {
                insz: insz.clone(),
            }));
        return;
    };
    tracing::warn!(%error, "clock-in at login not registered: retrying");
    state
        .events
        .emit(EngineEvent::PresenceFailed(PresenceFailed {
            insz: insz.clone(),
            clock_in: true,
            error,
        }));
    tokio::spawn(async move {
        let mut delay = state.timers.presence_retry;
        for attempt in 2..=CLOCK_IN_TRIES {
            tokio::select! {
                () = state.shutdown_token.cancelled() => return,
                () = tokio::time::sleep(delay) => {}
            }
            match clock_in_if_off_shift(&state, &insz, &queued_at).await {
                ClockIn::Done => {
                    tracing::info!(attempt, "clock-in at login registered on a retry");
                    state
                        .events
                        .emit(EngineEvent::PresenceRegistered(PresenceRegistered {
                            insz: insz.clone(),
                        }));
                    return;
                }
                ClockIn::Failed(error) => {
                    tracing::warn!(%error, attempt, "clock-in at login still not registered");
                }
            }
            delay = delay.saturating_mul(2);
        }
        tracing::error!(tries = CLOCK_IN_TRIES, "clock-in at login given up");
    });
}
