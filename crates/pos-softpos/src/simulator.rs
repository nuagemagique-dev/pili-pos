//! The simulated provider: an activity of the handheld app itself, where the
//! tester picks the result. Development builds only (feature `simulator`): a
//! simulated approval signs a sale as paid.
//!
//! The activity gets `SIM_SESSION` and `SIM_KIND` (`charge` or `recover`),
//! for a charge also `SIM_REFERENCE` and `SIM_AMOUNT` (cents). It remembers
//! the result by session, and replies `SIM_RESULT` (`approved`, `declined`,
//! `cancelled`, `unknown`), `SIM_REFERENCE`, `SIM_AMOUNT` and `SIM_BRAND`.

use std::collections::BTreeMap;

use crate::{
    AppLaunch, AppResponse, Approval, ChargeRequest, Outcome, ProviderKind, SoftPosError,
    SoftPosProvider, card, check, check_session, unknown,
};

const ACTION: &str = "dev.nuagemagique.pilipos.waiter.SIMULATE_PAYMENT";

#[derive(Debug)]
pub(crate) struct Simulator;

fn launch(extras: &[(&str, &str)]) -> AppLaunch {
    AppLaunch {
        action: ACTION.to_owned(),
        package: None,
        extras: extras
            .iter()
            .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
            .collect(),
    }
}

fn read(request: &ChargeRequest, response: &AppResponse) -> Outcome {
    let Some(extras) = &response.extras else {
        return unknown("the payment app returned nothing");
    };
    let get = |key: &str| BTreeMap::get(extras, key).map(String::as_str);
    if get("SIM_REFERENCE") != Some(request.reference.as_str()) {
        return unknown("the answer is for another reference");
    }
    match get("SIM_RESULT") {
        Some("approved") => {
            let amount = get("SIM_AMOUNT").and_then(|a| a.parse::<i64>().ok());
            if amount != Some(request.amount_cents) {
                return unknown("approved for another amount");
            }
            let (brand, card_type) = card::brand(get("SIM_BRAND").unwrap_or_default());
            Outcome::Approved(Approval {
                amount_cents: request.amount_cents,
                card_type,
                brand,
                provider_reference: None,
                authorisation_code: None,
                masked_pan: None,
            })
        }
        Some("declined") => Outcome::Declined {
            reason: "declined by the simulator".to_owned(),
        },
        Some("cancelled") => Outcome::Cancelled,
        _ => unknown("the simulator does not know the result"),
    }
}

impl SoftPosProvider for Simulator {
    fn kind(&self) -> ProviderKind {
        ProviderKind::Simulator
    }

    fn charge(&self, request: &ChargeRequest, session: &str) -> Result<AppLaunch, SoftPosError> {
        check(request, session)?;
        Ok(launch(&[
            ("SIM_SESSION", session),
            ("SIM_KIND", "charge"),
            ("SIM_REFERENCE", &request.reference),
            ("SIM_AMOUNT", &request.amount_cents.to_string()),
        ]))
    }

    fn recover(&self, session: &str) -> Result<AppLaunch, SoftPosError> {
        check_session(session)?;
        Ok(launch(&[("SIM_SESSION", session), ("SIM_KIND", "recover")]))
    }

    fn read_charge(&self, request: &ChargeRequest, response: &AppResponse) -> Outcome {
        read(request, response)
    }

    fn read_recovery(&self, request: &ChargeRequest, response: &AppResponse) -> Outcome {
        read(request, response)
    }
}
