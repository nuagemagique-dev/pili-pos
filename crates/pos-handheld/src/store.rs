//! What must survive a restart: `<data_dir>/handheld.db`.
//!
//! Every write is one immediate transaction with `synchronous = FULL`: when
//! [`Store::write`] returns, the change is on the disk. The connection holds
//! the file's lock, so a second client on the same directory is refused.

use std::path::Path;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use chrono::{DateTime, SecondsFormat, Utc};
use pos_lan_types::{CardResult, ErrorBody, PaymentStatus};
use pos_softpos::{ChargeRequest, ChargeState, ProviderKind};
use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension, Row, TransactionBehavior, params};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::error::{HandheldError, local};
use crate::till::Endpoint;
use crate::types::{Names, PrintKind};

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS till (id INTEGER PRIMARY KEY CHECK(id = 1), name TEXT NOT NULL,
  addresses TEXT NOT NULL, port INTEGER NOT NULL, fingerprint TEXT NOT NULL,
  device_id INTEGER NOT NULL, device_name TEXT NOT NULL, hardware_id TEXT NOT NULL,
  sealed_token BLOB NOT NULL);
CREATE TABLE IF NOT EXISTS cache (key TEXT PRIMARY KEY, rev TEXT NOT NULL, json TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS drafts (table_number INTEGER PRIMARY KEY, lines_json TEXT NOT NULL,
  state TEXT NOT NULL DEFAULT 'editing' CHECK(state IN ('editing','sending','unconfirmed')),
  request_id TEXT, first_sent_at TEXT);
CREATE TABLE IF NOT EXISTS payments (reference TEXT PRIMARY KEY, session_id TEXT NOT NULL UNIQUE,
  provider TEXT NOT NULL, order_id INTEGER NOT NULL, table_number INTEGER NOT NULL,
  table_label TEXT NOT NULL, amount_cents INTEGER NOT NULL CHECK(amount_cents > 0),
  language TEXT NOT NULL, state TEXT NOT NULL, state_json TEXT NOT NULL, sale_json TEXT,
  created_at TEXT NOT NULL, updated_at TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS print_jobs (id TEXT PRIMARY KEY, kind TEXT NOT NULL,
  event_id INTEGER UNIQUE, escpos BLOB NOT NULL, table_label TEXT NOT NULL,
  amount_cents INTEGER NOT NULL,
  state TEXT NOT NULL CHECK(state IN ('waiting','printing','printed','acked')),
  created_at TEXT NOT NULL, printed_at TEXT);
";

/// Finished rows are kept this long.
const KEEP_DAYS: i64 = 30;

#[derive(Debug)]
pub(crate) struct Store(Mutex<Connection>);

impl Store {
    pub(crate) fn open(dir: &Path) -> Result<Self, HandheldError> {
        std::fs::create_dir_all(dir).map_err(|error| {
            tracing::error!(%error, "data directory");
            HandheldError::local(local::STORAGE)
        })?;
        let conn = Connection::open(dir.join("handheld.db"))?;
        // A client that was just closed may still be letting go of the file.
        conn.busy_timeout(Duration::from_secs(3))?;
        conn.pragma_update(None, "locking_mode", "EXCLUSIVE")?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "FULL")?;
        let store = Self(Mutex::new(conn));
        store.write(|tx| {
            tx.execute_batch(SCHEMA)?;
            // The app died while sending: the till may have the lines.
            tx.execute(
                "UPDATE drafts SET state = 'unconfirmed' WHERE state = 'sending'",
                [],
            )?;
            prune(tx, Utc::now())
        })?;
        Ok(store)
    }

    pub(crate) fn read<T>(
        &self,
        f: impl FnOnce(&Connection) -> Result<T, HandheldError>,
    ) -> Result<T, HandheldError> {
        f(&self.0.lock().unwrap_or_else(PoisonError::into_inner))
    }

    /// All of `f` or nothing.
    pub(crate) fn write<T>(
        &self,
        f: impl FnOnce(&Connection) -> Result<T, HandheldError>,
    ) -> Result<T, HandheldError> {
        let mut conn = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let value = f(&tx)?;
        tx.commit()?;
        Ok(value)
    }
}

pub(crate) fn timestamp(at: DateTime<Utc>) -> String {
    at.to_rfc3339_opts(SecondsFormat::Millis, true)
}

fn json_column<T: DeserializeOwned>(row: &Row<'_>, index: usize) -> rusqlite::Result<T> {
    let text: String = row.get(index)?;
    from_text(index, serde_json::from_str(&text))
}

fn from_text<T, E: std::error::Error + Send + Sync + 'static>(
    index: usize,
    value: Result<T, E>,
) -> rusqlite::Result<T> {
    value.map_err(|e| rusqlite::Error::FromSqlConversionFailure(index, Type::Text, Box::new(e)))
}

