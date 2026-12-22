//! The cached ranking of the best sellers (migration 92, UX audit C12).
//!
//! Local data, never fiscal. The engine computes the ranking from the
//! archived sales (`commands/favourites.rs`); this module only stores it, in
//! the order the tab shows it, and tells what the engine needs to know whether
//! it is due again.

use rusqlite::{Connection, OptionalExtension, params};

/// When the cached ranking was computed.
#[derive(Debug, Clone, PartialEq)]
pub struct Computed {
    /// RFC 3339, UTC.
    pub at: String,
    /// Its age by SQLite's clock, like every `datetime('now')`.
    pub age_minutes: f64,
    /// A Z report was made after it.
    pub z_since: bool,
}

/// The id of the last Z report, 0 when none was made.
pub fn latest_z_id(conn: &Connection) -> Result<i64, rusqlite::Error> {
    conn.query_row("SELECT COALESCE(MAX(id), 0) FROM z_reports", [], |r| {
        r.get(0)
    })
}

/// When the cached ranking was computed; `None` when none is stored yet.
pub fn computed(conn: &Connection) -> Result<Option<Computed>, rusqlite::Error> {
    let meta: Option<(i64, String, f64)> = conn
        .query_row(
            "SELECT last_z_id, computed_at, (julianday('now') - julianday(computed_at)) * 1440.0
             FROM favourites_cache_meta WHERE id = 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    let Some((last_z, at, age_minutes)) = meta else {
        return Ok(None);
    };
    Ok(Some(Computed {
        at,
        age_minutes,
        z_since: latest_z_id(conn)? != last_z,
    }))
}

/// Replace the cached ranking by `ranking` (product id and units, in the order of the tab)
/// and stamp it with now and the last Z report. Atomic.
pub fn replace(conn: &Connection, ranking: &[(i64, i64)]) -> Result<(), rusqlite::Error> {
    super::with_savepoint(conn, |tx| {
        let last_z = latest_z_id(tx)?;
        tx.execute("DELETE FROM favourites_top_sold", [])?;
        for (index, (item, units)) in ranking.iter().enumerate() {
            let rank = i64::try_from(index + 1).unwrap_or(i64::MAX);
            tx.execute(
                "INSERT INTO favourites_top_sold (rank, menu_item_id, units) VALUES (?1, ?2, ?3)",
                params![rank, item, units],
            )?;
        }
        tx.execute(
            "INSERT INTO favourites_cache_meta (id, computed_at, last_z_id)
             VALUES (1, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'), ?1)
             ON CONFLICT(id) DO UPDATE SET computed_at = excluded.computed_at,
                 last_z_id = excluded.last_z_id",
            params![last_z],
        )?;
        Ok(())
    })
}

/// The cached ranking: product id and units, in the order of the tab.
pub fn ranking(conn: &Connection) -> Result<Vec<(i64, i64)>, rusqlite::Error> {
    let mut stmt =
        conn.prepare("SELECT menu_item_id, units FROM favourites_top_sold ORDER BY rank")?;
    let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
    rows.collect()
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
    fn nothing_cached_then_a_fresh_ranking_in_its_order() {
        let conn = db();
        assert_eq!(computed(&conn).unwrap(), None);
        replace(&conn, &[(7, 12), (3, 5)]).unwrap();
        let now = computed(&conn).unwrap().unwrap();
        assert!(now.age_minutes < 1.0);
        assert!(!now.z_since);
        assert!(chrono::DateTime::parse_from_rfc3339(&now.at).is_ok());
        assert_eq!(ranking(&conn).unwrap(), vec![(7, 12), (3, 5)]);
    }

    #[test]
    fn the_age_is_counted_in_minutes() {
        let conn = db();
        replace(&conn, &[(1, 1)]).unwrap();
        conn.execute(
            "UPDATE favourites_cache_meta SET computed_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now', '-61 minutes')",
            [],
        )
        .unwrap();
        let age = computed(&conn).unwrap().unwrap().age_minutes;
        assert!((60.9..61.5).contains(&age), "{age}");
    }

    #[test]
    fn a_z_report_made_since_is_told() {
        let conn = db();
        replace(&conn, &[(1, 1)]).unwrap();
        conn.execute(
            "INSERT INTO z_reports (report_date, sequence_number, data_json) VALUES ('2026-11-06', 1, '{}')",
            [],
        )
        .unwrap();
        assert!(computed(&conn).unwrap().unwrap().z_since);
        replace(&conn, &[(1, 1)]).unwrap();
        assert!(!computed(&conn).unwrap().unwrap().z_since);
    }

    #[test]
    fn replacing_drops_the_old_rows() {
        let conn = db();
        replace(&conn, &[(1, 9), (2, 8), (3, 7)]).unwrap();
        replace(&conn, &[(4, 2)]).unwrap();
        assert_eq!(ranking(&conn).unwrap(), vec![(4, 2)]);
    }
}
