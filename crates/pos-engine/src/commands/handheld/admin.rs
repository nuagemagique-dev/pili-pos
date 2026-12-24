//! What a manager does at the till: the switch, the payment provider, the
//! pairing code and the revocation of a device. Never routed.

use pos_db::handheld::{self as store, DeviceRow, MAX_DEVICES, SettingsRow};
use pos_lan_types::{codes, encode_token};
use tokio::time::Instant;

use super::login::Pairing;
use super::{hub, random, sha256, short};
use crate::commands::access::{self, Access};
use crate::commands::errors;
use crate::state::AppState;

/// A handheld payment has no final answer: not switched off before a manager
/// or the handheld gives it.
pub const HANDHELD_PAYMENT_OPEN: &str = "handheld_payment_open";
/// A sign request waits for the FDM's answer: not switched off before.
pub const HANDHELD_SIGN_PENDING: &str = "handheld_sign_pending";
/// Pairing while the handhelds are switched off.
pub const HANDHELD_DISABLED: &str = "handheld_disabled";
/// A device name that is empty or longer than 40 characters.
pub const HANDHELD_NAME_INVALID: &str = "handheld_name_invalid";
/// A provider this build does not know (the simulator, in a shipped build).
pub const HANDHELD_PROVIDER_INVALID: &str = "handheld_provider_invalid";

const PAIRING_MINUTES: u64 = 5;
const NAME_MAX: usize = 40;

/// The settings page of the till.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdminStatus {
    pub settings: SettingsRow,
    /// This build accepts the simulated payment provider.
    pub simulator_build: bool,
    /// Every device ever paired, revoked ones included, the latest first.
    pub devices: Vec<DeviceRow>,
}

/// A pairing code to show. The server adds its address and fingerprint.
#[derive(Clone, PartialEq, Eq)]
pub struct PairingStarted {
    /// For `PairingCode::secret`.
    pub secret: String,
    /// RFC 3339, UTC.
    pub expires_at: String,
    pub device_name: String,
}

impl std::fmt::Debug for PairingStarted {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PairingStarted")
            .field("secret", &"***")
            .field("expires_at", &self.expires_at)
            .field("device_name", &self.device_name)
            .finish()
    }
}

/// The settings as stored, for the server's own start. No role.
pub fn settings(state: &AppState) -> Result<SettingsRow, String> {
    let db = state.db.lock().map_err(errors::internal)?;
    store::settings(&db).map_err(errors::internal)
}

pub fn status_for_admin(state: &AppState) -> Result<AdminStatus, String> {
    access::operator(state, Access::Admin)?;
    let db = state.db.lock().map_err(errors::internal)?;
    Ok(AdminStatus {
        settings: store::settings(&db).map_err(errors::internal)?,
        simulator_build: cfg!(feature = "handheld-simulator"),
        devices: store::devices(&db).map_err(errors::internal)?,
    })
}

/// Switch the handhelds on or off. Off is refused while a handheld payment
/// has no final answer or the FDM owes one: after it the certified build may
/// open this database (plan 2.8). Off ends the pairing and every session.
#[expect(
    clippy::fn_params_excessive_bools,
    reason = "the position of a switch, as the settings page has it"
)]
pub fn set_enabled(state: &AppState, enabled: bool) -> Result<AdminStatus, String> {
    access::operator(state, Access::Admin)?;
    {
        let db = state.db.lock().map_err(errors::internal)?;
        let tx = store::write(&db).map_err(errors::internal)?;
        if !enabled {
            if !store::open_payments(&tx)
                .map_err(errors::internal)?
                .is_empty()
            {
                return Err(HANDHELD_PAYMENT_OPEN.into());
            }
            if pos_db::queries::pending_signs::open(&tx)
                .map_err(errors::internal)?
                .is_some()
            {
                return Err(HANDHELD_SIGN_PENDING.into());
            }
        }
        store::set_enabled(&tx, enabled).map_err(errors::internal)?;
        tx.commit().map_err(errors::internal)?;
    }
    if !enabled {
        void_pairing(state)?;
        hub(state).end_sessions(|_| true);
    }
    tracing::info!(enabled, "handhelds switched");
    status_for_admin(state)
}