fn time_column(row: &Row<'_>, index: usize) -> rusqlite::Result<DateTime<Utc>> {
    from_text(index, row.get::<_, String>(index)?.parse())
}

/// A lowercase name of a unit variant, as serde writes it.
fn name_column<T: DeserializeOwned>(row: &Row<'_>, index: usize) -> rusqlite::Result<T> {
    let text: String = row.get(index)?;
    from_text(
        index,
        serde_json::from_value(serde_json::Value::String(text)),
    )
}

fn collect<T>(rows: impl Iterator<Item = rusqlite::Result<T>>) -> Result<Vec<T>, HandheldError> {
    Ok(rows.collect::<Result<_, _>>()?)
}

fn prune(tx: &Connection, now: DateTime<Utc>) -> Result<(), HandheldError> {
    let before = now - chrono::TimeDelta::days(KEEP_DAYS);
    for row in payments(tx)? {
        if row.updated_at < before && !row.is_open(now) {
            tx.execute(
                "DELETE FROM payments WHERE reference = ?1",
                [&row.reference],
            )?;
        }
    }
    tx.execute(
        "DELETE FROM print_jobs WHERE state = 'acked' AND created_at < ?1",
        [timestamp(before)],
    )?;
    Ok(())
}

// ── The till ──

#[derive(Debug, Clone)]
pub(crate) struct TillRow {
    pub(crate) name: String,
    pub(crate) endpoint: Endpoint,
    pub(crate) device_id: i64,
    pub(crate) device_name: String,
    pub(crate) hardware_id: String,
    pub(crate) sealed_token: Vec<u8>,
}

pub(crate) fn till(conn: &Connection) -> Result<Option<TillRow>, HandheldError> {
    Ok(conn
        .query_row(
            "SELECT name, addresses, port, fingerprint, device_id, device_name, hardware_id,
               sealed_token FROM till",
            [],
            |row| {
                Ok(TillRow {
                    name: row.get(0)?,
                    endpoint: Endpoint {
                        addresses: json_column(row, 1)?,
                        port: row.get(2)?,
                        fingerprint: row.get(3)?,
                    },
                    device_id: row.get(4)?,
                    device_name: row.get(5)?,
                    hardware_id: row.get(6)?,
                    sealed_token: row.get(7)?,
                })
            },
        )
        .optional()?)
}

const LAST_TILL: &str = "last_till";

/// Remember a new pairing. The drafts stay when it is the same till as
/// before (a device paired again after a revocation).
pub(crate) fn save_till(tx: &Connection, till: &TillRow) -> Result<(), HandheldError> {
    let last = cached::<()>(tx, LAST_TILL)?.map(|(fingerprint, ())| fingerprint);
    if last.as_deref() != Some(till.endpoint.fingerprint.as_str()) {
        leave_till(tx)?;
    }
    tx.execute("DELETE FROM cache", [])?;
    save_cache(tx, LAST_TILL, &till.endpoint.fingerprint, &())?;
    tx.execute(
        "INSERT OR REPLACE INTO till (id, name, addresses, port, fingerprint, device_id,
           device_name, hardware_id, sealed_token) VALUES (1, ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            till.name,
            serde_json::to_string(&till.endpoint.addresses)?,
            till.endpoint.port,
            till.endpoint.fingerprint,
            till.device_id,
            till.device_name,
            till.hardware_id,
            till.sealed_token
        ],
    )?;
    Ok(())
}

