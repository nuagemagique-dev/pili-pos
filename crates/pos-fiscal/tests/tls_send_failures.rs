//! A TLS failure only means "not sent" when the handshake failed. Once
//! the request is out, a broken TLS stream on the answer may hide a
//! signed event: the outcome must stay unknown, so the same bytes are
//! sent again instead of a new request with a new posDateTime.
//! Certificates: `crates/pos-fdm-mock/fixtures/tls` (test-only).
#![expect(
    clippy::unwrap_used,
    reason = "test code: a failed setup is the test's failure"
)]

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::Arc;
use std::sync::mpsc;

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

fn config(url: &str, ca: String) -> PosConfig {
    PosConfig {
        pos_id: "CPOS0031234567".into(),
        terminal_id: "POS-1-BAR".into(),
        device_id: "F0:1D:3D:CC:13:C8".into(),
        restaurant_vat: "BE0499999960".into(),
        restaurant_est_no: "2123456791".into(),
        fdm_url: url.to_string(),
        fdm_ca_file: Some(ca),
        fdm_client_cert_file: Some(mock_tls("client.crt")),
        fdm_client_key_file: Some(mock_tls("client.key")),
        ..Default::default()
    }
}

/// A server that completes the TLS handshake, reads the whole request,
/// then writes a record that is not TLS on the raw socket: the client
/// fails on the answer with a TLS error, after the request went out.
/// Sends the request body it read on the channel.
fn breaks_after_the_request() -> (String, mpsc::Receiver<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let dir = std::path::PathBuf::from(mock_tls(""));
    let tls = Arc::new(
        pos_fdm_mock::tls::server_config(&dir, pos_fdm_mock::tls::ClientCert::Optional).unwrap(),
    );
    let (sent, received) = mpsc::channel();
    std::thread::spawn(move || {
        let (mut tcp, _) = listener.accept().unwrap();
        let mut conn = rustls::ServerConnection::new(tls).unwrap();
        let mut request = Vec::new();
        loop {
            {
                let mut stream = rustls::Stream::new(&mut conn, &mut tcp);
                let mut chunk = [0u8; 4096];
                // A refused handshake ends here.
                let Ok(n @ 1..) = stream.read(&mut chunk) else {
                    return;
                };
                request.extend_from_slice(&chunk[..n]);
            }
            let text = String::from_utf8_lossy(&request).to_string();
            if let Some((head, body)) = text.split_once("\r\n\r\n") {
                let length: usize = head
                    .lines()
                    .find_map(|l| {
                        let (name, value) = l.split_once(':')?;
                        name.eq_ignore_ascii_case("content-length")
                            .then(|| value.trim().parse().ok())?
                    })
                    .unwrap_or(0);
                if body.len() >= length {
                    sent.send(body.to_string()).unwrap();
                    break;
                }
            }
        }
        // An application data record whose content cannot decrypt.
        tcp.write_all(&[0x17, 0x03, 0x03, 0x00, 0x20])
            .and_then(|()| tcp.write_all(&[0xAB; 0x20]))
            .unwrap();
        tcp.flush().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(500));
    });
    (format!("https://127.0.0.1:{port}/graphql"), received)
}

fn booking() -> Booking {
    Booking {
        period_id: "8f1c2c1e-0000-4000-8000-000000000002".into(),
        date: pos_fiscal::event::fdm_now()[..10].to_string(),
    }
}

fn ident() -> pos_fiscal::identity::SoftwareIdentity {
    pos_fiscal::identity::SoftwareIdentity::new("pili-pos/1.0.0").unwrap()
}

#[tokio::test]
async fn a_tls_error_on_the_answer_keeps_the_outcome_unknown() {
    let (url, received) = breaks_after_the_request();
    let config = config(&url, mock_tls("ca.crt"));
    let fdm = FdmClient::from_config(&config);
    let err = fdm
        .sign_work_in(
            build_work_in_out(&config, &ident(), 1, "75061189702", &booking()),
            Mode::Normal,
        )
        .await
        .unwrap_err();
    let body = received.try_recv().expect("the request reached the server");
    assert!(body.contains("signWorkIn"), "{body}");
    assert_eq!(err.outcome(), SignOutcome::Unknown, "{err:?}");
    assert!(
        !matches!(
            err,
            FdmError::CertificateRefused(_) | FdmError::NotConnected
        ),
        "{err:?}"
    );
}

#[tokio::test]
async fn a_failed_handshake_is_not_sent() {
    // The mock FDM's certificate is not signed by module2's CA: the POS
    // refuses it during the handshake, before any byte of the request.
    let (url, received) = breaks_after_the_request();
    let module2_ca = format!(
        "{}/tests/fixtures/module2_tls/ca.crt",
        env!("CARGO_MANIFEST_DIR")
    );
    let config = config(&url, module2_ca);
    let fdm = FdmClient::from_config(&config);
    let err = fdm
        .sign_work_in(
            build_work_in_out(&config, &ident(), 1, "75061189702", &booking()),
            Mode::Normal,
        )
        .await
        .unwrap_err();
    assert!(matches!(err, FdmError::CertificateRefused(_)), "{err:?}");
    assert_eq!(err.outcome(), SignOutcome::NotSent);
    assert!(received.try_recv().is_err(), "no request may have gone out");
}
