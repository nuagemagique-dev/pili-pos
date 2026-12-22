//! Migration 109 (every build): the split bill, one VAT ticket per person.
//!
//! A person's bill is an order of its own (`child_order_id`) holding copies of
//! some units of the table's lines. It is a draft until its sale is signed:
//! only then (`settled_at`, in the sale's archive transaction) do the units
//! leave the table's order. A draft given up is voided and changes nothing.
//!
//! - `bill_split_lines`: which units of which line of the table the bill took.
//! - `bill_split_entries`: the journal entries those units came from, written
//!   when the bill is settled. The journal itself never changes; the table's
//!   last sale sends it less the units other bills already sold.
//!
//! No personal data, nothing here enters a signed request.

pub(crate) const MIGRATION_109_BILL_SPLITS: &str = r"
CREATE TABLE IF NOT EXISTS bill_splits (
    child_order_id INTEGER PRIMARY KEY REFERENCES orders(id),
    parent_order_id INTEGER NOT NULL REFERENCES orders(id),
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    settled_at TEXT,
    CHECK (child_order_id <> parent_order_id)
);
CREATE INDEX IF NOT EXISTS idx_bill_splits_parent ON bill_splits(parent_order_id);

CREATE TABLE IF NOT EXISTS bill_split_lines (
    child_line_id INTEGER PRIMARY KEY,
    child_order_id INTEGER NOT NULL REFERENCES bill_splits(child_order_id),
    parent_line_id INTEGER NOT NULL,
    quantity INTEGER NOT NULL CHECK (quantity > 0)
);
CREATE INDEX IF NOT EXISTS idx_bill_split_lines_child ON bill_split_lines(child_order_id);

CREATE TABLE IF NOT EXISTS bill_split_entries (
    id INTEGER PRIMARY KEY,
    child_order_id INTEGER NOT NULL REFERENCES bill_splits(child_order_id),
    parent_entry_id INTEGER NOT NULL REFERENCES order_entries(id),
    quantity INTEGER NOT NULL CHECK (quantity > 0)
);
CREATE INDEX IF NOT EXISTS idx_bill_split_entries_entry ON bill_split_entries(parent_entry_id);

CREATE TRIGGER IF NOT EXISTS bill_splits_settled_once
BEFORE UPDATE ON bill_splits
WHEN OLD.settled_at IS NOT NULL
    OR NEW.child_order_id <> OLD.child_order_id
    OR NEW.parent_order_id <> OLD.parent_order_id
BEGIN
    SELECT RAISE(ABORT, 'a split bill is settled once');
END;
CREATE TRIGGER IF NOT EXISTS bill_splits_no_delete
BEFORE DELETE ON bill_splits
BEGIN
    SELECT RAISE(ABORT, 'split bills are append-only');
END;
CREATE TRIGGER IF NOT EXISTS bill_split_lines_no_update
BEFORE UPDATE ON bill_split_lines
BEGIN
    SELECT RAISE(ABORT, 'split bills are append-only');
END;
CREATE TRIGGER IF NOT EXISTS bill_split_lines_no_delete
BEFORE DELETE ON bill_split_lines
BEGIN
    SELECT RAISE(ABORT, 'split bills are append-only');
END;
CREATE TRIGGER IF NOT EXISTS bill_split_entries_no_update
BEFORE UPDATE ON bill_split_entries
BEGIN
    SELECT RAISE(ABORT, 'split bills are append-only');
END;
CREATE TRIGGER IF NOT EXISTS bill_split_entries_no_delete
BEFORE DELETE ON bill_split_entries
BEGIN
    SELECT RAISE(ABORT, 'split bills are append-only');
END;
";
