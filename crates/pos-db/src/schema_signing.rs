//! Schema of the signing recovery additions (pos-engine lane, 105-106).

/// v105 - an open sign request the FDM keeps refusing.
///
/// A request whose answer is lost stays open and is sent again before
/// anything else (migration 10). When the FDM answers each resend with
/// the same well-formed refusal (`errors[]` with codes) that is not on
/// the list of codes known to mean "not signed", the request would stay
/// open for ever and nothing could be signed again. A manager may then
/// close it (`commands::signing::do_close_refused_sign_request`), and
/// only after enough identical refusals in a row:
///
/// - `pending_signs.refusals`: the identical refusals in a row, reset by
///   any other answer (lost, unreadable, a signature that did not match
///   or could not be archived), so only an FDM that explicitly and
///   consistently refuses can be overruled.
/// - `pending_signs.refusal_codes`: the codes of that refusal, sorted,
///   comma separated (`last_error` keeps its full text).
/// - `pending_sign_closures`: who closed which request, after how many
///   refusals and on what answer. Append-only.
///
/// A closed request ends as `refused`, like one the FDM refused with a
/// known code: its ticket number was never used.
pub(crate) const MIGRATION_105_PENDING_SIGN_CLOSURES: &str = r"
ALTER TABLE pending_signs ADD COLUMN refusals INTEGER NOT NULL DEFAULT 0
    CHECK (refusals >= 0);
ALTER TABLE pending_signs ADD COLUMN refusal_codes TEXT;

-- A resolved request stays resolved (the trigger of migration 10 lists
-- its columns, so the new ones need their own).
CREATE TRIGGER IF NOT EXISTS pending_signs_refusals_no_reopen
BEFORE UPDATE OF refusals, refusal_codes ON pending_signs
WHEN OLD.status <> 'open'
BEGIN
    SELECT RAISE(ABORT, 'a resolved sign request cannot change');
END;

CREATE TABLE IF NOT EXISTS pending_sign_closures (
    id INTEGER PRIMARY KEY,
    pending_sign_id INTEGER NOT NULL UNIQUE REFERENCES pending_signs(id),
    event_label TEXT NOT NULL,
    first_ticket_no INTEGER NOT NULL,
    kind TEXT NOT NULL,
    subject TEXT NOT NULL,
    refusals INTEGER NOT NULL,
    refusal_codes TEXT NOT NULL,
    last_answer TEXT NOT NULL,
    -- INSZ of the manager who confirmed it with their PIN.
    closed_by TEXT NOT NULL,
    closed_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);
CREATE TRIGGER IF NOT EXISTS pending_sign_closures_no_update
BEFORE UPDATE ON pending_sign_closures
BEGIN
    SELECT RAISE(ABORT, 'pending sign closures are append-only');
END;
CREATE TRIGGER IF NOT EXISTS pending_sign_closures_no_delete
BEFORE DELETE ON pending_sign_closures
BEGIN
    SELECT RAISE(ABORT, 'pending sign closures are append-only');
END;
";

/// v106 - the events signed on a later send their operator did not see.
///
/// When an answer is lost the operator is told to try again; meanwhile the
/// background tick, or another command, sends the request again and archives
/// its event. The operator's retry must come back to that event and sign
/// nothing, also when the till was restarted in between. A row is written in
/// the archive transaction of such an event, and `claimed_at` is set, once,
/// when a retry was given it: the same operation after that is a new one.
/// Rows are never deleted.
pub(crate) const MIGRATION_106_LATE_SIGN_ANSWERS: &str = r"
CREATE TABLE IF NOT EXISTS late_sign_answers (
    pending_sign_id INTEGER PRIMARY KEY REFERENCES pending_signs(id),
    archived_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    claimed_at TEXT
);
CREATE TRIGGER IF NOT EXISTS late_sign_answers_claimed_once
BEFORE UPDATE ON late_sign_answers
WHEN OLD.claimed_at IS NOT NULL OR NEW.claimed_at IS NULL
    OR NEW.pending_sign_id <> OLD.pending_sign_id OR NEW.archived_at <> OLD.archived_at
BEGIN
    SELECT RAISE(ABORT, 'a late sign answer is only claimed, once');
END;
CREATE TRIGGER IF NOT EXISTS late_sign_answers_no_delete
BEFORE DELETE ON late_sign_answers
BEGIN
    SELECT RAISE(ABORT, 'late sign answers cannot be deleted');
END;
";
