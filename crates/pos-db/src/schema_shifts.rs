//! Schema of the declared departures (pos-engine lane, 112).

/// v112 - the hour somebody says they really left at.
///
/// A person who forgets "Fin de service" is clocked out the next time they
/// come: the S event and `staff_shifts.ended_at` carry the time of that
/// moment, never an earlier one. The hour they left at is kept here, for the
/// payroll. Local data: it reaches no signed request. Append-only, the last
/// row of a shift counts (`commands::forgotten_shifts`).
pub(crate) const MIGRATION_112_SHIFT_DEPARTURES: &str = r"
CREATE TABLE IF NOT EXISTS shift_departures (
    id INTEGER PRIMARY KEY,
    shift_id INTEGER NOT NULL REFERENCES staff_shifts(id),
    -- UTC, RFC 3339, like staff_shifts.
    left_at TEXT NOT NULL,
    -- INSZ of who gave the hour: the person, or a manager.
    entered_by TEXT NOT NULL,
    entered_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
);
CREATE INDEX IF NOT EXISTS idx_shift_departures_shift ON shift_departures(shift_id, id);
CREATE TRIGGER IF NOT EXISTS shift_departures_no_update
BEFORE UPDATE ON shift_departures
BEGIN
    SELECT RAISE(ABORT, 'shift departures are append-only');
END;
CREATE TRIGGER IF NOT EXISTS shift_departures_no_delete
BEFORE DELETE ON shift_departures
BEGIN
    SELECT RAISE(ABORT, 'shift departures are append-only');
END;
";
