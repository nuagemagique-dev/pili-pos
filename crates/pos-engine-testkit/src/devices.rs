//! Fake peripherals for the delivery tests: a thermal printer that
//! records every job, and the Scaleway TEM email API (wiremock).

use std::sync::{Arc, Mutex};
use std::time::Duration;

use pos_core::config::{DigitalTicketConfig, PaperWidth};
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use wiremock::matchers::{method, path_regex};
use wiremock::{Mock, MockServer, ResponseTemplate};

use pos_engine::commands::delivery::MailState;
use pos_mail::tem::TemClient;
use pos_print::transport;

use super::harness::TestApp;

/// What keeps a printer that took a job from printing it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stopped {
    PaperEnd,
    CoverOpen,
}

/// A TCP "printer" on 127.0.0.1. It answers the DLE EOT status queries
/// with "all fine", or as [`PrinterSink::stops`] says, and keeps the bytes
/// of every connection.
#[derive(Debug)]
pub struct PrinterSink {
    pub addr: String,
    jobs: Arc<Mutex<Vec<Vec<u8>>>>,
    stopped: Arc<Mutex<Option<Stopped>>>,
}

/// The printer's answer to `DLE EOT n`.
fn status_byte(stopped: Option<Stopped>, n: u8) -> u8 {
    transport::STATUS_FIXED
        | match (stopped, n) {
            (Some(Stopped::PaperEnd), 2) => transport::OFFLINE_PAPER_END,
            (Some(Stopped::PaperEnd), 4) => transport::PAPER_END,
            (Some(Stopped::CoverOpen), 2) => transport::OFFLINE_COVER_OPEN,
            _ => 0,
        }
}

