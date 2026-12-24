//! The network between the handheld and the till: it ends the client's TLS
//! with its own certificate, so that it knows which request it loses, and
//! asks the real server over another pinned connection.

use std::collections::VecDeque;
use std::net::{Ipv4Addr, SocketAddr};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use axum::Router;
use axum::body::{Body, Bytes, to_bytes};
use axum::extract::{ConnectInfo, Request, State};
use axum::http::header::{CONTENT_LENGTH, HOST};
use axum::http::{HeaderMap, Method, StatusCode};
use axum::response::Response;
use pos_lan::types::PairingCode;
use rustls::pki_types::{PrivateKeyDer, PrivatePkcs8KeyDer};
use sha2::{Digest, Sha256};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::broadcast;

use crate::till::Till;

/// What happens to the next request on a route.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Fault {
    /// The till never gets it.
    LoseRequest,
    /// The till does it, the answer is lost.
    LoseReply,
    /// The connection is gone while the till is still doing it.
    CutWhileWorking,
    /// The till gets it twice at the same time.
    Twice,
    /// Lost for the client; the till gets it at [`Proxy::deliver`].
    Late,
}

#[derive(Clone)]
struct Sent {
    route: String,
    query: String,
    method: Method,
    path: String,
    headers: HeaderMap,
    body: Bytes,
}

type Answer = (StatusCode, Bytes);

pub(crate) struct Proxy {
    http: reqwest::Client,
    till_port: u16,
    port: u16,
    fingerprint: String,
    faults: Mutex<VecDeque<(&'static str, Fault)>>,
    seen: Mutex<Vec<Sent>>,
    late: Mutex<Vec<Sent>>,
    offline: AtomicBool,
    /// Cuts one connection, by its address towards the TLS end, or all.
    cut: broadcast::Sender<Option<SocketAddr>>,
}

/// The till's own certificate, from its data directory.
fn certificate(till: &Till) -> reqwest::Certificate {
    let text = std::fs::read_to_string(till.data_dir().join("handheld/identity.pem")).unwrap();
    let at = text.find("-----BEGIN CERTIFICATE-----").unwrap();
    reqwest::Certificate::from_pem(&text.as_bytes()[at..]).unwrap()
}

impl Proxy {
    pub(crate) async fn start(till: &Till, till_port: u16) -> Arc<Self> {
        let http = reqwest::Client::builder()
            .tls_certs_only([certificate(till)])
            .no_proxy()
            .retry(reqwest::retry::never())
            .resolve("pili-pos", (Ipv4Addr::LOCALHOST, till_port).into())
            .build()
            .unwrap();
        let made = rcgen::generate_simple_self_signed(vec!["proxy".to_owned()]).unwrap();
        let key = PrivateKeyDer::from(PrivatePkcs8KeyDer::from(made.signing_key.serialize_der()));
        let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
        let tls = rustls::ServerConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(vec![made.cert.der().clone()], key)
            .unwrap();

        let listener = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        listener.set_nonblocking(true).unwrap();
        let behind = listener.local_addr().unwrap();
        let front = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let proxy = Arc::new(Self {
            http,
            till_port,
            port: front.local_addr().unwrap().port(),
            fingerprint: hex::encode(Sha256::digest(made.cert.der())),
            faults: Mutex::default(),
            seen: Mutex::default(),
            late: Mutex::default(),
            offline: AtomicBool::new(false),
            cut: broadcast::Sender::new(64),
        });
        tokio::spawn(connections(Arc::clone(&proxy), front, behind));
        let app = Router::new()
            .fallback(handle)
            .with_state(Arc::clone(&proxy))
            .into_make_service_with_connect_info::<SocketAddr>();
        let tls = axum_server::tls_rustls::RustlsConfig::from_config(Arc::new(tls));
        tokio::spawn(axum_server::from_tcp_rustls(listener, tls).serve(app));
        proxy
    }

    /// The QR code of the till, leading here.
    pub(crate) fn qr(&self, code: &PairingCode) -> String {
        let mut code = code.clone();
        code.addresses = vec![Ipv4Addr::LOCALHOST.to_string()];
        code.port = self.port;
        code.fingerprint.clone_from(&self.fingerprint);
        code.encode()
    }

    /// The faults of one route come true one after the other.
    pub(crate) fn fault(&self, route: &'static str, fault: Fault) {
        self.faults.lock().unwrap().push_back((route, fault));
    }

