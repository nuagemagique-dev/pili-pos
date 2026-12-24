//! The waiter handhelds (feature `handheld`): paired devices, the requests
//! already done and the link of a card payment to its device.
//!
//! These tables are outside the numbered migrations on purpose (plan D14):
//! [`ensure_schema`] makes them each time the engine opens, only in a build
//! with the feature, and adds nothing to the existing tables. The certified
//! build, which refuses a migration it does not know, opens such a database
//! and ignores them.

use rusqlite::{Connection, OptionalExtension, Row, Transaction, TransactionBehavior, params};

use crate::queries::eft::{self, EftPaymentRow, NewPayment, Status};

pub use crate::queries::eft::HANDHELD_KIND_PREFIX as TERMINAL_KIND_PREFIX;

/// Most devices paired at once.
pub const MAX_DEVICES: usize = 5;

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS handheld_schema (version INTEGER PRIMARY KEY, applied_at TEXT NOT NULL DEFAULT (datetime('now')));

CREATE TABLE IF NOT EXISTS handheld_settings (
  id INTEGER PRIMARY KEY CHECK(id = 1),
  enabled INTEGER NOT NULL DEFAULT 0 CHECK(enabled IN (0,1)),
  port INTEGER NOT NULL DEFAULT 8743 CHECK(port BETWEEN 1024 AND 65535),
  provider TEXT NOT NULL DEFAULT 'none' CHECK(provider IN ('none','simulator','worldline_tap')),
  accept_unvalidated INTEGER NOT NULL DEFAULT 0 CHECK(accept_unvalidated IN (0,1)));
INSERT OR IGNORE INTO handheld_settings (id) VALUES (1);

CREATE TABLE IF NOT EXISTS handheld_devices (
  id INTEGER PRIMARY KEY, name TEXT NOT NULL, hardware_id TEXT NOT NULL,
  hardware_id_source TEXT NOT NULL CHECK(hardware_id_source IN ('device','typed')),
  model TEXT NOT NULL, token_hash TEXT NOT NULL UNIQUE,
  paired_by_insz TEXT NOT NULL, paired_at TEXT NOT NULL DEFAULT (datetime('now')),
  last_seen_at TEXT, revoked_at TEXT, revoked_by_insz TEXT);
CREATE UNIQUE INDEX IF NOT EXISTS idx_handheld_devices_live
  ON handheld_devices(hardware_id) WHERE revoked_at IS NULL;
CREATE TRIGGER IF NOT EXISTS handheld_devices_no_delete BEFORE DELETE ON handheld_devices
BEGIN SELECT RAISE(ABORT, 'handheld_devices rows are never deleted'); END;

CREATE TABLE IF NOT EXISTS handheld_requests (
  request_id TEXT PRIMARY KEY, device_id INTEGER NOT NULL REFERENCES handheld_devices(id),
  kind TEXT NOT NULL CHECK(kind IN ('send','pre_bill','payment_void')),
  body_hash TEXT NOT NULL, order_id INTEGER, reply_json TEXT,
  created_at TEXT NOT NULL DEFAULT (datetime('now')));

CREATE TABLE IF NOT EXISTS handheld_payments (
  payment_id INTEGER PRIMARY KEY REFERENCES eft_payments(id),
  device_id INTEGER NOT NULL REFERENCES handheld_devices(id),
  conflict_json TEXT);
INSERT OR IGNORE INTO handheld_schema (version) VALUES (1);

CREATE TABLE IF NOT EXISTS handheld_conflict_acks (
  payment_id INTEGER PRIMARY KEY REFERENCES handheld_payments(payment_id),
  acknowledged_by_insz TEXT NOT NULL,
  acknowledged_at TEXT NOT NULL DEFAULT (datetime('now')));
CREATE TRIGGER IF NOT EXISTS handheld_conflict_acks_no_delete BEFORE DELETE ON handheld_conflict_acks
BEGIN SELECT RAISE(ABORT, 'handheld_conflict_acks rows are never deleted'); END;
CREATE TRIGGER IF NOT EXISTS handheld_conflict_acks_no_update BEFORE UPDATE ON handheld_conflict_acks
BEGIN SELECT RAISE(ABORT, 'handheld_conflict_acks rows never change'); END;

CREATE TABLE IF NOT EXISTS handheld_ticket_claims (
  event_id INTEGER PRIMARY KEY, device_id INTEGER NOT NULL REFERENCES handheld_devices(id),
  claimed_at TEXT NOT NULL DEFAULT (datetime('now')));
