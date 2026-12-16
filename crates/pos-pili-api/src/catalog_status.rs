//! What the menu sync panel shows (contract v1.1, section 5; step 4):
//! where the baseline is, what waits to be sent, when the sync last
//! went through, its last error, and the latest changes that did not
//! take on either side, each with the name of its entry and the reason.
//!
//! Read only, no customer data: menu names, prices and flags only.

use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;
use serde_json::Value;

use crate::catalog_sync::{Baseline, cursor, pending_count};
use crate::changes::CREATE;
use crate::errors::Result;
use crate::keys::Entity;

/// How many refused or superseded changes the panel lists at most.
pub const REFUSED_MAX: usize = 20;
/// The length of a value or a reason on the screen.
const SHOWN_CHARS: usize = 120;

/// The sync's state, as the panel reads it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct CatalogSyncHealth {
    /// `none` (the first sync has not run), `pending_pull` (pili-api
    /// already had a menu: it is merged first) or `done`.
    pub baseline: String,
    /// POS changes waiting to be sent.
    pub pending: i64,
    /// The last time a push or a pull went through (SQLite UTC).
    pub last_sync_at: Option<String>,
    pub last_push_at: Option<String>,
    pub last_pull_at: Option<String>,
    /// The push is held (backoff) after a failure: its detail.
    pub push_error: Option<String>,
    /// The kind of `push_error` ([`crate::catalog_sync::ErrorKind`]).
    pub push_error_code: Option<String>,
    /// The last read of the dashboard's changes failed: its detail.
    pub pull_error: Option<String>,
    /// The kind of `pull_error`.
    pub pull_error_code: Option<String>,
    /// Pulled changes waiting for their parent.
    pub held: i64,
    /// Pulled changes the POS refused.
    pub rejected: i64,
    /// The latest changes that did not take, newest first.
    pub refused: Vec<RefusedChange>,
    /// POS changes held until the owner links their entry in the dashboard
    /// ([`crate::holds`]).
    pub waiting_link: i64,
    /// The entries waiting for that link, with their names (at most
    /// [`REFUSED_MAX`]).
    pub waiting_keys: Vec<WaitingEntry>,
    /// The last publish of the merged catalog a manager asked for.
    pub publish: Option<crate::catalog_publish::PublishState>,
}

/// An entry waiting for a manual link in the dashboard.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WaitingEntry {
    pub entity: String,
    pub key: String,
    /// Its name as the menu holds it, `None` when the POS has no such row.
    pub name: Option<String>,
    /// pili-api's message.
    pub message: Option<String>,
}

/// One change that did not take.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RefusedChange {
    /// `pos`: a change made here that pili-api did not take; `dashboard`:
    /// a change of the dashboard the POS did not take.
    pub origin: String,
    pub entity: String,
    pub key: String,
    /// The entry's name as the menu holds it (or as the change carried
    /// it), `None` when neither knows one.
    pub name: Option<String>,
    /// The field (`price_cents`, `names.fr`, ...); `_create` for a whole
    /// new entry.
    pub field: String,
    /// The value as JSON text, cut for the screen; `None` for a `_create`.
    pub value: Option<String>,
    /// `superseded` (a later change of the same field won) or `invalid`.
    pub outcome: String,
    /// Why, when there is a message.
    pub reason: Option<String>,
    /// When it was settled (SQLite UTC).
    pub at: Option<String>,
}

