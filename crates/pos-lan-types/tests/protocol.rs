//! The pairing QR code, the error codes and the redaction of secrets.

use std::collections::BTreeSet;

use pos_lan_types::*;
use serde_json::{Value, json};

fn code() -> PairingCode {
    PairingCode {
        v: PROTOCOL,
        addresses: vec!["192.168.1.20".into(), "10.0.0.2".into()],
        port: DEFAULT_PORT,
        fingerprint: "0a".repeat(32),
        secret: encode_token(&[7; 16]),
        till_name: "Caisse 餃子".into(),
    }
}

/// The QR text of [`code`] with one field changed.
fn text_with(field: &str, value: Value) -> String {
    let mut json = serde_json::to_value(code()).expect("serializes");
    json[field] = value;
    format!("PILI1:{}", encode_token(json.to_string().as_bytes()))
}

#[test]
fn a_pairing_code_round_trips() {
    let text = code().encode();
    assert!(text.starts_with("PILI1:"));
    assert_eq!(PairingCode::decode(&text), Ok(code()));
    assert_eq!(PairingCode::decode(&format!(" {text}\n")), Ok(code()));
}

#[test]
fn another_prefix_is_refused() {
    let text = code().encode();
    for other in [
        "",
        "https://example.com",
        &text.replace("PILI1:", "PILI2:"),
        &text.replace("PILI1:", "pili1:"),
        text.trim_start_matches("PILI1:"),
    ] {
        assert_eq!(
            PairingCode::decode(other),
            Err(PairingCodeError::NotAPairingCode),
            "{other}"
        );
    }
}

#[test]
fn another_version_is_refused_whatever_its_other_fields() {
    assert_eq!(
        PairingCode::decode(&text_with("v", json!(2))),
        Err(PairingCodeError::Version(2))
    );
    let future = format!("PILI1:{}", encode_token(br#"{"v":3,"hosts":[]}"#));
    assert_eq!(
        PairingCode::decode(&future),
        Err(PairingCodeError::Version(3))
    );
}

#[test]
fn a_wrong_length_is_refused() {
    let address = "192.168.1.20";
    for (field, value) in [
        ("secret", json!(encode_token(&[7; 15]))),
        ("secret", json!(encode_token(&[7; 17]))),
        ("secret", json!("")),
        ("fingerprint", json!("0a".repeat(31))),
        ("addresses", json!([])),
        ("addresses", json!(vec![address; 5])),
        ("till_name", json!("x".repeat(3000))),
    ] {
        assert_eq!(
            PairingCode::decode(&text_with(field, value.clone())),
            Err(PairingCodeError::Length),
            "{field} {value}"
        );
    }
}

#[test]
fn a_malformed_code_is_refused() {
    for (field, value) in [
        ("secret", json!("not base64url")),
        ("fingerprint", json!("0A".repeat(32))),
        ("addresses", json!(["till.example/x"])),
        ("port", json!(0)),
        ("port", json!(70000)),
        ("till_name", Value::Null),
    ] {
        assert_eq!(
            PairingCode::decode(&text_with(field, value.clone())),
            Err(PairingCodeError::Malformed),
            "{field} {value}"
        );
    }
    let text = code().encode();
    for broken in ["PILI1:", "PILI1:%%", &text[..text.len() / 2]] {
        assert_eq!(
            PairingCode::decode(broken),
            Err(PairingCodeError::Malformed),
            "{broken}"
        );
    }
}

#[test]
fn a_plain_engine_code_keeps_its_name() {
    for code in codes::ALL.iter().chain(codes::PASSTHROUGH) {
        assert_eq!(ErrorBody::from_engine(code), ErrorBody::new(code));
    }
}

#[test]
fn a_coded_engine_text_keeps_its_values() {
    let body = ErrorBody::from_engine("modifier_count|group=Sauce|min=1");
    assert_eq!(
        body,
        ErrorBody::new("modifier_count")
            .with("group", "Sauce")
            .with("min", 1)
    );
    assert_eq!(body.to_string(), "modifier_count|group=Sauce|min=1");
}

#[test]
fn an_fdm_text_is_carried_whole() {
    let text = "FDM error: E|k=v";
    assert_eq!(
        ErrorBody::from_engine(text),
        ErrorBody::new(codes::FDM).with("detail", text)
    );
}

#[test]
fn any_other_text_is_internal_and_not_repeated() {
    for text in [
        "",
        "disk I/O error at /data/pos.db",
        "a_code_of_the_till_only|k=v",
        "Forbidden",
    ] {
        assert_eq!(
            ErrorBody::from_engine(text),
            ErrorBody::new(codes::INTERNAL),
            "{text}"
        );
    }
}

#[test]
fn the_code_lists_are_consistent() {
    let all: BTreeSet<_> = codes::ALL.iter().chain(codes::PASSTHROUGH).collect();
    assert_eq!(all.len(), codes::ALL.len() + codes::PASSTHROUGH.len());
    for code in codes::ALL {
        assert!(codes::http_status(code).is_some(), "{code} has no status");
    }
    for code in codes::PASSTHROUGH {
        assert_eq!(codes::http_status(code), None, "{code}");
    }
}

/// Read as text: this crate depends on no POS crate.
#[test]
fn every_passthrough_code_is_an_engine_code() {
    let engine = include_str!("../../pos-engine/src/commands/errors.rs");
    for code in codes::PASSTHROUGH {
        if *code != codes::FDM {
            assert!(
                engine.contains(&format!("&str = \"{code}\";")),
                "{code} is not a code of the engine"
            );
        }
    }
}

#[test]
fn debug_never_prints_a_secret() {
    let secret = "S3CRET";
    let printed = [
        format!(
            "{:?}",
            PairingCode {
                secret: secret.into(),
                ..code()
            }
        ),
        format!(
            "{:?}",
            PairRequest {
                secret: secret.into(),
                hardware_id: "V3H-1".into(),
                hardware_id_source: HardwareIdSource::Device,
                model: "V3H".into(),
                app_version: "1".into(),
            }
        ),
        format!(
            "{:?}",
            PairReply {
                device_id: 1,
                device_token: secret.into(),
                device_name: "Salle".into(),
                till_name: "Caisse".into(),
            }
        ),
        format!(
            "{:?}",
            LoginRequest {
                staff_id: "x".into(),
                pin: secret.into(),
            }
        ),
        format!(
            "{:?}",
            LoginReply {
                session_token: secret.into(),
                name: "Lea".into(),
                role: StaffRole::Admin,
                can_charge: true,
                idle_lock_seconds: 1,
            }
        ),
    ];
    for text in printed {
        assert!(text.contains("***") && !text.contains(secret), "{text}");
    }
}
