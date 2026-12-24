//! Who may do what (`PROFILS_UTILISATEURS_FR.md` §2–3).
//!
//! The logged-in operator is held by the backend (`AppState::session`,
//! set by `login`, cleared by `logout`): the UI cannot act for anyone
//! else. Every command that signs a fiscal event, changes a setting or
//! manages users checks the operator's role here before doing anything,
//! so a refused command touches neither the counters nor the database.
//!
//! | Access    | Roles                  | Commands                                        |
//! |-----------|------------------------|-------------------------------------------------|
//! | `Staff`   | admin, cashier, waiter | clock in/out, orders and lines, table order (P) |
//! | `Cashier` | admin, cashier         | pre-bill (P), sale (N), missing original print  |
//! | `Admin`   | admin                  | refund, copy (C), cash (F), reports (R), training mode, users, backup |

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use pos_core::user::{User, UserRole};

use crate::commands::errors;
use crate::state::AppState;

pub const ERR_NOT_LOGGED_IN: &str = errors::NOT_LOGGED_IN;
pub const ERR_FORBIDDEN: &str = errors::FORBIDDEN;
pub const ERR_NOT_THE_OPERATOR: &str = errors::NOT_THE_OPERATOR;

/// The least a command requires.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    Staff,
    Cashier,
    Admin,
}

impl Access {
    pub fn allows(self, role: UserRole) -> bool {
        match self {
            Access::Staff => true,
            Access::Cashier => matches!(role, UserRole::Admin | UserRole::Cashier),
            Access::Admin => role == UserRole::Admin,
        }
    }
}

/// The logged-in operator, if their role allows `access`.
pub fn operator(state: &AppState, access: Access) -> Result<User, String> {
    // An operation asked by a waiter handheld: its user, never the till's.
    #[cfg(feature = "handheld")]
    if let Some(actor) = crate::commands::handheld::actor::current() {
        return if access.allows(actor.user.role) {
            Ok(actor.user.clone())
        } else {
            Err(ERR_FORBIDDEN.to_string())
        };
    }
    let user = state
        .session
        .lock()
        .map_err(|e| e.to_string())?
        .clone()
        .ok_or_else(|| ERR_NOT_LOGGED_IN.to_string())?;
    if !access.allows(user.role) {
        return Err(ERR_FORBIDDEN.to_string());
    }
    Ok(user)
}

/// [`operator`], for a command that names its operator: `insz` must
/// be the logged-in one (a UI can never sign in someone else's name).
pub fn operator_named(state: &AppState, insz: &str, access: Access) -> Result<User, String> {
    let user = operator(state, access)?;
    if user.insz != insz {
        return Err(ERR_NOT_THE_OPERATOR.to_string());
    }
    Ok(user)
}

/// [`operator_named`], confirmed by the operator's PIN: for an action
/// a tap alone must not take (remote support, a sale closed unpaid).
pub fn confirmed_operator(
    state: &AppState,
    insz: &str,
    pin: &str,
    access: Access,
) -> Result<User, String> {
    let user = operator_named(state, insz, access)?;
    let hash = {
        let db = state.db.lock().map_err(errors::internal)?;
        pos_db::queries::users::get_pin_hash(&db, insz)
            .map_err(errors::internal)?
            .ok_or_else(|| errors::PIN_SETUP_REQUIRED.to_string())?
    };
    verify_pin(state, insz, &hash, pin)?;
    Ok(user)
}

/// [`confirmed_operator`] with an optional `pin`: without one, the
/// identification the manager gave when they started their shift stands
/// in for it while the staff switch option is on
/// ([`crate::commands::staff_switch::covers`]), else `pin_required`. The
/// logged-in operator is checked first, so a waiter gets `forbidden`.
pub fn trusted_operator(
    state: &AppState,
    insz: &str,
    pin: Option<&str>,
    access: Access,
) -> Result<User, String> {
    if let Some(pin) = pin {
        return confirmed_operator(state, insz, pin, access);
    }
    let user = operator_named(state, insz, access)?;
    if crate::commands::staff_switch::covers(state, insz)? {
        Ok(user)
    } else {
        Err(errors::PIN_REQUIRED.to_string())
    }
}

