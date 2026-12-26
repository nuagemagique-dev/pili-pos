//! Local index of staff shifts. The fiscal record of a clock-in or
//! clock-out is the signed S event; this table only lets the login
//! screen show who is on shift and since when.

use chrono::Utc;
use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::Serialize;

/// An open shift: the employee clocked in and has not clocked out.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenShift {
    pub user_insz: String,
    /// UTC, RFC 3339.
    pub started_at: String,
}

fn now() -> String {
    Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string()
}

/// Open a shift for the employee, unless one is already open.
///
/// `by` is the INSZ of who registered the clock-in when it is not the
/// employee themself (a manager), for the audit.
pub fn open_shift(
    conn: &Connection,
    user_insz: &str,
    by: Option<&str>,
) -> Result<(), rusqlite::Error> {
    conn.execute(
        "INSERT INTO staff_shifts (user_insz, started_at, started_by)
         SELECT ?1, ?2, ?3
         WHERE NOT EXISTS (
             SELECT 1 FROM staff_shifts WHERE user_insz = ?1 AND ended_at IS NULL
         )",
        params![user_insz, now(), by],
    )?;
    Ok(())
}

/// Close the employee's open shift, if any.
///
/// `by` is the INSZ of who registered the clock-out when it is not the
/// employee themself (a manager).
pub fn close_shift(
    conn: &Connection,
    user_insz: &str,
    by: Option<&str>,
) -> Result<(), rusqlite::Error> {
    conn.execute(
        "UPDATE staff_shifts SET ended_at = ?2, ended_by = ?3
         WHERE user_insz = ?1 AND ended_at IS NULL",
        params![user_insz, now(), by],
    )?;
    Ok(())
}

/// Whether the employee has an open shift.
pub fn has_open_shift(conn: &Connection, user_insz: &str) -> Result<bool, rusqlite::Error> {
    conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM staff_shifts WHERE user_insz = ?1 AND ended_at IS NULL)",
        params![user_insz],
        |row| row.get(0),
    )
}

/// Whether the employee has an open shift and ended none at or after
/// `since` (RFC 3339, UTC, the format of the table).
pub fn on_shift_since(
    conn: &Connection,
    user_insz: &str,
    since: &str,
) -> Result<bool, rusqlite::Error> {
    conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM staff_shifts WHERE user_insz = ?1 AND ended_at IS NULL)
            AND NOT EXISTS (SELECT 1 FROM staff_shifts WHERE user_insz = ?1 AND ended_at >= ?2)",
        params![user_insz, since],
        |row| row.get(0),
    )
}

pub fn list_open_shifts(conn: &Connection) -> Result<Vec<OpenShift>, rusqlite::Error> {
    let mut stmt = conn.prepare(
        "SELECT user_insz, started_at FROM staff_shifts
         WHERE ended_at IS NULL ORDER BY started_at",
    )?;
    let rows = stmt.query_map([], |row| {
        Ok(OpenShift {
            user_insz: row.get(0)?,
            started_at: row.get(1)?,
        })
    })?;
    rows.collect()
}

/// A shift with the hour the employee says they left at, when it is known.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShiftDeparture {
    pub shift_id: i64,
    pub user_insz: String,
    pub name: String,
    pub started_at: String,
    /// The time of the signed clock-out; `None` while the shift is open.
    pub ended_at: Option<String>,
    /// The declared hour, the last one entered.
    pub left_at: Option<String>,
}

const SHIFT_DEPARTURE: &str = "
    SELECT s.id, s.user_insz, COALESCE(u.name, s.user_insz), s.started_at, s.ended_at,
           (SELECT d.left_at FROM shift_departures d
            WHERE d.shift_id = s.id ORDER BY d.id DESC LIMIT 1)
    FROM staff_shifts s LEFT JOIN users u ON u.insz = s.user_insz";

fn shift_departure(row: &Row<'_>) -> Result<ShiftDeparture, rusqlite::Error> {
    Ok(ShiftDeparture {
        shift_id: row.get(0)?,
        user_insz: row.get(1)?,
        name: row.get(2)?,
        started_at: row.get(3)?,
        ended_at: row.get(4)?,
        left_at: row.get(5)?,
    })
}

/// The employee's open shift, if any.
pub fn open_shift_of(
    conn: &Connection,
    user_insz: &str,
) -> Result<Option<ShiftDeparture>, rusqlite::Error> {
    conn.query_row(
        &format!("{SHIFT_DEPARTURE} WHERE s.user_insz = ?1 AND s.ended_at IS NULL"),
        params![user_insz],
        shift_departure,
    )
    .optional()
}

pub fn shift(conn: &Connection, shift_id: i64) -> Result<Option<ShiftDeparture>, rusqlite::Error> {
    conn.query_row(
        &format!("{SHIFT_DEPARTURE} WHERE s.id = ?1"),
        params![shift_id],
        shift_departure,
    )
    .optional()
}

