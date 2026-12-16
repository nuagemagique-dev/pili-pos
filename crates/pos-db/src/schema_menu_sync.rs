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
//!   `superseded`, `invalid`, `baseline` meaning "carried by the whole
//!   catalog of the first `PUT /catalog`", or `carried` meaning "carried
//!   by a later `_create` of its entity", sent because pili-api did not
//!   know the key), pili-api's message,
//!   the remote version once known, the attempts. Kept apart so that the
//!   journal stays strictly immutable; a final state never changes again
//!   and no row is deleted (triggers). A row starts `pending`.
//! - Both tables refuse an INSERT onto an existing row (BEFORE INSERT
//!   triggers), so `INSERT OR REPLACE` cannot rewrite one either: SQLite
//!   runs no DELETE trigger for a REPLACE unless recursive triggers are
//!   on, which this database leaves off.
//! - `catalog_known_keys`: the keys pili-api knows, (entity, key): one
//!   that was in an acknowledged `PUT /catalog`, or whose `_create` was
//!   applied (or superseded: it existed already). The first change of an
//!   unknown key goes as a `_create` of the whole entity. Rebuilt from a
//!   snapshot of pili-api's catalog when the POS merges one (after a feed
//!   reset, pili-api restored from a backup), otherwise insert-only.
//! - `catalog_field_clock`: per (entity, key, field), the last change
//!   that set it (`changed_at` with its offset, `change_id`, `origin`).
//!   Step 3's last-write-wins compares a pulled change against it. A cache
//!   of the journal: rewritten in place.
//! - `catalog_sync_cursor`: one row, the cursor of the dashboard's feed
//!   (`changes_version`, null until the baseline), whether the baseline
//!   is done (`none`, `done`, `pending_pull`: pili-api already had a
//!   catalog and the POS has to read it first, step 3) and the retry
//!   state of the push (a failed batch holds the whole queue, so changes
//!   go out in their order), and the last whole catalog sent while the
//!   baseline is not done (`sent_catalog`, `sent_mark`, `sent_at`): when
//!   its answer got lost, a later `GET /catalog` recognises it by its
//!   `export_id` (migration 98: `sent_export_id`, `sent_sha256`).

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
CREATE TRIGGER IF NOT EXISTS catalog_changes_no_replace
BEFORE INSERT ON catalog_changes
WHEN EXISTS (SELECT 1 FROM catalog_changes
             WHERE change_id = NEW.change_id OR (NEW.id IS NOT NULL AND id = NEW.id))
BEGIN
    SELECT RAISE(ABORT, 'catalog_changes is append-only');
END;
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
        CHECK(state IN ('pending','applied','superseded','invalid','baseline','carried')),
    remote_version INTEGER,
    message TEXT,
    attempts INTEGER NOT NULL DEFAULT 0,
    last_attempt_at TEXT,
    settled_at TEXT
);
CREATE INDEX IF NOT EXISTS idx_catalog_change_state_state
    ON catalog_change_state(state);
CREATE TRIGGER IF NOT EXISTS catalog_change_state_starts_pending
BEFORE INSERT ON catalog_change_state
WHEN NEW.state IS NOT 'pending'
    OR EXISTS (SELECT 1 FROM catalog_change_state WHERE change_id = NEW.change_id)
BEGIN
    SELECT RAISE(ABORT, 'a catalog change state starts pending, once');
END;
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
    last_push_at TEXT,
    sent_catalog TEXT,
    sent_mark INTEGER,
    sent_at TEXT
);
INSERT OR IGNORE INTO catalog_sync_cursor (id) VALUES (1);

CREATE TABLE IF NOT EXISTS catalog_known_keys (
    entity TEXT NOT NULL CHECK(entity IN ('category','item','group','option')),
    key TEXT NOT NULL,
    known_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    PRIMARY KEY (entity, key)
);
";