    /// The queries of the requests on `route` so far.
    pub(crate) fn seen(&self, route: &str) -> Vec<String> {
        let seen = self.seen.lock().unwrap();
        let on_route = seen.iter().filter(|sent| sent.route == route);
        on_route.map(|sent| sent.query.clone()).collect()
    }

    pub(crate) fn go_offline(&self) {
        self.offline.store(true, Ordering::SeqCst);
        let _ = self.cut.send(None);
    }

    pub(crate) fn go_online(&self) {
        self.offline.store(false, Ordering::SeqCst);
    }

    /// The late requests reach the till; its answers, for nobody.
    pub(crate) async fn deliver(&self) -> Vec<(StatusCode, String)> {
        let late = std::mem::take(&mut *self.late.lock().unwrap());
        let mut answers = Vec::new();
        for sent in late {
            let (status, body) = self.forward(&sent).await.unwrap();
            answers.push((status, String::from_utf8(body.to_vec()).unwrap()));
        }
        answers
    }

    /// `None` when the till does not answer.
    async fn forward(&self, sent: &Sent) -> Option<Answer> {
        let url = format!("https://pili-pos:{}{}", self.till_port, sent.path);
        let request = self
            .http
            .request(sent.method.clone(), url)
            .headers(sent.headers.clone())
            .body(sent.body.clone());
        let response = request.send().await.ok()?;
        Some((response.status(), response.bytes().await.ok()?))
    }

    fn take_fault(&self, route: &str) -> Option<Fault> {
        let mut faults = self.faults.lock().unwrap();
        let at = faults.iter().position(|(r, _)| *r == route)?;
        faults.remove(at).map(|(_, fault)| fault)
    }

    /// Cut the connection and never answer: a reply could overtake the cut.
    async fn lose(&self, from: SocketAddr) -> Response {
        let _ = self.cut.send(Some(from));
        std::future::pending().await
    }
}

/// `POST /v1/payments/7d9f…/result` as `payments/*/result`.
fn route(path: &str) -> String {
    let parts = path.trim_start_matches("/v1/").split('/');
    let is_id = |part: &str| part.bytes().any(|b| b.is_ascii_digit());
    let parts: Vec<&str> = parts.map(|p| if is_id(p) { "*" } else { p }).collect();
    parts.join("/")
}

async fn connections(proxy: Arc<Proxy>, front: TcpListener, behind: SocketAddr) {
    while let Ok((mut client, _)) = front.accept().await {
        // Before the check: a cut in between must reach this connection.
        let mut cut = proxy.cut.subscribe();
        if proxy.offline.load(Ordering::SeqCst) {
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

async fn handle(
    State(proxy): State<Arc<Proxy>>,
    ConnectInfo(from): ConnectInfo<SocketAddr>,
    request: Request,
) -> Response {
    let (mut parts, body) = request.into_parts();
    parts.headers.remove(HOST);
    parts.headers.remove(CONTENT_LENGTH);
    let sent = Sent {
        route: route(parts.uri.path()),
        query: parts.uri.query().unwrap_or_default().to_owned(),
        method: parts.method,
        path: parts.uri.to_string(),
        headers: parts.headers,
        body: to_bytes(body, 1 << 20).await.unwrap(),
    };
    proxy.seen.lock().unwrap().push(sent.clone());
    let fault = proxy.take_fault(&sent.route);
    match fault {
        Some(Fault::LoseRequest) => return proxy.lose(from).await,
        Some(Fault::Late) => {
            proxy.late.lock().unwrap().push(sent);
            return proxy.lose(from).await;
        }
        Some(Fault::CutWhileWorking) => {
            let till = Arc::clone(&proxy);
            tokio::spawn(async move { till.forward(&sent).await });
            return proxy.lose(from).await;
        }
        _ => {}
    }
    let answer = if fault == Some(Fault::Twice) {
        let (first, second) = tokio::join!(proxy.forward(&sent), proxy.forward(&sent));
        first.and(second)
    } else {
        proxy.forward(&sent).await
    };
    match answer {
        Some((status, body)) if fault != Some(Fault::LoseReply) => Response::builder()
            .status(status)
            .body(Body::from(body))
            .unwrap(),
        _ => proxy.lose(from).await,
    }
}
