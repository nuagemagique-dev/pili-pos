//! Which way a job goes to the printer: encrypted when the printer can.
//!
//! Epson printers sold in the EU since August 2025 have "Secure Printing"
//! on (Radio Equipment Directive): they take a job on the raw port 9100
//! and never print it. What prints then, from Epson's "For Users in
//! Europe, the Middle East and Africa" (`eRED_POS`): raw over TLS on 9143
//! (some models only) and HTTPS on 443. Other printers have 9100 only.
//!
//! The lane is found before anything is printed, encrypted ones first, and
//! a job is never sent again on another lane: that could print it twice.
//!
//! The printer's certificate is self-signed and made by the printer, so it
//! proves nothing and is not checked. The link is encrypted against
//! listening, not against someone posing as the printer, and a printer
//! without an encrypted port still gets its jobs in clear.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex, PoisonError};
use std::time::{Duration, Instant};

use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{DigitallySignedStruct, Error, SignatureScheme};
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;
use tokio_rustls::client::TlsStream;

use crate::transport::{CONNECT_TIMEOUT, TransportError};

/// How long an encrypted port may take to answer before the next lane.
const PROBE_TIMEOUT: Duration = Duration::from_secs(2);

/// How long port 9100 may take when the encrypted ports did not even
/// refuse: the printer is most likely off, and with the probe this keeps
/// the wait at [`CONNECT_TIMEOUT`].
const SILENT_HOST_TIMEOUT: Duration = Duration::from_secs(3);

/// How long an unencrypted lane is kept before the encrypted ones are
/// tried again: a firmware update can switch Secure Printing on.
const RAW_LANE_TTL: Duration = Duration::from_mins(10);

/// The printer's ports.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Ports {
    /// Raw ESC/POS in clear.
    pub raw: u16,
    /// Raw ESC/POS over TLS.
    pub tls: u16,
    /// ePOS-Print over HTTPS.
    pub epos: u16,
}

impl Default for Ports {
    fn default() -> Self {
        Self {
            raw: crate::transport::DEFAULT_PRINTER_PORT,
            tls: 9143,
            epos: 443,
        }
    }
}

/// One way in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lane {
    Raw,
    Tls,
    Epos,
}

/// An open lane, ready for one job.
#[derive(Debug)]
pub(crate) enum Opened {
    Raw(TcpStream),
    Tls(Box<TlsStream<TcpStream>>),
    /// `host:port`: each request makes its own connection.
    Epos(String),
}

impl Opened {
    fn lane(&self) -> Lane {
        match self {
            Opened::Raw(_) => Lane::Raw,
            Opened::Tls(_) => Lane::Tls,
            Opened::Epos(_) => Lane::Epos,
        }
    }
}

type Known = HashMap<(String, Ports), (Lane, Instant)>;

/// The lane found for each printer, for the life of the process.
static KNOWN: LazyLock<Mutex<Known>> = LazyLock::new(Mutex::default);

/// The lane found earlier for `host`, unless it is due for a new look.
pub(crate) fn known(host: &str, ports: Ports) -> Option<Lane> {
    let known = KNOWN.lock().unwrap_or_else(PoisonError::into_inner);
    let (lane, found) = known.get(&(host.to_string(), ports))?;
    (*lane != Lane::Raw || found.elapsed() < RAW_LANE_TTL).then_some(*lane)
}

/// Look again at the next job: the known lane did not work.
pub(crate) fn forget(host: &str, ports: Ports) {
    KNOWN
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .remove(&(host.to_string(), ports));
}

/// Open the lane of the printer at `host`: the known one, else the first
/// that works. Nothing is printed by looking.
pub(crate) async fn open(host: &str, ports: Ports) -> Result<Opened, TransportError> {
    if let Some(lane) = known(host, ports) {
        match open_lane(host, ports, lane).await {
            Ok(opened) => return Ok(opened),
            // Switched off: another port would not answer either.
            Err(TransportError::ConnectTimeout) => return Err(TransportError::ConnectTimeout),
            Err(_) => {}
        }
    }
    let opened = discover(host, ports).await?;
    KNOWN
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .insert((host.to_string(), ports), (opened.lane(), Instant::now()));
    Ok(opened)
}