";

/// Make the tables that are missing, in one transaction. Safe to run again.
pub fn ensure_schema(conn: &Connection) -> rusqlite::Result<()> {
    let tx = write(conn)?;
    tx.execute_batch(SCHEMA)?;
    tx.commit()
}

/// A transaction that takes the write lock at once: it reads, then writes,
/// and another connection of the till may write meanwhile.
pub fn write(conn: &Connection) -> rusqlite::Result<Transaction<'_>> {
    Transaction::new_unchecked(conn, TransactionBehavior::Immediate)
}

// ── Settings ───────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SettingsRow {
    pub enabled: bool,
    pub port: u16,
    /// `none`, `simulator` or `worldline_tap`.
    pub provider: String,
    pub accept_unvalidated: bool,
}

pub fn settings(conn: &Connection) -> rusqlite::Result<SettingsRow> {
    conn.query_row(
        "SELECT enabled, port, provider, accept_unvalidated FROM handheld_settings WHERE id = 1",
        [],
        |r| {
            Ok(SettingsRow {
                enabled: r.get(0)?,
                port: r.get(1)?,
                provider: r.get(2)?,
                accept_unvalidated: r.get(3)?,
            })
        },
    )
}

#[expect(clippy::fn_params_excessive_bools, reason = "stored as it is")]
pub fn set_enabled(conn: &Connection, enabled: bool) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE handheld_settings SET enabled = ?1 WHERE id = 1",
        [enabled],
    )
    .map(drop)
}

#[expect(clippy::fn_params_excessive_bools, reason = "stored as it is")]
pub fn set_provider(
    conn: &Connection,
    provider: &str,
    accept_unvalidated: bool,
) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE handheld_settings SET provider = ?1, accept_unvalidated = ?2 WHERE id = 1",
        params![provider, accept_unvalidated],
    )
    .map(drop)
}

// ── Devices ────────────────────────────────────────────────────

/// A paired device. Its token is not here, and neither is the token's hash.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceRow {
    pub id: i64,
    pub name: String,
    /// The fiscal `deviceId` of what it asks for.
    pub hardware_id: String,
    /// `device` or `typed`.
    pub hardware_id_source: String,
    pub model: String,
    pub paired_at: String,
    pub last_seen_at: Option<String>,
    pub revoked_at: Option<String>,
}

const DEVICE_COLUMNS: &str =
    "id, name, hardware_id, hardware_id_source, model, paired_at, last_seen_at, revoked_at";

fn read_device(r: &Row<'_>) -> rusqlite::Result<DeviceRow> {
    Ok(DeviceRow {
        id: r.get(0)?,
        name: r.get(1)?,
        hardware_id: r.get(2)?,
        hardware_id_source: r.get(3)?,
        model: r.get(4)?,
        paired_at: r.get(5)?,
        last_seen_at: r.get(6)?,
        revoked_at: r.get(7)?,
    })
}

#[expect(
    missing_debug_implementations,
    reason = "it carries the hash of a credential: nothing prints it"
)]
pub struct NewDevice<'a> {
    pub name: &'a str,
    pub hardware_id: &'a str,
    pub hardware_id_source: &'a str,
    pub model: &'a str,
    /// Hex SHA-256 of the device token.
    pub token_hash: &'a str,
    pub paired_by_insz: &'a str,
}

pub fn insert_device(conn: &Connection, new: &NewDevice<'_>) -> rusqlite::Result<i64> {
    conn.execute(
        "INSERT INTO handheld_devices
            (name, hardware_id, hardware_id_source, model, token_hash, paired_by_insz)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            new.name,
            new.hardware_id,
            new.hardware_id_source,
            new.model,
            new.token_hash,
            new.paired_by_insz
        ],
    )?;
    Ok(conn.last_insert_rowid())
}

/// The device of a token, unless it is revoked.
pub fn live_device(conn: &Connection, token_hash: &str) -> rusqlite::Result<Option<DeviceRow>> {
    conn.query_row(
        &format!(
            "SELECT {DEVICE_COLUMNS} FROM handheld_devices
             WHERE token_hash = ?1 AND revoked_at IS NULL"
        ),
        [token_hash],
        read_device,
    )
    .optional()
}

