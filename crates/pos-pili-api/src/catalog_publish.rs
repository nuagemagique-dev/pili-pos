//! The publish of the merged catalog to the order hub (pili-api step 6b,
//! `POST /catalog/publish`; migration 100).
//!
//! The order hub's guide wants the menu published from the POS on a manual
//! export only. So the POS never publishes by itself: its whole-catalog
//! `PUT` always says `"publish": false` (the baseline never publishes
//! anyway), and a publish is asked for only when a manager presses
//! "Synchroniser le menu" (or the older "Exporter le catalogue"): the
//! engine runs the sync pass (push, then pull) and then calls [`request`].
//!
//! - Each request has a `request_id` (a UUID), written before it is sent:
//!   a request whose answer never came (the network) keeps it, and the next
//!   press sends the same one, which pili-api does once.
//! - 202 `{publish_id, request_id, state, reason, changes_version,
//!   requested_at, published_at}`: `queued`, `held` (pili-api waits, for
//!   instance for the owner's confirmation of the first merged publish),
//!   `published` or `failed`. The row keeps the last state.
//! - A request `queued` or `held` is read again by the worker's pass with
//!   the same `request_id` ([`poll`]), for at most a day: that reads the
//!   state, it asks for nothing new.

use std::sync::{Arc, Mutex};

use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;

use crate::catalog_sync::ErrorKind;
use crate::client::Client;
use crate::errors::{ApiError, Result};
use crate::poller::lock;
use crate::sync_state;
use crate::types::{PublishAnswer, PublishRequest};

/// A `queued` request is read again at most this often (seconds).
const POLL_QUEUED_SECS: i64 = 30;
/// A `held` one (pili-api waits for someone) at most this often.
const POLL_HELD_SECS: i64 = 5 * 60;
/// A request is read again for at most this long after it was made.
const POLL_FOR_HOURS: i64 = 24;

/// The last publish request, as the panel shows it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct PublishState {
    pub request_id: String,
    /// Who pressed the button (the operator's name).
    pub requested_by: String,
    /// When (SQLite UTC).
    pub requested_at: String,
    /// `sending` (no answer yet: the next press sends it again), `queued`,
    /// `held`, `published` or `failed`.
    pub state: String,
    /// pili-api's reason (`held`, `failed`).
    pub reason: Option<String>,
    pub publish_id: Option<String>,
    /// The feed version the publish reflects.
    pub changes_version: Option<i64>,
    /// When the catalog was published (pili-api's time).
    pub published_at: Option<String>,
    /// The request could not be sent or was refused: the detail.
    pub error: Option<String>,
    /// The kind of `error` ([`ErrorKind`]).
    pub error_code: Option<String>,
    /// When the state was last read (SQLite UTC).
    pub checked_at: Option<String>,
}

/// The last request, if any.
pub fn last(conn: &Connection) -> Result<Option<PublishState>> {
    Ok(conn
        .query_row(
            "SELECT request_id, requested_by, requested_at, state, reason, publish_id,
                    changes_version, published_at, error, error_code, checked_at
             FROM catalog_publish_requests ORDER BY id DESC LIMIT 1",
            [],
            |r| {
                Ok(PublishState {
                    request_id: r.get(0)?,
                    requested_by: r.get(1)?,
                    requested_at: r.get(2)?,
                    state: r.get(3)?,
                    reason: r.get(4)?,
                    publish_id: r.get(5)?,
                    changes_version: r.get(6)?,
                    published_at: r.get(7)?,
                    error: r.get(8)?,
                    error_code: r.get(9)?,
                    checked_at: r.get(10)?,
                })
            },
        )
        .optional()?)
}

/// What [`request`] did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Requested {
    /// The state now (`None`: nothing was written, which does not happen).
    pub state: Option<PublishState>,
    pub unauthorized: bool,
}

/// The `request_id` of the next request: the last one again while it got
/// no answer (`sending`), else a new one, written before it is sent.
fn next_request(conn: &Connection, requested_by: &str) -> Result<String> {
    if let Some(last) = last(conn)?
        && last.state == "sending"
    {
        conn.execute(
            "UPDATE catalog_publish_requests SET requested_by = ?2 WHERE request_id = ?1",
            params![last.request_id, requested_by],
        )?;
        return Ok(last.request_id);
    }
    let id = uuid::Uuid::new_v4().to_string();
    conn.execute(
        "INSERT INTO catalog_publish_requests (request_id, requested_by) VALUES (?1, ?2)",
        params![id, requested_by],
    )?;
    Ok(id)
}

/// Ask pili-api to publish the merged catalog (a manager's press, after
/// the sync pass). The answer, or the failure, is kept.
pub async fn request(
    db: &Arc<Mutex<Connection>>,
    client: &Client,
    requested_by: &str,
) -> Result<Requested> {
    let request_id = next_request(&lock(db), requested_by)?;
    let mut out = Requested::default();
    send(db, client, &request_id, &mut out).await?;
    out.state = last(&lock(db))?;
    Ok(out)
}

