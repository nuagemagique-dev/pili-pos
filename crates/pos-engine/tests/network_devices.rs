//! The devices of the till found again when the router gives them another
//! address (`commands/network_devices.rs`). Each address is one of
//! 127.0.0.0/24, which Linux answers on without any setup; a device that
//! "moves" is a mock stopped at one address and started at another.
#![cfg(target_os = "linux")]
#![expect(
    clippy::unwrap_used,
    reason = "test code: a failed setup is the test's failure"
)]

use std::net::{Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use pos_core::config::{
    PaperWidth, PaymentTerminalConfig, PaymentTerminalKind, PosConfig, ScaleConfig, SlipLanguage,
};
use pos_core::user::UserRole;
use pos_engine::commands::checkout::do_check_fdm_status;
use pos_engine::commands::eft::do_check_payment_terminal;
use pos_engine::commands::errors;
use pos_engine::commands::network_devices::{
    self, CandidateMatch, NetworkDevice, NetworkDeviceState, do_get_network_devices,
    do_use_network_device,
};
use pos_engine::commands::print::{do_check_kitchen_printer, do_check_printer};
use pos_engine::commands::scale::do_get_scale_status;
use pos_engine::commands::slip_printers::{
    SlipPrinter, SlipPrinters, do_check_slip_printers, do_get_slip_printers, do_set_slip_printers,
};
use pos_engine::state::AppState;
use pos_engine_testkit::TestApp;
use pos_printer_mock::{Control as PrinterControl, Printer};
use pos_scale_mock::MockScale;

const MANAGER: &str = "12345678958";
/// Long enough for a loaded machine; a passing test waits far less.
const PATIENCE: Duration = Duration::from_secs(20);

fn host(last: u8) -> Ipv4Addr {
    Ipv4Addr::new(127, 0, 0, last)
}

/// A port free on every address used here.
fn shared_port() -> u16 {
    let all = std::net::TcpListener::bind("0.0.0.0:0").unwrap();
    all.local_addr().unwrap().port()
}

/// A till whose worker runs, with the background work of the search only.
struct Till {
    state: Arc<AppState>,
    worker: tokio::task::JoinHandle<()>,
    _data: tempfile::TempDir,
}

impl Drop for Till {
    fn drop(&mut self) {
        self.worker.abort();
    }
}

impl Till {
    async fn start(configure: impl FnOnce(&mut PosConfig)) -> Self {
        let app = TestApp::new().await;
        app.login_as(MANAGER, UserRole::Admin);
        configure(&mut app.state.config.lock().unwrap());
        Self::of(app).await
    }

    async fn of(app: TestApp) -> Self {
        let (mut state, _fdm, data) = Box::pin(app.into_parts()).await;
        state.timers.network_search = Duration::from_millis(200);
        state.timers.printer_status_read = Duration::from_millis(500);
        // Nobody answers the question of who is there, unless a test does.
        *state.network.mdns_group.lock().unwrap() = "127.0.0.1:9".parse().unwrap();
        let state = Arc::new(state);
        let worker = tokio::spawn(network_devices::run(Arc::clone(&state)));
        Self {
            state,
            worker,
            _data: data,
        }
    }

    fn device(&self, role: &str) -> NetworkDevice {
        do_get_network_devices(&self.state)
            .unwrap()
            .into_iter()
            .find(|d| d.role == role)
            .unwrap()
    }

    /// Wait until `role` is as `wanted` says.
    async fn until(&self, role: &str, wanted: impl Fn(&NetworkDevice) -> bool) -> NetworkDevice {
        let end = tokio::time::Instant::now() + PATIENCE;
        loop {
            let device = self.device(role);
            if wanted(&device) {
                return device;
            }
            assert!(tokio::time::Instant::now() < end, "still {device:?}");
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }

    async fn known_as(&self, role: &str, id: &str) {
        self.until(role, |d| d.id.as_deref() == Some(id)).await;
    }

    async fn at(&self, role: &str, last: u8) {
        self.until(role, |d| {
            d.host == Some(host(last).to_string()) && d.state == NetworkDeviceState::Ok
        })
        .await;
    }

    async fn offered(&self, role: &str) -> NetworkDevice {
        self.until(role, |d| d.state == NetworkDeviceState::Choose)
            .await
    }

    async fn check_printers(&self) {
        do_check_printer(&self.state).await.unwrap();
        do_check_kitchen_printer(&self.state).await.unwrap();
        do_check_slip_printers(&self.state).await.unwrap();
    }

    /// A status check of the FDM that no earlier answer spares.
    async fn fdm_answers(&self) -> bool {
        *self.state.fdm_status_cache.lock().unwrap() = None;
        let status = do_check_fdm_status(&self.state).await.unwrap();
        status["device"]["fdmId"].is_string()
    }

    fn config(&self) -> PosConfig {
        self.state.config.lock().unwrap().clone()
    }
}

async fn printer(at: (Ipv4Addr, u16), serial: &str) -> Arc<Printer> {
    let control = PrinterControl {
        serial: serial.into(),
        ..PrinterControl::default()
    };
    let printer = Printer::new(control, None);
    pos_printer_mock::bind(at.into(), Arc::clone(&printer))
        .await
        .unwrap();
    printer
}

/// Pull the network cable; the port closes shortly after.
async fn unplug(printer: &Arc<Printer>, at: (Ipv4Addr, u16)) {
    printer.set_control(PrinterControl {
        unplugged: true,
        ..printer.control()
    });
    closed(at.into()).await;
}

async fn closed(at: SocketAddr) {
    let end = tokio::time::Instant::now() + PATIENCE;
    while tokio::net::TcpStream::connect(at).await.is_ok() {
        assert!(tokio::time::Instant::now() < end, "{at} still open");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

#[tokio::test]
async fn a_printer_that_moved_is_followed_by_its_serial_number() {
    let port = shared_port();
    let before = printer((host(20), port), "X9XB001").await;
    let till = Till::start(|c| c.printer_address = Some(format!("127.0.0.20:{port}"))).await;
    till.check_printers().await;
    till.known_as("printer", "X9XB001").await;

    unplug(&before, (host(20), port)).await;
    printer((host(30), port), "OTHER01").await;
    let after = printer((host(31), port), "X9XB001").await;
    till.check_printers().await;
    till.at("printer", 31).await;

    assert_eq!(
        till.config().printer_address,
        Some(format!("127.0.0.31:{port}"))
    );
    assert!(do_check_printer(&till.state).await.unwrap());
    assert!(
        after.jobs().is_empty(),
        "looking for a printer prints nothing"
    );
}

#[tokio::test]
async fn two_printers_that_swapped_their_addresses_are_put_right() {
    let port = shared_port();
    let ticket = printer((host(20), port), "TICKET1").await;
    let kitchen = printer((host(21), port), "KITCHEN").await;
    let till = Till::start(|c| {
        c.printer_address = Some(format!("127.0.0.20:{port}"));
        c.kitchen_printer_address = Some(format!("127.0.0.21:{port}"));
    })
    .await;
    till.check_printers().await;
    till.known_as("printer", "TICKET1").await;
    till.known_as("kitchen_printer", "KITCHEN").await;

    unplug(&ticket, (host(20), port)).await;
    unplug(&kitchen, (host(21), port)).await;
    till.check_printers().await;
    printer((host(20), port), "KITCHEN").await;
    printer((host(21), port), "TICKET1").await;
    till.check_printers().await;
    till.at("printer", 21).await;
    till.at("kitchen_printer", 20).await;
}

#[tokio::test]
async fn a_printer_with_several_roles_moves_in_all_of_them() {
    let port = shared_port();
    let before = printer((host(20), port), "ONEFORALL").await;
    let address = format!("127.0.0.20:{port}");
    let till = Till::start(|c| c.printer_address = Some(address.clone())).await;
    let list = SlipPrinters {
        printers: vec![SlipPrinter {
            id: 1,
            name: "Bar".into(),
            address,
            paper_mm: PaperWidth::Mm80,
            language: SlipLanguage::Ticket,
        }],
        categories: vec![],
        products: vec![],
    };
    do_set_slip_printers(&till.state, list).unwrap();
    till.check_printers().await;
    till.known_as("printer", "ONEFORALL").await;

    unplug(&before, (host(20), port)).await;
    printer((host(40), port), "ONEFORALL").await;
    till.check_printers().await;
    till.at("printer", 40).await;
    till.at("slip_printer:1", 40).await;
    assert_eq!(
        do_get_slip_printers(&till.state).unwrap().printers[0].address,
        format!("127.0.0.40:{port}")
    );
}

#[tokio::test]
async fn another_printer_is_offered_never_taken() {
    let port = shared_port();
    let before = printer((host(20), port), "OLD0001").await;
    let till = Till::start(|c| c.printer_address = Some(format!("127.0.0.20:{port}"))).await;
    till.check_printers().await;
    till.known_as("printer", "OLD0001").await;

    unplug(&before, (host(20), port)).await;
    printer((host(50), port), "NEW0001").await;
    till.check_printers().await;
    let device = till.offered("printer").await;
    assert_eq!(device.host.as_deref(), Some("127.0.0.20"));
    assert_eq!(device.candidates.len(), 1);
    let found = &device.candidates[0];
    assert_eq!(found.id.as_deref(), Some("NEW0001"));
    assert_eq!(found.likeness, CandidateMatch::Other);

    let chosen = found.address.clone();
    let refused =
        do_use_network_device(&till.state, "printer".into(), "127.0.0.99:9100".into()).await;
    assert_eq!(refused.unwrap_err(), errors::NETWORK_DEVICE_GONE);
    do_use_network_device(&till.state, "printer".into(), chosen)
        .await
        .unwrap();
    till.at("printer", 50).await;
    assert_eq!(till.device("printer").id.as_deref(), Some("NEW0001"));
}

#[tokio::test]
async fn choosing_a_device_takes_a_login() {
    let till = Till::start(|_| {}).await;
    *till.state.session.lock().unwrap() = None;
    let refused = do_use_network_device(&till.state, "printer".into(), "x".into()).await;
    assert!(refused.is_err());
    assert_ne!(refused.unwrap_err(), errors::NETWORK_DEVICE_GONE);
}

#[tokio::test]
async fn a_scale_is_offered_since_it_cannot_say_who_it_is() {
    let port = shared_port();
    let scale = MockScale::new("4711F336");
    let serve = |last: u8| {
        let scale = scale.clone();
        tokio::spawn(async move { scale.serve_dialog((host(last), port).into()).await })
    };
    let before = serve(20);
    let till = Till::start(|c| {
        c.scale = Some(ScaleConfig {
            tcp_address: format!("127.0.0.20:{port}"),
            price_digits: 5,
            check_values: vec![],
            weigh_timeout_ms: 2000,
        });
    })
    .await;
    before.abort();
    closed((host(20), port).into()).await;
    let _after = serve(60);
    do_get_scale_status(&till.state).await.unwrap();
    let device = till.offered("scale").await;
    assert_eq!(device.candidates[0].likeness, CandidateMatch::Unknown);
    let chosen = device.candidates[0].address.clone();
    do_use_network_device(&till.state, "scale".into(), chosen)
        .await
        .unwrap();
    till.at("scale", 60).await;
    assert!(do_get_scale_status(&till.state).await.unwrap().connected);
}

/// The configuration of an OPI terminal at `address`.
fn opi(address: String) -> PaymentTerminalConfig {
    PaymentTerminalConfig {
        kind: PaymentTerminalKind::CcvOpi,
        base_url: None,
        api_key_file: None,
        merchant_id: None,
        terminal_id: None,
        integrator_id: None,
        management_system_id: None,
        access_protocol: None,
        address: Some(address),
        device_port: Some(shared_port()),
        timeout_seconds: 30,
        accept_unvalidated_driver: true,
    }
}

/// An OPI terminal `id` at `at` whose last message is a payment.
async fn terminal(at: (Ipv4Addr, u16), id: &str) -> pos_eft_mock::Mock {
    let mock = pos_eft_mock::Mock::start_on(pos_eft_mock::Config {
        opi: at.into(),
        opi_device_port: 0,
        ..pos_eft_mock::Config::local()
    })
    .unwrap();
    mock.set_opi_terminal_id(id);
    let app = TestApp::new().await;
    app.use_admission_mock().await;
    app.login_as(MANAGER, UserRole::Admin);
    app.state.config.lock().unwrap().payment_terminal = Some(opi(format!("{}:{}", at.0, at.1)));
    let order = app.order_of(500);
    let paid = pos_engine::commands::eft::do_eft_pay(&app.state, order, 500)
        .await
        .unwrap();
    assert_eq!(paid.status, "approved");
    mock
}

#[tokio::test]
async fn the_payment_terminal_is_offered_by_its_terminal_id() {
    let port = shared_port();
    let mut before = terminal((host(20), port), "00000042").await;
    let app = TestApp::new().await;
    app.use_admission_mock().await;
    app.login_as(MANAGER, UserRole::Admin);
    app.state.config.lock().unwrap().payment_terminal = Some(opi(format!("127.0.0.20:{port}")));
    let order = app.order_of(700);
    // A payment tells the till which terminal it has.
    let paid = pos_engine::commands::eft::do_eft_pay(&app.state, order, 700)
        .await
        .unwrap();
    assert_eq!(paid.status, "approved");
    let till = Till::of(app).await;
    till.known_as("payment_terminal", "00000042").await;

    before.stop();
    closed((host(20), port).into()).await;
    let other = terminal((host(70), port), "00000077").await;
    let after = terminal((host(71), port), "00000042").await;
    let charged = after.payments().len() + other.payments().len();
    assert!(
        !do_check_payment_terminal(&till.state)
            .await
            .unwrap()
            .connected
    );
    // Offered as the same one, never followed without a person.
    let device = till.offered("payment_terminal").await;
    let same: Vec<_> = device
        .candidates
        .iter()
        .filter(|c| c.likeness == CandidateMatch::Same)
        .collect();
    assert_eq!(same.len(), 1);
    assert_eq!(same[0].host, "127.0.0.71");
    do_use_network_device(
        &till.state,
        "payment_terminal".into(),
        same[0].address.clone(),
    )
    .await
    .unwrap();
    till.at("payment_terminal", 71).await;
    assert_eq!(
        after.payments().len() + other.payments().len(),
        charged,
        "looking for a terminal charges nothing"
    );
}

/// The directory of the mock's TLS fixtures.
fn tls_dir(sub: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../pos-fdm-mock/fixtures/tls")
        .join(sub)
}

/// An FDM over HTTPS that wants the token `T0KEN` and counts its calls.
struct TlsFdm {
    task: tokio::task::JoinHandle<()>,
    calls: Arc<std::sync::atomic::AtomicUsize>,
}

impl TlsFdm {
    fn start(at: (Ipv4Addr, u16), id: &str) -> Self {
        let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let counted = Arc::clone(&calls);
        let router = pos_fdm_mock::app_with(pos_fdm_mock::Control {
            token: Some("T0KEN".into()),
            fdm_id: Some(id.into()),
            ..pos_fdm_mock::Control::default()
        })
        .layer(axum::middleware::from_fn(
            move |request, next: axum::middleware::Next| {
                counted.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                next.run(request)
            },
        ));
        let listener = std::net::TcpListener::bind(SocketAddr::from(at)).unwrap();
        let dir = tls_dir(&id.to_lowercase());
        let task = tokio::spawn(async move {
            pos_fdm_mock::tls::serve(
                listener,
                router,
                &dir,
                pos_fdm_mock::tls::ClientCert::Optional,
            )
            .await
            .unwrap();
        });
        Self { task, calls }
    }

    fn calls(&self) -> usize {
        self.calls.load(std::sync::atomic::Ordering::Relaxed)
    }
}

fn https_fdm(config: &mut PosConfig, url: String, token: &std::path::Path) {
    config.fdm_url = url;
    config.fdm_ca_file = Some(tls_dir("ca.crt").display().to_string());
    config.fdm_token_file = Some(token.display().to_string());
}

fn token_file() -> tempfile::NamedTempFile {
    let file = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(file.path(), "T0KEN\n").unwrap();
    file
}

#[tokio::test]
async fn an_fdm_with_a_certificate_is_followed_and_another_never_sees_the_token() {
    let port = shared_port();
    let token = token_file();
    let before = TlsFdm::start((host(20), port), "MCK00000001");
    let till = Till::start(|c| {
        https_fdm(
            c,
            format!("https://127.0.0.20:{port}/graphql"),
            token.path(),
        );
    })
    .await;
    assert!(till.fdm_answers().await);
    till.known_as("fdm", "MCK00000001").await;

    before.task.abort();
    closed((host(20), port).into()).await;
    let stranger = TlsFdm::start((host(80), port), "MCK00000002");
    assert!(!till.fdm_answers().await);
    // Time for a few rounds.
    tokio::time::sleep(Duration::from_secs(2)).await;
    let device = till.device("fdm");
    assert_eq!(device.state, NetworkDeviceState::Searching);
    assert_eq!(stranger.calls(), 0, "refused at its certificate");

    let after = TlsFdm::start((host(81), port), "MCK00000001");
    till.at("fdm", 81).await;
    assert!(after.calls() > 0);
    assert_eq!(stranger.calls(), 0);
    assert_eq!(
        till.config().fdm_url,
        format!("https://127.0.0.81:{port}/graphql")
    );
}

/// Cable and Wi-Fi on the same network: one FDM, two addresses.
#[tokio::test]
async fn an_fdm_with_two_addresses_is_followed_from_one_to_the_other() {
    let port = shared_port();
    let token = token_file();
    let before = TlsFdm::start((host(20), port), "MCK00000001");
    let till = Till::start(|c| {
        https_fdm(
            c,
            format!("https://127.0.0.20:{port}/graphql"),
            token.path(),
        );
    })
    .await;
    assert!(till.fdm_answers().await);
    till.known_as("fdm", "MCK00000001").await;

    let cable = TlsFdm::start((host(81), port), "MCK00000001");
    let _wifi = TlsFdm::start((host(82), port), "MCK00000001");
    before.task.abort();
    closed((host(20), port).into()).await;
    assert!(!till.fdm_answers().await);
    till.at("fdm", 81).await;

    cable.task.abort();
    closed((host(81), port).into()).await;
    assert!(!till.fdm_answers().await);
    till.at("fdm", 82).await;
    assert!(till.fdm_answers().await);
}

async fn http_fdm(at: (Ipv4Addr, u16), id: &str) -> tokio::task::JoinHandle<()> {
    let listener = tokio::net::TcpListener::bind(SocketAddr::from(at))
        .await
        .unwrap();
    let router = pos_fdm_mock::app_with(pos_fdm_mock::Control {
        fdm_id: Some(id.into()),
        ..pos_fdm_mock::Control::default()
    });
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() })
}

#[tokio::test]
async fn an_fdm_without_a_certificate_waits_for_a_person() {
    let port = shared_port();
    let before = http_fdm((host(20), port), "MCK00000001").await;
    let till = Till::start(|c| c.fdm_url = format!("http://127.0.0.20:{port}/graphql")).await;
    assert!(till.fdm_answers().await);
    till.known_as("fdm", "MCK00000001").await;

    before.abort();
    closed((host(20), port).into()).await;
    let _after = http_fdm((host(90), port), "MCK00000001").await;
    assert!(!till.fdm_answers().await);
    let device = till.offered("fdm").await;
    assert_eq!(device.candidates[0].likeness, CandidateMatch::Same);
    assert_eq!(device.candidates[0].host, "127.0.0.90");
    let chosen = device.candidates[0].address.clone();
    do_use_network_device(&till.state, "fdm".into(), chosen)
        .await
        .unwrap();
    till.at("fdm", 90).await;
    assert!(till.fdm_answers().await);
}

/// Answer every mDNS question with one FDM, from `ip` as the FDM would.
async fn announce(ip: Ipv4Addr, id: &str, port: u16, proto: &str) -> SocketAddr {
    fn name(out: &mut Vec<u8>, name: &str) {
        for label in name.split('.') {
            out.push(u8::try_from(label.len()).unwrap());
            out.extend_from_slice(label.as_bytes());
        }
        out.push(0);
    }
    fn record(out: &mut Vec<u8>, owner: &str, kind: u16, data: &[u8]) {
        name(out, owner);
        out.extend_from_slice(&kind.to_be_bytes());
        out.extend_from_slice(&1u16.to_be_bytes());
        out.extend_from_slice(&10u32.to_be_bytes());
        out.extend_from_slice(&u16::try_from(data.len()).unwrap().to_be_bytes());
        out.extend_from_slice(data);
    }
    let service = "_pili-fdm._tcp.local";
    let instance = format!("{id}.{service}");
    let target = format!("{}.local", id.to_lowercase());
    let mut answer = vec![0, 0, 0x84, 0, 0, 0, 0, 4, 0, 0, 0, 0];
    let mut data = Vec::new();
    name(&mut data, &instance);
    record(&mut answer, service, 12, &data);
    let mut data = vec![0, 0, 0, 0];
    data.extend_from_slice(&port.to_be_bytes());
    name(&mut data, &target);
    record(&mut answer, &instance, 33, &data);
    let mut data = Vec::new();
    for text in [
        "txtvers=1",
        &format!("id={id}"),
        "path=/graphql",
        &format!("proto={proto}"),
    ] {
        data.push(u8::try_from(text.len()).unwrap());
        data.extend_from_slice(text.as_bytes());
    }
    record(&mut answer, &instance, 16, &data);
    record(&mut answer, &target, 1, &ip.octets());

    let socket = tokio::net::UdpSocket::bind((ip, 0)).await.unwrap();
    let at = socket.local_addr().unwrap();
    tokio::spawn(async move {
        let mut buffer = [0u8; 512];
        while let Ok((_, from)) = socket.recv_from(&mut buffer).await {
            let _ = socket.send_to(&answer, from).await;
        }
    });
    at
}

#[tokio::test]
async fn a_new_till_lists_the_fdm_that_announces_itself() {
    let port = shared_port();
    let token = token_file();
    let _fdm = TlsFdm::start((host(1), port), "MCK00000001");
    let till = Till::start(|c| {
        https_fdm(c, "https://auto/graphql".into(), token.path());
        // Says that the shop's network is loopback.
        c.printer_address = Some(format!("127.0.0.20:{port}"));
    })
    .await;
    *till.state.network.mdns_group.lock().unwrap() =
        announce(host(1), "MCK00000001", port, "https").await;
    assert!(!till.fdm_answers().await);
    let device = till.offered("fdm").await;
    assert_eq!(device.host, None);
    assert_eq!(device.candidates[0].id.as_deref(), Some("MCK00000001"));
    let chosen = device.candidates[0].address.clone();
    do_use_network_device(&till.state, "fdm".into(), chosen)
        .await
        .unwrap();
    till.at("fdm", 1).await;
    assert!(till.fdm_answers().await);
}

#[tokio::test]
async fn a_name_the_certificate_does_not_bear_out_is_not_listed() {
    let port = shared_port();
    let token = token_file();
    let fdm = TlsFdm::start((host(1), port), "MCK00000002");
    let till = Till::start(|c| {
        https_fdm(c, "https://auto/graphql".into(), token.path());
        // Says that the shop's network is loopback.
        c.printer_address = Some(format!("127.0.0.20:{port}"));
    })
    .await;
    *till.state.network.mdns_group.lock().unwrap() =
        announce(host(1), "MCK00000001", port, "https").await;
    assert!(!till.fdm_answers().await);
    tokio::time::sleep(Duration::from_secs(4)).await;
    assert_eq!(till.device("fdm").candidates, []);
    assert_eq!(fdm.calls(), 0);
}

#[tokio::test]
async fn the_address_found_is_kept_until_pos_json_changes() {
    let port = shared_port();
    let before = printer((host(20), port), "KEEP001").await;
    let configured = format!("127.0.0.20:{port}");
    let till = Till::start(|c| c.printer_address = Some(configured.clone())).await;
    till.check_printers().await;
    till.known_as("printer", "KEEP001").await;
    unplug(&before, (host(20), port)).await;
    printer((host(31), port), "KEEP001").await;
    till.check_printers().await;
    till.at("printer", 31).await;

    let after_start = |in_pos_json: &str| {
        let mut config = till.config();
        config.printer_address = Some(in_pos_json.into());
        network_devices::apply(&mut config, &till.state.db.lock().unwrap());
        config.printer_address.unwrap()
    };
    assert_eq!(after_start(&configured), format!("127.0.0.31:{port}"));
    assert_eq!(after_start("192.168.1.9:9100"), "192.168.1.9:9100");
}
