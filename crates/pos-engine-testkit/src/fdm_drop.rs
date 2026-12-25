//! An FDM on a bad network: a raw TCP front for an FDM that records every
//! request and, on demand, loses it, loses, cuts or delays its answer, or
//! is gone from the network.
//!
//! A real lost answer would take the client's 10 s timeout; closing
//! the socket gives the same "maybe signed" outcome at once.
//!
//! Behind the front is `pos_fdm_mock::app()`, or the program of the Pili
//! FDM (`fdm-service`) when `PILI_FDM_BIN` names it: every suite that uses
//! [`LossyFdm`] then runs against a real FDM (`scripts/pili_fdm_tests.sh`).
//!
//! The front never answers twice on one connection: an FDM may close an
//! idle one just when it is used again, and the till must not depend on it.

use std::io::{BufRead, BufReader};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

/// What the front does with one sign request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fate {
    Answer,
    /// The mock signs it, the answer is lost.
    LoseAnswer,
    /// The connection drops before the mock sees it.
    LoseRequest,
    /// The answer comes back after this long.
    Delay(Duration),
    /// The mock signs it, the connection drops in the middle of the answer.
    CutAnswer,
    /// The mock signs it, an empty HTTP 502 comes back.
    BadGateway,
}

#[derive(Debug, Clone)]
pub struct Sent {
    /// The sign mutation's first field (`signSale`, ...), else "other".
    pub op: String,
    pub body: String,
    pub fate: Fate,
    /// The mock's answer, when it saw the request.
    pub answer: Option<serde_json::Value>,
}

impl Sent {
    pub fn variables(&self) -> serde_json::Value {
        serde_json::from_str::<serde_json::Value>(&self.body).unwrap()["variables"].clone()
    }
}

type Rule = Box<dyn Fn(&str, usize) -> Fate + Send + Sync>;

pub struct LossyFdm {
    pub url: String,
    sent: Journal,
    rule: Arc<Mutex<Rule>>,
    /// How many of the next status queries get no answer.
    lose_statuses: Arc<AtomicUsize>,
    addr: SocketAddr,
    front: Mutex<Option<tokio::task::JoinHandle<()>>>,
    line: Line,
    /// The Pili FDM behind the front, when it is not the mock.
    pili: Option<Mutex<PiliFdm>>,
}

/// Every request the front saw, with what the FDM answered.
pub type Journal = Arc<Mutex<Vec<Sent>>>;

/// What every connection of the front needs.
#[derive(Clone)]
struct Line {
    inner_url: Arc<Mutex<String>>,
    http: reqwest::Client,
    sent: Journal,
    rule: Arc<Mutex<Rule>>,
    lose_statuses: Arc<AtomicUsize>,
}

/// The program of the Pili FDM, its buffer in a directory of its own.
struct PiliFdm {
    program: PathBuf,
    data: tempfile::TempDir,
    child: Child,
}

impl PiliFdm {
    fn start(program: PathBuf) -> (Self, String) {
        let data = tempfile::tempdir().unwrap();
        let (child, url) = Self::spawn(&program, data.path());
        (
            Self {
                program,
                data,
                child,
            },
            url,
        )
    }

    fn spawn(program: &Path, data: &Path) -> (Child, String) {
        let mut child = Command::new(program)
            .args(["--listen", "127.0.0.1:0", "--no-pos-token", "--data"])
            .arg(data)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap_or_else(|e| panic!("PILI_FDM_BIN {}: {e}", program.display()));
        let address = BufReader::new(child.stdout.take().unwrap())
            .lines()
            .map_while(Result::ok)
            .find_map(|line| line.strip_prefix("listening ").map(str::to_string))
            .expect("the Pili FDM says where it listens");
        (child, format!("http://{address}/graphql"))
    }

    fn stop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Drop for PiliFdm {
    fn drop(&mut self) {
        self.stop();
    }
}

impl std::fmt::Debug for LossyFdm {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LossyFdm")
            .field("url", &self.url)
            .finish_non_exhaustive()
    }
}

