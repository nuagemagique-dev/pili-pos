//! A network thermal printer for development, demos and tests, standing
//! in for the Epson TM-m30III the POS prints to: raw TCP (port 9100),
//! raw over TLS (9143) and ePOS-Print over HTTPS (443).
//!
//! - "Secure printing", on in every Epson sold in the EU since August
//!   2025: a job sent in clear is taken and never printed ([`secure`]).
//! - Every connection is one job. The job is kept with its ESC/POS
//!   bytes rendered as the paper shows them (`pos_print::render`),
//!   whether it opened the cash drawer, and whether it came out.
//! - The real-time status queries (DLE EOT n) are answered as an Epson
//!   printer answers them, from switchable states: paper near end or
//!   out, cover open, error. A printer stopped by one of them keeps
//!   the job in its buffer: the job is recorded as not printed.
//! - "Unplugged" closes the port: connections are refused, as when the
//!   printer is off or the cable is out.
//!
//! A small HTTP server shows the jobs and switches the states:
//! `GET /` (the jobs as printed), `GET /jobs`, `GET /jobs/{id}`,
//! `DELETE /jobs`, `GET` / `POST /control`.

#![expect(
    clippy::print_stderr,
    reason = "the mock reports a failed outbox write or re-bind on the console"
)]

pub mod secure;

use std::fmt::Write as _;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::Json;
use axum::Router;
use axum::extract::{Path, State};
use axum::http::{StatusCode, header};
use axum::response::{Html, IntoResponse};
use axum::routing::get;
use pos_print::escpos::PaperWidth;
use pos_print::transport::{
    DLE_EOT, OFFLINE_COVER_OPEN, OFFLINE_ERROR, OFFLINE_PAPER_END, PAPER_END, PAPER_NEAR_END,
    SERIAL_QUERY, STATUS_FIXED,
};
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;

/// A connection silent this long is over.
const IDLE: Duration = Duration::from_secs(2);

/// ESC p: open the cash drawer.
const DRAWER_KICK: [u8; 2] = [0x1B, b'p'];

/// The paper roll.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Paper {
    #[default]
    Ok,
    NearEnd,
    End,
}

/// The printer's switchable states.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent switches of one printer, posted as they are"
)]
pub struct Control {
    pub paper: Paper,
    pub cover_open: bool,
    pub error: bool,
    pub unplugged: bool,
    /// Only encrypted jobs print.
    pub secure_printing: bool,
    /// The serial number it answers to GS I 68; empty: no answer.
    pub serial: String,
}

impl Control {
    /// Start-up states: `MOCK_PRINTER_PAPER` (`ok`, `near_end`, `end`),
    /// `MOCK_PRINTER_COVER_OPEN`, `MOCK_PRINTER_ERROR`,
    /// `MOCK_PRINTER_UNPLUGGED`, `MOCK_PRINTER_SECURE` (`1` or `true`),
    /// `MOCK_PRINTER_SERIAL` (text).
    pub fn from_env() -> Self {
        let flag = |key: &str| {
            std::env::var(key).is_ok_and(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        };
        Self {
            paper: match std::env::var("MOCK_PRINTER_PAPER").as_deref() {
                Ok("near_end") => Paper::NearEnd,
                Ok("end") => Paper::End,
                _ => Paper::Ok,
            },
            cover_open: flag("MOCK_PRINTER_COVER_OPEN"),
            error: flag("MOCK_PRINTER_ERROR"),
            unplugged: flag("MOCK_PRINTER_UNPLUGGED"),
            secure_printing: flag("MOCK_PRINTER_SECURE"),
            serial: std::env::var("MOCK_PRINTER_SERIAL").unwrap_or_default(),
        }
    }

    /// Stopped: a job waits in the buffer instead of printing.
    pub fn offline(&self) -> bool {
        self.cover_open || self.error || self.paper == Paper::End
    }

    /// The answer to DLE EOT n (Epson ESC/POS real-time status).
    pub fn status_byte(&self, n: u8) -> u8 {
        let mut byte = STATUS_FIXED;
        match n {
            // Printer status: bit 3 offline.
            1 if self.offline() => byte |= 0x08,
            // Offline cause.
            2 => {
                if self.cover_open {
                    byte |= OFFLINE_COVER_OPEN;
                }
                if self.paper == Paper::End {
                    byte |= OFFLINE_PAPER_END;
                }
                if self.error {
                    byte |= OFFLINE_ERROR;
                }
            }
            // Error cause: bit 6 automatically recoverable error.
            3 if self.error => byte |= 0x40,
            // Roll paper sensor.
            4 => match self.paper {
                Paper::Ok => {}
                Paper::NearEnd => byte |= PAPER_NEAR_END,
                Paper::End => byte |= PAPER_NEAR_END | PAPER_END,
            },
            _ => {}
        }
        byte
    }
}

/// The port a job came in by.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Port {
    /// 9100, in clear.
    Raw,
    /// 9143, TLS.
    Tls,
    /// 443, ePOS-Print over HTTPS.
    Epos,
}