/// v96 - the pull of the dashboard's changes (step 3). The pulled changes
/// go into the same journal (`origin` as the feed gives it) with their
/// local verdict in `catalog_change_state`: `applied`, `superseded` (a
/// later local change of the field won), `invalid` (refused locally, with
/// the reason) or `pending` (held: its parent is not here yet, retried on
/// each pass). A pulled change is never pushed (the push sends only
/// `origin = 'pos'`). The cursor row gets the pull's own health: the last
/// good pull and the last pull error (the push keeps its own backoff).
pub(crate) const MIGRATION_096_CATALOG_PULL: &str = r"
ALTER TABLE catalog_sync_cursor ADD COLUMN last_pull_at TEXT;
ALTER TABLE catalog_sync_cursor ADD COLUMN pull_error TEXT;
CREATE INDEX IF NOT EXISTS idx_catalog_changes_origin ON catalog_changes(origin);
";

/// v97 - the kind of the last catalog sync failure, beside its text: the
/// status panel and the "Synchroniser le menu" button tell a server out of
/// reach (`unreachable`) from a refusal (`refused`, a 4xx), a held queue
/// (`held`: 413, 429, or nothing of a batch settled) and any other failure
/// (`failed`: a 5xx, an unreadable answer or snapshot). `last_error_code`
/// goes with `last_error` (the push and the snapshot), `pull_error_code`
/// with `pull_error`. Null with no error, or for an error written before.
pub(crate) const MIGRATION_097_CATALOG_ERROR_CODES: &str = r"
ALTER TABLE catalog_sync_cursor ADD COLUMN last_error_code TEXT;
ALTER TABLE catalog_sync_cursor ADD COLUMN pull_error_code TEXT;
";

/// v98 - the first sync as pili-api built it (its catalog sync contract,
/// `/mnt/project-files/pili-api/catalog-sync-contract.md`):
/// each `PUT /catalog` carries an `export_id` (a UUID) and pili-api answers
/// the SHA-256 of the catalog bytes it got. While the first sync is not
/// done, the POS keeps, beside the catalog it sent first (`sent_catalog`,
/// `sent_mark`, `sent_at`), that export's id and the SHA-256 of its bytes:
/// when the answer got lost, `GET /catalog` names the export that made the
/// first sync (`baseline_export_id`), and an answer is recognised as the
/// one to these bytes by its `export_id` or its `catalog_sha256`.
pub(crate) const MIGRATION_098_CATALOG_EXPORT_ID: &str = r"
ALTER TABLE catalog_sync_cursor ADD COLUMN sent_export_id TEXT;
ALTER TABLE catalog_sync_cursor ADD COLUMN sent_sha256 TEXT;
";

/// v99 - every export sent before the first sync is done, the reset epoch
/// of the feed and the retry of a change waiting for a manual link.
///
/// - `catalog_sent_exports`: one row per `PUT /catalog` sent while the
///   baseline is not done (the catalog as journalled, the mark of its
///   read, its `export_id` and the SHA-256 of the exact `catalog` bytes
///   sent). An answer, or `baseline_export_id`, naming any of them is
///   recognised; emptied once the baseline is done. The export a
///   pre-98 database remembered (no `export_id`, no SHA-256) is carried
///   over: its SHA-256 is that of the catalog text it kept, which is what
///   such a POS sent.
/// - `catalog_sync_cursor.reset_epoch`: counts the feed resets (pili-api
///   restored from a backup); the ids of a snapshot merge carry it, so a
///   second merge at the same `changes_version` is not skipped.
/// - `catalog_change_state.retry_at`: a pending change pili-api refused
///   because its key waits for a manual link in the dashboard is sent
///   again from that instant (30 s doubling, at most 30 min).
pub(crate) const MIGRATION_099_CATALOG_SENT_EXPORTS: &str = r"
CREATE TABLE IF NOT EXISTS catalog_sent_exports (
    id INTEGER PRIMARY KEY,
    export_id TEXT UNIQUE,
    sha256 TEXT,
    catalog TEXT NOT NULL,
    mark INTEGER NOT NULL,
    sent_at TEXT NOT NULL
);
INSERT INTO catalog_sent_exports (export_id, sha256, catalog, mark, sent_at)
    SELECT sent_export_id, sent_sha256, sent_catalog, sent_mark, sent_at
    FROM catalog_sync_cursor
    WHERE id = 1 AND baseline <> 'done' AND sent_catalog IS NOT NULL
      AND sent_mark IS NOT NULL AND sent_at IS NOT NULL;