const OPS: [&str; 16] = [
    "signReportTurnoverZ",
    "signReportTurnoverX",
    "signReportUserZ",
    "signReportUserX",
    "signSale",
    "signOrder",
    "signPreBill",
    "signCostCenterChange",
    "signMoneyInOut",
    "signDrawerOpen",
    "signPaymentCorrection",
    "signWorkIn",
    "signWorkOut",
    "signInvoice",
    "signInvoiceCreditNote",
    "signCopy",
];

fn op_of(body: &str) -> String {
    let query = serde_json::from_str::<serde_json::Value>(body)
        .ok()
        .and_then(|v| v["query"].as_str().map(str::to_string))
        .unwrap_or_default();
    OPS.iter()
        .find(|op| query.contains(&format!("{op}(")))
        .map_or_else(|| "other".into(), std::string::ToString::to_string)
}

impl LossyFdm {
    /// Every request answered until [`LossyFdm::rule`] says otherwise.
    pub async fn start() -> Self {
        let (pili, inner_url) = if let Some(program) = std::env::var_os("PILI_FDM_BIN") {
            let (pili, url) = PiliFdm::start(program.into());
            (Some(Mutex::new(pili)), url)
        } else {
            let inner = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let url = format!("http://{}/graphql", inner.local_addr().unwrap());
            tokio::spawn(async move {
                axum::serve(inner, pos_fdm_mock::app()).await.unwrap();
            });
            (None, url)
        };
        let line = Line {
            inner_url: Arc::new(Mutex::new(inner_url)),
            http: reqwest::Client::new(),
            sent: Arc::default(),
            rule: Arc::new(Mutex::new(Box::new(|_, _| Fate::Answer))),
            lose_statuses: Arc::default(),
        };
        let front = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = front.local_addr().unwrap();
        Self {
            url: format!("http://{addr}/graphql"),
            sent: Arc::clone(&line.sent),
            rule: Arc::clone(&line.rule),
            lose_statuses: Arc::clone(&line.lose_statuses),
            addr,
            front: Mutex::new(Some(tokio::spawn(accept(front, line.clone())))),
            line,
            pili,
        }
    }

    /// Whether the program of the Pili FDM answers, not the mock.
    pub fn is_pili(&self) -> bool {
        self.pili.is_some()
    }

    /// Off the network (cable pulled, power cut): connections are refused.
    pub async fn unplug(&self) {
        let front = self.front.lock().unwrap().take();
        if let Some(front) = front {
            front.abort();
            let _ = front.await;
        }
    }

    /// Back at the same address after [`LossyFdm::unplug`].
    pub async fn plug(&self) {
        let front = TcpListener::bind(self.addr).await.unwrap();
        *self.front.lock().unwrap() = Some(tokio::spawn(accept(front, self.line.clone())));
    }

    /// A power cut of the FDM. The Pili FDM is killed and started again on
    /// its buffer; the mock keeps its counters in memory and only leaves
    /// the network.
    pub async fn power_cut(&self) {
        self.unplug().await;
        if let Some(pili) = &self.pili {
            let mut pili = pili.lock().unwrap();
            pili.stop();
            let (child, url) = PiliFdm::spawn(&pili.program, pili.data.path());
            pili.child = child;
            *self.line.inner_url.lock().unwrap() = url;
        }
        self.plug().await;
    }

    /// Leave the next `count` status queries without an answer.
    pub fn lose_statuses(&self, count: usize) {
        self.lose_statuses.store(count, Ordering::SeqCst);
    }

    /// Decide each sign request's fate from its op and its index among
    /// sign requests (0 = the first one sent).
    pub fn rule(&self, rule: impl Fn(&str, usize) -> Fate + Send + Sync + 'static) {
        *self.rule.lock().unwrap() = Box::new(rule);
    }

    /// Lose the answer to the first `op` request, answer the rest.
    pub fn lose_first(&self, op: &'static str) {
        self.first(op, Fate::LoseAnswer);
    }

