//! Schema of the signing recovery additions (pos-engine lane, 105, 106, 110
//! and 111).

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

/// v110 - the events archived but maybe never shown.
///
/// The till can die once an event is archived and before its operator sees
/// the result: a printer that does not answer makes that last seconds. They
/// do it again, and it must come back to the event. So every event with
/// something to print or open gets its row in `late_sign_answers`, whoever
/// waits for it, and `followed_up_at` is set, once, when that is done. The
/// one its operator waited for is claimed at the same moment. A row left
/// without `followed_up_at` belongs to a till that stopped half-way.
///
/// The rows of 106 were followed up. The index keeps the look-up at the few
/// unclaimed rows.
pub(crate) const MIGRATION_110_UNSHOWN_SIGN_ANSWERS: &str = r"
ALTER TABLE late_sign_answers ADD COLUMN followed_up_at TEXT;
DROP TRIGGER late_sign_answers_claimed_once;
UPDATE late_sign_answers SET followed_up_at = archived_at;
CREATE TRIGGER late_sign_answers_claimed_once
BEFORE UPDATE ON late_sign_answers
WHEN OLD.claimed_at IS NOT NULL
    OR (OLD.followed_up_at IS NOT NULL AND NEW.followed_up_at IS NOT OLD.followed_up_at)
    OR (NEW.claimed_at IS NULL AND NEW.followed_up_at IS NULL)
    OR NEW.pending_sign_id <> OLD.pending_sign_id OR NEW.archived_at <> OLD.archived_at
BEGIN
    SELECT RAISE(ABORT, 'a late sign answer is only followed up, then claimed, once');
END;
CREATE INDEX idx_late_sign_answers_unclaimed
    ON late_sign_answers(pending_sign_id) WHERE claimed_at IS NULL;
";

/// v111 - the request of an archived event.
///
/// A copy (event C) prints what its original printed: the ticket or the
/// report stored with the original's request
/// (`queries::pending_signs::of_event`).
pub(crate) const MIGRATION_111_REQUEST_OF_EVENT: &str = r"
CREATE INDEX idx_pending_signs_event ON pending_signs(fiscal_event_id)
    WHERE fiscal_event_id IS NOT NULL;
";

#[cfg(test)]
mod tests {
    use super::*;

    /// A till updated from 106: its answers were followed up, and the one no
    /// retry was given yet can still be claimed.
    #[test]
    fn v110_keeps_the_late_answers_of_106() {
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE pending_signs (id INTEGER PRIMARY KEY);
             INSERT INTO pending_signs (id) VALUES (1), (2);",
        )
        .unwrap();
        conn.execute_batch(MIGRATION_106_LATE_SIGN_ANSWERS).unwrap();
        conn.execute_batch(
            "INSERT INTO late_sign_answers (pending_sign_id) VALUES (1), (2);
             UPDATE late_sign_answers SET claimed_at = 'then' WHERE pending_sign_id = 1;",
        )
        .unwrap();
        conn.execute_batch(MIGRATION_110_UNSHOWN_SIGN_ANSWERS)
            .unwrap();
        let open: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM late_sign_answers WHERE followed_up_at IS NULL",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(open, 0);
        let claim = |id: i64| {
            conn.execute(
                "UPDATE late_sign_answers SET claimed_at = 'now' WHERE pending_sign_id = ?1",
                [id],
            )
        };
        assert!(claim(1).is_err(), "claimed once");
        assert_eq!(claim(2).unwrap(), 1);
    }
}
