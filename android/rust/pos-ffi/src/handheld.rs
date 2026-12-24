//! The waiter handhelds, for the till's settings page and its start hook (feature `handheld`, off
//! by default and never in the certified library).
//!
//! [`HandheldAdmin`] holds the server (`pos-lan`) of one engine. It is an object of its own because
//! every method of `PosEngine` mirrors a certified command. [`handheld_admin`] makes it: one per
//! engine, kept as long as the engine; the server ends with `PosEngine::shutdown` or when it is
//! switched off, not when this object goes.
//!
//! Contract: `docs/internal/design/WAITER_HANDHELD_PLAN.md`, section 2.7. Except
//! `start_if_enabled`, every method needs a manager logged in at the till (`forbidden`).

use std::collections::HashMap;
use std::sync::Arc;

use pos_engine::Engine;
use pos_engine::commands::handheld as engine;
use pos_lan::Handhelds;
use pos_lan::types::codes;

use crate::core::PosEngine;
use crate::error::PosError;

/// The codes of the engine's handheld commands that are in none of its code lists.
const CODES: [&str; 8] = [
    engine::HANDHELD_DISABLED,
    engine::HANDHELD_NAME_INVALID,
    engine::HANDHELD_PAYMENT_OPEN,
    engine::HANDHELD_PROVIDER_INVALID,
    engine::HANDHELD_SIGN_PENDING,
    codes::NOT_FOUND,
    codes::SOFTPOS_UNVALIDATED,
    codes::TOO_MANY_DEVICES,
];

/// The settings page of the handhelds.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct HandheldStatus {
    pub enabled: bool,
    /// `192.168.1.20:8743`, `None` when the server does not listen or the till has no network.
    pub listening: Option<String>,
    /// `none`, `simulator` or `worldline_tap`.
    pub provider: String,
    pub accept_unvalidated: bool,
    /// This build accepts the simulated payment provider.
    pub simulator_build: bool,
    /// The latest first, revoked ones included. Empty from `start_if_enabled`.
    pub devices: Vec<PairedDevice>,
    /// How many payments `open_payments` lists. 0 from `start_if_enabled`.
    pub open_payments: i64,
}

/// A handheld payment a person has to look at.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct HandheldPayment {
    /// For `PosEngine.eft_resolve_by_hand` (`Unknown`) and `acknowledge_conflict` (`Conflict`).
    pub payment_id: i64,
    pub order_id: i64,
    pub table_label: String,
    /// What the card was charged, for a `Conflict`.
    pub amount_cents: i64,
    pub device_name: String,
    pub user_name: String,
    /// UTC, as the database has it (`2026-12-24 18:42:00`).
    pub created_at: String,
    pub state: HandheldPaymentState,
    pub reference: String,
    pub provider_reference: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum HandheldPaymentState {
    /// On the handheld now, or its result is on its way.
    InProgress,
    /// Nobody knows: read the payment app's journal, then resolve by hand.
    Unknown,
    /// The card was charged, no sale settled it yet: finish the table at the till.
    ApprovedUnsold,
    /// Charged after a manager declined it: refund it on the payment app, then acknowledge.
    Conflict,
}

impl From<engine::OpenPayment> for HandheldPayment {
    fn from(payment: engine::OpenPayment) -> Self {
        Self {
            payment_id: payment.payment_id,
            order_id: payment.order_id,
            table_label: payment.table_label,
            amount_cents: payment.amount_cents,
            device_name: payment.device_name,
            user_name: payment.user_name,
            created_at: payment.created_at,
            state: match payment.state {
                engine::OpenPaymentState::InProgress => HandheldPaymentState::InProgress,
                engine::OpenPaymentState::Unknown => HandheldPaymentState::Unknown,
                engine::OpenPaymentState::ApprovedUnsold => HandheldPaymentState::ApprovedUnsold,
                engine::OpenPaymentState::Conflict => HandheldPaymentState::Conflict,
            },
            reference: payment.reference,
            provider_reference: payment.provider_reference,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct PairedDevice {
    pub id: i64,
    pub name: String,
    pub hardware_id: String,
    /// The hardware id was typed by the manager, not read from the device.
    pub typed: bool,
    /// UTC, as the database has it (`2026-12-24 18:42:00`), like `last_seen_at`.
    pub paired_at: String,
    pub last_seen_at: Option<String>,
    pub revoked: bool,
}

/// A pairing code to show, for one device.
#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct PairingView {
    /// The text of the QR code. It holds a secret: never log it.
    pub qr_text: String,
    /// RFC 3339, UTC.
    pub expires_at: String,
    pub device_name: String,
}

impl std::fmt::Debug for PairingView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PairingView")
            .field("qr_text", &"***")
            .field("expires_at", &self.expires_at)
            .field("device_name", &self.device_name)
            .finish()
    }
}

impl From<pos_lan::Status> for HandheldStatus {
    fn from(status: pos_lan::Status) -> Self {
        let settings = status.admin.settings;
        Self {
            enabled: settings.enabled,
            listening: status.listening,
            provider: settings.provider,
            accept_unvalidated: settings.accept_unvalidated,
            simulator_build: status.admin.simulator_build,
            devices: status
                .admin
                .devices
                .into_iter()
                .map(|device| PairedDevice {
                    id: device.id,
                    name: device.name,
                    hardware_id: device.hardware_id,
                    typed: device.hardware_id_source == "typed",
                    paired_at: device.paired_at,
                    last_seen_at: device.last_seen_at,
                    revoked: device.revoked_at.is_some(),
                })
                .collect(),
            open_payments: i64::from(status.admin.open_payments),
        }
    }
}