/// The shifts still open, and those started at or after `since` (RFC 3339,
/// UTC), the latest first.
pub fn shifts_since(
    conn: &Connection,
    since: &str,
) -> Result<Vec<ShiftDeparture>, rusqlite::Error> {
    let mut stmt = conn.prepare(&format!(
        "{SHIFT_DEPARTURE} WHERE s.ended_at IS NULL OR s.started_at >= ?1
         ORDER BY s.started_at DESC, s.id DESC"
    ))?;
    let rows = stmt.query_map(params![since], shift_departure)?;
    rows.collect()
}

/// Keep the hour the employee of `shift_id` left at. The earlier hours of
/// the shift stay; the last one counts.
pub fn insert_departure(
    conn: &Connection,
    shift_id: i64,
    left_at: &str,
    entered_by: &str,
) -> Result<(), rusqlite::Error> {
    conn.execute(
        "INSERT INTO shift_departures (shift_id, left_at, entered_by) VALUES (?1, ?2, ?3)",
        params![shift_id, left_at, entered_by],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        crate::migrate::run_migrations(&conn).unwrap();
        conn
    }

    #[test]
    fn a_shift_opens_once_and_closes() {
        let conn = db();
        open_shift(&conn, "85073003328", None).unwrap();
        open_shift(&conn, "85073003328", None).unwrap();
        let open = list_open_shifts(&conn).unwrap();
        assert_eq!(open.len(), 1);
        assert_eq!(open[0].user_insz, "85073003328");

        close_shift(&conn, "85073003328", None).unwrap();
        assert_eq!(list_open_shifts(&conn).unwrap().len(), 0);

        // A new clock-in starts a new shift.
        open_shift(&conn, "85073003328", None).unwrap();
        assert_eq!(list_open_shifts(&conn).unwrap().len(), 1);
    }

    #[test]
    fn the_last_declared_departure_counts_and_none_is_lost() {
        let conn = db();
        open_shift(&conn, "85073003328", None).unwrap();
        let shift = open_shift_of(&conn, "85073003328").unwrap().unwrap();
        assert_eq!((shift.left_at, shift.name.as_str()), (None, "85073003328"));
        insert_departure(&conn, shift.shift_id, "2026-12-25T22:00:00Z", "1").unwrap();
        insert_departure(&conn, shift.shift_id, "2026-12-25T21:30:00Z", "2").unwrap();
        let shift = super::shift(&conn, shift.shift_id).unwrap().unwrap();
        assert_eq!(shift.left_at.as_deref(), Some("2026-12-25T21:30:00Z"));
        assert!(conn.execute("DELETE FROM shift_departures", []).is_err());
        assert!(
            conn.execute("UPDATE shift_departures SET left_at = 'x'", [])
                .is_err()
        );
    }

    #[test]
    fn closing_without_a_shift_is_a_no_op() {
        let conn = db();
        close_shift(&conn, "85073003328", None).unwrap();
        assert_eq!(list_open_shifts(&conn).unwrap().len(), 0);
    }

    #[test]
    fn the_registering_manager_is_stored_on_both_ends() {
        let conn = db();
        open_shift(&conn, "85073003328", Some("11111111111")).unwrap();
        let (started, ended): (Option<String>, Option<String>) = conn
            .query_row("SELECT started_by, ended_by FROM staff_shifts", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .unwrap();
        assert_eq!(started.as_deref(), Some("11111111111"));
        assert_eq!(ended, None);

        close_shift(&conn, "85073003328", Some("22222222222")).unwrap();
        let ended: Option<String> = conn
            .query_row("SELECT ended_by FROM staff_shifts", [], |r| r.get(0))
            .unwrap();
        assert_eq!(ended.as_deref(), Some("22222222222"));
    }

    #[test]
    fn a_self_registered_shift_has_no_manager() {
        let conn = db();
        open_shift(&conn, "85073003328", None).unwrap();
        close_shift(&conn, "85073003328", None).unwrap();
        let (s, e): (Option<String>, Option<String>) = conn
            .query_row("SELECT started_by, ended_by FROM staff_shifts", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .unwrap();
        assert_eq!((s, e), (None, None));
    }

    #[test]
    fn a_shift_covers_from_a_moment_until_a_clock_out() {
        let conn = db();
        let insz = "85073003328";
        let on = |since: &str| on_shift_since(&conn, insz, since).unwrap();
        assert!(!on("2026-12-22T10:00:00Z"));
        conn.execute(
            "INSERT INTO staff_shifts (user_insz, started_at, ended_at)
             VALUES (?1, '2026-12-22T08:00:00Z', '2026-12-22T09:00:00Z')",
            [insz],
        )
        .unwrap();
        assert!(!on("2026-12-22T08:30:00Z"));
        open_shift(&conn, insz, None).unwrap();
        // Ended a shift since, even in the same second: no.
        assert!(!on("2026-12-22T08:30:00Z"));
        assert!(!on("2026-12-22T09:00:00Z"));
        assert!(on("2026-12-22T09:00:01Z"));
        assert!(!on_shift_since(&conn, "84022899837", "2026-12-22T09:00:01Z").unwrap());
    }
}