/// One connection's worth of printing.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Job {
    /// The connection's number, taken when it was accepted: the POS sends
    /// its jobs one after the other, so this is the print order. A connection
    /// that printed nothing leaves a gap.
    pub id: usize,
    pub at: String,
    pub port: Port,
    /// ESC/POS bytes received, status queries left out.
    pub bytes: usize,
    /// Came out of the printer (false: stopped and kept in the buffer,
    /// or in clear with secure printing on).
    pub printed: bool,
    pub drawer_kick: bool,
    /// The job as the paper shows it.
    pub text: String,
}

/// The printer: its states and the jobs it received.
pub struct Printer {
    control: Mutex<Control>,
    unplugged: watch::Sender<bool>,
    jobs: Mutex<Vec<Job>>,
    next_id: AtomicUsize,
    outbox: Option<PathBuf>,
    /// Hang up instead of answering the next ePOS-Print job.
    lose_answer: AtomicBool,
    /// The paper roll the jobs are rendered on.
    roll: PaperWidth,
}

impl std::fmt::Debug for Printer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Printer").finish_non_exhaustive()
    }
}

impl Printer {
    /// A printer in the given states. With an `outbox`, each job is also
    /// written there as `<id>.txt` (rendered) and `<id>.bin` (raw).
    pub fn new(control: Control, outbox: Option<PathBuf>) -> Arc<Self> {
        Self::with_roll(control, outbox, PaperWidth::Mm80)
    }

    /// [`Self::new`] with the jobs rendered on a `roll` of paper.
    pub fn with_roll(control: Control, outbox: Option<PathBuf>, roll: PaperWidth) -> Arc<Self> {
        let (unplugged, _) = watch::channel(control.unplugged);
        Arc::new(Self {
            control: Mutex::new(control),
            unplugged,
            jobs: Mutex::new(Vec::new()),
            next_id: AtomicUsize::new(1),
            outbox,
            lose_answer: AtomicBool::new(false),
            roll,
        })
    }

    /// States from the environment, outbox from `MOCK_PRINTER_OUTBOX`,
    /// paper roll from `MOCK_PRINTER_ROLL_MM` (80 or 58, default 80).
    pub fn from_env() -> Arc<Self> {
        let roll = match std::env::var("MOCK_PRINTER_ROLL_MM").as_deref() {
            Ok("58") => PaperWidth::Mm58,
            _ => PaperWidth::Mm80,
        };
        Self::with_roll(
            Control::from_env(),
            std::env::var("MOCK_PRINTER_OUTBOX").ok().map(PathBuf::from),
            roll,
        )
    }

