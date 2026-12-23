//! ePOS-Print XML over HTTPS, the encrypted way in of an Epson printer
//! that has no TLS raw port.
//!
//! Reference: Epson "ePOS-Print XML User's Manual". The ESC/POS bytes of a
//! job travel unchanged, in hexadecimal, in one `<command>` element. The
//! printer answers once the job is out (`success`, `code`, `status`), and
//! drops a job it could not print, unlike the raw port, which keeps it in
//! the printer's buffer.

use std::fmt::Write as _;
use std::time::Duration;

use crate::transport::{PrinterStatus, TransportError};

/// The path of the ePOS-Print service.
pub const SERVICE_PATH: &str = "/cgi-bin/epos/service.cgi";

/// How long the printer may take to print a job before it answers
/// `EX_TIMEOUT` (the `timeout` parameter, in milliseconds).
const PRINT_TIMEOUT: Duration = Duration::from_secs(10);

/// How long to wait for the answer: the printer's own limit and a margin.
const ANSWER_TIMEOUT: Duration = Duration::from_secs(15);

/// Status bits of the answer (same manual, `<response>`).
pub const STATUS_NO_RESPONSE: u32 = 0x0000_0001;
pub const STATUS_PRINTED: u32 = 0x0000_0002;
pub const STATUS_OFFLINE: u32 = 0x0000_0008;
pub const STATUS_COVER_OPEN: u32 = 0x0000_0020;
/// Mechanical, cutter, unrecoverable and recoverable errors.
pub const STATUS_ERRORS: u32 = 0x0000_0400 | 0x0000_0800 | 0x0000_2000 | 0x0000_4000;
pub const STATUS_PAPER_NEAR_END: u32 = 0x0002_0000;
pub const STATUS_PAPER_END: u32 = 0x0008_0000;

/// The request document printing `data`. Without data the printer only
/// reports its status.
fn request_document(data: &[u8]) -> String {
    let mut hex = String::with_capacity(data.len() * 2);
    for byte in data {
        let _ = write!(hex, "{byte:02x}");
    }
    let command = if hex.is_empty() {
        String::new()
    } else {
        format!("<command>{hex}</command>")
    };
    format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\
         <s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\"><s:Body>\
         <epos-print xmlns=\"http://www.epson-pos.com/schemas/2011/03/epos-print\">\
         {command}</epos-print></s:Body></s:Envelope>"
    )
}

/// The `<response>` element of an answer.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Answer {
    success: bool,
    code: String,
    status: u32,
}

impl Answer {
    /// `None` when `body` is not an ePOS-Print answer.
    fn parse(body: &str) -> Option<Self> {
        let element = &body[body.find("<response")?..];
        let element = &element[..element.find('>')?];
        let success = match attribute(element, "success")? {
            "true" | "1" => true,
            "false" | "0" => false,
            _ => return None,
        };
        Some(Self {
            success,
            code: attribute(element, "code").unwrap_or_default().to_string(),
            status: attribute(element, "status")?.parse().ok()?,
        })
    }

    fn printer_status(&self) -> PrinterStatus {
        let has = |bits: u32| self.status & bits != 0;
        let mut status = PrinterStatus {
            status_known: !has(STATUS_NO_RESPONSE),
            paper_ok: !has(STATUS_PAPER_END),
            cover_closed: !has(STATUS_COVER_OPEN),
            error_free: !has(STATUS_ERRORS | STATUS_NO_RESPONSE),
            warnings: Vec::new(),
        };
        for (raised, warning) in [
            (!status.cover_closed, "cover_open"),
            (!status.paper_ok, "paper_end"),
            (!status.error_free, "error"),
            (
                status.paper_ok && has(STATUS_PAPER_NEAR_END),
                "paper_near_end",
            ),
        ] {
            if raised {
                status.warnings.push(warning.to_string());
            }
        }
        status
    }

    /// The job was dropped before it was printed: these codes say so. Any
    /// other failure (`EX_TIMEOUT` first) leaves it open.
    fn job_dropped(&self) -> bool {
        self.status & STATUS_PRINTED == 0
            && (self.code.starts_with("EPTR_")
                || matches!(
                    self.code.as_str(),
                    "SchemaError"
                        | "DeviceNotFound"
                        | "DeviceBusy"
                        | "EX_BADPORT"
                        | "TooManyRequests"
                        | "RequestEntityTooLarge"
                ))
    }
}

/// The value of `name="..."` (or `'...'`) in an element's start tag.
fn attribute<'a>(element: &'a str, name: &str) -> Option<&'a str> {
    let mut rest = element;
    loop {
        let at = rest.find(name)?;
        let starts = rest[..at].ends_with(|c: char| c.is_ascii_whitespace());
        rest = &rest[at + name.len()..];
        let Some(value) = rest.trim_start().strip_prefix('=').filter(|_| starts) else {
            continue;
        };
        let value = value.trim_start();
        let quote = value.chars().next().filter(|c| matches!(c, '"' | '\''))?;
        let value = &value[1..];
        return value.find(quote).map(|end| &value[..end]);
    }
}

