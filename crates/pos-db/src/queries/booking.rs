//! Booking periods: the span of events a Z report closes (POS spec v2.2
//! §2.2.2 `bookingPeriodId`, `bookingDate`). See migration v3.

use rusqlite::{Connection, OptionalExtension, params};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BookingPeriod {
    pub id: String,
    /// `YYYY-MM-DD`, the local date the period opened.
    pub booking_date: String,
}

/// The open booking period, if any.
pub fn open_period(conn: &Connection) -> Result<Option<BookingPeriod>, rusqlite::Error> {
    conn.query_row(
        "SELECT id, booking_date FROM booking_periods WHERE closed_at IS NULL",
        [],
        |row| {
            Ok(BookingPeriod {
                id: row.get(0)?,
                booking_date: row.get(1)?,
            })
        },
    )
    .optional()
}

/// The open booking period, opened with `new_id` and `today` (local
/// date) when there is none: the first event after a Z opens the next
/// period.
pub fn current_period(
    conn: &Connection,
    new_id: &str,
    today: &str,
) -> Result<BookingPeriod, rusqlite::Error> {
    if let Some(open) = open_period(conn)? {
        return Ok(open);
    }
    conn.execute(
        "INSERT INTO booking_periods (id, booking_date) VALUES (?1, ?2)",
        params![new_id, today],
    )?;
    Ok(BookingPeriod {
        id: new_id.to_string(),
        booking_date: today.to_string(),
    })
}

/// The open booking period, or the one the next event would open with
/// `new_id` and `today`, WITHOUT writing it: a period exists only once an
/// event of it is archived ([`open_for_event`]), so a read or an event
/// the FDM never signed leaves no empty period behind.
pub fn open_or_proposed(
    conn: &Connection,
    new_id: &str,
    today: &str,
) -> Result<BookingPeriod, rusqlite::Error> {
    Ok(open_period(conn)?.unwrap_or_else(|| BookingPeriod {
        id: new_id.to_string(),
        booking_date: today.to_string(),
    }))
}

/// Make sure the period `id` an event is being archived into exists:
/// opened with `booking_date` when no period is open (the first archived
/// event after a Z), else nothing. `Ok(true)` when it was opened here.
/// Fails when another period is open: the event was built for a period
/// that cannot be opened, and archiving it would leave it out of every Z.
pub fn open_for_event(
    conn: &Connection,
    id: &str,
    booking_date: &str,
) -> Result<bool, rusqlite::Error> {
    let known: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM booking_periods WHERE id = ?1)",
        [id],
        |r| r.get(0),
    )?;
    if known {
        return Ok(false);
    }
    if let Some(open) = open_period(conn)? {
        return Err(rusqlite::Error::InvalidParameterName(format!(
            "event of booking period {id} while period {} is open",
            open.id
        )));
    }
    conn.execute(
        "INSERT INTO booking_periods (id, booking_date) VALUES (?1, ?2)",
        params![id, booking_date],
    )?;
    Ok(true)
}

/// Whether any fiscal event was archived in the period `id`.
pub fn has_events(conn: &Connection, id: &str) -> Result<bool, rusqlite::Error> {
    conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM fiscal_events
                        WHERE json_extract(event_data_json, '$.bookingPeriodId') = ?1)",
        [id],
        |r| r.get(0),
    )
}

