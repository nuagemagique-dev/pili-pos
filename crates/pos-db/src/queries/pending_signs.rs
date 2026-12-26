//! Sign requests stored before they are sent (migration 10): at most
//! one is open, waiting for the FDM's answer.

use rusqlite::{Connection, OptionalExtension, params};

/// A request to store before sending it.
#[derive(Debug)]
pub struct NewPendingSign<'a> {
    pub event_label: &'a str,
    pub first_ticket_no: i64,
    pub ticket_count: i64,
    pub mutation: &'a str,
    pub is_training: bool,
    pub request_body: &'a str,
    pub archive_json: &'a str,
    pub kind: &'a str,
    pub subject: &'a str,
    pub order_id: Option<i64>,
    pub context_json: &'a str,
    pub user_insz: &'a str,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingSign {
    pub id: i64,
    pub event_label: String,
    pub first_ticket_no: i64,
    pub ticket_count: i64,
    pub mutation: String,
    pub is_training: bool,
    pub request_body: String,
    pub archive_json: String,
    pub kind: String,
    pub subject: String,
    pub order_id: Option<i64>,
    pub context_json: String,
    pub user_insz: String,
    pub status: String,
    pub attempts: i64,
    pub last_error: Option<String>,
    pub fiscal_event_id: Option<i64>,
    /// Identical well-formed refusals in a row (migration 105).
    pub refusals: i64,
    /// The codes of that refusal, sorted, comma separated.
    pub refusal_codes: Option<String>,
}

/// How a request ended without being signed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unsigned {
    /// The FDM refused it.
    Refused,
    /// It never reached the FDM.
    NotSent,
}

pub fn insert_open(conn: &Connection, new: &NewPendingSign<'_>) -> rusqlite::Result<i64> {
    conn.execute(
        "INSERT INTO pending_signs (event_label, first_ticket_no, ticket_count, mutation,
            is_training, request_body, archive_json, kind, subject, order_id, context_json,
            user_insz)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
        params![
            new.event_label,
            new.first_ticket_no,
            new.ticket_count,
            new.mutation,
            new.is_training,
            new.request_body,
            new.archive_json,
            new.kind,
            new.subject,
            new.order_id,
            new.context_json,
            new.user_insz,
        ],
    )?;
    Ok(conn.last_insert_rowid())
}

const COLUMNS: &str = "id, event_label, first_ticket_no, ticket_count, mutation, is_training,
    request_body, archive_json, kind, subject, order_id, context_json, user_insz, status,
    attempts, last_error, fiscal_event_id, refusals, refusal_codes";

fn from_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<PendingSign> {
    Ok(PendingSign {
        id: r.get(0)?,
        event_label: r.get(1)?,
        first_ticket_no: r.get(2)?,
        ticket_count: r.get(3)?,
        mutation: r.get(4)?,
        is_training: r.get(5)?,
        request_body: r.get(6)?,
        archive_json: r.get(7)?,
        kind: r.get(8)?,
        subject: r.get(9)?,
        order_id: r.get(10)?,
        context_json: r.get(11)?,
        user_insz: r.get(12)?,
        status: r.get(13)?,
        attempts: r.get(14)?,
        last_error: r.get(15)?,
        fiscal_event_id: r.get(16)?,
        refusals: r.get(17)?,
        refusal_codes: r.get(18)?,
    })
}

/// The open request, if any.
pub fn open(conn: &Connection) -> rusqlite::Result<Option<PendingSign>> {
    conn.query_row(
        &format!("SELECT {COLUMNS} FROM pending_signs WHERE status = 'open'"),
        [],
        from_row,
    )
    .optional()
}

pub fn get(conn: &Connection, id: i64) -> rusqlite::Result<Option<PendingSign>> {
    conn.query_row(
        &format!("SELECT {COLUMNS} FROM pending_signs WHERE id = ?1"),
        [id],
        from_row,
    )
    .optional()
}

/// One more send of the open request, and what it got: anything but a
/// well-formed refusal (a lost or unreadable answer, a signature that
/// did not match or could not be archived). The run of refusals ends.
pub fn record_attempt(conn: &Connection, id: i64, error: Option<&str>) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE pending_signs SET attempts = attempts + 1, last_error = ?2,
            refusals = 0, refusal_codes = NULL
         WHERE id = ?1 AND status = 'open'",
        params![id, error],
    )?;
    Ok(())
}

