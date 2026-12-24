//! Worldline Tap on Mobile: golden requests, and what each answer means.
//! The replies are assembled from the field tables; none was recorded.

use std::collections::BTreeMap;

use pos_softpos::{
    AppResponse, Approval, CardType, ChargeRequest, Outcome, ProviderKind, SoftPosError,
    SoftPosProvider, provider,
};
use serde_json::{Value, json};

const REFERENCE: &str = "7d3f0f0e-4a55-4a3e-9d0c-0a4b6f1c2d3e";
const WIRE_REFERENCE: &str = "7d3f0f0e_4a55_4a3e_9d0c_0a4b6f1c2d3e";

fn worldline() -> Box<dyn SoftPosProvider> {
    provider(ProviderKind::WorldlineTap, true).expect("accepted")
}

fn request() -> ChargeRequest {
    ChargeRequest {
        reference: REFERENCE.into(),
        amount_cents: 1022,
        language: "fr".into(),
    }
}

fn success() -> Value {
    json!({
        "result": "WPI_RESULT_SUCCESS",
        "errorCondition": "WPI_ERR_COND_NONE",
        "actionCode": "WPI_ACTION_CODE_NONE",
        "timestamp": "2026-10-12T11:02:03+02:00",
        "currency": "EUR",
        "authorizedAmount": 1022,
        "brandName": "WPI_BRAND_NAME_BANCONTACT",
        "paymentSolutionReference": "PaymentSolRef-013543-22234;kjhj3ll3jJHGGSk",
        "authorizationCode": "00 123456",
        "pan": "1234",
        "reference": WIRE_REFERENCE,
        "receipt": {"formatted": {"merchant": "...", "client": "..."}}
    })
}

fn failure(condition: &str) -> Value {
    json!({
        "result": "WPI_RESULT_FAILURE",
        "errorCondition": condition,
        "remark": "card 4111111111111111",
        "reference": WIRE_REFERENCE
    })
}

/// `base` with `key` set, or removed for `None`.
fn with(mut base: Value, key: &str, value: Option<Value>) -> Value {
    let fields = base.as_object_mut().expect("a JSON object");
    match value {
        Some(value) => fields.insert(key.into(), value),
        None => fields.remove(key),
    };
    base
}

fn extras(service: &str, json: &str) -> AppResponse {
    AppResponse {
        extras: Some(BTreeMap::from([
            ("WPI_SERVICE_TYPE".into(), service.into()),
            ("WPI_VERSION".into(), "2.1".into()),
            ("WPI_SESSION_ID".into(), "session-1".into()),
            ("WPI_RESPONSE".into(), json.into()),
        ])),
    }
}

/// Reads `response` both ways; a payment and its recovery must agree.
fn read(response: &AppResponse) -> Outcome {
    let charge = worldline().read_charge(&request(), response);
    assert_eq!(charge, worldline().read_recovery(&request(), response));
    charge
}

fn read_json(reply: &Value) -> Outcome {
    read(&extras("WPI_SVC_PAYMENT", &reply.to_string()))
}

#[track_caller]
fn assert_unknown(outcome: &Outcome) {
    assert!(matches!(outcome, Outcome::Unknown { .. }), "{outcome:?}");
}

#[test]
fn refused_unless_accepted() {
    assert_eq!(
        provider(ProviderKind::WorldlineTap, false).unwrap_err(),
        SoftPosError::Unvalidated
    );
    assert_eq!(worldline().kind(), ProviderKind::WorldlineTap);
}

#[test]
fn golden_charge() {
    let launch = worldline().charge(&request(), "session-1").unwrap();
    assert_eq!(
        launch.action,
        "com.worldline.payment.action.PROCESS_TRANSACTION"
    );
    assert_eq!(
        launch.package.as_deref(),
        Some("eu.softpos.softposwrapper.wl")
    );
    let expected = BTreeMap::from(
        [
            ("WPI_SERVICE_TYPE", "WPI_SVC_PAYMENT"),
            ("WPI_VERSION", "2.1"),
            ("WPI_SESSION_ID", "session-1"),
            (
                "WPI_REQUEST",
                r#"{"currency":"EUR","requestedAmount":1022,"reference":"7d3f0f0e_4a55_4a3e_9d0c_0a4b6f1c2d3e"}"#,
            ),
        ]
        .map(|(k, v)| (k.to_owned(), v.to_owned())),
    );
    assert_eq!(launch.extras, expected);
}

#[test]
fn golden_recovery_is_never_a_payment() {
    let launch = worldline().recover("session-1").unwrap();
    assert_eq!(
        launch.action,
        "com.worldline.payment.action.PROCESS_INFORMATION"
    );
    assert_eq!(
        launch.package.as_deref(),
        Some("eu.softpos.softposwrapper.wl")
    );
    let expected = BTreeMap::from(
        [
            ("WPI_SERVICE_TYPE", "WPI_SVC_LAST_TRANSACTION"),
            ("WPI_VERSION", "2.1"),
            ("WPI_SESSION_ID", "session-1"),
        ]
        .map(|(k, v)| (k.to_owned(), v.to_owned())),
    );
    assert_eq!(launch.extras, expected);
}