/// The status of a job nobody can tell the fate of: sent, and no usable
/// answer. It is not an error: the ticket may well be out, and an error
/// would offer the original a second time (no two originals, a reprint is
/// a copy, event C). `error` makes the screens say the printer needs a look.
fn unconfirmed() -> PrinterStatus {
    PrinterStatus {
        error_free: false,
        warnings: vec!["error".to_string()],
        ..PrinterStatus::default()
    }
}

/// One POST of `data` to the printer at `authority` (`host:port`).
async fn post(authority: &str, data: &[u8]) -> Result<reqwest::Response, reqwest::Error> {
    let client = reqwest::Client::builder()
        .tls_backend_preconfigured(crate::lane::tls_config())
        // The printer is on the LAN, whatever proxy the platform has.
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(crate::transport::CONNECT_TIMEOUT)
        .timeout(ANSWER_TIMEOUT)
        .build()?;
    client
        .post(format!(
            "https://{authority}{SERVICE_PATH}?devid=local_printer&timeout={}",
            PRINT_TIMEOUT.as_millis()
        ))
        .header("Content-Type", "text/xml; charset=utf-8")
        .header("SOAPAction", "\"\"")
        .body(request_document(data))
        .send()
        .await
}

/// Whether the ePOS-Print service answers at `authority`. Prints nothing.
pub(crate) async fn probe(authority: &str, limit: Duration) -> bool {
    let asked = async {
        let response = post(authority, &[]).await.ok()?;
        if !response.status().is_success() {
            return None;
        }
        let answer = Answer::parse(&response.text().await.ok()?)?;
        // The service is there but not for this printer.
        Some(answer.code != "DeviceNotFound")
    };
    matches!(tokio::time::timeout(limit, asked).await, Ok(Some(true)))
}

/// Print `data`, or only read the status when it is empty.
///
/// # Errors
///
/// `Connect` when the printer cannot be reached, `Refused` when it says it
/// dropped the job: nothing is printed and the job can be sent again.
pub(crate) async fn send(authority: &str, data: &[u8]) -> Result<PrinterStatus, TransportError> {
    let response = match post(authority, data).await {
        Ok(response) => response,
        Err(e) if e.is_connect() || e.is_builder() || data.is_empty() => {
            return Err(TransportError::Connect(e.to_string()));
        }
        Err(_) => return Ok(unconfirmed()),
    };
    let http = response.status();
    if !http.is_success() {
        return Err(TransportError::Refused(format!("HTTP {}", http.as_u16())));
    }
    let answer = match response.text().await {
        Ok(body) => Answer::parse(&body),
        Err(_) => None,
    };
    match answer {
        Some(answer) if answer.success || data.is_empty() => Ok(answer.printer_status()),
        Some(answer) if answer.job_dropped() => Err(TransportError::Refused(answer.code)),
        Some(answer) if answer.status & STATUS_PRINTED != 0 => Ok(answer.printer_status()),
        _ => Ok(unconfirmed()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_job_travels_in_hexadecimal() {
        let document = request_document(b"\x1B@A\xD5");
        assert!(
            document.contains("<command>1b4041d5</command>"),
            "{document}"
        );
        assert!(!request_document(&[]).contains("<command>"));
    }

    /// The two answers printed in Epson's manual.
    #[test]
    fn epsons_own_examples_are_read() {
        let paper = Answer::parse(
            r#"<response success="false" code="EPTR_REC_EMPTY" status="252641308" battery="0" />"#,
        )
        .unwrap();
        assert!(paper.job_dropped());
        assert_eq!(paper.printer_status().warnings, ["paper_end"]);

        let battery = Answer::parse(
            r#"<response success="false" code="EPTR_BATTERY_LOW" status="251658268" battery="12592" />"#,
        )
        .unwrap();
        assert!(battery.job_dropped());
        assert_eq!(battery.printer_status().warnings.len(), 0);
    }

    #[test]
    fn a_printed_job_near_the_paper_end_is_ready() {
        let answer = Answer::parse(
            "<s:Body><response xmlns='x' success='true' code='' status='131074'/></s:Body>",
        )
        .unwrap();
        let status = answer.printer_status();
        assert!(status.ready() && status.status_known);
        assert_eq!(status.warnings, ["paper_near_end"]);
    }

    #[test]
    fn what_is_not_an_answer_is_none() {
        for body in [
            "",
            "<html><body>Web Config</body></html>",
            "<response",
            "<response>",
            r#"<response success="maybe" status="0"/>"#,
            r#"<response success="true" status="x"/>"#,
        ] {
            assert_eq!(Answer::parse(body), None, "{body}");
        }
    }

    #[test]
    fn a_timeout_does_not_say_the_job_was_dropped() {
        let answer =
            Answer::parse(r#"<response success="false" code="EX_TIMEOUT" status="0"/>"#).unwrap();
        assert!(!answer.job_dropped());
        assert!(!unconfirmed().ready());
    }
}
