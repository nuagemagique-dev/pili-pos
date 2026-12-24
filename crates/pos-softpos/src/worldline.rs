//! Worldline Tap on Mobile, over the Worldline Payment Interface (WPI):
//! Android intents between two apps on the same handheld.
//!
//! **Not validated by Worldline and never run on a device.** Refused unless
//! the till accepts unvalidated providers.
//!
//! Sources:
//!
//! - **D**: the public Tap on Mobile page, "Worldline Payment Interface,
//!   version 2.2.2" (`docs.smartpos.worldline-solutions.com`,
//!   `/Tap-on-Mobile/Partner-Center/Android-Integration/wpi-2-2`), read
//!   again on 2026-12-24 through a tool that summarizes pages, not word for
//!   word.
//! - **R**: `docs/internal/research/research_worldline.md`, section 3.
//!
//! What each backs:
//!
//! - D and R: the payment action, the four request extras, `WPI_RESPONSE`,
//!   the payment JSON, amounts in cents, the result codes, the error
//!   conditions, the brand names, `pan` holding only the last 4 digits.
//! - D: `WPI_SVC_LAST_TRANSACTION` is an *information* service, so its action
//!   is `PROCESS_INFORMATION` (the plan said `PROCESS_TRANSACTION`), without
//!   `WPI_REQUEST` and with the session id of the payment. Its answer has
//!   `WPI_SERVICE_TYPE` (that of the payment found) and `WPI_RESPONSE` only
//!   when the session is known and a transaction ran. Only the last
//!   transaction is remembered.
//! - D and R: a `reference` may hold letters, digits and characters from hex
//!   40 up. That excludes the dash, so the dashes of a UUID travel as `_`.
//! - D: `reference` comes back only when it was sent, `authorizedAmount` is
//!   a string; R saw an integer in WPI 2.3. Both are read.
//! - R only: the package name, and the exact spelling of the JSON keys (the
//!   table of D spells them in several ways). Another spelling reads as
//!   `Unknown`.
//!
//! Not verified, to ask Worldline:
//!
//! - whether `PROCESS_INFORMATION` answers an activity launched for a result:
//!   D calls it a "background action" and does not say how to call it, and
//!   WPI 2.3 uses a bound Messenger service (R). If it does not, every
//!   recovery ends `Unknown` and a manager decides;
//! - the value of `WPI_VERSION`: the sample code says "2.1";
//! - which error conditions guarantee that no money moved. D defines them
//!   without saying so. Only a refusal by the issuer or acquirer and an abort
//!   by the user or the caller are read as "not paid"; all others, network
//!   trouble and timeouts first, are `Unknown`;
//! - Bancontact, the V3H, and the whitelisting of our package.

use std::collections::BTreeMap;

use serde::Serialize;
use serde_json::{Map, Value};

use crate::{
    AppLaunch, AppResponse, Approval, CardType, ChargeRequest, Outcome, ProviderKind, SoftPosError,
    SoftPosProvider, card, check, check_session, unknown,
};

const PAYMENT_ACTION: &str = "com.worldline.payment.action.PROCESS_TRANSACTION";
const INFORMATION_ACTION: &str = "com.worldline.payment.action.PROCESS_INFORMATION";
/// Tap on Mobile of Worldline itself; Payone and others have their own.
const PACKAGE: &str = "eu.softpos.softposwrapper.wl";
const VERSION: &str = "2.1";
const PAYMENT: &str = "WPI_SVC_PAYMENT";
const LAST_TRANSACTION: &str = "WPI_SVC_LAST_TRANSACTION";

#[derive(Debug)]
pub(crate) struct WorldlineTap;

/// `WPI_REQUEST` of a payment.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PaymentRequest<'a> {
    currency: &'a str,
    requested_amount: i64,
    reference: &'a str,
}

/// `reference` in the characters WPI allows. `None` when it cannot be
/// written so that two references always stay different.
fn wire_reference(reference: &str) -> Option<String> {
    let allowed = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_');
    let ambiguous = reference.contains('-') && reference.contains('_');
    (!reference.is_empty() && reference.chars().all(allowed) && !ambiguous)
        .then(|| reference.replace('-', "_"))
}

fn launch(action: &str, service: &str, session: &str) -> AppLaunch {
    let extras = [
        ("WPI_SERVICE_TYPE", service),
        ("WPI_VERSION", VERSION),
        ("WPI_SESSION_ID", session),
    ];
    AppLaunch {
        action: action.to_owned(),
        package: Some(PACKAGE.to_owned()),
        extras: extras
            .into_iter()
            .map(|(key, value)| (key.to_owned(), value.to_owned()))
            .collect(),
    }
}

/// An amount in cents, as a whole number or a string of digits.
fn cents(value: &Value) -> Option<i64> {
    match value {
        Value::Number(n) => n.as_i64(),
        Value::String(s) if !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()) => {
            s.parse().ok()
        }
        _ => None,
    }
}

