//! The server over real TLS on the loopback: routes and who may use them,
//! limits, the long poll, start and stop. The engine is real, the FDM a mock.

#![expect(
    clippy::unwrap_used,
    reason = "test code: a failed setup is the test's failure"
)]

#[path = "support/till.rs"]
mod till;

use std::io::Write;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use pos_lan::Handhelds;
use pos_lan::types::{
    ChangesReply, ErrorBody, HardwareIdSource, LoginReply, LoginRequest, NewLine, PairReply,
    PairRequest, PairingCode, SendReply, SendRequest, StaffReply,
};
use reqwest::{Method, StatusCode};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::json;
use sha2::{Digest, Sha256};

use till::{CASHIER, MANAGER, PIN, SAKE, TABLE, Till};

const HOLD: Duration = Duration::from_millis(1500);
const SOON: Duration = Duration::from_secs(1);

/// A client that trusts the till's certificate file, with its tokens.
#[derive(Clone)]
struct Client {
    http: reqwest::Client,
    port: u16,
    device_id: i64,
    token: Option<String>,
    session: Option<String>,
}

fn certificate(till: &Till) -> reqwest::Certificate {
    let pem = std::fs::read(till.data_dir().join("handheld/identity.pem")).unwrap();
    let text = String::from_utf8(pem).unwrap();
    let at = text.find("-----BEGIN CERTIFICATE-----").unwrap();
    reqwest::Certificate::from_pem(&text.as_bytes()[at..]).unwrap()
}

impl Client {
    fn new(till: &Till, code: &PairingCode) -> Self {
        let address = SocketAddr::new(code.addresses[0].parse().unwrap(), code.port);
        let http = reqwest::Client::builder()
            .tls_certs_only([certificate(till)])
            .no_proxy()
            .retry(reqwest::retry::never())
            .resolve("pili-pos", address)
            .build()
            .unwrap();
        Self {
            http,
            port: code.port,
            device_id: 0,
            token: None,
            session: None,
        }
    }

    /// Paired and logged in as the cashier.
    async fn ready(till: &Till) -> Self {
        let code = till.pairing_code().await;
        let mut client = Self::new(till, &code);
        let reply: PairReply = client.post("/pair", &pair_request(&code, "V3H-1")).await;
        client.token = Some(reply.device_token);
        client.device_id = reply.device_id;
        client.log_in().await;
        client
    }

    async fn log_in(&mut self) {
        let staff: StaffReply = self.get("/staff").await;
        let carl = staff.staff.into_iter().find(|s| s.name == "Carl").unwrap();
        let request = LoginRequest {
            staff_id: carl.staff_id,
            pin: PIN.into(),
        };
        let reply: LoginReply = self.post("/login", &request).await;
        self.session = Some(reply.session_token);
    }

    fn request(&self, method: Method, path: &str) -> reqwest::RequestBuilder {
        let url = format!("https://pili-pos:{}/v1{path}", self.port);
        let mut request = self.http.request(method, url).header("x-pili-proto", "1");
        if let Some(token) = &self.token {
            request = request.bearer_auth(token);
        }
        if let Some(session) = &self.session {
            request = request.header("x-pili-session", session);
        }
        request
    }

    async fn get<T: DeserializeOwned>(&self, path: &str) -> T {
        taken(self.request(Method::GET, path)).await
    }

    async fn post<T: DeserializeOwned>(&self, path: &str, body: &impl Serialize) -> T {
        taken(self.request(Method::POST, path).json(body)).await
    }

    /// The long poll with what the client has.
    async fn changes(&self, known: &ChangesReply) -> ChangesReply {
        self.get(&format!(
            "/changes?tables={}&menu={}",
            known.tables_rev, known.menu_rev
        ))
        .await
    }

    /// What the long poll answers once it has nothing new to say.
    async fn settled(&self) -> ChangesReply {
        self.get("/changes").await
    }
}

