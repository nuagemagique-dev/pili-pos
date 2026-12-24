//! Pairing a device, the staff list, the PIN login and its clock-in.

use std::sync::Arc;

use hmac::{Hmac, Mac};
use pos_core::user::{SYSTEM_INSZ, User, UserRole};
use pos_db::handheld::{self as store, MAX_DEVICES, NewDevice};
use pos_lan_types::{
    Ack, ErrorBody, HardwareIdSource, LoginReply, LoginRequest, PairReply, PairRequest,
    StaffMember, StaffReply, StaffRole, codes, decode_token, encode_token,
};
use sha2::Sha256;
use tokio::time::Instant;

use super::actor::{self, Actor};
use super::{Caller, Hash, SESSION_IDLE, Session, hub, internal, random, refusal, sha256, short};
use crate::commands::access::Access;
use crate::commands::social::{self, ClockIn};
use crate::commands::{auth, errors};
use crate::state::AppState;

// ── Pairing ────────────────────────────────────────────────────

/// The QR code on the till's screen.
pub(super) struct Pairing {
    /// The hash of its secret.
    pub secret: Hash,
    pub device_name: String,
    pub manager_insz: String,
    pub expires: Instant,
}

/// Pair the device that read the QR code. One answer for every wrong code:
/// used, expired, given up or never made. The code is used up by a pairing
/// that succeeds, not by one refused for its hardware id.
pub fn pair(state: &AppState, request: &PairRequest) -> Result<PairReply, ErrorBody> {
    let (device_name, manager_insz) = check_secret(state, &request.secret)?;
    let id = &request.hardware_id;
    let valid = (4..=64).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._:-".contains(&b));
    if !valid {
        return Err(ErrorBody::new(codes::HARDWARE_ID_INVALID));
    }
    let in_use = || ErrorBody::new(codes::HARDWARE_ID_IN_USE);
    let till_name = {
        let config = state.config.lock().map_err(internal)?;
        if config.device_id.eq_ignore_ascii_case(id) {
            return Err(in_use());
        }
        config.restaurant_name.clone()
    };
    let token = encode_token(&random::<32>().map_err(internal)?);
    let device_id = {
        let db = state.db.lock().map_err(internal)?;
        let tx = store::write(&db).map_err(internal)?;
        let live: Vec<_> = store::devices(&tx)
            .map_err(internal)?
            .into_iter()
            .filter(|device| device.revoked_at.is_none())
            .collect();
        if live.iter().any(|d| d.hardware_id.eq_ignore_ascii_case(id)) {
            return Err(in_use());
        }
        if live.len() >= MAX_DEVICES {
            return Err(ErrorBody::new(codes::TOO_MANY_DEVICES));
        }
        let device_id = store::insert_device(
            &tx,
            &NewDevice {
                name: &device_name,
                hardware_id: id,
                hardware_id_source: match request.hardware_id_source {
                    HardwareIdSource::Device => "device",
                    HardwareIdSource::Typed => "typed",
                },
                model: &short(&request.model, 100).unwrap_or_else(|| "?".into()),
                token_hash: &hex::encode(sha256(token.as_bytes())),
                paired_by_insz: &manager_insz,
            },
        )
        .map_err(internal)?;
        // Taken under the database lock: of two requests with the same code
        // the second finds it gone.
        hub(state)
            .pairing
            .lock()
            .map_err(internal)?
            .take()
            .ok_or_else(|| ErrorBody::new(codes::PAIRING_INVALID))?;
        tx.commit().map_err(internal)?;
        device_id
    };
    tracing::info!(device_id, model = %request.model, "handheld paired");
    Ok(PairReply {
        device_id,
        device_token: token,
        device_name,
        till_name,
    })
}

/// The name and the manager of the live code whose secret is `secret`. A
/// wrong one does not void the code, or anyone on the network could: it has
/// 128 random bits and the server limits the tries of an address.
fn check_secret(state: &AppState, secret: &str) -> Result<(String, String), ErrorBody> {
    let invalid = || ErrorBody::new(codes::PAIRING_INVALID);
    let mut slot = hub(state).pairing.lock().map_err(internal)?;
    let pairing = slot.as_ref().ok_or_else(invalid)?;
    if pairing.expires <= Instant::now() {
        *slot = None;
        return Err(invalid());
    }
    // Hashes are compared, so the time taken says nothing of the secret.
    let right = decode_token(secret).is_some_and(|bytes| sha256(&bytes) == pairing.secret);
    if !right {
        return Err(invalid());
    }
    Ok((pairing.device_name.clone(), pairing.manager_insz.clone()))
}

// ── Staff and login ────────────────────────────────────────────

fn role(user: &User) -> StaffRole {
    match user.role {
        UserRole::Admin => StaffRole::Admin,
        UserRole::Cashier => StaffRole::Cashier,
        UserRole::Waiter => StaffRole::Waiter,
    }
}

/// The name of an employee outside the till: an HMAC of their INSZ, under a
/// key drawn once per start of the till (plan D8).
fn staff_id(state: &AppState, insz: &str) -> Result<String, ErrorBody> {
    let key = {
        let mut slot = hub(state).staff_key.lock().map_err(internal)?;
        match *slot {
            Some(key) => key,
            None => *slot.insert(random().map_err(internal)?),
        }
    };
    let mut mac = Hmac::<Sha256>::new_from_slice(&key).map_err(internal)?;
    mac.update(insz.as_bytes());
    Ok(encode_token(&mac.finalize().into_bytes()))
}

