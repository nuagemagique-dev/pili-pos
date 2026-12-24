use crate::rig::{Rig, code};
use crate::till::{Fault, Identity, Till};

/// A till that must not get a single request.
async fn refused(config: rustls::ServerConfig, fingerprint: String) {
    let rig = Rig::with(Till::start_with(config, fingerprint).await);
    let result = rig.client().pair(rig.till.qr(), None).await;
    assert_eq!(code(result), "offline");
    assert!(rig.till.data().seen.is_empty(), "a request got through");
}

const TLS13: &[&rustls::SupportedProtocolVersion] = &[&rustls::version::TLS13];

#[tokio::test(flavor = "multi_thread")]
async fn another_certificate_is_refused() {
    let (till, other) = (Identity::new(), Identity::new());
    refused(other.server_config(&other.cert, TLS13), till.fingerprint()).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_right_certificate_without_its_key_is_refused() {
    let (till, thief) = (Identity::new(), Identity::new());
    refused(thief.server_config(&till.cert, TLS13), till.fingerprint()).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn tls_1_2_is_refused() {
    let till = Identity::new();
    let config = till.server_config(&till.cert, &[&rustls::version::TLS12]);
    refused(config, till.fingerprint()).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_redirect_is_not_followed() {
    let rig = Rig::ready().await;
    rig.till.fault("GET /staff", Fault::Redirect);
    assert_eq!(code(rig.client().staff().await), "internal");
    assert!(rig.till.seen("GET /redirected").is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn the_till_is_found_at_its_other_address() {
    let mut rig = Rig::unpaired().await;
    // Nothing listens there.
    let qr = rig.till.qr_at(&["127.0.0.9", "127.0.0.1"]);
    rig.client().pair(qr, None).await.unwrap();
    assert_eq!(rig.till.seen("POST /pair").len(), 1);
    rig.log_in().await;
    rig.restart();
    rig.log_in().await;
}