impl PrinterSink {
    pub async fn start() -> Self {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind printer sink");
        let addr = listener.local_addr().unwrap().to_string();
        let jobs = Arc::new(Mutex::new(Vec::new()));
        let recorded = Arc::clone(&jobs);
        let stopped = Arc::new(Mutex::new(None));
        let status = Arc::clone(&stopped);
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let recorded = Arc::clone(&recorded);
                let status = Arc::clone(&status);
                tokio::spawn(async move {
                    let mut data = Vec::new();
                    let mut chunk = [0u8; 4096];
                    let mut answered = 0;
                    loop {
                        match tokio::time::timeout(Duration::from_secs(2), stream.read(&mut chunk))
                            .await
                        {
                            Ok(Ok(0) | Err(_)) | Err(_) => break,
                            Ok(Ok(n)) => {
                                data.extend_from_slice(&chunk[..n]);
                                let asked: Vec<u8> = data
                                    .windows(3)
                                    .filter(|w| w.starts_with(&transport::DLE_EOT))
                                    .map(|w| w[2])
                                    .collect();
                                for &n in &asked[answered..] {
                                    let byte = status_byte(*status.lock().unwrap(), n);
                                    let _ = stream.write_all(&[byte]).await;
                                }
                                answered = asked.len();
                            }
                        }
                    }
                    recorded.lock().unwrap().push(data);
                });
            }
        });
        Self {
            addr,
            jobs,
            stopped,
        }
    }

    /// From now on it takes the jobs and says it stopped, or prints again.
    pub fn stops(&self, why: Option<Stopped>) {
        *self.stopped.lock().unwrap() = why;
    }

    /// Every job as it was received, byte for byte, in order.
    pub fn raw_jobs(&self) -> Vec<Vec<u8>> {
        self.jobs.lock().unwrap().clone()
    }

    /// Printed documents (the drawer kick and status queries alone are
    /// a handful of bytes).
    fn documents(&self) -> Vec<String> {
        self.jobs
            .lock()
            .unwrap()
            .iter()
            .filter(|j| j.len() > 64)
            .map(|j| String::from_utf8_lossy(j).into_owned())
            .collect()
    }

    /// Jobs that carried a receipt: every document but the bar /
    /// kitchen slips.
    pub fn receipts(&self) -> Vec<String> {
        self.documents()
            .into_iter()
            .filter(|d| !is_bar_slip(d))
            .collect()
    }

    /// Every printed document as the paper shows it (ESC/POS commands
    /// rendered, see `pos_print::render`).
    pub fn rendered(&self) -> Vec<String> {
        self.rendered_for(PaperWidth::Mm80)
    }

    /// [`Self::rendered`] for a printer loaded with `paper`.
    pub fn rendered_for(&self, paper: PaperWidth) -> Vec<String> {
        self.jobs
            .lock()
            .unwrap()
            .iter()
            .filter(|j| j.len() > 64)
            .map(|j| pos_print::render::render_plain_text_for(j, paper))
            .collect()
    }

    /// Bar / kitchen order slips, in print order.
    pub fn bar_slips(&self) -> Vec<String> {
        self.documents()
            .into_iter()
            .filter(|d| is_bar_slip(d))
            .collect()
    }

    /// Wait until `n` bar slips arrived, then a little longer to catch
    /// extra ones.
    pub async fn settle_slips(&self, n: usize) -> Vec<String> {
        for _ in 0..40 {
            if self.bar_slips().len() >= n {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        tokio::time::sleep(Duration::from_millis(150)).await;
        self.bar_slips()
    }

    /// Jobs that opened the cash drawer (ESC p 0 25 250).
    pub fn drawer_kicks(&self) -> usize {
        const KICK: [u8; 5] = [0x1B, 0x70, 0x00, 0x19, 0xFA];
        self.jobs
            .lock()
            .unwrap()
            .iter()
            .filter(|j| j.windows(5).any(|w| w == KICK))
            .count()
    }

    /// Wait until `n` receipts arrived (jobs are recorded when the
    /// connection closes), then a little longer to catch extra ones.
    pub async fn settle(&self, n: usize) -> Vec<String> {
        for _ in 0..40 {
            if self.receipts().len() >= n {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        tokio::time::sleep(Duration::from_millis(150)).await;
        self.receipts()
    }
}

/// The title of the bar / kitchen slip, of the table transfer notice or
/// of the kitchen note slip, in FR, NL or DE.
fn is_bar_slip(document: &str) -> bool {
    [
        "BON DE COMMANDE",
        "BESTELBON",
        "BESTELLSCHEIN",
        "TRANSFERT DE TABLE",
        "TAFELVERPLAATSING",
        "TISCHWECHSEL",
        "MODIFICATION",
        "WIJZIGING",
        "AENDERUNG",
    ]
    .iter()
    .any(|title| document.contains(title))
}

/// An address nothing listens on: every print fails at connect.
pub const DEAD_PRINTER: &str = "127.0.0.1:1";

pub const TEM_MESSAGE_ID: &str = "tem-message-1";

/// TEM accepts every email.
pub async fn tem_accepts(tem: &MockServer) {
    Mock::given(method("POST"))
        .and(path_regex(r"/emails$"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "emails": [{ "id": "e-1", "message_id": TEM_MESSAGE_ID }]
        })))
        .mount(tem)
        .await;
}

/// TEM answers `status` to the next `times` sends.
pub async fn tem_fails(tem: &MockServer, status: u16, times: u64) {
    Mock::given(method("POST"))
        .and(path_regex(r"/emails$"))
        .respond_with(ResponseTemplate::new(status).set_body_string("unavailable"))
        .up_to_n_times(times)
        .mount(tem)
        .await;
}

/// The reachability probe (`GET …/emails`) answers `status`.
pub async fn tem_probe(tem: &MockServer, status: u16) {
    Mock::given(method("GET"))
        .and(path_regex(r"/emails$"))
        .respond_with(ResponseTemplate::new(status).set_body_json(json!({ "emails": [] })))
        .mount(tem)
        .await;
}

/// Emails TEM received, as JSON bodies.
pub async fn tem_sent(tem: &MockServer) -> Vec<serde_json::Value> {
    tem.received_requests()
        .await
        .unwrap_or_default()
        .into_iter()
        .filter(|r| r.method.as_str() == "POST")
        .map(|r| serde_json::from_slice(&r.body).expect("TEM body is JSON"))
        .collect()
}

/// Whether the digital ticket may go without paper.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DigitalOnly {
    Allowed,
    Refused,
}

impl From<bool> for DigitalOnly {
    fn from(allowed: bool) -> Self {
        if allowed {
            Self::Allowed
        } else {
            Self::Refused
        }
    }
}

impl TestApp {
    /// Turn on the digital ticket, sending through `tem`.
    pub fn enable_mail(&mut self, tem: &MockServer, digital_only: DigitalOnly) {
        let client = TemClient::new(
            reqwest::Client::new(),
            tem.uri(),
            "fr-par",
            "project-1",
            "secret-key",
            "tickets@example.be",
            "The FPS Finances Experience",
            Duration::from_secs(5),
        );
        self.state.mail = MailState::new(Some(client));
        self.state.config.lock().unwrap().digital_ticket = Some(DigitalTicketConfig {
            region: "fr-par".into(),
            project_id: "project-1".into(),
            from_email: "tickets@example.be".into(),
            from_name: "The FPS Finances Experience".into(),
            api_base: Some(tem.uri()),
            api_key_file: "/unused/in/tests".into(),
            allow_digital_only: digital_only == DigitalOnly::Allowed,
        });
    }

    pub fn set_printer(&self, addr: &str) {
        self.state.config.lock().unwrap().printer_address = Some(addr.to_string());
    }

    /// The `ticketMedium` of the archived request of event `id`.
    pub fn signed_ticket_medium(&self, fiscal_event_id: i64) -> String {
        let conn = self.state.db.lock().unwrap();
        conn.query_row(
            "SELECT json_extract(event_data_json, '$.ticketMedium') FROM fiscal_events WHERE id = ?1",
            [fiscal_event_id],
            |r| r.get(0),
        )
        .expect("archived event")
    }

