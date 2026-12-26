//! Runs a [`Session`] over TCP, with the clock the session does not have:
//! the simulator, or a serial device server on the LAN in front of the
//! scale. One conversation at a time: a weighing holds the link until it
//! ends.

use std::sync::Mutex as StdMutex;
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::{Mutex, Notify};

use crate::frame::{CheckValue, Decoder, EOT, PriceDigits};
use crate::session::{CheckEvent, Failure, Output, Progress, Reading, Session, WeighRequest};

#[derive(Debug, Clone)]
pub struct DriverConfig {
    pub digits: PriceDigits,
    pub check_values: Vec<CheckValue>,
    /// The whole weighing, from the price to the reading.
    pub weigh_timeout: Duration,
    /// Silence before a request goes again.
    pub answer_timeout: Duration,
    /// Between two `EOT ENQ` (the spec's example waits 100 ms).
    pub poll_interval: Duration,
}

impl DriverConfig {
    pub fn new(
        digits: PriceDigits,
        check_values: Vec<CheckValue>,
        weigh_timeout: Duration,
    ) -> Self {
        Self {
            digits,
            check_values,
            weigh_timeout,
            answer_timeout: Duration::from_millis(1000),
            poll_interval: Duration::from_millis(150),
        }
    }
}

/// The end of a weighing, with the check's steps for the audit log (they
/// count even when the weighing failed).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WeighOutcome {
    pub result: Result<Reading, Failure>,
    pub checks: Vec<CheckEvent>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProbeOutcome {
    pub result: Result<(), Failure>,
    pub checks: Vec<CheckEvent>,
}

/// The link and the busy flag for one conversation. Dropped before it
/// finished (the weighing future was dropped), it still clears the busy
/// flag and drops the link, whose state is then unknown.
struct Held<'a> {
    slot: tokio::sync::MutexGuard<'a, Option<TcpStream>>,
    busy: &'a StdMutex<bool>,
    finished: bool,
}

impl<'a> Held<'a> {
    fn take(
        slot: tokio::sync::MutexGuard<'a, Option<TcpStream>>,
        busy: &'a StdMutex<bool>,
    ) -> Self {
        if let Ok(mut b) = busy.lock() {
            *b = true;
        }
        Self {
            slot,
            busy,
            finished: false,
        }
    }
}

impl Drop for Held<'_> {
    fn drop(&mut self) {
        if !self.finished {
            *self.slot = None;
        }
        if let Ok(mut b) = self.busy.lock() {
            *b = false;
        }
    }
}

#[derive(Debug)]
pub struct ScaleDriver {
    config: DriverConfig,
    /// `host:port`.
    address: String,
    /// Held for a whole conversation; empty until connected or after a
    /// lost link.
    link: Mutex<Option<TcpStream>>,
    cancel: Notify,
    busy: StdMutex<bool>,
}

impl ScaleDriver {
    pub fn new(config: DriverConfig, address: String) -> Self {
        Self {
            config,
            address,
            link: Mutex::new(None),
            cancel: Notify::new(),
            busy: StdMutex::new(false),
        }
    }

    /// True while a weighing holds the link.
    pub fn is_busy(&self) -> bool {
        self.busy.lock().is_ok_and(|b| *b)
    }

    /// Ends the running weighing, if any, with [`Failure::Cancelled`].
    pub fn cancel(&self) {
        self.cancel.notify_waiters();
    }

    async fn connect(&self) -> Option<TcpStream> {
        let connect = TcpStream::connect(&self.address);
        let stream = tokio::time::timeout(self.config.answer_timeout, connect)
            .await
            .ok()?
            .ok()?;
        let _ = stream.set_nodelay(true);
        Some(stream)
    }

    /// Weigh once. `on_progress` is told where it stands.
    pub async fn weigh(
        &self,
        request: WeighRequest,
        on_progress: impl Fn(Progress) + Send,
    ) -> WeighOutcome {
        let session = Session::weighing(
            request,
            self.config.digits,
            self.config.check_values.clone(),
        );
        let (result, checks) = self
            .run(session, self.config.weigh_timeout, on_progress)
            .await;
        WeighOutcome {
            result: result.and_then(|r| r.ok_or(Failure::Unreachable)),
            checks,
        }
    }

    /// Whether the scale answers; runs the software check if it asks.
    pub async fn probe(&self) -> ProbeOutcome {
        let session = Session::probe(self.config.digits, self.config.check_values.clone());
        let limit = self.config.answer_timeout * 4;
        let (result, checks) = self.run(session, limit, |_| {}).await;
        ProbeOutcome {
            result: result.map(|_| ()),
            checks,
        }
    }

    async fn run(
        &self,
        mut session: Session,
        limit: Duration,
        on_progress: impl Fn(Progress) + Send,
    ) -> (Result<Option<Reading>, Failure>, Vec<CheckEvent>) {
        let mut held = Held::take(self.link.lock().await, &self.busy);
        let mut checks = Vec::new();
        let result = self
            .converse(
                &mut held.slot,
                &mut session,
                limit,
                &on_progress,
                &mut checks,
            )
            .await;
        // A conversation cut short leaves the scale mid-exchange: late
        // bytes would feed the next one. Start the next one afresh.
        if matches!(result, Err(Failure::Cancelled | Failure::TimedOut)) {
            *held.slot = None;
        }
        held.finished = true;
        (result, checks)
    }