/// One more send of the open request, answered by the FDM with a
/// well-formed refusal whose `codes` (sorted, comma separated) do not
/// say whether it was signed. The run grows when the codes are those of
/// the previous answer, else starts again at one.
pub fn record_refusal(
    conn: &Connection,
    id: i64,
    codes: &str,
    error: &str,
) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE pending_signs SET attempts = attempts + 1, last_error = ?3,
            refusals = CASE WHEN refusal_codes IS ?2 THEN refusals + 1 ELSE 1 END,
            refusal_codes = ?2
         WHERE id = ?1 AND status = 'open'",
        params![id, codes, error],
    )?;
    Ok(())
}

/// An open request a manager closed (`pending_sign_closures`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Closure {
    pub pending_sign_id: i64,
    pub event_label: String,
    pub first_ticket_no: i64,
    pub kind: String,
    pub refusals: i64,
    pub refusal_codes: String,
    pub last_answer: String,
}

/// Close open request `id` as `refused` for manager `closed_by`, only
/// when its last `min_refusals` answers (at least) were the same
/// well-formed refusal, and write the audit row, both or neither.
/// `None` when the request is not open or not refused enough.
pub fn close_refused(
    conn: &Connection,
    id: i64,
    min_refusals: i64,
    closed_by: &str,
) -> rusqlite::Result<Option<Closure>> {
    super::with_savepoint(conn, |conn| {
        let inserted = conn.execute(
            "INSERT INTO pending_sign_closures (pending_sign_id, event_label, first_ticket_no,
                kind, subject, refusals, refusal_codes, last_answer, closed_by)
             SELECT id, event_label, first_ticket_no, kind, subject, refusals, refusal_codes,
                COALESCE(last_error, ''), ?3
             FROM pending_signs
             WHERE id = ?1 AND status = 'open' AND refusals >= ?2 AND ?2 > 0
                AND refusal_codes IS NOT NULL AND refusal_codes <> ''",
            params![id, min_refusals, closed_by],
        )?;
        if inserted == 0 {
            return Ok(None);
        }
        conn.execute(
            "UPDATE pending_signs SET status = 'refused',
                resolved_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
             WHERE id = ?1 AND status = 'open'",
            [id],
        )?;
        conn.query_row(
            "SELECT pending_sign_id, event_label, first_ticket_no, kind, refusals,
                refusal_codes, last_answer
             FROM pending_sign_closures WHERE pending_sign_id = ?1",
            [id],
            |r| {
                Ok(Closure {
                    pending_sign_id: r.get(0)?,
                    event_label: r.get(1)?,
                    first_ticket_no: r.get(2)?,
                    kind: r.get(3)?,
                    refusals: r.get(4)?,
                    refusal_codes: r.get(5)?,
                    last_answer: r.get(6)?,
                })
            },
        )
        .map(Some)
    })
}

/// The request was not signed: its ticket number was never used.
pub fn mark_unsigned(
    conn: &Connection,
    id: i64,
    how: Unsigned,
    error: &str,
) -> rusqlite::Result<()> {
    let status = match how {
        Unsigned::Refused => "refused",
        Unsigned::NotSent => "not_sent",
    };
    conn.execute(
        "UPDATE pending_signs SET status = ?2, last_error = ?3,
            resolved_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
         WHERE id = ?1 AND status = 'open'",
        params![id, status, error],
    )?;
    Ok(())
}

/// The request was signed and its event archived (call in that
/// transaction). `context_json` replaces the stored context.
pub fn mark_signed(
    conn: &Connection,
    id: i64,
    fiscal_event_id: i64,
    context_json: &str,
) -> rusqlite::Result<()> {
    let changed = conn.execute(
        "UPDATE pending_signs SET status = 'signed', fiscal_event_id = ?2, context_json = ?3,
            last_error = NULL, resolved_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
         WHERE id = ?1 AND status = 'open'",
        params![id, fiscal_event_id, context_json],
    )?;
    if changed == 1 {
        Ok(())
    } else {
        Err(rusqlite::Error::QueryReturnedNoRows)
    }
}

/// The operator of signed request `id` has not seen it yet (call in the
/// archive transaction): their retry comes back to it.
pub fn remember_late(conn: &Connection, id: i64) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO late_sign_answers (pending_sign_id) VALUES (?1)",
        [id],
    )?;
    Ok(())
}