/// Wrong PINs before the first lockout.
const FREE_FAILURES: u32 = 5;
const FIRST_LOCKOUT: Duration = Duration::from_secs(30);
const MAX_LOCKOUT: Duration = Duration::from_mins(15);

/// Wrong PIN attempts per user, in memory (a restart clears them).
#[derive(Debug, Default)]
pub struct PinThrottle(Mutex<HashMap<String, Attempts>>);

#[derive(Debug, Clone, Copy, Default)]
struct Attempts {
    failures: u32,
    locked_until: Option<Instant>,
}

/// Seconds left on a lockout, `None` when a try is allowed.
fn seconds_locked(locked_until: Option<Instant>, now: Instant) -> Option<u64> {
    let left = locked_until?.checked_duration_since(now)?;
    (!left.is_zero()).then(|| left.as_secs() + u64::from(left.subsec_nanos() > 0))
}

/// The lockout after `failures` wrong PINs in a row: none for the
/// first five, then 30 s doubling up to 15 min.
fn lockout_after(failures: u32) -> Option<Duration> {
    let extra = failures.checked_sub(FREE_FAILURES)?;
    let factor = 1u32.checked_shl(extra).unwrap_or(u32::MAX);
    Some(FIRST_LOCKOUT.saturating_mul(factor).min(MAX_LOCKOUT))
}

/// Check `pin` against `hash` for `insz`, refusing any try (even the
/// right PIN) while the user is locked out. Call without the DB lock.
pub fn verify_pin(state: &AppState, insz: &str, hash: &str, pin: &str) -> Result<(), String> {
    verify_pin_with(&state.pin_throttle, insz, || {
        bcrypt::verify(pin, hash).unwrap_or(false)
    })
}

/// [`verify_pin`] with the comparison `right` (bcrypt, slow on purpose).
///
/// The try is counted as a failure, with the lockout it brings, under the
/// same lock as the lockout check and BEFORE the comparison runs; a right
/// PIN then clears the count. So tries made at the same time cannot all
/// pass the check before any failure is recorded: a try that comes while
/// another is being compared sees that one as failed already.
fn verify_pin_with(
    throttle: &PinThrottle,
    insz: &str,
    right: impl FnOnce() -> bool,
) -> Result<(), String> {
    let locked = |seconds: u64| errors::coded(errors::PIN_LOCKED, &[("seconds", &seconds)]);
    let imposed;
    {
        let mut table = throttle.0.lock().map_err(errors::internal)?;
        let now = Instant::now();
        let attempts = table.entry(insz.to_string()).or_default();
        if let Some(seconds) = seconds_locked(attempts.locked_until, now) {
            return Err(locked(seconds));
        }
        attempts.failures = attempts.failures.saturating_add(1);
        imposed = lockout_after(attempts.failures);
        attempts.locked_until = imposed.map(|d| now + d);
    }

    let right = right();

    let mut table = throttle.0.lock().map_err(errors::internal)?;
    if right {
        table.remove(insz);
        return Ok(());
    }
    // The try that brings a lockout says its whole length: the lockout
    // started before the comparison, which is slow on purpose, and the
    // operator is told "30 s", not what is left of them after bcrypt.
    if let Some(whole) = imposed {
        return Err(locked(whole.as_secs()));
    }
    let until = table.get(insz).and_then(|a| a.locked_until);
    Err(match seconds_locked(until, Instant::now()) {
        Some(seconds) => locked(seconds),
        None => errors::PIN_WRONG.to_string(),
    })
}