/// The panel's view of the sync; names in `lang` (else French, else any).
pub fn health(conn: &Connection, lang: &str) -> Result<CatalogSyncHealth> {
    let state = cursor(conn)?;
    let (last_push_at, last_pull_at): (Option<String>, Option<String>) = conn.query_row(
        "SELECT last_push_at, last_pull_at FROM catalog_sync_cursor WHERE id = 1",
        [],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    let pull = crate::catalog_pull::health(conn)?;
    // Both are `datetime('now')`: the text order is the time order.
    let last_sync_at = match (&last_push_at, &last_pull_at) {
        (Some(a), Some(b)) => Some(a.max(b).clone()),
        (a, b) => a.clone().or_else(|| b.clone()),
    };
    Ok(CatalogSyncHealth {
        baseline: match state.baseline {
            Baseline::None => "none",
            Baseline::Done => "done",
            Baseline::PendingPull => "pending_pull",
        }
        .to_string(),
        pending: pending_count(conn)?,
        last_sync_at,
        last_push_at,
        last_pull_at,
        push_error: if state.failures > 0 {
            state.last_error
        } else {
            None
        },
        push_error_code: if state.failures > 0 {
            state.last_error_code
        } else {
            None
        },
        pull_error: pull.pull_error,
        pull_error_code: pull.pull_error_code,
        held: pull.held,
        rejected: pull.rejected,
        refused: refused(conn, lang, REFUSED_MAX)?,
        waiting_link: crate::holds::held_count(conn)?,
        waiting_keys: crate::holds::list(conn, REFUSED_MAX)?
            .into_iter()
            .map(|k| {
                let name = local_name(conn, &k.entity, &k.key, lang)?;
                Ok(WaitingEntry {
                    entity: k.entity,
                    key: k.key,
                    name,
                    message: k.message.map(|m| cut(&m)),
                })
            })
            .collect::<Result<Vec<_>>>()?,
        publish: crate::catalog_publish::last(conn)?,
    })
}

/// The latest `limit` changes settled `superseded` or `invalid`, both
/// origins, newest first. A pulled change that lost holding the value the
/// POS already had (`superseded`, "same value") is no conflict: left out.
pub fn refused(conn: &Connection, lang: &str, limit: usize) -> Result<Vec<RefusedChange>> {
    let mut stmt = conn.prepare(
        "SELECT c.origin, c.entity, c.key, c.field, c.value_json, s.state, s.message,
                s.settled_at
         FROM catalog_changes c JOIN catalog_change_state s ON s.change_id = c.change_id
         WHERE s.state IN ('superseded', 'invalid')
           AND NOT (c.origin = 'dashboard' AND s.state = 'superseded'
                    AND s.message IS 'same value')
         ORDER BY s.settled_at DESC, c.id DESC LIMIT ?1",
    )?;
    let rows = stmt
        .query_map(params![i64::try_from(limit).unwrap_or(20)], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, Option<String>>(6)?,
                r.get::<_, Option<String>>(7)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    rows.into_iter()
        .map(
            |(origin, entity, key, field, value_json, outcome, reason, at)| {
                let value: Option<Value> = serde_json::from_str(&value_json).ok();
                let name = local_name(conn, &entity, &key, lang)?.or_else(|| {
                    value
                        .as_ref()
                        .filter(|_| field == CREATE)
                        .and_then(|v| carried_name(v, lang))
                });
                Ok(RefusedChange {
                    origin,
                    entity,
                    key,
                    name,
                    value: (field != CREATE).then(|| cut(&value_json)),
                    field,
                    outcome,
                    reason: reason.map(|r| cut(&r)),
                    at,
                })
            },
        )
        .collect()
}

fn cut(s: &str) -> String {
    if s.chars().count() <= SHOWN_CHARS {
        return s.to_string();
    }
    let mut out: String = s.chars().take(SHOWN_CHARS - 1).collect();
    out.push('…');
    out
}

/// The translations' name of the entry holding `key`, if the POS has it.
fn local_name(conn: &Connection, entity: &str, key: &str, lang: &str) -> Result<Option<String>> {
    let Some(entity) = Entity::parse(entity) else {
        return Ok(None);
    };
    let id: Option<i64> = conn
        .query_row(
            &format!("SELECT id FROM {} WHERE external_id = ?1", entity.table()),
            params![key],
            |r| r.get(0),
        )
        .optional()?;
    let Some(id) = id else {
        return Ok(None);
    };
    let kind = match entity {
        Entity::Category => "category",
        Entity::Item => "menu_item",
        Entity::Group => "modifier_group",
        Entity::Option => "modifier",
    };
    Ok(conn
        .query_row(
            "SELECT value FROM translations
             WHERE entity_type = ?1 AND entity_id = ?2 AND field = 'name'
             ORDER BY lang = ?3 DESC, lang = 'fr' DESC, lang LIMIT 1",
            params![kind, id, lang],
            |r| r.get(0),
        )
        .optional()?)
}

/// The name a `_create` carries (`names.<lang>`).
fn carried_name(value: &Value, lang: &str) -> Option<String> {
    let names = value.get("names")?.as_object()?;
    names
        .get(lang)
        .or_else(|| names.get("fr"))
        .or_else(|| names.values().next())
        .and_then(Value::as_str)
        .map(str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;
    use pos_db::schema::run_migrations;

    fn journal(c: &Connection, id: &str, origin: &str, field: &str, value: &str, state: &str) {
        c.execute(
            "INSERT INTO catalog_changes
                (change_id, origin, author, entity, key, field, value_json, changed_at)
             VALUES (?1, ?2, 'M', 'item', 'k1', ?3, ?4, '2026-12-12T10:00:00.000+01:00')",
            params![id, origin, field, value],
        )
        .unwrap();
        c.execute(
            "INSERT INTO catalog_change_state (change_id) VALUES (?1)",
            params![id],
        )
        .unwrap();
        if state != "pending" {
            c.execute(
                "UPDATE catalog_change_state SET state = ?2, message = 'why',
                        settled_at = datetime('now') WHERE change_id = ?1",
                params![id, state],
            )
            .unwrap();
        }
    }

    #[test]
    fn an_empty_journal_reads_as_nothing_to_do() {
        let c = Connection::open_in_memory().unwrap();
        run_migrations(&c).unwrap();
        let h = health(&c, "fr").unwrap();
        assert_eq!(h.baseline, "none");
        assert_eq!((h.pending, h.held, h.rejected), (0, 0, 0));
        assert!(h.refused.is_empty() && h.last_sync_at.is_none() && h.push_error.is_none());
    }

    #[test]
    fn refused_changes_carry_a_name_and_a_reason_and_never_the_pending_ones() {
        let c = Connection::open_in_memory().unwrap();
        run_migrations(&c).unwrap();
        journal(&c, "a", "pos", "price_cents", "1250", "invalid");
        journal(&c, "b", "dashboard", "price_cents", "900", "superseded");
        journal(&c, "c", "pos", "price_cents", "1", "pending");
        journal(
            &c,
            "d",
            "dashboard",
            CREATE,
            r#"{"names":{"fr":"Poké","zh":"波奇"}}"#,
            "invalid",
        );
        journal(&c, "e", "pos", "price_cents", "2", "applied");
        let list = refused(&c, "zh", 20).unwrap();
        assert_eq!(list.len(), 3);
        let by_id = |field: &str, origin: &str| {
            list.iter()
                .find(|r| r.field == field && r.origin == origin)
                .unwrap()
                .clone()
        };
        let create = by_id(CREATE, "dashboard");
        assert_eq!(create.name.as_deref(), Some("波奇"));
        assert_eq!(create.value, None);
        let pos = by_id("price_cents", "pos");
        assert_eq!(
            (
                pos.outcome.as_str(),
                pos.value.as_deref(),
                pos.reason.as_deref()
            ),
            ("invalid", Some("1250"), Some("why"))
        );
        assert_eq!(by_id("price_cents", "dashboard").outcome, "superseded");
        assert_eq!(refused(&c, "fr", 2).unwrap().len(), 2);
        assert_eq!(health(&c, "fr").unwrap().pending, 1);
    }

    #[test]
    fn a_long_value_is_cut() {
        let long = "x".repeat(500);
        assert_eq!(cut(&long).chars().count(), SHOWN_CHARS);
        assert_eq!(cut("short"), "short");
    }
}