#[test]
fn an_invalid_request_launches_nothing() {
    let charge = |reference: &str, amount_cents, session: &str| {
        worldline().charge(
            &ChargeRequest {
                reference: reference.into(),
                amount_cents,
                language: "fr".into(),
            },
            session,
        )
    };
    for (reference, amount, session) in [
        ("R1", 0, "s"),
        ("R1", -1022, "s"),
        ("", 1022, "s"),
        ("R 1", 1022, "s"),
        ("R/1", 1022, "s"),
        // `a-b_c` and `a_b-c` would become the same reference.
        ("a-b_c", 1022, "s"),
        ("R1", 1022, " "),
    ] {
        assert!(
            matches!(
                charge(reference, amount, session),
                Err(SoftPosError::InvalidRequest(_))
            ),
            "{reference:?} {amount} {session:?}"
        );
    }
    assert!(charge("myRef_01", 1022, "s").is_ok());
    assert!(worldline().recover("").is_err());
}

#[test]
fn an_approval_with_all_its_fields() {
    let expected = Outcome::Approved(Approval {
        amount_cents: 1022,
        card_type: CardType::Debit,
        brand: Some("Bancontact".into()),
        provider_reference: Some("PaymentSolRef-013543-22234;kjhj3ll3jJHGGSk".into()),
        authorisation_code: Some("00 123456".into()),
        masked_pan: Some("1234".into()),
    });
    assert_eq!(read_json(&success()), expected);
    // The amount as a string, as the Tap on Mobile page has it.
    let string = with(success(), "authorizedAmount", Some(json!("1022")));
    assert_eq!(read_json(&string), expected);
    // Asking for a signature does not undo the payment.
    let signature = json!("WPI_ACTION_CODE_ASK_SIGNATURE");
    assert_eq!(
        read_json(&with(success(), "actionCode", Some(signature))),
        expected
    );
    for tip in [json!(0), Value::Null] {
        assert_eq!(
            read_json(&with(success(), "tipAmount", Some(tip))),
            expected
        );
    }
}

#[test]
fn an_approval_without_the_optional_fields() {
    let mut reply = success();
    for key in [
        "brandName",
        "paymentSolutionReference",
        "authorizationCode",
        "pan",
        "actionCode",
    ] {
        reply = with(reply, key, None);
    }
    assert_eq!(
        read_json(&reply),
        Outcome::Approved(Approval {
            amount_cents: 1022,
            card_type: CardType::Unknown,
            brand: None,
            provider_reference: None,
            authorisation_code: None,
            masked_pan: None,
        })
    );
}

#[test]
fn a_success_that_does_not_match_is_unknown() {
    for (key, value) in [
        ("reference", None),
        ("reference", Some(json!("another"))),
        ("reference", Some(json!(REFERENCE))),
        ("reference", Some(json!(12))),
        ("authorizedAmount", None),
        ("authorizedAmount", Some(json!(1021))),
        ("authorizedAmount", Some(json!(102_200))),
        ("authorizedAmount", Some(json!("1023"))),
        ("authorizedAmount", Some(json!("10.22"))),
        ("authorizedAmount", Some(json!("+1022"))),
        ("authorizedAmount", Some(json!(""))),
        ("authorizedAmount", Some(json!(1022.5))),
        ("authorizedAmount", Some(json!("99999999999999999999"))),
        ("currency", None),
        ("currency", Some(json!("USD"))),
        ("tipAmount", Some(json!(200))),
        ("tipAmount", Some(json!("abc"))),
        ("result", None),
        ("result", Some(json!("WPI_RESULT_OTHER"))),
        ("errorCondition", None),
        (
            "errorCondition",
            Some(json!("WPI_ERR_COND_TRANSACTION_TIMEOUT")),
        ),
        ("errorCondition", Some(json!("WPI_ERR_COND_HOST_REFUSAL"))),
    ] {
        let reply = with(success(), key, value.clone());
        let outcome = read_json(&reply);
        assert!(
            matches!(outcome, Outcome::Unknown { .. }),
            "{key} = {value:?}: {outcome:?}"
        );
    }
}

