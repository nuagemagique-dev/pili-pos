//! The waiter handhelds (feature `handheld`, off by default and never in the
//! certified build): what `pos-lan` serves and what the till's settings page
//! drives. Contract: `docs/internal/design/WAITER_HANDHELD_PLAN.md`, sections
//! 2.2, 3 and 4.
//!
//! # How the server calls it
//!
//! - **Route functions**: one per route of section 2.2, under the names of the
//!   table: `f(state, &caller, path parameters, body) -> Result<Reply, ErrorBody>`. The
//!   [`Caller`] comes from [`authenticate`], for each request, with the bearer
//!   token and, when the header is there, the session token. A function that
//!   needs a user answers `session_expired` itself, so an expired session never
//!   stops a device route such as [`payment_result`]. Only [`pair`] has no
//!   caller. `/changes` is the server's: see below.
//! - **Never drop a call half-way.** An HTTP server drops the handler when the
//!   client disconnects. Run every call that writes ([`login`], [`send_order`],
//!   [`pre_bill`], [`payment_intent`], [`payment_result`], [`ticket_printed`])
//!   in its own `tokio::spawn` with an `Arc<Engine>` and await the handle: a
//!   signature then ends, and its kitchen slip prints, whoever still listens.
//! - **Clock-ins.** After the reply of [`login`] is on its way, spawn
//!   [`sign_clock_ins`]. A failure is tried again at the next send.
//! - **Blocking work.** The functions that only use the database and the PIN hash
//!   are not `async`: call them in `tokio::task::spawn_blocking`. The actor (who
//!   asks) is set inside each function, so it does not matter on which thread or
//!   task it runs.
//! - **Revisions.** [`changes`] gives the current [`ChangesReply`]. Hold the
//!   long poll until its `tables_rev` or `menu_rev` differs from the client's,
//!   or `fdm_connected` or `training` moved. It reads the database: call it only
//!   when `PRAGMA data_version` of the server's own read connection moved, or
//!   [`live_state`] did (cheap, no database: the table on the till's screen and
//!   the cached flags are in no table), and before answering a new poll. The
//!   revisions are hashes of the content: a write that changes nothing the
//!   handheld shows does not wake it.
//! - **Revoked during a long poll**: call [`authenticate`] again after each wake.
//! - **Stopping.** Watch `state.shutdown_token` in the accept loop and in each
//!   long poll, end the connections, then drop every `Arc<Engine>`; the engine's
//!   shutdown waits for them. [`set_enabled`]`(false)` ends the sessions: stop
//!   listening after it answered. [`settings`] needs no role: the server reads
//!   it to know whether and where to listen.
//!
//! # Admin
//!
//! [`status_for_admin`], [`open_payments`], [`acknowledge_conflict`], [`set_enabled`], [`set_provider`], [`begin_pairing`],
//! [`cancel_pairing`] and [`revoke`] are for the till's screen: a manager logged
//! in at the till ([`cancel_pairing`] excepted), `Err` an engine code. They must
//! never be routed.
//!
//! # Secrets
//!
//! Tokens, PINs and the QR secret are never logged and never in a `Debug`
//! output; the till keeps SHA-256 hashes only.
//!
//! [`ChangesReply`]: pos_lan_types::ChangesReply

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use pos_core::user::User;
use pos_db::handheld::{self as store, DeviceRow};
use pos_lan_types::{ErrorBody, codes};
use sha2::{Digest, Sha256};
use tokio::time::Instant;

use crate::commands::access::Access;
use crate::commands::errors;
use crate::state::AppState;

pub(crate) mod actor;
mod admin;
mod login;
mod orders;
mod payments;
mod tickets;
mod views;

pub(crate) use admin::void_pairing;
pub use admin::{
    AdminStatus, HANDHELD_DISABLED, HANDHELD_NAME_INVALID, HANDHELD_PAYMENT_OPEN,
    HANDHELD_PROVIDER_INVALID, HANDHELD_SIGN_PENDING, OpenPayment, OpenPaymentState,
    PairingStarted, acknowledge_conflict, begin_pairing, cancel_pairing, open_payments, revoke,
    set_enabled, set_provider, settings, status_for_admin,
};
pub(crate) use login::end_user;
pub use login::{login, logout, pair, sign_clock_ins, staff};
pub use orders::{pre_bill, request_status, send_order};
pub use payments::{payment, payment_intent, payment_result};
pub use tickets::{claim_ticket, release_ticket, ticket_printed};
pub use views::{LiveState, changes, live_state, menu, status, table_order, tables};

use actor::Actor;

/// A user session ends after this long without a request of its user.
const SESSION_IDLE: Duration = Duration::from_mins(15);

/// How often [`run_sweep`] passes.
const SWEEP: Duration = Duration::from_secs(60);

type Hash = [u8; 32];

fn sha256(bytes: &[u8]) -> Hash {
    Sha256::digest(bytes).into()
}

/// A fresh random secret of `N` bytes.
fn random<const N: usize>() -> Result<[u8; N], String> {
    let mut bytes = [0u8; N];
    getrandom::fill(&mut bytes).map_err(errors::internal)?;
    Ok(bytes)
}