/// Open this lane and no other.
pub(crate) async fn open_lane(
    host: &str,
    ports: Ports,
    lane: Lane,
) -> Result<Opened, TransportError> {
    match lane {
        Lane::Raw => Ok(Opened::Raw(
            connect(host, ports.raw, CONNECT_TIMEOUT).await?,
        )),
        Lane::Tls => {
            let stream = connect(host, ports.tls, CONNECT_TIMEOUT).await?;
            Ok(Opened::Tls(Box::new(handshake(host, stream).await?)))
        }
        // The request itself says whether the printer is there.
        Lane::Epos => Ok(Opened::Epos(format!("{host}:{}", ports.epos))),
    }
}

/// TLS to `port` of the printer, for its certificate.
pub(crate) async fn open_tls(
    host: &str,
    port: u16,
) -> Result<TlsStream<TcpStream>, TransportError> {
    handshake(host, connect(host, port, CONNECT_TIMEOUT).await?).await
}

/// The certificate the printer showed.
pub(crate) fn certificate(stream: &TlsStream<TcpStream>) -> Option<Vec<u8>> {
    let shown = stream.get_ref().1.peer_certificates()?.first()?;
    Some(shown.to_vec())
}

async fn discover(host: &str, ports: Ports) -> Result<Opened, TransportError> {
    let (tls, epos) = tokio::join!(
        connect(host, ports.tls, PROBE_TIMEOUT),
        connect(host, ports.epos, PROBE_TIMEOUT),
    );
    let silent = matches!(tls, Err(TransportError::ConnectTimeout))
        && matches!(epos, Err(TransportError::ConnectTimeout));
    if let Ok(stream) = tls
        && let Ok(stream) = handshake(host, stream).await
    {
        return Ok(Opened::Tls(Box::new(stream)));
    }
    if epos.is_ok() {
        drop(epos);
        let authority = format!("{host}:{}", ports.epos);
        if crate::epos::probe(&authority, CONNECT_TIMEOUT).await {
            return Ok(Opened::Epos(authority));
        }
    }
    let wait = if silent {
        SILENT_HOST_TIMEOUT
    } else {
        CONNECT_TIMEOUT
    };
    Ok(Opened::Raw(connect(host, ports.raw, wait).await?))
}

/// `host` carries its brackets when it is an IPv6 address.
pub(crate) async fn connect(
    host: &str,
    port: u16,
    wait: Duration,
) -> Result<TcpStream, TransportError> {
    tokio::time::timeout(wait, TcpStream::connect(format!("{host}:{port}")))
        .await
        .map_err(|_| TransportError::ConnectTimeout)?
        .map_err(|e| TransportError::Connect(e.to_string()))
}

async fn handshake(host: &str, stream: TcpStream) -> Result<TlsStream<TcpStream>, TransportError> {
    let failed = |e: String| TransportError::Connect(format!("TLS: {e}"));
    let name = host.trim_start_matches('[').trim_end_matches(']');
    let name = ServerName::try_from(name.to_string()).map_err(|e| failed(e.to_string()))?;
    let connector = TlsConnector::from(Arc::new(tls_config()));
    tokio::time::timeout(CONNECT_TIMEOUT, connector.connect(name, stream))
        .await
        .map_err(|_| TransportError::ConnectTimeout)?
        .map_err(|e| failed(e.to_string()))
}

/// TLS towards a printer, any certificate accepted (see the module).
/// TLS 1.2 is in: it is the newest the TM-m30III speaks.
///
/// # Panics
///
/// Never in practice: aws-lc-rs supports the default protocol versions.
pub(crate) fn tls_config() -> rustls::ClientConfig {
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let schemes = provider
        .signature_verification_algorithms
        .supported_schemes();
    rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .expect("aws-lc-rs supports the default protocol versions")
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(AnyPrinter { schemes }))
        .with_no_client_auth()
}

/// Takes any certificate: a printer signs its own.
#[derive(Debug)]
struct AnyPrinter {
    schemes: Vec<SignatureScheme>,
}

impl ServerCertVerifier for AnyPrinter {
    fn verify_server_cert(
        &self,
        _end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, Error> {
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _message: &[u8],
        _cert: &CertificateDer<'_>,
        _dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        Ok(HandshakeSignatureValid::assertion())
    }

    fn verify_tls13_signature(
        &self,
        _message: &[u8],
        _cert: &CertificateDer<'_>,
        _dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        Ok(HandshakeSignatureValid::assertion())
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.schemes.clone()
    }
}