    pub fn control(&self) -> Control {
        self.control
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    /// Switch the states, all of them at once.
    pub fn set_control(&self, control: Control) {
        let unplugged = control.unplugged;
        *self
            .control
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = control;
        self.unplugged.send_replace(unplugged);
    }

    /// Print the next ePOS-Print job and hang up without an answer.
    pub fn lose_next_answer(&self) {
        self.lose_answer.store(true, Ordering::SeqCst);
    }

    pub fn jobs(&self) -> Vec<Job> {
        self.jobs
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    pub fn clear(&self) {
        self.jobs
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clear();
    }

    /// Keep what connection `id` sent, status queries left out. A
    /// connection that printed nothing (a reachability check, a status
    /// query alone) is not a job. A long job can finish after a shorter one
    /// sent behind it, so the place in the list comes from `id`.
    fn record(&self, id: usize, port: Port, raw: &[u8]) {
        let bytes = without_status_queries(raw);
        if bytes.is_empty() {
            return;
        }
        let control = self.control();
        let job = Job {
            id,
            at: chrono::Local::now().to_rfc3339(),
            port,
            bytes: bytes.len(),
            printed: !(control.offline() || control.secure_printing && port == Port::Raw),
            drawer_kick: bytes.windows(2).any(|w| w == DRAWER_KICK),
            text: pos_print::render::render_plain_text_for(&bytes, self.roll),
        };
        if let Some(dir) = &self.outbox {
            let written = std::fs::create_dir_all(dir)
                .and_then(|()| std::fs::write(dir.join(format!("{:04}.txt", job.id)), &job.text))
                .and_then(|()| std::fs::write(dir.join(format!("{:04}.bin", job.id)), &bytes));
            if let Err(e) = written {
                eprintln!(
                    "printer mock: cannot write job {} to {}: {e}",
                    job.id,
                    dir.display()
                );
            }
        }
        let mut jobs = self
            .jobs
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let place = jobs.partition_point(|earlier| earlier.id < id);
        jobs.insert(place, job);
    }
}

/// The bytes with every complete DLE EOT n and serial number query taken out.
fn without_status_queries(raw: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(raw.len());
    let mut i = 0;
    while i < raw.len() {
        if raw[i..].starts_with(&DLE_EOT) && i + 2 < raw.len() {
            i += 3;
        } else if raw[i..].starts_with(&SERIAL_QUERY) {
            i += SERIAL_QUERY.len();
        } else {
            out.push(raw[i]);
            i += 1;
        }
    }
    out
}

async fn handle(
    printer: Arc<Printer>,
    id: usize,
    port: Port,
    mut stream: impl AsyncRead + AsyncWrite + Unpin,
) {
    let mut data = Vec::new();
    let mut chunk = [0u8; 4096];
    let mut scanned = 0;
    let mut serial_told = false;
    loop {
        match tokio::time::timeout(IDLE, stream.read(&mut chunk)).await {
            Ok(Ok(0) | Err(_)) | Err(_) => break,
            Ok(Ok(n)) => {
                data.extend_from_slice(&chunk[..n]);
                // Answer each complete DLE EOT n, in order.
                while let Some(at) = data[scanned..].windows(2).position(|w| w == DLE_EOT) {
                    let at = scanned + at;
                    let Some(&n) = data.get(at + 2) else { break };
                    let control = printer.control();
                    // Held with the job it follows.
                    if port != Port::Raw || !control.secure_printing {
                        let _ = stream.write_all(&[control.status_byte(n)]).await;
                    }
                    scanned = at + 3;
                }
                let control = printer.control();
                if !serial_told
                    && !control.serial.is_empty()
                    && (port != Port::Raw || !control.secure_printing)
                    && data.ends_with(&SERIAL_QUERY)
                {
                    serial_told = true;
                    let answer = format!("_{}\0", control.serial);
                    let _ = stream.write_all(answer.as_bytes()).await;
                }
            }
        }
    }
    printer.record(id, port, &data);
}

/// Listen for raw print jobs on `addr` (port 0 picks one) and return the
/// address listened on. While the printer is unplugged the port is
/// closed; plugging it back opens the same port again.
pub async fn bind(addr: SocketAddr, printer: Arc<Printer>) -> std::io::Result<SocketAddr> {
    bind_port(addr, printer, Port::Raw).await
}

/// [`bind`] for one of the printer's ports.
pub async fn bind_port(
    addr: SocketAddr,
    printer: Arc<Printer>,
    port: Port,
) -> std::io::Result<SocketAddr> {
    let listener = TcpListener::bind(addr).await?;
    let addr = listener.local_addr()?;
    tokio::spawn(serve(listener, addr, printer, port));
    Ok(addr)
}

/// One connection on `port`.
async fn accept(printer: Arc<Printer>, id: usize, port: Port, stream: TcpStream) {
    match port {
        Port::Raw => handle(printer, id, port, stream).await,
        Port::Tls => {
            if let Ok(stream) = secure::accept(stream).await {
                handle(printer, id, port, stream).await;
            }
        }
        Port::Epos => {
            if let Ok(stream) = secure::accept(stream).await {
                secure::serve_epos(&printer, id, stream).await;
            }
        }
    }
}

async fn serve(first: TcpListener, addr: SocketAddr, printer: Arc<Printer>, port: Port) {
    let mut unplugged = printer.unplugged.subscribe();
    let mut listener = Some(first);
    loop {
        if *unplugged.borrow_and_update() {
            listener = None;
            if unplugged.changed().await.is_err() {
                return;
            }
            continue;
        }
        let current = match listener.take() {
            Some(l) => l,
            None => match TcpListener::bind(addr).await {
                Ok(l) => l,
                Err(e) => {
                    eprintln!("printer mock: cannot listen on {addr} again: {e}");
                    tokio::time::sleep(Duration::from_millis(500)).await;
                    continue;
                }
            },
        };
        loop {
            tokio::select! {
                accepted = current.accept() => {
                    if let Ok((stream, _)) = accepted {
                        let id = printer.next_id.fetch_add(1, Ordering::SeqCst);
                        tokio::spawn(accept(Arc::clone(&printer), id, port, stream));
                    }
                }
                changed = unplugged.changed() => {
                    if changed.is_err() {
                        return;
                    }
                    if *unplugged.borrow() {
                        break; // drop the listener: connections refused
                    }
                }
            }
        }
    }
}

/// The HTTP side: the jobs and the switches.
pub fn http_app(printer: Arc<Printer>) -> Router {
    Router::new()
        .route("/", get(page))
        .route("/jobs", get(list_jobs).delete(clear_jobs))
        .route("/jobs/{id}", get(job_text))
        .route("/control", get(get_control).post(set_control))
        .with_state(printer)
}

async fn list_jobs(State(printer): State<Arc<Printer>>) -> Json<Vec<Job>> {
    Json(printer.jobs())
}

async fn clear_jobs(State(printer): State<Arc<Printer>>) -> StatusCode {
    printer.clear();
    StatusCode::NO_CONTENT
}

async fn job_text(State(printer): State<Arc<Printer>>, Path(id): Path<usize>) -> impl IntoResponse {
    match printer.jobs().into_iter().find(|j| j.id == id) {
        Some(job) => (
            StatusCode::OK,
            [(header::CONTENT_TYPE, "text/plain; charset=utf-8")],
            job.text,
        )
            .into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn get_control(State(printer): State<Arc<Printer>>) -> Json<Control> {
    Json(printer.control())
}

async fn set_control(
    State(printer): State<Arc<Printer>>,
    Json(control): Json<Control>,
) -> Json<Control> {
    printer.set_control(control);
    Json(printer.control())
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// A job's text as HTML: every `[QR: <data>]` line the renderer leaves
/// for a printed QR code (GS ( k) is drawn as the QR code itself, the
/// way the paper shows it, with its data in small type underneath.
fn job_html(text: &str) -> String {
    let mut out = String::new();
    for line in text.lines() {
        let trimmed = line.trim();
        let qr = trimmed
            .strip_prefix("[QR: ")
            .and_then(|rest| rest.strip_suffix(']'));
        if let Some((data, svg)) = qr.and_then(|data| qr_svg(data).map(|svg| (data, svg))) {
            let _ = writeln!(
                out,
                "<span class=\"qr\">{svg}<small>{}</small></span>",
                escape(data)
            );
        } else {
            out.push_str(&escape(line));
            out.push('\n');
        }
    }
    out
}

fn qr_svg(data: &str) -> Option<String> {
    let code = qrcode::QrCode::with_error_correction_level(data, qrcode::EcLevel::M).ok()?;
    let svg = code
        .render::<qrcode::render::svg::Color<'_>>()
        .min_dimensions(160, 160)
        .quiet_zone(true)
        .build();
    // Drop the XML declaration: the SVG sits inline in the page.
    Some(match svg.find("<svg") {
        Some(at) => svg[at..].to_string(),
        None => svg,
    })
}

/// The jobs as printed, newest first, refreshed every 3 s.
async fn page(State(printer): State<Arc<Printer>>) -> Html<String> {
    let control = printer.control();
    let mut html = format!(
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\">\
         <meta http-equiv=\"refresh\" content=\"3\"><title>Printer mock</title>\
         <style>body{{font-family:sans-serif;background:#eee;margin:16px}}\
         pre{{background:#fff;width:48ch;padding:12px;font-size:13px;overflow-x:auto}}\
         .held{{opacity:.5}}\
         .qr{{display:flex;flex-direction:column;align-items:center}}\
         .qr small{{font-size:10px;color:#666}}</style></head><body>\
         <h1>Printer mock</h1><p>States: <code>{}</code></p>",
        escape(&serde_json::to_string(&control).unwrap_or_default())
    );
    for job in printer.jobs().iter().rev() {
        let _ = write!(
            html,
            "<h2>Job {} <small>{}, {:?}{}{}</small></h2><pre class=\"{}\">{}</pre>",
            job.id,
            escape(&job.at),
            job.port,
            if job.drawer_kick {
                ", drawer opened"
            } else {
                ""
            },
            match job.port {
                _ if job.printed => "",
                Port::Raw if control.secure_printing => ", discarded (sent in clear)",
                Port::Epos => ", dropped (printer stopped)",
                Port::Raw | Port::Tls => ", held (printer stopped)",
            },
            if job.printed { "" } else { "held" },
            job_html(&job.text),
        );
    }
    html.push_str("</body></html>");
    Html(html)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::Request;
    use pos_print::transport::{TransportError, send_to_printer};
    use tower::ServiceExt;

    #[test]
    fn a_qr_line_is_drawn_as_a_qr_code() {
        let html =
            job_html("TOTAL 20,00\n      [QR: https://www.gs2.be/wq9t0WrQnHzh3Yk2L82]\n<end>");
        assert!(html.contains("<svg"), "{html}");
        assert!(!html.contains("[QR:"), "{html}");
        assert!(
            html.contains("https://www.gs2.be/wq9t0WrQnHzh3Yk2L82"),
            "{html}"
        );
        assert!(html.contains("TOTAL 20,00"));
        assert!(html.contains("&lt;end&gt;"));
    }

    async fn printer(control: Control) -> (Arc<Printer>, String) {
        let printer = Printer::new(control, None);
        let addr = bind("127.0.0.1:0".parse().unwrap(), Arc::clone(&printer))
            .await
            .unwrap();
        (printer, addr.to_string())
    }

    /// Jobs are recorded when the connection closes.
    async fn settled(printer: &Printer, n: usize) -> Vec<Job> {
        for _ in 0..40 {
            if printer.jobs().len() >= n {
                break;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        printer.jobs()
    }

    const RECEIPT: &[u8] = b"\x1B@Bonjour\nTotal 12,00\n";

    #[tokio::test]
    async fn a_ready_printer_prints_and_says_so() {
        let (printer, addr) = printer(Control::default()).await;
        let status = send_to_printer(&addr, RECEIPT).await.unwrap();
        assert!(status.ready(), "{status:?}");
        assert_eq!(status.warnings.len(), 0);
        let jobs = settled(&printer, 1).await;
        assert_eq!(jobs.len(), 1);
        assert!(jobs[0].printed);
        assert!(!jobs[0].drawer_kick);
        assert_eq!(jobs[0].bytes, RECEIPT.len(), "status queries left out");
        assert!(jobs[0].text.contains("Total 12,00"), "{}", jobs[0].text);
    }

    #[tokio::test]
    async fn each_state_reaches_the_pos_as_an_epson_printer_reports_it() {
        let cases = [
            (
                Control {
                    paper: Paper::NearEnd,
                    ..Control::default()
                },
                true,
                "paper_near_end",
            ),
            (
                Control {
                    paper: Paper::End,
                    ..Control::default()
                },
                false,
                "paper_end",
            ),
            (
                Control {
                    cover_open: true,
                    ..Control::default()
                },
                false,
                "cover_open",
            ),
            (
                Control {
                    error: true,
                    ..Control::default()
                },
                false,
                "error",
            ),
        ];
        for (control, ready, warning) in cases {
            let (printer, addr) = printer(control.clone()).await;
            let status = send_to_printer(&addr, RECEIPT).await.unwrap();
            assert_eq!(status.ready(), ready, "{control:?}: {status:?}");
            assert_eq!(status.warnings, [warning], "{control:?}");
            let jobs = settled(&printer, 1).await;
            assert_eq!(jobs[0].printed, ready, "{control:?}: held when stopped");
        }
    }

    #[tokio::test]
    async fn the_drawer_kick_is_noted() {
        let (printer, addr) = printer(Control::default()).await;
        send_to_printer(&addr, &pos_print::drawer::kick_drawer_bytes())
            .await
            .unwrap();
        assert!(settled(&printer, 1).await[0].drawer_kick);
    }

    /// The receipt and the drawer kick of a cash sale: the kick is sent after
    /// the receipt, but its short job can be done first.
    #[tokio::test]
    async fn jobs_keep_the_order_of_their_connections() {
        let (printer, addr) = printer(Control::default()).await;
        let mut receipt = TcpStream::connect(&addr).await.unwrap();
        let mut kick = TcpStream::connect(&addr).await.unwrap();

        kick.write_all(&pos_print::drawer::kick_drawer_bytes())
            .await
            .unwrap();
        kick.shutdown().await.unwrap();
        assert!(settled(&printer, 1).await[0].drawer_kick);

        receipt.write_all(RECEIPT).await.unwrap();
        receipt.shutdown().await.unwrap();
        let jobs = settled(&printer, 2).await;
        assert_eq!(jobs.len(), 2);
        assert!(jobs[0].text.contains("Total 12,00"), "{}", jobs[0].text);
        assert!(jobs[1].drawer_kick);
        assert!(jobs[0].id < jobs[1].id);
    }

    #[tokio::test]
    async fn a_reachability_check_is_not_a_job() {
        let (printer, addr) = printer(Control::default()).await;
        assert!(pos_print::transport::TcpPrinter::new(&addr).ping().await);
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert!(printer.jobs().is_empty());
    }

    #[tokio::test]
    async fn unplugged_refuses_connections_until_plugged_back() {
        let (printer, addr) = printer(Control::default()).await;
        printer.set_control(Control {
            unplugged: true,
            ..Control::default()
        });
        tokio::time::sleep(Duration::from_millis(50)).await;
        let err = send_to_printer(&addr, RECEIPT).await.unwrap_err();
        assert!(matches!(err, TransportError::Connect(_)), "{err:?}");

        printer.set_control(Control::default());
        let mut sent = false;
        for _ in 0..20 {
            tokio::time::sleep(Duration::from_millis(50)).await;
            if send_to_printer(&addr, RECEIPT).await.is_ok() {
                sent = true;
                break;
            }
        }
        assert!(sent, "plugged back on the same port");
        assert_eq!(settled(&printer, 1).await.len(), 1);
    }

    #[tokio::test]
    async fn the_http_side_switches_states_and_lists_jobs() {
        let (printer, addr) = printer(Control::default()).await;
        let app = http_app(Arc::clone(&printer));

        let response = app
            .clone()
            .oneshot(
                Request::post("/control")
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"paper":"end"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(printer.control().paper, Paper::End);

        let status = send_to_printer(&addr, RECEIPT).await.unwrap();
        assert!(!status.paper_ok);
        settled(&printer, 1).await;

        let response = app
            .clone()
            .oneshot(Request::get("/jobs").body(Body::empty()).unwrap())
            .await
            .unwrap();
        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let jobs: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(jobs[0]["printed"], false);

        let response = app
            .clone()
            .oneshot(Request::get("/jobs/1").body(Body::empty()).unwrap())
            .await
            .unwrap();
        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        assert!(String::from_utf8_lossy(&body).contains("Bonjour"));

        let response = app
            .clone()
            .oneshot(Request::get("/").body(Body::empty()).unwrap())
            .await
            .unwrap();
        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let html = String::from_utf8_lossy(&body);
        assert!(html.contains("held (printer stopped)"), "{html}");

        let response = app
            .oneshot(Request::delete("/jobs").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::NO_CONTENT);
        assert!(printer.jobs().is_empty());
    }

    #[test]
    fn status_queries_are_taken_out_of_the_job() {
        let raw = [b'a', 0x10, 0x04, 2, b'b', 0x10, 0x04, 4, 0x10, 0x04];
        // A query cut at the end of the stream stays: it was not asked.
        assert_eq!(without_status_queries(&raw), [b'a', b'b', 0x10, 0x04]);
    }

    async fn printer_with_serial(control: Control) -> (Arc<Printer>, SocketAddr) {
        let printer = Printer::new(control, None);
        let addr = bind("127.0.0.1:0".parse().unwrap(), Arc::clone(&printer))
            .await
            .unwrap();
        (printer, addr)
    }

    #[tokio::test]
    async fn the_printer_says_its_serial_number_and_prints_nothing() {
        let (printer, addr) = printer_with_serial(Control {
            serial: "X7ZZ000001".into(),
            ..Control::default()
        })
        .await;
        let identity = pos_print::transport::TcpPrinter::new(&addr.to_string())
            .identify()
            .await
            .unwrap();
        assert_eq!(identity.serial.as_deref(), Some("X7ZZ000001"));
        assert_eq!(identity.certificate, None);
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert_eq!(printer.jobs().len(), 0);
    }

    /// An office printer on port 9100 must not get the serial number query:
    /// it would print it.
    #[tokio::test]
    async fn a_machine_that_is_no_receipt_printer_gets_only_the_status_query() {
        let office = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = office.local_addr().unwrap();
        let got = tokio::spawn(async move {
            let (mut stream, _) = office.accept().await.unwrap();
            let mut got = Vec::new();
            stream.read_to_end(&mut got).await.unwrap();
            got
        });
        let identity = pos_print::transport::TcpPrinter::new(&addr.to_string())
            .identify()
            .await
            .unwrap();
        assert_eq!(identity, pos_print::transport::PrinterIdentity::default());
        assert_eq!(got.await.unwrap(), [0x10, 0x04, 1]);
    }
}
