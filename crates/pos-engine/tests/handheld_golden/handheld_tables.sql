-- The tables of the waiter handhelds as a build with the feature `handheld`
-- makes them (pos-db/src/handheld.rs), with rows, for
-- tests/handheld_rollback.rs. That test compares the tables with the code.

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

-- Rows of a till in use: its last order has a card on a handheld.
UPDATE handheld_settings SET enabled = 1, provider = 'worldline_tap', accept_unvalidated = 1;
INSERT INTO handheld_devices (id, name, hardware_id, hardware_id_source, model, token_hash, paired_by_insz)
VALUES (1, 'Terrasse', 'V3H-SN:0001', 'device', 'V3H', 'aa', '12345678958');
INSERT INTO handheld_requests (request_id, device_id, kind, body_hash, order_id, reply_json)
SELECT '7d9f8e4a-0000-4000-8000-000000000001', 1, 'send', 'bb', MAX(id), '{}' FROM orders;
INSERT INTO eft_payments (reference, order_id, terminal_kind, amount_cents, user_insz)
SELECT '7d9f8e4a-0000-4000-8000-000000000002', MAX(id), 'handheld:worldline_tap', 650, '12345678958' FROM orders;
INSERT INTO handheld_payments (payment_id, device_id) SELECT MAX(id), 1 FROM eft_payments;
INSERT INTO handheld_ticket_claims (event_id, device_id) VALUES (1, 1);
INSERT INTO handheld_conflict_acks (payment_id, acknowledged_by_insz) SELECT MAX(id), '12345678958' FROM eft_payments;