/// Open a session for `user` (after `login` checked them). A login
/// restarts the idle time (PD35).
pub fn open_session(state: &AppState, user: &User) -> Result<(), String> {
    *state.session.lock().map_err(|e| e.to_string())? = Some(user.clone());
    #[cfg(feature = "handheld")]
    crate::commands::handheld::void_pairing(state)?;
    // A manager PIN kept for discounts never outlives the session it was
    // given in (P8): every login starts without one.
    state.session_rules.pin_grants().clear();
    state.session_rules.touch();
    state.session_rules.notify_session_changed();
    Ok(())
}

/// End the session: every command needing an operator is refused
/// until the next login.
pub fn close_session(state: &AppState) -> Result<(), String> {
    *state.session.lock().map_err(|e| e.to_string())? = None;
    #[cfg(feature = "handheld")]
    crate::commands::handheld::void_pairing(state)?;
    // Lock, idle lock, logout and end of shift all end here (P8).
    state.session_rules.pin_grants().clear();
    state.session_rules.notify_session_changed();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lockouts_start_after_five_failures_and_double_to_a_cap() {
        for failures in 0..5 {
            assert_eq!(lockout_after(failures), None);
        }
        assert_eq!(lockout_after(5), Some(Duration::from_secs(30)));
        assert_eq!(lockout_after(6), Some(Duration::from_secs(60)));
        assert_eq!(lockout_after(9), Some(Duration::from_secs(480)));
        assert_eq!(lockout_after(10), Some(MAX_LOCKOUT));
        assert_eq!(lockout_after(u32::MAX), Some(MAX_LOCKOUT));
    }

    /// A try made while another one is being compared counts that one as
    /// failed already: tries at the same time cannot all slip past the
    /// lockout check before a failure is recorded.
    #[test]
    fn a_try_during_a_comparison_sees_it_counted() {
        let throttle = PinThrottle::default();
        let insz = "84022899837";
        for _ in 0..4 {
            assert_eq!(
                verify_pin_with(&throttle, insz, || false),
                Err(errors::PIN_WRONG.to_string())
            );
        }
        // The fifth try is being compared: a try at the same time is
        // refused without being compared at all.
        let mut nested = None;
        let fifth = verify_pin_with(&throttle, insz, || {
            nested = Some(verify_pin_with(&throttle, insz, || {
                panic!("compared while locked out")
            }));
            false
        });
        assert!(fifth.unwrap_err().starts_with(errors::PIN_LOCKED));
        assert!(nested.unwrap().unwrap_err().starts_with(errors::PIN_LOCKED));

        // A right PIN clears the count, even one compared while counted.
        let other = "94060242576";
        for _ in 0..4 {
            let _ = verify_pin_with(&throttle, other, || false);
        }
        assert_eq!(verify_pin_with(&throttle, other, || true), Ok(()));
        assert_eq!(
            verify_pin_with(&throttle, other, || false),
            Err(errors::PIN_WRONG.to_string())
        );
    }

    #[test]
    fn seconds_locked_rounds_up_and_ends() {
        let now = Instant::now();
        assert_eq!(seconds_locked(None, now), None);
        assert_eq!(seconds_locked(Some(now), now), None);
        assert_eq!(
            seconds_locked(Some(now + Duration::from_millis(1)), now),
            Some(1)
        );
        assert_eq!(
            seconds_locked(Some(now + Duration::from_secs(30)), now),
            Some(30)
        );
        assert_eq!(
            seconds_locked(Some(now), now + Duration::from_secs(1)),
            None
        );
    }

    #[test]
    fn the_role_matrix() {
        use UserRole::*;
        let expect = [
            (Access::Staff, [true, true, true]),
            (Access::Cashier, [true, true, false]),
            (Access::Admin, [true, false, false]),
        ];
        for (access, allowed) in expect {
            for (role, ok) in [Admin, Cashier, Waiter].into_iter().zip(allowed) {
                assert_eq!(access.allows(role), ok, "{access:?} / {role:?}");
            }
        }
    }
}