/// The handheld server of one engine and its settings page.
#[derive(uniffi::Object)]
pub struct HandheldAdmin {
    engine: Arc<PosEngine>,
    handhelds: Arc<Handhelds>,
}

impl std::fmt::Debug for HandheldAdmin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HandheldAdmin").finish_non_exhaustive()
    }
}

/// The administration of `engine`. Make one and keep it: a second one cannot open the port.
#[uniffi::export]
#[expect(
    clippy::unused_async,
    reason = "every exported function is async (check_command_parity.py, H1)"
)]
pub async fn handheld_admin(engine: Arc<PosEngine>) -> Arc<HandheldAdmin> {
    HandheldAdmin::with_options(engine, pos_lan::Options::default())
}

impl HandheldAdmin {
    /// [`handheld_admin`] on another address or port, for the tests.
    #[doc(hidden)]
    pub fn with_options(engine: Arc<PosEngine>, options: pos_lan::Options) -> Arc<Self> {
        Arc::new(Self {
            engine,
            handhelds: Arc::new(Handhelds::new(options)),
        })
    }

    /// Run `call` on the engine's runtime, where the server lives too.
    async fn run<T, F, Fut>(&self, call: F) -> Result<T, PosError>
    where
        F: FnOnce(Arc<Handhelds>, Arc<Engine>) -> Fut,
        Fut: Future<Output = Result<T, String>> + Send + 'static,
        T: Send + 'static,
    {
        let handhelds = Arc::clone(&self.handhelds);
        self.engine
            .spawn(|engine| call(handhelds, engine))
            .await
            .map_err(coded)
    }
}

/// A handheld code as [`PosError::Coded`]: `from_engine` only knows the certified lists.
fn coded(error: PosError) -> PosError {
    match error {
        PosError::Internal { detail } if CODES.contains(&detail.as_str()) => PosError::Coded {
            code: detail,
            params: HashMap::new(),
        },
        other => other,
    }
}

#[uniffi::export]
impl HandheldAdmin {
    /// After the engine opened: listen, if a manager left the switch on. Needs nobody logged in.
    /// Enabled without `listening`: the port was taken or the network is down; call it again.
    pub async fn start_if_enabled(&self) -> Result<HandheldStatus, PosError> {
        self.run(|handhelds, engine| async move { handhelds.start_if_enabled(&engine).await })
            .await
            .map(Into::into)
    }

    pub async fn status(&self) -> Result<HandheldStatus, PosError> {
        self.run(|handhelds, engine| async move { handhelds.status(&engine).await })
            .await
            .map(Into::into)
    }

    /// Off is refused with `handheld_payment_open` or `handheld_sign_pending`.
    #[expect(
        clippy::fn_params_excessive_bools,
        reason = "UniFFI export: the argument is part of the Kotlin API"
    )]
    pub async fn set_enabled(&self, enabled: bool) -> Result<HandheldStatus, PosError> {
        self.run(
            move |handhelds, engine| async move { handhelds.set_enabled(&engine, enabled).await },
        )
        .await
        .map(Into::into)
    }

    /// `softpos_unvalidated` for `worldline_tap` without `accept_unvalidated`;
    /// `handheld_provider_invalid` for one this build does not have.
    #[expect(
        clippy::fn_params_excessive_bools,
        reason = "UniFFI export: the argument is part of the Kotlin API"
    )]
    pub async fn set_provider(
        &self,
        provider: String,
        accept_unvalidated: bool,
    ) -> Result<HandheldStatus, PosError> {
        self.run(move |handhelds, engine| async move {
            handhelds
                .set_provider(&engine, provider, accept_unvalidated)
                .await
        })
        .await
        .map(Into::into)
    }

    /// The QR code for one new device, valid 5 minutes; it replaces the one shown before.
    /// `handheld_disabled`, `handheld_name_invalid` or `too_many_devices` when refused.
    pub async fn begin_pairing(&self, device_name: String) -> Result<PairingView, PosError> {
        let view = self
            .run(move |handhelds, engine| async move {
                handhelds.begin_pairing(&engine, device_name).await
            })
            .await?;
        Ok(PairingView {
            qr_text: view.qr_text,
            expires_at: view.expires_at,
            device_name: view.device_name,
        })
    }

    pub async fn cancel_pairing(&self) -> Result<(), PosError> {
        self.run(|handhelds, engine| async move { handhelds.cancel_pairing(&engine).await })
            .await
    }

    /// The device can do nothing more, at once. A payment it had not reported becomes `unknown`.
    pub async fn revoke(&self, device_id: i64) -> Result<HandheldStatus, PosError> {
        self.run(move |handhelds, engine| async move { handhelds.revoke(&engine, device_id).await })
            .await
            .map(Into::into)
    }

    /// The payments that are not over, oldest first: without a final answer, approved but not
    /// sold, or in conflict. Resolve an `Unknown` one with `PosEngine.eft_resolve_by_hand`.
    pub async fn open_payments(&self) -> Result<Vec<HandheldPayment>, PosError> {
        let payments = self
            .run(|handhelds, engine| async move { handhelds.open_payments(&engine).await })
            .await?;
        Ok(payments.into_iter().map(Into::into).collect())
    }

    /// The manager took note of a `Conflict` and gives the money back on the payment app. `pin` is
    /// theirs. `not_found` for a payment without a conflict.
    pub async fn acknowledge_conflict(&self, payment_id: i64, pin: String) -> Result<(), PosError> {
        self.run(move |handhelds, engine| async move {
            handhelds
                .acknowledge_conflict(&engine, payment_id, pin)
                .await
        })
        .await
    }
}
