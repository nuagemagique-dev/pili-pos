//! Every request to the FDM opens its own connection.
//!
//! Some FDMs close an idle connection after a few seconds. A request sent
//! on a kept connection at that very moment is lost without a trace of
//! whether it was signed, so no connection is kept.

#![expect(
    clippy::unwrap_used,
    reason = "test code: a failed setup is the test's failure"
)]

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use pos_fiscal::fdm_client::FdmClient;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

const STATUS: &str = r#"{"data":{"fdmStatus":{"device":{"fdmId":"FDM02000425","fdmSwVersion":"2.2.0.5","fdmDateTime":"2026-09-27T14:40:00.000Z","bufferCapacityUsed":0.0},"initialized":true,"informations":[],"warnings":[],"errors":[]}}}"#;

/// An HTTP/1.1 server that offers keep-alive, answers the first request of
/// a connection and drops the connection on the second one, unanswered.
async fn fdm_that_drops_reused_connections() -> (String, Arc<AtomicUsize>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/graphql", listener.local_addr().unwrap());
    let connections = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&connections);
    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            count.fetch_add(1, Ordering::SeqCst);
            tokio::spawn(async move {
                let mut buf = [0u8; 8192];
                if socket.read(&mut buf).await.unwrap_or(0) == 0 {
                    return;
                }
                let answer = format!(
                    "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\r\n{STATUS}",
                    STATUS.len()
                );
                let _ = socket.write_all(answer.as_bytes()).await;
                let _ = socket.read(&mut buf).await;
            });
        }
    });
    (url, connections)
}

#[tokio::test]
async fn each_request_opens_its_own_connection() {
    let (url, connections) = fdm_that_drops_reused_connections().await;
    let config = pos_core::config::PosConfig {
        fdm_url: url,
        ..Default::default()
    };
    let client = FdmClient::from_config(&config);
    for i in 1..=3 {
        let status = client.status().await;
        assert!(status.is_ok(), "request {i}: {status:?}");
        assert_eq!(connections.load(Ordering::SeqCst), i);
    }
}

/// The log says why a query failed, and neither where it went nor with
/// which token.
#[tokio::test]
async fn a_failure_is_told_without_the_address_or_the_token() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            let _ = socket.read(&mut [0u8; 8192]).await;
        }
    });
    let config = pos_core::config::PosConfig {
        fdm_url: format!("http://{address}/graphql"),
        ..Default::default()
    };
    let client = FdmClient::from_config(&config).with_bearer_token(Some("secret-token".into()));
    let error = client.status().await.unwrap_err();
    assert!(error.is_unanswered());
    let detail = error.detail();
    assert!(detail.starts_with("request failed: "), "{detail}");
    assert!(detail.len() > "request failed: ".len(), "{detail}");
    for hidden in ["secret-token", "127.0.0.1", "graphql"] {
        assert!(!detail.contains(hidden), "{detail}");
    }
}
