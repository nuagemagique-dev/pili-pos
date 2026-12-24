//! The HTTP side: one paired till, its addresses and the device token.

use std::fmt;
use std::net::{IpAddr, SocketAddr};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use pos_lan_types::{ErrorBody, HEADER_PROTO, HEADER_SESSION, PROTOCOL, codes};
use reqwest::{Method, Url};
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::error::{HandheldError, local};
use crate::tls::{self, Pin};

/// Every delay of the client. Tests shorten them.
#[derive(Debug, Clone, Copy)]
pub struct Timings {
    pub connect: Duration,
    pub read: Duration,
    /// Writes that can wait for the FDM.
    pub slow: Duration,
    /// The long-poll, which the till holds for up to 25 s.
    pub changes: Duration,
    /// First delay before a result is reported again; it doubles.
    pub retry_first: Duration,
    pub retry_max: Duration,
    /// Between two resends of an unconfirmed draft.
    pub resend_every: Duration,
    /// After this, only the waiter resends.
    pub resend_window: Duration,
    /// First delay before the till is looked for again; it doubles up to five
    /// times.
    pub reconnect: Duration,
    /// The till's yes to a payment is asked for again after this, before the
    /// payment app opens.
    pub ready_fresh: Duration,
}

impl Default for Timings {
    fn default() -> Self {
        Self {
            connect: Duration::from_secs(5),
            read: Duration::from_secs(10),
            slow: Duration::from_secs(30),
            changes: Duration::from_secs(40),
            retry_first: Duration::from_secs(2),
            retry_max: Duration::from_secs(30),
            resend_every: Duration::from_secs(5),
            resend_window: Duration::from_mins(5),
            reconnect: Duration::from_secs(1),
            ready_fresh: Duration::from_mins(1),
        }
    }
}

/// A token; never printed.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Token(String);

impl Token {
    pub(crate) fn new(text: String) -> Self {
        Self(text)
    }

    pub(crate) fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Token {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("***")
    }
}

/// How long a request may take, connection included.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Patience {
    Read,
    Slow,
    Changes,
}

/// One request. The body is never logged: it can hold a PIN.
pub(crate) struct Request {
    method: Method,
    path: String,
    query: Vec<(&'static str, String)>,
    body: Option<Vec<u8>>,
    pub(crate) needs_user: bool,
    patience: Patience,
}

impl Request {
    pub(crate) fn get(path: impl Into<String>) -> Self {
        Self {
            method: Method::GET,
            path: path.into(),
            query: Vec::new(),
            body: None,
            needs_user: false,
            patience: Patience::Read,
        }
    }

    pub(crate) fn post(
        path: impl Into<String>,
        body: &impl Serialize,
    ) -> Result<Self, HandheldError> {
        Ok(Self {
            method: Method::POST,
            body: Some(serde_json::to_vec(body)?),
            ..Self::get(path)
        })
    }

    pub(crate) fn by_user(mut self) -> Self {
        self.needs_user = true;
        self
    }

    pub(crate) fn patience(mut self, patience: Patience) -> Self {
        self.patience = patience;
        self
    }

    pub(crate) fn query(mut self, name: &'static str, value: &str) -> Self {
        self.query.push((name, value.to_owned()));
        self
    }
}

/// Where the till is and who it must prove to be.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Endpoint {
    /// IP addresses, most likely first.
    pub(crate) addresses: Vec<String>,
    pub(crate) port: u16,
    /// Lowercase hex SHA-256 of the certificate.
    pub(crate) fingerprint: String,
}

/// What the account sheet shows of the pairing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Names {
    pub(crate) till: String,
    pub(crate) device: String,
    pub(crate) hardware_id: String,
}

#[derive(Debug)]
pub(crate) struct Till {
    http: reqwest::Client,
    addresses: Vec<SocketAddr>,
    /// Index of the address that answered last.
    current: AtomicUsize,
    /// `None` only while pairing.
    token: Option<Token>,
    pub(crate) names: Names,
    timings: Timings,
}

