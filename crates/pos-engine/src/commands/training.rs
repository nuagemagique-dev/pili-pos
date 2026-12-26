//! An order belongs to one mode: opened in training it is signed, paid and
//! cleared in training only, and a real order is never signed as training.
//!
//! The mode of an order is the one its lines were registered in (event P,
//! or T in training). An order nothing was registered for yet, or whose
//! lines were all removed again, has none: it follows the
//! till, which cannot change mode while such an order is open
//! (`settings::do_set_training_mode`), nor by restarting ([`at_start`]).

#![expect(
    clippy::fn_params_excessive_bools,
    reason = "the mode is `PosConfig::training_mode`, a bool in every command"
)]

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

use crate::commands::{errors, owner_settings};

/// The key of the mode in force in the owner settings store (each switch
/// is logged there, with who did it).
const KEY_TRAINING: &str = "training_mode";

/// The mode the till was last in; `None` before this was kept.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Stored {
    #[serde(default)]
    on: Option<bool>,
}

/// Keep `on` as the mode in force, before it is.
pub(crate) fn store(db: &Connection, on: bool, changed_by: Option<&str>) -> Result<(), String> {
    owner_settings::set(db, KEY_TRAINING, &Stored { on: Some(on) }, changed_by).map(|_| ())
}

/// Whether `order_id` was taken in training: the label of the first event
/// that registered a line it still holds (a split bill holds lines of its
/// table), or a removed one whose correction is not registered yet. `None`
/// when there is none: a table emptied in training serves a real one next.
pub(crate) fn mode_of(db: &Connection, order_id: i64) -> rusqlite::Result<Option<bool>> {
    db.query_row(
        "SELECT e.event_type = 'T'
         FROM order_entries n JOIN fiscal_events e ON e.id = n.sent_event_id
         WHERE n.order_id = ?1
           AND (EXISTS (SELECT 1 FROM order_lines l
                        WHERE l.id = n.line_id AND l.order_id = ?1)
                OR EXISTS (SELECT 1 FROM order_entries u
                           WHERE u.line_id = n.line_id AND u.order_id = ?1
                             AND u.sent_event_id IS NULL))
         ORDER BY e.id LIMIT 1",
        params![order_id],
        |r| r.get(0),
    )
    .optional()
}

/// Refuse to sign anything for an order of the other mode
/// (`order_other_mode`). Nothing is signed or changed.
pub(crate) fn refuse_other_mode(
    db: &Connection,
    order_id: i64,
    training: bool,
) -> Result<(), String> {
    match mode_of(db, order_id).map_err(errors::internal)? {
        Some(mode) if mode != training => Err(errors::ORDER_OTHER_MODE.into()),
        _ => Ok(()),
    }
}

/// The modes of the open orders that hold lines, or a correction still to
/// be registered.
fn open_modes(db: &Connection) -> rusqlite::Result<Vec<Option<bool>>> {
    let mut stmt = db.prepare(
        "SELECT o.id, EXISTS (SELECT 1 FROM order_lines l WHERE l.order_id = o.id)
         FROM orders o WHERE o.status = 'open'",
    )?;
    let orders: Vec<(i64, bool)> = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;
    let mut modes = Vec::new();
    for (id, has_lines) in orders {
        let mode = mode_of(db, id)?;
        if has_lines || mode.is_some() {
            modes.push(mode);
        }
    }
    Ok(modes)
}

/// Whether an open order keeps the till from going to `training`: one of
/// the mode it leaves, or one nothing was signed for yet.
pub(crate) fn blocks_switch(db: &Connection, training: bool) -> rusqlite::Result<bool> {
    Ok(open_modes(db)?.iter().any(|mode| *mode != Some(training)))
}

/// The mode the till starts in: `configured` (`pos.json`), unless orders
/// are still open. Then it stays in the mode they were taken in, so that a
/// restart never turns a training order into a real sale, or the reverse.
pub(crate) fn at_start(db: &Connection, configured: bool) -> Result<bool, String> {
    let open = open_modes(db).map_err(errors::internal)?;
    let stored = owner_settings::get::<Stored>(db, KEY_TRAINING)?.on;
    let mode = if open.is_empty() {
        configured
    } else if let Some(on) = stored {
        on
    } else if open.iter().any(Option::is_some) {
        // A database from before the mode was kept: what was signed says it.
        !open.contains(&Some(false))
    } else {
        configured
    };
    if mode != configured {
        tracing::warn!(
            training = mode,
            "boot: open orders keep the till in their mode"
        );
    }
    store(db, mode, None)?;
    Ok(mode)
}