/// The last late answer to `kind` and `subject` that no retry was given
/// yet, archived less than `within` ago.
pub fn late(
    conn: &Connection,
    kind: &str,
    subject: &str,
    within: std::time::Duration,
) -> rusqlite::Result<Option<PendingSign>> {
    conn.query_row(
        &format!(
            "SELECT {COLUMNS} FROM pending_signs
             WHERE kind = ?1 AND subject = ?2 AND status = 'signed' AND id IN (
                SELECT pending_sign_id FROM late_sign_answers
                WHERE claimed_at IS NULL
                  AND abs(julianday('now') - julianday(archived_at)) * 86400.0 < ?3)
             ORDER BY id DESC LIMIT 1"
        ),
        params![kind, subject, within.as_secs_f64()],
        from_row,
    )
    .optional()
}

/// What late answer `id` prints and opens is done.
pub fn late_followed_up(conn: &Connection, id: i64) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE late_sign_answers SET followed_up_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
         WHERE pending_sign_id = ?1 AND followed_up_at IS NULL AND claimed_at IS NULL",
        [id],
    )?;
    Ok(())
}

/// Whether [`late_followed_up`] was reached for late answer `id`.
pub fn is_late_followed_up(conn: &Connection, id: i64) -> rusqlite::Result<bool> {
    conn.query_row(
        "SELECT followed_up_at IS NOT NULL FROM late_sign_answers WHERE pending_sign_id = ?1",
        [id],
        |r| r.get(0),
    )
}

/// The operator saw late answer `id`: the same operation again is a new one.
pub fn claim_late(conn: &Connection, id: i64) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE late_sign_answers SET claimed_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
         WHERE pending_sign_id = ?1 AND claimed_at IS NULL",
        [id],
    )?;
    Ok(())
}

