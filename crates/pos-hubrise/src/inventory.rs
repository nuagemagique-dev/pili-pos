//! The queue of sold-out products to report to the online platforms (V11-D15).
//!
//! The engine queues a row of `hubrise_inventory_sync` (one per product, marked dirty again at
//! every change) when a cashier sets or clears "Épuisé", only while online orders are on and the
//! product has a key. The POS no longer talks to `HubRise`: `pos-pili-api` sends the current
//! state of each dirty product to pili-api (`PUT /inventory`). This module only reads and
//! resets the queue.

use rusqlite::Connection;

use crate::errors::Result;

/// Rows waiting for the push and rows parked on an error.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Backlog {
    pub pending: i64,
    pub parked: i64,
}

pub fn backlog(conn: &Connection) -> Result<Backlog> {
    Ok(conn.query_row(
        "SELECT COALESCE(SUM(dirty = 1 AND parked_at IS NULL), 0),
                COALESCE(SUM(dirty = 1 AND parked_at IS NOT NULL), 0)
         FROM hubrise_inventory_sync",
        [],
        |r| {
            Ok(Backlog {
                pending: r.get(0)?,
                parked: r.get(1)?,
            })
        },
    )?)
}

/// Put parked rows back in the queue (an operator's "retry").
pub fn retry_parked(conn: &Connection) -> Result<usize> {
    Ok(conn.execute(
        "UPDATE hubrise_inventory_sync
         SET parked_at = NULL, attempts = 0, next_attempt_at = NULL
         WHERE dirty = 1 AND parked_at IS NOT NULL",
        [],
    )?)
}
