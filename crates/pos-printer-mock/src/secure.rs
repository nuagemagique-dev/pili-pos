//! The encrypted side of an Epson printer.
//!
//! From Epson's documents:
//! - "For Users in Europe, the Middle East and Africa" (`eRED_POS`): with
//!   Secure Printing on, nothing sent to 9100 prints; raw over TLS (9143)
//!   and HTTPS (443) print, on or off.
//! - "Security Guidebook Function List": the TM-m30III speaks TLS 1.2,
//!   not 1.3.
//! - "Web Config Reference Guide": the printer signs its own certificate.
//! - "ePOS-Print XML User's Manual": `service.cgi`, the `<command>`
//!   element, and the `success` / `code` / `status` answer.
//!
//! Not in these documents, so a choice of this mock to check on a real
//! printer: a printer holding clear jobs does not answer DLE EOT, and
//! DLE EOT is answered inside TLS as on 9100.

use std::sync::atomic::Ordering;
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use pos_print::epos;
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio_rustls::TlsAcceptor;
use tokio_rustls::server::TlsStream;

use crate::{Control, Paper, Port, Printer};

/// A client this slow to send its request is gone.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(5);

/// The largest request the TM-m30III takes.
const MAX_REQUEST: usize = 4 * 1024 * 1024;

static ACCEPTOR: LazyLock<TlsAcceptor> = LazyLock::new(|| {
    let config = server_config().expect("the certificate is in the source");
    TlsAcceptor::from(Arc::new(config))
});

fn server_config() -> Result<rustls::ServerConfig, Box<dyn std::error::Error>> {
    let cert = CertificateDer::from_pem_slice(include_bytes!("../fixtures/tls/printer.crt"))?;
    let key = PrivateKeyDer::from_pem_slice(include_bytes!("../fixtures/tls/printer.key"))?;
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    Ok(rustls::ServerConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS12])?
        .with_no_client_auth()
        .with_single_cert(vec![cert], key)?)
}

pub(crate) async fn accept(stream: TcpStream) -> std::io::Result<TlsStream<TcpStream>> {
    ACCEPTOR.accept(stream).await
}

/// The `status` of an ePOS-Print answer.
fn status_bits(control: &Control) -> u32 {
    let mut bits = 0;
    if control.offline() {
        bits |= epos::STATUS_OFFLINE;
    }
    if control.cover_open {
        bits |= epos::STATUS_COVER_OPEN;
    }
    if control.error {
        bits |= 0x0000_0400; // mechanical
    }
    match control.paper {
        Paper::Ok => {}
        Paper::NearEnd => bits |= epos::STATUS_PAPER_NEAR_END,
        Paper::End => bits |= epos::STATUS_PAPER_NEAR_END | epos::STATUS_PAPER_END,
    }
    bits
}

/// Why a stopped printer drops a job.
fn error_code(control: &Control) -> &'static str {
    if control.cover_open {
        "EPTR_COVER_OPEN"
    } else if control.paper == Paper::End {
        "EPTR_REC_EMPTY"
    } else {
        "EPTR_MECHANICAL"
    }
}

/// The ESC/POS bytes of the document's `<command>` elements, `None` when
/// it is not an ePOS-Print document.
fn commands(document: &str) -> Option<Vec<u8>> {
    let mut rest = &document[document.find("<epos-print")?..];
    let mut bytes = Vec::new();
    while let Some(at) = rest.find("<command>") {
        rest = &rest[at + "<command>".len()..];
        let hex = &rest[..rest.find("</command>")?];
        for pair in hex.as_bytes().chunks(2) {
            let pair = std::str::from_utf8(pair).ok().filter(|p| p.len() == 2)?;
            bytes.push(u8::from_str_radix(pair, 16).ok()?);
        }
    }
    Some(bytes)
}

/// One HTTP request: its first line and its body.
async fn read_request(stream: &mut (impl AsyncRead + Unpin)) -> Option<(String, String)> {
    let mut data = Vec::new();
    let mut chunk = [0u8; 8192];
    let (head, body_at) = loop {
        if let Some(at) = data.windows(4).position(|w| w == b"\r\n\r\n") {
            break (String::from_utf8_lossy(&data[..at]).into_owned(), at + 4);
        }
        let n = stream.read(&mut chunk).await.ok().filter(|n| *n > 0)?;
        data.extend_from_slice(&chunk[..n]);
    };
    let length = head
        .lines()
        .filter_map(|line| line.split_once(':'))
        .find(|(name, _)| name.eq_ignore_ascii_case("content-length"))
        .and_then(|(_, value)| value.trim().parse::<usize>().ok())
        .unwrap_or(0);
    if length > MAX_REQUEST {
        return None;
    }
    while data.len() < body_at + length {
        let n = stream.read(&mut chunk).await.ok().filter(|n| *n > 0)?;
        data.extend_from_slice(&chunk[..n]);
    }
    let body = String::from_utf8(data[body_at..body_at + length].to_vec()).ok()?;
    Some((head.lines().next()?.to_string(), body))
}

/// The ePOS-Print service: one request, one answer, then the end of the
/// connection. A job a stopped printer cannot print is dropped, not kept.
pub(crate) async fn serve_epos(
    printer: &Printer,
    id: usize,
    mut stream: impl AsyncRead + AsyncWrite + Unpin,
) {
    let request = tokio::time::timeout(REQUEST_TIMEOUT, read_request(&mut stream)).await;
    let Ok(Some((line, body))) = request else {
        return;
    };
    let target = line.split_whitespace().nth(1).unwrap_or_default();
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let (http, answer) = if !line.starts_with("POST ") || path != epos::SERVICE_PATH {
        ("404 Not Found", String::new())
    } else {
        let control = printer.control();
        let known = query.split('&').any(|p| p == "devid=local_printer");
        let (success, code, status) = match commands(&body) {
            _ if !known => (false, "DeviceNotFound", 0),
            None => (false, "SchemaError", 0),
            Some(job) if !job.is_empty() && control.offline() => {
                printer.record(id, Port::Epos, &job);
                (false, error_code(&control), status_bits(&control))
            }
            Some(job) => {
                printer.record(id, Port::Epos, &job);
                if !job.is_empty() && printer.lose_answer.swap(false, Ordering::SeqCst) {
                    return;
                }
                let out = if job.is_empty() {
                    0
                } else {
                    epos::STATUS_PRINTED
                };
                (true, "", status_bits(&control) | out)
            }
        };
        (
            "200 OK",
            format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\
                 <soapenv:Envelope xmlns:soapenv=\"http://schemas.xmlsoap.org/soap/envelope/\">\
                 <soapenv:Body><response success=\"{success}\" code=\"{code}\" \
                 status=\"{status}\" battery=\"0\" \
                 xmlns=\"http://www.epson-pos.com/schemas/2011/03/epos-print\"/>\
                 </soapenv:Body></soapenv:Envelope>"
            ),
        )
    };
    let _ = stream
        .write_all(
            format!(
                "HTTP/1.1 {http}\r\nContent-Type: text/xml; charset=utf-8\r\n\
                 Content-Length: {}\r\nConnection: close\r\n\r\n{answer}",
                answer.len()
            )
            .as_bytes(),
        )
        .await;
    let _ = stream.shutdown().await;
}
