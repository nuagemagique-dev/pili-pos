//! What a manager does at the till: the switch, the payment provider, the
//! pairing code and the revocation of a device. Never routed.

use pos_db::handheld::{self as store, DeviceRow, MAX_DEVICES, SettingsRow};
use pos_db::queries::eft::Status;
use pos_lan_types::{CardResult, codes, encode_token};
use tokio::time::Instant;

use super::login::Pairing;
use super::{hub, random, sha256, short};
use crate::commands::access::{self, Access};
use crate::commands::{errors, table_plan};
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
    /// How many payments [`open_payments`] lists.
    pub open_payments: u32,
}

/// Where a payment of [`open_payments`] stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenPaymentState {
    /// On the handheld now, or its result is on its way.
    InProgress,
    /// Nobody knows: a manager reads the payment app's journal.
    Unknown,
    /// The card was charged, no sale settled it yet.
    ApprovedUnsold,
    /// Charged after it was closed as not charged: money to give back.
    Conflict,
}

/// A handheld payment a person has to look at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenPayment {
    /// For `do_eft_resolve_by_hand` and [`acknowledge_conflict`].
    pub payment_id: i64,
    pub order_id: i64,
    pub table_label: String,
    /// What the card was charged, for a conflict.
    pub amount_cents: i64,
    pub device_name: String,
    pub user_name: String,
    /// UTC, as the database has it.
    pub created_at: String,
    pub state: OpenPaymentState,
    pub reference: String,
    pub provider_reference: Option<String>,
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
        open_payments: u32::try_from(
            store::payments_to_settle(&db)
                .map_err(errors::internal)?
                .len(),
        )
        .unwrap_or(u32::MAX),
    })
}

/// The handheld payments that are not over: without a final answer, approved
/// but not sold, or in conflict. Oldest first.
pub fn open_payments(state: &AppState) -> Result<Vec<OpenPayment>, String> {
    access::operator(state, Access::Admin)?;
    let zones = table_plan::zone_by_table(state)?;
    let rows = {
        let db = state.db.lock().map_err(errors::internal)?;
        store::payments_to_settle(&db).map_err(errors::internal)?
    };
    Ok(rows
        .into_iter()
        .map(|row| {
            let payment = row.payment;
            let charged = row
                .conflict_json
                .as_deref()
                .and_then(|json| serde_json::from_str::<CardResult>(json).ok());
            let (amount_cents, provider_reference) = match charged {
                Some(CardResult::Approved {
                    amount_cents,
                    provider_reference,
                    ..
                }) => (amount_cents, provider_reference),
                _ => (payment.amount_cents, payment.terminal_reference),
            };
            OpenPayment {
                payment_id: payment.id,
                order_id: payment.order_id,
                table_label: row.table_number.map_or_else(String::new, |table| {
                    let zone = zones.get(&table).map(String::as_str);
                    pos_core::table_plan::label(zone, i64::from(table))
                }),
                amount_cents,
                device_name: row.device_name,
                user_name: row.user_name.unwrap_or_default(),
                created_at: payment.created_at,
                state: match payment.status {
                    _ if row.conflict_json.is_some() => OpenPaymentState::Conflict,
                    Status::Sent => OpenPaymentState::InProgress,
                    Status::Approved => OpenPaymentState::ApprovedUnsold,
                    _ => OpenPaymentState::Unknown,
                },
                reference: payment.reference,
                provider_reference,
            }
        })
        .collect())
}

/// A manager, with their PIN, takes note of a conflict: they give the money
/// back on the payment app. The payment leaves the list; who and when stay
/// in the database. `not_found` for a payment without a conflict.
pub fn acknowledge_conflict(state: &AppState, payment_id: i64, pin: &str) -> Result<(), String> {
    let manager = access::operator(state, Access::Admin)?;
    let manager = access::confirmed_operator(state, &manager.insz, pin, Access::Admin)?;
    let db = state.db.lock().map_err(errors::internal)?;
    if !store::acknowledge_conflict(&db, payment_id, &manager.insz).map_err(errors::internal)? {
        return Err(codes::NOT_FOUND.into());
    }
    tracing::warn!(payment_id, "conflict of a handheld payment acknowledged");
    Ok(())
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
    });
    Ok(PairingStarted {
        secret: encode_token(&secret),
        expires_at: (chrono::Utc::now() + lifetime)
            .to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
        device_name,
    })
}

/// Give up the pairing code on screen, if there is one. No role: it only
/// closes a door, also when the till locked itself with the code on screen.
pub fn cancel_pairing(state: &AppState) -> Result<(), String> {
    void_pairing(state)
}

/// The code belongs to the manager's session at the till: it ends with it.
pub(crate) fn void_pairing(state: &AppState) -> Result<(), String> {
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