#[test]
fn only_a_clear_refusal_or_abort_means_not_paid() {
    assert!(matches!(
        read_json(&failure("WPI_ERR_COND_HOST_REFUSAL")),
        Outcome::Declined { .. }
    ));
    for condition in ["WPI_ERR_COND_USER_CANCEL", "WPI_ERR_COND_ABORTED"] {
        assert_eq!(read_json(&failure(condition)), Outcome::Cancelled);
    }
    for condition in [
        "NONE",
        "SERVICE_NOT_SUPPORTED",
        "BUSY",
        "CARD_READ_ERR",
        "USER_TIMEOUT",
        "NETWORK_ISSUE",
        "TRANSACTION_TIMEOUT",
        "ENCRYPTION_ISSUE",
        "INVALID_KEY",
        "INVALID_TRANSACTION_REQ",
        "INTERNAL",
        "INVALID_AMOUNT",
        "INVALID_CURRENCY",
        "APP_NOT_SUPPORTED",
        "MISSING_MANDATORY_PARAMETER",
        "GENERIC",
        "WPI_VERSION_NOT_SUPPORTED",
        "SESSION_ID_ALREADY_IN_USE",
        "INVALID_PASSWORD",
        "RECEIPT_DELEGATION_NOT_SUPPORTED",
        "MANUAL_PAN_KEY_ENTRY_NOT_SUPPORTED",
        "TIP_NOT_SUPPORTED_BY_PAYMENT_SOLUTION",
        "SOMETHING_NEW",
    ] {
        assert_eq!(
            read_json(&failure(&format!("WPI_ERR_COND_{condition}"))),
            Outcome::Unknown {
                detail: format!("payment app error: {condition}")
            }
        );
    }
    assert_unknown(&read_json(&failure("card 4111111111111111")));
    let none = with(failure("WPI_ERR_COND_HOST_REFUSAL"), "errorCondition", None);
    assert_unknown(&read_json(&none));
}

#[test]
fn the_refusal_of_another_payment_is_unknown() {
    for reference in [None, Some(json!("another"))] {
        for condition in ["WPI_ERR_COND_HOST_REFUSAL", "WPI_ERR_COND_USER_CANCEL"] {
            assert_unknown(&read_json(&with(
                failure(condition),
                "reference",
                reference.clone(),
            )));
        }
    }
}

#[test]
fn no_answer_or_an_unreadable_one_is_unknown() {
    assert_unknown(&read(&AppResponse { extras: None }));
    assert_unknown(&read(&AppResponse {
        extras: Some(BTreeMap::new()),
    }));
    for json in ["", "{", "null", "[]", "\"WPI_RESULT_FAILURE\"", "{}"] {
        assert_unknown(&read(&extras("WPI_SVC_PAYMENT", json)));
    }
    // Recovery of an unknown session: neither service type nor response.
    let mut response = extras("WPI_SVC_LAST_TRANSACTION", "");
    let fields = response.extras.as_mut().unwrap();
    fields.remove("WPI_SERVICE_TYPE");
    fields.remove("WPI_RESPONSE");
    assert_unknown(&read(&response));
}

#[test]
fn a_refund_or_reversal_is_not_the_payment() {
    for service in ["WPI_SVC_REFUND", "WPI_SVC_CANCEL_PAYMENT", ""] {
        assert_unknown(&read(&extras(service, &success().to_string())));
    }
}

#[test]
fn brands() {
    for (raw, name, card_type) in [
        ("MASTERCARD", Some("Mastercard"), CardType::Unknown),
        (
            "MASTERCARD_DEBIT",
            Some("Debit Mastercard"),
            CardType::Debit,
        ),
        ("MAESTRO", Some("Maestro"), CardType::Debit),
        ("VISA", Some("Visa"), CardType::Unknown),
        ("VISA_ELECTRON", Some("Visa Debit"), CardType::Debit),
        ("VPAY", Some("V PAY"), CardType::Debit),
        (
            "AMERICAN_EXPRESS",
            Some("American Express"),
            CardType::Credit,
        ),
        ("LOCAL_DEBIT_CARD", None, CardType::Debit),
        ("LOCAL_CREDIT_CARD", None, CardType::Credit),
        ("OTHER", None, CardType::Unknown),
    ] {
        let brand = json!(format!("WPI_BRAND_NAME_{raw}"));
        match read_json(&with(success(), "brandName", Some(brand))) {
            Outcome::Approved(a) => {
                assert_eq!(
                    (a.brand.as_deref(), a.card_type),
                    (name, card_type),
                    "{raw}"
                );
            }
            other => panic!("{raw}: {other:?}"),
        }
    }
}

/// A full card number in any field of the answer stays inside the crate.
#[test]
fn no_card_number_leaves_the_crate() {
    const PAN: &str = "4111111111111111";
    let keys: Vec<String> = success().as_object().unwrap().keys().cloned().collect();
    for base in [
        success(),
        failure("WPI_ERR_COND_HOST_REFUSAL"),
        failure("WPI_ERR_COND_GENERIC"),
    ] {
        for key in keys.iter().map(String::as_str).chain(["remark"]) {
            for value in [
                PAN.to_owned(),
                "4111 1111 1111 1111".to_owned(),
                format!("WPI_BRAND_NAME_{PAN}"),
                format!("WPI_ERR_COND_{PAN}"),
            ] {
                let outcome = read_json(&with(base.clone(), key, Some(json!(value))));
                let digits: String = format!("{outcome:?}")
                    .chars()
                    .filter(char::is_ascii_digit)
                    .collect();
                assert!(!digits.contains("11111"), "{key} = {value}: {outcome:?}");
            }
        }
    }
    let full = with(success(), "pan", Some(json!(PAN)));
    assert!(matches!(
        read_json(&full),
        Outcome::Approved(Approval { masked_pan: Some(last), .. }) if last == "1111"
    ));
}