/// Forget the token, nothing else.
pub(crate) fn delete_till(tx: &Connection) -> Result<(), HandheldError> {
    tx.execute("DELETE FROM till", [])?;
    Ok(())
}

/// Forget what only means something to the till being left. The payments
/// stay, and the tickets that are not printed yet.
pub(crate) fn leave_till(tx: &Connection) -> Result<(), HandheldError> {
    tx.execute_batch(
        "DELETE FROM till; DELETE FROM cache; DELETE FROM drafts;
         UPDATE print_jobs SET state = 'acked' WHERE state = 'printed';
         UPDATE print_jobs SET event_id = NULL;",
    )?;
    Ok(())
}

// ── Cache ──

pub(crate) const MENU: &str = "menu";
pub(crate) const TABLES: &str = "tables";

/// `(rev, value)`.
pub(crate) fn cached<T: DeserializeOwned>(
    conn: &Connection,
    key: &str,
) -> Result<Option<(String, T)>, HandheldError> {
    let row: Option<(String, String)> = conn
        .query_row("SELECT rev, json FROM cache WHERE key = ?1", [key], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })
        .optional()?;
    // A value an older version wrote is only a cache: ask again.
    Ok(row.and_then(|(rev, json)| Some((rev, serde_json::from_str(&json).ok()?))))
}

pub(crate) fn save_cache(
    tx: &Connection,
    key: &str,
    rev: &str,
    value: &impl Serialize,
) -> Result<(), HandheldError> {
    tx.execute(
        "INSERT OR REPLACE INTO cache (key, rev, json) VALUES (?1, ?2, ?3)",
        params![key, rev, serde_json::to_string(value)?],
    )?;
    Ok(())
}

// ── Drafts ──

