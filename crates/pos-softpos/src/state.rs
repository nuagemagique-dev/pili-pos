//! The state machine of one charge.
//!
//! Two properties hold on every path (searched exhaustively in
//! `tests/state_machine.rs`): a charge is launched at most once, and once
//! launched it can never become "not sent". When nobody can say what
//! happened, the answer is `Unknown`.

use crate::{ChargeState, Event, Final, InvalidTransition, Outcome};

/// Recovery launches that may end without a final answer before the payment
/// is given up as unknown.
const RECOVERY_TRIES: u32 = 3;

/// What an outcome settles; the detail when it settles nothing.
fn settle(outcome: Outcome) -> Result<Final, String> {
    match outcome {
        Outcome::Approved(approval) => Ok(Final::Approved(approval)),
        Outcome::Declined { reason } => Ok(Final::Declined { reason }),
        Outcome::Cancelled => Ok(Final::Cancelled),
        Outcome::Unknown { detail } => Err(detail),
    }
}

fn not_sent(detail: &str) -> ChargeState {
    ChargeState::Resolved(Final::NotSent {
        detail: detail.to_owned(),
    })
}

/// One recovery launch ended without a final answer.
fn failed_try(tries: u32, detail: String) -> ChargeState {
    let tries = tries.saturating_add(1);
    if tries >= RECOVERY_TRIES {
        ChargeState::Resolved(Final::Unknown { detail })
    } else {
        ChargeState::Recovering { tries }
    }
}

/// The state after `event`. Pure.
///
/// Repeats that change nothing (a restart, a second acknowledgement) return
/// the same state. Everything else that is not expected is refused.
pub fn next(state: &ChargeState, event: Event) -> Result<ChargeState, InvalidTransition> {
    use ChargeState as S;
    use Event as E;

    let refused = InvalidTransition {
        state: state.name(),
        event: event.name(),
    };
    let after = match (state, event) {
        // Before the payment app opens: the only ways to `NotSent`.
        (S::Requested, E::IntentAccepted) => S::Ready,
        (S::Requested | S::Ready, E::IntentRefused { code }) => not_sent(&code),
        (S::Requested | S::Ready, E::GaveUp) => not_sent("given up before the payment app opened"),
        (S::Requested | S::Ready, E::Restarted) => {
            not_sent("restarted before the payment app opened")
        }
        // The only launch.
        (S::Ready, E::Launching) => S::Launched,

        (S::Launched, E::Answer(outcome)) => {
            settle(outcome).map_or(S::Recovering { tries: 0 }, S::Resolved)
        }
        (S::Launched, E::NoAnswer | E::Restarted) => S::Recovering { tries: 0 },

        (S::Recovering { tries }, E::RecoveryAnswer(outcome)) => match settle(outcome) {
            Ok(known) => S::Resolved(known),
            Err(detail) => failed_try(*tries, detail),
        },
        (S::Recovering { tries }, E::NoAnswer) => {
            failed_try(*tries, "no answer from the payment app".to_owned())
        }
        // The charge's own answer may arrive late; an approval is never
        // thrown away. Without a final answer, the recovery goes on.
        (S::Recovering { .. }, E::Answer(outcome)) => {
            settle(outcome).map_or_else(|_| state.clone(), S::Resolved)
        }

        // Unknown stays open to a later final answer, and to the till having
        // signed the sale after a manager's decision.
        (
            S::Resolved(Final::Unknown { .. }) | S::Reported(Final::Unknown { .. }),
            E::Answer(outcome) | E::RecoveryAnswer(outcome),
        ) => settle(outcome).map_or_else(|_| state.clone(), S::Resolved),
        (S::Resolved(known) | S::Reported(known), E::Acknowledged) => S::Reported(known.clone()),
        (
            S::Resolved(Final::Approved(_) | Final::Unknown { .. })
            | S::Reported(Final::Approved(_) | Final::Unknown { .. }),
            E::SaleSigned,
        )
        | (S::Signed, E::Acknowledged | E::SaleSigned) => S::Signed,
        // Nothing changes. A restart is not an answer: it uses up no try.
        (S::Recovering { .. } | S::Resolved(_) | S::Reported(_) | S::Signed, E::Restarted)
        | (S::Recovering { .. }, E::RecoveryStarted)
        | (
            S::Resolved(Final::Unknown { .. }) | S::Reported(Final::Unknown { .. }),
            E::RecoveryStarted | E::NoAnswer,
        ) => state.clone(),

        _ => return Err(refused),
    };
    Ok(after)
}
