//! The one row of `pili_api_sync` (migration 94): the pull cursor and
//! the health of the link, for the status screen.

use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;

use crate::errors::Result;

/// What the settings panel and the status light show. No customer data.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Health {
    pub order_seq: i64,
    pub last_ok_at: Option<String>,
    pub last_error: Option<String>,
    /// pili-api refused the token: a person has to fix the token file.
    pub auth_error_at: Option<String>,
    pub catalog_exported_at: Option<String>,
    pub catalog_version: Option<String>,
    pub catalog_export_error: Option<String>,
}

pub fn health(conn: &Connection) -> Result<Health> {
    Ok(conn
        .query_row(
            "SELECT order_seq, last_ok_at, last_error, auth_error_at,
                    catalog_exported_at, catalog_version, catalog_export_error
             FROM pili_api_sync WHERE id = 1",
            [],
            |r| {
                Ok(Health {
                    order_seq: r.get(0)?,
                    last_ok_at: r.get(1)?,
                    last_error: r.get(2)?,
                    auth_error_at: r.get(3)?,
                    catalog_exported_at: r.get(4)?,
                    catalog_version: r.get(5)?,
                    catalog_export_error: r.get(6)?,
                })
            },
        )
        .optional()?
        .unwrap_or_default())
}

pub fn order_seq(conn: &Connection) -> Result<i64> {
    Ok(health(conn)?.order_seq)
}

/// Store the cursor of a page that is stored (same transaction).
pub fn set_order_seq(conn: &Connection, seq: i64) -> Result<()> {
    conn.execute(
        "UPDATE pili_api_sync SET order_seq = max(order_seq, ?1) WHERE id = 1",
        params![seq],
    )?;
    Ok(())
}

pub fn mark_ok(conn: &Connection) -> Result<()> {
    conn.execute(
        "UPDATE pili_api_sync
         SET last_ok_at = datetime('now'), last_error = NULL, auth_error_at = NULL
         WHERE id = 1",
        [],
    )?;
    Ok(())
}

/// A request with the token went through: the token problem is over
/// (the order pull's own error is left to its next pass).
pub fn clear_auth_error(conn: &Connection) -> Result<()> {
    conn.execute(
        "UPDATE pili_api_sync SET auth_error_at = NULL WHERE id = 1",
        [],
    )?;
    Ok(())
}

pub fn set_error(conn: &Connection, error: &str) -> Result<()> {
    conn.execute(
        "UPDATE pili_api_sync SET last_error = ?1 WHERE id = 1",
        params![error],
    )?;
    Ok(())
}

pub fn set_auth_error(conn: &Connection) -> Result<()> {
    conn.execute(
        "UPDATE pili_api_sync
         SET auth_error_at = datetime('now'), last_error = 'pili-api refused the token'
         WHERE id = 1",
        [],
    )?;
    Ok(())
}

pub fn record_export(conn: &Connection, version: Option<&str>, error: Option<&str>) -> Result<()> {
    if let Some(e) = error {
        conn.execute(
            "UPDATE pili_api_sync SET catalog_export_error = ?1 WHERE id = 1",
            params![e],
        )?;
    } else {
        conn.execute(
            "UPDATE pili_api_sync
             SET catalog_exported_at = datetime('now'), catalog_version = ?1,
                 catalog_export_error = NULL
             WHERE id = 1",
            params![version],
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use pos_db::schema::run_migrations;

    #[test]
    fn the_cursor_only_moves_forward() {
        let c = Connection::open_in_memory().unwrap();
        run_migrations(&c).unwrap();
        set_order_seq(&c, 10).unwrap();
        set_order_seq(&c, 4).unwrap();
        assert_eq!(order_seq(&c).unwrap(), 10);
        set_auth_error(&c).unwrap();
        assert!(health(&c).unwrap().auth_error_at.is_some());
        mark_ok(&c).unwrap();
        let h = health(&c).unwrap();
        assert!(h.auth_error_at.is_none() && h.last_error.is_none());
    }
}