/// Read again the last request while it is `queued` or `held`, made less
/// than a day ago and not read for a while: the same `request_id`, so it
/// asks for nothing new.
pub async fn poll(db: &Arc<Mutex<Connection>>, client: &Client) -> Result<()> {
    let due: Option<String> = lock(db)
        .query_row(
            "SELECT request_id FROM catalog_publish_requests
             WHERE id = (SELECT MAX(id) FROM catalog_publish_requests)
               AND state IN ('queued', 'held')
               AND requested_at > datetime('now', ?1)
               AND (checked_at IS NULL OR checked_at <= datetime('now',
                    CASE state WHEN 'held' THEN ?2 ELSE ?3 END))",
            params![
                format!("-{POLL_FOR_HOURS} hours"),
                format!("-{POLL_HELD_SECS} seconds"),
                format!("-{POLL_QUEUED_SECS} seconds"),
            ],
            |r| r.get(0),
        )
        .optional()?;
    let Some(request_id) = due else {
        return Ok(());
    };
    let mut out = Requested::default();
    send(db, client, &request_id, &mut out).await
}

async fn send(
    db: &Arc<Mutex<Connection>>,
    client: &Client,
    request_id: &str,
    out: &mut Requested,
) -> Result<()> {
    let body = PublishRequest {
        request_id: request_id.to_string(),
    };
    let answer = client
        .post_json::<_, Option<PublishAnswer>>("/catalog/publish", &body)
        .await;
    let db = lock(db);
    match answer {
        Ok(answer) => record(&db, request_id, &answer.unwrap_or_default())?,
        Err(ApiError::Unauthorized) => {
            sync_state::set_auth_error(&db)?;
            out.unauthorized = true;
            failed(
                &db,
                request_id,
                "sending",
                "pili-api refused the token",
                "refused",
            )?;
        }
        Err(e) => {
            // Refused (a 4xx but 429): failed for good. Anything else: no
            // answer, the next press sends the same request again.
            let kind = ErrorKind::of(&e);
            let state = if kind == ErrorKind::Refused {
                "failed"
            } else {
                "sending"
            };
            tracing::warn!(error = %e, request_id, "catalog publish request");
            failed(&db, request_id, state, &e.to_string(), kind.as_str())?;
        }
    }
    Ok(())
}

/// Keep pili-api's answer.
fn record(conn: &Connection, request_id: &str, answer: &PublishAnswer) -> Result<()> {
    let state = match answer.state.as_str() {
        s @ ("queued" | "held" | "published" | "failed") => s,
        other => {
            tracing::warn!(
                state = other,
                "catalog publish: unknown state, read as queued"
            );
            "queued"
        }
    };
    conn.execute(
        "UPDATE catalog_publish_requests
         SET state = ?2, reason = ?3, publish_id = COALESCE(?4, publish_id),
             changes_version = COALESCE(?5, changes_version),
             server_requested_at = COALESCE(?6, server_requested_at),
             published_at = COALESCE(?7, published_at),
             error = NULL, error_code = NULL, checked_at = datetime('now')
         WHERE request_id = ?1",
        params![
            request_id,
            state,
            answer.reason,
            answer.publish_id,
            answer.changes_version,
            answer.requested_at,
            answer.published_at
        ],
    )?;
    tracing::info!(request_id, state, reason = ?answer.reason, "catalog publish");
    Ok(())
}

fn failed(conn: &Connection, request_id: &str, state: &str, error: &str, kind: &str) -> Result<()> {
    conn.execute(
        "UPDATE catalog_publish_requests
         SET state = ?2, error = ?3, error_code = ?4, checked_at = datetime('now')
         WHERE request_id = ?1 AND state IN ('sending', 'queued', 'held')",
        params![request_id, state, error, kind],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use pos_db::schema::run_migrations;

    #[test]
    fn an_unanswered_request_is_sent_again_with_its_id() {
        let c = Connection::open_in_memory().unwrap();
        run_migrations(&c).unwrap();
        let first = next_request(&c, "Marie").unwrap();
        assert_eq!(next_request(&c, "Paul").unwrap(), first, "no answer yet");
        record(
            &c,
            &first,
            &PublishAnswer {
                state: "queued".into(),
                publish_id: Some("p1".into()),
                ..Default::default()
            },
        )
        .unwrap();
        let state = last(&c).unwrap().unwrap();
        assert_eq!(
            (state.state.as_str(), state.requested_by.as_str()),
            ("queued", "Paul")
        );
        assert_ne!(
            next_request(&c, "Paul").unwrap(),
            first,
            "answered: a new one"
        );
    }
}