    async fn converse(
        &self,
        slot: &mut Option<TcpStream>,
        session: &mut Session,
        limit: Duration,
        on_progress: &(impl Fn(Progress) + Send),
        checks: &mut Vec<CheckEvent>,
    ) -> Result<Option<Reading>, Failure> {
        if slot.is_none() {
            *slot = self.connect().await;
        }
        let Some(link) = slot.as_mut() else {
            return Err(Failure::Unreachable);
        };
        // Registered before the first await that can be cancelled.
        let cancelled = self.cancel.notified();
        tokio::pin!(cancelled);
        cancelled.as_mut().enable();
        let deadline = tokio::time::Instant::now() + limit;
        let mut decoder = Decoder::default();
        let mut buffer = [0u8; 128];
        let mut outputs = session.start();
        loop {
            for output in std::mem::take(&mut outputs) {
                match output {
                    Output::Send(bytes) => {
                        if link.write_all(&bytes).await.is_err() {
                            *slot = None;
                            return Err(Failure::Unreachable);
                        }
                    }
                    Output::SendLater(bytes) => {
                        tokio::select! {
                            () = tokio::time::sleep(self.config.poll_interval) => {}
                            () = &mut cancelled => {
                                let _ = link.write_all(&[EOT]).await;
                                return Err(Failure::Cancelled);
                            }
                            () = tokio::time::sleep_until(deadline) => {
                                let _ = link.write_all(&[EOT]).await;
                                return Err(Failure::TimedOut);
                            }
                        }
                        if link.write_all(&bytes).await.is_err() {
                            *slot = None;
                            return Err(Failure::Unreachable);
                        }
                    }
                    Output::Progress(progress) => on_progress(progress),
                    Output::Check(event) => checks.push(event),
                    Output::Done(reading) => return Ok(Some(reading)),
                    Output::Connected => return Ok(None),
                    Output::Failed(failure) => {
                        if failure == Failure::Unreachable {
                            *slot = None;
                        }
                        return Err(failure);
                    }
                }
            }
            tokio::select! {
                () = &mut cancelled => {
                    let _ = link.write_all(&[EOT]).await;
                    return Err(Failure::Cancelled);
                }
                () = tokio::time::sleep_until(deadline) => {
                    let _ = link.write_all(&[EOT]).await;
                    return Err(Failure::TimedOut);
                }
                read = tokio::time::timeout(self.config.answer_timeout, link.read(&mut buffer)) => {
                    match read {
                        Err(_) => outputs = session.on_silence(),
                        Ok(Ok(0) | Err(_)) => {
                            *slot = None;
                            return Err(Failure::Unreachable);
                        }
                        Ok(Ok(n)) => {
                            for message in decoder.push(&buffer[..n]) {
                                outputs.extend(session.on_message(message));
                            }
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// A scale that takes every connection and never answers; counts
    /// the connections.
    async fn silent_scale() -> (String, Arc<AtomicUsize>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap().to_string();
        let accepted = Arc::new(AtomicUsize::new(0));
        let count = Arc::clone(&accepted);
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                count.fetch_add(1, Ordering::SeqCst);
                tokio::spawn(async move {
                    let mut sink = [0u8; 64];
                    while matches!(stream.read(&mut sink).await, Ok(n) if n > 0) {}
                });
            }
        });
        (address, accepted)
    }

    fn driver(address: String) -> ScaleDriver {
        // Well under the three unanswered sends (300 ms) after which the
        // scale is unreachable: equal limits made the result a race.
        let mut config =
            DriverConfig::new(PriceDigits::Five, Vec::new(), Duration::from_millis(150));
        config.answer_timeout = Duration::from_millis(100);
        config.poll_interval = Duration::from_millis(20);
        ScaleDriver::new(config, address)
    }

    fn request() -> WeighRequest {
        WeighRequest {
            unit_price_cents: 1990,
            tare_grams: None,
            text: None,
        }
    }

    #[tokio::test]
    async fn a_timed_out_weighing_drops_the_link() {
        let (address, accepted) = silent_scale().await;
        let scale = driver(address);
        let first = scale.weigh(request(), |_| {}).await;
        assert_eq!(first.result, Err(Failure::TimedOut));
        assert!(!scale.is_busy());
        let second = scale.weigh(request(), |_| {}).await;
        assert_eq!(second.result, Err(Failure::TimedOut));
        assert_eq!(
            accepted.load(Ordering::SeqCst),
            2,
            "the next weighing starts on a new link"
        );
    }

    #[tokio::test]
    async fn a_dropped_weighing_is_not_left_busy_and_drops_the_link() {
        let (address, accepted) = silent_scale().await;
        let scale = driver(address);
        let cut =
            tokio::time::timeout(Duration::from_millis(50), scale.weigh(request(), |_| {})).await;
        assert!(cut.is_err(), "the weighing was cut off");
        assert!(!scale.is_busy());
        let next = scale.weigh(request(), |_| {}).await;
        assert_eq!(next.result, Err(Failure::TimedOut));
        assert_eq!(accepted.load(Ordering::SeqCst), 2);
    }
}