/// Whether the device is paired and not revoked.
pub fn is_live(conn: &Connection, id: i64) -> rusqlite::Result<bool> {
    conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM handheld_devices WHERE id = ?1 AND revoked_at IS NULL)",
        [id],
        |r| r.get(0),
    )
}

/// Every device ever paired, revoked ones included, the latest first.
pub fn devices(conn: &Connection) -> rusqlite::Result<Vec<DeviceRow>> {
    conn.prepare(&format!(
        "SELECT {DEVICE_COLUMNS} FROM handheld_devices ORDER BY id DESC"
    ))?
    .query_map([], read_device)?
    .collect()
}

/// Record that the device was heard, at most once a minute: each write
/// wakes the watchers of the database.
pub fn touch_device(conn: &Connection, id: i64) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE handheld_devices SET last_seen_at = datetime('now')
         WHERE id = ?1
           AND (last_seen_at IS NULL OR last_seen_at < datetime('now', '-60 seconds'))",
        [id],
    )
    .map(drop)
}

/// Revoke a device and give up waiting for the result of its payment: the
/// row becomes `unknown`, for a manager to resolve. `false` when the device
/// is unknown or already revoked.
pub fn revoke_device(conn: &Connection, id: i64, by_insz: &str) -> rusqlite::Result<bool> {
    let tx = write(conn)?;
    let n = tx.execute(
        "UPDATE handheld_devices SET revoked_at = datetime('now'), revoked_by_insz = ?2
         WHERE id = ?1 AND revoked_at IS NULL",
        params![id, by_insz],
    )?;
    if n == 1 {
        tx.execute(
            "UPDATE eft_payments SET status = 'unknown', detail = 'handheld revoked'
             WHERE status = 'sent'
               AND id IN (SELECT payment_id FROM handheld_payments WHERE device_id = ?1)",
            [id],
        )?;
    }
    tx.commit()?;
    Ok(n == 1)
}

// ── Requests ───────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RequestKind {
    Send,
    PreBill,
    /// A payment reference given up before its intent arrived: the
    /// reference is the request id, and an intent with it is refused.
    PaymentVoid,
}

impl RequestKind {
    fn as_str(self) -> &'static str {
        match self {
            Self::Send => "send",
            Self::PreBill => "pre_bill",
            Self::PaymentVoid => "payment_void",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequestRow {
    pub device_id: i64,
    kind: String,
    pub body_hash: String,
    pub order_id: Option<i64>,
    pub reply_json: Option<String>,
}

impl RequestRow {
    /// Whether this is the same request, sent again.
    pub fn repeats(&self, new: &NewRequest<'_>) -> bool {
        self.is(new.device_id, new.kind) && self.body_hash == new.body_hash
    }

    pub fn is(&self, device_id: i64, kind: RequestKind) -> bool {
        self.device_id == device_id && self.kind == kind.as_str()
    }
}

#[derive(Debug, Clone, Copy)]
pub struct NewRequest<'a> {
    pub request_id: &'a str,
    pub device_id: i64,
    pub kind: RequestKind,
    pub body_hash: &'a str,
}

/// A request belongs to the handheld that made it, also after it was paired
/// again: `device_id` is the live device of the same hardware, if any.
/// Otherwise the draft of a lost answer could never be confirmed.
pub fn request(conn: &Connection, request_id: &str) -> rusqlite::Result<Option<RequestRow>> {
    conn.query_row(
        "SELECT COALESCE(
                  (SELECT now.id FROM handheld_devices now
                   JOIN handheld_devices maker ON maker.hardware_id = now.hardware_id COLLATE NOCASE
                   WHERE maker.id = r.device_id AND now.revoked_at IS NULL),
                  r.device_id),
                r.kind, r.body_hash, r.order_id, r.reply_json
         FROM handheld_requests r WHERE r.request_id = ?1",
        [request_id],
        |r| {
            Ok(RequestRow {
                device_id: r.get(0)?,
                kind: r.get(1)?,
                body_hash: r.get(2)?,
                order_id: r.get(3)?,
                reply_json: r.get(4)?,
            })
        },
    )
    .optional()
}

pub fn insert_request(
    conn: &Connection,
    new: &NewRequest<'_>,
    order_id: Option<i64>,
    reply_json: Option<&str>,
) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO handheld_requests (request_id, device_id, kind, body_hash, order_id, reply_json)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            new.request_id,
            new.device_id,
            new.kind.as_str(),
            new.body_hash,
            order_id,
            reply_json
        ],
    )
    .map(drop)
}