impl Till {
    pub(crate) fn new(
        endpoint: &Endpoint,
        token: Option<Token>,
        names: Names,
        timings: Timings,
    ) -> Result<Self, HandheldError> {
        let invalid = || HandheldError::local(local::QR_INVALID);
        let addresses = endpoint
            .addresses
            .iter()
            .map(|a| {
                a.parse::<IpAddr>()
                    .map(|ip| SocketAddr::new(ip, endpoint.port))
            })
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| invalid())?;
        if addresses.is_empty() {
            return Err(invalid());
        }
        let pin = Pin::from_hex(&endpoint.fingerprint).ok_or_else(invalid)?;
        let http = tls::client(pin, timings.connect).map_err(|error| {
            tracing::error!(%error, "TLS client");
            HandheldError::local(codes::INTERNAL)
        })?;
        Ok(Self {
            http,
            addresses,
            current: AtomicUsize::new(0),
            token,
            names,
            timings,
        })
    }

    /// Send, and look for the till at its other addresses when it does not
    /// connect.
    pub(crate) async fn call<T: DeserializeOwned>(
        &self,
        request: &Request,
        session: Option<&Token>,
    ) -> Result<T, HandheldError> {
        let at = self.current.load(Ordering::Relaxed);
        match self.call_at(at, request, session).await {
            Err(Failure::NotConnected) if self.addresses.len() > 1 => {
                let found = self.locate().await.ok_or(HandheldError::Offline)?;
                self.call_at(found, request, session)
                    .await
                    .map_err(Failure::into_error)
            }
            other => other.map_err(Failure::into_error),
        }
    }

    /// Ask every address at once which one is the pinned till. Any answer
    /// will do, a refusal too: the handshake is the proof.
    pub(crate) async fn locate(&self) -> Option<usize> {
        let mut asked = tokio::task::JoinSet::new();
        for (index, address) in self.addresses.iter().enumerate() {
            let request = self
                .http
                .get(format!("https://{address}/v1/status"))
                .header(HEADER_PROTO, PROTOCOL)
                .timeout(self.timings.connect);
            asked.spawn(async move { request.send().await.ok().map(|_| index) });
        }
        while let Some(answer) = asked.join_next().await {
            if let Ok(Some(index)) = answer {
                self.current.store(index, Ordering::Relaxed);
                return Some(index);
            }
        }
        None
    }

    /// The addresses, the one that answered last first.
    pub(crate) fn addresses(&self) -> Vec<String> {
        let mut ips: Vec<_> = self.addresses.iter().map(|a| a.ip().to_string()).collect();
        let at = self.current.load(Ordering::Relaxed);
        if at < ips.len() {
            ips[..=at].rotate_right(1);
        }
        ips
    }

    async fn call_at<T: DeserializeOwned>(
        &self,
        index: usize,
        request: &Request,
        session: Option<&Token>,
    ) -> Result<T, Failure> {
        let bug = || Failure::Refused(ErrorBody::new(codes::INTERNAL));
        let address = self.addresses.get(index).ok_or_else(bug)?;
        let mut url =
            Url::parse(&format!("https://{address}/v1{}", request.path)).map_err(|_| bug())?;
        if !request.query.is_empty() {
            url.query_pairs_mut().extend_pairs(&request.query);
        }
        let limit = match request.patience {
            Patience::Read => self.timings.read,
            Patience::Slow => self.timings.slow,
            Patience::Changes => self.timings.changes,
        };
        let mut http = self
            .http
            .request(request.method.clone(), url)
            .header(HEADER_PROTO, PROTOCOL)
            .timeout(self.timings.connect + limit);
        if let Some(token) = &self.token {
            http = http.bearer_auth(token.expose());
        }
        if let Some(session) = session {
            http = http.header(HEADER_SESSION, session.expose());
        }
        if let Some(body) = &request.body {
            http = http
                .header(reqwest::header::CONTENT_TYPE, "application/json")
                .body(body.clone());
        }
        let response = http.send().await.map_err(|error| {
            let not_connected = error.is_connect();
            tracing::info!(path = %request.path, error = %chain(&error.without_url()), "no answer");
            if not_connected {
                Failure::NotConnected
            } else {
                Failure::NoAnswer
            }
        })?;
        let status = response.status();
        let body = response.bytes().await.map_err(|_| Failure::NoAnswer)?;
        if status.is_success() {
            return serde_json::from_slice(&body).map_err(|error| {
                tracing::error!(
                    path = %request.path, line = error.line(), column = error.column(),
                    "answer not understood"
                );
                bug()
            });
        }
        // The code decides, never the status.
        let refusal = serde_json::from_slice(&body).unwrap_or_else(|_| {
            tracing::error!(path = %request.path, %status, "refusal without a code");
            ErrorBody::new(codes::INTERNAL)
        });
        tracing::info!(path = %request.path, code = %refusal.code, "refused");
        Err(Failure::Refused(refusal))
    }
}

/// The error with its causes: reqwest's own text only says "error sending
/// request".
fn chain(error: &dyn std::error::Error) -> String {
    let mut text = error.to_string();
    let mut cause = error.source();
    while let Some(error) = cause {
        text.push_str(": ");
        text.push_str(&error.to_string());
        cause = error.source();
    }
    text
}

enum Failure {
    /// The request never left.
    NotConnected,
    /// The request may have arrived.
    NoAnswer,
    Refused(ErrorBody),
}

impl Failure {
    fn into_error(self) -> HandheldError {
        match self {
            Self::NotConnected | Self::NoAnswer => HandheldError::Offline,
            Self::Refused(body) => HandheldError::Server { error: body.into() },
        }
    }
}