/// What the handhelds keep in memory: a restart ends the pairing and every
/// session. It lives in `SessionRules`.
#[derive(Default)]
pub(crate) struct HandheldState {
    pairing: Mutex<Option<login::Pairing>>,
    /// By the hash of the session token.
    sessions: Mutex<HashMap<Hash, Session>>,
    /// The key of the `staff_id`s, drawn at the first use.
    staff_key: Mutex<Option<Hash>>,
    /// The writes running now, by device and request id.
    running: Mutex<HashMap<(i64, String), u32>>,
    clock_ins: Mutex<Vec<login::ClockInJob>>,
    /// One provisional bill at a time: a repeat waits for the stored reply.
    pre_bills: tokio::sync::Mutex<()>,
}

impl std::fmt::Debug for HandheldState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HandheldState").finish_non_exhaustive()
    }
}

struct Session {
    device_id: i64,
    insz: String,
    last_used: Instant,
}

impl HandheldState {
    /// End the sessions `ends` picks.
    fn end_sessions(&self, ends: impl Fn(&Session) -> bool) {
        if let Ok(mut sessions) = self.sessions.lock() {
            sessions.retain(|_, session| !ends(session));
        }
    }

    /// Note that a write runs, until the guard drops.
    fn running(&self, device_id: i64, request_id: &str) -> Running<'_> {
        let key = (device_id, request_id.to_string());
        if let Ok(mut running) = self.running.lock() {
            *running.entry(key.clone()).or_default() += 1;
        }
        Running { state: self, key }
    }

    fn is_running(&self, device_id: i64, request_id: &str) -> bool {
        self.running
            .lock()
            .is_ok_and(|r| r.contains_key(&(device_id, request_id.to_string())))
    }
}

struct Running<'a> {
    state: &'a HandheldState,
    key: (i64, String),
}

impl Drop for Running<'_> {
    fn drop(&mut self) {
        if let Ok(mut running) = self.state.running.lock()
            && let Some(count) = running.get_mut(&self.key)
        {
            *count -= 1;
            if *count == 0 {
                running.remove(&self.key);
            }
        }
    }
}

/// Who sends a request: a paired device and, once logged in, its user.
#[derive(Clone)]
pub struct Caller {
    device: DeviceRow,
    session: Option<SessionUser>,
}

#[derive(Clone)]
struct SessionUser {
    key: Hash,
    user: User,
}

impl std::fmt::Debug for Caller {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Caller")
            .field("device_id", &self.device.id)
            .field("logged_in", &self.session.is_some())
            .finish()
    }
}

impl Caller {
    pub fn device_id(&self) -> i64 {
        self.device.id
    }

    /// Whether a user session came with the request.
    pub fn logged_in(&self) -> bool {
        self.session.is_some()
    }

    /// The user, allowed `access`, as the actor of what follows. Counts as
    /// activity of the session.
    fn actor(&self, state: &AppState, access: Access) -> Result<Arc<Actor>, ErrorBody> {
        let expired = || ErrorBody::new(codes::SESSION_EXPIRED);
        let session = self.session.as_ref().ok_or_else(expired)?;
        {
            let mut sessions = hub(state).sessions.lock().map_err(internal)?;
            sessions
                .get_mut(&session.key)
                .ok_or_else(expired)?
                .last_used = Instant::now();
        }
        if !access.allows(session.user.role) {
            return Err(ErrorBody::new(errors::FORBIDDEN));
        }
        Ok(Actor::new(session.user.clone(), &self.device))
    }
}

/// The device of `device_token`, with its user when `session_token` is a
/// session of this device that has not expired. An unknown or revoked device
/// is `device_unknown`; a missing or ended session is no error here.
pub fn authenticate(
    state: &AppState,
    device_token: &str,
    session_token: Option<&str>,
) -> Result<Caller, ErrorBody> {
    let hash = hex::encode(sha256(device_token.as_bytes()));
    let device = {
        let db = state.db.lock().map_err(internal)?;
        // Switched off while the request was on its way.
        if !store::settings(&db).map_err(internal)?.enabled {
            return Err(ErrorBody::new(codes::NOT_FOUND));
        }
        let device = store::live_device(&db, &hash)
            .map_err(internal)?
            .ok_or_else(|| ErrorBody::new(codes::DEVICE_UNKNOWN))?;
        store::touch_device(&db, device.id).map_err(internal)?;
        device
    };
    let session = match session_token {
        Some(token) => session_user(state, sha256(token.as_bytes()), device.id)?,
        None => None,
    };
    Ok(Caller { device, session })
}