/// Forget the requests older than 7 days.
pub fn prune_requests(conn: &Connection) -> rusqlite::Result<usize> {
    conn.execute(
        "DELETE FROM handheld_requests WHERE created_at < datetime('now', '-7 days')",
        [],
    )
}

// ── Payments ───────────────────────────────────────────────────

/// A card payment taken on a handheld.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HandheldPayment {
    pub device_id: i64,
    pub payment: EftPaymentRow,
    /// The approval the handheld reported for a payment already closed
    /// without a charge: money to give back.
    pub conflict_json: Option<String>,
}

/// Store a payment as `sent` with its device, in the caller's transaction.
pub fn insert_payment(
    conn: &Connection,
    device_id: i64,
    new: &NewPayment<'_>,
) -> rusqlite::Result<i64> {
    let id = eft::insert_sent(conn, new)?;
    conn.execute(
        "INSERT INTO handheld_payments (payment_id, device_id) VALUES (?1, ?2)",
        [id, device_id],
    )?;
    Ok(id)
}

/// Whether any card payment, of a handheld or of the till, has `reference`.
pub fn reference_taken(conn: &Connection, reference: &str) -> rusqlite::Result<bool> {
    conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM eft_payments WHERE reference = ?1)",
        [reference],
        |r| r.get(0),
    )
}

pub fn payment(conn: &Connection, reference: &str) -> rusqlite::Result<Option<HandheldPayment>> {
    let link: Option<(i64, i64, Option<String>)> = conn
        .query_row(
            "SELECT h.payment_id, h.device_id, h.conflict_json
             FROM handheld_payments h JOIN eft_payments p ON p.id = h.payment_id
             WHERE p.reference = ?1",
            [reference],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    let Some((id, device_id, conflict_json)) = link else {
        return Ok(None);
    };
    Ok(eft::get(conn, id)?.map(|payment| HandheldPayment {
        device_id,
        payment,
        conflict_json,
    }))
}

/// Whether the device has a payment waiting for its result (`sent`).
pub fn device_has_payment_sent(conn: &Connection, device_id: i64) -> rusqlite::Result<bool> {
    conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM handheld_payments h JOIN eft_payments p ON p.id = h.payment_id
                        WHERE h.device_id = ?1 AND p.status = 'sent')",
        [device_id],
        |r| r.get(0),
    )
}

/// The handheld payments still without a final answer.
pub fn open_payments(conn: &Connection) -> rusqlite::Result<Vec<EftPaymentRow>> {
    Ok(eft::open(conn)?
        .into_iter()
        .filter(|p| p.terminal_kind.starts_with(TERMINAL_KIND_PREFIX))
        .collect())
}

/// Keep the approval reported for a payment closed without a charge. The
/// first report is kept.
pub fn set_conflict(conn: &Connection, payment_id: i64, json: &str) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE handheld_payments SET conflict_json = COALESCE(conflict_json, ?2)
         WHERE payment_id = ?1",
        params![payment_id, json],
    )
    .map(drop)
}

/// A handheld payment a person at the till has to look at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaymentToSettle {
    pub payment: EftPaymentRow,
    pub table_number: Option<i32>,
    pub device_name: String,
    /// `None` when the account no longer exists.
    pub user_name: Option<String>,
    /// The approval reported after the payment was closed without a charge.
    pub conflict_json: Option<String>,
}

/// The handheld payments without a final answer, those approved that no sale
/// settled, and the conflicts no manager acknowledged. Oldest first. No
/// clock and no revocation takes one off the list.
pub fn payments_to_settle(conn: &Connection) -> rusqlite::Result<Vec<PaymentToSettle>> {
    #[expect(clippy::type_complexity, reason = "one row of the query, read once")]
    let found: Vec<(i64, Option<i32>, String, Option<String>, Option<String>)> = conn
        .prepare(
            "SELECT p.id, o.table_number, d.name, u.name, h.conflict_json
             FROM handheld_payments h
             JOIN eft_payments p ON p.id = h.payment_id
             JOIN handheld_devices d ON d.id = h.device_id
             LEFT JOIN orders o ON o.id = p.order_id
             LEFT JOIN users u ON u.insz = p.user_insz
             WHERE p.status IN ('sent', 'unknown')
                OR (p.status = 'approved' AND p.used_event_id IS NULL)
                OR (h.conflict_json IS NOT NULL AND NOT EXISTS (
                      SELECT 1 FROM handheld_conflict_acks a WHERE a.payment_id = p.id))
             ORDER BY p.id",
        )?
        .query_map([], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
        })?
        .collect::<rusqlite::Result<_>>()?;
    found
        .into_iter()
        .map(
            |(id, table_number, device_name, user_name, conflict_json)| {
                Ok(PaymentToSettle {
                    payment: eft::get(conn, id)?.ok_or(rusqlite::Error::QueryReturnedNoRows)?,
                    table_number,
                    device_name,
                    user_name,
                    conflict_json,
                })
            },
        )
        .collect()
}