/// Choose who takes the card: `none`, `worldline_tap` (only with
/// `accept_unvalidated`: its answers are not validated yet) or, in a
/// development build, `simulator`.
#[expect(
    clippy::fn_params_excessive_bools,
    reason = "a checkbox of the settings page, stored as it is"
)]
pub fn set_provider(
    state: &AppState,
    provider: &str,
    accept_unvalidated: bool,
) -> Result<AdminStatus, String> {
    access::operator(state, Access::Admin)?;
    match provider {
        "none" => {}
        "simulator" if cfg!(feature = "handheld-simulator") => {}
        "worldline_tap" if accept_unvalidated => {}
        "worldline_tap" => return Err(codes::SOFTPOS_UNVALIDATED.into()),
        _ => return Err(HANDHELD_PROVIDER_INVALID.into()),
    }
    {
        let db = state.db.lock().map_err(errors::internal)?;
        store::set_provider(&db, provider, accept_unvalidated).map_err(errors::internal)?;
    }
    tracing::info!(
        provider,
        accept_unvalidated,
        "handheld payment provider set"
    );
    status_for_admin(state)
}

/// Start pairing a device that will be called `device_name`: a single-use
/// code, valid 5 minutes. A new code replaces the one shown before.
pub fn begin_pairing(state: &AppState, device_name: &str) -> Result<PairingStarted, String> {
    let manager = access::operator(state, Access::Admin)?;
    let device_name = short(device_name, NAME_MAX + 1)
        .filter(|name| name.chars().count() <= NAME_MAX)
        .ok_or(HANDHELD_NAME_INVALID)?;
    {
        let db = state.db.lock().map_err(errors::internal)?;
        if !store::settings(&db).map_err(errors::internal)?.enabled {
            return Err(HANDHELD_DISABLED.into());
        }
        let live = store::devices(&db)
            .map_err(errors::internal)?
            .iter()
            .filter(|device| device.revoked_at.is_none())
            .count();
        if live >= MAX_DEVICES {
            return Err(codes::TOO_MANY_DEVICES.into());
        }
    }
    let secret = random::<16>()?;
    let lifetime = std::time::Duration::from_mins(PAIRING_MINUTES);
    *hub(state).pairing.lock().map_err(errors::internal)? = Some(Pairing {
        secret: sha256(&secret),
        device_name: device_name.clone(),
        manager_insz: manager.insz,
        expires: Instant::now() + lifetime,
        tries: 0,
    });
    Ok(PairingStarted {
        secret: encode_token(&secret),
        expires_at: (chrono::Utc::now() + lifetime)
            .to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
        device_name,
    })
}

/// Give up the pairing code on screen, if there is one.
pub fn cancel_pairing(state: &AppState) -> Result<(), String> {
    access::operator(state, Access::Admin)?;
    void_pairing(state)
}

fn void_pairing(state: &AppState) -> Result<(), String> {
    *hub(state).pairing.lock().map_err(errors::internal)? = None;
    Ok(())
}

/// Revoke a device: its token is dead at once and its sessions end. A
/// payment it had not reported becomes `unknown`: a manager settles it by
/// hand from the provider's journal. A device already revoked stays so.
pub fn revoke(state: &AppState, device_id: i64) -> Result<AdminStatus, String> {
    let manager = access::operator(state, Access::Admin)?;
    {
        let db = state.db.lock().map_err(errors::internal)?;
        store::revoke_device(&db, device_id, &manager.insz).map_err(errors::internal)?;
    }
    hub(state).end_sessions(|session| session.device_id == device_id);
    tracing::warn!(device_id, "handheld revoked");
    status_for_admin(state)
}
