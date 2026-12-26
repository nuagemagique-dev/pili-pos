//! Tests of the network devices facade (engine module `network_devices`).
//!
//! (a) Contract: the FFI records are the engine's field by field, each state and likeness included.
//!
//! (b) Wiring on the seeded engine: the list needs no login, choosing does, and an address nobody
//! found is refused. The search itself is tested in the engine (`tests/network_devices.rs`).

use pos_engine::commands::network_devices as engine;
use pos_ffi::PosError;
use pos_ffi::records::common::contract_out;
use pos_ffi::records::network_devices::{CandidateMatch, NetworkDevice, NetworkDeviceState};

use crate::support::{MANAGER_INSZ, MANAGER_PIN};

fn code(err: &PosError) -> &str {
    match err {
        PosError::Coded { code, .. } => code,
        other => panic!("expected a coded error, got {other:?}"),
    }
}

#[test]
fn a_device_is_the_engines_field_by_field() {
    let candidate = |likeness| engine::DeviceCandidate {
        address: "192.168.1.9:9100".into(),
        host: "192.168.1.9".into(),
        id: Some("X9XB001".into()),
        likeness,
    };
    for (state, expected) in [
        (engine::NetworkDeviceState::Ok, NetworkDeviceState::Ok),
        (
            engine::NetworkDeviceState::Searching,
            NetworkDeviceState::Searching,
        ),
        (
            engine::NetworkDeviceState::Choose,
            NetworkDeviceState::Choose,
        ),
    ] {
        let sent = engine::NetworkDevice {
            role: "slip_printer:2".into(),
            name: Some("Bar".into()),
            host: Some("192.168.1.8".into()),
            id: None,
            state,
            candidates: vec![
                candidate(engine::CandidateMatch::Same),
                candidate(engine::CandidateMatch::Unknown),
                candidate(engine::CandidateMatch::Other),
            ],
        };
        let got: NetworkDevice = contract_out(&sent).unwrap();
        assert_eq!(got.state, expected);
        assert_eq!(got.role, sent.role);
        assert_eq!(got.name, sent.name);
        assert_eq!(got.host, sent.host);
        assert_eq!(got.candidates[0].address, "192.168.1.9:9100");
        assert_eq!(got.candidates[0].id.as_deref(), Some("X9XB001"));
        let likeness: Vec<_> = got.candidates.iter().map(|c| c.likeness).collect();
        assert_eq!(
            likeness,
            [
                CandidateMatch::Same,
                CandidateMatch::Unknown,
                CandidateMatch::Other
            ]
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn anyone_sees_the_devices_and_an_operator_chooses() {
    let te = crate::support::open_seeded().await;
    let e = &te.engine;
    e.get_network_devices().await.unwrap();
    let choose = || e.use_network_device("printer".into(), "192.168.1.9:9100".into());
    assert_eq!(code(&choose().await.unwrap_err()), "not_logged_in");
    assert_eq!(
        code(&e.search_network_devices().await.unwrap_err()),
        "not_logged_in"
    );
    e.login(MANAGER_INSZ.into(), Some(MANAGER_PIN.into()))
        .await
        .unwrap();
    assert_eq!(code(&choose().await.unwrap_err()), "network_device_gone");
    e.search_network_devices().await.unwrap();
    e.shutdown().await.unwrap();
}