ALTER TABLE catalog_sync_cursor ADD COLUMN reset_epoch INTEGER NOT NULL DEFAULT 0;
ALTER TABLE catalog_change_state ADD COLUMN retry_at TEXT;
";

/// v100 - pili-api step 6b: the keys waiting for a manual link, the changes
/// held for them, the restore after a feed reset and the publish requests.
///
/// - `catalog_pending_keys`: the POS keys pili-api lists in `pending_keys`
///   (the baseline answer of `PUT /catalog`, `GET /catalog`): they wait for
///   the owner's manual link in the dashboard. A cache, replaced by every
///   list read, a key dropped once it shows up in the feed (the link is
///   recorded there). Never fiscal.
/// - `catalog_change_state.held_reason`, `held_entity`, `held_key`: a pending
///   POS change answered `held` (`manual_link`, not stored by pili-api), or
///   held by the POS itself before sending because it touches a descendant
///   of a pending key: it is sent again, with the same `change_id` and
///   `changed_at`, once the key it waits for is no longer pending.
/// - `catalog_sync_cursor.pending_keys_at`: when the list was last read
///   (the worker reads `GET /catalog` again now and then while changes are
///   held); `restoring`: the snapshot merge in progress follows a feed reset
///   (pili-api restored from a backup), so every newer local field is
///   pushed back whoever wrote it.
/// - `catalog_publish_requests`: each publish of the merged catalog to
///   the platforms a manager asked for (`POST /catalog/publish`), with its
///   `request_id` (kept for retries and for reading the state again) and the
///   last state pili-api gave. The row is updated as the state moves; rows
///   are never deleted.
pub(crate) const MIGRATION_100_CATALOG_HOLDS_PUBLISH: &str = r"
CREATE TABLE IF NOT EXISTS catalog_pending_keys (
    entity TEXT NOT NULL CHECK(entity IN ('category','item','group','option')),
    key TEXT NOT NULL,
    reason TEXT NOT NULL DEFAULT 'manual_link',
    message TEXT,
    listed_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    PRIMARY KEY (entity, key)
);
ALTER TABLE catalog_change_state ADD COLUMN held_reason TEXT;
ALTER TABLE catalog_change_state ADD COLUMN held_entity TEXT;
ALTER TABLE catalog_change_state ADD COLUMN held_key TEXT;
ALTER TABLE catalog_sync_cursor ADD COLUMN pending_keys_at TEXT;
ALTER TABLE catalog_sync_cursor ADD COLUMN restoring INTEGER NOT NULL DEFAULT 0;
CREATE TABLE IF NOT EXISTS catalog_publish_requests (
    id INTEGER PRIMARY KEY,
    request_id TEXT NOT NULL UNIQUE,
    requested_by TEXT NOT NULL,
    requested_at TEXT NOT NULL DEFAULT (datetime('now')),
    state TEXT NOT NULL DEFAULT 'sending'
        CHECK(state IN ('sending','queued','held','published','failed')),
    publish_id TEXT,
    reason TEXT,
    changes_version INTEGER,
    server_requested_at TEXT,
    published_at TEXT,
    error TEXT,
    error_code TEXT,
    checked_at TEXT
);
CREATE TRIGGER IF NOT EXISTS catalog_publish_requests_no_delete
BEFORE DELETE ON catalog_publish_requests
BEGIN
    SELECT RAISE(ABORT, 'catalog_publish_requests is never deleted');
END;
";