/// A line with what the menu said when it was added, for a product that
/// leaves the menu afterwards.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct StoredLine {
    pub(crate) key: String,
    pub(crate) product_id: i64,
    pub(crate) quantity: i32,
    /// Sorted.
    pub(crate) option_ids: Vec<i64>,
    pub(crate) note: Option<String>,
    pub(crate) names: Names,
    pub(crate) code: Option<String>,
    pub(crate) category: Option<Names>,
    pub(crate) options: Vec<Names>,
    pub(crate) unit_cents: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum SendState {
    Editing,
    Sending,
    Unconfirmed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DraftRow {
    pub(crate) table: i32,
    pub(crate) lines: Vec<StoredLine>,
    pub(crate) state: SendState,
    /// Set from the first send on, kept until its result is known.
    pub(crate) request_id: Option<String>,
    pub(crate) first_sent_at: Option<DateTime<Utc>>,
}

impl DraftRow {
    pub(crate) fn empty(table: i32) -> Self {
        Self {
            table,
            lines: Vec::new(),
            state: SendState::Editing,
            request_id: None,
            first_sent_at: None,
        }
    }

    pub(crate) fn unlock(&mut self) {
        self.state = SendState::Editing;
        self.request_id = None;
        self.first_sent_at = None;
    }

    pub(crate) fn articles(&self) -> u32 {
        self.lines
            .iter()
            .filter_map(|line| u32::try_from(line.quantity).ok())
            .fold(0, u32::saturating_add)
    }
}

const DRAFT_COLUMNS: &str = "table_number, lines_json, state, request_id, first_sent_at";

fn draft_row(row: &Row<'_>) -> rusqlite::Result<DraftRow> {
    Ok(DraftRow {
        table: row.get(0)?,
        lines: json_column(row, 1)?,
        state: name_column(row, 2)?,
        request_id: row.get(3)?,
        first_sent_at: match row.get::<_, Option<String>>(4)? {
            Some(_) => Some(time_column(row, 4)?),
            None => None,
        },
    })
}

/// The draft of `table`, empty when there is none.
pub(crate) fn draft(conn: &Connection, table: i32) -> Result<DraftRow, HandheldError> {
    Ok(conn
        .query_row(
            &format!("SELECT {DRAFT_COLUMNS} FROM drafts WHERE table_number = ?1"),
            [table],
            draft_row,
        )
        .optional()?
        .unwrap_or_else(|| DraftRow::empty(table)))
}

pub(crate) fn drafts(conn: &Connection) -> Result<Vec<DraftRow>, HandheldError> {
    let mut query = conn.prepare(&format!(
        "SELECT {DRAFT_COLUMNS} FROM drafts ORDER BY table_number"
    ))?;
    collect(query.query_map([], draft_row)?)
}

/// An empty draft that is not being sent is no draft.
pub(crate) fn save_draft(tx: &Connection, draft: &DraftRow) -> Result<(), HandheldError> {
    if draft.lines.is_empty() && draft.state == SendState::Editing {
        tx.execute("DELETE FROM drafts WHERE table_number = ?1", [draft.table])?;
        return Ok(());
    }
    let state = match draft.state {
        SendState::Editing => "editing",
        SendState::Sending => "sending",
        SendState::Unconfirmed => "unconfirmed",
    };
    tx.execute(
        "INSERT OR REPLACE INTO drafts (table_number, lines_json, state, request_id, first_sent_at)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![
            draft.table,
            serde_json::to_string(&draft.lines)?,
            state,
            draft.request_id,
            draft.first_sent_at.map(timestamp)
        ],
    )?;
    Ok(())
}

// ── Payments ──