/// The active employees who use the till.
fn staff_users(state: &AppState) -> Result<Vec<User>, ErrorBody> {
    let db = state.db.lock().map_err(internal)?;
    Ok(pos_db::queries::users::list_users(&db)
        .map_err(internal)?
        .into_iter()
        .filter(|u| u.active && !u.presence_only && u.insz != SYSTEM_INSZ)
        .collect())
}

pub fn staff(state: &AppState, _caller: &Caller) -> Result<StaffReply, ErrorBody> {
    let staff = staff_users(state)?
        .into_iter()
        .map(|user| {
            Ok(StaffMember {
                staff_id: staff_id(state, &user.insz)?,
                role: role(&user),
                name: user.name,
            })
        })
        .collect::<Result<_, ErrorBody>>()?;
    Ok(StaffReply { staff })
}

/// Log an employee in on this device, with their PIN and the till's own
/// throttle. The till's session is not touched. A device has one session:
/// the previous one ends. The clock-in is queued for [`sign_clock_ins`].
///
/// Slow on purpose (the PIN hash): not for an async worker.
pub fn login(
    state: &AppState,
    caller: &Caller,
    request: &LoginRequest,
) -> Result<LoginReply, ErrorBody> {
    let mut chosen = None;
    for user in staff_users(state)? {
        if staff_id(state, &user.insz)? == request.staff_id {
            chosen = Some(user.insz);
        }
    }
    let insz = chosen.ok_or_else(|| ErrorBody::new(errors::USER_UNKNOWN))?;
    let user =
        auth::authenticate(state, &insz, Some(request.pin.clone())).map_err(|e| refusal(&e))?;
    // Without a PIN nothing was checked: the first one is set at the till.
    if !user.has_pin {
        return Err(ErrorBody::new(errors::PIN_REQUIRED));
    }
    let device_id = caller.device.id;
    let token = encode_token(&random::<32>().map_err(internal)?);
    let hub = hub(state);
    {
        let mut sessions = hub.sessions.lock().map_err(internal)?;
        sessions.retain(|_, session| session.device_id != device_id);
        sessions.insert(
            sha256(token.as_bytes()),
            Session {
                device_id,
                insz: user.insz.clone(),
                last_used: Instant::now(),
            },
        );
    }
    queue_clock_in(state, Actor::new(user.clone(), &caller.device))?;
    tracing::info!(device_id, "handheld login");
    Ok(LoginReply {
        session_token: token,
        role: role(&user),
        can_charge: Access::Cashier.allows(user.role),
        name: user.name,
        idle_lock_seconds: u32::try_from(SESSION_IDLE.as_secs()).unwrap_or(u32::MAX),
    })
}

/// End the caller's session. Nothing to end is a success.
pub fn logout(state: &AppState, caller: &Caller) -> Result<Ack, ErrorBody> {
    if let Some(session) = &caller.session {
        hub(state)
            .sessions
            .lock()
            .map_err(internal)?
            .remove(&session.key);
    }
    Ok(Ack {})
}

/// End every session of `insz` and forget the clock-in it queued: their shift
/// is over, their PIN is another one or their account is closed.
pub(crate) fn end_user(state: &AppState, insz: &str) {
    let hub = hub(state);
    hub.end_sessions(|session| session.insz == insz);
    if let Ok(mut jobs) = hub.clock_ins.lock() {
        jobs.retain(|job| job.actor.user.insz != insz);
    }
}

// ── Clock-in ───────────────────────────────────────────────────

/// A clock-in a login asked for, until it is signed.
#[derive(Clone)]
pub(super) struct ClockInJob {
    actor: Arc<Actor>,
    queued_at: String,
}

/// The latest login of an employee replaces an older one still waiting.
fn queue_clock_in(state: &AppState, actor: Arc<Actor>) -> Result<(), ErrorBody> {
    // A training till registers no presence for a handheld (plan D21).
    if state.config.lock().map_err(internal)?.training_mode {
        return Ok(());
    }
    let mut jobs = hub(state).clock_ins.lock().map_err(internal)?;
    jobs.retain(|job| job.actor.user.insz != actor.user.insz);
    jobs.push(ClockInJob {
        actor,
        queued_at: chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string(),
    });
    Ok(())
}

/// Clock in the employees who logged in on a handheld and are not on shift,
/// each with their device. The server calls it once the login is answered;
/// what fails (the FDM is down) is tried again before the next send.
pub async fn sign_clock_ins(state: &AppState) {
    let training = state.config.lock().is_ok_and(|c| c.training_mode);
    if training {
        return;
    }
    let jobs = match hub(state).clock_ins.lock() {
        Ok(jobs) => jobs.clone(),
        Err(_) => return,
    };
    for job in jobs {
        let insz = &job.actor.user.insz;
        let same = |j: &ClockInJob| Arc::ptr_eq(&j.actor, &job.actor);
        // Their session ended while the others were signed.
        if !hub(state)
            .clock_ins
            .lock()
            .is_ok_and(|jobs| jobs.iter().any(same))
        {
            continue;
        }
        let clock_in = social::clock_in_if_off_shift(state, insz, &job.queued_at);
        if let ClockIn::Failed(error) = actor::run(&job.actor, clock_in).await {
            tracing::warn!(%error, "clock-in of a handheld login not registered: tried again at the next send");
        } else if let Ok(mut jobs) = hub(state).clock_ins.lock() {
            jobs.retain(|j| !same(j));
        }
    }
}
