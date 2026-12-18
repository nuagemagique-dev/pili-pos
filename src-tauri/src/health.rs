//! The answer of the local healthcheck (`127.0.0.1:9999/health`), kept apart
//! from the listener so it can be tested.

use std::future::Future;
use std::time::Duration;

use tokio::io::{AsyncWrite, AsyncWriteExt};

/// How long one connection may take, the database count included: a slow
/// client or a database that does not answer never holds the listener.
pub const CONNECTION_TIMEOUT: Duration = Duration::from_secs(2);

/// Connections answered at once; past it a new one is closed at once, so a
/// flood of connections cannot pile up database queries.
pub const MAX_CONNECTIONS: usize = 8;

/// The whole HTTP response. `outbox_pending` is the unsent `HubRise` outbox
/// count, or `None` when the database did not answer: a POS whose database is
/// broken is not "ok", so the monitor gets a 503 and `"status":"degraded"`
/// instead of a healthy answer with a made-up zero.
#[must_use]
pub fn http_response(uptime_secs: u64, outbox_pending: Option<i64>) -> String {
    let (status_line, body) = match outbox_pending {
        Some(pending) => (
            "200 OK",
            format!(r#"{{"status":"ok","uptime_secs":{uptime_secs},"outbox_pending":{pending}}}"#),
        ),
        None => (
            "503 Service Unavailable",
            format!(r#"{{"status":"degraded","uptime_secs":{uptime_secs}}}"#),
        ),
    };
    format!(
        "HTTP/1.1 {status_line}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

/// Answer one connection: wait for the outbox count (`None`: the database
/// did not answer), write the response and close. Gives up after `timeout`
/// and answers whether the response went out in time.
pub async fn answer<W, F>(
    stream: &mut W,
    uptime_secs: u64,
    outbox_pending: F,
    timeout: Duration,
) -> bool
where
    W: AsyncWrite + Unpin,
    F: Future<Output = Option<i64>>,
{
    tokio::time::timeout(timeout, async {
        let response = http_response(uptime_secs, outbox_pending.await);
        let _ = stream.write_all(response.as_bytes()).await;
        let _ = stream.shutdown().await;
    })
    .await
    .is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn split(response: &str) -> (&str, &str) {
        let (head, body) = response.split_once("\r\n\r\n").unwrap();
        (head, body)
    }

    #[test]
    fn a_working_database_answers_200_ok_with_the_count() {
        let response = http_response(42, Some(3));
        let (head, body) = split(&response);
        assert!(head.starts_with("HTTP/1.1 200 OK\r\n"));
        assert_eq!(
            body,
            r#"{"status":"ok","uptime_secs":42,"outbox_pending":3}"#
        );
        assert!(head.contains(&format!("Content-Length: {}", body.len())));
    }

    #[test]
    fn a_database_that_does_not_answer_is_503_degraded() {
        let response = http_response(7, None);
        let (head, body) = split(&response);
        assert!(head.starts_with("HTTP/1.1 503 Service Unavailable\r\n"));
        assert_eq!(body, r#"{"status":"degraded","uptime_secs":7}"#);
        assert!(!body.contains("outbox_pending"));
        assert!(head.contains(&format!("Content-Length: {}", body.len())));
    }

    #[tokio::test]
    async fn a_connection_is_answered_with_the_count() {
        let (mut ours, mut theirs) = tokio::io::duplex(1024);
        assert!(answer(&mut ours, 5, async { Some(2) }, CONNECTION_TIMEOUT).await);
        drop(ours);
        let mut got = String::new();
        tokio::io::AsyncReadExt::read_to_string(&mut theirs, &mut got)
            .await
            .unwrap();
        assert_eq!(got, http_response(5, Some(2)));
    }

    #[tokio::test(start_paused = true)]
    async fn a_database_that_never_answers_gives_up_after_the_timeout() {
        let (mut ours, _theirs) = tokio::io::duplex(1024);
        let started = tokio::time::Instant::now();
        let answered = answer(
            &mut ours,
            5,
            std::future::pending::<Option<i64>>(),
            CONNECTION_TIMEOUT,
        )
        .await;
        assert!(!answered);
        assert_eq!(started.elapsed(), CONNECTION_TIMEOUT);
    }

    #[tokio::test(start_paused = true)]
    async fn a_client_that_never_reads_gives_up_after_the_timeout() {
        // A 1 byte pipe nobody reads: the write blocks.
        let (mut ours, _theirs) = tokio::io::duplex(1);
        assert!(!answer(&mut ours, 5, async { Some(0) }, CONNECTION_TIMEOUT).await);
    }
}