/// Record that a manager took note of a conflict: the money goes back on the
/// payment app. `false` when the payment has none. The first one is kept.
pub fn acknowledge_conflict(
    conn: &Connection,
    payment_id: i64,
    by_insz: &str,
) -> rusqlite::Result<bool> {
    let conflict: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM handheld_payments
                        WHERE payment_id = ?1 AND conflict_json IS NOT NULL)",
        [payment_id],
        |r| r.get(0),
    )?;
    if conflict {
        conn.execute(
            "INSERT OR IGNORE INTO handheld_conflict_acks (payment_id, acknowledged_by_insz)
             VALUES (?1, ?2)",
            params![payment_id, by_insz],
        )?;
    }
    Ok(conflict)
}

/// Whether the sale `event_id` settled a payment of this device, also when it
/// was paired again since (see [`request`]).
pub fn is_sale_of_device(
    conn: &Connection,
    event_id: i64,
    device_id: i64,
) -> rusqlite::Result<bool> {
    conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM handheld_payments h JOIN eft_payments p ON p.id = h.payment_id
                        JOIN handheld_devices maker ON maker.id = h.device_id
                        JOIN handheld_devices now
                          ON now.hardware_id = maker.hardware_id COLLATE NOCASE
                        WHERE now.id = ?2 AND p.used_event_id = ?1)",
        [event_id, device_id],
        |r| r.get(0),
    )
}

/// A claim is over after this many seconds: the handheld died with it.
const CLAIM_SECONDS: i64 = 120;

/// Reserve the original ticket of the sale `event_id` for the printer of this
/// device, or renew its own claim. `false`: another device has it.
pub fn claim_ticket(conn: &Connection, event_id: i64, device_id: i64) -> rusqlite::Result<bool> {
    if let Some(holder) = ticket_claimed_by(conn, event_id)?
        && holder != device_id
    {
        return Ok(false);
    }
    conn.execute(
        "INSERT OR REPLACE INTO handheld_ticket_claims (event_id, device_id) VALUES (?1, ?2)",
        [event_id, device_id],
    )?;
    Ok(true)
}

/// The device printing the original of the sale `event_id` right now. A claim
/// from the future (the clock was set back) is over too. The till asks this on
/// a shared path: a database without the handheld tables has no claim.
pub fn ticket_claimed_by(conn: &Connection, event_id: i64) -> rusqlite::Result<Option<i64>> {
    if !conn.table_exists(None, "handheld_ticket_claims")? {
        return Ok(None);
    }
    conn.query_row(
        "SELECT device_id FROM handheld_ticket_claims
         WHERE event_id = ?1 AND unixepoch() - unixepoch(claimed_at) BETWEEN 0 AND ?2",
        [event_id, CLAIM_SECONDS],
        |r| r.get(0),
    )
    .optional()
}

/// The device did not print it after all.
pub fn release_ticket(conn: &Connection, event_id: i64, device_id: i64) -> rusqlite::Result<()> {
    conn.execute(
        "DELETE FROM handheld_ticket_claims WHERE event_id = ?1 AND device_id = ?2",
        [event_id, device_id],
    )?;
    Ok(())
}

/// The handheld payments `sent` for more than 10 minutes become `unknown`:
/// the device is lost or broken, a manager decides. A late result is still
/// taken from there.
pub fn give_up_waiting(conn: &Connection) -> rusqlite::Result<usize> {
    conn.execute(
        "UPDATE eft_payments SET status = ?1, detail = 'no result from the handheld after 10 minutes'
         WHERE status = 'sent' AND terminal_kind LIKE 'handheld:%'
           AND created_at < datetime('now', '-10 minutes')",
        [Status::Unknown.as_str()],
    )
}