    pub fn deliveries(&self) -> Vec<pos_db::queries::deliveries::TicketDelivery> {
        let conn = self.state.db.lock().unwrap();
        pos_db::queries::deliveries::list_recent(&conn, 100).unwrap()
    }

    pub fn original_printed(&self, fiscal_event_id: i64) -> bool {
        let conn = self.state.db.lock().unwrap();
        pos_db::queries::prints::original_printed(&conn, fiscal_event_id).unwrap()
    }
}

/// Serve the admission image's mock FDM (`pos-fdm-mock`) on a free
/// local port and point the app at it: every event is signed like the
/// real mock signs it, with no canned responses to mount.
impl TestApp {
    pub async fn use_admission_mock(&self) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(listener, pos_fdm_mock::app()).await.unwrap();
        });
        self.state.config.lock().unwrap().fdm_url = format!("http://{addr}/graphql");
    }
}

/// Invoices and the Peppol queue.
impl TestApp {
    /// Like [`TestApp::use_admission_mock`], with a `peppol` section on the `storecove` provider
    /// pointing at the mock's Storecove routes. The returned handle scripts and reads the mock;
    /// the directory holds the API key file and lives as long as the returned value.
    pub async fn use_admission_mock_with_peppol(
        &self,
    ) -> (pos_fdm_mock::storecove::StorecoveMock, tempfile::TempDir) {
        let storecove = pos_fdm_mock::storecove::StorecoveMock::new();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let router =
            pos_fdm_mock::app_with_storecove(pos_fdm_mock::Control::default(), storecove.clone());
        tokio::spawn(async move {
            axum::serve(listener, router).await.unwrap();
        });
        let dir = tempfile::tempdir().unwrap();
        let key_file = dir.path().join("storecove.key");
        std::fs::write(&key_file, "test-key\n").unwrap();
        let mut config = self.state.config.lock().unwrap();
        config.fdm_url = format!("http://{addr}/graphql");
        config.peppol = Some(pos_core::config::PeppolConfig {
            provider: "storecove".to_string(),
            base_url: Some(format!("http://{addr}/storecove")),
            api_key_file: Some(key_file.display().to_string()),
            legal_entity_id: Some(4242),
            sender_id: "0208:0000000097".to_string(),
            supplier_street: "Boulevard Albert II 33".to_string(),
            supplier_postal_code: "1030".to_string(),
            supplier_city: "Brussels".to_string(),
            supplier_country: "BE".to_string(),
        });
        drop(config);
        (storecove, dir)
    }

    /// A `peppol` section with no reachable access point, for a test that only needs invoicing
    /// to a Belgian customer to be allowed (V11-D55): the invoice is signed and its delivery is
    /// queued, but no delivery is ever attempted.
    pub fn enable_peppol_section(&self) {
        self.state.config.lock().unwrap().peppol = Some(pos_core::config::PeppolConfig {
            provider: "storecove".to_string(),
            base_url: Some("http://127.0.0.1:9/storecove".to_string()),
            api_key_file: Some("/nonexistent/storecove.key".to_string()),
            legal_entity_id: Some(4242),
            sender_id: "0208:0000000097".to_string(),
            supplier_street: "Boulevard Albert II 33".to_string(),
            supplier_postal_code: "1030".to_string(),
            supplier_city: "Brussels".to_string(),
            supplier_country: "BE".to_string(),
        });
    }

    /// Save a B2B customer (a Belgian one when `vat` is), returning its id.
    pub fn save_customer(&self, vat: &str, name: &str) -> i64 {
        pos_engine::commands::invoice::do_save_b2b_customer(
            &self.state,
            pos_engine::commands::invoice::B2bCustomerInput {
                id: None,
                vat_number: vat.to_string(),
                name: name.to_string(),
                street: "Rue du Test 1".to_string(),
                postal_code: "4000".to_string(),
                city: "Liege".to_string(),
                country_code: String::new(),
            },
        )
        .expect("save customer")
        .id
    }

    /// Sell one product at `price_cents` for cash as the logged-in operator and return the
    /// archive id of the signed sale.
    pub async fn sell_cash(&self, price_cents: i64) -> i64 {
        let order = self.order_of(price_cents);
        let result = pos_engine::commands::checkout::do_checkout(
            &self.state,
            order,
            pos_engine::commands::checkout::CheckoutPaymentMethod::Cash,
        )
        .await
        .expect("checkout");
        assert!(result.success, "sale failed: {:?}", result.error);
        result.fiscal_event_id.expect("sale event id")
    }

    /// The INSZ of the logged-in operator.
    pub fn operator_insz(&self) -> String {
        self.state
            .session
            .lock()
            .unwrap()
            .as_ref()
            .expect("a logged-in operator")
            .insz
            .clone()
    }
}