async fn taken<T: DeserializeOwned>(request: reqwest::RequestBuilder) -> T {
    let response = request.send().await.unwrap();
    let status = response.status();
    let body = response.text().await.unwrap();
    assert!(status.is_success(), "{status}: {body}");
    serde_json::from_str(&body).unwrap()
}

async fn refused(request: reqwest::RequestBuilder) -> (StatusCode, String) {
    let response = request.send().await.unwrap();
    let status = response.status();
    let body: ErrorBody = response.json().await.unwrap();
    (status, body.code)
}

fn pair_request(code: &PairingCode, hardware_id: &str) -> PairRequest {
    PairRequest {
        secret: code.secret.clone(),
        hardware_id: hardware_id.into(),
        hardware_id_source: HardwareIdSource::Device,
        model: "V3H".into(),
        app_version: "1".into(),
    }
}

fn send_request() -> SendRequest {
    SendRequest {
        request_id: uuid::Uuid::new_v4().to_string(),
        table_number: TABLE,
        lines: vec![NewLine {
            product_id: SAKE,
            quantity: 1,
            option_ids: Vec::new(),
            note: None,
        }],
    }
}

async fn till() -> Till {
    log();
    Till::start("worldline_tap", HOLD).await
}

async fn until(name: &str, what: impl Fn() -> bool) {
    for _ in 0..500 {
        if what() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("never happened: {name}");
}

// ── Log ──

#[derive(Clone, Default)]
struct Log(Arc<Mutex<Vec<u8>>>);

impl Write for Log {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Everything this binary logs, HTTP and TLS crates included.
fn log() -> &'static Log {
    static LOG: OnceLock<Log> = OnceLock::new();
    LOG.get_or_init(|| {
        let log = Log::default();
        let writer = log.clone();
        tracing_subscriber::fmt()
            .with_max_level(tracing::Level::TRACE)
            .with_ansi(false)
            .with_writer(move || writer.clone())
            .init();
        log
    })
}

// ── Routes ──

#[derive(Clone, Copy, PartialEq, Eq)]
enum Auth {
    Secret,
    Device,
    User,
}

const REFERENCE: &str = "3f2b1c9e-0d4a-4c1b-9b7e-0a1b2c3d4e5f";

/// Every route of the plan (section 2.2), with a body it refuses.
fn routes() -> Vec<(Method, String, Auth)> {
    [
        ("POST", "/pair", Auth::Secret),
        ("GET", "/status", Auth::Device),
        ("GET", "/staff", Auth::Device),
        ("POST", "/login", Auth::Device),
        ("POST", "/logout", Auth::User),
        ("GET", "/changes", Auth::Device),
        ("GET", "/menu", Auth::User),
        ("GET", "/tables", Auth::User),
        ("GET", "/tables/5/order", Auth::User),
        ("POST", "/orders/send", Auth::User),
        ("GET", "/requests/{id}", Auth::Device),
        ("POST", "/orders/1/pre-bill", Auth::User),
        ("POST", "/payments", Auth::User),
        ("GET", "/payments/{id}", Auth::Device),
        ("POST", "/payments/{id}/result", Auth::Device),
        ("POST", "/tickets/1/claim", Auth::Device),
        ("POST", "/tickets/1/release", Auth::Device),
        ("POST", "/tickets/1/printed", Auth::Device),
    ]
    .map(|(method, path, auth)| {
        let path = path.replace("{id}", REFERENCE);
        (method.parse().unwrap(), path, auth)
    })
    .to_vec()
}

#[tokio::test(flavor = "multi_thread")]
async fn each_route_asks_for_what_the_plan_says() {
    let till = till().await;
    let paired = Client::ready(&till).await;
    let stranger = Client {
        token: None,
        ..paired.clone()
    };
    let forged = Client {
        token: Some("A".repeat(43)),
        ..paired.clone()
    };
    let locked = Client {
        session: None,
        ..paired.clone()
    };
    let expired = Client {
        session: Some("A".repeat(43)),
        ..paired.clone()
    };
    let bad = json!({ "nonsense": 1 });
    for (method, path, auth) in routes() {
        let name = format!("{method} {path}");
        let ask = |client: &Client| client.request(method.clone(), &path).json(&bad);
        let unauthorized = |code: &str| (StatusCode::UNAUTHORIZED, code.to_owned());

        for client in [&stranger, &forged] {
            let request = ask(client);
            if auth == Auth::Secret {
                assert_eq!(refused(request).await.1, "bad_request", "{name}");
            } else {
                assert_eq!(
                    refused(request).await,
                    unauthorized("device_unknown"),
                    "{name}"
                );
            }
        }
        for client in [&locked, &expired] {
            let response = ask(client).send().await.unwrap();
            let refused = response.status() == StatusCode::UNAUTHORIZED;
            assert_eq!(refused, auth == Auth::User, "{name}");
            if refused {
                let body: ErrorBody = response.json().await.unwrap();
                assert_eq!(body.code, "session_expired", "{name}");
            }
        }
        // The version first, for a stranger too.
        for proto in [None, Some("2"), Some("x")] {
            let mut request = reqwest::Client::builder()
                .tls_certs_only([certificate(&till)])
                .no_proxy()
                .resolve("pili-pos", SocketAddr::from(([127, 0, 0, 1], paired.port)))
                .build()
                .unwrap()
                .request(
                    method.clone(),
                    format!("https://pili-pos:{}/v1{path}", paired.port),
                );
            if let Some(proto) = proto {
                request = request.header("x-pili-proto", proto);
            }
            let (status, code) = refused(request).await;
            assert_eq!(
                (status.as_u16(), code.as_str()),
                (426, "protocol_unsupported")
            );
        }
        // No other method.
        for other in [Method::GET, Method::POST, Method::DELETE] {
            // `GET /payments/{id}` and `POST /payments` are other paths.
            if other != method {
                let (status, code) = refused(paired.request(other, &path)).await;
                assert_eq!(
                    (status.as_u16(), code.as_str()),
                    (404, "not_found"),
                    "{name}"
                );
            }
        }
        // Below the 20 requests per second of the device.
        tokio::time::sleep(Duration::from_millis(400)).await;
    }
    for path in [
        "",
        "/",
        "/admin",
        "/revoke",
        "/tables/x/order",
        "/staff/",
        "/orders/1",
    ] {
        let (status, code) = refused(paired.request(Method::GET, path)).await;
        assert_eq!(
            (status.as_u16(), code.as_str()),
            (404, "not_found"),
            "{path}"
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_body_that_is_not_the_contract_is_refused() {
    let till = till().await;
    let client = Client::ready(&till).await;
    let post = || client.request(Method::POST, "/orders/send");
    let good = serde_json::to_value(send_request()).unwrap();
    let mut unknown = good.clone();
    unknown["force"] = json!(true);
    for request in [
        post().json(&unknown),
        post().json(&json!([])),
        post().header("content-type", "application/json").body("{"),
        post()
            .header("content-type", "text/plain")
            .body(good.to_string()),
        post(),
    ] {
        assert_eq!(refused(request).await.1, "bad_request");
    }
    let bad_query = client.request(Method::GET, "/changes?menu=a&force=1");
    assert_eq!(refused(bad_query).await.1, "bad_request");

    let padded = |bytes: usize| {
        let text = good.to_string();
        post()
            .header("content-type", "application/json")
            .body(format!("{text}{}", " ".repeat(bytes - text.len())))
    };
    let (status, code) = refused(padded(64 * 1024 + 1)).await;
    assert_eq!((status.as_u16(), code.as_str()), (413, "too_large"));
    assert_eq!(till.count("SELECT COUNT(*) FROM order_lines"), 0);
    let reply: SendReply = taken(padded(64 * 1024)).await;
    assert_eq!(reply.order.lines.len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn only_the_certificate_of_the_code_is_presented() {
    let till = till().await;
    let code = till.pairing_code().await;
    let pem = std::fs::read(till.data_dir().join("handheld/identity.pem")).unwrap();
    let der = <rustls::pki_types::CertificateDer<'_> as rustls::pki_types::pem::PemObject>::from_pem_slice(&pem).unwrap();
    assert_eq!(code.fingerprint, hex::encode(Sha256::digest(&der)));

    // Another till's client, and one without the certificate.
    let other = Till::start("none", HOLD).await;
    let wrong = Client::new(&other, &code);
    assert!(
        wrong
            .request(Method::GET, "/status")
            .send()
            .await
            .unwrap_err()
            .is_connect()
    );
    // No plain HTTP either.
    let plain = reqwest::Client::builder().no_proxy().build().unwrap();
    let url = format!("http://127.0.0.1:{}/v1/status", code.port);
    assert!(plain.get(url).send().await.is_err());
}

// ── A client that goes away ──

#[tokio::test(flavor = "multi_thread")]
async fn a_send_ends_although_the_client_left() {
    let till = till().await;
    let client = Client::ready(&till).await;
    // The clock-in of the login first.
    until("the clock-in", || {
        !till.fdm.sent_op("signWorkIn").is_empty()
    })
    .await;
    till.fdm
        .rule(|_, _| pos_engine_testkit::Fate::Delay(Duration::from_millis(400)));
    let post = client
        .request(Method::POST, "/orders/send")
        .json(&send_request())
        .timeout(Duration::from_millis(200));
    assert!(post.send().await.unwrap_err().is_timeout());
    until("the signature", || {
        till.count("SELECT COUNT(*) FROM fiscal_events WHERE event_type = 'P'") == 1
    })
    .await;
}

// ── Long poll ──

#[tokio::test(flavor = "multi_thread")]
async fn the_long_poll_wakes_for_what_the_till_does() {
    let till = till().await;
    let client = Client::ready(&till).await;
    let known = client.settled().await;

    // Nothing new: held, then answered.
    let started = Instant::now();
    let same = client.changes(&known).await;
    assert!(started.elapsed() >= HOLD, "{:?}", started.elapsed());
    assert_eq!(
        (&same.tables_rev, &same.menu_rev),
        (&known.tables_rev, &known.menu_rev)
    );

    // Each change of the till wakes it within a second, and once.
    let woken_by = async |known: &ChangesReply, change: &dyn Fn()| {
        let poll = client.changes(known);
        let change = async {
            tokio::time::sleep(Duration::from_millis(300)).await;
            change();
            Instant::now()
        };
        let (reply, changed) = tokio::join!(poll, change);
        assert!(changed.elapsed() < SOON, "{:?}", changed.elapsed());
        reply
    };
    let order = Mutex::new(0);
    let tables = woken_by(&known, &|| *order.lock().unwrap() = till.till_adds(SAKE)).await;
    assert_ne!(tables.tables_rev, known.tables_rev);
    assert_eq!(tables.menu_rev, known.menu_rev);

    let menu = woken_by(&tables, &|| {
        let db = till.db.lock().unwrap();
        db.execute("UPDATE menu_items SET price_cents = 700 WHERE id = 1", [])
            .unwrap();
    })
    .await;
    assert_ne!(menu.menu_rev, tables.menu_rev);

    // In no table of the database: the training flag.
    let training = woken_by(&menu, &|| till.config.lock().unwrap().training_mode = true).await;
    assert!(training.training && !menu.training);

    // A flag that changed while no poll was open is told at once.
    till.config.lock().unwrap().training_mode = false;
    let started = Instant::now();
    assert!(!client.changes(&training).await.training);
    assert!(started.elapsed() < SOON);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_device_revoked_during_the_long_poll_hears_it_at_once() {
    let till = till().await;
    let client = Client::ready(&till).await;
    let known = client.settled().await;
    let path = format!(
        "/changes?tables={}&menu={}",
        known.tables_rev, known.menu_rev
    );
    let poll = refused(client.request(Method::GET, &path));
    let revoke = async {
        tokio::time::sleep(Duration::from_millis(300)).await;
        till.revoke(client.device_id).await;
        Instant::now()
    };
    let ((status, code), revoked) = tokio::join!(poll, revoke);
    assert_eq!((status.as_u16(), code.as_str()), (401, "device_unknown"));
    assert!(revoked.elapsed() < SOON);
    let menu = refused(client.request(Method::GET, "/menu")).await;
    assert_eq!(menu.1, "device_unknown");
}

// ── Limits ──

#[tokio::test(flavor = "multi_thread")]
async fn a_device_asks_at_most_twenty_times_a_second() {
    let till = till().await;
    let client = Client::ready(&till).await;
    let ask = || client.request(Method::GET, "/staff").send();
    let mut limited = 0;
    for _ in 0..40 {
        let response = ask().await.unwrap();
        if response.status() == StatusCode::TOO_MANY_REQUESTS {
            assert_eq!(
                response.json::<ErrorBody>().await.unwrap().code,
                "rate_limited"
            );
            limited += 1;
        }
    }
    assert!(limited > 0);
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert!(ask().await.unwrap().status().is_success());
}

#[tokio::test(flavor = "multi_thread")]
async fn one_address_cannot_take_every_connection() {
    let till = till().await;
    let client = Client::ready(&till).await;
    let mut idle = Vec::new();
    for _ in 0..40 {
        idle.push(
            tokio::net::TcpStream::connect(("127.0.0.1", client.port))
                .await
                .unwrap(),
        );
    }
    // Refused ones are closed without a word, the others wait for a hello.
    let mut open = 0;
    for stream in &idle {
        let closed = tokio::time::timeout(Duration::from_millis(50), stream.readable()).await;
        open += usize::from(closed.is_err());
    }
    assert!((1..=12).contains(&open), "{open}");
    drop(idle);
    tokio::time::sleep(Duration::from_millis(200)).await;
    let fresh = Client {
        http: Client::new(&till, &till.pairing_code().await).http,
        ..client.clone()
    };
    let _: StaffReply = fresh.get("/staff").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn wrong_secrets_do_not_void_the_code() {
    let till = till().await;
    let code = till.pairing_code().await;
    let client = Client::new(&till, &code);
    let pair = |code: &PairingCode| {
        client
            .request(Method::POST, "/pair")
            .json(&pair_request(code, "V3H-1"))
    };
    let wrong = PairingCode {
        secret: pos_lan::types::encode_token(&[0; 16]),
        ..code.clone()
    };
    for _ in 0..12 {
        let (status, body) = refused(pair(&wrong)).await;
        assert_eq!((status.as_u16(), body.as_str()), (403, "pairing_invalid"));
    }
    let _: PairReply = taken(pair(&code)).await;
    // Once only.
    assert_eq!(refused(pair(&code)).await.1, "pairing_invalid");
}

// ── Start and stop ──

#[tokio::test(flavor = "multi_thread")]
async fn switched_off_the_port_is_free_and_on_again_the_devices_are_known() {
    let mut till = till().await;
    let client = Client::ready(&till).await;
    let known = client.settled().await;
    let engine = till.engine();
    till.options.port = Some(client.port);

    till.at_till(MANAGER);
    let path = format!(
        "/changes?tables={}&menu={}",
        known.tables_rev, known.menu_rev
    );
    let poll = client.request(Method::GET, &path).send();
    let off = async {
        tokio::time::sleep(Duration::from_millis(200)).await;
        till.lan.set_enabled(&engine, false).await.unwrap()
    };
    let (_, off) = tokio::join!(poll, off);
    assert_eq!(off.listening, None);
    assert!(!off.admin.settings.enabled);
    // Nobody listens there any more.
    let status = client.request(Method::GET, "/status").send().await;
    assert!(status.unwrap_err().is_connect());
    let bound = std::net::TcpListener::bind(("127.0.0.1", client.port)).expect("the port is free");

    // Switched on while the port is taken: said, and repaired later.
    till.lan = Handhelds::new(till.options);
    let on = till.lan.set_enabled(&engine, true).await.unwrap();
    assert!(on.admin.settings.enabled);
    assert_eq!(on.listening, None);
    drop(bound);
    let on = till.lan.status(&engine).await.unwrap();
    assert_eq!(on.listening, Some(format!("127.0.0.1:{}", client.port)));
    // The certificate and the token are the same, the session ended.
    let again = Client {
        http: Client::new(&till, &till.pairing_code().await).http,
        ..client
    };
    let _: StaffReply = again.get("/staff").await;
    let menu = refused(again.request(Method::GET, "/menu")).await;
    assert_eq!(menu.1, "session_expired");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_till_started_again_knows_its_devices() {
    let mut till = till().await;
    let client = Client::ready(&till).await;
    till.restart().await;
    let _: StaffReply = client.get("/staff").await;
    let menu = refused(client.request(Method::GET, "/menu")).await;
    assert_eq!(menu.1, "session_expired");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_engine_closes_with_a_long_poll_open() {
    let mut till = till().await;
    let client = Client::ready(&till).await;
    let known = client.settled().await;
    let poll = tokio::spawn({
        let client = client.clone();
        async move { client.changes(&known).await }
    });
    tokio::time::sleep(Duration::from_millis(200)).await;
    let started = Instant::now();
    till.close().await;
    assert!(
        started.elapsed() < Duration::from_secs(4),
        "{:?}",
        started.elapsed()
    );
    poll.await.unwrap();
    assert!(client.request(Method::GET, "/status").send().await.is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn the_settings_page_is_for_a_manager() {
    let till = till().await;
    let engine = till.engine();
    let lan = &till.lan;
    for insz in [None, Some(CASHIER)] {
        match insz {
            Some(insz) => till.at_till(insz),
            None => till.lock_till(),
        }
        let refused = [
            lan.status(&engine).await.map(drop),
            lan.set_enabled(&engine, false).await.map(drop),
            lan.set_provider(&engine, "none".into(), false)
                .await
                .map(drop),
            lan.begin_pairing(&engine, "X".into()).await.map(drop),
            lan.revoke(&engine, 1).await.map(drop),
            lan.open_payments(&engine).await.map(drop),
            lan.acknowledge_conflict(&engine, 1, PIN.to_owned()).await,
        ];
        for result in refused {
            let code = result.unwrap_err();
            assert!(
                ["forbidden", "not_logged_in"].contains(&code.as_str()),
                "{code}"
            );
        }
    }
    // Closing the pairing page needs nobody: the till may have locked itself.
    lan.cancel_pairing(&engine).await.unwrap();
    // The start at boot needs nobody and lists nothing.
    let started = lan.start_if_enabled(&engine).await.unwrap();
    assert!(started.listening.is_some() && started.admin.devices.is_empty());
}

// ── Secrets ──

#[tokio::test(flavor = "multi_thread")]
async fn no_secret_in_the_log() {
    let till = till().await;
    let code = till.pairing_code().await;
    let mut client = Client::ready(&till).await;
    client.log_in().await;
    let _: SendReply = client.post("/orders/send", &send_request()).await;
    let _ = refused(client.request(Method::POST, "/login").body(PIN)).await;
    let text = String::from_utf8_lossy(&log().0.lock().unwrap()).into_owned();
    assert!(text.contains("handheld paired"));
    let session = client.session.unwrap();
    let token = client.token.unwrap();
    for (what, secret) in [
        ("pairing secret", &code.secret),
        ("device token", &token),
        ("session token", &session),
    ] {
        assert!(!text.contains(secret.as_str()), "{what} logged");
    }
    let key = std::fs::read_to_string(till.data_dir().join("handheld/identity.pem")).unwrap();
    assert!(!text.contains(key.lines().nth(1).unwrap()));
}
