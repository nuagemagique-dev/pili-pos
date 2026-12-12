//! Schema of the two-way catalog sync with pili-api (migration 95, contract
//! v1.1, `docs/internal/design/EXTERNAL_ORDERS_API.md` section 5). In every
//! build: the tables are plain local data, never fiscal; the push itself
//! needs the `pili_api` section of `pos.json`.
//!
//! A change is one field of one entity (`category`, `item`, `group`,
//! `option`) under its stable key. The menu editor and `set_allergens`
//! write one row per changed field in the transaction of the edit; the
//! outbox worker sends them (`POST /catalog/changes`). Step 3 (the
//! dashboard's changes) writes the changes it pulls into the same journal
//! with `origin = 'dashboard'`.
//!
//! - `catalog_changes`: the journal. Append-only, like `menu_change_log`:
//!   a row is never updated or deleted (triggers).
//! - `catalog_change_state`: the small mutable side of a journal row, one
//!   row per change: the push state (`pending`, then `applied`,
//!   `superseded`, `invalid` or `baseline`, the last meaning "carried by
//!   the whole catalog of the first `PUT /catalog`"), pili-api's message,
//!   the remote version once known, the attempts. Kept apart so that the
//!   journal stays strictly immutable; a final state never changes again
//!   and no row is deleted (triggers).
//! - `catalog_field_clock`: per (entity, key, field), the last change
//!   that set it (`changed_at` with its offset, `change_id`, `origin`).
//!   Step 3's last-write-wins compares a pulled change against it. A cache
//!   of the journal: rewritten in place.
//! - `catalog_sync_cursor`: one row, the cursor of the dashboard's feed
//!   (`changes_version`, null until the baseline), whether the baseline
//!   is done (`none`, `done`, `pending_pull`: pili-api already had a
//!   catalog and the POS has to read it first, step 3) and the retry
//!   state of the push (a failed batch holds the whole queue, so changes
//!   go out in their order).

/// v95 - the catalog change journal, its push state, the per-field clock
/// and the sync cursor.
pub(crate) const MIGRATION_095_CATALOG_CHANGES: &str = r"
CREATE TABLE IF NOT EXISTS catalog_changes (
    id INTEGER PRIMARY KEY,
    change_id TEXT NOT NULL UNIQUE,
    origin TEXT NOT NULL CHECK(origin IN ('pos','dashboard')),
    author TEXT NOT NULL,
    entity TEXT NOT NULL CHECK(entity IN ('category','item','group','option')),
    key TEXT NOT NULL,
    field TEXT NOT NULL,
    value_json TEXT NOT NULL,
    changed_at TEXT NOT NULL,
    recorded_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);
CREATE INDEX IF NOT EXISTS idx_catalog_changes_field
    ON catalog_changes(entity, key, field);
CREATE TRIGGER IF NOT EXISTS catalog_changes_no_update
BEFORE UPDATE ON catalog_changes
BEGIN
    SELECT RAISE(ABORT, 'catalog_changes is append-only');
END;
CREATE TRIGGER IF NOT EXISTS catalog_changes_no_delete
BEFORE DELETE ON catalog_changes
BEGIN
    SELECT RAISE(ABORT, 'catalog_changes is append-only');
END;

CREATE TABLE IF NOT EXISTS catalog_change_state (
    change_id TEXT PRIMARY KEY REFERENCES catalog_changes(change_id),
    state TEXT NOT NULL DEFAULT 'pending'
        CHECK(state IN ('pending','applied','superseded','invalid','baseline')),
    remote_version INTEGER,
    message TEXT,
    attempts INTEGER NOT NULL DEFAULT 0,
    last_attempt_at TEXT,
    settled_at TEXT
);
CREATE INDEX IF NOT EXISTS idx_catalog_change_state_state
    ON catalog_change_state(state);
CREATE TRIGGER IF NOT EXISTS catalog_change_state_final
BEFORE UPDATE ON catalog_change_state
WHEN OLD.state <> 'pending' OR NEW.change_id <> OLD.change_id
BEGIN
    SELECT RAISE(ABORT, 'a settled catalog change keeps its state');
END;
CREATE TRIGGER IF NOT EXISTS catalog_change_state_no_delete
BEFORE DELETE ON catalog_change_state
BEGIN
    SELECT RAISE(ABORT, 'catalog_change_state is never deleted');
END;

CREATE TABLE IF NOT EXISTS catalog_field_clock (
    entity TEXT NOT NULL,
    key TEXT NOT NULL,
    field TEXT NOT NULL,
    changed_at TEXT NOT NULL,
    change_id TEXT NOT NULL,
    origin TEXT NOT NULL CHECK(origin IN ('pos','dashboard')),
    PRIMARY KEY (entity, key, field)
);

CREATE TABLE IF NOT EXISTS catalog_sync_cursor (
    id INTEGER PRIMARY KEY CHECK(id = 1),
    changes_version INTEGER,
    baseline TEXT NOT NULL DEFAULT 'none'
        CHECK(baseline IN ('none','done','pending_pull')),
    baseline_at TEXT,
    failures INTEGER NOT NULL DEFAULT 0,
    next_attempt_at TEXT,
    last_error TEXT,
    last_push_at TEXT
);
INSERT OR IGNORE INTO catalog_sync_cursor (id) VALUES (1);
";