    /// Give the first `op` request this fate, answer the rest.
    pub fn first(&self, op: &'static str, fate: Fate) {
        let lost = Arc::new(Mutex::new(false));
        self.rule(move |o, _| {
            let mut lost = lost.lock().unwrap();
            if o == op && !*lost {
                *lost = true;
                fate
            } else {
                Fate::Answer
            }
        });
    }

    pub fn sent(&self) -> Vec<Sent> {
        self.sent.lock().unwrap().clone()
    }

    pub fn sent_op(&self, op: &str) -> Vec<Sent> {
        self.sent().into_iter().filter(|s| s.op == op).collect()
    }
}

async fn read_request(socket: &mut TcpStream) -> Option<String> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 8192];
    let header_end = loop {
        if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break i + 4;
        }
        let n = socket.read(&mut chunk).await.ok()?;
        if n == 0 {
            return None;
        }
        buf.extend_from_slice(&chunk[..n]);
    };
    let head = String::from_utf8_lossy(&buf[..header_end]).to_ascii_lowercase();
    let length: usize = head
        .lines()
        .find_map(|l| l.strip_prefix("content-length:"))
        .and_then(|v| v.trim().parse().ok())
        .unwrap_or(0);
    while buf.len() < header_end + length {
        let n = socket.read(&mut chunk).await.ok()?;
        if n == 0 {
            return None;
        }
        buf.extend_from_slice(&chunk[..n]);
    }
    Some(String::from_utf8_lossy(&buf[header_end..header_end + length]).into_owned())
}

async fn accept(front: TcpListener, line: Line) {
    while let Ok((socket, _)) = front.accept().await {
        tokio::spawn(serve(socket, line.clone()));
    }
}

/// One request, one answer, and the connection is closed.
async fn serve(mut socket: TcpStream, line: Line) {
    let Some(body) = read_request(&mut socket).await else {
        return;
    };
    let op = op_of(&body);
    let fate = if op == "other" {
        let lost = line
            .lose_statuses
            .try_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1))
            .is_ok();
        if lost {
            Fate::LoseRequest
        } else {
            Fate::Answer
        }
    } else {
        let index = line
            .sent
            .lock()
            .unwrap()
            .iter()
            .filter(|s| s.op != "other")
            .count();
        (line.rule.lock().unwrap())(&op, index)
    };
    let answer = if fate == Fate::LoseRequest {
        None
    } else {
        let inner_url = line.inner_url.lock().unwrap().clone();
        let text = line
            .http
            .post(inner_url)
            .header("content-type", "application/json")
            .body(body.clone())
            .send()
            .await
            .unwrap()
            .text()
            .await
            .unwrap();
        Some(text)
    };
    line.sent.lock().unwrap().push(Sent {
        op,
        body,
        fate,
        answer: answer.as_deref().map(|a| serde_json::from_str(a).unwrap()),
    });
    if let Fate::Delay(d) = fate {
        tokio::time::sleep(d).await;
    }
    let Some(answer) = answer else { return };
    let response = match fate {
        Fate::LoseAnswer | Fate::LoseRequest => return,
        Fate::BadGateway => "HTTP/1.1 502 Bad Gateway\r\ncontent-length: 0\r\n\r\n".to_string(),
        Fate::Answer | Fate::Delay(_) | Fate::CutAnswer => format!(
            "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\r\n{answer}",
            answer.len()
        ),
    };
    let sent = if fate == Fate::CutAnswer {
        &response.as_bytes()[..response.len() - answer.len() / 2]
    } else {
        response.as_bytes()
    };
    let _ = socket.write_all(sent).await;
}

impl super::harness::TestApp {
    /// Sign against `fdm` instead of the wiremock FDM. When the test ends,
    /// the archive must hold what `fdm` signed ([`super::reconcile`]).
    pub fn use_lossy_fdm(&self, fdm: &LossyFdm) {
        {
            let mut config = self.state.config.lock().unwrap();
            config.fdm_url.clone_from(&fdm.url);
            // The Pili FDM signs for real: no placeholder is accepted.
            config.fdm_simulator = !fdm.is_pili();
        }
        self.reconcile_with(Arc::clone(&fdm.sent));
    }
}