fn text<'a>(reply: &'a Map<String, Value>, key: &str) -> Option<&'a str> {
    reply.get(key).and_then(Value::as_str)
}

fn approval(request: &ChargeRequest, reply: &Map<String, Value>) -> Outcome {
    if text(reply, "currency") != Some("EUR") {
        return unknown("approved in another currency");
    }
    if reply.get("authorizedAmount").and_then(cents) != Some(request.amount_cents) {
        return unknown("approved for another amount");
    }
    // No tip was asked for: with one, the card paid more than the sale.
    let tip = reply.get("tipAmount").filter(|tip| !tip.is_null());
    if tip.is_some_and(|tip| cents(tip) != Some(0)) {
        return unknown("approved with a tip");
    }
    let name = text(reply, "brandName")
        .and_then(|b| b.strip_prefix("WPI_BRAND_NAME_"))
        .unwrap_or_default();
    let (brand, card_type) = match name {
        "OTHER" => (None, CardType::Unknown),
        "LOCAL_DEBIT_CARD" => (None, CardType::Debit),
        "LOCAL_CREDIT_CARD" => (None, CardType::Credit),
        _ => card::brand(name),
    };
    Outcome::Approved(Approval {
        amount_cents: request.amount_cents,
        card_type,
        brand,
        provider_reference: text(reply, "paymentSolutionReference").and_then(card::safe_text),
        authorisation_code: text(reply, "authorizationCode").and_then(card::safe_text),
        masked_pan: text(reply, "pan").and_then(card::last_four),
    })
}

/// A failure: `condition` says why. `remark` is free text of the payment app
/// and is not repeated.
fn failure(condition: &str) -> Outcome {
    match condition {
        "WPI_ERR_COND_HOST_REFUSAL" => Outcome::Declined {
            reason: "refused by the bank".to_owned(),
        },
        "WPI_ERR_COND_USER_CANCEL" | "WPI_ERR_COND_ABORTED" => Outcome::Cancelled,
        _ => {
            // A code, not a text: letters and `_` only.
            let code = condition
                .strip_prefix("WPI_ERR_COND_")
                .filter(|c| c.chars().all(|c| c.is_ascii_uppercase() || c == '_'))
                .unwrap_or("not readable");
            unknown(&format!("payment app error: {code}"))
        }
    }
}

/// The answer to a payment and to its recovery have the same form.
fn read(request: &ChargeRequest, response: &AppResponse) -> Outcome {
    let Some(extras) = &response.extras else {
        return unknown("the payment app returned nothing");
    };
    let Some(json) = BTreeMap::get(extras, "WPI_RESPONSE") else {
        return unknown("the payment app knows no such transaction");
    };
    if extras.get("WPI_SERVICE_TYPE").map(String::as_str) != Some(PAYMENT) {
        return unknown("the answer is not for a payment");
    }
    let Ok(reply) = serde_json::from_str::<Map<String, Value>>(json) else {
        return unknown("the answer is not readable");
    };
    // Also for a refusal: that of another payment says nothing about this one.
    if wire_reference(&request.reference).as_deref() != text(&reply, "reference") {
        return unknown("the answer is for another reference");
    }
    let condition = text(&reply, "errorCondition").unwrap_or_default();
    match text(&reply, "result") {
        // `WPI_ACTION_CODE_ASK_SIGNATURE` changes nothing: the money moved.
        Some("WPI_RESULT_SUCCESS") if condition == "WPI_ERR_COND_NONE" => approval(request, &reply),
        Some("WPI_RESULT_FAILURE") => failure(condition),
        _ => unknown("the answer has no clear result"),
    }
}

impl SoftPosProvider for WorldlineTap {
    fn kind(&self) -> ProviderKind {
        ProviderKind::WorldlineTap
    }

    fn charge(&self, request: &ChargeRequest, session: &str) -> Result<AppLaunch, SoftPosError> {
        check(request, session)?;
        let reference = wire_reference(&request.reference).ok_or_else(|| {
            SoftPosError::InvalidRequest("characters not allowed in the reference".to_owned())
        })?;
        let json = serde_json::to_string(&PaymentRequest {
            currency: "EUR",
            requested_amount: request.amount_cents,
            reference: &reference,
        })
        .map_err(|e| SoftPosError::InvalidRequest(e.to_string()))?;
        let mut launch = launch(PAYMENT_ACTION, PAYMENT, session);
        launch.extras.insert("WPI_REQUEST".to_owned(), json);
        Ok(launch)
    }

    fn recover(&self, session: &str) -> Result<AppLaunch, SoftPosError> {
        check_session(session)?;
        Ok(launch(INFORMATION_ACTION, LAST_TRANSACTION, session))
    }

    fn read_charge(&self, request: &ChargeRequest, response: &AppResponse) -> Outcome {
        read(request, response)
    }

    fn read_recovery(&self, request: &ChargeRequest, response: &AppResponse) -> Outcome {
        read(request, response)
    }
}