/// The archived events of signed request `row` (archive id, FDM answer), in
/// the order they were signed.
pub fn events_of(conn: &Connection, row: &PendingSign) -> rusqlite::Result<Vec<(i64, String)>> {
    conn.prepare(
        "SELECT id, fdm_response_json FROM fiscal_events
         WHERE event_type = ?1 AND sequence_number >= ?2 AND sequence_number < ?2 + ?3
         ORDER BY sequence_number",
    )?
    .query_map(
        params![row.event_label, row.first_ticket_no, row.ticket_count],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?
    .collect()
}

/// The signed request that archived event `event_id`: a Z is one request for
/// two events, archived one after the other (`ticket_count`).
pub fn of_event(conn: &Connection, event_id: i64) -> rusqlite::Result<Option<PendingSign>> {
    conn.query_row(
        &format!(
            "SELECT {COLUMNS} FROM pending_signs
             WHERE fiscal_event_id IN (?1, ?1 - 1) AND status = 'signed'
                AND fiscal_event_id + ticket_count > ?1"
        ),
        [event_id],
        from_row,
    )
    .optional()
}

/// Whether the order has a request waiting for its answer.
pub fn order_has_open(conn: &Connection, order_id: i64) -> rusqlite::Result<bool> {
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM pending_signs WHERE order_id = ?1 AND status = 'open')",
        [order_id],
        |r| r.get(0),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn conn() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        crate::migrate::run_migrations(&conn).unwrap();
        conn
    }

    fn new(subject: &str) -> NewPendingSign<'_> {
        NewPendingSign {
            event_label: "N",
            first_ticket_no: 7,
            ticket_count: 1,
            mutation: "signSale",
            is_training: false,
            request_body: "{}",
            archive_json: "[]",
            kind: "sale",
            subject,
            order_id: Some(3),
            context_json: r#"{"email":"a@b.be"}"#,
            user_insz: "12345678901",
        }
    }

    fn archived_event(conn: &Connection) -> i64 {
        conn.execute(
            "INSERT INTO fiscal_events (event_type, sequence_number, pos_id, terminal_id,
                user_insz, event_data_json, fdm_response_json)
             VALUES ('N', 7, 'P', 'T', 'U', '{}', '{}')",
            [],
        )
        .unwrap();
        conn.last_insert_rowid()
    }

    #[test]
    fn one_request_is_open_at_a_time() {
        let conn = conn();
        let id = insert_open(&conn, &new("3")).unwrap();
        assert!(insert_open(&conn, &new("4")).is_err());
        assert_eq!(open(&conn).unwrap().unwrap().id, id);
        assert!(order_has_open(&conn, 3).unwrap());

        mark_unsigned(&conn, id, Unsigned::Refused, "BUFFER_FULL").unwrap();
        assert!(open(&conn).unwrap().is_none());
        assert!(!order_has_open(&conn, 3).unwrap());
        insert_open(&conn, &new("4")).unwrap();
    }

    #[test]
    fn an_event_finds_its_request_also_as_the_second_of_a_pair() {
        let conn = conn();
        let first = archived_event(&conn);
        conn.execute(
            "INSERT INTO fiscal_events (event_type, sequence_number, pos_id, terminal_id,
                user_insz, event_data_json, fdm_response_json)
             VALUES ('N', 8, 'P', 'T', 'U', '{}', '{}'), ('N', 9, 'P', 'T', 'U', '{}', '{}')",
            [],
        )
        .unwrap();
        let mut pair = new("z");
        pair.ticket_count = 2;
        let id = insert_open(&conn, &pair).unwrap();
        assert_eq!(of_event(&conn, first).unwrap(), None, "still open");
        mark_signed(&conn, id, first, "{}").unwrap();
        let found = |event: i64| of_event(&conn, event).unwrap().map(|r| r.id);
        assert_eq!(found(first), Some(id));
        assert_eq!(found(first + 1), Some(id));
        assert_eq!(found(first + 2), None, "an event of its own");
    }

    /// A late answer is given back once, to its own operation, and not for
    /// ever: the same movement an hour later is a new one.
    #[test]
    fn a_late_answer_is_given_back_once_and_expires() {
        const WINDOW: std::time::Duration = std::time::Duration::from_mins(10);
        let conn = conn();
        let event = archived_event(&conn);
        let signed = |subject: &str| {
            let id = insert_open(&conn, &new(subject)).unwrap();
            mark_signed(&conn, id, event, "{}").unwrap();
            id
        };
        let late_id = |kind: &str, subject: &str| {
            late(&conn, kind, subject, WINDOW)
                .unwrap()
                .map(|row| row.id)
        };
        signed("answered");
        assert_eq!(late_id("sale", "answered"), None, "nobody was gone");

        let a = signed("a");
        remember_late(&conn, a).unwrap();
        assert_eq!(late_id("sale", "b"), None);
        assert_eq!(late_id("refund", "a"), None);
        assert_eq!(late_id("sale", "a"), Some(a));
        let events = events_of(&conn, &get(&conn, a).unwrap().unwrap()).unwrap();
        assert_eq!(events, vec![(event, "{}".to_string())]);
        claim_late(&conn, a).unwrap();
        assert_eq!(late_id("sale", "a"), None);

        for (subject, age, found) in [("9", "-9 minutes", true), ("11", "-11 minutes", false)] {
            let id = signed(subject);
            conn.execute(
                "INSERT INTO late_sign_answers (pending_sign_id, archived_at)
                 VALUES (?1, strftime('%Y-%m-%dT%H:%M:%fZ', 'now', ?2))",
                params![id, age],
            )
            .unwrap();
            assert_eq!(late_id("sale", subject), found.then_some(id), "{subject}");
        }

        for sql in [
            "DELETE FROM late_sign_answers",
            "UPDATE late_sign_answers SET archived_at = 'x'",
            "UPDATE late_sign_answers SET claimed_at = NULL WHERE claimed_at IS NOT NULL",
        ] {
            assert!(conn.execute(sql, []).is_err(), "{sql}");
        }
    }

    /// Followed up once, then claimed once; a till that died before leaves
    /// neither, and its operator's retry finds the event.
    #[test]
    fn an_event_is_followed_up_once_then_claimed() {
        const WINDOW: std::time::Duration = std::time::Duration::from_mins(10);
        let conn = conn();
        let event = archived_event(&conn);
        let id = insert_open(&conn, &new("a")).unwrap();
        mark_signed(&conn, id, event, "{}").unwrap();
        remember_late(&conn, id).unwrap();
        assert!(!is_late_followed_up(&conn, id).unwrap());
        assert!(late(&conn, "sale", "a", WINDOW).unwrap().is_some());

        late_followed_up(&conn, id).unwrap();
        assert!(is_late_followed_up(&conn, id).unwrap());
        assert!(late(&conn, "sale", "a", WINDOW).unwrap().is_some());
        for sql in [
            "UPDATE late_sign_answers SET followed_up_at = 'x'",
            "UPDATE late_sign_answers SET followed_up_at = NULL",
        ] {
            assert!(conn.execute(sql, []).is_err(), "{sql}");
        }

        claim_late(&conn, id).unwrap();
        assert!(late(&conn, "sale", "a", WINDOW).unwrap().is_none());
    }

    #[test]
    fn what_was_sent_never_changes_nor_goes() {
        let conn = conn();
        let id = insert_open(&conn, &new("3")).unwrap();
        for sql in [
            "UPDATE pending_signs SET request_body = 'x'",
            "UPDATE pending_signs SET first_ticket_no = 8",
            "UPDATE pending_signs SET archive_json = '[1]'",
            "UPDATE pending_signs SET context_json = '{}'",
            "DELETE FROM pending_signs",
        ] {
            assert!(conn.execute(sql, []).is_err(), "{sql}");
        }
        record_attempt(&conn, id, Some("timeout")).unwrap();
        let row = get(&conn, id).unwrap().unwrap();
        assert_eq!(
            (row.attempts, row.last_error.as_deref()),
            (1, Some("timeout"))
        );
    }

    #[test]
    fn a_resolved_request_stays_resolved() {
        let conn = conn();
        let id = insert_open(&conn, &new("3")).unwrap();
        let event = archived_event(&conn);
        mark_signed(&conn, id, event, "{}").unwrap();
        let row = get(&conn, id).unwrap().unwrap();
        assert_eq!(row.status, "signed");
        assert_eq!(row.fiscal_event_id, Some(event));
        assert_eq!(row.context_json, "{}");

        assert!(mark_signed(&conn, id, event, "{}").is_err());
        assert!(
            conn.execute("UPDATE pending_signs SET status = 'open'", [])
                .is_err()
        );
        assert!(
            conn.execute("UPDATE pending_signs SET attempts = 9", [])
                .is_err()
        );
    }

    #[test]
    fn only_a_run_of_identical_refusals_lets_a_manager_close_a_request() {
        let conn = conn();
        let id = insert_open(&conn, &new("3")).unwrap();
        // Two identical refusals, then a lost answer: the run ends.
        record_refusal(&conn, id, "X_ERR", "X_ERR: no").unwrap();
        record_refusal(&conn, id, "X_ERR", "X_ERR: no").unwrap();
        assert_eq!(get(&conn, id).unwrap().unwrap().refusals, 2);
        record_attempt(&conn, id, Some("timeout")).unwrap();
        let row = get(&conn, id).unwrap().unwrap();
        assert_eq!((row.refusals, row.refusal_codes), (0, None));
        assert_eq!(close_refused(&conn, id, 1, "94060242576").unwrap(), None);

        // Another code starts the run again.
        record_refusal(&conn, id, "X_ERR", "X_ERR: no").unwrap();
        record_refusal(&conn, id, "Y_ERR", "Y_ERR: no").unwrap();
        assert_eq!(get(&conn, id).unwrap().unwrap().refusals, 1);
        assert_eq!(close_refused(&conn, id, 2, "94060242576").unwrap(), None);
        record_refusal(&conn, id, "Y_ERR", "Y_ERR: no").unwrap();
        assert_eq!(close_refused(&conn, id, 0, "94060242576").unwrap(), None);

        let closure = close_refused(&conn, id, 2, "94060242576").unwrap().unwrap();
        assert_eq!(
            (
                closure.refusals,
                closure.refusal_codes.as_str(),
                closure.last_answer.as_str()
            ),
            (2, "Y_ERR", "Y_ERR: no")
        );
        let row = get(&conn, id).unwrap().unwrap();
        assert_eq!(row.status, "refused");
        assert!(open(&conn).unwrap().is_none());
        // Closed once; the row and its audit stay as they are.
        assert_eq!(close_refused(&conn, id, 2, "94060242576").unwrap(), None);
        assert!(
            conn.execute("UPDATE pending_signs SET refusals = 0", [])
                .is_err()
        );
        for sql in [
            "UPDATE pending_sign_closures SET closed_by = 'x'",
            "DELETE FROM pending_sign_closures",
        ] {
            assert!(conn.execute(sql, []).is_err(), "{sql}");
        }
        insert_open(&conn, &new("4")).unwrap();
    }

    #[test]
    fn no_event_joins_a_closed_booking_period() {
        let conn = conn();
        let event = |period: &str, n: i64| {
            conn.execute(
                "INSERT INTO fiscal_events (event_type, sequence_number, pos_id, terminal_id,
                    user_insz, event_data_json) VALUES ('N', ?1, 'P', 'T', 'U', ?2)",
                params![n, format!(r#"{{"bookingPeriodId":"{period}"}}"#)],
            )
        };
        conn.execute(
            "INSERT INTO booking_periods (id, booking_date) VALUES ('bp-1', '2026-07-03')",
            [],
        )
        .unwrap();
        event("bp-1", 1).unwrap();
        let z = conn.last_insert_rowid();
        crate::queries::booking::close_period(&conn, "bp-1", z).unwrap();
        let refused = event("bp-1", 2).unwrap_err();
        assert!(refused.to_string().contains("booking period is closed"));
        event("bp-2", 2).unwrap();
    }
}