/// The user of a live session, read again from the database: a role changed
/// or an account closed at the till counts at once.
fn session_user(
    state: &AppState,
    key: Hash,
    device_id: i64,
) -> Result<Option<SessionUser>, ErrorBody> {
    let insz = {
        let mut sessions = hub(state).sessions.lock().map_err(internal)?;
        let Some(session) = sessions.get(&key) else {
            return Ok(None);
        };
        if session.last_used.elapsed() > SESSION_IDLE {
            sessions.remove(&key);
            return Ok(None);
        }
        if session.device_id != device_id {
            return Ok(None);
        }
        session.insz.clone()
    };
    let db = state.db.lock().map_err(internal)?;
    let user = pos_db::queries::users::get_user(&db, &insz).map_err(internal)?;
    Ok(user
        .filter(|user| !user.presence_only)
        .map(|user| SessionUser { key, user }))
}

fn hub(state: &AppState) -> &HandheldState {
    state.session_rules.handheld()
}

// ── Refusals ───────────────────────────────────────────────────

/// An error of the till itself: logged here, `internal` for the client.
fn internal(e: impl std::fmt::Display) -> ErrorBody {
    tracing::error!(%e, "handheld request failed");
    ErrorBody::new(codes::INTERNAL)
}

/// What the client sees of an engine command's refusal. A code a handheld
/// cannot show is replaced by the nearest one it can; the text is logged.
fn refusal(text: &str) -> ErrorBody {
    let code = text.split('|').next().unwrap_or_default();
    let nearest = match code {
        errors::ORDER_ALREADY_CLOSED | errors::TAKEAWAY_NOT_REGISTERED => errors::ORDER_NOT_OPEN,
        errors::LINE_NEEDS_SCALE | errors::PRICE_POSITIVE => errors::PRODUCT_UNAVAILABLE,
        #[cfg(feature = "hubrise")]
        errors::hubrise::MODIFIER_OPEN_PRICE => errors::PRODUCT_UNAVAILABLE,
        errors::FIRST_PIN_NEEDS_MANAGER => errors::PIN_SETUP_REQUIRED,
        // The till is waiting for the FDM: the same call works later.
        errors::ORDER_SIGN_PENDING | errors::SIGNING_BUSY => {
            return ErrorBody::new(codes::FDM).with("detail", code);
        }
        _ => {
            let body = ErrorBody::from_engine(text);
            if body.code == codes::INTERNAL {
                tracing::error!(%text, "handheld request refused");
            }
            return body;
        }
    };
    ErrorBody::new(nearest)
}

/// No handheld operation while the till trains (plan D21).
fn refuse_in_training(state: &AppState) -> Result<(), ErrorBody> {
    if state.config.lock().map_err(internal)?.training_mode {
        return Err(ErrorBody::new(codes::HANDHELD_TRAINING));
    }
    Ok(())
}

/// A request id or payment reference: a UUID in its usual spelling, so one
/// request has one name.
fn check_uuid(text: &str) -> Result<(), ErrorBody> {
    let ok = uuid::Uuid::parse_str(text).is_ok_and(|id| id.to_string() == text);
    if ok {
        Ok(())
    } else {
        Err(ErrorBody::new(codes::BAD_REQUEST))
    }
}

/// The establishment's language, the one of the fiscal names.
fn language(state: &AppState) -> Result<&'static str, ErrorBody> {
    let config = state.config.lock().map_err(internal)?;
    Ok(pos_fiscal::ticket::ReceiptLanguage::from_code(&config.language).code())
}

/// `text`, trimmed, at most `max` characters; `None` when empty.
fn short(text: &str, max: usize) -> Option<String> {
    let text: String = text.trim().chars().take(max).collect();
    (!text.is_empty()).then_some(text)
}

// ── Sweep ──────────────────────────────────────────────────────

/// Every minute: a payment without a result for 10 minutes becomes
/// `unknown`, and old requests are forgotten. Ends with the engine.
pub(crate) async fn run_sweep(state: Arc<AppState>) {
    let mut tick = tokio::time::interval(SWEEP);
    loop {
        tokio::select! {
            () = state.shutdown_token.cancelled() => return,
            _ = tick.tick() => sweep(&state).await,
        }
    }
}

/// One pass of the sweep.
pub async fn sweep(state: &AppState) {
    let passed = state.db.lock().map_err(errors::internal).and_then(|db| {
        let given_up = store::give_up_waiting(&db).map_err(errors::internal)?;
        store::prune_requests(&db).map_err(errors::internal)?;
        Ok(given_up)
    });
    match passed {
        Ok(0) => {}
        Ok(n) => tracing::warn!(n, "handheld payment(s) without a result: now unknown"),
        Err(e) => tracing::error!(%e, "handheld sweep failed"),
    }
    // The FDM monitor polls only while someone is logged in at the till; the
    // handhelds show its last answer.
    let till_open = state.session.lock().is_ok_and(|s| s.is_some());
    hub(state).end_sessions(|session| session.last_used.elapsed() > SESSION_IDLE);
    let handheld_open = hub(state).sessions.lock().is_ok_and(|s| !s.is_empty());
    if !till_open
        && handheld_open
        && let Err(e) =
            crate::commands::fdm_monitor::check(state, crate::commands::fdm_monitor::Wake::No).await
    {
        tracing::warn!(%e, "FDM check for the handhelds failed");
    }
}