/// The till's last word on a payment, without the ticket.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct TillAnswer {
    pub(crate) status: PaymentStatus,
    pub(crate) sale: Sale,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Sale {
    NotNeeded,
    Signed { event_id: i64 },
    Pending { code: ErrorBody },
    Remaining { due_cents: i64 },
    Blocked { code: ErrorBody },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PaymentRow {
    pub(crate) reference: String,
    /// Drawn once, for the payment app: never used for another payment.
    pub(crate) session_id: String,
    /// `None` until the till accepted.
    pub(crate) provider: Option<ProviderKind>,
    pub(crate) order_id: i64,
    pub(crate) table: i32,
    pub(crate) table_label: String,
    pub(crate) amount_cents: i64,
    pub(crate) language: String,
    pub(crate) state: ChargeState,
    pub(crate) answer: Option<TillAnswer>,
    pub(crate) created_at: DateTime<Utc>,
    pub(crate) updated_at: DateTime<Utc>,
}

impl PaymentRow {
    pub(crate) fn request(&self) -> ChargeRequest {
        ChargeRequest {
            reference: self.reference.clone(),
            amount_cents: self.amount_cents,
            language: self.language.clone(),
        }
    }

    /// The outcome as the till wants it, once there is one.
    pub(crate) fn result(&self) -> Option<CardResult> {
        use pos_lan_types::CardType as Wire;
        use pos_softpos::{CardType, Final};
        let (ChargeState::Resolved(known) | ChargeState::Reported(known)) = &self.state else {
            return None;
        };
        Some(match known.clone() {
            Final::Approved(a) => CardResult::Approved {
                amount_cents: a.amount_cents,
                card_type: match a.card_type {
                    CardType::Debit => Wire::Debit,
                    CardType::Credit => Wire::Credit,
                    CardType::Unknown => Wire::Unknown,
                },
                brand: a.brand,
                provider_reference: a.provider_reference,
                authorisation_code: a.authorisation_code,
                masked_pan: a.masked_pan,
            },
            Final::Declined { reason } => CardResult::Declined { reason },
            Final::Cancelled => CardResult::Cancelled,
            Final::NotSent { detail } => CardResult::NotSent { detail },
            Final::Unknown { detail } => CardResult::Unknown { detail },
        })
    }
}

const PAYMENT_COLUMNS: &str = "reference, session_id, provider, order_id, table_number, \
    table_label, amount_cents, language, state_json, sale_json, created_at, updated_at";

const NO_PROVIDER: &str = "none";

fn payment_row(row: &Row<'_>) -> rusqlite::Result<PaymentRow> {
    Ok(PaymentRow {
        reference: row.get(0)?,
        session_id: row.get(1)?,
        provider: if row.get::<_, String>(2)? == NO_PROVIDER {
            None
        } else {
            Some(name_column(row, 2)?)
        },
        order_id: row.get(3)?,
        table: row.get(4)?,
        table_label: row.get(5)?,
        amount_cents: row.get(6)?,
        language: row.get(7)?,
        state: json_column(row, 8)?,
        answer: match row.get::<_, Option<String>>(9)? {
            Some(_) => Some(json_column(row, 9)?),
            None => None,
        },
        created_at: time_column(row, 10)?,
        updated_at: time_column(row, 11)?,
    })
}

/// Oldest first.
pub(crate) fn payments(conn: &Connection) -> Result<Vec<PaymentRow>, HandheldError> {
    let mut query = conn.prepare(&format!(
        "SELECT {PAYMENT_COLUMNS} FROM payments ORDER BY created_at, rowid"
    ))?;
    collect(query.query_map([], payment_row)?)
}

/// `not_found` when there is none.
pub(crate) fn payment(conn: &Connection, reference: &str) -> Result<PaymentRow, HandheldError> {
    conn.query_row(
        &format!("SELECT {PAYMENT_COLUMNS} FROM payments WHERE reference = ?1"),
        [reference],
        payment_row,
    )
    .optional()?
    .ok_or_else(|| HandheldError::local(pos_lan_types::codes::NOT_FOUND))
}

pub(crate) fn save_payment(tx: &Connection, row: &PaymentRow) -> Result<(), HandheldError> {
    let state = match row.state {
        ChargeState::Requested => "requested",
        ChargeState::Ready => "ready",
        ChargeState::Launched => "launched",
        ChargeState::Recovering { .. } => "recovering",
        ChargeState::Resolved(_) => "resolved",
        ChargeState::Reported(_) => "reported",
        ChargeState::Signed => "signed",
    };
    let provider = match row.provider {
        None => NO_PROVIDER,
        Some(ProviderKind::Simulator) => "simulator",
        Some(ProviderKind::WorldlineTap) => "worldline_tap",
    };
    let answer = row.answer.as_ref().map(serde_json::to_string).transpose()?;
    tx.execute(
        "INSERT INTO payments (reference, session_id, provider, order_id, table_number,
           table_label, amount_cents, language, state, state_json, sale_json, created_at,
           updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)
         ON CONFLICT(reference) DO UPDATE SET provider = excluded.provider,
           language = excluded.language, state = excluded.state,
           state_json = excluded.state_json, sale_json = excluded.sale_json,
           updated_at = excluded.updated_at",
        params![
            row.reference,
            row.session_id,
            provider,
            row.order_id,
            row.table,
            row.table_label,
            row.amount_cents,
            row.language,
            state,
            serde_json::to_string(&row.state)?,
            answer,
            timestamp(row.created_at),
            timestamp(Utc::now())
        ],
    )?;
    Ok(())
}

// ── Print jobs ──

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum JobState {
    Waiting,
    Printing,
    Printed,
    Acked,
}

impl JobState {
    fn name(self) -> &'static str {
        match self {
            Self::Waiting => "waiting",
            Self::Printing => "printing",
            Self::Printed => "printed",
            Self::Acked => "acked",
        }
    }
}

