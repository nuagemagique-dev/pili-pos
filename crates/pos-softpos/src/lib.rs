//! Card payment on the waiter handheld itself (`SoftPOS`).
//!
//! A provider builds the launch of its payment app and reads what comes
//! back; [`next`] is the state machine of one charge. No Android code and no
//! network. Contract: `docs/internal/design/WAITER_HANDHELD_PLAN.md`,
//! section 2.5.
//!
//! Stub: the signatures are final, [`provider`] and [`next`] refuse
//! everything until work package WP2.

use std::collections::BTreeMap;
use std::fmt::Debug;

use serde::{Deserialize, Serialize};

/// One charge, always in EUR.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChargeRequest {
    pub reference: String,
    pub amount_cents: i64,
    pub language: String,
}

/// The Android intent that opens the payment app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppLaunch {
    pub action: String,
    /// The app's own package when `None`.
    pub package: Option<String>,
    pub extras: BTreeMap<String, String>,
}

/// What the payment app returned.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppResponse {
    /// `extras` of the returned intent; `None` when the app returned nothing.
    pub extras: Option<BTreeMap<String, String>>,
}

/// What an answer of the payment app means.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Approved(Approval),
    Declined {
        reason: String,
    },
    Cancelled,
    /// The money may have moved: never charge again on this answer.
    Unknown {
        detail: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Approval {
    pub amount_cents: i64,
    pub card_type: CardType,
    pub brand: Option<String>,
    pub provider_reference: Option<String>,
    pub authorisation_code: Option<String>,
    /// The last 4 digits only.
    pub masked_pan: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CardType {
    Debit,
    Credit,
    Unknown,
}

/// A payment app on the handheld.
pub trait SoftPosProvider: Debug + Send + Sync {
    fn kind(&self) -> ProviderKind;
    fn charge(&self, request: &ChargeRequest, session: &str) -> Result<AppLaunch, SoftPosError>;
    /// Ask what became of `session`. Never starts a new charge.
    fn recover(&self, session: &str) -> Result<AppLaunch, SoftPosError>;
    fn read_charge(&self, request: &ChargeRequest, response: &AppResponse) -> Outcome;
    fn read_recovery(&self, request: &ChargeRequest, response: &AppResponse) -> Outcome;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderKind {
    Simulator,
    WorldlineTap,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SoftPosError {
    /// The provider was never validated and the till does not accept that.
    #[error("payment provider not validated")]
    Unvalidated,
    #[error("payment provider not in this build")]
    NotInThisBuild,
    #[error("invalid payment request: {0}")]
    InvalidRequest(String),
}

/// The provider of `kind`.
#[expect(
    clippy::fn_params_excessive_bools,
    reason = "signature frozen by the plan, section 2.5"
)]
pub fn provider(
    _kind: ProviderKind,
    _accept_unvalidated: bool,
) -> Result<Box<dyn SoftPosProvider>, SoftPosError> {
    Err(SoftPosError::NotInThisBuild)
}

/// Where one charge is. `pos-handheld` persists every returned state before
/// acting on it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChargeState {
    /// Reference drawn, intent not confirmed by the till.
    Requested,
    /// The till accepted, the app is not opened.
    Ready,
    /// Written BEFORE `startActivity`.
    Launched,
    /// Written before the recovery launch.
    Recovering { tries: u32 },
    /// Outcome known or given up as unknown; not acknowledged by the till.
    Resolved(Final),
    /// The till acknowledged.
    Reported(Final),
    /// Sale signed; ticket held.
    Signed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Final {
    Approved(Approval),
    Declined {
        reason: String,
    },
    Cancelled,
    /// The payment app was never opened.
    NotSent {
        detail: String,
    },
    Unknown {
        detail: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    IntentAccepted,
    IntentRefused { code: String },
    GaveUp,
    Launching,
    Answer(Outcome),
    NoAnswer,
    RecoveryStarted,
    RecoveryAnswer(Outcome),
    Acknowledged,
    SaleSigned,
    Restarted,
}

/// `event` cannot happen in `state`. Names only: no payment data in an error
/// text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("{event} is not possible in the state {state}")]
pub struct InvalidTransition {
    pub state: &'static str,
    pub event: &'static str,
}

impl ChargeState {
    fn name(&self) -> &'static str {
        match self {
            Self::Requested => "requested",
            Self::Ready => "ready",
            Self::Launched => "launched",
            Self::Recovering { .. } => "recovering",
            Self::Resolved(_) => "resolved",
            Self::Reported(_) => "reported",
            Self::Signed => "signed",
        }
    }
}

impl Event {
    fn name(&self) -> &'static str {
        match self {
            Self::IntentAccepted => "intent_accepted",
            Self::IntentRefused { .. } => "intent_refused",
            Self::GaveUp => "gave_up",
            Self::Launching => "launching",
            Self::Answer(_) => "answer",
            Self::NoAnswer => "no_answer",
            Self::RecoveryStarted => "recovery_started",
            Self::RecoveryAnswer(_) => "recovery_answer",
            Self::Acknowledged => "acknowledged",
            Self::SaleSigned => "sale_signed",
            Self::Restarted => "restarted",
        }
    }
}

/// The state after `event`. Pure.
#[expect(
    clippy::needless_pass_by_value,
    reason = "stub: the real transitions move the outcome out of the event"
)]
pub fn next(state: &ChargeState, event: Event) -> Result<ChargeState, InvalidTransition> {
    Err(InvalidTransition {
        state: state.name(),
        event: event.name(),
    })
}