/// Close the open period `id` with the Z report that closed it.
/// Fails if `id` is not the open period.
pub fn close_period(
    conn: &Connection,
    id: &str,
    closing_event_id: i64,
) -> Result<(), rusqlite::Error> {
    let changed = conn.execute(
        "UPDATE booking_periods
         SET closed_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now'), closing_event_id = ?2
         WHERE id = ?1 AND closed_at IS NULL",
        params![id, closing_event_id],
    )?;
    if changed == 1 {
        Ok(())
    } else {
        Err(rusqlite::Error::QueryReturnedNoRows)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::migrate::run_migrations;

    fn db() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        run_migrations(&conn).unwrap();
        conn
    }

    /// A fiscal event to close periods with (`closing_event_id` is a FK).
    fn z_event(conn: &Connection, seq: i64) -> i64 {
        conn.execute(
            "INSERT INTO fiscal_events (event_type, sequence_number, pos_id, terminal_id, user_insz, event_data_json)
             VALUES ('R', ?1, 'P', 'T', '00000000029', '{}')",
            [seq],
        )
        .unwrap();
        conn.last_insert_rowid()
    }

    #[test]
    fn no_period_is_open_on_a_new_database() {
        assert_eq!(open_period(&db()).unwrap(), None);
    }

    #[test]
    fn the_first_event_opens_a_period_and_later_ones_reuse_it() {
        let conn = db();
        let first = current_period(&conn, "bp-1", "2026-07-03").unwrap();
        assert_eq!(first.id, "bp-1");
        assert_eq!(first.booking_date, "2026-07-03");
        // A restart, or the next day before the Z, keeps the same period.
        let again = current_period(&conn, "bp-2", "2026-07-04").unwrap();
        assert_eq!(again, first);
    }

    #[test]
    fn closing_a_period_opens_the_next_one_on_the_next_event() {
        let conn = db();
        current_period(&conn, "bp-1", "2026-07-03").unwrap();
        close_period(&conn, "bp-1", z_event(&conn, 1)).unwrap();
        assert_eq!(open_period(&conn).unwrap(), None);
        let next = current_period(&conn, "bp-2", "2026-07-04").unwrap();
        assert_eq!(next.id, "bp-2");
        assert_eq!(next.booking_date, "2026-07-04");
    }

    #[test]
    fn only_the_open_period_can_be_closed() {
        let conn = db();
        current_period(&conn, "bp-1", "2026-07-03").unwrap();
        let z = z_event(&conn, 1);
        assert!(close_period(&conn, "bp-unknown", z).is_err());
        close_period(&conn, "bp-1", z).unwrap();
        assert!(close_period(&conn, "bp-1", z_event(&conn, 2)).is_err());
    }

    /// P18: proposing a period writes nothing; the first archived event
    /// opens it, later events of it change nothing, and an event of
    /// another period while one is open is refused.
    #[test]
    fn a_period_opens_only_with_its_first_archived_event() {
        let conn = db();
        let proposed = open_or_proposed(&conn, "bp-1", "2026-07-03").unwrap();
        assert_eq!(proposed.id, "bp-1");
        assert_eq!(
            open_period(&conn).unwrap(),
            None,
            "a proposal writes nothing"
        );
        assert!(!has_events(&conn, "bp-1").unwrap());

        assert!(open_for_event(&conn, "bp-1", "2026-07-03").unwrap());
        assert!(!open_for_event(&conn, "bp-1", "2026-07-03").unwrap());
        assert_eq!(
            open_or_proposed(&conn, "bp-2", "2026-07-04").unwrap(),
            proposed
        );
        // Told by the check itself, before the unique index has to.
        let refused = open_for_event(&conn, "bp-2", "2026-07-04").unwrap_err();
        assert!(
            refused.to_string().contains("while period bp-1 is open"),
            "{refused}"
        );

        conn.execute(
            "INSERT INTO fiscal_events (event_type, sequence_number, pos_id, terminal_id, user_insz, event_data_json)
             VALUES ('N', 1, 'P', 'T', '00000000029', '{\"bookingPeriodId\":\"bp-1\"}')",
            [],
        )
        .unwrap();
        assert!(has_events(&conn, "bp-1").unwrap());
        // A closed period stays closed: its events go nowhere else.
        close_period(&conn, "bp-1", z_event(&conn, 1)).unwrap();
        assert!(!open_for_event(&conn, "bp-1", "2026-07-03").unwrap());
        assert_eq!(open_period(&conn).unwrap(), None);
    }

    #[test]
    fn two_periods_can_never_be_open() {
        let conn = db();
        current_period(&conn, "bp-1", "2026-07-03").unwrap();
        let err = conn.execute(
            "INSERT INTO booking_periods (id, booking_date) VALUES ('bp-2', '2026-07-03')",
            [],
        );
        assert!(err.is_err());
    }

    #[test]
    fn closed_periods_cannot_be_reopened_or_deleted() {
        let conn = db();
        current_period(&conn, "bp-1", "2026-07-03").unwrap();
        close_period(&conn, "bp-1", z_event(&conn, 1)).unwrap();
        assert!(
            conn.execute(
                "UPDATE booking_periods SET closed_at = NULL, closing_event_id = NULL WHERE id = 'bp-1'",
                []
            )
            .is_err()
        );
        assert!(
            conn.execute("DELETE FROM booking_periods WHERE id = 'bp-1'", [])
                .is_err()
        );
    }

    #[test]
    fn a_closed_period_always_names_its_z_report() {
        let conn = db();
        current_period(&conn, "bp-1", "2026-07-03").unwrap();
        let err = conn.execute(
            "UPDATE booking_periods SET closed_at = 'now' WHERE id = 'bp-1'",
            [],
        );
        assert!(err.is_err());
    }
}