#[derive(Clone)]
pub(crate) struct JobRow {
    pub(crate) id: String,
    pub(crate) kind: PrintKind,
    /// The signed sale of a VAT ticket: one job at most.
    pub(crate) event_id: Option<i64>,
    pub(crate) escpos: Vec<u8>,
    pub(crate) table_label: String,
    pub(crate) amount_cents: i64,
    pub(crate) state: JobState,
}

fn kind_name(kind: PrintKind) -> &'static str {
    match kind {
        PrintKind::PreBill => "pre_bill",
        PrintKind::VatTicket => "vat_ticket",
    }
}

fn job_row(row: &Row<'_>) -> rusqlite::Result<JobRow> {
    let kind: String = row.get(1)?;
    Ok(JobRow {
        id: row.get(0)?,
        kind: if kind == kind_name(PrintKind::PreBill) {
            PrintKind::PreBill
        } else {
            PrintKind::VatTicket
        },
        event_id: row.get(2)?,
        escpos: row.get(3)?,
        table_label: row.get(4)?,
        amount_cents: row.get(5)?,
        state: name_column(row, 6)?,
    })
}

const JOB_COLUMNS: &str = "id, kind, event_id, escpos, table_label, amount_cents, state";

pub(crate) fn add_job(tx: &Connection, job: &JobRow) -> Result<(), HandheldError> {
    tx.execute(
        "INSERT INTO print_jobs (id, kind, event_id, escpos, table_label, amount_cents, state,
           created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            job.id,
            kind_name(job.kind),
            job.event_id,
            job.escpos,
            job.table_label,
            job.amount_cents,
            job.state.name(),
            timestamp(Utc::now())
        ],
    )?;
    Ok(())
}

/// What still has to come out of the printer, oldest first.
pub(crate) fn jobs_to_print(conn: &Connection) -> Result<Vec<JobRow>, HandheldError> {
    let mut query = conn.prepare(&format!(
        "SELECT {JOB_COLUMNS} FROM print_jobs WHERE state IN ('waiting', 'printing')
         ORDER BY created_at, rowid"
    ))?;
    collect(query.query_map([], job_row)?)
}

pub(crate) fn job(conn: &Connection, id: &str) -> Result<Option<JobRow>, HandheldError> {
    Ok(conn
        .query_row(
            &format!("SELECT {JOB_COLUMNS} FROM print_jobs WHERE id = ?1"),
            [id],
            job_row,
        )
        .optional()?)
}

pub(crate) fn job_of_event(
    conn: &Connection,
    event_id: i64,
) -> Result<Option<JobRow>, HandheldError> {
    Ok(conn
        .query_row(
            &format!("SELECT {JOB_COLUMNS} FROM print_jobs WHERE event_id = ?1"),
            [event_id],
            job_row,
        )
        .optional()?)
}

pub(crate) fn set_job_state(
    tx: &Connection,
    id: &str,
    state: JobState,
) -> Result<(), HandheldError> {
    tx.execute(
        "UPDATE print_jobs SET state = ?2 WHERE id = ?1",
        params![id, state.name()],
    )?;
    if state == JobState::Printed {
        tx.execute(
            "UPDATE print_jobs SET printed_at = ?2 WHERE id = ?1",
            params![id, timestamp(Utc::now())],
        )?;
    }
    Ok(())
}

/// Printed VAT tickets the till does not know of: job, event, time.
pub(crate) fn jobs_to_acknowledge(
    conn: &Connection,
) -> Result<Vec<(String, i64, String)>, HandheldError> {
    let mut query = conn.prepare(
        "SELECT id, event_id, printed_at FROM print_jobs
         WHERE state = 'printed' AND event_id IS NOT NULL AND printed_at IS NOT NULL",
    )?;
    collect(query.query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?)
}
