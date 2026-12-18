//! The POS's HTTPS to the FDM, offline: the mock FDM serves TLS like
//! module2 (an X.509 v1 server certificate without names, signed by its
//! CA) and here requires the client certificate, so the handshake only
//! succeeds when the POS presents it. Certificates:
//! `crates/pos-fdm-mock/fixtures/tls` (test-only, v1 like module2's).
#![expect(
    clippy::unwrap_used,
    reason = "test code: a failed setup is the test's failure"
)]

use pos_core::config::PosConfig;
use pos_fiscal::event::{Booking, build_work_in_out};
use pos_fiscal::fdm_client::{FdmClient, FdmError, SignOutcome};
use pos_fiscal::types::Mode;

fn mock_tls(name: &str) -> String {
    format!(
        "{}/../pos-fdm-mock/fixtures/tls/{name}",
        env!("CARGO_MANIFEST_DIR")
    )
}

/// A mock FDM on HTTPS, client certificate required; its URL.
fn https_fdm() -> String {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let dir = std::path::PathBuf::from(mock_tls(""));
    tokio::spawn(async move {
        pos_fdm_mock::tls::serve(
            listener,
            pos_fdm_mock::app_with(pos_fdm_mock::Control::default()),
            &dir,
            pos_fdm_mock::tls::ClientCert::Required,
        )
        .await
        .unwrap();
    });
    format!("https://127.0.0.1:{port}/graphql")
}

#[expect(
    clippy::fn_params_excessive_bools,
    reason = "private test helper with one on/off switch"
)]
fn config(url: &str, ca: String, client: bool) -> PosConfig {
    PosConfig {
        pos_id: "CPOS0031234567".into(),
        terminal_id: "POS-1-BAR".into(),
        device_id: "F0:1D:3D:CC:13:C8".into(),
        // The FDM refuses an empty vatNo or estNo; so does the POS now,
        // before sending.
        restaurant_vat: "BE0499999960".into(),
        restaurant_est_no: "2123456791".into(),
        fdm_url: url.to_string(),
        fdm_ca_file: Some(ca),
        fdm_client_cert_file: client.then(|| mock_tls("client.crt")),
        fdm_client_key_file: client.then(|| mock_tls("client.key")),
        ..Default::default()
    }
}

#[tokio::test]
async fn the_pos_signs_over_mtls_with_v1_certificates() {
    let url = https_fdm();
    let config = config(&url, mock_tls("ca.crt"), true);
    assert!(
        FdmClient::config_problems(&config)
            .iter()
            .all(|p| !p.text().starts_with("FDM HTTPS"))
    );
    let fdm = FdmClient::from_config(&config);
    let status = fdm.status().await.expect("status over mTLS");
    assert_eq!(status.device.fdm_id, "MCK00000001");
    let booking = Booking {
        period_id: "8f1c2c1e-0000-4000-8000-000000000002".into(),
        date: pos_fiscal::event::fdm_now()[..10].to_string(),
    };
    let signed = fdm
        .sign_work_in(
            build_work_in_out(&config, &ident(), 1, "75061189702", &booking),
            Mode::Normal,
        )
        .await
        .expect("work-in over mTLS");
    assert_eq!(signed.fdm_ref.fdm_id, "MCK00000001");
}

#[tokio::test]
async fn without_the_client_certificate_the_fdm_refuses_the_handshake() {
    let url = https_fdm();
    let fdm = FdmClient::from_config(&config(&url, mock_tls("ca.crt"), false));
    let err = fdm.status().await.unwrap_err();
    assert!(
        err.to_string().starts_with("FDM_CERTIFICATE_REFUSED:"),
        "{err}"
    );
    // TLS 1.3: the FDM checks the client certificate after the client
    // finished its handshake and sent the request, so the alert comes
    // with the answer. Only a failure to connect proves nothing went
    // out; this one keeps the request to send again.
    assert!(
        matches!(err, FdmError::CertificateRefusedAfterSend(_)),
        "{err:?}"
    );
    assert_eq!(err.outcome(), SignOutcome::Unknown);
}

#[tokio::test]
async fn an_fdm_signed_by_another_ca_is_refused() {
    let url = https_fdm();
    let module2_ca = format!(
        "{}/tests/fixtures/module2_tls/ca.crt",
        env!("CARGO_MANIFEST_DIR")
    );
    let fdm = FdmClient::from_config(&config(&url, module2_ca, true));
    let err = fdm.status().await.unwrap_err();
    assert!(
        format!("{err:?}").to_lowercase().contains("certificate"),
        "{err:?}"
    );
}

/// A CA file that cannot be read never falls back to the platform's
/// trust: every certificate is refused before anything is sent (P14).
#[tokio::test]
async fn unusable_tls_files_refuse_the_fdm_and_send_nothing() {
    let url = https_fdm();
    let config = config(&url, "/nonexistent/fdm-ca.crt".into(), true);
    let fdm = FdmClient::from_config(&config);
    let err = fdm.status().await.unwrap_err();
    assert!(matches!(err, FdmError::CertificateRefused(_)), "{err:?}");
    assert!(err.to_string().contains("FDM TLS files unusable"), "{err}");
    let booking = Booking {
        period_id: "8f1c2c1e-0000-4000-8000-000000000003".into(),
        date: pos_fiscal::event::fdm_now()[..10].to_string(),
    };
    let err = fdm
        .sign_work_in(
            build_work_in_out(&config, &ident(), 1, "75061189702", &booking),
            Mode::Normal,
        )
        .await
        .unwrap_err();
    assert_eq!(err.outcome(), SignOutcome::NotSent, "{err:?}");
}

/// The software identity of the Linux shell at version 1.0.0.
fn ident() -> pos_fiscal::identity::SoftwareIdentity {
    pos_fiscal::identity::SoftwareIdentity::new("pili-pos/1.0.0").unwrap()
}
