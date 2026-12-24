//! A till that follows the protocol for a few tables, and a TCP proxy in
//! front of it that can cut a connection before or after a request counts.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::net::{Ipv4Addr, SocketAddr};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use axum::Router;
use axum::body::Bytes;
use axum::extract::{ConnectInfo, State};
use axum::http::{HeaderMap, Method, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use pos_lan_types::*;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use serde::Serialize;
use sha2::{Digest, Sha256};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{broadcast, watch};

pub(crate) const SECRET: [u8; 16] = [7; 16];
pub(crate) const DEVICE_TOKEN: &str = "device-token-very-secret";
pub(crate) const SESSION_TOKEN: &str = "session-token-very-secret";
pub(crate) const PIN: &str = "482913";
pub(crate) const TICKET: &[u8] = b"\x1b@TICKET TVA\n";
/// The order that is open on table 4 from the start: 10,00.
pub(crate) const ORDER: i64 = 104;

/// What happens to the next request on a route.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Fault {
    /// The till never gets it.
    LoseRequest,
    /// The till does it, the answer is lost.
    LoseReply,
    /// The till does it, the answer takes half a second.
    Slow,
    Refuse(&'static str),
    Redirect,
}

#[derive(Debug, Clone)]
pub(crate) struct Seen {
    pub(crate) route: String,
    pub(crate) query: String,
    pub(crate) token: Option<String>,
    pub(crate) session: Option<String>,
    pub(crate) proto: Option<String>,
    pub(crate) body: serde_json::Value,
}

#[derive(Debug, Clone)]
pub(crate) struct Order {
    pub(crate) id: i64,
    pub(crate) lines: Vec<OrderLineView>,
    pub(crate) unregistered: bool,
    /// The signed sale.
    pub(crate) event: Option<i64>,
}

impl Order {
    pub(crate) fn total(&self) -> i64 {
        self.lines.iter().map(|l| l.total_cents).sum()
    }
}

#[derive(Debug, Clone)]
pub(crate) struct Payment {
    pub(crate) order: i64,
    pub(crate) amount: i64,
    pub(crate) status: PaymentStatus,
}

/// What the till knows, for the test to read and change.
#[derive(Debug, Default)]
#[expect(clippy::struct_excessive_bools, reason = "independent switches")]
pub(crate) struct Data {
    pub(crate) seen: Vec<Seen>,
    pub(crate) faults: VecDeque<(&'static str, Fault)>,
    pub(crate) orders: BTreeMap<i32, Order>,
    pub(crate) sends: HashMap<String, SendReply>,
    pub(crate) payments: HashMap<String, Payment>,
    pub(crate) printed: Vec<i64>,
    /// The originals this device reserved.
    pub(crate) claimed: std::collections::BTreeSet<i64>,
    /// The till's own printer is at it.
    pub(crate) till_prints: bool,
    pub(crate) pre_bills: HashMap<String, PreBillReply>,
    pub(crate) sales: i64,
    pub(crate) fdm_down: bool,
    pub(crate) provider: Option<Provider>,
    pub(crate) revoked: bool,
    pub(crate) session_dead: bool,
    pub(crate) menu_rev: u32,
    pub(crate) tables_rev: u32,
    pub(crate) sold_out: bool,
    /// The sale of the next result, instead of the real one.
    pub(crate) sale: Option<SaleState>,
}

pub(crate) struct Till {
    data: Mutex<Data>,
    changed: watch::Sender<()>,
    pub(crate) port: u16,
    pub(crate) fingerprint: String,
    /// Cuts one connection of the proxy, by its address towards the till, or
    /// all of them.
    cut: broadcast::Sender<Option<SocketAddr>>,
    offline: AtomicBool,
}

pub(crate) struct Identity {
    pub(crate) cert: CertificateDer<'static>,
    key: PrivateKeyDer<'static>,
}

impl Identity {
    pub(crate) fn new() -> Self {
        let made = rcgen::generate_simple_self_signed(vec!["pili-pos".to_owned()]).unwrap();
        Self {
            cert: made.cert.der().clone(),
            key: PrivatePkcs8KeyDer::from(made.signing_key.serialize_der()).into(),
        }
    }

    pub(crate) fn fingerprint(&self) -> String {
        hex::encode(Sha256::digest(&self.cert))
    }

    /// `cert` presented with this identity's key.
    pub(crate) fn server_config(
        &self,
        cert: &CertificateDer<'static>,
        versions: &[&'static rustls::SupportedProtocolVersion],
    ) -> rustls::ServerConfig {
        #[derive(Debug)]
        struct Always(Arc<rustls::sign::CertifiedKey>);
        impl rustls::server::ResolvesServerCert for Always {
            fn resolve(
                &self,
                _: rustls::server::ClientHello<'_>,
            ) -> Option<Arc<rustls::sign::CertifiedKey>> {
                Some(Arc::clone(&self.0))
            }
        }
        let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
        let key = provider
            .key_provider
            .load_private_key(self.key.clone_key())
            .unwrap();
        let certified = rustls::sign::CertifiedKey::new(vec![cert.clone()], key);
        rustls::ServerConfig::builder_with_provider(provider)
            .with_protocol_versions(versions)
            .unwrap()
            .with_no_client_auth()
            .with_cert_resolver(Arc::new(Always(Arc::new(certified))))
    }
}

impl Till {
    pub(crate) async fn start() -> Arc<Self> {
        let identity = Identity::new();
        let config = identity.server_config(&identity.cert, &[&rustls::version::TLS13]);
        Self::start_with(config, identity.fingerprint()).await
    }

    pub(crate) async fn start_with(config: rustls::ServerConfig, fingerprint: String) -> Arc<Self> {
        let listener = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        listener.set_nonblocking(true).unwrap();
        let behind = listener.local_addr().unwrap();
        let front = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let mut data = Data {
            provider: Some(Provider::Simulator),
            menu_rev: 1,
            tables_rev: 1,
            ..Data::default()
        };
        data.orders.insert(
            4,
            Order {
                id: ORDER,
                lines: vec![line(1, 1, 1000)],
                unregistered: false,
                event: None,
            },
        );
        let till = Arc::new(Self {
            data: Mutex::new(data),
            changed: watch::Sender::new(()),
            port: front.local_addr().unwrap().port(),
            fingerprint,
            cut: broadcast::Sender::new(64),
            offline: AtomicBool::new(false),
        });
        tokio::spawn(proxy(Arc::clone(&till), front, behind));
        let app = Router::new()
            .fallback(handle)
            .with_state(Arc::clone(&till))
            .into_make_service_with_connect_info::<SocketAddr>();
        let config = axum_server::tls_rustls::RustlsConfig::from_config(Arc::new(config));
        tokio::spawn(axum_server::from_tcp_rustls(listener, config).serve(app));
        till
    }

    pub(crate) fn data(&self) -> MutexGuard<'_, Data> {
        self.data.lock().unwrap()
    }

    pub(crate) fn qr(&self) -> String {
        self.qr_at(&["127.0.0.1"])
    }

    pub(crate) fn qr_at(&self, addresses: &[&str]) -> String {
        PairingCode {
            v: PROTOCOL,
            addresses: addresses.iter().map(|a| (*a).to_owned()).collect(),
            port: self.port,
            fingerprint: self.fingerprint.clone(),
            secret: encode_token(&SECRET),
            till_name: "Caisse 1".to_owned(),
        }
        .encode()
    }

    /// The next request on `route` meets `fault`.
    pub(crate) fn fault(&self, route: &'static str, fault: Fault) {
        self.data().faults.push_back((route, fault));
    }

    /// The requests on `route` so far.
    pub(crate) fn seen(&self, route: &str) -> Vec<Seen> {
        let data = self.data();
        data.seen
            .iter()
            .filter(|s| s.route == route)
            .cloned()
            .collect()
    }

    pub(crate) fn go_offline(&self) {
        self.offline.store(true, Ordering::SeqCst);
        let _ = self.cut.send(None);
    }

    pub(crate) fn go_online(&self) {
        self.offline.store(false, Ordering::SeqCst);
    }

    /// Something changed: the long-poll answers.
    pub(crate) fn touch(&self, change: impl FnOnce(&mut Data)) {
        change(&mut self.data());
        self.changed.send_replace(());
    }
}

async fn proxy(till: Arc<Till>, front: TcpListener, behind: SocketAddr) {
    while let Ok((mut client, _)) = front.accept().await {
        // Before the check: a cut in between must reach this connection.
        let mut cut = till.cut.subscribe();
        if till.offline.load(Ordering::SeqCst) {
            continue;
        }
        tokio::spawn(async move {
            let mut server = TcpStream::connect(behind).await.unwrap();
            let own = server.local_addr().unwrap();
            let is_cut = async {
                while !matches!(cut.recv().await, Ok(at) if at.is_none_or(|at| at == own)) {}
            };
            tokio::select! {
                _ = tokio::io::copy_bidirectional(&mut client, &mut server) => {}
                () = is_cut => {}
            }
        });
    }
}

pub(crate) fn line(id: i64, quantity: i32, total_cents: i64) -> OrderLineView {
    OrderLineView {
        line_id: id,
        product_id: 1,
        name: "Ramen".to_owned(),
        quantity,
        options: Vec::new(),
        note: None,
        total_cents,
    }
}

fn names(name: &str) -> Names {
    Names {
        name: name.to_owned(),
        fr: None,
        zh: None,
    }
}

/// Ramen 10,00 with one broth out of two (the second +1,50) and up to two
/// eggs at 1,00; Tea 3,00.
fn menu(data: &Data) -> MenuReply {
    let option = |id, name, price_cents| OptionItem {
        id,
        names: names(name),
        price_cents,
    };
    MenuReply {
        menu_rev: data.menu_rev.to_string(),
        categories: vec![MenuCategory {
            id: 1,
            names: names("Plats"),
            color: None,
            products: vec![
                MenuProduct {
                    id: 1,
                    names: names("Ramen"),
                    code: Some("R1".to_owned()),
                    price_cents: 1000,
                    sold_out: false,
                    groups: vec![
                        OptionGroup {
                            id: 1,
                            names: names("Bouillon"),
                            min: 1,
                            max: Some(1),
                            options: vec![option(11, "Miso", 0), option(12, "Tonkotsu", 150)],
                        },
                        OptionGroup {
                            id: 2,
                            names: names("Extra"),
                            min: 0,
                            max: Some(2),
                            options: vec![option(21, "Oeuf", 100)],
                        },
                    ],
                },
                MenuProduct {
                    id: 2,
                    names: names("The"),
                    code: None,
                    price_cents: 300,
                    sold_out: data.sold_out,
                    groups: Vec::new(),
                },
            ],
        }],
        quick_notes: vec![names("Sans sel")],
    }
}

impl Data {
    fn card(&self, table: i32) -> TableCard {
        let order = self.orders.get(&table).filter(|o| o.event.is_none());
        TableCard {
            number: table,
            label: format!("A-{table}"),
            zone: None,
            order_id: order.map(|o| o.id),
            total_cents: order.map_or(0, Order::total),
            line_count: 0,
            opened_at: None,
            opened_by_initial: None,
            pre_bill_printed: false,
            busy: None,
        }
    }

    fn paid(&self, order: i64) -> i64 {
        self.payments
            .values()
            .filter(|p| p.order == order && p.status == PaymentStatus::Approved)
            .map(|p| p.amount)
            .sum()
    }

    fn view(&self, table: i32) -> Option<OrderView> {
        let order = self.orders.get(&table).filter(|o| o.event.is_none())?;
        let paid_cents = self.paid(order.id);
        Some(OrderView {
            order_id: order.id,
            table_number: table,
            label: format!("A-{table}"),
            lines: order.lines.clone(),
            total_cents: order.total(),
            paid_cents,
            due_cents: order.total() - paid_cents,
            unregistered: order.unregistered,
        })
    }

    fn table_of(&self, order: i64) -> i32 {
        *self.orders.iter().find(|(_, o)| o.id == order).unwrap().0
    }

    fn send(&mut self, request: SendRequest) -> SendReply {
        if let Some(reply) = self.sends.get(&request.request_id) {
            return reply.clone();
        }
        let table = request.table_number;
        let fdm_down = self.fdm_down;
        let order = self.orders.entry(table).or_insert_with(|| Order {
            id: 100 + i64::from(table),
            lines: Vec::new(),
            unregistered: false,
            event: None,
        });
        for new in request.lines {
            let id = i64::try_from(order.lines.len()).unwrap() + 1;
            order
                .lines
                .push(line(id, new.quantity, 1000 * i64::from(new.quantity)));
        }
        order.unregistered = fdm_down;
        self.tables_rev += 1;
        let reply = SendReply {
            order: self.view(table).unwrap(),
            registered: if fdm_down {
                Registration::Pending {
                    code: ErrorBody::new(codes::FDM).with("detail", "FDM down"),
                }
            } else {
                Registration::Signed
            },
            kitchen_slip: SlipState::Printed,
        };
        self.sends.insert(request.request_id, reply.clone());
        reply
    }

    fn intent(&mut self, request: &IntentRequest) -> Result<IntentReply, ErrorBody> {
        let provider = self.provider.unwrap_or(Provider::None);
        if provider == Provider::None {
            return Err(ErrorBody::new(codes::PAYMENT_DISABLED));
        }
        let known = self.payments.get(&request.reference);
        if known.is_some_and(|p| p.status == PaymentStatus::NotSent) {
            return Err(ErrorBody::new(codes::PAYMENT_VOID));
        }
        if known.is_none() {
            if self
                .payments
                .values()
                .any(|p| p.status == PaymentStatus::Sent)
            {
                return Err(ErrorBody::new(codes::DEVICE_PAYMENT_OPEN));
            }
            let due = self
                .view(self.table_of(request.order_id))
                .unwrap()
                .due_cents;
            if due != request.expected_cents {
                return Err(ErrorBody::new(codes::AMOUNT_CHANGED).with("amount", due));
            }
            let payment = Payment {
                order: request.order_id,
                amount: due,
                status: PaymentStatus::Sent,
            };
            self.payments.insert(request.reference.clone(), payment);
        }
        Ok(IntentReply {
            reference: request.reference.clone(),
            amount_cents: request.expected_cents,
            payment: PaymentSetup {
                provider,
                accept_unvalidated: false,
            },
            language: "fr".to_owned(),
        })
    }

    fn payment(&self, reference: &str) -> Result<PaymentReply, ErrorBody> {
        let payment = self
            .payments
            .get(reference)
            .ok_or_else(|| ErrorBody::new(codes::NOT_FOUND))?;
        let order = self
            .orders
            .values()
            .find(|o| o.id == payment.order)
            .unwrap();
        let sale = match (payment.status, order.event) {
            (PaymentStatus::Approved, Some(event_id)) => SaleState::Signed {
                event_id,
                ticket: Document::from_escpos(TICKET),
                already_printed: self.printed.contains(&event_id),
            },
            (PaymentStatus::Approved, None) if self.fdm_down => SaleState::Pending {
                code: ErrorBody::new(codes::FDM),
            },
            (PaymentStatus::Approved, None) => SaleState::Remaining {
                due_cents: order.total() - self.paid(order.id),
            },
            _ => SaleState::NotNeeded,
        };
        Ok(PaymentReply {
            reference: reference.to_owned(),
            status: payment.status,
            amount_cents: payment.amount,
            sale,
        })
    }

    fn result(&mut self, reference: &str, result: &CardResult) -> Result<PaymentReply, ErrorBody> {
        if !self.payments.contains_key(reference) && matches!(result, CardResult::NotSent { .. }) {
            // The tombstone of the plan, section 3, rule 2.
            let void = Payment {
                order: ORDER,
                amount: 1,
                status: PaymentStatus::NotSent,
            };
            self.payments.insert(reference.to_owned(), void);
        }
        let payment = self
            .payments
            .get_mut(reference)
            .ok_or_else(|| ErrorBody::new(codes::NOT_FOUND))?;
        if matches!(payment.status, PaymentStatus::Sent | PaymentStatus::Unknown) {
            payment.status = match result {
                CardResult::Approved { .. } => PaymentStatus::Approved,
                CardResult::Declined { .. } => PaymentStatus::Declined,
                CardResult::Cancelled => PaymentStatus::Cancelled,
                CardResult::NotSent { .. } => PaymentStatus::NotSent,
                CardResult::Unknown { .. } => PaymentStatus::Unknown,
            };
        }
        let (status, order) = (payment.status, payment.order);
        if status == PaymentStatus::Approved {
            self.settle(order);
        }
        let mut reply = self.payment(reference)?;
        if let Some(sale) = self.sale.clone() {
            reply.sale = sale;
        }
        Ok(reply)
    }

    /// Sign the sale once it is paid.
    pub(crate) fn settle(&mut self, order: i64) {
        let paid = self.paid(order);
        let fdm_down = self.fdm_down;
        let order = self.orders.values_mut().find(|o| o.id == order).unwrap();
        if order.event.is_none() && paid == order.total() && !fdm_down {
            self.sales += 1;
            order.event = Some(900 + self.sales);
        }
    }

    fn pre_bill(&mut self, order: i64, request: PreBillRequest) -> PreBillReply {
        let order = self.view(self.table_of(order)).unwrap();
        self.pre_bills
            .entry(request.request_id)
            .or_insert_with(|| PreBillReply {
                document: Document::from_escpos(b"ADDITION"),
                kitchen_slip: SlipState::NoPrinter,
                order,
            })
            .clone()
    }
}

fn reply(value: &impl Serialize) -> Response {
    let json = [(header::CONTENT_TYPE, "application/json")];
    (json, serde_json::to_vec(value).unwrap()).into_response()
}

fn refuse(error: &ErrorBody) -> Response {
    let status = codes::http_status(&error.code).unwrap_or(409);
    let status = StatusCode::from_u16(status).unwrap();
    (status, reply(error)).into_response()
}

fn text(headers: &HeaderMap, name: &str) -> Option<String> {
    Some(headers.get(name)?.to_str().unwrap().to_owned())
}

/// `/payments/abc/result` is the route `POST /payments/*/result`.
fn route(method: &Method, path: &[&str]) -> String {
    let mut path = path.to_vec();
    if matches!(
        path[0],
        "tables" | "orders" | "payments" | "tickets" | "requests"
    ) && path.len() > 1
        && path[1] != "send"
    {
        path[1] = "*";
    }
    format!("{method} /{}", path.join("/"))
}

async fn handle(
    State(till): State<Arc<Till>>,
    ConnectInfo(from): ConnectInfo<SocketAddr>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let path: Vec<&str> = uri
        .path()
        .strip_prefix("/v1/")
        .unwrap()
        .split('/')
        .collect();
    let route = route(&method, &path);
    let seen = Seen {
        route: route.clone(),
        query: uri.query().unwrap_or_default().to_owned(),
        token: text(&headers, "authorization"),
        session: text(&headers, HEADER_SESSION),
        proto: text(&headers, HEADER_PROTO),
        body: serde_json::from_slice(&body).unwrap_or_default(),
    };
    let fault = {
        let mut data = till.data();
        data.seen.push(seen.clone());
        let at = data.faults.iter().position(|(r, _)| *r == route);
        at.and_then(|at| data.faults.remove(at)).map(|(_, f)| f)
    };
    match fault {
        Some(Fault::LoseRequest) => {
            return lose(&till, from).await;
        }
        Some(Fault::Refuse(code)) => return refuse(&ErrorBody::new(code)),
        Some(Fault::Redirect) => {
            let to = [(header::LOCATION, "/v1/redirected")];
            return (StatusCode::TEMPORARY_REDIRECT, to).into_response();
        }
        Some(Fault::LoseReply | Fault::Slow) | None => {}
    }
    if route == "GET /changes" {
        return changes(&till, &seen).await;
    }
    let response = answer(&till, &route, &path, &seen).unwrap_or_else(|e| refuse(&e));
    if fault == Some(Fault::LoseReply) {
        return lose(&till, from).await;
    }
    if fault == Some(Fault::Slow) {
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    response
}

/// Cut the connection and never answer: a reply could overtake the cut.
async fn lose(till: &Till, from: SocketAddr) -> Response {
    let _ = till.cut.send(Some(from));
    std::future::pending().await
}

fn check_device(data: &Data, seen: &Seen) -> Result<(), ErrorBody> {
    if data.revoked || seen.token.as_deref() != Some(&format!("Bearer {DEVICE_TOKEN}")) {
        return Err(ErrorBody::new(codes::DEVICE_UNKNOWN));
    }
    Ok(())
}

async fn changes(till: &Till, seen: &Seen) -> Response {
    let mut changed = till.changed.subscribe();
    let reply_now = || {
        let data = till.data();
        check_device(&data, seen)?;
        Ok::<_, ErrorBody>(ChangesReply {
            tables_rev: data.tables_rev.to_string(),
            menu_rev: data.menu_rev.to_string(),
            server_time: "2026-12-24T12:00:00Z".to_owned(),
            fdm_connected: !data.fdm_down,
            training: false,
        })
    };
    let is_new = |now: &ChangesReply| {
        seen.query != format!("tables={}&menu={}", now.tables_rev, now.menu_rev)
    };
    if reply_now().is_ok_and(|now| !is_new(&now)) {
        let _ = tokio::time::timeout(Duration::from_secs(1), changed.changed()).await;
    }
    reply_now().map_or_else(|e| refuse(&e), |now| reply(&now))
}

fn answer(till: &Till, route: &str, path: &[&str], seen: &Seen) -> Result<Response, ErrorBody> {
    fn read<T: serde::de::DeserializeOwned>(seen: &Seen) -> T {
        serde_json::from_value(seen.body.clone()).unwrap()
    }
    let id = |at: usize| path[at].parse::<i64>().unwrap();
    let mut data = till.data();
    if route == "POST /pair" {
        let request: PairRequest = read(seen);
        if request.secret != encode_token(&SECRET) {
            return Err(ErrorBody::new(codes::PAIRING_INVALID));
        }
        data.revoked = false;
        return Ok(reply(&PairReply {
            device_id: 1,
            device_token: DEVICE_TOKEN.to_owned(),
            device_name: "Terminal 1".to_owned(),
            till_name: "Caisse 1".to_owned(),
        }));
    }
    check_device(&data, seen)?;
    let user_routes = [
        "GET /menu",
        "GET /tables",
        "GET /tables/*/order",
        "POST /orders/send",
        "POST /orders/*/pre-bill",
        "POST /payments",
        "POST /logout",
    ];
    if user_routes.contains(&route)
        && (data.session_dead || seen.session.as_deref() != Some(SESSION_TOKEN))
    {
        return Err(ErrorBody::new(codes::SESSION_EXPIRED));
    }
    Ok(match route {
        "GET /status" => reply(&StatusReply {
            server_time: "2026-12-24T12:00:00Z".to_owned(),
            till_name: "Caisse 1".to_owned(),
            training: false,
            fdm_connected: true,
            payment: PaymentSetup {
                provider: data.provider.unwrap_or(Provider::None),
                accept_unvalidated: false,
            },
        }),
        "GET /staff" => reply(&StaffReply {
            staff: vec![StaffMember {
                staff_id: "s1".to_owned(),
                name: "Alex".to_owned(),
                role: StaffRole::Cashier,
            }],
        }),
        "POST /login" => {
            let request: LoginRequest = read(seen);
            if request.pin != PIN {
                return Err(ErrorBody::new("pin_wrong"));
            }
            data.session_dead = false;
            reply(&LoginReply {
                session_token: SESSION_TOKEN.to_owned(),
                name: "Alex".to_owned(),
                role: StaffRole::Cashier,
                can_charge: true,
                idle_lock_seconds: 300,
            })
        }
        "POST /logout" => reply(&Ack {}),
        "GET /menu" => reply(&menu(&data)),
        "GET /tables" => reply(&TablesReply {
            tables_rev: data.tables_rev.to_string(),
            zones: Vec::new(),
            tables: [4, 7].map(|n| data.card(n)).to_vec(),
        }),
        "GET /tables/*/order" => {
            let table = path[1].parse().unwrap();
            reply(&TableOrderReply {
                table: data.card(table),
                order: data.view(table),
            })
        }
        "POST /orders/send" => reply(&data.send(read(seen))),
        "GET /requests/*" => reply(&RequestStatusReply {
            state: if data.sends.contains_key(path[1]) {
                RequestState::Done
            } else {
                RequestState::Unknown
            },
        }),
        "POST /orders/*/pre-bill" => reply(&data.pre_bill(id(1), read(seen))),
        "POST /payments" => reply(&data.intent(&read(seen))?),
        "GET /payments/*" => reply(&data.payment(path[1])?),
        "POST /payments/*/result" => {
            let request: ResultRequest = read(seen);
            reply(&data.result(path[1], &request.result)?)
        }
        "POST /tickets/*/claim" => {
            if data.till_prints {
                return Err(ErrorBody::new(codes::HANDHELD_TICKET_CLAIMED));
            }
            let already_printed = data.printed.contains(&id(1));
            if !already_printed {
                data.claimed.insert(id(1));
            }
            reply(&TicketClaimReply { already_printed })
        }
        "POST /tickets/*/release" => {
            data.claimed.remove(&id(1));
            reply(&Ack {})
        }
        "POST /tickets/*/printed" => {
            data.printed.push(id(1));
            reply(&Ack {})
        }
        _ => return Err(ErrorBody::new(codes::NOT_FOUND)),
    })
}
